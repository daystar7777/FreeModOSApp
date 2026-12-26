//! InkStudio Pro — Pure-integer data model, 4 multi-blend RGBA layers,
//! RLE compression for 64 KiB stack-safe undo/project storage, and manga panel framing.

use alloc::{format, string::String, vec, vec::Vec};
use studio_io::RgbaImage;

pub const CANVAS_W: usize = 400;
pub const CANVAS_H: usize = 320;
pub const CANVAS_LEN: usize = CANVAS_W * CANVAS_H;

pub const LAYER_COUNT: usize = 4;
pub const LAYER_PAPER: usize = 0;
pub const LAYER_SKETCH: usize = 1;
pub const LAYER_COLOR: usize = 2;
pub const LAYER_INK: usize = 3;

pub const PALETTE_SLOTS: usize = 16;
pub const MIN_BRUSH_SIZE: u8 = 1;
pub const MAX_BRUSH_SIZE: u8 = 24;
pub const MIN_BRUSH_OPACITY: u8 = 15;
pub const MAX_BRUSH_OPACITY: u8 = 100;
pub const MAX_STABILIZER: u8 = 5;

pub const TRANSPARENT: u32 = 0x0000_0000;
pub const PAPER_WARM: u32 = 0xFFFB_F6EC;
pub const GUTTER_WHITE: u32 = 0xFFFC_F9F2;
pub const INK_BLACK: u32 = 0xFF14_151C;
pub const SKETCH_BLUE: u32 = 0xFF4D_A6FF;

/// Integer square root via bitwise restoring algorithm (zero floats).
#[inline]
pub const fn isqrt_u32(mut n: u32) -> u32 {
    let mut res: u32 = 0;
    let mut bit: u32 = 1 << 30;
    while bit > n {
        bit >>= 2;
    }
    while bit != 0 {
        if n >= res + bit {
            n -= res + bit;
            res = (res >> 1) + bit;
        } else {
            res >>= 1;
        }
        bit >>= 2;
    }
    res
}

/// Exact integer division by 255 with rounding for values in `0..=65025`.
#[inline(always)]
pub const fn div255(x: u32) -> u32 {
    let t = x + 128;
    (t + (t >> 8)) >> 8
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrushKind {
    GPen,
    Airbrush,
    Marker,
    Watercolor,
    Screentone,
    Eraser,
}

impl BrushKind {
    pub const ALL: [Self; 6] = [
        Self::GPen,
        Self::Airbrush,
        Self::Marker,
        Self::Watercolor,
        Self::Screentone,
        Self::Eraser,
    ];

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::GPen,
            1 => Self::Airbrush,
            2 => Self::Marker,
            3 => Self::Watercolor,
            4 => Self::Screentone,
            _ => Self::Eraser,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::GPen => "G-Pen",
            Self::Airbrush => "Soft Airbrush",
            Self::Marker => "Flat Marker",
            Self::Watercolor => "Watercolor",
            Self::Screentone => "Screentone",
            Self::Eraser => "Eraser",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::GPen => "G-Pen",
            Self::Airbrush => "Airbrush",
            Self::Marker => "Marker",
            Self::Watercolor => "Waterclr",
            Self::Screentone => "Tone",
            Self::Eraser => "Eraser",
        }
    }

    pub const fn shortcut(self) -> char {
        match self {
            Self::GPen => 'B',
            Self::Airbrush => 'A',
            Self::Marker => 'M',
            Self::Watercolor => 'W',
            Self::Screentone => 'T',
            Self::Eraser => 'E',
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::GPen => "gpen",
            Self::Airbrush => "airbrush",
            Self::Marker => "marker",
            Self::Watercolor => "watercolor",
            Self::Screentone => "screentone",
            Self::Eraser => "eraser",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gpen" | "g-pen" | "pen" | "ink" => Some(Self::GPen),
            "airbrush" | "soft" | "soft_airbrush" => Some(Self::Airbrush),
            "marker" | "flat_marker" | "copic" => Some(Self::Marker),
            "watercolor" | "water" | "wash" => Some(Self::Watercolor),
            "screentone" | "tone" | "halftone" => Some(Self::Screentone),
            "eraser" | "erase" => Some(Self::Eraser),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreentonePattern {
    Dot40,
    Dot65,
    DiagLines,
}

impl ScreentonePattern {
    pub const fn next(self) -> Self {
        match self {
            Self::Dot40 => Self::Dot65,
            Self::Dot65 => Self::DiagLines,
            Self::DiagLines => Self::Dot40,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dot40 => "Dot 40%",
            Self::Dot65 => "Dot 65%",
            Self::DiagLines => "Diag Line",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Dot40 => "T:Dot40",
            Self::Dot65 => "T:Dot65",
            Self::DiagLines => "T:Lines",
        }
    }

    /// Pure-integer halftone / Bayer / diagonal-hatch screentone mask test.
    #[inline]
    pub const fn hit(self, x: i32, y: i32) -> bool {
        let mx = x.rem_euclid(6);
        let my = y.rem_euclid(6);
        match self {
            Self::Dot40 => {
                // Classic circular halftone dot on staggered 6x6 screen
                let sx = if (y.div_euclid(6) & 1) == 1 {
                    (mx + 3) % 6
                } else {
                    mx
                };
                let dx = sx - 2;
                let dy = my - 2;
                dx * dx + dy * dy <= 2
            }
            Self::Dot65 => {
                // Denser 4x4 Bayer halftone matrix (threshold 10/16)
                const BAYER4: [[u8; 4]; 4] = [
                    [0, 8, 2, 10],
                    [12, 4, 14, 6],
                    [3, 11, 1, 9],
                    [15, 7, 13, 5],
                ];
                let bx = x.rem_euclid(4) as usize;
                let by = y.rem_euclid(4) as usize;
                BAYER4[by][bx] < 10
            }
            Self::DiagLines => {
                // Crisp 45-degree manga diagonal tone hatching
                let m = (x + y).rem_euclid(5);
                m == 0 || m == 1
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymmetryMode {
    Off,
    VerticalMirror,
    Radial4Way,
}

impl SymmetryMode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::VerticalMirror => "Vertical Mirror",
            Self::Radial4Way => "Radial 4-Way",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::VerticalMirror => "Mirror",
            Self::Radial4Way => "Rad4",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::VerticalMirror => "vertical_mirror",
            Self::Radial4Way => "radial_4way",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" => Some(Self::Off),
            "vertical_mirror" | "mirror" | "vertical" => Some(Self::VerticalMirror),
            "radial_4way" | "radial" | "rad4" => Some(Self::Radial4Way),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelPreset {
    SinglePage,
    TwoPanelSplit,
    Action3Panel,
    FourKomaGrid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelBox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl PanelPreset {
    pub const ALL: [Self; 4] = [
        Self::SinglePage,
        Self::TwoPanelSplit,
        Self::Action3Panel,
        Self::FourKomaGrid,
    ];

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::SinglePage,
            1 => Self::TwoPanelSplit,
            2 => Self::Action3Panel,
            _ => Self::FourKomaGrid,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::SinglePage => "Single Page",
            Self::TwoPanelSplit => "2-Panel Split",
            Self::Action3Panel => "Action 3-Panel",
            Self::FourKomaGrid => "4-Koma Grid",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::SinglePage => "Single Page",
            Self::TwoPanelSplit => "2-Panel Split",
            Self::Action3Panel => "Action 3-Pnl",
            Self::FourKomaGrid => "4-Koma Grid",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::SinglePage => "single_page",
            Self::TwoPanelSplit => "two_panel_split",
            Self::Action3Panel => "action_3panel",
            Self::FourKomaGrid => "four_koma_grid",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "single_page" | "single" | "1" => Some(Self::SinglePage),
            "two_panel_split" | "2panel" | "split" | "2" => Some(Self::TwoPanelSplit),
            "action_3panel" | "action" | "3panel" | "3" => Some(Self::Action3Panel),
            "four_koma_grid" | "4koma" | "grid" | "4" => Some(Self::FourKomaGrid),
            _ => None,
        }
    }

    /// Exact manga panel frame rectangles inside the `400 x 320` page.
    pub fn panels(self) -> Vec<PanelBox> {
        match self {
            Self::SinglePage => vec![PanelBox {
                x: 12,
                y: 12,
                w: 376,
                h: 296,
            }],
            Self::TwoPanelSplit => vec![
                PanelBox {
                    x: 12,
                    y: 12,
                    w: 376,
                    h: 142,
                },
                PanelBox {
                    x: 12,
                    y: 166,
                    w: 376,
                    h: 142,
                },
            ],
            Self::Action3Panel => vec![
                PanelBox {
                    x: 12,
                    y: 12,
                    w: 376,
                    h: 164,
                },
                PanelBox {
                    x: 12,
                    y: 186,
                    w: 204,
                    h: 122,
                },
                PanelBox {
                    x: 226,
                    y: 186,
                    w: 162,
                    h: 122,
                },
            ],
            Self::FourKomaGrid => vec![
                PanelBox {
                    x: 12,
                    y: 12,
                    w: 183,
                    h: 143,
                },
                PanelBox {
                    x: 205,
                    y: 12,
                    w: 183,
                    h: 143,
                },
                PanelBox {
                    x: 12,
                    y: 165,
                    w: 183,
                    h: 143,
                },
                PanelBox {
                    x: 205,
                    y: 165,
                    w: 183,
                    h: 143,
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
}

impl BlendMode {
    pub const fn next(self) -> Self {
        match self {
            Self::Normal => Self::Multiply,
            Self::Multiply => Self::Screen,
            Self::Screen => Self::Normal,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiply",
            Self::Screen => "Screen",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "normal" => Some(Self::Normal),
            "multiply" => Some(Self::Multiply),
            "screen" => Some(Self::Screen),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Swatch {
    pub name: &'static str,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Swatch {
    pub const fn new(name: &'static str, r: u8, g: u8, b: u8) -> Self {
        Self { name, r, g, b }
    }

    #[inline]
    pub const fn to_argb(self) -> u32 {
        RgbaImage::pack(self.r, self.g, self.b, 255)
    }

    pub fn hex_string(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// 16 curated illustration & manga swatches (Sumi ink, non-photo blue, anime washes).
pub const DEFAULT_PALETTE: [Swatch; PALETTE_SLOTS] = [
    Swatch::new("Sumi Ink", 20, 21, 28),
    Swatch::new("Charcoal", 52, 58, 74),
    Swatch::new("Slate Gray", 122, 130, 150),
    Swatch::new("Paper White", 252, 249, 242),
    Swatch::new("Sketch Blue", 77, 166, 255),
    Swatch::new("Cobalt Sky", 37, 99, 235),
    Swatch::new("Cerulean", 14, 165, 233),
    Swatch::new("Mint Teal", 20, 184, 166),
    Swatch::new("Crimson Ink", 220, 38, 38),
    Swatch::new("Sunset Coral", 249, 115, 22),
    Swatch::new("Golden Amber", 245, 158, 11),
    Swatch::new("Sakura Pink", 244, 114, 182),
    Swatch::new("Warm Skin", 252, 215, 189),
    Swatch::new("Blush Tone", 232, 157, 132),
    Swatch::new("Violet Shade", 124, 58, 237),
    Swatch::new("Forest Sage", 22, 163, 74),
];

#[inline]
pub const fn next_layer_opacity(cur: u8) -> u8 {
    match cur {
        0..=37 => 50,
        38..=62 => 75,
        63..=87 => 100,
        _ => 25,
    }
}

#[derive(Debug, Clone)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub opacity: u8, // 25, 50, 75, 100
    pub blend: BlendMode,
    pub pixels: Vec<u32>,
}

impl Layer {
    pub fn new(name: &str, fill: u32, opacity: u8, blend: BlendMode) -> Self {
        Self {
            name: String::from(name),
            visible: true,
            opacity,
            blend,
            pixels: vec![fill; CANVAS_LEN],
        }
    }

    pub fn clear(&mut self, fill: u32) {
        self.pixels.fill(fill);
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32) -> u32 {
        if x >= 0 && y >= 0 && (x as usize) < CANVAS_W && (y as usize) < CANVAS_H {
            self.pixels[(y as usize) * CANVAS_W + (x as usize)]
        } else {
            TRANSPARENT
        }
    }

    #[cfg(test)]
    pub fn non_empty_count(&self) -> usize {
        self.pixels.iter().filter(|&&p| (p >> 24) != 0).count()
    }

    pub fn flip_horizontal(&mut self) {
        for y in 0..CANVAS_H {
            let row = &mut self.pixels[y * CANVAS_W..(y + 1) * CANVAS_W];
            row.reverse();
        }
    }
}

/// Lossless RLE encoding `(count, pixel)` for compact heap-safe undo & `.ink.json`.
pub fn rle_encode(pixels: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::with_capacity(pixels.len() / 16 + 16);
    let mut i = 0;
    while i < pixels.len() {
        let px = pixels[i];
        let mut run: u32 = 1;
        while i + (run as usize) < pixels.len() && pixels[i + (run as usize)] == px {
            run += 1;
        }
        out.push((run, px));
        i += run as usize;
    }
    out
}

/// Decode RLE runs into an exact `expected_len`-element pixel buffer.
pub fn rle_decode(runs: &[(u32, u32)], expected_len: usize) -> Vec<u32> {
    let mut out = Vec::with_capacity(expected_len);
    for &(count, px) in runs {
        let rem = expected_len.saturating_sub(out.len());
        let n = (count as usize).min(rem);
        if n == 0 {
            break;
        }
        out.resize(out.len() + n, px);
    }
    if out.len() < expected_len {
        out.resize(expected_len, TRANSPARENT);
    }
    out
}

/// Straight-alpha source-over blending of `src` onto `dst` (`0xAARRGGBB`, pure integer).
#[inline]
pub fn alpha_over(dst: u32, sr: u8, sg: u8, sb: u8, sa: u8) -> u32 {
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return RgbaImage::pack(sr, sg, sb, 255);
    }
    let (dr, dg, db, da) = RgbaImage::unpack(dst);
    if da == 0 {
        return RgbaImage::pack(sr, sg, sb, sa);
    }
    let sa32 = sa as u32;
    let da32 = da as u32;
    let inv_sa = 255 - sa32;
    let out_a = sa32 + div255(da32 * inv_sa);
    if out_a == 0 {
        return TRANSPARENT;
    }
    let da_term = div255(da32 * inv_sa);
    let r = (sr as u32 * sa32 + dr as u32 * da_term + out_a / 2) / out_a;
    let g = (sg as u32 * sa32 + dg as u32 * da_term + out_a / 2) / out_a;
    let b = (sb as u32 * sa32 + db as u32 * da_term + out_a / 2) / out_a;
    RgbaImage::pack(
        r.min(255) as u8,
        g.min(255) as u8,
        b.min(255) as u8,
        out_a.min(255) as u8,
    )
}

/// Pure-integer multi-blend pixel compositing (`Normal`, `Multiply`, `Screen`).
#[inline]
pub fn blend_pixel(dst: u32, src: u32, layer_opacity_pct: u8, mode: BlendMode) -> u32 {
    let (sr, sg, sb, sa) = RgbaImage::unpack(src);
    if sa == 0 || layer_opacity_pct == 0 {
        return dst;
    }
    let eff_a = ((sa as u32 * layer_opacity_pct as u32 + 50) / 100).min(255) as u8;
    if eff_a == 0 {
        return dst;
    }
    let (dr, dg, db, da) = RgbaImage::unpack(dst);
    if da == 0 {
        return RgbaImage::pack(sr, sg, sb, eff_a);
    }
    let (br, bg, bb) = match mode {
        BlendMode::Normal => (sr, sg, sb),
        BlendMode::Multiply => (
            div255(sr as u32 * dr as u32) as u8,
            div255(sg as u32 * dg as u32) as u8,
            div255(sb as u32 * db as u32) as u8,
        ),
        BlendMode::Screen => (
            (255 - div255((255 - sr as u32) * (255 - dr as u32))) as u8,
            (255 - div255((255 - sg as u32) * (255 - dg as u32))) as u8,
            (255 - div255((255 - sb as u32) * (255 - db as u32))) as u8,
        ),
    };
    alpha_over(dst, br, bg, bb, eff_a)
}

/// Composite all 4 visible layers + crisp manga panel gutters & borders into `out`.
pub fn composite_layers_into(
    layers: &[Layer; LAYER_COUNT],
    panel_preset: PanelPreset,
    out: &mut Vec<u32>,
) {
    if out.len() != CANVAS_LEN {
        out.resize(CANVAS_LEN, TRANSPARENT);
    }
    // Base fill: if Paper/BG is visible at 100% Normal, copy fast; else start transparent.
    if layers[LAYER_PAPER].visible
        && layers[LAYER_PAPER].opacity == 100
        && layers[LAYER_PAPER].blend == BlendMode::Normal
    {
        out.copy_from_slice(&layers[LAYER_PAPER].pixels);
    } else {
        out.fill(TRANSPARENT);
        if layers[LAYER_PAPER].visible {
            let op = layers[LAYER_PAPER].opacity;
            let mode = layers[LAYER_PAPER].blend;
            for (dst, &src) in out.iter_mut().zip(layers[LAYER_PAPER].pixels.iter()) {
                if (src >> 24) != 0 {
                    *dst = blend_pixel(*dst, src, op, mode);
                }
            }
        }
    }

    for layer in &layers[1..] {
        if !layer.visible || layer.opacity == 0 {
            continue;
        }
        let op = layer.opacity;
        let mode = layer.blend;
        for (dst, &src) in out.iter_mut().zip(layer.pixels.iter()) {
            if (src >> 24) != 0 {
                *dst = blend_pixel(*dst, src, op, mode);
            }
        }
    }

    apply_panel_preset_borders(panel_preset, out);
}

/// Render crisp manga gutters (outside panel boxes) and 3px black panel borders onto `out`.
pub fn apply_panel_preset_borders(preset: PanelPreset, out: &mut [u32]) {
    let panels = preset.panels();
    // 1. Clean comic gutter mask outside all panel rectangles
    for y in 0..CANVAS_H as i32 {
        let row_off = (y as usize) * CANVAS_W;
        for x in 0..CANVAS_W as i32 {
            let mut inside = false;
            for p in &panels {
                if x >= p.x && x < p.x + p.w && y >= p.y && y < p.y + p.h {
                    inside = true;
                    break;
                }
            }
            if !inside {
                out[row_off + x as usize] = GUTTER_WHITE;
            }
        }
    }

    // 2. Crisp 3px sumi-black ink borders around each manga panel
    let thick = 3i32;
    for p in &panels {
        let x0 = p.x.max(0);
        let y0 = p.y.max(0);
        let x1 = (p.x + p.w).min(CANVAS_W as i32);
        let y1 = (p.y + p.h).min(CANVAS_H as i32);
        // Top & bottom borders
        for t in 0..thick {
            if y0 + t < y1 {
                let row = ((y0 + t) as usize) * CANVAS_W;
                for x in x0..x1 {
                    out[row + x as usize] = INK_BLACK;
                }
            }
            if y1 - 1 - t >= y0 {
                let row = ((y1 - 1 - t) as usize) * CANVAS_W;
                for x in x0..x1 {
                    out[row + x as usize] = INK_BLACK;
                }
            }
        }
        // Left & right borders
        for y in y0..y1 {
            let row = (y as usize) * CANVAS_W;
            for t in 0..thick {
                if x0 + t < x1 {
                    out[row + (x0 + t) as usize] = INK_BLACK;
                }
                if x1 - 1 - t >= x0 {
                    out[row + (x1 - 1 - t) as usize] = INK_BLACK;
                }
            }
        }
    }
}
