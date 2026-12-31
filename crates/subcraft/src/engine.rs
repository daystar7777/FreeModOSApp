//! SubCraft — Core document state machine, 24-level Undo/Redo, cue timing tools,
//! search/filtering, playback stepping, and `FsBackend` save/load/export.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::formats::{
    export_ass, export_ffmpeg_script, export_project_json, export_srt, export_vtt, parse_ass,
    parse_project_json, parse_srt, parse_vtt, ProjectData,
};
use crate::model::{
    AlignMode, AspectMode, Cue, FocusField, StylePreset, DEFAULT_NEW_CUE_MS, MIN_CUE_DURATION_MS,
    SHOWCASE_DURATION_MS,
};
use crate::showcase::{
    build_showcase_cues, default_project_path, SHOWCASE_INITIAL_CUE, SHOWCASE_INITIAL_PLAYHEAD_MS,
    SHOWCASE_TITLE,
};

pub const MAX_UNDO: usize = 24;
pub const MAX_VISIBLE_CUE_ROWS: usize = 8;
pub const MIN_TIMELINE_ZOOM: u32 = 1;
pub const MAX_TIMELINE_ZOOM: u32 = 4;

pub const EXPORT_SRT_PATH: &str = "/home/subtitles.srt";
pub const EXPORT_ASS_PATH: &str = "/home/subtitles.ass";
pub const EXPORT_VTT_PATH: &str = "/home/subtitles.vtt";
pub const EXPORT_FFMPEG_PATH: &str = "/home/subtitles_burnin.sh";

#[derive(Debug, Clone)]
struct DocSnapshot {
    title: String,
    cues: Vec<Cue>,
    selected_cue: usize,
    playhead_ms: u32,
    aspect: AspectMode,
    preset: StylePreset,
    align: AlignMode,
    show_box: bool,
    karaoke_active: bool,
}

pub struct SubDocument {
    pub title: String,
    pub cues: Vec<Cue>,
    pub selected_cue: usize,
    pub playhead_ms: u32,
    pub playing: bool,
    pub aspect: AspectMode,
    pub preset: StylePreset,
    pub align: AlignMode,
    pub show_box: bool,
    pub karaoke_active: bool,
    pub search_query: String,
    pub list_scroll: usize,
    pub timeline_zoom: u32,
    pub file_path: String,
    pub focus: FocusField,
    pub dirty: bool,
    pub status: String,
    pub sem_log: SemanticLogger,
    clock_ms: u64,
    undo_stack: Vec<DocSnapshot>,
    redo_stack: Vec<DocSnapshot>,
}

impl SubDocument {
    /// Open PAUSED on the 10-cue Korean+English YouTube Shorts/Trailer showcase
    /// with active cue #3 (index 2) selected and playhead inside cue #3.
    pub fn new() -> Self {
        let cues = build_showcase_cues();
        let mut sem_log = SemanticLogger::new("subcraft");
        sem_log.record(
            0,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "subcraft",
            "10 bilingual cues loaded (paused)",
        );
        Self {
            title: String::from(SHOWCASE_TITLE),
            cues,
            selected_cue: SHOWCASE_INITIAL_CUE,
            playhead_ms: SHOWCASE_INITIAL_PLAYHEAD_MS,
            playing: false,
            aspect: AspectMode::Wide16x9,
            preset: StylePreset::ShortsBoldPop,
            align: AlignMode::Bottom,
            show_box: true,
            karaoke_active: true,
            search_query: String::new(),
            list_scroll: 0,
            timeline_zoom: 1,
            file_path: default_project_path(),
            focus: FocusField::None,
            dirty: false,
            status: String::from(
                "Ready — 10 bilingual cues loaded (Cue #3 active, paused). Space=Play, Ctrl+Z/Y=Undo/Redo",
            ),
            sem_log,
            clock_ms: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.clock_ms = ts_ms;
    }

    pub fn clock_ms(&self) -> u64 {
        self.clock_ms
    }

    fn snapshot(&self) -> DocSnapshot {
        DocSnapshot {
            title: self.title.clone(),
            cues: self.cues.clone(),
            selected_cue: self.selected_cue,
            playhead_ms: self.playhead_ms,
            aspect: self.aspect,
            preset: self.preset,
            align: self.align,
            show_box: self.show_box,
            karaoke_active: self.karaoke_active,
        }
    }

    fn restore(&mut self, snap: DocSnapshot) {
        self.title = snap.title;
        self.cues = snap.cues;
        self.selected_cue = snap.selected_cue.min(self.cues.len().saturating_sub(1));
        self.playhead_ms = snap.playhead_ms;
        self.aspect = snap.aspect;
        self.preset = snap.preset;
        self.align = snap.align;
        self.show_box = snap.show_box;
        self.karaoke_active = snap.karaoke_active;
        self.ensure_selected_visible();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
        self.dirty = true;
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
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(self.snapshot());
        self.restore(prev);
        self.dirty = true;
        self.status = format!("Undo ({} steps left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.restore(next);
        self.dirty = true;
        self.status = format!("Redo ({} steps left)", self.redo_stack.len());
        true
    }

    fn reindex_cues(&mut self) {
        for (i, cue) in self.cues.iter_mut().enumerate() {
            cue.id = (i + 1) as u32;
        }
    }

    pub fn active_cue(&self) -> Option<&Cue> {
        self.cues.get(self.selected_cue)
    }

    /// Cue whose time interval contains the current playhead (for live stage monitor).
    pub fn cue_at_playhead(&self) -> Option<(usize, &Cue)> {
        self.cues
            .iter()
            .enumerate()
            .find(|(_, c)| c.contains_ms(self.playhead_ms))
    }

    /// Total timeline span in milliseconds (minimum 32s for showcase readability).
    pub fn total_duration_ms(&self) -> u32 {
        let max_end = self.cues.iter().map(|c| c.end_ms).max().unwrap_or(0);
        max_end.max(SHOWCASE_DURATION_MS)
    }

    /// Visible timeline window `(view_start_ms, view_dur_ms)` accounting for `timeline_zoom`.
    pub fn timeline_window(&self) -> (u32, u32) {
        let total = self.total_duration_ms();
        let zoom = self.timeline_zoom.clamp(MIN_TIMELINE_ZOOM, MAX_TIMELINE_ZOOM);
        let view_dur = (total / zoom).max(4_000).min(total);
        if view_dur >= total {
            return (0, total);
        }
        let half = view_dur / 2;
        let max_start = total.saturating_sub(view_dur);
        let start = self.playhead_ms.saturating_sub(half).min(max_start);
        (start, view_dur)
    }

    /// Indices into `self.cues` matching the current `search_query`.
    pub fn filtered_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim();
        if q.is_empty() {
            return (0..self.cues.len()).collect();
        }
        let q_lower = ascii_lower(q);
        self.cues
            .iter()
            .enumerate()
            .filter(|(_, cue)| {
                ascii_lower(&cue.text).contains(&q_lower)
                    || ascii_lower(&cue.speaker).contains(&q_lower)
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn visible_filtered_slice(&self) -> Vec<usize> {
        let all = self.filtered_indices();
        let start = self.list_scroll.min(all.len());
        let end = (start + MAX_VISIBLE_CUE_ROWS).min(all.len());
        all[start..end].to_vec()
    }

    pub fn ensure_selected_visible(&mut self) {
        let filtered = self.filtered_indices();
        if filtered.is_empty() {
            self.list_scroll = 0;
            return;
        }
        if let Some(pos) = filtered.iter().position(|&idx| idx == self.selected_cue) {
            if pos < self.list_scroll {
                self.list_scroll = pos;
            } else if pos >= self.list_scroll + MAX_VISIBLE_CUE_ROWS {
                self.list_scroll = pos + 1 - MAX_VISIBLE_CUE_ROWS;
            }
        }
        let max_scroll = filtered.len().saturating_sub(MAX_VISIBLE_CUE_ROWS);
        if self.list_scroll > max_scroll {
            self.list_scroll = max_scroll;
        }
    }

    pub fn scroll_list(&mut self, delta: i32) {
        let total = self.filtered_indices().len();
        let max_scroll = total.saturating_sub(MAX_VISIBLE_CUE_ROWS);
        if delta < 0 {
            self.list_scroll = self.list_scroll.saturating_sub((-delta) as usize);
        } else {
            self.list_scroll = (self.list_scroll + delta as usize).min(max_scroll);
        }
    }

    // ========================================================================
    // Project Lifecycle
    // ========================================================================

    pub fn new_blank_project(&mut self) {
        self.push_undo();
        self.playing = false;
        self.title = String::from("Untitled Captions");
        self.cues = alloc::vec![Cue::new(
            1,
            0,
            3_000,
            "Speaker",
            "새 자막을 입력하세요\nType your first subtitle here",
        )];
        self.selected_cue = 0;
        self.playhead_ms = 500;
        self.search_query.clear();
        self.list_scroll = 0;
        self.status = String::from("Created new blank subtitle project");
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.playing = false;
        self.title = String::from(SHOWCASE_TITLE);
        self.cues = build_showcase_cues();
        self.selected_cue = SHOWCASE_INITIAL_CUE;
        self.playhead_ms = SHOWCASE_INITIAL_PLAYHEAD_MS;
        self.search_query.clear();
        self.list_scroll = 0;
        self.aspect = AspectMode::Wide16x9;
        self.preset = StylePreset::ShortsBoldPop;
        self.align = AlignMode::Bottom;
        self.show_box = true;
        self.karaoke_active = true;
        self.status = String::from("Reloaded 10-cue Korean+English Shorts Trailer showcase");
    }

    // ========================================================================
    // Navigation, Transport & Timeline Seeking
    // ========================================================================

    pub fn select_cue(&mut self, idx: usize) {
        if idx >= self.cues.len() {
            return;
        }
        self.selected_cue = idx;
        let cue = &self.cues[idx];
        // Keep playhead inside cue if it isn't already, positioned 30% into cue for instant karaoke preview
        if !cue.contains_ms(self.playhead_ms) {
            self.playhead_ms = cue.start_ms + (cue.duration_ms() * 3) / 10;
        }
        self.ensure_selected_visible();
        self.status = format!("Selected Cue #{} ({})", idx + 1, self.cues[idx].speaker);
    }

    pub fn prev_cue(&mut self) {
        if self.selected_cue > 0 {
            self.select_cue(self.selected_cue - 1);
        }
    }

    pub fn next_cue(&mut self) {
        if self.selected_cue + 1 < self.cues.len() {
            self.select_cue(self.selected_cue + 1);
        }
    }

    pub fn seek_start(&mut self) {
        self.playhead_ms = 0;
        if !self.cues.is_empty() {
            self.selected_cue = 0;
            self.ensure_selected_visible();
        }
        self.status = String::from("Seeked to 00:00:00,000");
    }

    pub fn seek_end(&mut self) {
        if let Some(last) = self.cues.last() {
            self.selected_cue = self.cues.len() - 1;
            self.playhead_ms = last.start_ms + last.duration_ms() / 2;
            self.ensure_selected_visible();
        } else {
            self.playhead_ms = self.total_duration_ms();
        }
        self.status = format!("Seeked to Cue #{}", self.selected_cue + 1);
    }

    pub fn seek_ms(&mut self, ms: u32) {
        let clamped = ms.min(self.total_duration_ms());
        self.playhead_ms = clamped;
        if let Some((idx, _)) = self.cues.iter().enumerate().find(|(_, c)| c.contains_ms(clamped)) {
            self.selected_cue = idx;
            self.ensure_selected_visible();
        }
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.status = if self.playing {
            String::from("Playing timeline preview...")
        } else {
            String::from("Paused")
        };
    }

    pub fn step_playback(&mut self, delta_ms: u32) -> bool {
        if !self.playing {
            return false;
        }
        let total = self.total_duration_ms();
        let next = self.playhead_ms.saturating_add(delta_ms);
        self.playhead_ms = if next >= total { 0 } else { next };
        if let Some((idx, _)) = self
            .cues
            .iter()
            .enumerate()
            .find(|(_, c)| c.contains_ms(self.playhead_ms))
        {
            if idx != self.selected_cue {
                self.selected_cue = idx;
                self.ensure_selected_visible();
            }
        }
        true
    }

    pub fn adjust_timeline_zoom(&mut self, delta: i32) {
        let cur = self.timeline_zoom as i32;
        let next = (cur + delta).clamp(MIN_TIMELINE_ZOOM as i32, MAX_TIMELINE_ZOOM as i32) as u32;
        self.set_timeline_zoom(next);
    }

    pub fn set_timeline_zoom(&mut self, zoom: u32) {
        let next = zoom.clamp(MIN_TIMELINE_ZOOM, MAX_TIMELINE_ZOOM);
        if next != self.timeline_zoom {
            self.timeline_zoom = next;
            self.status = format!("Timeline zoom: {}%", next * 100);
        }
    }

    // ========================================================================
    // Stage & Style Controls
    // ========================================================================

    pub fn set_aspect(&mut self, aspect: AspectMode) {
        if self.aspect != aspect {
            self.push_undo();
            self.aspect = aspect;
            self.status = format!("Stage aspect switched to {}", aspect.label());
        }
    }

    pub fn set_preset(&mut self, preset: StylePreset) {
        if self.preset != preset {
            self.push_undo();
            self.preset = preset;
            self.status = format!("Style preset: {}", preset.spec().name);
        }
    }

    pub fn set_align(&mut self, align: AlignMode) {
        if self.align != align {
            self.push_undo();
            self.align = align;
            self.status = format!("Caption alignment: {}", align.label());
        }
    }

    pub fn toggle_box(&mut self) {
        self.push_undo();
        self.show_box = !self.show_box;
        self.status = format!(
            "Caption backdrop box: {}",
            if self.show_box { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_karaoke(&mut self) {
        self.push_undo();
        self.karaoke_active = !self.karaoke_active;
        self.status = format!(
            "Kinetic active-word highlight: {}",
            if self.karaoke_active { "ON" } else { "OFF" }
        );
    }

    // ========================================================================
    // Cue Editing & Timing Tools
    // ========================================================================

    pub fn add_cue(&mut self) {
        self.push_undo();
        let insert_idx = if self.cues.is_empty() {
            0
        } else {
            (self.selected_cue + 1).min(self.cues.len())
        };
        let start_ms = if insert_idx > 0 {
            self.cues[insert_idx - 1].end_ms.saturating_add(150)
        } else {
            0
        };
        let end_ms = if let Some(next_cue) = self.cues.get(insert_idx) {
            if next_cue.start_ms > start_ms.saturating_add(MIN_CUE_DURATION_MS + 100) {
                next_cue.start_ms.saturating_sub(100)
            } else {
                start_ms.saturating_add(DEFAULT_NEW_CUE_MS)
            }
        } else {
            start_ms.saturating_add(DEFAULT_NEW_CUE_MS)
        };
        let new_cue = Cue::new(
            (insert_idx + 1) as u32,
            start_ms,
            end_ms,
            "Host",
            "새 자막 큐\nNew subtitle cue",
        );
        self.cues.insert(insert_idx, new_cue);
        self.reindex_cues();
        self.selected_cue = insert_idx;
        self.playhead_ms = start_ms + 300;
        self.ensure_selected_visible();
        self.status = format!("Added Cue #{} ({} total)", insert_idx + 1, self.cues.len());
    }

    pub fn duplicate_cue(&mut self) {
        let Some(src) = self.cues.get(self.selected_cue).cloned() else {
            return;
        };
        self.push_undo();
        let dur = src.duration_ms();
        let start_ms = src.end_ms.saturating_add(100);
        let end_ms = start_ms.saturating_add(dur);
        let dup = Cue::new(0, start_ms, end_ms, &src.speaker, &src.text);
        let idx = self.selected_cue + 1;
        self.cues.insert(idx, dup);
        self.reindex_cues();
        self.selected_cue = idx;
        self.playhead_ms = start_ms + dur / 3;
        self.ensure_selected_visible();
        self.status = format!("Duplicated Cue #{} -> #{}", idx, idx + 1);
    }

    pub fn delete_cue(&mut self) {
        if self.cues.len() <= 1 {
            self.status = String::from("Cannot delete the last remaining cue");
            return;
        }
        self.push_undo();
        let removed_num = self.selected_cue + 1;
        self.cues.remove(self.selected_cue);
        self.reindex_cues();
        if self.selected_cue >= self.cues.len() {
            self.selected_cue = self.cues.len() - 1;
        }
        let cue = &self.cues[self.selected_cue];
        self.playhead_ms = cue.start_ms + cue.duration_ms() / 3;
        self.ensure_selected_visible();
        self.status = format!("Deleted Cue #{} ({} cues left)", removed_num, self.cues.len());
    }

    /// Split active cue at its temporal midpoint and split its text cleanly.
    pub fn split_cue(&mut self) -> bool {
        let Some(cur) = self.cues.get(self.selected_cue).cloned() else {
            return false;
        };
        let dur = cur.duration_ms();
        if dur < MIN_CUE_DURATION_MS * 2 {
            self.status = String::from("Cue too short to split (min 400ms)");
            return false;
        }
        self.push_undo();
        let mid_ms = cur.start_ms + dur / 2;
        let (part_a, part_b) = split_cue_text(&cur.text);

        self.cues[self.selected_cue].end_ms = mid_ms;
        self.cues[self.selected_cue].text = part_a;

        let second = Cue::new(0, mid_ms, cur.end_ms, &cur.speaker, &part_b);
        self.cues.insert(self.selected_cue + 1, second);
        self.reindex_cues();
        self.playhead_ms = cur.start_ms + (mid_ms - cur.start_ms) / 2;
        self.ensure_selected_visible();
        self.status = format!(
            "Split Cue #{} at midpoint ({} cues total)",
            self.selected_cue + 1,
            self.cues.len()
        );
        true
    }

    /// Merge active cue with the immediately following cue.
    pub fn merge_with_next(&mut self) -> bool {
        if self.selected_cue + 1 >= self.cues.len() {
            self.status = String::from("No next cue to merge with");
            return false;
        }
        self.push_undo();
        let next = self.cues.remove(self.selected_cue + 1);
        let cur = &mut self.cues[self.selected_cue];
        cur.end_ms = next.end_ms.max(cur.end_ms);
        let a = cur.text.trim();
        let b = next.text.trim();
        cur.text = match (a.is_empty(), b.is_empty()) {
            (false, false) => format!("{a}\n{b}"),
            (true, false) => String::from(b),
            _ => String::from(a),
        };
        self.reindex_cues();
        self.ensure_selected_visible();
        self.status = format!(
            "Merged Cue #{} with next ({} cues total)",
            self.selected_cue + 1,
            self.cues.len()
        );
        true
    }

    /// Shift ALL cues by `delta_ms` (e.g., `-500` or `+500`), preserving cue durations when clamped at 0.
    pub fn shift_all(&mut self, delta_ms: i32) {
        if self.cues.is_empty() || delta_ms == 0 {
            return;
        }
        self.push_undo();
        if delta_ms < 0 {
            let sub = (-delta_ms) as u32;
            for cue in &mut self.cues {
                let dur = cue.duration_ms();
                cue.start_ms = cue.start_ms.saturating_sub(sub);
                cue.end_ms = cue.start_ms.saturating_add(dur);
            }
            self.playhead_ms = self.playhead_ms.saturating_sub(sub);
        } else {
            let add = delta_ms as u32;
            for cue in &mut self.cues {
                cue.start_ms = cue.start_ms.saturating_add(add);
                cue.end_ms = cue.end_ms.saturating_add(add);
            }
            self.playhead_ms = self.playhead_ms.saturating_add(add);
        }
        let sign = if delta_ms > 0 { "+" } else { "" };
        self.status = format!("Shifted all {} cues by {}{}ms", self.cues.len(), sign, delta_ms);
    }

    /// Nudge active cue's start timestamp by `delta_ms` (`±100ms`).
    pub fn nudge_start(&mut self, delta_ms: i32) {
        let Some(cur) = self.cues.get(self.selected_cue) else {
            return;
        };
        let max_start = cur.end_ms.saturating_sub(MIN_CUE_DURATION_MS);
        let new_start = if delta_ms < 0 {
            cur.start_ms.saturating_sub((-delta_ms) as u32)
        } else {
            cur.start_ms.saturating_add(delta_ms as u32).min(max_start)
        };
        if new_start == cur.start_ms {
            return;
        }
        self.push_undo();
        self.cues[self.selected_cue].start_ms = new_start;
        if self.playhead_ms < new_start {
            self.playhead_ms = new_start;
        }
        self.status = format!("Cue #{} start nudged ({:+}ms)", self.selected_cue + 1, delta_ms);
    }

    /// Nudge active cue's end timestamp by `delta_ms` (`±100ms`).
    pub fn nudge_end(&mut self, delta_ms: i32) {
        let Some(cur) = self.cues.get(self.selected_cue) else {
            return;
        };
        let min_end = cur.start_ms.saturating_add(MIN_CUE_DURATION_MS);
        let new_end = if delta_ms < 0 {
            cur.end_ms.saturating_sub((-delta_ms) as u32).max(min_end)
        } else {
            cur.end_ms.saturating_add(delta_ms as u32)
        };
        if new_end == cur.end_ms {
            return;
        }
        self.push_undo();
        self.cues[self.selected_cue].end_ms = new_end;
        if self.playhead_ms >= new_end {
            self.playhead_ms = new_end.saturating_sub(10);
        }
        self.status = format!("Cue #{} end nudged ({:+}ms)", self.selected_cue + 1, delta_ms);
    }

    pub fn set_active_cue_text(&mut self, text: &str) {
        if self.selected_cue >= self.cues.len() {
            return;
        }
        if self.cues[self.selected_cue].text != text {
            self.push_undo();
            self.cues[self.selected_cue].text = String::from(text);
            self.status = format!("Updated Cue #{} text", self.selected_cue + 1);
        }
    }

    pub fn set_active_cue_speaker(&mut self, speaker: &str) {
        if self.selected_cue >= self.cues.len() {
            return;
        }
        let cleaned = speaker.trim();
        if !cleaned.is_empty() && self.cues[self.selected_cue].speaker != cleaned {
            self.push_undo();
            self.cues[self.selected_cue].speaker = String::from(cleaned);
            self.status = format!("Updated Cue #{} speaker: {}", self.selected_cue + 1, cleaned);
        }
    }

    pub fn set_search_query(&mut self, query: &str) {
        self.search_query = String::from(query);
        self.list_scroll = 0;
        let count = self.filtered_indices().len();
        if self.search_query.trim().is_empty() {
            self.status = format!("Filter cleared ({} cues)", self.cues.len());
        } else {
            self.status = format!("Search '{}': {} matching cues", self.search_query, count);
        }
    }

    pub fn clear_search(&mut self) {
        if !self.search_query.is_empty() {
            self.set_search_query("");
            self.ensure_selected_visible();
        }
    }

    // ========================================================================
    // Filesystem Save / Load / Export (`studio_io::FsBackend`)
    // ========================================================================

    pub fn to_project_data(&self) -> ProjectData {
        ProjectData {
            title: self.title.clone(),
            aspect: self.aspect,
            preset: self.preset,
            align: self.align,
            show_box: self.show_box,
            karaoke_active: self.karaoke_active,
            playhead_ms: self.playhead_ms,
            selected_cue: self.selected_cue,
            cues: self.cues.clone(),
        }
    }

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let ts = self.clock_ms;
        let path = String::from(self.file_path.trim());
        if path.is_empty() {
            self.sem_log
                .log_error(ts, 0, "file.save", "project", "File path is empty");
            return Err(String::from("File path is empty"));
        }
        let payload = if path.ends_with(".srt") {
            export_srt(&self.cues)
        } else if path.ends_with(".ass") {
            export_ass(&self.title, self.aspect, self.preset, self.align, self.show_box, &self.cues)
        } else if path.ends_with(".vtt") {
            export_vtt(self.align, &self.cues)
        } else {
            export_project_json(&self.to_project_data())
        };
        if let Err(e) = fs.write_file(&path, payload.as_bytes()) {
            self.sem_log.log_error(ts, 0, "file.save", &path, &e);
            return Err(e);
        }
        self.dirty = false;
        self.status = format!("Saved {} ({} bytes)", path, payload.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "file.save",
            &path,
            &format!("{} bytes, {} cues", payload.len(), self.cues.len()),
        );
        Ok(())
    }

    pub fn load_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let ts = self.clock_ms;
        let path = String::from(self.file_path.trim());
        if path.is_empty() {
            self.sem_log
                .log_error(ts, 0, "file.load", "project", "File path is empty");
            return Err(String::from("File path is empty"));
        }
        let bytes = match fs.read_file(&path, 512 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(ts, 0, "file.load", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let msg = String::from("File is not valid UTF-8");
                self.sem_log.log_error(ts, 0, "file.load", &path, &msg);
                return Err(msg);
            }
        };

        let trimmed = text.trim_start_matches('\u{FEFF}').trim_start();
        if path.ends_with(".sub.json") || path.ends_with(".json") || trimmed.starts_with('{') {
            let proj = match parse_project_json(text) {
                Ok(p) => p,
                Err(e) => {
                    self.sem_log.log_error(ts, 0, "file.load", &path, &e);
                    return Err(e);
                }
            };
            self.push_undo();
            self.playing = false;
            self.title = proj.title;
            self.aspect = proj.aspect;
            self.preset = proj.preset;
            self.align = proj.align;
            self.show_box = proj.show_box;
            self.karaoke_active = proj.karaoke_active;
            self.cues = proj.cues;
            self.selected_cue = proj.selected_cue.min(self.cues.len().saturating_sub(1));
            self.playhead_ms = proj.playhead_ms;
            self.search_query.clear();
            self.ensure_selected_visible();
            self.dirty = false;
            self.status = format!("Loaded project {} ({} cues)", path, self.cues.len());
            self.sem_log.log_file(
                ts,
                LogActor::App,
                "file.load",
                &path,
                &format!("project loaded ({} cues)", self.cues.len()),
            );
            return Ok(());
        }

        let cues = if path.ends_with(".ass") || trimmed.contains("[Events]") || trimmed.contains("Dialogue:") {
            match parse_ass(text) {
                Ok(c) => c,
                Err(e) => {
                    self.sem_log.log_error(ts, 0, "file.load", &path, &e);
                    return Err(e);
                }
            }
        } else if path.ends_with(".vtt") || trimmed.starts_with("WEBVTT") {
            match parse_vtt(text) {
                Ok(c) => c,
                Err(e) => {
                    self.sem_log.log_error(ts, 0, "file.load", &path, &e);
                    return Err(e);
                }
            }
        } else {
            match parse_srt(text) {
                Ok(c) => c,
                Err(e) => {
                    self.sem_log.log_error(ts, 0, "file.load", &path, &e);
                    return Err(e);
                }
            }
        };

        self.push_undo();
        self.playing = false;
        self.cues = cues;
        self.selected_cue = 0;
        self.playhead_ms = self.cues.first().map(|c| c.start_ms + 100).unwrap_or(0);
        self.search_query.clear();
        self.list_scroll = 0;
        self.dirty = false;
        self.status = format!("Imported {} ({} cues)", path, self.cues.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "file.load",
            &path,
            &format!("imported {} cues", self.cues.len()),
        );
        Ok(())
    }

    pub fn export_srt_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let ts = self.clock_ms;
        let srt = export_srt(&self.cues);
        if let Err(e) = fs.write_file(EXPORT_SRT_PATH, srt.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.srt", EXPORT_SRT_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported SRT -> {} ({} bytes)", EXPORT_SRT_PATH, srt.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.srt",
            EXPORT_SRT_PATH,
            &format!("{} bytes, {} cues", srt.len(), self.cues.len()),
        );
        Ok(())
    }

    pub fn export_ass_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let ts = self.clock_ms;
        let ass = export_ass(
            &self.title,
            self.aspect,
            self.preset,
            self.align,
            self.show_box,
            &self.cues,
        );
        if let Err(e) = fs.write_file(EXPORT_ASS_PATH, ass.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.ass", EXPORT_ASS_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported ASS -> {} ({} bytes)", EXPORT_ASS_PATH, ass.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.ass",
            EXPORT_ASS_PATH,
            &format!("{} bytes, {} cues", ass.len(), self.cues.len()),
        );
        Ok(())
    }

    pub fn export_vtt_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let ts = self.clock_ms;
        let vtt = export_vtt(self.align, &self.cues);
        if let Err(e) = fs.write_file(EXPORT_VTT_PATH, vtt.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.vtt", EXPORT_VTT_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported WebVTT -> {} ({} bytes)", EXPORT_VTT_PATH, vtt.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.vtt",
            EXPORT_VTT_PATH,
            &format!("{} bytes, {} cues", vtt.len(), self.cues.len()),
        );
        Ok(())
    }

    pub fn export_ffmpeg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let ts = self.clock_ms;
        let ass = export_ass(
            &self.title,
            self.aspect,
            self.preset,
            self.align,
            self.show_box,
            &self.cues,
        );
        let srt = export_srt(&self.cues);
        if let Err(e) = fs.write_file(EXPORT_ASS_PATH, ass.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.ffmpeg", EXPORT_ASS_PATH, &e);
            return Err(e);
        }
        if let Err(e) = fs.write_file(EXPORT_SRT_PATH, srt.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.ffmpeg", EXPORT_SRT_PATH, &e);
            return Err(e);
        }
        let sh = export_ffmpeg_script(
            &self.title,
            self.aspect,
            self.preset,
            EXPORT_ASS_PATH,
            EXPORT_SRT_PATH,
        );
        if let Err(e) = fs.write_file(EXPORT_FFMPEG_PATH, sh.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.ffmpeg", EXPORT_FFMPEG_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Exported FFmpeg burn-in script -> {} ({} bytes)",
            EXPORT_FFMPEG_PATH,
            sh.len()
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.ffmpeg",
            EXPORT_FFMPEG_PATH,
            &format!("{} bytes (+ASS/SRT)", sh.len()),
        );
        Ok(())
    }
}

fn ascii_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        out.push(ch.to_ascii_lowercase());
    }
    out
}

fn split_cue_text(text: &str) -> (String, String) {
    if let Some((a, b)) = text.split_once('\n') {
        let a_t = a.trim();
        let b_t = b.trim();
        if !a_t.is_empty() && !b_t.is_empty() {
            return (String::from(a_t), String::from(b_t));
        }
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() >= 2 {
        let mid = words.len() / 2;
        return (words[..mid].join(" "), words[mid..].join(" "));
    }
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.len() >= 2 {
        let mid = chars.len() / 2;
        let a: String = chars[..mid].iter().collect();
        let b: String = chars[mid..].iter().collect();
        return (a, b);
    }
    (String::from(text.trim()), String::from(text.trim()))
}
