//! Multi-layer raster compositor, masks, non-destructive adjustments, drawing tools,
//! convolution/color filters, and bounded-memory Undo/Redo engine for PhotoStudio Pro.
//!
//! 100% original MIT-licensed, `no_std + alloc`, zero floating-point arithmetic,
//! heap-allocated pixel buffers safe for FreeModOS's 64 KiB bare-metal user stack.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use studio_io::RgbaImage;

pub const DEFAULT_CANVAS_W: u32 = 320;
pub const DEFAULT_CANVAS_H: u32 = 240;
pub const MAX_CANVAS_DIM: u32 = 1024;
pub const MAX_LAYERS: usize = 16;
pub const MAX_HISTORY: usize = 16;
/// Soft cap on total undo/redo buffer bytes so bare-metal slab VMAs never exhaust.
const MAX_HISTORY_BYTES: usize = 12 * 1024 * 1024;

#[inline]
pub const fn pack_argb(r: u8, g: u8, b: u8, a: u8) -> u32 {
    RgbaImage::pack(r, g, b, a)
}

#[inline]
pub const fn unpack_argb(px: u32) -> (u8, u8, u8, u8) {
    RgbaImage::unpack(px)
}

#[inline]
pub const fn div255(x: u32) -> u32 {
    let t = x + 128;
    (t + (t >> 8)) >> 8
}

#[inline]
pub fn isqrt_u32(n: u32) -> u32 {
    if n == 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) >> 1;
    while y < x {
        x = y;
        y = (x + n / x) >> 1;
    }
    x
}

// ============================================================================
// Blend Modes (Adobe Photoshop 4-byte PSD keys + integer W3C formulas)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    SoftLight,
    Difference,
    Darken,
    Lighten,
}

impl BlendMode {
    #[cfg_attr(target_os = "none", allow(dead_code))]
    pub const ALL: [BlendMode; 8] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Darken,
        BlendMode::Lighten,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiply",
            Self::Screen => "Screen",
            Self::Overlay => "Overlay",
            Self::SoftLight => "Soft Light",
            Self::Difference => "Difference",
            Self::Darken => "Darken",
            Self::Lighten => "Lighten",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Normal => "NORM",
            Self::Multiply => "MUL",
            Self::Screen => "SCRN",
            Self::Overlay => "OVER",
            Self::SoftLight => "SOFT",
            Self::Difference => "DIFF",
            Self::Darken => "DARK",
            Self::Lighten => "LITE",
        }
    }

    pub const fn psd_key(self) -> [u8; 4] {
        match self {
            Self::Normal => *b"norm",
            Self::Multiply => *b"mul ",
            Self::Screen => *b"scrn",
            Self::Overlay => *b"over",
            Self::SoftLight => *b"sLit",
            Self::Difference => *b"diff",
            Self::Darken => *b"dark",
            Self::Lighten => *b"lite",
        }
    }

    pub fn from_psd_key(key: [u8; 4]) -> Self {
        match &key {
            b"mul " => Self::Multiply,
            b"scrn" => Self::Screen,
            b"over" => Self::Overlay,
            b"sLit" => Self::SoftLight,
            b"diff" => Self::Difference,
            b"dark" => Self::Darken,
            b"lite" => Self::Lighten,
            _ => Self::Normal,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Normal => Self::Multiply,
            Self::Multiply => Self::Screen,
            Self::Screen => Self::Overlay,
            Self::Overlay => Self::SoftLight,
            Self::SoftLight => Self::Difference,
            Self::Difference => Self::Darken,
            Self::Darken => Self::Lighten,
            Self::Lighten => Self::Normal,
        }
    }

    #[cfg_attr(target_os = "none", allow(dead_code))]
    pub const fn prev(self) -> Self {
        match self {
            Self::Normal => Self::Lighten,
            Self::Multiply => Self::Normal,
            Self::Screen => Self::Multiply,
            Self::Overlay => Self::Screen,
            Self::SoftLight => Self::Overlay,
            Self::Difference => Self::SoftLight,
            Self::Darken => Self::Difference,
            Self::Lighten => Self::Darken,
        }
    }

    #[inline]
    pub fn blend_channel(self, dst: u8, src: u8) -> u8 {
        let d = dst as u32;
        let s = src as u32;
        match self {
            Self::Normal => src,
            Self::Multiply => div255(d * s) as u8,
            Self::Screen => (255 - div255((255 - d) * (255 - s))) as u8,
            Self::Overlay => {
                if d < 128 {
                    div255(2 * d * s) as u8
                } else {
                    (255 - div255(2 * (255 - d) * (255 - s))) as u8
                }
            }
            Self::SoftLight => {
                if s <= 128 {
                    let sub = ((255 - 2 * s) * d * (255 - d) + 32512) / 65025;
                    d.saturating_sub(sub) as u8
                } else {
                    let dd = isqrt_u32(d * 255).min(255);
                    let add = ((2 * s - 255) * dd.saturating_sub(d) + 127) / 255;
                    (d + add).min(255) as u8
                }
            }
            Self::Difference => {
                if d >= s {
                    (d - s) as u8
                } else {
                    (s - d) as u8
                }
            }
            Self::Darken => dst.min(src),
            Self::Lighten => dst.max(src),
        }
    }
}

/// Exact integer W3C Porter-Duff `source-over` compositing with Photoshop blend mode.
#[inline]
pub fn composite_pixel(dst: u32, sr: u8, sg: u8, sb: u8, sa: u8, mode: BlendMode) -> u32 {
    if sa == 0 {
        return dst;
    }
    let (dr, dg, db, da) = unpack_argb(dst);
    if da == 0 {
        return pack_argb(sr, sg, sb, sa);
    }
    let sa32 = sa as u32;
    let da32 = da as u32;
    let out_a = sa32 + da32 - div255(sa32 * da32);
    if out_a == 0 {
        return 0;
    }

    let br = mode.blend_channel(dr, sr) as u32;
    let bg = mode.blend_channel(dg, sg) as u32;
    let bb = mode.blend_channel(db, sb) as u32;

    let inv_da = 255 - da32;
    let inv_sa = 255 - sa32;
    let denom = out_a * 255;
    let half = denom >> 1;

    let r_num = inv_da * sa32 * (sr as u32) + da32 * sa32 * br + da32 * inv_sa * (dr as u32);
    let g_num = inv_da * sa32 * (sg as u32) + da32 * sa32 * bg + da32 * inv_sa * (dg as u32);
    let b_num = inv_da * sa32 * (sb as u32) + da32 * sa32 * bb + da32 * inv_sa * (db as u32);

    let or = ((r_num + half) / denom).min(255) as u8;
    let og = ((g_num + half) / denom).min(255) as u8;
    let ob = ((b_num + half) / denom).min(255) as u8;
    pack_argb(or, og, ob, out_a.min(255) as u8)
}

// ============================================================================
// Non-Destructive Layer Adjustments (pure integer LUT + HSV math)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerAdjustments {
    pub brightness: i16, // -100..=100
    pub contrast: i16,   // -100..=100
    pub saturation: i16, // -100..=100
    pub hue_shift: i16,  // -180..=180
    pub gamma_pct: u16,  // 20..=300 (100 = 1.00)
}

impl Default for LayerAdjustments {
    fn default() -> Self {
        Self::identity()
    }
}

impl LayerAdjustments {
    pub const fn identity() -> Self {
        Self {
            brightness: 0,
            contrast: 0,
            saturation: 0,
            hue_shift: 0,
            gamma_pct: 100,
        }
    }

    pub const fn is_identity(self) -> bool {
        self.brightness == 0
            && self.contrast == 0
            && self.saturation == 0
            && self.hue_shift == 0
            && self.gamma_pct == 100
    }

    /// Build a 256-entry integer LUT combining gamma, brightness, and contrast.
    pub fn build_channel_lut(self) -> [u8; 256] {
        let mut lut = [0u8; 256];
        let bright_add = (self.brightness as i32 * 255) / 100;
        // Contrast factor in Q8 fixed-point (256 = 1.0x; +100 -> 3.0x; -100 -> 0.0x)
        let contrast_q8 = if self.contrast >= 0 {
            256 + (self.contrast as i32 * 512) / 100
        } else {
            (256 * (100 + self.contrast as i32)) / 100
        };
        let gamma_pct = self.gamma_pct.clamp(20, 300) as i32;

        for i in 0..256 {
            let mut v = i as i32;
            // Pure-integer monotonic gamma curve approximation:
            // For normalized t = v/255, g = 100/gamma_pct:
            // Smooth Schlick rational bias: t / (t + (1-t) * b) where b = gamma_pct/100
            // Exact at 0 and 255, strictly monotonic, matches power curve closely with zero floats.
            if gamma_pct != 100 && v > 0 && v < 255 {
                // Using Schlick bias: y = (v * 100 * 255) / (v * 100 + (255 - v) * gamma_pct)
                // Higher gamma_pct (>100) darkens midtones; wait: in Photoshop gamma > 1.0 brightens!
                // Specifically out = in^(1/gamma): gamma=2.0 -> 0.5^(0.5)=0.707 (brighter!).
                // In Schlick bias: out = (v * gamma_pct * 255) / (v * gamma_pct + (255 - v) * 100).
                // Check: v=128, gamma_pct=200 => (128*200*255)/(128*200 + 127*100) = 6528000/38300 = 170 (~180).
                // Check: v=128, gamma_pct=50  => (128*50*255)/(128*50 + 127*100)  = 1632000/19100 = 85 (~64).
                let num = v * gamma_pct * 255;
                let den = v * gamma_pct + (255 - v) * 100;
                v = if den > 0 { (num + den / 2) / den } else { v };
            }
            v += bright_add;
            v = 128 + (((v - 128) * contrast_q8 + 128) >> 8);
            lut[i] = v.clamp(0, 255) as u8;
        }
        lut
    }

    #[inline]
    pub fn apply_rgb_with_lut(self, r: u8, g: u8, b: u8, lut: &[u8; 256]) -> (u8, u8, u8) {
        let mut rr = lut[r as usize];
        let mut gg = lut[g as usize];
        let mut bb = lut[b as usize];

        if self.hue_shift != 0 {
            let (h, s, v) = rgb_to_hsv(rr, gg, bb);
            let nh = ((h as i32 + self.hue_shift as i32).rem_euclid(360)) as u16;
            let (nr, ng, nb) = hsv_to_rgb(nh, s, v);
            rr = nr;
            gg = ng;
            bb = nb;
        }

        if self.saturation != 0 {
            // Luma-preserving saturation adjustment (Rec.601 integer weights)
            let luma = ((77 * rr as i32 + 150 * gg as i32 + 29 * bb as i32) >> 8) as i32;
            let sat_q8 = 256 + (self.saturation as i32 * 256) / 100;
            rr = (luma + (((rr as i32 - luma) * sat_q8) >> 8)).clamp(0, 255) as u8;
            gg = (luma + (((gg as i32 - luma) * sat_q8) >> 8)).clamp(0, 255) as u8;
            bb = (luma + (((bb as i32 - luma) * sat_q8) >> 8)).clamp(0, 255) as u8;
        }

        (rr, gg, bb)
    }
}

/// Pure-integer RGB (0..255) -> HSV (H: 0..359, S: 0..255, V: 0..255).
pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (u16, u8, u8) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let v = max;
    let delta = max - min;
    if delta == 0 || max == 0 {
        return (0, 0, v);
    }
    let s = (((delta as u32) * 255 + (max as u32) / 2) / (max as u32)).min(255) as u8;
    let d = delta as i32;
    let h_raw = if max == r {
        (60 * (g as i32 - b as i32)) / d
    } else if max == g {
        120 + (60 * (b as i32 - r as i32)) / d
    } else {
        240 + (60 * (r as i32 - g as i32)) / d
    };
    let h = h_raw.rem_euclid(360) as u16;
    (h, s, v)
}

/// Pure-integer HSV (H: 0..359, S: 0..255, V: 0..255) -> RGB (0..255).
pub fn hsv_to_rgb(h: u16, s: u8, v: u8) -> (u8, u8, u8) {
    if s == 0 {
        return (v, v, v);
    }
    let h = h % 360;
    let sector = h / 60;
    let rem = (h % 60) as u32; // 0..59
    let v32 = v as u32;
    let s32 = s as u32;

    let p = (v32 * (255 - s32) + 127) / 255;
    let q = (v32 * (255 * 60 - s32 * rem) + 7650) / (255 * 60);
    let t = (v32 * (255 * 60 - s32 * (60 - rem)) + 7650) / (255 * 60);

    match sector {
        0 => (v, t as u8, p as u8),
        1 => (q as u8, v, p as u8),
        2 => (p as u8, v, t as u8),
        3 => (p as u8, q as u8, v),
        4 => (t as u8, p as u8, v),
        _ => (v, p as u8, q as u8),
    }
}

// ============================================================================
// Layer, Tools, Filters, Selection, Histogram
// ============================================================================

#[derive(Debug, Clone)]
pub struct Layer {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: u8, // 0..=100
    pub blend_mode: BlendMode,
    pub pixels: Vec<u32>,
    pub mask: Option<Vec<u8>>,
    pub adjustments: LayerAdjustments,
}

impl Layer {
    pub fn new(id: u32, name: impl Into<String>, width: u32, height: u32, fill: u32) -> Self {
        let n = (width as usize) * (height as usize);
        Self {
            id,
            name: name.into(),
            visible: true,
            locked: false,
            opacity: 100,
            blend_mode: BlendMode::Normal,
            pixels: vec![fill; n],
            mask: None,
            adjustments: LayerAdjustments::identity(),
        }
    }

    pub fn psd_opacity_u8(&self) -> u8 {
        ((self.opacity.min(100) as u16 * 255 + 50) / 100) as u8
    }

    pub fn set_opacity_from_u8(&mut self, alpha_255: u8) {
        self.opacity = ((alpha_255 as u16 * 100 + 127) / 255).min(100) as u8;
    }

    /// Produce baked RGBA pixels with non-destructive adjustments applied (mask kept separate or baked).
    pub fn baked_pixels(&self, apply_mask: bool) -> Vec<u32> {
        let mut out = self.pixels.clone();
        if !self.adjustments.is_identity() {
            let lut = self.adjustments.build_channel_lut();
            for px in &mut out {
                let (r, g, b, a) = unpack_argb(*px);
                let (nr, ng, nb) = self.adjustments.apply_rgb_with_lut(r, g, b, &lut);
                *px = pack_argb(nr, ng, nb, a);
            }
        }
        if apply_mask {
            if let Some(ref mask) = self.mask {
                for (px, &m) in out.iter_mut().zip(mask.iter()) {
                    let (r, g, b, a) = unpack_argb(*px);
                    let na = div255(a as u32 * m as u32) as u8;
                    *px = pack_argb(r, g, b, na);
                }
            }
        }
        out
    }

    fn approx_bytes(&self) -> usize {
        self.pixels.len() * 4 + self.mask.as_ref().map_or(0, |m| m.len())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Brush,
    Eraser,
    Fill,
    Eyedropper,
    Rect,
    Ellipse,
    Line,
    SelectRect,
    Move,
}

impl Tool {
    pub const ALL: [Tool; 9] = [
        Tool::Brush,
        Tool::Eraser,
        Tool::Fill,
        Tool::Eyedropper,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Line,
        Tool::SelectRect,
        Tool::Move,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Brush => "Brush (B)",
            Self::Eraser => "Eraser (E)",
            Self::Fill => "Fill (G)",
            Self::Eyedropper => "Dropper (I)",
            Self::Rect => "Rect (U)",
            Self::Ellipse => "Ellipse (O)",
            Self::Line => "Line (L)",
            Self::SelectRect => "Select (M)",
            Self::Move => "Move (V)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Brush => "B:Brsh",
            Self::Eraser => "E:Eras",
            Self::Fill => "G:Fill",
            Self::Eyedropper => "I:Pick",
            Self::Rect => "U:Rect",
            Self::Ellipse => "O:Ellp",
            Self::Line => "L:Line",
            Self::SelectRect => "M:Sel",
            Self::Move => "V:Move",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    GaussianBlur3,
    GaussianBlur5,
    Sharpen,
    Emboss,
    EdgeDetect,
    Grayscale,
    Sepia,
    Invert,
    AutoLevels,
    FlipH,
    FlipV,
    Rotate90Cw,
}

impl FilterKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::GaussianBlur3 => "Gaussian Blur 3x3",
            Self::GaussianBlur5 => "Gaussian Blur 5x5",
            Self::Sharpen => "Sharpen",
            Self::Emboss => "Emboss",
            Self::EdgeDetect => "Edge Detect",
            Self::Grayscale => "Grayscale",
            Self::Sepia => "Sepia",
            Self::Invert => "Invert",
            Self::AutoLevels => "Auto Levels",
            Self::FlipH => "Flip Horizontal",
            Self::FlipV => "Flip Vertical",
            Self::Rotate90Cw => "Rotate 90 CW",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl SelectionRect {
    pub fn from_points(x0: i32, y0: i32, x1: i32, y1: i32, cw: u32, ch: u32) -> Option<Self> {
        let min_x = x0.min(x1).clamp(0, cw as i32 - 1) as u32;
        let max_x = x0.max(x1).clamp(0, cw as i32 - 1) as u32;
        let min_y = y0.min(y1).clamp(0, ch as i32 - 1) as u32;
        let max_y = y0.max(y1).clamp(0, ch as i32 - 1) as u32;
        let w = max_x - min_x + 1;
        let h = max_y - min_y + 1;
        if w >= 2 && h >= 2 {
            Some(Self { x: min_x, y: min_y, w, h })
        } else {
            None
        }
    }

    #[inline]
    pub const fn contains(self, x: u32, y: u32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Debug, Clone)]
pub struct Histogram {
    pub r_bins: [u16; 32],
    pub g_bins: [u16; 32],
    pub b_bins: [u16; 32],
    pub max_bin: u16,
    pub mean_r: u8,
    pub mean_g: u8,
    pub mean_b: u8,
}

impl Histogram {
    pub fn compute(img: &RgbaImage) -> Self {
        let mut r_cnt = [0u32; 32];
        let mut g_cnt = [0u32; 32];
        let mut b_cnt = [0u32; 32];
        let mut sum_r = 0u64;
        let mut sum_g = 0u64;
        let mut sum_b = 0u64;
        let mut n = 0u64;
        for &px in &img.pixels {
            let (r, g, b, a) = unpack_argb(px);
            if a == 0 {
                continue;
            }
            r_cnt[(r >> 3) as usize] += 1;
            g_cnt[(g >> 3) as usize] += 1;
            b_cnt[(b >> 3) as usize] += 1;
            sum_r += r as u64;
            sum_g += g as u64;
            sum_b += b as u64;
            n += 1;
        }
        let mut max_raw = 1u32;
        for i in 0..32 {
            max_raw = max_raw.max(r_cnt[i]).max(g_cnt[i]).max(b_cnt[i]);
        }
        let mut r_bins = [0u16; 32];
        let mut g_bins = [0u16; 32];
        let mut b_bins = [0u16; 32];
        let mut max_bin = 1u16;
        for i in 0..32 {
            r_bins[i] = ((r_cnt[i] * 1000) / max_raw).min(1000) as u16;
            g_bins[i] = ((g_cnt[i] * 1000) / max_raw).min(1000) as u16;
            b_bins[i] = ((b_cnt[i] * 1000) / max_raw).min(1000) as u16;
            max_bin = max_bin.max(r_bins[i]).max(g_bins[i]).max(b_bins[i]);
        }
        let denom = n.max(1);
        Self {
            r_bins,
            g_bins,
            b_bins,
            max_bin,
            mean_r: (sum_r / denom) as u8,
            mean_g: (sum_g / denom) as u8,
            mean_b: (sum_b / denom) as u8,
        }
    }
}

// ============================================================================
// Heap-Allocated Compact Undo/Redo History
// ============================================================================

#[derive(Debug, Clone)]
enum HistorySnapshot {
    /// Fast single-layer snapshot for paint/erase/fill/shapes/move/filters/mask edits.
    SingleLayer {
        index: usize,
        layer: Box<Layer>,
        editing_mask: bool,
        selection: Option<SelectionRect>,
    },
    /// Full document snapshot for structural operations (add/del/merge/reorder/crop/rotate/resize).
    FullDoc(Box<FullDocState>),
}

#[derive(Debug, Clone)]
struct FullDocState {
    width: u32,
    height: u32,
    layers: Vec<Layer>,
    active_layer: usize,
    editing_mask: bool,
    selection: Option<SelectionRect>,
}

impl HistorySnapshot {
    fn approx_bytes(&self) -> usize {
        match self {
            Self::SingleLayer { layer, .. } => layer.approx_bytes(),
            Self::FullDoc(doc) => doc.layers.iter().map(Layer::approx_bytes).sum(),
        }
    }
}

// ============================================================================
// Multi-Layer Document
// ============================================================================

#[derive(Debug, Clone)]
pub struct Document {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<Layer>,
    pub active_layer: usize,
    pub editing_mask: bool,
    pub selection: Option<SelectionRect>,
    next_layer_id: u32,
    undo_stack: Vec<HistorySnapshot>,
    redo_stack: Vec<HistorySnapshot>,
}

impl Document {
    pub fn new_blank(width: u32, height: u32, bg_color: u32) -> Self {
        let w = width.clamp(8, MAX_CANVAS_DIM);
        let h = height.clamp(8, MAX_CANVAS_DIM);
        let bg = Layer::new(1, "Background", w, h, bg_color);
        Self {
            width: w,
            height: h,
            layers: vec![bg],
            active_layer: 0,
            editing_mask: false,
            selection: None,
            next_layer_id: 2,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn from_layers(width: u32, height: u32, mut layers: Vec<Layer>) -> Self {
        let w = width.clamp(1, MAX_CANVAS_DIM);
        let h = height.clamp(1, MAX_CANVAS_DIM);
        if layers.is_empty() {
            layers.push(Layer::new(1, "Background", w, h, pack_argb(255, 255, 255, 255)));
        }
        let mut next_id = 1u32;
        for layer in &mut layers {
            if layer.id == 0 {
                layer.id = next_id;
            }
            next_id = next_id.max(layer.id + 1);
            let want = (w as usize) * (h as usize);
            layer.pixels.resize(want, 0);
            if let Some(ref mut m) = layer.mask {
                m.resize(want, 255);
            }
        }
        let active_layer = layers.len() - 1;
        Self {
            width: w,
            height: h,
            layers,
            active_layer,
            editing_mask: false,
            selection: None,
            next_layer_id: next_id,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// Built-in vibrant 4-layer showcase artwork demonstrating gradients, silhouettes,
    /// `Screen` blend mode radial glow, and masked geometric overlay!
    pub fn new_showcase() -> Self {
        let w = DEFAULT_CANVAS_W;
        let h = DEFAULT_CANVAS_H;

        // Layer 1: "Sky Gradient" — twilight purple -> magenta -> warm amber horizon
        let mut sky = Layer::new(1, "Sky Gradient", w, h, pack_argb(16, 20, 48, 255));
        for y in 0..h {
            let t = (y * 255) / (h - 1);
            let (r, g, b) = if t < 130 {
                let u = (t * 255) / 130;
                (
                    (18 + (u * 78) / 255) as u8,
                    (22 + (u * 26) / 255) as u8,
                    (64 + (u * 66) / 255) as u8,
                )
            } else {
                let u = ((t - 130) * 255) / 125;
                (
                    (96 + (u * 148) / 255) as u8,
                    (48 + (u * 94) / 255) as u8,
                    (130 - (u * 72) / 255) as u8,
                )
            };
            let row = (y as usize) * (w as usize);
            for x in 0..w {
                // Subtle star speckles in upper sky
                let hash = ((x.wrapping_mul(374761393)) ^ (y.wrapping_mul(668265263)))
                    .wrapping_mul(1274126177);
                let star = y < 105 && (hash & 0x3FF) == 7;
                let px = if star {
                    let br = (180 + ((hash >> 12) & 0x4F)) as u8;
                    pack_argb(br, br, 255, 255)
                } else {
                    pack_argb(r, g, b, 255)
                };
                sky.pixels[row + x as usize] = px;
            }
        }

        // Layer 2: "Mountains" — layered alpine ridge silhouette with atmospheric depth
        let mut mountains = Layer::new(2, "Mountains", w, h, 0);
        for x in 0..w {
            let xi = x as i32;
            // Far ridge (misty indigo)
            let far_y = 148
                - ((xi - 70).abs() * 2 / 7).min(38)
                + ((xi - 210).abs() / 4).min(32)
                - ((xi % 64 - 32).abs() / 4);
            let far_ridge = far_y.clamp(108, 185) as u32;
            // Near ridge (deep slate-navy)
            let peak1 = (46 - ((xi - 92).abs() * 5) / 8).max(0);
            let peak2 = (58 - ((xi - 234).abs() * 5) / 9).max(0);
            let peak3 = (34 - ((xi - 165).abs() * 3) / 5).max(0);
            let near_ridge = (196 - peak1.max(peak2).max(peak3)).clamp(124, 210) as u32;

            for y in far_ridge..h {
                let idx = (y as usize) * (w as usize) + (x as usize);
                if y >= near_ridge {
                    let depth = ((y - near_ridge) * 255) / (h - near_ridge).max(1);
                    let r = (22 - (depth * 10) / 255) as u8;
                    let g = (28 - (depth * 12) / 255) as u8;
                    let b = (52 - (depth * 18) / 255) as u8;
                    mountains.pixels[idx] = pack_argb(r, g, b, 255);
                } else {
                    let mist = ((y - far_ridge) * 255) / (near_ridge - far_ridge).max(1);
                    let r = (56 - (mist * 16) / 255) as u8;
                    let g = (48 - (mist * 12) / 255) as u8;
                    let b = (92 - (mist * 18) / 255) as u8;
                    mountains.pixels[idx] = pack_argb(r, g, b, 245);
                }
            }
        }

        // Layer 3: "Glow Orb" — soft radial sunset sun + halo using Screen blend mode
        let mut orb = Layer::new(3, "Glow Orb", w, h, 0);
        orb.blend_mode = BlendMode::Screen;
        orb.opacity = 92;
        let cx = 166i32;
        let cy = 92i32;
        let halo_r = 76i32;
        let core_r = 24i32;
        for y in 0..h {
            for x in 0..w {
                let dx = x as i32 - cx;
                let dy = y as i32 - cy;
                let d2 = dx * dx + dy * dy;
                if d2 <= halo_r * halo_r {
                    let d = isqrt_u32(d2 as u32) as i32;
                    let idx = (y as usize) * (w as usize) + (x as usize);
                    if d <= core_r {
                        let t = (d * 255) / core_r;
                        let r = 255u8;
                        let g = (250 - (t * 40) / 255) as u8;
                        let b = (210 - (t * 95) / 255) as u8;
                        orb.pixels[idx] = pack_argb(r, g, b, 255);
                    } else {
                        let u = ((halo_r - d) * 255) / (halo_r - core_r);
                        let falloff = (u * u) / 255;
                        let a = ((falloff * 220) / 255).clamp(0, 255) as u8;
                        orb.pixels[idx] = pack_argb(255, 168, 72, a);
                    }
                }
            }
        }

        // Layer 4: "Badge Overlay" — crisp cyan-violet geometric diamond emblem + radial mask
        let mut badge = Layer::new(4, "Badge Overlay", w, h, 0);
        badge.opacity = 90;
        badge.blend_mode = BlendMode::Normal;
        let bx = 264i32;
        let by = 50i32;
        let mut mask = vec![255u8; (w as usize) * (h as usize)];
        for y in 0..h {
            for x in 0..w {
                let dx = (x as i32 - bx).abs();
                let dy = (y as i32 - by).abs();
                let manh = dx + dy;
                let idx = (y as usize) * (w as usize) + (x as usize);
                if manh <= 26 {
                    if manh >= 22 {
                        badge.pixels[idx] = pack_argb(240, 249, 255, 255);
                    } else if manh <= 12 {
                        badge.pixels[idx] = pack_argb(56, 189, 248, 255);
                    } else {
                        let t = ((manh - 12) * 255) / 10;
                        let r = (56 + (t * 110) / 255) as u8;
                        let g = (189 - (t * 70) / 255) as u8;
                        let b = (248 - (t * 20) / 255) as u8;
                        badge.pixels[idx] = pack_argb(r, g, b, 230);
                    }
                }
                // Horizontal ribbon accent along bottom-left with soft fade mask
                if y >= 210 && y < 224 && x >= 16 && x < 156 {
                    let u = ((x - 16) * 255) / 140;
                    badge.pixels[idx] = pack_argb(
                        (56 + (u * 160) / 255) as u8,
                        (189 - (u * 60) / 255) as u8,
                        248,
                        220,
                    );
                    // Feather right side via layer mask!
                    mask[idx] = (255 - (u * 180) / 255) as u8;
                }
            }
        }
        badge.mask = Some(mask);

        Self {
            width: w,
            height: h,
            layers: vec![sky, mountains, orb, badge],
            active_layer: 3,
            editing_mask: false,
            selection: None,
            next_layer_id: 5,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn active(&self) -> &Layer {
        let idx = self.active_layer.min(self.layers.len().saturating_sub(1));
        &self.layers[idx]
    }

    pub fn active_mut(&mut self) -> &mut Layer {
        let idx = self.active_layer.min(self.layers.len().saturating_sub(1));
        self.active_layer = idx;
        &mut self.layers[idx]
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    fn trim_history(&mut self) {
        while self.undo_stack.len() > MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        while self.redo_stack.len() > MAX_HISTORY {
            self.redo_stack.remove(0);
        }
        loop {
            let total: usize = self.undo_stack.iter().map(HistorySnapshot::approx_bytes).sum::<usize>()
                + self.redo_stack.iter().map(HistorySnapshot::approx_bytes).sum::<usize>();
            if total <= MAX_HISTORY_BYTES {
                break;
            }
            if !self.redo_stack.is_empty() {
                self.redo_stack.remove(0);
            } else if self.undo_stack.len() > 1 {
                self.undo_stack.remove(0);
            } else {
                break;
            }
        }
    }

    /// Save current active layer to undo stack before mutating active layer pixels/mask.
    pub fn push_undo_active_layer(&mut self) {
        let idx = self.active_layer.min(self.layers.len() - 1);
        let snap = HistorySnapshot::SingleLayer {
            index: idx,
            layer: Box::new(self.layers[idx].clone()),
            editing_mask: self.editing_mask,
            selection: self.selection,
        };
        self.undo_stack.push(snap);
        self.redo_stack.clear();
        self.trim_history();
    }

    /// Save full document snapshot before structural edits (add/del/merge/reorder/crop/rotate).
    pub fn push_undo_full(&mut self) {
        let snap = HistorySnapshot::FullDoc(Box::new(FullDocState {
            width: self.width,
            height: self.height,
            layers: self.layers.clone(),
            active_layer: self.active_layer,
            editing_mask: self.editing_mask,
            selection: self.selection,
        }));
        self.undo_stack.push(snap);
        self.redo_stack.clear();
        self.trim_history();
    }

    fn apply_snapshot(&mut self, snap: HistorySnapshot) -> HistorySnapshot {
        match snap {
            HistorySnapshot::SingleLayer {
                index,
                layer,
                editing_mask,
                selection,
            } if index < self.layers.len()
                && layer.pixels.len() == (self.width as usize) * (self.height as usize) =>
            {
                let prev = HistorySnapshot::SingleLayer {
                    index,
                    layer: Box::new(core::mem::replace(&mut self.layers[index], *layer)),
                    editing_mask: self.editing_mask,
                    selection: self.selection,
                };
                self.active_layer = index;
                self.editing_mask = editing_mask && self.layers[index].mask.is_some();
                self.selection = selection;
                prev
            }
            HistorySnapshot::SingleLayer { .. } => {
                // Fallback if mismatched (shouldn't happen)
                HistorySnapshot::FullDoc(Box::new(FullDocState {
                    width: self.width,
                    height: self.height,
                    layers: self.layers.clone(),
                    active_layer: self.active_layer,
                    editing_mask: self.editing_mask,
                    selection: self.selection,
                }))
            }
            HistorySnapshot::FullDoc(doc) => {
                let prev = HistorySnapshot::FullDoc(Box::new(FullDocState {
                    width: self.width,
                    height: self.height,
                    layers: core::mem::replace(&mut self.layers, doc.layers),
                    active_layer: self.active_layer,
                    editing_mask: self.editing_mask,
                    selection: self.selection,
                }));
                self.width = doc.width;
                self.height = doc.height;
                self.active_layer = doc.active_layer.min(self.layers.len().saturating_sub(1));
                self.editing_mask = doc.editing_mask && self.active().mask.is_some();
                self.selection = doc.selection;
                prev
            }
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            return false;
        };
        let redo_entry = self.apply_snapshot(snap);
        self.redo_stack.push(redo_entry);
        self.trim_history();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo_stack.pop() else {
            return false;
        };
        let undo_entry = self.apply_snapshot(snap);
        self.undo_stack.push(undo_entry);
        self.trim_history();
        true
    }

    // ------------------------------------------------------------------------
    // Compositor
    // ------------------------------------------------------------------------

    /// Composite all visible layers bottom-to-top into a straight-alpha `RgbaImage`.
    pub fn composite(&self) -> RgbaImage {
        let n = (self.width as usize) * (self.height as usize);
        let mut out = vec![0u32; n];
        for layer in &self.layers {
            if !layer.visible || layer.opacity == 0 {
                continue;
            }
            let op255 = layer.psd_opacity_u8() as u32;
            let has_adj = !layer.adjustments.is_identity();
            let lut = if has_adj {
                layer.adjustments.build_channel_lut()
            } else {
                [0u8; 256]
            };
            let mask_ref = layer.mask.as_deref();
            let mode = layer.blend_mode;

            for i in 0..n {
                let px = layer.pixels[i];
                let (mut r, mut g, mut b, a) = unpack_argb(px);
                if a == 0 {
                    continue;
                }
                let mut sa = a as u32;
                if let Some(m) = mask_ref {
                    sa = div255(sa * m[i] as u32);
                    if sa == 0 {
                        continue;
                    }
                }
                if op255 < 255 {
                    sa = div255(sa * op255);
                    if sa == 0 {
                        continue;
                    }
                }
                if has_adj {
                    let (nr, ng, nb) = layer.adjustments.apply_rgb_with_lut(r, g, b, &lut);
                    r = nr;
                    g = ng;
                    b = nb;
                }
                out[i] = composite_pixel(out[i], r, g, b, sa as u8, mode);
            }
        }
        RgbaImage {
            width: self.width,
            height: self.height,
            pixels: out,
        }
    }

    // ------------------------------------------------------------------------
    // Layer Management
    // ------------------------------------------------------------------------

    pub fn add_layer(&mut self, name: Option<String>) -> bool {
        if self.layers.len() >= MAX_LAYERS {
            return false;
        }
        self.push_undo_full();
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        let lname = name.unwrap_or_else(|| format!("Layer {}", id));
        let insert_at = (self.active_layer + 1).min(self.layers.len());
        self.layers.insert(insert_at, Layer::new(id, lname, self.width, self.height, 0));
        self.active_layer = insert_at;
        self.editing_mask = false;
        true
    }

    pub fn duplicate_active_layer(&mut self) -> bool {
        if self.layers.len() >= MAX_LAYERS {
            return false;
        }
        self.push_undo_full();
        let mut copy = self.active().clone();
        copy.id = self.next_layer_id;
        self.next_layer_id += 1;
        copy.name = format!("{} Copy", copy.name);
        let insert_at = (self.active_layer + 1).min(self.layers.len());
        self.layers.insert(insert_at, copy);
        self.active_layer = insert_at;
        true
    }

    pub fn delete_active_layer(&mut self) -> bool {
        if self.layers.len() <= 1 {
            return false;
        }
        self.push_undo_full();
        self.layers.remove(self.active_layer);
        if self.active_layer >= self.layers.len() {
            self.active_layer = self.layers.len() - 1;
        }
        self.editing_mask = false;
        true
    }

    pub fn move_layer_up(&mut self) -> bool {
        if self.active_layer + 1 >= self.layers.len() {
            return false;
        }
        self.push_undo_full();
        self.layers.swap(self.active_layer, self.active_layer + 1);
        self.active_layer += 1;
        true
    }

    pub fn move_layer_down(&mut self) -> bool {
        if self.active_layer == 0 {
            return false;
        }
        self.push_undo_full();
        self.layers.swap(self.active_layer, self.active_layer - 1);
        self.active_layer -= 1;
        true
    }

    pub fn merge_down(&mut self) -> bool {
        if self.active_layer == 0 || self.layers.len() <= 1 {
            return false;
        }
        self.push_undo_full();
        let top = self.layers.remove(self.active_layer);
        let bot_idx = self.active_layer - 1;
        let n = (self.width as usize) * (self.height as usize);
        let mut base = self.layers[bot_idx].baked_pixels(true);

        if top.visible && top.opacity > 0 {
            let op255 = top.psd_opacity_u8() as u32;
            let top_baked = top.baked_pixels(true);
            for i in 0..n {
                let (r, g, b, a) = unpack_argb(top_baked[i]);
                let sa = div255(a as u32 * op255) as u8;
                base[i] = composite_pixel(base[i], r, g, b, sa, top.blend_mode);
            }
        }
        let bot = &mut self.layers[bot_idx];
        bot.pixels = base;
        bot.mask = None;
        bot.adjustments = LayerAdjustments::identity();
        self.active_layer = bot_idx;
        self.editing_mask = false;
        true
    }

    pub fn flatten_all(&mut self) -> bool {
        if self.layers.len() <= 1 && self.active().adjustments.is_identity() && self.active().mask.is_none() {
            return false;
        }
        self.push_undo_full();
        let merged = self.composite();
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        let mut bg = Layer::new(id, "Background", self.width, self.height, 0);
        bg.pixels = merged.pixels;
        self.layers = vec![bg];
        self.active_layer = 0;
        self.editing_mask = false;
        true
    }

    pub fn toggle_or_add_mask(&mut self) -> &'static str {
        let idx = self.active_layer;
        if self.layers[idx].mask.is_none() {
            self.push_undo_active_layer();
            let n = (self.width as usize) * (self.height as usize);
            self.layers[idx].mask = Some(vec![255u8; n]);
            self.editing_mask = true;
            "Added layer mask (editing mask)"
        } else {
            self.editing_mask = !self.editing_mask;
            if self.editing_mask {
                "Editing layer mask (Brush=white, Eraser=black)"
            } else {
                "Editing layer pixels"
            }
        }
    }

    pub fn apply_or_clear_mask(&mut self, bake: bool) -> bool {
        let idx = self.active_layer;
        if self.layers[idx].mask.is_none() {
            return false;
        }
        self.push_undo_active_layer();
        if bake {
            let baked = self.layers[idx].baked_pixels(true);
            // Only apply mask, keep adjustments intact
            if let Some(mask) = self.layers[idx].mask.take() {
                for (px, &m) in self.layers[idx].pixels.iter_mut().zip(mask.iter()) {
                    let (r, g, b, a) = unpack_argb(*px);
                    *px = pack_argb(r, g, b, div255(a as u32 * m as u32) as u8);
                }
            }
            let _ = baked;
        } else {
            self.layers[idx].mask = None;
        }
        self.editing_mask = false;
        true
    }

    // ------------------------------------------------------------------------
    // Painting & Drawing Primitives
    // ------------------------------------------------------------------------

    #[inline]
    fn in_selection(&self, x: u32, y: u32) -> bool {
        match self.selection {
            Some(sel) => sel.contains(x, y),
            None => true,
        }
    }

    fn paint_stamp(&mut self, cx: i32, cy: i32, color: u32, radius: i32, hard: bool, erase: bool) {
        if self.active().locked {
            return;
        }
        let w = self.width as i32;
        let h = self.height as i32;
        let r = radius.clamp(1, 32);
        let r2 = r * r;
        let (cr, cg, cb, ca) = unpack_argb(color);
        let edit_mask = self.editing_mask && self.active().mask.is_some();
        let sel = self.selection;

        let y0 = (cy - r).max(0);
        let y1 = (cy + r).min(h - 1);
        let x0 = (cx - r).max(0);
        let x1 = (cx + r).min(w - 1);

        let idx_active = self.active_layer;
        let layer = &mut self.layers[idx_active];

        for y in y0..=y1 {
            let dy = y - cy;
            let row = (y as usize) * (w as usize);
            for x in x0..=x1 {
                if let Some(s) = sel {
                    if !s.contains(x as u32, y as u32) {
                        continue;
                    }
                }
                let dx = x - cx;
                let d2 = dx * dx + dy * dy;
                if d2 > r2 {
                    continue;
                }
                let falloff: u32 = if hard || r <= 1 {
                    255
                } else {
                    let d = isqrt_u32(d2 as u32) as i32;
                    let inner = r / 2;
                    if d <= inner {
                        255
                    } else {
                        let span = (r - inner).max(1);
                        let u = ((r - d) * 255) / span;
                        ((u * u) / 255).clamp(0, 255) as u32
                    }
                };
                if falloff == 0 {
                    continue;
                }
                let p_idx = row + (x as usize);
                if edit_mask {
                    if let Some(ref mut mask) = layer.mask {
                        let cur = mask[p_idx] as u32;
                        let target = if erase { 0u32 } else { 255u32 };
                        mask[p_idx] = ((cur * (255 - falloff) + target * falloff + 127) / 255) as u8;
                    }
                } else if erase {
                    let (dr, dg, db, da) = unpack_argb(layer.pixels[p_idx]);
                    let na = ((da as u32 * (255 - falloff) + 127) / 255) as u8;
                    layer.pixels[p_idx] = if na == 0 { 0 } else { pack_argb(dr, dg, db, na) };
                } else {
                    let sa = div255(ca as u32 * falloff) as u8;
                    layer.pixels[p_idx] =
                        composite_pixel(layer.pixels[p_idx], cr, cg, cb, sa, BlendMode::Normal);
                }
            }
        }
    }

    /// Interpolated Bresenham brush/eraser stroke between two canvas coordinates.
    pub fn stroke_segment(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
        size: u8,
        hard: bool,
        erase: bool,
    ) {
        let radius = (size as i32 / 2).max(1);
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut x = x0;
        let mut y = y0;
        let step_stride = (radius / 2).max(1);
        let mut step = 0i32;

        loop {
            if step == 0 || (x == x1 && y == y1) {
                self.paint_stamp(x, y, color, radius, hard, erase);
            }
            step = (step + 1) % step_stride;
            if x == x1 && y == y1 {
                break;
            }
            let e2 = err * 2;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// Iterative heap-stack flood fill (tolerance `0..=255`) with selection support.
    pub fn flood_fill(&mut self, sx: u32, sy: u32, fill_color: u32, tolerance: u8) -> bool {
        if sx >= self.width || sy >= self.height || self.active().locked || !self.in_selection(sx, sy) {
            return false;
        }
        self.push_undo_active_layer();
        let cw = self.width;
        let ch = self.height;
        let w = cw as usize;
        let h = ch as usize;
        let edit_mask = self.editing_mask && self.active().mask.is_some();
        let sel = self.selection;
        let tol = tolerance as i32;

        if edit_mask {
            let fill_val = {
                let (r, g, b, _) = unpack_argb(fill_color);
                ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8
            };
            let mask = self.active_mut().mask.as_mut().unwrap();
            let target = mask[sy as usize * w + sx as usize];
            if (target as i32 - fill_val as i32).abs() == 0 {
                return true;
            }
            let mut visited = vec![false; w * h];
            let mut stack: Vec<(u32, u32)> = Vec::with_capacity(1024);
            stack.push((sx, sy));
            while let Some((x, y)) = stack.pop() {
                let idx = (y as usize) * w + (x as usize);
                if visited[idx] {
                    continue;
                }
                if let Some(s) = sel {
                    if !s.contains(x, y) {
                        continue;
                    }
                }
                if (mask[idx] as i32 - target as i32).abs() > tol {
                    continue;
                }
                visited[idx] = true;
                mask[idx] = fill_val;
                if x > 0 { stack.push((x - 1, y)); }
                if x + 1 < cw { stack.push((x + 1, y)); }
                if y > 0 { stack.push((x, y - 1)); }
                if y + 1 < ch { stack.push((x, y + 1)); }
            }
            return true;
        }

        let pixels = &mut self.active_mut().pixels;
        let start_px = pixels[sy as usize * w + sx as usize];
        if start_px == fill_color {
            return true;
        }
        let (tr, tg, tb, ta) = unpack_argb(start_px);
        let mut visited = vec![false; w * h];
        let mut stack: Vec<(u32, u32)> = Vec::with_capacity(1024);
        stack.push((sx, sy));
        while let Some((x, y)) = stack.pop() {
            let idx = (y as usize) * w + (x as usize);
            if visited[idx] {
                continue;
            }
            if let Some(s) = sel {
                if !s.contains(x, y) {
                    continue;
                }
            }
            let (r, g, b, a) = unpack_argb(pixels[idx]);
            if (r as i32 - tr as i32).abs() > tol
                || (g as i32 - tg as i32).abs() > tol
                || (b as i32 - tb as i32).abs() > tol
                || (a as i32 - ta as i32).abs() > tol
            {
                continue;
            }
            visited[idx] = true;
            pixels[idx] = fill_color;
            if x > 0 { stack.push((x - 1, y)); }
            if x + 1 < cw { stack.push((x + 1, y)); }
            if y > 0 { stack.push((x, y - 1)); }
            if y + 1 < ch { stack.push((x, y + 1)); }
        }
        true
    }

    pub fn draw_rect_shape(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
        filled: bool,
        thickness: u8,
    ) -> bool {
        if self.active().locked {
            return false;
        }
        self.push_undo_active_layer();
        let min_x = x0.min(x1).max(0);
        let max_x = x0.max(x1).min(self.width as i32 - 1);
        let min_y = y0.min(y1).max(0);
        let max_y = y0.max(y1).min(self.height as i32 - 1);
        if min_x > max_x || min_y > max_y {
            return false;
        }
        let th = (thickness as i32).clamp(1, 16);
        let (cr, cg, cb, ca) = unpack_argb(color);
        let sel = self.selection;
        let w = self.width as usize;
        let edit_mask = self.editing_mask && self.active().mask.is_some();
        let layer = self.active_mut();

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                if !filled
                    && x >= min_x + th
                    && x <= max_x - th
                    && y >= min_y + th
                    && y <= max_y - th
                {
                    continue;
                }
                if let Some(s) = sel {
                    if !s.contains(x as u32, y as u32) {
                        continue;
                    }
                }
                let idx = (y as usize) * w + (x as usize);
                if edit_mask {
                    if let Some(ref mut m) = layer.mask {
                        m[idx] = 255;
                    }
                } else {
                    layer.pixels[idx] =
                        composite_pixel(layer.pixels[idx], cr, cg, cb, ca, BlendMode::Normal);
                }
            }
        }
        true
    }

    pub fn draw_ellipse_shape(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
        filled: bool,
        thickness: u8,
    ) -> bool {
        if self.active().locked {
            return false;
        }
        self.push_undo_active_layer();
        let min_x = x0.min(x1).max(0);
        let max_x = x0.max(x1).min(self.width as i32 - 1);
        let min_y = y0.min(y1).max(0);
        let max_y = y0.max(y1).min(self.height as i32 - 1);
        let rx = ((max_x - min_x) as i64).max(1);
        let ry = ((max_y - min_y) as i64).max(1);
        let cx2 = (min_x + max_x) as i64; // 2 * center_x
        let cy2 = (min_y + max_y) as i64; // 2 * center_y
        let rx2 = rx * rx;
        let ry2 = ry * ry;
        let rhs_outer = rx2 * ry2;

        let th = (thickness as i64 * 2).clamp(2, 32);
        let irx = (rx - th).max(0);
        let iry = (ry - th).max(0);
        let irx2 = irx * irx;
        let iry2 = iry * iry;
        let rhs_inner = irx2 * iry2;

        let (cr, cg, cb, ca) = unpack_argb(color);
        let sel = self.selection;
        let w = self.width as usize;
        let edit_mask = self.editing_mask && self.active().mask.is_some();
        let layer = self.active_mut();

        for y in min_y..=max_y {
            let dy = (y as i64) * 2 - cy2;
            let dy2 = dy * dy;
            for x in min_x..=max_x {
                let dx = (x as i64) * 2 - cx2;
                let dx2 = dx * dx;
                if dx2 * ry2 + dy2 * rx2 > rhs_outer {
                    continue;
                }
                if !filled && irx > 0 && iry > 0 && dx2 * iry2 + dy2 * irx2 < rhs_inner {
                    continue;
                }
                if let Some(s) = sel {
                    if !s.contains(x as u32, y as u32) {
                        continue;
                    }
                }
                let idx = (y as usize) * w + (x as usize);
                if edit_mask {
                    if let Some(ref mut m) = layer.mask {
                        m[idx] = 255;
                    }
                } else {
                    layer.pixels[idx] =
                        composite_pixel(layer.pixels[idx], cr, cg, cb, ca, BlendMode::Normal);
                }
            }
        }
        true
    }

    pub fn draw_line_shape(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
        size: u8,
        hard: bool,
    ) -> bool {
        if self.active().locked {
            return false;
        }
        self.push_undo_active_layer();
        self.stroke_segment(x0, y0, x1, y1, color, size, hard, false);
        true
    }

    /// Translate active layer pixels (and mask if present) by `(dx, dy)`.
    pub fn offset_active_layer(&mut self, dx: i32, dy: i32) -> bool {
        if (dx == 0 && dy == 0) || self.active().locked {
            return false;
        }
        let w = self.width as i32;
        let h = self.height as i32;
        let n = (w as usize) * (h as usize);
        let layer = self.active_mut();
        let mut new_px = vec![0u32; n];
        for y in 0..h {
            let sy = y - dy;
            if sy < 0 || sy >= h {
                continue;
            }
            for x in 0..w {
                let sx = x - dx;
                if sx < 0 || sx >= w {
                    continue;
                }
                new_px[(y as usize) * (w as usize) + (x as usize)] =
                    layer.pixels[(sy as usize) * (w as usize) + (sx as usize)];
            }
        }
        layer.pixels = new_px;
        if let Some(ref old_m) = layer.mask {
            let mut new_m = vec![255u8; n];
            for y in 0..h {
                let sy = y - dy;
                if sy < 0 || sy >= h {
                    continue;
                }
                for x in 0..w {
                    let sx = x - dx;
                    if sx < 0 || sx >= w {
                        continue;
                    }
                    new_m[(y as usize) * (w as usize) + (x as usize)] =
                        old_m[(sy as usize) * (w as usize) + (sx as usize)];
                }
            }
            layer.mask = Some(new_m);
        }
        true
    }

    // ------------------------------------------------------------------------
    // Filters, Crop & Resize (All Undoable!)
    // ------------------------------------------------------------------------

    pub fn crop_to_selection(&mut self) -> bool {
        let Some(sel) = self.selection else {
            return false;
        };
        if sel.w < 4 || sel.h < 4 || sel.x + sel.w > self.width || sel.y + sel.h > self.height {
            return false;
        }
        self.push_undo_full();
        let old_w = self.width as usize;
        let nw = sel.w as usize;
        let nh = sel.h as usize;
        for layer in &mut self.layers {
            let mut new_px = vec![0u32; nw * nh];
            for y in 0..nh {
                let src_row = (sel.y as usize + y) * old_w + sel.x as usize;
                let dst_row = y * nw;
                new_px[dst_row..dst_row + nw].copy_from_slice(&layer.pixels[src_row..src_row + nw]);
            }
            layer.pixels = new_px;
            if let Some(ref old_m) = layer.mask {
                let mut new_m = vec![255u8; nw * nh];
                for y in 0..nh {
                    let src_row = (sel.y as usize + y) * old_w + sel.x as usize;
                    let dst_row = y * nw;
                    new_m[dst_row..dst_row + nw].copy_from_slice(&old_m[src_row..src_row + nw]);
                }
                layer.mask = Some(new_m);
            }
        }
        self.width = sel.w;
        self.height = sel.h;
        self.selection = None;
        true
    }

    pub fn resize_canvas(&mut self, new_w: u32, new_h: u32) -> bool {
        let nw = new_w.clamp(8, MAX_CANVAS_DIM);
        let nh = new_h.clamp(8, MAX_CANVAS_DIM);
        if nw == self.width && nh == self.height {
            return false;
        }
        self.push_undo_full();
        let ow = self.width as usize;
        let oh = self.height as usize;
        let nwu = nw as usize;
        let nhu = nh as usize;
        for layer in &mut self.layers {
            let mut dst = vec![0u32; nwu * nhu];
            for y in 0..nhu {
                let sy = (y * oh) / nhu;
                for x in 0..nwu {
                    let sx = (x * ow) / nwu;
                    dst[y * nwu + x] = layer.pixels[sy * ow + sx];
                }
            }
            layer.pixels = dst;
            if let Some(ref om) = layer.mask {
                let mut dm = vec![255u8; nwu * nhu];
                for y in 0..nhu {
                    let sy = (y * oh) / nhu;
                    for x in 0..nwu {
                        let sx = (x * ow) / nwu;
                        dm[y * nwu + x] = om[sy * ow + sx];
                    }
                }
                layer.mask = Some(dm);
            }
        }
        self.width = nw;
        self.height = nh;
        self.selection = None;
        true
    }

    pub fn apply_filter(&mut self, filter: FilterKind) -> bool {
        match filter {
            FilterKind::FlipH => {
                self.push_undo_full();
                let w = self.width as usize;
                let h = self.height as usize;
                for layer in &mut self.layers {
                    for y in 0..h {
                        layer.pixels[y * w..(y + 1) * w].reverse();
                    }
                    if let Some(ref mut m) = layer.mask {
                        for y in 0..h {
                            m[y * w..(y + 1) * w].reverse();
                        }
                    }
                }
                self.selection = None;
                return true;
            }
            FilterKind::FlipV => {
                self.push_undo_full();
                let w = self.width as usize;
                let h = self.height as usize;
                for layer in &mut self.layers {
                    let mut out = vec![0u32; w * h];
                    for y in 0..h {
                        let sy = h - 1 - y;
                        out[y * w..(y + 1) * w].copy_from_slice(&layer.pixels[sy * w..(sy + 1) * w]);
                    }
                    layer.pixels = out;
                    if let Some(ref m) = layer.mask {
                        let mut om = vec![255u8; w * h];
                        for y in 0..h {
                            let sy = h - 1 - y;
                            om[y * w..(y + 1) * w].copy_from_slice(&m[sy * w..(sy + 1) * w]);
                        }
                        layer.mask = Some(om);
                    }
                }
                self.selection = None;
                return true;
            }
            FilterKind::Rotate90Cw => {
                self.push_undo_full();
                let ow = self.width as usize;
                let oh = self.height as usize;
                let nw = oh;
                let nh = ow;
                for layer in &mut self.layers {
                    let mut out = vec![0u32; nw * nh];
                    for y in 0..oh {
                        for x in 0..ow {
                            let nx = oh - 1 - y;
                            let ny = x;
                            out[ny * nw + nx] = layer.pixels[y * ow + x];
                        }
                    }
                    layer.pixels = out;
                    if let Some(ref m) = layer.mask {
                        let mut om = vec![255u8; nw * nh];
                        for y in 0..oh {
                            for x in 0..ow {
                                let nx = oh - 1 - y;
                                let ny = x;
                                om[ny * nw + nx] = m[y * ow + x];
                            }
                        }
                        layer.mask = Some(om);
                    }
                }
                self.width = nw as u32;
                self.height = nh as u32;
                self.selection = None;
                return true;
            }
            _ => {}
        }

        if self.active().locked {
            return false;
        }
        self.push_undo_active_layer();
        let w = self.width as usize;
        let h = self.height as usize;
        let sel = self.selection;
        let src = self.active().pixels.clone();
        let mut dst = src.clone();

        match filter {
            FilterKind::GaussianBlur3 => {
                separable_blur(&src, &mut dst, w, h, &[1, 2, 1], 4, sel);
            }
            FilterKind::GaussianBlur5 => {
                separable_blur(&src, &mut dst, w, h, &[1, 4, 6, 4, 1], 16, sel);
            }
            FilterKind::Sharpen => {
                convolve_3x3(&src, &mut dst, w, h, [0, -1, 0, -1, 5, -1, 0, -1, 0], 1, 0, sel);
            }
            FilterKind::Emboss => {
                convolve_3x3(&src, &mut dst, w, h, [-2, -1, 0, -1, 1, 1, 0, 1, 2], 1, 128, sel);
            }
            FilterKind::EdgeDetect => {
                sobel_edges(&src, &mut dst, w, h, sel);
            }
            FilterKind::Grayscale => {
                for y in 0..h {
                    for x in 0..w {
                        if let Some(s) = sel {
                            if !s.contains(x as u32, y as u32) {
                                continue;
                            }
                        }
                        let i = y * w + x;
                        let (r, g, b, a) = unpack_argb(src[i]);
                        let l = ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8;
                        dst[i] = pack_argb(l, l, l, a);
                    }
                }
            }
            FilterKind::Sepia => {
                for y in 0..h {
                    for x in 0..w {
                        if let Some(s) = sel {
                            if !s.contains(x as u32, y as u32) {
                                continue;
                            }
                        }
                        let i = y * w + x;
                        let (r, g, b, a) = unpack_argb(src[i]);
                        let nr = ((101 * r as u32 + 197 * g as u32 + 48 * b as u32) >> 8).min(255) as u8;
                        let ng = ((89 * r as u32 + 176 * g as u32 + 43 * b as u32) >> 8).min(255) as u8;
                        let nb = ((70 * r as u32 + 137 * g as u32 + 34 * b as u32) >> 8).min(255) as u8;
                        dst[i] = pack_argb(nr, ng, nb, a);
                    }
                }
            }
            FilterKind::Invert => {
                for y in 0..h {
                    for x in 0..w {
                        if let Some(s) = sel {
                            if !s.contains(x as u32, y as u32) {
                                continue;
                            }
                        }
                        let i = y * w + x;
                        let (r, g, b, a) = unpack_argb(src[i]);
                        dst[i] = pack_argb(255 - r, 255 - g, 255 - b, a);
                    }
                }
            }
            FilterKind::AutoLevels => {
                let (mut min_r, mut max_r) = (255u8, 0u8);
                let (mut min_g, mut max_g) = (255u8, 0u8);
                let (mut min_b, mut max_b) = (255u8, 0u8);
                for y in 0..h {
                    for x in 0..w {
                        if let Some(s) = sel {
                            if !s.contains(x as u32, y as u32) {
                                continue;
                            }
                        }
                        let (r, g, b, a) = unpack_argb(src[y * w + x]);
                        if a == 0 {
                            continue;
                        }
                        min_r = min_r.min(r);
                        max_r = max_r.max(r);
                        min_g = min_g.min(g);
                        max_g = max_g.max(g);
                        min_b = min_b.min(b);
                        max_b = max_b.max(b);
                    }
                }
                let stretch = |v: u8, lo: u8, hi: u8| -> u8 {
                    if hi <= lo {
                        v
                    } else {
                        (((v.saturating_sub(lo) as u32) * 255) / ((hi - lo) as u32)).min(255) as u8
                    }
                };
                for y in 0..h {
                    for x in 0..w {
                        if let Some(s) = sel {
                            if !s.contains(x as u32, y as u32) {
                                continue;
                            }
                        }
                        let i = y * w + x;
                        let (r, g, b, a) = unpack_argb(src[i]);
                        if a == 0 {
                            continue;
                        }
                        dst[i] = pack_argb(
                            stretch(r, min_r, max_r),
                            stretch(g, min_g, max_g),
                            stretch(b, min_b, max_b),
                            a,
                        );
                    }
                }
            }
            FilterKind::FlipH | FilterKind::FlipV | FilterKind::Rotate90Cw => unreachable!(),
        }

        self.active_mut().pixels = dst;
        true
    }
}

fn separable_blur(
    src: &[u32],
    dst: &mut [u32],
    w: usize,
    h: usize,
    weights: &[i32],
    weight_sum: i32,
    sel: Option<SelectionRect>,
) {
    let rad = (weights.len() / 2) as isize;
    let mut tmp = vec![0u32; w * h];
    // Horizontal pass
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let (mut sr, mut sg, mut sb, mut sa) = (0i32, 0i32, 0i32, 0i32);
            for (ki, &wt) in weights.iter().enumerate() {
                let sx = (x as isize + ki as isize - rad).clamp(0, w as isize - 1) as usize;
                let (r, g, b, a) = unpack_argb(src[row + sx]);
                sr += r as i32 * wt;
                sg += g as i32 * wt;
                sb += b as i32 * wt;
                sa += a as i32 * wt;
            }
            tmp[row + x] = pack_argb(
                (sr / weight_sum).clamp(0, 255) as u8,
                (sg / weight_sum).clamp(0, 255) as u8,
                (sb / weight_sum).clamp(0, 255) as u8,
                (sa / weight_sum).clamp(0, 255) as u8,
            );
        }
    }
    // Vertical pass
    for y in 0..h {
        for x in 0..w {
            if let Some(s) = sel {
                if !s.contains(x as u32, y as u32) {
                    continue;
                }
            }
            let (mut sr, mut sg, mut sb, mut sa) = (0i32, 0i32, 0i32, 0i32);
            for (ki, &wt) in weights.iter().enumerate() {
                let sy = (y as isize + ki as isize - rad).clamp(0, h as isize - 1) as usize;
                let (r, g, b, a) = unpack_argb(tmp[sy * w + x]);
                sr += r as i32 * wt;
                sg += g as i32 * wt;
                sb += b as i32 * wt;
                sa += a as i32 * wt;
            }
            dst[y * w + x] = pack_argb(
                (sr / weight_sum).clamp(0, 255) as u8,
                (sg / weight_sum).clamp(0, 255) as u8,
                (sb / weight_sum).clamp(0, 255) as u8,
                (sa / weight_sum).clamp(0, 255) as u8,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn convolve_3x3(
    src: &[u32],
    dst: &mut [u32],
    w: usize,
    h: usize,
    kernel: [i32; 9],
    div: i32,
    bias: i32,
    sel: Option<SelectionRect>,
) {
    let div = div.max(1);
    for y in 0..h {
        for x in 0..w {
            if let Some(s) = sel {
                if !s.contains(x as u32, y as u32) {
                    continue;
                }
            }
            let (_, _, _, orig_a) = unpack_argb(src[y * w + x]);
            if orig_a == 0 {
                continue;
            }
            let (mut sr, mut sg, mut sb) = (0i32, 0i32, 0i32);
            for ky in -1..=1isize {
                let sy = (y as isize + ky).clamp(0, h as isize - 1) as usize;
                for kx in -1..=1isize {
                    let sx = (x as isize + kx).clamp(0, w as isize - 1) as usize;
                    let wt = kernel[((ky + 1) * 3 + (kx + 1)) as usize];
                    if wt == 0 {
                        continue;
                    }
                    let (r, g, b, _) = unpack_argb(src[sy * w + sx]);
                    sr += r as i32 * wt;
                    sg += g as i32 * wt;
                    sb += b as i32 * wt;
                }
            }
            dst[y * w + x] = pack_argb(
                (sr / div + bias).clamp(0, 255) as u8,
                (sg / div + bias).clamp(0, 255) as u8,
                (sb / div + bias).clamp(0, 255) as u8,
                orig_a,
            );
        }
    }
}

fn sobel_edges(src: &[u32], dst: &mut [u32], w: usize, h: usize, sel: Option<SelectionRect>) {
    let mut luma = vec![0i32; w * h];
    for (i, &px) in src.iter().enumerate() {
        let (r, g, b, _) = unpack_argb(px);
        luma[i] = ((77 * r as i32 + 150 * g as i32 + 29 * b as i32) >> 8) as i32;
    }
    for y in 0..h {
        for x in 0..w {
            if let Some(s) = sel {
                if !s.contains(x as u32, y as u32) {
                    continue;
                }
            }
            let (_, _, _, a) = unpack_argb(src[y * w + x]);
            if a == 0 {
                continue;
            }
            let at = |dx: isize, dy: isize| -> i32 {
                let sx = (x as isize + dx).clamp(0, w as isize - 1) as usize;
                let sy = (y as isize + dy).clamp(0, h as isize - 1) as usize;
                luma[sy * w + sx]
            };
            let gx = -at(-1, -1) + at(1, -1) - 2 * at(-1, 0) + 2 * at(1, 0) - at(-1, 1) + at(1, 1);
            let gy = -at(-1, -1) - 2 * at(0, -1) - at(1, -1) + at(-1, 1) + 2 * at(0, 1) + at(1, 1);
            let mag = isqrt_u32((gx * gx + gy * gy) as u32).min(255) as u8;
            dst[y * w + x] = pack_argb(mag, mag, mag, a);
        }
    }
}
