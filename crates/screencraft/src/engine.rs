//! ScreenCraft — Core document & studio editing engine (`no_std + alloc`, pure integer).
//! Manages the 10-frame showcase, cursor/zoom keyframes, Keystroke HUD, trim markers,
//! 24-level Undo/Redo, timeline scrolling, capture/import, and all industry exports.

use alloc::{format, string::String, vec::Vec};
use app_semantic::SemanticLogger;
use studio_io::{FsBackend, RgbaImage};

use crate::compositor::{composite_frame, ZoomCrop};
use crate::export::{
    export_animated_gif_bytes, export_filmstrip_png_bytes, export_frame_png_bytes,
    generate_ffmpeg_mp4_script, import_image_from_fs, parse_project_json, serialize_project_json,
    DEFAULT_FRAME_PNG_PATH, DEFAULT_GIF_PATH, DEFAULT_IMPORT_PATH, DEFAULT_MP4_SCRIPT_PATH,
    DEFAULT_PROJECT_PATH, DEFAULT_STRIP_PNG_PATH,
};
use crate::model::{
    effective_zoom_pct, format_zoom_x, DemoFrame, DocSnapshot, FocusField, FrameSource,
    PresentationStyle, SpeedMode, Wallpaper, MAX_FRAMES, MAX_UNDO, OUT_H, OUT_W,
};
use crate::showcase::{build_showcase_frames, render_snapshot_capture};

pub const VISIBLE_TIMELINE_CARDS: usize = 10;

pub struct ScreenCraftDoc {
    pub title: String,
    pub frames: Vec<DemoFrame>,
    /// Active frame index (0-based; opens on Frame 4 => index 3!).
    pub current_frame: usize,
    pub trim_in: usize,
    pub trim_out: usize,
    pub style: PresentationStyle,
    pub fps: u16,
    pub speed: SpeedMode,
    pub loop_playback: bool,
    pub playing: bool,
    pub focus: FocusField,
    pub project_path: String,
    pub import_path: String,
    pub status: String,
    pub dirty: bool,
    pub timeline_scroll: usize,
    pub next_capture_seq: u16,
    pub undo_stack: Vec<DocSnapshot>,
    pub redo_stack: Vec<DocSnapshot>,
    pub sem_log: SemanticLogger,
}

impl ScreenCraftDoc {
    /// Initialize paused on Frame 4 (index 3) of the rich 10-frame "FreeModOS Demo Capture" showcase.
    pub fn new() -> Self {
        let frames = build_showcase_frames();
        let last = frames.len().saturating_sub(1);
        Self {
            title: String::from("FreeModOS Demo Capture"),
            frames,
            current_frame: 3, // Frame 4 (1-based)
            trim_in: 0,
            trim_out: last,
            style: PresentationStyle::default(),
            fps: 12,
            speed: SpeedMode::Normal,
            loop_playback: true,
            playing: false, // Open PAUSED for instant responsiveness
            focus: FocusField::None,
            project_path: String::from(DEFAULT_PROJECT_PATH),
            import_path: String::from(DEFAULT_IMPORT_PATH),
            status: String::from("Ready · Frame 4/10 · 1.6x Auto Zoom · Ctrl+S HUD"),
            dirty: false,
            timeline_scroll: 0,
            next_capture_seq: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            sem_log: SemanticLogger::new("screencraft"),
        }
    }

    pub fn active_frame(&self) -> &DemoFrame {
        let idx = self.current_frame.min(self.frames.len().saturating_sub(1));
        &self.frames[idx]
    }

    pub fn active_frame_mut(&mut self) -> &mut DemoFrame {
        let idx = self.current_frame.min(self.frames.len().saturating_sub(1));
        &mut self.frames[idx]
    }

    pub fn current_effective_zoom(&self) -> u16 {
        effective_zoom_pct(&self.frames, self.current_frame)
    }

    pub fn frame_interval_ms(&self) -> u32 {
        self.speed.frame_interval_ms(self.fps)
    }

    pub fn trimmed_frame_count(&self) -> usize {
        self.trim_out.saturating_sub(self.trim_in) + 1
    }

    /// Composite the active frame and return `(RgbaImage, ZoomCrop)`.
    pub fn render_current_frame(&self) -> (RgbaImage, ZoomCrop) {
        composite_frame(&self.frames, self.current_frame, self.style)
    }

    // ========================================================================
    // 24-Level Undo / Redo
    // ========================================================================

    fn snapshot(&self) -> DocSnapshot {
        DocSnapshot {
            title: self.title.clone(),
            frames: self.frames.clone(),
            current_frame: self.current_frame,
            trim_in: self.trim_in,
            trim_out: self.trim_out,
            style: self.style,
            fps: self.fps,
            speed: self.speed,
            loop_playback: self.loop_playback,
        }
    }

    fn restore(&mut self, snap: DocSnapshot) {
        self.title = snap.title;
        self.frames = snap.frames;
        self.current_frame = snap.current_frame.min(self.frames.len().saturating_sub(1));
        self.trim_in = snap.trim_in.min(self.frames.len().saturating_sub(1));
        self.trim_out = snap
            .trim_out
            .clamp(self.trim_in, self.frames.len().saturating_sub(1));
        self.style = snap.style;
        self.fps = snap.fps;
        self.speed = snap.speed;
        self.loop_playback = snap.loop_playback;
        self.ensure_current_visible();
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
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.restore(prev);
        self.status = format!("Undo ({} steps left)", self.undo_stack.len());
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
        self.status = format!("Redo ({} steps left)", self.redo_stack.len());
        true
    }

    // ========================================================================
    // Presentation Styling
    // ========================================================================

    pub fn set_wallpaper(&mut self, wp: Wallpaper) {
        if self.style.wallpaper == wp {
            return;
        }
        self.push_undo();
        self.style.wallpaper = wp;
        self.status = format!("Wallpaper: {}", wp.name());
    }

    pub fn set_padding(&mut self, pad: u16) {
        if self.style.padding == pad {
            return;
        }
        self.push_undo();
        self.style.padding = pad;
        self.status = format!("Frame padding: {pad}px");
    }

    pub fn set_corner_radius(&mut self, rad: u16) {
        if self.style.corner_radius == rad {
            return;
        }
        self.push_undo();
        self.style.corner_radius = rad;
        self.status = format!("Corner radius: {rad}px");
    }

    pub fn toggle_drop_shadow(&mut self) {
        self.push_undo();
        self.style.drop_shadow = !self.style.drop_shadow;
        self.status = format!(
            "Drop shadow: {}",
            if self.style.drop_shadow { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_title_chrome(&mut self) {
        self.push_undo();
        self.style.title_chrome = !self.style.title_chrome;
        self.status = format!(
            "Window title chrome: {}",
            if self.style.title_chrome { "ON" } else { "OFF" }
        );
    }

    // ========================================================================
    // Cursor, Click Ripple, Zoom Keyframes & Keystroke HUD
    // ========================================================================

    pub fn set_cursor_pos(&mut self, x: i32, y: i32) {
        let nx = x.clamp(0, OUT_W as i32 - 1);
        let ny = y.clamp(0, OUT_H as i32 - 1);
        if self.active_frame().cursor_x == nx && self.active_frame().cursor_y == ny {
            return;
        }
        self.push_undo();
        let fr = self.active_frame_mut();
        fr.cursor_x = nx;
        fr.cursor_y = ny;
        self.status = format!("Frame {} cursor & focus -> ({nx}, {ny})", self.current_frame + 1);
    }

    pub fn center_cursor(&mut self) {
        self.set_cursor_pos((OUT_W / 2) as i32, (OUT_H / 2) as i32);
    }

    pub fn toggle_click_ripple(&mut self) {
        self.push_undo();
        let on = {
            let fr = self.active_frame_mut();
            fr.click_ripple = !fr.click_ripple;
            fr.click_ripple
        };
        self.status = format!(
            "Frame {} click ripple: {}",
            self.current_frame + 1,
            if on { "ON" } else { "OFF" }
        );
    }

    pub fn set_zoom_kf(&mut self, kf: Option<u16>) {
        let clamped = kf.map(|z| z.clamp(100, 220));
        if self.active_frame().zoom_kf == clamped {
            return;
        }
        self.push_undo();
        self.active_frame_mut().zoom_kf = clamped;
        let eff = self.current_effective_zoom();
        match clamped {
            Some(z) => {
                self.status = format!(
                    "Frame {} zoom keyframe: {z}% ({})",
                    self.current_frame + 1,
                    format_zoom_x(z)
                );
            }
            None => {
                self.status = format!(
                    "Frame {} zoom: Auto Ease ({})",
                    self.current_frame + 1,
                    format_zoom_x(eff)
                );
            }
        }
    }

    pub fn set_key_hud(&mut self, label: &str) {
        let clean: String = label
            .chars()
            .filter(|&ch| (ch as u32) >= 0x20 && (ch as u32) != 0x7F)
            .take(28)
            .collect();
        if self.active_frame().key_hud == clean {
            return;
        }
        self.push_undo();
        self.active_frame_mut().key_hud = clean.clone();
        self.status = if clean.is_empty() {
            format!("Frame {} Keystroke HUD cleared", self.current_frame + 1)
        } else {
            format!("Frame {} Keystroke HUD: {clean}", self.current_frame + 1)
        };
    }

    pub fn push_hud_char(&mut self, ch: char) {
        if self.active_frame().key_hud.chars().count() >= 24 {
            return;
        }
        self.push_undo();
        self.active_frame_mut().key_hud.push(ch);
        let hud = self.active_frame().key_hud.clone();
        self.status = format!("Keystroke HUD: {hud}");
    }

    pub fn pop_hud_char(&mut self) {
        if self.active_frame().key_hud.is_empty() {
            return;
        }
        self.push_undo();
        self.active_frame_mut().key_hud.pop();
        let hud = self.active_frame().key_hud.clone();
        self.status = if hud.is_empty() {
            String::from("Keystroke HUD cleared")
        } else {
            format!("Keystroke HUD: {hud}")
        };
    }

    // ========================================================================
    // Timeline Navigation, Trim, Playback & Frame Management
    // ========================================================================

    pub fn ensure_current_visible(&mut self) {
        let n = self.frames.len();
        if n <= VISIBLE_TIMELINE_CARDS {
            self.timeline_scroll = 0;
            return;
        }
        if self.current_frame < self.timeline_scroll {
            self.timeline_scroll = self.current_frame;
        } else if self.current_frame >= self.timeline_scroll + VISIBLE_TIMELINE_CARDS {
            self.timeline_scroll = self.current_frame + 1 - VISIBLE_TIMELINE_CARDS;
        }
        let max_scroll = n.saturating_sub(VISIBLE_TIMELINE_CARDS);
        if self.timeline_scroll > max_scroll {
            self.timeline_scroll = max_scroll;
        }
    }

    pub fn visible_timeline_count(&self) -> usize {
        self.frames
            .len()
            .saturating_sub(self.timeline_scroll)
            .min(VISIBLE_TIMELINE_CARDS)
    }

    pub fn select_frame(&mut self, idx: usize) {
        if self.frames.is_empty() {
            return;
        }
        let clamped = idx.min(self.frames.len() - 1);
        self.current_frame = clamped;
        self.ensure_current_visible();
        let eff = self.current_effective_zoom();
        let mode = if self.active_frame().zoom_kf.is_some() {
            "Key"
        } else {
            "Auto"
        };
        self.status = format!(
            "Frame {}/{} ({}) · Zoom {} ({mode})",
            clamped + 1,
            self.frames.len(),
            self.active_frame().label,
            format_zoom_x(eff)
        );
    }

    pub fn first_frame(&mut self) {
        self.select_frame(0);
    }

    pub fn last_frame(&mut self) {
        if !self.frames.is_empty() {
            self.select_frame(self.frames.len() - 1);
        }
    }

    pub fn prev_frame(&mut self) {
        if self.frames.is_empty() {
            return;
        }
        let next = if self.current_frame == 0 {
            self.frames.len() - 1
        } else {
            self.current_frame - 1
        };
        self.select_frame(next);
    }

    pub fn next_frame(&mut self) {
        if self.frames.is_empty() {
            return;
        }
        let next = (self.current_frame + 1) % self.frames.len();
        self.select_frame(next);
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        if self.playing {
            if self.current_frame < self.trim_in || self.current_frame > self.trim_out {
                self.current_frame = self.trim_in;
                self.ensure_current_visible();
            }
            self.status = format!(
                "Playing F{}..F{} @ {} FPS ({})",
                self.trim_in + 1,
                self.trim_out + 1,
                self.fps,
                self.speed.label()
            );
        } else {
            self.status = format!("Paused on Frame {}/{}", self.current_frame + 1, self.frames.len());
        }
    }

    /// Advance one frame during playback respecting `[trim_in..=trim_out]` and `loop_playback`.
    pub fn step_playback(&mut self) -> bool {
        if !self.playing || self.frames.is_empty() {
            return false;
        }
        let start = self.trim_in.min(self.frames.len() - 1);
        let end = self.trim_out.clamp(start, self.frames.len() - 1);
        if self.current_frame < start || self.current_frame >= end {
            if self.loop_playback {
                self.current_frame = start;
            } else {
                self.current_frame = end;
                self.playing = false;
                self.status = format!("Playback finished at Frame {}", end + 1);
            }
        } else {
            self.current_frame += 1;
        }
        self.ensure_current_visible();
        true
    }

    pub fn set_fps(&mut self, fps: u16) {
        let valid = match fps {
            8 | 12 | 15 => fps,
            _ => 12,
        };
        if self.fps == valid {
            return;
        }
        self.push_undo();
        self.fps = valid;
        self.status = format!("Timeline rate: {valid} FPS ({}ms/f)", self.frame_interval_ms());
    }

    pub fn set_speed(&mut self, speed: SpeedMode) {
        if self.speed == speed {
            return;
        }
        self.push_undo();
        self.speed = speed;
        self.status = format!(
            "Playback speed: {} ({}ms/f)",
            speed.label(),
            self.frame_interval_ms()
        );
    }

    pub fn toggle_loop(&mut self) {
        self.push_undo();
        self.loop_playback = !self.loop_playback;
        self.status = format!(
            "Loop playback: {}",
            if self.loop_playback { "ON" } else { "OFF" }
        );
    }

    pub fn set_trim_in_here(&mut self) {
        self.push_undo();
        self.trim_in = self.current_frame;
        if self.trim_out < self.trim_in {
            self.trim_out = self.trim_in;
        }
        self.status = format!(
            "Trim range: F{}..F{} ({}f)",
            self.trim_in + 1,
            self.trim_out + 1,
            self.trimmed_frame_count()
        );
    }

    pub fn set_trim_out_here(&mut self) {
        self.push_undo();
        self.trim_out = self.current_frame;
        if self.trim_in > self.trim_out {
            self.trim_in = self.trim_out;
        }
        self.status = format!(
            "Trim range: F{}..F{} ({}f)",
            self.trim_in + 1,
            self.trim_out + 1,
            self.trimmed_frame_count()
        );
    }

    pub fn reset_trim_full(&mut self) {
        self.push_undo();
        self.trim_in = 0;
        self.trim_out = self.frames.len().saturating_sub(1);
        self.status = format!("Trim reset: Full F1..F{}", self.frames.len());
    }

    pub fn set_trim_range(&mut self, start_idx: usize, end_idx: usize) {
        if self.frames.is_empty() {
            return;
        }
        let last = self.frames.len() - 1;
        let a = start_idx.min(last);
        let b = end_idx.min(last);
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        self.push_undo();
        self.trim_in = lo;
        self.trim_out = hi;
        self.status = format!(
            "Trim range: F{}..F{} ({}f)",
            self.trim_in + 1,
            self.trim_out + 1,
            self.trimmed_frame_count()
        );
    }

    pub fn set_frame_label(&mut self, label: &str) {
        let clean = app_semantic::sanitize_utf8(label.trim(), 24);
        if clean.is_empty() {
            return;
        }
        self.push_undo();
        self.active_frame_mut().label = clean.clone();
        self.status = format!("Frame {} label -> {clean}", self.current_frame + 1);
    }

    pub fn capture_new_frame(&mut self) -> bool {
        if self.frames.len() >= MAX_FRAMES {
            self.status = format!("Max {MAX_FRAMES} frames reached");
            return false;
        }
        self.push_undo();
        let seq = self.next_capture_seq;
        self.next_capture_seq = self.next_capture_seq.saturating_add(1);
        let img = render_snapshot_capture(seq);
        let was_full_end = self.trim_out + 1 == self.frames.len();
        let insert_at = (self.current_frame + 1).min(self.frames.len());
        let fr = DemoFrame {
            label: format!("Snap #{}", seq + 1),
            source: FrameSource::Snapshot(seq),
            capture: img,
            cursor_x: (160 + ((seq as i32 * 37) % 120)).clamp(48, OUT_W as i32 - 48),
            cursor_y: (96 + ((seq as i32 * 23) % 72)).clamp(48, OUT_H as i32 - 48),
            click_ripple: false,
            zoom_kf: None,
            key_hud: String::new(),
        };
        self.frames.insert(insert_at, fr);
        self.current_frame = insert_at;
        if was_full_end {
            self.trim_out = self.frames.len() - 1;
        } else if insert_at <= self.trim_out {
            self.trim_out = (self.trim_out + 1).min(self.frames.len() - 1);
        }
        self.ensure_current_visible();
        self.status = format!(
            "Captured Snap #{} at Frame {}/{}",
            seq + 1,
            self.current_frame + 1,
            self.frames.len()
        );
        true
    }

    pub fn duplicate_frame(&mut self) -> bool {
        if self.frames.len() >= MAX_FRAMES || self.frames.is_empty() {
            self.status = format!("Cannot duplicate (max {MAX_FRAMES} frames)");
            return false;
        }
        self.push_undo();
        let was_full_end = self.trim_out + 1 == self.frames.len();
        let mut cloned = self.active_frame().clone();
        cloned.label = format!("{}*", cloned.label);
        let insert_at = self.current_frame + 1;
        self.frames.insert(insert_at, cloned);
        self.current_frame = insert_at;
        if was_full_end {
            self.trim_out = self.frames.len() - 1;
        } else if insert_at <= self.trim_out {
            self.trim_out = (self.trim_out + 1).min(self.frames.len() - 1);
        }
        self.ensure_current_visible();
        self.status = format!(
            "Duplicated frame -> Frame {}/{}",
            self.current_frame + 1,
            self.frames.len()
        );
        true
    }

    pub fn delete_frame(&mut self) -> bool {
        if self.frames.len() <= 1 {
            self.status = String::from("Cannot delete last frame");
            return false;
        }
        self.push_undo();
        let rem = self.current_frame;
        self.frames.remove(rem);
        let last = self.frames.len() - 1;
        if self.current_frame > last {
            self.current_frame = last;
        }
        if self.trim_out > last {
            self.trim_out = last;
        }
        if self.trim_in > self.trim_out {
            self.trim_in = self.trim_out;
        }
        self.ensure_current_visible();
        self.status = format!(
            "Deleted frame {} ({} frames left)",
            rem + 1,
            self.frames.len()
        );
        true
    }

    pub fn move_frame_left(&mut self) -> bool {
        if self.current_frame == 0 {
            return false;
        }
        self.push_undo();
        self.frames.swap(self.current_frame, self.current_frame - 1);
        self.current_frame -= 1;
        self.ensure_current_visible();
        self.status = format!("Moved frame left -> F{}", self.current_frame + 1);
        true
    }

    pub fn move_frame_right(&mut self) -> bool {
        if self.current_frame + 1 >= self.frames.len() {
            return false;
        }
        self.push_undo();
        self.frames.swap(self.current_frame, self.current_frame + 1);
        self.current_frame += 1;
        self.ensure_current_visible();
        self.status = format!("Moved frame right -> F{}", self.current_frame + 1);
        true
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.title = String::from("FreeModOS Demo Capture");
        self.frames = build_showcase_frames();
        self.current_frame = 3;
        self.trim_in = 0;
        self.trim_out = self.frames.len() - 1;
        self.style = PresentationStyle::default();
        self.fps = 12;
        self.speed = SpeedMode::Normal;
        self.loop_playback = true;
        self.playing = false;
        self.timeline_scroll = 0;
        self.status = String::from("Reloaded 10-frame FreeModOS Demo Showcase (Frame 4)");
    }

    // ========================================================================
    // Filesystem I/O & Industry Exports
    // ========================================================================

    pub fn import_png_frame(&mut self, fs: &dyn FsBackend) -> Result<String, String> {
        if self.frames.len() >= MAX_FRAMES {
            return Err(format!("Max {MAX_FRAMES} frames reached"));
        }
        let (img, used_path) = import_image_from_fs(fs, &self.import_path)?;
        self.push_undo();
        let was_full_end = self.trim_out + 1 == self.frames.len();
        let insert_at = (self.current_frame + 1).min(self.frames.len());
        let short_name = used_path
            .rsplit('/')
            .next()
            .unwrap_or("Import")
            .chars()
            .take(10)
            .collect::<String>();
        self.frames.insert(
            insert_at,
            DemoFrame {
                label: short_name,
                source: FrameSource::Imported,
                capture: img,
                cursor_x: (OUT_W / 2) as i32,
                cursor_y: (OUT_H / 2) as i32,
                click_ripple: false,
                zoom_kf: None,
                key_hud: String::new(),
            },
        );
        self.current_frame = insert_at;
        if was_full_end {
            self.trim_out = self.frames.len() - 1;
        } else if insert_at <= self.trim_out {
            self.trim_out = (self.trim_out + 1).min(self.frames.len() - 1);
        }
        self.import_path = used_path.clone();
        self.ensure_current_visible();
        self.status = format!("Imported {used_path} -> Frame {}", self.current_frame + 1);
        Ok(used_path)
    }

    pub fn export_gif_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let (bytes, count) = export_animated_gif_bytes(
            &self.frames,
            self.trim_in,
            self.trim_out,
            self.style,
            self.fps,
            self.speed,
            self.loop_playback,
        )?;
        fs.write_file(DEFAULT_GIF_PATH, &bytes)?;
        self.status = format!(
            "Exported GIF89a ({count}f, {} KB) -> {DEFAULT_GIF_PATH}",
            (bytes.len() + 1023) / 1024
        );
        Ok(bytes.len())
    }

    pub fn export_frame_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let bytes = export_frame_png_bytes(&self.frames, self.current_frame, self.style)?;
        fs.write_file(DEFAULT_FRAME_PNG_PATH, &bytes)?;
        self.status = format!(
            "Exported F{} PNG ({} KB) -> {DEFAULT_FRAME_PNG_PATH}",
            self.current_frame + 1,
            (bytes.len() + 1023) / 1024
        );
        Ok(bytes.len())
    }

    pub fn export_strip_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let (bytes, w, h, count) =
            export_filmstrip_png_bytes(&self.frames, self.trim_in, self.trim_out, self.style)?;
        fs.write_file(DEFAULT_STRIP_PNG_PATH, &bytes)?;
        self.status = format!(
            "Exported Strip ({count}f {w}x{h}) -> {DEFAULT_STRIP_PNG_PATH}"
        );
        Ok(bytes.len())
    }

    pub fn export_mp4_script_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let script = generate_ffmpeg_mp4_script(
            &self.title,
            self.trim_in,
            self.trim_out,
            self.fps,
            self.speed,
        );
        let bytes = script.as_bytes();
        fs.write_file(DEFAULT_MP4_SCRIPT_PATH, bytes)?;
        self.status = format!(
            "Exported FFmpeg MP4 script ({} B) -> {DEFAULT_MP4_SCRIPT_PATH}",
            bytes.len()
        );
        Ok(bytes.len())
    }

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let path = if self.project_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.project_path.clone()
        };
        let json = serialize_project_json(
            &self.title,
            self.style,
            self.fps,
            self.speed,
            self.loop_playback,
            self.trim_in,
            self.trim_out,
            self.current_frame,
            &self.frames,
        );
        fs.write_file(&path, json.as_bytes())?;
        self.dirty = false;
        self.status = format!("Saved project ({} B) -> {path}", json.len());
        Ok(json.len())
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        let path = if self.project_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.project_path.clone()
        };
        let raw = fs.read_file(&path, 8 * 1024 * 1024)?;
        let text = core::str::from_utf8(&raw)
            .map_err(|_| String::from("Project file is not valid UTF-8"))?;
        let loaded = parse_project_json(text)?;
        self.push_undo();
        self.title = loaded.title;
        self.style = loaded.style;
        self.fps = loaded.fps;
        self.speed = loaded.speed;
        self.loop_playback = loaded.loop_playback;
        self.trim_in = loaded.trim_in;
        self.trim_out = loaded.trim_out;
        self.current_frame = loaded.current_frame;
        self.frames = loaded.frames;
        self.playing = false;
        self.dirty = false;
        self.ensure_current_visible();
        let n = self.frames.len();
        self.status = format!("Loaded {n}-frame project <- {path}");
        Ok(n)
    }
}
