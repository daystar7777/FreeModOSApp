//! Core pure-logic media engine for MediaPlay Studio (`no_std + alloc`, zero float).
//!
//! Handles playlist management, mpv-style playback timeline & A-B looping, chapter markers,
//! SubRip (.srt) parsing/sync/editing/export, M3U playlist export/import, local PPM/BMP
//! visual frame decoding, and safe session persistence serialization.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

use crate::layout::{
    InspectorTab, CHAPTER_VISIBLE_ROWS, PLAYLIST_VISIBLE_ROWS, SUBTITLE_VISIBLE_ROWS,
};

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

pub const SPEED_STEPS_PCT: [u32; 6] = [50, 75, 100, 125, 150, 200];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

impl MediaKind {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Video => "VID",
            Self::Audio => "AUD",
            Self::Image => "IMG",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScenePreset {
    NeonSkyline,
    AlpineHorizon,
    LoFiStudio,
    KeynoteDeck,
    SynthwaveGrid,
    ExternalImage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopMode {
    Off,
    One,
    All,
}

impl LoopMode {
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::One,
            Self::One => Self::All,
            Self::All => Self::Off,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Loop:Off",
            Self::One => "Loop:1",
            Self::All => "Loop:All",
        }
    }

    pub const fn tag(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::One => "one",
            Self::All => "all",
        }
    }

    pub fn from_tag(s: &str) -> Self {
        match s.trim() {
            "one" => Self::One,
            "all" => Self::All,
            _ => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbLoop {
    Off,
    StartOnly(u64),
    Range { a_ms: u64, b_ms: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditFocus {
    None,
    SubtitleText,
    ChapterTitle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    pub start_ms: u64,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SrtCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGB24 pixels (width * height * 3).
    pub rgb: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct MediaItem {
    pub id: u32,
    pub title: String,
    pub path: String,
    pub kind: MediaKind,
    pub codec: String,
    pub resolution: String,
    pub fps: u32,
    pub duration_ms: u64,
    pub scene: ScenePreset,
    pub chapters: Vec<Chapter>,
    pub subtitles: Vec<SrtCue>,
    pub preview_image: Option<DecodedImage>,
}

impl MediaItem {
    pub fn frame_duration_ms(&self) -> u64 {
        let f = self.fps.max(1) as u64;
        (1000 / f).max(16)
    }

    pub fn active_chapter_index(&self, pos_ms: u64) -> Option<usize> {
        if self.chapters.is_empty() {
            return None;
        }
        let mut best = 0usize;
        for (i, ch) in self.chapters.iter().enumerate() {
            if ch.start_ms <= pos_ms {
                best = i;
            } else {
                break;
            }
        }
        Some(best)
    }

    pub fn chapter_end_ms(&self, idx: usize) -> u64 {
        if idx + 1 < self.chapters.len() {
            self.chapters[idx + 1].start_ms
        } else {
            self.duration_ms
        }
    }

    pub fn active_cue_index(&self, pos_ms: u64, sub_delay_ms: i64) -> Option<usize> {
        let eff = (pos_ms as i64).saturating_add(sub_delay_ms);
        if eff < 0 {
            return None;
        }
        let t = eff as u64;
        self.subtitles
            .iter()
            .position(|c| t >= c.start_ms && t < c.end_ms)
    }

    pub fn sort_chapters(&mut self) {
        self.chapters.sort_by_key(|c| c.start_ms);
    }

    pub fn sort_subtitles(&mut self) {
        self.subtitles.sort_by_key(|c| (c.start_ms, c.end_ms));
    }

    pub fn slug(&self) -> String {
        let mut out = String::new();
        for ch in self.title.chars() {
            if ch.is_ascii_alphanumeric() {
                out.push(ch.to_ascii_lowercase());
            } else if (ch == ' ' || ch == '-' || ch == '_') && !out.ends_with('_') && !out.is_empty()
            {
                out.push('_');
            }
            if out.len() >= 24 {
                break;
            }
        }
        if out.is_empty() {
            format!("track_{}", self.id)
        } else {
            out
        }
    }
}

pub struct PlayerState {
    pub items: Vec<MediaItem>,
    pub active_idx: usize,
    pub position_ms: u64,
    pub playing: bool,
    pub speed_idx: usize,
    pub loop_mode: LoopMode,
    pub ab_loop: AbLoop,
    pub volume: u8,
    pub muted: bool,
    pub subtitles_enabled: bool,
    pub sub_delay_ms: i64,
    pub osd_level: u8, // 0 = off, 1 = compact, 2 = stats
    pub shuffle: bool,
    pub tab: InspectorTab,

    pub pl_scroll: usize,
    pub sub_scroll: usize,
    pub ch_scroll: usize,

    pub selected_cue: usize,
    pub selected_chapter: usize,
    pub edit_focus: EditFocus,
    pub edit_buf: String,

    pub status_msg: String,
    pub dirty: bool,
    pub sem_log: SemanticLogger,
    next_id: u32,
    shuffle_seed: u32,
    sample_counter: u32,
}

impl PlayerState {
    pub fn new() -> Self {
        let items = starter_playlist();
        let next_id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let mut sem_log = SemanticLogger::new("mediaplay");
        let start_detail = format!("tracks={} vol=85% speed=1.00x", items.len());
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
            "mediaplay",
            &start_detail,
        );
        // Start paused on Track 1 at 00:18.500 (Chapter 2 + active SRT cue visible immediately!)
        let mut st = Self {
            items,
            active_idx: 0,
            position_ms: 18_500,
            playing: false,
            speed_idx: 2, // 1.00x
            loop_mode: LoopMode::All,
            ab_loop: AbLoop::Off,
            volume: 85,
            muted: false,
            subtitles_enabled: true,
            sub_delay_ms: 0,
            osd_level: 1,
            shuffle: false,
            tab: InspectorTab::Playlist,
            pl_scroll: 0,
            sub_scroll: 0,
            ch_scroll: 0,
            selected_cue: 2,
            selected_chapter: 1,
            edit_focus: EditFocus::None,
            edit_buf: String::new(),
            status_msg: String::from("Ready • 5 studio tracks loaded • Click Play or press Space"),
            dirty: false,
            sem_log,
            next_id,
            shuffle_seed: 0x5A17_9C31,
            sample_counter: 1,
        };
        st.sync_editor_buffers();
        st
    }

    pub fn current(&self) -> Option<&MediaItem> {
        self.items.get(self.active_idx)
    }

    pub fn current_mut(&mut self) -> Option<&mut MediaItem> {
        self.items.get_mut(self.active_idx)
    }

    pub fn speed_pct(&self) -> u32 {
        SPEED_STEPS_PCT
            .get(self.speed_idx)
            .copied()
            .unwrap_or(100)
    }

    pub fn speed_label(&self) -> &'static str {
        match self.speed_pct() {
            50 => "0.50x",
            75 => "0.75x",
            100 => "1.00x",
            125 => "1.25x",
            150 => "1.50x",
            200 => "2.00x",
            _ => "1.00x",
        }
    }

    pub fn toggle_play(&mut self) {
        self.set_playing(!self.playing);
    }

    pub fn set_playing(&mut self, play: bool) {
        if self.items.is_empty() {
            self.playing = false;
            return;
        }
        if let Some(cur) = self.current() {
            if play && self.position_ms >= cur.duration_ms {
                self.position_ms = 0;
            }
        }
        self.playing = play;
        self.status_msg = if self.playing {
            format!("Playing at {} • {}", self.speed_label(), self.current_title())
        } else {
            format!("Paused at {}", format_clock_ms(self.position_ms))
        };
    }

    pub fn current_title(&self) -> &str {
        self.current()
            .map(|i| i.title.as_str())
            .unwrap_or("No media")
    }

    /// Advance wall-clock playback by `dt_ms` (scaled by current playback speed).
    /// Returns `true` if timeline state changed.
    pub fn tick_ms(&mut self, dt_ms: u64) -> bool {
        if !self.playing || dt_ms == 0 || self.items.is_empty() {
            return false;
        }
        let dur = self.items[self.active_idx].duration_ms.max(1);
        let scaled = ((dt_ms as u128 * self.speed_pct() as u128) / 100) as u64;
        let step = scaled.max(1);
        let mut next_pos = self.position_ms.saturating_add(step);

        // Enforce A-B loop before track end
        if let AbLoop::Range { a_ms, b_ms } = self.ab_loop {
            if b_ms > a_ms && next_pos >= b_ms {
                let span = b_ms - a_ms;
                next_pos = a_ms + ((next_pos - b_ms) % span);
                self.position_ms = next_pos;
                self.sync_active_chapter_selection();
                return true;
            }
        }

        if next_pos >= dur {
            match self.loop_mode {
                LoopMode::One => {
                    self.position_ms = next_pos % dur;
                }
                LoopMode::All => {
                    self.next_track_internal(true);
                }
                LoopMode::Off => {
                    if self.active_idx + 1 < self.items.len() {
                        self.next_track_internal(false);
                    } else {
                        self.position_ms = dur;
                        self.playing = false;
                        self.status_msg = String::from("Playback finished (end of playlist)");
                    }
                }
            }
        } else {
            self.position_ms = next_pos;
            self.sync_active_chapter_selection();
        }
        true
    }

    fn sync_active_chapter_selection(&mut self) {
        if let Some(cur) = self.current() {
            if let Some(ci) = cur.active_chapter_index(self.position_ms) {
                if self.edit_focus != EditFocus::ChapterTitle {
                    self.selected_chapter = ci;
                }
            }
        }
    }

    pub fn select_track(&mut self, idx: usize) {
        if idx >= self.items.len() {
            return;
        }
        self.active_idx = idx;
        self.position_ms = 0;
        self.ab_loop = AbLoop::Off;
        self.selected_cue = 0;
        self.selected_chapter = 0;
        self.sub_scroll = 0;
        self.ch_scroll = 0;
        self.edit_focus = EditFocus::None;
        self.ensure_playlist_visible();
        self.sync_editor_buffers();
        self.status_msg = format!("Loaded track #{}: {}", idx + 1, self.items[idx].title);
    }

    pub fn next_track(&mut self) {
        self.next_track_internal(true);
    }

    fn next_track_internal(&mut self, wrap: bool) {
        if self.items.is_empty() {
            return;
        }
        let next = if self.shuffle && self.items.len() > 1 {
            self.shuffle_seed = self
                .shuffle_seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            let mut pick = (self.shuffle_seed as usize) % self.items.len();
            if pick == self.active_idx {
                pick = (pick + 1) % self.items.len();
            }
            pick
        } else if self.active_idx + 1 < self.items.len() {
            self.active_idx + 1
        } else if wrap {
            0
        } else {
            self.active_idx
        };
        self.select_track(next);
    }

    pub fn prev_track(&mut self) {
        if self.items.is_empty() {
            return;
        }
        // Standard mpv/media-player behavior: if > 3s into track, restart track; else previous.
        if self.position_ms > 3_000 {
            self.position_ms = 0;
            self.status_msg = format!("Restarted {}", self.current_title());
            return;
        }
        let prev = if self.active_idx == 0 {
            self.items.len() - 1
        } else {
            self.active_idx - 1
        };
        self.select_track(prev);
    }

    pub fn seek_to(&mut self, pos_ms: u64) {
        let Some(cur) = self.current() else {
            return;
        };
        let clamped = pos_ms.min(cur.duration_ms);
        self.position_ms = clamped;
        self.sync_active_chapter_selection();
        if let Some(cue_i) = self
            .current()
            .and_then(|c| c.active_cue_index(clamped, self.sub_delay_ms))
        {
            if self.edit_focus != EditFocus::SubtitleText {
                self.selected_cue = cue_i;
                self.ensure_subtitle_visible();
                self.sync_editor_buffers();
            }
        }
    }

    pub fn seek_rel(&mut self, delta_ms: i64) {
        let Some(cur) = self.current() else {
            return;
        };
        let target = (self.position_ms as i64)
            .saturating_add(delta_ms)
            .clamp(0, cur.duration_ms as i64) as u64;
        self.seek_to(target);
        self.status_msg = format!("Seek -> {}", format_clock_ms(self.position_ms));
    }

    pub fn seek_ratio_milli(&mut self, milli: u32) {
        let Some(cur) = self.current() else {
            return;
        };
        let pos = ((cur.duration_ms as u128 * milli.min(1000) as u128) / 1000) as u64;
        self.seek_to(pos);
        self.status_msg = format!("Seek -> {}", format_clock_ms(self.position_ms));
    }

    pub fn frame_step(&mut self, forward: bool) {
        let Some(cur) = self.current() else {
            return;
        };
        let step = cur.frame_duration_ms() as i64;
        self.playing = false;
        self.seek_rel(if forward { step } else { -step });
        self.status_msg = format!(
            "Frame step {} -> {}",
            if forward { "+1" } else { "-1" },
            format_clock_ms(self.position_ms)
        );
    }

    pub fn next_chapter(&mut self) {
        let Some(cur) = self.current() else {
            return;
        };
        if cur.chapters.is_empty() {
            return;
        }
        let next = cur
            .chapters
            .iter()
            .enumerate()
            .find(|(_, c)| c.start_ms > self.position_ms.saturating_add(200))
            .map(|(i, c)| (i, c.start_ms, c.title.clone()));
        if let Some((i, t, name)) = next {
            self.position_ms = t;
            self.selected_chapter = i;
            self.ensure_chapter_visible();
            self.sync_editor_buffers();
            self.status_msg = format!("Chapter {}: {}", i + 1, name);
        } else {
            self.status_msg = String::from("Already in final chapter");
        }
    }

    pub fn prev_chapter(&mut self) {
        let Some(cur) = self.current() else {
            return;
        };
        if cur.chapters.is_empty() {
            return;
        }
        let cur_idx = cur.active_chapter_index(self.position_ms).unwrap_or(0);
        let target_idx = if self.position_ms > cur.chapters[cur_idx].start_ms.saturating_add(1_500)
        {
            cur_idx
        } else {
            cur_idx.saturating_sub(1)
        };
        let t = cur.chapters[target_idx].start_ms;
        let name = cur.chapters[target_idx].title.clone();
        self.position_ms = t;
        self.selected_chapter = target_idx;
        self.ensure_chapter_visible();
        self.sync_editor_buffers();
        self.status_msg = format!("Chapter {}: {}", target_idx + 1, name);
    }

    pub fn jump_to_chapter(&mut self, idx: usize) {
        let Some(cur) = self.current() else {
            return;
        };
        let Some(ch) = cur.chapters.get(idx) else {
            return;
        };
        let t = ch.start_ms;
        let name = ch.title.clone();
        self.selected_chapter = idx;
        self.position_ms = t;
        self.sync_editor_buffers();
        self.status_msg = format!("Jumped to Ch {}: {}", idx + 1, name);
    }

    pub fn add_chapter_at_playhead(&mut self) {
        let pos = self.position_ms;
        let Some(cur) = self.current_mut() else {
            return;
        };
        if cur.chapters.len() >= 32 {
            self.status_msg = String::from("Maximum 32 chapters reached for track");
            return;
        }
        let num = cur.chapters.len() + 1;
        let title = format!("Marker {} ({})", num, format_short_clock_ms(pos));
        cur.chapters.push(Chapter {
            start_ms: pos,
            title: title.clone(),
        });
        cur.sort_chapters();
        let new_idx = cur
            .chapters
            .iter()
            .position(|c| c.start_ms == pos && c.title == title)
            .unwrap_or(0);
        self.selected_chapter = new_idx;
        self.dirty = true;
        self.ensure_chapter_visible();
        self.sync_editor_buffers();
        self.status_msg = format!("Added chapter at {}", format_clock_ms(pos));
    }

    pub fn delete_selected_chapter(&mut self) {
        let idx = self.selected_chapter;
        let Some(cur) = self.current_mut() else {
            return;
        };
        if cur.chapters.len() <= 1 || idx >= cur.chapters.len() {
            self.status_msg = String::from("At least one chapter marker is kept");
            return;
        }
        let removed = cur.chapters.remove(idx);
        let new_len = cur.chapters.len();
        if self.selected_chapter >= new_len {
            self.selected_chapter = new_len.saturating_sub(1);
        }
        self.dirty = true;
        self.ensure_chapter_visible();
        self.sync_editor_buffers();
        self.status_msg = format!("Removed chapter '{}'", removed.title);
    }

    pub fn apply_chapter_rename(&mut self) {
        let trimmed = self.edit_buf.trim().to_string();
        if trimmed.is_empty() {
            self.edit_focus = EditFocus::None;
            self.sync_editor_buffers();
            self.status_msg = String::from("Chapter title cannot be empty");
            return;
        }
        let idx = self.selected_chapter;
        if let Some(cur) = self.current_mut() {
            if let Some(ch) = cur.chapters.get_mut(idx) {
                ch.title = trimmed.clone();
                self.dirty = true;
                self.status_msg = format!("Renamed chapter #{} -> {}", idx + 1, trimmed);
            }
        }
        self.edit_focus = EditFocus::None;
    }

    pub fn cycle_speed(&mut self) {
        self.speed_idx = (self.speed_idx + 1) % SPEED_STEPS_PCT.len();
        self.status_msg = format!("Playback speed: {}", self.speed_label());
    }

    pub fn set_speed_pct(&mut self, pct: u32) -> bool {
        let Some(idx) = SPEED_STEPS_PCT.iter().position(|&p| p == pct) else {
            return false;
        };
        self.speed_idx = idx;
        self.status_msg = format!("Playback speed: {}", self.speed_label());
        true
    }

    pub fn step_speed(&mut self, faster: bool) {
        if faster {
            if self.speed_idx + 1 < SPEED_STEPS_PCT.len() {
                self.speed_idx += 1;
            }
        } else if self.speed_idx > 0 {
            self.speed_idx -= 1;
        }
        self.status_msg = format!("Playback speed: {}", self.speed_label());
    }

    pub fn cycle_loop_mode(&mut self) {
        self.set_loop_mode(self.loop_mode.next());
    }

    pub fn set_loop_mode(&mut self, mode: LoopMode) {
        self.loop_mode = mode;
        self.status_msg = format!("Loop mode: {}", self.loop_mode.label());
    }

    pub fn clear_ab_loop(&mut self) {
        self.ab_loop = AbLoop::Off;
        self.status_msg = String::from("A-B loop cleared");
    }

    pub fn cycle_ab_loop(&mut self) {
        let pos = self.position_ms;
        self.ab_loop = match self.ab_loop {
            AbLoop::Off => {
                self.status_msg = format!("A-B loop start A set at {}", format_clock_ms(pos));
                AbLoop::StartOnly(pos)
            }
            AbLoop::StartOnly(a) => {
                let (lo, hi) = if pos > a.saturating_add(300) {
                    (a, pos)
                } else if a > pos.saturating_add(300) {
                    (pos, a)
                } else {
                    let dur = self.current().map(|c| c.duration_ms).unwrap_or(pos + 5_000);
                    (a, (a + 5_000).min(dur))
                };
                self.status_msg = format!(
                    "A-B loop active: {} -> {}",
                    format_short_clock_ms(lo),
                    format_short_clock_ms(hi)
                );
                AbLoop::Range { a_ms: lo, b_ms: hi }
            }
            AbLoop::Range { .. } => {
                self.status_msg = String::from("A-B loop cleared");
                AbLoop::Off
            }
        };
    }

    pub fn toggle_mute(&mut self) {
        self.set_muted(!self.muted);
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.status_msg = if self.muted {
            String::from("Audio muted")
        } else {
            format!("Volume {}%", self.volume)
        };
    }

    pub fn set_volume(&mut self, vol: u8) {
        self.volume = vol.min(100);
        if self.volume > 0 {
            self.muted = false;
        }
        self.status_msg = format!("Volume {}%", self.volume);
    }

    pub fn adjust_volume(&mut self, delta: i32) {
        let v = (self.volume as i32 + delta).clamp(0, 100) as u8;
        self.set_volume(v);
    }

    pub fn toggle_subtitles(&mut self) {
        self.set_subtitles_enabled(!self.subtitles_enabled);
    }

    pub fn set_subtitles_enabled(&mut self, enabled: bool) {
        self.subtitles_enabled = enabled;
        self.status_msg = if self.subtitles_enabled {
            String::from("Subtitles (SRT) enabled")
        } else {
            String::from("Subtitles (SRT) hidden")
        };
    }

    pub fn adjust_sub_delay(&mut self, delta_ms: i64) {
        self.set_sub_delay_ms(self.sub_delay_ms + delta_ms);
    }

    pub fn set_sub_delay_ms(&mut self, delay_ms: i64) {
        self.sub_delay_ms = delay_ms.clamp(-30_000, 30_000);
        self.status_msg = format!("Subtitle sync delay: {:+}ms", self.sub_delay_ms);
    }

    pub fn cycle_osd(&mut self) {
        self.set_osd_level((self.osd_level + 1) % 3);
    }

    pub fn set_osd_level(&mut self, level: u8) {
        self.osd_level = level.min(2);
        self.status_msg = match self.osd_level {
            0 => String::from("OSD overlay: Off"),
            1 => String::from("OSD overlay: Compact"),
            _ => String::from("OSD overlay: mpv Tech Stats"),
        };
    }

    pub fn toggle_shuffle(&mut self) {
        self.set_shuffle(!self.shuffle);
    }

    pub fn set_shuffle(&mut self, shuffle: bool) {
        self.shuffle = shuffle;
        self.status_msg = if self.shuffle {
            String::from("Playlist shuffle: ON")
        } else {
            String::from("Playlist shuffle: OFF")
        };
    }

    pub fn switch_tab(&mut self, tab: InspectorTab) {
        self.tab = tab;
        self.edit_focus = EditFocus::None;
        self.sync_editor_buffers();
        self.status_msg = match tab {
            InspectorTab::Playlist => {
                format!("Inspector: Playlist ({} tracks)", self.items.len())
            }
            InspectorTab::Subtitles => {
                let n = self.current().map(|c| c.subtitles.len()).unwrap_or(0);
                format!("Inspector: Subtitles ({n} SRT cues)")
            }
            InspectorTab::Chapters => {
                let n = self.current().map(|c| c.chapters.len()).unwrap_or(0);
                format!("Inspector: Chapters ({n} markers)")
            }
        };
    }

    pub fn select_cue(&mut self, idx: usize) {
        let Some(cur) = self.current() else {
            return;
        };
        let Some(cue) = cur.subtitles.get(idx) else {
            return;
        };
        let start = cue.start_ms;
        self.selected_cue = idx;
        self.position_ms = start;
        self.sync_active_chapter_selection();
        self.ensure_subtitle_visible();
        self.sync_editor_buffers();
        self.status_msg = format!(
            "Selected SRT cue #{} ({})",
            idx + 1,
            format_short_clock_ms(start)
        );
    }

    pub fn add_cue_at_playhead(&mut self) {
        let pos = self.position_ms;
        let Some(cur) = self.current_mut() else {
            return;
        };
        if cur.subtitles.len() >= 128 {
            self.status_msg = String::from("Cue limit (128) reached");
            return;
        }
        let end = (pos + 3_500).min(cur.duration_ms.max(pos + 500));
        let cue = SrtCue {
            start_ms: pos,
            end_ms: end,
            text: format!("New subtitle cue at {}", format_short_clock_ms(pos)),
        };
        cur.subtitles.push(cue);
        cur.sort_subtitles();
        let idx = cur
            .subtitles
            .iter()
            .position(|c| c.start_ms == pos && c.end_ms == end)
            .unwrap_or(0);
        self.selected_cue = idx;
        self.dirty = true;
        self.ensure_subtitle_visible();
        self.sync_editor_buffers();
        self.status_msg = format!("Added SRT cue #{} at {}", idx + 1, format_clock_ms(pos));
    }

    pub fn delete_selected_cue(&mut self) {
        let idx = self.selected_cue;
        let Some(cur) = self.current_mut() else {
            return;
        };
        if idx >= cur.subtitles.len() {
            return;
        }
        cur.subtitles.remove(idx);
        let new_len = cur.subtitles.len();
        if self.selected_cue >= new_len {
            self.selected_cue = new_len.saturating_sub(1);
        }
        self.dirty = true;
        self.ensure_subtitle_visible();
        self.sync_editor_buffers();
        self.status_msg = format!("Deleted SRT cue #{}", idx + 1);
    }

    pub fn shift_all_cues(&mut self, delta_ms: i64) {
        let Some(cur) = self.current_mut() else {
            return;
        };
        let dur = cur.duration_ms.max(1_000);
        for cue in &mut cur.subtitles {
            let s = (cue.start_ms as i64 + delta_ms).clamp(0, dur as i64) as u64;
            let e = (cue.end_ms as i64 + delta_ms).clamp((s + 200) as i64, (dur + 5_000) as i64)
                as u64;
            cue.start_ms = s;
            cue.end_ms = e;
        }
        self.dirty = true;
        self.status_msg = format!("Shifted all SRT cues by {:+}ms", delta_ms);
    }

    pub fn nudge_selected_cue(&mut self, start_delta: i64, end_delta: i64) {
        let idx = self.selected_cue;
        let Some(cur) = self.current_mut() else {
            return;
        };
        let dur = cur.duration_ms.max(1_000);
        let Some((ns, ne, txt)) = cur.subtitles.get_mut(idx).map(|cue| {
            let ns = (cue.start_ms as i64 + start_delta).clamp(0, dur as i64) as u64;
            let ne = (cue.end_ms as i64 + end_delta).clamp((ns + 250) as i64, (dur + 5_000) as i64)
                as u64;
            cue.start_ms = ns;
            cue.end_ms = ne;
            (ns, ne, cue.text.clone())
        }) else {
            return;
        };
        cur.sort_subtitles();
        let new_idx = cur
            .subtitles
            .iter()
            .position(|c| c.start_ms == ns && c.end_ms == ne && c.text == txt)
            .unwrap_or(idx.min(cur.subtitles.len().saturating_sub(1)));
        self.selected_cue = new_idx;
        self.dirty = true;
        self.ensure_subtitle_visible();
        self.sync_editor_buffers();
        self.status_msg = format!(
            "Cue #{}: {} -> {}",
            new_idx + 1,
            format_short_clock_ms(ns),
            format_short_clock_ms(ne)
        );
    }

    pub fn sync_selected_cue_to_playhead(&mut self) {
        let idx = self.selected_cue;
        let pos = self.position_ms;
        let Some(cur) = self.current_mut() else {
            return;
        };
        let dur = cur.duration_ms.max(1_000);
        let Some((ns, ne, txt)) = cur.subtitles.get_mut(idx).map(|cue| {
            let span = cue.end_ms.saturating_sub(cue.start_ms).max(1_500);
            cue.start_ms = pos;
            cue.end_ms = (pos + span).min(dur.max(pos + 500));
            (cue.start_ms, cue.end_ms, cue.text.clone())
        }) else {
            return;
        };
        cur.sort_subtitles();
        let new_idx = cur
            .subtitles
            .iter()
            .position(|c| c.start_ms == ns && c.end_ms == ne && c.text == txt)
            .unwrap_or(idx.min(cur.subtitles.len().saturating_sub(1)));
        self.selected_cue = new_idx;
        self.dirty = true;
        self.ensure_subtitle_visible();
        self.sync_editor_buffers();
        self.status_msg = format!(
            "Snapped cue #{} start to {}",
            new_idx + 1,
            format_clock_ms(pos)
        );
    }

    pub fn sync_editor_buffers(&mut self) {
        match self.tab {
            InspectorTab::Subtitles => {
                self.edit_buf = self
                    .current()
                    .and_then(|c| c.subtitles.get(self.selected_cue))
                    .map(|cue| cue.text.replace('\n', " / "))
                    .unwrap_or_default();
            }
            InspectorTab::Chapters => {
                self.edit_buf = self
                    .current()
                    .and_then(|c| c.chapters.get(self.selected_chapter))
                    .map(|ch| ch.title.clone())
                    .unwrap_or_default();
            }
            InspectorTab::Playlist => {
                self.edit_buf.clear();
            }
        }
    }

    pub fn focus_edit(&mut self, focus: EditFocus) {
        match focus {
            EditFocus::SubtitleText => {
                let has_cue = self
                    .current()
                    .and_then(|c| c.subtitles.get(self.selected_cue))
                    .is_some();
                if !has_cue {
                    self.edit_focus = EditFocus::None;
                    self.status_msg = String::from("No SRT cue selected — click + Cue first");
                    return;
                }
                self.tab = InspectorTab::Subtitles;
                self.edit_focus = EditFocus::SubtitleText;
                self.sync_editor_buffers();
                self.status_msg = format!(
                    "Editing SRT cue #{} • Enter to finish, Esc to exit",
                    self.selected_cue + 1
                );
            }
            EditFocus::ChapterTitle => {
                let has_ch = self
                    .current()
                    .and_then(|c| c.chapters.get(self.selected_chapter))
                    .is_some();
                if !has_ch {
                    self.edit_focus = EditFocus::None;
                    self.status_msg = String::from("No chapter marker selected");
                    return;
                }
                self.tab = InspectorTab::Chapters;
                self.edit_focus = EditFocus::ChapterTitle;
                self.sync_editor_buffers();
                self.status_msg = format!(
                    "Renaming Chapter #{} • Enter to apply, Esc to cancel",
                    self.selected_chapter + 1
                );
            }
            EditFocus::None => {
                self.edit_focus = EditFocus::None;
                self.sync_editor_buffers();
            }
        }
    }

    pub fn cancel_edit(&mut self) {
        let was = self.edit_focus;
        self.edit_focus = EditFocus::None;
        self.sync_editor_buffers();
        self.status_msg = match was {
            EditFocus::ChapterTitle => String::from("Chapter rename cancelled"),
            EditFocus::SubtitleText => String::from("Exited subtitle cue editor"),
            EditFocus::None => self.status_msg.clone(),
        };
    }

    pub fn edit_clear(&mut self) {
        if self.edit_buf.is_empty() {
            return;
        }
        self.edit_buf.clear();
        if self.edit_focus == EditFocus::SubtitleText {
            self.commit_live_subtitle_edit();
        }
    }

    pub fn set_subtitle_text_direct(&mut self, raw: &str) -> bool {
        let has_cue = self
            .current()
            .and_then(|c| c.subtitles.get(self.selected_cue))
            .is_some();
        if !has_cue {
            return false;
        }
        let clean = app_semantic::sanitize_utf8(raw, 96);
        self.tab = InspectorTab::Subtitles;
        self.edit_focus = EditFocus::SubtitleText;
        self.edit_buf = clean;
        self.commit_live_subtitle_edit();
        self.status_msg = format!("Updated SRT cue #{} text", self.selected_cue + 1);
        true
    }

    pub fn set_chapter_title_direct(&mut self, raw: &str) -> bool {
        let clean = app_semantic::sanitize_utf8(raw, 96);
        let trimmed = clean.trim();
        if trimmed.is_empty() {
            return false;
        }
        let idx = self.selected_chapter;
        let Some(cur) = self.current_mut() else {
            return false;
        };
        let Some(ch) = cur.chapters.get_mut(idx) else {
            return false;
        };
        ch.title = String::from(trimmed);
        self.tab = InspectorTab::Chapters;
        self.edit_focus = EditFocus::None;
        self.edit_buf = String::from(trimmed);
        self.dirty = true;
        self.status_msg = format!("Renamed chapter #{} -> {}", idx + 1, trimmed);
        true
    }

    /// Move selection up (`delta < 0`) or down (`delta > 0`) in the active inspector list.
    pub fn step_active_list(&mut self, delta: i32) {
        if delta == 0 {
            return;
        }
        match self.tab {
            InspectorTab::Playlist => {
                if self.items.is_empty() {
                    return;
                }
                let next = (self.active_idx as i32 + delta)
                    .clamp(0, (self.items.len() - 1) as i32) as usize;
                if next != self.active_idx {
                    self.select_track(next);
                }
            }
            InspectorTab::Subtitles => {
                let len = self.current().map(|c| c.subtitles.len()).unwrap_or(0);
                if len == 0 {
                    return;
                }
                let next = (self.selected_cue as i32 + delta).clamp(0, (len - 1) as i32) as usize;
                if next != self.selected_cue {
                    self.select_cue(next);
                }
            }
            InspectorTab::Chapters => {
                let len = self.current().map(|c| c.chapters.len()).unwrap_or(0);
                if len == 0 {
                    return;
                }
                let next =
                    (self.selected_chapter as i32 + delta).clamp(0, (len - 1) as i32) as usize;
                if next != self.selected_chapter {
                    self.jump_to_chapter(next);
                }
            }
        }
    }

    /// Keyboard Tab / Shift+Tab focus cycle across inspector tabs and inline editors.
    pub fn cycle_tab_focus(&mut self, reverse: bool) {
        let has_cue = self
            .current()
            .and_then(|c| c.subtitles.get(self.selected_cue))
            .is_some();
        let has_ch = self
            .current()
            .and_then(|c| c.chapters.get(self.selected_chapter))
            .is_some();

        if !reverse {
            match (self.tab, self.edit_focus) {
                (InspectorTab::Playlist, _) => self.switch_tab(InspectorTab::Subtitles),
                (InspectorTab::Subtitles, EditFocus::None) if has_cue => {
                    self.focus_edit(EditFocus::SubtitleText);
                }
                (InspectorTab::Subtitles, _) => self.switch_tab(InspectorTab::Chapters),
                (InspectorTab::Chapters, EditFocus::None) if has_ch => {
                    self.focus_edit(EditFocus::ChapterTitle);
                }
                (InspectorTab::Chapters, _) => self.switch_tab(InspectorTab::Playlist),
            }
        } else {
            match (self.tab, self.edit_focus) {
                (InspectorTab::Playlist, _) => {
                    self.switch_tab(InspectorTab::Chapters);
                    if has_ch {
                        self.focus_edit(EditFocus::ChapterTitle);
                    }
                }
                (InspectorTab::Chapters, EditFocus::ChapterTitle) => {
                    self.switch_tab(InspectorTab::Chapters);
                }
                (InspectorTab::Chapters, _) => {
                    self.switch_tab(InspectorTab::Subtitles);
                    if has_cue {
                        self.focus_edit(EditFocus::SubtitleText);
                    }
                }
                (InspectorTab::Subtitles, EditFocus::SubtitleText) => {
                    self.switch_tab(InspectorTab::Subtitles);
                }
                (InspectorTab::Subtitles, _) => self.switch_tab(InspectorTab::Playlist),
            }
        }
    }

    /// Handle Escape outside edit mode: clear active A-B loop or step down OSD stats overlay.
    pub fn clear_or_escape(&mut self) -> bool {
        if !matches!(self.ab_loop, AbLoop::Off) {
            self.ab_loop = AbLoop::Off;
            self.status_msg = String::from("A-B loop cleared");
            return true;
        }
        if self.osd_level == 2 {
            self.osd_level = 1;
            self.status_msg = String::from("OSD overlay: Compact");
            return true;
        }
        false
    }

    pub fn edit_push_char(&mut self, ch: char) {
        if self.edit_buf.len() >= 96 {
            return;
        }
        self.edit_buf.push(ch);
        if self.edit_focus == EditFocus::SubtitleText {
            self.commit_live_subtitle_edit();
        }
    }

    pub fn edit_backspace(&mut self) {
        self.edit_buf.pop();
        if self.edit_focus == EditFocus::SubtitleText {
            self.commit_live_subtitle_edit();
        }
    }

    fn commit_live_subtitle_edit(&mut self) {
        let idx = self.selected_cue;
        let text = self.edit_buf.replace(" / ", "\n");
        if let Some(cur) = self.current_mut() {
            if let Some(cue) = cur.subtitles.get_mut(idx) {
                cue.text = text;
                self.dirty = true;
            }
        }
    }

    pub fn add_sample_item(&mut self) {
        let n = self.sample_counter;
        self.sample_counter = self.sample_counter.saturating_add(1);
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let preset = match n % 4 {
            0 => (
                MediaKind::Video,
                "H.265 MKV",
                "1920x1080",
                24,
                ScenePreset::NeonSkyline,
            ),
            1 => (
                MediaKind::Audio,
                "OPUS 48kHz",
                "Stereo",
                30,
                ScenePreset::LoFiStudio,
            ),
            2 => (
                MediaKind::Video,
                "VP9 WebM",
                "2560x1440",
                30,
                ScenePreset::AlpineHorizon,
            ),
            _ => (
                MediaKind::Audio,
                "FLAC 44kHz",
                "Stereo",
                30,
                ScenePreset::SynthwaveGrid,
            ),
        };
        let item = MediaItem {
            id,
            title: format!("Studio Clip #{n}"),
            path: format!("/home/media/studio_clip_{n}.mkv"),
            kind: preset.0,
            codec: String::from(preset.1),
            resolution: String::from(preset.2),
            fps: preset.3,
            duration_ms: 145_000,
            scene: preset.4,
            chapters: vec![
                Chapter {
                    start_ms: 0,
                    title: String::from("Opening Slate"),
                },
                Chapter {
                    start_ms: 48_000,
                    title: String::from("Main Sequence"),
                },
                Chapter {
                    start_ms: 105_000,
                    title: String::from("Outro Fade"),
                },
            ],
            subtitles: vec![
                SrtCue {
                    start_ms: 1_500,
                    end_ms: 7_500,
                    text: format!("Studio Clip #{n} — sync check passed."),
                },
                SrtCue {
                    start_ms: 48_500,
                    end_ms: 55_000,
                    text: String::from("Chapter 2 begins with calibrated audio."),
                },
            ],
            preview_image: None,
        };
        self.items.push(item);
        let new_idx = self.items.len() - 1;
        self.dirty = true;
        self.select_track(new_idx);
        self.status_msg = format!("Added Studio Clip #{n} to playlist");
    }

    pub fn move_active_track(&mut self, up: bool) {
        if self.items.len() < 2 {
            return;
        }
        if up && self.active_idx > 0 {
            self.items.swap(self.active_idx, self.active_idx - 1);
            self.active_idx -= 1;
            self.dirty = true;
            self.ensure_playlist_visible();
            self.status_msg = String::from("Moved active track up");
        } else if !up && self.active_idx + 1 < self.items.len() {
            self.items.swap(self.active_idx, self.active_idx + 1);
            self.active_idx += 1;
            self.dirty = true;
            self.ensure_playlist_visible();
            self.status_msg = String::from("Moved active track down");
        }
    }

    pub fn remove_active_track(&mut self) {
        if self.items.len() <= 1 {
            self.status_msg = String::from("Cannot remove the last playlist item");
            return;
        }
        let removed = self.items.remove(self.active_idx);
        if self.active_idx >= self.items.len() {
            self.active_idx = self.items.len() - 1;
        }
        self.position_ms = 0;
        self.ab_loop = AbLoop::Off;
        self.selected_cue = 0;
        self.selected_chapter = 0;
        self.dirty = true;
        self.ensure_playlist_visible();
        self.sync_editor_buffers();
        self.status_msg = format!("Removed '{}' from playlist", removed.title);
    }

    pub fn scroll_active_list(&mut self, delta: i32) {
        let (cur, max_s, _) = self.scroll_active_list_bounds();
        let next = (cur as i32 + delta).clamp(0, max_s as i32) as usize;
        self.set_active_list_scroll(next);
    }

    pub fn scroll_active_list_bounds(&self) -> (usize, usize, usize) {
        match self.tab {
            InspectorTab::Playlist => (
                self.pl_scroll,
                self.items.len().saturating_sub(PLAYLIST_VISIBLE_ROWS),
                PLAYLIST_VISIBLE_ROWS,
            ),
            InspectorTab::Subtitles => {
                let len = self.current().map(|c| c.subtitles.len()).unwrap_or(0);
                (
                    self.sub_scroll,
                    len.saturating_sub(SUBTITLE_VISIBLE_ROWS),
                    SUBTITLE_VISIBLE_ROWS,
                )
            }
            InspectorTab::Chapters => {
                let len = self.current().map(|c| c.chapters.len()).unwrap_or(0);
                (
                    self.ch_scroll,
                    len.saturating_sub(CHAPTER_VISIBLE_ROWS),
                    CHAPTER_VISIBLE_ROWS,
                )
            }
        }
    }

    pub fn set_active_list_scroll(&mut self, offset: usize) {
        let (_, max_s, _) = self.scroll_active_list_bounds();
        let clamped = offset.min(max_s);
        match self.tab {
            InspectorTab::Playlist => self.pl_scroll = clamped,
            InspectorTab::Subtitles => self.sub_scroll = clamped,
            InspectorTab::Chapters => self.ch_scroll = clamped,
        }
    }

    fn ensure_playlist_visible(&mut self) {
        if self.active_idx < self.pl_scroll {
            self.pl_scroll = self.active_idx;
        } else if self.active_idx >= self.pl_scroll + PLAYLIST_VISIBLE_ROWS {
            self.pl_scroll = self.active_idx + 1 - PLAYLIST_VISIBLE_ROWS;
        }
    }

    fn ensure_subtitle_visible(&mut self) {
        if self.selected_cue < self.sub_scroll {
            self.sub_scroll = self.selected_cue;
        } else if self.selected_cue >= self.sub_scroll + SUBTITLE_VISIBLE_ROWS {
            self.sub_scroll = self.selected_cue + 1 - SUBTITLE_VISIBLE_ROWS;
        }
    }

    fn ensure_chapter_visible(&mut self) {
        if self.selected_chapter < self.ch_scroll {
            self.ch_scroll = self.selected_chapter;
        } else if self.selected_chapter >= self.ch_scroll + CHAPTER_VISIBLE_ROWS {
            self.ch_scroll = self.selected_chapter + 1 - CHAPTER_VISIBLE_ROWS;
        }
    }

    /// Register a local file discovered during `/home` scanning.
    /// Returns `true` if a new item or subtitle track was added/updated.
    pub fn ingest_local_file(&mut self, path: &str, data: Option<&[u8]>) -> bool {
        let lower = path.to_ascii_lowercase();
        let file_name = path.rsplit('/').next().unwrap_or(path);
        let stem = file_name
            .rsplit_once('.')
            .map(|(s, _)| s)
            .unwrap_or(file_name);

        if lower.ends_with(".srt") {
            let Some(bytes) = data else {
                return false;
            };
            let Ok(text) = core::str::from_utf8(bytes) else {
                return false;
            };
            let cues = parse_srt(text);
            if cues.is_empty() {
                return false;
            }
            // Attach to active track if file is active.srt or matches slug, else attach to matching or create track
            if file_name.eq_ignore_ascii_case("active.srt") {
                if let Some(cur) = self.current_mut() {
                    cur.subtitles = cues;
                    self.selected_cue = 0;
                    self.sync_editor_buffers();
                    return true;
                }
            }
            for item in &mut self.items {
                if item.slug().eq_ignore_ascii_case(stem) {
                    item.subtitles = cues;
                    return true;
                }
            }
            if !self.items.iter().any(|i| i.path == path) {
                let dur = cues.last().map(|c| c.end_ms + 3_000).unwrap_or(60_000);
                let id = self.next_id;
                self.next_id += 1;
                self.items.push(MediaItem {
                    id,
                    title: format!("SRT: {stem}"),
                    path: String::from(path),
                    kind: MediaKind::Video,
                    codec: String::from("SRT Track"),
                    resolution: String::from("1280x720"),
                    fps: 24,
                    duration_ms: dur.max(15_000),
                    scene: ScenePreset::KeynoteDeck,
                    chapters: vec![Chapter {
                        start_ms: 0,
                        title: String::from("Subtitle Start"),
                    }],
                    subtitles: cues,
                    preview_image: None,
                });
                return true;
            }
            return false;
        }

        if lower.ends_with(".m3u") || lower.ends_with(".m3u8") {
            let Some(bytes) = data else {
                return false;
            };
            let Ok(text) = core::str::from_utf8(bytes) else {
                return false;
            };
            let entries = parse_m3u(text);
            let mut added = 0usize;
            for (title, entry_path, dur_sec) in entries {
                if self.items.iter().any(|i| i.path == entry_path) {
                    continue;
                }
                let id = self.next_id;
                self.next_id += 1;
                let kind = infer_media_kind(&entry_path);
                self.items.push(MediaItem {
                    id,
                    title,
                    path: entry_path,
                    kind,
                    codec: String::from("M3U Entry"),
                    resolution: if kind == MediaKind::Audio {
                        String::from("Stereo")
                    } else {
                        String::from("1920x1080")
                    },
                    fps: 24,
                    duration_ms: (dur_sec.max(30) as u64) * 1000,
                    scene: if kind == MediaKind::Audio {
                        ScenePreset::LoFiStudio
                    } else {
                        ScenePreset::NeonSkyline
                    },
                    chapters: vec![Chapter {
                        start_ms: 0,
                        title: String::from("Start"),
                    }],
                    subtitles: Vec::new(),
                    preview_image: None,
                });
                added += 1;
            }
            return added > 0;
        }

        if self.items.iter().any(|i| i.path == path) {
            return false;
        }

        if lower.ends_with(".ppm") || lower.ends_with(".bmp") {
            let decoded = data.and_then(decode_preview_image);
            let res = decoded
                .as_ref()
                .map(|im| format!("{}x{}", im.width, im.height))
                .unwrap_or_else(|| String::from("Image"));
            let codec = if lower.ends_with(".ppm") {
                "PPM P6"
            } else {
                "BMP RGB"
            };
            let id = self.next_id;
            self.next_id += 1;
            self.items.push(MediaItem {
                id,
                title: String::from(file_name),
                path: String::from(path),
                kind: MediaKind::Image,
                codec: String::from(codec),
                resolution: res,
                fps: 1,
                duration_ms: 15_000,
                scene: if decoded.is_some() {
                    ScenePreset::ExternalImage
                } else {
                    ScenePreset::AlpineHorizon
                },
                chapters: vec![Chapter {
                    start_ms: 0,
                    title: String::from("Frame 0"),
                }],
                subtitles: vec![SrtCue {
                    start_ms: 0,
                    end_ms: 15_000,
                    text: format!("Previewing local frame: {file_name}"),
                }],
                preview_image: decoded,
            });
            return true;
        }

        if let Some((kind, codec, scene)) = classify_media_extension(&lower) {
            let size_kb = data.map(|d| d.len() / 1024).unwrap_or(0);
            let id = self.next_id;
            self.next_id += 1;
            self.items.push(MediaItem {
                id,
                title: String::from(stem),
                path: String::from(path),
                kind,
                codec: String::from(codec),
                resolution: if size_kb > 0 {
                    format!("{size_kb} KiB")
                } else {
                    String::from("Local")
                },
                fps: 24,
                duration_ms: 180_000,
                scene,
                chapters: vec![
                    Chapter {
                        start_ms: 0,
                        title: String::from("Intro"),
                    },
                    Chapter {
                        start_ms: 60_000,
                        title: String::from("Part 2"),
                    },
                ],
                subtitles: vec![SrtCue {
                    start_ms: 1_000,
                    end_ms: 6_000,
                    text: format!("Loaded local media: {file_name}"),
                }],
                preview_image: None,
            });
            return true;
        }
        false
    }

    pub fn export_active_srt(&self) -> String {
        self.current()
            .map(|c| format_srt(&c.subtitles))
            .unwrap_or_default()
    }

    pub fn export_playlist_m3u(&self) -> String {
        format_m3u(&self.items)
    }

    pub fn serialize_state(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("active_idx={}\n", self.active_idx));
        out.push_str(&format!("position_ms={}\n", self.position_ms));
        out.push_str(&format!("speed_idx={}\n", self.speed_idx));
        out.push_str(&format!("loop_mode={}\n", self.loop_mode.tag()));
        out.push_str(&format!("volume={}\n", self.volume));
        out.push_str(&format!("muted={}\n", if self.muted { 1 } else { 0 }));
        out.push_str(&format!(
            "subtitles_enabled={}\n",
            if self.subtitles_enabled { 1 } else { 0 }
        ));
        out.push_str(&format!("sub_delay_ms={}\n", self.sub_delay_ms));
        out.push_str(&format!("osd_level={}\n", self.osd_level));
        out.push_str(&format!("shuffle={}\n", if self.shuffle { 1 } else { 0 }));
        if let Some(cur) = self.current() {
            for ch in &cur.chapters {
                let clean = ch.title.replace('\n', " ").replace('|', "/");
                out.push_str(&format!("chapter={}|{}\n", ch.start_ms, clean));
            }
        }
        out
    }

    pub fn apply_saved_state(&mut self, text: &str) {
        let mut saved_chapters: Vec<Chapter> = Vec::new();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                "active_idx" => {
                    if let Ok(idx) = v.parse::<usize>() {
                        if idx < self.items.len() {
                            self.active_idx = idx;
                        }
                    }
                }
                "position_ms" => {
                    if let Ok(ms) = v.parse::<u64>() {
                        self.position_ms = ms;
                    }
                }
                "speed_idx" => {
                    if let Ok(si) = v.parse::<usize>() {
                        if si < SPEED_STEPS_PCT.len() {
                            self.speed_idx = si;
                        }
                    }
                }
                "loop_mode" => self.loop_mode = LoopMode::from_tag(v),
                "volume" => {
                    if let Ok(vol) = v.parse::<u8>() {
                        self.volume = vol.min(100);
                    }
                }
                "muted" => self.muted = v == "1",
                "subtitles_enabled" => self.subtitles_enabled = v != "0",
                "sub_delay_ms" => {
                    if let Ok(d) = v.parse::<i64>() {
                        self.sub_delay_ms = d.clamp(-30_000, 30_000);
                    }
                }
                "osd_level" => {
                    if let Ok(o) = v.parse::<u8>() {
                        self.osd_level = o.min(2);
                    }
                }
                "shuffle" => self.shuffle = v == "1",
                "chapter" => {
                    if let Some((ms_s, title)) = v.split_once('|') {
                        if let Ok(start_ms) = ms_s.parse::<u64>() {
                            if !title.trim().is_empty() && saved_chapters.len() < 32 {
                                saved_chapters.push(Chapter {
                                    start_ms,
                                    title: String::from(title.trim()),
                                });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let clamp_dur = if let Some(cur) = self.current_mut() {
            if !saved_chapters.is_empty() {
                saved_chapters.sort_by_key(|c| c.start_ms);
                cur.chapters = saved_chapters;
            }
            Some(cur.duration_ms)
        } else {
            None
        };
        if let Some(dur) = clamp_dur {
            self.position_ms = self.position_ms.min(dur);
        }
        self.sync_active_chapter_selection();
        self.ensure_playlist_visible();
        self.sync_editor_buffers();
    }
}

fn infer_media_kind(path: &str) -> MediaKind {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".wav")
        || lower.ends_with(".flac")
        || lower.ends_with(".mp3")
        || lower.ends_with(".ogg")
        || lower.ends_with(".opus")
    {
        MediaKind::Audio
    } else if lower.ends_with(".ppm") || lower.ends_with(".bmp") || lower.ends_with(".png") {
        MediaKind::Image
    } else {
        MediaKind::Video
    }
}

fn classify_media_extension(lower: &str) -> Option<(MediaKind, &'static str, ScenePreset)> {
    if lower.ends_with(".mkv") {
        Some((MediaKind::Video, "MKV Video", ScenePreset::NeonSkyline))
    } else if lower.ends_with(".mp4") || lower.ends_with(".webm") {
        Some((MediaKind::Video, "MP4/WebM", ScenePreset::AlpineHorizon))
    } else if lower.ends_with(".avi") || lower.ends_with(".fmv") {
        Some((MediaKind::Video, "AVI/FMV", ScenePreset::KeynoteDeck))
    } else if lower.ends_with(".wav") || lower.ends_with(".flac") {
        Some((MediaKind::Audio, "PCM/FLAC", ScenePreset::LoFiStudio))
    } else if lower.ends_with(".mp3") || lower.ends_with(".ogg") || lower.ends_with(".opus") {
        Some((MediaKind::Audio, "Audio Stream", ScenePreset::SynthwaveGrid))
    } else {
        None
    }
}

/// Format milliseconds as `MM:SS.d` (e.g. `01:42.5`).
pub fn format_clock_ms(ms: u64) -> String {
    let total_sec = ms / 1000;
    let tenths = (ms % 1000) / 100;
    let mins = total_sec / 60;
    let secs = total_sec % 60;
    format!("{mins:02}:{secs:02}.{tenths}")
}

/// Format milliseconds as `MM:SS` (e.g. `01:42`).
pub fn format_short_clock_ms(ms: u64) -> String {
    let total_sec = ms / 1000;
    let mins = total_sec / 60;
    let secs = total_sec % 60;
    format!("{mins:02}:{secs:02}")
}

/// Format milliseconds as standard SubRip timestamp `HH:MM:SS,mmm`.
pub fn format_srt_ts(ms: u64) -> String {
    let millis = ms % 1000;
    let total_sec = ms / 1000;
    let secs = total_sec % 60;
    let mins = (total_sec / 60) % 60;
    let hours = total_sec / 3600;
    format!("{hours:02}:{mins:02}:{secs:02},{millis:03}")
}

/// Parse SubRip timestamp `HH:MM:SS,mmm` (or `.mmm`) into milliseconds.
pub fn parse_srt_ts(s: &str) -> Option<u64> {
    let trimmed = s.trim();
    let (hms, ms_part) = trimmed
        .split_once(',')
        .or_else(|| trimmed.split_once('.'))?;
    let mut parts = hms.split(':');
    let h: u64 = parts.next()?.trim().parse().ok()?;
    let m: u64 = parts.next()?.trim().parse().ok()?;
    let sec: u64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || m >= 60 || sec >= 60 {
        return None;
    }
    let ms_clean = ms_part.trim();
    if ms_clean.is_empty() || ms_clean.len() > 3 {
        return None;
    }
    let mut ms: u64 = ms_clean.parse().ok()?;
    if ms_clean.len() == 1 {
        ms *= 100;
    } else if ms_clean.len() == 2 {
        ms *= 10;
    }
    Some(((h * 3600) + (m * 60) + sec) * 1000 + ms)
}

/// Parse a full SubRip (.srt) text document into sorted `SrtCue` entries.
pub fn parse_srt(input: &str) -> Vec<SrtCue> {
    let text = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut cues = Vec::new();
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    let mut i = 0usize;
    while i < lines.len() {
        while i < lines.len() && lines[i].trim().is_empty() {
            i += 1;
        }
        if i >= lines.len() {
            break;
        }
        // Optional sequence number line
        if lines[i].trim().chars().all(|c| c.is_ascii_digit()) && i + 1 < lines.len() {
            if lines[i + 1].contains("-->") {
                i += 1;
            }
        }
        if i >= lines.len() || !lines[i].contains("-->") {
            i += 1;
            continue;
        }
        let Some((lhs, rhs)) = lines[i].split_once("-->") else {
            i += 1;
            continue;
        };
        // Strip any trailing ASS/WebVTT positioning metadata after end timestamp
        let rhs_ts = rhs.split_whitespace().next().unwrap_or("");
        let (Some(start_ms), Some(end_ms)) = (parse_srt_ts(lhs), parse_srt_ts(rhs_ts)) else {
            i += 1;
            continue;
        };
        i += 1;
        let mut body = String::new();
        while i < lines.len() && !lines[i].trim().is_empty() {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(lines[i].trim());
            i += 1;
        }
        if !body.is_empty() {
            cues.push(SrtCue {
                start_ms,
                end_ms: end_ms.max(start_ms + 100),
                text: body,
            });
        }
    }
    cues.sort_by_key(|c| (c.start_ms, c.end_ms));
    cues
}

/// Format cues into canonical SubRip (.srt) text.
pub fn format_srt(cues: &[SrtCue]) -> String {
    let mut out = String::new();
    for (idx, cue) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            idx + 1,
            format_srt_ts(cue.start_ms),
            format_srt_ts(cue.end_ms),
            cue.text
        ));
    }
    out
}

/// Export playlist in standard Extended M3U format.
pub fn format_m3u(items: &[MediaItem]) -> String {
    let mut out = String::from("#EXTM3U\n");
    for item in items {
        let secs = item.duration_ms / 1000;
        out.push_str(&format!("#EXTINF:{secs},{}\n{}\n", item.title, item.path));
    }
    out
}

/// Parse Extended M3U / plain M3U playlists into `(title, path, duration_secs)`.
pub fn parse_m3u(text: &str) -> Vec<(String, String, u32)> {
    let mut out = Vec::new();
    let mut pending_meta: Option<(String, u32)> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            if let Some((dur_s, title)) = rest.split_once(',') {
                let dur = dur_s.trim().parse::<i64>().unwrap_or(120).max(0) as u32;
                pending_meta = Some((String::from(title.trim()), dur));
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (title, dur) = pending_meta.take().unwrap_or_else(|| {
            let name = line.rsplit('/').next().unwrap_or(line);
            (String::from(name), 120)
        });
        out.push((title, String::from(line), dur));
    }
    out
}

/// Decode a local PPM (P6) or uncompressed 24/32-bit BMP into a bounded RGB preview image.
pub fn decode_preview_image(raw: &[u8]) -> Option<DecodedImage> {
    if raw.len() >= 10 && &raw[0..2] == b"P6" {
        let (w, h, rgb) = gui_core::decode_ppm_p6(raw)?;
        if w == 0 || h == 0 || w > 1024 || h > 1024 {
            return None;
        }
        return Some(DecodedImage {
            width: w,
            height: h,
            rgb: rgb.to_vec(),
        });
    }
    if raw.len() >= 54 && &raw[0..2] == b"BM" {
        let data_off = u32::from_le_bytes([raw[10], raw[11], raw[12], raw[13]]) as usize;
        let width_i = i32::from_le_bytes([raw[18], raw[19], raw[20], raw[21]]);
        let height_i = i32::from_le_bytes([raw[22], raw[23], raw[24], raw[25]]);
        let bpp = u16::from_le_bytes([raw[28], raw[29]]);
        let comp = u32::from_le_bytes([raw[30], raw[31], raw[32], raw[33]]);
        if comp != 0 || width_i <= 0 || height_i == 0 || (bpp != 24 && bpp != 32) {
            return None;
        }
        let w = width_i as u32;
        let top_down = height_i < 0;
        let h = height_i.unsigned_abs();
        if w > 1024 || h > 1024 {
            return None;
        }
        let bytes_pp = (bpp / 8) as usize;
        let row_stride = ((w as usize * bytes_pp) + 3) & !3;
        let need = data_off.checked_add(row_stride.checked_mul(h as usize)?)?;
        if raw.len() < need {
            return None;
        }
        let mut rgb = vec![0u8; (w as usize) * (h as usize) * 3];
        for y in 0..h as usize {
            let src_y = if top_down { y } else { (h as usize) - 1 - y };
            let src_row = data_off + src_y * row_stride;
            let dst_row = y * (w as usize) * 3;
            for x in 0..w as usize {
                let s = src_row + x * bytes_pp;
                let d = dst_row + x * 3;
                rgb[d] = raw[s + 2];     // R
                rgb[d + 1] = raw[s + 1]; // G
                rgb[d + 2] = raw[s];     // B
            }
        }
        return Some(DecodedImage {
            width: w,
            height: h,
            rgb,
        });
    }
    None
}

fn starter_playlist() -> Vec<MediaItem> {
    vec![
        MediaItem {
            id: 1,
            title: String::from("Neon Skyline — Cyberpunk Short"),
            path: String::from("/home/media/neon_skyline_1080p.mkv"),
            kind: MediaKind::Video,
            codec: String::from("H.265 / Opus"),
            resolution: String::from("1920x1080"),
            fps: 24,
            duration_ms: 252_000, // 04:12
            scene: ScenePreset::NeonSkyline,
            chapters: vec![
                Chapter {
                    start_ms: 0,
                    title: String::from("Cold Open: Orbital Feed"),
                },
                Chapter {
                    start_ms: 14_000,
                    title: String::from("Rain Over Sector 7"),
                },
                Chapter {
                    start_ms: 78_000,
                    title: String::from("Skybridge Chase"),
                },
                Chapter {
                    start_ms: 152_000,
                    title: String::from("Sub-Level Relay"),
                },
                Chapter {
                    start_ms: 210_000,
                    title: String::from("Dawn Signal & Credits"),
                },
            ],
            subtitles: parse_srt(
                "1\n\
                 00:00:02,000 --> 00:00:07,500\n\
                 [SIGNAL LOCKED] Sector 7 atmospheric sensors online.\n\n\
                 2\n\
                 00:00:09,000 --> 00:00:14,500\n\
                 Rain blurs every neon sign along the upper skyway.\n\n\
                 3\n\
                 00:00:16,000 --> 00:00:23,500\n\
                 \"Keep the relay synced — we only get one window.\"\n\
                 [Chapter 2: Rain Over Sector 7]\n\n\
                 4\n\
                 00:00:28,000 --> 00:00:35,000\n\
                 Telemetry confirms zero dropped frames on the local bus.\n\n\
                 5\n\
                 00:01:18,500 --> 00:01:25,000\n\
                 Crossing Skybridge Nine at 120 km/h — hold steady!\n\n\
                 6\n\
                 00:02:32,500 --> 00:02:40,000\n\
                 Sub-level relay decrypted. Uploading archive manifest.\n\n\
                 7\n\
                 00:03:31,000 --> 00:03:42,000\n\
                 First light breaks over the bay. Transmission complete.\n",
            ),
            preview_image: None,
        },
        MediaItem {
            id: 2,
            title: String::from("Alpine Horizon — 4K Time-Lapse"),
            path: String::from("/home/media/alpine_horizon_4k.mp4"),
            kind: MediaKind::Video,
            codec: String::from("AV1 / AAC"),
            resolution: String::from("3840x2160"),
            fps: 30,
            duration_ms: 200_000, // 03:20
            scene: ScenePreset::AlpineHorizon,
            chapters: vec![
                Chapter {
                    start_ms: 0,
                    title: String::from("Blue Hour Ridge"),
                },
                Chapter {
                    start_ms: 45_000,
                    title: String::from("Golden Sunrise Crest"),
                },
                Chapter {
                    start_ms: 112_000,
                    title: String::from("Glacier Cloud Drift"),
                },
                Chapter {
                    start_ms: 164_000,
                    title: String::from("Alpenglow Dusk"),
                },
            ],
            subtitles: parse_srt(
                "1\n\
                 00:00:01,500 --> 00:00:08,000\n\
                 Elevation 3,420m — morning temperature -4 C.\n\n\
                 2\n\
                 00:00:45,500 --> 00:00:54,000\n\
                 First solar rays illuminate the eastern granite ridge.\n\n\
                 3\n\
                 00:01:52,500 --> 00:02:01,000\n\
                 Time-lapse interval: 1 frame every 4 seconds at 30 fps.\n\n\
                 4\n\
                 00:02:45,000 --> 00:02:55,000\n\
                 Alpenglow settles across the valley before nightfall.\n",
            ),
            preview_image: None,
        },
        MediaItem {
            id: 3,
            title: String::from("Lo-Fi Studio Session — Master"),
            path: String::from("/home/media/lofi_studio_master.flac"),
            kind: MediaKind::Audio,
            codec: String::from("FLAC 24-bit"),
            resolution: String::from("48 kHz Stereo"),
            fps: 30,
            duration_ms: 168_000, // 02:48
            scene: ScenePreset::LoFiStudio,
            chapters: vec![
                Chapter {
                    start_ms: 0,
                    title: String::from("Vinyl Crackle Intro"),
                },
                Chapter {
                    start_ms: 32_000,
                    title: String::from("Rhodes Chord Progression"),
                },
                Chapter {
                    start_ms: 92_000,
                    title: String::from("Tape Delay Solo"),
                },
                Chapter {
                    start_ms: 140_000,
                    title: String::from("Warm Out-Chorus"),
                },
            ],
            subtitles: parse_srt(
                "1\n\
                 00:00:02,000 --> 00:00:10,000\n\
                 [Mastering Notes] -14 LUFS integrated, warm analog saturation.\n\n\
                 2\n\
                 00:00:32,500 --> 00:00:41,000\n\
                 Fender Rhodes MkI enters on beat 1 (84 BPM).\n\n\
                 3\n\
                 00:01:32,000 --> 00:01:42,000\n\
                 Stereo tape echo pan sweep across left/right channels.\n",
            ),
            preview_image: None,
        },
        MediaItem {
            id: 4,
            title: String::from("FreeModOS Architecture Keynote"),
            path: String::from("/home/media/freemodos_keynote.webm"),
            kind: MediaKind::Video,
            codec: String::from("VP9 / Opus"),
            resolution: String::from("1280x720"),
            fps: 30,
            duration_ms: 330_000, // 05:30
            scene: ScenePreset::KeynoteDeck,
            chapters: vec![
                Chapter {
                    start_ms: 0,
                    title: String::from("Slide 1: Capability Microkernel"),
                },
                Chapter {
                    start_ms: 80_000,
                    title: String::from("Slide 2: Shared-Memory Compositor"),
                },
                Chapter {
                    start_ms: 170_000,
                    title: String::from("Slide 3: Hybrid PQC App Store"),
                },
                Chapter {
                    start_ms: 255_000,
                    title: String::from("Slide 4: Native uitk Demos"),
                },
            ],
            subtitles: parse_srt(
                "1\n\
                 00:00:03,000 --> 00:00:12,000\n\
                 Welcome to the FreeModOS native desktop architecture walkthrough.\n\n\
                 2\n\
                 00:01:21,000 --> 00:01:30,000\n\
                 Every window paints zero-copy into a capability-mapped SHM pool.\n\n\
                 3\n\
                 00:02:51,000 --> 00:03:00,000\n\
                 Packages are hybrid-signed with Ed25519 + ML-DSA-65 post-quantum keys.\n\n\
                 4\n\
                 00:04:16,000 --> 00:04:25,000\n\
                 All UI primitives run integer-only in no_std Rust with instant boot.\n",
            ),
            preview_image: None,
        },
        MediaItem {
            id: 5,
            title: String::from("Retro Synthwave — Chiptune Mix"),
            path: String::from("/home/media/retro_synthwave.ogg"),
            kind: MediaKind::Audio,
            codec: String::from("Vorbis 192k"),
            resolution: String::from("44.1 kHz Stereo"),
            fps: 30,
            duration_ms: 185_000, // 03:05
            scene: ScenePreset::SynthwaveGrid,
            chapters: vec![
                Chapter {
                    start_ms: 0,
                    title: String::from("Arpeggio Launch"),
                },
                Chapter {
                    start_ms: 56_000,
                    title: String::from("Outrun Highway"),
                },
                Chapter {
                    start_ms: 124_000,
                    title: String::from("Laser Horizon"),
                },
            ],
            subtitles: parse_srt(
                "1\n\
                 00:00:01,000 --> 00:00:08,500\n\
                 [SYNTHWAVE] 118 BPM Analog Sawtooth Arpeggio.\n\n\
                 2\n\
                 00:00:56,500 --> 00:01:05,000\n\
                 Entering Outrun Highway — bassline filter cutoff rising.\n",
            ),
            preview_image: None,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{HitTarget, Layout};

    #[test]
    fn srt_parse_and_format_roundtrip_preserves_multiline_cues() {
        let sample = "\u{FEFF}1\r\n\
                      00:00:01,250 --> 00:00:04,800\r\n\
                      Hello FreeModOS\r\n\
                      Second line of cue\r\n\r\n\
                      2\r\n\
                      00:01:02.50 --> 00:01:07.000 align:center\r\n\
                      Timestamp with dot and metadata\r\n";
        let cues = parse_srt(sample);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_ms, 1_250);
        assert_eq!(cues[0].end_ms, 4_800);
        assert_eq!(cues[0].text, "Hello FreeModOS\nSecond line of cue");
        assert_eq!(cues[1].start_ms, 62_500);
        assert_eq!(cues[1].end_ms, 67_000);
        assert_eq!(cues[1].text, "Timestamp with dot and metadata");

        let exported = format_srt(&cues);
        let reparsed = parse_srt(&exported);
        assert_eq!(reparsed, cues);
    }

    #[test]
    fn subtitle_lookup_respects_delay_offset_and_bounds() {
        let st = PlayerState::new();
        let item = st.current().unwrap();
        // Cue 3 is 00:00:16,000 --> 00:00:23,500 (index 2)
        assert_eq!(item.active_cue_index(18_500, 0), Some(2));
        // Shifting delay by -3000ms moves effective time to 15_500 -> between cues
        assert_eq!(item.active_cue_index(18_500, -3_000), None);
        // Shifting delay by -6000ms moves effective time to 12_500 -> Cue 2 (index 1)
        assert_eq!(item.active_cue_index(18_500, -6_000), Some(1));
        // Negative effective time never panics
        assert_eq!(item.active_cue_index(1_000, -5_000), None);
    }

    #[test]
    fn playback_tick_scales_by_speed_and_wraps_ab_loop() {
        let mut st = PlayerState::new();
        st.select_track(0);
        st.seek_to(10_000);
        st.speed_idx = 5; // 2.00x
        st.playing = true;

        assert!(st.tick_ms(1_000));
        assert_eq!(st.position_ms, 12_000);

        // Set A at 12_000, move to 15_000 and set B
        st.cycle_ab_loop();
        assert_eq!(st.ab_loop, AbLoop::StartOnly(12_000));
        st.seek_to(15_000);
        st.cycle_ab_loop();
        assert_eq!(
            st.ab_loop,
            AbLoop::Range {
                a_ms: 12_000,
                b_ms: 15_000
            }
        );

        // Tick 1000ms at 2x = +2000ms -> 17_000 wraps into [12_000, 15_000) -> 14_000
        st.tick_ms(1_000);
        assert_eq!(st.position_ms, 14_000);

        // Next cycle clears A-B loop
        st.cycle_ab_loop();
        assert_eq!(st.ab_loop, AbLoop::Off);
    }

    #[test]
    fn loop_modes_handle_track_end_correctly() {
        let mut st = PlayerState::new();
        st.select_track(0);
        let dur = st.current().unwrap().duration_ms;
        st.playing = true;

        // Loop::One wraps to start of same track
        st.loop_mode = LoopMode::One;
        st.seek_to(dur - 200);
        st.tick_ms(500);
        assert_eq!(st.active_idx, 0);
        assert_eq!(st.position_ms, 300);

        // Loop::All advances to next track and wraps at end
        st.loop_mode = LoopMode::All;
        let last = st.items.len() - 1;
        st.select_track(last);
        let last_dur = st.current().unwrap().duration_ms;
        st.playing = true;
        st.seek_to(last_dur - 100);
        st.tick_ms(300);
        assert_eq!(st.active_idx, 0);

        // Loop::Off stops at end of final track
        st.loop_mode = LoopMode::Off;
        st.select_track(last);
        st.playing = true;
        st.seek_to(last_dur - 100);
        st.tick_ms(300);
        assert!(!st.playing);
        assert_eq!(st.position_ms, last_dur);
    }

    #[test]
    fn chapter_navigation_insertion_and_rename() {
        let mut st = PlayerState::new();
        st.select_track(0);
        assert_eq!(st.current().unwrap().active_chapter_index(0), Some(0));

        st.next_chapter();
        assert_eq!(st.position_ms, 14_000);
        assert_eq!(st.selected_chapter, 1);

        st.seek_to(40_000);
        st.add_chapter_at_playhead();
        assert_eq!(st.current().unwrap().chapters.len(), 6);
        assert_eq!(st.selected_chapter, 2);

        st.switch_tab(InspectorTab::Chapters);
        st.focus_edit(EditFocus::ChapterTitle);
        st.edit_buf = String::from("Custom Midpoint");
        st.apply_chapter_rename();
        assert_eq!(st.current().unwrap().chapters[2].title, "Custom Midpoint");

        st.delete_selected_chapter();
        assert_eq!(st.current().unwrap().chapters.len(), 5);
    }

    #[test]
    fn srt_cue_editing_sync_and_bulk_shift() {
        let mut st = PlayerState::new();
        st.select_track(0);
        st.switch_tab(InspectorTab::Subtitles);
        let orig_len = st.current().unwrap().subtitles.len();

        st.seek_to(50_000);
        st.add_cue_at_playhead();
        assert_eq!(st.current().unwrap().subtitles.len(), orig_len + 1);

        let sel = st.selected_cue;
        st.focus_edit(EditFocus::SubtitleText);
        st.edit_buf.clear();
        for ch in "Edited Live Caption".chars() {
            st.edit_push_char(ch);
        }
        assert_eq!(
            st.current().unwrap().subtitles[sel].text,
            "Edited Live Caption"
        );

        let before_start = st.current().unwrap().subtitles[0].start_ms;
        st.shift_all_cues(500);
        assert_eq!(st.current().unwrap().subtitles[0].start_ms, before_start + 500);

        st.delete_selected_cue();
        assert_eq!(st.current().unwrap().subtitles.len(), orig_len);
    }

    #[test]
    fn m3u_export_and_parse_roundtrip() {
        let st = PlayerState::new();
        let m3u = st.export_playlist_m3u();
        assert!(m3u.starts_with("#EXTM3U\n"));
        let parsed = parse_m3u(&m3u);
        assert_eq!(parsed.len(), st.items.len());
        assert_eq!(parsed[0].0, st.items[0].title);
        assert_eq!(parsed[0].1, st.items[0].path);
        assert_eq!(parsed[0].2, (st.items[0].duration_ms / 1000) as u32);
    }

    #[test]
    fn decode_ppm_and_bmp_local_preview_frames() {
        // 2x2 P6 PPM
        let mut ppm = b"P6\n2 2\n255\n".to_vec();
        ppm.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0]);
        let img = decode_preview_image(&ppm).expect("valid ppm");
        assert_eq!((img.width, img.height), (2, 2));
        assert_eq!(&img.rgb[0..3], &[255, 0, 0]);
        assert_eq!(&img.rgb[9..12], &[255, 255, 0]);

        // 2x1 bottom-up 24-bit BMP (row padded to 8 bytes)
        let mut bmp = vec![0u8; 54 + 8];
        bmp[0] = b'B';
        bmp[1] = b'M';
        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&2i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&1i32.to_le_bytes());
        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
        // BGR pixels: (10, 20, 30) and (40, 50, 60)
        bmp[54..60].copy_from_slice(&[30, 20, 10, 60, 50, 40]);
        let bimg = decode_preview_image(&bmp).expect("valid bmp");
        assert_eq!((bimg.width, bimg.height), (2, 1));
        assert_eq!(&bimg.rgb[0..6], &[10, 20, 30, 40, 50, 60]);
    }

    #[test]
    fn state_persistence_roundtrip_restores_session() {
        let mut st = PlayerState::new();
        st.select_track(2);
        st.seek_to(42_500);
        st.speed_idx = 4; // 1.50x
        st.loop_mode = LoopMode::One;
        st.set_volume(62);
        st.muted = true;
        st.subtitles_enabled = false;
        st.sub_delay_ms = -400;
        st.osd_level = 2;
        st.shuffle = true;
        let saved = st.serialize_state();

        let mut restored = PlayerState::new();
        restored.apply_saved_state(&saved);
        assert_eq!(restored.active_idx, 2);
        assert_eq!(restored.position_ms, 42_500);
        assert_eq!(restored.speed_idx, 4);
        assert_eq!(restored.loop_mode, LoopMode::One);
        assert_eq!(restored.volume, 62);
        assert!(restored.muted);
        assert!(!restored.subtitles_enabled);
        assert_eq!(restored.sub_delay_ms, -400);
        assert_eq!(restored.osd_level, 2);
        assert!(restored.shuffle);
    }

    #[test]
    fn layout_hit_testing_matches_tabs_transport_and_rows() {
        let lo = Layout::compute();
        // Subtitles tab center
        let sub_cx = (lo.tab_subtitles.left + lo.tab_subtitles.right) / 2;
        let sub_cy = (lo.tab_subtitles.top + lo.tab_subtitles.bottom) / 2;
        assert_eq!(
            lo.hit_test(sub_cx, sub_cy, InspectorTab::Playlist, 5, 0, 7, 0, 5, 0),
            Some(HitTarget::TabSubtitles)
        );
        // Play/Pause button center
        let play_cx = (lo.btn_play_pause.left + lo.btn_play_pause.right) / 2;
        let play_cy = (lo.btn_play_pause.top + lo.btn_play_pause.bottom) / 2;
        assert_eq!(
            lo.hit_test(play_cx, play_cy, InspectorTab::Playlist, 5, 0, 7, 0, 5, 0),
            Some(HitTarget::BtnPlayPause)
        );
        // Playlist row 2
        let r2 = lo.playlist_row_rect(2);
        assert_eq!(
            lo.hit_test(
                r2.left + 10,
                r2.top + 10,
                InspectorTab::Playlist,
                5,
                0,
                7,
                0,
                5,
                0
            ),
            Some(HitTarget::PlaylistRow(2))
        );
        // Scrubber midpoint ratio
        let mid_x = (lo.scrubber.left + lo.scrubber.right) / 2;
        let ratio = lo.scrub_ratio_milli(mid_x);
        assert!((495..=505).contains(&ratio));
    }

    #[test]
    fn ingest_local_files_and_playlist_reorder_work_safely() {
        let mut st = PlayerState::new();
        let initial_len = st.items.len();

        // Ingest local PPM frame
        let mut ppm = b"P6\n2 2\n255\n".to_vec();
        ppm.extend_from_slice(&[10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120]);
        assert!(st.ingest_local_file("/home/frame_test.ppm", Some(&ppm)));
        assert_eq!(st.items.len(), initial_len + 1);
        let added = st.items.last().unwrap();
        assert_eq!(added.kind, MediaKind::Image);
        assert_eq!(added.scene, ScenePreset::ExternalImage);
        assert!(added.preview_image.is_some());

        // Duplicate path ignored cleanly
        assert!(!st.ingest_local_file("/home/frame_test.ppm", Some(&ppm)));
        assert_eq!(st.items.len(), initial_len + 1);

        // Ingest standalone SRT
        let srt = b"1\n00:00:01,000 --> 00:00:04,000\nImported line\n";
        assert!(st.ingest_local_file("/home/dialogue.srt", Some(srt)));
        assert_eq!(st.items.len(), initial_len + 2);

        // Move active track down then up
        let first_title = st.items[0].title.clone();
        st.select_track(0);
        st.move_active_track(false);
        assert_eq!(st.active_idx, 1);
        assert_eq!(st.items[1].title, first_title);
        st.move_active_track(true);
        assert_eq!(st.active_idx, 0);
        assert_eq!(st.items[0].title, first_title);
    }

    #[test]
    fn frame_step_and_speed_controls_behave_like_mpv() {
        let mut st = PlayerState::new();
        st.select_track(0); // 24fps -> ~41ms per frame
        st.seek_to(1_000);
        st.playing = true;

        st.frame_step(true);
        assert!(!st.playing);
        assert_eq!(st.position_ms, 1_041);
        st.frame_step(false);
        assert_eq!(st.position_ms, 1_000);

        st.step_speed(true);
        assert_eq!(st.speed_pct(), 125);
        st.step_speed(false);
        assert_eq!(st.speed_pct(), 100);
    }
}
