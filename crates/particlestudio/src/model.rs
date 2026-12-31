//! ParticleStudio — Data model, 6 curated VFX presets, 6 curated 3-stop color themes,
//! parameter metadata, and pure-integer `.emitter.json` round-trip serializer/parser.

use alloc::{format, string::String, vec::Vec};

use crate::math::fnv1a_mix_u32;

pub const FRAME_COUNT: usize = 24;
/// Startup frame index: `11` = **Frame 12 of 24** (peak visual radiance).
pub const DEFAULT_FRAME: usize = 11;
/// Logical simulation stage resolution (`0..256`).
pub const STAGE_SIM_SIZE: i32 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmitterShape {
    Point = 0,
    Ring = 1,
    Line = 2,
}

impl EmitterShape {
    pub const ALL: [Self; 3] = [Self::Point, Self::Ring, Self::Line];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Point => "Point",
            Self::Ring => "Ring",
            Self::Line => "Line",
        }
    }

    pub const fn as_json(self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::Ring => "ring",
            Self::Line => "line",
        }
    }

    pub fn from_str_id(s: &str) -> Option<Self> {
        match s.trim() {
            "point" | "Point" => Some(Self::Point),
            "ring" | "Ring" => Some(Self::Ring),
            "line" | "Line" => Some(Self::Line),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticleShape {
    SoftGlow = 0,
    Spark = 1,
    Star = 2,
    PixelSquare = 3,
}

impl ParticleShape {
    pub const ALL: [Self; 4] = [Self::SoftGlow, Self::Spark, Self::Star, Self::PixelSquare];

    pub const fn name(self) -> &'static str {
        match self {
            Self::SoftGlow => "Soft Glow",
            Self::Spark => "Spark",
            Self::Star => "Star",
            Self::PixelSquare => "Pixel Square",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::SoftGlow => "Soft Glow",
            Self::Spark => "Spark",
            Self::Star => "Star",
            Self::PixelSquare => "Square",
        }
    }

    pub const fn as_json(self) -> &'static str {
        match self {
            Self::SoftGlow => "soft_glow",
            Self::Spark => "spark",
            Self::Star => "star",
            Self::PixelSquare => "pixel_square",
        }
    }

    pub fn from_str_id(s: &str) -> Option<Self> {
        match s.trim() {
            "soft_glow" | "Soft Glow" | "softglow" => Some(Self::SoftGlow),
            "spark" | "Spark" => Some(Self::Spark),
            "star" | "Star" => Some(Self::Star),
            "pixel_square" | "Pixel Square" | "square" => Some(Self::PixelSquare),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    Additive = 0,
    Alpha = 1,
}

impl BlendMode {
    pub const ALL: [Self; 2] = [Self::Additive, Self::Alpha];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Additive => "Additive",
            Self::Alpha => "Alpha",
        }
    }

    pub const fn as_json(self) -> &'static str {
        match self {
            Self::Additive => "additive",
            Self::Alpha => "alpha",
        }
    }

    pub fn from_str_id(s: &str) -> Option<Self> {
        match s.trim() {
            "additive" | "Additive" => Some(Self::Additive),
            "alpha" | "Alpha" => Some(Self::Alpha),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetId {
    FireEmbers = 0,
    SparkBurst = 1,
    MagicPortal = 2,
    Snowfall = 3,
    RainSplash = 4,
    HealAura = 5,
}

impl PresetId {
    pub const ALL: [Self; 6] = [
        Self::FireEmbers,
        Self::SparkBurst,
        Self::MagicPortal,
        Self::Snowfall,
        Self::RainSplash,
        Self::HealAura,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::FireEmbers => "Fire & Embers",
            Self::SparkBurst => "Spark Burst",
            Self::MagicPortal => "Magic Portal",
            Self::Snowfall => "Snowfall",
            Self::RainSplash => "Rain Splash",
            Self::HealAura => "Heal Aura",
        }
    }

    pub const fn as_json(self) -> &'static str {
        match self {
            Self::FireEmbers => "fire_embers",
            Self::SparkBurst => "spark_burst",
            Self::MagicPortal => "magic_portal",
            Self::Snowfall => "snowfall",
            Self::RainSplash => "rain_splash",
            Self::HealAura => "heal_aura",
        }
    }

    pub fn from_index(idx: usize) -> Option<Self> {
        Self::ALL.get(idx).copied()
    }

    pub fn from_str_id(s: &str) -> Option<Self> {
        match s.trim() {
            "fire_embers" | "Fire & Embers" | "fire" => Some(Self::FireEmbers),
            "spark_burst" | "Spark Burst" | "sparks" => Some(Self::SparkBurst),
            "magic_portal" | "Magic Portal" | "portal" => Some(Self::MagicPortal),
            "snowfall" | "Snowfall" | "snow" => Some(Self::Snowfall),
            "rain_splash" | "Rain Splash" | "rain" => Some(Self::RainSplash),
            "heal_aura" | "Heal Aura" | "heal" => Some(Self::HealAura),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorThemeId {
    Inferno = 0,
    Plasma = 1,
    GoldSpark = 2,
    Emerald = 3,
    Frost = 4,
    Sakura = 5,
}

impl ColorThemeId {
    pub const ALL: [Self; 6] = [
        Self::Inferno,
        Self::Plasma,
        Self::GoldSpark,
        Self::Emerald,
        Self::Frost,
        Self::Sakura,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Inferno => "Inferno",
            Self::Plasma => "Plasma",
            Self::GoldSpark => "Gold",
            Self::Emerald => "Emerald",
            Self::Frost => "Frost",
            Self::Sakura => "Sakura",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Inferno => "Inferno Fire",
            Self::Plasma => "Arcane Plasma",
            Self::GoldSpark => "Gold Spark",
            Self::Emerald => "Emerald Heal",
            Self::Frost => "Winter Frost",
            Self::Sakura => "Sakura Neon",
        }
    }

    /// Return `(birth, mid, death)` RGB color stops for this curated theme.
    pub const fn stops(self) -> ([u8; 3], [u8; 3], [u8; 3]) {
        match self {
            Self::Inferno => ([255, 246, 178], [255, 118, 22], [148, 24, 38]),
            Self::Plasma => ([224, 248, 255], [56, 189, 248], [139, 92, 246]),
            Self::GoldSpark => ([255, 252, 224], [255, 176, 28], [194, 46, 22]),
            Self::Emerald => ([236, 255, 246], [16, 214, 146], [14, 165, 233]),
            Self::Frost => ([246, 252, 255], [168, 222, 252], [86, 128, 174]),
            Self::Sakura => ([255, 240, 246], [251, 113, 152], [147, 51, 234]),
        }
    }

    pub fn from_index(idx: usize) -> Option<Self> {
        Self::ALL.get(idx).copied()
    }

    pub fn from_str_id(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("inferno") || t.eq_ignore_ascii_case("fire") {
            Some(Self::Inferno)
        } else if t.eq_ignore_ascii_case("plasma") || t.eq_ignore_ascii_case("arcane") {
            Some(Self::Plasma)
        } else if t.eq_ignore_ascii_case("gold") || t.eq_ignore_ascii_case("goldspark") {
            Some(Self::GoldSpark)
        } else if t.eq_ignore_ascii_case("emerald") || t.eq_ignore_ascii_case("heal") {
            Some(Self::Emerald)
        } else if t.eq_ignore_ascii_case("frost") || t.eq_ignore_ascii_case("ice") {
            Some(Self::Frost)
        } else if t.eq_ignore_ascii_case("sakura") || t.eq_ignore_ascii_case("neon") {
            Some(Self::Sakura)
        } else {
            t.parse::<usize>().ok().and_then(Self::from_index)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamId {
    SpawnRate = 0,
    Lifetime = 1,
    Speed = 2,
    SpreadDeg = 3,
    DirDeg = 4,
    GravityY = 5,
    Drag = 6,
    SizeStart = 7,
    SizeEnd = 8,
}

impl ParamId {
    pub const ALL: [Self; 9] = [
        Self::SpawnRate,
        Self::Lifetime,
        Self::Speed,
        Self::SpreadDeg,
        Self::DirDeg,
        Self::GravityY,
        Self::Drag,
        Self::SizeStart,
        Self::SizeEnd,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::SpawnRate => "Spawn Rate",
            Self::Lifetime => "Lifetime",
            Self::Speed => "Speed",
            Self::SpreadDeg => "Spread Angle",
            Self::DirDeg => "Direction",
            Self::GravityY => "Gravity Y",
            Self::Drag => "Drag",
            Self::SizeStart => "Size Start",
            Self::SizeEnd => "Size End",
        }
    }

    pub const fn bounds_step(self) -> (i32, i32, i32) {
        match self {
            Self::SpawnRate => (1, 20, 1),
            Self::Lifetime => (4, 36, 2),
            Self::Speed => (10, 160, 8),
            Self::SpreadDeg => (0, 360, 15),
            Self::DirDeg => (0, 359, 15),
            Self::GravityY => (-40, 40, 4),
            Self::Drag => (0, 30, 2),
            Self::SizeStart => (2, 28, 2),
            Self::SizeEnd => (1, 28, 2),
        }
    }

    pub fn format_value(self, v: i32) -> String {
        match self {
            Self::SpawnRate => format!("{v} /f"),
            Self::Lifetime => format!("{v} f"),
            Self::Speed => format!("{v}"),
            Self::SpreadDeg => format!("{v} deg"),
            Self::DirDeg => format!("{v} deg"),
            Self::GravityY => {
                if v > 0 {
                    format!("+{v}")
                } else {
                    format!("{v}")
                }
            }
            Self::Drag => format!("{v}%"),
            Self::SizeStart | Self::SizeEnd => format!("{v} px"),
        }
    }

    pub fn from_index(idx: usize) -> Option<Self> {
        Self::ALL.get(idx).copied()
    }

    pub fn from_str_id(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("spawn") || t.eq_ignore_ascii_case("spawn_rate") {
            Some(Self::SpawnRate)
        } else if t.eq_ignore_ascii_case("life") || t.eq_ignore_ascii_case("lifetime") {
            Some(Self::Lifetime)
        } else if t.eq_ignore_ascii_case("speed") {
            Some(Self::Speed)
        } else if t.eq_ignore_ascii_case("spread") || t.eq_ignore_ascii_case("spread_deg") {
            Some(Self::SpreadDeg)
        } else if t.eq_ignore_ascii_case("dir")
            || t.eq_ignore_ascii_case("dir_deg")
            || t.eq_ignore_ascii_case("direction")
        {
            Some(Self::DirDeg)
        } else if t.eq_ignore_ascii_case("gravity") || t.eq_ignore_ascii_case("gravity_y") {
            Some(Self::GravityY)
        } else if t.eq_ignore_ascii_case("drag") {
            Some(Self::Drag)
        } else if t.eq_ignore_ascii_case("size_start") || t.eq_ignore_ascii_case("start_size") {
            Some(Self::SizeStart)
        } else if t.eq_ignore_ascii_case("size_end") || t.eq_ignore_ascii_case("end_size") {
            Some(Self::SizeEnd)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    ConfigPath,
}

/// Complete deterministic emitter specification (all pure integers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmitterConfig {
    pub spawn_rate: i32,
    pub lifetime: i32,
    pub speed: i32,
    pub spread_deg: i32,
    pub dir_deg: i32,
    pub gravity_y: i32,
    pub drag: i32,
    pub size_start: i32,
    pub size_end: i32,
    pub emitter_shape: EmitterShape,
    pub particle_shape: ParticleShape,
    pub blend_mode: BlendMode,
    pub color_birth: [u8; 3],
    pub color_mid: [u8; 3],
    pub color_death: [u8; 3],
    pub color_theme: ColorThemeId,
    pub origin_x: i32,
    pub origin_y: i32,
    pub seed: u32,
    pub prewarm: bool,
    pub burst_mode: bool,
    pub swirl: i32,
    pub turbulence: i32,
}

impl EmitterConfig {
    pub fn preset(id: PresetId) -> Self {
        match id {
            PresetId::FireEmbers => {
                let (b, m, d) = ColorThemeId::Inferno.stops();
                Self {
                    spawn_rate: 10,
                    lifetime: 22,
                    speed: 44,
                    spread_deg: 46,
                    dir_deg: 270,
                    gravity_y: -14,
                    drag: 3,
                    size_start: 18,
                    size_end: 4,
                    emitter_shape: EmitterShape::Point,
                    particle_shape: ParticleShape::SoftGlow,
                    blend_mode: BlendMode::Additive,
                    color_birth: b,
                    color_mid: m,
                    color_death: d,
                    color_theme: ColorThemeId::Inferno,
                    origin_x: 128,
                    origin_y: 196,
                    seed: 0x5A2C_19F3,
                    prewarm: true,
                    burst_mode: false,
                    swirl: 0,
                    turbulence: 14,
                }
            }
            PresetId::SparkBurst => {
                let (b, m, d) = ColorThemeId::GoldSpark.stops();
                Self {
                    spawn_rate: 16,
                    lifetime: 24,
                    speed: 112,
                    spread_deg: 360,
                    dir_deg: 270,
                    gravity_y: 22,
                    drag: 8,
                    size_start: 12,
                    size_end: 3,
                    emitter_shape: EmitterShape::Point,
                    particle_shape: ParticleShape::Spark,
                    blend_mode: BlendMode::Additive,
                    color_birth: b,
                    color_mid: m,
                    color_death: d,
                    color_theme: ColorThemeId::GoldSpark,
                    origin_x: 128,
                    origin_y: 114,
                    seed: 0x71E9_4B21,
                    prewarm: false,
                    burst_mode: true,
                    swirl: 0,
                    turbulence: 4,
                }
            }
            PresetId::MagicPortal => {
                let (b, m, d) = ColorThemeId::Plasma.stops();
                Self {
                    spawn_rate: 9,
                    lifetime: 24,
                    speed: 34,
                    spread_deg: 30,
                    dir_deg: 0,
                    gravity_y: 0,
                    drag: 4,
                    size_start: 14,
                    size_end: 4,
                    emitter_shape: EmitterShape::Ring,
                    particle_shape: ParticleShape::Star,
                    blend_mode: BlendMode::Additive,
                    color_birth: b,
                    color_mid: m,
                    color_death: d,
                    color_theme: ColorThemeId::Plasma,
                    origin_x: 128,
                    origin_y: 128,
                    seed: 0x9C3A_8E77,
                    prewarm: true,
                    burst_mode: false,
                    swirl: 18,
                    turbulence: 6,
                }
            }
            PresetId::Snowfall => {
                let (b, m, d) = ColorThemeId::Frost.stops();
                Self {
                    spawn_rate: 6,
                    lifetime: 34,
                    speed: 36,
                    spread_deg: 34,
                    dir_deg: 95,
                    gravity_y: 4,
                    drag: 2,
                    size_start: 9,
                    size_end: 5,
                    emitter_shape: EmitterShape::Line,
                    particle_shape: ParticleShape::SoftGlow,
                    blend_mode: BlendMode::Alpha,
                    color_birth: b,
                    color_mid: m,
                    color_death: d,
                    color_theme: ColorThemeId::Frost,
                    origin_x: 128,
                    origin_y: 16,
                    seed: 0x3B8F_21D5,
                    prewarm: true,
                    burst_mode: false,
                    swirl: 0,
                    turbulence: 18,
                }
            }
            PresetId::RainSplash => {
                Self {
                    spawn_rate: 11,
                    lifetime: 18,
                    speed: 132,
                    spread_deg: 12,
                    dir_deg: 104,
                    gravity_y: 26,
                    drag: 0,
                    size_start: 10,
                    size_end: 7,
                    emitter_shape: EmitterShape::Line,
                    particle_shape: ParticleShape::Spark,
                    blend_mode: BlendMode::Alpha,
                    color_birth: [214, 246, 255],
                    color_mid: [92, 184, 242],
                    color_death: [54, 108, 172],
                    color_theme: ColorThemeId::Frost,
                    origin_x: 128,
                    origin_y: 14,
                    seed: 0x4D71_A6B9,
                    prewarm: true,
                    burst_mode: false,
                    swirl: 0,
                    turbulence: 2,
                }
            }
            PresetId::HealAura => {
                let (b, m, d) = ColorThemeId::Emerald.stops();
                Self {
                    spawn_rate: 8,
                    lifetime: 26,
                    speed: 42,
                    spread_deg: 24,
                    dir_deg: 270,
                    gravity_y: -10,
                    drag: 3,
                    size_start: 13,
                    size_end: 5,
                    emitter_shape: EmitterShape::Ring,
                    particle_shape: ParticleShape::Star,
                    blend_mode: BlendMode::Additive,
                    color_birth: b,
                    color_mid: m,
                    color_death: d,
                    color_theme: ColorThemeId::Emerald,
                    origin_x: 128,
                    origin_y: 186,
                    seed: 0x2F94_C513,
                    prewarm: true,
                    burst_mode: false,
                    swirl: 10,
                    turbulence: 6,
                }
            }
        }
    }

    pub fn get_param(&self, p: ParamId) -> i32 {
        match p {
            ParamId::SpawnRate => self.spawn_rate,
            ParamId::Lifetime => self.lifetime,
            ParamId::Speed => self.speed,
            ParamId::SpreadDeg => self.spread_deg,
            ParamId::DirDeg => self.dir_deg,
            ParamId::GravityY => self.gravity_y,
            ParamId::Drag => self.drag,
            ParamId::SizeStart => self.size_start,
            ParamId::SizeEnd => self.size_end,
        }
    }

    pub fn set_param(&mut self, p: ParamId, val: i32) {
        let (mn, mx, _) = p.bounds_step();
        let v = if p == ParamId::DirDeg {
            val.rem_euclid(360)
        } else {
            val.clamp(mn, mx)
        };
        match p {
            ParamId::SpawnRate => self.spawn_rate = v,
            ParamId::Lifetime => self.lifetime = v,
            ParamId::Speed => self.speed = v,
            ParamId::SpreadDeg => self.spread_deg = v,
            ParamId::DirDeg => self.dir_deg = v,
            ParamId::GravityY => self.gravity_y = v,
            ParamId::Drag => self.drag = v,
            ParamId::SizeStart => self.size_start = v,
            ParamId::SizeEnd => self.size_end = v,
        }
    }

    pub fn apply_color_theme(&mut self, theme: ColorThemeId) {
        let (b, m, d) = theme.stops();
        self.color_birth = b;
        self.color_mid = m;
        self.color_death = d;
        self.color_theme = theme;
    }

    /// Deterministic fingerprint of all parameters influencing simulation & rendering.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        fnv1a_mix_u32(&mut h, self.spawn_rate as u32);
        fnv1a_mix_u32(&mut h, self.lifetime as u32);
        fnv1a_mix_u32(&mut h, self.speed as u32);
        fnv1a_mix_u32(&mut h, self.spread_deg as u32);
        fnv1a_mix_u32(&mut h, self.dir_deg as u32);
        fnv1a_mix_u32(&mut h, self.gravity_y as u32);
        fnv1a_mix_u32(&mut h, self.drag as u32);
        fnv1a_mix_u32(&mut h, self.size_start as u32);
        fnv1a_mix_u32(&mut h, self.size_end as u32);
        fnv1a_mix_u32(&mut h, self.emitter_shape as u32);
        fnv1a_mix_u32(&mut h, self.particle_shape as u32);
        fnv1a_mix_u32(&mut h, self.blend_mode as u32);
        fnv1a_mix_u32(
            &mut h,
            ((self.color_birth[0] as u32) << 16)
                | ((self.color_birth[1] as u32) << 8)
                | (self.color_birth[2] as u32),
        );
        fnv1a_mix_u32(
            &mut h,
            ((self.color_mid[0] as u32) << 16)
                | ((self.color_mid[1] as u32) << 8)
                | (self.color_mid[2] as u32),
        );
        fnv1a_mix_u32(
            &mut h,
            ((self.color_death[0] as u32) << 16)
                | ((self.color_death[1] as u32) << 8)
                | (self.color_death[2] as u32),
        );
        fnv1a_mix_u32(&mut h, self.origin_x as u32);
        fnv1a_mix_u32(&mut h, self.origin_y as u32);
        fnv1a_mix_u32(&mut h, self.seed);
        fnv1a_mix_u32(
            &mut h,
            (self.prewarm as u32) | ((self.burst_mode as u32) << 1),
        );
        fnv1a_mix_u32(&mut h, self.swirl as u32);
        fnv1a_mix_u32(&mut h, self.turbulence as u32);
        if h == 0 { 1 } else { h }
    }
}

pub fn format_hex_rgb(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

pub fn parse_hex_rgb(s: &str) -> Option<[u8; 3]> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

/// Serialized engine-ready `.emitter.json` container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmitterJsonDoc {
    pub preset: PresetId,
    pub fps: u8,
    pub loop_playback: bool,
    pub config: EmitterConfig,
}

/// Serialize `EmitterConfig` + timeline metadata to clean, engine-ready JSON.
pub fn to_emitter_json(doc: &EmitterJsonDoc) -> String {
    let c = &doc.config;
    format!(
        "{{\n\
         \x20 \"format\": \"particlestudio-emitter-v1\",\n\
         \x20 \"preset\": \"{}\",\n\
         \x20 \"frames\": {},\n\
         \x20 \"fps\": {},\n\
         \x20 \"loop\": {},\n\
         \x20 \"seed\": {},\n\
         \x20 \"origin_x\": {},\n\
         \x20 \"origin_y\": {},\n\
         \x20 \"spawn_rate\": {},\n\
         \x20 \"lifetime\": {},\n\
         \x20 \"speed\": {},\n\
         \x20 \"spread_deg\": {},\n\
         \x20 \"dir_deg\": {},\n\
         \x20 \"gravity_y\": {},\n\
         \x20 \"drag\": {},\n\
         \x20 \"size_start\": {},\n\
         \x20 \"size_end\": {},\n\
         \x20 \"emitter_shape\": \"{}\",\n\
         \x20 \"particle_shape\": \"{}\",\n\
         \x20 \"blend_mode\": \"{}\",\n\
         \x20 \"color_birth\": \"{}\",\n\
         \x20 \"color_mid\": \"{}\",\n\
         \x20 \"color_death\": \"{}\",\n\
         \x20 \"prewarm\": {},\n\
         \x20 \"burst_mode\": {},\n\
         \x20 \"swirl\": {},\n\
         \x20 \"turbulence\": {}\n\
         }}\n",
        doc.preset.as_json(),
        FRAME_COUNT,
        doc.fps,
        doc.loop_playback,
        c.seed,
        c.origin_x,
        c.origin_y,
        c.spawn_rate,
        c.lifetime,
        c.speed,
        c.spread_deg,
        c.dir_deg,
        c.gravity_y,
        c.drag,
        c.size_start,
        c.size_end,
        c.emitter_shape.as_json(),
        c.particle_shape.as_json(),
        c.blend_mode.as_json(),
        format_hex_rgb(c.color_birth),
        format_hex_rgb(c.color_mid),
        format_hex_rgb(c.color_death),
        c.prewarm,
        c.burst_mode,
        c.swirl,
        c.turbulence,
    )
}

/// Extract the raw value token after `"key":` in flat JSON text.
fn json_field<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut search = src;
    while let Some(pos) = search.find(&needle) {
        let after_key = &search[pos + needle.len()..];
        let trimmed = after_key.trim_start();
        if let Some(after_colon) = trimmed.strip_prefix(':') {
            let v = after_colon.trim_start();
            if let Some(rest) = v.strip_prefix('"') {
                let end = rest.find('"')?;
                return Some(&rest[..end]);
            }
            let end = v
                .find(|ch: char| matches!(ch, ',' | '}' | '\n' | '\r' | ' ' | '\t'))
                .unwrap_or(v.len());
            return Some(&v[..end]);
        }
        search = after_key;
    }
    None
}

/// Parse an engine-ready `.emitter.json` document back into `EmitterJsonDoc`.
pub fn from_emitter_json(text: &str) -> Result<EmitterJsonDoc, String> {
    if !text.contains('{') || !text.contains('}') {
        return Err(String::from("Invalid JSON emitter file"));
    }
    let preset = json_field(text, "preset")
        .and_then(PresetId::from_str_id)
        .unwrap_or(PresetId::FireEmbers);
    let mut cfg = EmitterConfig::preset(preset);

    let parse_i32 = |k: &str| -> Option<i32> { json_field(text, k)?.parse::<i32>().ok() };
    let parse_u32 = |k: &str| -> Option<u32> { json_field(text, k)?.parse::<u32>().ok() };
    let parse_bool = |k: &str| -> Option<bool> {
        match json_field(text, k)? {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    };

    if let Some(v) = parse_u32("seed") {
        cfg.seed = if v == 0 { 1 } else { v };
    }
    if let Some(v) = parse_i32("origin_x") {
        cfg.origin_x = v.clamp(0, STAGE_SIM_SIZE - 1);
    }
    if let Some(v) = parse_i32("origin_y") {
        cfg.origin_y = v.clamp(0, STAGE_SIM_SIZE - 1);
    }
    if let Some(v) = parse_i32("spawn_rate") {
        cfg.set_param(ParamId::SpawnRate, v);
    }
    if let Some(v) = parse_i32("lifetime") {
        cfg.set_param(ParamId::Lifetime, v);
    }
    if let Some(v) = parse_i32("speed") {
        cfg.set_param(ParamId::Speed, v);
    }
    if let Some(v) = parse_i32("spread_deg") {
        cfg.set_param(ParamId::SpreadDeg, v);
    }
    if let Some(v) = parse_i32("dir_deg") {
        cfg.set_param(ParamId::DirDeg, v);
    }
    if let Some(v) = parse_i32("gravity_y") {
        cfg.set_param(ParamId::GravityY, v);
    }
    if let Some(v) = parse_i32("drag") {
        cfg.set_param(ParamId::Drag, v);
    }
    if let Some(v) = parse_i32("size_start") {
        cfg.set_param(ParamId::SizeStart, v);
    }
    if let Some(v) = parse_i32("size_end") {
        cfg.set_param(ParamId::SizeEnd, v);
    }
    if let Some(s) = json_field(text, "emitter_shape").and_then(EmitterShape::from_str_id) {
        cfg.emitter_shape = s;
    }
    if let Some(s) = json_field(text, "particle_shape").and_then(ParticleShape::from_str_id) {
        cfg.particle_shape = s;
    }
    if let Some(s) = json_field(text, "blend_mode").and_then(BlendMode::from_str_id) {
        cfg.blend_mode = s;
    }
    if let Some(c) = json_field(text, "color_birth").and_then(parse_hex_rgb) {
        cfg.color_birth = c;
    }
    if let Some(c) = json_field(text, "color_mid").and_then(parse_hex_rgb) {
        cfg.color_mid = c;
    }
    if let Some(c) = json_field(text, "color_death").and_then(parse_hex_rgb) {
        cfg.color_death = c;
    }
    if let Some(v) = parse_bool("prewarm") {
        cfg.prewarm = v;
    }
    if let Some(v) = parse_bool("burst_mode") {
        cfg.burst_mode = v;
    }
    if let Some(v) = parse_i32("swirl") {
        cfg.swirl = v.clamp(-40, 40);
    }
    if let Some(v) = parse_i32("turbulence") {
        cfg.turbulence = v.clamp(0, 40);
    }

    // Match known theme if colors coincide
    for theme in ColorThemeId::ALL {
        let (b, m, d) = theme.stops();
        if cfg.color_birth == b && cfg.color_mid == m && cfg.color_death == d {
            cfg.color_theme = theme;
            break;
        }
    }

    let fps = match parse_i32("fps") {
        Some(12) => 12,
        _ => 24,
    };
    let loop_playback = parse_bool("loop").unwrap_or(true);

    // Ensure at least one recognized emitter field existed so corrupt text is rejected
    let recognized_keys: Vec<&str> = ["spawn_rate", "lifetime", "speed", "preset", "format"]
        .into_iter()
        .filter(|k| json_field(text, k).is_some())
        .collect();
    if recognized_keys.is_empty() {
        return Err(String::from("Missing emitter fields in JSON"));
    }

    Ok(EmitterJsonDoc {
        preset,
        fps,
        loop_playback,
        config: cfg,
    })
}
