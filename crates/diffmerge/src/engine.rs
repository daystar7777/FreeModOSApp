//! Core DiffMerge Studio application state, presets, navigation, merge/undo, and hit-testing.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

use crate::diff::{
    apply_hunk_left_to_right, apply_hunk_right_to_left, compute_diff, format_unified_patch,
    join_lines, split_lines, DiffResult,
};
use crate::layout::{self, HitTarget, DIFF_VISIBLE_ROWS, MAX_VISIBLE_HUNK_CARDS};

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

const MAX_UNDO_HISTORY: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    SideBySide,
    UnifiedPatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    RustRefactor,
    ConfigDiff,
    HomeSamples,
}

impl Preset {
    pub const fn title(self) -> &'static str {
        match self {
            Preset::RustRefactor => "Rust Refactor",
            Preset::ConfigDiff => "Config Diff",
            Preset::HomeSamples => "/home Samples",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    None,
    Toolbar,
    LeftPane,
    RightPane,
    UnifiedPane,
    HunkStrip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActionEffects {
    pub changed: bool,
    pub load_home: bool,
    pub save_merged: bool,
    pub copy_patch: bool,
}

#[derive(Debug, Clone)]
struct Snapshot {
    left_name: String,
    right_name: String,
    left_lines: Vec<String>,
    right_lines: Vec<String>,
}

pub struct DiffMergeApp {
    pub view_mode: ViewMode,
    pub active_preset: Preset,
    pub ignore_whitespace: bool,
    pub left_name: String,
    pub right_name: String,
    pub left_lines: Vec<String>,
    pub right_lines: Vec<String>,
    pub diff: DiffResult,
    pub active_hunk: Option<usize>,
    pub scroll_row: usize,
    pub hscroll_chars: usize,
    pub focus: FocusArea,
    pub status_msg: String,
    pub right_dirty: bool,
    pub loaded_from_disk: bool,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<Snapshot>,
}

impl DiffMergeApp {
    /// Create a new DiffMerge Studio instance loaded with the rich built-in `Rust Refactor` preset.
    pub fn new() -> Self {
        let (ln, rn, ltxt, rtxt) = preset_content(Preset::RustRefactor);
        let left_lines = split_lines(ltxt);
        let right_lines = split_lines(rtxt);
        let diff = compute_diff(&left_lines, &right_lines, ln, rn, false);
        let active_hunk = if diff.hunks.is_empty() { None } else { Some(0) };
        let status_msg = format!(
            "Loaded {} ({} hunks: +{} -{} ~{})",
            Preset::RustRefactor.title(),
            diff.hunks.len(),
            diff.stats.added,
            diff.stats.removed,
            diff.stats.changed,
        );
        let mut sem_log = SemanticLogger::new("diffmerge");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "diffmerge",
            &format!(
                "preset={} hunks={} +{} -{} ~{}",
                Preset::RustRefactor.title(),
                diff.hunks.len(),
                diff.stats.added,
                diff.stats.removed,
                diff.stats.changed
            ),
        );
        Self {
            view_mode: ViewMode::SideBySide,
            active_preset: Preset::RustRefactor,
            ignore_whitespace: false,
            left_name: String::from(ln),
            right_name: String::from(rn),
            left_lines,
            right_lines,
            diff,
            active_hunk,
            scroll_row: 0,
            hscroll_chars: 0,
            focus: FocusArea::LeftPane,
            status_msg,
            right_dirty: false,
            loaded_from_disk: false,
            sem_log,
            undo_stack: Vec::new(),
        }
    }

    pub fn window_title(&self) -> String {
        String::from("DiffMerge Studio")
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn total_rows(&self) -> usize {
        match self.view_mode {
            ViewMode::SideBySide => self.diff.side_rows.len(),
            ViewMode::UnifiedPatch => self.diff.unified_rows.len(),
        }
    }

    pub fn max_scroll(&self) -> usize {
        self.total_rows().saturating_sub(DIFF_VISIBLE_ROWS)
    }

    pub fn clamp_scroll(&mut self) {
        let max_s = self.max_scroll();
        if self.scroll_row > max_s {
            self.scroll_row = max_s;
        }
    }

    /// Recompute diff after any content or option change, preserving hunk focus cleanly.
    pub fn recompute(&mut self) {
        self.diff = compute_diff(
            &self.left_lines,
            &self.right_lines,
            &self.left_name,
            &self.right_name,
            self.ignore_whitespace,
        );
        if self.diff.hunks.is_empty() {
            self.active_hunk = None;
        } else {
            let cur = self.active_hunk.unwrap_or(0);
            self.active_hunk = Some(cur.min(self.diff.hunks.len() - 1));
        }
        self.clamp_scroll();
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(Snapshot {
            left_name: self.left_name.clone(),
            right_name: self.right_name.clone(),
            left_lines: self.left_lines.clone(),
            right_lines: self.right_lines.clone(),
        });
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            self.status_msg = String::from("Nothing to undo");
            return false;
        };
        self.left_name = snap.left_name;
        self.right_name = snap.right_name;
        self.left_lines = snap.left_lines;
        self.right_lines = snap.right_lines;
        self.recompute();
        self.scroll_to_active_hunk();
        self.status_msg = format!(
            "Undid last change ({} hunks remaining)",
            self.diff.hunks.len()
        );
        true
    }

    pub fn load_builtin_preset(&mut self, preset: Preset) {
        let (ln, rn, ltxt, rtxt) = preset_content(preset);
        self.active_preset = preset;
        self.left_name = String::from(ln);
        self.right_name = String::from(rn);
        self.left_lines = split_lines(ltxt);
        self.right_lines = split_lines(rtxt);
        self.undo_stack.clear();
        self.right_dirty = false;
        self.loaded_from_disk = false;
        self.scroll_row = 0;
        self.hscroll_chars = 0;
        self.active_hunk = Some(0);
        self.recompute();
        self.status_msg = format!(
            "Loaded {} ({} hunks: +{} -{} ~{})",
            preset.title(),
            self.diff.hunks.len(),
            self.diff.stats.added,
            self.diff.stats.removed,
            self.diff.stats.changed,
        );
    }

    pub fn load_external_pair(
        &mut self,
        left_name: &str,
        left_text: &str,
        right_name: &str,
        right_text: &str,
        preset: Preset,
        note: &str,
    ) {
        self.active_preset = preset;
        self.left_name = String::from(left_name);
        self.right_name = String::from(right_name);
        self.left_lines = split_lines(left_text);
        self.right_lines = split_lines(right_text);
        self.undo_stack.clear();
        self.right_dirty = false;
        self.loaded_from_disk = true;
        self.scroll_row = 0;
        self.hscroll_chars = 0;
        self.active_hunk = Some(0);
        self.recompute();
        self.status_msg = format!(
            "{} ({} hunks: +{} -{} ~{})",
            note,
            self.diff.hunks.len(),
            self.diff.stats.added,
            self.diff.stats.removed,
            self.diff.stats.changed,
        );
    }

    pub fn set_view_mode(&mut self, mode: ViewMode) -> bool {
        if self.view_mode == mode {
            return false;
        }
        self.view_mode = mode;
        self.hscroll_chars = 0;
        self.scroll_to_active_hunk();
        self.focus = match mode {
            ViewMode::SideBySide => FocusArea::LeftPane,
            ViewMode::UnifiedPatch => FocusArea::UnifiedPane,
        };
        self.status_msg = match mode {
            ViewMode::SideBySide => String::from("Switched to Side-by-Side Diff view"),
            ViewMode::UnifiedPatch => format!(
                "Switched to Unified Patch view ({} lines)",
                self.diff.unified_rows.len()
            ),
        };
        true
    }

    pub fn toggle_view_mode(&mut self) -> bool {
        let next = match self.view_mode {
            ViewMode::SideBySide => ViewMode::UnifiedPatch,
            ViewMode::UnifiedPatch => ViewMode::SideBySide,
        };
        self.set_view_mode(next)
    }

    pub fn toggle_ignore_whitespace(&mut self) -> bool {
        self.set_ignore_whitespace(!self.ignore_whitespace)
    }

    pub fn set_ignore_whitespace(&mut self, enabled: bool) -> bool {
        if self.ignore_whitespace == enabled {
            return false;
        }
        self.ignore_whitespace = enabled;
        self.recompute();
        self.scroll_to_active_hunk();
        self.status_msg = if self.ignore_whitespace {
            format!("Ignore Whitespace ON ({} hunks)", self.diff.hunks.len())
        } else {
            format!("Ignore Whitespace OFF ({} hunks)", self.diff.hunks.len())
        };
        true
    }

    pub fn scroll_to_row(&mut self, row: usize) -> bool {
        let clamped = row.min(self.max_scroll());
        if self.scroll_row == clamped {
            return false;
        }
        self.scroll_row = clamped;
        true
    }

    pub fn set_hscroll(&mut self, col: usize) -> bool {
        let clamped = col.min(120);
        if self.hscroll_chars == clamped {
            return false;
        }
        self.hscroll_chars = clamped;
        true
    }

    pub fn merge_all_left_to_right(&mut self) -> bool {
        if self.diff.hunks.is_empty() {
            self.status_msg = String::from("Files are already identical");
            return false;
        }
        let count = self.diff.hunks.len();
        self.push_undo();
        self.right_lines = self.left_lines.clone();
        self.right_dirty = true;
        self.recompute();
        self.scroll_row = 0;
        self.status_msg = format!("Merged all {} hunks Left -> Right (0 hunks left)", count);
        true
    }

    pub fn merge_all_right_to_left(&mut self) -> bool {
        if self.diff.hunks.is_empty() {
            self.status_msg = String::from("Files are already identical");
            return false;
        }
        let count = self.diff.hunks.len();
        self.push_undo();
        self.left_lines = self.right_lines.clone();
        self.recompute();
        self.scroll_row = 0;
        self.status_msg = format!("Merged all {} hunks Right -> Left (0 hunks left)", count);
        true
    }

    pub fn set_side_text(&mut self, is_left: bool, name: Option<&str>, text: &str) {
        self.push_undo();
        let lines = split_lines(text);
        if is_left {
            if let Some(n) = name {
                if !n.trim().is_empty() {
                    self.left_name = String::from(n.trim());
                }
            }
            self.left_lines = lines;
        } else {
            if let Some(n) = name {
                if !n.trim().is_empty() {
                    self.right_name = String::from(n.trim());
                }
            }
            self.right_lines = lines;
            self.right_dirty = true;
        }
        self.recompute();
        self.scroll_to_active_hunk();
        self.status_msg = format!(
            "Updated {} ({} lines, {} hunks)",
            if is_left { &self.left_name } else { &self.right_name },
            if is_left { self.left_lines.len() } else { self.right_lines.len() },
            self.diff.hunks.len()
        );
    }

    pub fn status_summary(&self) -> String {
        let mode = match self.view_mode {
            ViewMode::SideBySide => "side",
            ViewMode::UnifiedPatch => "unified",
        };
        format!(
            "{} vs {} | mode={} ws={} | +{} -{} ~{} | {} | row {}/{}",
            self.left_name,
            self.right_name,
            mode,
            if self.ignore_whitespace { "ignore" } else { "exact" },
            self.diff.stats.added,
            self.diff.stats.removed,
            self.diff.stats.changed,
            self.active_hunk_badge_text(),
            self.scroll_row,
            self.max_scroll(),
        )
    }

    pub fn swap_sides(&mut self) -> bool {
        self.push_undo();
        core::mem::swap(&mut self.left_name, &mut self.right_name);
        core::mem::swap(&mut self.left_lines, &mut self.right_lines);
        self.right_dirty = true;
        self.recompute();
        self.scroll_to_active_hunk();
        self.status_msg = format!(
            "Swapped sides: {} <-> {}",
            self.left_name, self.right_name
        );
        true
    }

    pub fn next_hunk(&mut self) -> bool {
        let count = self.diff.hunks.len();
        if count == 0 {
            self.status_msg = String::from("No diff hunks to navigate");
            return false;
        }
        let next = match self.active_hunk {
            Some(cur) => (cur + 1) % count,
            None => 0,
        };
        self.select_hunk(next)
    }

    pub fn prev_hunk(&mut self) -> bool {
        let count = self.diff.hunks.len();
        if count == 0 {
            self.status_msg = String::from("No diff hunks to navigate");
            return false;
        }
        let prev = match self.active_hunk {
            Some(cur) => {
                if cur == 0 {
                    count - 1
                } else {
                    cur - 1
                }
            }
            None => count - 1,
        };
        self.select_hunk(prev)
    }

    pub fn select_hunk(&mut self, hunk_idx: usize) -> bool {
        if hunk_idx >= self.diff.hunks.len() {
            return false;
        }
        self.active_hunk = Some(hunk_idx);
        self.scroll_to_active_hunk();
        let label = self.diff.hunks[hunk_idx].label.clone();
        self.status_msg = format!(
            "Selected Hunk {} / {} ({})",
            hunk_idx + 1,
            self.diff.hunks.len(),
            label
        );
        true
    }

    pub fn scroll_to_active_hunk(&mut self) {
        let Some(hidx) = self.active_hunk else {
            self.clamp_scroll();
            return;
        };
        let Some(hunk) = self.diff.hunks.get(hidx) else {
            self.clamp_scroll();
            return;
        };
        let target_row = match self.view_mode {
            ViewMode::SideBySide => hunk.first_side_row,
            ViewMode::UnifiedPatch => hunk.first_unified_row,
        };
        let desired = target_row.saturating_sub(2);
        self.scroll_row = desired.min(self.max_scroll());
    }

    pub fn scroll_by(&mut self, delta: i32) -> bool {
        let old = self.scroll_row;
        if delta < 0 {
            self.scroll_row = self.scroll_row.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.scroll_row = self
                .scroll_row
                .saturating_add(delta as usize)
                .min(self.max_scroll());
        }
        self.scroll_row != old
    }

    pub fn scroll_home(&mut self) -> bool {
        if self.scroll_row == 0 {
            return false;
        }
        self.scroll_row = 0;
        true
    }

    pub fn scroll_end(&mut self) -> bool {
        let end = self.max_scroll();
        if self.scroll_row == end {
            return false;
        }
        self.scroll_row = end;
        true
    }

    pub fn hscroll_by(&mut self, delta: i32) -> bool {
        let old = self.hscroll_chars;
        if delta < 0 {
            self.hscroll_chars = self
                .hscroll_chars
                .saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.hscroll_chars = self.hscroll_chars.saturating_add(delta as usize).min(120);
        }
        self.hscroll_chars != old
    }

    pub fn merge_active_left_to_right(&mut self) -> bool {
        let Some(hidx) = self.active_hunk else {
            self.status_msg = String::from("No active hunk to merge");
            return false;
        };
        self.merge_hunk_left_to_right(hidx)
    }

    pub fn merge_hunk_left_to_right(&mut self, hunk_idx: usize) -> bool {
        let Some(hunk) = self.diff.hunks.get(hunk_idx).cloned() else {
            return false;
        };
        self.push_undo();
        if !apply_hunk_left_to_right(&self.left_lines, &mut self.right_lines, &hunk) {
            self.undo_stack.pop();
            return false;
        }
        self.right_dirty = true;
        self.recompute();
        self.scroll_to_active_hunk();
        self.status_msg = format!(
            "Merged Hunk #{} Left -> Right ({} hunks left)",
            hunk_idx + 1,
            self.diff.hunks.len()
        );
        true
    }

    pub fn merge_active_right_to_left(&mut self) -> bool {
        let Some(hidx) = self.active_hunk else {
            self.status_msg = String::from("No active hunk to merge");
            return false;
        };
        self.merge_hunk_right_to_left(hidx)
    }

    pub fn merge_hunk_right_to_left(&mut self, hunk_idx: usize) -> bool {
        let Some(hunk) = self.diff.hunks.get(hunk_idx).cloned() else {
            return false;
        };
        self.push_undo();
        if !apply_hunk_right_to_left(&mut self.left_lines, &self.right_lines, &hunk) {
            self.undo_stack.pop();
            return false;
        }
        self.recompute();
        self.scroll_to_active_hunk();
        self.status_msg = format!(
            "Merged Hunk #{} Right -> Left ({} hunks left)",
            hunk_idx + 1,
            self.diff.hunks.len()
        );
        true
    }

    /// Generate current merged right-side text ready for saving to `/home/.appdata/diffmerge/merged.txt`.
    pub fn merged_right_text(&self) -> String {
        join_lines(&self.right_lines)
    }

    /// Generate standard unified patch text (`--- a/...`, `+++ b/...`, `@@ ... @@`).
    pub fn unified_patch_text(&self) -> String {
        format_unified_patch(&self.diff)
    }

    pub fn mark_save_outcome(&mut self, ok: bool, bytes: usize, path: &str) {
        if ok {
            self.right_dirty = false;
            self.status_msg = format!(
                "Saved {} lines ({} B) -> {}",
                self.right_lines.len(),
                bytes,
                path
            );
        } else {
            self.status_msg = format!("Save failed: could not write {}", path);
        }
    }

    /// Windowed visible hunk indices `[start..end]` for the bottom Hunk Navigator Strip.
    pub fn visible_hunk_window(&self) -> (usize, usize) {
        let total = self.diff.hunks.len();
        if total <= MAX_VISIBLE_HUNK_CARDS {
            return (0, total);
        }
        let active = self.active_hunk.unwrap_or(0);
        let half = MAX_VISIBLE_HUNK_CARDS / 2;
        let mut start = active.saturating_sub(half);
        if start + MAX_VISIBLE_HUNK_CARDS > total {
            start = total - MAX_VISIBLE_HUNK_CARDS;
        }
        (start, start + MAX_VISIBLE_HUNK_CARDS)
    }

    pub fn active_hunk_badge_text(&self) -> String {
        if self.diff.hunks.is_empty() {
            String::from("Identical (0)")
        } else {
            let idx = self.active_hunk.unwrap_or(0) + 1;
            format!("Hunk {} / {}", idx, self.diff.hunks.len())
        }
    }

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        if layout::tab_side_by_side_rect().contains_point(x, y) {
            return Some(HitTarget::TabSideBySide);
        }
        if layout::tab_unified_rect().contains_point(x, y) {
            return Some(HitTarget::TabUnified);
        }
        if layout::btn_prev_hunk_rect().contains_point(x, y) {
            return Some(HitTarget::PrevHunk);
        }
        if layout::btn_next_hunk_rect().contains_point(x, y) {
            return Some(HitTarget::NextHunk);
        }
        if layout::btn_copy_l2r_rect().contains_point(x, y) {
            return Some(HitTarget::CopyLeftToRight);
        }
        if layout::btn_copy_r2l_rect().contains_point(x, y) {
            return Some(HitTarget::CopyRightToLeft);
        }
        if layout::btn_swap_rect().contains_point(x, y) {
            return Some(HitTarget::SwapSides);
        }
        if layout::chk_ignore_ws_rect().contains_point(x, y) {
            return Some(HitTarget::ToggleIgnoreSpace);
        }
        if layout::btn_load_home_rect().contains_point(x, y) {
            return Some(HitTarget::LoadHome);
        }
        if layout::btn_save_right_rect().contains_point(x, y) {
            return Some(HitTarget::SaveRight);
        }
        if layout::preset_rust_rect().contains_point(x, y) {
            return Some(HitTarget::PresetRust);
        }
        if layout::preset_config_rect().contains_point(x, y) {
            return Some(HitTarget::PresetConfig);
        }
        if layout::preset_home_rect().contains_point(x, y) {
            return Some(HitTarget::PresetHome);
        }
        if layout::btn_undo_rect().contains_point(x, y) {
            return Some(HitTarget::UndoMerge);
        }
        if layout::minimap_rect().contains_point(x, y) {
            return Some(HitTarget::Minimap);
        }

        // Bottom hunk strip cards
        let (h_start, h_end) = self.visible_hunk_window();
        for slot in 0..(h_end - h_start) {
            if layout::hunk_card_rect(slot).contains_point(x, y) {
                return Some(HitTarget::HunkCard(slot));
            }
        }

        // Main diff rows
        for vis in 0..DIFF_VISIBLE_ROWS {
            let row_idx = self.scroll_row + vis;
            if row_idx >= self.total_rows() {
                break;
            }
            if self.view_mode == ViewMode::SideBySide {
                if layout::mid_gutter_row_rect(vis).contains_point(x, y) {
                    if let Some(row) = self.diff.side_rows.get(row_idx) {
                        if let Some(hid) = row.hunk_id {
                            if let Some(h) = self.diff.hunks.get(hid) {
                                if h.first_side_row == row_idx {
                                    return Some(HitTarget::CenterMergeL2R(hid));
                                }
                            }
                        }
                    }
                }
                if layout::side_row_rect(vis).contains_point(x, y) {
                    return Some(HitTarget::SideRow(row_idx));
                }
            } else if layout::side_row_rect(vis).contains_point(x, y) {
                return Some(HitTarget::UnifiedRow(row_idx));
            }
        }

        None
    }

    pub fn handle_click(&mut self, target: HitTarget, click_y: i32) -> ActionEffects {
        let mut eff = ActionEffects::default();
        match target {
            HitTarget::TabSideBySide => {
                eff.changed = self.set_view_mode(ViewMode::SideBySide);
            }
            HitTarget::TabUnified => {
                eff.changed = self.set_view_mode(ViewMode::UnifiedPatch);
            }
            HitTarget::PrevHunk => {
                eff.changed = self.prev_hunk();
            }
            HitTarget::NextHunk => {
                eff.changed = self.next_hunk();
            }
            HitTarget::CopyLeftToRight => {
                eff.changed = self.merge_active_left_to_right();
            }
            HitTarget::CopyRightToLeft => {
                eff.changed = self.merge_active_right_to_left();
            }
            HitTarget::SwapSides => {
                eff.changed = self.swap_sides();
            }
            HitTarget::ToggleIgnoreSpace => {
                eff.changed = self.toggle_ignore_whitespace();
            }
            HitTarget::LoadHome => {
                eff.load_home = true;
                eff.changed = true;
            }
            HitTarget::SaveRight => {
                eff.save_merged = true;
                eff.changed = true;
            }
            HitTarget::PresetRust => {
                self.load_builtin_preset(Preset::RustRefactor);
                eff.changed = true;
            }
            HitTarget::PresetConfig => {
                self.load_builtin_preset(Preset::ConfigDiff);
                eff.changed = true;
            }
            HitTarget::PresetHome => {
                eff.load_home = true;
                eff.changed = true;
            }
            HitTarget::UndoMerge => {
                eff.changed = self.undo();
            }
            HitTarget::CenterMergeL2R(hid) => {
                eff.changed = self.merge_hunk_left_to_right(hid);
            }
            HitTarget::SideRow(row_idx) => {
                self.focus = FocusArea::LeftPane;
                if let Some(row) = self.diff.side_rows.get(row_idx) {
                    if let Some(hid) = row.hunk_id {
                        self.active_hunk = Some(hid);
                        let lbl = self.diff.hunks[hid].label.clone();
                        self.status_msg = format!(
                            "Selected Hunk {} / {} ({})",
                            hid + 1,
                            self.diff.hunks.len(),
                            lbl
                        );
                        eff.changed = true;
                    }
                }
            }
            HitTarget::UnifiedRow(row_idx) => {
                self.focus = FocusArea::UnifiedPane;
                if let Some(row) = self.diff.unified_rows.get(row_idx) {
                    if let Some(hid) = row.hunk_id {
                        self.active_hunk = Some(hid);
                        let lbl = self.diff.hunks[hid].label.clone();
                        self.status_msg = format!(
                            "Selected Hunk {} / {} ({})",
                            hid + 1,
                            self.diff.hunks.len(),
                            lbl
                        );
                        eff.changed = true;
                    }
                }
            }
            HitTarget::Minimap => {
                let mm = layout::minimap_rect();
                let h = mm.height().max(1);
                let rel = (click_y - mm.top).clamp(0, h - 1) as usize;
                let total = self.total_rows();
                if total > DIFF_VISIBLE_ROWS {
                    let target_row = (rel * total) / (h as usize);
                    self.scroll_row = target_row
                        .saturating_sub(DIFF_VISIBLE_ROWS / 2)
                        .min(self.max_scroll());
                    eff.changed = true;
                }
            }
            HitTarget::HunkCard(slot) => {
                self.focus = FocusArea::HunkStrip;
                let (h_start, _) = self.visible_hunk_window();
                eff.changed = self.select_hunk(h_start + slot);
            }
        }
        eff
    }

    pub fn handle_ascii(&mut self, ch: u8, ctrl: bool) -> ActionEffects {
        let mut eff = ActionEffects::default();
        if ctrl {
            match ch {
                b'z' | b'Z' | 26 => {
                    eff.changed = self.undo();
                }
                b's' | b'S' | 19 => {
                    eff.save_merged = true;
                    eff.changed = true;
                }
                b'o' | b'O' | 15 => {
                    eff.load_home = true;
                    eff.changed = true;
                }
                b'c' | b'C' | 3 => {
                    eff.copy_patch = true;
                    eff.changed = true;
                }
                _ => {}
            }
            return eff;
        }
        match ch {
            b'n' | b'N' | b']' => {
                eff.changed = self.next_hunk();
            }
            b'p' | b'P' | b'[' => {
                eff.changed = self.prev_hunk();
            }
            b'l' | b'L' | b'>' => {
                eff.changed = self.merge_active_left_to_right();
            }
            b'r' | b'R' | b'<' => {
                eff.changed = self.merge_active_right_to_left();
            }
            b'w' | b'W' => {
                eff.changed = self.toggle_ignore_whitespace();
            }
            b'x' | b'X' => {
                eff.changed = self.swap_sides();
            }
            b'u' | b'U' => {
                eff.changed = self.toggle_view_mode();
            }
            b'1' => {
                self.load_builtin_preset(Preset::RustRefactor);
                eff.changed = true;
            }
            b'2' => {
                self.load_builtin_preset(Preset::ConfigDiff);
                eff.changed = true;
            }
            b'3' => {
                eff.load_home = true;
                eff.changed = true;
            }
            _ => {}
        }
        eff
    }
}

/// Curated 100% original built-in comparison presets (all MIT-licensed).
pub fn preset_content(preset: Preset) -> (&'static str, &'static str, &'static str, &'static str) {
    match preset {
        Preset::RustRefactor => (
            "scheduler_v1.rs",
            "scheduler_v2.rs",
            RUST_LEFT,
            RUST_RIGHT,
        ),
        Preset::ConfigDiff => (
            "freemodos.conf",
            "freemodos.prod.conf",
            CONF_LEFT,
            CONF_RIGHT,
        ),
        Preset::HomeSamples => (
            "/home/sample.txt",
            "/home/sample2.txt",
            HOME_SAMPLE_LEFT,
            HOME_SAMPLE_RIGHT,
        ),
    }
}

const RUST_LEFT: &str = "\
//! Cooperative & preemptive task scheduler for FreeModOS.
use crate::task::{TaskId, TaskState, RunQueue};

pub const QUANTUM_TICKS: u64 = 10;
pub const MAX_PRIORITY: u8 = 7;

pub struct Scheduler {
    queue: RunQueue,
    current: Option<TaskId>,
    ticks_remaining: u64,
}

impl Scheduler {
    pub fn new() -> Self {
        Self {
            queue: RunQueue::empty(),
            current: None,
            ticks_remaining: QUANTUM_TICKS,
        }
    }

    pub fn enqueue(&mut self, id: TaskId) {
        self.queue.push_back(id);
    }

    pub fn on_timer_tick(&mut self) -> bool {
        if self.ticks_remaining > 0 {
            self.ticks_remaining -= 1;
            return false;
        }
        self.ticks_remaining = QUANTUM_TICKS;
        true
    }

    pub fn pick_next(&mut self) -> Option<TaskId> {
        let next = self.queue.pop_front()?;
        self.current = Some(next);
        Some(next)
    }

    pub fn legacy_yield_hint(&self) -> u64 {
        self.ticks_remaining
    }
}
";

const RUST_RIGHT: &str = "\
//! Cooperative & preemptive task scheduler for FreeModOS.
use crate::task::{TaskId, TaskState, PriorityQueue};

pub const QUANTUM_TICKS: u64 = 12;
pub const MAX_PRIORITY: u8 = 15;
pub const BOOST_INTERVAL: u64 = 250;

pub struct Scheduler {
    queue: PriorityQueue,
    current: Option<TaskId>,
    ticks_remaining: u64,
    total_ticks: u64,
}

impl Scheduler {
    pub fn new() -> Self {
        Self {
            queue: PriorityQueue::empty(),
            current: None,
            ticks_remaining: QUANTUM_TICKS,
            total_ticks: 0,
        }
    }

    pub fn   enqueue(&mut self, id: TaskId) {
        self.queue.push_back(id);
    }

    pub fn on_timer_tick(&mut self) -> bool {
        self.total_ticks = self.total_ticks.saturating_add(1);
        if self.total_ticks % BOOST_INTERVAL == 0 {
            self.queue.boost_starved();
        }
        if self.ticks_remaining > 0 {
            self.ticks_remaining -= 1;
            return false;
        }
        self.ticks_remaining = QUANTUM_TICKS;
        true
    }

    pub fn pick_next(&mut self) -> Option<TaskId> {
        let next = self.queue.pop_highest()?;
        self.current = Some(next);
        Some(next)
    }
}
";

const CONF_LEFT: &str = "\
# FreeModOS Desktop & Compositor Configuration
[display]
resolution = 1024x768
vsync = true
theme = dark-slate
font_size = 14

[compositor]
damage_merge = true
max_windows = 32
shadow_radius = 6
debug_overlay = true

[storage]
appdata_root = /home/.appdata
sync_interval_ms = 5000
cache_limit_kb = 4096

[network]
dns_server = 10.0.2.3
connect_timeout_ms = 3000
retry_count = 2
";

const CONF_RIGHT: &str = "\
# FreeModOS Desktop & Compositor Configuration
[display]
resolution = 1024x768
vsync = true
theme = dark-violet
font_size = 14
scale_dpi = 100

[compositor]
damage_merge = true
max_windows = 64
shadow_radius = 8

[storage]
appdata_root = /home/.appdata
sync_interval_ms = 2500
cache_limit_kb = 16384
write_barrier = strict

[network]
dns_server = 1.1.1.1
connect_timeout_ms = 5000
retry_count = 3
tls_min_version = 1.3
";

const HOME_SAMPLE_LEFT: &str = "\
FreeModOS Release Notes (Draft)
===============================
Kernel: x86_64 modular microkernel
Window Server: compsrv v1.4
Package Format: .fmp (Ed25519)

Installed Core Apps:
- Files
- Terminal
- Notes
- Calculator

Status: Staging Verification
";

const HOME_SAMPLE_RIGHT: &str = "\
FreeModOS Release Notes (Final)
===============================
Kernel: x86_64 modular microkernel
Window Server: compsrv v1.5 + Semantic UI
Package Format: .fmp (Ed25519 + ML-DSA-65)

Installed Core Apps:
- Files
- Terminal
- Notes
- Calculator
- DiffMerge Studio

Status: Ready for Release
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{compute_intraline_spans, RowKind};

    #[test]
    fn initial_preset_has_multiple_hunks_and_intraline_spans() {
        let app = DiffMergeApp::new();
        assert_eq!(app.view_mode, ViewMode::SideBySide);
        assert_eq!(app.active_preset, Preset::RustRefactor);
        assert!(app.diff.hunks.len() >= 4, "expected >=4 hunks, got {}", app.diff.hunks.len());
        assert!(app.diff.stats.added > 0);
        assert!(app.diff.stats.removed > 0);
        assert!(app.diff.stats.changed > 0);
        assert!(app.diff.stats.equal > 0);

        let modified_rows: Vec<_> = app
            .diff
            .side_rows
            .iter()
            .filter(|r| r.kind == RowKind::Modified)
            .collect();
        assert!(!modified_rows.is_empty());
        for row in modified_rows {
            assert!(!row.left_spans.is_empty() || row.left_text.is_empty());
            assert!(!row.right_spans.is_empty() || row.right_text.is_empty());
            assert!(
                row.left_spans.iter().any(|s| s.changed)
                    || row.right_spans.iter().any(|s| s.changed)
            );
        }
    }

    #[test]
    fn intraline_spans_partition_utf8_cleanly() {
        let left = "pub const QUANTUM: u64 = 10; // 한글 테스트";
        let right = "pub const QUANTUM: u64 = 12; // 한글 변경됨";
        let (ls, rs) = compute_intraline_spans(left, right);

        let mut pos = 0;
        for sp in &ls {
            assert_eq!(sp.start, pos);
            assert!(left.is_char_boundary(sp.start));
            assert!(left.is_char_boundary(sp.end));
            assert!(sp.end > sp.start);
            pos = sp.end;
        }
        assert_eq!(pos, left.len());

        let mut rpos = 0;
        for sp in &rs {
            assert_eq!(sp.start, rpos);
            assert!(right.is_char_boundary(sp.start));
            assert!(right.is_char_boundary(sp.end));
            assert!(sp.end > sp.start);
            rpos = sp.end;
        }
        assert_eq!(rpos, right.len());
        assert!(ls.iter().any(|s| !s.changed) && ls.iter().any(|s| s.changed));
        assert!(rs.iter().any(|s| !s.changed) && rs.iter().any(|s| s.changed));
    }

    #[test]
    fn ignore_whitespace_collapses_whitespace_only_hunk() {
        let mut app = DiffMergeApp::new();
        let before = app.diff.hunks.len();
        assert!(!app.ignore_whitespace);
        assert!(app.toggle_ignore_whitespace());
        assert!(app.ignore_whitespace);
        assert!(
            app.diff.hunks.len() < before,
            "toggling ignore_whitespace should drop whitespace-only hunk (before {}, after {})",
            before,
            app.diff.hunks.len()
        );
        // Toggle back restores exact hunk count
        assert!(app.toggle_ignore_whitespace());
        assert_eq!(app.diff.hunks.len(), before);
    }

    #[test]
    fn hunk_navigation_wraps_forward_and_backward() {
        let mut app = DiffMergeApp::new();
        let n = app.diff.hunks.len();
        assert!(n >= 3);
        assert_eq!(app.active_hunk, Some(0));

        assert!(app.next_hunk());
        assert_eq!(app.active_hunk, Some(1));

        assert!(app.prev_hunk());
        assert_eq!(app.active_hunk, Some(0));

        // Wrap backwards from 0 -> n - 1
        assert!(app.prev_hunk());
        assert_eq!(app.active_hunk, Some(n - 1));

        // Wrap forwards from n - 1 -> 0
        assert!(app.next_hunk());
        assert_eq!(app.active_hunk, Some(0));
    }

    #[test]
    fn merge_left_to_right_resolves_all_hunks_to_identical() {
        let mut app = DiffMergeApp::new();
        let initial_hunks = app.diff.hunks.len();
        assert!(initial_hunks > 0);

        for _ in 0..initial_hunks {
            assert!(app.merge_active_left_to_right());
        }
        assert!(app.diff.hunks.is_empty());
        assert_eq!(app.active_hunk, None);
        assert_eq!(app.left_lines, app.right_lines);
        assert_eq!(app.unified_patch_text(), "");
        assert!(app.right_dirty);

        // Undo restores the last merged hunk
        assert!(app.undo());
        assert_eq!(app.diff.hunks.len(), 1);
    }

    #[test]
    fn merge_right_to_left_resolves_all_hunks_to_identical() {
        let mut app = DiffMergeApp::new();
        app.load_builtin_preset(Preset::ConfigDiff);
        let initial_hunks = app.diff.hunks.len();
        assert!(initial_hunks >= 3);

        for _ in 0..initial_hunks {
            assert!(app.merge_active_right_to_left());
        }
        assert!(app.diff.hunks.is_empty());
        assert_eq!(app.left_lines, app.right_lines);
    }

    #[test]
    fn swap_sides_exchanges_names_and_content() {
        let mut app = DiffMergeApp::new();
        let orig_l_name = app.left_name.clone();
        let orig_r_name = app.right_name.clone();
        let orig_l = app.left_lines.clone();
        let orig_r = app.right_lines.clone();

        assert!(app.swap_sides());
        assert_eq!(app.left_name, orig_r_name);
        assert_eq!(app.right_name, orig_l_name);
        assert_eq!(app.left_lines, orig_r);
        assert_eq!(app.right_lines, orig_l);

        // Swapping back restores original order
        assert!(app.swap_sides());
        assert_eq!(app.left_name, orig_l_name);
        assert_eq!(app.left_lines, orig_l);
    }

    #[test]
    fn unified_patch_format_contains_headers_and_hunk_ranges() {
        let app = DiffMergeApp::new();
        let patch = app.unified_patch_text();
        assert!(patch.starts_with("--- a/scheduler_v1.rs\n+++ b/scheduler_v2.rs\n"));
        assert!(patch.contains("@@ -"));
        assert!(patch.contains("\n-pub const QUANTUM_TICKS: u64 = 10;\n"));
        assert!(patch.contains("\n+pub const QUANTUM_TICKS: u64 = 12;\n"));
    }

    #[test]
    fn empty_and_single_side_files_never_panic() {
        let mut app = DiffMergeApp::new();
        app.load_external_pair("empty_a.txt", "", "empty_b.txt", "", Preset::HomeSamples, "Empty");
        assert!(app.diff.hunks.is_empty());
        assert_eq!(app.active_hunk, None);
        assert!(!app.next_hunk());
        assert!(!app.merge_active_left_to_right());

        app.load_external_pair(
            "empty.txt",
            "",
            "added.txt",
            "line one\r\nline two\r\n",
            Preset::HomeSamples,
            "Insert only",
        );
        assert_eq!(app.diff.hunks.len(), 1);
        assert_eq!(app.diff.stats.added, 2);
        assert!(app.merge_active_right_to_left());
        assert_eq!(app.left_lines, alloc::vec![String::from("line one"), String::from("line two")]);
        assert!(app.diff.hunks.is_empty());
    }

    #[test]
    fn hit_test_and_clicks_cover_toolbar_and_hunk_cards() {
        let mut app = DiffMergeApp::new();
        let uni = layout::tab_unified_rect();
        assert_eq!(app.hit_test(uni.left + 4, uni.top + 4), Some(HitTarget::TabUnified));
        let eff = app.handle_click(HitTarget::TabUnified, uni.top + 4);
        assert!(eff.changed);
        assert_eq!(app.view_mode, ViewMode::UnifiedPatch);

        let save = layout::btn_save_right_rect();
        assert_eq!(app.hit_test(save.left + 4, save.top + 4), Some(HitTarget::SaveRight));
        let eff_save = app.handle_click(HitTarget::SaveRight, save.top + 4);
        assert!(eff_save.save_merged);

        // Out-of-bounds click returns None safely
        assert_eq!(app.hit_test(-10, -10), None);
        assert_eq!(app.hit_test(9999, 9999), None);

        // Hunk card click selects that hunk
        let card1 = layout::hunk_card_rect(1);
        assert_eq!(app.hit_test(card1.left + 5, card1.top + 5), Some(HitTarget::HunkCard(1)));
        let eff_h = app.handle_click(HitTarget::HunkCard(1), card1.top + 5);
        assert!(eff_h.changed);
        assert_eq!(app.active_hunk, Some(1));
    }

    #[test]
    fn sliding_hunk_window_tracks_active_hunk_when_many_hunks_exist() {
        let mut app = DiffMergeApp::new();
        assert!(app.diff.hunks.len() > MAX_VISIBLE_HUNK_CARDS);
        let last = app.diff.hunks.len() - 1;
        assert!(app.select_hunk(last));
        let (ws, we) = app.visible_hunk_window();
        assert_eq!(we - ws, MAX_VISIBLE_HUNK_CARDS);
        assert!(last >= ws && last < we);

        // Ctrl+C triggers copy_patch effect
        let eff = app.handle_ascii(b'c', true);
        assert!(eff.copy_patch);
    }
}
