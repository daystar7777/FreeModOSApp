//! Core state machine, layout geometry, hit-testing, zoom/pan, and gallery engine for PicView.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::SemanticLogger;
use gui_core::Rect;

use crate::decode::{
    build_thumbnail, compute_histogram, flip_horizontal, flip_vertical, generate_showcase_gallery,
    rotate_90_ccw, rotate_90_cw, Histogram, Image, ImageFormat, ScaleFilter,
};

pub const WIN_W: u32 = 840;
pub const WIN_H: u32 = 580;
pub const WIN_X: i32 = 92;
pub const WIN_Y: i32 = 48;

pub const FILMSTRIP_VISIBLE: usize = 6;
pub const MAX_GALLERY_ITEMS: usize = 48;
pub const THUMB_MAX_W: u32 = 108;
pub const THUMB_MAX_H: u32 = 38;

pub const ZOOM_STOPS: &[u32] = &[25, 33, 50, 67, 75, 100, 125, 150, 200, 300, 400];

/// Zoom mode: automatic aspect-fit or explicit integer percentage (25..=400).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomMode {
    Fit,
    Manual(u32),
}

/// Active keyboard focus zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Canvas,
    Filmstrip,
}

/// One loaded or procedurally generated image in the gallery.
#[derive(Debug, Clone)]
pub struct GalleryItem {
    pub name: String,
    pub path: String,
    pub format: ImageFormat,
    pub file_bytes: usize,
    pub original: Image,
    pub thumb: Image,
}

impl GalleryItem {
    pub fn new(
        name: String,
        path: String,
        format: ImageFormat,
        file_bytes: usize,
        original: Image,
    ) -> Self {
        let thumb = build_thumbnail(&original, THUMB_MAX_W, THUMB_MAX_H);
        Self {
            name,
            path,
            format,
            file_bytes,
            original,
            thumb,
        }
    }
}

/// Deterministic integer UI layout for the 840x580 PicView window.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub app_ctl: Rect,
    pub toolbar: Rect,
    pub btn_prev: Rect,
    pub btn_next: Rect,
    pub btn_zoom_out: Rect,
    pub btn_zoom_fit: Rect,
    pub btn_zoom_100: Rect,
    pub btn_zoom_in: Rect,
    pub btn_rot_ccw: Rect,
    pub btn_rot_cw: Rect,
    pub btn_flip_h: Rect,
    pub btn_flip_v: Rect,
    pub btn_filter: Rect,
    pub chk_hud: Rect,
    pub btn_scan: Rect,

    pub canvas: Rect,
    pub hud_rect: Rect,
    pub hud_hist_bars: Rect,

    pub filmstrip: Rect,
    pub strip_prev: Rect,
    pub strip_cards: [Rect; FILMSTRIP_VISIBLE],
    pub strip_next: Rect,

    pub status_bar: Rect,
}

pub fn layout() -> Layout {
    let app_ctl = Rect::from_xywh(8, 4, 760, 24);
    let toolbar = Rect::from_xywh(8, 36, 824, 36);
    let y = 41;
    let h = 26;

    let btn_prev = Rect::from_xywh(14, y, 48, h);
    let btn_next = Rect::from_xywh(66, y, 48, h);

    let btn_zoom_out = Rect::from_xywh(122, y, 56, h);
    let btn_zoom_fit = Rect::from_xywh(182, y, 36, h);
    let btn_zoom_100 = Rect::from_xywh(222, y, 46, h);
    let btn_zoom_in = Rect::from_xywh(272, y, 56, h);

    let btn_rot_ccw = Rect::from_xywh(336, y, 46, h);
    let btn_rot_cw = Rect::from_xywh(386, y, 56, h);
    let btn_flip_h = Rect::from_xywh(446, y, 52, h);
    let btn_flip_v = Rect::from_xywh(502, y, 52, h);

    let btn_filter = Rect::from_xywh(562, y, 64, h);
    let chk_hud = Rect::from_xywh(634, y, 90, h);
    let btn_scan = Rect::from_xywh(732, y, 94, h);

    let canvas = Rect::from_xywh(8, 78, 824, 390);
    let hud_rect = Rect::from_xywh(604, 88, 218, 198);
    let hud_hist_bars = Rect::from_xywh(614, 218, 198, 58);

    let filmstrip = Rect::from_xywh(8, 474, 824, 74);
    let strip_prev = Rect::from_xywh(14, 482, 24, 58);
    let mut strip_cards = [Rect::EMPTY; FILMSTRIP_VISIBLE];
    for (i, slot) in strip_cards.iter_mut().enumerate() {
        *slot = Rect::from_xywh(44 + (i as i32) * 126, 480, 120, 62);
    }
    let strip_next = Rect::from_xywh(800, 482, 24, 58);

    let status_bar = Rect::from_xywh(8, 552, 824, 22);

    Layout {
        app_ctl,
        toolbar,
        btn_prev,
        btn_next,
        btn_zoom_out,
        btn_zoom_fit,
        btn_zoom_100,
        btn_zoom_in,
        btn_rot_ccw,
        btn_rot_cw,
        btn_flip_h,
        btn_flip_v,
        btn_filter,
        chk_hud,
        btn_scan,
        canvas,
        hud_rect,
        hud_hist_bars,
        filmstrip,
        strip_prev,
        strip_cards,
        strip_next,
        status_bar,
    }
}

/// Interactive hit targets within the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Prev,
    Next,
    ZoomOut,
    ZoomFit,
    Zoom100,
    ZoomIn,
    RotateCcw,
    RotateCw,
    FlipH,
    FlipV,
    FilterMode,
    InfoHud,
    ScanHome,
    Canvas,
    StripPrev,
    StripNext,
    GalleryItem(usize),
}

pub fn hit_test(l: &Layout, px: i32, py: i32, strip_scroll: usize, gallery_len: usize) -> Option<Hit> {
    if l.btn_prev.contains_point(px, py) {
        return Some(Hit::Prev);
    }
    if l.btn_next.contains_point(px, py) {
        return Some(Hit::Next);
    }
    if l.btn_zoom_out.contains_point(px, py) {
        return Some(Hit::ZoomOut);
    }
    if l.btn_zoom_fit.contains_point(px, py) {
        return Some(Hit::ZoomFit);
    }
    if l.btn_zoom_100.contains_point(px, py) {
        return Some(Hit::Zoom100);
    }
    if l.btn_zoom_in.contains_point(px, py) {
        return Some(Hit::ZoomIn);
    }
    if l.btn_rot_ccw.contains_point(px, py) {
        return Some(Hit::RotateCcw);
    }
    if l.btn_rot_cw.contains_point(px, py) {
        return Some(Hit::RotateCw);
    }
    if l.btn_flip_h.contains_point(px, py) {
        return Some(Hit::FlipH);
    }
    if l.btn_flip_v.contains_point(px, py) {
        return Some(Hit::FlipV);
    }
    if l.btn_filter.contains_point(px, py) {
        return Some(Hit::FilterMode);
    }
    if l.chk_hud.contains_point(px, py) {
        return Some(Hit::InfoHud);
    }
    if l.btn_scan.contains_point(px, py) {
        return Some(Hit::ScanHome);
    }
    if l.strip_prev.contains_point(px, py) {
        return Some(Hit::StripPrev);
    }
    if l.strip_next.contains_point(px, py) {
        return Some(Hit::StripNext);
    }
    for (slot, rect) in l.strip_cards.iter().enumerate() {
        let idx = strip_scroll + slot;
        if idx < gallery_len && rect.contains_point(px, py) {
            return Some(Hit::GalleryItem(idx));
        }
    }
    if l.canvas.contains_point(px, py) {
        return Some(Hit::Canvas);
    }
    None
}

/// Complete viewer application state.
pub struct AppState {
    pub gallery: Vec<GalleryItem>,
    pub selected: usize,
    pub strip_scroll: usize,
    pub view_image: Image,
    pub histogram: Histogram,
    pub zoom_mode: ZoomMode,
    pub pan_x: i32,
    pub pan_y: i32,
    pub rotation_deg: u16,
    pub flip_h: bool,
    pub flip_v: bool,
    pub filter: ScaleFilter,
    pub show_hud: bool,
    pub slideshow_active: bool,
    pub slideshow_interval_ms: u32,
    pub focus: FocusArea,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new() -> Self {
        let specs = generate_showcase_gallery();
        let mut gallery = Vec::with_capacity(specs.len() + 12);
        for spec in specs {
            let approx_bytes = spec.image.pixel_count().saturating_mul(4);
            gallery.push(GalleryItem::new(
                spec.name,
                spec.path,
                ImageFormat::Generated,
                approx_bytes,
                spec.image,
            ));
        }
        let view_image = gallery
            .first()
            .map(|g| g.original.clone())
            .unwrap_or_else(|| Image {
                width: 1,
                height: 1,
                pixels: alloc::vec![Image::pack_rgb(16, 22, 34)],
            });
        let histogram = compute_histogram(&view_image);

        let mut st = Self {
            gallery,
            selected: 0,
            strip_scroll: 0,
            view_image,
            histogram,
            zoom_mode: ZoomMode::Fit,
            pan_x: 0,
            pan_y: 0,
            rotation_deg: 0,
            flip_h: false,
            flip_v: false,
            filter: ScaleFilter::Bilinear,
            show_hud: true,
            slideshow_active: false,
            slideshow_interval_ms: 3000,
            focus: FocusArea::Canvas,
            status: String::new(),
            sem_log: SemanticLogger::new("picview"),
        };
        st.refresh_status(layout().canvas);
        st
    }

    pub fn active_item(&self) -> Option<&GalleryItem> {
        self.gallery.get(self.selected)
    }

    pub fn effective_zoom_pct(&self, canvas: Rect) -> u32 {
        match self.zoom_mode {
            ZoomMode::Manual(pct) => pct.clamp(25, 400),
            ZoomMode::Fit => {
                let avail_w = (canvas.width() - 24).max(1) as u64;
                let avail_h = (canvas.height() - 24).max(1) as u64;
                let iw = self.view_image.width.max(1) as u64;
                let ih = self.view_image.height.max(1) as u64;
                let zx = (avail_w * 100) / iw;
                let zy = (avail_h * 100) / ih;
                zx.min(zy).clamp(10, 400) as u32
            }
        }
    }

    pub fn image_display_rect(&self, canvas: Rect) -> Rect {
        let iw = self.view_image.width.max(1) as i64;
        let ih = self.view_image.height.max(1) as i64;
        let pct = self.effective_zoom_pct(canvas) as i64;
        let dw = ((iw * pct + 50) / 100).max(1).min(16_384) as i32;
        let dh = ((ih * pct + 50) / 100).max(1).min(16_384) as i32;
        let cx = canvas.left + canvas.width() / 2 + self.pan_x;
        let cy = canvas.top + canvas.height() / 2 + self.pan_y;
        Rect::from_xywh(cx - dw / 2, cy - dh / 2, dw, dh)
    }

    pub fn clamp_pan(&mut self, canvas: Rect) {
        let iw = self.view_image.width.max(1) as i64;
        let ih = self.view_image.height.max(1) as i64;
        let pct = self.effective_zoom_pct(canvas) as i64;
        let dw = ((iw * pct + 50) / 100).max(1).min(16_384) as i32;
        let dh = ((ih * pct + 50) / 100).max(1).min(16_384) as i32;
        let max_x = ((dw - canvas.width()) / 2 + 48).max(canvas.width() / 4);
        let max_y = ((dh - canvas.height()) / 2 + 48).max(canvas.height() / 4);
        self.pan_x = self.pan_x.clamp(-max_x, max_x);
        self.pan_y = self.pan_y.clamp(-max_y, max_y);
    }

    pub fn pan_by(&mut self, dx: i32, dy: i32, canvas: Rect) {
        self.pan_x = self.pan_x.saturating_add(dx);
        self.pan_y = self.pan_y.saturating_add(dy);
        self.clamp_pan(canvas);
    }

    pub fn reset_pan(&mut self) {
        self.pan_x = 0;
        self.pan_y = 0;
    }

    pub fn refresh_status(&mut self, canvas: Rect) {
        let Some(item) = self.gallery.get(self.selected) else {
            self.status = String::from("No images loaded");
            return;
        };
        let zoom_pct = self.effective_zoom_pct(canvas);
        let zoom_tag = match self.zoom_mode {
            ZoomMode::Fit => format!("Fit {}%", zoom_pct),
            ZoomMode::Manual(_) => format!("{}%", zoom_pct),
        };
        let mut xform = String::new();
        if self.rotation_deg != 0 {
            xform.push_str(&format!(" R{}deg", self.rotation_deg));
        }
        if self.flip_h {
            xform.push_str(" FlipH");
        }
        if self.flip_v {
            xform.push_str(" FlipV");
        }
        if self.slideshow_active {
            xform.push_str(&format!(" Slide({}ms)", self.slideshow_interval_ms));
        }
        self.status = format!(
            "{}/{} | {} ({}x{} {}) | {} | {}{}",
            self.selected + 1,
            self.gallery.len(),
            item.name,
            self.view_image.width,
            self.view_image.height,
            item.format.label(),
            zoom_tag,
            self.filter.label(),
            xform
        );
    }

    fn ensure_selected_visible(&mut self) {
        if self.gallery.len() <= FILMSTRIP_VISIBLE {
            self.strip_scroll = 0;
            return;
        }
        if self.selected < self.strip_scroll {
            self.strip_scroll = self.selected;
        } else if self.selected >= self.strip_scroll + FILMSTRIP_VISIBLE {
            self.strip_scroll = self.selected + 1 - FILMSTRIP_VISIBLE;
        }
        let max_scroll = self.gallery.len().saturating_sub(FILMSTRIP_VISIBLE);
        self.strip_scroll = self.strip_scroll.min(max_scroll);
    }

    pub fn select_index(&mut self, idx: usize, canvas: Rect) {
        if self.gallery.is_empty() {
            return;
        }
        let clamped = idx.min(self.gallery.len() - 1);
        self.selected = clamped;
        self.view_image = self.gallery[clamped].original.clone();
        self.histogram = compute_histogram(&self.view_image);
        self.rotation_deg = 0;
        self.flip_h = false;
        self.flip_v = false;
        self.zoom_mode = ZoomMode::Fit;
        self.pan_x = 0;
        self.pan_y = 0;
        self.ensure_selected_visible();
        self.refresh_status(canvas);
    }

    pub fn prev_image(&mut self, canvas: Rect) {
        if self.gallery.is_empty() {
            return;
        }
        let next = if self.selected == 0 {
            self.gallery.len() - 1
        } else {
            self.selected - 1
        };
        self.select_index(next, canvas);
    }

    pub fn next_image(&mut self, canvas: Rect) {
        if self.gallery.is_empty() {
            return;
        }
        let next = (self.selected + 1) % self.gallery.len();
        self.select_index(next, canvas);
    }

    pub fn scroll_strip(&mut self, delta: i32) {
        let max_scroll = self.gallery.len().saturating_sub(FILMSTRIP_VISIBLE);
        if max_scroll == 0 {
            self.strip_scroll = 0;
            return;
        }
        let next = (self.strip_scroll as i32 + delta).clamp(0, max_scroll as i32) as usize;
        self.strip_scroll = next;
    }

    pub fn zoom_in(&mut self, canvas: Rect) {
        let cur = self.effective_zoom_pct(canvas);
        let next = ZOOM_STOPS
            .iter()
            .copied()
            .find(|&z| z > cur)
            .unwrap_or(400);
        self.zoom_mode = ZoomMode::Manual(next);
        self.clamp_pan(canvas);
        self.refresh_status(canvas);
    }

    pub fn zoom_out(&mut self, canvas: Rect) {
        let cur = self.effective_zoom_pct(canvas);
        let next = ZOOM_STOPS
            .iter()
            .rev()
            .copied()
            .find(|&z| z < cur)
            .unwrap_or(25);
        self.zoom_mode = ZoomMode::Manual(next);
        self.clamp_pan(canvas);
        self.refresh_status(canvas);
    }

    pub fn zoom_fit(&mut self, canvas: Rect) {
        self.zoom_mode = ZoomMode::Fit;
        self.pan_x = 0;
        self.pan_y = 0;
        self.refresh_status(canvas);
    }

    pub fn zoom_100(&mut self, canvas: Rect) {
        self.zoom_mode = ZoomMode::Manual(100);
        self.pan_x = 0;
        self.pan_y = 0;
        self.refresh_status(canvas);
    }

    pub fn set_zoom_pct(&mut self, pct: u32, canvas: Rect) {
        self.zoom_mode = ZoomMode::Manual(pct.clamp(25, 400));
        self.clamp_pan(canvas);
        self.refresh_status(canvas);
    }

    fn rebuild_transformed_view(&mut self) {
        let Some(item) = self.gallery.get(self.selected) else {
            return;
        };
        let mut img = item.original.clone();
        let turns = (self.rotation_deg / 90) % 4;
        for _ in 0..turns {
            img = rotate_90_cw(&img);
        }
        if self.flip_h {
            img = flip_horizontal(&img);
        }
        if self.flip_v {
            img = flip_vertical(&img);
        }
        self.histogram = compute_histogram(&img);
        self.view_image = img;
    }

    pub fn set_rotation_deg(&mut self, deg: u16, canvas: Rect) {
        let norm = ((deg / 90) * 90) % 360;
        self.rotation_deg = norm;
        self.rebuild_transformed_view();
        self.clamp_pan(canvas);
        self.refresh_status(canvas);
    }

    pub fn reset_flips(&mut self, canvas: Rect) {
        self.flip_h = false;
        self.flip_v = false;
        self.rebuild_transformed_view();
        self.refresh_status(canvas);
    }

    pub fn set_filter(&mut self, filter: ScaleFilter, canvas: Rect) {
        self.filter = filter;
        self.refresh_status(canvas);
    }

    pub fn set_hud(&mut self, show: bool, canvas: Rect) {
        self.show_hud = show;
        self.refresh_status(canvas);
    }

    pub fn set_slideshow(&mut self, active: bool, interval_ms: Option<u32>, canvas: Rect) {
        self.slideshow_active = active;
        if let Some(ms) = interval_ms {
            self.slideshow_interval_ms = ms.clamp(500, 30_000);
        }
        self.refresh_status(canvas);
    }

    pub fn toggle_slideshow(&mut self, canvas: Rect) {
        self.slideshow_active = !self.slideshow_active;
        self.refresh_status(canvas);
    }

    pub fn select_by_query(&mut self, query: &str, canvas: Rect) -> bool {
        let q = query.trim();
        if q.is_empty() || self.gallery.is_empty() {
            return false;
        }
        if let Ok(idx) = q.parse::<usize>() {
            if idx < self.gallery.len() {
                self.select_index(idx, canvas);
                return true;
            }
            return false;
        }
        let q_low: String = q.chars().map(|c| c.to_ascii_lowercase()).collect();
        if let Some(pos) = self.gallery.iter().position(|g| {
            let n_low: String = g.name.chars().map(|c| c.to_ascii_lowercase()).collect();
            let p_low: String = g.path.chars().map(|c| c.to_ascii_lowercase()).collect();
            n_low.contains(q_low.as_str()) || p_low.contains(q_low.as_str())
        }) {
            self.select_index(pos, canvas);
            return true;
        }
        false
    }

    pub fn exif_info_summary(&self, canvas: Rect) -> String {
        let Some(item) = self.active_item() else {
            return String::from("EXIF: No active image");
        };
        let zoom_pct = self.effective_zoom_pct(canvas);
        format!(
            "EXIF {} | {} ({}x{}, {}) | Zoom {}% | R{} H:{} V:{} | RGB {}/{}/{} Y:{}",
            item.name,
            item.format.label(),
            self.view_image.width,
            self.view_image.height,
            format_bytes(item.file_bytes),
            zoom_pct,
            self.rotation_deg,
            if self.flip_h { 1 } else { 0 },
            if self.flip_v { 1 } else { 0 },
            self.histogram.mean_r,
            self.histogram.mean_g,
            self.histogram.mean_b,
            self.histogram.mean_luma
        )
    }

    pub fn rotate_cw(&mut self, canvas: Rect) {
        self.view_image = rotate_90_cw(&self.view_image);
        self.histogram = compute_histogram(&self.view_image);
        self.rotation_deg = (self.rotation_deg + 90) % 360;
        self.clamp_pan(canvas);
        self.refresh_status(canvas);
    }

    pub fn rotate_ccw(&mut self, canvas: Rect) {
        self.view_image = rotate_90_ccw(&self.view_image);
        self.histogram = compute_histogram(&self.view_image);
        self.rotation_deg = (self.rotation_deg + 270) % 360;
        self.clamp_pan(canvas);
        self.refresh_status(canvas);
    }

    pub fn toggle_flip_h(&mut self, canvas: Rect) {
        self.view_image = flip_horizontal(&self.view_image);
        self.flip_h = !self.flip_h;
        self.refresh_status(canvas);
    }

    pub fn toggle_flip_v(&mut self, canvas: Rect) {
        self.view_image = flip_vertical(&self.view_image);
        self.flip_v = !self.flip_v;
        self.refresh_status(canvas);
    }

    pub fn toggle_filter(&mut self, canvas: Rect) {
        self.filter = self.filter.toggle();
        self.refresh_status(canvas);
    }

    pub fn toggle_hud(&mut self, canvas: Rect) {
        self.show_hud = !self.show_hud;
        self.refresh_status(canvas);
    }

    pub fn reset_view(&mut self, canvas: Rect) {
        if let Some(item) = self.gallery.get(self.selected) {
            self.view_image = item.original.clone();
            self.histogram = compute_histogram(&self.view_image);
        }
        self.rotation_deg = 0;
        self.flip_h = false;
        self.flip_v = false;
        self.zoom_mode = ZoomMode::Fit;
        self.pan_x = 0;
        self.pan_y = 0;
        self.refresh_status(canvas);
    }

    /// Add a decoded file from `/home` or `/home/apps`, deduplicating by path.
    pub fn add_loaded_file(
        &mut self,
        name: String,
        path: String,
        format: ImageFormat,
        file_bytes: usize,
        image: Image,
    ) -> bool {
        if self.gallery.len() >= MAX_GALLERY_ITEMS {
            return false;
        }
        if self.gallery.iter().any(|g| g.path == path) {
            return false;
        }
        self.gallery
            .push(GalleryItem::new(name, path, format, file_bytes, image));
        true
    }
}

/// Format byte sizes cleanly using integer math only.
pub fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        let kb = bytes / 1024;
        let tenth = ((bytes % 1024) * 10) / 1024;
        format!("{}.{} KiB", kb, tenth)
    } else {
        let mb = bytes / (1024 * 1024);
        let tenth = ((bytes % (1024 * 1024)) * 10) / (1024 * 1024);
        format!("{}.{} MiB", mb, tenth)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::{
        decode_bmp, decode_image, decode_png, decode_ppm, decode_tga, scale_image,
    };

    /// Build a minimal valid PNG using uncompressed zlib blocks (no external deflate needed!)
    /// supporting any PNG filter (0..=4) and color type (0/2/3/4/6).
    fn make_test_png(
        width: u32,
        height: u32,
        color_type: u8,
        palette: Option<&[[u8; 3]]>,
        trns: Option<&[u8]>,
        filter_per_row: &[u8],
        raw_rows: &[Vec<u8>],
    ) -> Vec<u8> {
        let bpp = match color_type {
            0 | 3 => 1usize,
            2 => 3,
            4 => 2,
            6 => 4,
            _ => 1,
        };
        let mut scanlines = Vec::new();
        let row_bytes = raw_rows[0].len();
        let mut prev = vec![0u8; row_bytes];
        for (y, row) in raw_rows.iter().enumerate() {
            let f = filter_per_row[y % filter_per_row.len()];
            scanlines.push(f);
            for i in 0..row_bytes {
                let x = row[i];
                let a = if i >= bpp { row[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                let encoded = match f {
                    0 => x,
                    1 => x.wrapping_sub(a),
                    2 => x.wrapping_sub(b),
                    3 => x.wrapping_sub(((a as u16 + b as u16) >> 1) as u8),
                    4 => x.wrapping_sub(crate::decode::paeth_predictor(a, b, c)),
                    _ => x,
                };
                scanlines.push(encoded);
            }
            prev.copy_from_slice(row);
        }

        // Wrap `scanlines` in a valid zlib stream (CMF=0x78, FLG=0x01, stored DEFLATE block + Adler32)
        let mut zlib = Vec::new();
        zlib.push(0x78);
        zlib.push(0x01);
        let len = scanlines.len() as u16;
        let nlen = !len;
        zlib.push(0x01); // BFINAL=1, BTYPE=00 (uncompressed)
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&nlen.to_le_bytes());
        zlib.extend_from_slice(&scanlines);
        // Adler-32
        let mut s1: u32 = 1;
        let mut s2: u32 = 0;
        for &b in &scanlines {
            s1 = (s1 + b as u32) % 65521;
            s2 = (s2 + s1) % 65521;
        }
        let adler = (s2 << 16) | s1;
        zlib.extend_from_slice(&adler.to_be_bytes());

        fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
            out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            out.extend_from_slice(tag);
            out.extend_from_slice(payload);
            // Dummy CRC (decoder does not fail on CRC; still well-formed 4-byte trailer)
            out.extend_from_slice(&0u32.to_be_bytes());
        }

        let mut png = Vec::new();
        png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.push(8); // bit depth
        ihdr.push(color_type);
        ihdr.push(0); // compression
        ihdr.push(0); // filter
        ihdr.push(0); // interlace
        push_chunk(&mut png, b"IHDR", &ihdr);
        if let Some(pal) = palette {
            let mut plte = Vec::new();
            for rgb in pal {
                plte.extend_from_slice(rgb);
            }
            push_chunk(&mut png, b"PLTE", &plte);
        }
        if let Some(tr) = trns {
            push_chunk(&mut png, b"tRNS", tr);
        }
        push_chunk(&mut png, b"IDAT", &zlib);
        push_chunk(&mut png, b"IEND", &[]);
        png
    }

    #[test]
    fn png_decodes_all_five_scanline_filters_rgba() {
        let rows = vec![
            vec![10, 20, 30, 255, 40, 50, 60, 200, 70, 80, 90, 128],
            vec![15, 25, 35, 255, 100, 110, 120, 255, 200, 150, 100, 64],
            vec![250, 10, 20, 255, 12, 34, 56, 180, 99, 88, 77, 255],
            vec![0, 128, 255, 255, 64, 64, 64, 255, 255, 0, 128, 255],
            vec![33, 66, 99, 120, 132, 165, 198, 220, 255, 254, 253, 252],
        ];
        let png = make_test_png(3, 5, 6, None, None, &[0, 1, 2, 3, 4], &rows);
        let (img, fmt) = decode_image(&png, None).expect("decode RGBA PNG");
        assert_eq!(fmt, ImageFormat::Png);
        assert_eq!((img.width, img.height), (3, 5));
        for y in 0..5 {
            for x in 0..3 {
                let off = x * 4;
                let expected = Image::pack_rgba(
                    rows[y][off],
                    rows[y][off + 1],
                    rows[y][off + 2],
                    rows[y][off + 3],
                );
                assert_eq!(img.get(x as u32, y as u32), expected, "mismatch at ({x},{y})");
            }
        }
    }

    #[test]
    fn png_decodes_color_types_gray_rgb_plte_gray_alpha() {
        // Type 0: Grayscale
        let g_png = make_test_png(2, 2, 0, None, None, &[0, 4], &[vec![10, 200], vec![50, 255]]);
        let g_img = decode_png(&g_png).expect("gray PNG");
        assert_eq!(g_img.get(1, 0), Image::pack_rgb(200, 200, 200));
        assert_eq!(g_img.get(0, 1), Image::pack_rgb(50, 50, 50));

        // Type 2: RGB
        let rgb_png = make_test_png(2, 1, 2, None, None, &[1], &[vec![255, 10, 20, 30, 40, 250]]);
        let rgb_img = decode_png(&rgb_png).expect("RGB PNG");
        assert_eq!(rgb_img.get(0, 0), Image::pack_rgb(255, 10, 20));
        assert_eq!(rgb_img.get(1, 0), Image::pack_rgb(30, 40, 250));

        // Type 3: Indexed PLTE + tRNS
        let pal = [[255, 0, 0], [0, 255, 0], [0, 0, 255]];
        let idx_png = make_test_png(
            3,
            1,
            3,
            Some(&pal),
            Some(&[128, 255, 0]),
            &[0],
            &[vec![0, 1, 2]],
        );
        let idx_img = decode_png(&idx_png).expect("PLTE PNG");
        assert_eq!(idx_img.get(0, 0), Image::pack_rgba(255, 0, 0, 128));
        assert_eq!(idx_img.get(1, 0), Image::pack_rgba(0, 255, 0, 255));
        assert_eq!(idx_img.get(2, 0), Image::pack_rgba(0, 0, 255, 0));

        // Type 4: Gray + Alpha
        let ga_png = make_test_png(2, 1, 4, None, None, &[3], &[vec![80, 100, 220, 255]]);
        let ga_img = decode_png(&ga_png).expect("Gray+Alpha PNG");
        assert_eq!(ga_img.get(0, 0), Image::pack_rgba(80, 80, 80, 100));
        assert_eq!(ga_img.get(1, 0), Image::pack_rgba(220, 220, 220, 255));
    }

    #[test]
    fn bmp_decodes_24bit_bottom_up_and_32bit_top_down() {
        // 24-bit 3x2 bottom-up (row stride = 12 with 3 bytes padding!)
        let mut bmp24 = vec![0u8; 54 + 24];
        bmp24[0] = b'B';
        bmp24[1] = b'M';
        bmp24[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp24[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp24[18..22].copy_from_slice(&3i32.to_le_bytes());
        bmp24[22..26].copy_from_slice(&2i32.to_le_bytes()); // bottom-up
        bmp24[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp24[28..30].copy_from_slice(&24u16.to_le_bytes());
        // Row 0 in file == bottom row (y=1): BGR
        bmp24[54..63].copy_from_slice(&[10, 20, 30, 40, 50, 60, 70, 80, 90]);
        // Row 1 in file == top row (y=0): BGR
        bmp24[66..75].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let img24 = decode_bmp(&bmp24).expect("24-bit BMP");
        assert_eq!((img24.width, img24.height), (3, 2));
        assert_eq!(img24.get(0, 0), Image::pack_rgb(3, 2, 1));
        assert_eq!(img24.get(2, 1), Image::pack_rgb(90, 80, 70));

        // 32-bit 2x2 top-down (negative height = -2) with real alpha
        let mut bmp32 = vec![0u8; 54 + 16];
        bmp32[0] = b'B';
        bmp32[1] = b'M';
        bmp32[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp32[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp32[18..22].copy_from_slice(&2i32.to_le_bytes());
        bmp32[22..26].copy_from_slice(&(-2i32).to_le_bytes()); // top-down
        bmp32[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp32[28..30].copy_from_slice(&32u16.to_le_bytes());
        bmp32[54..70].copy_from_slice(&[
            10, 20, 30, 255, // (0,0)
            40, 50, 60, 128, // (1,0)
            70, 80, 90, 64,  // (0,1)
            100, 110, 120, 255, // (1,1)
        ]);
        let img32 = decode_bmp(&bmp32).expect("32-bit BMP");
        assert_eq!(img32.get(0, 0), Image::pack_rgba(30, 20, 10, 255));
        assert_eq!(img32.get(1, 0), Image::pack_rgba(60, 50, 40, 128));
        assert_eq!(img32.get(0, 1), Image::pack_rgba(90, 80, 70, 64));
    }

    #[test]
    fn ppm_decodes_p6_binary_and_p3_ascii_with_comments() {
        let mut p6 = b"P6\n# binary test\n2 1\n255\n".to_vec();
        p6.extend_from_slice(&[255, 0, 128, 10, 200, 30]);
        let img6 = decode_ppm(&p6).expect("P6 PPM");
        assert_eq!(img6.get(0, 0), Image::pack_rgb(255, 0, 128));
        assert_eq!(img6.get(1, 0), Image::pack_rgb(10, 200, 30));

        let p3 = b"P3 # ascii\n2 2\n# maxval 10\n10\n10 0 5  0 10 0\n5 5 5  0 0 10\n";
        let img3 = decode_ppm(p3).expect("P3 PPM");
        assert_eq!((img3.width, img3.height), (2, 2));
        assert_eq!(img3.get(0, 0), Image::pack_rgb(255, 0, 128));
        assert_eq!(img3.get(1, 0), Image::pack_rgb(0, 255, 0));
        assert_eq!(img3.get(1, 1), Image::pack_rgb(0, 0, 255));
    }

    #[test]
    fn tga_decodes_24bit_bottom_origin_and_32bit_top_origin() {
        // 24-bit bottom-origin 2x2
        let mut tga24 = vec![0u8; 18 + 12];
        tga24[2] = 2; // uncompressed truecolor
        tga24[12..14].copy_from_slice(&2u16.to_le_bytes());
        tga24[14..16].copy_from_slice(&2u16.to_le_bytes());
        tga24[16] = 24;
        tga24[17] = 0x00; // bottom-left origin
        tga24[18..30].copy_from_slice(&[
            1, 2, 3, 4, 5, 6,       // y=1
            10, 20, 30, 40, 50, 60, // y=0
        ]);
        let img24 = decode_tga(&tga24).expect("24-bit TGA");
        assert_eq!(img24.get(0, 0), Image::pack_rgb(30, 20, 10));
        assert_eq!(img24.get(1, 1), Image::pack_rgb(6, 5, 4));

        // 32-bit top-origin 2x1
        let mut tga32 = vec![0u8; 18 + 8];
        tga32[2] = 2;
        tga32[12..14].copy_from_slice(&2u16.to_le_bytes());
        tga32[14..16].copy_from_slice(&1u16.to_le_bytes());
        tga32[16] = 32;
        tga32[17] = 0x28; // top-left origin + 8 alpha bits
        tga32[18..26].copy_from_slice(&[10, 20, 30, 90, 40, 50, 60, 200]);
        let img32 = decode_tga(&tga32).expect("32-bit TGA");
        assert_eq!(img32.get(0, 0), Image::pack_rgba(30, 20, 10, 90));
        assert_eq!(img32.get(1, 0), Image::pack_rgba(60, 50, 40, 200));
    }

    #[test]
    fn decoders_never_panic_on_malformed_or_oversized_inputs() {
        assert!(decode_image(&[], None).is_none());
        assert!(decode_image(b"not an image", None).is_none());
        assert!(decode_png(&[0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0]).is_none());
        assert!(decode_bmp(b"BMshort").is_none());
        assert!(decode_ppm(b"P6 999999 999999 255\n").is_none());
        assert!(decode_tga(&[0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 24, 0]).is_none());
    }

    #[test]
    fn pixel_transforms_rotate_and_flip_are_exact_and_reversible() {
        let img = Image {
            width: 3,
            height: 2,
            pixels: vec![
                Image::pack_rgb(1, 0, 0),
                Image::pack_rgb(2, 0, 0),
                Image::pack_rgb(3, 0, 0),
                Image::pack_rgb(4, 0, 0),
                Image::pack_rgb(5, 0, 0),
                Image::pack_rgb(6, 0, 0),
            ],
        };
        let cw = rotate_90_cw(&img);
        assert_eq!((cw.width, cw.height), (2, 3));
        assert_eq!(cw.get(0, 0), Image::pack_rgb(4, 0, 0));
        assert_eq!(cw.get(1, 0), Image::pack_rgb(1, 0, 0));
        assert_eq!(cw.get(1, 2), Image::pack_rgb(3, 0, 0));
        assert_eq!(rotate_90_ccw(&cw), img);

        let full = rotate_90_cw(&rotate_90_cw(&rotate_90_cw(&cw)));
        assert_eq!(full, img);

        let fh = flip_horizontal(&img);
        assert_eq!(fh.get(0, 0), Image::pack_rgb(3, 0, 0));
        assert_eq!(flip_horizontal(&fh), img);

        let fv = flip_vertical(&img);
        assert_eq!(fv.get(0, 0), Image::pack_rgb(4, 0, 0));
        assert_eq!(flip_vertical(&fv), img);
    }

    #[test]
    fn scaling_nearest_and_bilinear_and_histogram_are_accurate() {
        let img = Image {
            width: 2,
            height: 2,
            pixels: vec![
                Image::pack_rgb(200, 40, 80),
                Image::pack_rgb(200, 40, 80),
                Image::pack_rgb(40, 200, 80),
                Image::pack_rgb(40, 200, 80),
            ],
        };
        let up_n = scale_image(&img, 4, 4, ScaleFilter::Nearest);
        assert_eq!((up_n.width, up_n.height), (4, 4));
        assert_eq!(up_n.get(0, 0), Image::pack_rgb(200, 40, 80));
        assert_eq!(up_n.get(3, 3), Image::pack_rgb(40, 200, 80));

        let up_b = scale_image(&img, 3, 3, ScaleFilter::Bilinear);
        assert_eq!((up_b.width, up_b.height), (3, 3));
        let (mr, mg, mb, ma) = Image::unpack_rgba(up_b.get(1, 1));
        assert_eq!((mr, mg, mb, ma), (120, 120, 80, 255));

        let hist = compute_histogram(&img);
        assert_eq!(hist.total_pixels, 4);
        assert_eq!(hist.mean_r, 120);
        assert_eq!(hist.mean_g, 120);
        assert_eq!(hist.mean_b, 80);
        assert_eq!(hist.r[50], 2); // 200 >> 2 == 50
        assert_eq!(hist.r[10], 2); // 40 >> 2 == 10
        assert_eq!(hist.b[20], 4); // 80 >> 2 == 20
        assert_eq!(hist.peak, 4);
        assert_eq!(hist.opaque_pct, 100);
    }

    #[test]
    fn engine_gallery_navigation_zoom_pan_and_hit_testing() {
        let l = layout();
        let mut st = AppState::new();
        assert_eq!(st.gallery.len(), 3);
        assert_eq!(st.selected, 0);
        assert!(st.show_hud);
        assert_eq!(st.zoom_mode, ZoomMode::Fit);

        st.next_image(l.canvas);
        assert_eq!(st.selected, 1);
        assert_eq!(st.active_item().unwrap().name, "Color Calibration Chart");

        st.prev_image(l.canvas);
        assert_eq!(st.selected, 0);
        st.prev_image(l.canvas);
        assert_eq!(st.selected, 2); // wraps around cleanly

        st.zoom_100(l.canvas);
        assert_eq!(st.zoom_mode, ZoomMode::Manual(100));
        st.zoom_in(l.canvas);
        assert_eq!(st.zoom_mode, ZoomMode::Manual(125));
        st.zoom_out(l.canvas);
        assert_eq!(st.zoom_mode, ZoomMode::Manual(100));
        st.zoom_fit(l.canvas);
        assert_eq!(st.zoom_mode, ZoomMode::Fit);

        st.pan_by(5000, -5000, l.canvas);
        assert!(st.pan_x > 0 && st.pan_x < 1000);
        assert!(st.pan_y < 0 && st.pan_y > -1000);

        // Hit-testing checks
        assert_eq!(
            hit_test(&l, l.btn_prev.left + 4, l.btn_prev.top + 4, 0, st.gallery.len()),
            Some(Hit::Prev)
        );
        assert_eq!(
            hit_test(&l, l.chk_hud.left + 4, l.chk_hud.top + 4, 0, st.gallery.len()),
            Some(Hit::InfoHud)
        );
        assert_eq!(
            hit_test(&l, l.strip_cards[1].left + 4, l.strip_cards[1].top + 4, 0, st.gallery.len()),
            Some(Hit::GalleryItem(1))
        );
        // Out-of-bounds clicks return None safely
        assert_eq!(hit_test(&l, -10, -10, 0, st.gallery.len()), None);
        assert_eq!(hit_test(&l, 9999, 9999, 0, st.gallery.len()), None);
    }

    #[test]
    fn engine_deduplicates_scanned_paths_and_transforms_update_dims() {
        let l = layout();
        let mut st = AppState::new();
        let img = Image::new_solid(64, 32, 10, 20, 30, 255).unwrap();
        assert!(st.add_loaded_file(
            String::from("sample.png"),
            String::from("/home/sample.png"),
            ImageFormat::Png,
            512,
            img.clone()
        ));
        assert!(!st.add_loaded_file(
            String::from("sample.png"),
            String::from("/home/sample.png"),
            ImageFormat::Png,
            512,
            img
        ));
        assert_eq!(st.gallery.len(), 4);

        st.select_index(3, l.canvas);
        assert_eq!((st.view_image.width, st.view_image.height), (64, 32));
        st.rotate_cw(l.canvas);
        assert_eq!((st.view_image.width, st.view_image.height), (32, 64));
        assert_eq!(st.rotation_deg, 90);
        st.rotate_ccw(l.canvas);
        assert_eq!((st.view_image.width, st.view_image.height), (64, 32));
        assert_eq!(st.rotation_deg, 0);
        st.toggle_flip_h(l.canvas);
        st.toggle_flip_v(l.canvas);
        assert!(st.flip_h && st.flip_v);
        st.reset_view(l.canvas);
        assert!(!st.flip_h && !st.flip_v && st.rotation_deg == 0);
    }

    #[test]
    fn tga_rle_and_32bit_bmp_zero_alpha_promote_to_opaque() {
        // TGA type 10 (RLE 24-bit) 4x1: 2 repeated red + 2 raw green/blue
        let mut tga = vec![0u8; 18];
        tga[2] = 10; // RLE truecolor
        tga[12..14].copy_from_slice(&4u16.to_le_bytes());
        tga[14..16].copy_from_slice(&1u16.to_le_bytes());
        tga[16] = 24;
        tga[17] = 0x20; // top-left
        tga.push(0x81); // RLE packet len=2
        tga.extend_from_slice(&[0, 0, 255]); // BGR -> Red
        tga.push(0x01); // Raw packet len=2
        tga.extend_from_slice(&[0, 255, 0, 255, 0, 0]); // Green, Blue
        let img = decode_tga(&tga).expect("RLE TGA");
        assert_eq!(img.get(0, 0), Image::pack_rgb(255, 0, 0));
        assert_eq!(img.get(1, 0), Image::pack_rgb(255, 0, 0));
        assert_eq!(img.get(2, 0), Image::pack_rgb(0, 255, 0));
        assert_eq!(img.get(3, 0), Image::pack_rgb(0, 0, 255));

        // 32-bit BI_RGB BMP with all-zero X/alpha channel -> treated as opaque
        let mut bmp = vec![0u8; 54 + 8];
        bmp[0] = b'B';
        bmp[1] = b'M';
        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&2i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&1i32.to_le_bytes());
        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&32u16.to_le_bytes());
        bmp[54..62].copy_from_slice(&[10, 20, 30, 0, 40, 50, 60, 0]);
        let bimg = decode_bmp(&bmp).expect("32-bit XRGB BMP");
        assert_eq!(bimg.get(0, 0), Image::pack_rgba(30, 20, 10, 255));
        assert_eq!(bimg.get(1, 0), Image::pack_rgba(60, 50, 40, 255));
    }

    #[test]
    fn showcase_gallery_and_filmstrip_scrolling_with_many_items() {
        let l = layout();
        let mut st = AppState::new();
        // Verify 3 distinct procedural showcase images have high color diversity
        let names: Vec<&str> = st.gallery.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "FreeModOS Sunset Landscape",
                "Color Calibration Chart",
                "Geometric Vector Grid"
            ]
        );
        for item in &st.gallery {
            assert_eq!((item.original.width, item.original.height), (480, 320));
            let h = compute_histogram(&item.original);
            let non_zero_bins = h.luma.iter().filter(|&&c| c > 0).count();
            assert!(non_zero_bins >= 12, "{} should have rich tonal range", item.name);
        }

        // Add 6 more items to exceed FILMSTRIP_VISIBLE (6) and test scroll bounds
        for i in 0..6 {
            let img = Image::new_solid(32, 32, (i * 40) as u8, 80, 160, 255).unwrap();
            assert!(st.add_loaded_file(
                format!("pic_{}.png", i),
                format!("/home/pic_{}.png", i),
                ImageFormat::Png,
                256,
                img
            ));
        }
        assert_eq!(st.gallery.len(), 9);
        assert_eq!(st.strip_scroll, 0);
        st.select_index(8, l.canvas);
        assert_eq!(st.strip_scroll, 3); // 9 - 6 = 3 keeps index 8 visible
        st.scroll_strip(-10);
        assert_eq!(st.strip_scroll, 0);
        st.scroll_strip(10);
        assert_eq!(st.strip_scroll, 3);
    }

    #[test]
    fn png_decodes_real_deflate_compressed_stream_and_dist_icon() {
        // Genuine zlib-compressed (level 9) 4x2 RGBA PNG with None + Up filters
        const COMPRESSED_PNG: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 2,
            8, 6, 0, 0, 0, 127, 168, 125, 99, 0, 0, 0, 35, 73, 68, 65, 84, 120, 218, 99, 248, 207,
            208, 240, 159, 75, 68, 238, 132, 134, 145, 77, 131, 91, 64, 148, 3, 19, 35, 19, 51, 3,
            23, 23, 23, 28, 3, 0, 156, 71, 6, 43, 156, 102, 114, 47, 0, 0, 0, 0, 73, 69, 78, 68,
            174, 66, 96, 130,
        ];
        let (img, fmt) = decode_image(COMPRESSED_PNG, None).expect("compressed RGBA PNG");
        assert_eq!(fmt, ImageFormat::Png);
        assert_eq!((img.width, img.height), (4, 2));
        assert_eq!(img.get(0, 0), Image::pack_rgba(255, 0, 128, 255));
        assert_eq!(img.get(3, 0), Image::pack_rgba(70, 80, 90, 64));
        // Row 1 uses Up filter: (255+1)%256=0, (0+2)=2, (128+3)=131, (255+0)=255
        assert_eq!(img.get(0, 1), Image::pack_rgba(0, 2, 131, 255));
        assert_eq!(img.get(1, 1), Image::pack_rgba(20, 30, 40, 200));
        assert_eq!(img.get(3, 1), Image::pack_rgba(80, 90, 100, 64));

        // Also verify real appstore icon.png decodes cleanly if present on host
        if let Ok(bytes) = std::fs::read("../../dist/picview/icon.png") {
            let (icon, ifmt) = decode_image(&bytes, Some(ImageFormat::Png)).expect("decode icon.png");
            assert_eq!(ifmt, ImageFormat::Png);
            assert_eq!((icon.width, icon.height), (64, 64));
            let h = compute_histogram(&icon);
            assert_eq!(h.total_pixels, 64 * 64);
            assert!(h.peak > 0);
        }
    }
}
