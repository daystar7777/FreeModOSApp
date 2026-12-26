//! SubCraft — Pure-integer subtitle domain model, style presets, CPS readability,
//! timestamp formatting/parsing, and procedural audio waveform synthesis.

use alloc::{format, string::String, vec::Vec};

pub const MIN_CUE_DURATION_MS: u32 = 200;
pub const DEFAULT_NEW_CUE_MS: u32 = 2500;
pub const SHOWCASE_DURATION_MS: u32 = 32_000;

/// Single timed subtitle cue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cue {
    pub id: u32,
    pub start_ms: u32,
    pub end_ms: u32,
    pub speaker: String,
    pub text: String,
}

impl Cue {
    pub fn new(id: u32, start_ms: u32, end_ms: u32, speaker: &str, text: &str) -> Self {
        let end_clamped = end_ms.max(start_ms.saturating_add(MIN_CUE_DURATION_MS));
        Self {
            id,
            start_ms,
            end_ms: end_clamped,
            speaker: String::from(speaker),
            text: String::from(text),
        }
    }

    pub fn duration_ms(&self) -> u32 {
        self.end_ms.saturating_sub(self.start_ms).max(1)
    }

    /// Count readable characters (Unicode scalar values excluding line breaks).
    pub fn visible_char_count(&self) -> u32 {
        self.text
            .chars()
            .filter(|&ch| ch != '\n' && ch != '\r')
            .count() as u32
    }

    /// Characters-per-second scaled by 10 (pure integer fixed-point: `142` == `14.2 CPS`).
    pub fn cps_tenths(&self) -> u32 {
        let chars = self.visible_char_count() as u64;
        let dur = self.duration_ms() as u64;
        ((chars * 10_000 + dur / 2) / dur) as u32
    }

    pub fn cps_level(&self) -> CpsLevel {
        CpsLevel::from_tenths(self.cps_tenths())
    }

    pub fn contains_ms(&self, ms: u32) -> bool {
        ms >= self.start_ms && ms < self.end_ms
    }

    /// Single-line preview summary replacing newlines with ` / `.
    pub fn single_line_preview(&self) -> String {
        let mut out = String::new();
        for (i, line) in self.text.split('\n').enumerate() {
            if i > 0 {
                out.push_str(" / ");
            }
            out.push_str(line.trim());
        }
        out
    }
}

/// Broadcast / streaming CPS readability classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpsLevel {
    /// <= 17.0 chars/sec (comfortable reading speed)
    Good,
    /// 17.1 ..= 22.0 chars/sec (energetic / Shorts fast pace)
    Fast,
    /// > 22.0 chars/sec (too fast — consider splitting or extending)
    TooFast,
}

impl CpsLevel {
    pub fn from_tenths(tenths: u32) -> Self {
        if tenths <= 170 {
            Self::Good
        } else if tenths <= 220 {
            Self::Fast
        } else {
            Self::TooFast
        }
    }

    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Good => "OK",
            Self::Fast => "FAST",
            Self::TooFast => "HIGH",
        }
    }

    pub fn rgb(self) -> u32 {
        match self {
            Self::Good => 0x10B981,    // emerald green
            Self::Fast => 0xF59E0B,    // amber
            Self::TooFast => 0xEF4444, // crimson red
        }
    }
}

/// Format fixed-point tenths (`142` -> `"14.2"`).
pub fn format_tenths(tenths: u32) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Stage monitor aspect ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectMode {
    Wide16x9,
    Shorts9x16,
}

impl AspectMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wide16x9 => "16:9",
            Self::Shorts9x16 => "9:16",
        }
    }

    pub fn resolution(self) -> (u32, u32) {
        match self {
            Self::Wide16x9 => (1920, 1080),
            Self::Shorts9x16 => (1080, 1920),
        }
    }

    pub fn as_id(self) -> &'static str {
        match self {
            Self::Wide16x9 => "16:9",
            Self::Shorts9x16 => "9:16",
        }
    }

    pub fn from_id(s: &str) -> Self {
        if s.trim() == "9:16" {
            Self::Shorts9x16
        } else {
            Self::Wide16x9
        }
    }
}

/// Vertical caption placement inside the stage safe-title area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignMode {
    Top,
    Center,
    Bottom,
}

impl AlignMode {
    pub const ALL: [AlignMode; 3] = [AlignMode::Top, AlignMode::Center, AlignMode::Bottom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Center => "Center",
            Self::Bottom => "Bottom",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Center => "Mid",
            Self::Bottom => "Bot",
        }
    }

    /// ASS numpad alignment (`8` = top-center, `5` = middle-center, `2` = bottom-center).
    pub fn ass_alignment(self) -> u8 {
        match self {
            Self::Top => 8,
            Self::Center => 5,
            Self::Bottom => 2,
        }
    }

    /// WebVTT cue line percentage.
    pub fn vtt_line_pct(self) -> u8 {
        match self {
            Self::Top => 12,
            Self::Center => 50,
            Self::Bottom => 86,
        }
    }

    pub fn as_id(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Center => "center",
            Self::Bottom => "bottom",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim() {
            "top" | "Top" | "8" => Self::Top,
            "center" | "Center" | "mid" | "5" => Self::Center,
            _ => Self::Bottom,
        }
    }
}

/// Four curated broadcast & short-form kinetic subtitle presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StylePreset {
    ShortsBoldPop,
    NetflixClean,
    CinemaYellow,
    KaraokeCyan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyleSpec {
    pub name: &'static str,
    pub short_name: &'static str,
    pub font_name: &'static str,
    pub ass_font_size: u16,
    pub preview_px: u16,
    pub bold: bool,
    pub primary_rgb: u32,
    pub highlight_rgb: u32,
    pub highlight_bg_rgb: u32,
    pub outline_rgb: u32,
    pub shadow_rgb: u32,
    pub box_rgb: u32,
    pub box_alpha: u8,
    pub outline_px: i32,
    pub shadow_px: i32,
}

impl StylePreset {
    pub const ALL: [StylePreset; 4] = [
        StylePreset::ShortsBoldPop,
        StylePreset::NetflixClean,
        StylePreset::CinemaYellow,
        StylePreset::KaraokeCyan,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL[idx.min(Self::ALL.len() - 1)]
    }

    pub fn as_id(self) -> &'static str {
        match self {
            Self::ShortsBoldPop => "shorts_bold_pop",
            Self::NetflixClean => "netflix_clean",
            Self::CinemaYellow => "cinema_yellow",
            Self::KaraokeCyan => "karaoke_cyan",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim() {
            "netflix_clean" | "Netflix Clean" => Self::NetflixClean,
            "cinema_yellow" | "Cinema Yellow" => Self::CinemaYellow,
            "karaoke_cyan" | "Karaoke Cyan" => Self::KaraokeCyan,
            _ => Self::ShortsBoldPop,
        }
    }

    pub fn spec(self) -> StyleSpec {
        match self {
            Self::ShortsBoldPop => StyleSpec {
                name: "Shorts Bold Pop",
                short_name: "Shorts Pop",
                font_name: "Noto Sans KR",
                ass_font_size: 64,
                preview_px: 16,
                bold: true,
                primary_rgb: 0xFFFFFF,
                highlight_rgb: 0x0B1120,
                highlight_bg_rgb: 0xFACC15,
                outline_rgb: 0x090D16,
                shadow_rgb: 0x05080F,
                box_rgb: 0x0F172A,
                box_alpha: 190,
                outline_px: 2,
                shadow_px: 2,
            },
            Self::NetflixClean => StyleSpec {
                name: "Netflix Clean",
                short_name: "Netflix",
                font_name: "Noto Sans KR",
                ass_font_size: 52,
                preview_px: 14,
                bold: false,
                primary_rgb: 0xF8FAFC,
                highlight_rgb: 0xFFFFFF,
                highlight_bg_rgb: 0xE50914,
                outline_rgb: 0x0B0F19,
                shadow_rgb: 0x020617,
                box_rgb: 0x0B0F19,
                box_alpha: 165,
                outline_px: 1,
                shadow_px: 2,
            },
            Self::CinemaYellow => StyleSpec {
                name: "Cinema Yellow",
                short_name: "Cinema",
                font_name: "Noto Sans KR",
                ass_font_size: 56,
                preview_px: 16,
                bold: true,
                primary_rgb: 0xFDE047,
                highlight_rgb: 0x111827,
                highlight_bg_rgb: 0xFEF08A,
                outline_rgb: 0x0A0A0A,
                shadow_rgb: 0x000000,
                box_rgb: 0x111827,
                box_alpha: 150,
                outline_px: 2,
                shadow_px: 2,
            },
            Self::KaraokeCyan => StyleSpec {
                name: "Karaoke Cyan",
                short_name: "Karaoke",
                font_name: "Noto Sans KR",
                ass_font_size: 60,
                preview_px: 16,
                bold: true,
                primary_rgb: 0xE0F2FE,
                highlight_rgb: 0x06202B,
                highlight_bg_rgb: 0x22D3EE,
                outline_rgb: 0x082F49,
                shadow_rgb: 0x020617,
                box_rgb: 0x082F49,
                box_alpha: 185,
                outline_px: 2,
                shadow_px: 2,
            },
        }
    }
}

/// Convert `0xRRGGBB` + ASS alpha (`0x00` opaque .. `0xFF` transparent) into `&HAABBGGRR`.
pub fn rgb_to_ass_color(rgb: u32, ass_alpha: u8) -> String {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    format!("&H{:02X}{:02X}{:02X}{:02X}", ass_alpha, b, g, r)
}

/// Editable focus target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    CueText,
    FilePath,
    Search,
}

// ============================================================================
// Pure-integer Timestamp Formatting & Parsing
// ============================================================================

/// Format milliseconds as SubRip `HH:MM:SS,mmm`.
pub fn format_srt_time(ms: u32) -> String {
    let total_s = ms / 1000;
    let milli = ms % 1000;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    format!("{:02}:{:02}:{:02},{:03}", h, m, s, milli)
}

/// Format milliseconds as WebVTT `HH:MM:SS.mmm`.
pub fn format_vtt_time(ms: u32) -> String {
    let total_s = ms / 1000;
    let milli = ms % 1000;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    format!("{:02}:{:02}:{:02}.{:03}", h, m, s, milli)
}

/// Format milliseconds as ASS `H:MM:SS.cc` (centiseconds).
pub fn format_ass_time(ms: u32) -> String {
    let total_cs = (ms + 5) / 10;
    let cs = total_cs % 100;
    let total_s = total_cs / 100;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    format!("{}:{:02}:{:02}.{:02}", h, m, s, cs)
}

/// Compact UI time display `MM:SS.d` or `MM:SS.cc`.
pub fn format_short_time(ms: u32) -> String {
    let total_s = ms / 1000;
    let tenths = (ms % 1000) / 100;
    let s = total_s % 60;
    let m = total_s / 60;
    format!("{:02}:{:02}.{}", m, s, tenths)
}

/// Compact inspector time display `MM:SS.cc` (centiseconds).
pub fn format_inspector_time(ms: u32) -> String {
    let total_s = ms / 1000;
    let cs = (ms % 1000) / 10;
    let s = total_s % 60;
    let m = total_s / 60;
    format!("{:02}:{:02}.{:02}", m, s, cs)
}

/// Compact ruler label `MM:SS`.
pub fn format_ruler_time(ms: u32) -> String {
    let total_s = ms / 1000;
    let s = total_s % 60;
    let m = total_s / 60;
    format!("{:02}:{:02}", m, s)
}

/// Parse SRT (`HH:MM:SS,mmm`), VTT (`HH:MM:SS.mmm` or `MM:SS.mmm`), or ASS (`H:MM:SS.cc`).
pub fn parse_timestamp_ms(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (hms_part, frac_part) = if let Some(idx) = s.rfind(',') {
        (&s[..idx], Some(&s[idx + 1..]))
    } else if let Some(idx) = s.rfind('.') {
        (&s[..idx], Some(&s[idx + 1..]))
    } else {
        (s, None)
    };

    let mut segs = hms_part.split(':');
    let p1: u32 = segs.next()?.trim().parse().ok()?;
    let p2: u32 = segs.next()?.trim().parse().ok()?;
    let (h, m, sec) = if let Some(p3_str) = segs.next() {
        if segs.next().is_some() {
            return None;
        }
        let p3: u32 = p3_str.trim().parse().ok()?;
        (p1, p2, p3)
    } else {
        // WebVTT MM:SS.mmm shorthand
        (0, p1, p2)
    };

    let ms_frac = match frac_part {
        None => 0u32,
        Some(f) => {
            let digits: String = f.chars().take_while(|c| c.is_ascii_digit()).collect();
            match digits.len() {
                0 => 0,
                1 => digits.parse::<u32>().ok()? * 100,
                2 => digits.parse::<u32>().ok()? * 10,
                _ => digits[..3].parse::<u32>().ok()?,
            }
        }
    };

    let total_s = h
        .checked_mul(3600)?
        .checked_add(m.checked_mul(60)?)?
        .checked_add(sec)?;
    total_s.checked_mul(1000)?.checked_add(ms_frac)
}

// ============================================================================
// Pure-integer Kinetic Karaoke Word Index & Procedural PCM Audio Waveform
// ============================================================================

/// Compute the 0-based active word index inside `cue.text` at `playhead_ms`.
pub fn active_word_index(cue: &Cue, playhead_ms: u32) -> Option<usize> {
    if !cue.contains_ms(playhead_ms) {
        return None;
    }
    let word_count = cue.text.split_whitespace().count();
    if word_count == 0 {
        return None;
    }
    let elapsed = playhead_ms.saturating_sub(cue.start_ms) as u64;
    let dur = cue.duration_ms() as u64;
    let idx = ((elapsed * word_count as u64) / dur) as usize;
    Some(idx.min(word_count - 1))
}

/// Split cue text into lines of words alongside global word indices for karaoke rendering.
pub fn cue_lines_with_word_indices(text: &str) -> Vec<Vec<(usize, &str)>> {
    let mut out = Vec::new();
    let mut gidx = 0usize;
    for raw_line in text.split('\n') {
        let mut line_words = Vec::new();
        for w in raw_line.split_whitespace() {
            line_words.push((gidx, w));
            gidx += 1;
        }
        if !line_words.is_empty() {
            out.push(line_words);
        }
    }
    out
}

/// Deterministic integer hash (splitmix-style) for procedural PCM speech texture.
#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

/// Procedural integer PCM audio energy level (`0..=100`) at timestamp `ms`,
/// modulated smoothly by active cue speech cadence, syllable bursts, and attack/release.
pub fn waveform_energy_at(ms: u32, cues: &[Cue]) -> (u8, Option<usize>) {
    let bucket = ms / 80;
    let noise = (hash_u32(bucket.wrapping_mul(37).wrapping_add(19)) % 100) as u32;

    for (idx, cue) in cues.iter().enumerate() {
        if ms >= cue.start_ms && ms < cue.end_ms {
            let dur = cue.duration_ms();
            let rel = ms - cue.start_ms;
            let from_end = cue.end_ms - ms;
            // Attack/release ramp (160ms)
            let env_in = (rel.min(160) * 100) / 160;
            let env_out = (from_end.min(160) * 100) / 160;
            let edge_env = env_in.min(env_out).max(24);

            // Syllable modulation keyed to cue characters & time
            let chars = cue.visible_char_count().max(4);
            let syl_phase = ((rel as u64 * chars as u64) / dur as u64) as u32;
            let syl_hash = hash_u32(cue.id.wrapping_mul(97) ^ syl_phase.wrapping_mul(53));
            let syl_amp = 42 + (syl_hash % 54); // 42..95

            let combined = (syl_amp * edge_env) / 100;
            let textured = ((combined * 75 + (30 + (noise * 65) / 100) * 25) / 100).clamp(16, 98);
            return (textured as u8, Some(idx));
        }
    }

    // Quiet room-tone noise floor between cues (`4..=14`)
    let floor = 4 + (noise % 11);
    (floor as u8, None)
}
