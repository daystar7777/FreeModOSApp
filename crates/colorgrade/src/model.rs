//! ColorGrade data model: 3-Way Color Wheels, Primaries, 5-Point Tone Curve,
//! 6 Pro Film/Cinema Presets, Adobe/DaVinci `.cube` 3D LUT (pure integer Q12),
//! and `.grade.json` project serialization.

use alloc::{format, string::String, vec::Vec};

pub const Q12: i32 = 4096;
pub const LUT_DEFAULT_SIZE: usize = 17;
pub const LUT_MIN_SIZE: usize = 2;
pub const LUT_MAX_SIZE: usize = 33;
pub const CURVE_POINTS: usize = 5;
pub const PRIMARY_COUNT: usize = 7;
pub const PRESET_COUNT: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeMode {
    Dual,   // RGB Parade (top) + Luma/RGB Histogram (bottom)
    Parade, // Full-height RGB Parade
    Histo,  // Full-height Luma + RGB Histogram
    Vector, // Full-height Cb/Cr Vectorscope with Skin-Tone I-line
}

impl ScopeMode {
    pub const ALL: [Self; 4] = [Self::Dual, Self::Parade, Self::Histo, Self::Vector];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dual => "Dual",
            Self::Parade => "Parade",
            Self::Histo => "Histo",
            Self::Vector => "Vector",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Dual => "Dual (Parade + Histo)",
            Self::Parade => "RGB Parade",
            Self::Histo => "Luma + RGB Histogram",
            Self::Vector => "Cb/Cr Vectorscope",
        }
    }

    pub const fn to_id(self) -> &'static str {
        match self {
            Self::Dual => "dual",
            Self::Parade => "parade",
            Self::Histo => "histo",
            Self::Vector => "vector",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "parade" => Self::Parade,
            "histo" => Self::Histo,
            "vector" => Self::Vector,
            _ => Self::Dual,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelId {
    Lift = 0,
    Gamma = 1,
    Gain = 2,
}

impl WheelId {
    pub const ALL: [Self; 3] = [Self::Lift, Self::Gamma, Self::Gain];

    pub const fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Self::Lift),
            1 => Some(Self::Gamma),
            2 => Some(Self::Gain),
            _ => None,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Lift => "LIFT",
            Self::Gamma => "GAMMA",
            Self::Gain => "GAIN",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Lift => "Shadows",
            Self::Gamma => "Midtones",
            Self::Gain => "Highlights",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorWheel {
    /// Horizontal chroma vector `-100..=100` (-X = Cyan/Teal, +X = Red/Warm).
    pub x: i16,
    /// Vertical chroma vector `-100..=100` (+Y = Yellow/Green, -Y = Blue/Magenta).
    pub y: i16,
    /// Master wheel luminance offset `-50..=50`.
    pub luma: i16,
}

impl ColorWheel {
    pub const ZERO: Self = Self { x: 0, y: 0, luma: 0 };

    pub fn clamp_in_circle(&mut self) {
        self.x = self.x.clamp(-100, 100);
        self.y = self.y.clamp(-100, 100);
        self.luma = self.luma.clamp(-50, 50);
        let r2 = (self.x as i32) * (self.x as i32) + (self.y as i32) * (self.y as i32);
        if r2 > 10_000 {
            let r = isqrt_u32(r2 as u32).max(1) as i32;
            self.x = ((self.x as i32 * 100) / r).clamp(-100, 100) as i16;
            self.y = ((self.y as i32 * 100) / r).clamp(-100, 100) as i16;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimaryParam {
    Exposure = 0,
    Contrast = 1,
    Saturation = 2,
    Temperature = 3,
    Tint = 4,
    Highlights = 5,
    Shadows = 6,
}

impl PrimaryParam {
    pub const ALL: [Self; PRIMARY_COUNT] = [
        Self::Exposure,
        Self::Contrast,
        Self::Saturation,
        Self::Temperature,
        Self::Tint,
        Self::Highlights,
        Self::Shadows,
    ];

    pub const fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Self::Exposure),
            1 => Some(Self::Contrast),
            2 => Some(Self::Saturation),
            3 => Some(Self::Temperature),
            4 => Some(Self::Tint),
            5 => Some(Self::Highlights),
            6 => Some(Self::Shadows),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Exposure => "Exposure",
            Self::Contrast => "Contrast",
            Self::Saturation => "Saturation",
            Self::Temperature => "Temperature",
            Self::Tint => "Tint",
            Self::Highlights => "Highlights",
            Self::Shadows => "Shadows",
        }
    }
}

pub const CURVE_LABELS: [&str; CURVE_POINTS] = ["Black", "Shadow", "Mid", "High", "White"];
pub const CURVE_SHORT: [&str; CURVE_POINTS] = ["Blk", "Shd", "Mid", "Hgh", "Wht"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetId {
    Neutral = 0,
    TealOrange = 1,
    Kodak2383 = 2,
    CyberNeon = 3,
    NordicCool = 4,
    NoirBw = 5,
}

impl PresetId {
    pub const ALL: [Self; PRESET_COUNT] = [
        Self::Neutral,
        Self::TealOrange,
        Self::Kodak2383,
        Self::CyberNeon,
        Self::NordicCool,
        Self::NoirBw,
    ];

    pub const fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Self::Neutral),
            1 => Some(Self::TealOrange),
            2 => Some(Self::Kodak2383),
            3 => Some(Self::CyberNeon),
            4 => Some(Self::NordicCool),
            5 => Some(Self::NoirBw),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Neutral => "Neutral",
            Self::TealOrange => "Teal & Orange",
            Self::Kodak2383 => "Kodak 2383",
            Self::CyberNeon => "Cyber Neon",
            Self::NordicCool => "Nordic Cool",
            Self::NoirBw => "Noir B&W",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::TealOrange => "teal_orange",
            Self::Kodak2383 => "kodak_2383",
            Self::CyberNeon => "cyber_neon",
            Self::NordicCool => "nordic_cool",
            Self::NoirBw => "noir_bw",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s {
            "neutral" => Some(Self::Neutral),
            "teal_orange" => Some(Self::TealOrange),
            "kodak_2383" => Some(Self::Kodak2383),
            "cyber_neon" => Some(Self::CyberNeon),
            "nordic_cool" => Some(Self::NordicCool),
            "noir_bw" => Some(Self::NoirBw),
            _ => None,
        }
    }

    /// Accent color badge `(r, g, b)` for preset card indicators.
    pub const fn badge_rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Neutral => (156, 163, 175),
            Self::TealOrange => (245, 142, 48),
            Self::Kodak2383 => (218, 165, 58),
            Self::CyberNeon => (232, 62, 198),
            Self::NordicCool => (84, 178, 224),
            Self::NoirBw => (220, 224, 230),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradeState {
    pub preset: Option<PresetId>,
    pub lift: ColorWheel,
    pub gamma: ColorWheel,
    pub gain: ColorWheel,
    /// Primary sliders in order of `PrimaryParam::ALL`, each `-100..=100`.
    pub primaries: [i16; PRIMARY_COUNT],
    /// 5-point Tone Curve offsets (`Black`, `Shadow`, `Mid`, `High`, `White`), each `-100..=100`.
    pub curve: [i16; CURVE_POINTS],
}

impl GradeState {
    pub fn neutral() -> Self {
        Self {
            preset: Some(PresetId::Neutral),
            lift: ColorWheel::ZERO,
            gamma: ColorWheel::ZERO,
            gain: ColorWheel::ZERO,
            primaries: [0; PRIMARY_COUNT],
            curve: [0; CURVE_POINTS],
        }
    }

    pub fn from_preset(id: PresetId) -> Self {
        match id {
            PresetId::Neutral => Self::neutral(),
            PresetId::TealOrange => Self {
                preset: Some(PresetId::TealOrange),
                lift: ColorWheel { x: -24, y: -10, luma: -4 },
                gamma: ColorWheel { x: 14, y: 6, luma: 2 },
                gain: ColorWheel { x: 26, y: 12, luma: 6 },
                // Exp, Con, Sat, Temp, Tint, High, Shad
                primaries: [4, 18, 14, 12, -4, -8, 6],
                curve: [-4, -8, 4, 10, -2],
            },
            PresetId::Kodak2383 => Self {
                preset: Some(PresetId::Kodak2383),
                lift: ColorWheel { x: -16, y: 4, luma: -8 },
                gamma: ColorWheel { x: 10, y: 6, luma: 0 },
                gain: ColorWheel { x: 18, y: 16, luma: 4 },
                primaries: [2, 26, 8, 8, -6, -12, -6],
                curve: [6, -12, 2, 14, -6],
            },
            PresetId::CyberNeon => Self {
                preset: Some(PresetId::CyberNeon),
                lift: ColorWheel { x: -14, y: -32, luma: -4 },
                gamma: ColorWheel { x: 20, y: -22, luma: 4 },
                gain: ColorWheel { x: -24, y: 4, luma: 8 },
                primaries: [6, 24, 38, -18, 26, 12, 8],
                curve: [4, -10, 6, 12, 4],
            },
            PresetId::NordicCool => Self {
                preset: Some(PresetId::NordicCool),
                lift: ColorWheel { x: -20, y: -14, luma: 6 },
                gamma: ColorWheel { x: -12, y: -6, luma: 2 },
                gain: ColorWheel { x: -6, y: 4, luma: -4 },
                primaries: [4, 8, -24, -26, -4, -10, 14],
                curve: [10, 4, -2, -6, -4],
            },
            PresetId::NoirBw => Self {
                preset: Some(PresetId::NoirBw),
                lift: ColorWheel { x: 0, y: 0, luma: -12 },
                gamma: ColorWheel { x: 0, y: 0, luma: -4 },
                gain: ColorWheel { x: 0, y: 0, luma: 14 },
                primaries: [4, 42, -100, 14, 0, 16, -18],
                curve: [-8, -16, 4, 18, 6],
            },
        }
    }

    pub fn wheel(&self, id: WheelId) -> ColorWheel {
        match id {
            WheelId::Lift => self.lift,
            WheelId::Gamma => self.gamma,
            WheelId::Gain => self.gain,
        }
    }

    pub fn wheel_mut(&mut self, id: WheelId) -> &mut ColorWheel {
        match id {
            WheelId::Lift => &mut self.lift,
            WheelId::Gamma => &mut self.gamma,
            WheelId::Gain => &mut self.gain,
        }
    }

    #[inline]
    pub fn primary(&self, p: PrimaryParam) -> i16 {
        self.primaries[p as usize]
    }

    #[inline]
    pub fn set_primary(&mut self, p: PrimaryParam, v: i16) {
        self.primaries[p as usize] = v.clamp(-100, 100);
        self.preset = None;
    }

    pub fn preset_label(&self) -> &'static str {
        match self.preset {
            Some(id) => id.name(),
            None => "Custom",
        }
    }

    pub fn clamp_all(&mut self) {
        self.lift.clamp_in_circle();
        self.gamma.clamp_in_circle();
        self.gain.clamp_in_circle();
        for v in &mut self.primaries {
            *v = (*v).clamp(-100, 100);
        }
        for c in &mut self.curve {
            *c = (*c).clamp(-100, 100);
        }
    }
}

/// Pure integer floor square root (`u32`).
#[inline]
pub fn isqrt_u32(n: u32) -> u32 {
    if n < 2 {
        return n;
    }
    let mut x = 1u32 << ((32 - n.leading_zeros()).div_ceil(2));
    loop {
        let nx = (x + n / x) >> 1;
        if nx >= x {
            return x;
        }
        x = nx;
    }
}

// ============================================================================
// Adobe / DaVinci Resolve `.cube` 3D LUT (Pure Integer Q12 Parser & Serializer)
// ============================================================================

/// 3D LUT stored in standard `.cube` **R-fastest** order:
/// `idx(ir, ig, ib) = (ib * size + ig) * size + ir`.
/// Each channel is Q12 fixed-point (`0..=4096` mapping to `0.000000..=1.000000`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CubeLut {
    pub title: String,
    pub size: usize,
    pub domain_min: [i32; 3], // Q12
    pub domain_max: [i32; 3], // Q12
    pub data: Vec<[u16; 3]>,
}

impl CubeLut {
    #[cfg(test)]
    pub fn identity(size: usize, title: &str) -> Self {
        let sz = size.clamp(LUT_MIN_SIZE, LUT_MAX_SIZE);
        let denom = (sz - 1) as i32;
        let mut data = Vec::with_capacity(sz * sz * sz);
        for ib in 0..sz {
            let b12 = ((ib as i32 * Q12 + denom / 2) / denom) as u16;
            for ig in 0..sz {
                let g12 = ((ig as i32 * Q12 + denom / 2) / denom) as u16;
                for ir in 0..sz {
                    let r12 = ((ir as i32 * Q12 + denom / 2) / denom) as u16;
                    data.push([r12, g12, b12]);
                }
            }
        }
        Self {
            title: String::from(title),
            size: sz,
            domain_min: [0, 0, 0],
            domain_max: [Q12, Q12, Q12],
            data,
        }
    }

    #[inline]
    pub fn index(&self, ir: usize, ig: usize, ib: usize) -> usize {
        (ib * self.size + ig) * self.size + ir
    }

    /// Pure integer Q12 trilinear lookup over the 3D LUT (`r12, g12, b12` in `0..=4096`).
    #[inline]
    pub fn sample_trilinear(&self, r12: i32, g12: i32, b12: i32) -> (i32, i32, i32) {
        let sz = self.size;
        if sz < 2 || self.data.len() != sz * sz * sz {
            return (r12.clamp(0, Q12), g12.clamp(0, Q12), b12.clamp(0, Q12));
        }
        let norm = |v: i32, lo: i32, hi: i32| -> i32 {
            let span = hi - lo;
            if span <= 0 {
                return v.clamp(0, Q12);
            }
            if lo == 0 && hi == Q12 {
                return v.clamp(0, Q12);
            }
            (((v - lo) as i64 * Q12 as i64) / span as i64).clamp(0, Q12 as i64) as i32
        };
        let nr = norm(r12, self.domain_min[0], self.domain_max[0]);
        let ng = norm(g12, self.domain_min[1], self.domain_max[1]);
        let nb = norm(b12, self.domain_min[2], self.domain_max[2]);

        let max_i = (sz - 1) as i32;
        let sr = nr * max_i;
        let sg = ng * max_i;
        let sb = nb * max_i;

        let ir0 = (sr >> 12).clamp(0, max_i) as usize;
        let ig0 = (sg >> 12).clamp(0, max_i) as usize;
        let ib0 = (sb >> 12).clamp(0, max_i) as usize;
        let ir1 = (ir0 + 1).min(sz - 1);
        let ig1 = (ig0 + 1).min(sz - 1);
        let ib1 = (ib0 + 1).min(sz - 1);

        let fr = sr - ((ir0 as i32) << 12);
        let fg = sg - ((ig0 as i32) << 12);
        let fb = sb - ((ib0 as i32) << 12);

        let c000 = self.data[self.index(ir0, ig0, ib0)];
        let c100 = self.data[self.index(ir1, ig0, ib0)];
        let c010 = self.data[self.index(ir0, ig1, ib0)];
        let c110 = self.data[self.index(ir1, ig1, ib0)];
        let c001 = self.data[self.index(ir0, ig0, ib1)];
        let c101 = self.data[self.index(ir1, ig0, ib1)];
        let c011 = self.data[self.index(ir0, ig1, ib1)];
        let c111 = self.data[self.index(ir1, ig1, ib1)];

        let lerp = |a: i32, b: i32, t: i32| -> i32 { a + (((b - a) * t + 2048) >> 12) };

        let mut out = [0i32; 3];
        for ch in 0..3 {
            let x00 = lerp(c000[ch] as i32, c100[ch] as i32, fr);
            let x10 = lerp(c010[ch] as i32, c110[ch] as i32, fr);
            let x01 = lerp(c001[ch] as i32, c101[ch] as i32, fr);
            let x11 = lerp(c011[ch] as i32, c111[ch] as i32, fr);

            let y0 = lerp(x00, x10, fg);
            let y1 = lerp(x01, x11, fg);

            out[ch] = lerp(y0, y1, fb).clamp(0, Q12);
        }
        (out[0], out[1], out[2])
    }

    /// Serialize to standard Adobe / DaVinci Resolve `.cube` text using pure integer formatting.
    pub fn to_cube_string(&self) -> String {
        let mut out = String::with_capacity(160 + self.data.len() * 28);
        out.push_str("# Created by FreeModOS ColorGrade (Pure-Integer Q12 LUT)\n");
        let clean_title: String = self
            .title
            .chars()
            .filter(|&c| c != '"' && c != '\n' && c != '\r')
            .collect();
        out.push_str("TITLE \"");
        if clean_title.is_empty() {
            out.push_str("ColorGrade Look");
        } else {
            out.push_str(&clean_title);
        }
        out.push_str("\"\n");
        out.push_str(&format!("LUT_3D_SIZE {}\n", self.size));
        out.push_str("DOMAIN_MIN ");
        push_q12_decimal(&mut out, self.domain_min[0]);
        out.push(' ');
        push_q12_decimal(&mut out, self.domain_min[1]);
        out.push(' ');
        push_q12_decimal(&mut out, self.domain_min[2]);
        out.push('\n');
        out.push_str("DOMAIN_MAX ");
        push_q12_decimal(&mut out, self.domain_max[0]);
        out.push(' ');
        push_q12_decimal(&mut out, self.domain_max[1]);
        out.push(' ');
        push_q12_decimal(&mut out, self.domain_max[2]);
        out.push('\n');

        for &[r, g, b] in &self.data {
            push_q12_decimal(&mut out, r as i32);
            out.push(' ');
            push_q12_decimal(&mut out, g as i32);
            out.push(' ');
            push_q12_decimal(&mut out, b as i32);
            out.push('\n');
        }
        out
    }

    /// Parse an Adobe / DaVinci Resolve `.cube` 3D LUT using 100% integer decimal parsing.
    pub fn parse_cube(text: &str) -> Result<Self, String> {
        let mut title = String::from("Imported LUT");
        let mut size: Option<usize> = None;
        let mut domain_min = [0i32; 3];
        let mut domain_max = [Q12; 3];
        let mut data: Vec<[u16; 3]> = Vec::new();

        for (line_no, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = strip_keyword(line, "TITLE") {
                let t = rest.trim().trim_matches('"');
                if !t.is_empty() {
                    title = String::from(t);
                }
                continue;
            }
            if let Some(rest) = strip_keyword(line, "LUT_3D_SIZE") {
                let n: usize = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| format!("Invalid LUT_3D_SIZE on line {}", line_no + 1))?;
                if !(LUT_MIN_SIZE..=LUT_MAX_SIZE).contains(&n) {
                    return Err(format!(
                        "Unsupported LUT_3D_SIZE {n} (expected {LUT_MIN_SIZE}..={LUT_MAX_SIZE})"
                    ));
                }
                size = Some(n);
                data.reserve(n * n * n);
                continue;
            }
            if strip_keyword(line, "LUT_1D_SIZE").is_some() {
                return Err(String::from("1D .cube LUTs are not supported; expected LUT_3D_SIZE"));
            }
            if let Some(rest) = strip_keyword(line, "DOMAIN_MIN") {
                let vals = parse_three_q12(rest)
                    .ok_or_else(|| format!("Invalid DOMAIN_MIN on line {}", line_no + 1))?;
                domain_min = vals;
                continue;
            }
            if let Some(rest) = strip_keyword(line, "DOMAIN_MAX") {
                let vals = parse_three_q12(rest)
                    .ok_or_else(|| format!("Invalid DOMAIN_MAX on line {}", line_no + 1))?;
                domain_max = vals;
                continue;
            }
            if strip_keyword(line, "LUT_3D_INPUT_RANGE").is_some() {
                continue;
            }

            // Data triplet line: R G B
            let vals = parse_three_q12(line)
                .ok_or_else(|| format!("Malformed .cube triplet on line {}", line_no + 1))?;
            data.push([
                vals[0].clamp(0, Q12) as u16,
                vals[1].clamp(0, Q12) as u16,
                vals[2].clamp(0, Q12) as u16,
            ]);
        }

        let sz = size.ok_or_else(|| String::from("Missing LUT_3D_SIZE header in .cube file"))?;
        let expected = sz * sz * sz;
        if data.len() != expected {
            return Err(format!(
                "Expected {expected} RGB triplets for {sz}x{sz}x{sz} LUT, found {}",
                data.len()
            ));
        }

        Ok(Self {
            title,
            size: sz,
            domain_min,
            domain_max,
            data,
        })
    }
}

fn strip_keyword<'a>(line: &'a str, kw: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(kw)?;
    if rest.is_empty() || rest.starts_with(char::is_whitespace) {
        Some(rest.trim_start())
    } else {
        None
    }
}

/// Format Q12 integer (`0..=4096` or arbitrary signed Q12) as 6-decimal fixed-point string
/// using 100% integer math (`0 -> "0.000000"`, `4096 -> "1.000000"`).
pub fn push_q12_decimal(out: &mut String, val_q12: i32) {
    let neg = val_q12 < 0;
    let abs_v = val_q12.unsigned_abs() as u64;
    let micro = (abs_v * 1_000_000 + 2048) >> 12;
    let whole = micro / 1_000_000;
    let frac = micro % 1_000_000;
    if neg && micro > 0 {
        out.push('-');
    }
    push_u64(out, whole);
    out.push('.');
    let mut div = 100_000u64;
    for _ in 0..6 {
        let d = (frac / div) % 10;
        out.push((b'0' + d as u8) as char);
        div /= 10;
    }
}

fn push_u64(out: &mut String, mut n: u64) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut idx = 0usize;
    while n > 0 {
        buf[idx] = b'0' + (n % 10) as u8;
        n /= 10;
        idx += 1;
    }
    while idx > 0 {
        idx -= 1;
        out.push(buf[idx] as char);
    }
}

/// Parse a decimal token like `"0.501961"`, `"-0.01"`, `".25"`, `"1"`, or `"1.25e-2"`
/// directly into Q12 fixed-point integer (`1.0 == 4096`) with ZERO floating point.
pub fn parse_decimal_to_q12(tok: &str) -> Option<i32> {
    let bytes = tok.trim().as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut i = 0usize;
    let mut neg = false;
    if bytes[i] == b'-' {
        neg = true;
        i += 1;
    } else if bytes[i] == b'+' {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }

    let mut whole: i64 = 0;
    let mut frac: i64 = 0;
    let mut frac_scale: i64 = 1;
    let mut seen_digit = false;

    while i < bytes.len() && bytes[i].is_ascii_digit() {
        seen_digit = true;
        whole = whole.saturating_mul(10).saturating_add((bytes[i] - b'0') as i64);
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            seen_digit = true;
            if frac_scale < 1_000_000_000 {
                frac = frac * 10 + (bytes[i] - b'0') as i64;
                frac_scale *= 10;
            }
            i += 1;
        }
    }
    if !seen_digit {
        return None;
    }

    let mut exp10: i32 = 0;
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        let mut exp_neg = false;
        if i < bytes.len() && bytes[i] == b'-' {
            exp_neg = true;
            i += 1;
        } else if i < bytes.len() && bytes[i] == b'+' {
            i += 1;
        }
        let mut seen_exp = false;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            seen_exp = true;
            exp10 = exp10.saturating_mul(10).saturating_add((bytes[i] - b'0') as i32);
            i += 1;
        }
        if !seen_exp {
            return None;
        }
        if exp_neg {
            exp10 = -exp10;
        }
    }
    if i != bytes.len() {
        return None;
    }

    // Represent value as micro-units (1.0 == 1_000_000) before scaling to Q12.
    let mut scaled: i128 = (whole as i128) * 1_000_000
        + ((frac as i128) * 1_000_000 + (frac_scale as i128) / 2) / (frac_scale as i128);
    if exp10 > 0 {
        for _ in 0..exp10.min(9) {
            scaled = scaled.saturating_mul(10);
        }
    } else if exp10 < 0 {
        for _ in 0..(-exp10).min(12) {
            scaled = (scaled + 5) / 10;
        }
    }
    let q12 = ((scaled * Q12 as i128 + 500_000) / 1_000_000).clamp(0, (Q12 as i128) * 8) as i32;
    Some(if neg { -q12 } else { q12 })
}

fn parse_three_q12(line: &str) -> Option<[i32; 3]> {
    let mut it = line.split_whitespace();
    let r = parse_decimal_to_q12(it.next()?)?;
    let g = parse_decimal_to_q12(it.next()?)?;
    let b = parse_decimal_to_q12(it.next()?)?;
    if it.next().is_some() {
        return None;
    }
    Some([r, g, b])
}

// ============================================================================
// `.grade.json` Project Round-Trip Serialization (Pure no_std + alloc)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradeProjectMeta {
    pub grade: GradeState,
    pub wipe_enabled: bool,
    pub wipe_pct: i32,
    pub bypass: bool,
    pub scope_mode: ScopeMode,
    pub lut_enabled: bool,
}

pub fn serialize_grade_json(meta: &GradeProjectMeta) -> String {
    let g = &meta.grade;
    let preset_str = match g.preset {
        Some(p) => format!("\"{}\"", p.slug()),
        None => String::from("null"),
    };
    format!(
        "{{\n  \"format\": \"colorgrade-v1\",\n  \"preset\": {},\n  \"lift\": [{}, {}, {}],\n  \"gamma\": [{}, {}, {}],\n  \"gain\": [{}, {}, {}],\n  \"primaries\": [{}, {}, {}, {}, {}, {}, {}],\n  \"curve\": [{}, {}, {}, {}, {}],\n  \"wipe_enabled\": {},\n  \"wipe_pct\": {},\n  \"bypass\": {},\n  \"scope_mode\": \"{}\",\n  \"lut_enabled\": {}\n}}\n",
        preset_str,
        g.lift.x,
        g.lift.y,
        g.lift.luma,
        g.gamma.x,
        g.gamma.y,
        g.gamma.luma,
        g.gain.x,
        g.gain.y,
        g.gain.luma,
        g.primaries[0],
        g.primaries[1],
        g.primaries[2],
        g.primaries[3],
        g.primaries[4],
        g.primaries[5],
        g.primaries[6],
        g.curve[0],
        g.curve[1],
        g.curve[2],
        g.curve[3],
        g.curve[4],
        meta.wipe_enabled,
        meta.wipe_pct.clamp(5, 95),
        meta.bypass,
        meta.scope_mode.to_id(),
        meta.lut_enabled,
    )
}

pub fn parse_grade_json(src: &str) -> Result<GradeProjectMeta, String> {
    if !src.contains("\"colorgrade-v1\"") {
        return Err(String::from("Not a valid colorgrade-v1 .grade.json file"));
    }
    let mut grade = GradeState::neutral();
    if let Some(slug) = extract_json_string(src, "preset") {
        grade.preset = PresetId::from_slug(&slug);
    } else {
        grade.preset = None;
    }

    if let Some(arr) = extract_json_i16_array(src, "lift", 3) {
        grade.lift = ColorWheel { x: arr[0], y: arr[1], luma: arr[2] };
    }
    if let Some(arr) = extract_json_i16_array(src, "gamma", 3) {
        grade.gamma = ColorWheel { x: arr[0], y: arr[1], luma: arr[2] };
    }
    if let Some(arr) = extract_json_i16_array(src, "gain", 3) {
        grade.gain = ColorWheel { x: arr[0], y: arr[1], luma: arr[2] };
    }
    if let Some(arr) = extract_json_i16_array(src, "primaries", PRIMARY_COUNT) {
        for i in 0..PRIMARY_COUNT {
            grade.primaries[i] = arr[i];
        }
    }
    if let Some(arr) = extract_json_i16_array(src, "curve", CURVE_POINTS) {
        for i in 0..CURVE_POINTS {
            grade.curve[i] = arr[i];
        }
    }
    grade.clamp_all();

    let wipe_enabled = extract_json_bool(src, "wipe_enabled").unwrap_or(false);
    let wipe_pct = extract_json_i32(src, "wipe_pct").unwrap_or(50).clamp(5, 95);
    let bypass = extract_json_bool(src, "bypass").unwrap_or(false);
    let scope_mode = extract_json_string(src, "scope_mode")
        .map(|s| ScopeMode::from_id(&s))
        .unwrap_or(ScopeMode::Dual);
    let lut_enabled = extract_json_bool(src, "lut_enabled").unwrap_or(false);

    Ok(GradeProjectMeta {
        grade,
        wipe_enabled,
        wipe_pct,
        bypass,
        scope_mode,
        lut_enabled,
    })
}

fn find_json_field<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let pos = src.find(&needle)?;
    let rest = &src[pos + needle.len()..];
    let colon = rest.find(':')?;
    Some(rest[colon + 1..].trim_start())
}

fn extract_json_string(src: &str, key: &str) -> Option<String> {
    let rest = find_json_field(src, key)?;
    let inner = rest.strip_prefix('"')?;
    let end = inner.find('"')?;
    Some(String::from(&inner[..end]))
}

fn extract_json_bool(src: &str, key: &str) -> Option<bool> {
    let rest = find_json_field(src, key)?;
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn extract_json_i32(src: &str, key: &str) -> Option<i32> {
    let rest = find_json_field(src, key)?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '-')
        .unwrap_or(rest.len());
    rest[..end].parse::<i32>().ok()
}

fn extract_json_i16_array(src: &str, key: &str, expected: usize) -> Option<Vec<i16>> {
    let rest = find_json_field(src, key)?;
    let inner = rest.strip_prefix('[')?;
    let close = inner.find(']')?;
    let mut out = Vec::with_capacity(expected);
    for tok in inner[..close].split(',') {
        let v = tok.trim().parse::<i16>().ok()?;
        out.push(v);
    }
    if out.len() == expected {
        Some(out)
    } else {
        None
    }
}
