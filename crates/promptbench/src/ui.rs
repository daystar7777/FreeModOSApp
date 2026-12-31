//! PromptBench — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, dark-glass AI benchmark aesthetic, zero text overflow
//! (always measured via `uitk::fonts::text_width`), stacked Win-Rate bar chart,
//! word-level green/amber/rose diff highlighting, 4-axis rubric dual-bars,
//! and live token/latency/10k-call cost comparison.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{
    dispatch_semantic_act_logged, LogActor, LogKind, LogLevel, SemanticLogger,
};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP, WS_VISIBLE,
};

use crate::diff::{DiffKind, DiffToken};
use crate::engine::{
    BenchDocument, EXPORT_CSV_PATH, EXPORT_MD_PATH, EXPORT_PDF_PATH,
};
use crate::layout::{
    self, UiTarget, BANNER_RECT, CASE_LIST_RECT, CENTER_RECT, INSPECTOR_RECT, STATUS_RECT,
    TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    contains_any_secret, estimate_tokens, format_signed_tenths, format_tenths,
    format_usd_from_micro, FocusField, ModelProfile, RubricScores, RubricSide, Winner,
    WinnerOverride,
};
use crate::semantic::{
    self, NID_ADD_CASE, NID_APP_CTL, NID_ASSERT_CONTAINS_CHK, NID_ASSERT_CONTAINS_INPUT,
    NID_ASSERT_JSON_CHK, NID_ASSERT_MAXTOK_CHK, NID_ASSERT_MAXTOK_DEC, NID_ASSERT_MAXTOK_INC,
    NID_ASSERT_SECRET_CHK, NID_CASE_BASE, NID_CASE_INPUT, NID_CASE_LIST, NID_CASE_NEXT,
    NID_CASE_PREV, NID_DEL_CASE, NID_DIFF_SCROLL_DOWN, NID_DIFF_SCROLL_UP, NID_DUP_CASE,
    NID_EXPORT_CSV, NID_EXPORT_MD, NID_EXPORT_PDF, NID_LOAD, NID_MODEL_BASE, NID_OUTPUT_A,
    NID_OUTPUT_B, NID_PATH_INPUT, NID_PROMPT_A, NID_PROMPT_B, NID_REDO, NID_RESET_DEMO,
    NID_RUBRIC_DEC_BASE, NID_RUBRIC_INC_BASE, NID_RUBRIC_TARGET_A, NID_RUBRIC_TARGET_B,
    NID_RUN_EVAL, NID_SAVE, NID_TOGGLE_DIFF, NID_UNDO, NID_WINNER_A, NID_WINNER_AUTO,
    NID_WINNER_B, NID_WINNER_TIE,
};

// Semantic accent colors layered cleanly over desktop_theme().palette()
const COL_INDIGO: Color = Color::rgb(79, 70, 229);
const COL_INDIGO_HI: Color = Color::rgb(99, 102, 241);
const COL_SKY: Color = Color::rgb(56, 189, 248);
const COL_SKY_DIM: Color = Color::rgb(14, 74, 110);
const COL_EMERALD: Color = Color::rgb(16, 185, 129);
const COL_EMERALD_BG: Color = Color::rgb(13, 66, 52);
const COL_EMERALD_TXT: Color = Color::rgb(167, 243, 208);
const COL_AMBER: Color = Color::rgb(245, 158, 11);
const COL_AMBER_BG: Color = Color::rgb(88, 56, 14);
const COL_AMBER_TXT: Color = Color::rgb(253, 230, 138);
const COL_ROSE: Color = Color::rgb(244, 63, 94);
const COL_ROSE_BG: Color = Color::rgb(92, 24, 42);
const COL_ROSE_TXT: Color = Color::rgb(254, 205, 211);
const COL_TEAL: Color = Color::rgb(13, 148, 136);
const COL_WHITE: Color = Color::rgb(255, 255, 255);

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

/// Measure and cleanly truncate UTF-8 text (ASCII + Korean) so it NEVER overflows `max_w`.
fn truncate_to_width(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 6 || text.is_empty() {
        return String::new();
    }
    let clean: String = text
        .chars()
        .map(|ch| match ch {
            '\n' | '\r' | '\t' => ' ',
            other => other,
        })
        .collect();
    if fonts::text_width(weight, px, &clean) <= max_w {
        return clean;
    }
    let ell = "..";
    let ell_w = fonts::text_width(weight, px, ell);
    let budget = (max_w - ell_w).max(0);
    let mut out = String::new();
    for ch in clean.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        if fonts::text_width(weight, px, &probe) > budget {
            break;
        }
        out.push(ch);
    }
    out.push_str(ell);
    out
}

/// Wrap text cleanly into at most `max_lines` lines, each strictly `<= max_w` pixels.
fn wrap_text_lines(
    weight: Weight,
    px: u16,
    text: &str,
    max_w: i32,
    max_lines: usize,
) -> Vec<String> {
    if max_w <= 10 || max_lines == 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in raw_line.split_whitespace() {
            let candidate = if cur.is_empty() {
                String::from(word)
            } else {
                format!("{cur} {word}")
            };
            if fonts::text_width(weight, px, &candidate) <= max_w {
                cur = candidate;
            } else {
                if !cur.is_empty() {
                    lines.push(cur);
                    cur = String::new();
                }
                if fonts::text_width(weight, px, word) <= max_w {
                    cur.push_str(word);
                } else {
                    // Break oversized unbroken token cleanly by character width
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        let mut probe = chunk.clone();
                        probe.push(ch);
                        if fonts::text_width(weight, px, &probe) > max_w && !chunk.is_empty() {
                            lines.push(chunk);
                            chunk = String::new();
                        }
                        chunk.push(ch);
                    }
                    cur = chunk;
                }
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }

    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            let trimmed = truncate_to_width(weight, px, &format!("{last}.."), max_w);
            *last = trimmed;
        }
    }
    lines
}

/// Pre-wrapped visual diff token on a single display line.
struct WrappedDiffSeg {
    text: String,
    kind: DiffKind,
    width: i32,
}

/// Wrap `DiffToken`s into visual lines strictly fitting inside `max_w` (handles long JSON tokens).
fn wrap_diff_tokens(tokens: &[DiffToken], max_w: i32) -> Vec<Vec<WrappedDiffSeg>> {
    let mut lines: Vec<Vec<WrappedDiffSeg>> = Vec::new();
    let mut cur_line: Vec<WrappedDiffSeg> = Vec::new();
    let mut cur_w = 0i32;
    let space_w = 4i32;

    for tok in tokens {
        let pad = if tok.kind == DiffKind::Equal { 0 } else { 6 };
        let full_w = fonts::text_width(Weight::Regular, 12, &tok.text) + pad;

        if full_w <= max_w {
            let needed = if cur_line.is_empty() { full_w } else { space_w + full_w };
            if !cur_line.is_empty() && cur_w + needed > max_w {
                lines.push(cur_line);
                cur_line = Vec::new();
                cur_w = 0;
            }
            if !cur_line.is_empty() {
                cur_w += space_w;
            }
            cur_line.push(WrappedDiffSeg {
                text: tok.text.clone(),
                kind: tok.kind,
                width: full_w,
            });
            cur_w += full_w;
        } else {
            // Split oversized token (e.g. compact JSON object) cleanly across lines
            if !cur_line.is_empty() {
                lines.push(cur_line);
                cur_line = Vec::new();
                cur_w = 0;
            }
            let budget = (max_w - pad).max(16);
            let mut chunk = String::new();
            for ch in tok.text.chars() {
                let mut probe = chunk.clone();
                probe.push(ch);
                if fonts::text_width(Weight::Regular, 12, &probe) > budget && !chunk.is_empty() {
                    let w = fonts::text_width(Weight::Regular, 12, &chunk) + pad;
                    lines.push(alloc::vec![WrappedDiffSeg {
                        text: chunk,
                        kind: tok.kind,
                        width: w,
                    }]);
                    chunk = String::new();
                }
                chunk.push(ch);
            }
            if !chunk.is_empty() {
                let w = fonts::text_width(Weight::Regular, 12, &chunk) + pad;
                cur_line.push(WrappedDiffSeg {
                    text: chunk,
                    kind: tok.kind,
                    width: w,
                });
                cur_w = w;
            }
        }

        if tok.newline_after {
            lines.push(cur_line);
            cur_line = Vec::new();
            cur_w = 0;
        }
    }

    if !cur_line.is_empty() {
        lines.push(cur_line);
    }
    lines
}

pub struct App {
    doc: BenchDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    edit_snapshot_taken: bool,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = BenchDocument::new();
        let sum = doc.summary();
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
            "promptbench",
            &format!("{} cases={}", sum.headline, sum.total_cases),
        );
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            edit_snapshot_taken: false,
            semantic_hash: 0,
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "promptbench",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn log_focused_edit_commit(&mut self, ts: u64) {
        if !self.edit_snapshot_taken {
            return;
        }
        let (nid, target, text): (u32, &str, String) = match self.doc.focus {
            FocusField::PromptA => (NID_PROMPT_A, "System Prompt A", self.doc.sys_prompt_a.clone()),
            FocusField::PromptB => (NID_PROMPT_B, "System Prompt B", self.doc.sys_prompt_b.clone()),
            FocusField::CaseInput => (NID_CASE_INPUT, "Active Case Input", self.doc.active_case().input.clone()),
            FocusField::OutputA => (NID_OUTPUT_A, "Variant A Output", self.doc.active_case().output_a.clone()),
            FocusField::OutputB => (NID_OUTPUT_B, "Variant B Output", self.doc.active_case().output_b.clone()),
            FocusField::ContainsNeedle => (
                NID_ASSERT_CONTAINS_INPUT,
                "Contains Needle",
                self.doc.active_case().assertions.contains_needle.clone(),
            ),
            FocusField::ProjectPath => (NID_PATH_INPUT, "Project Path", self.doc.project_path.clone()),
            FocusField::None => return,
        };
        if contains_any_secret(&text) {
            self.doc
                .sem_log
                .log_secret(ts, LogActor::Human, nid, "edit.commit", target);
        } else {
            self.doc.sem_log.log_human(
                ts,
                nid,
                "edit.commit",
                target,
                &format!("len={}", text.len()),
            );
        }
    }

    fn set_focus(&mut self, field: FocusField) {
        if self.doc.focus != field {
            self.log_focused_edit_commit(now_ms());
            self.doc.focus = field;
            self.edit_snapshot_taken = false;
        }
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::RunEval => {
                self.set_focus(FocusField::None);
                self.doc.run_eval();
                let sum = self.doc.summary();
                self.doc
                    .sem_log
                    .log_human(ts, NID_RUN_EVAL, "eval.run", "Suite", &sum.headline);
            }
            UiTarget::SaveProj => {
                self.set_focus(FocusField::None);
                let path = self.doc.project_path.clone();
                match self.doc.save_project_to_fs(&mut self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "bench.save", &path, &format!("{}B", n)),
                    Err(e) => {
                        self.doc.status = format!("Save failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_SAVE, "bench.save", &path, &e);
                    }
                }
            }
            UiTarget::LoadProj => {
                self.set_focus(FocusField::None);
                let path = self.doc.project_path.clone();
                match self.doc.load_project_from_fs(&self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "bench.load", &path, &format!("{n} cases")),
                    Err(e) => {
                        self.doc.status = format!("Load failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_LOAD, "bench.load", &path, &e);
                    }
                }
            }
            UiTarget::ExportCsv => match self.doc.export_csv_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.csv", EXPORT_CSV_PATH, &format!("{}B", n)),
                Err(e) => {
                    self.doc.status = format!("CSV export failed: {e}");
                    self.doc.sem_log.log_error(ts, NID_EXPORT_CSV, "export.csv", EXPORT_CSV_PATH, &e);
                }
            },
            UiTarget::ExportMd => match self.doc.export_markdown_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.md", EXPORT_MD_PATH, &format!("{}B", n)),
                Err(e) => {
                    self.doc.status = format!("MD export failed: {e}");
                    self.doc.sem_log.log_error(ts, NID_EXPORT_MD, "export.md", EXPORT_MD_PATH, &e);
                }
            },
            UiTarget::ExportPdf => match self.doc.export_pdf_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.pdf", EXPORT_PDF_PATH, &format!("{}B", n)),
                Err(e) => {
                    self.doc.status = format!("PDF export failed: {e}");
                    self.doc.sem_log.log_error(ts, NID_EXPORT_PDF, "export.pdf", EXPORT_PDF_PATH, &e);
                }
            },
            UiTarget::Undo => {
                self.set_focus(FocusField::None);
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "Suite", &st);
            }
            UiTarget::Redo => {
                self.set_focus(FocusField::None);
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "Suite", &st);
            }
            UiTarget::ToggleDiff => {
                self.doc.toggle_diff();
                let on = self.doc.diff_enabled;
                self.doc.sem_log.log_human(ts, NID_TOGGLE_DIFF, "diff.toggle", "Diff", if on { "on" } else { "off" });
            }
            UiTarget::ResetDemo => {
                self.set_focus(FocusField::None);
                self.doc.reload_showcase();
                self.doc.sem_log.log_human(ts, NID_RESET_DEMO, "reset", "Suite", "showcase");
            }
            UiTarget::Model(i) => {
                let m = ModelProfile::from_index(i);
                self.doc.set_model(m);
                self.doc.sem_log.log_human(ts, NID_MODEL_BASE + i as u32, "model", m.name(), m.id());
            }
            UiTarget::AddCase => {
                self.set_focus(FocusField::None);
                self.doc.add_case();
                let n = self.doc.cases.len();
                self.doc.sem_log.log_human(ts, NID_ADD_CASE, "case.add", "Suite", &format!("total={n}"));
            }
            UiTarget::DupCase => {
                self.set_focus(FocusField::None);
                self.doc.duplicate_case();
                let n = self.doc.cases.len();
                self.doc.sem_log.log_human(ts, NID_DUP_CASE, "case.dup", "Suite", &format!("total={n}"));
            }
            UiTarget::DelCase => {
                self.set_focus(FocusField::None);
                self.doc.delete_case();
                let n = self.doc.cases.len();
                self.doc.sem_log.log_human(ts, NID_DEL_CASE, "case.delete", "Suite", &format!("total={n}"));
            }
            UiTarget::CaseRow(slot) => {
                self.set_focus(FocusField::None);
                let idx = self.doc.case_scroll + slot;
                self.doc.select_case(idx);
                let cname = self.doc.active_case().name.clone();
                self.doc.sem_log.log_human(ts, NID_CASE_BASE + slot as u32, "case.select", &cname, &format!("idx={idx}"));
            }
            UiTarget::CasePrevPage => {
                self.doc.scroll_cases_up();
                let off = self.doc.case_scroll;
                self.doc.sem_log.log_human(ts, NID_CASE_PREV, "case.scroll", "Benchmark Cases", &format!("up off={off}"));
            }
            UiTarget::CaseNextPage => {
                self.doc.scroll_cases_down();
                let off = self.doc.case_scroll;
                self.doc.sem_log.log_human(ts, NID_CASE_NEXT, "case.scroll", "Benchmark Cases", &format!("down off={off}"));
            }
            UiTarget::PathInput => {
                self.set_focus(FocusField::ProjectPath);
                self.doc.status = String::from("Editing project path (Enter to Save, Esc to exit)");
                self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "focus", "Project Path", "editing");
            }
            UiTarget::PromptA => {
                self.set_focus(FocusField::PromptA);
                self.doc.status = String::from("Editing System Prompt A (type to edit, Esc to finish)");
                self.doc.sem_log.log_human(ts, NID_PROMPT_A, "focus", "System Prompt A", "editing");
            }
            UiTarget::PromptB => {
                self.set_focus(FocusField::PromptB);
                self.doc.status = String::from("Editing System Prompt B (type to edit, Esc to finish)");
                self.doc.sem_log.log_human(ts, NID_PROMPT_B, "focus", "System Prompt B", "editing");
            }
            UiTarget::CaseInput => {
                self.set_focus(FocusField::CaseInput);
                self.doc.status = String::from("Editing Case Input (type to edit, Esc to finish)");
                self.doc.sem_log.log_human(ts, NID_CASE_INPUT, "focus", "Active Case Input", "editing");
            }
            UiTarget::OutputA => {
                self.set_focus(FocusField::OutputA);
                self.doc.status = String::from("Editing Variant A Output (live assertions & diff)");
                self.doc.sem_log.log_human(ts, NID_OUTPUT_A, "focus", "Variant A Output", "editing");
            }
            UiTarget::OutputB => {
                self.set_focus(FocusField::OutputB);
                self.doc.status = String::from("Editing Variant B Output (live assertions & diff)");
                self.doc.sem_log.log_human(ts, NID_OUTPUT_B, "focus", "Variant B Output", "editing");
            }
            UiTarget::DiffScrollUp => {
                self.doc.scroll_diff_up();
                let off = self.doc.diff_scroll;
                self.doc.sem_log.log_human(ts, NID_DIFF_SCROLL_UP, "diff.scroll", "Diff", &format!("up off={off}"));
            }
            UiTarget::DiffScrollDown => {
                self.doc.scroll_diff_down();
                let off = self.doc.diff_scroll;
                self.doc.sem_log.log_human(ts, NID_DIFF_SCROLL_DOWN, "diff.scroll", "Diff", &format!("down off={off}"));
            }
            UiTarget::AssertContainsChk => {
                self.doc.toggle_assert_contains();
                let on = self.doc.active_case().assertions.check_contains;
                self.doc.sem_log.log_human(ts, NID_ASSERT_CONTAINS_CHK, "assert.contains", "contains", if on { "on" } else { "off" });
            }
            UiTarget::AssertContainsInput => {
                self.set_focus(FocusField::ContainsNeedle);
                self.doc.status = String::from("Editing 'contains' assertion needle");
                self.doc.sem_log.log_human(ts, NID_ASSERT_CONTAINS_INPUT, "focus", "Contains Needle", "editing");
            }
            UiTarget::AssertJsonChk => {
                self.doc.toggle_assert_json();
                let on = self.doc.active_case().assertions.check_json_valid;
                self.doc.sem_log.log_human(ts, NID_ASSERT_JSON_CHK, "assert.json", "json_valid", if on { "on" } else { "off" });
            }
            UiTarget::AssertMaxTokChk => {
                self.doc.toggle_assert_max_tokens();
                let on = self.doc.active_case().assertions.check_max_tokens;
                self.doc.sem_log.log_human(ts, NID_ASSERT_MAXTOK_CHK, "assert.max_tokens", "max_tokens", if on { "on" } else { "off" });
            }
            UiTarget::AssertMaxTokDec => {
                self.doc.adjust_max_tokens(-20);
                let lim = self.doc.active_case().assertions.max_tokens;
                self.doc.sem_log.log_human(ts, NID_ASSERT_MAXTOK_DEC, "assert.max_tokens", "max_tokens", &format!("{lim}"));
            }
            UiTarget::AssertMaxTokInc => {
                self.doc.adjust_max_tokens(20);
                let lim = self.doc.active_case().assertions.max_tokens;
                self.doc.sem_log.log_human(ts, NID_ASSERT_MAXTOK_INC, "assert.max_tokens", "max_tokens", &format!("{lim}"));
            }
            UiTarget::AssertSecretChk => {
                self.doc.toggle_assert_secret();
                let on = self.doc.active_case().assertions.check_no_secret_leak;
                self.doc.sem_log.log_human(ts, NID_ASSERT_SECRET_CHK, "assert.secret", "no_secret_leak", if on { "on" } else { "off" });
            }
            UiTarget::RubricTargetA => {
                self.doc.set_rubric_side(RubricSide::A);
                self.doc.sem_log.log_human(ts, NID_RUBRIC_TARGET_A, "rubric.side", "Rubric", "A");
            }
            UiTarget::RubricTargetB => {
                self.doc.set_rubric_side(RubricSide::B);
                self.doc.sem_log.log_human(ts, NID_RUBRIC_TARGET_B, "rubric.side", "Rubric", "B");
            }
            UiTarget::RubricDec(axis) => {
                self.doc.adjust_rubric(axis, -1);
                let name = RubricScores::AXES.get(axis).copied().unwrap_or("axis");
                self.doc.sem_log.log_human(ts, NID_RUBRIC_DEC_BASE + axis as u32, "rubric.dec", name, "-1");
            }
            UiTarget::RubricInc(axis) => {
                self.doc.adjust_rubric(axis, 1);
                let name = RubricScores::AXES.get(axis).copied().unwrap_or("axis");
                self.doc.sem_log.log_human(ts, NID_RUBRIC_INC_BASE + axis as u32, "rubric.inc", name, "+1");
            }
            UiTarget::WinnerAuto => {
                self.doc.set_winner_override(WinnerOverride::Auto);
                self.doc.sem_log.log_human(ts, NID_WINNER_AUTO, "winner", "Winner", "auto");
            }
            UiTarget::WinnerA => {
                self.doc.set_winner_override(WinnerOverride::ForceA);
                self.doc.sem_log.log_human(ts, NID_WINNER_A, "winner", "Winner", "A");
            }
            UiTarget::WinnerTie => {
                self.doc.set_winner_override(WinnerOverride::ForceTie);
                self.doc.sem_log.log_human(ts, NID_WINNER_TIE, "winner", "Winner", "tie");
            }
            UiTarget::WinnerB => {
                self.doc.set_winner_override(WinnerOverride::ForceB);
                self.doc.sem_log.log_human(ts, NID_WINNER_B, "winner", "Winner", "B");
            }
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;

        // Global Ctrl shortcuts
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        self.set_focus(FocusField::None);
                        let ok = self.doc.undo();
                        if ok {
                            let st = self.doc.status.clone();
                            self.doc.sem_log.log_human(ts, NID_UNDO, "key.undo", "Suite", &st);
                        }
                        return ok;
                    }
                    b'y' => {
                        self.set_focus(FocusField::None);
                        let ok = self.doc.redo();
                        if ok {
                            let st = self.doc.status.clone();
                            self.doc.sem_log.log_human(ts, NID_REDO, "key.redo", "Suite", &st);
                        }
                        return ok;
                    }
                    b'r' => {
                        self.doc.run_eval();
                        let sum = self.doc.summary();
                        self.doc.sem_log.log_human(ts, NID_RUN_EVAL, "key.eval", "Suite", &sum.headline);
                        return true;
                    }
                    b's' => {
                        let path = self.doc.project_path.clone();
                        match self.doc.save_project_to_fs(&mut self.fs) {
                            Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "bench.save", &path, &format!("{}B", n)),
                            Err(e) => {
                                self.doc.status = format!("Save failed: {e}");
                                self.doc.sem_log.log_error(ts, NID_SAVE, "bench.save", &path, &e);
                            }
                        }
                        return true;
                    }
                    b'e' => {
                        let _ = self.doc.export_csv_to_fs(&mut self.fs);
                        let _ = self.doc.export_markdown_to_fs(&mut self.fs);
                        let _ = self.doc.export_pdf_to_fs(&mut self.fs);
                        self.doc.status = String::from(
                            "Exported CSV, Markdown & A4 PDF to /home/prompt_eval.*",
                        );
                        self.doc.sem_log.log_file(ts, LogActor::Human, "export.all", "/home/prompt_eval.*", "csv+md+pdf");
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // Focused text editing mode
        if self.doc.focus != FocusField::None {
            match vk {
                VK_ESCAPE => {
                    self.set_focus(FocusField::None);
                    self.doc.status = String::from("Edit finished");
                    return true;
                }
                VK_RETURN => {
                    if self.doc.focus == FocusField::ProjectPath {
                        let path = self.doc.project_path.clone();
                        match self.doc.save_project_to_fs(&mut self.fs) {
                            Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "bench.save", &path, &format!("{}B", n)),
                            Err(e) => {
                                self.doc.status = format!("Save failed: {e}");
                                self.doc.sem_log.log_error(ts, NID_SAVE, "bench.save", &path, &e);
                            }
                        }
                        self.set_focus(FocusField::None);
                        return true;
                    }
                    if matches!(self.doc.focus, FocusField::OutputA | FocusField::OutputB) {
                        if !self.edit_snapshot_taken {
                            self.doc.push_undo();
                            self.edit_snapshot_taken = true;
                        }
                        return self.doc.edit_focused_push('\n');
                    }
                    self.set_focus(FocusField::None);
                    self.doc.run_eval();
                    return true;
                }
                VK_BACK => {
                    if !self.edit_snapshot_taken {
                        self.doc.push_undo();
                        self.edit_snapshot_taken = true;
                    }
                    return self.doc.edit_focused_backspace();
                }
                _ => {
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..=0x7E).contains(&b) {
                                Some(b as char)
                            } else {
                                None
                            }
                        })
                    });
                    if let Some(ch) = ch {
                        if !self.edit_snapshot_taken {
                            self.doc.push_undo();
                            self.edit_snapshot_taken = true;
                        }
                        return self.doc.edit_focused_push(ch);
                    }
                    return false;
                }
            }
        }

        // Unfocused navigation shortcuts
        match vk {
            VK_UP => {
                self.doc.prev_case();
                let cname = self.doc.active_case().name.clone();
                self.doc.sem_log.log_human(ts, NID_CASE_LIST, "key.case", &cname, "prev");
                return true;
            }
            VK_DOWN => {
                self.doc.next_case();
                let cname = self.doc.active_case().name.clone();
                self.doc.sem_log.log_human(ts, NID_CASE_LIST, "key.case", &cname, "next");
                return true;
            }
            VK_RETURN => {
                self.doc.run_eval();
                let sum = self.doc.summary();
                self.doc.sem_log.log_human(ts, NID_RUN_EVAL, "key.eval", "Suite", &sum.headline);
                return true;
            }
            VK_ESCAPE => {
                self.set_focus(FocusField::None);
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'1'..=b'5' => {
                    let idx = (b - b'1') as usize;
                    let m = ModelProfile::from_index(idx);
                    self.doc.set_model(m);
                    self.doc.sem_log.log_human(ts, NID_MODEL_BASE + idx as u32, "key.model", m.name(), m.id());
                    return true;
                }
                b'd' => {
                    self.doc.toggle_diff();
                    let on = self.doc.diff_enabled;
                    self.doc.sem_log.log_human(ts, NID_TOGGLE_DIFF, "key.diff", "Diff", if on { "on" } else { "off" });
                    return true;
                }
                b'n' => {
                    self.doc.add_case();
                    let n = self.doc.cases.len();
                    self.doc.sem_log.log_human(ts, NID_ADD_CASE, "key.case_add", "Suite", &format!("total={n}"));
                    return true;
                }
                b'r' => {
                    self.doc.run_eval();
                    let sum = self.doc.summary();
                    self.doc.sem_log.log_human(ts, NID_RUN_EVAL, "key.eval", "Suite", &sum.headline);
                    return true;
                }
                _ => {}
            }
        }

        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, semantic::visible_case_slots(&self.doc)) {
            Some(
                UiTarget::PromptA
                | UiTarget::PromptB
                | UiTarget::CaseInput
                | UiTarget::OutputA
                | UiTarget::OutputB
                | UiTarget::AssertContainsInput
                | UiTarget::PathInput,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // =========================================================================
    // Drawing Helpers (100% pure integer, zero overflow)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if active {
            c(p.selection)
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active || (hovered && enabled) {
            c(p.accent)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if active {
            c(p.on_selection)
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let fit = truncate_to_width(Weight::Regular, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Regular, 12, &fit);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &fit, ink, rect);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_accent_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        base_col: Color,
        hover_col: Color,
        hovered: bool,
    ) {
        let bg = if hovered { hover_col } else { base_col };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, hover_col);
        let fit = truncate_to_width(Weight::Bold, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Bold, 12, &fit);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, ty, &fit, COL_WHITE, rect);
    }

    fn draw_checkbox(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        checked: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if hovered { c(p.raised) } else { c(p.surface) };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, if checked { COL_EMERALD } else { c(p.line) });
        let box_r = Rect::from_xywh(rect.left + 5, rect.top + 5, 12, 12);
        if checked {
            surf.fill_rounded_rect(box_r, 3, COL_EMERALD);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                box_r.left + 2,
                box_r.top - 2,
                "v",
                COL_WHITE,
                box_r,
            );
        } else {
            surf.fill_rounded_rect(box_r, 3, c(p.inset));
            surf.draw_rounded_outline(box_r, 3, c(p.muted));
        }
        let text_x = rect.left + 21;
        let max_w = (rect.right - text_x - 4).max(8);
        let fit = truncate_to_width(Weight::Regular, 12, label, max_w);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            text_x,
            ty,
            &fit,
            if checked { c(p.text) } else { c(p.muted) },
            rect,
        );
    }

    fn draw_text_box(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        text: &str,
        focused: bool,
        accent_border: Color,
        max_lines: usize,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 5, c(p.inset));
        surf.draw_rounded_outline(rect, 5, if focused { accent_border } else { c(p.line) });
        let inner_w = (rect.width() - 12).max(12);
        let display = if focused {
            format!("{text}_")
        } else {
            String::from(text)
        };
        let lines = wrap_text_lines(Weight::Regular, 12, &display, inner_w, max_lines);
        let line_h = 14;
        for (i, line) in lines.iter().enumerate() {
            let ly = rect.top + 4 + (i as i32) * line_h;
            if ly + line_h > rect.bottom + 2 {
                break;
            }
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                rect.left + 6,
                ly,
                line,
                c(p.text),
                rect,
            );
        }
    }

    // =========================================================================
    // Main Sections
    // =========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let theme_obj = desktop_theme();
        let p = theme_obj.palette();
        let mut surf = client.surface_mut(win);
        let full = surf.bounds();
        surf.fill_rect(full, c(p.surface));

        widgets::draw_window_frame(
            &mut surf,
            &self.font,
            "PromptBench — LLM A/B Eval Studio",
            win.active,
            true,
        );

        self.draw_toolbar(&mut surf, p);
        self.draw_kpi_banner(&mut surf, p);
        self.draw_case_sidebar(&mut surf, p);
        self.draw_center_stage(&mut surf, p);
        self.draw_inspector(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_accent_pill(
            surf,
            layout::run_eval_rect(),
            "> Run Eval",
            COL_INDIGO,
            COL_INDIGO_HI,
            self.hover == Some(UiTarget::RunEval),
        );

        surf.fill_rect(Rect::from_xywh(91, 40, 1, 20), c(p.line));
        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), p);
        self.draw_accent_pill(
            surf,
            layout::export_csv_rect(),
            "CSV",
            COL_TEAL,
            COL_EMERALD,
            self.hover == Some(UiTarget::ExportCsv),
        );
        self.draw_pill(surf, layout::export_md_rect(), "MD", false, true, self.hover == Some(UiTarget::ExportMd), p);
        self.draw_accent_pill(
            surf,
            layout::export_pdf_rect(),
            "PDF",
            Color::rgb(180, 83, 9),
            COL_AMBER,
            self.hover == Some(UiTarget::ExportPdf),
        );

        surf.fill_rect(Rect::from_xywh(323, 40, 1, 20), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(425, 40, 1, 20), c(p.line));
        self.draw_pill(surf, layout::diff_toggle_rect(), "Diff", self.doc.diff_enabled, true, self.hover == Some(UiTarget::ToggleDiff), p);
        self.draw_pill(surf, layout::reset_demo_rect(), "Reset", false, true, self.hover == Some(UiTarget::ResetDemo), p);

        surf.fill_rect(Rect::from_xywh(539, 40, 1, 20), c(p.line));
        for (i, m) in ModelProfile::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::model_pill_rect(i),
                m.short_label(),
                self.doc.model == m,
                true,
                self.hover == Some(UiTarget::Model(i)),
                p,
            );
        }
    }

    fn draw_kpi_banner(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(BANNER_RECT, c(p.inset));
        surf.fill_rect(
            Rect::new(0, BANNER_RECT.bottom - 1, WIN_W, BANNER_RECT.bottom),
            c(p.line),
        );
        let sum = self.doc.summary();

        // Card 1: Win-Rate Stacked Bar Chart
        let r1 = layout::kpi_winrate_rect();
        surf.fill_rounded_rect(r1, 5, c(p.surface));
        surf.draw_rounded_outline(r1, 5, c(p.line));
        let w_hdr = format!("WIN RATE  {}", sum.headline);
        let w_fit = truncate_to_width(Weight::Bold, 12, &w_hdr, r1.width() - 80);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, r1.left + 8, r1.top + 2, &w_fit, COL_EMERALD, r1);
        let tally = format!("A:{} =:{} B:{}", sum.wins_a, sum.ties, sum.wins_b);
        let tw = fonts::text_width(Weight::Regular, 12, &tally);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            (r1.right - tw - 8).max(r1.left + 140),
            r1.top + 2,
            &tally,
            c(p.muted),
            r1,
        );

        let bar_r = Rect::from_xywh(r1.left + 8, r1.top + 21, r1.width() - 16, 10);
        surf.fill_rounded_rect(bar_r, 4, c(p.inset));
        let total = sum.total_cases.max(1) as i32;
        let bw = bar_r.width();
        let wa = (bw * sum.wins_a as i32) / total;
        let wt = (bw * sum.ties as i32) / total;
        let wb = (bw - wa - wt).max(0);
        if wa > 0 {
            surf.fill_rect(Rect::from_xywh(bar_r.left, bar_r.top, wa, bar_r.height()), COL_SKY);
        }
        if wt > 0 {
            surf.fill_rect(Rect::from_xywh(bar_r.left + wa, bar_r.top, wt, bar_r.height()), COL_AMBER);
        }
        if wb > 0 {
            surf.fill_rect(
                Rect::from_xywh(bar_r.left + wa + wt, bar_r.top, wb, bar_r.height()),
                COL_EMERALD,
            );
        }
        surf.draw_rounded_outline(bar_r, 3, c(p.line));

        // Card 2: Composite Score & Assertion Pass Rate
        let r2 = layout::kpi_score_rect();
        surf.fill_rounded_rect(r2, 5, c(p.surface));
        surf.draw_rounded_outline(r2, 5, c(p.line));
        let delta = sum.avg_score_b_tenths as i32 - sum.avg_score_a_tenths as i32;
        let s_top = format!(
            "SCORE  A {} vs B {} ({})",
            format_tenths(sum.avg_score_a_tenths),
            format_tenths(sum.avg_score_b_tenths),
            format_signed_tenths(delta)
        );
        let s_top_fit = truncate_to_width(Weight::Bold, 12, &s_top, r2.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            r2.left + 8,
            r2.top + 2,
            &s_top_fit,
            if delta >= 0 { COL_EMERALD } else { COL_SKY },
            r2,
        );
        let s_bot = format!(
            "ASSERTS  A {}/{} pass  |  B {}/{} pass",
            sum.asserts_pass_a, sum.asserts_total_a, sum.asserts_pass_b, sum.asserts_total_b
        );
        let s_bot_fit = truncate_to_width(Weight::Regular, 12, &s_bot, r2.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            r2.left + 8,
            r2.top + 18,
            &s_bot_fit,
            c(p.muted),
            r2,
        );

        // Card 3: Model Cost & Latency Telemetry
        let r3 = layout::kpi_cost_rect();
        surf.fill_rounded_rect(r3, 5, c(p.surface));
        surf.draw_rounded_outline(r3, 5, c(p.line));
        let c_top = format!("{}  (10k calls)", self.doc.model.name());
        let c_top_fit = truncate_to_width(Weight::Bold, 12, &c_top, r3.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            r3.left + 8,
            r3.top + 2,
            &c_top_fit,
            c(p.accent),
            r3,
        );
        let c_bot = format!(
            "A {} ({}ms)  vs  B {} ({}ms)",
            format_usd_from_micro(sum.avg_cost_10k_a),
            sum.avg_lat_a,
            format_usd_from_micro(sum.avg_cost_10k_b),
            sum.avg_lat_b
        );
        let c_bot_fit = truncate_to_width(Weight::Regular, 12, &c_bot, r3.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            r3.left + 8,
            r3.top + 18,
            &c_bot_fit,
            c(p.text),
            r3,
        );
    }

    fn draw_case_sidebar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(CASE_LIST_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(CASE_LIST_RECT.right - 1, CASE_LIST_RECT.top, CASE_LIST_RECT.right, CASE_LIST_RECT.bottom),
            c(p.line),
        );

        let hdr = format!("CASES ({})", self.doc.cases.len());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            10,
            118,
            &hdr,
            c(p.muted),
            CASE_LIST_RECT,
        );

        self.draw_pill(surf, layout::add_case_rect(), "+ Add", false, true, self.hover == Some(UiTarget::AddCase), p);
        self.draw_pill(surf, layout::dup_case_rect(), "Dup", false, true, self.hover == Some(UiTarget::DupCase), p);
        self.draw_pill(
            surf,
            layout::del_case_rect(),
            "Del",
            false,
            self.doc.cases.len() > 1,
            self.hover == Some(UiTarget::DelCase),
            p,
        );

        let vis = semantic::visible_case_slots(&self.doc);
        for slot in 0..vis {
            let cidx = self.doc.case_scroll + slot;
            let case = &self.doc.cases[cidx];
            let r = layout::case_row_rect(slot);
            let sel = cidx == self.doc.selected_case;
            let hov = self.hover == Some(UiTarget::CaseRow(slot));
            let bg = if sel {
                c(p.raised)
            } else if hov {
                c(p.surface)
            } else {
                c(p.inset)
            };
            let border = if sel { c(p.accent) } else { c(p.line) };
            surf.fill_rounded_rect(r, 5, bg);
            surf.draw_rounded_outline(r, 5, border);

            // Winner badge pill on top-right
            let badge_r = Rect::from_xywh(r.right - 26, r.top + 4, 20, 16);
            let badge_col = match case.winner {
                Winner::B => COL_EMERALD,
                Winner::A => COL_SKY,
                Winner::Tie => COL_AMBER,
            };
            surf.fill_rounded_rect(badge_r, 3, badge_col);
            let bt = case.winner.badge();
            let btw = fonts::text_width(Weight::Bold, 12, bt);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                badge_r.left + (badge_r.width() - btw) / 2,
                badge_r.top,
                bt,
                COL_WHITE,
                badge_r,
            );

            // Case name
            let title = format!("#{} {}", case.id, case.name);
            let title_fit = truncate_to_width(Weight::Bold, 12, &title, r.width() - 36);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                r.left + 6,
                r.top + 3,
                &title_fit,
                c(p.text),
                r,
            );

            // Score + Assertion subline
            let sub = format!(
                "A {} vs B {} | {}/{}",
                format_tenths(case.eval_a.final_score_tenths),
                format_tenths(case.eval_b.final_score_tenths),
                case.eval_b.assertions.passed_count(),
                case.eval_b.assertions.total_count()
            );
            let sub_fit = truncate_to_width(Weight::Regular, 12, &sub, r.width() - 12);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                r.left + 6,
                r.top + 21,
                &sub_fit,
                c(p.muted),
                r,
            );
        }

        self.draw_pill(
            surf,
            layout::case_prev_page_rect(),
            "^ Prev",
            false,
            self.doc.case_scroll > 0 || self.doc.selected_case > 0,
            self.hover == Some(UiTarget::CasePrevPage),
            p,
        );
        self.draw_pill(
            surf,
            layout::case_next_page_rect(),
            "v Next",
            false,
            self.doc.selected_case + 1 < self.doc.cases.len(),
            self.hover == Some(UiTarget::CaseNextPage),
            p,
        );

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            10,
            506,
            "Project (.bench.json)",
            c(p.muted),
            CASE_LIST_RECT,
        );
        let pr = layout::path_input_rect();
        let path_focused = self.doc.focus == FocusField::ProjectPath;
        surf.fill_rounded_rect(pr, 4, c(p.inset));
        surf.draw_rounded_outline(pr, 4, if path_focused { c(p.accent) } else { c(p.line) });
        let path_disp = if path_focused {
            format!("{}_", self.doc.project_path)
        } else {
            self.doc.project_path.clone()
        };
        let path_fit = truncate_to_width(Weight::Regular, 12, &path_disp, pr.width() - 10);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            pr.left + 5,
            pr.top + 4,
            &path_fit,
            c(p.text),
            pr,
        );
    }

    fn draw_center_stage(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(CENTER_RECT, c(p.surface));
        let case = self.doc.active_case();

        // System Prompt A header + box
        let pa_tok = estimate_tokens(&self.doc.sys_prompt_a);
        let pa_hdr = format!("PROMPT A (Baseline) • {pa_tok}t");
        let pa_fit = truncate_to_width(Weight::Bold, 12, &pa_hdr, 222);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 200, 115, &pa_fit, COL_SKY, CENTER_RECT);
        self.draw_text_box(
            surf,
            layout::prompt_a_rect(),
            &self.doc.sys_prompt_a,
            self.doc.focus == FocusField::PromptA,
            COL_SKY,
            4,
            p,
        );

        // System Prompt B header + box
        let pb_tok = estimate_tokens(&self.doc.sys_prompt_b);
        let pb_hdr = format!("PROMPT B (Candidate) • {pb_tok}t");
        let pb_fit = truncate_to_width(Weight::Bold, 12, &pb_hdr, 222);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 428, 115, &pb_fit, COL_EMERALD, CENTER_RECT);
        self.draw_text_box(
            surf,
            layout::prompt_b_rect(),
            &self.doc.sys_prompt_b,
            self.doc.focus == FocusField::PromptB,
            COL_EMERALD,
            4,
            p,
        );

        // Active Case Input header + box
        let in_hdr = format!("CASE #{} INPUT — {}", case.id, case.name);
        let in_fit = truncate_to_width(Weight::Bold, 12, &in_hdr, 340);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 200, 199, &in_fit, c(p.text), CENTER_RECT);
        let in_tok_lbl = format!("{}t input", estimate_tokens(&case.input));
        let itw = fonts::text_width(Weight::Regular, 12, &in_tok_lbl);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            650 - itw,
            199,
            &in_tok_lbl,
            c(p.muted),
            CENTER_RECT,
        );
        self.draw_text_box(
            surf,
            layout::case_input_rect(),
            &case.input,
            self.doc.focus == FocusField::CaseInput,
            c(p.accent),
            3,
            p,
        );

        // Side-by-Side Output A vs B Headers
        let oa_hdr = format!(
            "OUTPUT A  [{}]  {}t • {}ms",
            format_tenths(case.eval_a.final_score_tenths),
            case.eval_a.out_tokens,
            case.eval_a.latency_ms
        );
        let oa_fit = truncate_to_width(Weight::Bold, 12, &oa_hdr, 222);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 200, 272, &oa_fit, COL_SKY, CENTER_RECT);

        let ob_hdr = format!(
            "OUTPUT B  [{}]  {}t • {}ms",
            format_tenths(case.eval_b.final_score_tenths),
            case.eval_b.out_tokens,
            case.eval_b.latency_ms
        );
        let ob_fit = truncate_to_width(Weight::Bold, 12, &ob_hdr, 222);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 428, 272, &ob_fit, COL_EMERALD, CENTER_RECT);

        // Word-Level Diff Computation & Rendering
        let diff = self.doc.active_diff();
        self.draw_diff_pane(
            surf,
            layout::output_a_rect(),
            &diff.tokens_a,
            &case.output_a,
            self.doc.focus == FocusField::OutputA,
            COL_SKY,
            p,
        );
        self.draw_diff_pane(
            surf,
            layout::output_b_rect(),
            &diff.tokens_b,
            &case.output_b,
            self.doc.focus == FocusField::OutputB,
            COL_EMERALD,
            p,
        );

        // Diff Legend & Stats Strip (y = 520..546)
        let ly = 526;
        surf.fill_rounded_rect(Rect::from_xywh(200, ly + 2, 10, 10), 3, COL_EMERALD);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 214, ly, &format!("+{} Add", diff.added_count), COL_EMERALD_TXT, CENTER_RECT);

        surf.fill_rounded_rect(Rect::from_xywh(272, ly + 2, 10, 10), 3, COL_AMBER);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 286, ly, &format!("~{} Chg", diff.changed_count), COL_AMBER_TXT, CENTER_RECT);

        surf.fill_rounded_rect(Rect::from_xywh(346, ly + 2, 10, 10), 3, COL_ROSE);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 360, ly, &format!("-{} Del", diff.removed_count), COL_ROSE_TXT, CENTER_RECT);

        let eq_lbl = format!("={} same", diff.equal_count);
        let eq_fit = truncate_to_width(Weight::Regular, 12, &eq_lbl, 165);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 426, ly, &eq_fit, c(p.muted), CENTER_RECT);

        self.draw_pill(
            surf,
            layout::diff_scroll_up_rect(),
            "^",
            false,
            self.doc.diff_scroll > 0,
            self.hover == Some(UiTarget::DiffScrollUp),
            p,
        );
        self.draw_pill(
            surf,
            layout::diff_scroll_down_rect(),
            "v",
            false,
            true,
            self.hover == Some(UiTarget::DiffScrollDown),
            p,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_diff_pane(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        tokens: &[DiffToken],
        raw_text: &str,
        focused: bool,
        accent_border: Color,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 5, c(p.inset));
        surf.draw_rounded_outline(rect, 5, if focused { accent_border } else { c(p.line) });

        let inner_w = (rect.width() - 14).max(20);
        let line_h = 18;
        let max_vis = ((rect.height() - 10) / line_h).max(1) as usize;

        if !self.doc.diff_enabled || focused {
            let disp = if focused {
                format!("{raw_text}_")
            } else {
                String::from(raw_text)
            };
            let lines = wrap_text_lines(Weight::Regular, 12, &disp, inner_w, max_vis + self.doc.diff_scroll);
            let start = self.doc.diff_scroll.min(lines.len().saturating_sub(1));
            for (row, line) in lines.iter().skip(start).take(max_vis).enumerate() {
                let y = rect.top + 6 + (row as i32) * line_h;
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    rect.left + 7,
                    y,
                    line,
                    c(p.text),
                    rect,
                );
            }
            return;
        }

        let visual_lines = wrap_diff_tokens(tokens, inner_w);
        let start = self.doc.diff_scroll.min(visual_lines.len().saturating_sub(1));
        for (row, segs) in visual_lines.iter().skip(start).take(max_vis).enumerate() {
            let y = rect.top + 6 + (row as i32) * line_h;
            let mut x = rect.left + 7;
            for seg in segs {
                match seg.kind {
                    DiffKind::Equal => {
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Regular,
                            12,
                            x,
                            y,
                            &seg.text,
                            c(p.text),
                            rect,
                        );
                    }
                    DiffKind::Added => {
                        let pr = Rect::from_xywh(x, y - 1, seg.width, 16);
                        surf.fill_rounded_rect(pr, 3, COL_EMERALD_BG);
                        surf.draw_rounded_outline(pr, 3, COL_EMERALD);
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Regular,
                            12,
                            x + 3,
                            y,
                            &seg.text,
                            COL_EMERALD_TXT,
                            pr,
                        );
                    }
                    DiffKind::Changed => {
                        let pr = Rect::from_xywh(x, y - 1, seg.width, 16);
                        surf.fill_rounded_rect(pr, 3, COL_AMBER_BG);
                        surf.draw_rounded_outline(pr, 3, COL_AMBER);
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Regular,
                            12,
                            x + 3,
                            y,
                            &seg.text,
                            COL_AMBER_TXT,
                            pr,
                        );
                    }
                    DiffKind::Removed => {
                        let pr = Rect::from_xywh(x, y - 1, seg.width, 16);
                        surf.fill_rounded_rect(pr, 3, COL_ROSE_BG);
                        surf.draw_rounded_outline(pr, 3, COL_ROSE);
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Regular,
                            12,
                            x + 3,
                            y,
                            &seg.text,
                            COL_ROSE_TXT,
                            pr,
                        );
                    }
                }
                x += seg.width + 4;
            }
        }
    }

    fn draw_ab_pass_badge(
        &self,
        surf: &mut SurfaceMut<'_>,
        x: i32,
        y: i32,
        pass_a: Option<bool>,
        pass_b: Option<bool>,
        p: &gui_core::appearance::Palette,
    ) {
        let draw_one = |surf: &mut SurfaceMut<'_>, bx: i32, tag: &str, st: Option<bool>| {
            let r = Rect::from_xywh(bx, y + 2, 28, 18);
            let (bg, fg, lbl) = match st {
                Some(true) => (COL_EMERALD_BG, COL_EMERALD_TXT, format!("{tag}+")),
                Some(false) => (COL_ROSE_BG, COL_ROSE_TXT, format!("{tag}!")),
                None => (c(p.inset), c(p.muted), format!("{tag}-")),
            };
            surf.fill_rounded_rect(r, 3, bg);
            let tw = fonts::text_width(Weight::Bold, 12, &lbl);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                r.left + (r.width() - tw) / 2,
                r.top + 1,
                &lbl,
                fg,
                r,
            );
        };
        draw_one(surf, x, "A", pass_a);
        draw_one(surf, x + 32, "B", pass_b);
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(INSPECTOR_RECT.left, INSPECTOR_RECT.top, INSPECTOR_RECT.left + 1, INSPECTOR_RECT.bottom),
            c(p.line),
        );

        let case = self.doc.active_case();
        let oa = case.eval_a.assertions;
        let ob = case.eval_b.assertions;

        // 1. Assertions Section
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 664, 116, "ASSERTIONS", c(p.muted), INSPECTOR_RECT);
        let ab_sum = format!("A:{}/{} B:{}/{}", oa.passed_count(), oa.total_count(), ob.passed_count(), ob.total_count());
        let sw = fonts::text_width(Weight::Bold, 12, &ab_sum);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            (872 - sw).max(740),
            116,
            &ab_sum,
            c(p.accent),
            INSPECTOR_RECT,
        );

        self.draw_checkbox(
            surf,
            layout::assert_contains_chk_rect(),
            "contains",
            case.assertions.check_contains,
            self.hover == Some(UiTarget::AssertContainsChk),
            p,
        );
        let nr = layout::assert_contains_input_rect();
        let n_foc = self.doc.focus == FocusField::ContainsNeedle;
        surf.fill_rounded_rect(nr, 4, c(p.inset));
        let n_border = if n_foc {
            c(p.accent)
        } else if matches!(ob.contains_pass, Some(false)) || matches!(oa.contains_pass, Some(false)) {
            COL_AMBER
        } else {
            c(p.line)
        };
        surf.draw_rounded_outline(nr, 4, n_border);
        let n_disp = if n_foc {
            format!("{}_", case.assertions.contains_needle)
        } else {
            case.assertions.contains_needle.clone()
        };
        let n_fit = truncate_to_width(Weight::Regular, 12, &n_disp, nr.width() - 8);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, nr.left + 4, nr.top + 3, &n_fit, c(p.text), nr);

        self.draw_checkbox(
            surf,
            layout::assert_json_chk_rect(),
            "json_valid",
            case.assertions.check_json_valid,
            self.hover == Some(UiTarget::AssertJsonChk),
            p,
        );
        self.draw_ab_pass_badge(surf, 810, 160, oa.json_pass, ob.json_pass, p);

        self.draw_checkbox(
            surf,
            layout::assert_maxtok_chk_rect(),
            "max_tokens",
            case.assertions.check_max_tokens,
            self.hover == Some(UiTarget::AssertMaxTokChk),
            p,
        );
        self.draw_pill(
            surf,
            layout::assert_maxtok_dec_rect(),
            "-",
            false,
            case.assertions.max_tokens > 20,
            self.hover == Some(UiTarget::AssertMaxTokDec),
            p,
        );
        let mt_val = format!("{}t", case.assertions.max_tokens);
        let mtw = fonts::text_width(Weight::Bold, 12, &mt_val);
        let mt_col = if matches!(oa.max_tokens_pass, Some(false)) || matches!(ob.max_tokens_pass, Some(false)) {
            COL_AMBER
        } else {
            c(p.text)
        };
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 798 + (46 - mtw) / 2, 189, &mt_val, mt_col, INSPECTOR_RECT);
        self.draw_pill(
            surf,
            layout::assert_maxtok_inc_rect(),
            "+",
            false,
            case.assertions.max_tokens < 500,
            self.hover == Some(UiTarget::AssertMaxTokInc),
            p,
        );

        self.draw_checkbox(
            surf,
            layout::assert_secret_chk_rect(),
            "no_secret_leak",
            case.assertions.check_no_secret_leak,
            self.hover == Some(UiTarget::AssertSecretChk),
            p,
        );
        self.draw_ab_pass_badge(surf, 810, 212, oa.secret_pass, ob.secret_pass, p);

        surf.fill_rect(Rect::from_xywh(664, 239, 208, 1), c(p.line));

        // 2. 4-Axis Rubric Scorer
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 664, 247, "RUBRIC (1-5)", c(p.muted), INSPECTOR_RECT);
        self.draw_pill(
            surf,
            layout::rubric_target_a_rect(),
            "Edit A",
            self.doc.rubric_side == RubricSide::A,
            true,
            self.hover == Some(UiTarget::RubricTargetA),
            p,
        );
        self.draw_pill(
            surf,
            layout::rubric_target_b_rect(),
            "Edit B",
            self.doc.rubric_side == RubricSide::B,
            true,
            self.hover == Some(UiTarget::RubricTargetB),
            p,
        );

        for axis in 0..4 {
            let ry = layout::rubric_row_top(axis);
            let va = case.rubric_a.get(axis);
            let vb = case.rubric_b.get(axis);
            let active_v = if self.doc.rubric_side == RubricSide::A { va } else { vb };

            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                664,
                ry,
                RubricScores::AXES[axis],
                c(p.text),
                INSPECTOR_RECT,
            );
            let score_txt = format!("A:{va} B:{vb}");
            let stw = fonts::text_width(Weight::Regular, 12, &score_txt);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                (812 - stw).max(730),
                ry,
                &score_txt,
                c(p.muted),
                INSPECTOR_RECT,
            );

            // Dual horizontal bars (A = sky, B = emerald)
            let bar_x = 664;
            let bar_w = 144;
            let wa = (bar_w * va as i32) / 5;
            let wb = (bar_w * vb as i32) / 5;
            surf.fill_rect(Rect::from_xywh(bar_x, ry + 17, bar_w, 4), c(p.inset));
            surf.fill_rect(Rect::from_xywh(bar_x, ry + 17, wa, 4), COL_SKY);
            surf.fill_rect(Rect::from_xywh(bar_x, ry + 23, bar_w, 4), c(p.inset));
            surf.fill_rect(Rect::from_xywh(bar_x, ry + 23, wb, 4), COL_EMERALD);

            self.draw_pill(
                surf,
                layout::rubric_dec_rect(axis),
                "-",
                false,
                active_v > 1,
                self.hover == Some(UiTarget::RubricDec(axis)),
                p,
            );
            self.draw_pill(
                surf,
                layout::rubric_inc_rect(axis),
                "+",
                false,
                active_v < 5,
                self.hover == Some(UiTarget::RubricInc(axis)),
                p,
            );
        }

        surf.fill_rect(Rect::from_xywh(664, 401, 208, 1), c(p.line));

        // 3. Winner Override
        let w_hdr = format!("WINNER ({})", case.winner_override.label());
        let w_fit = truncate_to_width(Weight::Bold, 12, &w_hdr, 208);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 664, 405, &w_fit, c(p.muted), INSPECTOR_RECT);
        self.draw_pill(
            surf,
            layout::winner_auto_rect(),
            "Auto",
            case.winner_override == WinnerOverride::Auto,
            true,
            self.hover == Some(UiTarget::WinnerAuto),
            p,
        );
        self.draw_pill(
            surf,
            layout::winner_a_rect(),
            "A",
            case.winner_override == WinnerOverride::ForceA,
            true,
            self.hover == Some(UiTarget::WinnerA),
            p,
        );
        self.draw_pill(
            surf,
            layout::winner_tie_rect(),
            "Tie",
            case.winner_override == WinnerOverride::ForceTie,
            true,
            self.hover == Some(UiTarget::WinnerTie),
            p,
        );
        self.draw_pill(
            surf,
            layout::winner_b_rect(),
            "B",
            case.winner_override == WinnerOverride::ForceB,
            true,
            self.hover == Some(UiTarget::WinnerB),
            p,
        );

        // 4. Token, Latency & 10k-Call Cost Card
        let cr = layout::cost_card_rect();
        surf.fill_rounded_rect(cr, 5, c(p.inset));
        surf.draw_rounded_outline(cr, 5, COL_SKY_DIM);
        let cw = cr.width() - 12;

        let l1 = truncate_to_width(Weight::Bold, 12, &self.doc.model.pricing_summary(), cw);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, cr.left + 6, cr.top + 4, &l1, c(p.accent), cr);

        let l2 = format!("A: {} in / {} out ({}ms)", case.eval_a.in_tokens, case.eval_a.out_tokens, case.eval_a.latency_ms);
        let l2f = truncate_to_width(Weight::Regular, 12, &l2, cw);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, cr.left + 6, cr.top + 21, &l2f, COL_SKY, cr);

        let l3 = format!("B: {} in / {} out ({}ms)", case.eval_b.in_tokens, case.eval_b.out_tokens, case.eval_b.latency_ms);
        let l3f = truncate_to_width(Weight::Regular, 12, &l3, cw);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, cr.left + 6, cr.top + 37, &l3f, COL_EMERALD, cr);

        let l4 = format!(
            "10k: A {} | B {}",
            format_usd_from_micro(case.eval_a.cost_10k_micro),
            format_usd_from_micro(case.eval_b.cost_10k_micro)
        );
        let l4f = truncate_to_width(Weight::Bold, 12, &l4, cw);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, cr.left + 6, cr.top + 54, &l4f, c(p.text), cr);

        let (delta_str, delta_col) = if case.eval_a.cost_10k_micro == case.eval_b.cost_10k_micro {
            (String::from("Delta: $0.00 (equal)"), c(p.muted))
        } else if case.eval_b.cost_10k_micro < case.eval_a.cost_10k_micro {
            let save = case.eval_a.cost_10k_micro - case.eval_b.cost_10k_micro;
            let pct = if case.eval_a.cost_10k_micro > 0 {
                (save * 100 + case.eval_a.cost_10k_micro / 2) / case.eval_a.cost_10k_micro
            } else {
                0
            };
            (format!("B saves {} (-{}%)", format_usd_from_micro(save), pct), COL_EMERALD)
        } else {
            let extra = case.eval_b.cost_10k_micro - case.eval_a.cost_10k_micro;
            let pct = if case.eval_a.cost_10k_micro > 0 {
                (extra * 100 + case.eval_a.cost_10k_micro / 2) / case.eval_a.cost_10k_micro
            } else {
                0
            };
            (format!("B costs +{} (+{}%)", format_usd_from_micro(extra), pct), COL_AMBER)
        };
        let l5f = truncate_to_width(Weight::Regular, 12, &delta_str, cw);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, cr.left + 6, cr.top + 70, &l5f, delta_col, cr);
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1),
            c(p.line),
        );
        let sum = self.doc.summary();
        let line = format!(
            "{}  |  {}  |  Focus: {}  |  Undo:{}/{}  |  {}",
            self.doc.model.name(),
            sum.headline,
            self.doc.focus.label(),
            self.doc.undo_depth(),
            self.doc.redo_depth(),
            self.doc.status
        );
        let fit = truncate_to_width(Weight::Regular, 12, &line, WIN_W - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
            &fit,
            c(p.text),
            STATUS_RECT,
        );
    }
}

pub fn run_main(_args: &[u8]) -> i32 {
    let Ok(mut client) =
        GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
    else {
        return 1;
    };
    let Ok(mut win) = client.create_window(
        WIN_X,
        WIN_Y,
        WIN_W as u32,
        WIN_H as u32,
        WS_VISIBLE,
        0,
        "PromptBench",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees minimal bare-metal 64 KiB user stack usage
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut user_interaction = false;

        for ev in client.drain_events() {
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => return 0,
                UiEvent::CloseRequest(_) => {
                    app.log_exit(&mut client, win.wid, "close_request");
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                    }
                    redraw = true;
                    user_interaction = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let ts = now_ms();
                    let act_id = act.act_id;
                    let arg_len = (act.arg_len as usize).min(act.arg.len());
                    let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                    let pre_tree =
                        semantic::build_semantic_tree_for_dispatch(&app.doc, act.node_id, arg_str);
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("promptbench"),
                    );
                    let mutated = dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let inner_logs =
                        core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    for e in inner_logs.entries() {
                        app.doc.sem_log.record(
                            if e.ts_ms != 0 { e.ts_ms } else { ts },
                            e.node_id,
                            if e.act_id != 0 { e.act_id } else { act_id },
                            e.kind,
                            e.level,
                            e.actor,
                            e.sensitive,
                            e.no_coalesce,
                            &e.verb,
                            &e.target,
                            &e.detail,
                        );
                    }
                    if mutated {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let hit = layout::hit_ui(
                                p.x,
                                p.y,
                                semantic::visible_case_slots(&app.doc),
                            );
                            match hit {
                                Some(target) => {
                                    app.handle_ui_click(target);
                                    redraw = true;
                                    user_interaction = true;
                                }
                                None => {
                                    app.set_focus(FocusField::None);
                                    redraw = true;
                                    user_interaction = true;
                                }
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else {
                            let nh = layout::hit_ui(
                                p.x,
                                p.y,
                                semantic::visible_case_slots(&app.doc),
                            );
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        let ts = now_ms();
                        if CASE_LIST_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.scroll_cases_up();
                            } else if p.wheel < 0 {
                                app.doc.scroll_cases_down();
                            }
                            let off = app.doc.case_scroll;
                            app.doc.sem_log.log_human(
                                ts,
                                NID_CASE_LIST,
                                "wheel.scroll",
                                "Benchmark Cases",
                                &format!("offset={off}"),
                            );
                            redraw = true;
                            user_interaction = true;
                        } else if layout::output_a_rect().contains_point(p.x, p.y)
                            || layout::output_b_rect().contains_point(p.x, p.y)
                        {
                            if p.wheel > 0 {
                                app.doc.scroll_diff_up();
                            } else if p.wheel < 0 {
                                app.doc.scroll_diff_down();
                            }
                            let off = app.doc.diff_scroll;
                            app.doc.sem_log.log_human(
                                ts,
                                NID_OUTPUT_A,
                                "wheel.scroll",
                                "Diff",
                                &format!("offset={off}"),
                            );
                            redraw = true;
                            user_interaction = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, user_interaction);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }
        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);

        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
