//! Photo catalog model, metadata (ratings, Pick/Reject flags, Color Labels, EXIF),
//! filter logic, and 6 procedurally generated high-detail RGBA studio plates.
//!
//! Pure integer (`no_std + alloc`, zero-float) generation — 100% original artwork.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use studio_io::RgbaImage;

use crate::develop::{develop_image, resize_fit, DevelopSettings};

pub const DEMO_W: u32 = 320;
pub const DEMO_H: u32 = 216;
pub const THUMB_W: u32 = 120;
pub const THUMB_H: u32 = 80;
pub const MAX_UNDO: usize = 16;
pub const MAX_CATALOG_PHOTOS: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flag {
    Unflagged,
    Picked,
    Rejected,
}

impl Flag {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unflagged => "Unflagged",
            Self::Picked => "Picked",
            Self::Rejected => "Rejected",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::Unflagged => "-",
            Self::Picked => "P",
            Self::Rejected => "X",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorLabel {
    None,
    Red,
    Yellow,
    Green,
    Blue,
    Purple,
}

impl ColorLabel {
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Red => "Red",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::None => Self::Red,
            Self::Red => Self::Yellow,
            Self::Yellow => Self::Green,
            Self::Green => Self::Blue,
            Self::Blue => Self::Purple,
            Self::Purple => Self::None,
        }
    }

    pub fn from_xmp(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "red" => Self::Red,
            "yellow" => Self::Yellow,
            "green" => Self::Green,
            "blue" => Self::Blue,
            "purple" => Self::Purple,
            _ => Self::None,
        }
    }

    pub const fn rgb(self) -> Option<(u8, u8, u8)> {
        match self {
            Self::None => None,
            Self::Red => Some((239, 68, 68)),
            Self::Yellow => Some((250, 204, 21)),
            Self::Green => Some((52, 211, 153)),
            Self::Blue => Some((56, 189, 248)),
            Self::Purple => Some((192, 132, 252)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogFilter {
    All,
    Picked,
    Rated3Plus,
}

impl CatalogFilter {
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Picked => "Picked",
            Self::Rated3Plus => "Rated >= 3",
        }
    }

    pub const fn matches(self, item: &PhotoItem) -> bool {
        match self {
            Self::All => true,
            Self::Picked => matches!(item.flag, Flag::Picked),
            Self::Rated3Plus => item.rating >= 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExifInfo {
    pub camera: String,
    pub lens: String,
    pub exposure_line: String,
}

impl ExifInfo {
    pub fn new(camera: &str, lens: &str, exposure_line: &str) -> Self {
        Self {
            camera: String::from(camera),
            lens: String::from(lens),
            exposure_line: String::from(exposure_line),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PhotoItem {
    pub id: u32,
    pub title: String,
    pub stem: String,
    pub source_path: Option<String>,
    pub exif: ExifInfo,
    pub rating: u8,
    pub flag: Flag,
    pub color_label: ColorLabel,
    pub preset_label: String,
    /// Original immutable RGBA raster — NEVER mutated by non-destructive edits!
    pub original: RgbaImage,
    pub settings: DevelopSettings,
    pub undo_stack: Vec<DevelopSettings>,
    pub redo_stack: Vec<DevelopSettings>,
    pub thumbnail: RgbaImage,
    pub xmp_synced: bool,
}

impl PhotoItem {
    pub fn new(
        id: u32,
        title: &str,
        stem: &str,
        source_path: Option<String>,
        exif: ExifInfo,
        rating: u8,
        flag: Flag,
        color_label: ColorLabel,
        original: RgbaImage,
    ) -> Self {
        let thumb_src = resize_fit(&original, THUMB_W, THUMB_H);
        Self {
            id,
            title: String::from(title),
            stem: String::from(stem),
            source_path,
            exif,
            rating: rating.min(5),
            flag,
            color_label,
            preset_label: String::from("Original"),
            original,
            settings: DevelopSettings::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            thumbnail: thumb_src,
            xmp_synced: false,
        }
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.settings);
        self.redo_stack.clear();
        self.xmp_synced = false;
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            if self.redo_stack.len() >= MAX_UNDO {
                self.redo_stack.remove(0);
            }
            self.redo_stack.push(self.settings);
            self.settings = prev;
            self.xmp_synced = false;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            if self.undo_stack.len() >= MAX_UNDO {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(self.settings);
            self.settings = next;
            self.xmp_synced = false;
            true
        } else {
            false
        }
    }

    pub fn refresh_thumbnail(&mut self, developed: &RgbaImage) {
        self.thumbnail = resize_fit(developed, THUMB_W, THUMB_H);
    }

    pub fn develop(&self) -> RgbaImage {
        develop_image(&self.original, &self.settings)
    }
}

// ============================================================================
// Procedural High-Detail RGBA Studio Plates (6 Curated Demo Photos)
// ============================================================================

#[inline]
fn lerp_u8(a: u8, b: u8, num: i32, den: i32) -> u8 {
    let den = den.max(1);
    let t = num.clamp(0, den);
    (a as i32 + ((b as i32 - a as i32) * t) / den).clamp(0, 255) as u8
}

#[inline]
fn blend_rgb(dst: (u8, u8, u8), src: (u8, u8, u8), alpha: i32) -> (u8, u8, u8) {
    let a = alpha.clamp(0, 255);
    let inv = 255 - a;
    (
        ((dst.0 as i32 * inv + src.0 as i32 * a) / 255) as u8,
        ((dst.1 as i32 * inv + src.1 as i32 * a) / 255) as u8,
        ((dst.2 as i32 * inv + src.2 as i32 * a) / 255) as u8,
    )
}

#[inline]
fn hash2(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x27D4_EB2D) ^ (y as u32).wrapping_mul(0x1656_67B1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^ (h >> 13)
}

#[inline]
fn isqrt_i32(v: i32) -> i32 {
    if v <= 0 {
        return 0;
    }
    let mut x = v as u32;
    let mut r = 0u32;
    let mut bit = 1u32 << 30;
    while bit > x {
        bit >>= 2;
    }
    while bit != 0 {
        if x >= r + bit {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    r as i32
}

/// Smooth triangle wave in `-100..=100` for organic ridge & cloud waves without floats.
#[inline]
fn wave_i32(x: i32, period: i32) -> i32 {
    let p = period.max(4);
    let m = x.rem_euclid(p);
    let half = p / 2;
    let tri = if m < half { m } else { p - m }; // 0..=half
    (tri * 200) / half - 100
}

/// 1. Landscape Sunset: alpine ridge, golden sun glow, twilight violet zenith, lake reflection.
fn plate_landscape_sunset() -> RgbaImage {
    let w = DEMO_W as i32;
    let h = DEMO_H as i32;
    let mut pixels = vec![0u32; (w * h) as usize];
    let horizon = 134;
    let sun_x = 198;
    let sun_y = 104;

    for y in 0..h {
        for x in 0..w {
            let mut rgb = if y < horizon {
                // Multi-stop sunset sky: indigo -> violet -> coral -> golden horizon
                let t = y;
                if t < 44 {
                    (
                        lerp_u8(22, 68, t, 44),
                        lerp_u8(32, 46, t, 44),
                        lerp_u8(78, 114, t, 44),
                    )
                } else if t < 92 {
                    let u = t - 44;
                    (
                        lerp_u8(68, 214, u, 48),
                        lerp_u8(46, 98, u, 48),
                        lerp_u8(114, 92, u, 48),
                    )
                } else {
                    let u = t - 92;
                    (
                        lerp_u8(214, 250, u, horizon - 92),
                        lerp_u8(98, 186, u, horizon - 92),
                        lerp_u8(92, 104, u, horizon - 92),
                    )
                }
            } else {
                // Lake reflection with gentle horizontal ripple bands
                let ry = (horizon - (y - horizon)).clamp(0, horizon - 1);
                let ripple = wave_i32(x * 3 + (y - horizon) * 19, 48);
                let base_r = lerp_u8(224, 34, y - horizon, h - horizon);
                let base_g = lerp_u8(138, 42, y - horizon, h - horizon);
                let base_b = lerp_u8(96, 76, y - horizon, h - horizon);
                let shimmer = if (x - sun_x).abs() < 26 + (y - horizon) / 2 && ripple > 25 {
                    120
                } else {
                    0
                };
                let _ = ry;
                blend_rgb((base_r, base_g, base_b), (255, 224, 152), shimmer)
            };

            // Sun disk & atmospheric halo above horizon
            if y < horizon {
                let dx = x - sun_x;
                let dy = y - sun_y;
                let d = isqrt_i32(dx * dx + dy * dy);
                if d < 16 {
                    rgb = blend_rgb(rgb, (255, 248, 214), 240);
                } else if d < 66 {
                    let glow = ((66 - d) * 145) / 50;
                    rgb = blend_rgb(rgb, (255, 194, 108), glow);
                }
                // High cirrus clouds
                let cy = 48 + wave_i32(x, 120) / 14 + wave_i32(x + 37, 52) / 18;
                let cd = (y - cy).abs();
                if cd < 9 && wave_i32(x + 15, 90) > -20 {
                    let ca = ((9 - cd) * 90) / 9;
                    rgb = blend_rgb(rgb, (252, 182, 142), ca);
                }
            }

            // Distant misty mountain range
            let m1 = horizon - 28 - (wave_i32(x + 20, 150) + 100) / 7 - (wave_i32(x, 48) + 100) / 18;
            if y >= m1 && y < horizon {
                let haze = ((y - m1) * 60) / 36;
                rgb = blend_rgb((78, 56, 86), (132, 88, 104), haze);
            }

            // Foreground silhouette ridge with warm rim light
            let m2 = horizon - 12 - (wave_i32(x + 95, 190) + 100) / 8 - (wave_i32(x * 2, 34) + 100) / 26;
            if y >= m2 && y < horizon {
                rgb = if y - m2 < 2 { (128, 78, 76) } else { (26, 22, 38) };
            }

            // Foreground shoreline pine bank at bottom left/right corners
            let shore = h - 18 + (wave_i32(x + 40, 220) / 9);
            if y >= shore {
                let tree_jag = (hash2(x / 3, 7) % 9) as i32;
                if y >= shore - tree_jag {
                    rgb = (18, 24, 30);
                }
            }

            pixels[(y * w + x) as usize] = RgbaImage::pack(rgb.0, rgb.1, rgb.2, 255);
        }
    }
    RgbaImage { width: DEMO_W, height: DEMO_H, pixels }
}

/// 2. Studio Portrait Tone: warm key-lit portrait silhouette, soft teal backdrop, skin-tone & color card.
fn plate_studio_portrait() -> RgbaImage {
    let w = DEMO_W as i32;
    let h = DEMO_H as i32;
    let mut pixels = vec![0u32; (w * h) as usize];
    let cx = 152;
    let cy = 96;

    for y in 0..h {
        for x in 0..w {
            // Soft studio muslin backdrop with radial key-light falloff
            let dx = x - (cx + 12);
            let dy = y - (cy - 10);
            let dist = isqrt_i32(dx * dx + dy * dy);
            let fall = (220 - dist).clamp(0, 220);
            let mut rgb = (
                (28 + (fall * 36) / 220) as u8,
                (44 + (fall * 58) / 220) as u8,
                (58 + (fall * 68) / 220) as u8,
            );

            // Warm studio rim halo behind subject
            let rdx = x - cx;
            let rdy = y - 102;
            let rd = isqrt_i32(rdx * rdx + rdy * rdy);
            if rd < 92 {
                rgb = blend_rgb(rgb, (238, 176, 128), ((92 - rd) * 85) / 92);
            }

            // Shoulders / tailored dark jacket
            let sx = (x - cx) * 100 / 98;
            let sy = (y - 216) * 100 / 74;
            if sx * sx + sy * sy < 10000 {
                let shade = ((x - (cx - 60)) * 44 / 140).clamp(0, 44);
                rgb = ((26 + shade / 2) as u8, (30 + shade / 2) as u8, (42 + shade) as u8);
                // Crisp shirt collar V
                if (x - cx).abs() < (y - 144).max(0) / 2 && y < 186 {
                    rgb = (226, 222, 214);
                }
            }

            // Neck
            if (x - cx).abs() < 16 && (130..164).contains(&y) {
                let light = ((x - (cx - 16)) * 42 / 32).clamp(0, 42);
                rgb = ((166 + light) as u8, (118 + light * 3 / 4) as u8, (92 + light / 2) as u8);
            }

            // Head oval with warm 3D key-light shading on right and soft shadow on left
            let hx = (x - cx) * 100 / 42;
            let hy = (y - 92) * 100 / 52;
            let h2 = hx * hx + hy * hy;
            if h2 < 10000 {
                // Soft hair cap at top
                if y < 68 + (x - cx).abs() / 3 && (y < 60 || (x - cx).abs() > 26) {
                    let sheen = if (x - (cx + 12)).abs() < 16 && y < 56 { 38 } else { 0 };
                    rgb = ((44 + sheen) as u8, (32 + sheen) as u8, (28 + sheen) as u8);
                } else {
                    // Skin-tone sphere shading (key light from top-right)
                    let nx = (x - (cx + 14)) * 100 / 48;
                    let ny = (y - 78) * 100 / 56;
                    let lit = (100 - isqrt_i32(nx * nx + ny * ny)).clamp(0, 100);
                    let r_s = (158 + (lit * 82) / 100).clamp(0, 250) as u8;
                    let g_s = (112 + (lit * 72) / 100).clamp(0, 226) as u8;
                    let b_s = (88 + (lit * 62) / 100).clamp(0, 204) as u8;
                    rgb = (r_s, g_s, b_s);
                    // Subtle warm cheek blush & cool rim on left edge
                    if hx < -68 {
                        rgb = blend_rgb(rgb, (108, 178, 210), 72);
                    }
                    // Minimalist artistic glasses & shadow accents for portrait character
                    let eye_y = 88;
                    if (y - eye_y).abs() <= 9
                        && (((x - (cx - 16)).abs() <= 11 && ((x - (cx - 16)).abs() >= 9 || (y - eye_y).abs() >= 7))
                            || ((x - (cx + 16)).abs() <= 11 && ((x - (cx + 16)).abs() >= 9 || (y - eye_y).abs() >= 7)))
                    {
                        rgb = (46, 38, 36);
                    }
                    if (y - eye_y).abs() <= 1 && (x - cx).abs() <= 5 {
                        rgb = (46, 38, 36);
                    }
                }
            }

            // Studio Color Checker reference card in bottom-right corner (great for WB & HSL testing!)
            if (254..308).contains(&x) && (164..204).contains(&y) {
                rgb = (22, 24, 28);
                let col = (x - 258) / 12;
                let row = (y - 168) / 12;
                let lx = (x - 258) % 12;
                let ly = (y - 168) % 12;
                if (0..4).contains(&col) && (0..3).contains(&row) && lx < 10 && ly < 10 {
                    const SWATCHES: [(u8, u8, u8); 12] = [
                        (182, 118, 96), (218, 162, 134), (96, 128, 168), (94, 114, 72),
                        (212, 74, 72),  (234, 198, 64),  (72, 168, 108), (64, 152, 216),
                        (240, 240, 240), (176, 176, 176), (104, 104, 104), (36, 36, 38),
                    ];
                    rgb = SWATCHES[(row * 4 + col) as usize];
                }
            }

            pixels[(y * w + x) as usize] = RgbaImage::pack(rgb.0, rgb.1, rgb.2, 255);
        }
    }
    RgbaImage { width: DEMO_W, height: DEMO_H, pixels }
}

/// 3. Architectural Geometry: sunlit concrete & glass atrium with azure sky and crisp shadows.
fn plate_architectural_geometry() -> RgbaImage {
    let w = DEMO_W as i32;
    let h = DEMO_H as i32;
    let mut pixels = vec![0u32; (w * h) as usize];

    for y in 0..h {
        for x in 0..w {
            // Crisp cobalt zenith sky
            let mut rgb = (
                lerp_u8(28, 112, y, h),
                lerp_u8(94, 176, y, h),
                lerp_u8(192, 232, y, h),
            );

            // Right glass curtain-wall tower in perspective
            if x > 158 && y > (220 - x) / 3 {
                let gx = (x - 158) % 24;
                let gy = (y + (x - 158) / 4) % 20;
                let pane = if gx < 2 || gy < 2 {
                    (32, 42, 56)
                } else {
                    let sky_refl = lerp_u8(52, 146, y, h);
                    let warm_accent = if ((x / 24) + (y / 20)) % 5 == 0 { 36 } else { 0 };
                    (
                        (sky_refl / 2 + warm_accent) as u8,
                        (sky_refl + 26).min(235) as u8,
                        (sky_refl + 78).min(250) as u8,
                    )
                };
                rgb = pane;
            }

            // Left warm architectural concrete facade with deep geometric cutouts
            let roof_edge = 36 + (x * 46) / 172;
            if x < 172 && y >= roof_edge {
                let sunlit = x > 116 || ((y - roof_edge) % 34) < 16;
                let base = if sunlit {
                    (226, 218, 206)
                } else {
                    (144, 148, 158)
                };
                // Subtle concrete grain
                let grain = (hash2(x, y) % 9) as i32 - 4;
                rgb = (
                    (base.0 as i32 + grain).clamp(0, 255) as u8,
                    (base.1 as i32 + grain).clamp(0, 255) as u8,
                    (base.2 as i32 + grain).clamp(0, 255) as u8,
                );
                // Recessed dark bronze window bays
                let wx = (x - 18) % 36;
                let wy = (y - roof_edge - 10) % 34;
                if x > 18 && x < 148 && y > roof_edge + 10 && wx < 22 && wy < 18 {
                    rgb = (36, 46, 62);
                    // Diagonal specular glass glint
                    if (wx + wy) > 16 && (wx + wy) < 22 {
                        rgb = (108, 148, 186);
                    }
                }
            }

            // Dramatic cantilevered warm terracotta accent beam across lower third
            let beam_y = 162 - (x / 10);
            if y >= beam_y && y < beam_y + 22 && x < 236 {
                rgb = if y < beam_y + 5 { (228, 128, 86) } else { (176, 82, 54) };
            }

            // Sunlit plaza floor with perspective shadow stripes
            if y >= 180 {
                let stripe = ((x + (y - 180) * 3) / 28) % 2 == 0;
                rgb = if stripe { (208, 204, 198) } else { (72, 82, 98) };
            }

            pixels[(y * w + x) as usize] = RgbaImage::pack(rgb.0, rgb.1, rgb.2, 255);
        }
    }
    RgbaImage { width: DEMO_W, height: DEMO_H, pixels }
}

/// 4. Night Neon City: dark twilight street, vibrant cyan/magenta/amber neon signs, wet-road glow.
fn plate_night_neon_city() -> RgbaImage {
    let w = DEMO_W as i32;
    let h = DEMO_H as i32;
    let mut pixels = vec![0u32; (w * h) as usize];
    let road_y = 148;

    // Predefined glowing neon signs: (x0, y0, x1, y1, color)
    let signs: [(i32, i32, i32, i32, (u8, u8, u8)); 5] = [
        (26, 48, 78, 88, (34, 211, 238)),   // Cyan vertical sign
        (92, 66, 134, 96, (244, 63, 154)),  // Magenta signboard
        (178, 54, 224, 90, (251, 191, 36)), // Amber marquee
        (240, 40, 294, 84, (168, 85, 247)), // Violet neon
        (146, 98, 174, 120, (52, 211, 153)),// Emerald bar
    ];

    for y in 0..h {
        for x in 0..w {
            let mut rgb = if y < road_y {
                // Deep midnight blue-purple sky & dark building silhouettes
                let sky = (
                    lerp_u8(10, 24, y, road_y),
                    lerp_u8(14, 22, y, road_y),
                    lerp_u8(34, 52, y, road_y),
                );
                let bldg_h = match x / 40 {
                    0 => 26,
                    1 => 42,
                    2 => 54,
                    3 => 78,
                    4 => 62,
                    5 => 38,
                    6 => 22,
                    _ => 32,
                };
                if y >= bldg_h {
                    let win = (x % 12) >= 3 && (x % 12) <= 7 && (y % 14) >= 4 && (y % 14) <= 9;
                    if win && (hash2(x / 12, y / 14) % 4 == 0) {
                        (212, 184, 128)
                    } else {
                        (18, 22, 34)
                    }
                } else {
                    sky
                }
            } else {
                // Wet asphalt street reflecting neon signs above
                let base = (16, 18, 28);
                let mut col = base;
                let dy_road = y - road_y;
                for &(x0, _y0, x1, _y1, scol) in &signs {
                    let sx = (x0 + x1) / 2;
                    let half = (x1 - x0) / 2 + dy_road / 4;
                    let dx = (x - sx).abs();
                    if dx < half {
                        let streaky = if ((y + (hash2(x, 3) % 5) as i32) % 3) != 0 { 1 } else { 0 };
                        let strength = ((half - dx) * 145 * (74 - dy_road).max(10)) / (half.max(1) * 74);
                        col = blend_rgb(col, scol, strength * streaky);
                    }
                }
                // Perspective center lane markings
                if (x - 160).abs() < 2 + dy_road / 18 && (dy_road % 16) < 9 {
                    col = blend_rgb(col, (240, 224, 178), 165);
                }
                col
            };

            // Add neon signs + soft bloom above the street
            if y < road_y {
                for &(x0, y0, x1, y1, scol) in &signs {
                    let dx = if x < x0 { x0 - x } else if x > x1 { x - x1 } else { 0 };
                    let dy = if y < y0 { y0 - y } else if y > y1 { y - y1 } else { 0 };
                    if dx == 0 && dy == 0 {
                        // Inner border bright tube, core darker with glowing stripes
                        let on_edge = x - x0 < 3 || x1 - x < 3 || y - y0 < 3 || y1 - y < 3;
                        let glyph = ((y - y0) % 9) < 3 && (x - x0) > 6 && (x1 - x) > 6;
                        if on_edge || glyph {
                            rgb = blend_rgb(scol, (255, 255, 255), 88);
                        } else {
                            rgb = (scol.0 / 5, scol.1 / 5, scol.2 / 5);
                        }
                    } else if dx < 22 && dy < 22 {
                        let d = isqrt_i32(dx * dx + dy * dy);
                        if d < 22 {
                            let glow = ((22 - d) * 130) / 22;
                            rgb = blend_rgb(rgb, scol, glow);
                        }
                    }
                }
            }

            pixels[(y * w + x) as usize] = RgbaImage::pack(rgb.0, rgb.1, rgb.2, 255);
        }
    }
    RgbaImage { width: DEMO_W, height: DEMO_H, pixels }
}

/// 5. Macro Flora: lush emerald bokeh garden with crimson-magenta radial bloom & golden center.
fn plate_macro_flora() -> RgbaImage {
    let w = DEMO_W as i32;
    let h = DEMO_H as i32;
    let mut pixels = vec![0u32; (w * h) as usize];
    let cx = 160;
    let cy = 108;

    let bokeh: [(i32, i32, i32, (u8, u8, u8)); 6] = [
        (46, 44, 28, (96, 198, 112)),
        (266, 52, 34, (148, 214, 96)),
        (54, 174, 30, (68, 168, 128)),
        (274, 168, 26, (218, 194, 92)),
        (114, 30, 22, (112, 206, 148)),
        (228, 188, 24, (86, 182, 102)),
    ];

    // 8 petal centers arranged radially around (cx, cy)
    const PETALS: [(i32, i32); 8] = [
        (0, -44), (31, -31), (44, 0), (31, 31),
        (0, 44), (-31, 31), (-44, 0), (-31, -31),
    ];

    for y in 0..h {
        for x in 0..w {
            // Deep botanical emerald gradient backdrop
            let mut rgb = (
                lerp_u8(16, 26, y, h),
                lerp_u8(54, 88, x, w),
                lerp_u8(34, 48, y, h),
            );

            // Soft circular lens bokeh orbs
            for &(bx, by, br, bcol) in &bokeh {
                let d = isqrt_i32((x - bx) * (x - bx) + (y - by) * (y - by));
                if d < br {
                    let a = ((br - d) * 78) / br;
                    rgb = blend_rgb(rgb, bcol, a);
                }
            }

            // Curved stem & diagonal emerald leaf
            let stem_x = cx - 8 + (y - cy) / 5;
            if y > cy + 28 && (x - stem_x).abs() < 6 {
                rgb = (44, 134, 62);
            }
            let lx = (x - (cx + 58)) * 100 / 48;
            let ly = (y - (cy + 52)) * 100 / 24;
            if lx * lx + ly * ly < 10000 {
                let vein = if (y - (cy + 52)).abs() <= 1 { 36 } else { 0 };
                rgb = ((36 + vein) as u8, (148 + vein) as u8, (64 + vein / 2) as u8);
            }

            // Layered macro petals with rose-magenta -> coral -> pale pink edge shading
            let mut best_petal = 0i32;
            let mut best_rad = 0i32;
            for &(px, py) in &PETALS {
                let d = isqrt_i32((x - (cx + px)) * (x - (cx + px)) + (y - (cy + py)) * (y - (cy + py)));
                if d < 32 {
                    let score = 32 - d;
                    if score > best_petal {
                        best_petal = score;
                        best_rad = isqrt_i32((x - cx) * (x - cx) + (y - cy) * (y - cy));
                    }
                }
            }
            if best_petal > 0 {
                let pr = lerp_u8(186, 248, best_rad, 74);
                let pg = lerp_u8(32, 132, best_rad, 74);
                let pb = lerp_u8(98, 178, best_rad, 74);
                // Delicate petal vein highlight
                let edge_glow = if best_petal < 5 { 28 } else { 0 };
                rgb = (
                    (pr as i32 + edge_glow).min(255) as u8,
                    (pg as i32 + edge_glow).min(255) as u8,
                    (pb as i32 + edge_glow).min(255) as u8,
                );
            }

            // Warm golden stamen disk with radial pollen dots
            let cd = isqrt_i32((x - cx) * (x - cx) + (y - cy) * (y - cy));
            if cd < 24 {
                let gold = lerp_u8(252, 206, cd, 24);
                let g_g = lerp_u8(204, 128, cd, 24);
                let g_b = lerp_u8(48, 22, cd, 24);
                let dot = if (hash2(x / 2, y / 2) % 5) == 0 { 26 } else { 0 };
                rgb = (
                    (gold as i32 + dot).min(255) as u8,
                    (g_g as i32 + dot).min(255) as u8,
                    g_b,
                );
            }

            // Specular dewdrop on upper-right petal
            let dd = isqrt_i32((x - (cx + 36)) * (x - (cx + 36)) + (y - (cy - 28)) * (y - (cy - 28)));
            if dd < 6 {
                rgb = if dd < 3 { (255, 255, 255) } else { blend_rgb(rgb, (218, 244, 255), 140) };
            }

            pixels[(y * w + x) as usize] = RgbaImage::pack(rgb.0, rgb.1, rgb.2, 255);
        }
    }
    RgbaImage { width: DEMO_W, height: DEMO_H, pixels }
}

/// 6. Monochrome Study: dramatic zone-system granite peaks, silver clouds, river & tonal step wedge.
fn plate_monochrome_study() -> RgbaImage {
    let w = DEMO_W as i32;
    let h = DEMO_H as i32;
    let mut pixels = vec![0u32; (w * h) as usize];

    for y in 0..h {
        for x in 0..w {
            // Dramatic dark sky graduating to bright mist at valley floor
            let mut v = lerp_u8(24, 152, y, 148) as i32;

            // Luminous sweeping storm clouds
            let c1 = wave_i32(x + y / 2, 110) + wave_i32(x * 2 - y, 64) / 2;
            if y < 108 && c1 > 10 {
                v += ((c1 - 10) * (108 - y)) / 145;
            }

            // Monumental granite monolith on right half (Zone III shadow face, Zone VIII sunlit face)
            let peak_x = 216;
            let peak_y = 38 + ((x - peak_x).abs() * 72) / 104 + wave_i32(x, 38) / 16;
            if y >= peak_y && y < 162 {
                let ridge_line = peak_x - (y - 38) / 3 + wave_i32(y, 26) / 14;
                let tex = (hash2(x / 2, y / 2) % 21) as i32 - 10;
                if x < ridge_line {
                    // Sunlit silver granite face
                    v = 198 - (y - peak_y) / 2 + tex;
                } else {
                    // Deep sculpted shadow face
                    v = 48 + (x - ridge_line) / 4 + tex / 2;
                }
            }

            // Secondary left mountain ridge
            let left_peak = 74 + ((x - 72).abs() * 58) / 96 + wave_i32(x + 19, 44) / 14;
            if x < 168 && y >= left_peak && y < 162 {
                let tex = (hash2(x, y / 2) % 15) as i32 - 7;
                v = if x < 74 { 142 + tex } else { 62 + tex };
            }

            // Valley floor & glowing S-curve silver river
            if y >= 158 {
                v = lerp_u8(42, 22, y - 158, h - 158) as i32;
                let river_x = 148 + wave_i32(y - 158, 72) / 3;
                let rw = 8 + (y - 158) / 2;
                let rd = (x - river_x).abs();
                if rd < rw {
                    v = 236 - (rd * 90) / rw.max(1);
                }
            }

            // Subtle 10-zone Ansel tonal calibration strip along very bottom 10px
            if y >= h - 10 && x >= 20 && x < 300 {
                let zone = ((x - 20) * 10) / 280;
                v = (zone * 255) / 9;
            }

            let u = v.clamp(0, 255) as u8;
            pixels[(y * w + x) as usize] = RgbaImage::pack(u, u, u, 255);
        }
    }
    RgbaImage { width: DEMO_W, height: DEMO_H, pixels }
}

/// Generate the built-in 6-photo curated studio demo catalog.
pub fn generate_demo_catalog() -> Vec<PhotoItem> {
    vec![
        PhotoItem::new(
            1,
            "Sunset Ridge",
            "sunset_ridge",
            None,
            ExifInfo::new("LightCam M1", "24mm f/4.0", "24mm f/4.0 1/125s ISO100"),
            5,
            Flag::Picked,
            ColorLabel::Yellow,
            plate_landscape_sunset(),
        ),
        PhotoItem::new(
            2,
            "Studio Portrait",
            "studio_portrait",
            None,
            ExifInfo::new("LightCam M1", "85mm f/1.8", "85mm f/2.0 1/250s ISO100"),
            4,
            Flag::Picked,
            ColorLabel::Red,
            plate_studio_portrait(),
        ),
        PhotoItem::new(
            3,
            "Atrium Geometry",
            "atrium_geometry",
            None,
            ExifInfo::new("LightCam Q2", "28mm f/5.6", "28mm f/5.6 1/500s ISO200"),
            4,
            Flag::Unflagged,
            ColorLabel::Blue,
            plate_architectural_geometry(),
        ),
        PhotoItem::new(
            4,
            "Neon Alley",
            "neon_alley",
            None,
            ExifInfo::new("LightCam S5", "35mm f/1.4", "35mm f/1.4 1/60s ISO1600"),
            5,
            Flag::Picked,
            ColorLabel::Purple,
            plate_night_neon_city(),
        ),
        PhotoItem::new(
            5,
            "Botanical Macro",
            "botanical_macro",
            None,
            ExifInfo::new("LightCam M1", "90mm Macro", "90mm f/2.8 1/320s ISO200"),
            3,
            Flag::Unflagged,
            ColorLabel::Green,
            plate_macro_flora(),
        ),
        PhotoItem::new(
            6,
            "Monochrome Study",
            "monochrome_study",
            None,
            ExifInfo::new("LightCam Mono", "50mm f/8.0", "50mm f/8.0 1/200s ISO100"),
            2,
            Flag::Unflagged,
            ColorLabel::None,
            plate_monochrome_study(),
        ),
    ]
}
