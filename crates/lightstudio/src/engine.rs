//! Pure-Rust layout geometry, hit-testing, catalog state, non-destructive develop orchestration,
//! `/home` + `/home/.appdata/lightstudio` I/O, XMP sidecars, PNG/BMP/PPM export, and multi-photo
//! PDF 1.4 Contact Sheet generation for LightStudio Pro.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;
use studio_io::{
    decode_image, encode_bmp, encode_png, encode_ppm, FsBackend, PdfColor, PdfDoc, PdfFont,
    PdfPage, RgbaImage,
};

use crate::catalog::{
    generate_demo_catalog, CatalogFilter, ColorLabel, ExifInfo, Flag, PhotoItem,
    MAX_CATALOG_PHOTOS,
};
use crate::develop::{
    compute_histogram, develop_image, resize_fit, BasicSlider, CurvePoint, DevelopSettings,
    Histogram, HslBand, Preset,
};
use crate::xmp::{fmt_ev_hundredths, read_xmp, write_xmp};

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const FILMSTRIP_VISIBLE: usize = 6;
pub const FILES_VISIBLE: usize = 7;
pub const APPDATA_DIR: &str = "/home/.appdata/lightstudio";

#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Basic,
    CurveHsl,
    FilesXmp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeFileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub badge: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    // Row 1: Main Toolbar
    OpenHome,
    SaveXmp,
    LoadXmp,
    ExportPng,
    ExportBmp,
    ExportPpm,
    ExportPdf,
    Undo,
    Redo,
    CopySettings,
    PasteSettings,
    ToggleSplit,
    // Row 2: Filter / Rating / Flag / Label / Reset
    Filter(CatalogFilter),
    Rate(u8), // 0..=5
    Flag(Flag),
    CycleColorLabel,
    ResetDevelop,
    // Left Rail: 6 Creative Presets
    Preset(Preset),
    // Center Viewport
    Viewport,
    // Right Inspector Tabs
    TabBasic,
    TabCurveHsl,
    TabFilesXmp,
    // Basic Tab
    BasicDec(BasicSlider),
    BasicInc(BasicSlider),
    BasicBar(BasicSlider),
    // Curve & HSL Tab
    CurveDec(CurvePoint),
    CurveInc(CurvePoint),
    HslBand(HslBand),
    HslHueDec,
    HslHueInc,
    HslSatDec,
    HslSatInc,
    ResetCurveHsl,
    // Files & XMP Tab
    ScanHome,
    SaveAllXmp,
    FileRow(usize),
    // Filmstrip
    FilmPrev,
    FilmSlot(usize),
    FilmNext,
}

#[derive(Debug, Clone)]
pub struct Layout {
    // Titlebar Command Controller anchor (in-bounds, non-overlapping)
    pub app_control: Rect,

    // Row 1: Main Toolbar
    pub toolbar: Rect,
    pub btn_open_home: Rect,
    pub btn_save_xmp: Rect,
    pub btn_load_xmp: Rect,
    pub btn_exp_png: Rect,
    pub btn_exp_bmp: Rect,
    pub btn_exp_ppm: Rect,
    pub btn_exp_pdf: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,
    pub btn_copy_set: Rect,
    pub btn_paste_set: Rect,
    pub btn_split: Rect,
    pub info_pill: Rect,

    // Row 2: Filter, Rating, Flag, Color Label
    pub filter_bar: Rect,
    pub btn_filter_all: Rect,
    pub btn_filter_picked: Rect,
    pub btn_filter_rated: Rect,
    pub btn_stars: [Rect; 6],
    pub btn_flag_pick: Rect,
    pub btn_flag_reject: Rect,
    pub btn_flag_unflag: Rect,
    pub btn_color_label: Rect,
    pub btn_reset_dev: Rect,
    pub exif_pill: Rect,

    // Left Presets & Info Rail
    pub left_rail: Rect,
    pub preset_btns: [(Preset, Rect); 6],
    pub exif_card: Rect,

    // Center Viewport
    pub viewport: Rect,
    pub hist_pill: Rect,

    // Right Develop Inspector Sidebar
    pub sidebar: Rect,
    pub tab_basic: Rect,
    pub tab_curve_hsl: Rect,
    pub tab_files: Rect,

    // Basic Tab: (slider, row, bar, minus, plus)
    pub basic_rows: [(BasicSlider, Rect, Rect, Rect, Rect); 12],

    // Curve & HSL Tab
    pub curve_graph: Rect,
    pub curve_rows: [(CurvePoint, Rect, Rect, Rect); 3],
    pub hsl_band_btns: [(HslBand, Rect); 6],
    pub hsl_hue_row: (Rect, Rect, Rect),
    pub hsl_sat_row: (Rect, Rect, Rect),
    pub btn_reset_curve_hsl: Rect,

    // Files & XMP Tab
    pub btn_scan_home: Rect,
    pub btn_save_all_xmp: Rect,
    pub file_list_rect: Rect,
    pub file_rows: [Rect; FILES_VISIBLE],
    pub xmp_preview_rect: Rect,

    // Bottom Filmstrip
    pub filmstrip: Rect,
    pub btn_film_prev: Rect,
    pub film_slots: [Rect; FILMSTRIP_VISIBLE],
    pub btn_film_next: Rect,

    // Bottom Status Bar
    pub status_bar: Rect,
}

pub fn layout() -> Layout {
    let app_control = Rect::from_xywh(8, 4, WIN_W - 16, 24);
    let toolbar = Rect::new(8, 34, 892, 64);
    let y1 = 37;
    let h1 = 24;
    let btn_open_home = Rect::from_xywh(12, y1, 64, h1);
    let btn_save_xmp = Rect::from_xywh(80, y1, 68, h1);
    let btn_load_xmp = Rect::from_xywh(152, y1, 68, h1);
    let btn_exp_png = Rect::from_xywh(226, y1, 50, h1);
    let btn_exp_bmp = Rect::from_xywh(280, y1, 46, h1);
    let btn_exp_ppm = Rect::from_xywh(330, y1, 46, h1);
    let btn_exp_pdf = Rect::from_xywh(380, y1, 76, h1);
    let btn_undo = Rect::from_xywh(462, y1, 46, h1);
    let btn_redo = Rect::from_xywh(512, y1, 46, h1);
    let btn_copy_set = Rect::from_xywh(564, y1, 56, h1);
    let btn_paste_set = Rect::from_xywh(624, y1, 56, h1);
    let btn_split = Rect::from_xywh(686, y1, 82, h1);
    let info_pill = Rect::new(774, y1, 888, y1 + h1);

    let filter_bar = Rect::new(8, 68, 892, 96);
    let y2 = 71;
    let h2 = 22;
    let btn_filter_all = Rect::from_xywh(12, y2, 44, h2);
    let btn_filter_picked = Rect::from_xywh(60, y2, 56, h2);
    let btn_filter_rated = Rect::from_xywh(120, y2, 54, h2);
    let btn_stars = [
        Rect::from_xywh(180, y2, 24, h2),
        Rect::from_xywh(206, y2, 27, h2),
        Rect::from_xywh(235, y2, 27, h2),
        Rect::from_xywh(264, y2, 27, h2),
        Rect::from_xywh(293, y2, 27, h2),
        Rect::from_xywh(322, y2, 27, h2),
    ];
    let btn_flag_pick = Rect::from_xywh(355, y2, 46, h2);
    let btn_flag_reject = Rect::from_xywh(405, y2, 44, h2);
    let btn_flag_unflag = Rect::from_xywh(453, y2, 46, h2);
    let btn_color_label = Rect::from_xywh(505, y2, 88, h2);
    let btn_reset_dev = Rect::from_xywh(599, y2, 62, h2);
    let exif_pill = Rect::new(667, y2, 888, y2 + h2);

    let left_rail = Rect::new(8, 100, 136, 476);
    let preset_btns = core::array::from_fn(|i| {
        let p = Preset::CREATIVE[i];
        (p, Rect::from_xywh(14, 122 + (i as i32) * 28, 116, 24))
    });
    let exif_card = Rect::new(14, 308, 130, 470);

    let viewport = Rect::new(142, 100, 618, 476);
    let hist_pill = Rect::from_xywh(150, 418, 136, 50);

    let sidebar = Rect::new(624, 100, 892, 476);
    let tab_basic = Rect::from_xywh(630, 105, 76, 24);
    let tab_curve_hsl = Rect::from_xywh(710, 105, 92, 24);
    let tab_files = Rect::from_xywh(806, 105, 80, 24);

    let basic_rows = core::array::from_fn(|i| {
        let s = BasicSlider::ALL[i];
        let y = 136 + (i as i32) * 27;
        (
            s,
            Rect::from_xywh(630, y, 256, 25),
            Rect::from_xywh(682, y + 6, 98, 13),
            Rect::from_xywh(836, y + 2, 22, 21),
            Rect::from_xywh(862, y + 2, 22, 21),
        )
    });

    let curve_graph = Rect::from_xywh(632, 136, 252, 82);
    let curve_rows = core::array::from_fn(|i| {
        let p = CurvePoint::ALL[i];
        let y = 224 + (i as i32) * 27;
        (
            p,
            Rect::from_xywh(630, y, 256, 25),
            Rect::from_xywh(836, y + 2, 22, 21),
            Rect::from_xywh(862, y + 2, 22, 21),
        )
    });
    let hsl_band_btns = core::array::from_fn(|i| {
        let b = HslBand::ALL[i];
        let col = (i % 3) as i32;
        let row = (i / 3) as i32;
        (b, Rect::from_xywh(630 + col * 87, 326 + row * 28, 82, 24))
    });
    let hsl_hue_row = (
        Rect::from_xywh(630, 388, 256, 25),
        Rect::from_xywh(836, 390, 22, 21),
        Rect::from_xywh(862, 390, 22, 21),
    );
    let hsl_sat_row = (
        Rect::from_xywh(630, 416, 256, 25),
        Rect::from_xywh(836, 418, 22, 21),
        Rect::from_xywh(862, 418, 22, 21),
    );
    let btn_reset_curve_hsl = Rect::from_xywh(630, 446, 256, 24);

    let btn_scan_home = Rect::from_xywh(630, 138, 124, 24);
    let btn_save_all_xmp = Rect::from_xywh(762, 138, 124, 24);
    let file_list_rect = Rect::from_xywh(630, 168, 256, 206);
    let file_rows = core::array::from_fn(|i| {
        Rect::from_xywh(634, 172 + (i as i32) * 28, 248, 26)
    });
    let xmp_preview_rect = Rect::from_xywh(630, 380, 256, 90);

    let filmstrip = Rect::new(8, 480, 892, 564);
    let btn_film_prev = Rect::from_xywh(12, 486, 24, 72);
    let film_slots = core::array::from_fn(|i| {
        Rect::from_xywh(42 + (i as i32) * 136, 485, 132, 74)
    });
    let btn_film_next = Rect::from_xywh(864, 486, 24, 72);

    let status_bar = Rect::new(8, 568, 892, 592);

    Layout {
        app_control,
        toolbar,
        btn_open_home,
        btn_save_xmp,
        btn_load_xmp,
        btn_exp_png,
        btn_exp_bmp,
        btn_exp_ppm,
        btn_exp_pdf,
        btn_undo,
        btn_redo,
        btn_copy_set,
        btn_paste_set,
        btn_split,
        info_pill,
        filter_bar,
        btn_filter_all,
        btn_filter_picked,
        btn_filter_rated,
        btn_stars,
        btn_flag_pick,
        btn_flag_reject,
        btn_flag_unflag,
        btn_color_label,
        btn_reset_dev,
        exif_pill,
        left_rail,
        preset_btns,
        exif_card,
        viewport,
        hist_pill,
        sidebar,
        tab_basic,
        tab_curve_hsl,
        tab_files,
        basic_rows,
        curve_graph,
        curve_rows,
        hsl_band_btns,
        hsl_hue_row,
        hsl_sat_row,
        btn_reset_curve_hsl,
        btn_scan_home,
        btn_save_all_xmp,
        file_list_rect,
        file_rows,
        xmp_preview_rect,
        filmstrip,
        btn_film_prev,
        film_slots,
        btn_film_next,
        status_bar,
    }
}

pub struct AppState {
    pub photos: Vec<PhotoItem>,
    pub active_idx: usize,
    pub filter: CatalogFilter,
    pub filmstrip_scroll: usize,
    pub inspector_tab: InspectorTab,
    pub active_hsl_band: HslBand,
    pub split_compare: bool,
    pub split_pct: i32,
    pub clipboard_settings: Option<DevelopSettings>,
    pub developed: RgbaImage,
    pub histogram: Histogram,
    pub home_files: Vec<HomeFileEntry>,
    pub file_scroll: usize,
    pub next_photo_id: u32,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new() -> Self {
        let photos = generate_demo_catalog();
        let next_photo_id = (photos.len() as u32) + 1;
        let developed = photos[0].develop();
        let histogram = compute_histogram(&developed);
        let mut sem_log = SemanticLogger::new("lightstudio");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "lightstudio",
            &format!("{} studio plates loaded", photos.len()),
        );
        Self {
            photos,
            active_idx: 0,
            filter: CatalogFilter::All,
            filmstrip_scroll: 0,
            inspector_tab: InspectorTab::Basic,
            active_hsl_band: HslBand::Blue,
            split_compare: false,
            split_pct: 50,
            clipboard_settings: None,
            developed,
            histogram,
            home_files: Vec::new(),
            file_scroll: 0,
            next_photo_id,
            status: String::from("Ready — 6 studio plates loaded (non-destructive develop)"),
            sem_log,
        }
    }

    pub fn active(&self) -> &PhotoItem {
        &self.photos[self.active_idx]
    }

    pub fn active_mut(&mut self) -> &mut PhotoItem {
        &mut self.photos[self.active_idx]
    }

    /// Indices into `self.photos` that pass the active `CatalogFilter`.
    pub fn filtered_indices(&self) -> Vec<usize> {
        self.photos
            .iter()
            .enumerate()
            .filter_map(|(i, p)| if self.filter.matches(p) { Some(i) } else { None })
            .collect()
    }

    pub fn filmstrip_photo_index(&self, slot: usize) -> Option<usize> {
        let filtered = self.filtered_indices();
        filtered.get(self.filmstrip_scroll + slot).copied()
    }

    pub fn count_picked(&self) -> usize {
        self.photos.iter().filter(|p| p.flag == Flag::Picked).count()
    }

    pub fn count_rated3(&self) -> usize {
        self.photos.iter().filter(|p| p.rating >= 3).count()
    }

    pub fn redevelop_active(&mut self) {
        let dev = develop_image(&self.photos[self.active_idx].original, &self.photos[self.active_idx].settings);
        self.histogram = compute_histogram(&dev);
        self.photos[self.active_idx].refresh_thumbnail(&dev);
        self.developed = dev;
    }

    pub fn select_photo(&mut self, idx: usize) {
        if idx < self.photos.len() {
            self.active_idx = idx;
            self.ensure_active_in_filmstrip();
            self.redevelop_active();
            let title = self.active().title.clone();
            let r = self.active().rating;
            let f = self.active().flag.label();
            self.status = format!("Selected '{}' ({}* | {})", title, r, f);
        }
    }

    pub fn ensure_active_in_filmstrip(&mut self) {
        let filtered = self.filtered_indices();
        if let Some(pos) = filtered.iter().position(|&i| i == self.active_idx) {
            if pos < self.filmstrip_scroll {
                self.filmstrip_scroll = pos;
            } else if pos >= self.filmstrip_scroll + FILMSTRIP_VISIBLE {
                self.filmstrip_scroll = pos + 1 - FILMSTRIP_VISIBLE;
            }
        } else {
            self.filmstrip_scroll = 0;
        }
    }

    pub fn step_filmstrip(&mut self, delta: i32) {
        let filtered = self.filtered_indices();
        if filtered.is_empty() {
            return;
        }
        let cur_pos = filtered
            .iter()
            .position(|&i| i == self.active_idx)
            .unwrap_or(0) as i32;
        let next_pos = (cur_pos + delta).clamp(0, (filtered.len() as i32) - 1) as usize;
        let target = filtered[next_pos];
        self.select_photo(target);
    }

    pub fn set_filter(&mut self, f: CatalogFilter) {
        self.filter = f;
        self.filmstrip_scroll = 0;
        let filtered = self.filtered_indices();
        if !filtered.is_empty() && !filtered.contains(&self.active_idx) {
            self.active_idx = filtered[0];
            self.redevelop_active();
        }
        self.status = format!("Filter: {} ({} photos)", f.label(), filtered.len());
    }

    pub fn set_rating(&mut self, stars: u8) {
        let r = stars.min(5);
        self.active_mut().rating = r;
        self.active_mut().xmp_synced = false;
        let title = self.active().title.clone();
        self.status = format!("Rated '{}' -> {} stars", title, r);
    }

    pub fn set_flag(&mut self, flag: Flag) {
        self.active_mut().flag = flag;
        self.active_mut().xmp_synced = false;
        let title = self.active().title.clone();
        self.status = format!("Flagged '{}' -> {}", title, flag.label());
    }

    pub fn cycle_color_label(&mut self) {
        let next = self.active().color_label.next();
        self.set_color_label(next);
    }

    pub fn set_color_label(&mut self, label: ColorLabel) {
        self.active_mut().color_label = label;
        self.active_mut().xmp_synced = false;
        self.status = format!("Color label -> {}", label.label());
    }

    pub fn histogram_summary(&self) -> String {
        format!(
            "L={} R={} G={} B={} Clip S:{}% H:{}%",
            self.histogram.mean_luma,
            self.histogram.mean_r,
            self.histogram.mean_g,
            self.histogram.mean_b,
            self.histogram.shadow_clip_pct,
            self.histogram.highlight_clip_pct,
        )
    }

    pub fn scroll_files(&mut self, delta: i32) {
        let max_s = self.home_files.len().saturating_sub(FILES_VISIBLE);
        if delta < 0 {
            self.file_scroll = self.file_scroll.saturating_sub((-delta) as usize);
        } else if delta > 0 {
            self.file_scroll = (self.file_scroll + delta as usize).min(max_s);
        }
    }

    pub fn step_basic(&mut self, slider: BasicSlider, delta: i16) {
        let cur = self.active().settings.get_basic(slider);
        let (lo, hi) = slider.range();
        let next = (cur + delta).clamp(lo, hi);
        if next == cur {
            return;
        }
        self.active_mut().push_undo();
        self.active_mut().settings.set_basic(slider, next);
        self.active_mut().preset_label = String::from("Custom");
        self.redevelop_active();
        self.status = format!("{} -> {}", slider.label(), format_basic_value(slider, next));
    }

    pub fn set_basic_exact(&mut self, slider: BasicSlider, val: i16) {
        let (lo, hi) = slider.range();
        let clamped = val.clamp(lo, hi);
        if clamped == self.active().settings.get_basic(slider) {
            return;
        }
        self.active_mut().push_undo();
        self.active_mut().settings.set_basic(slider, clamped);
        self.active_mut().preset_label = String::from("Custom");
        self.redevelop_active();
        self.status = format!("{} -> {}", slider.label(), format_basic_value(slider, clamped));
    }

    pub fn step_curve(&mut self, pt: CurvePoint, delta: i16) {
        let cur = self.active().settings.get_curve(pt);
        self.set_curve_exact(pt, cur + delta);
    }

    pub fn set_curve_exact(&mut self, pt: CurvePoint, val: i16) {
        let cur = self.active().settings.get_curve(pt);
        let next = val.clamp(-50, 50);
        if next == cur {
            return;
        }
        self.active_mut().push_undo();
        self.active_mut().settings.set_curve(pt, next);
        self.active_mut().preset_label = String::from("Custom");
        self.redevelop_active();
        self.status = format!("{} -> {:+}", pt.label(), next);
    }

    pub fn step_hsl_hue(&mut self, delta: i16) {
        let idx = self.active_hsl_band.index();
        let cur = self.active().settings.hsl_hue[idx];
        self.set_hsl_hue_exact(cur + delta);
    }

    pub fn set_hsl_hue_exact(&mut self, val: i16) {
        let idx = self.active_hsl_band.index();
        let cur = self.active().settings.hsl_hue[idx];
        let next = val.clamp(-60, 60);
        if next == cur {
            return;
        }
        self.active_mut().push_undo();
        self.active_mut().settings.hsl_hue[idx] = next;
        self.active_mut().preset_label = String::from("Custom");
        self.redevelop_active();
        self.status = format!("HSL {} Hue -> {:+} deg", self.active_hsl_band.label(), next);
    }

    pub fn step_hsl_sat(&mut self, delta: i16) {
        let idx = self.active_hsl_band.index();
        let cur = self.active().settings.hsl_sat[idx];
        self.set_hsl_sat_exact(cur + delta);
    }

    pub fn set_hsl_sat_exact(&mut self, val: i16) {
        let idx = self.active_hsl_band.index();
        let cur = self.active().settings.hsl_sat[idx];
        let next = val.clamp(-100, 100);
        if next == cur {
            return;
        }
        self.active_mut().push_undo();
        self.active_mut().settings.hsl_sat[idx] = next;
        self.active_mut().preset_label = String::from("Custom");
        self.redevelop_active();
        self.status = format!("HSL {} Sat -> {:+}", self.active_hsl_band.label(), next);
    }

    pub fn reset_curve_and_hsl(&mut self) {
        if !self.active().settings.has_curve() && !self.active().settings.has_hsl() {
            return;
        }
        self.active_mut().push_undo();
        let s = &mut self.active_mut().settings;
        s.curve_shadows = 0;
        s.curve_midtones = 0;
        s.curve_highlights = 0;
        s.hsl_hue = [0; 6];
        s.hsl_sat = [0; 6];
        self.redevelop_active();
        self.status = String::from("Reset Tone Curve & 6-channel HSL");
    }

    pub fn apply_preset(&mut self, preset: Preset) {
        let target = preset.settings();
        if self.active().settings == target && preset == Preset::Reset {
            self.status = String::from("Already at Reset defaults");
            return;
        }
        self.active_mut().push_undo();
        self.active_mut().settings = target;
        self.active_mut().preset_label = if preset == Preset::Reset {
            String::from("Original")
        } else {
            String::from(preset.label())
        };
        self.redevelop_active();
        self.status = format!("Applied preset: {}", preset.label());
    }

    pub fn undo(&mut self) -> bool {
        if self.active_mut().undo() {
            self.redevelop_active();
            self.status = format!("Undo (stack: {})", self.active().undo_stack.len());
            true
        } else {
            self.status = String::from("Nothing to undo");
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.active_mut().redo() {
            self.redevelop_active();
            self.status = format!("Redo (stack: {})", self.active().redo_stack.len());
            true
        } else {
            self.status = String::from("Nothing to redo");
            false
        }
    }

    pub fn copy_settings(&mut self) {
        self.clipboard_settings = Some(self.active().settings);
        let edits = self.active().settings.active_edit_count();
        self.status = format!(
            "Copied develop settings from '{}' ({} active edits)",
            self.active().title,
            edits
        );
    }

    pub fn paste_settings(&mut self) -> bool {
        let Some(copied) = self.clipboard_settings else {
            self.status = String::from("Clipboard empty — Copy Settings first");
            return false;
        };
        self.active_mut().push_undo();
        self.active_mut().settings = copied;
        self.active_mut().preset_label = String::from("Pasted");
        self.redevelop_active();
        self.status = format!("Pasted develop settings onto '{}'", self.active().title);
        true
    }

    pub fn toggle_split(&mut self) {
        self.split_compare = !self.split_compare;
        self.status = if self.split_compare {
            format!("Before / After Split ON ({}%)", self.split_pct)
        } else {
            String::from("Before / After Split OFF")
        };
    }

    pub fn set_split_pct(&mut self, pct: i32) {
        self.split_pct = pct.clamp(5, 95);
        self.split_compare = true;
    }

    /// Compute fitted image display rectangle inside `viewport` preserving aspect ratio.
    pub fn image_display_rect(&self, viewport: Rect) -> Rect {
        let pad_top = 28;
        let pad_bot = 14;
        let pad_x = 12;
        let avail_w = (viewport.width() - pad_x * 2).max(16);
        let avail_h = (viewport.height() - pad_top - pad_bot).max(16);
        let iw = self.developed.width.max(1) as i32;
        let ih = self.developed.height.max(1) as i32;
        let (dw, dh) = if avail_w * ih <= avail_h * iw {
            (avail_w, (avail_w * ih / iw).max(1))
        } else {
            ((avail_h * iw / ih).max(1), avail_h)
        };
        let x = viewport.left + pad_x + (avail_w - dw) / 2;
        let y = viewport.top + pad_top + (avail_h - dh) / 2;
        Rect::from_xywh(x, y, dw, dh)
    }

    // ========================================================================
    // Filesystem I/O: XMP Sidecars, /home Scanning & Import, PNG/BMP/PPM/PDF
    // ========================================================================

    pub fn save_active_xmp(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let xml = write_xmp(self.active());
        let stem = self.active().stem.clone();
        let appdata_path = format!("{}/{}.xmp", APPDATA_DIR, stem);
        let home_path = format!("/home/{}.xmp", stem);
        if let Err(e) = fs.write_file(&appdata_path, xml.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "xmp.save", &appdata_path, &e);
            return Err(e);
        }
        let _ = fs.write_file(&home_path, xml.as_bytes());
        self.active_mut().xmp_synced = true;
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "xmp.save",
            &appdata_path,
            &format!("{} B", xml.len()),
        );
        self.status = format!("Saved XMP sidecar -> {}", appdata_path);
        Ok(appdata_path)
    }

    pub fn save_all_xmp(&mut self, fs: &mut impl FsBackend) -> Result<usize, String> {
        let mut count = 0usize;
        for photo in &mut self.photos {
            let xml = write_xmp(photo);
            let path = format!("{}/{}.xmp", APPDATA_DIR, photo.stem);
            if let Err(e) = fs.write_file(&path, xml.as_bytes()) {
                self.sem_log.log_error(now_ms(), 0, "xmp.save_all", &path, &e);
                return Err(e);
            }
            photo.xmp_synced = true;
            count += 1;
        }
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "xmp.save_all",
            APPDATA_DIR,
            &format!("{} sidecars", count),
        );
        self.status = format!("Saved {} XMP sidecars to {}", count, APPDATA_DIR);
        Ok(count)
    }

    pub fn load_active_xmp(&mut self, fs: &impl FsBackend) -> Result<String, String> {
        let stem = self.active().stem.clone();
        let appdata_path = format!("{}/{}.xmp", APPDATA_DIR, stem);
        let home_path = format!("/home/{}.xmp", stem);
        let (path, raw) = match fs.read_file(&appdata_path, 512 * 1024) {
            Ok(b) => (appdata_path, b),
            Err(_) => match fs.read_file(&home_path, 512 * 1024) {
                Ok(b) => (home_path, b),
                Err(e) => {
                    self.sem_log.log_error(now_ms(), 0, "xmp.load", &appdata_path, &e);
                    return Err(e);
                }
            },
        };
        let text = match core::str::from_utf8(&raw) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 XMP");
                self.sem_log.log_error(now_ms(), 0, "xmp.load", &path, &err);
                return Err(err);
            }
        };
        if let Err(e) = self.apply_xmp_text(text, &path) {
            self.sem_log.log_error(now_ms(), 0, "xmp.load", &path, &e);
            return Err(e);
        }
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "xmp.load",
            &path,
            &format!("{} B", raw.len()),
        );
        Ok(path)
    }

    pub fn load_xmp_from_path(&mut self, path: &str, fs: &impl FsBackend) -> Result<(), String> {
        let raw = match fs.read_file(path, 512 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "xmp.load", path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&raw) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 XMP");
                self.sem_log.log_error(now_ms(), 0, "xmp.load", path, &err);
                return Err(err);
            }
        };
        if let Err(e) = self.apply_xmp_text(text, path) {
            self.sem_log.log_error(now_ms(), 0, "xmp.load", path, &e);
            return Err(e);
        }
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "xmp.load",
            path,
            &format!("{} B", raw.len()),
        );
        Ok(())
    }

    fn apply_xmp_text(&mut self, text: &str, source: &str) -> Result<(), String> {
        let sidecar = read_xmp(text)?;
        self.active_mut().push_undo();
        self.active_mut().settings = sidecar.settings;
        self.active_mut().rating = sidecar.rating;
        self.active_mut().flag = sidecar.flag;
        self.active_mut().color_label = sidecar.color_label;
        if let Some(p) = sidecar.preset_label {
            self.active_mut().preset_label = p;
        }
        self.active_mut().xmp_synced = true;
        self.redevelop_active();
        self.status = format!("Loaded XMP sidecar <- {}", source);
        Ok(())
    }

    pub fn export_png(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = format!("/home/{}_developed.png", self.active().stem);
        let bytes = encode_png(&self.developed);
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(now_ms(), 0, "export.png", &path, &e);
            return Err(e);
        }
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.png",
            &path,
            &format!("{} B", bytes.len()),
        );
        self.status = format!("Exported PNG -> {} ({} B)", path, bytes.len());
        Ok(path)
    }

    pub fn export_bmp(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = format!("/home/{}_developed.bmp", self.active().stem);
        let bytes = encode_bmp(&self.developed);
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(now_ms(), 0, "export.bmp", &path, &e);
            return Err(e);
        }
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.bmp",
            &path,
            &format!("{} B", bytes.len()),
        );
        self.status = format!("Exported BMP -> {} ({} B)", path, bytes.len());
        Ok(path)
    }

    pub fn export_ppm(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = format!("/home/{}_developed.ppm", self.active().stem);
        let bytes = encode_ppm(&self.developed);
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(now_ms(), 0, "export.ppm", &path, &e);
            return Err(e);
        }
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.ppm",
            &path,
            &format!("{} B", bytes.len()),
        );
        self.status = format!("Exported PPM -> {} ({} B)", path, bytes.len());
        Ok(path)
    }

    /// Build a multi-photo PDF 1.4 Contact Sheet (2x3 developed thumbnails per A4 page + ratings & EXIF).
    pub fn build_contact_sheet_pdf(&self) -> Vec<u8> {
        let indices = self.filtered_indices();
        let list: Vec<usize> = if indices.is_empty() {
            (0..self.photos.len()).collect()
        } else {
            indices
        };

        let mut doc = PdfDoc::new("LightStudio Pro Contact Sheet");
        let per_page = 6usize;
        let total_pages = (list.len() + per_page - 1).max(1) / per_page;

        for page_idx in 0..total_pages {
            let mut page = PdfPage::a4(); // 595 x 842 pt
            // Dark studio header bar
            page.fill_rect(0, 0, 595, 68, PdfColor::rgb(18, 25, 42));
            page.fill_rect(0, 68, 595, 3, PdfColor::rgb(56, 189, 248));
            page.draw_text(
                32,
                34,
                18,
                PdfFont::HelveticaBold,
                PdfColor::rgb(241, 246, 252),
                "LightStudio Pro - Contact Sheet",
            );
            let sub = format!(
                "Filter: {}  |  Photos: {}  |  Page {}/{}",
                self.filter.label(),
                list.len(),
                page_idx + 1,
                total_pages
            );
            page.draw_text(32, 54, 10, PdfFont::Helvetica, PdfColor::rgb(148, 168, 196), &sub);

            let start = page_idx * per_page;
            let end = (start + per_page).min(list.len());
            for (slot, &photo_idx) in list[start..end].iter().enumerate() {
                let photo = &self.photos[photo_idx];
                let dev = if photo_idx == self.active_idx {
                    self.developed.clone()
                } else {
                    photo.develop()
                };
                let thumb = resize_fit(&dev, 240, 162);

                let col = (slot % 2) as i32;
                let row = (slot / 2) as i32;
                let cell_x = 32 + col * 272;
                let cell_y = 92 + row * 238;
                let cell_w = 258;
                let cell_h = 224;

                // Card frame
                page.fill_rect(cell_x, cell_y, cell_w, cell_h, PdfColor::rgb(248, 250, 252));
                page.stroke_rect(cell_x, cell_y, cell_w, cell_h, PdfColor::rgb(203, 213, 225), 10);

                // Dark matte well for photo thumbnail
                let well_x = cell_x + 9;
                let well_y = cell_y + 9;
                let well_w = 240;
                let well_h = 152;
                page.fill_rect(well_x, well_y, well_w, well_h, PdfColor::rgb(15, 23, 42));

                // Fit image inside well preserving aspect ratio
                let iw = thumb.width.max(1) as i32;
                let ih = thumb.height.max(1) as i32;
                let (dw, dh) = if well_w * ih <= well_h * iw {
                    (well_w, (well_w * ih / iw).max(1))
                } else {
                    ((well_h * iw / ih).max(1), well_h)
                };
                let ix = well_x + (well_w - dw) / 2;
                let iy = well_y + (well_h - dh) / 2;
                page.draw_image(ix, iy, dw, dh, &thumb);

                // Color label accent stripe if assigned
                if let Some((r, g, b)) = photo.color_label.rgb() {
                    page.fill_rect(cell_x + 9, cell_y + 163, 240, 4, PdfColor::rgb(r, g, b));
                }

                // Title + Rating + Flag
                let stars = stars_ascii(photo.rating);
                let title_line = format!(
                    "{}. {}  [{}]  {}",
                    photo_idx + 1,
                    photo.title,
                    photo.flag.badge(),
                    stars
                );
                page.draw_text(
                    cell_x + 10,
                    cell_y + 180,
                    10,
                    PdfFont::HelveticaBold,
                    PdfColor::rgb(15, 23, 42),
                    &title_line,
                );
                let exif_line = format!(
                    "{} | {} | {}x{}",
                    photo.exif.camera, photo.exif.exposure_line, photo.original.width, photo.original.height
                );
                page.draw_text(
                    cell_x + 10,
                    cell_y + 195,
                    8,
                    PdfFont::Helvetica,
                    PdfColor::rgb(71, 85, 105),
                    &exif_line,
                );
                let dev_line = format!(
                    "EV {} {}K C{:+} S{:+} [{}]",
                    fmt_ev_hundredths(photo.settings.exposure),
                    photo.settings.kelvin(),
                    photo.settings.contrast,
                    photo.settings.saturation,
                    photo.preset_label
                );
                page.draw_text(
                    cell_x + 10,
                    cell_y + 210,
                    7,
                    PdfFont::Courier,
                    PdfColor::rgb(30, 64, 175),
                    &dev_line,
                );
            }

            // Footer
            page.draw_line(32, 812, 563, 812, PdfColor::rgb(203, 213, 225), 8);
            page.draw_text(
                32,
                828,
                8,
                PdfFont::Helvetica,
                PdfColor::rgb(100, 116, 139),
                "Generated by FreeModOS LightStudio Pro (PDF 1.4 FlateDecode)",
            );
            doc.add_page(page);
        }

        doc.finish()
    }

    pub fn export_contact_sheet_pdf(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = String::from("/home/lightstudio_contact_sheet.pdf");
        let bytes = self.build_contact_sheet_pdf();
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(now_ms(), 0, "export.pdf", &path, &e);
            return Err(e);
        }
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.pdf",
            &path,
            &format!("{} B", bytes.len()),
        );
        self.status = format!("Exported PDF Contact Sheet -> {} ({} B)", path, bytes.len());
        Ok(path)
    }

    /// Scan `/home`, `/home/Pictures`, and `/home/.appdata/lightstudio` for images & XMP files.
    pub fn scan_home_files(&mut self, fs: &impl FsBackend) {
        let mut found = Vec::new();
        for dir in ["/home", "/home/Pictures", APPDATA_DIR] {
            if let Ok(entries) = fs.list_dir(dir) {
                for ent in entries {
                    if ent.is_dir {
                        continue;
                    }
                    let Some(badge) = classify_media_badge(&ent.name) else {
                        continue;
                    };
                    let path = format!("{}/{}", dir, ent.name);
                    if found.iter().any(|e: &HomeFileEntry| e.path == path) {
                        continue;
                    }
                    found.push(HomeFileEntry {
                        name: ent.name,
                        path,
                        size: ent.size,
                        badge,
                    });
                }
            }
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        self.home_files = found;
        self.file_scroll = 0;
    }

    /// Scan `/home` and `/home/Pictures`, importing any `.png`/`.jpg`/`.bmp`/`.ppm` images into the catalog.
    pub fn scan_and_import_home(&mut self, fs: &impl FsBackend) -> usize {
        self.scan_home_files(fs);
        let paths: Vec<(String, String, &'static str)> = self
            .home_files
            .iter()
            .filter(|f| f.badge != "XMP")
            .map(|f| (f.path.clone(), f.name.clone(), f.badge))
            .collect();
        let mut imported = 0usize;
        for (path, name, _badge) in paths {
            if self.photos.len() >= MAX_CATALOG_PHOTOS {
                break;
            }
            if self.photos.iter().any(|p| p.source_path.as_deref() == Some(path.as_str())) {
                continue;
            }
            if self.import_image_path(&path, &name, fs).is_ok() {
                imported += 1;
            }
        }
        if imported > 0 {
            let last = self.photos.len() - 1;
            self.select_photo(last);
            self.status = format!("Imported {} photo(s) from /home ({} total)", imported, self.photos.len());
        } else {
            self.status = format!("Scanned /home: {} media/XMP files listed", self.home_files.len());
        }
        imported
    }

    /// Import a single image file into the catalog (downscaling > 480px for smooth bare-metal speed)
    /// and auto-load a matching `.xmp` sidecar if present.
    pub fn import_image_path(
        &mut self,
        path: &str,
        filename: &str,
        fs: &impl FsBackend,
    ) -> Result<usize, String> {
        if let Some(existing) = self.photos.iter().position(|p| p.source_path.as_deref() == Some(path)) {
            self.select_photo(existing);
            return Ok(existing);
        }
        if self.photos.len() >= MAX_CATALOG_PHOTOS {
            return Err(String::from("Catalog full (24 photos max)"));
        }
        let raw = fs.read_file(path, 8 * 1024 * 1024)?;
        let decoded = decode_image(&raw)?;
        let orig_dim = format!("{}x{} Import", decoded.width, decoded.height);
        let plate = resize_fit(&decoded, 480, 360);
        let stem = stem_from_filename(filename);
        let title = title_from_stem(&stem);
        let id = self.next_photo_id;
        self.next_photo_id += 1;
        let mut item = PhotoItem::new(
            id,
            &title,
            &stem,
            Some(String::from(path)),
            ExifInfo::new("Imported File", filename, &orig_dim),
            0,
            Flag::Unflagged,
            ColorLabel::None,
            plate,
        );

        // Auto-apply sidecar if sibling .xmp or appdata .xmp exists
        let sibling_xmp = replace_ext(path, "xmp");
        let appdata_xmp = format!("{}/{}.xmp", APPDATA_DIR, stem);
        let xmp_bytes = fs
            .read_file(&sibling_xmp, 512 * 1024)
            .or_else(|_| fs.read_file(&appdata_xmp, 512 * 1024));
        if let Ok(bytes) = xmp_bytes {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                if let Ok(sc) = read_xmp(text) {
                    item.settings = sc.settings;
                    item.rating = sc.rating;
                    item.flag = sc.flag;
                    item.color_label = sc.color_label;
                    item.xmp_synced = true;
                    let dev = item.develop();
                    item.refresh_thumbnail(&dev);
                }
            }
        }

        self.photos.push(item);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "photo.import",
            path,
            &format!("{}x{}", decoded.width, decoded.height),
        );
        Ok(self.photos.len() - 1)
    }

    pub fn open_home_entry(&mut self, slot: usize, fs: &impl FsBackend) {
        let idx = self.file_scroll + slot;
        let Some(entry) = self.home_files.get(idx).cloned() else {
            return;
        };
        if entry.badge == "XMP" {
            if let Err(e) = self.load_xmp_from_path(&entry.path, fs) {
                self.status = format!("Load XMP failed: {}", e);
            }
        } else {
            match self.import_image_path(&entry.path, &entry.name, fs) {
                Ok(new_idx) => {
                    self.select_photo(new_idx);
                    self.status = format!("Opened '{}' ({})", self.active().title, entry.badge);
                }
                Err(e) => self.status = format!("Import failed: {}", e),
            }
        }
    }

    /// Execute direct semantic viewport commands (`SetValue` on `NID_VIEWPORT`), e.g.:
    /// `split=50`, `temp=25`, `exposure=75`, `preset=golden`, `rate=5`, `flag=pick`, `select=2`.
    pub fn execute_viewport_command(&mut self, cmd: &str) -> bool {
        let mut applied = false;
        for part in cmd.split(|c| c == ';' || c == ',') {
            let trimmed = part.trim();
            let Some((k, v)) = trimmed.split_once('=') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "split" => {
                    if val.eq_ignore_ascii_case("off") {
                        self.split_compare = false;
                        applied = true;
                    } else if let Ok(p) = val.parse::<i32>() {
                        self.set_split_pct(p);
                        applied = true;
                    }
                }
                "temp" | "temperature" => {
                    if let Ok(n) = val.parse::<i16>() {
                        self.set_basic_exact(BasicSlider::Temperature, n);
                        applied = true;
                    }
                }
                "tint" => {
                    if let Ok(n) = val.parse::<i16>() {
                        self.set_basic_exact(BasicSlider::Tint, n);
                        applied = true;
                    }
                }
                "exposure" | "ev" => {
                    if let Ok(n) = val.parse::<i16>() {
                        self.set_basic_exact(BasicSlider::Exposure, n);
                        applied = true;
                    }
                }
                "contrast" => {
                    if let Ok(n) = val.parse::<i16>() {
                        self.set_basic_exact(BasicSlider::Contrast, n);
                        applied = true;
                    }
                }
                "saturation" | "sat" => {
                    if let Ok(n) = val.parse::<i16>() {
                        self.set_basic_exact(BasicSlider::Saturation, n);
                        applied = true;
                    }
                }
                "vibrance" => {
                    if let Ok(n) = val.parse::<i16>() {
                        self.set_basic_exact(BasicSlider::Vibrance, n);
                        applied = true;
                    }
                }
                "clarity" => {
                    if let Ok(n) = val.parse::<i16>() {
                        self.set_basic_exact(BasicSlider::Clarity, n);
                        applied = true;
                    }
                }
                "vignette" => {
                    if let Ok(n) = val.parse::<i16>() {
                        self.set_basic_exact(BasicSlider::Vignette, n);
                        applied = true;
                    }
                }
                "rate" | "rating" => {
                    if let Ok(r) = val.parse::<u8>() {
                        self.set_rating(r);
                        applied = true;
                    }
                }
                "flag" => match val.to_ascii_lowercase().as_str() {
                    "pick" | "picked" => { self.set_flag(Flag::Picked); applied = true; }
                    "reject" | "rejected" => { self.set_flag(Flag::Rejected); applied = true; }
                    "unflag" | "none" => { self.set_flag(Flag::Unflagged); applied = true; }
                    _ => {}
                },
                "preset" => {
                    let low = val.to_ascii_lowercase();
                    let p = match low.as_str() {
                        "natural" => Some(Preset::Natural),
                        "vivid" | "vivid_landscape" => Some(Preset::VividLandscape),
                        "cinematic" | "matte" => Some(Preset::CinematicMatte),
                        "golden" | "golden_hour" => Some(Preset::GoldenHour),
                        "bw" | "mono" => Some(Preset::BwHighContrast),
                        "film" | "fade" => Some(Preset::FilmFade),
                        "reset" => Some(Preset::Reset),
                        _ => None,
                    };
                    if let Some(pr) = p {
                        self.apply_preset(pr);
                        applied = true;
                    }
                }
                "select" | "photo" => {
                    if let Ok(idx) = val.parse::<usize>() {
                        if idx < self.photos.len() {
                            self.select_photo(idx);
                            applied = true;
                        }
                    }
                }
                _ => {}
            }
        }
        applied
    }
}

pub fn format_basic_value(slider: BasicSlider, v: i16) -> String {
    match slider {
        BasicSlider::Temperature => format!("{}K", 5500 + (v as i32) * 25),
        BasicSlider::Exposure => fmt_ev_hundredths(v),
        _ => {
            if v > 0 {
                format!("+{}", v)
            } else {
                format!("{}", v)
            }
        }
    }
}

pub fn stars_ascii(rating: u8) -> String {
    let r = rating.min(5) as usize;
    let mut s = String::with_capacity(5);
    for i in 0..5 {
        s.push(if i < r { '*' } else { '.' });
    }
    s
}

fn classify_media_badge(name: &str) -> Option<&'static str> {
    let low = name.to_ascii_lowercase();
    if low.ends_with(".png") {
        Some("PNG")
    } else if low.ends_with(".jpg") || low.ends_with(".jpeg") {
        Some("JPG")
    } else if low.ends_with(".bmp") {
        Some("BMP")
    } else if low.ends_with(".ppm") {
        Some("PPM")
    } else if low.ends_with(".xmp") {
        Some("XMP")
    } else {
        None
    }
}

fn stem_from_filename(name: &str) -> String {
    let base = match name.rfind('.') {
        Some(idx) if idx > 0 => &name[..idx],
        _ => name,
    };
    let mut out = String::new();
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch.to_ascii_lowercase());
        } else if ch == ' ' {
            out.push('_');
        }
    }
    if out.is_empty() {
        String::from("photo")
    } else {
        out
    }
}

fn title_from_stem(stem: &str) -> String {
    let mut out = String::new();
    let mut cap = true;
    for ch in stem.chars() {
        if ch == '_' || ch == '-' {
            out.push(' ');
            cap = true;
        } else if cap {
            out.push(ch.to_ascii_uppercase());
            cap = false;
        } else {
            out.push(ch);
        }
    }
    if out.is_empty() { String::from("Photo") } else { out }
}

fn replace_ext(path: &str, new_ext: &str) -> String {
    match path.rfind('.') {
        Some(idx) => format!("{}.{}", &path[..idx], new_ext),
        None => format!("{}.{}", path, new_ext),
    }
}

/// Pure hit-testing against `Layout` and current `AppState` tab.
pub fn hit_test(l: &Layout, state: &AppState, x: i32, y: i32) -> Option<Hit> {
    // Row 1: Main Toolbar
    if l.btn_open_home.contains_point(x, y) { return Some(Hit::OpenHome); }
    if l.btn_save_xmp.contains_point(x, y) { return Some(Hit::SaveXmp); }
    if l.btn_load_xmp.contains_point(x, y) { return Some(Hit::LoadXmp); }
    if l.btn_exp_png.contains_point(x, y) { return Some(Hit::ExportPng); }
    if l.btn_exp_bmp.contains_point(x, y) { return Some(Hit::ExportBmp); }
    if l.btn_exp_ppm.contains_point(x, y) { return Some(Hit::ExportPpm); }
    if l.btn_exp_pdf.contains_point(x, y) { return Some(Hit::ExportPdf); }
    if l.btn_undo.contains_point(x, y) { return Some(Hit::Undo); }
    if l.btn_redo.contains_point(x, y) { return Some(Hit::Redo); }
    if l.btn_copy_set.contains_point(x, y) { return Some(Hit::CopySettings); }
    if l.btn_paste_set.contains_point(x, y) { return Some(Hit::PasteSettings); }
    if l.btn_split.contains_point(x, y) { return Some(Hit::ToggleSplit); }

    // Row 2: Filter / Rating / Flag / Label / Reset
    if l.btn_filter_all.contains_point(x, y) { return Some(Hit::Filter(CatalogFilter::All)); }
    if l.btn_filter_picked.contains_point(x, y) { return Some(Hit::Filter(CatalogFilter::Picked)); }
    if l.btn_filter_rated.contains_point(x, y) { return Some(Hit::Filter(CatalogFilter::Rated3Plus)); }
    for (i, r) in l.btn_stars.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(Hit::Rate(i as u8));
        }
    }
    if l.btn_flag_pick.contains_point(x, y) { return Some(Hit::Flag(Flag::Picked)); }
    if l.btn_flag_reject.contains_point(x, y) { return Some(Hit::Flag(Flag::Rejected)); }
    if l.btn_flag_unflag.contains_point(x, y) { return Some(Hit::Flag(Flag::Unflagged)); }
    if l.btn_color_label.contains_point(x, y) { return Some(Hit::CycleColorLabel); }
    if l.btn_reset_dev.contains_point(x, y) { return Some(Hit::ResetDevelop); }

    // Left Presets Rail
    for &(preset, rect) in &l.preset_btns {
        if rect.contains_point(x, y) {
            return Some(Hit::Preset(preset));
        }
    }

    // Center Viewport
    if l.viewport.contains_point(x, y) {
        return Some(Hit::Viewport);
    }

    // Right Inspector Tabs
    if l.tab_basic.contains_point(x, y) { return Some(Hit::TabBasic); }
    if l.tab_curve_hsl.contains_point(x, y) { return Some(Hit::TabCurveHsl); }
    if l.tab_files.contains_point(x, y) { return Some(Hit::TabFilesXmp); }

    // Active Tab Controls
    match state.inspector_tab {
        InspectorTab::Basic => {
            for &(slider, _row, bar, minus, plus) in &l.basic_rows {
                if minus.contains_point(x, y) { return Some(Hit::BasicDec(slider)); }
                if plus.contains_point(x, y) { return Some(Hit::BasicInc(slider)); }
                if bar.contains_point(x, y) { return Some(Hit::BasicBar(slider)); }
            }
        }
        InspectorTab::CurveHsl => {
            for &(pt, _row, minus, plus) in &l.curve_rows {
                if minus.contains_point(x, y) { return Some(Hit::CurveDec(pt)); }
                if plus.contains_point(x, y) { return Some(Hit::CurveInc(pt)); }
            }
            for &(band, rect) in &l.hsl_band_btns {
                if rect.contains_point(x, y) { return Some(Hit::HslBand(band)); }
            }
            if l.hsl_hue_row.1.contains_point(x, y) { return Some(Hit::HslHueDec); }
            if l.hsl_hue_row.2.contains_point(x, y) { return Some(Hit::HslHueInc); }
            if l.hsl_sat_row.1.contains_point(x, y) { return Some(Hit::HslSatDec); }
            if l.hsl_sat_row.2.contains_point(x, y) { return Some(Hit::HslSatInc); }
            if l.btn_reset_curve_hsl.contains_point(x, y) { return Some(Hit::ResetCurveHsl); }
        }
        InspectorTab::FilesXmp => {
            if l.btn_scan_home.contains_point(x, y) { return Some(Hit::ScanHome); }
            if l.btn_save_all_xmp.contains_point(x, y) { return Some(Hit::SaveAllXmp); }
            for (slot, rect) in l.file_rows.iter().enumerate() {
                if rect.contains_point(x, y) && state.file_scroll + slot < state.home_files.len() {
                    return Some(Hit::FileRow(slot));
                }
            }
        }
    }

    // Bottom Filmstrip
    if l.btn_film_prev.contains_point(x, y) { return Some(Hit::FilmPrev); }
    if l.btn_film_next.contains_point(x, y) { return Some(Hit::FilmNext); }
    for (slot, rect) in l.film_slots.iter().enumerate() {
        if rect.contains_point(x, y) && state.filmstrip_photo_index(slot).is_some() {
            return Some(Hit::FilmSlot(slot));
        }
    }

    None
}
