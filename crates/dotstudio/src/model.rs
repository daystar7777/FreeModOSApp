//! DotStudio Pro — Pure-integer pixel art data model, curated 16-color ramp,
//! `.gpl`/`.pal`/`.hex` palette codecs, and multi-layer / onion-skin compositor.

use alloc::{format, string::String, vec, vec::Vec};
use studio_io::RgbaImage;

pub const LAYER_SHADOW: usize = 0;
pub const LAYER_CHAR: usize = 1;
pub const LAYER_WEAPON: usize = 2;
pub const LAYER_COUNT: usize = 3;

pub const DEFAULT_W: u32 = 32;
pub const DEFAULT_H: u32 = 32;
pub const MAX_CANVAS_DIM: u32 = 64;
pub const PALETTE_SLOTS: usize = 16;
pub const CANVAS_PRESETS: [u32; 4] = [16, 32, 48, 64];

/// Transparent pixel (`0x0000_0000`).
pub const TRANSPARENT: u32 = 0x0000_0000;

/// Studio dark slate backdrop used when flattening transparent pixels into GIF89a.
pub const GIF_BACKDROP_RGBA: u32 = RgbaImage::pack(28, 32, 52, 255);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pencil,
    Eraser,
    FloodFill,
    Eyedropper,
    Line,
    Rect,
    Ellipse,
    Dither,
    Shading,
}

impl Tool {
    pub const ALL: [Tool; 9] = [
        Tool::Pencil,
        Tool::Eraser,
        Tool::FloodFill,
        Tool::Eyedropper,
        Tool::Line,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Dither,
        Tool::Shading,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Tool::Pencil)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let s = name.trim();
        if s.eq_ignore_ascii_case("pencil") || s.eq_ignore_ascii_case("pen") || s.eq_ignore_ascii_case("b") {
            Some(Tool::Pencil)
        } else if s.eq_ignore_ascii_case("eraser") || s.eq_ignore_ascii_case("era") || s.eq_ignore_ascii_case("e") {
            Some(Tool::Eraser)
        } else if s.eq_ignore_ascii_case("fill") || s.eq_ignore_ascii_case("floodfill") || s.eq_ignore_ascii_case("bucket") || s.eq_ignore_ascii_case("g") {
            Some(Tool::FloodFill)
        } else if s.eq_ignore_ascii_case("picker") || s.eq_ignore_ascii_case("eyedropper") || s.eq_ignore_ascii_case("pick") || s.eq_ignore_ascii_case("i") {
            Some(Tool::Eyedropper)
        } else if s.eq_ignore_ascii_case("line") || s.eq_ignore_ascii_case("l") {
            Some(Tool::Line)
        } else if s.eq_ignore_ascii_case("rect") || s.eq_ignore_ascii_case("rectangle") || s.eq_ignore_ascii_case("r") {
            Some(Tool::Rect)
        } else if s.eq_ignore_ascii_case("ellipse") || s.eq_ignore_ascii_case("oval") || s.eq_ignore_ascii_case("circle") || s.eq_ignore_ascii_case("o") {
            Some(Tool::Ellipse)
        } else if s.eq_ignore_ascii_case("dither") || s.eq_ignore_ascii_case("dith") || s.eq_ignore_ascii_case("d") {
            Some(Tool::Dither)
        } else if s.eq_ignore_ascii_case("shade") || s.eq_ignore_ascii_case("shading") || s.eq_ignore_ascii_case("shad") || s.eq_ignore_ascii_case("s") {
            Some(Tool::Shading)
        } else {
            None
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Pencil => "Pencil",
            Tool::Eraser => "Eraser",
            Tool::FloodFill => "Fill",
            Tool::Eyedropper => "Picker",
            Tool::Line => "Line",
            Tool::Rect => "Rect",
            Tool::Ellipse => "Ellipse",
            Tool::Dither => "Dither",
            Tool::Shading => "Shade",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Tool::Pencil => "Pen",
            Tool::Eraser => "Era",
            Tool::FloodFill => "Fill",
            Tool::Eyedropper => "Pick",
            Tool::Line => "Line",
            Tool::Rect => "Rect",
            Tool::Ellipse => "Oval",
            Tool::Dither => "Dith",
            Tool::Shading => "Shad",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Tool::Pencil => "B",
            Tool::Eraser => "E",
            Tool::FloodFill => "G",
            Tool::Eyedropper => "I",
            Tool::Line => "L",
            Tool::Rect => "R",
            Tool::Ellipse => "O",
            Tool::Dither => "D",
            Tool::Shading => "S",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DitherPattern {
    Checker50,
    Bayer25,
    Bayer75,
}

impl DitherPattern {
    pub fn next(self) -> Self {
        match self {
            DitherPattern::Checker50 => DitherPattern::Bayer25,
            DitherPattern::Bayer25 => DitherPattern::Bayer75,
            DitherPattern::Bayer75 => DitherPattern::Checker50,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DitherPattern::Checker50 => "Chk50",
            DitherPattern::Bayer25 => "Bay25",
            DitherPattern::Bayer75 => "Bay75",
        }
    }

    /// Evaluates the ordered 2×2 Bayer / checker mask at integer pixel `(x, y)`.
    /// Bayer 2×2 matrix: `[[0, 2], [3, 1]]`.
    #[inline]
    pub fn hits(self, x: u32, y: u32) -> bool {
        let bx = (x & 1) as usize;
        let by = (y & 1) as usize;
        const BAYER_2X2: [[u8; 2]; 2] = [[0, 2], [3, 1]];
        match self {
            DitherPattern::Checker50 => ((x ^ y) & 1) == 0,
            DitherPattern::Bayer25 => BAYER_2X2[by][bx] == 0,
            DitherPattern::Bayer75 => BAYER_2X2[by][bx] < 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadeMode {
    Lighten,
    Darken,
}

impl ShadeMode {
    pub fn toggle(self) -> Self {
        match self {
            ShadeMode::Lighten => ShadeMode::Darken,
            ShadeMode::Darken => ShadeMode::Lighten,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ShadeMode::Lighten => "Light",
            ShadeMode::Darken => "Dark",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FilePath,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub name: String,
}

impl PaletteColor {
    pub fn new(r: u8, g: u8, b: u8, name: &str) -> Self {
        Self {
            r,
            g,
            b,
            name: String::from(name),
        }
    }

    #[inline]
    pub const fn to_argb(&self) -> u32 {
        RgbaImage::pack(self.r, self.g, self.b, 255)
    }

    pub fn hex_string(&self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// Curated 16-color Pico/Endesga-inspired pixel art ramp.
pub fn default_palette() -> Vec<PaletteColor> {
    vec![
        PaletteColor::new(0x18, 0x14, 0x25, "Deep Ink"),
        PaletteColor::new(0x26, 0x2B, 0x44, "Dark Slate"),
        PaletteColor::new(0x3A, 0x44, 0x66, "Steel Blue"),
        PaletteColor::new(0x5A, 0x69, 0x88, "Cool Silver"),
        PaletteColor::new(0x8B, 0x9B, 0xB4, "Bright Steel"),
        PaletteColor::new(0xC0, 0xCB, 0xDC, "Pale Chrome"),
        PaletteColor::new(0xFF, 0xFF, 0xFF, "Pure White"),
        PaletteColor::new(0xE4, 0x3B, 0x44, "Crimson Cape"),
        PaletteColor::new(0xFE, 0xAE, 0x34, "Sun Gold"),
        PaletteColor::new(0xFE, 0xE7, 0x61, "Lemon Glow"),
        PaletteColor::new(0x63, 0xC7, 0x4D, "Emerald Leaf"),
        PaletteColor::new(0x2C, 0xE8, 0xF5, "Cyan Blade"),
        PaletteColor::new(0x00, 0x95, 0xE9, "Azure Shield"),
        PaletteColor::new(0xB5, 0x50, 0x88, "Royal Plum"),
        PaletteColor::new(0xE8, 0xB7, 0x96, "Warm Peach"),
        PaletteColor::new(0x73, 0x3E, 0x39, "Leather Brown"),
    ]
}

/// Alternate warm retro pixel art ramp for quick palette cycling.
pub fn retro_sunset_palette() -> Vec<PaletteColor> {
    vec![
        PaletteColor::new(0x1A, 0x1C, 0x2C, "Midnight"),
        PaletteColor::new(0x5D, 0x27, 0x5D, "Twilight"),
        PaletteColor::new(0xB1, 0x3E, 0x53, "Berry"),
        PaletteColor::new(0xEF, 0x7D, 0x57, "Coral"),
        PaletteColor::new(0xFF, 0xCD, 0x75, "Marigold"),
        PaletteColor::new(0xA7, 0xF0, 0x70, "Lime"),
        PaletteColor::new(0x38, 0xB7, 0x64, "Forest"),
        PaletteColor::new(0x25, 0x71, 0x79, "Teal"),
        PaletteColor::new(0x29, 0x36, 0x6F, "Indigo"),
        PaletteColor::new(0x3B, 0x5D, 0xC9, "Cobalt"),
        PaletteColor::new(0x41, 0xA6, 0xF6, "Sky"),
        PaletteColor::new(0x73, 0xEF, 0xF7, "Ice"),
        PaletteColor::new(0xF4, 0xF4, 0xF4, "Snow"),
        PaletteColor::new(0x94, 0xB0, 0xC2, "Mist"),
        PaletteColor::new(0x56, 0x6C, 0x86, "Iron"),
        PaletteColor::new(0x33, 0x3C, 0x57, "Charcoal"),
    ]
}

// ============================================================================
// Palette Import & Export: GIMP .gpl, JASC .pal, Lospec .hex
// ============================================================================

/// Export palette in standard GIMP `.gpl` format.
pub fn export_palette_gpl(name: &str, palette: &[PaletteColor]) -> String {
    let mut out = String::new();
    out.push_str("GIMP Palette\n");
    out.push_str(&format!("Name: {name}\n"));
    out.push_str("Columns: 4\n");
    out.push_str("# Exported by DotStudio Pro\n");
    for col in palette {
        out.push_str(&format!(
            "{:3} {:3} {:3}\t{}\n",
            col.r, col.g, col.b, col.name
        ));
    }
    out
}

/// Export palette in JASC-PAL `.pal` format.
pub fn export_palette_jasc_pal(palette: &[PaletteColor]) -> String {
    let mut out = String::new();
    out.push_str("JASC-PAL\n0100\n");
    out.push_str(&format!("{}\n", palette.len()));
    for col in palette {
        out.push_str(&format!("{} {} {}\n", col.r, col.g, col.b));
    }
    out
}

/// Export palette in Lospec `.hex` format (lowercase 6-digit hex per line).
pub fn export_palette_hex(palette: &[PaletteColor]) -> String {
    let mut out = String::new();
    for col in palette {
        out.push_str(&format!("{:02x}{:02x}{:02x}\n", col.r, col.g, col.b));
    }
    out
}

/// Parse GIMP `.gpl` palette text.
pub fn parse_palette_gpl(text: &str) -> Result<Vec<PaletteColor>, String> {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("").trim();
    if !first.starts_with("GIMP Palette") {
        return Err(String::from("Missing 'GIMP Palette' header"));
    }
    let mut colors = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with("Name:")
            || trimmed.starts_with("Columns:")
        {
            continue;
        }
        if let Some(col) = parse_rgb_triplet_line(trimmed, colors.len()) {
            colors.push(col);
            if colors.len() >= 64 {
                break;
            }
        }
    }
    if colors.is_empty() {
        return Err(String::from("No colors found in .gpl palette"));
    }
    Ok(colors)
}

/// Parse JASC-PAL `.pal` palette text.
pub fn parse_palette_jasc_pal(text: &str) -> Result<Vec<PaletteColor>, String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let magic = lines.next().unwrap_or("");
    if magic != "JASC-PAL" {
        return Err(String::from("Missing 'JASC-PAL' header"));
    }
    let _version = lines.next().ok_or_else(|| String::from("Missing JASC-PAL version"))?;
    let _count: usize = lines
        .next()
        .ok_or_else(|| String::from("Missing JASC-PAL count"))?
        .parse()
        .map_err(|_| String::from("Invalid JASC-PAL color count"))?;
    let mut colors = Vec::new();
    for line in lines {
        if let Some(col) = parse_rgb_triplet_line(line, colors.len()) {
            colors.push(col);
            if colors.len() >= 64 {
                break;
            }
        }
    }
    if colors.is_empty() {
        return Err(String::from("No colors found in .pal palette"));
    }
    Ok(colors)
}

/// Parse Lospec `.hex` palette text (one `#RRGGBB` or `RRGGBB` per line).
pub fn parse_palette_hex(text: &str) -> Result<Vec<PaletteColor>, String> {
    let mut colors = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with("//") {
            continue;
        }
        let token = trimmed.split_whitespace().next().unwrap_or("");
        let hex = token.strip_prefix('#').unwrap_or(token);
        if hex.len() == 6 {
            if let Some((r, g, b)) = parse_hex_rgb(hex) {
                let name = format!("#{}", hex.to_ascii_uppercase());
                colors.push(PaletteColor::new(r, g, b, &name));
                if colors.len() >= 64 {
                    break;
                }
            }
        }
    }
    if colors.is_empty() {
        return Err(String::from("No valid hex colors found"));
    }
    Ok(colors)
}

/// Auto-detect and parse `.gpl`, `.pal`, or `.hex` palette content.
pub fn parse_palette_auto(text: &str) -> Result<Vec<PaletteColor>, String> {
    let trimmed = text.trim_start();
    if trimmed.starts_with("GIMP Palette") {
        parse_palette_gpl(text)
    } else if trimmed.starts_with("JASC-PAL") {
        parse_palette_jasc_pal(text)
    } else {
        parse_palette_hex(text)
    }
}

fn parse_rgb_triplet_line(line: &str, idx: usize) -> Option<PaletteColor> {
    let mut parts = line.split_whitespace();
    let r: u8 = parts.next()?.parse::<u16>().ok()?.min(255) as u8;
    let g: u8 = parts.next()?.parse::<u16>().ok()?.min(255) as u8;
    let b: u8 = parts.next()?.parse::<u16>().ok()?.min(255) as u8;
    let mut name = String::new();
    for tok in parts {
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(tok);
    }
    if name.is_empty() {
        name = format!("Color {}", idx + 1);
    }
    Some(PaletteColor { r, g, b, name })
}

pub fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let s = hex.strip_prefix('#').unwrap_or(hex);
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn parse_hex_argb(hex: &str) -> Option<u32> {
    let s = hex.strip_prefix('#').unwrap_or(hex);
    if s.len() == 8 {
        u32::from_str_radix(s, 16).ok()
    } else if s.len() == 6 {
        let (r, g, b) = parse_hex_rgb(s)?;
        Some(RgbaImage::pack(r, g, b, 255))
    } else {
        None
    }
}

// ============================================================================
// Layers, Frames, and Pure-Integer Compositing
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerMeta {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: u8,
}

impl LayerMeta {
    pub fn default_layers() -> [LayerMeta; LAYER_COUNT] {
        [
            LayerMeta {
                name: String::from("Shadow"),
                visible: true,
                locked: false,
                opacity: 255,
            },
            LayerMeta {
                name: String::from("Character"),
                visible: true,
                locked: false,
                opacity: 255,
            },
            LayerMeta {
                name: String::from("Weapon/FX"),
                visible: true,
                locked: false,
                opacity: 255,
            },
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerBuf {
    pub pixels: Vec<u32>,
}

impl LayerBuf {
    pub fn new(w: u32, h: u32) -> Self {
        Self {
            pixels: vec![TRANSPARENT; (w as usize) * (h as usize)],
        }
    }

    #[inline]
    pub fn get(&self, w: u32, h: u32, x: u32, y: u32) -> u32 {
        if x < w && y < h {
            self.pixels[(y as usize) * (w as usize) + (x as usize)]
        } else {
            TRANSPARENT
        }
    }

    #[inline]
    pub fn set(&mut self, w: u32, h: u32, x: u32, y: u32, px: u32) {
        if x < w && y < h {
            self.pixels[(y as usize) * (w as usize) + (x as usize)] = px;
        }
    }

    pub fn non_empty_count(&self) -> usize {
        self.pixels.iter().filter(|&&px| (px >> 24) != 0).count()
    }

    pub fn clear(&mut self) {
        self.pixels.fill(TRANSPARENT);
    }

    pub fn resize(&self, old_w: u32, old_h: u32, new_w: u32, new_h: u32) -> Self {
        let mut next = Self::new(new_w, new_h);
        let copy_w = old_w.min(new_w);
        let copy_h = old_h.min(new_h);
        let src_x = (old_w - copy_w) / 2;
        let src_y = (old_h - copy_h) / 2;
        let dst_x = (new_w - copy_w) / 2;
        let dst_y = (new_h - copy_h) / 2;
        for y in 0..copy_h {
            for x in 0..copy_w {
                let px = self.get(old_w, old_h, src_x + x, src_y + y);
                next.set(new_w, new_h, dst_x + x, dst_y + y, px);
            }
        }
        next
    }

    pub fn flip_horizontal(&mut self, w: u32, h: u32) {
        let wu = w as usize;
        for y in 0..(h as usize) {
            let row = &mut self.pixels[y * wu..(y + 1) * wu];
            row.reverse();
        }
    }

    pub fn flip_vertical(&mut self, w: u32, h: u32) {
        let wu = w as usize;
        let hu = h as usize;
        for y in 0..(hu / 2) {
            let top = y * wu;
            let bot = (hu - 1 - y) * wu;
            for x in 0..wu {
                self.pixels.swap(top + x, bot + x);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteFrame {
    pub duration_ms: u16,
    pub layers: [LayerBuf; LAYER_COUNT],
}

impl SpriteFrame {
    pub fn new(w: u32, h: u32, duration_ms: u16) -> Self {
        Self {
            duration_ms,
            layers: [
                LayerBuf::new(w, h),
                LayerBuf::new(w, h),
                LayerBuf::new(w, h),
            ],
        }
    }

    pub fn resize(&self, old_w: u32, old_h: u32, new_w: u32, new_h: u32) -> Self {
        Self {
            duration_ms: self.duration_ms,
            layers: [
                self.layers[0].resize(old_w, old_h, new_w, new_h),
                self.layers[1].resize(old_w, old_h, new_w, new_h),
                self.layers[2].resize(old_w, old_h, new_w, new_h),
            ],
        }
    }

    pub fn total_opaque_pixels(&self) -> usize {
        self.layers.iter().map(LayerBuf::non_empty_count).sum()
    }
}

/// Pure-integer straight-alpha `src` over `dst` compositing (`0xAARRGGBB`).
#[inline]
pub fn blend_over(dst: u32, src: u32, layer_opacity: u8) -> u32 {
    let (sr, sg, sb, sa0) = RgbaImage::unpack(src);
    if sa0 == 0 || layer_opacity == 0 {
        return dst;
    }
    let sa = if layer_opacity == 255 {
        sa0 as u32
    } else {
        ((sa0 as u32) * (layer_opacity as u32) + 127) / 255
    };
    if sa == 0 {
        return dst;
    }
    let (dr, dg, db, da0) = RgbaImage::unpack(dst);
    let da = da0 as u32;
    if sa == 255 || da == 0 {
        return RgbaImage::pack(sr, sg, sb, sa as u8);
    }
    let inv_sa = 255 - sa;
    let out_a = sa + (da * inv_sa + 127) / 255;
    if out_a == 0 {
        return TRANSPARENT;
    }
    let da_scaled = (da * inv_sa + 127) / 255;
    let out_r = (((sr as u32) * sa + (dr as u32) * da_scaled + out_a / 2) / out_a).min(255) as u8;
    let out_g = (((sg as u32) * sa + (dg as u32) * da_scaled + out_a / 2) / out_a).min(255) as u8;
    let out_b = (((sb as u32) * sa + (db as u32) * da_scaled + out_a / 2) / out_a).min(255) as u8;
    RgbaImage::pack(out_r, out_g, out_b, out_a.min(255) as u8)
}

/// Composite all visible layers of a single frame into a clean RGBA image.
pub fn composite_frame(
    w: u32,
    h: u32,
    frame: &SpriteFrame,
    layers: &[LayerMeta; LAYER_COUNT],
    backdrop: u32,
) -> RgbaImage {
    let mut img = RgbaImage::new(w, h, backdrop).expect("valid canvas size");
    let count = (w as usize) * (h as usize);
    for li in 0..LAYER_COUNT {
        if !layers[li].visible || layers[li].opacity == 0 {
            continue;
        }
        let op = layers[li].opacity;
        let src = &frame.layers[li].pixels;
        for i in 0..count {
            let spx = src[i];
            if (spx >> 24) != 0 {
                img.pixels[i] = blend_over(img.pixels[i], spx, op);
            }
        }
    }
    img
}

/// Composite a frame with optional Onion Skinning (previous frame tinted rose/red,
/// next frame tinted cyan/blue underneath the active frame).
pub fn composite_frame_with_onion(
    w: u32,
    h: u32,
    frames: &[SpriteFrame],
    current: usize,
    layers: &[LayerMeta; LAYER_COUNT],
    onion_skin: bool,
    loop_playback: bool,
) -> RgbaImage {
    let mut out = RgbaImage::new(w, h, TRANSPARENT).expect("valid canvas size");
    if frames.is_empty() || current >= frames.len() {
        return out;
    }
    let count = (w as usize) * (h as usize);

    if onion_skin && frames.len() > 1 {
        let prev_idx = if current > 0 {
            Some(current - 1)
        } else if loop_playback {
            Some(frames.len() - 1)
        } else {
            None
        };
        let next_idx = if current + 1 < frames.len() {
            Some(current + 1)
        } else if loop_playback {
            Some(0)
        } else {
            None
        };

        // Previous frame ghost: warm rose/red tint
        if let Some(pi) = prev_idx {
            let prev_img = composite_frame(w, h, &frames[pi], layers, TRANSPARENT);
            for i in 0..count {
                let (r, g, b, a) = RgbaImage::unpack(prev_img.pixels[i]);
                if a > 0 {
                    let luma = ((r as u32 * 77 + g as u32 * 150 + b as u32 * 29) >> 8) as u8;
                    let tr = luma.saturating_add(110);
                    let tg = luma / 4;
                    let tb = luma / 3;
                    let ta = ((a as u32 * 96) / 255).max(36) as u8;
                    out.pixels[i] = blend_over(out.pixels[i], RgbaImage::pack(tr, tg, tb, ta), 255);
                }
            }
        }

        // Next frame ghost: crisp cyan/blue tint
        if let Some(ni) = next_idx {
            let next_img = composite_frame(w, h, &frames[ni], layers, TRANSPARENT);
            for i in 0..count {
                let (r, g, b, a) = RgbaImage::unpack(next_img.pixels[i]);
                if a > 0 {
                    let luma = ((r as u32 * 77 + g as u32 * 150 + b as u32 * 29) >> 8) as u8;
                    let tr = luma / 4;
                    let tg = luma.saturating_add(70);
                    let tb = luma.saturating_add(115);
                    let ta = ((a as u32 * 96) / 255).max(36) as u8;
                    out.pixels[i] = blend_over(out.pixels[i], RgbaImage::pack(tr, tg, tb, ta), 255);
                }
            }
        }
    }

    // Active frame on top
    let cur_img = composite_frame(w, h, &frames[current], layers, TRANSPARENT);
    for i in 0..count {
        let spx = cur_img.pixels[i];
        if (spx >> 24) != 0 {
            out.pixels[i] = blend_over(out.pixels[i], spx, 255);
        }
    }
    out
}

/// Pure-integer pixel shading (lighten/darken with subtle warm/cool pixel-art shift).
#[inline]
pub fn shade_pixel(px: u32, mode: ShadeMode) -> u32 {
    let (r, g, b, a) = RgbaImage::unpack(px);
    if a == 0 {
        return TRANSPARENT;
    }
    match mode {
        ShadeMode::Lighten => {
            let nr = r.saturating_add(28);
            let ng = g.saturating_add(26);
            let nb = b.saturating_add(20);
            RgbaImage::pack(nr, ng, nb, a)
        }
        ShadeMode::Darken => {
            let nr = r.saturating_sub(28);
            let ng = g.saturating_sub(26);
            let nb = b.saturating_sub(18);
            RgbaImage::pack(nr, ng, nb, a)
        }
    }
}
