//! Core image processing pipeline, histogram analyzer, batch queue state machine,
//! config persistence serializer, and deterministic UI layout/hit-testing for ImgBatch.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal `x86_64-unknown-none` (`no_std + alloc`, zero float).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;

use crate::codecs::{encode_image, Image, ImageFormat};
use crate::samples;

pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;

pub const SCALES: [u32; 6] = [25, 50, 75, 100, 150, 200];
pub const QUEUE_VISIBLE_ROWS: usize = 6;
pub const FILTER_MAX_LEN: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    QueueList,
    QueueFilter,
    Preview,
    Tone(ToneSlider),
}

impl FocusArea {
    pub const ORDER: [Self; 6] = [
        Self::QueueList,
        Self::QueueFilter,
        Self::Preview,
        Self::Tone(ToneSlider::Contrast),
        Self::Tone(ToneSlider::Brightness),
        Self::Tone(ToneSlider::Saturation),
    ];

    pub fn next(self) -> Self {
        let idx = Self::ORDER.iter().position(|&f| f == self).unwrap_or(0);
        Self::ORDER[(idx + 1) % Self::ORDER.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ORDER.iter().position(|&f| f == self).unwrap_or(0);
        Self::ORDER[(idx + Self::ORDER.len() - 1) % Self::ORDER.len()]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::QueueList => "Queue List",
            Self::QueueFilter => "Queue Filter",
            Self::Preview => "Preview",
            Self::Tone(ToneSlider::Contrast) => "Contrast",
            Self::Tone(ToneSlider::Brightness) => "Brightness",
            Self::Tone(ToneSlider::Saturation) => "Saturation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    WebOpt,
    Mono,
    Sepia,
    Thumb,
    XRay,
}

impl Preset {
    pub const ALL: [Self; 5] = [Self::WebOpt, Self::Mono, Self::Sepia, Self::Thumb, Self::XRay];

    pub const fn label(self) -> &'static str {
        match self {
            Self::WebOpt => "Web Opt",
            Self::Mono => "Mono",
            Self::Sepia => "Sepia",
            Self::Thumb => "Thumb",
            Self::XRay => "X-Ray",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::WebOpt => "webopt",
            Self::Mono => "mono",
            Self::Sepia => "sepia",
            Self::Thumb => "thumb",
            Self::XRay => "xray",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "webopt" => Some(Self::WebOpt),
            "mono" => Some(Self::Mono),
            "sepia" => Some(Self::Sepia),
            "thumb" => Some(Self::Thumb),
            "xray" => Some(Self::XRay),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Split,
    SideBySide,
    After,
    Before,
}

impl ViewMode {
    pub const ALL: [Self; 4] = [Self::Split, Self::SideBySide, Self::After, Self::Before];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Split => "Split",
            Self::SideBySide => "Side",
            Self::After => "After",
            Self::Before => "Before",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Split => "split",
            Self::SideBySide => "side",
            Self::After => "after",
            Self::Before => "before",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "split" => Some(Self::Split),
            "side" => Some(Self::SideBySide),
            "after" => Some(Self::After),
            "before" => Some(Self::Before),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    Grayscale,
    Sepia,
    Invert,
    Sharpen,
    Blur,
    Edges,
}

impl FilterKind {
    pub const ALL: [Self; 6] = [
        Self::Grayscale,
        Self::Sepia,
        Self::Invert,
        Self::Sharpen,
        Self::Blur,
        Self::Edges,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Grayscale => "Gray",
            Self::Sepia => "Sepia",
            Self::Invert => "Invert",
            Self::Sharpen => "Sharp",
            Self::Blur => "Blur",
            Self::Edges => "Edges",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToneSlider {
    Contrast,
    Brightness,
    Saturation,
}

impl ToneSlider {
    pub const ALL: [Self; 3] = [Self::Contrast, Self::Brightness, Self::Saturation];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Contrast => "Contrast",
            Self::Brightness => "Brightness",
            Self::Saturation => "Saturation",
        }
    }

    pub const fn range(self) -> (i32, i32, i32) {
        match self {
            Self::Contrast => (-60, 80, 10),
            Self::Brightness => (-60, 60, 10),
            Self::Saturation => (-100, 100, 20),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineConfig {
    pub scale_pct: u32,
    pub bilinear: bool,
    /// Quarter-turns clockwise: 0, 1 (90), 2 (180), 3 (270).
    pub rotation: u8,
    pub flip_h: bool,
    pub grayscale: bool,
    pub sepia: bool,
    pub invert: bool,
    pub sharpen: bool,
    pub blur: bool,
    pub edges: bool,
    pub contrast: i32,
    pub brightness: i32,
    pub saturation: i32,
    pub format: ImageFormat,
    pub oxi_opt: bool,
    pub preset: Option<Preset>,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self::from_preset(Preset::WebOpt)
    }
}

impl PipelineConfig {
    pub fn neutral() -> Self {
        Self {
            scale_pct: 100,
            bilinear: true,
            rotation: 0,
            flip_h: false,
            grayscale: false,
            sepia: false,
            invert: false,
            sharpen: false,
            blur: false,
            edges: false,
            contrast: 0,
            brightness: 0,
            saturation: 0,
            format: ImageFormat::Png,
            oxi_opt: true,
            preset: None,
        }
    }

    pub fn from_preset(preset: Preset) -> Self {
        let mut cfg = Self::neutral();
        cfg.preset = Some(preset);
        match preset {
            Preset::WebOpt => {
                cfg.scale_pct = 75;
                cfg.sharpen = true;
                cfg.contrast = 20;
                cfg.saturation = 20;
                cfg.format = ImageFormat::Png;
                cfg.oxi_opt = true;
            }
            Preset::Mono => {
                cfg.scale_pct = 100;
                cfg.grayscale = true;
                cfg.contrast = 40;
                cfg.sharpen = true;
                cfg.format = ImageFormat::Png;
                cfg.oxi_opt = true;
            }
            Preset::Sepia => {
                cfg.scale_pct = 100;
                cfg.sepia = true;
                cfg.contrast = 10;
                cfg.brightness = 10;
                cfg.format = ImageFormat::Bmp;
            }
            Preset::Thumb => {
                cfg.scale_pct = 50;
                cfg.bilinear = true;
                cfg.sharpen = true;
                cfg.format = ImageFormat::Png;
                cfg.oxi_opt = true;
            }
            Preset::XRay => {
                cfg.scale_pct = 100;
                cfg.invert = true;
                cfg.edges = true;
                cfg.contrast = 20;
                cfg.format = ImageFormat::Ppm;
            }
        }
        cfg
    }

    pub fn filter_enabled(&self, kind: FilterKind) -> bool {
        match kind {
            FilterKind::Grayscale => self.grayscale,
            FilterKind::Sepia => self.sepia,
            FilterKind::Invert => self.invert,
            FilterKind::Sharpen => self.sharpen,
            FilterKind::Blur => self.blur,
            FilterKind::Edges => self.edges,
        }
    }

    pub fn toggle_filter(&mut self, kind: FilterKind) {
        self.preset = None;
        match kind {
            FilterKind::Grayscale => {
                self.grayscale = !self.grayscale;
                if self.grayscale {
                    self.sepia = false;
                }
            }
            FilterKind::Sepia => {
                self.sepia = !self.sepia;
                if self.sepia {
                    self.grayscale = false;
                }
            }
            FilterKind::Invert => self.invert = !self.invert,
            FilterKind::Sharpen => {
                self.sharpen = !self.sharpen;
                if self.sharpen {
                    self.blur = false;
                }
            }
            FilterKind::Blur => {
                self.blur = !self.blur;
                if self.blur {
                    self.sharpen = false;
                }
            }
            FilterKind::Edges => self.edges = !self.edges,
        }
    }

    pub fn tone_value(&self, slider: ToneSlider) -> i32 {
        match slider {
            ToneSlider::Contrast => self.contrast,
            ToneSlider::Brightness => self.brightness,
            ToneSlider::Saturation => self.saturation,
        }
    }

    pub fn set_tone_value(&mut self, slider: ToneSlider, value: i32) {
        let (lo, hi, _) = slider.range();
        let clamped = value.clamp(lo, hi);
        self.preset = None;
        match slider {
            ToneSlider::Contrast => self.contrast = clamped,
            ToneSlider::Brightness => self.brightness = clamped,
            ToneSlider::Saturation => self.saturation = clamped,
        }
    }

    pub fn nudge_tone(&mut self, slider: ToneSlider, dir: i32) {
        let (_, _, step) = slider.range();
        let cur = self.tone_value(slider);
        self.set_tone_value(slider, cur + dir * step);
    }

    pub fn active_filter_count(&self) -> usize {
        let mut n = 0usize;
        for f in FilterKind::ALL {
            if self.filter_enabled(f) {
                n += 1;
            }
        }
        if self.contrast != 0 {
            n += 1;
        }
        if self.brightness != 0 {
            n += 1;
        }
        if self.saturation != 0 {
            n += 1;
        }
        if self.rotation != 0 {
            n += 1;
        }
        if self.flip_h {
            n += 1;
        }
        n
    }

    pub fn output_dims(&self, src_w: u32, src_h: u32) -> (u32, u32) {
        let (rw, rh) = if self.rotation % 2 == 1 {
            (src_h, src_w)
        } else {
            (src_w, src_h)
        };
        let ow = ((rw as u64 * self.scale_pct as u64 + 50) / 100).clamp(1, 2048) as u32;
        let oh = ((rh as u64 * self.scale_pct as u64 + 50) / 100).clamp(1, 2048) as u32;
        (ow, oh)
    }

    pub fn suffix_tag(&self) -> String {
        let mut tag = format!("{}p", self.scale_pct);
        if self.grayscale {
            tag.push_str("_gray");
        } else if self.sepia {
            tag.push_str("_sepia");
        }
        if self.invert {
            tag.push_str("_inv");
        }
        if self.edges {
            tag.push_str("_edge");
        } else if self.sharpen {
            tag.push_str("_sharp");
        } else if self.blur {
            tag.push_str("_blur");
        }
        tag
    }
}

// ============================================================================
// Pure Integer Image Processing Pipeline
// ============================================================================

fn transform_geometry(src: &Image, rotation: u8, flip_h: bool) -> Image {
    let rot = rotation & 3;
    if rot == 0 && !flip_h {
        return src.clone();
    }
    let sw = src.width;
    let sh = src.height;
    let (dw, dh) = if rot % 2 == 1 { (sh, sw) } else { (sw, sh) };
    let mut dst = Image::new(dw, dh, 0).unwrap_or_else(|| src.clone());
    for y in 0..dh {
        for x in 0..dw {
            let fx = if flip_h { dw - 1 - x } else { x };
            let (sx, sy) = match rot {
                1 => (y, sh - 1 - fx),          // 90 deg CW
                2 => (sw - 1 - fx, sh - 1 - y), // 180 deg
                3 => (sw - 1 - y, fx),          // 270 deg CW
                _ => (fx, y),
            };
            dst.set(x, y, src.get(sx, sy));
        }
    }
    dst
}

pub fn resize_image(src: &Image, dst_w: u32, dst_h: u32, bilinear: bool) -> Image {
    let dst_w = dst_w.clamp(1, 2048);
    let dst_h = dst_h.clamp(1, 2048);
    if dst_w == src.width && dst_h == src.height {
        return src.clone();
    }
    let Some(mut dst) = Image::new(dst_w, dst_h, 0) else {
        return src.clone();
    };
    let sw = src.width as u64;
    let sh = src.height as u64;

    if !bilinear || src.width == 1 || src.height == 1 {
        for y in 0..dst_h {
            let sy = ((y as u64 * sh) / dst_h as u64).min(sh - 1) as u32;
            let srow = (sy as usize) * (src.width as usize);
            let drow = (y as usize) * (dst_w as usize);
            for x in 0..dst_w {
                let sx = ((x as u64 * sw) / dst_w as u64).min(sw - 1) as u32;
                dst.pixels[drow + x as usize] = src.pixels[srow + sx as usize];
            }
        }
        return dst;
    }

    // Fixed-point 16.16 bilinear resampling (zero float).
    let max_x = ((sw - 1) << 16) as u64;
    let max_y = ((sh - 1) << 16) as u64;
    let step_x = if dst_w > 1 { max_x / (dst_w as u64 - 1) } else { 0 };
    let step_y = if dst_h > 1 { max_y / (dst_h as u64 - 1) } else { 0 };

    for y in 0..dst_h {
        let fy_full = (y as u64 * step_y).min(max_y);
        let y0 = (fy_full >> 16) as u32;
        let y1 = (y0 + 1).min(src.height - 1);
        let wy = ((fy_full >> 8) & 0xFF) as u32;
        let iwy = 256 - wy;
        let drow = (y as usize) * (dst_w as usize);

        for x in 0..dst_w {
            let fx_full = (x as u64 * step_x).min(max_x);
            let x0 = (fx_full >> 16) as u32;
            let x1 = (x0 + 1).min(src.width - 1);
            let wx = ((fx_full >> 8) & 0xFF) as u32;
            let iwx = 256 - wx;

            let (r00, g00, b00) = Image::unpack(src.get(x0, y0));
            let (r10, g10, b10) = Image::unpack(src.get(x1, y0));
            let (r01, g01, b01) = Image::unpack(src.get(x0, y1));
            let (r11, g11, b11) = Image::unpack(src.get(x1, y1));

            let w00 = iwx * iwy;
            let w10 = wx * iwy;
            let w01 = iwx * wy;
            let w11 = wx * wy;

            let r = ((r00 as u32 * w00 + r10 as u32 * w10 + r01 as u32 * w01 + r11 as u32 * w11 + 32768) >> 16) as u8;
            let g = ((g00 as u32 * w00 + g10 as u32 * w10 + g01 as u32 * w01 + g11 as u32 * w11 + 32768) >> 16) as u8;
            let b = ((b00 as u32 * w00 + b10 as u32 * w10 + b01 as u32 * w01 + b11 as u32 * w11 + 32768) >> 16) as u8;
            dst.pixels[drow + x as usize] = Image::rgb(r, g, b);
        }
    }
    dst
}

#[inline]
fn clamp_u8(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

fn apply_pixel_filters(img: &mut Image, cfg: &PipelineConfig) {
    // Contrast factor in 8.8 fixed point: contrast in -60..=80 -> factor ~ 0.40..2.60
    let c_factor: i32 = if cfg.contrast >= 0 {
        256 + (cfg.contrast * 5) // +80 -> 656 (2.56x)
    } else {
        (256 + cfg.contrast * 3).max(64) // -60 -> 76 (0.30x)
    };
    let sat_factor: i32 = 256 + (cfg.saturation * 256) / 100; // -100 -> 0, 0 -> 256, +100 -> 512
    let bright = cfg.brightness * 2; // -120..+120

    for px in &mut img.pixels {
        let (r0, g0, b0) = Image::unpack(*px);
        let mut r = r0 as i32;
        let mut g = g0 as i32;
        let mut b = b0 as i32;

        // 1. Brightness
        if bright != 0 {
            r = (r + bright).clamp(0, 255);
            g = (g + bright).clamp(0, 255);
            b = (b + bright).clamp(0, 255);
        }

        // 2. Contrast around midpoint 128
        if cfg.contrast != 0 {
            r = (((r - 128) * c_factor) >> 8) + 128;
            g = (((g - 128) * c_factor) >> 8) + 128;
            b = (((b - 128) * c_factor) >> 8) + 128;
            r = r.clamp(0, 255);
            g = g.clamp(0, 255);
            b = b.clamp(0, 255);
        }

        // 3. Saturation
        if cfg.saturation != 0 {
            let luma = (54 * r + 183 * g + 19 * b) >> 8;
            r = (luma + (((r - luma) * sat_factor) >> 8)).clamp(0, 255);
            g = (luma + (((g - luma) * sat_factor) >> 8)).clamp(0, 255);
            b = (luma + (((b - luma) * sat_factor) >> 8)).clamp(0, 255);
        }

        // 4. Grayscale (Rec.709 integer luma)
        if cfg.grayscale {
            let y = clamp_u8((54 * r + 183 * g + 19 * b + 128) >> 8) as i32;
            r = y;
            g = y;
            b = y;
        }

        // 5. Sepia tone (8.8 fixed point classic matrix)
        if cfg.sepia {
            let sr = (101 * r + 197 * g + 48 * b) >> 8;
            let sg = (89 * r + 176 * g + 43 * b) >> 8;
            let sb = (70 * r + 137 * g + 34 * b) >> 8;
            r = sr.clamp(0, 255);
            g = sg.clamp(0, 255);
            b = sb.clamp(0, 255);
        }

        // 6. Invert
        if cfg.invert {
            r = 255 - r;
            g = 255 - g;
            b = 255 - b;
        }

        *px = Image::rgb(r as u8, g as u8, b as u8);
    }
}

fn apply_blur_3x3(src: &Image) -> Image {
    let w = src.width as i32;
    let h = src.height as i32;
    let mut dst = src.clone();
    for y in 0..h {
        let ym = (y - 1).max(0) as u32;
        let yc = y as u32;
        let yp = (y + 1).min(h - 1) as u32;
        for x in 0..w {
            let xm = (x - 1).max(0) as u32;
            let xc = x as u32;
            let xp = (x + 1).min(w - 1) as u32;
            let samples = [
                (src.get(xm, ym), 1),
                (src.get(xc, ym), 2),
                (src.get(xp, ym), 1),
                (src.get(xm, yc), 2),
                (src.get(xc, yc), 4),
                (src.get(xp, yc), 2),
                (src.get(xm, yp), 1),
                (src.get(xc, yp), 2),
                (src.get(xp, yp), 1),
            ];
            let (mut rs, mut gs, mut bs) = (8i32, 8i32, 8i32);
            for (px, wt) in samples {
                let (r, g, b) = Image::unpack(px);
                rs += r as i32 * wt;
                gs += g as i32 * wt;
                bs += b as i32 * wt;
            }
            dst.set(xc, yc, Image::rgb((rs >> 4) as u8, (gs >> 4) as u8, (bs >> 4) as u8));
        }
    }
    dst
}

fn apply_sharpen_3x3(src: &Image) -> Image {
    let w = src.width as i32;
    let h = src.height as i32;
    let mut dst = src.clone();
    for y in 0..h {
        let ym = (y - 1).max(0) as u32;
        let yc = y as u32;
        let yp = (y + 1).min(h - 1) as u32;
        for x in 0..w {
            let xm = (x - 1).max(0) as u32;
            let xc = x as u32;
            let xp = (x + 1).min(w - 1) as u32;
            let (rc, gc, bc) = Image::unpack(src.get(xc, yc));
            let (rt, gt, bt) = Image::unpack(src.get(xc, ym));
            let (rb, gb, bb) = Image::unpack(src.get(xc, yp));
            let (rl, gl, bl) = Image::unpack(src.get(xm, yc));
            let (rr, gr, br) = Image::unpack(src.get(xp, yc));
            // 50% blend with [0,-1,0; -1,5,-1; 0,-1,0] -> (6*c - (t+b+l+r)) / 2
            let r = clamp_u8((6 * rc as i32 - (rt as i32 + rb as i32 + rl as i32 + rr as i32)) / 2);
            let g = clamp_u8((6 * gc as i32 - (gt as i32 + gb as i32 + gl as i32 + gr as i32)) / 2);
            let b = clamp_u8((6 * bc as i32 - (bt as i32 + bb as i32 + bl as i32 + br as i32)) / 2);
            dst.set(xc, yc, Image::rgb(r, g, b));
        }
    }
    dst
}

fn apply_sobel_edges(src: &Image) -> Image {
    let w = src.width as i32;
    let h = src.height as i32;
    let mut dst = src.clone();
    let luma = |px: u32| -> i32 {
        let (r, g, b) = Image::unpack(px);
        (54 * r as i32 + 183 * g as i32 + 19 * b as i32) >> 8
    };
    for y in 0..h {
        let ym = (y - 1).max(0) as u32;
        let yc = y as u32;
        let yp = (y + 1).min(h - 1) as u32;
        for x in 0..w {
            let xm = (x - 1).max(0) as u32;
            let xc = x as u32;
            let xp = (x + 1).min(w - 1) as u32;
            let tl = luma(src.get(xm, ym));
            let tc = luma(src.get(xc, ym));
            let tr = luma(src.get(xp, ym));
            let ml = luma(src.get(xm, yc));
            let mr = luma(src.get(xp, yc));
            let bl = luma(src.get(xm, yp));
            let bc = luma(src.get(xc, yp));
            let br = luma(src.get(xp, yp));
            let gx = -tl + tr - 2 * ml + 2 * mr - bl + br;
            let gy = -tl - 2 * tc - tr + bl + 2 * bc + br;
            let mag = (gx.abs() + gy.abs()).min(255);
            // Cyan-tinted luminous edge map mixed slightly with source
            let (sr, sg, sb) = Image::unpack(src.get(xc, yc));
            let er = clamp_u8((sr as i32 / 4) + (mag * 3 / 4));
            let eg = clamp_u8((sg as i32 / 4) + mag);
            let eb = clamp_u8((sb as i32 / 4) + (mag * 5 / 4));
            dst.set(xc, yc, Image::rgb(er, eg, eb));
        }
    }
    dst
}

/// Runs the full configured image processing pipeline.
pub fn process_image(src: &Image, cfg: &PipelineConfig) -> Image {
    let mut img = transform_geometry(src, cfg.rotation, cfg.flip_h);
    let (ow, oh) = cfg.output_dims(src.width, src.height);
    if img.width != ow || img.height != oh {
        img = resize_image(&img, ow, oh, cfg.bilinear);
    }
    apply_pixel_filters(&mut img, cfg);
    if cfg.blur {
        img = apply_blur_3x3(&img);
    } else if cfg.sharpen {
        img = apply_sharpen_3x3(&img);
    }
    if cfg.edges {
        img = apply_sobel_edges(&img);
    }
    img
}

/// Creates a crisp downsampled thumbnail (up to `max_w x max_h`) for the queue sidebar.
pub fn make_thumbnail(src: &Image, max_w: u32, max_h: u32) -> Image {
    let sw = src.width.max(1);
    let sh = src.height.max(1);
    let (tw, th) = if sw * max_h >= sh * max_w {
        (max_w, ((sh * max_w) / sw).max(1))
    } else {
        (((sw * max_h) / sh).max(1), max_h)
    };
    resize_image(src, tw, th, true)
}

// ============================================================================
// Live RGB / Luma Histogram (64 bins)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Histogram {
    pub r: [u32; 64],
    pub g: [u32; 64],
    pub b: [u32; 64],
    pub luma: [u32; 64],
    pub peak: u32,
    pub mean_luma: u8,
}

pub fn compute_histogram(img: &Image) -> Histogram {
    let mut r = [0u32; 64];
    let mut g = [0u32; 64];
    let mut b = [0u32; 64];
    let mut luma = [0u32; 64];
    let mut luma_sum = 0u64;

    for &px in &img.pixels {
        let (rv, gv, bv) = Image::unpack(px);
        let y = ((54 * rv as u32 + 183 * gv as u32 + 19 * bv as u32) >> 8).min(255);
        r[(rv >> 2) as usize] += 1;
        g[(gv >> 2) as usize] += 1;
        b[(bv >> 2) as usize] += 1;
        luma[(y >> 2) as usize] += 1;
        luma_sum += y as u64;
    }

    let mut peak = 1u32;
    for i in 0..64 {
        peak = peak.max(r[i]).max(g[i]).max(b[i]).max(luma[i]);
    }
    let count = img.pixels.len().max(1) as u64;
    Histogram {
        r,
        g,
        b,
        luma,
        peak,
        mean_luma: (luma_sum / count).min(255) as u8,
    }
}

// ============================================================================
// Batch Queue & Application State
// ============================================================================

#[derive(Debug, Clone)]
pub struct QueueItem {
    pub name: String,
    pub source_path: Option<String>,
    pub source_format: ImageFormat,
    pub source_bytes: usize,
    pub image: Image,
    pub thumb: Image,
    pub enabled: bool,
    pub last_export_bytes: Option<usize>,
    pub last_export_path: Option<String>,
}

impl QueueItem {
    pub fn from_image(
        name: String,
        source_path: Option<String>,
        source_format: ImageFormat,
        source_bytes: usize,
        image: Image,
    ) -> Self {
        let thumb = make_thumbnail(&image, 28, 28);
        Self {
            name,
            source_path,
            source_format,
            source_bytes: if source_bytes > 0 {
                source_bytes
            } else {
                image.raw_rgb_bytes()
            },
            image,
            thumb,
            enabled: true,
            last_export_bytes: None,
            last_export_path: None,
        }
    }

    pub fn stem(&self) -> &str {
        if let Some(dot) = self.name.rfind('.') {
            if dot > 0 {
                return &self.name[..dot];
            }
        }
        &self.name
    }

    pub fn export_filename(&self, cfg: &PipelineConfig) -> String {
        let mut clean = String::new();
        for ch in self.stem().chars() {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                clean.push(ch.to_ascii_lowercase());
            } else {
                clean.push('_');
            }
        }
        if clean.is_empty() {
            clean.push_str("image");
        }
        format!("{}_{}.{}", clean, cfg.suffix_tag(), cfg.format.ext())
    }
}

pub struct PreviewCache {
    pub processed: Image,
    pub histogram: Histogram,
    pub encoded_bytes: usize,
    pub png_grayscale_opt: bool,
}

pub struct AppState {
    pub queue: Vec<QueueItem>,
    pub selected: usize,
    pub scroll: usize,
    pub filter_text: String,
    pub focus: FocusArea,
    pub config: PipelineConfig,
    pub view_mode: ViewMode,
    /// Split divider position in permille (80..=920, default 500).
    pub split_permille: i32,
    pub preview: Option<PreviewCache>,
    pub status: String,
    pub total_exported_files: usize,
    pub total_exported_bytes: usize,
    pub extra_sample_seq: usize,
    pub sem_log: SemanticLogger,
}

fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() {
        return true;
    }
    if nb.len() > hb.len() {
        return false;
    }
    for start in 0..=(hb.len() - nb.len()) {
        if hb[start..start + nb.len()]
            .iter()
            .zip(nb.iter())
            .all(|(&a, &b)| a.to_ascii_lowercase() == b.to_ascii_lowercase())
        {
            return true;
        }
    }
    false
}

impl AppState {
    pub fn new() -> Self {
        let mut queue = Vec::new();
        for s in samples::default_samples() {
            let raw_est = s.image.raw_rgb_bytes();
            queue.push(QueueItem::from_image(
                s.name,
                None,
                s.format,
                raw_est,
                s.image,
            ));
        }
        let mut state = Self {
            queue,
            selected: 0,
            scroll: 0,
            filter_text: String::new(),
            focus: FocusArea::QueueList,
            config: PipelineConfig::default(),
            view_mode: ViewMode::Split,
            split_permille: 500,
            preview: None,
            status: String::from(
                "Ready - 5 samples queued (Web Opt active). Drag split, pick filters, or Export.",
            ),
            total_exported_files: 0,
            total_exported_bytes: 0,
            extra_sample_seq: 0,
            sem_log: SemanticLogger::new("imgbatch"),
        };
        state.rebuild_preview();
        state.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "imgbatch",
            &format!(
                "queue={} preset={} fmt={}",
                state.queue.len(),
                state.config.preset.map(|p| p.key()).unwrap_or("custom"),
                state.config.format.ext()
            ),
        );
        state
    }

    /// Indices into `self.queue` matching the current `filter_text` (case-insensitive substring
    /// match against filename or source format label).
    pub fn filtered_indices(&self) -> Vec<usize> {
        let q = self.filter_text.trim();
        if q.is_empty() {
            return (0..self.queue.len()).collect();
        }
        let mut out = Vec::new();
        for (i, item) in self.queue.iter().enumerate() {
            if contains_ascii_case_insensitive(&item.name, q)
                || contains_ascii_case_insensitive(item.source_format.label(), q)
            {
                out.push(i);
            }
        }
        out
    }

    pub fn set_filter(&mut self, text: &str) {
        let mut clean = String::new();
        for ch in text.chars() {
            if ch.is_control() {
                continue;
            }
            if clean.len() + ch.len_utf8() > FILTER_MAX_LEN {
                break;
            }
            clean.push(ch);
        }
        self.filter_text = clean;
        self.scroll = 0;
        let filtered = self.filtered_indices();
        if !filtered.is_empty() && !filtered.contains(&self.selected) {
            self.selected = filtered[0];
            self.rebuild_preview();
        }
        let q = self.filter_text.trim();
        if q.is_empty() {
            self.status = format!("Filter cleared ({} items in queue)", self.queue.len());
        } else if filtered.is_empty() {
            self.status = format!("Filter '{}': 0 matches (Esc to clear)", q);
        } else {
            self.status = format!(
                "Filter '{}': {} of {} items matched",
                q,
                filtered.len(),
                self.queue.len()
            );
        }
    }

    pub fn push_filter_char(&mut self, ch: char) {
        if ch.is_control() || self.filter_text.len() + ch.len_utf8() > FILTER_MAX_LEN {
            return;
        }
        let mut next = self.filter_text.clone();
        next.push(ch);
        self.set_filter(&next);
    }

    pub fn pop_filter_char(&mut self) {
        if self.filter_text.is_empty() {
            return;
        }
        let mut next = self.filter_text.clone();
        next.pop();
        self.set_filter(&next);
    }

    pub fn clear_filter(&mut self) {
        if !self.filter_text.is_empty() {
            self.set_filter("");
        }
    }

    pub fn set_focus(&mut self, area: FocusArea) {
        self.focus = area;
        self.status = format!("Focus: {}", area.label());
    }

    pub fn cycle_focus(&mut self, forward: bool) {
        let next = if forward {
            self.focus.next()
        } else {
            self.focus.prev()
        };
        self.set_focus(next);
    }

    pub fn selected_item(&self) -> Option<&QueueItem> {
        self.queue.get(self.selected)
    }

    pub fn enabled_count(&self) -> usize {
        self.queue.iter().filter(|q| q.enabled).count()
    }

    pub fn total_source_bytes(&self) -> usize {
        self.queue
            .iter()
            .filter(|q| q.enabled)
            .map(|q| q.source_bytes)
            .sum()
    }

    /// Estimates batch output bytes based on the active preview ratio (fast, zero stall).
    pub fn estimated_batch_bytes(&self) -> usize {
        let mut total = 0usize;
        let ratio_num = self.preview.as_ref().map(|p| p.encoded_bytes).unwrap_or(1);
        let ratio_den = self
            .selected_item()
            .map(|i| i.source_bytes.max(1))
            .unwrap_or(1);
        for (idx, item) in self.queue.iter().enumerate() {
            if !item.enabled {
                continue;
            }
            if let Some(exp) = item.last_export_bytes {
                total += exp;
            } else if idx == self.selected {
                total += ratio_num;
            } else {
                total += ((item.source_bytes as u64 * ratio_num as u64) / ratio_den as u64).max(64) as usize;
            }
        }
        total
    }

    pub fn invalidate_exports(&mut self) {
        for item in &mut self.queue {
            item.last_export_bytes = None;
        }
    }

    pub fn rebuild_preview(&mut self) {
        let Some(item) = self.queue.get(self.selected) else {
            self.preview = None;
            return;
        };
        let processed = process_image(&item.image, &self.config);
        let histogram = compute_histogram(&processed);
        let png_grayscale_opt =
            self.config.format == ImageFormat::Png && self.config.oxi_opt && processed.is_grayscale();
        let encoded_bytes = encode_image(&processed, self.config.format, self.config.oxi_opt)
            .map(|v| v.len())
            .unwrap_or_else(|| processed.raw_rgb_bytes());
        self.preview = Some(PreviewCache {
            processed,
            histogram,
            encoded_bytes,
            png_grayscale_opt,
        });
    }

    pub fn select_index(&mut self, idx: usize) {
        if self.queue.is_empty() {
            self.selected = 0;
            self.scroll = 0;
            self.preview = None;
            return;
        }
        let clamped = idx.min(self.queue.len() - 1);
        if clamped != self.selected || self.preview.is_none() {
            self.selected = clamped;
            let filtered = self.filtered_indices();
            if let Some(pos) = filtered.iter().position(|&i| i == self.selected) {
                if pos < self.scroll {
                    self.scroll = pos;
                } else if pos >= self.scroll + QUEUE_VISIBLE_ROWS {
                    self.scroll = pos + 1 - QUEUE_VISIBLE_ROWS;
                }
            }
            self.rebuild_preview();
            if let Some(item) = self.selected_item() {
                self.status = format!(
                    "Selected {} ({}x{}, {})",
                    item.name,
                    item.image.width,
                    item.image.height,
                    item.source_format.label()
                );
            }
        }
    }

    pub fn move_selection(&mut self, delta: i32) {
        let filtered = self.filtered_indices();
        if filtered.is_empty() {
            return;
        }
        let cur_pos = filtered
            .iter()
            .position(|&i| i == self.selected)
            .unwrap_or(0) as i32;
        let next_pos = (cur_pos + delta).clamp(0, (filtered.len() - 1) as i32) as usize;
        self.select_index(filtered[next_pos]);
    }

    pub fn scroll_queue(&mut self, delta: i32) {
        let vis_len = self.filtered_indices().len();
        let max_scroll = vis_len.saturating_sub(QUEUE_VISIBLE_ROWS);
        let next = (self.scroll as i32 + delta).clamp(0, max_scroll as i32) as usize;
        self.scroll = next;
    }

    pub fn toggle_item_enabled(&mut self, idx: usize) {
        if let Some(item) = self.queue.get_mut(idx) {
            item.enabled = !item.enabled;
            let state_str = if item.enabled { "included" } else { "skipped" };
            let name = item.name.clone();
            self.status = format!(
                "{} {} ({}/{} queued)",
                name,
                state_str,
                self.enabled_count(),
                self.queue.len()
            );
        }
    }

    pub fn toggle_all_enabled(&mut self) {
        let targets = self.filtered_indices();
        if targets.is_empty() {
            return;
        }
        let any_disabled = targets.iter().any(|&i| !self.queue[i].enabled);
        for &i in &targets {
            self.queue[i].enabled = any_disabled;
        }
        let filtered_note = !self.filter_text.trim().is_empty();
        self.status = if any_disabled {
            if filtered_note {
                format!("Included {} matching images for batch export", targets.len())
            } else {
                format!("Selected all {} images for batch export", self.queue.len())
            }
        } else if filtered_note {
            format!("Unchecked {} matching images in queue", targets.len())
        } else {
            String::from("Unchecked all images in queue")
        };
    }

    pub fn add_extra_sample(&mut self) {
        let s = samples::extra_sample(self.extra_sample_seq);
        self.extra_sample_seq += 1;
        let raw_est = s.image.raw_rgb_bytes();
        let name = s.name.clone();
        self.queue
            .push(QueueItem::from_image(s.name, None, s.format, raw_est, s.image));
        let new_idx = self.queue.len() - 1;
        if !self.filter_text.trim().is_empty() && !self.filtered_indices().contains(&new_idx) {
            self.filter_text.clear();
            self.scroll = 0;
        }
        self.select_index(new_idx);
        self.status = format!("Added procedural sample {} ({} in queue)", name, self.queue.len());
    }

    pub fn remove_selected(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let cur_filtered = self.filtered_indices();
        if !self.filter_text.trim().is_empty() && !cur_filtered.contains(&self.selected) {
            self.status = String::from("No matching item selected to remove (Esc to clear filter)");
            return;
        }
        let removed = self.queue.remove(self.selected);
        if self.queue.is_empty() {
            self.selected = 0;
            self.scroll = 0;
            self.preview = None;
            self.status = format!("Removed {} - click + Sample or Scan /home to add images", removed.name);
        } else {
            let filtered = self.filtered_indices();
            let next = if !filtered.is_empty() {
                filtered
                    .iter()
                    .copied()
                    .find(|&i| i >= self.selected)
                    .unwrap_or_else(|| filtered[filtered.len() - 1])
            } else {
                self.selected.min(self.queue.len() - 1)
            };
            self.selected = next;
            let max_scroll = filtered.len().saturating_sub(QUEUE_VISIBLE_ROWS);
            self.scroll = self.scroll.min(max_scroll);
            self.rebuild_preview();
            self.status = format!("Removed {} ({} remaining)", removed.name, self.queue.len());
        }
    }

    pub fn add_loaded_file(
        &mut self,
        name: String,
        path: String,
        format: ImageFormat,
        raw_len: usize,
        image: Image,
    ) -> bool {
        if self
            .queue
            .iter()
            .any(|q| q.source_path.as_deref() == Some(path.as_str()))
        {
            return false;
        }
        self.queue.push(QueueItem::from_image(
            name,
            Some(path),
            format,
            raw_len,
            image,
        ));
        true
    }

    pub fn apply_preset(&mut self, preset: Preset) {
        self.config = PipelineConfig::from_preset(preset);
        self.invalidate_exports();
        self.rebuild_preview();
        self.status = format!(
            "Applied preset '{}' ({}%, {}, {} active ops)",
            preset.label(),
            self.config.scale_pct,
            self.config.format.label(),
            self.config.active_filter_count()
        );
    }

    pub fn reset_pipeline(&mut self) {
        self.config = PipelineConfig::neutral();
        self.invalidate_exports();
        self.rebuild_preview();
        self.status = String::from("Pipeline reset to 100% original pass-through (PNG OxiOpt)");
    }

    pub fn set_scale(&mut self, pct: u32) {
        self.config.scale_pct = pct;
        self.config.preset = None;
        self.invalidate_exports();
        self.rebuild_preview();
        if let Some(p) = &self.preview {
            self.status = format!(
                "Scale set to {}% -> {}x{} ({})",
                pct,
                p.processed.width,
                p.processed.height,
                format_bytes(p.encoded_bytes)
            );
        }
    }

    pub fn step_scale(&mut self, dir: i32) {
        let cur_idx = SCALES
            .iter()
            .position(|&s| s == self.config.scale_pct)
            .unwrap_or(3) as i32;
        let next_idx = (cur_idx + dir).clamp(0, (SCALES.len() - 1) as i32) as usize;
        self.set_scale(SCALES[next_idx]);
    }

    pub fn toggle_bilinear(&mut self) {
        self.config.bilinear = !self.config.bilinear;
        self.config.preset = None;
        self.invalidate_exports();
        self.rebuild_preview();
        self.status = format!(
            "Resize sampler: {}",
            if self.config.bilinear { "Bilinear (smooth)" } else { "Nearest (pixel-crisp)" }
        );
    }

    pub fn rotate_90(&mut self) {
        self.set_rotation((self.config.rotation + 1) & 3);
    }

    pub fn set_rotation(&mut self, quarter_turns: u8) {
        self.config.rotation = quarter_turns & 3;
        self.config.preset = None;
        self.invalidate_exports();
        self.rebuild_preview();
        self.status = format!("Rotation: {} deg", (self.config.rotation as u32) * 90);
    }

    pub fn set_filter_enabled(&mut self, kind: FilterKind, enabled: bool) {
        if self.config.filter_enabled(kind) != enabled {
            self.toggle_filter(kind);
        } else {
            self.status = format!(
                "Filter {} {} ({} active pipeline ops)",
                kind.label(),
                if enabled { "ON" } else { "OFF" },
                self.config.active_filter_count()
            );
        }
    }

    pub fn toggle_flip_h(&mut self) {
        self.config.flip_h = !self.config.flip_h;
        self.config.preset = None;
        self.invalidate_exports();
        self.rebuild_preview();
        self.status = format!(
            "Horizontal flip: {}",
            if self.config.flip_h { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_filter(&mut self, kind: FilterKind) {
        self.config.toggle_filter(kind);
        self.invalidate_exports();
        self.rebuild_preview();
        let on = self.config.filter_enabled(kind);
        self.status = format!(
            "Filter {} {} ({} active pipeline ops)",
            kind.label(),
            if on { "ON" } else { "OFF" },
            self.config.active_filter_count()
        );
    }

    pub fn set_tone(&mut self, slider: ToneSlider, value: i32) {
        self.config.set_tone_value(slider, value);
        self.invalidate_exports();
        self.rebuild_preview();
        self.status = format!(
            "{}: {:+}",
            slider.label(),
            self.config.tone_value(slider)
        );
    }

    pub fn nudge_tone(&mut self, slider: ToneSlider, dir: i32) {
        self.config.nudge_tone(slider, dir);
        self.invalidate_exports();
        self.rebuild_preview();
        self.status = format!(
            "{}: {:+}",
            slider.label(),
            self.config.tone_value(slider)
        );
    }

    pub fn set_format(&mut self, fmt: ImageFormat) {
        self.config.format = fmt;
        self.config.preset = None;
        self.invalidate_exports();
        self.rebuild_preview();
        let est = self
            .preview
            .as_ref()
            .map(|p| format_bytes(p.encoded_bytes))
            .unwrap_or_else(|| String::from("0 B"));
        self.status = format!("Output format: {} (active item est {})", fmt.label(), est);
    }

    pub fn toggle_oxi_opt(&mut self) {
        if self.config.format != ImageFormat::Png {
            self.status = format!(
                "OxiOpt applies to PNG only (current format: {})",
                self.config.format.label()
            );
            return;
        }
        self.config.oxi_opt = !self.config.oxi_opt;
        self.config.preset = None;
        self.invalidate_exports();
        self.rebuild_preview();
        let est = self
            .preview
            .as_ref()
            .map(|p| format_bytes(p.encoded_bytes))
            .unwrap_or_else(|| String::from("0 B"));
        self.status = format!(
            "PNG optimizer: {} (est {})",
            if self.config.oxi_opt {
                "OxiOpt (adaptive filters + gray reduction)"
            } else {
                "Fast (Sub filter)"
            },
            est
        );
    }

    pub fn set_view_mode(&mut self, mode: ViewMode) {
        self.view_mode = mode;
        self.status = format!("Preview mode: {}", mode.label());
    }

    pub fn set_split_permille(&mut self, permille: i32) {
        self.split_permille = permille.clamp(80, 920);
        self.status = format!("Split divider: {}%", (self.split_permille + 5) / 10);
    }

    pub fn set_split_from_x(&mut self, x: i32, viewport: Rect) {
        let w = viewport.width().max(1);
        let permille = ((x - viewport.left) * 1000 / w).clamp(80, 920);
        self.split_permille = permille;
    }

    /// Runs batch processing on all checked items, calling `writer(filename, encoded_bytes)` for each.
    pub fn run_batch_export<F>(&mut self, mut writer: F) -> (usize, usize, usize)
    where
        F: FnMut(&str, &[u8]) -> Result<String, ()>,
    {
        let mut ok_count = 0usize;
        let mut fail_count = 0usize;
        let mut total_bytes = 0usize;
        let cfg = self.config.clone();

        for item in &mut self.queue {
            if !item.enabled {
                continue;
            }
            let processed = process_image(&item.image, &cfg);
            let Some(bytes) = encode_image(&processed, cfg.format, cfg.oxi_opt) else {
                fail_count += 1;
                continue;
            };
            let fname = item.export_filename(&cfg);
            match writer(&fname, &bytes) {
                Ok(full_path) => {
                    item.last_export_bytes = Some(bytes.len());
                    item.last_export_path = Some(full_path);
                    total_bytes += bytes.len();
                    ok_count += 1;
                }
                Err(()) => {
                    fail_count += 1;
                }
            }
        }

        self.total_exported_files += ok_count;
        self.total_exported_bytes = total_bytes;
        if ok_count == 0 && fail_count == 0 {
            self.status = String::from("Nothing exported - check at least one image in queue");
        } else if fail_count == 0 {
            self.status = format!(
                "Exported {} {} files ({}) to /home/.appdata/imgbatch/out/",
                ok_count,
                cfg.format.label(),
                format_bytes(total_bytes)
            );
        } else {
            self.status = format!(
                "Exported {} ok, {} failed ({})",
                ok_count,
                fail_count,
                format_bytes(total_bytes)
            );
        }
        (ok_count, fail_count, total_bytes)
    }

    // ========================================================================
    // Config Persistence (Simple Key=Value text, never panics)
    // ========================================================================

    pub fn serialize_config(&self) -> String {
        let c = &self.config;
        format!(
            "scale={}\nbilinear={}\nrotation={}\nflip_h={}\ngray={}\nsepia={}\ninvert={}\nsharpen={}\nblur={}\nedges={}\ncontrast={}\nbrightness={}\nsaturation={}\nformat={}\noxi_opt={}\nview={}\nsplit={}\npreset={}\n",
            c.scale_pct,
            c.bilinear as u8,
            c.rotation,
            c.flip_h as u8,
            c.grayscale as u8,
            c.sepia as u8,
            c.invert as u8,
            c.sharpen as u8,
            c.blur as u8,
            c.edges as u8,
            c.contrast,
            c.brightness,
            c.saturation,
            c.format.ext(),
            c.oxi_opt as u8,
            self.view_mode.key(),
            self.split_permille,
            c.preset.map(|p| p.key()).unwrap_or("none"),
        )
    }

    pub fn apply_serialized_config(&mut self, text: &str) {
        let mut cfg = self.config.clone();
        let mut view = self.view_mode;
        let mut split = self.split_permille;
        let mut any = false;

        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();
            match k {
                "scale" => {
                    if let Ok(n) = v.parse::<u32>() {
                        if SCALES.contains(&n) {
                            cfg.scale_pct = n;
                            any = true;
                        }
                    }
                }
                "bilinear" => cfg.bilinear = v != "0",
                "rotation" => {
                    if let Ok(n) = v.parse::<u8>() {
                        cfg.rotation = n & 3;
                    }
                }
                "flip_h" => cfg.flip_h = v == "1",
                "gray" => cfg.grayscale = v == "1",
                "sepia" => cfg.sepia = v == "1",
                "invert" => cfg.invert = v == "1",
                "sharpen" => cfg.sharpen = v == "1",
                "blur" => cfg.blur = v == "1",
                "edges" => cfg.edges = v == "1",
                "contrast" => {
                    if let Ok(n) = v.parse::<i32>() {
                        cfg.contrast = n.clamp(-60, 80);
                    }
                }
                "brightness" => {
                    if let Ok(n) = v.parse::<i32>() {
                        cfg.brightness = n.clamp(-60, 60);
                    }
                }
                "saturation" => {
                    if let Ok(n) = v.parse::<i32>() {
                        cfg.saturation = n.clamp(-100, 100);
                    }
                }
                "format" => {
                    if let Some(fmt) = ImageFormat::from_key(v) {
                        cfg.format = fmt;
                    }
                }
                "oxi_opt" => cfg.oxi_opt = v != "0",
                "view" => {
                    if let Some(m) = ViewMode::from_key(v) {
                        view = m;
                    }
                }
                "split" => {
                    if let Ok(n) = v.parse::<i32>() {
                        split = n.clamp(80, 920);
                    }
                }
                "preset" => {
                    cfg.preset = Preset::from_key(v);
                }
                _ => {}
            }
        }
        if any {
            self.config = cfg;
            self.view_mode = view;
            self.split_permille = split;
            self.rebuild_preview();
        }
    }
}

pub fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        let kib_tenths = (bytes as u64 * 10 + 512) / 1024;
        format!("{}.{} KiB", kib_tenths / 10, kib_tenths % 10)
    } else {
        let mib_tenths = (bytes as u64 * 10 + 512 * 1024) / (1024 * 1024);
        format!("{}.{} MiB", mib_tenths / 10, mib_tenths % 10)
    }
}

pub fn savings_pct(orig: usize, out: usize) -> i32 {
    if orig == 0 {
        return 0;
    }
    let diff = (out as i64) - (orig as i64);
    ((diff * 100) / (orig as i64)) as i32
}

// ============================================================================
// Deterministic Layout & Hit Testing (shared between painting and unit tests)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SliderRects {
    pub minus: Rect,
    pub track: Rect,
    pub plus: Rect,
}

#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub app_control: Rect,
    pub toolbar: Rect,
    pub preset_btns: [Rect; 5],
    pub reset_btn: Rect,
    pub scan_btn: Rect,
    pub toggle_all_btn: Rect,
    pub export_btn: Rect,

    pub queue_panel: Rect,
    pub queue_header: Rect,
    pub queue_scroll_up: Rect,
    pub queue_scroll_down: Rect,
    pub filter_box: Rect,
    pub filter_clear_btn: Rect,
    pub queue_list_rect: Rect,
    pub queue_rows: [Rect; QUEUE_VISIBLE_ROWS],
    pub queue_checks: [Rect; QUEUE_VISIBLE_ROWS],
    pub queue_summary: Rect,
    pub add_sample_btn: Rect,
    pub remove_btn: Rect,

    pub center_panel: Rect,
    pub view_tabs: [Rect; 4],
    pub viewport: Rect,
    pub metrics_bar: Rect,
    pub metrics_c1: Rect,
    pub metrics_c2: Rect,
    pub metrics_c3: Rect,
    pub histogram_box: Rect,
    pub histogram_bars: Rect,

    pub inspector_panel: Rect,
    pub scale_btns: [Rect; 6],
    pub sampler_btn: Rect,
    pub rotate_btn: Rect,
    pub flip_btn: Rect,
    pub filter_btns: [Rect; 6],
    pub sliders: [SliderRects; 3],
    pub format_btns: [Rect; 3],
    pub oxi_btn: Rect,
    pub pipeline_out_rect: Rect,

    pub status_bar: Rect,
}

impl Layout {
    /// Exact rectangle of the draggable split-view grip pill inside `self.viewport`.
    pub fn split_grip_rect(&self, split_permille: i32) -> Rect {
        let vp = self.viewport;
        let p = split_permille.clamp(80, 920);
        let split_x = (vp.left + (vp.width() * p) / 1000).clamp(vp.left + 14, vp.right - 14);
        let mid_y = (vp.top + vp.bottom) / 2;
        Rect::from_xywh(split_x - 11, mid_y - 12, 22, 24)
    }
}

pub fn layout() -> Layout {
    let preset_btns = [
        Rect::from_xywh(68, 41, 66, 26),
        Rect::from_xywh(139, 41, 52, 26),
        Rect::from_xywh(196, 41, 54, 26),
        Rect::from_xywh(255, 41, 58, 26),
        Rect::from_xywh(318, 41, 54, 26),
    ];

    let mut queue_rows = [Rect::EMPTY; QUEUE_VISIBLE_ROWS];
    let mut queue_checks = [Rect::EMPTY; QUEUE_VISIBLE_ROWS];
    for i in 0..QUEUE_VISIBLE_ROWS {
        let top = 132 + (i as i32) * 48;
        queue_rows[i] = Rect::from_xywh(14, top, 194, 44);
        queue_checks[i] = Rect::from_xywh(18, top + 12, 20, 20);
    }

    let view_tabs = [
        Rect::from_xywh(228, 84, 58, 24),
        Rect::from_xywh(290, 84, 54, 24),
        Rect::from_xywh(348, 84, 58, 24),
        Rect::from_xywh(410, 84, 64, 24),
    ];

    let scale_btns = [
        Rect::from_xywh(590, 104, 68, 24),
        Rect::from_xywh(663, 104, 68, 24),
        Rect::from_xywh(736, 104, 68, 24),
        Rect::from_xywh(590, 132, 68, 24),
        Rect::from_xywh(663, 132, 68, 24),
        Rect::from_xywh(736, 132, 68, 24),
    ];

    let filter_btns = [
        Rect::from_xywh(590, 218, 68, 26),
        Rect::from_xywh(663, 218, 68, 26),
        Rect::from_xywh(736, 218, 68, 26),
        Rect::from_xywh(590, 248, 68, 26),
        Rect::from_xywh(663, 248, 68, 26),
        Rect::from_xywh(736, 248, 68, 26),
    ];

    let sliders = [0, 1, 2].map(|i| {
        let y = 320 + (i as i32) * 36;
        SliderRects {
            minus: Rect::from_xywh(590, y, 20, 18),
            track: Rect::from_xywh(614, y, 166, 18),
            plus: Rect::from_xywh(784, y, 20, 18),
        }
    });

    let format_btns = [
        Rect::from_xywh(590, 440, 68, 26),
        Rect::from_xywh(663, 440, 68, 26),
        Rect::from_xywh(736, 440, 68, 26),
    ];

    let metrics_bar = Rect::new(228, 390, 568, 426);
    let metrics_c1 = Rect::new(metrics_bar.left + 8, metrics_bar.top, metrics_bar.left + 142, metrics_bar.bottom);
    let metrics_c2 = Rect::new(metrics_bar.left + 146, metrics_bar.top, metrics_bar.left + 250, metrics_bar.bottom);
    let metrics_c3 = Rect::new(metrics_bar.left + 254, metrics_bar.top, metrics_bar.right - 6, metrics_bar.bottom);

    Layout {
        app_control: Rect::from_xywh(0, 0, WIN_W as i32, 32),
        toolbar: Rect::new(8, 36, 812, 72),
        preset_btns,
        reset_btn: Rect::from_xywh(377, 41, 52, 26),
        scan_btn: Rect::from_xywh(498, 41, 96, 26),
        toggle_all_btn: Rect::from_xywh(600, 41, 82, 26),
        export_btn: Rect::from_xywh(688, 41, 116, 26),

        queue_panel: Rect::new(8, 78, 214, 524),
        queue_header: Rect::new(14, 81, 146, 99),
        queue_scroll_up: Rect::from_xywh(170, 81, 18, 18),
        queue_scroll_down: Rect::from_xywh(190, 81, 18, 18),
        filter_box: Rect::from_xywh(14, 103, 194, 24),
        filter_clear_btn: Rect::from_xywh(186, 106, 19, 18),
        queue_list_rect: Rect::new(14, 132, 208, 420),
        queue_rows,
        queue_checks,
        queue_summary: Rect::new(14, 426, 208, 486),
        add_sample_btn: Rect::from_xywh(14, 492, 94, 26),
        remove_btn: Rect::from_xywh(114, 492, 94, 26),

        center_panel: Rect::new(222, 78, 574, 524),
        view_tabs,
        viewport: Rect::new(228, 114, 568, 384),
        metrics_bar,
        metrics_c1,
        metrics_c2,
        metrics_c3,
        histogram_box: Rect::new(228, 432, 568, 518),
        histogram_bars: Rect::new(236, 456, 560, 512),

        inspector_panel: Rect::new(582, 78, 812, 524),
        scale_btns,
        sampler_btn: Rect::from_xywh(590, 162, 74, 24),
        rotate_btn: Rect::from_xywh(669, 162, 65, 24),
        flip_btn: Rect::from_xywh(739, 162, 65, 24),
        filter_btns,
        sliders,
        format_btns,
        oxi_btn: Rect::from_xywh(590, 472, 214, 24),
        pipeline_out_rect: Rect::new(590, 500, 804, 518),

        status_bar: Rect::new(8, 530, 812, 554),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Preset(Preset),
    Reset,
    ScanHome,
    ToggleAll,
    ExportBatch,
    QueueScrollUp,
    QueueScrollDown,
    FilterBox,
    FilterClear,
    QueueCheck(usize),
    QueueRow(usize),
    AddSample,
    RemoveItem,
    ViewTab(ViewMode),
    ViewportSplit,
    Scale(u32),
    SamplerToggle,
    Rotate90,
    FlipH,
    Filter(FilterKind),
    SliderMinus(ToneSlider),
    SliderTrack(ToneSlider),
    SliderPlus(ToneSlider),
    Format(ImageFormat),
    OxiToggle,
}

pub fn hit_test(
    l: &Layout,
    x: i32,
    y: i32,
    scroll: usize,
    filtered: &[usize],
    has_filter: bool,
) -> Option<Hit> {
    for (i, &r) in l.preset_btns.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(Hit::Preset(Preset::ALL[i]));
        }
    }
    if l.reset_btn.contains_point(x, y) {
        return Some(Hit::Reset);
    }
    if l.scan_btn.contains_point(x, y) {
        return Some(Hit::ScanHome);
    }
    if l.toggle_all_btn.contains_point(x, y) {
        return Some(Hit::ToggleAll);
    }
    if l.export_btn.contains_point(x, y) {
        return Some(Hit::ExportBatch);
    }

    if filtered.len() > QUEUE_VISIBLE_ROWS {
        if l.queue_scroll_up.contains_point(x, y) {
            return Some(Hit::QueueScrollUp);
        }
        if l.queue_scroll_down.contains_point(x, y) {
            return Some(Hit::QueueScrollDown);
        }
    }
    if has_filter && l.filter_clear_btn.contains_point(x, y) {
        return Some(Hit::FilterClear);
    }
    if l.filter_box.contains_point(x, y) {
        return Some(Hit::FilterBox);
    }

    for i in 0..QUEUE_VISIBLE_ROWS {
        let Some(&idx) = filtered.get(scroll + i) else {
            break;
        };
        if l.queue_checks[i].contains_point(x, y) {
            return Some(Hit::QueueCheck(idx));
        }
        if l.queue_rows[i].contains_point(x, y) {
            return Some(Hit::QueueRow(idx));
        }
    }
    if l.add_sample_btn.contains_point(x, y) {
        return Some(Hit::AddSample);
    }
    if l.remove_btn.contains_point(x, y) {
        return Some(Hit::RemoveItem);
    }

    for (i, &r) in l.view_tabs.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(Hit::ViewTab(ViewMode::ALL[i]));
        }
    }
    if l.viewport.contains_point(x, y) {
        return Some(Hit::ViewportSplit);
    }

    for (i, &r) in l.scale_btns.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(Hit::Scale(SCALES[i]));
        }
    }
    if l.sampler_btn.contains_point(x, y) {
        return Some(Hit::SamplerToggle);
    }
    if l.rotate_btn.contains_point(x, y) {
        return Some(Hit::Rotate90);
    }
    if l.flip_btn.contains_point(x, y) {
        return Some(Hit::FlipH);
    }

    for (i, &r) in l.filter_btns.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(Hit::Filter(FilterKind::ALL[i]));
        }
    }

    for (i, sr) in l.sliders.iter().enumerate() {
        let slider = ToneSlider::ALL[i];
        if sr.minus.contains_point(x, y) {
            return Some(Hit::SliderMinus(slider));
        }
        if sr.plus.contains_point(x, y) {
            return Some(Hit::SliderPlus(slider));
        }
        if sr.track.contains_point(x, y) {
            return Some(Hit::SliderTrack(slider));
        }
    }

    for (i, &r) in l.format_btns.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(Hit::Format(ImageFormat::ALL[i]));
        }
    }
    if l.oxi_btn.contains_point(x, y) {
        return Some(Hit::OxiToggle);
    }

    None
}

pub fn slider_value_from_x(slider: ToneSlider, track: Rect, x: i32) -> i32 {
    let (lo, hi, step) = slider.range();
    let w = track.width().max(1);
    let clamped_x = (x - track.left).clamp(0, w);
    let raw = lo + ((hi - lo) * clamped_x + w / 2) / w;
    // Snap cleanly to step increments around zero
    let snapped = ((raw + if raw >= 0 { step / 2 } else { -step / 2 }) / step) * step;
    snapped.clamp(lo, hi)
}

// ============================================================================
// Comprehensive Host Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codecs::{decode_image, decode_png, decode_ppm, encode_image, encode_png, encode_ppm};

    #[test]
    fn bmp_ppm_and_png_roundtrip_exact_pixels() {
        let src = samples::pixel_emblem();

        // BMP roundtrip
        let bmp = encode_image(&src, ImageFormat::Bmp, true).expect("encode bmp");
        let (dec_bmp, fmt_bmp) = decode_image(&bmp).expect("decode bmp");
        assert_eq!(fmt_bmp, ImageFormat::Bmp);
        assert_eq!(dec_bmp, src);

        // PPM P6 roundtrip
        let ppm = encode_ppm(&src).expect("encode ppm");
        let (dec_ppm, fmt_ppm) = decode_image(&ppm).expect("decode ppm");
        assert_eq!(fmt_ppm, ImageFormat::Ppm);
        assert_eq!(dec_ppm, src);

        // PPM P3 ASCII with comments
        let p3 = b"P3\n# sample comment\n2 1\n255\n255 0 128  10 20 30\n";
        let dec_p3 = decode_ppm(p3).expect("decode p3");
        assert_eq!(dec_p3.width, 2);
        assert_eq!(dec_p3.height, 1);
        assert_eq!(dec_p3.get(0, 0), Image::rgb(255, 0, 128));
        assert_eq!(dec_p3.get(1, 0), Image::rgb(10, 20, 30));

        // PNG OxiOpt roundtrip
        let png_opt = encode_png(&src, true).expect("encode png opt");
        let (dec_png, fmt_png) = decode_image(&png_opt).expect("decode png opt");
        assert_eq!(fmt_png, ImageFormat::Png);
        assert_eq!(dec_png, src);

        // PNG Fast roundtrip
        let png_fast = encode_png(&src, false).expect("encode png fast");
        let dec_fast = decode_png(&png_fast).expect("decode png fast");
        assert_eq!(dec_fast, src);
    }

    #[test]
    fn png_oxi_opt_reduces_grayscale_to_color_type_0_and_saves_size() {
        let mut cfg = PipelineConfig::neutral();
        cfg.grayscale = true;
        let gray_img = process_image(&samples::alpine_sunset(), &cfg);
        assert!(gray_img.is_grayscale());

        let png_opt = encode_png(&gray_img, true).expect("opt png");
        let png_fast = encode_png(&gray_img, false).expect("fast png");
        // Byte 25 in PNG IHDR is color_type (8 sig + 4 len + 4 'IHDR' + 4 w + 4 h + 1 depth = offset 25)
        assert_eq!(png_opt[25], 0, "OxiOpt should select Grayscale color type 0");
        assert_eq!(png_fast[25], 2, "Fast mode keeps RGB color type 2");
        assert!(
            png_opt.len() < png_fast.len(),
            "OxiOpt grayscale PNG ({}) should be smaller than fast RGB PNG ({})",
            png_opt.len(),
            png_fast.len()
        );
        assert_eq!(decode_png(&png_opt).expect("decode gray png"), gray_img);
    }

    #[test]
    fn resize_nearest_and_bilinear_dimensions_and_uniform_color() {
        let solid = Image::new(40, 20, Image::rgb(120, 180, 60)).unwrap();
        let half_nn = resize_image(&solid, 20, 10, false);
        let half_bl = resize_image(&solid, 20, 10, true);
        let double_bl = resize_image(&solid, 80, 40, true);
        assert_eq!((half_nn.width, half_nn.height), (20, 10));
        assert_eq!((half_bl.width, half_bl.height), (20, 10));
        assert_eq!((double_bl.width, double_bl.height), (80, 40));
        assert!(half_nn.pixels.iter().all(|&p| p == Image::rgb(120, 180, 60)));
        assert!(half_bl.pixels.iter().all(|&p| p == Image::rgb(120, 180, 60)));
        assert!(double_bl.pixels.iter().all(|&p| p == Image::rgb(120, 180, 60)));
    }

    #[test]
    fn color_and_geometry_filters_behave_correctly() {
        let mut img = Image::new(4, 2, 0).unwrap();
        img.set(0, 0, Image::rgb(200, 100, 50));
        img.set(3, 1, Image::rgb(10, 40, 220));

        // Invert
        let mut cfg = PipelineConfig::neutral();
        cfg.invert = true;
        let inv = process_image(&img, &cfg);
        assert_eq!(inv.get(0, 0), Image::rgb(55, 155, 205));
        assert_eq!(inv.get(3, 1), Image::rgb(245, 215, 35));

        // Grayscale produces R == G == B
        let mut cfg_g = PipelineConfig::neutral();
        cfg_g.grayscale = true;
        let gray = process_image(&img, &cfg_g);
        assert!(gray.is_grayscale());

        // Sepia warms channels (R >= G >= B for bright neutral/warm colors)
        let mut cfg_s = PipelineConfig::neutral();
        cfg_s.sepia = true;
        let sep = process_image(&img, &cfg_s);
        let (sr, sg, sb) = Image::unpack(sep.get(0, 0));
        assert!(sr >= sg && sg >= sb, "Sepia should produce warm tone: ({sr},{sg},{sb})");

        // Rotation 90 swaps width/height
        let mut cfg_r = PipelineConfig::neutral();
        cfg_r.rotation = 1;
        let rot = process_image(&img, &cfg_r);
        assert_eq!((rot.width, rot.height), (2, 4));

        // Spatial filters (Blur, Sharpen, Edges) preserve dimensions and never panic
        for mode in [FilterKind::Blur, FilterKind::Sharpen, FilterKind::Edges] {
            let mut c = PipelineConfig::neutral();
            c.toggle_filter(mode);
            let out = process_image(&samples::prism_studio(), &c);
            assert_eq!((out.width, out.height), (160, 120));
        }
    }

    #[test]
    fn histogram_counts_exact_pixel_totals_and_mean_luma() {
        let solid = Image::new(16, 16, Image::rgb(128, 128, 128)).unwrap();
        let h = compute_histogram(&solid);
        let sum_r: u32 = h.r.iter().sum();
        let sum_g: u32 = h.g.iter().sum();
        let sum_b: u32 = h.b.iter().sum();
        assert_eq!(sum_r, 256);
        assert_eq!(sum_g, 256);
        assert_eq!(sum_b, 256);
        assert_eq!(h.r[32], 256);
        assert_eq!(h.mean_luma, 128);
    }

    #[test]
    fn presets_and_config_serialization_roundtrip() {
        let mut state = AppState::new();
        assert_eq!(state.queue.len(), 5);

        state.apply_preset(Preset::Sepia);
        assert!(state.config.sepia);
        assert_eq!(state.config.format, ImageFormat::Bmp);
        state.set_scale(150);
        state.set_view_mode(ViewMode::SideBySide);
        state.split_permille = 620;

        let saved = state.serialize_config();
        let mut restored = AppState::new();
        restored.apply_serialized_config(&saved);
        assert_eq!(restored.config.scale_pct, 150);
        assert!(restored.config.sepia);
        assert_eq!(restored.config.format, ImageFormat::Bmp);
        assert_eq!(restored.view_mode, ViewMode::SideBySide);
        assert_eq!(restored.split_permille, 620);
    }

    #[test]
    fn batch_export_writes_only_checked_items_and_records_sizes() {
        let mut state = AppState::new();
        state.toggle_item_enabled(1); // skip item 1 -> 4 enabled
        assert_eq!(state.enabled_count(), 4);

        let mut written = Vec::new();
        let (ok, fail, total) = state.run_batch_export(|fname, bytes| {
            written.push((String::from(fname), bytes.len()));
            Ok(format!("/home/.appdata/imgbatch/out/{}", fname))
        });
        assert_eq!(ok, 4);
        assert_eq!(fail, 0);
        assert!(total > 0);
        assert_eq!(written.len(), 4);
        assert!(state.queue[0].last_export_bytes.is_some());
        assert!(state.queue[1].last_export_bytes.is_none());
        assert!(written[0].0.ends_with(".png"));
    }

    #[test]
    fn layout_bounds_fit_window_and_hit_testing_matches_controls() {
        let l = layout();
        let win = Rect::from_xywh(0, 0, WIN_W as i32, WIN_H as i32);

        // Verify all major panels stay strictly inside the 820x560 window and never overlap
        for panel in [l.toolbar, l.queue_panel, l.center_panel, l.inspector_panel, l.status_bar] {
            assert_eq!(panel.intersect(win), panel, "panel out of bounds: {:?}", panel);
        }
        assert!(l.queue_panel.intersect(l.center_panel).is_empty());
        assert!(l.center_panel.intersect(l.inspector_panel).is_empty());
        assert!(l.toolbar.intersect(l.center_panel).is_empty());
        assert!(l.center_panel.intersect(l.status_bar).is_empty());

        // Hit-test key interactive controls
        let idx5 = [0usize, 1, 2, 3, 4];
        let sepia_btn = l.preset_btns[2];
        assert_eq!(
            hit_test(&l, (sepia_btn.left + sepia_btn.right) / 2, (sepia_btn.top + sepia_btn.bottom) / 2, 0, &idx5, false),
            Some(Hit::Preset(Preset::Sepia))
        );
        let export_btn = l.export_btn;
        assert_eq!(
            hit_test(&l, (export_btn.left + export_btn.right) / 2, (export_btn.top + export_btn.bottom) / 2, 0, &idx5, false),
            Some(Hit::ExportBatch)
        );
        let filter_box = l.filter_box;
        assert_eq!(
            hit_test(&l, filter_box.left + 10, filter_box.top + 10, 0, &idx5, false),
            Some(Hit::FilterBox)
        );
        assert_eq!(
            hit_test(&l, l.filter_clear_btn.left + 4, l.filter_clear_btn.top + 4, 0, &idx5, true),
            Some(Hit::FilterClear)
        );
        let check0 = l.queue_checks[0];
        assert_eq!(
            hit_test(&l, check0.left + 4, check0.top + 4, 0, &idx5, false),
            Some(Hit::QueueCheck(0))
        );
        let row2 = l.queue_rows[2];
        assert_eq!(
            hit_test(&l, row2.right - 10, row2.top + 10, 0, &idx5, false),
            Some(Hit::QueueRow(2))
        );
        let sharp = l.filter_btns[3];
        assert_eq!(
            hit_test(&l, sharp.left + 10, sharp.top + 10, 0, &idx5, false),
            Some(Hit::Filter(FilterKind::Sharpen))
        );
        let track0 = l.sliders[0].track;
        assert_eq!(
            hit_test(&l, (track0.left + track0.right) / 2, track0.top + 5, 0, &idx5, false),
            Some(Hit::SliderTrack(ToneSlider::Contrast))
        );
        assert_eq!(slider_value_from_x(ToneSlider::Contrast, track0, track0.left), -60);
        assert_eq!(slider_value_from_x(ToneSlider::Contrast, track0, track0.right), 80);
    }

    #[test]
    fn malformed_images_never_panic_on_decode() {
        assert!(decode_image(&[]).is_none());
        assert!(decode_image(b"BMshort").is_none());
        assert!(decode_image(b"P6\n0 10\n255\n").is_none());
        assert!(decode_image(b"\x89PNG\r\n\x1a\ncorrupt").is_none());
        assert!(decode_image(b"NOT_AN_IMAGE_AT_ALL").is_none());
    }

    #[test]
    fn all_five_starter_samples_roundtrip_png_bmp_and_ppm() {
        for sample in samples::default_samples() {
            let png = encode_png(&sample.image, true).expect("encode png");
            assert_eq!(decode_png(&png).expect("decode png"), sample.image);
            let bmp = encode_image(&sample.image, ImageFormat::Bmp, true).expect("encode bmp");
            assert_eq!(decode_image(&bmp).expect("decode bmp").0, sample.image);
            let ppm = encode_ppm(&sample.image).expect("encode ppm");
            assert_eq!(decode_ppm(&ppm).expect("decode ppm"), sample.image);
        }
    }

    #[test]
    fn queue_management_navigation_and_tone_controls_work() {
        let mut state = AppState::new();
        assert_eq!(state.queue.len(), 5);
        assert!(state.total_source_bytes() > 0);
        assert!(state.estimated_batch_bytes() > 0);

        state.add_extra_sample();
        assert_eq!(state.queue.len(), 6);
        assert_eq!(state.selected, 5);

        state.move_selection(-2);
        assert_eq!(state.selected, 3);
        state.scroll_queue(1);
        state.toggle_all_enabled(); // all were enabled -> disables all
        assert_eq!(state.enabled_count(), 0);
        state.toggle_all_enabled(); // re-enables all
        assert_eq!(state.enabled_count(), 6);

        state.remove_selected();
        assert_eq!(state.queue.len(), 5);

        state.step_scale(1);
        assert_eq!(state.config.scale_pct, 100);
        state.toggle_bilinear();
        assert!(!state.config.bilinear);
        state.rotate_90();
        assert_eq!(state.config.rotation, 1);
        state.toggle_flip_h();
        assert!(state.config.flip_h);

        state.nudge_tone(ToneSlider::Brightness, 2);
        assert_eq!(state.config.tone_value(ToneSlider::Brightness), 20);
        state.set_tone(ToneSlider::Saturation, -40);
        assert_eq!(state.config.tone_value(ToneSlider::Saturation), -40);
        state.toggle_oxi_opt();
        assert!(!state.config.oxi_opt);
        state.set_format(ImageFormat::Ppm);
        assert_eq!(state.config.format, ImageFormat::Ppm);
        assert_eq!(ImageFormat::Ppm.next(), ImageFormat::Png);
        assert_eq!(ImageFormat::from_name("photo.PNG"), Some(ImageFormat::Png));
        assert_eq!(ImageFormat::from_name("notes.txt"), None);
        assert_eq!(savings_pct(1000, 400), -60);

        state.reset_pipeline();
        assert_eq!(state.config.scale_pct, 100);
        assert_eq!(state.config.active_filter_count(), 0);
    }

    #[test]
    fn loaded_file_deduplicates_by_path_and_split_clamps() {
        let mut state = AppState::new();
        let img = Image::new(16, 16, Image::rgb(80, 140, 200)).unwrap();
        assert!(state.add_loaded_file(
            String::from("test.png"),
            String::from("/home/test.png"),
            ImageFormat::Png,
            512,
            img.clone(),
        ));
        assert!(!state.add_loaded_file(
            String::from("test.png"),
            String::from("/home/test.png"),
            ImageFormat::Png,
            512,
            img,
        ));
        let l = layout();
        state.set_split_from_x(l.viewport.left - 50, l.viewport);
        assert_eq!(state.split_permille, 80);
        state.set_split_from_x(l.viewport.right + 50, l.viewport);
        assert_eq!(state.split_permille, 920);
    }
}
