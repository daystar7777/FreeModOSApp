//! ScreenCraft — Pure-integer data model, keyframe interpolation & presentation presets.
//! Zero floating-point arithmetic (`#![deny(clippy::float_arithmetic)]`).

use alloc::{string::String, vec::Vec};
use studio_io::RgbaImage;

/// Native logical capture resolution stored per frame.
pub const CAPTURE_W: u32 = 320;
pub const CAPTURE_H: u32 = 192;

/// Final composited Screen Studio output resolution (16:10).
pub const OUT_W: u32 = 384;
pub const OUT_H: u32 = 240;

pub const MAX_FRAMES: usize = 24;
pub const MAX_UNDO: usize = 24;

pub const PADDING_OPTIONS: [u16; 4] = [0, 16, 32, 48];
pub const RADIUS_OPTIONS: [u16; 3] = [0, 10, 18];
pub const ZOOM_PRESETS: [u16; 4] = [100, 140, 180, 220];
pub const FPS_OPTIONS: [u16; 3] = [8, 12, 15];

pub const HUD_PRESETS: [&str; 4] = ["", "Ctrl+S", "Ctrl+K", "Enter"];

/// 6 Screen Studio-style gradient/studio wallpapers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wallpaper {
    MidnightMesh,
    SunsetCoral,
    EmeraldGlass,
    SlateMinimal,
    CyberIndigo,
    None,
}

impl Wallpaper {
    pub const ALL: [Wallpaper; 6] = [
        Wallpaper::MidnightMesh,
        Wallpaper::SunsetCoral,
        Wallpaper::EmeraldGlass,
        Wallpaper::SlateMinimal,
        Wallpaper::CyberIndigo,
        Wallpaper::None,
    ];

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Wallpaper::MidnightMesh)
    }

    pub fn index(self) -> usize {
        match self {
            Wallpaper::MidnightMesh => 0,
            Wallpaper::SunsetCoral => 1,
            Wallpaper::EmeraldGlass => 2,
            Wallpaper::SlateMinimal => 3,
            Wallpaper::CyberIndigo => 4,
            Wallpaper::None => 5,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Wallpaper::MidnightMesh => "Midnight Mesh",
            Wallpaper::SunsetCoral => "Sunset Coral",
            Wallpaper::EmeraldGlass => "Emerald Glass",
            Wallpaper::SlateMinimal => "Slate Minimal",
            Wallpaper::CyberIndigo => "Cyber Indigo",
            Wallpaper::None => "None",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Wallpaper::MidnightMesh => "Midnight",
            Wallpaper::SunsetCoral => "Sunset",
            Wallpaper::EmeraldGlass => "Emerald",
            Wallpaper::SlateMinimal => "Slate",
            Wallpaper::CyberIndigo => "Indigo",
            Wallpaper::None => "None",
        }
    }

    pub fn id_str(self) -> &'static str {
        match self {
            Wallpaper::MidnightMesh => "midnight_mesh",
            Wallpaper::SunsetCoral => "sunset_coral",
            Wallpaper::EmeraldGlass => "emerald_glass",
            Wallpaper::SlateMinimal => "slate_minimal",
            Wallpaper::CyberIndigo => "cyber_indigo",
            Wallpaper::None => "none",
        }
    }

    pub fn from_id_str(s: &str) -> Self {
        match s {
            "midnight_mesh" => Wallpaper::MidnightMesh,
            "sunset_coral" => Wallpaper::SunsetCoral,
            "emerald_glass" => Wallpaper::EmeraldGlass,
            "slate_minimal" => Wallpaper::SlateMinimal,
            "cyber_indigo" => Wallpaper::CyberIndigo,
            "none" => Wallpaper::None,
            _ => Wallpaper::MidnightMesh,
        }
    }

    /// Primary and secondary RGB swatch colors for UI preview bars.
    pub fn swatch_rgb(self) -> ((u8, u8, u8), (u8, u8, u8)) {
        match self {
            Wallpaper::MidnightMesh => ((67, 56, 202), (14, 165, 233)),
            Wallpaper::SunsetCoral => ((251, 113, 133), (245, 158, 11)),
            Wallpaper::EmeraldGlass => ((16, 185, 129), (6, 182, 212)),
            Wallpaper::SlateMinimal => ((71, 85, 105), (30, 41, 59)),
            Wallpaper::CyberIndigo => ((99, 102, 241), (34, 211, 238)),
            Wallpaper::None => ((51, 65, 85), (15, 23, 42)),
        }
    }
}

/// Playback & export speed multiplier stored purely as integer ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedMode {
    Half,   // 0.5x
    Normal, // 1x
    Double, // 2x
}

impl SpeedMode {
    pub const ALL: [SpeedMode; 3] = [SpeedMode::Half, SpeedMode::Normal, SpeedMode::Double];

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(SpeedMode::Normal)
    }

    pub fn label(self) -> &'static str {
        match self {
            SpeedMode::Half => "0.5x",
            SpeedMode::Normal => "1x",
            SpeedMode::Double => "2x",
        }
    }

    pub fn id_str(self) -> &'static str {
        match self {
            SpeedMode::Half => "0.5x",
            SpeedMode::Normal => "1x",
            SpeedMode::Double => "2x",
        }
    }

    pub fn from_id_str(s: &str) -> Self {
        match s {
            "0.5x" => SpeedMode::Half,
            "2x" => SpeedMode::Double,
            _ => SpeedMode::Normal,
        }
    }

    /// Integer numerator/denominator (`speed = num / den`).
    pub fn ratio(self) -> (u32, u32) {
        match self {
            SpeedMode::Half => (1, 2),
            SpeedMode::Normal => (1, 1),
            SpeedMode::Double => (2, 1),
        }
    }

    /// Compute frame duration in milliseconds (pure integer).
    pub fn frame_interval_ms(self, fps: u16) -> u32 {
        let f = (fps as u32).max(1);
        let (num, den) = self.ratio();
        ((1000 * den) / (f * num)).max(25)
    }

    /// Compute GIF89a frame delay in centiseconds (1 cs = 10 ms, minimum 2 cs).
    pub fn gif_delay_cs(self, fps: u16) -> u16 {
        let ms = self.frame_interval_ms(fps);
        ((ms + 5) / 10).clamp(2, 500) as u16
    }
}

/// Origin tag for compact lossless `.scraft.json` serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameSource {
    /// Preloaded 10-frame showcase scene (`0..10`).
    Showcase(u8),
    /// Synthetic snapshot scene captured via "+Capture" (`0..`).
    Snapshot(u16),
    /// Imported external PNG/BMP/PPM image from filesystem.
    Imported,
}

/// Presentation frame styling shared across the whole clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresentationStyle {
    pub wallpaper: Wallpaper,
    pub padding: u16,
    pub corner_radius: u16,
    pub drop_shadow: bool,
    pub title_chrome: bool,
}

impl Default for PresentationStyle {
    fn default() -> Self {
        Self {
            wallpaper: Wallpaper::MidnightMesh,
            padding: 32,
            corner_radius: 18,
            drop_shadow: true,
            title_chrome: true,
        }
    }
}

/// A single screen capture frame with cursor, ripple, zoom keyframe, and keystroke HUD metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoFrame {
    pub label: String,
    pub source: FrameSource,
    /// Captured desktop/app image (`CAPTURE_W x CAPTURE_H`).
    pub capture: RgbaImage,
    /// Cursor & zoom focus X coordinate in output-canvas space (`0..OUT_W`).
    pub cursor_x: i32,
    /// Cursor & zoom focus Y coordinate in output-canvas space (`0..OUT_H`).
    pub cursor_y: i32,
    /// Show luminous click-ripple halo around cursor tip.
    pub click_ripple: bool,
    /// Explicit zoom keyframe percentage (`Some(100|140|180|220)`), or `None` to smoothly
    /// ease-interpolate between surrounding keyframes.
    pub zoom_kf: Option<u16>,
    /// Keystroke HUD pill label (e.g. `"Ctrl+S"`, `"Ctrl+K"`, `"Enter"`, or empty if hidden).
    pub key_hud: String,
}

/// Which text input currently owns keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    HudInput,
    ProjectPath,
    ImportPath,
}

/// Pure-integer cubic smoothstep easing: maps `t` in `[0..=1000]` to `[0..=1000]`.
/// Formula: `3*t^2 - 2*t^3` scaled cleanly with `i64` arithmetic.
#[inline]
pub fn smoothstep_1000(t: i32) -> i32 {
    let tc = t.clamp(0, 1000) as i64;
    let t2 = tc * tc;
    let t3 = t2 * tc;
    ((3 * t2 * 1000 - 2 * t3 + 500_000) / 1_000_000).clamp(0, 1000) as i32
}

/// Compute effective zoom percentage (100..=220) for frame `idx` using smooth integer
/// cubic ease interpolation between surrounding explicit zoom keyframes.
pub fn effective_zoom_pct(frames: &[DemoFrame], idx: usize) -> u16 {
    if frames.is_empty() {
        return 100;
    }
    let i = idx.min(frames.len() - 1);
    if let Some(z) = frames[i].zoom_kf {
        return z.clamp(100, 220);
    }

    let mut prev_kf: Option<(usize, i32)> = None;
    for p in (0..i).rev() {
        if let Some(z) = frames[p].zoom_kf {
            prev_kf = Some((p, z as i32));
            break;
        }
    }

    let mut next_kf: Option<(usize, i32)> = None;
    for (offset, fr) in frames[(i + 1)..].iter().enumerate() {
        if let Some(z) = fr.zoom_kf {
            next_kf = Some((i + 1 + offset, z as i32));
            break;
        }
    }

    match (prev_kf, next_kf) {
        (Some((pi, z0)), Some((ni, z1))) if ni > pi => {
            let span = (ni - pi) as i32;
            let t = ((i - pi) as i32 * 1000 + span / 2) / span;
            let e = smoothstep_1000(t);
            let val = z0 + ((z1 - z0) * e + if z1 >= z0 { 500 } else { -500 }) / 1000;
            val.clamp(100, 220) as u16
        }
        (Some((_, z0)), None) => z0.clamp(100, 220) as u16,
        (None, Some((_, z1))) => z1.clamp(100, 220) as u16,
        _ => 100,
    }
}

/// Format zoom percentage (`160`) as compact fixed-point string (`"1.6x"`).
pub fn format_zoom_x(zoom_pct: u16) -> String {
    let whole = zoom_pct / 100;
    let tenths = ((zoom_pct % 100) + 5) / 10;
    if tenths >= 10 {
        alloc::format!("{}.0x", whole + 1)
    } else {
        alloc::format!("{whole}.{tenths}x")
    }
}

/// Snapshot stored on the 24-level Undo/Redo stack.
#[derive(Debug, Clone)]
pub struct DocSnapshot {
    pub title: String,
    pub frames: Vec<DemoFrame>,
    pub current_frame: usize,
    pub trim_in: usize,
    pub trim_out: usize,
    pub style: PresentationStyle,
    pub fps: u16,
    pub speed: SpeedMode,
    pub loop_playback: bool,
}
