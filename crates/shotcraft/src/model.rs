//! Pure-Rust zero-float data model, 360x220 Demo App Capture generator, 7 precision
//! annotation & privacy redaction rasterizers, Presentation Mockup compositor, and
//! 24-level Undo/Redo engine for ShotCraft.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use gui_core::{Font8x16, FONT_H, FONT_W};
use studio_io::RgbaImage;

pub const DEMO_W: u32 = 360;
pub const DEMO_H: u32 = 220;
pub const WINDOW_CHROME_H: u32 = 26;
pub const MAX_ANNOTATIONS: usize = 64;
pub const MAX_HISTORY: usize = 24;
pub const MIN_STROKE: u8 = 2;
pub const MAX_STROKE: u8 = 6;
pub const MOSAIC_BLOCK: u32 = 8;

/// Six curated high-contrast annotation colors (straight-alpha `0xAARRGGBB`).
pub const ANNOTATION_COLORS: [u32; 6] = [
    RgbaImage::pack(244, 63, 94, 255),  // 0: Coral Red
    RgbaImage::pack(245, 158, 11, 255), // 1: Amber Gold
    RgbaImage::pack(6, 182, 212, 255),  // 2: Cyan Sky
    RgbaImage::pack(16, 185, 129, 255), // 3: Emerald
    RgbaImage::pack(139, 92, 246, 255), // 4: Violet
    RgbaImage::pack(248, 250, 252, 255), // 5: Pure White
];

pub const COLOR_NAMES: [&str; 6] = [
    "Coral Red",
    "Amber Gold",
    "Cyan Sky",
    "Emerald",
    "Violet",
    "Pure White",
];

pub const PADDING_OPTIONS: [u16; 4] = [0, 16, 28, 40];
pub const RADIUS_OPTIONS: [u16; 3] = [0, 8, 16];

/// Seven precision annotation & privacy redaction tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Arrow,
    Step,
    Rect,
    Highlight,
    Text,
    Mosaic,
    Redact,
}

impl Tool {
    pub const ALL: [Tool; 7] = [
        Tool::Arrow,
        Tool::Step,
        Tool::Rect,
        Tool::Highlight,
        Tool::Text,
        Tool::Mosaic,
        Tool::Redact,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Tool::Arrow => "Arrow (A)",
            Tool::Step => "Step 1-9 (N)",
            Tool::Rect => "Focus Box (R)",
            Tool::Highlight => "Marker (H)",
            Tool::Text => "Text Pill (T)",
            Tool::Mosaic => "Mosaic 8x8 (P)",
            Tool::Redact => "Redact Bar (B)",
        }
    }

    pub const fn short_badge(self) -> &'static str {
        match self {
            Tool::Arrow => "ARR",
            Tool::Step => "STP",
            Tool::Rect => "BOX",
            Tool::Highlight => "MRK",
            Tool::Text => "TXT",
            Tool::Mosaic => "MOS",
            Tool::Redact => "RED",
        }
    }

    pub const fn json_key(self) -> &'static str {
        match self {
            Tool::Arrow => "arrow",
            Tool::Step => "step",
            Tool::Rect => "rect",
            Tool::Highlight => "highlight",
            Tool::Text => "text",
            Tool::Mosaic => "mosaic",
            Tool::Redact => "redact",
        }
    }

    pub fn from_json_key(s: &str) -> Option<Self> {
        match s {
            "arrow" => Some(Tool::Arrow),
            "step" => Some(Tool::Step),
            "rect" => Some(Tool::Rect),
            "highlight" => Some(Tool::Highlight),
            "text" => Some(Tool::Text),
            "mosaic" => Some(Tool::Mosaic),
            "redact" => Some(Tool::Redact),
            _ => None,
        }
    }
}

/// Six curated presentation mockup gradient backdrops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    OceanDusk,
    SunsetRose,
    AuroraMint,
    CyberViolet,
    SlateStudio,
    Transparent,
}

impl Backdrop {
    pub const ALL: [Backdrop; 6] = [
        Backdrop::OceanDusk,
        Backdrop::SunsetRose,
        Backdrop::AuroraMint,
        Backdrop::CyberViolet,
        Backdrop::SlateStudio,
        Backdrop::Transparent,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Backdrop::OceanDusk => "Ocean Dusk",
            Backdrop::SunsetRose => "Sunset Rose",
            Backdrop::AuroraMint => "Aurora Mint",
            Backdrop::CyberViolet => "Cyber Violet",
            Backdrop::SlateStudio => "Slate Studio",
            Backdrop::Transparent => "Transparent",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Backdrop::OceanDusk => "Ocean",
            Backdrop::SunsetRose => "Sunset",
            Backdrop::AuroraMint => "Aurora",
            Backdrop::CyberViolet => "Cyber",
            Backdrop::SlateStudio => "Slate",
            Backdrop::Transparent => "None",
        }
    }

    pub const fn json_key(self) -> &'static str {
        match self {
            Backdrop::OceanDusk => "ocean_dusk",
            Backdrop::SunsetRose => "sunset_rose",
            Backdrop::AuroraMint => "aurora_mint",
            Backdrop::CyberViolet => "cyber_violet",
            Backdrop::SlateStudio => "slate_studio",
            Backdrop::Transparent => "transparent",
        }
    }

    pub fn from_json_key(s: &str) -> Option<Self> {
        match s {
            "ocean_dusk" => Some(Backdrop::OceanDusk),
            "sunset_rose" => Some(Backdrop::SunsetRose),
            "aurora_mint" => Some(Backdrop::AuroraMint),
            "cyber_violet" => Some(Backdrop::CyberViolet),
            "slate_studio" => Some(Backdrop::SlateStudio),
            "transparent" | "none" => Some(Backdrop::Transparent),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotation {
    pub id: u32,
    pub kind: Tool,
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub color: u32,
    pub stroke: u8,
    pub number: u8,
    pub text: String,
}

impl Annotation {
    pub fn normalized_bounds(&self) -> (i32, i32, i32, i32) {
        match self.kind {
            Tool::Step => {
                let r = 12 + (self.stroke as i32) / 2;
                (self.x0 - r, self.y0 - r, self.x0 + r, self.y0 + r)
            }
            Tool::Text => {
                let len = self.text.chars().count().max(1) as i32;
                let w = (len * FONT_W + 16).max(36);
                let h = 24;
                (self.x0, self.y0, self.x0 + w, self.y0 + h)
            }
            Tool::Highlight => {
                let min_x = self.x0.min(self.x1);
                let max_x = self.x0.max(self.x1).max(min_x + 12);
                let min_h = 12 + (self.stroke as i32) * 2;
                let mut min_y = self.y0.min(self.y1);
                let mut max_y = self.y0.max(self.y1);
                if max_y - min_y < min_h {
                    let cy = (min_y + max_y) / 2;
                    min_y = cy - min_h / 2;
                    max_y = min_y + min_h;
                }
                (min_x, min_y, max_x, max_y)
            }
            _ => (
                self.x0.min(self.x1),
                self.y0.min(self.y1),
                self.x0.max(self.x1),
                self.y0.max(self.y1),
            ),
        }
    }

    pub fn summary(&self) -> String {
        match self.kind {
            Tool::Arrow => format!("Arrow ({},{})->({},{})", self.x0, self.y0, self.x1, self.y1),
            Tool::Step => format!("Step #{} @({},{})", self.number, self.x0, self.y0),
            Tool::Rect => {
                let (x0, y0, x1, y1) = self.normalized_bounds();
                format!("Box {}x{} @({},{})", x1 - x0, y1 - y0, x0, y0)
            }
            Tool::Highlight => {
                let (x0, y0, x1, y1) = self.normalized_bounds();
                format!("Mark {}x{} @({},{})", x1 - x0, y1 - y0, x0, y0)
            }
            Tool::Text => format!("Pill \"{}\"", self.text),
            Tool::Mosaic => {
                let (x0, y0, x1, y1) = self.normalized_bounds();
                format!("Mosaic {}x{} [PII]", x1 - x0, y1 - y0)
            }
            Tool::Redact => {
                let (x0, y0, x1, y1) = self.normalized_bounds();
                format!("Redact {}x{} [BLK]", x1 - x0, y1 - y0)
            }
        }
    }

    pub fn translate(&mut self, dx: i32, dy: i32, max_w: i32, max_h: i32) {
        self.x0 = (self.x0 + dx).clamp(0, max_w.saturating_sub(1));
        self.y0 = (self.y0 + dy).clamp(0, max_h.saturating_sub(1));
        self.x1 = (self.x1 + dx).clamp(0, max_w.saturating_sub(1));
        self.y1 = (self.y1 + dy).clamp(0, max_h.saturating_sub(1));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MockupConfig {
    pub backdrop: Backdrop,
    pub padding: u16,
    pub corner_radius: u16,
    pub window_chrome: bool,
    pub soft_shadow: bool,
}

impl Default for MockupConfig {
    fn default() -> Self {
        Self {
            backdrop: Backdrop::OceanDusk,
            padding: 28,
            corner_radius: 16,
            window_chrome: true,
            soft_shadow: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub annotations: Vec<Annotation>,
    pub mockup: MockupConfig,
    pub selected_id: Option<u32>,
    pub next_id: u32,
}

#[derive(Debug, Clone)]
pub struct ShotDoc {
    pub capture: RgbaImage,
    pub source_name: String,
    pub source_path: String,
    pub is_demo: bool,
    pub annotations: Vec<Annotation>,
    pub mockup: MockupConfig,
    pub selected_id: Option<u32>,
    pub next_id: u32,
    pub active_tool: Tool,
    pub color_index: usize,
    pub stroke_width: u8,
    pub callout_text: String,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl ShotDoc {
    pub fn new_demo() -> Self {
        let capture = generate_demo_capture();
        let annotations = starter_annotations();
        Self {
            capture,
            source_name: String::from("FreeModOS Deploy Console"),
            source_path: String::from("/home/demo_capture.png"),
            is_demo: true,
            annotations,
            mockup: MockupConfig::default(),
            selected_id: Some(1),
            next_id: 4,
            active_tool: Tool::Arrow,
            color_index: 0,
            stroke_width: 3,
            callout_text: String::from("Inspect"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn active_color(&self) -> u32 {
        ANNOTATION_COLORS[self.color_index % ANNOTATION_COLORS.len()]
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            annotations: self.annotations.clone(),
            mockup: self.mockup,
            selected_id: self.selected_id,
            next_id: self.next_id,
        }
    }

    pub fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.len() >= MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_HISTORY {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.annotations = prev.annotations;
        self.mockup = prev.mockup;
        self.selected_id = prev.selected_id;
        self.next_id = prev.next_id;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.annotations = next.annotations;
        self.mockup = next.mockup;
        self.selected_id = next.selected_id;
        self.next_id = next.next_id;
        true
    }

    pub fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// Compute auto-incrementing step number `1..=9` (cycles back to 1 after 9).
    pub fn next_step_number(&self) -> u8 {
        let mut max_n = 0u8;
        for a in &self.annotations {
            if a.kind == Tool::Step && a.number > max_n {
                max_n = a.number;
            }
        }
        if max_n == 0 || max_n >= 9 {
            1
        } else {
            max_n + 1
        }
    }

    pub fn add_annotation(&mut self, mut ann: Annotation) -> Option<u32> {
        if self.annotations.len() >= MAX_ANNOTATIONS {
            return None;
        }
        self.push_undo();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        ann.id = id;
        if ann.kind == Tool::Step && ann.number == 0 {
            ann.number = self.next_step_number();
        }
        self.annotations.push(ann);
        self.selected_id = Some(id);
        Some(id)
    }

    pub fn selected_index(&self) -> Option<usize> {
        let sid = self.selected_id?;
        self.annotations.iter().position(|a| a.id == sid)
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.annotations.remove(idx);
        self.selected_id = if self.annotations.is_empty() {
            None
        } else {
            let next_idx = idx.min(self.annotations.len() - 1);
            Some(self.annotations[next_idx].id)
        };
        true
    }

    pub fn clear_annotations(&mut self) -> bool {
        if self.annotations.is_empty() {
            return false;
        }
        self.push_undo();
        self.annotations.clear();
        self.selected_id = None;
        true
    }

    pub fn duplicate_selected(&mut self) -> Option<u32> {
        if self.annotations.len() >= MAX_ANNOTATIONS {
            return None;
        }
        let idx = self.selected_index()?;
        let mut copy = self.annotations[idx].clone();
        let w = self.capture.width as i32;
        let h = self.capture.height as i32;
        copy.translate(12, 12, w, h);
        if copy.kind == Tool::Step {
            copy.number = self.next_step_number();
        }
        self.add_annotation(copy)
    }

    pub fn reorder_selected(&mut self, delta: i32) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let target = idx as i32 + delta;
        if target < 0 || target >= self.annotations.len() as i32 {
            return false;
        }
        self.push_undo();
        self.annotations.swap(idx, target as usize);
        true
    }

    pub fn select_cycle(&mut self, delta: i32) -> bool {
        if self.annotations.is_empty() {
            self.selected_id = None;
            return false;
        }
        let len = self.annotations.len() as i32;
        let next = match self.selected_index() {
            Some(idx) => (idx as i32 + delta).rem_euclid(len) as usize,
            None => 0,
        };
        self.selected_id = Some(self.annotations[next].id);
        true
    }

    pub fn hit_test_annotation(&self, cx: i32, cy: i32) -> Option<u32> {
        for a in self.annotations.iter().rev() {
            let (x0, y0, x1, y1) = a.normalized_bounds();
            let pad = 5;
            if cx >= x0 - pad && cx <= x1 + pad && cy >= y0 - pad && cy <= y1 + pad {
                return Some(a.id);
            }
        }
        None
    }

    /// Coordinate offset of the raw capture `(0, 0)` inside the composited mockup image.
    pub fn capture_origin_in_mockup(&self) -> (i32, i32) {
        let pad = self.mockup.padding as i32;
        let chrome_h = if self.mockup.window_chrome { WINDOW_CHROME_H as i32 } else { 0 };
        (pad, pad + chrome_h)
    }

    pub fn composite(&self) -> RgbaImage {
        composite_mockup(&self.capture, &self.annotations, self.mockup, &self.source_name)
    }

    pub fn redaction_count(&self) -> usize {
        self.annotations
            .iter()
            .filter(|a| matches!(a.kind, Tool::Mosaic | Tool::Redact))
            .count()
    }
}

/// Three clean starter annotations showcased on initial launch:
/// 1. Numbered Step Callout `1` on the telemetry chart
/// 2. Highlight Arrow pointing to the latency/throughput bar spike
/// 3. Privacy Mosaic pixelating the demo API key secret in real 8x8 blocks!
pub fn starter_annotations() -> Vec<Annotation> {
    vec![
        Annotation {
            id: 1,
            kind: Tool::Step,
            x0: 158,
            y0: 66,
            x1: 158,
            y1: 66,
            color: ANNOTATION_COLORS[0], // Coral Red
            stroke: 3,
            number: 1,
            text: String::new(),
        },
        Annotation {
            id: 2,
            kind: Tool::Arrow,
            x0: 214,
            y0: 76,
            x1: 128,
            y1: 96,
            color: ANNOTATION_COLORS[2], // Cyan Sky
            stroke: 3,
            number: 0,
            text: String::new(),
        },
        Annotation {
            id: 3,
            kind: Tool::Mosaic,
            x0: 88,
            y0: 162,
            x1: 296,
            y1: 186,
            color: ANNOTATION_COLORS[1],
            stroke: 3,
            number: 0,
            text: String::new(),
        },
    ]
}

// ============================================================================
// Pure Integer Math & Pixel Primitives (Zero-Float)
// ============================================================================

#[inline]
pub fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = 1u64 << ((64 - n.leading_zeros()).div_ceil(2));
    loop {
        let nx = (x + n / x) >> 1;
        if nx >= x {
            return x;
        }
        x = nx;
    }
}

#[inline]
pub fn isqrt_i32(n: i64) -> i32 {
    if n <= 0 {
        0
    } else {
        isqrt_u64(n as u64) as i32
    }
}

#[inline]
pub fn lerp_u8(a: u8, b: u8, num: i32, den: i32) -> u8 {
    if den <= 0 {
        return a;
    }
    let t = num.clamp(0, den);
    let v = (a as i32 * (den - t) + b as i32 * t + den / 2) / den;
    v.clamp(0, 255) as u8
}

/// Straight-alpha Porter-Duff `source-over` onto `dst` (`0xAARRGGBB`).
#[inline]
pub fn blend_over_argb(dst: u32, sr: u8, sg: u8, sb: u8, sa: u8) -> u32 {
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return RgbaImage::pack(sr, sg, sb, 255);
    }
    let (dr, dg, db, da) = RgbaImage::unpack(dst);
    let a = sa as u32;
    let inv = 255 - a;
    let da_u = da as u32;
    let out_a = a + (da_u * inv + 127) / 255;
    if out_a == 0 {
        return 0;
    }
    let num_r = sr as u32 * a * 255 + dr as u32 * da_u * inv;
    let num_g = sg as u32 * a * 255 + dg as u32 * da_u * inv;
    let num_b = sb as u32 * a * 255 + db as u32 * da_u * inv;
    let denom = out_a * 255;
    RgbaImage::pack(
        ((num_r + denom / 2) / denom).min(255) as u8,
        ((num_g + denom / 2) / denom).min(255) as u8,
        ((num_b + denom / 2) / denom).min(255) as u8,
        out_a.min(255) as u8,
    )
}

#[inline]
fn put_blend(img: &mut RgbaImage, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 {
        return;
    }
    let ux = x as u32;
    let uy = y as u32;
    let dst = img.get(ux, uy);
    img.set(ux, uy, blend_over_argb(dst, r, g, b, a));
}

#[inline]
fn inside_rounded_rect(px: i32, py: i32, x: i32, y: i32, w: i32, h: i32, r: i32) -> bool {
    if px < x || py < y || px >= x + w || py >= y + h {
        return false;
    }
    let rad = r.min(w / 2).min(h / 2).max(0);
    if rad == 0 {
        return true;
    }
    let lx = x + rad;
    let rx = x + w - 1 - rad;
    let ty = y + rad;
    let by = y + h - 1 - rad;
    let dx = if px < lx {
        lx - px
    } else if px > rx {
        px - rx
    } else {
        0
    };
    let dy = if py < ty {
        ty - py
    } else if py > by {
        py - by
    } else {
        0
    };
    dx * dx + dy * dy <= rad * rad
}

fn fill_rect_px(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, px: u32) {
    let (r, g, b, a) = RgbaImage::unpack(px);
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width as i32);
    let y1 = (y + h).min(img.height as i32);
    for py in y0..y1 {
        for pxx in x0..x1 {
            if a == 255 {
                img.set(pxx as u32, py as u32, px);
            } else {
                put_blend(img, pxx, py, r, g, b, a);
            }
        }
    }
}

fn fill_rounded_rect_px(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, r: i32, px: u32) {
    if w <= 0 || h <= 0 {
        return;
    }
    let (cr, cg, cb, ca) = RgbaImage::unpack(px);
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width as i32);
    let y1 = (y + h).min(img.height as i32);
    for py in y0..y1 {
        for pxx in x0..x1 {
            if inside_rounded_rect(pxx, py, x, y, w, h, r) {
                put_blend(img, pxx, py, cr, cg, cb, ca);
            }
        }
    }
}

fn stroke_rounded_rect_px(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: i32,
    thickness: i32,
    px: u32,
) {
    if w <= 0 || h <= 0 || thickness <= 0 {
        return;
    }
    let (cr, cg, cb, ca) = RgbaImage::unpack(px);
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width as i32);
    let y1 = (y + h).min(img.height as i32);
    let iw = w - thickness * 2;
    let ih = h - thickness * 2;
    let ir = (r - thickness).max(0);
    for py in y0..y1 {
        for pxx in x0..x1 {
            if inside_rounded_rect(pxx, py, x, y, w, h, r) {
                let in_hole = iw > 0
                    && ih > 0
                    && inside_rounded_rect(pxx, py, x + thickness, y + thickness, iw, ih, ir);
                if !in_hole {
                    put_blend(img, pxx, py, cr, cg, cb, ca);
                }
            }
        }
    }
}

fn fill_circle_px(img: &mut RgbaImage, cx: i32, cy: i32, radius: i32, px: u32) {
    if radius <= 0 {
        return;
    }
    let (r, g, b, a) = RgbaImage::unpack(px);
    let r2 = radius * radius;
    let x0 = (cx - radius).max(0);
    let y0 = (cy - radius).max(0);
    let x1 = (cx + radius + 1).min(img.width as i32);
    let y1 = (cy + radius + 1).min(img.height as i32);
    for py in y0..y1 {
        let dy = py - cy;
        for pxx in x0..x1 {
            let dx = pxx - cx;
            if dx * dx + dy * dy <= r2 {
                put_blend(img, pxx, py, r, g, b, a);
            }
        }
    }
}

fn draw_thick_line_px(
    img: &mut RgbaImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    thickness: i32,
    px: u32,
) {
    let (cr, cg, cb, ca) = RgbaImage::unpack(px);
    let rad = (thickness.max(1) + 1) / 2;
    let r2 = (thickness * thickness).max(1);
    let min_x = (x0.min(x1) - rad - 1).max(0);
    let min_y = (y0.min(y1) - rad - 1).max(0);
    let max_x = (x0.max(x1) + rad + 2).min(img.width as i32);
    let max_y = (y0.max(y1) + rad + 2).min(img.height as i32);

    let vx = (x1 - x0) as i64;
    let vy = (y1 - y0) as i64;
    let seg_len2 = vx * vx + vy * vy;
    // Compare 4 * dist^2 <= thickness^2 (half-width = thickness / 2)
    let limit = (r2 as i64) * 1;
    let _ = limit;
    let half_q2 = (thickness as i64) * (thickness as i64);

    for py in min_y..max_y {
        for pxx in min_x..max_x {
            let wx = (pxx - x0) as i64;
            let wy = (py - y0) as i64;
            let dist4 = if seg_len2 == 0 {
                4 * (wx * wx + wy * wy)
            } else {
                let dot = wx * vx + wy * vy;
                if dot <= 0 {
                    4 * (wx * wx + wy * wy)
                } else if dot >= seg_len2 {
                    let ex = (pxx - x1) as i64;
                    let ey = (py - y1) as i64;
                    4 * (ex * ex + ey * ey)
                } else {
                    // Perpendicular distance squared = (wx*vy - wy*vx)^2 / seg_len2
                    let cross = wx * vy - wy * vx;
                    (4 * cross * cross) / seg_len2
                }
            };
            if dist4 <= half_q2 {
                put_blend(img, pxx, py, cr, cg, cb, ca);
            }
        }
    }
}

fn fill_triangle_px(
    img: &mut RgbaImage,
    ax: i32,
    ay: i32,
    bx: i32,
    by: i32,
    cx: i32,
    cy: i32,
    px: u32,
) {
    let (cr, cg, cb, ca) = RgbaImage::unpack(px);
    let min_x = ax.min(bx).min(cx).max(0);
    let min_y = ay.min(by).min(cy).max(0);
    let max_x = (ax.max(bx).max(cx) + 1).min(img.width as i32);
    let max_y = (ay.max(by).max(cy) + 1).min(img.height as i32);

    let edge = |x0: i32, y0: i32, x1: i32, y1: i32, px_: i32, py_: i32| -> i64 {
        (px_ - x0) as i64 * (y1 - y0) as i64 - (py_ - y0) as i64 * (x1 - x0) as i64
    };
    let area = edge(ax, ay, bx, by, cx, cy);
    if area == 0 {
        return;
    }
    for py in min_y..max_y {
        for pxx in min_x..max_x {
            let e0 = edge(ax, ay, bx, by, pxx, py);
            let e1 = edge(bx, by, cx, cy, pxx, py);
            let e2 = edge(cx, cy, ax, ay, pxx, py);
            let inside = if area > 0 {
                e0 >= 0 && e1 >= 0 && e2 >= 0
            } else {
                e0 <= 0 && e1 <= 0 && e2 <= 0
            };
            if inside {
                put_blend(img, pxx, py, cr, cg, cb, ca);
            }
        }
    }
}

fn draw_text_px(
    img: &mut RgbaImage,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    text: &str,
    px: u32,
    bold: bool,
) {
    let (cr, cg, cb, ca) = RgbaImage::unpack(px);
    let mut cx = x;
    for ch in text.chars() {
        let byte = if (ch as u32) >= 0x20 && (ch as u32) <= 0x7E {
            ch as u8
        } else {
            b'?'
        };
        let glyph = font.glyph(byte);
        for row in 0..FONT_H {
            let bits = glyph[row as usize];
            for col in 0..FONT_W {
                if (bits & (1u8 << (7 - col))) != 0 {
                    put_blend(img, cx + col, y + row, cr, cg, cb, ca);
                    if bold {
                        put_blend(img, cx + col + 1, y + row, cr, cg, cb, ca);
                    }
                }
            }
        }
        cx += FONT_W;
    }
}

/// Real 8x8 block pixelation over `[x0..x1) x [y0..y1)` on `img`.
/// Every 8x8 tile is replaced with the exact integer mean RGB of the pixels in that tile.
pub fn apply_mosaic_8x8(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32) {
    let rx0 = x0.min(x1).clamp(0, img.width as i32) as u32;
    let ry0 = y0.min(y1).clamp(0, img.height as i32) as u32;
    let rx1 = x0.max(x1).clamp(0, img.width as i32) as u32;
    let ry1 = y0.max(y1).clamp(0, img.height as i32) as u32;
    if rx1 <= rx0 || ry1 <= ry0 {
        return;
    }
    let mut by = ry0;
    while by < ry1 {
        let by_end = (by + MOSAIC_BLOCK).min(ry1);
        let mut bx = rx0;
        while bx < rx1 {
            let bx_end = (bx + MOSAIC_BLOCK).min(rx1);
            let mut sr: u64 = 0;
            let mut sg: u64 = 0;
            let mut sb: u64 = 0;
            let mut count: u64 = 0;
            for py in by..by_end {
                for px in bx..bx_end {
                    let (r, g, b, _) = RgbaImage::unpack(img.get(px, py));
                    sr += r as u64;
                    sg += g as u64;
                    sb += b as u64;
                    count += 1;
                }
            }
            if count > 0 {
                let avg = RgbaImage::pack(
                    (sr / count) as u8,
                    (sg / count) as u8,
                    (sb / count) as u8,
                    255,
                );
                for py in by..by_end {
                    for px in bx..bx_end {
                        img.set(px, py, avg);
                    }
                }
            }
            bx += MOSAIC_BLOCK;
        }
        by += MOSAIC_BLOCK;
    }
}

/// Permanent opaque blackout bar over `[x0..x1) x [y0..y1)`.
pub fn apply_redact_bar(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32) {
    let rx0 = x0.min(x1).clamp(0, img.width as i32) as u32;
    let ry0 = y0.min(y1).clamp(0, img.height as i32) as u32;
    let rx1 = x0.max(x1).clamp(0, img.width as i32) as u32;
    let ry1 = y0.max(y1).clamp(0, img.height as i32) as u32;
    let black = RgbaImage::pack(0, 0, 0, 255);
    for py in ry0..ry1 {
        for px in rx0..rx1 {
            img.set(px, py, black);
        }
    }
}

/// Render a single annotation onto a working capture image.
pub fn render_annotation(img: &mut RgbaImage, font: &Font8x16<'_>, ann: &Annotation) {
    let stroke = (ann.stroke as i32).clamp(MIN_STROKE as i32, MAX_STROKE as i32);
    match ann.kind {
        Tool::Mosaic => {
            apply_mosaic_8x8(img, ann.x0, ann.y0, ann.x1, ann.y1);
        }
        Tool::Redact => {
            apply_redact_bar(img, ann.x0, ann.y0, ann.x1, ann.y1);
        }
        Tool::Highlight => {
            let (x0, y0, x1, y1) = ann.normalized_bounds();
            let (r, g, b, _) = RgbaImage::unpack(ann.color);
            let tint = RgbaImage::pack(r, g, b, 112);
            fill_rounded_rect_px(img, x0, y0, x1 - x0, y1 - y0, 4, tint);
        }
        Tool::Rect => {
            let (x0, y0, x1, y1) = ann.normalized_bounds();
            let w = (x1 - x0).max(4);
            let h = (y1 - y0).max(4);
            stroke_rounded_rect_px(
                img,
                x0 - 1,
                y0 - 1,
                w + 2,
                h + 2,
                5,
                stroke + 2,
                RgbaImage::pack(10, 14, 22, 110),
            );
            stroke_rounded_rect_px(img, x0, y0, w, h, 4, stroke, ann.color);
        }
        Tool::Arrow => {
            let dx = ann.x1 - ann.x0;
            let dy = ann.y1 - ann.y0;
            let len = isqrt_i32((dx as i64) * (dx as i64) + (dy as i64) * (dy as i64));
            if len < 3 {
                fill_circle_px(img, ann.x0, ann.y0, stroke + 2, ann.color);
                return;
            }
            let ux = (dx * 1024) / len;
            let uy = (dy * 1024) / len;
            let head_len = (10 + stroke * 2).min(len);
            let head_half_w = 5 + stroke;
            let bx = ann.x1 - (ux * head_len) / 1024;
            let by = ann.y1 - (uy * head_len) / 1024;
            let shaft_ex = ann.x1 - (ux * (head_len - 2).max(0)) / 1024;
            let shaft_ey = ann.y1 - (uy * (head_len - 2).max(0)) / 1024;
            let lx = bx - (uy * head_half_w) / 1024;
            let ly = by + (ux * head_half_w) / 1024;
            let rx = bx + (uy * head_half_w) / 1024;
            let ry = by - (ux * head_half_w) / 1024;

            // Subtle dark contrast backing
            draw_thick_line_px(
                img,
                ann.x0,
                ann.y0 + 1,
                shaft_ex,
                shaft_ey + 1,
                stroke + 2,
                RgbaImage::pack(8, 12, 20, 120),
            );
            // Main arrow shaft + crisp filled triangular arrowhead
            draw_thick_line_px(img, ann.x0, ann.y0, shaft_ex, shaft_ey, stroke, ann.color);
            fill_triangle_px(img, ann.x1, ann.y1, lx, ly, rx, ry, ann.color);
        }
        Tool::Step => {
            let r = 11 + stroke / 2;
            // Soft shadow + white outer ring + saturated badge fill + centered digit
            fill_circle_px(img, ann.x0, ann.y0 + 2, r + 1, RgbaImage::pack(0, 0, 0, 110));
            fill_circle_px(img, ann.x0, ann.y0, r + 2, RgbaImage::pack(255, 255, 255, 245));
            fill_circle_px(img, ann.x0, ann.y0, r, ann.color);
            let num_str = format!("{}", ann.number.max(1));
            let tw = (num_str.len() as i32) * FONT_W;
            let (cr, cg, cb, _) = RgbaImage::unpack(ann.color);
            let luma = (cr as u32 * 299 + cg as u32 * 587 + cb as u32 * 114) / 1000;
            let fg = if luma > 185 {
                RgbaImage::pack(15, 23, 42, 255)
            } else {
                RgbaImage::pack(255, 255, 255, 255)
            };
            draw_text_px(
                img,
                font,
                ann.x0 - tw / 2,
                ann.y0 - FONT_H / 2,
                &num_str,
                fg,
                true,
            );
        }
        Tool::Text => {
            let label = if ann.text.is_empty() { "Note" } else { &ann.text };
            let (x0, y0, x1, y1) = ann.normalized_bounds();
            let w = x1 - x0;
            let h = y1 - y0;
            fill_rounded_rect_px(img, x0, y0 + 2, w, h, 6, RgbaImage::pack(0, 0, 0, 110));
            fill_rounded_rect_px(img, x0, y0, w, h, 6, ann.color);
            stroke_rounded_rect_px(img, x0, y0, w, h, 6, 1, RgbaImage::pack(255, 255, 255, 220));
            let (cr, cg, cb, _) = RgbaImage::unpack(ann.color);
            let luma = (cr as u32 * 299 + cg as u32 * 587 + cb as u32 * 114) / 1000;
            let fg = if luma > 185 {
                RgbaImage::pack(15, 23, 42, 255)
            } else {
                RgbaImage::pack(255, 255, 255, 255)
            };
            draw_text_px(img, font, x0 + 8, y0 + (h - FONT_H) / 2, label, fg, false);
        }
    }
}

// ============================================================================
// Crisp 360x220 Preloaded Demo App Capture
// ============================================================================

/// Generates a sleek 360x220 mock terminal/dashboard UI capture with a telemetry
/// bar chart and a realistic API key line ready for instant annotation & privacy mosaic.
pub fn generate_demo_capture() -> RgbaImage {
    let font = Font8x16::embedded();
    let mut img = RgbaImage::new(DEMO_W, DEMO_H, RgbaImage::pack(13, 17, 23, 255))
        .expect("valid demo capture dimensions");

    // Subtle dark gradient canvas background
    for y in 0..DEMO_H {
        let r = lerp_u8(15, 11, y as i32, DEMO_H as i32);
        let g = lerp_u8(21, 16, y as i32, DEMO_H as i32);
        let b = lerp_u8(34, 26, y as i32, DEMO_H as i32);
        let px = RgbaImage::pack(r, g, b, 255);
        for x in 0..DEMO_W {
            img.set(x, y, px);
        }
    }

    // App top navigation bar
    fill_rect_px(&mut img, 0, 0, DEMO_W as i32, 30, RgbaImage::pack(22, 31, 48, 255));
    fill_rect_px(&mut img, 0, 29, DEMO_W as i32, 1, RgbaImage::pack(48, 66, 98, 255));
    draw_text_px(
        &mut img,
        &font,
        12,
        7,
        "FreeModOS Cloud Console",
        RgbaImage::pack(226, 238, 252, 255),
        false,
    );
    fill_rounded_rect_px(&mut img, 296, 6, 52, 18, 4, RgbaImage::pack(16, 185, 129, 255));
    draw_text_px(&mut img, &font, 306, 7, "LIVE", RgbaImage::pack(10, 22, 18, 255), true);

    // Card 1 (Left): Telemetry Bar Chart
    fill_rounded_rect_px(&mut img, 12, 38, 176, 98, 6, RgbaImage::pack(20, 28, 44, 255));
    stroke_rounded_rect_px(&mut img, 12, 38, 176, 98, 6, 1, RgbaImage::pack(50, 70, 102, 255));
    draw_text_px(
        &mut img,
        &font,
        20,
        42,
        "THROUGHPUT",
        RgbaImage::pack(148, 163, 184, 255),
        false,
    );
    // Horizontal chart guide lines
    for gy in [70, 92, 114] {
        fill_rect_px(&mut img, 20, gy, 158, 1, RgbaImage::pack(36, 48, 72, 255));
    }
    let bars: [(i32, u32); 7] = [
        (24, RgbaImage::pack(56, 189, 248, 255)),
        (36, RgbaImage::pack(56, 189, 248, 255)),
        (30, RgbaImage::pack(34, 211, 238, 255)),
        (48, RgbaImage::pack(34, 211, 238, 255)),
        (60, RgbaImage::pack(16, 185, 129, 255)),
        (52, RgbaImage::pack(16, 185, 129, 255)),
        (42, RgbaImage::pack(99, 102, 241, 255)),
    ];
    for (i, &(bh, col)) in bars.iter().enumerate() {
        let bx = 24 + (i as i32) * 22;
        fill_rounded_rect_px(&mut img, bx, 126 - bh, 14, bh, 3, col);
    }

    // Card 2 (Right): Cluster Telemetry Summary
    fill_rounded_rect_px(&mut img, 196, 38, 152, 98, 6, RgbaImage::pack(20, 28, 44, 255));
    stroke_rounded_rect_px(&mut img, 196, 38, 152, 98, 6, 1, RgbaImage::pack(50, 70, 102, 255));
    draw_text_px(&mut img, &font, 204, 42, "CLUSTER", RgbaImage::pack(148, 163, 184, 255), false);
    draw_text_px(&mut img, &font, 204, 62, "CPU  34%", RgbaImage::pack(226, 232, 240, 255), false);
    fill_rounded_rect_px(&mut img, 204, 80, 134, 6, 3, RgbaImage::pack(36, 48, 72, 255));
    fill_rounded_rect_px(&mut img, 204, 80, 56, 6, 3, RgbaImage::pack(56, 189, 248, 255));
    draw_text_px(&mut img, &font, 204, 94, "P99 12ms", RgbaImage::pack(52, 211, 153, 255), false);
    fill_rounded_rect_px(&mut img, 204, 112, 134, 6, 3, RgbaImage::pack(36, 48, 72, 255));
    fill_rounded_rect_px(&mut img, 204, 112, 104, 6, 3, RgbaImage::pack(16, 185, 129, 255));

    // Card 3 (Bottom): Terminal & API Secret Credentials (target for Mosaic/Redact!)
    fill_rounded_rect_px(&mut img, 12, 142, 336, 68, 6, RgbaImage::pack(11, 15, 25, 255));
    stroke_rounded_rect_px(&mut img, 12, 142, 336, 68, 6, 1, RgbaImage::pack(56, 74, 106, 255));
    draw_text_px(
        &mut img,
        &font,
        20,
        146,
        "$ deploy --env prod --tls mTLS",
        RgbaImage::pack(52, 211, 153, 255),
        false,
    );
    draw_text_px(
        &mut img,
        &font,
        20,
        166,
        "API_KEY=",
        RgbaImage::pack(148, 163, 184, 255),
        false,
    );
    // High-contrast secret token line (pixels in x=88..296, y=162..186 have rich color variation!)
    draw_text_px(
        &mut img,
        &font,
        88,
        166,
        "sk_live_9F8A7C6D5E4B3A21",
        RgbaImage::pack(251, 191, 36, 255),
        true,
    );
    draw_text_px(
        &mut img,
        &font,
        20,
        188,
        "[OK] node-06 synced  0 errors",
        RgbaImage::pack(125, 211, 252, 255),
        false,
    );

    img
}

// ============================================================================
// Presentation Mockup Engine (6 Backdrops, Padding, Radius, Chrome, Soft Shadow)
// ============================================================================

fn backdrop_pixel(backdrop: Backdrop, x: u32, y: u32, w: u32, h: u32) -> u32 {
    if backdrop == Backdrop::Transparent {
        return RgbaImage::pack(0, 0, 0, 0);
    }
    let den = (w + h).max(2) as i32;
    let t = (x + y) as i32;
    let half = den / 2;
    let (c0, c1, c2): ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8)) = match backdrop {
        Backdrop::OceanDusk => ((15, 23, 42), (29, 78, 216), (6, 182, 212)),
        Backdrop::SunsetRose => ((59, 7, 100), (225, 29, 72), (251, 146, 60)),
        Backdrop::AuroraMint => ((6, 78, 59), (13, 148, 136), (52, 211, 153)),
        Backdrop::CyberViolet => ((30, 27, 75), (124, 58, 237), (236, 72, 153)),
        Backdrop::SlateStudio => ((24, 34, 50), (51, 65, 85), (71, 85, 105)),
        Backdrop::Transparent => ((0, 0, 0), (0, 0, 0), (0, 0, 0)),
    };
    let (r, g, b) = if t <= half {
        (
            lerp_u8(c0.0, c1.0, t, half.max(1)),
            lerp_u8(c0.1, c1.1, t, half.max(1)),
            lerp_u8(c0.2, c1.2, t, half.max(1)),
        )
    } else {
        let u = t - half;
        let rem = (den - half).max(1);
        (
            lerp_u8(c1.0, c2.0, u, rem),
            lerp_u8(c1.1, c2.1, u, rem),
            lerp_u8(c1.2, c2.2, u, rem),
        )
    };
    RgbaImage::pack(r, g, b, 255)
}

/// Composite capture + all annotations + Presentation Mockup frame (backdrop, shadow,
/// rounded corners, optional FreeModOS/macOS window chrome titlebar).
pub fn composite_mockup(
    capture: &RgbaImage,
    annotations: &[Annotation],
    mockup: MockupConfig,
    caption: &str,
) -> RgbaImage {
    let font = Font8x16::embedded();

    // 1. Render all annotations onto a clean working copy of the capture
    let mut annotated = capture.clone();
    for ann in annotations {
        render_annotation(&mut annotated, &font, ann);
    }

    // 2. Build window card (optional 26px window chrome + annotated screenshot)
    let chrome_h: u32 = if mockup.window_chrome { WINDOW_CHROME_H } else { 0 };
    let card_w = annotated.width;
    let card_h = annotated.height + chrome_h;
    let pad = mockup.padding as u32;
    let out_w = card_w + pad * 2;
    let out_h = card_h + pad * 2;

    let mut card = RgbaImage::new(card_w, card_h, RgbaImage::pack(22, 30, 46, 255))
        .expect("valid card dimensions");

    if mockup.window_chrome {
        for y in 0..chrome_h {
            let r = lerp_u8(36, 24, y as i32, chrome_h as i32);
            let g = lerp_u8(46, 33, y as i32, chrome_h as i32);
            let b = lerp_u8(66, 50, y as i32, chrome_h as i32);
            let px = RgbaImage::pack(r, g, b, 255);
            for x in 0..card_w {
                card.set(x, y, px);
            }
        }
        // Traffic light window controls (Red, Amber, Green)
        fill_circle_px(&mut card, 14, 13, 4, RgbaImage::pack(255, 95, 86, 255));
        fill_circle_px(&mut card, 28, 13, 4, RgbaImage::pack(255, 189, 46, 255));
        fill_circle_px(&mut card, 42, 13, 4, RgbaImage::pack(39, 201, 63, 255));

        // Centered caption truncated to fit card width
        let max_chars = ((card_w as i32 - 110) / FONT_W).max(0) as usize;
        if max_chars >= 3 {
            let title: String = if caption.chars().count() > max_chars {
                let mut s: String = caption.chars().take(max_chars - 2).collect();
                s.push_str("..");
                s
            } else {
                String::from(caption)
            };
            let tw = (title.chars().count() as i32) * FONT_W;
            let tx = ((card_w as i32 - tw) / 2).max(56);
            draw_text_px(&mut card, &font, tx, 5, &title, RgbaImage::pack(203, 213, 225, 255), false);
        }
        // Crisp 1px separator line below chrome header
        fill_rect_px(&mut card, 0, chrome_h as i32 - 1, card_w as i32, 1, RgbaImage::pack(54, 70, 98, 255));
    }

    // Copy annotated screenshot into card below chrome
    for y in 0..annotated.height {
        let src_off = (y as usize) * (card_w as usize);
        let dst_off = ((y + chrome_h) as usize) * (card_w as usize);
        card.pixels[dst_off..dst_off + card_w as usize]
            .copy_from_slice(&annotated.pixels[src_off..src_off + card_w as usize]);
    }

    // 3. Render output canvas with gradient backdrop
    let mut out = RgbaImage::new(out_w, out_h, RgbaImage::pack(0, 0, 0, 0))
        .expect("valid mockup dimensions");
    for y in 0..out_h {
        for x in 0..out_w {
            out.set(x, y, backdrop_pixel(mockup.backdrop, x, y, out_w, out_h));
        }
    }

    let rad = (mockup.corner_radius as i32)
        .min(card_w as i32 / 2)
        .min(card_h as i32 / 2);

    // 4. Optional smooth integer-SDF soft drop shadow around the rounded card
    if mockup.soft_shadow && pad > 0 {
        let spread = (pad as i32).min(16).max(4);
        let sh_x = pad as i32;
        let sh_y = pad as i32 + (pad as i32 / 5).clamp(2, 6);
        let lx = sh_x + rad;
        let rx = sh_x + card_w as i32 - 1 - rad;
        let ty = sh_y + rad;
        let by = sh_y + card_h as i32 - 1 - rad;

        let min_x = (sh_x - spread).max(0);
        let min_y = (sh_y - spread).max(0);
        let max_x = (sh_x + card_w as i32 + spread).min(out_w as i32);
        let max_y = (sh_y + card_h as i32 + spread).min(out_h as i32);

        for py in min_y..max_y {
            for px in min_x..max_x {
                // Skip pixels directly inside the card itself
                if inside_rounded_rect(px, py, pad as i32, pad as i32, card_w as i32, card_h as i32, rad) {
                    continue;
                }
                let dx = if px < lx {
                    lx - px
                } else if px > rx {
                    px - rx
                } else {
                    0
                };
                let dy = if py < ty {
                    ty - py
                } else if py > by {
                    py - by
                } else {
                    0
                };
                let dist = isqrt_i32((dx as i64) * (dx as i64) + (dy as i64) * (dy as i64)) - rad;
                let d = dist.max(0);
                if d < spread {
                    let rem = spread - d;
                    // Smooth quadratic falloff up to alpha 118 (full shadow inside offset silhouette)
                    let alpha = ((rem * rem * 118) / (spread * spread)).clamp(0, 118) as u8;
                    if alpha > 0 {
                        put_blend(&mut out, px, py, 4, 8, 18, alpha);
                    }
                }
            }
        }
    }

    // 5. Blit rounded card onto output
    for cy in 0..card_h {
        let oy = pad + cy;
        for cx in 0..card_w {
            if inside_rounded_rect(cx as i32, cy as i32, 0, 0, card_w as i32, card_h as i32, rad) {
                let ox = pad + cx;
                let px = card.get(cx, cy);
                let (r, g, b, a) = RgbaImage::unpack(px);
                put_blend(&mut out, ox as i32, oy as i32, r, g, b, a);
            }
        }
    }

    // 6. Subtle glass highlight rim around card when padded
    if pad > 0 {
        stroke_rounded_rect_px(
            &mut out,
            pad as i32,
            pad as i32,
            card_w as i32,
            card_h as i32,
            rad,
            1,
            RgbaImage::pack(255, 255, 255, 58),
        );
    }

    out
}
