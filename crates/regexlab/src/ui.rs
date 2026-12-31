//! RegexLab — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, developer dark-glass aesthetic, color-coded match & group
//! highlights, live replacement preview, ReDoS Step Limit Guard banner, and strict
//! `uitk::fonts::text_width` zero-overflow measurement.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, FieldIme, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::layout::{
    self, UiTarget, CHEAT_CARD_COUNT, LEFT_PANE_RECT, PATTERN_BAR_RECT, PRESET_BAR_RECT,
    QUICK_CHIP_COUNT, RIGHT_PANE_RECT, STATUS_RECT, TOOLBAR_RECT, VISIBLE_EXPLAIN_ROWS,
    VISIBLE_GROUP_ROWS, VISIBLE_MATCH_CHIPS, VISIBLE_REPLACE_LINES, VISIBLE_TEST_CARDS,
    VISIBLE_TEXT_LINES, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{now_ms, FocusField, InspectorTab, RegexDocument};
use crate::presets::{presets, CHEAT_ENTRIES, PRESET_COUNT, QUICK_CHIPS, REDOS_PATTERN};
use crate::regex::{RunStatus, MAX_STEPS};
use crate::semantic::{
    self, NID_APP_CTL, NID_APPLY_REPLACE, NID_CHEAT_BASE, NID_CLEAR, NID_EXPLAIN_DN,
    NID_EXPLAIN_LIST, NID_EXPLAIN_ROW_BASE, NID_EXPLAIN_UP, NID_EXPORT_CSV, NID_EXPORT_MD,
    NID_FLAG_G, NID_GROUP_ROW_BASE, NID_LOAD, NID_MATCH_CHIP_BASE, NID_NEXT_MATCH, NID_PATH_INPUT,
    NID_PATTERN_INPUT, NID_PRESET_BASE, NID_PREV_MATCH, NID_QUICK_CHIP_BASE, NID_REDO,
    NID_REDOS_DEMO, NID_REPLACE_INPUT, NID_RESET, NID_RESET_TESTS, NID_RUN_TESTS, NID_SAVE,
    NID_TAB_BASE, NID_TEST_EXPECT_BASE, NID_TEST_INPUT_BASE, NID_TEST_LOAD_BASE, NID_TEST_TEXT,
    NID_TEXT_SCROLL_DN, NID_TEXT_SCROLL_UP, NID_UNDO,
};

// High-contrast developer dark-glass syntax & capture group palette
const COL_SKY: Color = Color::rgb(56, 189, 248);
const COL_SKY_BG: Color = Color::rgb(17, 52, 76);
const COL_EMERALD: Color = Color::rgb(52, 211, 153);
const COL_EMERALD_BG: Color = Color::rgb(16, 56, 46);
const COL_AMBER: Color = Color::rgb(251, 191, 36);
const COL_AMBER_BG: Color = Color::rgb(64, 48, 16);
const COL_VIOLET: Color = Color::rgb(167, 139, 250);
const COL_VIOLET_BG: Color = Color::rgb(46, 33, 82);
const COL_ROSE: Color = Color::rgb(251, 113, 133);
const COL_ROSE_BG: Color = Color::rgb(74, 24, 38);
const COL_TEAL: Color = Color::rgb(45, 212, 191);
const COL_TEAL_BG: Color = Color::rgb(16, 54, 54);

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn blend(a: Color, b: Color, num: i32, den: i32) -> Color {
    if den <= 0 {
        return a;
    }
    let t = num.clamp(0, den);
    let mix = |x: u8, y: u8| -> u8 {
        ((x as i32) + (((y as i32) - (x as i32)) * t) / den).clamp(0, 255) as u8
    };
    Color::rgb(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}

#[inline]
fn group_color(g: usize) -> Color {
    match g % 6 {
        0 => COL_SKY,
        1 => COL_EMERALD,
        2 => COL_AMBER,
        3 => COL_VIOLET,
        4 => COL_ROSE,
        _ => COL_TEAL,
    }
}

#[inline]
fn group_bg(g: usize) -> Color {
    match g % 6 {
        0 => COL_SKY_BG,
        1 => COL_EMERALD_BG,
        2 => COL_AMBER_BG,
        3 => COL_VIOLET_BG,
        4 => COL_ROSE_BG,
        _ => COL_TEAL_BG,
    }
}

/// Measure UTF-8 text with `uitk::fonts::text_width` and truncate cleanly with `...`
/// so text NEVER overflows or clips its container.
fn fit_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let budget = max_w - ell_w;
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

/// Fit trailing portion of a long editable input field so cursor/end remains visible.
fn fit_text_tail(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let prefix = "..";
    let pw = fonts::text_width(weight, px, prefix);
    if pw >= max_w {
        return String::new();
    }
    let budget = max_w - pw;
    let chars: Vec<char> = text.chars().collect();
    let mut start = chars.len();
    let mut tail = String::new();
    while start > 0 {
        start -= 1;
        let cand: String = chars[start..].iter().collect();
        if fonts::text_width(weight, px, &cand) > budget {
            break;
        }
        tail = cand;
    }
    let mut out = String::from(prefix);
    out.push_str(&tail);
    out
}

pub struct App {
    doc: RegexDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    ime: FieldIme,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: RegexDocument::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            ime: FieldIme::default(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn flush_ime(&mut self) {
        match self.doc.focus {
            FocusField::Pattern => {
                let before = self.doc.pattern.len();
                self.ime.flush(&mut self.doc.pattern);
                if self.doc.pattern.len() != before {
                    self.doc.recompute();
                    self.doc.update_status_summary();
                }
            }
            FocusField::TestText => {
                let before = self.doc.test_text.len();
                self.ime.flush(&mut self.doc.test_text);
                if self.doc.test_text.len() != before {
                    self.doc.recompute();
                    self.doc.update_status_summary();
                }
            }
            FocusField::Replace => {
                let before = self.doc.replacement.len();
                self.ime.flush(&mut self.doc.replacement);
                if self.doc.replacement.len() != before {
                    self.doc.recompute();
                }
            }
            FocusField::FilePath => {
                self.ime.flush(&mut self.doc.file_path);
            }
            FocusField::TestCase(i) => {
                if let Some(tc) = self.doc.tests.get_mut(i) {
                    let before = tc.input.len();
                    self.ime.flush(&mut tc.input);
                    if tc.input.len() != before {
                        self.doc.recompute();
                    }
                }
            }
            FocusField::None => {
                let mut sink = String::new();
                self.ime.flush(&mut sink);
            }
        }
    }

    fn set_focus(&mut self, next: FocusField) {
        if self.doc.focus != next {
            self.flush_ime();
            self.doc.focus = next;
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
            "regexlab",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, self.doc.active_tab) {
            Some(
                UiTarget::PathInput
                | UiTarget::PatternInput
                | UiTarget::TestTextEditor
                | UiTarget::ReplaceInput
                | UiTarget::TestInput(_),
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn handle_ui_click(&mut self, target: UiTarget, click_y: i32) {
        let ts = now_ms();
        match target {
            UiTarget::PathInput => {
                self.set_focus(FocusField::FilePath);
                self.doc.status = String::from("Edit .regex.json path — Enter to load");
                self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "focus", "Project File Path", "editing");
                return;
            }
            UiTarget::PatternInput => {
                self.set_focus(FocusField::Pattern);
                self.doc.status = String::from("Editing pattern — live matching & AST explain");
                self.doc.sem_log.log_human(ts, NID_PATTERN_INPUT, "focus", "Pattern", "editing");
                return;
            }
            UiTarget::TestTextEditor => {
                self.set_focus(FocusField::TestText);
                // If click landed on a line containing a match, select that match too
                let r = layout::test_text_rect();
                let rel_y = (click_y - (r.top + 6)).max(0);
                let clicked_line = self.doc.text_scroll + (rel_y / 21) as usize + 1;
                if let Some(mi) = self
                    .doc
                    .matches
                    .iter()
                    .position(|m| m.line == clicked_line)
                {
                    self.doc.select_match(mi);
                    self.doc.sem_log.log_human(ts, NID_TEST_TEXT, "match.select", "Test Text", &format!("#{}", mi + 1));
                } else {
                    self.doc.status = String::from("Editing multi-line test text (Enter adds newline)");
                    self.doc.sem_log.log_human(ts, NID_TEST_TEXT, "focus", "Test Text", "editing");
                }
                return;
            }
            UiTarget::ReplaceInput => {
                self.set_focus(FocusField::Replace);
                self.doc.status = String::from("Edit replacement template ($0..$9, $$)");
                self.doc.sem_log.log_human(ts, NID_REPLACE_INPUT, "focus", "Replacement", "editing");
                return;
            }
            UiTarget::TestInput(i) => {
                self.set_focus(FocusField::TestCase(i));
                self.doc.status = format!("Editing Unit Test #{} input string", i + 1);
                self.doc.sem_log.log_human(ts, NID_TEST_INPUT_BASE + i as u32, "focus", &format!("Test #{}", i + 1), "editing");
                return;
            }
            _ => {
                self.set_focus(FocusField::None);
            }
        }

        match target {
            UiTarget::SaveProj => {
                if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                } else {
                    let p = self.doc.file_path.clone();
                    self.doc.sem_log.log_human(ts, NID_SAVE, "save", "project", &p);
                }
            }
            UiTarget::LoadProj => {
                if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                } else {
                    let p = self.doc.file_path.clone();
                    self.doc.sem_log.log_human(ts, NID_LOAD, "load", "project", &p);
                }
            }
            UiTarget::ExportCsv => {
                if let Err(e) = self.doc.export_csv_to_fs(&mut self.fs) {
                    self.doc.status = format!("CSV export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_CSV, "export.csv", "regex_matches.csv", "ok");
                }
            }
            UiTarget::ExportMd => {
                if let Err(e) = self.doc.export_markdown_to_fs(&mut self.fs) {
                    self.doc.status = format!("MD export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_MD, "export.md", "regex_report.md", "ok");
                }
            }
            UiTarget::Undo => {
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "history", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "history", &st);
            }
            UiTarget::PrevMatch => {
                self.doc.prev_match();
                self.doc.sem_log.log_human(ts, NID_PREV_MATCH, "match.prev", "matches", &format!("#{}", self.doc.selected_match + 1));
            }
            UiTarget::NextMatch => {
                self.doc.next_match();
                self.doc.sem_log.log_human(ts, NID_NEXT_MATCH, "match.next", "matches", &format!("#{}", self.doc.selected_match + 1));
            }
            UiTarget::RedosDemo => {
                self.doc.load_redos_demo();
                self.doc.sem_log.log_human(ts, NID_REDOS_DEMO, "redos", "guard", &format!("{} steps", self.doc.steps));
            }
            UiTarget::ResetPreset => {
                self.doc.reset_current_preset();
                self.doc.sem_log.log_human(ts, NID_RESET, "reset", "preset", "ok");
            }
            UiTarget::ClearAll => {
                self.doc.clear_workspace();
                self.doc.sem_log.log_human(ts, NID_CLEAR, "clear", "workspace", "cleared");
            }
            UiTarget::Preset(i) => {
                self.doc.load_preset(i);
                let nm = self.doc.preset_name.clone();
                self.doc.sem_log.log_human(ts, NID_PRESET_BASE + i as u32, "preset", &nm, &format!("idx={i}"));
            }
            UiTarget::Flag(i) => {
                self.doc.toggle_flag(i);
                let fs_s = self.doc.flags.as_str();
                self.doc.sem_log.log_human(ts, NID_FLAG_G + i as u32, "flag.toggle", "flags", &fs_s);
            }
            UiTarget::TextScrollUp => {
                self.doc.scroll_text(-2);
                self.doc.sem_log.log_human(ts, NID_TEXT_SCROLL_UP, "scroll", "Test Text", &format!("line={}", self.doc.text_scroll));
            }
            UiTarget::TextScrollDn => {
                self.doc.scroll_text(2);
                self.doc.sem_log.log_human(ts, NID_TEXT_SCROLL_DN, "scroll", "Test Text", &format!("line={}", self.doc.text_scroll));
            }
            UiTarget::ApplyReplace => {
                self.doc.apply_replacement_to_text();
                self.doc.sem_log.log_human(ts, NID_APPLY_REPLACE, "replace.apply", "editor", "applied");
            }
            UiTarget::Tab(i) => {
                self.doc.active_tab = InspectorTab::from_index(i);
                self.doc.status = format!("Inspector tab: {}", self.doc.active_tab.label());
                self.doc.sem_log.log_human(ts, NID_TAB_BASE + i as u32, "tab", "inspector", self.doc.active_tab.label());
            }
            UiTarget::MatchChip(i) => {
                let mi = self.doc.match_chip_offset() + i;
                if mi < self.doc.matches.len() {
                    self.doc.select_match(mi);
                    self.doc.sem_log.log_human(ts, NID_MATCH_CHIP_BASE + i as u32, "match.select", "matches", &format!("#{}", mi + 1));
                }
            }
            UiTarget::GroupRow(g) => {
                self.doc.select_group(g);
                self.doc.sem_log.log_human(ts, NID_GROUP_ROW_BASE + g as u32, "group.select", "captures", &format!("${g}"));
            }
            UiTarget::QuickChip(i) => {
                self.doc.insert_quick_chip(i);
                self.doc.sem_log.log_human(ts, NID_QUICK_CHIP_BASE + i as u32, "chip.insert", "pattern", QUICK_CHIPS[i].0);
            }
            UiTarget::ExplainUp => {
                self.doc.scroll_explain(-3);
                self.doc.sem_log.log_human(ts, NID_EXPLAIN_UP, "scroll", "AST", &format!("row={}", self.doc.explain_scroll));
            }
            UiTarget::ExplainDn => {
                self.doc.scroll_explain(3);
                self.doc.sem_log.log_human(ts, NID_EXPLAIN_DN, "scroll", "AST", &format!("row={}", self.doc.explain_scroll));
            }
            UiTarget::ExplainRow(r) => {
                let idx = self.doc.explain_scroll + r;
                if let Some(st) = self.doc.explain_steps.get(idx) {
                    let tok = st.token.clone();
                    self.doc.selected_explain = idx;
                    self.doc.status = format!("AST `{}` -> {}", st.token, st.summary);
                    self.doc.sem_log.log_human(ts, NID_EXPLAIN_ROW_BASE + r as u32, "explain.select", &tok, &format!("idx={idx}"));
                }
            }
            UiTarget::RunTests => {
                self.doc.run_all_tests();
                self.doc.sem_log.log_human(ts, NID_RUN_TESTS, "test.run", "tests", &format!("{}/{}", self.doc.tests_passed(), self.doc.tests.len()));
            }
            UiTarget::ResetTests => {
                self.doc.reset_tests_from_preset();
                self.doc.sem_log.log_human(ts, NID_RESET_TESTS, "test.reset", "tests", "reset");
            }
            UiTarget::TestExpect(i) => {
                self.doc.toggle_test_expect(i);
                self.doc.sem_log.log_human(ts, NID_TEST_EXPECT_BASE + i as u32, "test.expect", &format!("Test #{}", i + 1), "toggle");
            }
            UiTarget::TestLoad(i) => {
                self.doc.load_test_into_editor(i);
                self.doc.sem_log.log_human(ts, NID_TEST_LOAD_BASE + i as u32, "test.load", &format!("Test #{}", i + 1), "loaded");
            }
            UiTarget::CheatCard(i) => {
                self.doc.insert_cheat_entry(i);
                self.doc.sem_log.log_human(ts, NID_CHEAT_BASE + i as u32, "cheat.insert", "pattern", CHEAT_ENTRIES[i].token);
            }
            UiTarget::PathInput
            | UiTarget::PatternInput
            | UiTarget::TestTextEditor
            | UiTarget::ReplaceInput
            | UiTarget::TestInput(_) => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        self.flush_ime();
                        let ok = if shift {
                            self.doc.redo()
                        } else {
                            self.doc.undo()
                        };
                        if ok {
                            let st = self.doc.status.clone();
                            self.doc.sem_log.log_human(
                                ts,
                                if shift { NID_REDO } else { NID_UNDO },
                                if shift { "key.redo" } else { "key.undo" },
                                "history",
                                &st,
                            );
                        }
                        return ok;
                    }
                    b'y' => {
                        self.flush_ime();
                        let ok = self.doc.redo();
                        if ok {
                            let st = self.doc.status.clone();
                            self.doc.sem_log.log_human(ts, NID_REDO, "key.redo", "history", &st);
                        }
                        return ok;
                    }
                    b's' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        } else {
                            let p = self.doc.file_path.clone();
                            self.doc.sem_log.log_human(ts, NID_SAVE, "key.save", "project", &p);
                        }
                        return true;
                    }
                    b'o' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                            self.doc.status = format!("Load failed: {e}");
                        } else {
                            let p = self.doc.file_path.clone();
                            self.doc.sem_log.log_human(ts, NID_LOAD, "key.load", "project", &p);
                        }
                        return true;
                    }
                    b'e' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.export_csv_to_fs(&mut self.fs) {
                            self.doc.status = format!("CSV export failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_EXPORT_CSV, "key.export_csv", "regex_matches.csv", "ok");
                        }
                        return true;
                    }
                    b'm' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.export_markdown_to_fs(&mut self.fs) {
                            self.doc.status = format!("MD export failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_EXPORT_MD, "key.export_md", "regex_report.md", "ok");
                        }
                        return true;
                    }
                    b'n' => {
                        self.doc.next_match();
                        self.doc.sem_log.log_human(ts, NID_NEXT_MATCH, "key.next_match", "matches", &format!("#{}", self.doc.selected_match + 1));
                        return true;
                    }
                    b'p' => {
                        self.doc.prev_match();
                        self.doc.sem_log.log_human(ts, NID_PREV_MATCH, "key.prev_match", "matches", &format!("#{}", self.doc.selected_match + 1));
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        if vk == VK_TAB {
            let next = match self.doc.focus {
                FocusField::Pattern => FocusField::TestText,
                FocusField::TestText => FocusField::Replace,
                FocusField::Replace => FocusField::FilePath,
                _ => FocusField::Pattern,
            };
            self.set_focus(next);
            return true;
        }

        if vk == VK_ESCAPE {
            self.set_focus(FocusField::None);
            return true;
        }

        match self.doc.focus {
            FocusField::Pattern => {
                self.ime.sync(&mut self.doc.pattern, input);
                match vk {
                    VK_RETURN => {
                        self.doc.next_match();
                        true
                    }
                    VK_BACK => {
                        let snap = self.doc.capture_snapshot();
                        let before = self.doc.pattern.len();
                        self.ime.backspace(&mut self.doc.pattern);
                        if self.doc.pattern.len() != before {
                            self.doc.commit_snapshot(snap);
                            self.doc.recompute();
                            self.doc.update_status_summary();
                        }
                        true
                    }
                    _ => {
                        let snap = self.doc.capture_snapshot();
                        if let Some(true) = self.ime.key(&mut self.doc.pattern, vk, mods, 256) {
                            self.doc.commit_snapshot(snap);
                            self.doc.recompute();
                            self.doc.update_status_summary();
                            true
                        } else {
                            false
                        }
                    }
                }
            }
            FocusField::TestText => {
                self.ime.sync(&mut self.doc.test_text, input);
                match vk {
                    VK_RETURN => {
                        self.flush_ime();
                        self.doc.push_undo();
                        if self.doc.test_text.len() < 4096 {
                            self.doc.test_text.push('\n');
                        }
                        self.doc.recompute();
                        self.doc.update_status_summary();
                        true
                    }
                    VK_BACK => {
                        let snap = self.doc.capture_snapshot();
                        let before = self.doc.test_text.len();
                        self.ime.backspace(&mut self.doc.test_text);
                        if self.doc.test_text.len() != before {
                            self.doc.commit_snapshot(snap);
                            self.doc.recompute();
                            self.doc.update_status_summary();
                        }
                        true
                    }
                    VK_UP => self.doc.scroll_text(-1),
                    VK_DOWN => self.doc.scroll_text(1),
                    _ => {
                        let snap = self.doc.capture_snapshot();
                        if let Some(true) = self.ime.key(&mut self.doc.test_text, vk, mods, 4096) {
                            self.doc.commit_snapshot(snap);
                            self.doc.recompute();
                            self.doc.update_status_summary();
                            true
                        } else {
                            false
                        }
                    }
                }
            }
            FocusField::Replace => {
                self.ime.sync(&mut self.doc.replacement, input);
                match vk {
                    VK_RETURN => {
                        self.set_focus(FocusField::None);
                        true
                    }
                    VK_BACK => {
                        let snap = self.doc.capture_snapshot();
                        let before = self.doc.replacement.len();
                        self.ime.backspace(&mut self.doc.replacement);
                        if self.doc.replacement.len() != before {
                            self.doc.commit_snapshot(snap);
                            self.doc.recompute();
                        }
                        true
                    }
                    _ => {
                        let snap = self.doc.capture_snapshot();
                        if let Some(true) = self.ime.key(&mut self.doc.replacement, vk, mods, 160) {
                            self.doc.commit_snapshot(snap);
                            self.doc.recompute();
                            true
                        } else {
                            false
                        }
                    }
                }
            }
            FocusField::FilePath => {
                self.ime.sync(&mut self.doc.file_path, input);
                match vk {
                    VK_RETURN => {
                        self.flush_ime();
                        if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                            self.doc.status = format!("Load failed: {e}");
                        }
                        self.doc.focus = FocusField::None;
                        true
                    }
                    VK_BACK => {
                        self.ime.backspace(&mut self.doc.file_path);
                        true
                    }
                    _ => self.ime.key(&mut self.doc.file_path, vk, mods, 128) == Some(true),
                }
            }
            FocusField::TestCase(i) => {
                if i >= self.doc.tests.len() {
                    return false;
                }
                self.ime.sync(&mut self.doc.tests[i].input, input);
                match vk {
                    VK_RETURN => {
                        self.set_focus(FocusField::None);
                        true
                    }
                    VK_BACK => {
                        let snap = self.doc.capture_snapshot();
                        let before = self.doc.tests[i].input.len();
                        self.ime.backspace(&mut self.doc.tests[i].input);
                        if self.doc.tests[i].input.len() != before {
                            self.doc.commit_snapshot(snap);
                            self.doc.recompute();
                        }
                        true
                    }
                    _ => {
                        let snap = self.doc.capture_snapshot();
                        if let Some(true) =
                            self.ime.key(&mut self.doc.tests[i].input, vk, mods, 160)
                        {
                            self.doc.commit_snapshot(snap);
                            self.doc.recompute();
                            true
                        } else {
                            false
                        }
                    }
                }
            }
            FocusField::None => match vk {
                VK_UP => {
                    self.doc.prev_match();
                    true
                }
                VK_DOWN => {
                    self.doc.next_match();
                    true
                }
                _ => false,
            },
        }
    }

    // ========================================================================
    // Drawing Helpers (Pure Integer, Zero-Overflow via `uitk::fonts::text_width`)
    // ========================================================================

    fn draw_pill_btn(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        rect: Rect,
        label: &str,
        target: UiTarget,
        active: bool,
        enabled: bool,
        accent_override: Option<Color>,
    ) {
        let hovered = self.hover == Some(target);
        let accent = accent_override.unwrap_or_else(|| c(p.accent));
        let bg = if !enabled {
            c(p.inset)
        } else if active {
            blend(c(p.inset), accent, 1, 3)
        } else if hovered {
            blend(c(p.raised), accent, 1, 5)
        } else {
            c(p.raised)
        };
        let border = if active {
            accent
        } else if hovered && enabled {
            blend(c(p.line), accent, 2, 3)
        } else {
            c(p.line)
        };
        let fg = if !enabled {
            c(p.muted)
        } else if active {
            accent
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);

        let weight = if active { Weight::Bold } else { Weight::Regular };
        let px: u16 = 11;
        let max_w = (rect.width() - 8).max(4);
        let safe = fit_text_ellipsis(weight, px, label, max_w);
        let tw = fonts::text_width(weight, px, &safe);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + ((rect.height() - 12) / 2).max(2);
        fonts::draw_text(surf, &self.font, weight, px, tx, ty, &safe, fg, rect);
    }

    fn draw_input_box(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        rect: Rect,
        text: &str,
        placeholder: &str,
        focused: bool,
        error_border: bool,
        px: u16,
    ) {
        let bg = if focused {
            blend(c(p.inset), c(p.accent), 1, 16)
        } else {
            c(p.inset)
        };
        let border = if error_border {
            COL_ROSE
        } else if focused {
            c(p.accent)
        } else {
            c(p.line)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);

        let inner = Rect::from_xywh(
            rect.left + 6,
            rect.top + 2,
            (rect.width() - 12).max(4),
            (rect.height() - 4).max(4),
        );
        let (display, fg) = if text.is_empty() && !focused {
            (fit_text_ellipsis(Weight::Regular, px, placeholder, inner.width()), c(p.muted))
        } else {
            let shown = fit_text_tail(Weight::Regular, px, text, inner.width() - 4);
            (shown, c(p.text))
        };
        let ty = rect.top + ((rect.height() - (px as i32 + 2)) / 2).max(2);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            px,
            inner.left,
            ty,
            &display,
            fg,
            inner,
        );
        if focused {
            let cw = fonts::text_width(Weight::Regular, px, &display);
            let cx = (inner.left + cw + 1).min(inner.right - 2);
            surf.fill_rect(
                Rect::from_xywh(cx, rect.top + 5, 2, (rect.height() - 10).max(6)),
                c(p.accent),
            );
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_input_box(
            surf,
            p,
            layout::path_input_rect(),
            &self.doc.file_path,
            "/home/regexlab.regex.json",
            self.doc.focus == FocusField::FilePath,
            false,
            11,
        );
        self.draw_pill_btn(surf, p, layout::save_rect(), "Save", UiTarget::SaveProj, false, true, None);
        self.draw_pill_btn(surf, p, layout::load_rect(), "Load", UiTarget::LoadProj, false, true, None);

        surf.fill_rect(Rect::from_xywh(295, 40, 1, 20), c(p.line));
        self.draw_pill_btn(
            surf,
            p,
            layout::export_csv_rect(),
            "CSV",
            UiTarget::ExportCsv,
            false,
            true,
            Some(COL_EMERALD),
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::export_md_rect(),
            "Report MD",
            UiTarget::ExportMd,
            false,
            true,
            Some(COL_EMERALD),
        );

        surf.fill_rect(Rect::from_xywh(431, 40, 1, 20), c(p.line));
        self.draw_pill_btn(
            surf,
            p,
            layout::undo_rect(),
            "Undo",
            UiTarget::Undo,
            false,
            self.doc.can_undo(),
            None,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::redo_rect(),
            "Redo",
            UiTarget::Redo,
            false,
            self.doc.can_redo(),
            None,
        );

        surf.fill_rect(Rect::from_xywh(543, 40, 1, 20), c(p.line));
        let has_m = !self.doc.matches.is_empty();
        self.draw_pill_btn(surf, p, layout::prev_match_rect(), "< Prev", UiTarget::PrevMatch, false, has_m, None);
        self.draw_pill_btn(surf, p, layout::next_match_rect(), "Next >", UiTarget::NextMatch, false, has_m, None);

        let redos_active = self.doc.run_status == RunStatus::StepLimitExceeded;
        self.draw_pill_btn(
            surf,
            p,
            layout::redos_demo_rect(),
            "ReDoS Test",
            UiTarget::RedosDemo,
            redos_active,
            true,
            Some(COL_ROSE),
        );
        self.draw_pill_btn(surf, p, layout::reset_rect(), "Reset", UiTarget::ResetPreset, false, true, None);
        self.draw_pill_btn(surf, p, layout::clear_rect(), "Clear", UiTarget::ClearAll, false, true, None);
    }

    fn draw_preset_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(PRESET_BAR_RECT, blend(c(p.surface), c(p.bar), 1, 2));
        surf.fill_rect(
            Rect::new(0, PRESET_BAR_RECT.bottom - 1, WIN_W, PRESET_BAR_RECT.bottom),
            c(p.line),
        );

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            10,
            77,
            "Presets:",
            c(p.muted),
            Rect::from_xywh(8, 71, 54, 24),
        );

        let all = presets();
        for i in 0..PRESET_COUNT {
            self.draw_pill_btn(
                surf,
                p,
                layout::preset_rect(i),
                all[i].short_name,
                UiTarget::Preset(i),
                self.doc.preset_idx == Some(i),
                true,
                Some(COL_SKY),
            );
        }

        // Live telemetry pills: Match Count, Step Counter, Unit Tests PASS
        let mr = layout::stat_matches_rect();
        let (m_bg, m_fg, m_txt) = if self.doc.compile_error.is_some() {
            (COL_ROSE_BG, COL_ROSE, String::from("Syntax Err"))
        } else if !self.doc.matches.is_empty() {
            (COL_SKY_BG, COL_SKY, format!("{} matches", self.doc.matches.len()))
        } else {
            (c(p.inset), c(p.muted), String::from("0 matches"))
        };
        surf.fill_rounded_rect(mr, 5, m_bg);
        surf.draw_rounded_outline(mr, 5, m_fg);
        let ms = fit_text_ellipsis(Weight::Bold, 11, &m_txt, mr.width() - 8);
        let mw = fonts::text_width(Weight::Bold, 11, &ms);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            mr.left + ((mr.width() - mw) / 2).max(4),
            mr.top + 6,
            &ms,
            m_fg,
            mr,
        );

        let sr = layout::stat_steps_rect();
        let (s_bg, s_fg, s_txt) = if self.doc.run_status == RunStatus::StepLimitExceeded {
            (COL_ROSE_BG, COL_ROSE, format!("LIMIT {}k", MAX_STEPS / 1000))
        } else {
            (COL_VIOLET_BG, COL_VIOLET, format!("{} steps", self.doc.steps))
        };
        surf.fill_rounded_rect(sr, 5, s_bg);
        surf.draw_rounded_outline(sr, 5, s_fg);
        let ss = fit_text_ellipsis(Weight::Bold, 11, &s_txt, sr.width() - 8);
        let sw = fonts::text_width(Weight::Bold, 11, &ss);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            sr.left + ((sr.width() - sw) / 2).max(4),
            sr.top + 6,
            &ss,
            s_fg,
            sr,
        );

        let tr = layout::stat_tests_rect();
        let passed = self.doc.tests_passed();
        let total = self.doc.tests.len();
        let all_ok = total > 0 && passed == total;
        let (t_bg, t_fg) = if all_ok {
            (COL_EMERALD_BG, COL_EMERALD)
        } else {
            (COL_ROSE_BG, COL_ROSE)
        };
        let t_txt = format!("{passed}/{total} PASS");
        surf.fill_rounded_rect(tr, 5, t_bg);
        surf.draw_rounded_outline(tr, 5, t_fg);
        let ts = fit_text_ellipsis(Weight::Bold, 11, &t_txt, tr.width() - 6);
        let tw = fonts::text_width(Weight::Bold, 11, &ts);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            tr.left + ((tr.width() - tw) / 2).max(3),
            tr.top + 6,
            &ts,
            t_fg,
            tr,
        );
    }

    fn draw_pattern_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(PATTERN_BAR_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(0, PATTERN_BAR_RECT.bottom - 1, WIN_W, PATTERN_BAR_RECT.bottom),
            c(p.line),
        );

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            14,
            10,
            108,
            "/",
            COL_AMBER,
            Rect::from_xywh(6, 102, 16, 26),
        );
        self.draw_input_box(
            surf,
            p,
            layout::pattern_input_rect(),
            &self.doc.pattern,
            "Enter regular expression pattern...",
            self.doc.focus == FocusField::Pattern,
            self.doc.compile_error.is_some(),
            12,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            14,
            680,
            108,
            "/",
            COL_AMBER,
            Rect::from_xywh(676, 102, 16, 26),
        );

        let flags = [
            ("g", self.doc.flags.global),
            ("i", self.doc.flags.ignore_case),
            ("m", self.doc.flags.multiline),
            ("s", self.doc.flags.dot_all),
        ];
        for (i, &(lbl, on)) in flags.iter().enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::flag_rect(i),
                lbl,
                UiTarget::Flag(i),
                on,
                true,
                Some(COL_AMBER),
            );
        }
    }

    fn draw_left_workbench(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LEFT_PANE_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(LEFT_PANE_RECT.right - 1, LEFT_PANE_RECT.top, LEFT_PANE_RECT.right, LEFT_PANE_RECT.bottom),
            c(p.line),
        );

        // 1. Test Text Header
        let hdr_text = format!(
            "TEST STRING  ({} lines, click line to focus/inspect)",
            self.doc.test_text.split('\n').count()
        );
        let hdr_safe = fit_text_ellipsis(Weight::Bold, 11, &hdr_text, 382);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            10,
            141,
            &hdr_safe,
            c(p.muted),
            Rect::from_xywh(8, 136, 386, 22),
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::text_scroll_up_rect(),
            "Up",
            UiTarget::TextScrollUp,
            false,
            self.doc.text_scroll > 0,
            None,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::text_scroll_dn_rect(),
            "Down",
            UiTarget::TextScrollDn,
            false,
            true,
            None,
        );

        // 2. Multi-Line Highlighted Test Text Editor
        let editor = layout::test_text_rect();
        let focused = self.doc.focus == FocusField::TestText;
        surf.fill_rounded_rect(editor, 6, c(p.inset));
        surf.draw_rounded_outline(
            editor,
            6,
            if self.doc.run_status == RunStatus::StepLimitExceeded {
                COL_ROSE
            } else if focused {
                c(p.accent)
            } else {
                c(p.line)
            },
        );

        // Gutter background
        let gutter_w = 28;
        surf.fill_rect(
            Rect::from_xywh(editor.left + 1, editor.top + 1, gutter_w, editor.height() - 2),
            blend(c(p.inset), c(p.bar), 1, 2),
        );
        surf.fill_rect(
            Rect::from_xywh(editor.left + gutter_w + 1, editor.top + 1, 1, editor.height() - 2),
            c(p.line),
        );

        // Collect line byte offsets
        let raw = self.doc.test_text.as_str();
        let mut lines_meta: Vec<(usize, usize, &str)> = Vec::new();
        let mut line_start = 0usize;
        for part in raw.split('\n') {
            let line_end = line_start + part.len();
            lines_meta.push((line_start, line_end, part));
            line_start = line_end + 1;
        }

        let content_x = editor.left + gutter_w + 8;
        let content_w = (editor.right - content_x - 8).max(40);
        let row_h = 21;
        let px: u16 = 12;

        for vis in 0..VISIBLE_TEXT_LINES {
            let li = self.doc.text_scroll + vis;
            let Some(&(b_start, b_end, line_str)) = lines_meta.get(li) else {
                break;
            };
            let ry = editor.top + 6 + (vis as i32) * row_h;
            let row_clip = Rect::from_xywh(content_x - 2, ry - 2, content_w + 4, row_h);

            // Line number
            let ln_str = format!("{}", li + 1);
            let lnw = fonts::text_width(Weight::Regular, 10, &ln_str);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                10,
                editor.left + gutter_w - lnw - 4,
                ry + 3,
                &ln_str,
                c(p.muted),
                Rect::from_xywh(editor.left + 2, ry, gutter_w - 4, row_h),
            );

            // Truncate display line safely to content_w
            let display_line = fit_text_ellipsis(Weight::Regular, px, line_str, content_w);

            // Paint match highlight pills & capture group underlines for matches intersecting this line
            for (mi, m) in self.doc.matches.iter().enumerate() {
                if m.byte_end <= b_start || m.byte_start >= b_end {
                    continue;
                }
                let local_s = m.byte_start.saturating_sub(b_start).min(line_str.len());
                let local_e = m.byte_end.saturating_sub(b_start).min(line_str.len());
                if local_e <= local_s || !line_str.is_char_boundary(local_s) || !line_str.is_char_boundary(local_e) {
                    continue;
                }
                let x1 = content_x + fonts::text_width(Weight::Regular, px, &line_str[..local_s]);
                let x2 = content_x + fonts::text_width(Weight::Regular, px, &line_str[..local_e]);
                let cx1 = x1.clamp(content_x, content_x + content_w);
                let cx2 = x2.clamp(content_x, content_x + content_w);
                if cx2 > cx1 {
                    let is_sel = mi == self.doc.selected_match;
                    let pill = Rect::new(cx1 - 1, ry - 1, cx2 + 1, ry + 16);
                    let fill = if is_sel {
                        blend(COL_SKY_BG, COL_SKY, 1, 3)
                    } else {
                        group_bg(mi % 2 * 3)
                    };
                    surf.fill_rounded_rect(pill, 3, fill);
                    if is_sel {
                        surf.draw_rounded_outline(pill, 3, COL_SKY);
                    }
                }

                // Draw crisp 2px color-coded capture group underlines ($1..$N) inside this match
                for g in 1..m.groups.len() {
                    if let Some(ref sp) = m.groups[g] {
                        if sp.byte_end <= b_start || sp.byte_start >= b_end {
                            continue;
                        }
                        let gs = sp.byte_start.saturating_sub(b_start).min(line_str.len());
                        let ge = sp.byte_end.saturating_sub(b_start).min(line_str.len());
                        if ge > gs && line_str.is_char_boundary(gs) && line_str.is_char_boundary(ge) {
                            let gx1 = (content_x + fonts::text_width(Weight::Regular, px, &line_str[..gs]))
                                .clamp(content_x, content_x + content_w);
                            let gx2 = (content_x + fonts::text_width(Weight::Regular, px, &line_str[..ge]))
                                .clamp(content_x, content_x + content_w);
                            if gx2 > gx1 {
                                surf.fill_rect(
                                    Rect::new(gx1, ry + 15, gx2, ry + 17),
                                    group_color(g),
                                );
                            }
                        }
                    }
                }
            }

            // Draw the line text itself on top of the highlight pills
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                px,
                content_x,
                ry + 1,
                &display_line,
                c(p.text),
                row_clip,
            );

            // Caret at end of last visible line when TestText is focused
            if focused && li + 1 == lines_meta.len() {
                let tw = fonts::text_width(Weight::Regular, px, &display_line);
                let cx = (content_x + tw + 1).min(editor.right - 6);
                surf.fill_rect(Rect::from_xywh(cx, ry, 2, 15), c(p.accent));
            }
        }

        // 3. Replacement Template Bar & Live Substitution Preview
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            10,
            375,
            "Replace:",
            COL_EMERALD,
            Rect::from_xywh(8, 368, 58, 26),
        );
        self.draw_input_box(
            surf,
            p,
            layout::replace_input_rect(),
            &self.doc.replacement,
            "$0..$9, $$ substitution template",
            self.doc.focus == FocusField::Replace,
            false,
            12,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::apply_replace_rect(),
            "Apply",
            UiTarget::ApplyReplace,
            false,
            !self.doc.matches.is_empty(),
            Some(COL_EMERALD),
        );

        let prev = layout::replace_preview_rect();
        surf.fill_rounded_rect(prev, 6, c(p.inset));
        surf.draw_rounded_outline(prev, 6, c(p.line));

        // Preview header bar
        surf.fill_rect(
            Rect::from_xywh(prev.left + 1, prev.top + 1, prev.width() - 2, 20),
            blend(c(p.inset), c(p.bar), 2, 3),
        );
        let prev_hdr = format!(
            "LIVE REPLACEMENT PREVIEW  ({} substitutions)",
            self.doc.replace_result.per_match.len()
        );
        let ph_safe = fit_text_ellipsis(Weight::Bold, 10, &prev_hdr, prev.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            prev.left + 8,
            prev.top + 5,
            &ph_safe,
            COL_EMERALD,
            Rect::from_xywh(prev.left + 6, prev.top + 2, prev.width() - 12, 18),
        );

        let out_str = self.doc.replace_result.output.as_str();
        let mut out_lines: Vec<(usize, usize, &str)> = Vec::new();
        let mut cur_b = 0usize;
        for part in out_str.split('\n') {
            let end_b = cur_b + part.len();
            out_lines.push((cur_b, end_b, part));
            cur_b = end_b + 1;
        }

        let px_r: u16 = 11;
        let rx_left = prev.left + 8;
        let rw_max = (prev.width() - 16).max(40);
        for vis in 0..VISIBLE_REPLACE_LINES {
            let li = self.doc.text_scroll + vis;
            let Some(&(ls, le, lstr)) = out_lines.get(li) else {
                break;
            };
            let ry = prev.top + 25 + (vis as i32) * 20;
            let clip = Rect::from_xywh(rx_left - 2, ry - 1, rw_max + 4, 19);

            // Highlight substituted spans in subtle emerald
            for &(ss, se) in &self.doc.replace_result.replaced_spans {
                if se <= ls || ss >= le {
                    continue;
                }
                let loc_s = ss.saturating_sub(ls).min(lstr.len());
                let loc_e = se.saturating_sub(ls).min(lstr.len());
                if loc_e > loc_s && lstr.is_char_boundary(loc_s) && lstr.is_char_boundary(loc_e) {
                    let x1 = (rx_left + fonts::text_width(Weight::Regular, px_r, &lstr[..loc_s]))
                        .clamp(rx_left, rx_left + rw_max);
                    let x2 = (rx_left + fonts::text_width(Weight::Regular, px_r, &lstr[..loc_e]))
                        .clamp(rx_left, rx_left + rw_max);
                    if x2 > x1 {
                        surf.fill_rounded_rect(Rect::new(x1 - 1, ry - 1, x2 + 1, ry + 15), 3, COL_EMERALD_BG);
                    }
                }
            }

            let shown = fit_text_ellipsis(Weight::Regular, px_r, lstr, rw_max);
            fonts::draw_text(surf, &self.font, Weight::Regular, px_r, rx_left, ry + 1, &shown, c(p.text), clip);
        }
    }

    fn draw_right_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(RIGHT_PANE_RECT, blend(c(p.surface), c(p.bar), 1, 4));

        // 4 Inspector Tabs
        for (i, tab) in InspectorTab::ALL.iter().copied().enumerate() {
            let lbl = match tab {
                InspectorTab::Tests => format!("Tests {}/{}", self.doc.tests_passed(), self.doc.tests.len()),
                _ => String::from(tab.label()),
            };
            self.draw_pill_btn(
                surf,
                p,
                layout::tab_rect(i),
                &lbl,
                UiTarget::Tab(i),
                self.doc.active_tab == tab,
                true,
                Some(COL_SKY),
            );
        }

        match self.doc.active_tab {
            InspectorTab::Groups => self.draw_tab_groups(surf, p),
            InspectorTab::Explain => self.draw_tab_explain(surf, p),
            InspectorTab::Tests => self.draw_tab_tests(surf, p),
            InspectorTab::Cheat => self.draw_tab_cheat(surf, p),
        }
    }

    fn draw_quick_chips(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        for (i, &(tok, _)) in QUICK_CHIPS.iter().enumerate().take(QUICK_CHIP_COUNT) {
            self.draw_pill_btn(
                surf,
                p,
                layout::quick_chip_rect(i),
                tok,
                UiTarget::QuickChip(i),
                false,
                true,
                Some(COL_VIOLET),
            );
        }
    }

    fn draw_tab_groups(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // 1. Match Picker Chips (#1..#6)
        let offset = self.doc.match_chip_offset();
        for i in 0..VISIBLE_MATCH_CHIPS {
            let mi = offset + i;
            let exists = mi < self.doc.matches.len();
            let lbl = if exists {
                format!("#{}", mi + 1)
            } else {
                String::from("-")
            };
            self.draw_pill_btn(
                surf,
                p,
                layout::match_chip_rect(i),
                &lbl,
                UiTarget::MatchChip(i),
                exists && self.doc.selected_match == mi,
                exists,
                Some(COL_SKY),
            );
        }

        // 2. Capture Group ($0..$5) Breakdown Table
        let cur_m = self.doc.selected_match_record();
        for g in 0..VISIBLE_GROUP_ROWS {
            let r = layout::group_row_rect(g);
            let active_slot = g <= self.doc.group_count && cur_m.is_some();
            let selected = active_slot && self.doc.selected_group == g;
            let hovered = self.hover == Some(UiTarget::GroupRow(g));
            let bg = if selected {
                blend(c(p.inset), group_color(g), 1, 5)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            let border = if selected { group_color(g) } else { c(p.line) };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);

            // Colored `$k` badge
            let badge = Rect::from_xywh(r.left + 4, r.top + 3, 30, 18);
            surf.fill_rounded_rect(
                badge,
                3,
                if active_slot { group_bg(g) } else { c(p.raised) },
            );
            let glbl = format!("${g}");
            let gw = fonts::text_width(Weight::Bold, 11, &glbl);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                badge.left + ((badge.width() - gw) / 2).max(2),
                badge.top + 3,
                &glbl,
                if active_slot { group_color(g) } else { c(p.muted) },
                badge,
            );

            // Span & Value
            if let Some(m) = cur_m {
                if g <= self.doc.group_count {
                    match m.groups.get(g).and_then(|o| o.as_ref()) {
                        Some(sp) => {
                            let span_s = format!("{}..{}", sp.byte_start, sp.byte_end);
                            let span_safe = fit_text_ellipsis(Weight::Regular, 10, &span_s, 46);
                            fonts::draw_text(
                                surf,
                                &self.font,
                                Weight::Regular,
                                10,
                                r.left + 40,
                                r.top + 6,
                                &span_safe,
                                c(p.muted),
                                Rect::from_xywh(r.left + 38, r.top + 2, 50, 20),
                            );
                            let val_x = r.left + 92;
                            let val_w = (r.right - val_x - 6).max(40);
                            let val_safe = fit_text_ellipsis(Weight::Bold, 11, &sp.text, val_w);
                            fonts::draw_text(
                                surf,
                                &self.font,
                                Weight::Bold,
                                11,
                                val_x,
                                r.top + 5,
                                &val_safe,
                                c(p.text),
                                Rect::from_xywh(val_x, r.top + 2, val_w + 2, 20),
                            );
                        }
                        None => {
                            fonts::draw_text(
                                surf,
                                &self.font,
                                Weight::Regular,
                                11,
                                r.left + 42,
                                r.top + 5,
                                "<unmatched optional group>",
                                c(p.muted),
                                Rect::from_xywh(r.left + 40, r.top + 2, r.width() - 46, 20),
                            );
                        }
                    }
                } else {
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        10,
                        r.left + 42,
                        r.top + 6,
                        "(unused capture slot)",
                        c(p.muted),
                        Rect::from_xywh(r.left + 40, r.top + 2, r.width() - 46, 20),
                    );
                }
            } else {
                let hint = if g == 0 {
                    "No match selected"
                } else {
                    "-"
                };
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    11,
                    r.left + 42,
                    r.top + 5,
                    hint,
                    c(p.muted),
                    Rect::from_xywh(r.left + 40, r.top + 2, r.width() - 46, 20),
                );
            }
        }

        // 3. Live AST Pattern Explanation / Diagnostic Summary Box
        let ex = layout::explain_summary_rect();
        let is_alert =
            self.doc.compile_error.is_some() || self.doc.run_status == RunStatus::StepLimitExceeded;
        surf.fill_rounded_rect(ex, 6, if is_alert { COL_ROSE_BG } else { c(p.inset) });
        surf.draw_rounded_outline(ex, 6, if is_alert { COL_ROSE } else { c(p.line) });

        if let Some((off, ref err)) = self.doc.compile_error {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                ex.left + 10,
                ex.top + 10,
                "REGEX SYNTAX ERROR",
                COL_ROSE,
                ex,
            );
            let detail = fit_text_ellipsis(
                Weight::Regular,
                11,
                &format!("At offset {off}: {err}"),
                ex.width() - 20,
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                ex.left + 10,
                ex.top + 34,
                &detail,
                c(p.text),
                ex,
            );
        } else if self.doc.run_status == RunStatus::StepLimitExceeded {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                ex.left + 10,
                ex.top + 10,
                "STEP LIMIT GUARD TRIGGERED (ReDoS SAFE)",
                COL_ROSE,
                ex,
            );
            let l1 = fit_text_ellipsis(
                Weight::Regular,
                11,
                &format!("Halted safely at {} steps (cap: {}).", self.doc.steps, MAX_STEPS),
                ex.width() - 20,
            );
            let l2 = fit_text_ellipsis(
                Weight::Regular,
                11,
                "Nested quantifiers like (a+)+ cause exponential backtracking.",
                ex.width() - 20,
            );
            let l3 = fit_text_ellipsis(
                Weight::Regular,
                11,
                "Click a Preset above or Undo (Ctrl+Z) to recover instantly.",
                ex.width() - 20,
            );
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, ex.left + 10, ex.top + 34, &l1, c(p.text), ex);
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, ex.left + 10, ex.top + 54, &l2, COL_AMBER, ex);
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, ex.left + 10, ex.top + 74, &l3, c(p.muted), ex);
        } else {
            surf.fill_rect(
                Rect::from_xywh(ex.left + 1, ex.top + 1, ex.width() - 2, 20),
                blend(c(p.inset), c(p.bar), 2, 3),
            );
            let title = format!(
                "PATTERN EXPLANATION  ({} AST tokens, {} ops)",
                self.doc.explain_steps.len(),
                self.doc.opcode_count
            );
            let tsafe = fit_text_ellipsis(Weight::Bold, 10, &title, ex.width() - 16);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                ex.left + 8,
                ex.top + 5,
                &tsafe,
                COL_VIOLET,
                Rect::from_xywh(ex.left + 6, ex.top + 2, ex.width() - 12, 18),
            );

            for (i, st) in self.doc.explain_steps.iter().take(7).enumerate() {
                let ry = ex.top + 25 + (i as i32) * 21;
                let indent = (st.depth as i32 * 8).min(24);
                let tx = ex.left + 8 + indent;
                let tok_safe = fit_text_ellipsis(Weight::Bold, 10, &st.token, 102);
                let tok_w = fonts::text_width(Weight::Bold, 10, &tok_safe).max(24) + 8;
                let badge = Rect::from_xywh(tx, ry, tok_w, 17);
                let col = st.group_idx.map(group_color).unwrap_or(COL_SKY);
                let bg_c = st.group_idx.map(group_bg).unwrap_or(c(p.raised));
                surf.fill_rounded_rect(badge, 3, bg_c);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    10,
                    badge.left + 4,
                    badge.top + 3,
                    &tok_safe,
                    col,
                    badge,
                );
                let dx = badge.right + 6;
                let dw = (ex.right - dx - 6).max(24);
                let dsafe = fit_text_ellipsis(Weight::Regular, 10, &st.summary, dw);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    10,
                    dx,
                    ry + 3,
                    &dsafe,
                    c(p.text),
                    Rect::from_xywh(dx, ry, dw + 2, 18),
                );
            }
        }

        // 4. Quick-Insert Cheat Chips at Bottom
        self.draw_quick_chips(surf, p);
    }

    fn draw_tab_explain(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let hdr = format!(
            "AST TOKEN BREAKDOWN  ({} tokens)",
            self.doc.explain_steps.len()
        );
        let hsafe = fit_text_ellipsis(Weight::Bold, 11, &hdr, 240);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            520,
            172,
            &hsafe,
            COL_VIOLET,
            Rect::from_xywh(518, 168, 244, 20),
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::explain_up_rect(),
            "Up",
            UiTarget::ExplainUp,
            false,
            self.doc.explain_scroll > 0,
            None,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::explain_dn_rect(),
            "Down",
            UiTarget::ExplainDn,
            false,
            self.doc.explain_scroll + VISIBLE_EXPLAIN_ROWS < self.doc.explain_steps.len(),
            None,
        );

        for row in 0..VISIBLE_EXPLAIN_ROWS {
            let idx = self.doc.explain_scroll + row;
            let r = layout::explain_row_rect(row);
            let Some(st) = self.doc.explain_steps.get(idx) else {
                continue;
            };
            let sel = idx == self.doc.selected_explain;
            let hov = self.hover == Some(UiTarget::ExplainRow(row));
            let col = st.group_idx.map(group_color).unwrap_or(COL_SKY);
            let bg = if sel {
                blend(c(p.inset), col, 1, 5)
            } else if hov {
                c(p.raised)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, if sel { col } else { c(p.line) });

            let indent = (st.depth as i32 * 10).min(30);
            let tx = r.left + 6 + indent;
            let tok_s = fit_text_ellipsis(Weight::Bold, 11, &st.token, 116);
            let tw = fonts::text_width(Weight::Bold, 11, &tok_s).max(24) + 10;
            let badge = Rect::from_xywh(tx, r.top + 5, tw, 19);
            surf.fill_rounded_rect(
                badge,
                3,
                st.group_idx.map(group_bg).unwrap_or(c(p.raised)),
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                badge.left + 5,
                badge.top + 3,
                &tok_s,
                col,
                badge,
            );

            let dx = badge.right + 6;
            let dw = (r.right - dx - 6).max(20);
            let dsafe = fit_text_ellipsis(Weight::Regular, 11, &st.summary, dw);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                dx,
                r.top + 8,
                &dsafe,
                c(p.text),
                Rect::from_xywh(dx, r.top + 2, dw + 2, r.height() - 4),
            );
        }

        self.draw_quick_chips(surf, p);
    }

    fn draw_tab_tests(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_pill_btn(
            surf,
            p,
            layout::run_tests_rect(),
            "Run Assertions",
            UiTarget::RunTests,
            false,
            true,
            Some(COL_EMERALD),
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::reset_tests_rect(),
            "Reset Suite",
            UiTarget::ResetTests,
            false,
            true,
            None,
        );
        let sum_r = layout::tests_summary_rect();
        let passed = self.doc.tests_passed();
        let total = self.doc.tests.len();
        let ok = total > 0 && passed == total;
        surf.fill_rounded_rect(sum_r, 5, if ok { COL_EMERALD_BG } else { COL_ROSE_BG });
        surf.draw_rounded_outline(sum_r, 5, if ok { COL_EMERALD } else { COL_ROSE });
        let stxt = format!("{passed}/{total} PASS");
        let sw = fonts::text_width(Weight::Bold, 11, &stxt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            sum_r.left + ((sum_r.width() - sw) / 2).max(4),
            sum_r.top + 6,
            &stxt,
            if ok { COL_EMERALD } else { COL_ROSE },
            sum_r,
        );

        for i in 0..VISIBLE_TEST_CARDS.min(self.doc.tests.len()) {
            let card = layout::test_card_rect(i);
            let tc = &self.doc.tests[i];
            let ev = self.doc.test_evals.get(i);
            let passed = ev.map(|e| e.passed).unwrap_or(false);
            let limit_hit = ev.map(|e| e.step_limit_hit).unwrap_or(false);

            surf.fill_rounded_rect(card, 6, c(p.inset));
            surf.draw_rounded_outline(
                card,
                6,
                if passed {
                    blend(c(p.line), COL_EMERALD, 1, 2)
                } else {
                    COL_ROSE
                },
            );

            // PASS / FAIL pill
            let badge = Rect::from_xywh(card.left + 6, card.top + 6, 52, 24);
            let (bbg, bfg, blbl) = if limit_hit {
                (COL_AMBER_BG, COL_AMBER, "LIMIT")
            } else if passed {
                (COL_EMERALD_BG, COL_EMERALD, "PASS")
            } else {
                (COL_ROSE_BG, COL_ROSE, "FAIL")
            };
            surf.fill_rounded_rect(badge, 4, bbg);
            surf.draw_rounded_outline(badge, 4, bfg);
            let bw = fonts::text_width(Weight::Bold, 11, blbl);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                badge.left + ((badge.width() - bw) / 2).max(2),
                badge.top + 6,
                blbl,
                bfg,
                badge,
            );

            let exp_txt = if tc.expect_match {
                "Expect: Match"
            } else {
                "Expect: No Match"
            };
            self.draw_pill_btn(
                surf,
                p,
                layout::test_expect_rect(i),
                exp_txt,
                UiTarget::TestExpect(i),
                tc.expect_match,
                true,
                Some(if tc.expect_match { COL_EMERALD } else { COL_AMBER }),
            );
            self.draw_pill_btn(
                surf,
                p,
                layout::test_load_rect(i),
                "Load -> Editor",
                UiTarget::TestLoad(i),
                false,
                true,
                Some(COL_SKY),
            );

            self.draw_input_box(
                surf,
                p,
                layout::test_input_rect(i),
                &tc.input,
                "Test assertion string...",
                self.doc.focus == FocusField::TestCase(i),
                false,
                11,
            );
        }
    }

    fn draw_tab_cheat(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            520,
            172,
            "INTERACTIVE CHEAT SHEET (click card to insert token)",
            COL_AMBER,
            Rect::from_xywh(518, 168, 354, 20),
        );

        for (i, entry) in CHEAT_ENTRIES.iter().enumerate().take(CHEAT_CARD_COUNT) {
            let r = layout::cheat_card_rect(i);
            let hov = self.hover == Some(UiTarget::CheatCard(i));
            let is_redos = entry.token == REDOS_PATTERN;
            let accent = if is_redos { COL_ROSE } else { COL_SKY };
            let bg = if hov {
                blend(c(p.raised), accent, 1, 5)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(r, 6, bg);
            surf.draw_rounded_outline(r, 6, if hov { accent } else { c(p.line) });

            let tok_s = fit_text_ellipsis(Weight::Bold, 12, entry.token, 86);
            let tw = fonts::text_width(Weight::Bold, 12, &tok_s).max(24) + 10;
            let badge = Rect::from_xywh(r.left + 6, r.top + 6, tw.min(92), 20);
            surf.fill_rounded_rect(badge, 4, if is_redos { COL_ROSE_BG } else { COL_SKY_BG });
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                badge.left + 5,
                badge.top + 3,
                &tok_s,
                accent,
                badge,
            );

            let title_x = badge.right + 6;
            let title_w = (r.right - title_x - 6).max(20);
            let tsafe = fit_text_ellipsis(Weight::Bold, 11, entry.title, title_w);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                title_x,
                r.top + 9,
                &tsafe,
                c(p.text),
                Rect::from_xywh(title_x, r.top + 4, title_w + 2, 20),
            );

            let dsafe = fit_text_ellipsis(Weight::Regular, 10, entry.detail, r.width() - 12);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                10,
                r.left + 8,
                r.top + 33,
                &dsafe,
                c(p.muted),
                Rect::from_xywh(r.left + 6, r.top + 30, r.width() - 12, 20),
            );
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let is_alert =
            self.doc.compile_error.is_some() || self.doc.run_status == RunStatus::StepLimitExceeded;
        surf.fill_rect(STATUS_RECT, if is_alert { COL_ROSE_BG } else { c(p.bar) });
        surf.fill_rect(
            Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1),
            if is_alert { COL_ROSE } else { c(p.line) },
        );

        let right_meta = format!(
            "{}  |  Ctrl+Z Undo  Tab:Field  Ctrl+S Save",
            self.doc.preset_name
        );
        let rw = fonts::text_width(Weight::Regular, 11, &right_meta).min(360);
        let right_x = (WIN_W - rw - 10).max(480);
        let left_max = (right_x - 18).max(120);

        let left_safe = fit_text_ellipsis(Weight::Regular, 11, &self.doc.status, left_max);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            10,
            STATUS_RECT.top + 6,
            &left_safe,
            if is_alert { COL_ROSE } else { c(p.text) },
            Rect::from_xywh(8, STATUS_RECT.top + 2, left_max + 2, STATUS_RECT.height() - 4),
        );

        let right_safe = fit_text_ellipsis(Weight::Regular, 11, &right_meta, WIN_W - right_x - 8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            right_x,
            STATUS_RECT.top + 6,
            &right_safe,
            if is_alert { COL_AMBER } else { c(p.muted) },
            Rect::from_xywh(right_x, STATUS_RECT.top + 2, WIN_W - right_x - 6, STATUS_RECT.height() - 4),
        );
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let theme = desktop_theme();
        let p = theme.palette();
        {
            let mut surf = client.surface_mut(win);
            widgets::draw_window_frame(
                &mut surf,
                &self.font,
                "RegexLab — Regex Tester, Debugger & Replacement Workbench",
                win.active,
                true,
            );
            self.draw_toolbar(&mut surf, p);
            self.draw_preset_bar(&mut surf, p);
            self.draw_pattern_bar(&mut surf, p);
            self.draw_left_workbench(&mut surf, p);
            self.draw_right_inspector(&mut surf, p);
            self.draw_status_bar(&mut surf, p);
        }
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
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
        "RegexLab",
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
        let mut publish_sem = false;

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
                    publish_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    app.flush_ime();
                    let ts = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("regexlab"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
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
                    let inner_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &inner_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        publish_sem = true;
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
                            if let Some(target) = layout::hit_ui(p.x, p.y, app.doc.active_tab) {
                                app.handle_ui_click(target, p.y);
                                redraw = true;
                                publish_sem = true;
                            } else {
                                app.set_focus(FocusField::None);
                                redraw = true;
                                publish_sem = true;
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
                            let nh = layout::hit_ui(p.x, p.y, app.doc.active_tab);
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
                        let changed = if layout::test_text_rect().contains_point(p.x, p.y)
                            || layout::replace_preview_rect().contains_point(p.x, p.y)
                        {
                            let ok = if p.wheel > 0 {
                                app.doc.scroll_text(-2)
                            } else if p.wheel < 0 {
                                app.doc.scroll_text(2)
                            } else {
                                false
                            };
                            if ok {
                                app.doc.sem_log.log_human(ts, NID_TEST_TEXT, "wheel.scroll", "Test Text", &format!("line={}", app.doc.text_scroll));
                            }
                            ok
                        } else if app.doc.active_tab == InspectorTab::Explain
                            && RIGHT_PANE_RECT.contains_point(p.x, p.y)
                        {
                            let ok = if p.wheel > 0 {
                                app.doc.scroll_explain(-2)
                            } else if p.wheel < 0 {
                                app.doc.scroll_explain(2)
                            } else {
                                false
                            };
                            if ok {
                                app.doc.sem_log.log_human(ts, NID_EXPLAIN_LIST, "wheel.scroll", "AST", &format!("row={}", app.doc.explain_scroll));
                            }
                            ok
                        } else {
                            false
                        };
                        if changed {
                            redraw = true;
                            publish_sem = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, publish_sem);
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
