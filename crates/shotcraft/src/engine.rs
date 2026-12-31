//! Pure-Rust layout geometry, hit-testing, state management, `/home` & `/home/Pictures`
//! image scanner/loader, and export/command orchestration for ShotCraft (`no_std + alloc`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;
use studio_io::{decode_image, encode_png, FsBackend, RgbaImage};

use crate::codec::{export_annotated_pdf, export_shot_json, import_shot_json};
use crate::model::{
    Annotation, Backdrop, ShotDoc, Tool, ANNOTATION_COLORS, COLOR_NAMES, MAX_STROKE, MIN_STROKE,
    PADDING_OPTIONS, RADIUS_OPTIONS,
};

pub const WIN_X: i32 = 60;
pub const WIN_Y: i32 = 44;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const ANNS_VISIBLE: usize = 6;
pub const FILES_VISIBLE: usize = 5;
const MAX_READ_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Canvas,
    CalloutText,
    Filename,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureFileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub badge: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    // Row 1 Toolbar
    ResetDemo,
    ScanTop,
    SaveJson,
    ExportPng,
    ExportPdf,
    Undo,
    Redo,
    DeleteTop,
    ClearAll,
    ZoomOut,
    ZoomFit,
    ZoomIn,
    // Row 2 Mockup Strip
    Backdrop(usize),
    Padding(usize),
    Radius(usize),
    ToggleChrome,
    ToggleShadow,
    ToggleSelectMode,
    // Left Tool Dock
    Tool(Tool),
    Swatch(usize),
    StrokeMinus,
    StrokePlus,
    CalloutBox,
    ApplyCallout,
    // Center Canvas
    Canvas,
    // Right Sidebar — Annotations
    AnnUp,
    AnnDown,
    AnnRow(usize),
    AnnPrev,
    AnnNext,
    AnnDup,
    AnnDel,
    // Right Sidebar — Files & Filename
    ScanFiles,
    FileRow(usize),
    FilesUp,
    FilesDown,
    LoadDemoSide,
    FilenameBox,
}

#[derive(Debug, Clone)]
pub struct Layout {
    // Row 1: Main Toolbar
    pub toolbar: Rect,
    pub btn_demo: Rect,
    pub btn_scan_top: Rect,
    pub btn_save_json: Rect,
    pub btn_exp_png: Rect,
    pub btn_exp_pdf: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,
    pub btn_del_top: Rect,
    pub btn_clear: Rect,
    pub btn_zoom_out: Rect,
    pub btn_zoom_fit: Rect,
    pub btn_zoom_in: Rect,
    pub info_pill: Rect,

    // Row 2: Mockup Style Strip
    pub mockup_bar: Rect,
    pub backdrop_btns: [(Backdrop, Rect); 6],
    pub padding_btns: [(u16, Rect); 4],
    pub radius_btns: [(u16, Rect); 3],
    pub btn_chrome: Rect,
    pub btn_shadow: Rect,
    pub btn_select_mode: Rect,

    // Left Tool Dock
    pub tool_panel: Rect,
    pub tool_btns: [(Tool, Rect); 7],
    pub swatch_rects: [Rect; 6],
    pub btn_stroke_minus: Rect,
    pub stroke_pill: Rect,
    pub btn_stroke_plus: Rect,
    pub callout_box: Rect,
    pub btn_apply_callout: Rect,

    // Center Canvas Viewport
    pub canvas: Rect,

    // Right Sidebar
    pub sidebar: Rect,
    pub btn_ann_up: Rect,
    pub btn_ann_down: Rect,
    pub ann_list_rect: Rect,
    pub ann_rows: [Rect; ANNS_VISIBLE],
    pub btn_ann_prev: Rect,
    pub btn_ann_next: Rect,
    pub btn_ann_dup: Rect,
    pub btn_ann_del: Rect,

    pub btn_scan_files: Rect,
    pub file_list_rect: Rect,
    pub file_rows: [Rect; FILES_VISIBLE],
    pub btn_files_up: Rect,
    pub btn_files_down: Rect,
    pub btn_load_demo_side: Rect,
    pub filename_box: Rect,

    // Bottom Status Bar
    pub status_bar: Rect,
}

pub fn layout() -> Layout {
    // Row 1: Main Toolbar (y = 36..66)
    let toolbar = Rect::new(8, 36, 892, 66);
    let y1 = 39;
    let h1 = 24;
    let btn_demo = Rect::from_xywh(12, y1, 48, h1);
    let btn_scan_top = Rect::from_xywh(64, y1, 46, h1);
    let btn_save_json = Rect::from_xywh(114, y1, 74, h1);
    let btn_exp_png = Rect::from_xywh(192, y1, 68, h1);
    let btn_exp_pdf = Rect::from_xywh(264, y1, 66, h1);
    let btn_undo = Rect::from_xywh(338, y1, 48, h1);
    let btn_redo = Rect::from_xywh(390, y1, 48, h1);
    let btn_del_top = Rect::from_xywh(446, y1, 42, h1);
    let btn_clear = Rect::from_xywh(492, y1, 48, h1);
    let btn_zoom_out = Rect::from_xywh(548, y1, 48, h1);
    let btn_zoom_fit = Rect::from_xywh(600, y1, 36, h1);
    let btn_zoom_in = Rect::from_xywh(640, y1, 48, h1);
    let info_pill = Rect::new(694, y1, 888, y1 + h1);

    // Row 2: Mockup Style Strip (y = 70..98)
    let mockup_bar = Rect::new(8, 70, 892, 98);
    let y2 = 73;
    let h2 = 22;
    let bg_specs: [(Backdrop, i32); 6] = [
        (Backdrop::OceanDusk, 56),
        (Backdrop::SunsetRose, 63),
        (Backdrop::AuroraMint, 63),
        (Backdrop::CyberViolet, 58),
        (Backdrop::SlateStudio, 56),
        (Backdrop::Transparent, 42),
    ];
    let mut bx = 38;
    let mut backdrop_btns = [(Backdrop::OceanDusk, Rect::EMPTY); 6];
    for (i, &(bg, w)) in bg_specs.iter().enumerate() {
        backdrop_btns[i] = (bg, Rect::from_xywh(bx, y2, w, h2));
        bx += w + 3;
    }

    let pad_widths = [26, 32, 32, 32];
    let mut px = 397;
    let mut padding_btns = [(0u16, Rect::EMPTY); 4];
    for (i, &p) in PADDING_OPTIONS.iter().enumerate() {
        padding_btns[i] = (p, Rect::from_xywh(px, y2, pad_widths[i], h2));
        px += pad_widths[i] + 2;
    }

    let rad_widths = [26, 26, 32];
    let mut rx = 531;
    let mut radius_btns = [(0u16, Rect::EMPTY); 3];
    for (i, &r) in RADIUS_OPTIONS.iter().enumerate() {
        radius_btns[i] = (r, Rect::from_xywh(rx, y2, rad_widths[i], h2));
        rx += rad_widths[i] + 2;
    }

    let btn_chrome = Rect::from_xywh(625, y2, 84, h2);
    let btn_shadow = Rect::from_xywh(713, y2, 84, h2);
    let btn_select_mode = Rect::from_xywh(805, y2, 83, h2);

    // Left Tool Dock (x = 8..134, y = 102..566)
    let tool_panel = Rect::new(8, 102, 134, 566);
    let mut tool_btns = [(Tool::Arrow, Rect::EMPTY); 7];
    for (i, &t) in Tool::ALL.iter().enumerate() {
        tool_btns[i] = (t, Rect::from_xywh(14, 124 + (i as i32) * 30, 114, 26));
    }

    let mut swatch_rects = [Rect::EMPTY; 6];
    for i in 0..6 {
        let col = (i % 3) as i32;
        let row = (i / 3) as i32;
        swatch_rects[i] = Rect::from_xywh(14 + col * 40, 356 + row * 27, 34, 22);
    }

    let btn_stroke_minus = Rect::from_xywh(14, 432, 30, 24);
    let stroke_pill = Rect::from_xywh(48, 432, 46, 24);
    let btn_stroke_plus = Rect::from_xywh(98, 432, 30, 24);

    let callout_box = Rect::from_xywh(14, 484, 114, 24);
    let btn_apply_callout = Rect::from_xywh(14, 514, 114, 24);

    // Center Canvas Viewport (x = 140..666, y = 102..566)
    let canvas = Rect::new(140, 102, 666, 566);

    // Right Sidebar (x = 672..892, y = 102..566)
    let sidebar = Rect::new(672, 102, 892, 566);
    let btn_ann_up = Rect::from_xywh(816, 106, 34, 20);
    let btn_ann_down = Rect::from_xywh(854, 106, 32, 20);
    let ann_list_rect = Rect::new(678, 130, 886, 286);
    let mut ann_rows = [Rect::EMPTY; ANNS_VISIBLE];
    for i in 0..ANNS_VISIBLE {
        ann_rows[i] = Rect::from_xywh(681, 133 + (i as i32) * 25, 202, 23);
    }
    let btn_ann_prev = Rect::from_xywh(678, 290, 48, 22);
    let btn_ann_next = Rect::from_xywh(730, 290, 48, 22);
    let btn_ann_dup = Rect::from_xywh(782, 290, 48, 22);
    let btn_ann_del = Rect::from_xywh(834, 290, 52, 22);

    let btn_scan_files = Rect::from_xywh(838, 320, 48, 20);
    let file_list_rect = Rect::new(678, 344, 886, 486);
    let mut file_rows = [Rect::EMPTY; FILES_VISIBLE];
    for i in 0..FILES_VISIBLE {
        file_rows[i] = Rect::from_xywh(681, 347 + (i as i32) * 27, 202, 25);
    }
    let btn_files_up = Rect::from_xywh(678, 490, 66, 22);
    let btn_files_down = Rect::from_xywh(748, 490, 66, 22);
    let btn_load_demo_side = Rect::from_xywh(818, 490, 68, 22);
    let filename_box = Rect::from_xywh(714, 526, 172, 26);

    // Bottom Status Bar (y = 570..594)
    let status_bar = Rect::new(8, 570, 892, 594);

    Layout {
        toolbar,
        btn_demo,
        btn_scan_top,
        btn_save_json,
        btn_exp_png,
        btn_exp_pdf,
        btn_undo,
        btn_redo,
        btn_del_top,
        btn_clear,
        btn_zoom_out,
        btn_zoom_fit,
        btn_zoom_in,
        info_pill,
        mockup_bar,
        backdrop_btns,
        padding_btns,
        radius_btns,
        btn_chrome,
        btn_shadow,
        btn_select_mode,
        tool_panel,
        tool_btns,
        swatch_rects,
        btn_stroke_minus,
        stroke_pill,
        btn_stroke_plus,
        callout_box,
        btn_apply_callout,
        canvas,
        sidebar,
        btn_ann_up,
        btn_ann_down,
        ann_list_rect,
        ann_rows,
        btn_ann_prev,
        btn_ann_next,
        btn_ann_dup,
        btn_ann_del,
        btn_scan_files,
        file_list_rect,
        file_rows,
        btn_files_up,
        btn_files_down,
        btn_load_demo_side,
        filename_box,
        status_bar,
    }
}

pub fn hit_test(l: &Layout, state: &AppState, x: i32, y: i32) -> Option<Hit> {
    if l.btn_demo.contains_point(x, y) { return Some(Hit::ResetDemo); }
    if l.btn_scan_top.contains_point(x, y) { return Some(Hit::ScanTop); }
    if l.btn_save_json.contains_point(x, y) { return Some(Hit::SaveJson); }
    if l.btn_exp_png.contains_point(x, y) { return Some(Hit::ExportPng); }
    if l.btn_exp_pdf.contains_point(x, y) { return Some(Hit::ExportPdf); }
    if l.btn_undo.contains_point(x, y) { return Some(Hit::Undo); }
    if l.btn_redo.contains_point(x, y) { return Some(Hit::Redo); }
    if l.btn_del_top.contains_point(x, y) { return Some(Hit::DeleteTop); }
    if l.btn_clear.contains_point(x, y) { return Some(Hit::ClearAll); }
    if l.btn_zoom_out.contains_point(x, y) { return Some(Hit::ZoomOut); }
    if l.btn_zoom_fit.contains_point(x, y) { return Some(Hit::ZoomFit); }
    if l.btn_zoom_in.contains_point(x, y) { return Some(Hit::ZoomIn); }

    for (i, &(_, r)) in l.backdrop_btns.iter().enumerate() {
        if r.contains_point(x, y) { return Some(Hit::Backdrop(i)); }
    }
    for (i, &(_, r)) in l.padding_btns.iter().enumerate() {
        if r.contains_point(x, y) { return Some(Hit::Padding(i)); }
    }
    for (i, &(_, r)) in l.radius_btns.iter().enumerate() {
        if r.contains_point(x, y) { return Some(Hit::Radius(i)); }
    }
    if l.btn_chrome.contains_point(x, y) { return Some(Hit::ToggleChrome); }
    if l.btn_shadow.contains_point(x, y) { return Some(Hit::ToggleShadow); }
    if l.btn_select_mode.contains_point(x, y) { return Some(Hit::ToggleSelectMode); }

    for &(t, r) in &l.tool_btns {
        if r.contains_point(x, y) { return Some(Hit::Tool(t)); }
    }
    for (i, &r) in l.swatch_rects.iter().enumerate() {
        if r.contains_point(x, y) { return Some(Hit::Swatch(i)); }
    }
    if l.btn_stroke_minus.contains_point(x, y) { return Some(Hit::StrokeMinus); }
    if l.btn_stroke_plus.contains_point(x, y) { return Some(Hit::StrokePlus); }
    if l.callout_box.contains_point(x, y) { return Some(Hit::CalloutBox); }
    if l.btn_apply_callout.contains_point(x, y) { return Some(Hit::ApplyCallout); }

    if l.canvas.contains_point(x, y) { return Some(Hit::Canvas); }

    if l.btn_ann_up.contains_point(x, y) { return Some(Hit::AnnUp); }
    if l.btn_ann_down.contains_point(x, y) { return Some(Hit::AnnDown); }
    for (slot, &r) in l.ann_rows.iter().enumerate() {
        if r.contains_point(x, y) && state.ann_scroll + slot < state.doc.annotations.len() {
            return Some(Hit::AnnRow(slot));
        }
    }
    if l.btn_ann_prev.contains_point(x, y) { return Some(Hit::AnnPrev); }
    if l.btn_ann_next.contains_point(x, y) { return Some(Hit::AnnNext); }
    if l.btn_ann_dup.contains_point(x, y) { return Some(Hit::AnnDup); }
    if l.btn_ann_del.contains_point(x, y) { return Some(Hit::AnnDel); }

    if l.btn_scan_files.contains_point(x, y) { return Some(Hit::ScanFiles); }
    for (slot, &r) in l.file_rows.iter().enumerate() {
        if r.contains_point(x, y) && state.file_scroll + slot < state.files.len() {
            return Some(Hit::FileRow(slot));
        }
    }
    if l.btn_files_up.contains_point(x, y) { return Some(Hit::FilesUp); }
    if l.btn_files_down.contains_point(x, y) { return Some(Hit::FilesDown); }
    if l.btn_load_demo_side.contains_point(x, y) { return Some(Hit::LoadDemoSide); }
    if l.filename_box.contains_point(x, y) { return Some(Hit::FilenameBox); }

    None
}

// ============================================================================
// Application State & Pure Operations (Heap-Boxed in `ui.rs`)
// ============================================================================

pub struct AppState {
    pub doc: ShotDoc,
    pub composite: RgbaImage,
    pub zoom_pct: i32,
    pub zoom_fit: bool,
    pub select_mode: bool,
    pub focus: FocusArea,
    pub filename: String,
    pub status: String,
    pub ann_scroll: usize,
    pub file_scroll: usize,
    pub files: Vec<CaptureFileEntry>,
    pub drag_preview: Option<(Tool, i32, i32, i32, i32)>,
    pub cursor_capture: Option<(i32, i32)>,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new() -> Self {
        let doc = ShotDoc::new_demo();
        let composite = doc.composite();
        Self {
            doc,
            composite,
            zoom_pct: 100,
            zoom_fit: true,
            select_mode: false,
            focus: FocusArea::Canvas,
            filename: String::from("annotated"),
            status: String::from("Ready — 360x220 Demo Capture (3 starter annotations)"),
            ann_scroll: 0,
            file_scroll: 0,
            files: Vec::new(),
            drag_preview: None,
            cursor_capture: None,
            sem_log: SemanticLogger::new("shotcraft"),
        }
    }

    pub fn record_startup(&mut self, ts_ms: u64) {
        let detail = format!(
            "{}x{} ann={} files={}",
            self.doc.capture.width,
            self.doc.capture.height,
            self.doc.annotations.len(),
            self.files.len()
        );
        self.sem_log.record(
            ts_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "shotcraft",
            &detail,
        );
    }

    pub fn recomposite(&mut self) {
        self.composite = self.doc.composite();
        let max_s = self.doc.annotations.len().saturating_sub(ANNS_VISIBLE);
        if self.ann_scroll > max_s {
            self.ann_scroll = max_s;
        }
    }

    pub fn ensure_selected_visible(&mut self) {
        if let Some(idx) = self.doc.selected_index() {
            if idx < self.ann_scroll {
                self.ann_scroll = idx;
            } else if idx >= self.ann_scroll + ANNS_VISIBLE {
                self.ann_scroll = idx + 1 - ANNS_VISIBLE;
            }
        }
    }

    pub fn reset_demo(&mut self) {
        self.doc = ShotDoc::new_demo();
        self.select_mode = false;
        self.ann_scroll = 0;
        self.recomposite();
        self.status = String::from("Loaded 360x220 Demo App Capture (3 starter annotations)");
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.doc.active_tool = tool;
        self.select_mode = false;
        // Highlight looks best in Amber/Cyan by default if Coral was selected, without forcing override
        self.status = format!("Tool: {}", tool.label());
    }

    pub fn toggle_select_mode(&mut self) {
        self.select_mode = !self.select_mode;
        self.status = if self.select_mode {
            String::from("Select/Move Mode (drag annotation or Arrow keys to nudge)")
        } else {
            format!("Tool: {}", self.doc.active_tool.label())
        };
    }

    pub fn set_color_index(&mut self, idx: usize) {
        let i = idx % ANNOTATION_COLORS.len();
        self.doc.color_index = i;
        let col = ANNOTATION_COLORS[i];
        if let Some(sel_idx) = self.doc.selected_index() {
            if self.select_mode {
                self.doc.push_undo();
                self.doc.annotations[sel_idx].color = col;
                self.recomposite();
            }
        }
        self.status = format!("Color: {}", COLOR_NAMES[i]);
    }

    pub fn adjust_stroke(&mut self, delta: i32) {
        let next = (self.doc.stroke_width as i32 + delta).clamp(MIN_STROKE as i32, MAX_STROKE as i32) as u8;
        self.set_stroke(next);
    }

    pub fn set_stroke(&mut self, width: u8) {
        let next = width.clamp(MIN_STROKE, MAX_STROKE);
        self.doc.stroke_width = next;
        if self.select_mode {
            if let Some(sel_idx) = self.doc.selected_index() {
                self.doc.push_undo();
                self.doc.annotations[sel_idx].stroke = next;
                self.recomposite();
            }
        }
        self.status = format!("Stroke width: {}px", next);
    }

    pub fn set_zoom(&mut self, pct: i32) {
        self.zoom_fit = false;
        self.zoom_pct = pct.clamp(25, 300);
        self.status = format!("Zoom {}%", self.zoom_pct);
    }

    /// Crop the underlying capture image to `[x..x+w, y..y+h]` (pure integer, clamped in bounds)
    /// and translate existing annotations into the cropped coordinate space.
    pub fn crop_capture(&mut self, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
        let cap_w = self.doc.capture.width as i32;
        let cap_h = self.doc.capture.height as i32;
        let x0 = x.clamp(0, cap_w.saturating_sub(1));
        let y0 = y.clamp(0, cap_h.saturating_sub(1));
        if w < 16 || h < 16 {
            return Err(String::from("Crop dimensions must be >= 16x16"));
        }
        let cw = w.min(cap_w - x0);
        let ch = h.min(cap_h - y0);
        if cw < 16 || ch < 16 {
            return Err(String::from("Crop region out of capture bounds"));
        }
        let mut cropped = RgbaImage::new(cw as u32, ch as u32, 0)
            .ok_or_else(|| String::from("Failed to allocate cropped image"))?;
        for py in 0..ch {
            for px in 0..cw {
                let p = self.doc.capture.get((x0 + px) as u32, (y0 + py) as u32);
                cropped.set(px as u32, py as u32, p);
            }
        }
        self.doc.capture = cropped;
        self.doc.annotations.retain_mut(|a| {
            a.x0 -= x0;
            a.y0 -= y0;
            a.x1 -= x0;
            a.y1 -= y0;
            let (bx0, by0, bx1, by1) = a.normalized_bounds();
            let intersects = bx1 > 0 && by1 > 0 && bx0 < cw && by0 < ch;
            if intersects {
                a.x0 = a.x0.clamp(0, cw - 1);
                a.y0 = a.y0.clamp(0, ch - 1);
                a.x1 = a.x1.clamp(0, cw - 1);
                a.y1 = a.y1.clamp(0, ch - 1);
            }
            intersects
        });
        if let Some(sid) = self.doc.selected_id {
            if !self.doc.annotations.iter().any(|a| a.id == sid) {
                self.doc.selected_id = self.doc.annotations.first().map(|a| a.id);
            }
        }
        self.doc.clear_history();
        self.ann_scroll = 0;
        self.recomposite();
        self.status = format!("Cropped capture to {}x{} from ({},{})", cw, ch, x0, y0);
        Ok(())
    }

    pub fn set_backdrop(&mut self, bg: Backdrop) {
        if self.doc.mockup.backdrop != bg {
            self.doc.push_undo();
            self.doc.mockup.backdrop = bg;
            self.recomposite();
        }
        self.status = format!("Backdrop: {}", bg.label());
    }

    pub fn set_padding(&mut self, pad: u16) {
        if self.doc.mockup.padding != pad {
            self.doc.push_undo();
            self.doc.mockup.padding = pad;
            self.recomposite();
        }
        self.status = format!("Mockup Padding: {}px", pad);
    }

    pub fn set_corner_radius(&mut self, rad: u16) {
        if self.doc.mockup.corner_radius != rad {
            self.doc.push_undo();
            self.doc.mockup.corner_radius = rad;
            self.recomposite();
        }
        self.status = format!("Corner Radius: {}px", rad);
    }

    pub fn toggle_window_chrome(&mut self) {
        self.doc.push_undo();
        self.doc.mockup.window_chrome = !self.doc.mockup.window_chrome;
        self.recomposite();
        self.status = format!(
            "Window Chrome: {}",
            if self.doc.mockup.window_chrome { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_soft_shadow(&mut self) {
        self.doc.push_undo();
        self.doc.mockup.soft_shadow = !self.doc.mockup.soft_shadow;
        self.recomposite();
        self.status = format!(
            "Soft Shadow: {}",
            if self.doc.mockup.soft_shadow { "ON" } else { "OFF" }
        );
    }

    pub fn apply_or_insert_callout(&mut self) {
        let label = if self.doc.callout_text.trim().is_empty() {
            String::from("Callout")
        } else {
            self.doc.callout_text.clone()
        };
        if let Some(idx) = self.doc.selected_index() {
            if self.doc.annotations[idx].kind == Tool::Text {
                self.doc.push_undo();
                self.doc.annotations[idx].text = label.clone();
                self.recomposite();
                self.status = format!("Updated Text Pill: \"{}\"", label);
                return;
            }
        }
        let cx = (self.doc.capture.width as i32 / 2 - 40).max(8);
        let cy = (self.doc.capture.height as i32 / 2 - 12).max(8);
        let ann = Annotation {
            id: 0,
            kind: Tool::Text,
            x0: cx,
            y0: cy,
            x1: cx,
            y1: cy,
            color: self.doc.active_color(),
            stroke: self.doc.stroke_width,
            number: 0,
            text: label.clone(),
        };
        if self.doc.add_annotation(ann).is_some() {
            self.ensure_selected_visible();
            self.recomposite();
            self.status = format!("Added Text Pill \"{}\"", label);
        }
    }

    pub fn commit_drag_annotation(&mut self, tool: Tool, x0: i32, y0: i32, x1: i32, y1: i32) {
        let (ax0, ay0, ax1, ay1) = match tool {
            Tool::Step | Tool::Text => (x0, y0, x0, y0),
            Tool::Arrow => {
                if (x1 - x0).abs() < 4 && (y1 - y0).abs() < 4 {
                    (x0, y0, (x0 + 48).min(self.doc.capture.width as i32 - 4), y0)
                } else {
                    (x0, y0, x1, y1)
                }
            }
            Tool::Rect | Tool::Mosaic | Tool::Redact => {
                if (x1 - x0).abs() < 4 && (y1 - y0).abs() < 4 {
                    (
                        x0,
                        y0,
                        (x0 + 64).min(self.doc.capture.width as i32),
                        (y0 + 24).min(self.doc.capture.height as i32),
                    )
                } else {
                    (x0, y0, x1, y1)
                }
            }
            Tool::Highlight => {
                if (x1 - x0).abs() < 4 && (y1 - y0).abs() < 4 {
                    (
                        x0,
                        y0,
                        (x0 + 88).min(self.doc.capture.width as i32),
                        (y0 + 18).min(self.doc.capture.height as i32),
                    )
                } else {
                    (x0, y0, x1, y1)
                }
            }
        };
        let text = if tool == Tool::Text {
            if self.doc.callout_text.trim().is_empty() {
                String::from("Callout")
            } else {
                self.doc.callout_text.clone()
            }
        } else {
            String::new()
        };
        let ann = Annotation {
            id: 0,
            kind: tool,
            x0: ax0,
            y0: ay0,
            x1: ax1,
            y1: ay1,
            color: self.doc.active_color(),
            stroke: self.doc.stroke_width,
            number: 0,
            text,
        };
        if let Some(id) = self.doc.add_annotation(ann) {
            self.ensure_selected_visible();
            self.recomposite();
            if let Some(a) = self.doc.annotations.iter().find(|x| x.id == id) {
                self.status = format!("Added {}", a.summary());
            }
        } else {
            self.status = String::from("Annotation limit reached (64)");
        }
    }

    pub fn undo(&mut self) -> bool {
        if self.doc.undo() {
            self.ensure_selected_visible();
            self.recomposite();
            self.status = format!("Undo ({} left)", self.doc.undo_len());
            true
        } else {
            self.status = String::from("Nothing to undo");
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.doc.redo() {
            self.ensure_selected_visible();
            self.recomposite();
            self.status = format!("Redo ({} left)", self.doc.redo_len());
            true
        } else {
            self.status = String::from("Nothing to redo");
            false
        }
    }

    pub fn delete_selected(&mut self) -> bool {
        if self.doc.delete_selected() {
            self.ensure_selected_visible();
            self.recomposite();
            self.status = format!("Deleted annotation ({} remaining)", self.doc.annotations.len());
            true
        } else {
            self.status = String::from("No annotation selected");
            false
        }
    }

    pub fn clear_all(&mut self) -> bool {
        if self.doc.clear_annotations() {
            self.ann_scroll = 0;
            self.recomposite();
            self.status = String::from("Cleared all annotations");
            true
        } else {
            self.status = String::from("Canvas already clean");
            false
        }
    }

    pub fn nudge_selected(&mut self, dx: i32, dy: i32) -> bool {
        let Some(idx) = self.doc.selected_index() else {
            return false;
        };
        let w = self.doc.capture.width as i32;
        let h = self.doc.capture.height as i32;
        self.doc.push_undo();
        self.doc.annotations[idx].translate(dx, dy, w, h);
        self.recomposite();
        self.status = format!("Moved {}", self.doc.annotations[idx].summary());
        true
    }

    // ---- Viewport Coordinate Mapping (100% Integer) ----

    pub fn effective_zoom_pct(&self, canvas: Rect) -> i32 {
        if !self.zoom_fit {
            return self.zoom_pct.clamp(25, 300);
        }
        let avail_w = (canvas.width() - 24).max(32);
        let avail_h = (canvas.height() - 36).max(32);
        let iw = self.composite.width.max(1) as i32;
        let ih = self.composite.height.max(1) as i32;
        let zx = (avail_w * 100) / iw;
        let zy = (avail_h * 100) / ih;
        zx.min(zy).clamp(25, 250)
    }

    pub fn mockup_dst_rect(&self, canvas: Rect) -> Rect {
        let z = self.effective_zoom_pct(canvas);
        let dw = ((self.composite.width as i32 * z) / 100).max(16);
        let dh = ((self.composite.height as i32 * z) / 100).max(16);
        let left = canvas.left + (canvas.width() - dw) / 2;
        let top = canvas.top + (canvas.height() - 22 - dh) / 2;
        Rect::from_xywh(left, top, dw, dh)
    }

    /// Map a window pointer `(px, py)` to capture-image coordinates `(cx, cy)`.
    pub fn screen_to_capture(&self, px: i32, py: i32, canvas: Rect, clamp: bool) -> Option<(i32, i32)> {
        let dst = self.mockup_dst_rect(canvas);
        if dst.width() <= 0 || dst.height() <= 0 {
            return None;
        }
        let mx = ((px - dst.left) * self.composite.width as i32) / dst.width();
        let my = ((py - dst.top) * self.composite.height as i32) / dst.height();
        let (ox, oy) = self.doc.capture_origin_in_mockup();
        let cx = mx - ox;
        let cy = my - oy;
        let w = self.doc.capture.width as i32;
        let h = self.doc.capture.height as i32;
        if clamp {
            Some((cx.clamp(0, w - 1), cy.clamp(0, h - 1)))
        } else if cx >= 0 && cy >= 0 && cx < w && cy < h {
            Some((cx, cy))
        } else {
            None
        }
    }

    /// Map a capture-image point `(cx, cy)` back to window screen coordinates `(sx, sy)`.
    pub fn capture_to_screen(&self, cx: i32, cy: i32, canvas: Rect) -> (i32, i32) {
        let dst = self.mockup_dst_rect(canvas);
        let (ox, oy) = self.doc.capture_origin_in_mockup();
        let mx = ox + cx;
        let my = oy + cy;
        let sx = dst.left + (mx * dst.width()) / self.composite.width.max(1) as i32;
        let sy = dst.top + (my * dst.height()) / self.composite.height.max(1) as i32;
        (sx, sy)
    }

    pub fn zoom_in(&mut self, canvas: Rect) {
        let cur = self.effective_zoom_pct(canvas);
        self.zoom_fit = false;
        self.zoom_pct = ((cur / 25) * 25 + 25).clamp(25, 300);
        self.status = format!("Zoom {}%", self.zoom_pct);
    }

    pub fn zoom_out(&mut self, canvas: Rect) {
        let cur = self.effective_zoom_pct(canvas);
        self.zoom_fit = false;
        self.zoom_pct = (cur - 25).clamp(25, 300);
        self.status = format!("Zoom {}%", self.zoom_pct);
    }

    pub fn zoom_to_fit(&mut self) {
        self.zoom_fit = true;
        self.status = String::from("Zoom: Fit to Canvas");
    }

    // ---- Text Input Helpers ----

    pub fn push_filename_char(&mut self, ch: char) {
        let valid = ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.');
        if valid && self.filename.len() < 36 {
            self.filename.push(ch);
        }
    }

    pub fn pop_filename_char(&mut self) {
        self.filename.pop();
    }

    pub fn push_callout_char(&mut self, ch: char) {
        if (ch as u32) >= 0x20 && self.doc.callout_text.len() < 32 {
            self.doc.callout_text.push(ch);
        }
    }

    pub fn pop_callout_char(&mut self) {
        self.doc.callout_text.pop();
    }

    fn clean_stem(&self) -> String {
        let mut s = self.filename.trim();
        for ext in [".shot.json", ".png", ".pdf", ".bmp", ".ppm"] {
            if let Some(stripped) = s.strip_suffix(ext) {
                s = stripped;
                break;
            }
        }
        let clean: String = s
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            .take(32)
            .collect();
        if clean.is_empty() {
            String::from("annotated")
        } else {
            clean
        }
    }

    // ---- `/home` & `/home/Pictures` File Scanner & Loader ----

    pub fn scan_capture_files<F: FsBackend>(&mut self, fs: &F) {
        let mut found: Vec<CaptureFileEntry> = Vec::new();
        for dir in ["/home/Pictures", "/home"] {
            if let Ok(entries) = fs.list_dir(dir) {
                for ent in entries {
                    if ent.is_dir {
                        continue;
                    }
                    let low = ent.name.to_ascii_lowercase();
                    let badge = if low.ends_with(".png") {
                        "PNG"
                    } else if low.ends_with(".bmp") {
                        "BMP"
                    } else if low.ends_with(".ppm") {
                        "PPM"
                    } else if low.ends_with(".shot.json") {
                        "JSON"
                    } else {
                        continue;
                    };
                    let path = format!("{}/{}", dir, ent.name);
                    if !found.iter().any(|x| x.path == path) {
                        found.push(CaptureFileEntry {
                            name: ent.name,
                            path,
                            size: ent.size,
                            badge,
                        });
                    }
                }
            }
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        self.files = found;
        self.file_scroll = 0;
        self.status = format!("Scanned /home & Pictures: {} file(s)", self.files.len());
    }

    pub fn open_file_path<F: FsBackend>(&mut self, path: &str, fs: &F) -> Result<(), String> {
        let raw = fs.read_file(path, MAX_READ_BYTES)?;
        let low = path.to_ascii_lowercase();
        if low.ends_with(".shot.json") {
            let txt = core::str::from_utf8(&raw)
                .map_err(|_| String::from("Invalid UTF-8 in .shot.json"))?;
            import_shot_json(txt, &mut self.doc)?;
            if !self.doc.is_demo && !self.doc.source_path.is_empty() {
                if let Ok(img_bytes) = fs.read_file(&self.doc.source_path, MAX_READ_BYTES) {
                    if let Ok(img) = decode_image(&img_bytes) {
                        self.doc.capture = img;
                    }
                }
            }
            self.recomposite();
            self.status = format!(
                "Loaded {} ({} annotations)",
                path,
                self.doc.annotations.len()
            );
            return Ok(());
        }

        let img = decode_image(&raw)?;
        let fname = path.rsplit('/').next().unwrap_or(path);
        self.doc.capture = img;
        self.doc.source_name = String::from(fname);
        self.doc.source_path = String::from(path);
        self.doc.is_demo = false;
        self.doc.annotations.clear();
        self.doc.selected_id = None;
        self.doc.next_id = 1;
        self.doc.clear_history();
        self.ann_scroll = 0;
        self.recomposite();
        self.status = format!(
            "Loaded {} ({}x{})",
            fname, self.doc.capture.width, self.doc.capture.height
        );
        Ok(())
    }

    // ---- Exports (Composited PNG, A4 PDF 1.4, Lossless `.shot.json`) ----

    pub fn export_png<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let path = format!("/home/{}.png", self.clean_stem());
        let png = encode_png(&self.composite);
        fs.write_file(&path, &png)?;
        self.status = format!(
            "Exported {} ({}x{}, {} B)",
            path,
            self.composite.width,
            self.composite.height,
            png.len()
        );
        Ok(path)
    }

    pub fn export_pdf<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let path = format!("/home/{}.pdf", self.clean_stem());
        let pdf = export_annotated_pdf(&self.doc, &self.composite);
        fs.write_file(&path, &pdf)?;
        self.status = format!("Exported A4 PDF {} ({} B)", path, pdf.len());
        Ok(path)
    }

    pub fn save_shot_json<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let path = format!("/home/{}.shot.json", self.clean_stem());
        let json = export_shot_json(&self.doc);
        fs.write_file(&path, json.as_bytes())?;
        self.status = format!("Saved {} ({} B)", path, json.len());
        Ok(path)
    }

    // ---- Direct Semantic Annotation Command Execution ----

    /// Execute direct annotation commands (via Semantic UI `NID_CANVAS` `SetValue`):
    /// - `arrow x0 y0 x1 y1`
    /// - `step x y`
    /// - `rect x0 y0 x1 y1`
    /// - `highlight x0 y0 x1 y1`
    /// - `text x y <label...>`
    /// - `mosaic x0 y0 x1 y1`
    /// - `redact x0 y0 x1 y1`
    /// - `clear` | `reset`
    pub fn execute_annotation_command(&mut self, cmd: &str) -> Result<(), String> {
        let trimmed = cmd.trim();
        let mut parts = trimmed.split_whitespace();
        let verb = parts
            .next()
            .ok_or_else(|| String::from("Empty annotation command"))?
            .to_ascii_lowercase();

        let parse_i32 = |s: Option<&str>| -> Result<i32, String> {
            s.ok_or_else(|| String::from("Missing coordinate"))?
                .parse::<i32>()
                .map_err(|_| String::from("Invalid integer coordinate"))
        };

        match verb.as_str() {
            "clear" => {
                self.clear_all();
                Ok(())
            }
            "reset" => {
                self.reset_demo();
                Ok(())
            }
            "step" => {
                let x = parse_i32(parts.next())?;
                let y = parse_i32(parts.next())?;
                self.commit_drag_annotation(Tool::Step, x, y, x, y);
                Ok(())
            }
            "text" => {
                let x = parse_i32(parts.next())?;
                let y = parse_i32(parts.next())?;
                let rest: Vec<&str> = parts.collect();
                if !rest.is_empty() {
                    self.doc.callout_text = rest.join(" ");
                }
                self.commit_drag_annotation(Tool::Text, x, y, x, y);
                Ok(())
            }
            "arrow" | "rect" | "highlight" | "mosaic" | "redact" => {
                let tool = Tool::from_json_key(&verb).unwrap_or(Tool::Arrow);
                let x0 = parse_i32(parts.next())?;
                let y0 = parse_i32(parts.next())?;
                let x1 = parse_i32(parts.next())?;
                let y1 = parse_i32(parts.next())?;
                self.commit_drag_annotation(tool, x0, y0, x1, y1);
                Ok(())
            }
            _ => Err(format!("Unknown annotation command: {verb}")),
        }
    }
}
