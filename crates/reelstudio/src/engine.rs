//! ReelStudio — Pure-integer document engine with 24-level Undo/Redo, beat-sync
//! multi-track timeline editing, smart reframe, hook/caption editing, playback, and
//! `FsBackend` project save/load/export integration.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::{parent_dir, FsBackend};

use crate::export::{
    export_animated_gif_bytes, export_cover_png_bytes, export_ffmpeg_script, export_srt_string,
    parse_project_json, serialize_project_json,
};
use crate::model::{
    beat_ms, format_timecode_ms, snap_ms_to_beat, ColorLook, FocusField, ReelClip, ReelProject,
    ReframePreset, SafeZone, TitlePosition, TitleTemplate, DEFAULT_PROJECT_PATH,
    EXPORT_FFMPEG_PATH, EXPORT_GIF_PATH, EXPORT_PNG_PATH, EXPORT_SRT_PATH, MAX_CLIPS, MAX_CLIP_MS,
    MIN_CLIP_MS, PAN_X_MAX, PAN_X_MIN, PAN_Y_MAX, PAN_Y_MIN, ZOOM_MAX, ZOOM_MIN,
};
use crate::showcase::{build_blank_project, build_launch_showcase, make_new_clip};

pub const MAX_UNDO: usize = 24;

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

#[derive(Debug, Clone)]
struct UndoSnapshot {
    project: ReelProject,
    active_clip: usize,
    playhead_ms: u32,
}

#[derive(Debug, Clone)]
pub struct ReelDocument {
    pub project: ReelProject,
    pub active_clip: usize,
    pub playhead_ms: u32,
    pub playing: bool,
    pub focus: FocusField,
    pub project_path: String,
    pub dirty: bool,
    pub status: String,
    pub last_export: String,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

impl ReelDocument {
    /// Initialize paused on the preloaded "FreeModOS 60s Launch Reel" 4-scene showcase
    /// with YouTube Shorts safe-zone ON and playhead mid-Scene 1 for an immediate vibrant preview.
    pub fn new() -> Self {
        let project = build_launch_showcase();
        let mut sem_log = SemanticLogger::new("reelstudio");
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
            "reelstudio",
            &format!(
                "clips={} bpm={} safe={}",
                project.clips.len(),
                project.bpm,
                project.safe_zone.short_label()
            ),
        );
        Self {
            project,
            active_clip: 0,
            playhead_ms: 600,
            playing: false,
            focus: FocusField::None,
            project_path: String::from(DEFAULT_PROJECT_PATH),
            dirty: false,
            status: String::from("Ready — FreeModOS 60s Launch Reel (Shorts Safe ON, 128 BPM)"),
            last_export: String::from("GIF · PNG · SRT · FFmpeg ready"),
            sem_log,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn active(&self) -> &ReelClip {
        let idx = self.active_clip.min(self.project.clips.len().saturating_sub(1));
        &self.project.clips[idx]
    }

    pub fn active_mut(&mut self) -> &mut ReelClip {
        let idx = self.active_clip.min(self.project.clips.len().saturating_sub(1));
        self.active_clip = idx;
        &mut self.project.clips[idx]
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnapshot {
            project: self.project.clone(),
            active_clip: self.active_clip,
            playhead_ms: self.playhead_ms,
        });
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(UndoSnapshot {
            project: self.project.clone(),
            active_clip: self.active_clip,
            playhead_ms: self.playhead_ms,
        });
        self.project = snap.project;
        self.active_clip = snap.active_clip.min(self.project.clips.len().saturating_sub(1));
        self.playhead_ms = snap.playhead_ms.min(self.project.total_duration_ms().saturating_sub(1));
        self.dirty = true;
        self.status = format!("Undo ({} steps left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnapshot {
            project: self.project.clone(),
            active_clip: self.active_clip,
            playhead_ms: self.playhead_ms,
        });
        self.project = snap.project;
        self.active_clip = snap.active_clip.min(self.project.clips.len().saturating_sub(1));
        self.playhead_ms = snap.playhead_ms.min(self.project.total_duration_ms().saturating_sub(1));
        self.dirty = true;
        self.status = format!("Redo ({} steps left)", self.redo_stack.len());
        true
    }

    // ========================================================================
    // Project & Playback Controls
    // ========================================================================

    pub fn new_blank_project(&mut self) {
        self.push_undo();
        self.project = build_blank_project();
        self.active_clip = 0;
        self.playhead_ms = 0;
        self.playing = false;
        self.focus = FocusField::None;
        self.status = String::from("Created new 9:16 vertical reel project");
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.project = build_launch_showcase();
        self.active_clip = 0;
        self.playhead_ms = 600;
        self.playing = false;
        self.focus = FocusField::None;
        self.status = String::from("Reloaded FreeModOS 60s Launch Reel showcase");
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.status = if self.playing {
            format!("Playing @ {} BPM", self.project.bpm)
        } else {
            format!("Paused at {}", format_timecode_ms(self.playhead_ms))
        };
    }

    pub fn toggle_loop(&mut self) {
        self.project.loop_playback = !self.project.loop_playback;
        self.status = if self.project.loop_playback {
            String::from("Loop playback ON")
        } else {
            String::from("Loop playback OFF")
        };
    }

    /// Advance playhead by `dt_ms` during playback; returns true if frame changed.
    pub fn step_playback(&mut self, dt_ms: u32) -> bool {
        if !self.playing || self.project.clips.is_empty() {
            return false;
        }
        let total = self.project.total_duration_ms();
        let next = self.playhead_ms.saturating_add(dt_ms);
        if next >= total {
            if self.project.loop_playback {
                self.playhead_ms = next % total.max(1);
            } else {
                self.playhead_ms = total.saturating_sub(1);
                self.playing = false;
            }
        } else {
            self.playhead_ms = next;
        }
        let (ci, _, _) = self.project.locate_time(self.playhead_ms);
        self.active_clip = ci;
        true
    }

    pub fn seek_ms(&mut self, raw_ms: u32, honor_snap: bool) {
        let total = self.project.total_duration_ms();
        let clamped = raw_ms.min(total.saturating_sub(1));
        let target = if honor_snap && self.project.beat_snap {
            let b = beat_ms(self.project.bpm).max(1);
            (((clamped + b / 2) / b) * b).min(total.saturating_sub(1))
        } else {
            clamped
        };
        self.playhead_ms = target;
        let (ci, _, _) = self.project.locate_time(self.playhead_ms);
        self.active_clip = ci;
        self.status = format!(
            "Seek {} (Clip {}/{})",
            format_timecode_ms(self.playhead_ms),
            ci + 1,
            self.project.clips.len()
        );
    }

    pub fn jump_to_start(&mut self) {
        self.playhead_ms = 0;
        self.active_clip = 0;
        self.status = String::from("Jumped to 00:00.00 (Clip 1)");
    }

    pub fn select_clip(&mut self, idx: usize) {
        if idx >= self.project.clips.len() {
            return;
        }
        self.active_clip = idx;
        if let Some((start, dur_end)) = self.project.clip_range_ms(idx) {
            let offset = ((dur_end.saturating_sub(start)) / 4).min(500);
            self.playhead_ms = start.saturating_add(offset);
        }
        self.status = format!(
            "Selected Clip {}/{}: {}",
            idx + 1,
            self.project.clips.len(),
            self.project.clips[idx].name
        );
    }

    pub fn prev_clip(&mut self) {
        if self.active_clip > 0 {
            self.select_clip(self.active_clip - 1);
        } else {
            self.select_clip(0);
        }
    }

    pub fn next_clip(&mut self) {
        if self.active_clip + 1 < self.project.clips.len() {
            self.select_clip(self.active_clip + 1);
        }
    }

    // ========================================================================
    // Beat-Sync & Multi-Track Clip Editing
    // ========================================================================

    pub fn set_bpm(&mut self, bpm: u16) {
        let clamped = bpm.clamp(60, 220);
        if self.project.bpm == clamped {
            return;
        }
        self.push_undo();
        self.project.bpm = clamped;
        self.status = format!(
            "Tempo set to {} BPM ({} ms/beat)",
            clamped,
            beat_ms(clamped)
        );
    }

    pub fn toggle_beat_snap(&mut self) {
        self.project.beat_snap = !self.project.beat_snap;
        self.status = if self.project.beat_snap {
            format!("Beat-Snap ON ({} BPM grid)", self.project.bpm)
        } else {
            String::from("Beat-Snap OFF (free timing)")
        };
    }

    /// Snap the active clip's duration and playhead to exact integer beats of current BPM.
    pub fn snap_active_clip_to_beat(&mut self) {
        self.push_undo();
        let bpm = self.project.bpm;
        let cur_ms = self.active().duration_ms;
        let snapped = snap_ms_to_beat(cur_ms, bpm, 2).clamp(MIN_CLIP_MS, MAX_CLIP_MS);
        self.active_mut().duration_ms = snapped;
        let beats = (snapped + beat_ms(bpm) / 2) / beat_ms(bpm).max(1);
        if let Some((start, _)) = self.project.clip_range_ms(self.active_clip) {
            self.playhead_ms = start;
        }
        self.status = format!(
            "Aligned Clip {} to {} beats ({})",
            self.active_clip + 1,
            beats,
            format_timecode_ms(snapped)
        );
    }

    pub fn add_clip(&mut self) {
        if self.project.clips.len() >= MAX_CLIPS {
            self.status = format!("Maximum {} clips reached", MAX_CLIPS);
            self.sem_log.log_error(
                now_ms(),
                0,
                "clip.add",
                "timeline",
                &format!("max {} clips reached", MAX_CLIPS),
            );
            return;
        }
        self.push_undo();
        let id = self.project.next_clip_id;
        self.project.next_clip_id += 1;
        let insert_idx = (self.active_clip + 1).min(self.project.clips.len());
        let clip = make_new_clip(id, self.project.clips.len(), self.project.bpm);
        let name = clip.name.clone();
        self.project.clips.insert(insert_idx, clip);
        self.select_clip(insert_idx);
        self.status = format!("Added clip '{}' ({} total)", name, self.project.clips.len());
    }

    pub fn duplicate_active_clip(&mut self) {
        if self.project.clips.len() >= MAX_CLIPS {
            self.status = format!("Maximum {} clips reached", MAX_CLIPS);
            self.sem_log.log_error(
                now_ms(),
                0,
                "clip.dup",
                "timeline",
                &format!("max {} clips reached", MAX_CLIPS),
            );
            return;
        }
        self.push_undo();
        let mut dup = self.active().clone();
        dup.id = self.project.next_clip_id;
        self.project.next_clip_id += 1;
        if dup.name.len() < 20 {
            dup.name.push_str(" (2)");
        }
        let insert_idx = self.active_clip + 1;
        self.project.clips.insert(insert_idx, dup);
        self.select_clip(insert_idx);
        self.status = format!(
            "Duplicated clip to slot {} ({} total)",
            insert_idx + 1,
            self.project.clips.len()
        );
    }

    pub fn delete_active_clip(&mut self) {
        if self.project.clips.len() <= 1 {
            self.status = String::from("Cannot delete the last clip");
            self.sem_log
                .log_error(now_ms(), 0, "clip.delete", "timeline", "cannot delete last clip");
            return;
        }
        self.push_undo();
        let removed = self.project.clips.remove(self.active_clip);
        let new_idx = self.active_clip.min(self.project.clips.len() - 1);
        self.select_clip(new_idx);
        self.status = format!(
            "Deleted '{}' ({} clips left)",
            removed.name,
            self.project.clips.len()
        );
    }

    /// Trim active clip shorter (`delta_steps < 0`) or longer (`delta_steps > 0`).
    /// Honors `beat_snap` by stepping in exact beat increments when ON, or 250 ms steps when OFF.
    pub fn trim_active_clip(&mut self, delta_steps: i32) {
        if delta_steps == 0 {
            return;
        }
        self.push_undo();
        let step_ms = if self.project.beat_snap {
            beat_ms(self.project.bpm) as i32
        } else {
            250
        };
        let cur = self.active().duration_ms as i32;
        let next = (cur + delta_steps * step_ms).clamp(MIN_CLIP_MS as i32, MAX_CLIP_MS as i32) as u32;
        let final_ms = if self.project.beat_snap {
            snap_ms_to_beat(next, self.project.bpm, 1).clamp(MIN_CLIP_MS, MAX_CLIP_MS)
        } else {
            next
        };
        self.active_mut().duration_ms = final_ms;
        let total = self.project.total_duration_ms();
        if self.playhead_ms >= total {
            self.playhead_ms = total.saturating_sub(1);
        }
        self.status = format!(
            "Clip {} duration: {} (total {})",
            self.active_clip + 1,
            format_timecode_ms(final_ms),
            format_timecode_ms(total)
        );
    }

    // ========================================================================
    // 16:9 -> 9:16 Reframe, Safe-Zone, Look & Title Controls
    // ========================================================================

    pub fn set_safe_zone(&mut self, sz: SafeZone) {
        self.project.safe_zone = sz;
        self.status = format!("Safe-Zone overlay: {}", sz.name());
    }

    pub fn set_reframe_preset(&mut self, preset: ReframePreset) {
        self.push_undo();
        let clip = self.active_mut();
        clip.reframe = preset;
        match preset {
            ReframePreset::AutoCenter => {
                clip.pan_x = 0;
                clip.pan_y = 0;
            }
            ReframePreset::PanTrack => {
                clip.pan_x = 0;
                if clip.zoom_pct < 115 {
                    clip.zoom_pct = 120;
                }
            }
            ReframePreset::LeftFocus => {
                clip.pan_x = -55;
            }
            ReframePreset::RightFocus => {
                clip.pan_x = 55;
            }
        }
        self.status = format!("Reframe preset: {}", preset.name());
    }

    pub fn set_pan_x(&mut self, val: i32) {
        let clamped = val.clamp(PAN_X_MIN, PAN_X_MAX);
        if self.active().pan_x == clamped {
            return;
        }
        self.push_undo();
        self.active_mut().pan_x = clamped;
        self.status = format!("Horizontal Pan: {:+}%", clamped);
    }

    pub fn adjust_pan_x(&mut self, delta: i32) {
        let cur = self.active().pan_x;
        self.set_pan_x(cur + delta);
    }

    pub fn set_pan_y(&mut self, val: i32) {
        let clamped = val.clamp(PAN_Y_MIN, PAN_Y_MAX);
        if self.active().pan_y == clamped {
            return;
        }
        self.push_undo();
        self.active_mut().pan_y = clamped;
        self.status = format!("Vertical Pan: {:+}%", clamped);
    }

    pub fn adjust_pan_y(&mut self, delta: i32) {
        let cur = self.active().pan_y;
        self.set_pan_y(cur + delta);
    }

    pub fn set_zoom_pct(&mut self, val: i32) {
        let clamped = val.clamp(ZOOM_MIN, ZOOM_MAX);
        if self.active().zoom_pct == clamped {
            return;
        }
        self.push_undo();
        self.active_mut().zoom_pct = clamped;
        self.status = format!("Reframe Zoom: {}%", clamped);
    }

    pub fn adjust_zoom(&mut self, delta: i32) {
        let cur = self.active().zoom_pct;
        self.set_zoom_pct(cur + delta);
    }

    /// Live drag reframe without flooding undo stack on every pointer move.
    pub fn set_pan_live_no_undo(&mut self, px: i32, py: i32) {
        let clamped_x = px.clamp(PAN_X_MIN, PAN_X_MAX);
        let clamped_y = py.clamp(PAN_Y_MIN, PAN_Y_MAX);
        {
            let clip = self.active_mut();
            clip.pan_x = clamped_x;
            clip.pan_y = clamped_y;
        }
        self.dirty = true;
        self.status = format!("Reframe Pan ({:+}%, {:+}%)", clamped_x, clamped_y);
    }

    pub fn set_color_look(&mut self, look: ColorLook) {
        if self.active().look == look {
            return;
        }
        self.push_undo();
        self.active_mut().look = look;
        self.status = format!("Color Look: {}", look.name());
    }

    pub fn set_title_template(&mut self, tpl: TitleTemplate) {
        if self.active().template == tpl {
            return;
        }
        self.push_undo();
        self.active_mut().template = tpl;
        self.status = format!("Title Template: {}", tpl.name());
    }

    pub fn set_title_position(&mut self, pos: TitlePosition) {
        if self.active().position == pos {
            return;
        }
        self.push_undo();
        self.active_mut().position = pos;
        self.status = format!("Overlay Position: {}", pos.name());
    }

    pub fn set_hook_text(&mut self, text: &str) {
        let clean: String = text.chars().take(48).collect();
        if self.active().hook_text == clean {
            return;
        }
        self.push_undo();
        self.active_mut().hook_text = clean;
        self.status = String::from("Updated Hook Headline");
    }

    pub fn set_caption_text(&mut self, text: &str) {
        let clean: String = text.chars().take(72).collect();
        if self.active().caption_text == clean {
            return;
        }
        self.push_undo();
        self.active_mut().caption_text = clean;
        self.status = String::from("Updated Caption Subtitle");
    }

    pub fn push_char_to_focused(&mut self, ch: char) -> bool {
        match self.focus {
            FocusField::HookText => {
                if self.active().hook_text.chars().count() < 44 {
                    self.active_mut().hook_text.push(ch);
                    self.dirty = true;
                    return true;
                }
            }
            FocusField::CaptionText => {
                if self.active().caption_text.chars().count() < 68 {
                    self.active_mut().caption_text.push(ch);
                    self.dirty = true;
                    return true;
                }
            }
            FocusField::ProjectPath => {
                if self.project_path.len() < 80 {
                    self.project_path.push(ch);
                    return true;
                }
            }
            FocusField::None => {}
        }
        false
    }

    pub fn backspace_focused(&mut self) -> bool {
        match self.focus {
            FocusField::HookText => {
                if self.active_mut().hook_text.pop().is_some() {
                    self.dirty = true;
                    return true;
                }
            }
            FocusField::CaptionText => {
                if self.active_mut().caption_text.pop().is_some() {
                    self.dirty = true;
                    return true;
                }
            }
            FocusField::ProjectPath => {
                if self.project_path.pop().is_some() {
                    return true;
                }
            }
            FocusField::None => {}
        }
        false
    }

    // ========================================================================
    // Filesystem Save / Load / Standard Exports (`studio-io`)
    // ========================================================================

    fn write_with_dirs(fs: &mut dyn FsBackend, path: &str, data: &[u8]) -> Result<(), String> {
        if let Some(dir) = parent_dir(path) {
            let _ = fs.ensure_dir_tree(&dir);
        }
        fs.write_file(path, data)
    }

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let json = serialize_project_json(&self.project);
        let bytes = json.as_bytes();
        if let Err(e) = Self::write_with_dirs(fs, &self.project_path, bytes) {
            self.sem_log
                .log_error(ts, 0, "project.save", &self.project_path, &e);
            return Err(e);
        }
        self.dirty = false;
        self.status = format!("Saved {} ({} B)", self.project_path, bytes.len());
        self.last_export = format!("Saved .reel.json ({} B)", bytes.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "project.save",
            &self.project_path,
            &format!("{} B ({} clips)", bytes.len(), self.project.clips.len()),
        );
        Ok(bytes.len())
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let raw = match fs.read_file(&self.project_path, 256 * 1024) {
            Ok(r) => r,
            Err(e) => {
                self.sem_log
                    .log_error(ts, 0, "project.load", &self.project_path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&raw) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 project file");
                self.sem_log
                    .log_error(ts, 0, "project.load", &self.project_path, &err);
                return Err(err);
            }
        };
        let parsed = match parse_project_json(text) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log
                    .log_error(ts, 0, "project.load", &self.project_path, &e);
                return Err(e);
            }
        };
        self.push_undo();
        self.project = parsed;
        self.active_clip = 0;
        self.playhead_ms = 0;
        self.playing = false;
        self.dirty = false;
        self.status = format!(
            "Loaded {} ({} clips)",
            self.project_path,
            self.project.clips.len()
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "project.load",
            &self.project_path,
            &format!("{} B ({} clips)", raw.len(), self.project.clips.len()),
        );
        Ok(raw.len())
    }

    pub fn export_gif_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let bytes = export_animated_gif_bytes(&self.project);
        if let Err(e) = Self::write_with_dirs(fs, EXPORT_GIF_PATH, &bytes) {
            self.sem_log
                .log_error(ts, 0, "export.gif", EXPORT_GIF_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported GIF89a: {} ({} B)", EXPORT_GIF_PATH, bytes.len());
        self.last_export = format!("GIF89a -> {} ({} KB)", EXPORT_GIF_PATH, (bytes.len() + 512) / 1024);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.gif",
            EXPORT_GIF_PATH,
            &format!("{} B", bytes.len()),
        );
        Ok(bytes.len())
    }

    pub fn export_cover_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let bytes = export_cover_png_bytes(&self.project, self.playhead_ms);
        if let Err(e) = Self::write_with_dirs(fs, EXPORT_PNG_PATH, &bytes) {
            self.sem_log
                .log_error(ts, 0, "export.png", EXPORT_PNG_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported Cover PNG: {} ({} B)", EXPORT_PNG_PATH, bytes.len());
        self.last_export = format!("PNG -> {} ({} KB)", EXPORT_PNG_PATH, (bytes.len() + 512) / 1024);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.png",
            EXPORT_PNG_PATH,
            &format!("{} B", bytes.len()),
        );
        Ok(bytes.len())
    }

    pub fn export_srt_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let text = export_srt_string(&self.project);
        let bytes = text.as_bytes();
        if let Err(e) = Self::write_with_dirs(fs, EXPORT_SRT_PATH, bytes) {
            self.sem_log
                .log_error(ts, 0, "export.srt", EXPORT_SRT_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported SRT: {} ({} B)", EXPORT_SRT_PATH, bytes.len());
        self.last_export = format!("SRT -> {} ({} B)", EXPORT_SRT_PATH, bytes.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.srt",
            EXPORT_SRT_PATH,
            &format!("{} B", bytes.len()),
        );
        Ok(bytes.len())
    }

    pub fn export_ffmpeg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let text = export_ffmpeg_script(&self.project);
        let bytes = text.as_bytes();
        if let Err(e) = Self::write_with_dirs(fs, EXPORT_FFMPEG_PATH, bytes) {
            self.sem_log
                .log_error(ts, 0, "export.ffmpeg", EXPORT_FFMPEG_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported FFmpeg script: {} ({} B)", EXPORT_FFMPEG_PATH, bytes.len());
        self.last_export = format!("FFmpeg -> {} ({} B)", EXPORT_FFMPEG_PATH, bytes.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.ffmpeg",
            EXPORT_FFMPEG_PATH,
            &format!("{} B", bytes.len()),
        );
        Ok(bytes.len())
    }
}
