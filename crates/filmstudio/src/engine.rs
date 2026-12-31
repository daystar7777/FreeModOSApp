//! Layout geometry, hit-testing, application state, live preview cache, and `FsBackend`
//! persistence/export engine for FilmStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{LogActor, SemanticLogger};
use gui_core::Rect;
use studio_io::{FsBackend, RgbaImage};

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

use crate::project::{deserialize_fproj, serialize_fproj};
use crate::render::{
    compute_frame_audio_level, export_gif_bytes, export_png_bytes, export_storyboard_pdf_bytes,
    export_wav_bytes, render_frame,
};
use crate::timeline::{
    AddClipPreset, Clip, GradeField, GradePreset, Timeline, TrackId, TransitionKind,
};

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const APPDATA_DIR: &str = "/home/.appdata/filmstudio";
pub const HOME_DIR: &str = "/home";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Timeline,
    Filename,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    // Toolbar
    NewProject,
    SaveProject,
    LoadProject,
    ExportGif,
    ExportWav,
    ExportPng,
    ExportPdf,
    Undo,
    Redo,
    ResetDemo,
    FilenameBox,
    // Monitor & Transport
    PreviewViewport,
    JumpStart,
    StepPrev,
    PlayPause,
    StepNext,
    JumpEnd,
    SplitClip,
    TrimInDec,
    TrimInInc,
    TrimOutDec,
    TrimOutInc,
    DeleteClip,
    LoopToggle,
    // Color Grading
    GradeReset,
    GradePreset(GradePreset),
    GradeDec(GradeField),
    GradeInc(GradeField),
    // Transition & Add Clip
    Transition(TransitionKind),
    AddClip(AddClipPreset),
    // Timeline
    TimelineRuler,
    ToggleTrack(TrackId),
    Clip(u32),
    TrackLane(TrackId),
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub app_control: Rect,
    // Toolbar Row 1
    pub toolbar: Rect,
    pub btn_new: Rect,
    pub btn_save: Rect,
    pub btn_load: Rect,
    pub btn_exp_gif: Rect,
    pub btn_exp_wav: Rect,
    pub btn_exp_png: Rect,
    pub btn_exp_pdf: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,
    pub btn_demo: Rect,
    pub filename_box: Rect,
    pub info_pill: Rect,

    // Monitor Panel
    pub monitor_panel: Rect,
    pub timecode_pill: Rect,
    pub preview_viewport: Rect,
    pub btn_start: Rect,
    pub btn_prev: Rect,
    pub btn_play: Rect,
    pub btn_next: Rect,
    pub btn_end: Rect,
    pub btn_split: Rect,
    pub btn_trim_in_dec: Rect,
    pub btn_trim_in_inc: Rect,
    pub btn_trim_out_dec: Rect,
    pub btn_trim_out_inc: Rect,
    pub btn_del_clip: Rect,
    pub btn_loop: Rect,

    // Right Inspector Panel
    pub inspector_panel: Rect,
    pub btn_grade_reset: Rect,
    pub grade_preset_btns: [(GradePreset, Rect); 4],
    pub grade_rows: [(GradeField, Rect, Rect, Rect); 5],
    pub transition_btns: [(TransitionKind, Rect); 5],
    pub add_clip_btns: [(AddClipPreset, Rect); 6],

    // Bottom Multi-Track Timeline
    pub timeline_panel: Rect,
    pub timeline_header: Rect,
    pub timeline_ruler: Rect,
    pub track_v2_hdr: Rect,
    pub btn_toggle_v2: Rect,
    pub track_v2_lane: Rect,
    pub track_v1_hdr: Rect,
    pub btn_toggle_v1: Rect,
    pub track_v1_lane: Rect,
    pub track_a1_hdr: Rect,
    pub btn_toggle_a1: Rect,
    pub track_a1_lane: Rect,

    // Status Bar
    pub status_bar: Rect,
}

pub fn layout() -> Layout {
    let grade_preset_btns = [
        (GradePreset::Neutral, Rect::new(566, 99, 636, 121)),
        (GradePreset::CinemaTealOrange, Rect::new(640, 99, 722, 121)),
        (GradePreset::NoirBW, Rect::new(726, 99, 804, 121)),
        (GradePreset::WarmVintage, Rect::new(808, 99, 884, 121)),
    ];

    let mut grade_rows = [(GradeField::Exposure, Rect::EMPTY, Rect::EMPTY, Rect::EMPTY); 5];
    for (i, &field) in GradeField::ALL.iter().enumerate() {
        let ry = 125 + (i as i32) * 20;
        grade_rows[i] = (
            field,
            Rect::new(566, ry, 820, ry + 18),
            Rect::new(824, ry, 852, ry + 18),
            Rect::new(856, ry, 884, ry + 18),
        );
    }

    let transition_btns = [
        (TransitionKind::Cut, Rect::new(566, 248, 614, 272)),
        (TransitionKind::Crossfade, Rect::new(618, 248, 674, 272)),
        (TransitionKind::WipeLeft, Rect::new(678, 248, 740, 272)),
        (TransitionKind::WipeRight, Rect::new(744, 248, 806, 272)),
        (TransitionKind::DipToBlack, Rect::new(810, 248, 884, 272)),
    ];

    let add_clip_btns = [
        (AddClipPreset::Color, Rect::new(566, 300, 668, 324)),
        (AddClipPreset::Gradient, Rect::new(674, 300, 776, 324)),
        (AddClipPreset::Title, Rect::new(782, 300, 884, 324)),
        (AddClipPreset::Shape, Rect::new(566, 330, 668, 354)),
        (AddClipPreset::Overlay, Rect::new(674, 330, 776, 354)),
        (AddClipPreset::Audio, Rect::new(782, 330, 884, 354)),
    ];

    Layout {
        app_control: Rect::from_xywh(0, 0, WIN_W, 32),
        toolbar: Rect::new(8, 36, 892, 66),
        btn_new: Rect::new(14, 40, 54, 62),
        btn_save: Rect::new(58, 40, 106, 62),
        btn_load: Rect::new(110, 40, 158, 62),
        btn_exp_gif: Rect::new(166, 40, 228, 62),
        btn_exp_wav: Rect::new(232, 40, 294, 62),
        btn_exp_png: Rect::new(298, 40, 360, 62),
        btn_exp_pdf: Rect::new(364, 40, 426, 62),
        btn_undo: Rect::new(434, 40, 480, 62),
        btn_redo: Rect::new(484, 40, 530, 62),
        btn_demo: Rect::new(536, 40, 584, 62),
        filename_box: Rect::new(592, 40, 758, 62),
        info_pill: Rect::new(764, 40, 886, 62),

        monitor_panel: Rect::new(8, 72, 552, 366),
        timecode_pill: Rect::new(316, 76, 544, 96),
        preview_viewport: Rect::from_xywh(72, 99, 416, 234),
        btn_start: Rect::new(14, 337, 42, 361),
        btn_prev: Rect::new(46, 337, 74, 361),
        btn_play: Rect::new(78, 337, 138, 361),
        btn_next: Rect::new(142, 337, 170, 361),
        btn_end: Rect::new(174, 337, 202, 361),
        btn_split: Rect::new(210, 337, 268, 361),
        btn_trim_in_dec: Rect::new(274, 337, 308, 361),
        btn_trim_in_inc: Rect::new(312, 337, 346, 361),
        btn_trim_out_dec: Rect::new(352, 337, 392, 361),
        btn_trim_out_inc: Rect::new(396, 337, 436, 361),
        btn_del_clip: Rect::new(442, 337, 498, 361),
        btn_loop: Rect::new(502, 337, 546, 361),

        inspector_panel: Rect::new(558, 72, 892, 366),
        btn_grade_reset: Rect::new(822, 76, 884, 95),
        grade_preset_btns,
        grade_rows,
        transition_btns,
        add_clip_btns,

        timeline_panel: Rect::new(8, 372, 892, 566),
        timeline_header: Rect::new(14, 378, 122, 404),
        timeline_ruler: Rect::new(128, 378, 884, 404),
        track_v2_hdr: Rect::new(14, 408, 122, 454),
        btn_toggle_v2: Rect::new(84, 420, 118, 442),
        track_v2_lane: Rect::new(128, 408, 884, 454),
        track_v1_hdr: Rect::new(14, 460, 122, 506),
        btn_toggle_v1: Rect::new(84, 472, 118, 494),
        track_v1_lane: Rect::new(128, 460, 884, 506),
        track_a1_hdr: Rect::new(14, 512, 122, 558),
        btn_toggle_a1: Rect::new(84, 524, 118, 546),
        track_a1_lane: Rect::new(128, 512, 884, 558),

        status_bar: Rect::new(8, 570, 892, 594),
    }
}

impl Layout {
    pub fn lane_for(&self, track: TrackId) -> Rect {
        match track {
            TrackId::V2 => self.track_v2_lane,
            TrackId::V1 => self.track_v1_lane,
            TrackId::A1 => self.track_a1_lane,
        }
    }

    /// Map a timeline frame index into an X screen coordinate inside the timeline ruler/lanes.
    pub fn frame_to_x(&self, frame: u32, total_frames: u32) -> i32 {
        let total = total_frames.max(1) as i64;
        let w = self.timeline_ruler.width().max(1) as i64;
        let x = self.timeline_ruler.left as i64 + (frame as i64 * w) / total;
        (x as i32).clamp(self.timeline_ruler.left, self.timeline_ruler.right)
    }

    /// Map a screen X coordinate inside the timeline into a clamped frame index.
    pub fn x_to_frame(&self, x: i32, total_frames: u32) -> u32 {
        let total = total_frames.max(1);
        let rel = (x - self.timeline_ruler.left).clamp(0, self.timeline_ruler.width().max(1));
        let f = ((rel as u64) * (total as u64)) / (self.timeline_ruler.width().max(1) as u64);
        (f as u32).min(total.saturating_sub(1))
    }

    /// Screen rectangle of a timeline clip, strictly clamped inside its track lane.
    pub fn clip_rect(&self, clip: &Clip, total_frames: u32) -> Rect {
        let lane = self.lane_for(clip.track);
        let x0 = self.frame_to_x(clip.start_frame, total_frames);
        let x1 = self.frame_to_x(clip.end_frame(), total_frames);
        let left = x0.clamp(lane.left + 1, (lane.right - 4).max(lane.left + 1));
        let right = x1.max(left + 4).min(lane.right - 1);
        Rect::new(left, lane.top + 3, right, lane.bottom - 3)
    }
}

pub fn sanitize_filename_stem(raw: &str) -> String {
    let trimmed = raw.trim();
    let stem = trimmed
        .strip_suffix(".fproj")
        .or_else(|| trimmed.strip_suffix(".gif"))
        .or_else(|| trimmed.strip_suffix(".wav"))
        .or_else(|| trimmed.strip_suffix(".png"))
        .or_else(|| trimmed.strip_suffix(".pdf"))
        .unwrap_or(trimmed);
    let mut out = String::new();
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
            if out.len() >= 28 {
                break;
            }
        }
    }
    if out.is_empty() {
        String::from("showcase")
    } else {
        out
    }
}

pub struct AppState {
    pub timeline: Timeline,
    pub playing: bool,
    pub focus: FocusArea,
    pub filename: String,
    pub status: String,
    pub preview: RgbaImage,
    pub audio_level: u8,
    pub last_export_path: String,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new() -> Self {
        let timeline = Timeline::new_showcase();
        let preview = render_frame(&timeline, timeline.playhead);
        let audio_level = compute_frame_audio_level(&timeline, timeline.playhead);
        Self {
            timeline,
            playing: false,
            focus: FocusArea::Timeline,
            filename: String::from("showcase"),
            status: String::from("Ready - 4-clip cinematic showcase loaded (72f @ 12 FPS)"),
            preview,
            audio_level,
            last_export_path: String::new(),
            sem_log: SemanticLogger::new("filmstudio"),
        }
    }

    pub fn refresh_preview(&mut self) {
        self.preview = render_frame(&self.timeline, self.timeline.playhead);
        self.audio_level = compute_frame_audio_level(&self.timeline, self.timeline.playhead);
    }

    pub fn new_blank_project(&mut self) {
        self.playing = false;
        self.timeline = Timeline::new_blank();
        self.filename = String::from("untitled");
        self.refresh_preview();
        self.status = String::from("Created new blank sequence (24f @ 12 FPS)");
    }

    pub fn reset_showcase(&mut self) {
        self.playing = false;
        self.timeline = Timeline::new_showcase();
        self.filename = String::from("showcase");
        self.refresh_preview();
        self.status = String::from("Loaded 4-clip cinematic showcase sequence");
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.status = if self.playing {
            format!("Playing from {}", self.timeline.format_timecode(self.timeline.playhead))
        } else {
            format!("Paused at {}", self.timeline.format_timecode(self.timeline.playhead))
        };
    }

    pub fn tick_playback(&mut self) -> bool {
        if !self.playing {
            return false;
        }
        if !self.timeline.advance_playback() {
            self.playing = false;
            self.status = String::from("Playback finished");
        }
        self.refresh_preview();
        true
    }

    pub fn scrub_to(&mut self, frame: u32) {
        self.timeline.scrub_to(frame);
        self.refresh_preview();
    }

    pub fn step_prev(&mut self) {
        self.playing = false;
        self.timeline.step_prev();
        self.refresh_preview();
        self.status = format!("Frame {}", self.timeline.format_timecode(self.timeline.playhead));
    }

    pub fn step_next(&mut self) {
        self.playing = false;
        self.timeline.step_next();
        self.refresh_preview();
        self.status = format!("Frame {}", self.timeline.format_timecode(self.timeline.playhead));
    }

    pub fn jump_start(&mut self) {
        self.timeline.jump_start();
        self.refresh_preview();
        self.status = String::from("Jumped to 00:00:00:00");
    }

    pub fn jump_end(&mut self) {
        self.playing = false;
        self.timeline.jump_end();
        self.refresh_preview();
        self.status = format!("Jumped to {}", self.timeline.format_timecode(self.timeline.playhead));
    }

    pub fn split_at_playhead(&mut self) {
        match self.timeline.split_at_playhead() {
            Ok(new_id) => {
                self.refresh_preview();
                self.status = format!(
                    "Split clip at frame {} (new clip #{})",
                    self.timeline.playhead, new_id
                );
            }
            Err(msg) => {
                self.status = String::from(msg);
            }
        }
    }

    pub fn trim_in(&mut self, delta: i32) {
        if self.timeline.trim_in(delta) {
            self.refresh_preview();
            self.status = format!("Trimmed clip In by {:+}f", delta);
        } else {
            self.status = String::from("Cannot trim clip In further");
        }
    }

    pub fn trim_out(&mut self, delta: i32) {
        if self.timeline.trim_out(delta) {
            self.refresh_preview();
            self.status = format!("Trimmed clip Out by {:+}f", delta);
        } else {
            self.status = String::from("Cannot trim clip Out further");
        }
    }

    pub fn delete_selected_clip(&mut self) {
        if self.timeline.delete_selected() {
            self.refresh_preview();
            self.status = format!("Deleted clip ({} remaining)", self.timeline.clips.len());
        } else {
            self.status = String::from("Keep at least 1 clip on timeline");
        }
    }

    pub fn add_clip(&mut self, preset: AddClipPreset) {
        if let Some(id) = self.timeline.add_clip_preset(preset) {
            self.refresh_preview();
            self.status = format!("{} (clip #{})", preset.label(), id);
        } else {
            self.status = String::from("Max clip limit reached");
        }
    }

    pub fn set_transition(&mut self, tr: TransitionKind) {
        if self.timeline.set_selected_transition(tr) {
            self.refresh_preview();
            self.status = format!("Transition set to {}", tr.label());
        } else {
            self.status = format!("Transition already {}", tr.label());
        }
    }

    pub fn toggle_track(&mut self, track: TrackId) {
        let now_off = self.timeline.toggle_track(track);
        self.refresh_preview();
        self.status = match (track, now_off) {
            (TrackId::A1, true) => format!("Muted {} track", track.label()),
            (TrackId::A1, false) => format!("Unmuted {} track", track.label()),
            (_, true) => format!("Hidden {} track", track.label()),
            (_, false) => format!("Shown {} track", track.label()),
        };
    }

    pub fn apply_grade_preset(&mut self, preset: GradePreset) {
        self.timeline.apply_grade_preset(preset);
        self.refresh_preview();
        self.status = format!("Applied {}", preset.label());
    }

    pub fn step_grade(&mut self, field: GradeField, delta: i16) {
        self.timeline.step_grade(field, delta);
        self.refresh_preview();
        self.status = format!(
            "{}: {}",
            field.label(),
            self.timeline.grade.field_value_string(field)
        );
    }

    pub fn set_grade_field(&mut self, field: GradeField, value: i32) {
        self.timeline.push_undo();
        match field {
            GradeField::Exposure => self.timeline.grade.exposure = value.clamp(-100, 100) as i16,
            GradeField::Contrast => self.timeline.grade.contrast = value.clamp(-100, 100) as i16,
            GradeField::Saturation => self.timeline.grade.saturation = value.clamp(-100, 100) as i16,
            GradeField::Temperature => {
                self.timeline.grade.temperature = value.clamp(-100, 100) as i16
            }
            GradeField::Vignette => self.timeline.grade.vignette = value.clamp(0, 100) as u8,
        }
        self.timeline.grade.preset = GradePreset::Custom;
        self.refresh_preview();
        self.status = format!(
            "{}: {}",
            field.label(),
            self.timeline.grade.field_value_string(field)
        );
    }

    pub fn grade_field_value(&self, field: GradeField) -> i32 {
        match field {
            GradeField::Exposure => self.timeline.grade.exposure as i32,
            GradeField::Contrast => self.timeline.grade.contrast as i32,
            GradeField::Saturation => self.timeline.grade.saturation as i32,
            GradeField::Temperature => self.timeline.grade.temperature as i32,
            GradeField::Vignette => self.timeline.grade.vignette as i32,
        }
    }

    pub fn reset_grade(&mut self) {
        self.timeline.reset_grade();
        self.refresh_preview();
        self.status = String::from("Reset color grading to Neutral");
    }

    pub fn undo(&mut self) -> bool {
        if self.timeline.undo() {
            self.refresh_preview();
            self.status = format!("Undo (remaining: {})", self.timeline.undo_len());
            true
        } else {
            self.status = String::from("Nothing to undo");
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.timeline.redo() {
            self.refresh_preview();
            self.status = format!("Redo (remaining: {})", self.timeline.redo_len());
            true
        } else {
            self.status = String::from("Nothing to redo");
            false
        }
    }

    pub fn set_filename(&mut self, raw: &str) {
        self.filename = sanitize_filename_stem(raw);
    }

    pub fn push_filename_char(&mut self, ch: char) {
        if (ch.is_ascii_alphanumeric() || ch == '_' || ch == '-') && self.filename.len() < 28 {
            self.filename.push(ch);
        }
    }

    pub fn pop_filename_char(&mut self) {
        self.filename.pop();
    }

    /// Save `.fproj` project file to `/home/.appdata/filmstudio/<stem>.fproj`.
    pub fn save_project(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let stem = sanitize_filename_stem(&self.filename);
        let path = format!("{}/{}.fproj", APPDATA_DIR, stem);
        let json = serialize_fproj(&self.timeline);
        if let Err(e) = fs.write_file(&path, json.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "project.save", &path, &e);
            return Err(e);
        }
        self.last_export_path = path.clone();
        self.status = format!("Saved {} ({} B)", path, json.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "project.save",
            &path,
            &format!("{}B {} clips", json.len(), self.timeline.clips.len()),
        );
        Ok(path)
    }

    /// Load `.fproj` project file from `/home/.appdata/filmstudio/<stem>.fproj` (fallback `/home/<stem>.fproj`).
    pub fn load_project(&mut self, fs: &impl FsBackend) -> Result<String, String> {
        let stem = sanitize_filename_stem(&self.filename);
        let primary = format!("{}/{}.fproj", APPDATA_DIR, stem);
        let fallback = format!("{}/{}.fproj", HOME_DIR, stem);
        let (path, bytes) = match fs.read_file(&primary, 256 * 1024) {
            Ok(b) => (primary, b),
            Err(_) => match fs.read_file(&fallback, 256 * 1024) {
                Ok(b) => (fallback, b),
                Err(e) => {
                    self.sem_log.log_error(now_ms(), 0, "project.load", &primary, &e);
                    return Err(e);
                }
            },
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let msg = String::from("Invalid UTF-8 in .fproj");
                self.sem_log.log_error(now_ms(), 0, "project.load", &path, &msg);
                return Err(msg);
            }
        };
        let tl = match deserialize_fproj(text) {
            Ok(t) => t,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "project.load", &path, &e);
                return Err(e);
            }
        };
        self.playing = false;
        self.timeline = tl;
        self.refresh_preview();
        self.last_export_path = path.clone();
        self.status = format!("Loaded {} ({} clips)", path, self.timeline.clips.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "project.load",
            &path,
            &format!("{}B {} clips", bytes.len(), self.timeline.clips.len()),
        );
        Ok(path)
    }

    /// Export full rendered sequence as Animated GIF89a to `/home/<stem>.gif`.
    pub fn export_gif(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let stem = sanitize_filename_stem(&self.filename);
        let path = format!("{}/{}.gif", HOME_DIR, stem);
        let bytes = export_gif_bytes(&self.timeline);
        if bytes.is_empty() {
            let msg = String::from("Empty GIF output");
            self.sem_log.log_error(now_ms(), 0, "export.gif", &path, &msg);
            return Err(msg);
        }
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(now_ms(), 0, "export.gif", &path, &e);
            return Err(e);
        }
        self.last_export_path = path.clone();
        self.status = format!("Exported {} ({} KiB)", path, (bytes.len() + 1023) / 1024);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.gif",
            &path,
            &format!("{}B", bytes.len()),
        );
        Ok(path)
    }

    /// Export synthesized `A1` audio mixdown as 16-bit PCM WAV to `/home/<stem>.wav`.
    pub fn export_wav(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let stem = sanitize_filename_stem(&self.filename);
        let path = format!("{}/{}.wav", HOME_DIR, stem);
        let bytes = export_wav_bytes(&self.timeline);
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(now_ms(), 0, "export.wav", &path, &e);
            return Err(e);
        }
        self.last_export_path = path.clone();
        self.status = format!("Exported {} ({} KiB)", path, (bytes.len() + 1023) / 1024);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.wav",
            &path,
            &format!("{}B", bytes.len()),
        );
        Ok(path)
    }

    /// Export current composited preview frame as PNG to `/home/<stem>.png`.
    pub fn export_png(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let stem = sanitize_filename_stem(&self.filename);
        let path = format!("{}/{}.png", HOME_DIR, stem);
        let bytes = export_png_bytes(&self.timeline);
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(now_ms(), 0, "export.png", &path, &e);
            return Err(e);
        }
        self.last_export_path = path.clone();
        self.status = format!("Exported {} ({} KiB)", path, (bytes.len() + 1023) / 1024);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.png",
            &path,
            &format!("{}B", bytes.len()),
        );
        Ok(path)
    }

    /// Export 4-keyframe Storyboard PDF 1.4 to `/home/<stem>.pdf`.
    pub fn export_pdf(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let stem = sanitize_filename_stem(&self.filename);
        let path = format!("{}/{}.pdf", HOME_DIR, stem);
        let bytes = export_storyboard_pdf_bytes(&self.timeline, &stem);
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(now_ms(), 0, "export.pdf", &path, &e);
            return Err(e);
        }
        self.last_export_path = path.clone();
        self.status = format!("Exported {} ({} KiB)", path, (bytes.len() + 1023) / 1024);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.pdf",
            &path,
            &format!("{}B", bytes.len()),
        );
        Ok(path)
    }

    /// Execute headless semantic command string on the Preview / Timeline document node.
    /// Supported commands: `scrub <frame>`, `split`, `title <text>`, `grade <exp> <con> <sat> <temp> <vig>`.
    pub fn execute_semantic_command(&mut self, cmd: &str) -> bool {
        let trimmed = cmd.trim();
        let mut parts = trimmed.split_whitespace();
        let Some(verb) = parts.next() else {
            return false;
        };
        match verb {
            "scrub" => {
                if let Some(f) = parts.next().and_then(|s| s.parse::<u32>().ok()) {
                    self.scrub_to(f);
                    self.status = format!("Scrubbed to frame {}", self.timeline.playhead);
                    return true;
                }
                false
            }
            "split" => {
                self.split_at_playhead();
                true
            }
            "title" => {
                let rest = trimmed.strip_prefix("title").unwrap_or("").trim();
                if rest.is_empty() {
                    return false;
                }
                self.timeline.push_undo();
                if let Some(c) = self.timeline.selected_mut() {
                    c.title_text = String::from(rest);
                    self.refresh_preview();
                    self.status = format!("Updated clip title to '{}'", rest);
                    return true;
                }
                false
            }
            "grade" => {
                let vals: Vec<i16> = parts.filter_map(|s| s.parse::<i16>().ok()).collect();
                if vals.len() == 5 {
                    self.timeline.push_undo();
                    self.timeline.grade.exposure = vals[0].clamp(-100, 100);
                    self.timeline.grade.contrast = vals[1].clamp(-100, 100);
                    self.timeline.grade.saturation = vals[2].clamp(-100, 100);
                    self.timeline.grade.temperature = vals[3].clamp(-100, 100);
                    self.timeline.grade.vignette = vals[4].clamp(0, 100) as u8;
                    self.timeline.grade.preset = GradePreset::Custom;
                    self.refresh_preview();
                    self.status = String::from("Applied custom color grade");
                    return true;
                }
                false
            }
            _ => false,
        }
    }
}

pub fn hit_test(l: &Layout, state: &AppState, x: i32, y: i32) -> Option<Hit> {
    // Row 1 Toolbar
    if l.btn_new.contains_point(x, y) { return Some(Hit::NewProject); }
    if l.btn_save.contains_point(x, y) { return Some(Hit::SaveProject); }
    if l.btn_load.contains_point(x, y) { return Some(Hit::LoadProject); }
    if l.btn_exp_gif.contains_point(x, y) { return Some(Hit::ExportGif); }
    if l.btn_exp_wav.contains_point(x, y) { return Some(Hit::ExportWav); }
    if l.btn_exp_png.contains_point(x, y) { return Some(Hit::ExportPng); }
    if l.btn_exp_pdf.contains_point(x, y) { return Some(Hit::ExportPdf); }
    if l.btn_undo.contains_point(x, y) { return Some(Hit::Undo); }
    if l.btn_redo.contains_point(x, y) { return Some(Hit::Redo); }
    if l.btn_demo.contains_point(x, y) { return Some(Hit::ResetDemo); }
    if l.filename_box.contains_point(x, y) { return Some(Hit::FilenameBox); }

    // Monitor & Transport
    if l.preview_viewport.contains_point(x, y) { return Some(Hit::PreviewViewport); }
    if l.btn_start.contains_point(x, y) { return Some(Hit::JumpStart); }
    if l.btn_prev.contains_point(x, y) { return Some(Hit::StepPrev); }
    if l.btn_play.contains_point(x, y) { return Some(Hit::PlayPause); }
    if l.btn_next.contains_point(x, y) { return Some(Hit::StepNext); }
    if l.btn_end.contains_point(x, y) { return Some(Hit::JumpEnd); }
    if l.btn_split.contains_point(x, y) { return Some(Hit::SplitClip); }
    if l.btn_trim_in_dec.contains_point(x, y) { return Some(Hit::TrimInDec); }
    if l.btn_trim_in_inc.contains_point(x, y) { return Some(Hit::TrimInInc); }
    if l.btn_trim_out_dec.contains_point(x, y) { return Some(Hit::TrimOutDec); }
    if l.btn_trim_out_inc.contains_point(x, y) { return Some(Hit::TrimOutInc); }
    if l.btn_del_clip.contains_point(x, y) { return Some(Hit::DeleteClip); }
    if l.btn_loop.contains_point(x, y) { return Some(Hit::LoopToggle); }

    // Right Inspector: Grading, Transitions, Add Clips
    if l.btn_grade_reset.contains_point(x, y) { return Some(Hit::GradeReset); }
    for &(preset, rect) in &l.grade_preset_btns {
        if rect.contains_point(x, y) { return Some(Hit::GradePreset(preset)); }
    }
    for &(field, _, minus_r, plus_r) in &l.grade_rows {
        if minus_r.contains_point(x, y) { return Some(Hit::GradeDec(field)); }
        if plus_r.contains_point(x, y) { return Some(Hit::GradeInc(field)); }
    }
    for &(tr, rect) in &l.transition_btns {
        if rect.contains_point(x, y) { return Some(Hit::Transition(tr)); }
    }
    for &(preset, rect) in &l.add_clip_btns {
        if rect.contains_point(x, y) { return Some(Hit::AddClip(preset)); }
    }

    // Timeline Ruler & Track Header Toggles
    if l.timeline_ruler.contains_point(x, y) { return Some(Hit::TimelineRuler); }
    if l.btn_toggle_v2.contains_point(x, y) { return Some(Hit::ToggleTrack(TrackId::V2)); }
    if l.btn_toggle_v1.contains_point(x, y) { return Some(Hit::ToggleTrack(TrackId::V1)); }
    if l.btn_toggle_a1.contains_point(x, y) { return Some(Hit::ToggleTrack(TrackId::A1)); }

    // Timeline Clips (reverse order so top-most overlapping clip wins)
    let total = state.timeline.total_frames();
    for clip in state.timeline.clips.iter().rev() {
        let cr = l.clip_rect(clip, total);
        if cr.contains_point(x, y) {
            return Some(Hit::Clip(clip.id));
        }
    }

    if l.track_v2_lane.contains_point(x, y) { return Some(Hit::TrackLane(TrackId::V2)); }
    if l.track_v1_lane.contains_point(x, y) { return Some(Hit::TrackLane(TrackId::V1)); }
    if l.track_a1_lane.contains_point(x, y) { return Some(Hit::TrackLane(TrackId::A1)); }

    None
}
