//! Pure-integer (`no_std + alloc`, zero-float) non-destructive RAW/photo develop pipeline
//! for LightStudio Pro.
//!
//! Original pixels are never mutated. Every develop pass runs cleanly from `original: &RgbaImage`
//! through White Balance, Exposure, Contrast, Highlights/Shadows/Whites/Blacks, 3-point Tone Curve,
//! Clarity (local midtone contrast), Vibrance, Saturation, 6-channel HSL, and Radial Vignette.

use alloc::vec;
use alloc::vec::Vec;

use studio_io::RgbaImage;

/// 6-channel HSL color bands (centered at 0, 60, 120, 180, 240, 300 degrees).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HslBand {
    Red = 0,
    Yellow = 1,
    Green = 2,
    Cyan = 3,
    Blue = 4,
    Magenta = 5,
}

impl HslBand {
    pub const ALL: [HslBand; 6] = [
        HslBand::Red,
        HslBand::Yellow,
        HslBand::Green,
        HslBand::Cyan,
        HslBand::Blue,
        HslBand::Magenta,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Cyan => "Cyan",
            Self::Blue => "Blue",
            Self::Magenta => "Magenta",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Yellow => "Yel",
            Self::Green => "Grn",
            Self::Cyan => "Cyn",
            Self::Blue => "Blu",
            Self::Magenta => "Mag",
        }
    }

    pub const fn center_hue_deg(self) -> i32 {
        match self {
            Self::Red => 0,
            Self::Yellow => 60,
            Self::Green => 120,
            Self::Cyan => 180,
            Self::Blue => 240,
            Self::Magenta => 300,
        }
    }

    pub const fn swatch_rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Red => (239, 68, 68),
            Self::Yellow => (250, 204, 21),
            Self::Green => (52, 211, 153),
            Self::Cyan => (34, 211, 238),
            Self::Blue => (59, 130, 246),
            Self::Magenta => (232, 121, 249),
        }
    }
}

/// Identifiers for the 12 Basic develop sliders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasicSlider {
    Temperature,
    Tint,
    Exposure,
    Contrast,
    Highlights,
    Shadows,
    Whites,
    Blacks,
    Vibrance,
    Saturation,
    Clarity,
    Vignette,
}

impl BasicSlider {
    pub const ALL: [BasicSlider; 12] = [
        BasicSlider::Temperature,
        BasicSlider::Tint,
        BasicSlider::Exposure,
        BasicSlider::Contrast,
        BasicSlider::Highlights,
        BasicSlider::Shadows,
        BasicSlider::Whites,
        BasicSlider::Blacks,
        BasicSlider::Vibrance,
        BasicSlider::Saturation,
        BasicSlider::Clarity,
        BasicSlider::Vignette,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Temperature => "Temperature",
            Self::Tint => "Tint",
            Self::Exposure => "Exposure",
            Self::Contrast => "Contrast",
            Self::Highlights => "Highlights",
            Self::Shadows => "Shadows",
            Self::Whites => "Whites",
            Self::Blacks => "Blacks",
            Self::Vibrance => "Vibrance",
            Self::Saturation => "Saturation",
            Self::Clarity => "Clarity",
            Self::Vignette => "Vignette",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Temperature => "Temp",
            Self::Tint => "Tint",
            Self::Exposure => "Expos",
            Self::Contrast => "Contr",
            Self::Highlights => "Highl",
            Self::Shadows => "Shadw",
            Self::Whites => "White",
            Self::Blacks => "Black",
            Self::Vibrance => "Vibr",
            Self::Saturation => "Satur",
            Self::Clarity => "Clar",
            Self::Vignette => "Vign",
        }
    }

    pub const fn range(self) -> (i16, i16) {
        match self {
            Self::Exposure => (-200, 200),
            _ => (-100, 100),
        }
    }

    pub const fn step(self) -> i16 {
        match self {
            Self::Exposure => 25,
            _ => 10,
        }
    }
}

/// 3-point tone curve zone handles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurvePoint {
    Shadows,
    Midtones,
    Highlights,
}

impl CurvePoint {
    pub const ALL: [CurvePoint; 3] = [
        CurvePoint::Shadows,
        CurvePoint::Midtones,
        CurvePoint::Highlights,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Shadows => "Curve Shadows",
            Self::Midtones => "Curve Midtones",
            Self::Highlights => "Curve Highlights",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Shadows => "Shad",
            Self::Midtones => "Mid",
            Self::Highlights => "High",
        }
    }
}

/// Curated one-click develop presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Natural,
    VividLandscape,
    CinematicMatte,
    GoldenHour,
    BwHighContrast,
    FilmFade,
    Reset,
}

impl Preset {
    /// The 6 creative presets displayed in the left preset rail (Reset has its own dedicated control).
    pub const CREATIVE: [Preset; 6] = [
        Preset::Natural,
        Preset::VividLandscape,
        Preset::CinematicMatte,
        Preset::GoldenHour,
        Preset::BwHighContrast,
        Preset::FilmFade,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Natural => "Natural",
            Self::VividLandscape => "Vivid Landscape",
            Self::CinematicMatte => "Cinematic Matte",
            Self::GoldenHour => "Golden Hour",
            Self::BwHighContrast => "B&W High Contrast",
            Self::FilmFade => "Film Fade",
            Self::Reset => "Reset",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Natural => "Natural",
            Self::VividLandscape => "Vivid Land.",
            Self::CinematicMatte => "Cine Matte",
            Self::GoldenHour => "Golden Hour",
            Self::BwHighContrast => "B&W Hi-Con",
            Self::FilmFade => "Film Fade",
            Self::Reset => "Reset",
        }
    }

    pub fn settings(self) -> DevelopSettings {
        match self {
            Self::Natural => DevelopSettings {
                temperature: 4,
                tint: 0,
                exposure: 10,
                contrast: 12,
                highlights: -10,
                shadows: 14,
                whites: 8,
                blacks: -6,
                vibrance: 16,
                saturation: 4,
                clarity: 12,
                vignette: -8,
                curve_shadows: 2,
                curve_midtones: 4,
                curve_highlights: 2,
                hsl_hue: [0; 6],
                hsl_sat: [0; 6],
            },
            Self::VividLandscape => DevelopSettings {
                temperature: 8,
                tint: 4,
                exposure: 15,
                contrast: 26,
                highlights: -24,
                shadows: 28,
                whites: 18,
                blacks: -14,
                vibrance: 36,
                saturation: 18,
                clarity: 32,
                vignette: -14,
                curve_shadows: -4,
                curve_midtones: 6,
                curve_highlights: 8,
                hsl_hue: [4, -4, 6, -6, -4, 0],
                hsl_sat: [14, 16, 22, 18, 28, 8],
            },
            Self::CinematicMatte => DevelopSettings {
                temperature: -10,
                tint: 6,
                exposure: -5,
                contrast: 18,
                highlights: -26,
                shadows: 22,
                whites: -12,
                blacks: 26,
                vibrance: -8,
                saturation: -14,
                clarity: 16,
                vignette: -28,
                curve_shadows: 18,
                curve_midtones: -4,
                curve_highlights: -12,
                hsl_hue: [8, -10, -14, -8, -12, 0],
                hsl_sat: [10, -16, -24, 16, 12, -14],
            },
            Self::GoldenHour => DevelopSettings {
                temperature: 38,
                tint: 10,
                exposure: 20,
                contrast: 14,
                highlights: -16,
                shadows: 24,
                whites: 12,
                blacks: -4,
                vibrance: 26,
                saturation: 10,
                clarity: 10,
                vignette: -18,
                curve_shadows: 6,
                curve_midtones: 8,
                curve_highlights: 4,
                hsl_hue: [6, -6, -12, 0, -8, 4],
                hsl_sat: [18, 24, -10, -12, -16, 8],
            },
            Self::BwHighContrast => DevelopSettings {
                temperature: 0,
                tint: 0,
                exposure: 10,
                contrast: 48,
                highlights: -14,
                shadows: -12,
                whites: 30,
                blacks: -28,
                vibrance: 0,
                saturation: -100,
                clarity: 38,
                vignette: -24,
                curve_shadows: -14,
                curve_midtones: 4,
                curve_highlights: 16,
                hsl_hue: [0; 6],
                hsl_sat: [0; 6],
            },
            Self::FilmFade => DevelopSettings {
                temperature: 12,
                tint: 8,
                exposure: 5,
                contrast: -16,
                highlights: -20,
                shadows: 18,
                whites: -18,
                blacks: 34,
                vibrance: -12,
                saturation: -18,
                clarity: -10,
                vignette: -20,
                curve_shadows: 24,
                curve_midtones: 4,
                curve_highlights: -14,
                hsl_hue: [4, -4, 8, -6, -6, 4],
                hsl_sat: [-8, -12, -18, -10, -14, -8],
            },
            Self::Reset => DevelopSettings::default(),
        }
    }
}

/// Complete non-destructive develop parameters for one photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DevelopSettings {
    /// White Balance Temperature (`-100..=100`; maps to `5500 + temp * 25` Kelvin in XMP).
    pub temperature: i16,
    /// White Balance Tint (`-100..=100`; green to magenta).
    pub tint: i16,
    /// Exposure in EV * 100 (`-200..=200`, i.e., `-2.00` to `+2.00` EV).
    pub exposure: i16,
    /// Tone Contrast (`-100..=100`).
    pub contrast: i16,
    /// Highlights recovery / boost (`-100..=100`).
    pub highlights: i16,
    /// Shadows lift / deepen (`-100..=100`).
    pub shadows: i16,
    /// White point (`-100..=100`).
    pub whites: i16,
    /// Black point (`-100..=100`).
    pub blacks: i16,
    /// Adaptive Vibrance (`-100..=100`).
    pub vibrance: i16,
    /// Global Saturation (`-100..=100`; `-100` yields monochrome).
    pub saturation: i16,
    /// Local midtone contrast (`-100..=100`).
    pub clarity: i16,
    /// Radial post-crop vignette (`-100..=100`; negative darkens corners).
    pub vignette: i16,
    /// 3-point Tone Curve shadows lift (`-50..=50`).
    pub curve_shadows: i16,
    /// 3-point Tone Curve midtones lift (`-50..=50`).
    pub curve_midtones: i16,
    /// 3-point Tone Curve highlights lift (`-50..=50`).
    pub curve_highlights: i16,
    /// 6-channel HSL hue shifts in degrees (`-60..=60`).
    pub hsl_hue: [i16; 6],
    /// 6-channel HSL saturation shifts (`-100..=100`).
    pub hsl_sat: [i16; 6],
}

impl DevelopSettings {
    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }

    pub fn has_hsl(&self) -> bool {
        self.hsl_hue.iter().any(|&v| v != 0) || self.hsl_sat.iter().any(|&v| v != 0)
    }

    pub fn has_curve(&self) -> bool {
        self.curve_shadows != 0 || self.curve_midtones != 0 || self.curve_highlights != 0
    }

    pub fn clamp_all(&mut self) {
        self.temperature = self.temperature.clamp(-100, 100);
        self.tint = self.tint.clamp(-100, 100);
        self.exposure = self.exposure.clamp(-200, 200);
        self.contrast = self.contrast.clamp(-100, 100);
        self.highlights = self.highlights.clamp(-100, 100);
        self.shadows = self.shadows.clamp(-100, 100);
        self.whites = self.whites.clamp(-100, 100);
        self.blacks = self.blacks.clamp(-100, 100);
        self.vibrance = self.vibrance.clamp(-100, 100);
        self.saturation = self.saturation.clamp(-100, 100);
        self.clarity = self.clarity.clamp(-100, 100);
        self.vignette = self.vignette.clamp(-100, 100);
        self.curve_shadows = self.curve_shadows.clamp(-50, 50);
        self.curve_midtones = self.curve_midtones.clamp(-50, 50);
        self.curve_highlights = self.curve_highlights.clamp(-50, 50);
        for v in &mut self.hsl_hue {
            *v = (*v).clamp(-60, 60);
        }
        for v in &mut self.hsl_sat {
            *v = (*v).clamp(-100, 100);
        }
    }

    pub fn get_basic(&self, s: BasicSlider) -> i16 {
        match s {
            BasicSlider::Temperature => self.temperature,
            BasicSlider::Tint => self.tint,
            BasicSlider::Exposure => self.exposure,
            BasicSlider::Contrast => self.contrast,
            BasicSlider::Highlights => self.highlights,
            BasicSlider::Shadows => self.shadows,
            BasicSlider::Whites => self.whites,
            BasicSlider::Blacks => self.blacks,
            BasicSlider::Vibrance => self.vibrance,
            BasicSlider::Saturation => self.saturation,
            BasicSlider::Clarity => self.clarity,
            BasicSlider::Vignette => self.vignette,
        }
    }

    pub fn set_basic(&mut self, s: BasicSlider, val: i16) {
        let (lo, hi) = s.range();
        let clamped = val.clamp(lo, hi);
        match s {
            BasicSlider::Temperature => self.temperature = clamped,
            BasicSlider::Tint => self.tint = clamped,
            BasicSlider::Exposure => self.exposure = clamped,
            BasicSlider::Contrast => self.contrast = clamped,
            BasicSlider::Highlights => self.highlights = clamped,
            BasicSlider::Shadows => self.shadows = clamped,
            BasicSlider::Whites => self.whites = clamped,
            BasicSlider::Blacks => self.blacks = clamped,
            BasicSlider::Vibrance => self.vibrance = clamped,
            BasicSlider::Saturation => self.saturation = clamped,
            BasicSlider::Clarity => self.clarity = clamped,
            BasicSlider::Vignette => self.vignette = clamped,
        }
    }

    pub fn get_curve(&self, p: CurvePoint) -> i16 {
        match p {
            CurvePoint::Shadows => self.curve_shadows,
            CurvePoint::Midtones => self.curve_midtones,
            CurvePoint::Highlights => self.curve_highlights,
        }
    }

    pub fn set_curve(&mut self, p: CurvePoint, val: i16) {
        let clamped = val.clamp(-50, 50);
        match p {
            CurvePoint::Shadows => self.curve_shadows = clamped,
            CurvePoint::Midtones => self.curve_midtones = clamped,
            CurvePoint::Highlights => self.curve_highlights = clamped,
        }
    }

    pub fn kelvin(&self) -> i32 {
        5500 + (self.temperature as i32) * 25
    }

    pub fn set_kelvin(&mut self, kelvin: i32) {
        self.temperature = ((kelvin - 5500) / 25).clamp(-100, 100) as i16;
    }

    /// Count how many controls differ from neutral default.
    pub fn active_edit_count(&self) -> usize {
        let mut n = 0usize;
        for s in BasicSlider::ALL {
            if self.get_basic(s) != 0 {
                n += 1;
            }
        }
        for p in CurvePoint::ALL {
            if self.get_curve(p) != 0 {
                n += 1;
            }
        }
        for i in 0..6 {
            if self.hsl_hue[i] != 0 || self.hsl_sat[i] != 0 {
                n += 1;
            }
        }
        n
    }
}

/// 32-bin RGB + Luminance histogram (heap-stored bins to keep stack footprint tiny).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Histogram {
    pub r_bins: Vec<u32>,
    pub g_bins: Vec<u32>,
    pub b_bins: Vec<u32>,
    pub l_bins: Vec<u32>,
    pub max_bin: u32,
    pub mean_r: u8,
    pub mean_g: u8,
    pub mean_b: u8,
    pub mean_luma: u8,
    pub shadow_clip_pct: u8,
    pub highlight_clip_pct: u8,
}

impl Default for Histogram {
    fn default() -> Self {
        Self {
            r_bins: vec![0; 32],
            g_bins: vec![0; 32],
            b_bins: vec![0; 32],
            l_bins: vec![0; 32],
            max_bin: 1,
            mean_r: 0,
            mean_g: 0,
            mean_b: 0,
            mean_luma: 0,
            shadow_clip_pct: 0,
            highlight_clip_pct: 0,
        }
    }
}

/// Compute 32-bin RGB & Luminance histogram + clipping stats on heap.
pub fn compute_histogram(img: &RgbaImage) -> Histogram {
    let mut h = Histogram::default();
    let count = img.pixels.len() as u64;
    if count == 0 {
        return h;
    }
    let mut sum_r: u64 = 0;
    let mut sum_g: u64 = 0;
    let mut sum_b: u64 = 0;
    let mut sum_l: u64 = 0;
    let mut shadow_clip: u64 = 0;
    let mut high_clip: u64 = 0;

    for &px in &img.pixels {
        let (r, g, b, _) = RgbaImage::unpack(px);
        let luma = ((77u32 * r as u32 + 150u32 * g as u32 + 29u32 * b as u32) >> 8) as u8;
        h.r_bins[(r >> 3) as usize] += 1;
        h.g_bins[(g >> 3) as usize] += 1;
        h.b_bins[(b >> 3) as usize] += 1;
        h.l_bins[(luma >> 3) as usize] += 1;
        sum_r += r as u64;
        sum_g += g as u64;
        sum_b += b as u64;
        sum_l += luma as u64;
        if r <= 2 && g <= 2 && b <= 2 {
            shadow_clip += 1;
        }
        if r >= 253 && g >= 253 && b >= 253 {
            high_clip += 1;
        }
    }
    let mut mx = 1u32;
    for i in 0..32 {
        mx = mx
            .max(h.r_bins[i])
            .max(h.g_bins[i])
            .max(h.b_bins[i])
            .max(h.l_bins[i]);
    }
    h.max_bin = mx;
    h.mean_r = (sum_r / count) as u8;
    h.mean_g = (sum_g / count) as u8;
    h.mean_b = (sum_b / count) as u8;
    h.mean_luma = (sum_l / count) as u8;
    h.shadow_clip_pct = ((shadow_clip * 100) / count).min(100) as u8;
    h.highlight_clip_pct = ((high_clip * 100) / count).min(100) as u8;
    h
}

#[inline]
fn clamp_u8(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// Fixed-point Q12 gain (`4096 == 1.0x`) for `2^(ev_x100 / 100)` across `-200..=200`.
/// Uses an exact 17-entry quarter-EV lookup table with linear interpolation.
pub fn exposure_gain_q12(ev_x100: i16) -> i32 {
    // 2^(k/4) * 4096 for k = -8..=+8 (i.e. -2.00 EV to +2.00 EV in 0.25 EV steps)
    const TABLE: [i32; 17] = [
        1024,  // -2.00
        1218,  // -1.75
        1448,  // -1.50
        1722,  // -1.25
        2048,  // -1.00
        2435,  // -0.75
        2896,  // -0.50
        3444,  // -0.25
        4096,  //  0.00
        4871,  // +0.25
        5793,  // +0.50
        6889,  // +0.75
        8192,  // +1.00
        9742,  // +1.25
        11585, // +1.50
        13777, // +1.75
        16384, // +2.00
    ];
    let clamped = (ev_x100 as i32).clamp(-200, 200) + 200; // 0..=400
    let idx = (clamped / 25) as usize;
    if idx >= 16 {
        return TABLE[16];
    }
    let rem = clamped % 25;
    let a = TABLE[idx];
    let b = TABLE[idx + 1];
    a + ((b - a) * rem) / 25
}

/// Build the 256-entry integer Tone Curve LUT from 3 control points (`shadows`, `midtones`, `highlights`).
/// Smoothly blends 3 localized basis bumps over the identity diagonal `y = x`, so curve edits
/// behave like a continuous parametric curve without harsh kinks.
pub fn build_tone_curve_lut(settings: &DevelopSettings) -> Vec<u8> {
    let mut lut = vec![0u8; 256];
    let s = settings.curve_shadows as i32;
    let m = settings.curve_midtones as i32;
    let h = settings.curve_highlights as i32;

    for (x_u, slot) in lut.iter_mut().enumerate() {
        let x = x_u as i32;
        if s == 0 && m == 0 && h == 0 {
            *slot = x as u8;
            continue;
        }
        // Smooth raised-tent / parabolic basis weights in 0..=256 centered at 64, 128, 192
        // Anchored cleanly at x=0 (except slight shadow lift) and x=255.
        let ws = smooth_bell(x, 64, 88);
        let wm = smooth_bell(x, 128, 112);
        let wh = smooth_bell(x, 192, 88);
        // Scale: +/-50 shifts the anchor point by +/-48 levels
        let delta = (s * ws + m * wm + h * wh) / 266;
        // Fade at exact black/white endpoints (keep slight matte fade when shadows > 0)
        let matte_lift = if s > 0 && x < 48 {
            (s * (48 - x)) / 140
        } else {
            0
        };
        let high_roll = if h < 0 && x > 208 {
            (h * (x - 208)) / 140
        } else {
            0
        };
        *slot = clamp_u8(x + delta + matte_lift + high_roll);
    }
    lut
}

/// Smooth quadratic bell in `0..=256` centered at `center` with half-width `radius`.
#[inline]
fn smooth_bell(x: i32, center: i32, radius: i32) -> i32 {
    let d = (x - center).abs();
    if d >= radius {
        return 0;
    }
    // Smooth peak falloff: 256 * (1 - (d/r)^2)^2
    let u = 256 - (d * d * 256) / (radius * radius);
    (u * u) >> 8
}

/// Build the combined per-channel tonal LUT (Exposure + Contrast + Highlights/Shadows/Whites/Blacks + Curve).
fn build_master_tone_lut(settings: &DevelopSettings) -> Vec<u8> {
    let curve_lut = build_tone_curve_lut(settings);
    let exp_q12 = exposure_gain_q12(settings.exposure);
    let contrast = settings.contrast as i32;
    let hi = settings.highlights as i32;
    let sh = settings.shadows as i32;
    let wh = settings.whites as i32;
    let bl = settings.blacks as i32;

    let mut lut = vec![0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        // 1. Exposure (soft highlight roll-off above 220 when pushing exposure positive)
        let mut v = ((i as i32) * exp_q12 + 2048) >> 12;
        if v > 220 {
            let excess = v - 220;
            v = 220 + (excess * 35) / (35 + excess / 2);
        }
        v = v.clamp(0, 255);

        // 2. Highlights & Shadows (smooth tonal zone masks)
        if hi != 0 {
            let w_hi = smooth_bell(v, 200, 108); // strongest 140..255
            v += (hi * w_hi * 70) / (100 * 256);
        }
        if sh != 0 {
            let w_sh = smooth_bell(v, 56, 108); // strongest 0..115
            v += (sh * w_sh * 70) / (100 * 256);
        }

        // 3. Whites & Blacks (endpoint zones)
        if wh != 0 && v > 140 {
            let t = v - 140; // 0..115
            v += (wh * t * 54) / (100 * 115);
        }
        if bl != 0 && v < 115 {
            let t = 115 - v; // 0..115
            v += (bl * t * 54) / (100 * 115);
        }
        v = v.clamp(0, 255);

        // 4. Contrast around midpoint 128 (slope 0.35x .. 2.0x)
        if contrast != 0 {
            // factor in Q8: 256 at 0, 90 at -100, 512 at +100
            let factor = if contrast >= 0 {
                256 + (contrast * 256) / 100
            } else {
                256 + (contrast * 166) / 100
            };
            v = 128 + (((v - 128) * factor) >> 8);
        }
        v = v.clamp(0, 255);

        // 5. 3-Point Tone Curve
        *slot = curve_lut[v as usize];
    }
    lut
}

/// Fast integer RGB (0..255) -> HSV (H in `0..360`, S in `0..255`, V in `0..255`).
#[inline]
pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (i32, i32, i32) {
    let ri = r as i32;
    let gi = g as i32;
    let bi = b as i32;
    let max_c = ri.max(gi).max(bi);
    let min_c = ri.min(gi).min(bi);
    let delta = max_c - min_c;

    let v = max_c;
    let s = if max_c == 0 { 0 } else { (delta * 255) / max_c };
    let h = if delta == 0 {
        0
    } else if max_c == ri {
        let raw = (60 * (gi - bi)) / delta;
        if raw < 0 { raw + 360 } else { raw }
    } else if max_c == gi {
        120 + (60 * (bi - ri)) / delta
    } else {
        240 + (60 * (ri - gi)) / delta
    };
    (h.rem_euclid(360), s, v)
}

/// Fast integer HSV (H in `0..360`, S in `0..255`, V in `0..255`) -> RGB (0..255).
#[inline]
pub fn hsv_to_rgb(h_deg: i32, s: i32, v: i32) -> (u8, u8, u8) {
    let h = h_deg.rem_euclid(360);
    let s = s.clamp(0, 255);
    let v = v.clamp(0, 255);
    if s == 0 {
        let u = v as u8;
        return (u, u, u);
    }
    let region = h / 60;
    let rem = ((h % 60) * 255) / 60;
    let p = (v * (255 - s)) / 255;
    let q = (v * (255 - (s * rem) / 255)) / 255;
    let t = (v * (255 - (s * (255 - rem)) / 255)) / 255;
    let (r, g, b) = match region {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    (clamp_u8(r), clamp_u8(g), clamp_u8(b))
}

/// Shortest angular distance on the 360-degree hue circle (`0..=180`).
#[inline]
fn hue_dist(h: i32, center: i32) -> i32 {
    let d = (h - center).abs();
    if d > 180 { 360 - d } else { d }
}

/// Apply the full non-destructive develop pipeline from `src` without mutating `src`.
pub fn develop_image(src: &RgbaImage, settings: &DevelopSettings) -> RgbaImage {
    if settings.is_identity() {
        return src.clone();
    }

    let w = src.width as usize;
    let h = src.height as usize;
    let n = src.pixels.len();
    let mut out = RgbaImage {
        width: src.width,
        height: src.height,
        pixels: vec![0u32; n],
    };

    // Precompute tone LUT & White Balance Q8 gains
    let tone_lut = build_master_tone_lut(settings);
    let temp = settings.temperature as i32;
    let tint = settings.tint as i32;
    // Temp shifts R up & B down for warm (+), reverse for cool (-)
    let wb_r = (256 + (temp * 64) / 100 + (tint * 24) / 100).clamp(150, 380);
    let wb_g = (256 - (tint * 42) / 100).clamp(160, 360);
    let wb_b = (256 - (temp * 64) / 100 + (tint * 24) / 100).clamp(150, 380);

    let do_wb = temp != 0 || tint != 0;
    let do_hsl = settings.has_hsl();
    let vib = settings.vibrance as i32;
    let sat = settings.saturation as i32;
    let do_vig = settings.vignette != 0;
    let vig_amt = settings.vignette as i32;

    // Step 1: Per-pixel WB -> Master Tone + Curve LUT -> 6-channel HSL -> Vibrance/Saturation -> Vignette
    let cx = (w as i32) / 2;
    let cy = (h as i32) / 2;
    let max_r2 = (cx * cx + cy * cy).max(1);

    for y in 0..h {
        let dy = (y as i32) - cy;
        let dy2 = dy * dy;
        let row_off = y * w;
        for x in 0..w {
            let px = src.pixels[row_off + x];
            let (mut r, mut g, mut b, a) = RgbaImage::unpack(px);

            // White Balance
            if do_wb {
                r = clamp_u8(((r as i32) * wb_r + 128) >> 8);
                g = clamp_u8(((g as i32) * wb_g + 128) >> 8);
                b = clamp_u8(((b as i32) * wb_b + 128) >> 8);
            }

            // Tone & 3-Point Curve LUT
            r = tone_lut[r as usize];
            g = tone_lut[g as usize];
            b = tone_lut[b as usize];

            // 6-channel HSL Hue & Saturation
            if do_hsl {
                let (hue, s_hsv, v_hsv) = rgb_to_hsv(r, g, b);
                if s_hsv > 6 {
                    let mut dh: i32 = 0;
                    let mut ds: i32 = 0;
                    for band in HslBand::ALL {
                        let bi = band.index();
                        let bh = settings.hsl_hue[bi] as i32;
                        let bs = settings.hsl_sat[bi] as i32;
                        if bh == 0 && bs == 0 {
                            continue;
                        }
                        let dist = hue_dist(hue, band.center_hue_deg());
                        if dist < 60 {
                            let weight = 60 - dist; // 1..=60
                            dh += (bh * weight) / 60;
                            ds += (bs * weight) / 60;
                        }
                    }
                    if dh != 0 || ds != 0 {
                        let new_h = (hue + dh).rem_euclid(360);
                        let new_s = (s_hsv + (s_hsv * ds) / 100).clamp(0, 255);
                        let (nr, ng, nb) = hsv_to_rgb(new_h, new_s, v_hsv);
                        r = nr;
                        g = ng;
                        b = nb;
                    }
                }
            }

            // Vibrance (smart low-sat boost with warm skin-tone protection)
            if vib != 0 {
                let ri = r as i32;
                let gi = g as i32;
                let bi = b as i32;
                let max_c = ri.max(gi).max(bi);
                let min_c = ri.min(gi).min(bi);
                let cur_sat = if max_c > 0 { ((max_c - min_c) * 255) / max_c } else { 0 };
                // Protect warm skin-like hues (R > G > B) slightly when boosting
                let skin_guard = if vib > 0 && ri > gi && gi > bi && (ri - bi) > 20 {
                    180
                } else {
                    256
                };
                // Adaptive factor strongest at low saturation
                let adapt = ((256 - cur_sat) * skin_guard) >> 8;
                let luma = (77 * ri + 150 * gi + 29 * bi) >> 8;
                let boost_q8 = 256 + ((vib * adapt) / 100);
                r = clamp_u8(luma + (((ri - luma) * boost_q8) >> 8));
                g = clamp_u8(luma + (((gi - luma) * boost_q8) >> 8));
                b = clamp_u8(luma + (((bi - luma) * boost_q8) >> 8));
            }

            // Global Saturation (-100 => exact monochrome)
            if sat != 0 {
                let ri = r as i32;
                let gi = g as i32;
                let bi = b as i32;
                let luma = (77 * ri + 150 * gi + 29 * bi) >> 8;
                if sat <= -100 {
                    let u = clamp_u8(luma);
                    r = u;
                    g = u;
                    b = u;
                } else {
                    let scale_q8 = 256 + (sat * 256) / 100;
                    r = clamp_u8(luma + (((ri - luma) * scale_q8) >> 8));
                    g = clamp_u8(luma + (((gi - luma) * scale_q8) >> 8));
                    b = clamp_u8(luma + (((bi - luma) * scale_q8) >> 8));
                }
            }

            // Radial Post-Crop Vignette
            if do_vig {
                let dx = (x as i32) - cx;
                let r2_q8 = ((dx * dx + dy2) * 256) / max_r2; // 0 at center .. 256 at corners
                // Quadratic smooth falloff starting past inner 20%
                let edge = (r2_q8 - 40).max(0);
                let falloff = (edge * edge) >> 8; // 0 .. ~182
                if vig_amt < 0 {
                    let dim_q8 = (256 + (vig_amt * falloff * 13) / (100 * 10)).clamp(32, 256);
                    r = clamp_u8(((r as i32) * dim_q8) >> 8);
                    g = clamp_u8(((g as i32) * dim_q8) >> 8);
                    b = clamp_u8(((b as i32) * dim_q8) >> 8);
                } else {
                    let lift = (vig_amt * falloff * 7) / (100 * 10);
                    r = clamp_u8(r as i32 + lift);
                    g = clamp_u8(g as i32 + lift);
                    b = clamp_u8(b as i32 + lift);
                }
            }

            out.pixels[row_off + x] = RgbaImage::pack(r, g, b, a);
        }
    }

    // Step 2: Clarity (local midtone unsharp contrast using heap-allocated luminance blur)
    if settings.clarity != 0 && w >= 3 && h >= 3 {
        let clar = settings.clarity as i32;
        let mut luma = vec![0u8; n];
        for (i, &px) in out.pixels.iter().enumerate() {
            let (r, g, b, _) = RgbaImage::unpack(px);
            luma[i] = ((77u32 * r as u32 + 150u32 * g as u32 + 29u32 * b as u32) >> 8) as u8;
        }
        // Fast separable 5-tap horizontal + vertical box blur on heap
        let mut hblur = vec![0u8; n];
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let x0 = x.saturating_sub(2);
                let x1 = x.saturating_sub(1);
                let x3 = (x + 1).min(w - 1);
                let x4 = (x + 2).min(w - 1);
                let sum = luma[row + x0] as u32
                    + luma[row + x1] as u32
                    + luma[row + x] as u32
                    + luma[row + x3] as u32
                    + luma[row + x4] as u32;
                hblur[row + x] = (sum / 5) as u8;
            }
        }
        for y in 0..h {
            let y0 = y.saturating_sub(2) * w;
            let y1 = y.saturating_sub(1) * w;
            let y2 = y * w;
            let y3 = (y + 1).min(h - 1) * w;
            let y4 = (y + 2).min(h - 1) * w;
            for x in 0..w {
                let blurred = (hblur[y0 + x] as i32
                    + hblur[y1 + x] as i32
                    + hblur[y2 + x] as i32
                    + hblur[y3 + x] as i32
                    + hblur[y4 + x] as i32)
                    / 5;
                let cur_l = luma[y2 + x] as i32;
                let hp = cur_l - blurred;
                // Midtone bell weight so clarity avoids harsh black/white clipping
                let mid_w = smooth_bell(cur_l, 128, 124).max(64);
                let delta = (hp * clar * mid_w) / (100 * 160);
                if delta != 0 {
                    let (r, g, b, a) = RgbaImage::unpack(out.pixels[y2 + x]);
                    out.pixels[y2 + x] = RgbaImage::pack(
                        clamp_u8(r as i32 + delta),
                        clamp_u8(g as i32 + delta),
                        clamp_u8(b as i32 + delta),
                        a,
                    );
                }
            }
        }
    }

    out
}

/// Fast aspect-preserving downsampler (box-averaged 2x2 or nearest) for thumbnails & imported huge images.
pub fn resize_fit(src: &RgbaImage, max_w: u32, max_h: u32) -> RgbaImage {
    if src.width == 0 || src.height == 0 {
        return src.clone();
    }
    if src.width <= max_w && src.height <= max_h {
        return src.clone();
    }
    let scale_w = (max_w as u64 * 1024) / src.width as u64;
    let scale_h = (max_h as u64 * 1024) / src.height as u64;
    let scale = scale_w.min(scale_h).max(1);
    let dw = (((src.width as u64) * scale) / 1024).clamp(1, max_w as u64) as u32;
    let dh = (((src.height as u64) * scale) / 1024).clamp(1, max_h as u64) as u32;
    let mut dst = RgbaImage {
        width: dw,
        height: dh,
        pixels: vec![0u32; (dw as usize) * (dh as usize)],
    };
    let sw = src.width as usize;
    let sh = src.height as usize;
    let dw_u = dw as usize;
    let dh_u = dh as usize;

    for y in 0..dh_u {
        let sy0 = (y * sh) / dh_u;
        let sy1 = (((y + 1) * sh) / dh_u).max(sy0 + 1).min(sh);
        for x in 0..dw_u {
            let sx0 = (x * sw) / dw_u;
            let sx1 = (((x + 1) * sw) / dw_u).max(sx0 + 1).min(sw);
            let mut sr = 0u32;
            let mut sg = 0u32;
            let mut sb = 0u32;
            let mut sa = 0u32;
            let mut cnt = 0u32;
            for sy in sy0..sy1 {
                let row = sy * sw;
                for sx in sx0..sx1 {
                    let (r, g, b, a) = RgbaImage::unpack(src.pixels[row + sx]);
                    sr += r as u32;
                    sg += g as u32;
                    sb += b as u32;
                    sa += a as u32;
                    cnt += 1;
                }
            }
            let cnt = cnt.max(1);
            dst.pixels[y * dw_u + x] = RgbaImage::pack(
                (sr / cnt) as u8,
                (sg / cnt) as u8,
                (sb / cnt) as u8,
                (sa / cnt) as u8,
            );
        }
    }
    dst
}
