//! Core data model, 16-color icon palette, platform masks, backdrop presets,
//! integer math helpers, and heap-backed 64x64 RGBA pixel canvas for IconStudio Pro.

use alloc::{vec, vec::Vec};
use studio_io::RgbaImage;

pub const CANVAS_SIZE: u32 = 64;
pub const CANVAS_PIXELS: usize = (CANVAS_SIZE as usize) * (CANVAS_SIZE as usize);
pub const MAX_UNDO: usize = 24;
pub const PALETTE_COUNT: usize = 16;

/// All 7 live preview and export icon resolutions.
pub const PREVIEW_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// Windows `.ico` multi-resolution embedded PNG sizes.
pub const ICO_SIZES: [u32; 5] = [16, 24, 32, 48, 256];

/// macOS `.icns` chunk tags and corresponding pixel sizes.
pub const ICNS_SPECS: [(&[u8; 4], u32); 5] = [
    (b"icp4", 16),
    (b"icp5", 32),
    (b"icp6", 64),
    (b"ic07", 128),
    (b"ic08", 256),
];

/// Curated 16-color icon design palette `(name, 0xRRGGBB)`.
pub const PALETTE: [(&str, u32); PALETTE_COUNT] = [
    ("Pure White", 0xFFFFFF),
    ("Ice Silver", 0xCBD5E1),
    ("Deep Slate", 0x1E293B),
    ("Jet Black", 0x090D16),
    ("Coral Red", 0xF43F5E),
    ("Sunset Orange", 0xFB923C),
    ("Amber Gold", 0xFACC15),
    ("Emerald", 0x10B981),
    ("Mint Teal", 0x14B8A6),
    ("Sky Cyan", 0x38BDF8),
    ("Cobalt Blue", 0x3B82F6),
    ("Royal Indigo", 0x6366F1),
    ("Electric Violet", 0x8B5CF6),
    ("Hot Magenta", 0xEC4899),
    ("Warm Cream", 0xFEF3C7),
    ("Lime Neon", 0x84CC16),
];

/// Curated backdrop gradient themes `(name, primary_rgb, secondary_rgb)`.
pub const BACKDROP_THEMES: [(&str, u32, u32); 6] = [
    ("Indigo Cyan", 0x312E81, 0x0EA5E9),
    ("Violet Rose", 0x4C1D95, 0xEC4899),
    ("Emerald Teal", 0x064E3B, 0x14B8A6),
    ("Sunset Ember", 0x991B1B, 0xF59E0B),
    ("Obsidian Gold", 0x0F172A, 0x475569),
    ("Cobalt Sky", 0x1D4ED8, 0x38BDF8),
];

#[inline]
pub fn palette_rgba(idx: usize) -> u32 {
    let rgb = PALETTE[idx % PALETTE_COUNT].1;
    rgba_from_rgb(rgb, 255)
}

#[inline]
pub fn palette_rgb(idx: usize) -> u32 {
    PALETTE[idx % PALETTE_COUNT].1
}

#[inline]
pub fn palette_name(idx: usize) -> &'static str {
    PALETTE[idx % PALETTE_COUNT].0
}

#[inline]
pub const fn rgba_from_rgb(rgb: u32, a: u8) -> u32 {
    RgbaImage::pack(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
        a,
    )
}

#[inline]
pub const fn rgb_components(rgb: u32) -> (u8, u8, u8) {
    (
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
    )
}

#[inline]
pub const fn rgb_from_components(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Linearly interpolate two 8-bit channels by `t` in `0..=255` (integer-only).
#[inline]
pub const fn lerp_u8(a: u8, b: u8, t: u32) -> u8 {
    let tt = if t > 255 { 255 } else { t };
    let inv = 255 - tt;
    (((a as u32) * inv + (b as u32) * tt + 127) / 255) as u8
}

/// Linearly interpolate two `0xRRGGBB` colors by `t` in `0..=255`.
#[inline]
pub const fn lerp_rgb(c0: u32, c1: u32, t: u32) -> (u8, u8, u8) {
    let (r0, g0, b0) = rgb_components(c0);
    let (r1, g1, b1) = rgb_components(c1);
    (lerp_u8(r0, r1, t), lerp_u8(g0, g1, t), lerp_u8(b0, b1, t))
}

/// Lighten an `0xRRGGBB` color toward white by `amount` in `0..=255`.
#[inline]
pub const fn tint_rgb(rgb: u32, amount: u32) -> u32 {
    let (r, g, b) = lerp_rgb(rgb, 0xFFFFFF, amount);
    rgb_from_components(r, g, b)
}

/// Darken an `0xRRGGBB` color toward deep navy/black by `amount` in `0..=255`.
#[inline]
pub const fn shade_rgb(rgb: u32, amount: u32) -> u32 {
    let (r, g, b) = lerp_rgb(rgb, 0x090D16, amount);
    rgb_from_components(r, g, b)
}

/// Exact integer square root `floor(sqrt(n))`.
pub const fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = 1u64 << ((64 - n.leading_zeros() + 1) / 2);
    loop {
        let next = (x + n / x) / 2;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Straight-alpha Porter-Duff `src` over `dst` (`0xAARRGGBB`), integer-only.
#[inline]
pub const fn blend_over(dst: u32, src: u32) -> u32 {
    let (sr, sg, sb, sa) = RgbaImage::unpack(src);
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return src;
    }
    let (dr, dg, db, da) = RgbaImage::unpack(dst);
    if da == 0 {
        return src;
    }
    let sa32 = sa as u32;
    let da32 = da as u32;
    let inv_sa = 255 - sa32;
    let da_term = (da32 * inv_sa + 127) / 255;
    let out_a = sa32 + da_term;
    if out_a == 0 {
        return 0;
    }
    let half = out_a / 2;
    let or = ((sr as u32) * sa32 + (dr as u32) * da_term + half) / out_a;
    let og = ((sg as u32) * sa32 + (dg as u32) * da_term + half) / out_a;
    let ob = ((sb as u32) * sa32 + (db as u32) * da_term + half) / out_a;
    let oa = if out_a > 255 { 255 } else { out_a };
    let r = if or > 255 { 255 } else { or as u8 };
    let g = if og > 255 { 255 } else { og as u8 };
    let b = if ob > 255 { 255 } else { ob as u8 };
    RgbaImage::pack(r, g, b, oa as u8)
}

/// Platform icon mask shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskShape {
    FreeModOsSquircle,
    MacOsSquircle,
    WindowsRounded,
    Circle,
    RawSquare,
}

impl MaskShape {
    pub const ALL: [MaskShape; 5] = [
        MaskShape::FreeModOsSquircle,
        MaskShape::MacOsSquircle,
        MaskShape::WindowsRounded,
        MaskShape::Circle,
        MaskShape::RawSquare,
    ];

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::FreeModOsSquircle,
            1 => Self::MacOsSquircle,
            2 => Self::WindowsRounded,
            3 => Self::Circle,
            _ => Self::RawSquare,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::FreeModOsSquircle => "FreeModOS",
            Self::MacOsSquircle => "macOS",
            Self::WindowsRounded => "Windows",
            Self::Circle => "Circle",
            Self::RawSquare => "Raw Square",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::FreeModOsSquircle => "FreeModOS Squircle",
            Self::MacOsSquircle => "macOS Big Sur Squircle",
            Self::WindowsRounded => "Windows Rounded Square",
            Self::Circle => "Circle",
            Self::RawSquare => "Raw Square",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::FreeModOsSquircle => "freemodos_squircle",
            Self::MacOsSquircle => "macos_squircle",
            Self::WindowsRounded => "windows_rounded",
            Self::Circle => "circle",
            Self::RawSquare => "raw_square",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s {
            "freemodos_squircle" => Some(Self::FreeModOsSquircle),
            "macos_squircle" => Some(Self::MacOsSquircle),
            "windows_rounded" => Some(Self::WindowsRounded),
            "circle" => Some(Self::Circle),
            "raw_square" => Some(Self::RawSquare),
            _ => None,
        }
    }
}

/// Backdrop fill style presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgPreset {
    Solid,
    DiagonalGradient,
    RadialGlow,
    Transparent,
}

impl BgPreset {
    pub const ALL: [BgPreset; 4] = [
        BgPreset::Solid,
        BgPreset::DiagonalGradient,
        BgPreset::RadialGlow,
        BgPreset::Transparent,
    ];

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Solid,
            1 => Self::DiagonalGradient,
            2 => Self::RadialGlow,
            _ => Self::Transparent,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::DiagonalGradient => "Diagonal Grad",
            Self::RadialGlow => "Radial Glow",
            Self::Transparent => "Transparent",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::DiagonalGradient => "diagonal_gradient",
            Self::RadialGlow => "radial_glow",
            Self::Transparent => "transparent",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s {
            "solid" => Some(Self::Solid),
            "diagonal_gradient" => Some(Self::DiagonalGradient),
            "radial_glow" => Some(Self::RadialGlow),
            "transparent" => Some(Self::Transparent),
            _ => None,
        }
    }
}

/// Dual pixel/geometric editing tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Brush,
    Eraser,
    FloodFill,
    Line,
    Rect,
    Ellipse,
}

impl Tool {
    pub const ALL: [Tool; 6] = [
        Tool::Brush,
        Tool::Eraser,
        Tool::FloodFill,
        Tool::Line,
        Tool::Rect,
        Tool::Ellipse,
    ];

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Brush,
            1 => Self::Eraser,
            2 => Self::FloodFill,
            3 => Self::Line,
            4 => Self::Rect,
            _ => Self::Ellipse,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Brush => "Brush",
            Self::Eraser => "Eraser",
            Self::FloodFill => "Flood Fill",
            Self::Line => "Line",
            Self::Rect => "Rect",
            Self::Ellipse => "Ellipse",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Brush => "Brush",
            Self::Eraser => "Eraser",
            Self::FloodFill => "Fill",
            Self::Line => "Line",
            Self::Rect => "Rect",
            Self::Ellipse => "Ellipse",
        }
    }

    pub const fn shortcut(self) -> &'static str {
        match self {
            Self::Brush => "B",
            Self::Eraser => "E",
            Self::FloodFill => "G",
            Self::Line => "L",
            Self::Rect => "R",
            Self::Ellipse => "O",
        }
    }
}

/// 10 built-in crisp geometric emblem stamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmblemKind {
    Rocket,
    Code,
    Gear,
    Folder,
    Star,
    MusicNote,
    Bolt,
    Shield,
    Heart,
    ChatBubble,
}

impl EmblemKind {
    pub const ALL: [EmblemKind; 10] = [
        EmblemKind::Rocket,
        EmblemKind::Code,
        EmblemKind::Gear,
        EmblemKind::Folder,
        EmblemKind::Star,
        EmblemKind::MusicNote,
        EmblemKind::Bolt,
        EmblemKind::Shield,
        EmblemKind::Heart,
        EmblemKind::ChatBubble,
    ];

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Rocket,
            1 => Self::Code,
            2 => Self::Gear,
            3 => Self::Folder,
            4 => Self::Star,
            5 => Self::MusicNote,
            6 => Self::Bolt,
            7 => Self::Shield,
            8 => Self::Heart,
            _ => Self::ChatBubble,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Rocket => "Rocket",
            Self::Code => "Code </>",
            Self::Gear => "Gear",
            Self::Folder => "Folder",
            Self::Star => "Star",
            Self::MusicNote => "Music",
            Self::Bolt => "Bolt",
            Self::Shield => "Shield",
            Self::Heart => "Heart",
            Self::ChatBubble => "Chat",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Rocket => "Rocket",
            Self::Code => "Code </>",
            Self::Gear => "Gear",
            Self::Folder => "Folder",
            Self::Star => "Star",
            Self::MusicNote => "Music Note",
            Self::Bolt => "Bolt",
            Self::Shield => "Shield",
            Self::Heart => "Heart",
            Self::ChatBubble => "Chat Bubble",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    Canvas,
    FilePath,
}

/// Heap-backed 64x64 straight-alpha `0xAARRGGBB` editable pixel canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas64 {
    pub pixels: Vec<u32>,
}

impl Canvas64 {
    pub fn new_transparent() -> Self {
        Self {
            pixels: vec![0u32; CANVAS_PIXELS],
        }
    }

    pub fn clear(&mut self) {
        for px in &mut self.pixels {
            *px = 0;
        }
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32) -> u32 {
        if (0..CANVAS_SIZE as i32).contains(&x) && (0..CANVAS_SIZE as i32).contains(&y) {
            self.pixels[(y as usize) * (CANVAS_SIZE as usize) + (x as usize)]
        } else {
            0
        }
    }

    #[inline]
    pub fn set(&mut self, x: i32, y: i32, rgba: u32) {
        if (0..CANVAS_SIZE as i32).contains(&x) && (0..CANVAS_SIZE as i32).contains(&y) {
            self.pixels[(y as usize) * (CANVAS_SIZE as usize) + (x as usize)] = rgba;
        }
    }

    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, rgba: u32) {
        if (0..CANVAS_SIZE as i32).contains(&x) && (0..CANVAS_SIZE as i32).contains(&y) {
            let idx = (y as usize) * (CANVAS_SIZE as usize) + (x as usize);
            self.pixels[idx] = blend_over(self.pixels[idx], rgba);
        }
    }

    pub fn non_transparent_count(&self) -> usize {
        self.pixels.iter().filter(|&&px| (px >> 24) != 0).count()
    }

    pub fn flip_horizontal(&mut self) {
        let w = CANVAS_SIZE as usize;
        for y in 0..w {
            let row = &mut self.pixels[y * w..(y + 1) * w];
            row.reverse();
        }
    }

    pub fn flip_vertical(&mut self) {
        let w = CANVAS_SIZE as usize;
        for y in 0..(w / 2) {
            let opp = w - 1 - y;
            for x in 0..w {
                self.pixels.swap(y * w + x, opp * w + x);
            }
        }
    }

    pub fn rotate_90_cw(&mut self) {
        let w = CANVAS_SIZE as usize;
        let mut out = vec![0u32; CANVAS_PIXELS];
        for y in 0..w {
            for x in 0..w {
                let nx = w - 1 - y;
                let ny = x;
                out[ny * w + nx] = self.pixels[y * w + x];
            }
        }
        self.pixels = out;
    }
}

/// Full heap-backed undo/redo snapshot (canvas pixels + styling metadata).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconSnapshot {
    pub pixels: Vec<u32>,
    pub mask: MaskShape,
    pub bg_preset: BgPreset,
    pub bg_primary: u32,
    pub bg_secondary: u32,
    pub border_enabled: bool,
    pub shadow_enabled: bool,
    pub badge_enabled: bool,
}
