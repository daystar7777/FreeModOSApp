//! Pure-Rust multi-track nonlinear timeline data model, clip editing, color grading,
//! and 16-level Undo/Redo history for FilmStudio Pro.
//!
//! Strictly `no_std + alloc` compatible and heap-backed for 64 KiB bare-metal stacks.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const FRAME_W: u32 = 240;
pub const FRAME_H: u32 = 135;
pub const DEFAULT_FPS: u16 = 12;
pub const AUDIO_SAMPLE_RATE: u32 = 22_050;
pub const MAX_UNDO: usize = 16;
pub const MAX_CLIPS: usize = 32;
pub const MIN_CLIP_FRAMES: u32 = 2;
pub const MAX_CLIP_FRAMES: u32 = 240;

#[inline]
pub const fn pack_argb(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
pub const fn unpack_argb(px: u32) -> (u8, u8, u8, u8) {
    (
        ((px >> 16) & 0xFF) as u8,
        ((px >> 8) & 0xFF) as u8,
        (px & 0xFF) as u8,
        ((px >> 24) & 0xFF) as u8,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackId {
    V1,
    V2,
    A1,
}

impl TrackId {
    pub const fn code(self) -> &'static str {
        match self {
            Self::V1 => "V1",
            Self::V2 => "V2",
            Self::A1 => "A1",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::V1 => "V1 Main Video",
            Self::V2 => "V2 Overlay",
            Self::A1 => "A1 Audio",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "V1" | "v1" => Some(Self::V1),
            "V2" | "v2" => Some(Self::V2),
            "A1" | "a1" => Some(Self::A1),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKind {
    TitleCard,
    GradientMotion,
    SplitScreen,
    SolidColor,
    ShapeMotion,
    PipOverlay,
    AudioSynth,
}

impl ClipKind {
    pub const fn code(self) -> &'static str {
        match self {
            Self::TitleCard => "title",
            Self::GradientMotion => "gradient",
            Self::SplitScreen => "split",
            Self::SolidColor => "color",
            Self::ShapeMotion => "shape",
            Self::PipOverlay => "overlay",
            Self::AudioSynth => "audio",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::TitleCard => "Title Card",
            Self::GradientMotion => "Gradient Motion",
            Self::SplitScreen => "Split Screen",
            Self::SolidColor => "Color Matte",
            Self::ShapeMotion => "Shape Motion",
            Self::PipOverlay => "Overlay / PiP",
            Self::AudioSynth => "Synth Audio",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "title" => Some(Self::TitleCard),
            "gradient" => Some(Self::GradientMotion),
            "split" => Some(Self::SplitScreen),
            "color" => Some(Self::SolidColor),
            "shape" => Some(Self::ShapeMotion),
            "overlay" => Some(Self::PipOverlay),
            "audio" => Some(Self::AudioSynth),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddClipPreset {
    Color,
    Gradient,
    Title,
    Shape,
    Overlay,
    Audio,
}

impl AddClipPreset {
    pub const ALL: [AddClipPreset; 6] = [
        Self::Color,
        Self::Gradient,
        Self::Title,
        Self::Shape,
        Self::Overlay,
        Self::Audio,
    ];

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Color => "+Color",
            Self::Gradient => "+Gradient",
            Self::Title => "+Title",
            Self::Shape => "+Shape",
            Self::Overlay => "+Overlay",
            Self::Audio => "+Audio",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Color => "Add Color Clip",
            Self::Gradient => "Add Gradient Clip",
            Self::Title => "Add Title Clip",
            Self::Shape => "Add Shape Clip",
            Self::Overlay => "Add Overlay Clip",
            Self::Audio => "Add Audio Tone Clip",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    Cut,
    Crossfade,
    WipeLeft,
    WipeRight,
    DipToBlack,
}

impl TransitionKind {
    pub const ALL: [TransitionKind; 5] = [
        Self::Cut,
        Self::Crossfade,
        Self::WipeLeft,
        Self::WipeRight,
        Self::DipToBlack,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            Self::Cut => "cut",
            Self::Crossfade => "crossfade",
            Self::WipeLeft => "wipe_left",
            Self::WipeRight => "wipe_right",
            Self::DipToBlack => "dip_black",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Cut => "Cut",
            Self::Crossfade => "Fade",
            Self::WipeLeft => "WipeL",
            Self::WipeRight => "WipeR",
            Self::DipToBlack => "DipBlk",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cut => "Cut",
            Self::Crossfade => "Crossfade",
            Self::WipeLeft => "Wipe Left",
            Self::WipeRight => "Wipe Right",
            Self::DipToBlack => "Dip-to-Black",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "cut" => Some(Self::Cut),
            "crossfade" | "fade" => Some(Self::Crossfade),
            "wipe_left" => Some(Self::WipeLeft),
            "wipe_right" => Some(Self::WipeRight),
            "dip_black" => Some(Self::DipToBlack),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradePreset {
    Neutral,
    CinemaTealOrange,
    NoirBW,
    WarmVintage,
    Custom,
}

impl GradePreset {
    pub const PRESETS: [GradePreset; 4] = [
        Self::Neutral,
        Self::CinemaTealOrange,
        Self::NoirBW,
        Self::WarmVintage,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::CinemaTealOrange => "teal_orange",
            Self::NoirBW => "noir_bw",
            Self::WarmVintage => "warm_vintage",
            Self::Custom => "custom",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Neutral => "Neutral",
            Self::CinemaTealOrange => "Teal-Org",
            Self::NoirBW => "Noir B&W",
            Self::WarmVintage => "Vintage",
            Self::Custom => "Custom",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Neutral => "Preset: Neutral",
            Self::CinemaTealOrange => "Preset: Cinema Teal-Orange",
            Self::NoirBW => "Preset: Noir B&W",
            Self::WarmVintage => "Preset: Warm Vintage",
            Self::Custom => "Custom Grade",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "neutral" => Some(Self::Neutral),
            "teal_orange" => Some(Self::CinemaTealOrange),
            "noir_bw" => Some(Self::NoirBW),
            "warm_vintage" => Some(Self::WarmVintage),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradeField {
    Exposure,
    Contrast,
    Saturation,
    Temperature,
    Vignette,
}

impl GradeField {
    pub const ALL: [GradeField; 5] = [
        Self::Exposure,
        Self::Contrast,
        Self::Saturation,
        Self::Temperature,
        Self::Vignette,
    ];

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Exposure => "Exposure",
            Self::Contrast => "Contrast",
            Self::Saturation => "Saturate",
            Self::Temperature => "Temp",
            Self::Vignette => "Vignette",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Exposure => "Exposure",
            Self::Contrast => "Contrast",
            Self::Saturation => "Saturation",
            Self::Temperature => "Temperature",
            Self::Vignette => "Vignette",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorGrade {
    pub exposure: i16,    // -100..=100
    pub contrast: i16,    // -100..=100
    pub saturation: i16,  // -100..=100
    pub temperature: i16, // -100..=100
    pub vignette: u8,     // 0..=100
    pub preset: GradePreset,
}

impl ColorGrade {
    pub const fn neutral() -> Self {
        Self {
            exposure: 0,
            contrast: 0,
            saturation: 0,
            temperature: 0,
            vignette: 0,
            preset: GradePreset::Neutral,
        }
    }

    pub const fn from_preset(preset: GradePreset) -> Self {
        match preset {
            GradePreset::Neutral | GradePreset::Custom => Self::neutral(),
            GradePreset::CinemaTealOrange => Self {
                exposure: 6,
                contrast: 24,
                saturation: 16,
                temperature: 18,
                vignette: 35,
                preset: GradePreset::CinemaTealOrange,
            },
            GradePreset::NoirBW => Self {
                exposure: 0,
                contrast: 42,
                saturation: -100,
                temperature: -8,
                vignette: 55,
                preset: GradePreset::NoirBW,
            },
            GradePreset::WarmVintage => Self {
                exposure: 8,
                contrast: -10,
                saturation: -22,
                temperature: 46,
                vignette: 42,
                preset: GradePreset::WarmVintage,
            },
        }
    }

    pub fn is_identity(self) -> bool {
        self.exposure == 0
            && self.contrast == 0
            && self.saturation == 0
            && self.temperature == 0
            && self.vignette == 0
            && self.preset == GradePreset::Neutral
    }

    pub fn step(&mut self, field: GradeField, delta: i16) {
        match field {
            GradeField::Exposure => self.exposure = (self.exposure + delta).clamp(-100, 100),
            GradeField::Contrast => self.contrast = (self.contrast + delta).clamp(-100, 100),
            GradeField::Saturation => self.saturation = (self.saturation + delta).clamp(-100, 100),
            GradeField::Temperature => {
                self.temperature = (self.temperature + delta).clamp(-100, 100);
            }
            GradeField::Vignette => {
                self.vignette = (self.vignette as i16 + delta).clamp(0, 100) as u8;
            }
        }
        self.preset = if self.exposure == 0
            && self.contrast == 0
            && self.saturation == 0
            && self.temperature == 0
            && self.vignette == 0
        {
            GradePreset::Neutral
        } else {
            GradePreset::Custom
        };
    }

    pub fn field_value_string(self, field: GradeField) -> String {
        match field {
            GradeField::Exposure => format!("{:+}", self.exposure),
            GradeField::Contrast => format!("{:+}", self.contrast),
            GradeField::Saturation => format!("{:+}", self.saturation),
            GradeField::Temperature => format!("{:+}", self.temperature),
            GradeField::Vignette => format!("{}%", self.vignette),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub id: u32,
    pub track: TrackId,
    pub name: String,
    pub kind: ClipKind,
    pub start_frame: u32,
    pub duration: u32,
    pub source_in: u32,
    pub color_a: u32,
    pub color_b: u32,
    pub title_text: String,
    pub subtitle_text: String,
    pub transition_in: TransitionKind,
    pub transition_frames: u32,
    /// Overlay layout variant: 0 = Lower Third banner, 1 = Top-Right PiP inset
    pub overlay_style: u8,
    pub audio_freq_hz: u16,
    pub audio_gain: u8,
    pub audio_pattern: u8,
}

impl Clip {
    #[inline]
    pub fn end_frame(&self) -> u32 {
        self.start_frame.saturating_add(self.duration)
    }

    #[inline]
    pub fn contains_frame(&self, frame: u32) -> bool {
        frame >= self.start_frame && frame < self.end_frame()
    }

    #[inline]
    pub fn effective_transition_frames(&self) -> u32 {
        if self.transition_in == TransitionKind::Cut {
            return 0;
        }
        self.transition_frames
            .max(1)
            .min((self.duration / 2).max(1))
    }
}

#[derive(Debug, Clone)]
struct UndoSnapshot {
    clips: Vec<Clip>,
    selected_clip: Option<u32>,
    playhead: u32,
    grade: ColorGrade,
    v1_hidden: bool,
    v2_hidden: bool,
    a1_muted: bool,
}

#[derive(Debug, Clone)]
pub struct Timeline {
    pub fps: u16,
    pub playhead: u32,
    pub clips: Vec<Clip>,
    pub selected_clip: Option<u32>,
    pub next_clip_id: u32,
    pub grade: ColorGrade,
    pub v1_hidden: bool,
    pub v2_hidden: bool,
    pub a1_muted: bool,
    pub loop_playback: bool,
    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

impl Timeline {
    /// Preloaded 4-clip cinematic V1 showcase + V2 animated overlays + A1 synth soundtrack (72f = 6s @ 12 FPS).
    pub fn new_showcase() -> Self {
        let clips = alloc::vec![
            Clip {
                id: 1,
                track: TrackId::V1,
                name: String::from("01 Intro Title"),
                kind: ClipKind::TitleCard,
                start_frame: 0,
                duration: 18,
                source_in: 0,
                color_a: pack_argb(14, 24, 52, 255),
                color_b: pack_argb(14, 165, 233, 255),
                title_text: String::from("FILMSTUDIO PRO"),
                subtitle_text: String::from("NATIVE NLE ENGINE"),
                transition_in: TransitionKind::Cut,
                transition_frames: 6,
                overlay_style: 0,
                audio_freq_hz: 220,
                audio_gain: 0,
                audio_pattern: 0,
            },
            Clip {
                id: 2,
                track: TrackId::V1,
                name: String::from("02 Aurora Motion"),
                kind: ClipKind::GradientMotion,
                start_frame: 18,
                duration: 20,
                source_in: 0,
                color_a: pack_argb(20, 184, 166, 255),
                color_b: pack_argb(192, 68, 224, 255),
                title_text: String::from("AURORA"),
                subtitle_text: String::from(""),
                transition_in: TransitionKind::Crossfade,
                transition_frames: 6,
                overlay_style: 0,
                audio_freq_hz: 220,
                audio_gain: 0,
                audio_pattern: 0,
            },
            Clip {
                id: 3,
                track: TrackId::V1,
                name: String::from("03 Split Graphic"),
                kind: ClipKind::SplitScreen,
                start_frame: 38,
                duration: 18,
                source_in: 0,
                color_a: pack_argb(37, 99, 235, 255),
                color_b: pack_argb(245, 158, 11, 255),
                title_text: String::from("SPLIT FX"),
                subtitle_text: String::from("DUAL SCOPE"),
                transition_in: TransitionKind::WipeRight,
                transition_frames: 6,
                overlay_style: 0,
                audio_freq_hz: 220,
                audio_gain: 0,
                audio_pattern: 0,
            },
            Clip {
                id: 4,
                track: TrackId::V1,
                name: String::from("04 Outro Card"),
                kind: ClipKind::TitleCard,
                start_frame: 56,
                duration: 16,
                source_in: 0,
                color_a: pack_argb(54, 20, 74, 255),
                color_b: pack_argb(249, 115, 22, 255),
                title_text: String::from("FREEMODOS"),
                subtitle_text: String::from("DIRECTORS CUT"),
                transition_in: TransitionKind::DipToBlack,
                transition_frames: 6,
                overlay_style: 0,
                audio_freq_hz: 220,
                audio_gain: 0,
                audio_pattern: 0,
            },
            Clip {
                id: 5,
                track: TrackId::V2,
                name: String::from("Lower Third"),
                kind: ClipKind::PipOverlay,
                start_frame: 20,
                duration: 18,
                source_in: 0,
                color_a: pack_argb(15, 23, 42, 220),
                color_b: pack_argb(56, 189, 248, 255),
                title_text: String::from("SCENE 02: MOTION"),
                subtitle_text: String::from("12 FPS COMPOSITE"),
                transition_in: TransitionKind::Crossfade,
                transition_frames: 4,
                overlay_style: 0,
                audio_freq_hz: 0,
                audio_gain: 0,
                audio_pattern: 0,
            },
            Clip {
                id: 6,
                track: TrackId::V2,
                name: String::from("PiP Scope"),
                kind: ClipKind::PipOverlay,
                start_frame: 40,
                duration: 15,
                source_in: 0,
                color_a: pack_argb(16, 26, 48, 235),
                color_b: pack_argb(52, 211, 153, 255),
                title_text: String::from("CAM B"),
                subtitle_text: String::from("LIVE PIP"),
                transition_in: TransitionKind::Crossfade,
                transition_frames: 4,
                overlay_style: 1,
                audio_freq_hz: 0,
                audio_gain: 0,
                audio_pattern: 0,
            },
            Clip {
                id: 7,
                track: TrackId::A1,
                name: String::from("Intro Synth"),
                kind: ClipKind::AudioSynth,
                start_frame: 0,
                duration: 38,
                source_in: 0,
                color_a: pack_argb(16, 185, 129, 255),
                color_b: pack_argb(52, 211, 153, 255),
                title_text: String::from("A-Minor Pad"),
                subtitle_text: String::from(""),
                transition_in: TransitionKind::Crossfade,
                transition_frames: 4,
                overlay_style: 0,
                audio_freq_hz: 220,
                audio_gain: 84,
                audio_pattern: 0,
            },
            Clip {
                id: 8,
                track: TrackId::A1,
                name: String::from("Finale Pulse"),
                kind: ClipKind::AudioSynth,
                start_frame: 38,
                duration: 34,
                source_in: 0,
                color_a: pack_argb(20, 184, 166, 255),
                color_b: pack_argb(110, 231, 183, 255),
                title_text: String::from("C-Major Finale"),
                subtitle_text: String::from(""),
                transition_in: TransitionKind::Crossfade,
                transition_frames: 4,
                overlay_style: 0,
                audio_freq_hz: 262,
                audio_gain: 80,
                audio_pattern: 1,
            },
        ];

        Self {
            fps: DEFAULT_FPS,
            playhead: 0,
            clips,
            selected_clip: Some(1),
            next_clip_id: 9,
            grade: ColorGrade::neutral(),
            v1_hidden: false,
            v2_hidden: false,
            a1_muted: false,
            loop_playback: true,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// Clean blank starter timeline with one Slate card and one soft tone bed.
    pub fn new_blank() -> Self {
        let clips = alloc::vec![
            Clip {
                id: 1,
                track: TrackId::V1,
                name: String::from("Slate 01"),
                kind: ClipKind::TitleCard,
                start_frame: 0,
                duration: 24,
                source_in: 0,
                color_a: pack_argb(18, 24, 38, 255),
                color_b: pack_argb(56, 189, 248, 255),
                title_text: String::from("NEW SEQUENCE"),
                subtitle_text: String::from("READY TO EDIT"),
                transition_in: TransitionKind::Cut,
                transition_frames: 4,
                overlay_style: 0,
                audio_freq_hz: 0,
                audio_gain: 0,
                audio_pattern: 0,
            },
            Clip {
                id: 2,
                track: TrackId::A1,
                name: String::from("Bed Tone"),
                kind: ClipKind::AudioSynth,
                start_frame: 0,
                duration: 24,
                source_in: 0,
                color_a: pack_argb(16, 185, 129, 255),
                color_b: pack_argb(52, 211, 153, 255),
                title_text: String::from("Ambient Tone"),
                subtitle_text: String::from(""),
                transition_in: TransitionKind::Cut,
                transition_frames: 2,
                overlay_style: 0,
                audio_freq_hz: 220,
                audio_gain: 70,
                audio_pattern: 2,
            },
        ];
        Self {
            fps: DEFAULT_FPS,
            playhead: 0,
            clips,
            selected_clip: Some(1),
            next_clip_id: 3,
            grade: ColorGrade::neutral(),
            v1_hidden: false,
            v2_hidden: false,
            a1_muted: false,
            loop_playback: true,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn total_frames(&self) -> u32 {
        self.clips
            .iter()
            .map(Clip::end_frame)
            .max()
            .unwrap_or(12)
            .max(12)
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    fn snapshot(&self) -> UndoSnapshot {
        UndoSnapshot {
            clips: self.clips.clone(),
            selected_clip: self.selected_clip,
            playhead: self.playhead,
            grade: self.grade,
            v1_hidden: self.v1_hidden,
            v2_hidden: self.v2_hidden,
            a1_muted: self.a1_muted,
        }
    }

    fn restore(&mut self, snap: UndoSnapshot) {
        self.clips = snap.clips;
        self.selected_clip = snap.selected_clip;
        self.playhead = snap.playhead.min(self.total_frames().saturating_sub(1));
        self.grade = snap.grade;
        self.v1_hidden = snap.v1_hidden;
        self.v2_hidden = snap.v2_hidden;
        self.a1_muted = snap.a1_muted;
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        let snap = self.snapshot();
        self.undo_stack.push(snap);
        self.redo_stack.clear();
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
        self.restore(prev);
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
        self.restore(next);
        true
    }

    pub fn format_timecode(&self, frame: u32) -> String {
        let fps = (self.fps as u32).max(1);
        let total_secs = frame / fps;
        let ff = frame % fps;
        let ss = total_secs % 60;
        let mm = (total_secs / 60) % 60;
        let hh = total_secs / 3600;
        format!("{:02}:{:02}:{:02}:{:02}", hh, mm, ss, ff)
    }

    pub fn format_timecode_fps(&self, frame: u32) -> String {
        format!("{} @ {} FPS", self.format_timecode(frame), self.fps)
    }

    pub fn scrub_to(&mut self, frame: u32) {
        let max_f = self.total_frames().saturating_sub(1);
        self.playhead = frame.min(max_f);
    }

    pub fn step_prev(&mut self) {
        self.playhead = self.playhead.saturating_sub(1);
    }

    pub fn step_next(&mut self) {
        let max_f = self.total_frames().saturating_sub(1);
        if self.playhead < max_f {
            self.playhead += 1;
        }
    }

    pub fn jump_start(&mut self) {
        self.playhead = 0;
    }

    pub fn jump_end(&mut self) {
        self.playhead = self.total_frames().saturating_sub(1);
    }

    /// Advance playhead by 1 frame during playback. Returns `false` if playback reached end & stopped.
    pub fn advance_playback(&mut self) -> bool {
        let max_f = self.total_frames().saturating_sub(1);
        if self.playhead < max_f {
            self.playhead += 1;
            true
        } else if self.loop_playback {
            self.playhead = 0;
            true
        } else {
            false
        }
    }

    pub fn selected(&self) -> Option<&Clip> {
        let id = self.selected_clip?;
        self.clips.iter().find(|c| c.id == id)
    }

    pub fn selected_mut(&mut self) -> Option<&mut Clip> {
        let id = self.selected_clip?;
        self.clips.iter_mut().find(|c| c.id == id)
    }

    pub fn select_clip(&mut self, clip_id: u32) -> bool {
        if self.clips.iter().any(|c| c.id == clip_id) {
            self.selected_clip = Some(clip_id);
            true
        } else {
            false
        }
    }

    pub fn active_clip_on(&self, track: TrackId, frame: u32) -> Option<&Clip> {
        // Prefer the clip with the highest start_frame containing `frame` (so later overlapping clips win)
        self.clips
            .iter()
            .filter(|c| c.track == track && c.contains_frame(frame))
            .max_by_key(|c| (c.start_frame, c.id))
    }

    /// Find the clip immediately preceding `clip` on the same track (for incoming transitions).
    pub fn preceding_clip(&self, clip: &Clip) -> Option<&Clip> {
        self.clips
            .iter()
            .filter(|c| c.track == clip.track && c.id != clip.id && c.end_frame() <= clip.start_frame + 1)
            .max_by_key(|c| (c.end_frame(), c.id))
    }

    /// Razor / Split clip at the current playhead (`S`).
    /// Prefers the selected clip if the playhead cuts strictly inside it; otherwise splits the
    /// active clip under the playhead (checking V1, then V2, then A1).
    pub fn split_at_playhead(&mut self) -> Result<u32, &'static str> {
        if self.clips.len() >= MAX_CLIPS {
            return Err("Max clip limit reached");
        }
        let ph = self.playhead;

        let target_idx = self
            .selected_clip
            .and_then(|sid| {
                self.clips.iter().position(|c| {
                    c.id == sid && ph > c.start_frame && ph < c.end_frame()
                })
            })
            .or_else(|| {
                for track in [TrackId::V1, TrackId::V2, TrackId::A1] {
                    if let Some(pos) = self.clips.iter().position(|c| {
                        c.track == track && ph > c.start_frame && ph < c.end_frame()
                    }) {
                        return Some(pos);
                    }
                }
                None
            });

        let Some(idx) = target_idx else {
            return Err("Move playhead inside a clip to split");
        };

        let left_len = ph - self.clips[idx].start_frame;
        let right_len = self.clips[idx].end_frame() - ph;
        if left_len < MIN_CLIP_FRAMES || right_len < MIN_CLIP_FRAMES {
            return Err("Split piece too short (min 2 frames)");
        }

        self.push_undo();
        let new_id = self.next_clip_id;
        self.next_clip_id += 1;

        let mut right = self.clips[idx].clone();
        self.clips[idx].duration = left_len;

        right.id = new_id;
        right.start_frame = ph;
        right.duration = right_len;
        right.source_in = right.source_in.saturating_add(left_len);
        right.transition_in = TransitionKind::Cut;
        if !right.name.ends_with(" B") {
            right.name = format!("{} B", right.name);
        }

        self.clips.insert(idx + 1, right);
        self.selected_clip = Some(new_id);
        Ok(new_id)
    }

    /// Trim the In-point of the selected clip by `delta` frames (`+` trims later / shortens, `-` extends earlier).
    pub fn trim_in(&mut self, delta: i32) -> bool {
        let Some(sid) = self.selected_clip else {
            return false;
        };
        let Some(idx) = self.clips.iter().position(|c| c.id == sid) else {
            return false;
        };
        let c = &self.clips[idx];
        let old_start = c.start_frame as i32;
        let old_end = c.end_frame() as i32;
        let new_start = (old_start + delta).clamp(0, old_end - MIN_CLIP_FRAMES as i32);
        let new_dur = (old_end - new_start) as u32;
        if new_start as u32 == c.start_frame && new_dur == c.duration {
            return false;
        }
        let applied = new_start - old_start;
        self.push_undo();
        let cm = &mut self.clips[idx];
        cm.start_frame = new_start as u32;
        cm.duration = new_dur;
        cm.source_in = (cm.source_in as i32 + applied).max(0) as u32;
        true
    }

    /// Trim the Out-point (duration) of the selected clip by `delta` frames.
    pub fn trim_out(&mut self, delta: i32) -> bool {
        let Some(sid) = self.selected_clip else {
            return false;
        };
        let Some(idx) = self.clips.iter().position(|c| c.id == sid) else {
            return false;
        };
        let old_dur = self.clips[idx].duration as i32;
        let new_dur = (old_dur + delta).clamp(MIN_CLIP_FRAMES as i32, MAX_CLIP_FRAMES as i32) as u32;
        if new_dur == self.clips[idx].duration {
            return false;
        }
        self.push_undo();
        self.clips[idx].duration = new_dur;
        let max_f = self.total_frames().saturating_sub(1);
        if self.playhead > max_f {
            self.playhead = max_f;
        }
        true
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(sid) = self.selected_clip else {
            return false;
        };
        if self.clips.len() <= 1 {
            return false;
        }
        let Some(idx) = self.clips.iter().position(|c| c.id == sid) else {
            return false;
        };
        self.push_undo();
        self.clips.remove(idx);
        let next_idx = idx.min(self.clips.len().saturating_sub(1));
        self.selected_clip = self.clips.get(next_idx).map(|c| c.id);
        let max_f = self.total_frames().saturating_sub(1);
        if self.playhead > max_f {
            self.playhead = max_f;
        }
        true
    }

    pub fn add_clip_preset(&mut self, preset: AddClipPreset) -> Option<u32> {
        if self.clips.len() >= MAX_CLIPS {
            return None;
        }
        self.push_undo();
        let id = self.next_clip_id;
        self.next_clip_id += 1;

        let track = match preset {
            AddClipPreset::Overlay => TrackId::V2,
            AddClipPreset::Audio => TrackId::A1,
            _ => TrackId::V1,
        };

        let start_frame = self
            .clips
            .iter()
            .filter(|c| c.track == track)
            .map(Clip::end_frame)
            .max()
            .unwrap_or(0);

        let clip = match preset {
            AddClipPreset::Color => Clip {
                id,
                track: TrackId::V1,
                name: format!("Color #{}", id),
                kind: ClipKind::SolidColor,
                start_frame,
                duration: 16,
                source_in: 0,
                color_a: pack_argb(30, 64, 175, 255),
                color_b: pack_argb(56, 189, 248, 255),
                title_text: String::from("COLOR MATTE"),
                subtitle_text: String::from(""),
                transition_in: TransitionKind::Crossfade,
                transition_frames: 4,
                overlay_style: 0,
                audio_freq_hz: 0,
                audio_gain: 0,
                audio_pattern: 0,
            },
            AddClipPreset::Gradient => Clip {
                id,
                track: TrackId::V1,
                name: format!("Gradient #{}", id),
                kind: ClipKind::GradientMotion,
                start_frame,
                duration: 18,
                source_in: 0,
                color_a: pack_argb(236, 72, 153, 255),
                color_b: pack_argb(245, 158, 11, 255),
                title_text: String::from("GRADIENT"),
                subtitle_text: String::from(""),
                transition_in: TransitionKind::Crossfade,
                transition_frames: 6,
                overlay_style: 0,
                audio_freq_hz: 0,
                audio_gain: 0,
                audio_pattern: 0,
            },
            AddClipPreset::Title => Clip {
                id,
                track: TrackId::V1,
                name: format!("Title #{}", id),
                kind: ClipKind::TitleCard,
                start_frame,
                duration: 16,
                source_in: 0,
                color_a: pack_argb(22, 34, 62, 255),
                color_b: pack_argb(52, 211, 153, 255),
                title_text: format!("CHAPTER {}", id),
                subtitle_text: String::from("FILMSTUDIO PRO"),
                transition_in: TransitionKind::DipToBlack,
                transition_frames: 4,
                overlay_style: 0,
                audio_freq_hz: 0,
                audio_gain: 0,
                audio_pattern: 0,
            },
            AddClipPreset::Shape => Clip {
                id,
                track: TrackId::V1,
                name: format!("Shape #{}", id),
                kind: ClipKind::ShapeMotion,
                start_frame,
                duration: 18,
                source_in: 0,
                color_a: pack_argb(124, 58, 237, 255),
                color_b: pack_argb(34, 211, 238, 255),
                title_text: String::from("MOTION"),
                subtitle_text: String::from(""),
                transition_in: TransitionKind::WipeLeft,
                transition_frames: 6,
                overlay_style: 0,
                audio_freq_hz: 0,
                audio_gain: 0,
                audio_pattern: 0,
            },
            AddClipPreset::Overlay => Clip {
                id,
                track: TrackId::V2,
                name: format!("Overlay #{}", id),
                kind: ClipKind::PipOverlay,
                start_frame,
                duration: 16,
                source_in: 0,
                color_a: pack_argb(15, 23, 42, 224),
                color_b: pack_argb(251, 146, 60, 255),
                title_text: format!("OVERLAY {}", id),
                subtitle_text: String::from("LOWER THIRD"),
                transition_in: TransitionKind::Crossfade,
                transition_frames: 4,
                overlay_style: (id % 2) as u8,
                audio_freq_hz: 0,
                audio_gain: 0,
                audio_pattern: 0,
            },
            AddClipPreset::Audio => Clip {
                id,
                track: TrackId::A1,
                name: format!("Tone #{}", id),
                kind: ClipKind::AudioSynth,
                start_frame,
                duration: 24,
                source_in: 0,
                color_a: pack_argb(16, 185, 129, 255),
                color_b: pack_argb(52, 211, 153, 255),
                title_text: String::from("Synth Tone"),
                subtitle_text: String::from(""),
                transition_in: TransitionKind::Crossfade,
                transition_frames: 4,
                overlay_style: 0,
                audio_freq_hz: match id % 3 {
                    0 => 330,
                    1 => 220,
                    _ => 294,
                },
                audio_gain: 78,
                audio_pattern: (id % 3) as u8,
            },
        };

        self.clips.push(clip);
        self.selected_clip = Some(id);
        Some(id)
    }

    pub fn set_selected_transition(&mut self, tr: TransitionKind) -> bool {
        let Some(sid) = self.selected_clip else {
            return false;
        };
        let Some(idx) = self.clips.iter().position(|c| c.id == sid) else {
            return false;
        };
        if self.clips[idx].transition_in == tr {
            return false;
        }
        self.push_undo();
        self.clips[idx].transition_in = tr;
        if tr != TransitionKind::Cut && self.clips[idx].transition_frames < 2 {
            self.clips[idx].transition_frames = 6;
        }
        true
    }

    pub fn toggle_track(&mut self, track: TrackId) -> bool {
        self.push_undo();
        match track {
            TrackId::V1 => {
                self.v1_hidden = !self.v1_hidden;
                self.v1_hidden
            }
            TrackId::V2 => {
                self.v2_hidden = !self.v2_hidden;
                self.v2_hidden
            }
            TrackId::A1 => {
                self.a1_muted = !self.a1_muted;
                self.a1_muted
            }
        }
    }

    pub fn apply_grade_preset(&mut self, preset: GradePreset) {
        self.push_undo();
        self.grade = ColorGrade::from_preset(preset);
    }

    pub fn step_grade(&mut self, field: GradeField, delta: i16) {
        self.push_undo();
        self.grade.step(field, delta);
    }

    pub fn reset_grade(&mut self) {
        if !self.grade.is_identity() {
            self.push_undo();
            self.grade = ColorGrade::neutral();
        }
    }

    /// Choose up to 4 representative keyframe indices across the timeline for Storyboard PDF.
    pub fn storyboard_keyframes(&self) -> [u32; 4] {
        let mut v1: Vec<&Clip> = self.clips.iter().filter(|c| c.track == TrackId::V1).collect();
        v1.sort_by_key(|c| c.start_frame);
        let max_f = self.total_frames().saturating_sub(1);
        if v1.len() >= 4 {
            [
                (v1[0].start_frame + v1[0].duration / 2).min(max_f),
                (v1[1].start_frame + v1[1].duration / 2).min(max_f),
                (v1[2].start_frame + v1[2].duration / 2).min(max_f),
                (v1[3].start_frame + v1[3].duration / 2).min(max_f),
            ]
        } else {
            [
                0,
                (max_f / 3).min(max_f),
                ((max_f * 2) / 3).min(max_f),
                max_f,
            ]
        }
    }
}
