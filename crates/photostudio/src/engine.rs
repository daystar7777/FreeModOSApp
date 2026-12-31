//! Pure-Rust layout geometry, hit-testing, state management, and `FsBackend` file I/O
//! for PhotoStudio Pro. Compiles identically on host (`cargo test`) and FreeModOS (`no_std`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::SemanticLogger;
use gui_core::Rect;
use studio_io::{
    decode_image, encode_bmp, encode_png, FsBackend, PdfColor, PdfDoc, PdfFont, PdfPage, RgbaImage,
};

use crate::canvas::{
    pack_argb, unpack_argb, BlendMode, Document, FilterKind, Histogram, Layer, SelectionRect, Tool,
    DEFAULT_CANVAS_H, DEFAULT_CANVAS_W, MAX_CANVAS_DIM,
};
use crate::psd::{read_psd, write_psd};

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const LAYERS_VISIBLE: usize = 6;
pub const FILES_VISIBLE: usize = 7;

pub const SWATCH_COLORS: [u32; 12] = [
    pack_argb(255, 255, 255, 255), // White
    pack_argb(18, 22, 32, 255),    // Ink Black
    pack_argb(239, 68, 68, 255),   // Crimson
    pack_argb(251, 146, 60, 255),  // Coral Orange
    pack_argb(250, 204, 21, 255),  // Amber Gold
    pack_argb(52, 211, 153, 255),  // Emerald
    pack_argb(34, 211, 238, 255),  // Cyan
    pack_argb(56, 189, 248, 255),  // Sky Blue
    pack_argb(59, 130, 246, 255),  // Cobalt
    pack_argb(167, 139, 250, 255), // Violet
    pack_argb(244, 114, 182, 255), // Magenta Rose
    pack_argb(148, 163, 184, 255), // Slate Gray
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Layers,
    AdjustFiles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Canvas,
    Filename,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdjField {
    Brightness,
    Contrast,
    Saturation,
    Hue,
    Gamma,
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
    // Top Toolbar Row 1
    NewDoc,
    OpenHome,
    SavePsd,
    ExportPng,
    ExportPdf,
    Undo,
    Redo,
    ZoomOut,
    ZoomFit,
    ZoomIn,
    CropSel,
    ClearSel,
    // Filter Strip Row 2
    Filter(FilterKind),
    Flatten,
    ResetDemo,
    // Left Tool Palette
    Tool(Tool),
    ShapeFillToggle,
    BrushMinus,
    BrushPlus,
    HardnessToggle,
    SwapColors,
    Swatch(usize),
    // Center Viewport
    Canvas,
    // Right Inspector Tabs & Filename
    TabLayers,
    TabAdjustFiles,
    FilenameBox,
    // Layers Tab
    BlendCycle,
    OpacityMinus,
    OpacityPlus,
    MaskToggle,
    MaskClear,
    LockToggle,
    LayerEye(usize),  // slot 0..LAYERS_VISIBLE
    LayerRow(usize),  // slot 0..LAYERS_VISIBLE
    LayerAdd,
    LayerDup,
    LayerMerge,
    LayerUp,
    LayerDown,
    LayerDel,
    // Adjust & Files Tab
    AdjReset,
    AdjDec(AdjField),
    AdjInc(AdjField),
    RefreshFiles,
    ExportBmp,
    FileRow(usize), // slot 0..FILES_VISIBLE
}

#[derive(Debug, Clone)]
pub struct Layout {
    // Titlebar Command Controller Band (`NID_APP_CTL = 1`)
    pub app_ctl: Rect,

    // Row 1: Main Toolbar
    pub toolbar: Rect,
    pub btn_new: Rect,
    pub btn_open: Rect,
    pub btn_save_psd: Rect,
    pub btn_exp_png: Rect,
    pub btn_exp_pdf: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,
    pub btn_zoom_out: Rect,
    pub btn_zoom_fit: Rect,
    pub btn_zoom_in: Rect,
    pub btn_crop: Rect,
    pub btn_clear_sel: Rect,
    pub info_pill: Rect,

    // Row 2: Filter Quick Strip
    pub filter_bar: Rect,
    pub filter_btns: [(FilterKind, Rect); 12],
    pub btn_flatten: Rect,
    pub btn_demo: Rect,

    // Left Tool Palette
    pub tool_panel: Rect,
    pub tool_btns: [(Tool, Rect); 9],
    pub btn_shape_fill: Rect,
    pub btn_brush_minus: Rect,
    pub btn_brush_plus: Rect,
    pub btn_hardness: Rect,
    pub btn_swap_colors: Rect,
    pub swatches: [Rect; 12],

    // Center Viewport
    pub canvas: Rect,
    pub hist_pill: Rect,

    // Right Inspector Sidebar
    pub sidebar: Rect,
    pub tab_layers: Rect,
    pub tab_adjust: Rect,
    pub filename_box: Rect,

    // Layers Tab Controls
    pub btn_blend: Rect,
    pub btn_opacity_minus: Rect,
    pub btn_opacity_plus: Rect,
    pub btn_mask_toggle: Rect,
    pub btn_mask_clear: Rect,
    pub btn_lock: Rect,
    pub layer_list_rect: Rect,
    pub layer_rows: [Rect; LAYERS_VISIBLE],
    pub layer_eyes: [Rect; LAYERS_VISIBLE],
    pub btn_layer_add: Rect,
    pub btn_layer_dup: Rect,
    pub btn_layer_merge: Rect,
    pub btn_layer_up: Rect,
    pub btn_layer_down: Rect,
    pub btn_layer_del: Rect,

    // Adjust & Files Tab Controls
    pub btn_adj_reset: Rect,
    pub adj_rows: [(AdjField, Rect, Rect, Rect); 5], // (field, row, minus, plus)
    pub btn_refresh_files: Rect,
    pub btn_exp_bmp: Rect,
    pub file_list_rect: Rect,
    pub file_rows: [Rect; FILES_VISIBLE],

    // Bottom Status Bar
    pub status_bar: Rect,
}

pub fn layout() -> Layout {
    let app_ctl = Rect::from_xywh(8, 4, WIN_W - 80, 24);

    // Row 1: Main Toolbar (y = 36..68)
    let toolbar = Rect::new(8, 36, 892, 68);
    let y1 = 40;
    let h1 = 24;
    let btn_new = Rect::from_xywh(12, y1, 44, h1);
    let btn_open = Rect::from_xywh(60, y1, 52, h1);
    let btn_save_psd = Rect::from_xywh(116, y1, 74, h1);
    let btn_exp_png = Rect::from_xywh(194, y1, 68, h1);
    let btn_exp_pdf = Rect::from_xywh(266, y1, 66, h1);
    let btn_undo = Rect::from_xywh(342, y1, 50, h1);
    let btn_redo = Rect::from_xywh(396, y1, 50, h1);
    let btn_zoom_out = Rect::from_xywh(456, y1, 52, h1);
    let btn_zoom_fit = Rect::from_xywh(512, y1, 36, h1);
    let btn_zoom_in = Rect::from_xywh(552, y1, 52, h1);
    let btn_crop = Rect::from_xywh(614, y1, 48, h1);
    let btn_clear_sel = Rect::from_xywh(666, y1, 56, h1);
    let info_pill = Rect::new(730, y1, 888, y1 + h1);

    // Row 2: Filter Quick Strip (y = 72..100)
    let filter_bar = Rect::new(8, 72, 892, 100);
    let y2 = 75;
    let h2 = 22;
    let filter_specs: [(FilterKind, i32); 12] = [
        (FilterKind::GaussianBlur3, 46),
        (FilterKind::GaussianBlur5, 50),
        (FilterKind::Sharpen, 62),
        (FilterKind::Emboss, 58),
        (FilterKind::EdgeDetect, 52),
        (FilterKind::AutoLevels, 60),
        (FilterKind::Grayscale, 46),
        (FilterKind::Sepia, 48),
        (FilterKind::Invert, 50),
        (FilterKind::FlipH, 46),
        (FilterKind::FlipV, 46),
        (FilterKind::Rotate90Cw, 50),
    ];
    let mut fx = 66;
    let mut filter_btns = [(FilterKind::GaussianBlur3, Rect::EMPTY); 12];
    for (i, &(kind, w)) in filter_specs.iter().enumerate() {
        filter_btns[i] = (kind, Rect::from_xywh(fx, y2, w, h2));
        fx += w + 4;
    }
    let btn_flatten = Rect::from_xywh(fx + 4, y2, 60, h2);
    let btn_demo = Rect::from_xywh(fx + 68, y2, 48, h2);

    // Left Tool Palette (x = 8..126, y = 104..566)
    let tool_panel = Rect::new(8, 104, 126, 566);
    let mut tool_btns = [(Tool::Brush, Rect::EMPTY); 9];
    for (i, &tool) in Tool::ALL.iter().enumerate() {
        let col = (i % 2) as i32;
        let row = (i / 2) as i32;
        let tx = 14 + col * 54;
        let ty = 126 + row * 30;
        tool_btns[i] = (tool, Rect::from_xywh(tx, ty, 51, 26));
    }
    // Slot 9 (row 4, col 1): Filled/Outline toggle for shapes
    let btn_shape_fill = Rect::from_xywh(68, 246, 51, 26);

    // Brush size & hardness
    let btn_brush_minus = Rect::from_xywh(14, 300, 36, 22);
    let btn_brush_plus = Rect::from_xywh(54, 300, 36, 22);
    let btn_hardness = Rect::from_xywh(14, 326, 105, 22);

    // Color wells + Swap button + 12 swatches (3x4)
    let btn_swap_colors = Rect::from_xywh(66, 366, 53, 24);
    let mut swatches = [Rect::EMPTY; 12];
    for i in 0..12 {
        let col = (i % 3) as i32;
        let row = (i / 3) as i32;
        swatches[i] = Rect::from_xywh(14 + col * 36, 404 + row * 28, 33, 24);
    }

    // Center Viewport (x = 132..650, y = 104..566)
    let canvas = Rect::new(132, 104, 650, 566);
    let hist_pill = Rect::from_xywh(canvas.left + 8, canvas.bottom - 50, 118, 42);

    // Right Inspector Sidebar (x = 656..892, y = 104..566)
    let sidebar = Rect::new(656, 104, 892, 566);
    let tab_layers = Rect::from_xywh(660, 108, 112, 26);
    let tab_adjust = Rect::from_xywh(776, 108, 112, 26);
    let filename_box = Rect::from_xywh(694, 534, 192, 26);

    // Layers Tab Controls (y = 140..524)
    let btn_blend = Rect::from_xywh(662, 142, 224, 24);
    let btn_opacity_minus = Rect::from_xywh(804, 170, 39, 24);
    let btn_opacity_plus = Rect::from_xywh(847, 170, 39, 24);
    let btn_mask_toggle = Rect::from_xywh(662, 198, 86, 24);
    let btn_mask_clear = Rect::from_xywh(752, 198, 72, 24);
    let btn_lock = Rect::from_xywh(828, 198, 58, 24);

    let layer_list_rect = Rect::new(662, 228, 886, 456);
    let mut layer_rows = [Rect::EMPTY; LAYERS_VISIBLE];
    let mut layer_eyes = [Rect::EMPTY; LAYERS_VISIBLE];
    for i in 0..LAYERS_VISIBLE {
        let ry = 230 + (i as i32) * 37;
        layer_rows[i] = Rect::from_xywh(664, ry, 220, 34);
        layer_eyes[i] = Rect::from_xywh(668, ry + 5, 26, 24);
    }

    let btn_layer_add = Rect::from_xywh(662, 462, 72, 26);
    let btn_layer_dup = Rect::from_xywh(738, 462, 72, 26);
    let btn_layer_merge = Rect::from_xywh(814, 462, 72, 26);
    let btn_layer_up = Rect::from_xywh(662, 492, 72, 26);
    let btn_layer_down = Rect::from_xywh(738, 492, 72, 26);
    let btn_layer_del = Rect::from_xywh(814, 492, 72, 26);

    // Adjust & Files Tab Controls (y = 140..524)
    let btn_adj_reset = Rect::from_xywh(822, 140, 64, 22);
    let fields = [
        AdjField::Brightness,
        AdjField::Contrast,
        AdjField::Saturation,
        AdjField::Hue,
        AdjField::Gamma,
    ];
    let mut adj_rows = [(AdjField::Brightness, Rect::EMPTY, Rect::EMPTY, Rect::EMPTY); 5];
    for (i, &field) in fields.iter().enumerate() {
        let ry = 166 + (i as i32) * 28;
        let row = Rect::from_xywh(662, ry, 224, 24);
        let minus = Rect::from_xywh(806, ry, 38, 24);
        let plus = Rect::from_xywh(848, ry, 38, 24);
        adj_rows[i] = (field, row, minus, plus);
    }

    let btn_refresh_files = Rect::from_xywh(774, 312, 56, 22);
    let btn_exp_bmp = Rect::from_xywh(834, 312, 52, 22);
    let file_list_rect = Rect::new(662, 338, 886, 524);
    let mut file_rows = [Rect::EMPTY; FILES_VISIBLE];
    for i in 0..FILES_VISIBLE {
        file_rows[i] = Rect::from_xywh(664, 340 + (i as i32) * 26, 220, 24);
    }

    // Bottom Status Bar (y = 570..594)
    let status_bar = Rect::new(8, 570, 892, 594);

    Layout {
        app_ctl,
        toolbar,
        btn_new,
        btn_open,
        btn_save_psd,
        btn_exp_png,
        btn_exp_pdf,
        btn_undo,
        btn_redo,
        btn_zoom_out,
        btn_zoom_fit,
        btn_zoom_in,
        btn_crop,
        btn_clear_sel,
        info_pill,
        filter_bar,
        filter_btns,
        btn_flatten,
        btn_demo,
        tool_panel,
        tool_btns,
        btn_shape_fill,
        btn_brush_minus,
        btn_brush_plus,
        btn_hardness,
        btn_swap_colors,
        swatches,
        canvas,
        hist_pill,
        sidebar,
        tab_layers,
        tab_adjust,
        filename_box,
        btn_blend,
        btn_opacity_minus,
        btn_opacity_plus,
        btn_mask_toggle,
        btn_mask_clear,
        btn_lock,
        layer_list_rect,
        layer_rows,
        layer_eyes,
        btn_layer_add,
        btn_layer_dup,
        btn_layer_merge,
        btn_layer_up,
        btn_layer_down,
        btn_layer_del,
        btn_adj_reset,
        adj_rows,
        btn_refresh_files,
        btn_exp_bmp,
        file_list_rect,
        file_rows,
        status_bar,
    }
}

pub fn hit_test(l: &Layout, state: &AppState, x: i32, y: i32) -> Option<Hit> {
    if l.btn_new.contains_point(x, y) { return Some(Hit::NewDoc); }
    if l.btn_open.contains_point(x, y) { return Some(Hit::OpenHome); }
    if l.btn_save_psd.contains_point(x, y) { return Some(Hit::SavePsd); }
    if l.btn_exp_png.contains_point(x, y) { return Some(Hit::ExportPng); }
    if l.btn_exp_pdf.contains_point(x, y) { return Some(Hit::ExportPdf); }
    if l.btn_undo.contains_point(x, y) { return Some(Hit::Undo); }
    if l.btn_redo.contains_point(x, y) { return Some(Hit::Redo); }
    if l.btn_zoom_out.contains_point(x, y) { return Some(Hit::ZoomOut); }
    if l.btn_zoom_fit.contains_point(x, y) { return Some(Hit::ZoomFit); }
    if l.btn_zoom_in.contains_point(x, y) { return Some(Hit::ZoomIn); }
    if l.btn_crop.contains_point(x, y) { return Some(Hit::CropSel); }
    if l.btn_clear_sel.contains_point(x, y) { return Some(Hit::ClearSel); }

    for &(kind, r) in &l.filter_btns {
        if r.contains_point(x, y) {
            return Some(Hit::Filter(kind));
        }
    }
    if l.btn_flatten.contains_point(x, y) { return Some(Hit::Flatten); }
    if l.btn_demo.contains_point(x, y) { return Some(Hit::ResetDemo); }

    for &(tool, r) in &l.tool_btns {
        if r.contains_point(x, y) {
            return Some(Hit::Tool(tool));
        }
    }
    if l.btn_shape_fill.contains_point(x, y) { return Some(Hit::ShapeFillToggle); }
    if l.btn_brush_minus.contains_point(x, y) { return Some(Hit::BrushMinus); }
    if l.btn_brush_plus.contains_point(x, y) { return Some(Hit::BrushPlus); }
    if l.btn_hardness.contains_point(x, y) { return Some(Hit::HardnessToggle); }
    if l.btn_swap_colors.contains_point(x, y) { return Some(Hit::SwapColors); }
    for (i, r) in l.swatches.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(Hit::Swatch(i));
        }
    }

    if l.canvas.contains_point(x, y) {
        return Some(Hit::Canvas);
    }

    if l.tab_layers.contains_point(x, y) { return Some(Hit::TabLayers); }
    if l.tab_adjust.contains_point(x, y) { return Some(Hit::TabAdjustFiles); }
    if l.filename_box.contains_point(x, y) { return Some(Hit::FilenameBox); }

    match state.inspector_tab {
        InspectorTab::Layers => {
            if l.btn_blend.contains_point(x, y) { return Some(Hit::BlendCycle); }
            if l.btn_opacity_minus.contains_point(x, y) { return Some(Hit::OpacityMinus); }
            if l.btn_opacity_plus.contains_point(x, y) { return Some(Hit::OpacityPlus); }
            if l.btn_mask_toggle.contains_point(x, y) { return Some(Hit::MaskToggle); }
            if l.btn_mask_clear.contains_point(x, y) { return Some(Hit::MaskClear); }
            if l.btn_lock.contains_point(x, y) { return Some(Hit::LockToggle); }
            for slot in 0..LAYERS_VISIBLE {
                if state.layer_index_for_slot(slot).is_some() {
                    if l.layer_eyes[slot].contains_point(x, y) {
                        return Some(Hit::LayerEye(slot));
                    }
                    if l.layer_rows[slot].contains_point(x, y) {
                        return Some(Hit::LayerRow(slot));
                    }
                }
            }
            if l.btn_layer_add.contains_point(x, y) { return Some(Hit::LayerAdd); }
            if l.btn_layer_dup.contains_point(x, y) { return Some(Hit::LayerDup); }
            if l.btn_layer_merge.contains_point(x, y) { return Some(Hit::LayerMerge); }
            if l.btn_layer_up.contains_point(x, y) { return Some(Hit::LayerUp); }
            if l.btn_layer_down.contains_point(x, y) { return Some(Hit::LayerDown); }
            if l.btn_layer_del.contains_point(x, y) { return Some(Hit::LayerDel); }
        }
        InspectorTab::AdjustFiles => {
            if l.btn_adj_reset.contains_point(x, y) { return Some(Hit::AdjReset); }
            for &(field, _, minus, plus) in &l.adj_rows {
                if minus.contains_point(x, y) { return Some(Hit::AdjDec(field)); }
                if plus.contains_point(x, y) { return Some(Hit::AdjInc(field)); }
            }
            if l.btn_refresh_files.contains_point(x, y) { return Some(Hit::RefreshFiles); }
            if l.btn_exp_bmp.contains_point(x, y) { return Some(Hit::ExportBmp); }
            for slot in 0..FILES_VISIBLE {
                if state.file_scroll + slot < state.home_files.len()
                    && l.file_rows[slot].contains_point(x, y)
                {
                    return Some(Hit::FileRow(slot));
                }
            }
        }
    }

    None
}

// ============================================================================
// Application State & Operations
// ============================================================================

pub struct AppState {
    pub doc: Document,
    pub composite: RgbaImage,
    pub histogram: Histogram,
    pub tool: Tool,
    pub brush_size: u8,
    pub brush_hard: bool,
    pub shape_filled: bool,
    pub fg_color: u32,
    pub bg_color: u32,
    pub zoom_fit: bool,
    pub zoom_pct: u16,
    pub inspector_tab: InspectorTab,
    pub focus: FocusArea,
    pub layer_scroll: usize,
    pub file_scroll: usize,
    pub filename: String,
    pub home_files: Vec<HomeFileEntry>,
    pub cursor_canvas: Option<(u32, u32, u32)>,
    pub shape_preview: Option<(Tool, i32, i32, i32, i32)>,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new() -> Self {
        let doc = Document::new_showcase();
        let composite = doc.composite();
        let histogram = Histogram::compute(&composite);
        Self {
            doc,
            composite,
            histogram,
            tool: Tool::Brush,
            brush_size: 8,
            brush_hard: false,
            shape_filled: true,
            fg_color: SWATCH_COLORS[7], // Sky Blue
            bg_color: SWATCH_COLORS[0], // White
            zoom_fit: true,
            zoom_pct: 150,
            inspector_tab: InspectorTab::Layers,
            focus: FocusArea::Canvas,
            layer_scroll: 0,
            file_scroll: 0,
            filename: String::from("artwork.psd"),
            home_files: Vec::new(),
            cursor_canvas: None,
            shape_preview: None,
            status: String::from("Ready — 4-layer showcase loaded (320x240)"),
            sem_log: SemanticLogger::new("photostudio"),
        }
    }

    pub fn recomposite(&mut self) {
        self.composite = self.doc.composite();
        self.histogram = Histogram::compute(&self.composite);
        let max_scroll = self.doc.layers.len().saturating_sub(LAYERS_VISIBLE);
        if self.layer_scroll > max_scroll {
            self.layer_scroll = max_scroll;
        }
    }

    /// Layers are displayed top-to-bottom (Photoshop convention): slot 0 = topmost visible layer.
    pub fn layer_index_for_slot(&self, slot: usize) -> Option<usize> {
        let top_offset = self.layer_scroll + slot;
        let len = self.doc.layers.len();
        if top_offset < len {
            Some(len - 1 - top_offset)
        } else {
            None
        }
    }

    pub fn ensure_active_layer_visible(&mut self) {
        let len = self.doc.layers.len();
        let pos_from_top = len.saturating_sub(1 + self.doc.active_layer);
        if pos_from_top < self.layer_scroll {
            self.layer_scroll = pos_from_top;
        } else if pos_from_top >= self.layer_scroll + LAYERS_VISIBLE {
            self.layer_scroll = pos_from_top + 1 - LAYERS_VISIBLE;
        }
    }

    pub fn effective_zoom_pct(&self, canvas: Rect) -> u16 {
        if !self.zoom_fit {
            return self.zoom_pct;
        }
        let cw = (canvas.width() - 28).max(32) as u32;
        let ch = (canvas.height() - 36).max(32) as u32;
        let dw = self.doc.width.max(1);
        let dh = self.doc.height.max(1);
        let zx = (cw * 100) / dw;
        let zy = (ch * 100) / dh;
        zx.min(zy).clamp(25, 400) as u16
    }

    pub fn image_display_rect(&self, canvas: Rect) -> Rect {
        let pct = self.effective_zoom_pct(canvas) as i32;
        let disp_w = ((self.doc.width as i32 * pct) / 100).max(16);
        let disp_h = ((self.doc.height as i32 * pct) / 100).max(16);
        let x = canvas.left + (canvas.width() - disp_w) / 2;
        let y = canvas.top + (canvas.height() - disp_h) / 2;
        Rect::from_xywh(x, y, disp_w, disp_h)
    }

    pub fn screen_to_canvas(&self, sx: i32, sy: i32, canvas: Rect) -> Option<(i32, i32)> {
        let r = self.image_display_rect(canvas);
        if !r.contains_point(sx, sy) || r.width() <= 0 || r.height() <= 0 {
            return None;
        }
        let cx = ((sx - r.left) * self.doc.width as i32) / r.width();
        let cy = ((sy - r.top) * self.doc.height as i32) / r.height();
        Some((
            cx.clamp(0, self.doc.width as i32 - 1),
            cy.clamp(0, self.doc.height as i32 - 1),
        ))
    }

    pub fn screen_to_canvas_clamped(&self, sx: i32, sy: i32, canvas: Rect) -> (i32, i32) {
        let r = self.image_display_rect(canvas);
        if r.width() <= 0 || r.height() <= 0 {
            return (0, 0);
        }
        let cx = ((sx - r.left) * self.doc.width as i32) / r.width();
        let cy = ((sy - r.top) * self.doc.height as i32) / r.height();
        (
            cx.clamp(0, self.doc.width as i32 - 1),
            cy.clamp(0, self.doc.height as i32 - 1),
        )
    }

    pub fn update_hover_cursor(&mut self, sx: i32, sy: i32, canvas: Rect) {
        if let Some((cx, cy)) = self.screen_to_canvas(sx, sy, canvas) {
            let px = self.composite.get(cx as u32, cy as u32);
            self.cursor_canvas = Some((cx as u32, cy as u32, px));
        } else {
            self.cursor_canvas = None;
        }
    }

    // ------------------------------------------------------------------------
    // Document, Tool, Layer, Adjustment & Filter Actions
    // ------------------------------------------------------------------------

    pub fn new_blank_doc(&mut self) {
        self.new_blank_doc_sized(DEFAULT_CANVAS_W, DEFAULT_CANVAS_H);
    }

    pub fn new_blank_doc_sized(&mut self, w: u32, h: u32) {
        let cw = w.clamp(16, MAX_CANVAS_DIM);
        let ch = h.clamp(16, MAX_CANVAS_DIM);
        self.doc = Document::new_blank(cw, ch, pack_argb(24, 30, 44, 255));
        self.filename = String::from("untitled.psd");
        self.zoom_fit = true;
        self.layer_scroll = 0;
        self.recomposite();
        self.status = format!("Created new {}x{} canvas", cw, ch);
    }

    pub fn set_zoom_pct(&mut self, pct: u16) {
        let next = pct.clamp(25, 400);
        self.zoom_fit = false;
        self.zoom_pct = next;
        self.status = format!("Zoom {}%", next);
    }

    pub fn set_brush_size(&mut self, sz: u8) {
        let next = sz.clamp(1, 32);
        self.brush_size = next;
        self.status = format!("Brush size: {}px", next);
    }

    pub fn set_blend_mode(&mut self, mode: BlendMode) {
        self.doc.push_undo_active_layer();
        self.doc.active_mut().blend_mode = mode;
        self.recomposite();
        self.status = format!("Blend mode: {}", mode.label());
    }

    pub fn set_opacity(&mut self, pct: u8) {
        self.doc.push_undo_active_layer();
        let next = pct.min(100);
        self.doc.active_mut().opacity = next;
        self.recomposite();
        self.status = format!("Layer opacity: {}%", next);
    }

    pub fn set_adjustment(&mut self, field: AdjField, value: i16) {
        self.doc.push_undo_active_layer();
        let adj = &mut self.doc.active_mut().adjustments;
        match field {
            AdjField::Brightness => {
                adj.brightness = value.clamp(-100, 100);
                let v = adj.brightness;
                self.recomposite();
                self.status = format!("Brightness: {:+}", v);
            }
            AdjField::Contrast => {
                adj.contrast = value.clamp(-100, 100);
                let v = adj.contrast;
                self.recomposite();
                self.status = format!("Contrast: {:+}", v);
            }
            AdjField::Saturation => {
                adj.saturation = value.clamp(-100, 100);
                let v = adj.saturation;
                self.recomposite();
                self.status = format!("Saturation: {:+}", v);
            }
            AdjField::Hue => {
                let mut h = value;
                while h > 180 {
                    h -= 360;
                }
                while h < -180 {
                    h += 360;
                }
                adj.hue_shift = h;
                self.recomposite();
                self.status = format!("Hue shift: {:+} deg", h);
            }
            AdjField::Gamma => {
                adj.gamma_pct = (value as i32).clamp(20, 300) as u16;
                let v = adj.gamma_pct;
                self.recomposite();
                self.status = format!("Gamma: {}.{:02}", v / 100, v % 100);
            }
        }
    }

    pub fn reset_showcase_doc(&mut self) {
        self.doc = Document::new_showcase();
        self.filename = String::from("artwork.psd");
        self.zoom_fit = true;
        self.layer_scroll = 0;
        self.recomposite();
        self.status = String::from("Loaded 4-layer showcase artwork");
    }

    pub fn zoom_in(&mut self, canvas: Rect) {
        let cur = self.effective_zoom_pct(canvas);
        let next = match cur {
            0..=49 => 50,
            50..=74 => 75,
            75..=99 => 100,
            100..=149 => 150,
            150..=199 => 200,
            200..=299 => 300,
            _ => 400,
        };
        self.zoom_fit = false;
        self.zoom_pct = next;
        self.status = format!("Zoom {}%", next);
    }

    pub fn zoom_out(&mut self, canvas: Rect) {
        let cur = self.effective_zoom_pct(canvas);
        let next = match cur {
            301..=u16::MAX => 300,
            201..=300 => 200,
            151..=200 => 150,
            101..=150 => 100,
            76..=100 => 75,
            51..=75 => 50,
            _ => 25,
        };
        self.zoom_fit = false;
        self.zoom_pct = next;
        self.status = format!("Zoom {}%", next);
    }

    pub fn zoom_to_fit(&mut self) {
        self.zoom_fit = true;
        self.status = String::from("Zoom: Fit canvas");
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.shape_preview = None;
        self.status = format!("Tool: {}", tool.label());
    }

    pub fn adjust_brush_size(&mut self, delta: i8) {
        let next = (self.brush_size as i16 + delta as i16).clamp(1, 32) as u8;
        self.brush_size = next;
        self.status = format!("Brush size: {}px", next);
    }

    pub fn toggle_hardness(&mut self) {
        self.brush_hard = !self.brush_hard;
        self.status = if self.brush_hard {
            String::from("Brush tip: Hard")
        } else {
            String::from("Brush tip: Soft")
        };
    }

    pub fn swap_colors(&mut self) {
        core::mem::swap(&mut self.fg_color, &mut self.bg_color);
        let (r, g, b, _) = unpack_argb(self.fg_color);
        self.status = format!("Swapped FG/BG (#{:02X}{:02X}{:02X})", r, g, b);
    }

    pub fn pick_color_at(&mut self, cx: u32, cy: u32) {
        if cx < self.composite.width && cy < self.composite.height {
            let px = self.composite.get(cx, cy);
            let (r, g, b, _) = unpack_argb(px);
            self.fg_color = pack_argb(r, g, b, 255);
            self.status = format!("Picked #{:02X}{:02X}{:02X} at ({}, {})", r, g, b, cx, cy);
        }
    }

    pub fn undo(&mut self) -> bool {
        if self.doc.undo() {
            self.ensure_active_layer_visible();
            self.recomposite();
            self.status = format!("Undo (history: {})", self.doc.undo_len());
            true
        } else {
            self.status = String::from("Nothing to undo");
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.doc.redo() {
            self.ensure_active_layer_visible();
            self.recomposite();
            self.status = format!("Redo (redo left: {})", self.doc.redo_len());
            true
        } else {
            self.status = String::from("Nothing to redo");
            false
        }
    }

    pub fn cycle_blend_mode(&mut self) {
        self.doc.push_undo_active_layer();
        let next = self.doc.active().blend_mode.next();
        self.doc.active_mut().blend_mode = next;
        self.recomposite();
        self.status = format!("Blend mode: {}", next.label());
    }

    pub fn step_opacity(&mut self, delta: i16) {
        self.doc.push_undo_active_layer();
        let cur = self.doc.active().opacity as i16;
        let next = (cur + delta).clamp(0, 100) as u8;
        self.doc.active_mut().opacity = next;
        self.recomposite();
        self.status = format!("Layer opacity: {}%", next);
    }

    pub fn step_adjustment(&mut self, field: AdjField, delta: i16) {
        self.doc.push_undo_active_layer();
        let adj = &mut self.doc.active_mut().adjustments;
        match field {
            AdjField::Brightness => {
                adj.brightness = (adj.brightness + delta).clamp(-100, 100);
                let v = adj.brightness;
                self.recomposite();
                self.status = format!("Brightness: {:+}", v);
            }
            AdjField::Contrast => {
                adj.contrast = (adj.contrast + delta).clamp(-100, 100);
                let v = adj.contrast;
                self.recomposite();
                self.status = format!("Contrast: {:+}", v);
            }
            AdjField::Saturation => {
                adj.saturation = (adj.saturation + delta).clamp(-100, 100);
                let v = adj.saturation;
                self.recomposite();
                self.status = format!("Saturation: {:+}", v);
            }
            AdjField::Hue => {
                let mut h = adj.hue_shift + delta;
                if h > 180 { h -= 360; }
                if h < -180 { h += 360; }
                adj.hue_shift = h;
                self.recomposite();
                self.status = format!("Hue shift: {:+} deg", h);
            }
            AdjField::Gamma => {
                adj.gamma_pct = (adj.gamma_pct as i32 + delta as i32).clamp(20, 300) as u16;
                let v = adj.gamma_pct;
                self.recomposite();
                self.status = format!("Gamma: {}.{:02}", v / 100, v % 100);
            }
        }
    }

    pub fn reset_adjustments(&mut self) {
        self.doc.push_undo_active_layer();
        self.doc.active_mut().adjustments = crate::canvas::LayerAdjustments::identity();
        self.recomposite();
        self.status = String::from("Reset active layer adjustments");
    }

    pub fn apply_filter(&mut self, filter: FilterKind) {
        if self.doc.apply_filter(filter) {
            self.recomposite();
            self.status = format!("Applied filter: {}", filter.label());
        } else {
            self.status = String::from("Active layer is locked");
        }
    }

    pub fn crop_to_selection(&mut self) {
        if self.doc.crop_to_selection() {
            self.zoom_fit = true;
            self.recomposite();
            self.status = format!("Cropped canvas to {}x{}", self.doc.width, self.doc.height);
        } else {
            self.status = String::from("Drag Select (M) first to crop");
        }
    }

    pub fn clear_selection(&mut self) {
        self.doc.selection = None;
        self.status = String::from("Selection cleared");
    }

    pub fn select_layer_idx(&mut self, idx: usize) {
        if idx < self.doc.layers.len() {
            self.doc.active_layer = idx;
            if self.doc.layers[idx].mask.is_none() {
                self.doc.editing_mask = false;
            }
            self.ensure_active_layer_visible();
            self.status = format!(
                "Selected layer '{}' ({}, {}%)",
                self.doc.layers[idx].name,
                self.doc.layers[idx].blend_mode.label(),
                self.doc.layers[idx].opacity
            );
        }
    }

    pub fn toggle_layer_visibility(&mut self, idx: usize) {
        if idx < self.doc.layers.len() {
            self.doc.push_undo_full();
            self.doc.layers[idx].visible = !self.doc.layers[idx].visible;
            let vis = self.doc.layers[idx].visible;
            let name = self.doc.layers[idx].name.clone();
            self.recomposite();
            self.status = format!("Layer '{}' {}", name, if vis { "shown" } else { "hidden" });
        }
    }

    pub fn set_filename(&mut self, text: &str) {
        let mut clean = String::new();
        for ch in text.chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | ' ') {
                if clean.len() < 40 {
                    clean.push(ch);
                }
            }
        }
        if !clean.trim().is_empty() {
            self.filename = clean.trim().into();
        }
    }

    pub fn push_filename_char(&mut self, ch: char) {
        if (ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')) && self.filename.len() < 40 {
            self.filename.push(ch);
        }
    }

    pub fn pop_filename_char(&mut self) {
        self.filename.pop();
    }

    // ------------------------------------------------------------------------
    // Filesystem I/O (`/home`) — Generic over `FsBackend`
    // ------------------------------------------------------------------------

    pub fn refresh_home_files(&mut self, fs: &impl FsBackend) {
        let mut found = Vec::new();
        for dir in ["/home", "/home/Pictures"] {
            let Ok(entries) = fs.list_dir(dir) else {
                continue;
            };
            for e in entries {
                if e.is_dir {
                    continue;
                }
                let Some(badge) = supported_ext_badge(&e.name) else {
                    continue;
                };
                let full = format!("{}/{}", dir, e.name);
                if found.iter().any(|x: &HomeFileEntry| x.path == full) {
                    continue;
                }
                found.push(HomeFileEntry {
                    name: e.name,
                    path: full,
                    size: e.size,
                    badge,
                });
            }
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let count = found.len();
        self.home_files = found;
        self.file_scroll = self.file_scroll.min(self.home_files.len().saturating_sub(FILES_VISIBLE));
        self.status = format!("Scanned /home: {} image/PSD file(s)", count);
    }

    fn resolved_path(&self, ext: &str) -> String {
        let base = self.filename.trim();
        let base = if base.is_empty() { "artwork" } else { base };
        let stem = strip_known_ext(base);
        format!("/home/{}.{}", stem, ext)
    }

    pub fn save_psd(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = self.resolved_path("psd");
        let bytes = write_psd(&self.doc);
        fs.write_file(&path, &bytes)?;
        let kb = (bytes.len() + 512) / 1024;
        self.status = format!("Saved {} ({} layers, {} KiB)", path, self.doc.layers.len(), kb.max(1));
        self.refresh_home_files(fs);
        self.status = format!("Saved {} ({} layers, {} KiB)", path, self.doc.layers.len(), kb.max(1));
        Ok(path)
    }

    pub fn export_png(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = self.resolved_path("png");
        let bytes = encode_png(&self.composite);
        fs.write_file(&path, &bytes)?;
        let kb = (bytes.len() + 512) / 1024;
        self.refresh_home_files(fs);
        self.status = format!("Exported {} ({}x{}, {} KiB)", path, self.doc.width, self.doc.height, kb.max(1));
        Ok(path)
    }

    pub fn export_bmp(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = self.resolved_path("bmp");
        let bytes = encode_bmp(&self.composite);
        fs.write_file(&path, &bytes)?;
        let kb = (bytes.len() + 512) / 1024;
        self.refresh_home_files(fs);
        self.status = format!("Exported {} ({}x{}, {} KiB)", path, self.doc.width, self.doc.height, kb.max(1));
        Ok(path)
    }

    pub fn build_pdf_bytes(&self) -> Vec<u8> {
        let mut doc = PdfDoc::new(&format!("PhotoStudio Pro - {}", self.filename));
        let mut page = if self.doc.width >= self.doc.height {
            PdfPage::new(842, 595) // Landscape A4
        } else {
            PdfPage::a4() // Portrait A4
        };
        // Header banner
        page.fill_rect(0, 0, page.width_pt, 54, PdfColor::rgb(19, 25, 42));
        page.draw_text(
            32,
            34,
            16,
            PdfFont::HelveticaBold,
            PdfColor::rgb(241, 246, 252),
            &format!("PhotoStudio Pro - {}", self.filename),
        );
        page.draw_text(
            page.width_pt - 210,
            34,
            11,
            PdfFont::Helvetica,
            PdfColor::rgb(148, 168, 196),
            &format!("{}x{} px  |  {} layers", self.doc.width, self.doc.height, self.doc.layers.len()),
        );

        // Fit image nicely within margins
        let max_w = page.width_pt - 72;
        let max_h = page.height_pt - 126;
        let iw = self.doc.width.max(1) as i32;
        let ih = self.doc.height.max(1) as i32;
        let (draw_w, draw_h) = if iw * max_h >= ih * max_w {
            (max_w, (ih * max_w) / iw)
        } else {
            ((iw * max_h) / ih, max_h)
        };
        let x = (page.width_pt - draw_w) / 2;
        let y = 74 + (max_h - draw_h) / 2;
        page.draw_image(x, y, draw_w.max(16), draw_h.max(16), &self.composite);
        page.stroke_rect(x, y, draw_w.max(16), draw_h.max(16), PdfColor::rgb(64, 84, 118), 8);

        page.draw_text(
            32,
            page.height_pt - 20,
            9,
            PdfFont::Helvetica,
            PdfColor::rgb(120, 134, 156),
            "Generated by PhotoStudio Pro (FreeModOS Native Creative Suite)",
        );
        doc.add_page(page);
        doc.finish()
    }

    pub fn export_pdf(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = self.resolved_path("pdf");
        let bytes = self.build_pdf_bytes();
        fs.write_file(&path, &bytes)?;
        let kb = (bytes.len() + 512) / 1024;
        self.refresh_home_files(fs);
        self.status = format!("Exported {} (1 page, {} KiB)", path, kb.max(1));
        Ok(path)
    }

    pub fn open_path(&mut self, path: &str, fs: &impl FsBackend) -> Result<(), String> {
        const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;
        let bytes = fs.read_file(path, MAX_FILE_BYTES)?;
        let file_name = path.rsplit('/').next().unwrap_or(path);
        let is_psd = bytes.starts_with(b"8BPS")
            || file_name.to_ascii_lowercase().ends_with(".psd");

        if is_psd {
            let doc = read_psd(&bytes)?;
            let layers = doc.layers.len();
            let (w, h) = (doc.width, doc.height);
            self.doc = doc;
            self.filename = String::from(file_name);
            self.zoom_fit = true;
            self.layer_scroll = 0;
            self.recomposite();
            self.status = format!("Opened PSD {} ({}x{}, {} layers)", file_name, w, h, layers);
            Ok(())
        } else {
            let img = decode_image(&bytes)?;
            let (w, h) = (img.width, img.height);
            let mut layer = Layer::new(1, strip_known_ext(file_name), w, h, 0);
            layer.pixels = img.pixels;
            self.doc = Document::from_layers(w, h, alloc::vec![layer]);
            self.filename = String::from(file_name);
            self.zoom_fit = true;
            self.layer_scroll = 0;
            self.recomposite();
            self.status = format!("Opened {} ({}x{})", file_name, w, h);
            Ok(())
        }
    }

    /// Execute a structured semantic canvas command (for LLM agents driving `NID_CANVAS` `SetValue`):
    /// - `brush x0,y0,x1,y1`
    /// - `line x0,y0,x1,y1`
    /// - `rect x,y,w,h`
    /// - `ellipse x,y,w,h`
    /// - `fill x,y`
    /// - `select x,y,w,h`
    /// - `move dx,dy`
    /// - `resize w,h`
    /// - `color #RRGGBB`
    pub fn execute_canvas_command(&mut self, cmd: &str) -> bool {
        let trimmed = cmd.trim();
        let mut parts = trimmed.splitn(2, ' ');
        let verb = parts.next().unwrap_or("").to_ascii_lowercase();
        let rest = parts.next().unwrap_or("").trim();

        let parse_nums = |s: &str| -> Vec<i32> {
            s.split(|c: char| c == ',' || c == ' ')
                .filter(|t| !t.is_empty())
                .filter_map(|t| t.parse::<i32>().ok())
                .collect()
        };

        match verb.as_str() {
            "brush" => {
                let n = parse_nums(rest);
                if n.len() >= 4 {
                    self.doc.push_undo_active_layer();
                    self.doc.stroke_segment(
                        n[0], n[1], n[2], n[3], self.fg_color, self.brush_size, self.brush_hard, false,
                    );
                    self.recomposite();
                    self.status = format!("Painted brush ({},{})->({},{})", n[0], n[1], n[2], n[3]);
                    return true;
                }
            }
            "eraser" | "erase" => {
                let n = parse_nums(rest);
                if n.len() >= 4 {
                    self.doc.push_undo_active_layer();
                    self.doc.stroke_segment(
                        n[0], n[1], n[2], n[3], self.fg_color, self.brush_size, self.brush_hard, true,
                    );
                    self.recomposite();
                    self.status = format!("Erased ({},{})->({},{})", n[0], n[1], n[2], n[3]);
                    return true;
                }
            }
            "line" => {
                let n = parse_nums(rest);
                if n.len() >= 4 {
                    self.doc.draw_line_shape(
                        n[0], n[1], n[2], n[3], self.fg_color, self.brush_size, self.brush_hard,
                    );
                    self.recomposite();
                    self.status = format!("Drew line ({},{})->({},{})", n[0], n[1], n[2], n[3]);
                    return true;
                }
            }
            "rect" => {
                let n = parse_nums(rest);
                if n.len() >= 4 {
                    self.doc.draw_rect_shape(
                        n[0], n[1], n[0] + n[2], n[1] + n[3], self.fg_color, self.shape_filled, self.brush_size,
                    );
                    self.recomposite();
                    self.status = format!("Drew rect ({},{}) {}x{}", n[0], n[1], n[2], n[3]);
                    return true;
                }
            }
            "ellipse" => {
                let n = parse_nums(rest);
                if n.len() >= 4 {
                    self.doc.draw_ellipse_shape(
                        n[0], n[1], n[0] + n[2], n[1] + n[3], self.fg_color, self.shape_filled, self.brush_size,
                    );
                    self.recomposite();
                    self.status = format!("Drew ellipse ({},{}) {}x{}", n[0], n[1], n[2], n[3]);
                    return true;
                }
            }
            "fill" => {
                let n = parse_nums(rest);
                if n.len() >= 2 && n[0] >= 0 && n[1] >= 0 {
                    if self.doc.flood_fill(n[0] as u32, n[1] as u32, self.fg_color, 18) {
                        self.recomposite();
                        self.status = format!("Flood filled at ({},{})", n[0], n[1]);
                        return true;
                    }
                }
            }
            "select" => {
                let n = parse_nums(rest);
                if n.len() >= 4 {
                    self.doc.selection = SelectionRect::from_points(
                        n[0], n[1], n[0] + n[2] - 1, n[1] + n[3] - 1, self.doc.width, self.doc.height,
                    );
                    self.status = format!("Selected ({},{}) {}x{}", n[0], n[1], n[2], n[3]);
                    return true;
                }
            }
            "move" => {
                let n = parse_nums(rest);
                if n.len() >= 2 {
                    self.doc.push_undo_active_layer();
                    self.doc.offset_active_layer(n[0], n[1]);
                    self.recomposite();
                    self.status = format!("Moved active layer by ({},{})", n[0], n[1]);
                    return true;
                }
            }
            "resize" => {
                let n = parse_nums(rest);
                if n.len() >= 2 && n[0] >= 8 && n[1] >= 8 {
                    if self.doc.resize_canvas(n[0] as u32, n[1] as u32) {
                        self.zoom_fit = true;
                        self.recomposite();
                        self.status = format!("Resized canvas to {}x{}", self.doc.width, self.doc.height);
                        return true;
                    }
                }
            }
            "color" => {
                let hex = rest.trim_start_matches('#');
                if hex.len() == 6 {
                    if let Ok(v) = u32::from_str_radix(hex, 16) {
                        let r = ((v >> 16) & 0xFF) as u8;
                        let g = ((v >> 8) & 0xFF) as u8;
                        let b = (v & 0xFF) as u8;
                        self.fg_color = pack_argb(r, g, b, 255);
                        self.status = format!("FG color set to #{:02X}{:02X}{:02X}", r, g, b);
                        return true;
                    }
                }
            }
            _ => {}
        }
        false
    }
}

fn supported_ext_badge(name: &str) -> Option<&'static str> {
    let low = name.to_ascii_lowercase();
    if low.ends_with(".psd") {
        Some("PSD")
    } else if low.ends_with(".png") {
        Some("PNG")
    } else if low.ends_with(".bmp") {
        Some("BMP")
    } else if low.ends_with(".jpg") || low.ends_with(".jpeg") {
        Some("JPG")
    } else if low.ends_with(".ppm") {
        Some("PPM")
    } else {
        None
    }
}

fn strip_known_ext(name: &str) -> &str {
    let low = name.to_ascii_lowercase();
    for ext in [".psd", ".png", ".bmp", ".jpg", ".jpeg", ".ppm", ".pdf"] {
        if low.ends_with(ext) && name.len() > ext.len() {
            return &name[..name.len() - ext.len()];
        }
    }
    name
}
