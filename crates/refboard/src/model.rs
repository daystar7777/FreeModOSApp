//! RefBoard — Core pure-integer data structures, palette formats (`.gpl`/`.hex`),
//! BT.709 integer grayscale conversion, and tiny 5x7 bitmap font for PNG export.

use alloc::{format, string::String, vec::Vec};
use studio_io::RgbaImage;

pub const BOARD_TITLE_DEFAULT: &str = "Sci-Fi Character & Lighting Board";
pub const DEFAULT_BOARD_PATH: &str = "/home/moodboard.refboard.json";
pub const DEFAULT_PNG_EXPORT_PATH: &str = "/home/moodboard.png";
pub const DEFAULT_GPL_EXPORT_PATH: &str = "/home/moodboard.gpl";
pub const DEFAULT_HEX_EXPORT_PATH: &str = "/home/moodboard.hex";

pub const PALETTE_SLOTS: usize = 8;
pub const CARD_HEADER_H: i32 = 18;
pub const MIN_CARD_SCALE: i32 = 50;
pub const MAX_CARD_SCALE: i32 = 250;
pub const CARD_SCALE_STEP: i32 = 15;
pub const ZOOM_STEPS: [i32; 5] = [50, 75, 100, 125, 150];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Eyedropper,
}

impl Tool {
    pub const fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Eyedropper => "Eyedropper",
        }
    }

    pub const fn shortcut(self) -> &'static str {
        match self {
            Tool::Select => "Esc",
            Tool::Eyedropper => "I",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    NoteText,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudyPreset {
    RimLightingSphere,
    SunsetSkyPalette,
    MechSilhouette,
    MaterialRoughness,
    ColorWheelHarmony,
    NeonAlleyMood,
    ValueScaleSteps,
    SubsurfaceOrb,
}

impl StudyPreset {
    pub const ALL: [StudyPreset; 8] = [
        StudyPreset::RimLightingSphere,
        StudyPreset::SunsetSkyPalette,
        StudyPreset::MechSilhouette,
        StudyPreset::MaterialRoughness,
        StudyPreset::ColorWheelHarmony,
        StudyPreset::NeonAlleyMood,
        StudyPreset::ValueScaleSteps,
        StudyPreset::SubsurfaceOrb,
    ];

    pub const fn id_str(self) -> &'static str {
        match self {
            StudyPreset::RimLightingSphere => "rim_lighting_sphere",
            StudyPreset::SunsetSkyPalette => "sunset_sky_palette",
            StudyPreset::MechSilhouette => "mech_silhouette",
            StudyPreset::MaterialRoughness => "material_roughness",
            StudyPreset::ColorWheelHarmony => "color_wheel_harmony",
            StudyPreset::NeonAlleyMood => "neon_alley_mood",
            StudyPreset::ValueScaleSteps => "value_scale_steps",
            StudyPreset::SubsurfaceOrb => "subsurface_orb",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s {
            "rim_lighting_sphere" => Some(StudyPreset::RimLightingSphere),
            "sunset_sky_palette" => Some(StudyPreset::SunsetSkyPalette),
            "mech_silhouette" => Some(StudyPreset::MechSilhouette),
            "material_roughness" => Some(StudyPreset::MaterialRoughness),
            "color_wheel_harmony" => Some(StudyPreset::ColorWheelHarmony),
            "neon_alley_mood" => Some(StudyPreset::NeonAlleyMood),
            "value_scale_steps" => Some(StudyPreset::ValueScaleSteps),
            "subsurface_orb" => Some(StudyPreset::SubsurfaceOrb),
            _ => None,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            StudyPreset::RimLightingSphere => "Rim Lighting Sphere",
            StudyPreset::SunsetSkyPalette => "Sunset Sky Palette",
            StudyPreset::MechSilhouette => "Mech Silhouette",
            StudyPreset::MaterialRoughness => "Material Roughness",
            StudyPreset::ColorWheelHarmony => "Color Wheel Harmony",
            StudyPreset::NeonAlleyMood => "Neon Alley Mood",
            StudyPreset::ValueScaleSteps => "Value Scale Steps",
            StudyPreset::SubsurfaceOrb => "Subsurface Orb",
        }
    }

    pub const fn dimensions(self) -> (u32, u32) {
        match self {
            StudyPreset::RimLightingSphere => (184, 150),
            StudyPreset::SunsetSkyPalette => (196, 126),
            StudyPreset::MechSilhouette => (152, 176),
            StudyPreset::MaterialRoughness => (184, 136),
            StudyPreset::ColorWheelHarmony => (160, 160),
            StudyPreset::NeonAlleyMood => (188, 132),
            StudyPreset::ValueScaleSteps => (192, 120),
            StudyPreset::SubsurfaceOrb => (164, 152),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteTone {
    Amber,
    Mint,
    Sky,
    Rose,
}

impl NoteTone {
    pub const ALL: [NoteTone; 4] = [NoteTone::Amber, NoteTone::Mint, NoteTone::Sky, NoteTone::Rose];

    pub const fn id_str(self) -> &'static str {
        match self {
            NoteTone::Amber => "amber",
            NoteTone::Mint => "mint",
            NoteTone::Sky => "sky",
            NoteTone::Rose => "rose",
        }
    }

    pub fn from_id_str(s: &str) -> Self {
        match s {
            "mint" => NoteTone::Mint,
            "sky" => NoteTone::Sky,
            "rose" => NoteTone::Rose,
            _ => NoteTone::Amber,
        }
    }

    /// `(body_rgb, header_rgb, fold_rgb, ink_rgb)`
    pub const fn colors(self) -> (u32, u32, u32, u32) {
        match self {
            NoteTone::Amber => (0xF6D97A, 0xE2BC4F, 0xC99F2F, 0x221C10),
            NoteTone::Mint => (0xB4ECC8, 0x8BD7A8, 0x6BB989, 0x13261B),
            NoteTone::Sky => (0xB7DDF8, 0x8DC2EC, 0x6AA3D1, 0x12202E),
            NoteTone::Rose => (0xF7C1CE, 0xE698AC, 0xCA768B, 0x2B131B),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardKind {
    Study {
        preset: StudyPreset,
        image_id: usize,
    },
    Image {
        source_path: String,
        image_id: usize,
    },
    StickyNote {
        text: String,
        tone: NoteTone,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefCard {
    pub id: u32,
    pub title: String,
    pub kind: CardKind,
    /// World-space top-left X coordinate.
    pub x: i32,
    /// World-space top-left Y coordinate.
    pub y: i32,
    /// Base body width at 100% scale (px).
    pub base_w: i32,
    /// Base body height at 100% scale (px, excluding header strip).
    pub base_h: i32,
    /// Uniform integer scale percent (`50..=250`).
    pub scale_pct: i32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub grayscale: bool,
    pub locked: bool,
    pub z_order: u32,
}

impl RefCard {
    #[cfg(test)]
    pub fn image_id(&self) -> Option<usize> {
        match &self.kind {
            CardKind::Study { image_id, .. } | CardKind::Image { image_id, .. } => Some(*image_id),
            CardKind::StickyNote { .. } => None,
        }
    }

    pub fn is_note(&self) -> bool {
        matches!(self.kind, CardKind::StickyNote { .. })
    }

    pub fn note_text(&self) -> Option<&str> {
        match &self.kind {
            CardKind::StickyNote { text, .. } => Some(text.as_str()),
            _ => None,
        }
    }

    /// World-space body width (scaled).
    pub fn world_w(&self) -> i32 {
        ((self.base_w * self.scale_pct + 50) / 100).max(48)
    }

    /// World-space body height (scaled, excluding header strip).
    pub fn world_body_h(&self) -> i32 {
        ((self.base_h * self.scale_pct + 50) / 100).max(40)
    }

    /// Total world-space card height including the `CARD_HEADER_H` strip.
    pub fn world_total_h(&self) -> i32 {
        CARD_HEADER_H + self.world_body_h()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwatchColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub name: String,
}

impl SwatchColor {
    pub fn new(r: u8, g: u8, b: u8, name: impl Into<String>) -> Self {
        Self {
            r,
            g,
            b,
            name: name.into(),
        }
    }

    #[cfg(test)]
    pub fn to_rgb_u32(&self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    pub fn to_argb(&self) -> u32 {
        RgbaImage::pack(self.r, self.g, self.b, 255)
    }

    pub fn hex_upper(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn luma_u8(&self) -> u8 {
        rgb_to_luma(self.r, self.g, self.b)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardSnapshot {
    pub cards: Vec<RefCard>,
    pub selected_id: Option<u32>,
    pub palette: [SwatchColor; PALETTE_SLOTS],
    pub active_swatch: usize,
    pub global_grayscale: bool,
    pub pan_x: i32,
    pub pan_y: i32,
    pub zoom_pct: i32,
    pub next_card_id: u32,
    pub next_z: u32,
}

/// Pure-integer perceptual BT.709 luminance: `(54*R + 183*G + 19*B + 128) >> 8`.
#[inline]
pub const fn rgb_to_luma(r: u8, g: u8, b: u8) -> u8 {
    ((54u32 * r as u32 + 183u32 * g as u32 + 19u32 * b as u32 + 128) >> 8) as u8
}

/// Apply grayscale conversion to a `0xAARRGGBB` pixel while preserving alpha.
#[inline]
pub const fn argb_to_grayscale(px: u32) -> u32 {
    let (r, g, b, a) = RgbaImage::unpack(px);
    let y = rgb_to_luma(r, g, b);
    RgbaImage::pack(y, y, y, a)
}

/// Pure-integer `0x00RRGGBB` to grayscale `0x00YYYYYY`.
#[inline]
pub const fn xrgb_to_grayscale(rgb: u32) -> u32 {
    let r = ((rgb >> 16) & 0xFF) as u8;
    let g = ((rgb >> 8) & 0xFF) as u8;
    let b = (rgb & 0xFF) as u8;
    let y = rgb_to_luma(r, g, b) as u32;
    (y << 16) | (y << 8) | y
}

/// Sample a card's image pixel at normalized body coordinates `(bx, by)` in
/// `0..body_w` x `0..body_h`, applying `flip_h`, `flip_v`, and optional grayscale.
pub fn sample_card_image_pixel(
    img: &RgbaImage,
    bx: i32,
    by: i32,
    body_w: i32,
    body_h: i32,
    flip_h: bool,
    flip_v: bool,
    grayscale: bool,
) -> u32 {
    if img.width == 0 || img.height == 0 || body_w <= 0 || body_h <= 0 {
        return RgbaImage::pack(30, 32, 40, 255);
    }
    let cx = bx.clamp(0, body_w - 1) as u64;
    let cy = by.clamp(0, body_h - 1) as u64;
    let mut sx = ((cx * img.width as u64) / body_w as u64) as u32;
    let mut sy = ((cy * img.height as u64) / body_h as u64) as u32;
    if sx >= img.width {
        sx = img.width - 1;
    }
    if sy >= img.height {
        sy = img.height - 1;
    }
    if flip_h {
        sx = img.width - 1 - sx;
    }
    if flip_v {
        sy = img.height - 1 - sy;
    }
    let px = img.get(sx, sy);
    if grayscale {
        argb_to_grayscale(px)
    } else {
        px
    }
}

/// Integer square root (`floor(sqrt(n))`), pure integer Newton iteration.
pub const fn isqrt_u64(n: u64) -> u32 {
    if n == 0 {
        return 0;
    }
    let mut x = 1u64 << ((64 - n.leading_zeros()).div_ceil(2));
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x as u32;
        }
        x = next;
    }
}

/// Pure-integer linear interpolation `a + (b - a) * t / max_t`.
#[inline]
pub const fn lerp_u8(a: u8, b: u8, t: i32, max_t: i32) -> u8 {
    if max_t <= 0 {
        return a;
    }
    let tc = if t < 0 {
        0
    } else if t > max_t {
        max_t
    } else {
        t
    };
    let v = a as i32 + ((b as i32 - a as i32) * tc + max_t / 2) / max_t;
    if v < 0 {
        0
    } else if v > 255 {
        255
    } else {
        v as u8
    }
}

#[inline]
pub const fn lerp_rgb(c0: (u8, u8, u8), c1: (u8, u8, u8), t: i32, max_t: i32) -> (u8, u8, u8) {
    (
        lerp_u8(c0.0, c1.0, t, max_t),
        lerp_u8(c0.1, c1.1, t, max_t),
        lerp_u8(c0.2, c1.2, t, max_t),
    )
}

// ============================================================================
// Standard Artist Palette Interop: GIMP `.gpl` and Lospec/Krita `.hex`
// ============================================================================

/// Export palette in standard GIMP `.gpl` format (importable by GIMP, Krita, DotStudio, InkStudio).
pub fn export_palette_gpl(board_name: &str, palette: &[SwatchColor]) -> String {
    let mut out = String::new();
    out.push_str("GIMP Palette\n");
    out.push_str(&format!("Name: RefBoard - {board_name}\n"));
    out.push_str("Columns: 8\n");
    out.push_str("# Exported by RefBoard (FreeModOS)\n");
    for col in palette {
        out.push_str(&format!(
            "{:3} {:3} {:3}\t{}\n",
            col.r, col.g, col.b, col.name
        ));
    }
    out
}

/// Export palette in Lospec/Krita/DotStudio `.hex` format (6-digit lowercase hex per line).
pub fn export_palette_hex(palette: &[SwatchColor]) -> String {
    let mut out = String::new();
    for col in palette {
        out.push_str(&format!("{:02x}{:02x}{:02x}\n", col.r, col.g, col.b));
    }
    out
}

/// Parse GIMP `.gpl` palette text back into `SwatchColor` entries.
pub fn parse_palette_gpl(text: &str) -> Result<Vec<SwatchColor>, String> {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("").trim();
    if !first.starts_with("GIMP Palette") {
        return Err(String::from("Missing 'GIMP Palette' header"));
    }
    let mut out = Vec::new();
    for line in lines {
        let t = line.trim();
        if t.is_empty()
            || t.starts_with('#')
            || t.starts_with("Name:")
            || t.starts_with("Columns:")
        {
            continue;
        }
        let mut parts = t.split_whitespace();
        let (Some(rs), Some(gs), Some(bs)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(r), Ok(g), Ok(b)) = (rs.parse::<u8>(), gs.parse::<u8>(), bs.parse::<u8>()) else {
            continue;
        };
        let rest: Vec<&str> = parts.collect();
        let name = if rest.is_empty() {
            format!("Color {}", out.len() + 1)
        } else {
            rest.join(" ")
        };
        out.push(SwatchColor::new(r, g, b, name));
    }
    if out.is_empty() {
        return Err(String::from("No colors found in .gpl file"));
    }
    Ok(out)
}

/// Parse `.hex` palette text (`RRGGBB` or `#RRGGBB`, upper or lowercase).
pub fn parse_palette_hex(text: &str) -> Result<Vec<SwatchColor>, String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with(';') || t.starts_with("//") {
            continue;
        }
        let clean = t.strip_prefix('#').unwrap_or(t);
        if clean.len() < 6 {
            continue;
        }
        if let Some((r, g, b)) = parse_hex_rgb(&clean[..6]) {
            let idx = out.len() + 1;
            out.push(SwatchColor::new(r, g, b, format!("Slot {idx}")));
        }
    }
    if out.is_empty() {
        return Err(String::from("No colors found in .hex file"));
    }
    Ok(out)
}

pub fn parse_hex_rgb(hex6: &str) -> Option<(u8, u8, u8)> {
    let s = hex6.strip_prefix('#').unwrap_or(hex6);
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn default_fallback_palette() -> [SwatchColor; PALETTE_SLOTS] {
    [
        SwatchColor::new(0x16, 0x1B, 0x2B, "Shadow Deep"),
        SwatchColor::new(0x3B, 0x4C, 0x8C, "Fill Indigo"),
        SwatchColor::new(0x6D, 0x2E, 0x6F, "Dusk Plum"),
        SwatchColor::new(0xD9, 0x4E, 0x5A, "Coral Glow"),
        SwatchColor::new(0xF4, 0x8C, 0x42, "Warm Amber"),
        SwatchColor::new(0xFF, 0xD7, 0x76, "Key 4200K"),
        SwatchColor::new(0x2C, 0xE8, 0xF5, "Rim Cyan"),
        SwatchColor::new(0xE8, 0xF0, 0xF8, "Spec White"),
    ]
}

// ============================================================================
// Minimal 5x7 ASCII Bitmap Font (used for flattened PNG export of titles & notes)
// ============================================================================

/// Returns 7 rows of 5-bit glyph bitmaps (MSB = left pixel bit 4) for printable ASCII.
pub fn glyph_5x7(ch: char) -> [u8; 7] {
    let c = match ch {
        'a'..='z' => ch.to_ascii_uppercase(),
        other => other,
    };
    match c {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        ':' => [0x00, 0x04, 0x00, 0x00, 0x04, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '#' => [0x0A, 0x1F, 0x0A, 0x0A, 0x1F, 0x0A, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        '?' => [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '"' => [0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00],
        ' ' => [0x00; 7],
        _ => [0x00, 0x0E, 0x0A, 0x0E, 0x00, 0x00, 0x00],
    }
}

/// Draw crisp 5x7 ASCII text directly onto an `RgbaImage` (pure integer, clipped).
pub fn draw_bitmap_text(
    img: &mut RgbaImage,
    x0: i32,
    y0: i32,
    text: &str,
    argb: u32,
    max_x: i32,
) {
    let mut cx = x0;
    for ch in text.chars() {
        if cx + 5 > max_x {
            break;
        }
        let g = glyph_5x7(ch);
        for (ry, row_bits) in g.iter().enumerate() {
            let py = y0 + ry as i32;
            if py < 0 || py >= img.height as i32 {
                continue;
            }
            for rx in 0..5 {
                if (row_bits & (1 << (4 - rx))) != 0 {
                    let px = cx + rx;
                    if px >= 0 && px < img.width as i32 {
                        img.set(px as u32, py as u32, argb);
                    }
                }
            }
        }
        cx += 6;
    }
}
