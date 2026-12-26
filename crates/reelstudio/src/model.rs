//! ReelStudio — Core pure-integer vertical video timeline, reframe, safe-zone,
//! hook/caption template, color look, and beat-sync data model.

use alloc::{format, string::String, vec::Vec};

pub const BPM_PRESETS: [u16; 3] = [110, 128, 140];
pub const PAN_X_MIN: i32 = -100;
pub const PAN_X_MAX: i32 = 100;
pub const PAN_Y_MIN: i32 = -50;
pub const PAN_Y_MAX: i32 = 50;
pub const ZOOM_MIN: i32 = 100;
pub const ZOOM_MAX: i32 = 200;

pub const MAX_CLIPS: usize = 12;
pub const MIN_CLIP_MS: u32 = 500;
pub const MAX_CLIP_MS: u32 = 15_000;

pub const DEFAULT_PROJECT_PATH: &str = "/home/launch_reel.reel.json";
pub const EXPORT_GIF_PATH: &str = "/home/reel_preview.gif";
pub const EXPORT_PNG_PATH: &str = "/home/reel_cover.png";
pub const EXPORT_SRT_PATH: &str = "/home/reel_captions.srt";
pub const EXPORT_FFMPEG_PATH: &str = "/home/reel_render.sh";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafeZone {
    YouTubeShorts,
    InstagramReels,
    TikTok,
    Off,
}

impl SafeZone {
    pub const ALL: [SafeZone; 4] = [
        SafeZone::YouTubeShorts,
        SafeZone::InstagramReels,
        SafeZone::TikTok,
        SafeZone::Off,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            SafeZone::YouTubeShorts => "YouTube Shorts",
            SafeZone::InstagramReels => "Instagram Reels",
            SafeZone::TikTok => "TikTok",
            SafeZone::Off => "Off",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            SafeZone::YouTubeShorts => "Shorts",
            SafeZone::InstagramReels => "Reels",
            SafeZone::TikTok => "TikTok",
            SafeZone::Off => "Off",
        }
    }

    pub const fn badge_label(self) -> &'static str {
        match self {
            SafeZone::YouTubeShorts => "SHORTS SAFE",
            SafeZone::InstagramReels => "REELS SAFE",
            SafeZone::TikTok => "TIKTOK SAFE",
            SafeZone::Off => "GUIDES OFF",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            SafeZone::YouTubeShorts => "youtube_shorts",
            SafeZone::InstagramReels => "instagram_reels",
            SafeZone::TikTok => "tiktok",
            SafeZone::Off => "off",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "youtube_shorts" | "shorts" => Some(SafeZone::YouTubeShorts),
            "instagram_reels" | "reels" => Some(SafeZone::InstagramReels),
            "tiktok" => Some(SafeZone::TikTok),
            "off" => Some(SafeZone::Off),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReframePreset {
    AutoCenter,
    PanTrack,
    LeftFocus,
    RightFocus,
}

impl ReframePreset {
    pub const ALL: [ReframePreset; 4] = [
        ReframePreset::AutoCenter,
        ReframePreset::PanTrack,
        ReframePreset::LeftFocus,
        ReframePreset::RightFocus,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            ReframePreset::AutoCenter => "Auto-Center",
            ReframePreset::PanTrack => "Pan-Track",
            ReframePreset::LeftFocus => "Left-Focus",
            ReframePreset::RightFocus => "Right-Focus",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            ReframePreset::AutoCenter => "Center",
            ReframePreset::PanTrack => "Track",
            ReframePreset::LeftFocus => "Left",
            ReframePreset::RightFocus => "Right",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            ReframePreset::AutoCenter => "auto_center",
            ReframePreset::PanTrack => "pan_track",
            ReframePreset::LeftFocus => "left_focus",
            ReframePreset::RightFocus => "right_focus",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "auto_center" => Some(ReframePreset::AutoCenter),
            "pan_track" => Some(ReframePreset::PanTrack),
            "left_focus" => Some(ReframePreset::LeftFocus),
            "right_focus" => Some(ReframePreset::RightFocus),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorLook {
    Vivid,
    Cyber,
    WarmFilm,
    HighContrastBw,
    Natural,
}

impl ColorLook {
    pub const ALL: [ColorLook; 5] = [
        ColorLook::Vivid,
        ColorLook::Cyber,
        ColorLook::WarmFilm,
        ColorLook::HighContrastBw,
        ColorLook::Natural,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            ColorLook::Vivid => "Vivid",
            ColorLook::Cyber => "Cyber",
            ColorLook::WarmFilm => "Warm Film",
            ColorLook::HighContrastBw => "High-Contrast B&W",
            ColorLook::Natural => "Natural",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            ColorLook::Vivid => "Vivid",
            ColorLook::Cyber => "Cyber",
            ColorLook::WarmFilm => "Warm Film",
            ColorLook::HighContrastBw => "Hi-Con B&W",
            ColorLook::Natural => "Natural",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            ColorLook::Vivid => "vivid",
            ColorLook::Cyber => "cyber",
            ColorLook::WarmFilm => "warm_film",
            ColorLook::HighContrastBw => "high_contrast_bw",
            ColorLook::Natural => "natural",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "vivid" => Some(ColorLook::Vivid),
            "cyber" => Some(ColorLook::Cyber),
            "warm_film" => Some(ColorLook::WarmFilm),
            "high_contrast_bw" => Some(ColorLook::HighContrastBw),
            "natural" => Some(ColorLook::Natural),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleTemplate {
    ImpactYellow,
    NeonPill,
    MinimalGlass,
    GameBadge,
}

impl TitleTemplate {
    pub const ALL: [TitleTemplate; 4] = [
        TitleTemplate::ImpactYellow,
        TitleTemplate::NeonPill,
        TitleTemplate::MinimalGlass,
        TitleTemplate::GameBadge,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            TitleTemplate::ImpactYellow => "Impact Yellow",
            TitleTemplate::NeonPill => "Neon Pill",
            TitleTemplate::MinimalGlass => "Minimal Glass",
            TitleTemplate::GameBadge => "Game Badge",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            TitleTemplate::ImpactYellow => "impact_yellow",
            TitleTemplate::NeonPill => "neon_pill",
            TitleTemplate::MinimalGlass => "minimal_glass",
            TitleTemplate::GameBadge => "game_badge",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "impact_yellow" => Some(TitleTemplate::ImpactYellow),
            "neon_pill" => Some(TitleTemplate::NeonPill),
            "minimal_glass" => Some(TitleTemplate::MinimalGlass),
            "game_badge" => Some(TitleTemplate::GameBadge),
            _ => None,
        }
    }

    /// Accent color `(r, g, b)` for timeline caption blocks & badges.
    pub const fn accent_rgb(self) -> (u8, u8, u8) {
        match self {
            TitleTemplate::ImpactYellow => (250, 204, 21),
            TitleTemplate::NeonPill => (232, 121, 249),
            TitleTemplate::MinimalGlass => (148, 163, 184),
            TitleTemplate::GameBadge => (16, 185, 129),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitlePosition {
    Top,
    Center,
    LowerThird,
}

impl TitlePosition {
    pub const ALL: [TitlePosition; 3] = [
        TitlePosition::Top,
        TitlePosition::Center,
        TitlePosition::LowerThird,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            TitlePosition::Top => "Top",
            TitlePosition::Center => "Center",
            TitlePosition::LowerThird => "Lower Third",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            TitlePosition::Top => "Top",
            TitlePosition::Center => "Center",
            TitlePosition::LowerThird => "Lower 3rd",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            TitlePosition::Top => "top",
            TitlePosition::Center => "center",
            TitlePosition::LowerThird => "lower_third",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "top" => Some(TitlePosition::Top),
            "center" => Some(TitlePosition::Center),
            "lower_third" => Some(TitlePosition::LowerThird),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    BootHorizon,
    StudioSuite,
    SemanticPulse,
    LaunchEmblem,
    NeonCity,
}

impl SceneKind {
    pub const ALL: [SceneKind; 5] = [
        SceneKind::BootHorizon,
        SceneKind::StudioSuite,
        SceneKind::SemanticPulse,
        SceneKind::LaunchEmblem,
        SceneKind::NeonCity,
    ];

    pub const fn from_index(idx: usize) -> Self {
        Self::ALL[idx % Self::ALL.len()]
    }

    pub const fn key(self) -> &'static str {
        match self {
            SceneKind::BootHorizon => "boot_horizon",
            SceneKind::StudioSuite => "studio_suite",
            SceneKind::SemanticPulse => "semantic_pulse",
            SceneKind::LaunchEmblem => "launch_emblem",
            SceneKind::NeonCity => "neon_city",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "boot_horizon" => Some(SceneKind::BootHorizon),
            "studio_suite" => Some(SceneKind::StudioSuite),
            "semantic_pulse" => Some(SceneKind::SemanticPulse),
            "launch_emblem" => Some(SceneKind::LaunchEmblem),
            "neon_city" => Some(SceneKind::NeonCity),
            _ => None,
        }
    }

    pub const fn strip_rgb(self) -> (u8, u8, u8) {
        match self {
            SceneKind::BootHorizon => (56, 189, 248),
            SceneKind::StudioSuite => (168, 85, 247),
            SceneKind::SemanticPulse => (249, 115, 22),
            SceneKind::LaunchEmblem => (16, 185, 129),
            SceneKind::NeonCity => (244, 63, 94),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    HookText,
    CaptionText,
    ProjectPath,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReelClip {
    pub id: u32,
    pub name: String,
    pub scene: SceneKind,
    pub duration_ms: u32,
    pub pan_x: i32,
    pub pan_y: i32,
    pub zoom_pct: i32,
    pub reframe: ReframePreset,
    pub look: ColorLook,
    pub hook_text: String,
    pub caption_text: String,
    pub template: TitleTemplate,
    pub position: TitlePosition,
}

impl ReelClip {
    /// Compute effective horizontal pan (`-100..=100`) at clip progress `permille` (`0..=1000`).
    /// For `PanTrack`, sweeps smoothly across `-35..+35` centered on `pan_x`.
    pub fn effective_pan_x(&self, permille: i32) -> i32 {
        let p = permille.clamp(0, 1000);
        match self.reframe {
            ReframePreset::PanTrack => {
                let delta = (p * 70 / 1000) - 35;
                (self.pan_x + delta).clamp(PAN_X_MIN, PAN_X_MAX)
            }
            _ => self.pan_x.clamp(PAN_X_MIN, PAN_X_MAX),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReelProject {
    pub title: String,
    pub bpm: u16,
    pub beat_snap: bool,
    pub safe_zone: SafeZone,
    pub loop_playback: bool,
    pub clips: Vec<ReelClip>,
    pub next_clip_id: u32,
}

impl ReelProject {
    pub fn total_duration_ms(&self) -> u32 {
        self.clips
            .iter()
            .fold(0u32, |acc, c| acc.saturating_add(c.duration_ms.max(MIN_CLIP_MS)))
            .max(MIN_CLIP_MS)
    }

    /// Start and end timestamps `(start_ms, end_ms)` of clip at `idx`.
    pub fn clip_range_ms(&self, idx: usize) -> Option<(u32, u32)> {
        if idx >= self.clips.len() {
            return None;
        }
        let mut start = 0u32;
        for (i, c) in self.clips.iter().enumerate() {
            let end = start.saturating_add(c.duration_ms);
            if i == idx {
                return Some((start, end));
            }
            start = end;
        }
        None
    }

    /// Resolve a global timeline timestamp `ms` to `(clip_index, local_ms, progress_permille)`.
    pub fn locate_time(&self, ms: u32) -> (usize, u32, i32) {
        if self.clips.is_empty() {
            return (0, 0, 0);
        }
        let mut acc = 0u32;
        for (i, c) in self.clips.iter().enumerate() {
            let dur = c.duration_ms.max(1);
            let end = acc.saturating_add(dur);
            if ms < end || i + 1 == self.clips.len() {
                let local = ms.saturating_sub(acc).min(dur.saturating_sub(1));
                let permille = ((local as i64 * 1000) / (dur as i64)).clamp(0, 1000) as i32;
                return (i, local, permille);
            }
            acc = end;
        }
        (0, 0, 0)
    }
}

/// Pure-integer beat duration in milliseconds for `bpm` (rounded to nearest ms).
#[inline]
pub const fn beat_ms(bpm: u16) -> u32 {
    let b = if bpm < 40 { 40 } else { bpm as u32 };
    (60_000 + b / 2) / b
}

/// Snap any millisecond timestamp or duration to the nearest integer beat grid of `bpm`.
#[inline]
pub fn snap_ms_to_beat(ms: u32, bpm: u16, min_beats: u32) -> u32 {
    let b = beat_ms(bpm).max(1);
    let beats = ((ms + b / 2) / b).max(min_beats);
    beats.saturating_mul(b)
}

/// Format milliseconds as `MM:SS.cc` (centiseconds) using pure integer arithmetic.
pub fn format_timecode_ms(ms: u32) -> String {
    let total_cs = ms / 10;
    let cs = total_cs % 100;
    let total_s = total_cs / 100;
    let s = total_s % 60;
    let m = total_s / 60;
    format!("{m:02}:{s:02}.{cs:02}")
}

/// Format milliseconds as SubRip timestamp `HH:MM:SS,mmm`.
pub fn format_srt_timestamp(ms: u32) -> String {
    let rem_ms = ms % 1000;
    let total_s = ms / 1000;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    format!("{h:02}:{m:02}:{s:02},{rem_ms:03}")
}

/// Compute 1-based beat index at timestamp `ms` for `bpm`.
#[inline]
pub const fn beat_index_at(ms: u32, bpm: u16) -> u32 {
    let b = beat_ms(bpm);
    (ms / b) + 1
}
