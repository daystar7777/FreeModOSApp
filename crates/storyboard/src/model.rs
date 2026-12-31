//! StoryBoard Pro — Pure-integer vector/stroke storyboard data model and
//! rasterizer (`384x216` logical 16:9 canvas, switchable aspect masks,
//! rule-of-thirds grid, onion-skin prev-board ghost, non-stacking marker wash,
//! and bold directional camera-blocking arrows).

use alloc::{format, string::String, vec, vec::Vec};
use gui_core::Rect;
use studio_io::RgbaImage;

pub const CANVAS_W: u32 = 384;
pub const CANVAS_H: u32 = 216;

/// Classic matte warm storyboard index card paper background (`#F5F2EB`).
pub const PAPER_ARGB: u32 = 0xFFF5_F2EB;
pub const TRANSPARENT: u32 = 0x0000_0000;

pub const SWATCH_COUNT: usize = 8;
pub const BRUSH_SIZES: [u8; 3] = [2, 4, 8];

pub const MIN_DURATION_DS: u16 = 5; // 0.5s
pub const MAX_DURATION_DS: u16 = 100; // 10.0s

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Swatch {
    pub name: &'static str,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Swatch {
    pub const fn to_argb(self) -> u32 {
        RgbaImage::pack(self.r, self.g, self.b, 255)
    }

    pub const fn to_argb_alpha(self, a: u8) -> u32 {
        RgbaImage::pack(self.r, self.g, self.b, a)
    }
}

/// 8 curated Storyboard Ink & Marker Wash Swatches.
pub const SWATCHES: [Swatch; SWATCH_COUNT] = [
    Swatch { name: "Charcoal", r: 30, g: 34, b: 43 },
    Swatch { name: "Warm Gray", r: 110, g: 106, b: 99 },
    Swatch { name: "Cool Wash", r: 100, g: 116, b: 139 },
    Swatch { name: "Blueprint Blue", r: 37, g: 99, b: 235 },
    Swatch { name: "Action Red", r: 220, g: 38, b: 38 },
    Swatch { name: "Highlight Amber", r: 217, g: 119, b: 6 },
    Swatch { name: "Sky Cyan", r: 8, g: 145, b: 178 },
    Swatch { name: "Paper White", r: 245, g: 242, b: 235 },
];

pub const SWATCH_CHARCOAL: u8 = 0;
pub const SWATCH_WARM_GRAY: u8 = 1;
pub const SWATCH_COOL_WASH: u8 = 2;
pub const SWATCH_BLUEPRINT: u8 = 3;
pub const SWATCH_ACTION_RED: u8 = 4;
pub const SWATCH_AMBER: u8 = 5;
pub const SWATCH_CYAN: u8 = 6;
pub const SWATCH_PAPER: u8 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectRatio {
    Widescreen16x9,
    Cinema239,
    Vertical9x16,
}

impl AspectRatio {
    pub const ALL: [Self; 3] = [Self::Widescreen16x9, Self::Cinema239, Self::Vertical9x16];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Widescreen16x9 => "16:9",
            Self::Cinema239 => "2.39:1",
            Self::Vertical9x16 => "9:16",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Widescreen16x9 => "16:9",
            Self::Cinema239 => "2.39",
            Self::Vertical9x16 => "9:16",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Widescreen16x9 => "16:9",
            Self::Cinema239 => "2.39:1",
            Self::Vertical9x16 => "9:16",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s.trim() {
            "2.39:1" | "2.39" | "scope" => Self::Cinema239,
            "9:16" | "vertical" => Self::Vertical9x16,
            _ => Self::Widescreen16x9,
        }
    }

    pub fn try_from_name(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("16:9") || t.eq_ignore_ascii_case("widescreen") || t == "0" {
            Some(Self::Widescreen16x9)
        } else if t.eq_ignore_ascii_case("2.39:1") || t.eq_ignore_ascii_case("2.39") || t.eq_ignore_ascii_case("scope") || t == "1" {
            Some(Self::Cinema239)
        } else if t.eq_ignore_ascii_case("9:16") || t.eq_ignore_ascii_case("vertical") || t == "2" {
            Some(Self::Vertical9x16)
        } else {
            None
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Cinema239,
            2 => Self::Vertical9x16,
            _ => Self::Widescreen16x9,
        }
    }

    /// Active unmasked safe frame inside the `384x216` logical canvas.
    pub const fn crop_rect(self) -> Rect {
        match self {
            Self::Widescreen16x9 => Rect::new(0, 0, CANVAS_W as i32, CANVAS_H as i32),
            // 384 / 2.39 ~= 160px tall centered -> 28px letterbox bars top & bottom
            Self::Cinema239 => Rect::new(0, 28, CANVAS_W as i32, (CANVAS_H - 28) as i32),
            // 216 * 9 / 16 = 121.5 -> 122px wide centered -> 131px pillarbox bars left & right
            Self::Vertical9x16 => Rect::new(131, 0, (CANVAS_W - 131) as i32, CANVAS_H as i32),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pencil,
    Marker,
    Line,
    Rect,
    Ellipse,
    CameraArrow,
    Eraser,
}

impl Tool {
    pub const ALL: [Self; 7] = [
        Self::Pencil,
        Self::Marker,
        Self::Line,
        Self::Rect,
        Self::Ellipse,
        Self::CameraArrow,
        Self::Eraser,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Pencil => "Pencil",
            Self::Marker => "Marker",
            Self::Line => "Line",
            Self::Rect => "Rect",
            Self::Ellipse => "Ellipse",
            Self::CameraArrow => "Camera Arrow",
            Self::Eraser => "Eraser",
        }
    }

    pub const fn rail_label(self) -> &'static str {
        match self {
            Self::Pencil => "Pencil (B)",
            Self::Marker => "Marker (M)",
            Self::Line => "Line (L)",
            Self::Rect => "Rect (R)",
            Self::Ellipse => "Ellipse (C)",
            Self::CameraArrow => "Arrow (A)",
            Self::Eraser => "Eraser (E)",
        }
    }

    pub const fn shortcut(self) -> &'static str {
        match self {
            Self::Pencil => "B",
            Self::Marker => "M",
            Self::Line => "L",
            Self::Rect => "R",
            Self::Ellipse => "C",
            Self::CameraArrow => "A",
            Self::Eraser => "E",
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Pencil,
            1 => Self::Marker,
            2 => Self::Line,
            3 => Self::Rect,
            4 => Self::Ellipse,
            5 => Self::CameraArrow,
            _ => Self::Eraser,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let s = name.trim();
        if s.eq_ignore_ascii_case("pencil") || s.eq_ignore_ascii_case("b") {
            Some(Self::Pencil)
        } else if s.eq_ignore_ascii_case("marker") || s.eq_ignore_ascii_case("wash") || s.eq_ignore_ascii_case("m") {
            Some(Self::Marker)
        } else if s.eq_ignore_ascii_case("line") || s.eq_ignore_ascii_case("l") {
            Some(Self::Line)
        } else if s.eq_ignore_ascii_case("rect") || s.eq_ignore_ascii_case("rectangle") || s.eq_ignore_ascii_case("r") {
            Some(Self::Rect)
        } else if s.eq_ignore_ascii_case("ellipse") || s.eq_ignore_ascii_case("circle") || s.eq_ignore_ascii_case("c") {
            Some(Self::Ellipse)
        } else if s.eq_ignore_ascii_case("arrow") || s.eq_ignore_ascii_case("camera_arrow") || s.eq_ignore_ascii_case("camarrow") || s.eq_ignore_ascii_case("a") {
            Some(Self::CameraArrow)
        } else if s.eq_ignore_ascii_case("eraser") || s.eq_ignore_ascii_case("erase") || s.eq_ignore_ascii_case("e") {
            Some(Self::Eraser)
        } else {
            None
        }
    }

    pub const fn to_stroke_kind(self) -> StrokeKind {
        match self {
            Self::Pencil => StrokeKind::Pencil,
            Self::Marker => StrokeKind::Marker,
            Self::Line => StrokeKind::Line,
            Self::Rect => StrokeKind::Rect,
            Self::Ellipse => StrokeKind::Ellipse,
            Self::CameraArrow => StrokeKind::CameraArrow,
            Self::Eraser => StrokeKind::Erase,
        }
    }

    pub const fn is_two_point_shape(self) -> bool {
        matches!(self, Self::Line | Self::Rect | Self::Ellipse | Self::CameraArrow)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotType {
    Ws,
    Ms,
    Cu,
    Ecu,
    Ots,
}

impl ShotType {
    pub const ALL: [Self; 5] = [Self::Ws, Self::Ms, Self::Cu, Self::Ecu, Self::Ots];

    pub const fn code(self) -> &'static str {
        match self {
            Self::Ws => "WS",
            Self::Ms => "MS",
            Self::Cu => "CU",
            Self::Ecu => "ECU",
            Self::Ots => "OTS",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Ws => "Wide Shot",
            Self::Ms => "Medium Shot",
            Self::Cu => "Close-Up",
            Self::Ecu => "Extreme Close-Up",
            Self::Ots => "Over-The-Shoulder",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "MS" => Self::Ms,
            "CU" => Self::Cu,
            "ECU" => Self::Ecu,
            "OTS" => Self::Ots,
            _ => Self::Ws,
        }
    }

    pub fn try_from_name(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("ws") || t.eq_ignore_ascii_case("wide") {
            Some(Self::Ws)
        } else if t.eq_ignore_ascii_case("ms") || t.eq_ignore_ascii_case("medium") {
            Some(Self::Ms)
        } else if t.eq_ignore_ascii_case("cu") || t.eq_ignore_ascii_case("closeup") || t.eq_ignore_ascii_case("close_up") {
            Some(Self::Cu)
        } else if t.eq_ignore_ascii_case("ecu") {
            Some(Self::Ecu)
        } else if t.eq_ignore_ascii_case("ots") {
            Some(Self::Ots)
        } else {
            None
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Ms,
            2 => Self::Cu,
            3 => Self::Ecu,
            4 => Self::Ots,
            _ => Self::Ws,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraMove {
    Static,
    PanL,
    PanR,
    TiltUp,
    ZoomIn,
    Dolly,
}

impl CameraMove {
    pub const ALL: [Self; 6] = [
        Self::Static,
        Self::PanL,
        Self::PanR,
        Self::TiltUp,
        Self::ZoomIn,
        Self::Dolly,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Static => "Static",
            Self::PanL => "Pan L",
            Self::PanR => "Pan R",
            Self::TiltUp => "Tilt Up",
            Self::ZoomIn => "Zoom In",
            Self::Dolly => "Dolly",
        }
    }

    pub const fn edl_tag(self) -> &'static str {
        match self {
            Self::Static => "STATIC",
            Self::PanL => "PANL",
            Self::PanR => "PANR",
            Self::TiltUp => "TILTUP",
            Self::ZoomIn => "ZOOMIN",
            Self::Dolly => "DOLLY",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "PAN L" | "PANL" | "PAN_L" => Self::PanL,
            "PAN R" | "PANR" | "PAN_R" => Self::PanR,
            "TILT UP" | "TILTUP" | "TILT_UP" => Self::TiltUp,
            "ZOOM IN" | "ZOOMIN" | "ZOOM_IN" => Self::ZoomIn,
            "DOLLY" => Self::Dolly,
            _ => Self::Static,
        }
    }

    pub fn try_from_name(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("static") || t.eq_ignore_ascii_case("none") {
            Some(Self::Static)
        } else if t.eq_ignore_ascii_case("pan_l") || t.eq_ignore_ascii_case("panl") || t.eq_ignore_ascii_case("pan l") {
            Some(Self::PanL)
        } else if t.eq_ignore_ascii_case("pan_r") || t.eq_ignore_ascii_case("panr") || t.eq_ignore_ascii_case("pan r") {
            Some(Self::PanR)
        } else if t.eq_ignore_ascii_case("tilt_up") || t.eq_ignore_ascii_case("tiltup") || t.eq_ignore_ascii_case("tilt up") {
            Some(Self::TiltUp)
        } else if t.eq_ignore_ascii_case("zoom_in") || t.eq_ignore_ascii_case("zoomin") || t.eq_ignore_ascii_case("zoom in") {
            Some(Self::ZoomIn)
        } else if t.eq_ignore_ascii_case("dolly") {
            Some(Self::Dolly)
        } else {
            None
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::PanL,
            2 => Self::PanR,
            3 => Self::TiltUp,
            4 => Self::ZoomIn,
            5 => Self::Dolly,
            _ => Self::Static,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Action,
    Dialogue,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i16,
    pub y: i16,
}

impl Point {
    pub const fn new(x: i16, y: i16) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeKind {
    Pencil,
    Marker,
    Line,
    Rect,
    Ellipse,
    CameraArrow,
    Erase,
}

impl StrokeKind {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Pencil => "pencil",
            Self::Marker => "marker",
            Self::Line => "line",
            Self::Rect => "rect",
            Self::Ellipse => "ellipse",
            Self::CameraArrow => "arrow",
            Self::Erase => "erase",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "marker" => Self::Marker,
            "line" => Self::Line,
            "rect" => Self::Rect,
            "ellipse" => Self::Ellipse,
            "arrow" | "camera_arrow" | "camarrow" => Self::CameraArrow,
            "erase" | "eraser" => Self::Erase,
            _ => Self::Pencil,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stroke {
    pub kind: StrokeKind,
    pub color_idx: u8,
    pub thickness: u8,
    pub points: Vec<Point>,
}

impl Stroke {
    pub fn new(kind: StrokeKind, color_idx: u8, thickness: u8, points: Vec<Point>) -> Self {
        Self {
            kind,
            color_idx: color_idx.min((SWATCH_COUNT - 1) as u8),
            thickness: thickness.clamp(1, 16),
            points,
        }
    }

    pub fn color_swatch(&self) -> Swatch {
        SWATCHES[(self.color_idx as usize).min(SWATCH_COUNT - 1)]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    pub shot_type: ShotType,
    pub camera_move: CameraMove,
    /// Duration in tenths of a second (`5..=100`, i.e. `0.5s..=10.0s`).
    pub duration_ds: u16,
    pub dialogue: String,
    pub action: String,
    pub strokes: Vec<Stroke>,
}

impl Board {
    pub fn blank() -> Self {
        Self {
            shot_type: ShotType::Ms,
            camera_move: CameraMove::Static,
            duration_ds: 20, // 2.0s
            dialogue: String::new(),
            action: String::from("New shot description"),
            strokes: Vec::new(),
        }
    }

    pub fn duration_text(&self) -> String {
        format_seconds_ds(self.duration_ds)
    }

    pub fn has_camera_arrow(&self) -> bool {
        self.strokes.iter().any(|s| s.kind == StrokeKind::CameraArrow)
    }
}

/// Format duration in deciseconds as `X.Ys` (e.g., `25` -> `"2.5s"`).
pub fn format_seconds_ds(ds: u16) -> String {
    format!("{}.{}s", ds / 10, ds % 10)
}

/// Format runtime in deciseconds as `MM:SS.d` (pure integer).
pub fn format_runtime_ds(total_ds: u32) -> String {
    let mins = total_ds / 600;
    let secs = (total_ds % 600) / 10;
    let tenths = total_ds % 10;
    format!("{:02}:{:02}.{}", mins, secs, tenths)
}

/// Convert duration in deciseconds to 24fps SMPTE frame count (pure integer, half-up).
pub const fn ds_to_frames24(ds: u16) -> u32 {
    ((ds as u32) * 24 + 5) / 10
}

/// Format 24fps frame counter as SMPTE non-drop-frame `HH:MM:SS:FF`.
pub fn frames_to_tc24(total_frames: u32) -> String {
    let ff = total_frames % 24;
    let total_secs = total_frames / 24;
    let ss = total_secs % 60;
    let total_mins = total_secs / 60;
    let mm = total_mins % 60;
    let hh = total_mins / 60;
    format!("{:02}:{:02}:{:02}:{:02}", hh, mm, ss, ff)
}

/// Exact pure-integer square root (floor).
pub fn isqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = 1u64 << ((64 - n.leading_zeros()).div_ceil(2));
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Straight-alpha `src` over `dst` (`0xAARRGGBB`, pure integer).
#[inline]
pub fn blend_argb(dst: u32, src: u32) -> u32 {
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
    let inv = 255 - sa32;
    let da32 = da as u32;
    let out_a = sa32 + (da32 * inv + 127) / 255;
    if out_a == 0 {
        return TRANSPARENT;
    }
    // Premultiplied straight-alpha over
    let r = (sr as u32 * sa32 * 255 + dr as u32 * da32 * inv + (out_a * 127)) / (out_a * 255);
    let g = (sg as u32 * sa32 * 255 + dg as u32 * da32 * inv + (out_a * 127)) / (out_a * 255);
    let b = (sb as u32 * sa32 * 255 + db as u32 * da32 * inv + (out_a * 127)) / (out_a * 255);
    RgbaImage::pack(
        r.min(255) as u8,
        g.min(255) as u8,
        b.min(255) as u8,
        out_a.min(255) as u8,
    )
}

/// Blend `src` over opaque `dst` (`alpha = 255`, pure integer fast path).
#[inline]
pub fn blend_over_opaque_u32(dst: u32, src: u32) -> u32 {
    let (sr, sg, sb, sa) = RgbaImage::unpack(src);
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return src;
    }
    let (dr, dg, db, _) = RgbaImage::unpack(dst);
    let sa32 = sa as u32;
    let inv = 255 - sa32;
    let r = ((sr as u32 * sa32 + dr as u32 * inv + 127) / 255) as u8;
    let g = ((sg as u32 * sa32 + dg as u32 * inv + 127) / 255) as u8;
    let b = ((sb as u32 * sa32 + db as u32 * inv + 127) / 255) as u8;
    RgbaImage::pack(r, g, b, 255)
}

#[inline]
fn put_ink_px(img: &mut RgbaImage, x: i32, y: i32, argb: u32, erase: bool) {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 {
        return;
    }
    let idx = (y as usize) * (img.width as usize) + (x as usize);
    if erase {
        img.pixels[idx] = TRANSPARENT;
    } else {
        img.pixels[idx] = blend_argb(img.pixels[idx], argb);
    }
}

fn stamp_disk_ink(img: &mut RgbaImage, cx: i32, cy: i32, thickness: i32, argb: u32, erase: bool) {
    let t = thickness.max(1);
    if t == 1 {
        put_ink_px(img, cx, cy, argb, erase);
        return;
    }
    if t == 2 {
        put_ink_px(img, cx, cy, argb, erase);
        put_ink_px(img, cx + 1, cy, argb, erase);
        put_ink_px(img, cx, cy + 1, argb, erase);
        put_ink_px(img, cx + 1, cy + 1, argb, erase);
        return;
    }
    let r = t / 2;
    let r2 = r * r + r / 2;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r2 {
                put_ink_px(img, cx + dx, cy + dy, argb, erase);
            }
        }
    }
}

fn stamp_disk_mask(mask: &mut [u8], w: i32, h: i32, cx: i32, cy: i32, radius: i32) {
    let r = radius.max(1);
    let r2 = r * r + r / 2;
    let y0 = (cy - r).max(0);
    let y1 = (cy + r).min(h - 1);
    let x0 = (cx - r).max(0);
    let x1 = (cx + r).min(w - 1);
    for y in y0..=y1 {
        let dy = y - cy;
        let row = (y as usize) * (w as usize);
        for x in x0..=x1 {
            let dx = x - cx;
            if dx * dx + dy * dy <= r2 {
                mask[row + x as usize] = 1;
            }
        }
    }
}

fn draw_line_ink(
    img: &mut RgbaImage,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    thickness: i32,
    argb: u32,
    erase: bool,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        stamp_disk_ink(img, x0, y0, thickness, argb, erase);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn draw_line_mask(
    mask: &mut [u8],
    w: i32,
    h: i32,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    radius: i32,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        stamp_disk_mask(mask, w, h, x0, y0, radius);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn draw_rect_ink(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, thickness: i32, argb: u32) {
    let lx = x0.min(x1);
    let rx = x0.max(x1);
    let ty = y0.min(y1);
    let by = y0.max(y1);
    draw_line_ink(img, lx, ty, rx, ty, thickness, argb, false);
    draw_line_ink(img, lx, by, rx, by, thickness, argb, false);
    draw_line_ink(img, lx, ty, lx, by, thickness, argb, false);
    draw_line_ink(img, rx, ty, rx, by, thickness, argb, false);
}

fn draw_ellipse_ink(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, thickness: i32, argb: u32) {
    let lx = x0.min(x1);
    let rx_end = x0.max(x1);
    let ty = y0.min(y1);
    let by = y0.max(y1);
    let cx = (lx + rx_end) / 2;
    let cy = (ty + by) / 2;
    let a = ((rx_end - lx) / 2).max(1) as i64;
    let b = ((by - ty) / 2).max(1) as i64;

    let a2 = a * a;
    let b2 = b * b;
    let two_a2 = 2 * a2;
    let two_b2 = 2 * b2;

    let mut x: i64 = 0;
    let mut y: i64 = b;
    let mut px: i64 = 0;
    let mut py: i64 = two_a2 * y;

    let plot4 = |img: &mut RgbaImage, ox: i64, oy: i64| {
        stamp_disk_ink(img, cx + ox as i32, cy + oy as i32, thickness, argb, false);
        stamp_disk_ink(img, cx - ox as i32, cy + oy as i32, thickness, argb, false);
        stamp_disk_ink(img, cx + ox as i32, cy - oy as i32, thickness, argb, false);
        stamp_disk_ink(img, cx - ox as i32, cy - oy as i32, thickness, argb, false);
    };

    plot4(img, x, y);

    // Region 1
    let mut p = b2 - (a2 * b) + (a2 / 4);
    while px < py {
        x += 1;
        px += two_b2;
        if p < 0 {
            p += b2 + px;
        } else {
            y -= 1;
            py -= two_a2;
            p += b2 + px - py;
        }
        plot4(img, x, y);
    }

    // Region 2
    p = b2 * (x * x + x) + b2 / 4 + a2 * (y - 1) * (y - 1) - a2 * b2;
    while y > 0 {
        y -= 1;
        py -= two_a2;
        if p > 0 {
            p += a2 - py;
        } else {
            x += 1;
            px += two_b2;
            p += a2 - py + px;
        }
        plot4(img, x, y);
    }
}

fn fill_triangle_ink(
    img: &mut RgbaImage,
    ax: i32,
    ay: i32,
    bx: i32,
    by: i32,
    cx: i32,
    cy: i32,
    argb: u32,
) {
    let min_x = ax.min(bx).min(cx).max(0);
    let max_x = ax.max(bx).max(cx).min(img.width as i32 - 1);
    let min_y = ay.min(by).min(cy).max(0);
    let max_y = ay.max(by).max(cy).min(img.height as i32 - 1);

    let edge = |x0: i32, y0: i32, x1: i32, y1: i32, px: i32, py: i32| -> i64 {
        (px - x0) as i64 * (y1 - y0) as i64 - (py - y0) as i64 * (x1 - x0) as i64
    };

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let e0 = edge(ax, ay, bx, by, x, y);
            let e1 = edge(bx, by, cx, cy, x, y);
            let e2 = edge(cx, cy, ax, ay, x, y);
            let has_neg = e0 < 0 || e1 < 0 || e2 < 0;
            let has_pos = e0 > 0 || e1 > 0 || e2 > 0;
            if !(has_neg && has_pos) {
                put_ink_px(img, x, y, argb, false);
            }
        }
    }
}

/// Draw a bold storyboard Camera Blocking Arrow with contrast halo, shaft, origin ring, and triangular head.
fn draw_camera_arrow_ink(
    img: &mut RgbaImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    thickness: i32,
    swatch: Swatch,
) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let dist_sq = (dx as i64) * (dx as i64) + (dy as i64) * (dy as i64);
    let len = isqrt(dist_sq as u64) as i32;
    let main_col = swatch.to_argb();
    if len < 4 {
        stamp_disk_ink(img, x0, y0, thickness + 2, main_col, false);
        return;
    }

    // Contrast halo color so arrow pops on both dark washes and light paper
    let luma = (swatch.r as u32 * 77 + swatch.g as u32 * 150 + swatch.b as u32 * 29) >> 8;
    let halo_col = if luma > 180 {
        RgbaImage::pack(24, 28, 36, 220)
    } else {
        RgbaImage::pack(250, 248, 242, 225)
    };

    let ux = dx * 256 / len;
    let uy = dy * 256 / len;
    let px = -uy;
    let py = ux;

    let shaft_w = (thickness + 2).clamp(4, 10);
    let head_len = (thickness * 3 + 12).min((len * 2) / 3).max(10);
    let head_hw = (head_len * 3) / 5;

    let base_x = x1 - (ux * head_len) / 256;
    let base_y = y1 - (uy * head_len) / 256;
    let shaft_end_x = x1 - (ux * (head_len * 3 / 4)) / 256;
    let shaft_end_y = y1 - (uy * (head_len * 3 / 4)) / 256;

    let lx = base_x + (px * head_hw) / 256;
    let ly = base_y + (py * head_hw) / 256;
    let rx = base_x - (px * head_hw) / 256;
    let ry = base_y - (py * head_hw) / 256;

    // 1. Halo outline under shaft + head
    draw_line_ink(img, x0, y0, shaft_end_x, shaft_end_y, shaft_w + 3, halo_col, false);
    draw_line_ink(img, x1, y1, lx, ly, 4, halo_col, false);
    draw_line_ink(img, x1, y1, rx, ry, 4, halo_col, false);
    draw_line_ink(img, lx, ly, rx, ry, 4, halo_col, false);

    // 2. Origin dot ring
    stamp_disk_ink(img, x0, y0, shaft_w + 4, halo_col, false);
    stamp_disk_ink(img, x0, y0, shaft_w + 2, main_col, false);

    // 3. Bold shaft + solid triangular arrowhead
    draw_line_ink(img, x0, y0, shaft_end_x, shaft_end_y, shaft_w, main_col, false);
    fill_triangle_ink(img, x1, y1, lx, ly, rx, ry, main_col);
}

fn rasterize_stroke_into(img: &mut RgbaImage, stroke: &Stroke, marker_mask: &mut Option<Vec<u8>>) {
    if stroke.points.is_empty() {
        return;
    }
    let sw = stroke.color_swatch();
    let t = stroke.thickness as i32;
    let first = stroke.points[0];
    let last = *stroke.points.last().unwrap_or(&first);

    match stroke.kind {
        StrokeKind::Pencil => {
            let col = sw.to_argb();
            if stroke.points.len() == 1 {
                stamp_disk_ink(img, first.x as i32, first.y as i32, t, col, false);
            } else {
                for w in stroke.points.windows(2) {
                    draw_line_ink(
                        img,
                        w[0].x as i32,
                        w[0].y as i32,
                        w[1].x as i32,
                        w[1].y as i32,
                        t,
                        col,
                        false,
                    );
                }
            }
        }
        StrokeKind::Erase => {
            let et = (t * 2).max(4);
            if stroke.points.len() == 1 {
                stamp_disk_ink(img, first.x as i32, first.y as i32, et, TRANSPARENT, true);
            } else {
                for w in stroke.points.windows(2) {
                    draw_line_ink(
                        img,
                        w[0].x as i32,
                        w[0].y as i32,
                        w[1].x as i32,
                        w[1].y as i32,
                        et,
                        TRANSPARENT,
                        true,
                    );
                }
            }
        }
        StrokeKind::Marker => {
            let w = img.width as i32;
            let h = img.height as i32;
            let mask = marker_mask.get_or_insert_with(|| vec![0u8; (w * h) as usize]);
            mask.fill(0);
            // Broad storyboard marker nib
            let radius = (t + 3).clamp(4, 14);
            if stroke.points.len() == 1 {
                stamp_disk_mask(mask, w, h, first.x as i32, first.y as i32, radius);
            } else {
                for seg in stroke.points.windows(2) {
                    draw_line_mask(
                        mask,
                        w,
                        h,
                        seg[0].x as i32,
                        seg[0].y as i32,
                        seg[1].x as i32,
                        seg[1].y as i32,
                        radius,
                    );
                }
            }
            let wash_col = sw.to_argb_alpha(108);
            for (idx, &hit) in mask.iter().enumerate() {
                if hit != 0 {
                    img.pixels[idx] = blend_argb(img.pixels[idx], wash_col);
                }
            }
        }
        StrokeKind::Line => {
            draw_line_ink(
                img,
                first.x as i32,
                first.y as i32,
                last.x as i32,
                last.y as i32,
                t,
                sw.to_argb(),
                false,
            );
        }
        StrokeKind::Rect => {
            draw_rect_ink(
                img,
                first.x as i32,
                first.y as i32,
                last.x as i32,
                last.y as i32,
                t,
                sw.to_argb(),
            );
        }
        StrokeKind::Ellipse => {
            draw_ellipse_ink(
                img,
                first.x as i32,
                first.y as i32,
                last.x as i32,
                last.y as i32,
                t,
                sw.to_argb(),
            );
        }
        StrokeKind::CameraArrow => {
            draw_camera_arrow_ink(
                img,
                first.x as i32,
                first.y as i32,
                last.x as i32,
                last.y as i32,
                t,
                sw,
            );
        }
    }
}

/// Rasterize only the ink/wash strokes of a board onto a transparent `384x216` RGBA layer.
pub fn rasterize_board_ink(board: &Board, preview_stroke: Option<&Stroke>) -> RgbaImage {
    let mut ink = RgbaImage::new(CANVAS_W, CANVAS_H, TRANSPARENT).expect("384x216 valid");
    let mut marker_mask: Option<Vec<u8>> = None;
    for s in &board.strokes {
        rasterize_stroke_into(&mut ink, s, &mut marker_mask);
    }
    if let Some(ps) = preview_stroke {
        rasterize_stroke_into(&mut ink, ps, &mut marker_mask);
    }
    ink
}

/// Draw camera-move HUD chevron & badge onto an RGBA storyboard image inside the safe frame.
fn draw_camera_move_hud(img: &mut RgbaImage, crop: Rect, cm: CameraMove) {
    if cm == CameraMove::Static {
        return;
    }
    let badge_w = 56i32;
    let badge_h = 14i32;
    let bx = (crop.right - badge_w - 6).max(crop.left + 4);
    let by = crop.top + 6;
    let bg = RgbaImage::pack(22, 27, 38, 195);
    let border = RgbaImage::pack(220, 38, 38, 230);
    for y in by..(by + badge_h) {
        for x in bx..(bx + badge_w) {
            if x >= 0 && y >= 0 && x < img.width as i32 && y < img.height as i32 {
                let is_edge = x == bx || x == bx + badge_w - 1 || y == by || y == by + badge_h - 1;
                let idx = (y as usize) * (img.width as usize) + (x as usize);
                img.pixels[idx] = blend_over_opaque_u32(img.pixels[idx], if is_edge { border } else { bg });
            }
        }
    }
    draw_mini_text(img, bx + 5, by + 4, cm.edl_tag(), RgbaImage::pack(255, 224, 178, 255));

    // Directional framing bracket cue on canvas edge
    let cue_col = RgbaImage::pack(220, 38, 38, 170);
    let mx = (crop.left + crop.right) / 2;
    let my = (crop.top + crop.bottom) / 2;
    match cm {
        CameraMove::PanR => {
            draw_line_ink(img, crop.right - 22, my, crop.right - 8, my, 2, cue_col, false);
            draw_line_ink(img, crop.right - 13, my - 5, crop.right - 8, my, 2, cue_col, false);
            draw_line_ink(img, crop.right - 13, my + 5, crop.right - 8, my, 2, cue_col, false);
        }
        CameraMove::PanL => {
            draw_line_ink(img, crop.left + 22, my, crop.left + 8, my, 2, cue_col, false);
            draw_line_ink(img, crop.left + 13, my - 5, crop.left + 8, my, 2, cue_col, false);
            draw_line_ink(img, crop.left + 13, my + 5, crop.left + 8, my, 2, cue_col, false);
        }
        CameraMove::TiltUp => {
            draw_line_ink(img, mx, crop.top + 22, mx, crop.top + 8, 2, cue_col, false);
            draw_line_ink(img, mx - 5, crop.top + 13, mx, crop.top + 8, 2, cue_col, false);
            draw_line_ink(img, mx + 5, crop.top + 13, mx, crop.top + 8, 2, cue_col, false);
        }
        CameraMove::ZoomIn | CameraMove::Dolly => {
            // Subtle inner safe-zoom corner ticks
            let inset = 18;
            let l = crop.left + inset;
            let r = crop.right - inset;
            let t = crop.top + inset;
            let b = crop.bottom - inset;
            let tick = 10;
            draw_line_ink(img, l, t, l + tick, t, 1, cue_col, false);
            draw_line_ink(img, l, t, l, t + tick, 1, cue_col, false);
            draw_line_ink(img, r, t, r - tick, t, 1, cue_col, false);
            draw_line_ink(img, r, t, r, t + tick, 1, cue_col, false);
            draw_line_ink(img, l, b, l + tick, b, 1, cue_col, false);
            draw_line_ink(img, l, b, l, b - tick, 1, cue_col, false);
            draw_line_ink(img, r, b, r - tick, b, 1, cue_col, false);
            draw_line_ink(img, r, b, r, b - tick, 1, cue_col, false);
        }
        CameraMove::Static => {}
    }
}

/// Composite a full `384x216` storyboard frame:
/// warm paper card + optional previous-board onion-skin ghost + board ink layer +
/// optional aspect-ratio letterbox/pillarbox mask + optional rule-of-thirds overlay +
/// optional camera-move HUD indicator.
pub fn render_board_image(
    board: &Board,
    prev_board: Option<&Board>,
    aspect: AspectRatio,
    show_grid: bool,
    show_onion: bool,
    show_cam_hud: bool,
    preview_stroke: Option<&Stroke>,
) -> RgbaImage {
    let mut out = RgbaImage::new(CANVAS_W, CANVAS_H, PAPER_ARGB).expect("384x216 valid");

    // 1. Optional Onion Skin ghost of previous board (tinted pale blueprint cyan)
    if show_onion {
        if let Some(prev) = prev_board {
            let prev_ink = rasterize_board_ink(prev, None);
            for (dst, &src) in out.pixels.iter_mut().zip(prev_ink.pixels.iter()) {
                let (_, _, _, a) = RgbaImage::unpack(src);
                if a > 0 {
                    let ghost_a = ((a as u32 * 56) / 255) as u8;
                    let ghost = RgbaImage::pack(37, 130, 220, ghost_a);
                    *dst = blend_over_opaque_u32(*dst, ghost);
                }
            }
        }
    }

    // 2. Current board ink & marker washes
    let ink = rasterize_board_ink(board, preview_stroke);
    for (dst, &src) in out.pixels.iter_mut().zip(ink.pixels.iter()) {
        if src != TRANSPARENT {
            *dst = blend_over_opaque_u32(*dst, src);
        }
    }

    // 3. Aspect-ratio letterbox / pillarbox matte mask
    let crop = aspect.crop_rect();
    if aspect != AspectRatio::Widescreen16x9 {
        let matte = RgbaImage::pack(14, 17, 24, 215);
        for y in 0..CANVAS_H as i32 {
            let row = (y as usize) * (CANVAS_W as usize);
            for x in 0..CANVAS_W as i32 {
                if x < crop.left || x >= crop.right || y < crop.top || y >= crop.bottom {
                    out.pixels[row + x as usize] =
                        blend_over_opaque_u32(out.pixels[row + x as usize], matte);
                }
            }
        }
        // Crisp amber cinema crop frame border
        let border = RgbaImage::pack(217, 155, 45, 220);
        for x in crop.left..crop.right {
            if crop.top > 0 {
                out.set(x as u32, crop.top as u32, border);
            }
            if crop.bottom < CANVAS_H as i32 {
                out.set(x as u32, (crop.bottom - 1) as u32, border);
            }
        }
        for y in crop.top..crop.bottom {
            if crop.left > 0 {
                out.set(crop.left as u32, y as u32, border);
            }
            if crop.right < CANVAS_W as i32 {
                out.set((crop.right - 1) as u32, y as u32, border);
            }
        }
    }

    // 4. Rule-of-Thirds composition grid inside safe frame
    if show_grid {
        let grid_col = RgbaImage::pack(37, 99, 235, 92);
        let cross_col = RgbaImage::pack(37, 99, 235, 155);
        let cw = crop.width();
        let ch = crop.height();
        let x1 = crop.left + cw / 3;
        let x2 = crop.left + (cw * 2) / 3;
        let y1 = crop.top + ch / 3;
        let y2 = crop.top + (ch * 2) / 3;

        for y in crop.top..crop.bottom {
            for &gx in &[x1, x2] {
                if gx >= 0 && gx < CANVAS_W as i32 {
                    let idx = (y as usize) * (CANVAS_W as usize) + (gx as usize);
                    out.pixels[idx] = blend_over_opaque_u32(out.pixels[idx], grid_col);
                }
            }
        }
        for x in crop.left..crop.right {
            for &gy in &[y1, y2] {
                if gy >= 0 && gy < CANVAS_H as i32 {
                    let idx = (gy as usize) * (CANVAS_W as usize) + (x as usize);
                    out.pixels[idx] = blend_over_opaque_u32(out.pixels[idx], grid_col);
                }
            }
        }
        // Subtle power-point & center crosshairs
        let cx = crop.left + cw / 2;
        let cy = crop.top + ch / 2;
        for d in -4..=4 {
            let px = cx + d;
            let py = cy + d;
            if px >= crop.left && px < crop.right {
                let idx = (cy as usize) * (CANVAS_W as usize) + (px as usize);
                out.pixels[idx] = blend_over_opaque_u32(out.pixels[idx], cross_col);
            }
            if py >= crop.top && py < crop.bottom {
                let idx = (py as usize) * (CANVAS_W as usize) + (cx as usize);
                out.pixels[idx] = blend_over_opaque_u32(out.pixels[idx], cross_col);
            }
        }
    }

    // 5. Optional Camera Move HUD indicator
    if show_cam_hud {
        draw_camera_move_hud(&mut out, crop, board.camera_move);
    }

    out
}

/// Exact integer 3x3 box-filter downsample of `384x216` -> `128x72` for crisp timeline thumbnails.
pub fn downsample_thumb_128x72(src: &RgbaImage) -> RgbaImage {
    let mut dst = RgbaImage::new(128, 72, PAPER_ARGB).expect("128x72 valid");
    for ty in 0..72u32 {
        let sy0 = ty * 3;
        for tx in 0..128u32 {
            let sx0 = tx * 3;
            let mut r_sum = 0u32;
            let mut g_sum = 0u32;
            let mut b_sum = 0u32;
            for dy in 0..3u32 {
                let row = ((sy0 + dy) as usize) * (src.width as usize);
                for dx in 0..3u32 {
                    let px = src.pixels[row + (sx0 + dx) as usize];
                    r_sum += (px >> 16) & 0xFF;
                    g_sum += (px >> 8) & 0xFF;
                    b_sum += px & 0xFF;
                }
            }
            dst.set(
                tx,
                ty,
                RgbaImage::pack(
                    ((r_sum + 4) / 9) as u8,
                    ((g_sum + 4) / 9) as u8,
                    ((b_sum + 4) / 9) as u8,
                    255,
                ),
            );
        }
    }
    dst
}

/// Downsample `384x216` -> `256x144` (exact 3:2 rational box filter, pure integer) for PNG contact sheets.
pub fn downsample_panel_256x144(src: &RgbaImage) -> RgbaImage {
    let mut dst = RgbaImage::new(256, 144, PAPER_ARGB).expect("256x144 valid");
    for dy in 0..144u32 {
        let sy0 = (dy * 3) / 2;
        let sy1 = (sy0 + 1).min(CANVAS_H - 1);
        for dx in 0..256u32 {
            let sx0 = (dx * 3) / 2;
            let sx1 = (sx0 + 1).min(CANVAS_W - 1);
            let p00 = src.get(sx0, sy0);
            let p10 = src.get(sx1, sy0);
            let p01 = src.get(sx0, sy1);
            let p11 = src.get(sx1, sy1);
            let r = (((p00 >> 16) & 0xFF) * 2
                + ((p10 >> 16) & 0xFF)
                + ((p01 >> 16) & 0xFF)
                + ((p11 >> 16) & 0xFF)
                + 2)
                / 5;
            let g = (((p00 >> 8) & 0xFF) * 2
                + ((p10 >> 8) & 0xFF)
                + ((p01 >> 8) & 0xFF)
                + ((p11 >> 8) & 0xFF)
                + 2)
                / 5;
            let b = ((p00 & 0xFF) * 2
                + (p10 & 0xFF)
                + (p01 & 0xFF)
                + (p11 & 0xFF)
                + 2)
                / 5;
            dst.set(dx, dy, RgbaImage::pack(r as u8, g as u8, b as u8, 255));
        }
    }
    dst
}

// ============================================================================
// Compact pure-integer 5x7 ASCII bitmap font for PNG contact sheets & HUD tags
// ============================================================================

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x11, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x0A, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '#' => [0x0A, 0x1F, 0x0A, 0x0A, 0x1F, 0x0A, 0x00],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        _ => [0x00; 7],
    }
}

/// Draw crisp 5x7 uppercase bitmap text into an `RgbaImage`.
pub fn draw_mini_text(img: &mut RgbaImage, mut x: i32, y: i32, text: &str, color: u32) {
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5i32 {
                if (bits & (1 << (4 - rx))) != 0 {
                    let px = x + rx;
                    let py = y + ry as i32;
                    if px >= 0 && py >= 0 && px < img.width as i32 && py < img.height as i32 {
                        let idx = (py as usize) * (img.width as usize) + (px as usize);
                        img.pixels[idx] = blend_over_opaque_u32(img.pixels[idx], color);
                    }
                }
            }
        }
        x += 6;
    }
}
