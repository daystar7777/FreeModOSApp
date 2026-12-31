//! Publication editing engine, deterministic `900x600` layout geometry,
//! pointer drag/resize handles, 24-level Undo/Redo, and `FsBackend` I/O.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use app_semantic::{LogActor, SemanticLogger};
use gui_core::Rect;
use studio_io::FsBackend;

use crate::{
    export::{export_pdf, export_png, export_svg, parse_dpub, serialize_dpub},
    model::{
        Frame, FrameKind, ImageMotif, Page, PagePreset, Publication, Rgb, TextAlign, TextStyle,
        ViewMode, EDITORIAL_SWATCHES,
    },
};

pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;
pub const WIN_X: i32 = 58;
pub const WIN_Y: i32 = 42;

pub const PAGE_VISIBLE: usize = 4;
pub const FRAME_VISIBLE: usize = 4;
pub const FILES_VISIBLE: usize = 8;
pub const MAX_UNDO: usize = 24;
pub const MAX_FILE_READ_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Frame,
    Layout,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FrameText,
    MasterHeader,
    MasterFooter,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorTarget {
    Text,
    Fill,
    Stroke,
}

impl ColorTarget {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Fill => "Fill",
            Self::Stroke => "Stroke",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Text => Self::Fill,
            Self::Fill => Self::Stroke,
            Self::Stroke => Self::Text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    Move,
    ResizeSE,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragState {
    pub mode: DragMode,
    pub page_idx: usize,
    pub frame_idx: usize,
    pub page_rect: Rect,
    pub start_sx: i32,
    pub start_sy: i32,
    pub orig_x: i32,
    pub orig_y: i32,
    pub orig_w: i32,
    pub orig_h: i32,
    pub snapshot_pushed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeDpubFile {
    pub name: String,
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingIo {
    RefreshFiles,
    LoadDpub(String),
    SaveDpub(String),
    ExportPdf(String),
    ExportSvg(String),
    ExportPng(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    // Top Toolbar (16 buttons)
    BtnNew,
    BtnSave,
    BtnPdf,
    BtnSvg,
    BtnPng,
    BtnAddPage,
    BtnDupPage,
    BtnDelPage,
    BtnViewMode,
    BtnGuides,
    BtnCrop,
    BtnPreset,
    BtnCols,
    BtnUndo,
    BtnRedo,
    BtnMaster,

    // Left Sidebar (Pages + Add Frame Palette)
    BtnPageUp,
    BtnPageDown,
    PageCard(usize),
    BtnPagesPrev,
    BtnPagesNext,
    BtnAddText,
    BtnAddShape,
    BtnAddQuote,
    BtnAddImage,
    BtnAddRule,

    // Center Canvas
    Canvas,

    // Right Inspector Tabs
    TabFrame,
    TabLayout,
    TabFiles,

    // Frame Inspector Tab
    FrameRow(usize),
    FrameTextInput,
    BtnStyle,
    BtnAlignL,
    BtnAlignC,
    BtnAlignR,
    BtnLinkFlow,
    BtnColorTarget,
    BtnZDown,
    BtnZUp,
    Swatch(usize),
    BtnMoveL,
    BtnMoveU,
    BtnMoveD,
    BtnMoveR,
    BtnWDec,
    BtnWInc,
    BtnHDec,
    BtnHInc,
    BtnSnapCol,
    BtnDupFrame,
    BtnDelFrame,

    // Layout / Master Page Inspector Tab
    ChkMaster,
    InputMasterHdr,
    InputMasterFtr,
    ChkFolio,
    BtnPresetA4,
    BtnPresetLetter,
    BtnPresetMag,
    BtnCol1,
    BtnCol2,
    BtnCol3,
    BtnMarginDec,
    BtnMarginInc,
    BtnGutterDec,
    BtnGutterInc,
    ChkGuides,
    ChkCrop,
    ChkSpread,

    // Files Inspector Tab
    InputFilePath,
    BtnFilesSave,
    BtnFilesPdf,
    BtnFilesSvg,
    BtnFilesPng,
    BtnFilesRefresh,
    FileRow(usize),
}

/// Deterministic `900 x 600` window-local layout geometry.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub toolbar: Rect,
    pub btn_new: Rect,
    pub btn_save: Rect,
    pub btn_pdf: Rect,
    pub btn_svg: Rect,
    pub btn_png: Rect,
    pub btn_add_page: Rect,
    pub btn_dup_page: Rect,
    pub btn_del_page: Rect,
    pub btn_view_mode: Rect,
    pub btn_guides: Rect,
    pub btn_crop: Rect,
    pub btn_preset: Rect,
    pub btn_cols: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,
    pub btn_master: Rect,

    pub sidebar: Rect,
    pub pages_hdr: Rect,
    pub btn_page_up: Rect,
    pub btn_page_down: Rect,
    pub btn_pages_prev: Rect,
    pub btn_pages_next: Rect,
    pub btn_add_text: Rect,
    pub btn_add_shape: Rect,
    pub btn_add_quote: Rect,
    pub btn_add_image: Rect,
    pub btn_add_rule: Rect,

    pub stage: Rect,
    pub stage_bar: Rect,
    pub canvas_viewport: Rect,

    pub inspector: Rect,
    pub tab_frame: Rect,
    pub tab_layout: Rect,
    pub tab_files: Rect,

    // Frame tab
    pub frame_text_hdr: Rect,
    pub frame_text_input: Rect,
    pub btn_style: Rect,
    pub btn_align_l: Rect,
    pub btn_align_c: Rect,
    pub btn_align_r: Rect,
    pub btn_link_flow: Rect,
    pub btn_color_target: Rect,
    pub btn_z_down: Rect,
    pub btn_z_up: Rect,
    pub btn_move_l: Rect,
    pub btn_move_u: Rect,
    pub btn_move_d: Rect,
    pub btn_move_r: Rect,
    pub btn_w_dec: Rect,
    pub btn_w_inc: Rect,
    pub btn_h_dec: Rect,
    pub btn_h_inc: Rect,
    pub btn_snap_col: Rect,
    pub btn_dup_frame: Rect,
    pub btn_del_frame: Rect,

    // Layout tab
    pub chk_master: Rect,
    pub input_master_hdr: Rect,
    pub input_master_ftr: Rect,
    pub chk_folio: Rect,
    pub btn_preset_a4: Rect,
    pub btn_preset_letter: Rect,
    pub btn_preset_mag: Rect,
    pub btn_col_1: Rect,
    pub btn_col_2: Rect,
    pub btn_col_3: Rect,
    pub btn_margin_dec: Rect,
    pub btn_margin_inc: Rect,
    pub btn_gutter_dec: Rect,
    pub btn_gutter_inc: Rect,
    pub chk_guides: Rect,
    pub chk_crop: Rect,
    pub chk_spread: Rect,

    // Files tab
    pub input_file_path: Rect,
    pub btn_files_save: Rect,
    pub btn_files_pdf: Rect,
    pub btn_files_svg: Rect,
    pub btn_files_png: Rect,
    pub btn_files_refresh: Rect,

    pub status_bar: Rect,
}

impl Layout {
    pub const fn compute() -> Self {
        Self {
            toolbar: Rect::from_xywh(0, 32, WIN_W, 36),
            btn_new: Rect::from_xywh(6, 37, 40, 26),
            btn_save: Rect::from_xywh(50, 37, 46, 26),
            btn_pdf: Rect::from_xywh(100, 37, 42, 26),
            btn_svg: Rect::from_xywh(146, 37, 42, 26),
            btn_png: Rect::from_xywh(192, 37, 42, 26),
            btn_add_page: Rect::from_xywh(244, 37, 48, 26),
            btn_dup_page: Rect::from_xywh(296, 37, 42, 26),
            btn_del_page: Rect::from_xywh(342, 37, 40, 26),
            btn_view_mode: Rect::from_xywh(392, 37, 64, 26),
            btn_guides: Rect::from_xywh(460, 37, 62, 26),
            btn_crop: Rect::from_xywh(526, 37, 50, 26),
            btn_preset: Rect::from_xywh(586, 37, 68, 26),
            btn_cols: Rect::from_xywh(658, 37, 54, 26),
            btn_undo: Rect::from_xywh(722, 37, 48, 26),
            btn_redo: Rect::from_xywh(774, 37, 48, 26),
            btn_master: Rect::from_xywh(826, 37, 68, 26),

            sidebar: Rect::from_xywh(0, 68, 152, 506),
            pages_hdr: Rect::from_xywh(8, 73, 82, 22),
            btn_page_up: Rect::from_xywh(94, 73, 24, 22),
            btn_page_down: Rect::from_xywh(122, 73, 24, 22),
            btn_pages_prev: Rect::from_xywh(8, 412, 65, 22),
            btn_pages_next: Rect::from_xywh(79, 412, 65, 22),
            btn_add_text: Rect::from_xywh(8, 460, 65, 28),
            btn_add_shape: Rect::from_xywh(79, 460, 65, 28),
            btn_add_quote: Rect::from_xywh(8, 494, 65, 28),
            btn_add_image: Rect::from_xywh(79, 494, 65, 28),
            btn_add_rule: Rect::from_xywh(8, 528, 136, 28),

            stage: Rect::from_xywh(152, 68, 512, 506),
            stage_bar: Rect::from_xywh(160, 72, 496, 22),
            canvas_viewport: Rect::from_xywh(160, 98, 496, 468),

            inspector: Rect::from_xywh(664, 68, 236, 506),
            tab_frame: Rect::from_xywh(672, 74, 72, 26),
            tab_layout: Rect::from_xywh(746, 74, 72, 26),
            tab_files: Rect::from_xywh(820, 74, 72, 26),

            frame_text_hdr: Rect::from_xywh(672, 206, 220, 16),
            frame_text_input: Rect::from_xywh(672, 224, 220, 72),
            btn_style: Rect::from_xywh(672, 302, 82, 24),
            btn_align_l: Rect::from_xywh(758, 302, 26, 24),
            btn_align_c: Rect::from_xywh(786, 302, 26, 24),
            btn_align_r: Rect::from_xywh(814, 302, 26, 24),
            btn_link_flow: Rect::from_xywh(844, 302, 48, 24),
            btn_color_target: Rect::from_xywh(672, 332, 108, 22),
            btn_z_down: Rect::from_xywh(786, 332, 50, 22),
            btn_z_up: Rect::from_xywh(840, 332, 52, 22),
            btn_move_l: Rect::from_xywh(672, 412, 52, 24),
            btn_move_u: Rect::from_xywh(728, 412, 52, 24),
            btn_move_d: Rect::from_xywh(784, 412, 52, 24),
            btn_move_r: Rect::from_xywh(840, 412, 52, 24),
            btn_w_dec: Rect::from_xywh(672, 442, 52, 24),
            btn_w_inc: Rect::from_xywh(728, 442, 52, 24),
            btn_h_dec: Rect::from_xywh(784, 442, 52, 24),
            btn_h_inc: Rect::from_xywh(840, 442, 52, 24),
            btn_snap_col: Rect::from_xywh(672, 472, 108, 24),
            btn_dup_frame: Rect::from_xywh(784, 472, 108, 24),
            btn_del_frame: Rect::from_xywh(672, 532, 220, 28),

            chk_master: Rect::from_xywh(672, 108, 220, 24),
            input_master_hdr: Rect::from_xywh(672, 156, 220, 28),
            input_master_ftr: Rect::from_xywh(672, 208, 220, 28),
            chk_folio: Rect::from_xywh(672, 244, 220, 24),
            btn_preset_a4: Rect::from_xywh(672, 296, 70, 26),
            btn_preset_letter: Rect::from_xywh(746, 296, 70, 26),
            btn_preset_mag: Rect::from_xywh(820, 296, 72, 26),
            btn_col_1: Rect::from_xywh(672, 350, 70, 26),
            btn_col_2: Rect::from_xywh(746, 350, 70, 26),
            btn_col_3: Rect::from_xywh(820, 350, 72, 26),
            btn_margin_dec: Rect::from_xywh(672, 396, 52, 24),
            btn_margin_inc: Rect::from_xywh(728, 396, 52, 24),
            btn_gutter_dec: Rect::from_xywh(784, 396, 52, 24),
            btn_gutter_inc: Rect::from_xywh(840, 396, 52, 24),
            chk_guides: Rect::from_xywh(672, 434, 220, 26),
            chk_crop: Rect::from_xywh(672, 466, 220, 26),
            chk_spread: Rect::from_xywh(672, 498, 220, 26),

            input_file_path: Rect::from_xywh(672, 126, 220, 28),
            btn_files_save: Rect::from_xywh(672, 162, 108, 26),
            btn_files_pdf: Rect::from_xywh(784, 162, 108, 26),
            btn_files_svg: Rect::from_xywh(672, 194, 108, 26),
            btn_files_png: Rect::from_xywh(784, 194, 108, 26),
            btn_files_refresh: Rect::from_xywh(818, 226, 74, 24),

            status_bar: Rect::from_xywh(0, 574, WIN_W, 26),
        }
    }

    pub const fn page_card(&self, vis: usize) -> Rect {
        Rect::from_xywh(8, 100 + (vis as i32) * 78, 136, 72)
    }

    pub const fn frame_row(&self, vis: usize) -> Rect {
        Rect::from_xywh(672, 106 + (vis as i32) * 25, 220, 22)
    }

    pub const fn swatch(&self, idx: usize) -> Rect {
        Rect::from_xywh(672 + (idx as i32) * 37, 360, 33, 24)
    }

    pub const fn file_row(&self, vis: usize) -> Rect {
        Rect::from_xywh(672, 258 + (vis as i32) * 36, 220, 30)
    }

    /// Reserved non-overlapping Semantic Control v3 `NID_APP_CTL` rect inside titlebar.
    pub const fn app_control_rect(&self) -> Rect {
        Rect::from_xywh(8, 4, WIN_W - 88, 24)
    }

    /// Left sidebar pages `Role::ScrollArea` container rect.
    pub const fn page_list_rect(&self) -> Rect {
        Rect::from_xywh(6, 98, 140, 310)
    }

    /// Frame inspector `Role::ScrollArea` container rect.
    pub const fn frame_list_rect(&self) -> Rect {
        Rect::from_xywh(672, 104, 220, 100)
    }

    /// Files inspector `Role::List` container rect.
    pub const fn file_list_rect(&self) -> Rect {
        Rect::from_xywh(672, 254, 220, 294)
    }

    /// Layout tab margin slider rect (above M-/M+ buttons).
    pub const fn margin_slider_rect(&self) -> Rect {
        Rect::from_xywh(672, 378, 108, 16)
    }

    /// Layout tab gutter slider rect (above G-/G+ buttons).
    pub const fn gutter_slider_rect(&self) -> Rect {
        Rect::from_xywh(784, 378, 108, 16)
    }

    /// Compute exact screen rectangles for the currently displayed page(s) inside `canvas_viewport`.
    pub fn page_slots(
        &self,
        pub_doc: &Publication,
        current_page: usize,
        view_mode: ViewMode,
    ) -> Vec<(usize, Rect)> {
        let indices = pub_doc.spread_indices(current_page, view_mode);
        let (pw, ph) = pub_doc.page_size_pt();
        let vp = self.canvas_viewport;
        let pad = if pub_doc.guides.show_crop_marks { 22 } else { 14 };
        let avail_w = (vp.width() - pad * 2).max(40);
        let avail_h = (vp.height() - pad * 2).max(40);

        let count = indices.len().max(1) as i32;
        let total_pt_w = pw * count;
        let total_pt_h = ph;

        // Fit `(total_pt_w, total_pt_h)` inside `(avail_w, avail_h)` using exact integer ratios
        let (draw_w, draw_h) = if (avail_w as i64) * (total_pt_h as i64)
            <= (avail_h as i64) * (total_pt_w as i64)
        {
            let dw = avail_w;
            let dh = ((dw as i64 * total_pt_h as i64) / total_pt_w as i64) as i32;
            (dw, dh.max(24))
        } else {
            let dh = avail_h;
            let dw = ((dh as i64 * total_pt_w as i64) / total_pt_h as i64) as i32;
            (dw.max(24), dh)
        };

        let single_w = (draw_w / count).max(20);
        let start_x = vp.left + (vp.width() - single_w * count) / 2;
        let start_y = vp.top + (vp.height() - draw_h) / 2;

        let mut out = Vec::with_capacity(indices.len());
        for (slot, &pi) in indices.iter().enumerate() {
            let rx = start_x + (slot as i32) * single_w;
            out.push((pi, Rect::from_xywh(rx, start_y, single_w, draw_h)));
        }
        out
    }

    /// Map page-point rectangle `(x, y, w, h)` onto a screen `page_rect`.
    pub fn map_pt_rect(page_rect: Rect, pw: i32, ph: i32, x: i32, y: i32, w: i32, h: i32) -> Rect {
        let sx = page_rect.left + ((x as i64 * page_rect.width() as i64) / pw.max(1) as i64) as i32;
        let sy = page_rect.top + ((y as i64 * page_rect.height() as i64) / ph.max(1) as i64) as i32;
        let sw = ((w as i64 * page_rect.width() as i64) / pw.max(1) as i64).max(3) as i32;
        let sh = ((h as i64 * page_rect.height() as i64) / ph.max(1) as i64).max(2) as i32;
        Rect::from_xywh(sx, sy, sw, sh)
    }

    /// Hit test window coordinates against all interactive widgets.
    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        tab: InspectorTab,
        vis_pages: usize,
        vis_frames: usize,
        vis_files: usize,
    ) -> Option<HitTarget> {
        let toolbar_hits = [
            (self.btn_new, HitTarget::BtnNew),
            (self.btn_save, HitTarget::BtnSave),
            (self.btn_pdf, HitTarget::BtnPdf),
            (self.btn_svg, HitTarget::BtnSvg),
            (self.btn_png, HitTarget::BtnPng),
            (self.btn_add_page, HitTarget::BtnAddPage),
            (self.btn_dup_page, HitTarget::BtnDupPage),
            (self.btn_del_page, HitTarget::BtnDelPage),
            (self.btn_view_mode, HitTarget::BtnViewMode),
            (self.btn_guides, HitTarget::BtnGuides),
            (self.btn_crop, HitTarget::BtnCrop),
            (self.btn_preset, HitTarget::BtnPreset),
            (self.btn_cols, HitTarget::BtnCols),
            (self.btn_undo, HitTarget::BtnUndo),
            (self.btn_redo, HitTarget::BtnRedo),
            (self.btn_master, HitTarget::BtnMaster),
        ];
        for (r, t) in toolbar_hits {
            if r.contains_point(x, y) {
                return Some(t);
            }
        }

        // Left sidebar
        if self.btn_page_up.contains_point(x, y) {
            return Some(HitTarget::BtnPageUp);
        }
        if self.btn_page_down.contains_point(x, y) {
            return Some(HitTarget::BtnPageDown);
        }
        for vis in 0..vis_pages.min(PAGE_VISIBLE) {
            if self.page_card(vis).contains_point(x, y) {
                return Some(HitTarget::PageCard(vis));
            }
        }
        for (r, t) in [
            (self.btn_pages_prev, HitTarget::BtnPagesPrev),
            (self.btn_pages_next, HitTarget::BtnPagesNext),
            (self.btn_add_text, HitTarget::BtnAddText),
            (self.btn_add_shape, HitTarget::BtnAddShape),
            (self.btn_add_quote, HitTarget::BtnAddQuote),
            (self.btn_add_image, HitTarget::BtnAddImage),
            (self.btn_add_rule, HitTarget::BtnAddRule),
        ] {
            if r.contains_point(x, y) {
                return Some(t);
            }
        }

        // Center stage canvas
        if self.canvas_viewport.contains_point(x, y) {
            return Some(HitTarget::Canvas);
        }

        // Inspector tabs
        if self.tab_frame.contains_point(x, y) {
            return Some(HitTarget::TabFrame);
        }
        if self.tab_layout.contains_point(x, y) {
            return Some(HitTarget::TabLayout);
        }
        if self.tab_files.contains_point(x, y) {
            return Some(HitTarget::TabFiles);
        }

        match tab {
            InspectorTab::Frame => {
                for vis in 0..vis_frames.min(FRAME_VISIBLE) {
                    if self.frame_row(vis).contains_point(x, y) {
                        return Some(HitTarget::FrameRow(vis));
                    }
                }
                if self.frame_text_input.contains_point(x, y) {
                    return Some(HitTarget::FrameTextInput);
                }
                for (r, t) in [
                    (self.btn_style, HitTarget::BtnStyle),
                    (self.btn_align_l, HitTarget::BtnAlignL),
                    (self.btn_align_c, HitTarget::BtnAlignC),
                    (self.btn_align_r, HitTarget::BtnAlignR),
                    (self.btn_link_flow, HitTarget::BtnLinkFlow),
                    (self.btn_color_target, HitTarget::BtnColorTarget),
                    (self.btn_z_down, HitTarget::BtnZDown),
                    (self.btn_z_up, HitTarget::BtnZUp),
                    (self.btn_move_l, HitTarget::BtnMoveL),
                    (self.btn_move_u, HitTarget::BtnMoveU),
                    (self.btn_move_d, HitTarget::BtnMoveD),
                    (self.btn_move_r, HitTarget::BtnMoveR),
                    (self.btn_w_dec, HitTarget::BtnWDec),
                    (self.btn_w_inc, HitTarget::BtnWInc),
                    (self.btn_h_dec, HitTarget::BtnHDec),
                    (self.btn_h_inc, HitTarget::BtnHInc),
                    (self.btn_snap_col, HitTarget::BtnSnapCol),
                    (self.btn_dup_frame, HitTarget::BtnDupFrame),
                    (self.btn_del_frame, HitTarget::BtnDelFrame),
                ] {
                    if r.contains_point(x, y) {
                        return Some(t);
                    }
                }
                for i in 0..6 {
                    if self.swatch(i).contains_point(x, y) {
                        return Some(HitTarget::Swatch(i));
                    }
                }
            }
            InspectorTab::Layout => {
                for (r, t) in [
                    (self.chk_master, HitTarget::ChkMaster),
                    (self.input_master_hdr, HitTarget::InputMasterHdr),
                    (self.input_master_ftr, HitTarget::InputMasterFtr),
                    (self.chk_folio, HitTarget::ChkFolio),
                    (self.btn_preset_a4, HitTarget::BtnPresetA4),
                    (self.btn_preset_letter, HitTarget::BtnPresetLetter),
                    (self.btn_preset_mag, HitTarget::BtnPresetMag),
                    (self.btn_col_1, HitTarget::BtnCol1),
                    (self.btn_col_2, HitTarget::BtnCol2),
                    (self.btn_col_3, HitTarget::BtnCol3),
                    (self.btn_margin_dec, HitTarget::BtnMarginDec),
                    (self.btn_margin_inc, HitTarget::BtnMarginInc),
                    (self.btn_gutter_dec, HitTarget::BtnGutterDec),
                    (self.btn_gutter_inc, HitTarget::BtnGutterInc),
                    (self.chk_guides, HitTarget::ChkGuides),
                    (self.chk_crop, HitTarget::ChkCrop),
                    (self.chk_spread, HitTarget::ChkSpread),
                ] {
                    if r.contains_point(x, y) {
                        return Some(t);
                    }
                }
            }
            InspectorTab::Files => {
                for (r, t) in [
                    (self.input_file_path, HitTarget::InputFilePath),
                    (self.btn_files_save, HitTarget::BtnFilesSave),
                    (self.btn_files_pdf, HitTarget::BtnFilesPdf),
                    (self.btn_files_svg, HitTarget::BtnFilesSvg),
                    (self.btn_files_png, HitTarget::BtnFilesPng),
                    (self.btn_files_refresh, HitTarget::BtnFilesRefresh),
                ] {
                    if r.contains_point(x, y) {
                        return Some(t);
                    }
                }
                for vis in 0..vis_files.min(FILES_VISIBLE) {
                    if self.file_row(vis).contains_point(x, y) {
                        return Some(HitTarget::FileRow(vis));
                    }
                }
            }
        }
        None
    }
}

#[derive(Debug, Clone)]
struct UndoSnapshot {
    pub_doc: Publication,
    current_page: usize,
    selected_frame: Option<usize>,
}

/// Core state machine and editing engine for DesignStudio Pro.
pub struct DesignEngine {
    pub pub_doc: Publication,
    pub current_page: usize,
    pub selected_frame: Option<usize>,
    pub view_mode: ViewMode,
    pub inspector_tab: InspectorTab,
    pub focus: FocusField,
    pub color_target: ColorTarget,
    pub page_scroll: usize,
    pub frame_scroll: usize,
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
    pub drag: Option<DragState>,
    pub dirty: bool,
    pub file_path: String,
    pub home_files: Vec<HomeDpubFile>,
    pub status_msg: String,
    pub status_kind: StatusKind,
    pub sem_log: SemanticLogger,
    pub clock_ms: u64,
    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

impl DesignEngine {
    pub fn new() -> Self {
        let pub_doc = Publication::showcase();
        Self {
            pub_doc,
            current_page: 0,
            selected_frame: Some(2), // Select Cover Display Masthead initially
            view_mode: ViewMode::Single,
            inspector_tab: InspectorTab::Frame,
            focus: FocusField::None,
            color_target: ColorTarget::Text,
            page_scroll: 0,
            frame_scroll: 0,
            hover: None,
            pressed: None,
            drag: None,
            dirty: false,
            file_path: String::from("/home/magazine.dpub"),
            home_files: Vec::new(),
            status_msg: String::from("Ready — FreeModOS Editorial Magazine (4 pages, Magazine 540x720pt)"),
            status_kind: StatusKind::Info,
            sem_log: SemanticLogger::new("designstudio"),
            clock_ms: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.clock_ms = ts_ms;
    }

    pub const fn layout(&self) -> Layout {
        Layout::compute()
    }

    pub fn page_count(&self) -> usize {
        self.pub_doc.pages.len()
    }

    pub fn active_page(&self) -> &Page {
        let idx = self.current_page.min(self.pub_doc.pages.len().saturating_sub(1));
        &self.pub_doc.pages[idx]
    }

    pub fn active_page_mut(&mut self) -> &mut Page {
        let idx = self.current_page.min(self.pub_doc.pages.len().saturating_sub(1));
        &mut self.pub_doc.pages[idx]
    }

    pub fn active_frame(&self) -> Option<&Frame> {
        let idx = self.selected_frame?;
        self.active_page().frames.get(idx)
    }

    pub fn active_frame_mut(&mut self) -> Option<&mut Frame> {
        let idx = self.selected_frame?;
        self.active_page_mut().frames.get_mut(idx)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn set_status(&mut self, kind: StatusKind, msg: impl Into<String>) {
        self.status_kind = kind;
        self.status_msg = msg.into();
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnapshot {
            pub_doc: self.pub_doc.clone(),
            current_page: self.current_page,
            selected_frame: self.selected_frame,
        });
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(UndoSnapshot {
            pub_doc: self.pub_doc.clone(),
            current_page: self.current_page,
            selected_frame: self.selected_frame,
        });
        self.pub_doc = snap.pub_doc;
        self.current_page = snap.current_page.min(self.page_count().saturating_sub(1));
        self.selected_frame = snap.selected_frame;
        self.clamp_selection();
        self.set_status(StatusKind::Info, "Undo applied");
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo_stack.pop() else {
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnapshot {
            pub_doc: self.pub_doc.clone(),
            current_page: self.current_page,
            selected_frame: self.selected_frame,
        });
        self.pub_doc = snap.pub_doc;
        self.current_page = snap.current_page.min(self.page_count().saturating_sub(1));
        self.selected_frame = snap.selected_frame;
        self.clamp_selection();
        self.set_status(StatusKind::Info, "Redo applied");
        true
    }

    fn clamp_selection(&mut self) {
        let pc = self.page_count();
        if self.current_page >= pc {
            self.current_page = pc.saturating_sub(1);
        }
        if self.current_page < self.page_scroll {
            self.page_scroll = self.current_page;
        } else if self.current_page >= self.page_scroll + PAGE_VISIBLE {
            self.page_scroll = self.current_page + 1 - PAGE_VISIBLE;
        }
        let fc = self.active_page().frames.len();
        if fc == 0 {
            self.selected_frame = None;
            self.frame_scroll = 0;
        } else {
            let sf = self.selected_frame.unwrap_or(0).min(fc - 1);
            self.selected_frame = Some(sf);
            if sf < self.frame_scroll {
                self.frame_scroll = sf;
            } else if sf >= self.frame_scroll + FRAME_VISIBLE {
                self.frame_scroll = sf + 1 - FRAME_VISIBLE;
            }
        }
    }

    // --- Page & View Operations ---

    pub fn new_publication(&mut self) {
        self.push_undo();
        self.pub_doc = Publication::new_blank(self.pub_doc.preset);
        self.current_page = 0;
        self.selected_frame = Some(0);
        self.focus = FocusField::None;
        self.clamp_selection();
        self.set_status(StatusKind::Info, "Created new blank publication");
    }

    pub fn select_page(&mut self, idx: usize) -> bool {
        if idx >= self.page_count() {
            return false;
        }
        self.current_page = idx;
        self.frame_scroll = 0;
        self.selected_frame = if self.pub_doc.pages[idx].frames.is_empty() {
            None
        } else {
            Some(0)
        };
        self.clamp_selection();
        self.set_status(
            StatusKind::Info,
            format!("Page {} / {} — {}", idx + 1, self.page_count(), self.pub_doc.pages[idx].label),
        );
        true
    }

    pub fn prev_page(&mut self) -> bool {
        if self.current_page > 0 {
            self.select_page(self.current_page - 1)
        } else {
            false
        }
    }

    pub fn next_page(&mut self) -> bool {
        if self.current_page + 1 < self.page_count() {
            self.select_page(self.current_page + 1)
        } else {
            false
        }
    }

    pub fn add_page(&mut self) {
        self.push_undo();
        let pid = self.pub_doc.alloc_id();
        let num = self.page_count() + 1;
        let (pw, ph) = self.pub_doc.page_size_pt();
        let cols = self.pub_doc.guides.column_rects(pw, ph, Publication::is_verso_page(self.current_page + 1));
        let (mx, my, mw, _) = self.pub_doc.guides.margin_box(pw, ph, Publication::is_verso_page(self.current_page + 1));
        let c0 = cols[0];
        let mut page = Page::new_blank(pid, &format!("Page {num}"));
        let h_id = self.pub_doc.alloc_id();
        let b_id = self.pub_doc.alloc_id();
        page.frames.push(Frame {
            id: h_id,
            kind: FrameKind::Text,
            x: mx,
            y: my + 8,
            w: mw,
            h: 40,
            text: format!("SECTION HEADING — PAGE {num}"),
            style: TextStyle::Heading,
            align: TextAlign::Left,
            fill: None,
            stroke: None,
            text_color: Rgb::new(24, 24, 27),
            stroke_width_pt: 0,
            next_frame_id: None,
            motif: ImageMotif::PlaceholderCross,
        });
        page.frames.push(Frame {
            id: b_id,
            kind: FrameKind::Text,
            x: c0.0,
            y: my + 56,
            w: c0.2,
            h: 240,
            text: String::from("New editorial column frame. Edit copy or link to another column."),
            style: TextStyle::Body,
            align: TextAlign::Left,
            fill: None,
            stroke: Some(Rgb::new(226, 232, 240)),
            text_color: Rgb::new(39, 39, 42),
            stroke_width_pt: 1,
            next_frame_id: None,
            motif: ImageMotif::PlaceholderCross,
        });
        let insert_at = self.current_page + 1;
        self.pub_doc.pages.insert(insert_at, page);
        self.current_page = insert_at;
        self.selected_frame = Some(0);
        self.clamp_selection();
        self.set_status(StatusKind::Success, format!("Added Page {}", insert_at + 1));
    }

    pub fn duplicate_page(&mut self) {
        self.push_undo();
        let mut copy = self.active_page().clone();
        copy.id = self.pub_doc.alloc_id();
        copy.label = format!("{} (Copy)", copy.label);
        for f in &mut copy.frames {
            f.id = self.pub_doc.alloc_id();
            f.next_frame_id = None;
        }
        let insert_at = self.current_page + 1;
        self.pub_doc.pages.insert(insert_at, copy);
        self.current_page = insert_at;
        self.clamp_selection();
        self.set_status(StatusKind::Success, format!("Duplicated page to #{}", insert_at + 1));
    }

    pub fn delete_page(&mut self) -> bool {
        if self.page_count() <= 1 {
            self.set_status(StatusKind::Warning, "Cannot delete the last remaining page");
            return false;
        }
        self.push_undo();
        self.pub_doc.pages.remove(self.current_page);
        if self.current_page >= self.page_count() {
            self.current_page = self.page_count() - 1;
        }
        self.clamp_selection();
        self.set_status(StatusKind::Info, format!("Deleted page ({} left)", self.page_count()));
        true
    }

    pub fn move_page_up(&mut self) -> bool {
        if self.current_page == 0 {
            return false;
        }
        self.push_undo();
        self.pub_doc.pages.swap(self.current_page, self.current_page - 1);
        self.current_page -= 1;
        self.clamp_selection();
        self.set_status(StatusKind::Info, format!("Moved page to #{}", self.current_page + 1));
        true
    }

    pub fn move_page_down(&mut self) -> bool {
        if self.current_page + 1 >= self.page_count() {
            return false;
        }
        self.push_undo();
        self.pub_doc.pages.swap(self.current_page, self.current_page + 1);
        self.current_page += 1;
        self.clamp_selection();
        self.set_status(StatusKind::Info, format!("Moved page to #{}", self.current_page + 1));
        true
    }

    pub fn toggle_view_mode(&mut self) {
        self.view_mode = self.view_mode.toggle();
        self.set_status(StatusKind::Info, format!("View mode: {}", self.view_mode.name()));
    }

    pub fn toggle_guides(&mut self) {
        self.pub_doc.guides.show_guides = !self.pub_doc.guides.show_guides;
        self.set_status(
            StatusKind::Info,
            if self.pub_doc.guides.show_guides {
                "Margin & column guides ON"
            } else {
                "Margin & column guides OFF"
            },
        );
    }

    pub fn toggle_crop_marks(&mut self) {
        self.pub_doc.guides.show_crop_marks = !self.pub_doc.guides.show_crop_marks;
        self.set_status(
            StatusKind::Info,
            if self.pub_doc.guides.show_crop_marks {
                "Bleed & printer crop marks ON"
            } else {
                "Bleed & printer crop marks OFF"
            },
        );
    }

    pub fn toggle_master_page(&mut self) {
        self.push_undo();
        self.pub_doc.master.enabled = !self.pub_doc.master.enabled;
        self.set_status(
            StatusKind::Info,
            if self.pub_doc.master.enabled {
                "Master Page enabled on all pages"
            } else {
                "Master Page hidden"
            },
        );
    }

    pub fn toggle_master_folio(&mut self) {
        self.push_undo();
        self.pub_doc.master.show_folio = !self.pub_doc.master.show_folio;
        self.set_status(
            StatusKind::Info,
            if self.pub_doc.master.show_folio {
                "Auto folio page numbers ON"
            } else {
                "Auto folio page numbers OFF"
            },
        );
    }

    pub fn set_preset(&mut self, preset: PagePreset) {
        if self.pub_doc.preset == preset {
            return;
        }
        self.push_undo();
        self.pub_doc.preset = preset;
        let (pw, ph) = preset.dimensions_pt();
        self.set_status(StatusKind::Info, format!("Page preset: {} ({}x{}pt)", preset.name(), pw, ph));
    }

    pub fn cycle_preset(&mut self) {
        let next = self.pub_doc.preset.next();
        self.set_preset(next);
    }

    pub fn set_columns(&mut self, cols: u8) {
        self.push_undo();
        self.pub_doc.guides.columns = cols.clamp(1, 3);
        self.set_status(
            StatusKind::Info,
            format!("Column grid: {} column(s), gutter {}pt", self.pub_doc.guides.columns, self.pub_doc.guides.gutter),
        );
    }

    pub fn cycle_columns(&mut self) {
        self.push_undo();
        self.pub_doc.guides.cycle_columns();
        self.set_status(
            StatusKind::Info,
            format!("Column grid: {} column(s)", self.pub_doc.guides.columns),
        );
    }

    pub fn adjust_margins(&mut self, delta: i32) {
        let target = (self.pub_doc.guides.margin_top + delta).clamp(24, 96);
        self.set_margins(target);
    }

    pub fn set_margins(&mut self, val: i32) {
        self.push_undo();
        let m = val.clamp(24, 96);
        let (mt, mi, mo) = {
            let g = &mut self.pub_doc.guides;
            g.margin_top = m;
            g.margin_bottom = m;
            g.margin_inner = m.clamp(18, 96);
            g.margin_outer = (m - 4).clamp(18, 96);
            (g.margin_top, g.margin_inner, g.margin_outer)
        };
        self.set_status(
            StatusKind::Info,
            format!("Margins: T/B={mt}pt In/Out={mi}/{mo}pt"),
        );
    }

    pub fn adjust_gutter(&mut self, delta: i32) {
        let target = (self.pub_doc.guides.gutter + delta).clamp(6, 48);
        self.set_gutter(target);
    }

    pub fn set_gutter(&mut self, val: i32) {
        self.push_undo();
        self.pub_doc.guides.gutter = val.clamp(6, 48);
        self.set_status(
            StatusKind::Info,
            format!("Column gutter: {}pt", self.pub_doc.guides.gutter),
        );
    }

    pub fn scroll_pages(&mut self, delta: i32) {
        let max_s = self.page_count().saturating_sub(PAGE_VISIBLE);
        if delta < 0 {
            self.page_scroll = self.page_scroll.saturating_sub((-delta) as usize);
        } else {
            self.page_scroll = (self.page_scroll + delta as usize).min(max_s);
        }
    }

    pub fn scroll_frames(&mut self, delta: i32) {
        let max_s = self.active_page().frames.len().saturating_sub(FRAME_VISIBLE);
        if delta < 0 {
            self.frame_scroll = self.frame_scroll.saturating_sub((-delta) as usize);
        } else {
            self.frame_scroll = (self.frame_scroll + delta as usize).min(max_s);
        }
    }

    // --- Frame Operations ---

    pub fn select_frame(&mut self, idx: usize) -> bool {
        if idx >= self.active_page().frames.len() {
            return false;
        }
        self.selected_frame = Some(idx);
        self.clamp_selection();
        true
    }

    pub fn add_frame(&mut self, kind: FrameKind) {
        self.push_undo();
        let id = self.pub_doc.alloc_id();
        let (pw, ph) = self.pub_doc.page_size_pt();
        let is_left = Publication::is_verso_page(self.current_page);
        let cols = self.pub_doc.guides.column_rects(pw, ph, is_left);
        let fc = self.active_page().frames.len() as i32;
        let col = cols[(fc as usize) % cols.len()];
        let y_off = (col.1 + 36 + (fc % 5) * 44).min(ph - 150);

        let frame = match kind {
            FrameKind::Text => Frame {
                id,
                kind,
                x: col.0,
                y: y_off,
                w: col.2,
                h: 150,
                text: String::from("New text frame. Type editorial copy here or link to another column."),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: None,
                stroke: Some(Rgb::new(203, 213, 225)),
                text_color: Rgb::new(24, 24, 27),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            FrameKind::Shape => Frame {
                id,
                kind,
                x: col.0,
                y: y_off,
                w: col.2,
                h: 64,
                text: String::from("ACCENT CALLOUT"),
                style: TextStyle::Subhead,
                align: TextAlign::Center,
                fill: Some(Rgb::new(30, 58, 95)),
                stroke: Some(Rgb::new(190, 18, 60)),
                text_color: Rgb::new(255, 255, 255),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            FrameKind::PullQuote => Frame {
                id,
                kind,
                x: col.0,
                y: y_off,
                w: col.2,
                h: 112,
                text: String::from("Design with clarity, rhythm, and balanced negative space."),
                style: TextStyle::PullQuote,
                align: TextAlign::Left,
                fill: Some(Rgb::new(245, 240, 230)),
                stroke: Some(Rgb::new(190, 18, 60)),
                text_color: Rgb::new(24, 24, 27),
                stroke_width_pt: 2,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            FrameKind::ImagePlaceholder => Frame {
                id,
                kind,
                x: col.0,
                y: y_off,
                w: col.2,
                h: 156,
                text: String::from("FIG. GRAPHIC PLACEHOLDER"),
                style: TextStyle::Caption,
                align: TextAlign::Left,
                fill: Some(Rgb::new(238, 242, 248)),
                stroke: Some(Rgb::new(30, 58, 95)),
                text_color: Rgb::new(30, 41, 59),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            FrameKind::Rule => Frame {
                id,
                kind,
                x: col.0,
                y: y_off,
                w: col.2,
                h: 6,
                text: String::new(),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: None,
                stroke: Some(Rgb::new(190, 18, 60)),
                text_color: Rgb::new(190, 18, 60),
                stroke_width_pt: 2,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
        };

        self.active_page_mut().frames.push(frame);
        let new_idx = self.active_page().frames.len() - 1;
        self.selected_frame = Some(new_idx);
        self.inspector_tab = InspectorTab::Frame;
        self.clamp_selection();
        self.set_status(StatusKind::Success, format!("Added {} frame #{}", kind.name(), id));
    }

    pub fn duplicate_selected_frame(&mut self) -> bool {
        let Some(orig) = self.active_frame().cloned() else {
            return false;
        };
        self.push_undo();
        let mut copy = orig;
        copy.id = self.pub_doc.alloc_id();
        copy.x += 18;
        copy.y += 18;
        copy.next_frame_id = None;
        self.active_page_mut().frames.push(copy);
        let new_idx = self.active_page().frames.len() - 1;
        self.selected_frame = Some(new_idx);
        self.clamp_selection();
        self.set_status(StatusKind::Success, "Duplicated selected frame");
        true
    }

    pub fn delete_selected_frame(&mut self) -> bool {
        let Some(idx) = self.selected_frame else {
            return false;
        };
        if idx >= self.active_page().frames.len() {
            return false;
        }
        self.push_undo();
        let removed = self.active_page_mut().frames.remove(idx);
        // Clean up any incoming linked text references to the removed frame
        for p in &mut self.pub_doc.pages {
            for f in &mut p.frames {
                if f.next_frame_id == Some(removed.id) {
                    f.next_frame_id = None;
                }
            }
        }
        self.clamp_selection();
        self.set_status(StatusKind::Info, format!("Deleted frame #{}", removed.id));
        true
    }

    pub fn set_selected_text(&mut self, text: &str) -> bool {
        if self.active_frame().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(f) = self.active_frame_mut() {
            f.text = String::from(text);
        }
        self.set_status(StatusKind::Info, "Updated frame text");
        true
    }

    pub fn cycle_selected_style(&mut self) -> bool {
        if self.active_frame().is_none() {
            return false;
        }
        self.push_undo();
        let mut label = String::new();
        if let Some(f) = self.active_frame_mut() {
            if f.kind == FrameKind::ImagePlaceholder {
                f.motif = f.motif.next();
                label = format!("Graphic motif: {}", f.motif.name());
            } else {
                f.style = f.style.next();
                label = format!("Typography style: {} ({}pt)", f.style.name(), f.style.font_size_pt());
            }
        }
        self.set_status(StatusKind::Info, label);
        true
    }

    pub fn set_selected_style(&mut self, style: TextStyle) -> bool {
        if self.active_frame().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(f) = self.active_frame_mut() {
            f.style = style;
        }
        self.set_status(
            StatusKind::Info,
            format!("Typography style: {} ({}pt)", style.name(), style.font_size_pt()),
        );
        true
    }

    pub fn set_selected_motif(&mut self, motif: ImageMotif) -> bool {
        if self.active_frame().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(f) = self.active_frame_mut() {
            f.motif = motif;
        }
        self.set_status(StatusKind::Info, format!("Graphic motif: {}", motif.name()));
        true
    }

    pub fn set_selected_color(&mut self, target: ColorTarget, rgb: Option<Rgb>) -> bool {
        if self.active_frame().is_none() {
            return false;
        }
        self.push_undo();
        self.color_target = target;
        if let Some(f) = self.active_frame_mut() {
            match target {
                ColorTarget::Text => {
                    if let Some(c) = rgb {
                        f.text_color = c;
                    }
                }
                ColorTarget::Fill => f.fill = rgb,
                ColorTarget::Stroke => f.stroke = rgb,
            }
        }
        let desc = rgb.map(|c| c.to_hex()).unwrap_or_else(|| String::from("none"));
        self.set_status(StatusKind::Info, format!("Applied {} color {}", target.name(), desc));
        true
    }

    pub fn set_selected_bounds(
        &mut self,
        x: Option<i32>,
        y: Option<i32>,
        w: Option<i32>,
        h: Option<i32>,
    ) -> bool {
        if self.active_frame().is_none() {
            return false;
        }
        let (pw, ph) = self.pub_doc.page_size_pt();
        self.push_undo();
        if let Some(f) = self.active_frame_mut() {
            let min_h = if f.kind == FrameKind::Rule { 2 } else { 18 };
            if let Some(nw) = w {
                f.w = nw.clamp(24, pw);
            }
            if let Some(nh) = h {
                f.h = nh.clamp(min_h, ph);
            }
            if let Some(nx) = x {
                f.x = nx.clamp(0, (pw - f.w).max(0));
            }
            if let Some(ny) = y {
                f.y = ny.clamp(0, (ph - f.h).max(0));
            }
            f.w = f.w.clamp(24, (pw - f.x).max(24));
            f.h = f.h.clamp(min_h, (ph - f.y).max(min_h));
        }
        true
    }

    pub fn set_selected_align(&mut self, align: TextAlign) -> bool {
        if self.active_frame().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(f) = self.active_frame_mut() {
            f.align = align;
        }
        self.set_status(StatusKind::Info, format!("Alignment: {}", align.name()));
        true
    }

    pub fn apply_swatch(&mut self, swatch_idx: usize) -> bool {
        let Some(&rgb) = EDITORIAL_SWATCHES.get(swatch_idx) else {
            return false;
        };
        if self.active_frame().is_none() {
            return false;
        }
        self.push_undo();
        let target = self.color_target;
        if let Some(f) = self.active_frame_mut() {
            match target {
                ColorTarget::Text => f.text_color = rgb,
                ColorTarget::Fill => f.fill = Some(rgb),
                ColorTarget::Stroke => f.stroke = Some(rgb),
            }
        }
        self.set_status(StatusKind::Info, format!("Applied {} color {}", target.name(), rgb.to_hex()));
        true
    }

    pub fn z_move_selected(&mut self, forward: bool) -> bool {
        let Some(idx) = self.selected_frame else {
            return false;
        };
        let len = self.active_page().frames.len();
        if forward && idx + 1 < len {
            self.push_undo();
            self.active_page_mut().frames.swap(idx, idx + 1);
            self.selected_frame = Some(idx + 1);
            self.clamp_selection();
            self.set_status(StatusKind::Info, "Brought frame forward in Z-order");
            true
        } else if !forward && idx > 0 {
            self.push_undo();
            self.active_page_mut().frames.swap(idx, idx - 1);
            self.selected_frame = Some(idx - 1);
            self.clamp_selection();
            self.set_status(StatusKind::Info, "Sent frame backward in Z-order");
            true
        } else {
            false
        }
    }

    pub fn nudge_selected(&mut self, dx: i32, dy: i32) -> bool {
        if self.active_frame().is_none() {
            return false;
        }
        let (pw, ph) = self.pub_doc.page_size_pt();
        self.push_undo();
        if let Some(f) = self.active_frame_mut() {
            f.x = (f.x + dx).clamp(0, (pw - f.w).max(0));
            f.y = (f.y + dy).clamp(0, (ph - f.h).max(0));
        }
        true
    }

    pub fn resize_selected(&mut self, dw: i32, dh: i32) -> bool {
        if self.active_frame().is_none() {
            return false;
        }
        let (pw, ph) = self.pub_doc.page_size_pt();
        self.push_undo();
        if let Some(f) = self.active_frame_mut() {
            let min_h = if f.kind == FrameKind::Rule { 2 } else { 18 };
            f.w = (f.w + dw).clamp(24, (pw - f.x).max(24));
            f.h = (f.h + dh).clamp(min_h, (ph - f.y).max(min_h));
        }
        true
    }

    /// Snap the selected frame cleanly to the column guides (cycling columns -> full width).
    pub fn snap_selected_to_column(&mut self) -> bool {
        let Some(cur_x) = self.active_frame().map(|f| f.x) else {
            return false;
        };
        let (pw, ph) = self.pub_doc.page_size_pt();
        let is_left = Publication::is_verso_page(self.current_page);
        let cols = self.pub_doc.guides.column_rects(pw, ph, is_left);
        let (mx, _, mw, _) = self.pub_doc.guides.margin_box(pw, ph, is_left);
        let mut slots: Vec<(i32, i32)> = cols.iter().map(|c| (c.0, c.2)).collect();
        if cols.len() > 1 {
            slots.push((mx, mw));
        }
        let cur_w = self.active_frame().unwrap().w;
        let next_idx = slots
            .iter()
            .position(|&(sx, sw)| (sx - cur_x).abs() <= 4 && (sw - cur_w).abs() <= 4)
            .map(|i| (i + 1) % slots.len())
            .unwrap_or(0);
        let (nx, nw) = slots[next_idx];
        self.push_undo();
        if let Some(f) = self.active_frame_mut() {
            f.x = nx;
            f.w = nw;
        }
        self.set_status(StatusKind::Info, format!("Snapped frame to column slot (x={nx}, w={nw}pt)"));
        true
    }

    /// Toggle linked text overflow on the selected Text frame.
    /// If already linked, unlinks it; otherwise links to another Text frame (or spawns a linked continuation column!).
    pub fn toggle_link_selected_frame(&mut self) -> bool {
        let Some(cur) = self.active_frame().cloned() else {
            return false;
        };
        if cur.kind != FrameKind::Text {
            self.set_status(StatusKind::Warning, "Only Text frames support linked overflow");
            return false;
        }
        self.push_undo();
        if cur.next_frame_id.is_some() {
            if let Some(f) = self.active_frame_mut() {
                f.next_frame_id = None;
            }
            self.set_status(StatusKind::Info, format!("Unlinked text flow from frame #{}", cur.id));
            return true;
        }

        // Find another unlinked text frame on the current page (or next page)
        let mut candidate: Option<u32> = None;
        for f in &self.active_page().frames {
            if f.kind == FrameKind::Text && f.id != cur.id && f.next_frame_id != Some(cur.id) {
                candidate = Some(f.id);
                break;
            }
        }
        if candidate.is_none() && self.current_page + 1 < self.page_count() {
            for f in &self.pub_doc.pages[self.current_page + 1].frames {
                if f.kind == FrameKind::Text && f.id != cur.id && f.next_frame_id != Some(cur.id) {
                    candidate = Some(f.id);
                    break;
                }
            }
        }

        let target_id = if let Some(tid) = candidate {
            tid
        } else {
            // Spawn a fresh continuation Text frame in the next column!
            let new_id = self.pub_doc.alloc_id();
            let (pw, ph) = self.pub_doc.page_size_pt();
            let cols = self
                .pub_doc
                .guides
                .column_rects(pw, ph, Publication::is_verso_page(self.current_page));
            let col = cols.last().copied().unwrap_or((cur.x + cur.w + 18, cur.y, cur.w, cur.h));
            let nx = if (col.0 - cur.x).abs() < 10 {
                (cur.x + 24).min(pw - cur.w)
            } else {
                col.0
            };
            self.active_page_mut().frames.push(Frame {
                id: new_id,
                kind: FrameKind::Text,
                x: nx,
                y: cur.y,
                w: col.2,
                h: cur.h,
                text: String::new(),
                style: cur.style,
                align: cur.align,
                fill: cur.fill,
                stroke: Some(Rgb::new(15, 118, 110)),
                text_color: cur.text_color,
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            });
            new_id
        };

        if let Some(f) = self.active_frame_mut() {
            f.next_frame_id = Some(target_id);
        }
        self.set_status(
            StatusKind::Success,
            format!("Linked text overflow: #{} -> #{}", cur.id, target_id),
        );
        true
    }

    // --- Pointer Canvas Selection, Drag-to-Move & Resize Handle ---

    pub fn canvas_mouse_down(&mut self, sx: i32, sy: i32) -> bool {
        let lay = self.layout();
        let slots = lay.page_slots(&self.pub_doc, self.current_page, self.view_mode);
        let (pw, ph) = self.pub_doc.page_size_pt();

        for (pi, page_rect) in slots {
            if !page_rect.contains_point(sx, sy) {
                continue;
            }
            self.current_page = pi;
            self.focus = FocusField::None;
            // Search topmost frame first (reverse Z-order)
            let frames_len = self.pub_doc.pages[pi].frames.len();
            for fi in (0..frames_len).rev() {
                let (fx, fy, fw, fh) = {
                    let f = &self.pub_doc.pages[pi].frames[fi];
                    (f.x, f.y, f.w, f.h)
                };
                let sr = Layout::map_pt_rect(page_rect, pw, ph, fx, fy, fw, fh);
                // Check SE resize corner handle first if frame is selected
                let handle = Rect::from_xywh(sr.right - 8, sr.bottom - 8, 12, 12);
                let hit_resize = self.selected_frame == Some(fi) && handle.contains_point(sx, sy);
                if hit_resize || sr.contains_point(sx, sy) {
                    self.selected_frame = Some(fi);
                    self.clamp_selection();
                    self.drag = Some(DragState {
                        mode: if hit_resize {
                            DragMode::ResizeSE
                        } else {
                            DragMode::Move
                        },
                        page_idx: pi,
                        frame_idx: fi,
                        page_rect,
                        start_sx: sx,
                        start_sy: sy,
                        orig_x: fx,
                        orig_y: fy,
                        orig_w: fw,
                        orig_h: fh,
                        snapshot_pushed: false,
                    });
                    return true;
                }
            }
            self.selected_frame = None;
            return true;
        }
        false
    }

    pub fn canvas_mouse_drag(&mut self, sx: i32, sy: i32) -> bool {
        let Some(mut d) = self.drag else {
            return false;
        };
        let (pw, ph) = self.pub_doc.page_size_pt();
        let dx_px = sx - d.start_sx;
        let dy_px = sy - d.start_sy;
        if dx_px == 0 && dy_px == 0 {
            return false;
        }
        let dx_pt = ((dx_px as i64 * pw as i64) / d.page_rect.width().max(1) as i64) as i32;
        let dy_pt = ((dy_px as i64 * ph as i64) / d.page_rect.height().max(1) as i64) as i32;

        if !d.snapshot_pushed {
            self.push_undo();
            d.snapshot_pushed = true;
            self.drag = Some(d);
        }

        if let Some(page) = self.pub_doc.pages.get_mut(d.page_idx) {
            if let Some(f) = page.frames.get_mut(d.frame_idx) {
                match d.mode {
                    DragMode::Move => {
                        f.x = (d.orig_x + dx_pt).clamp(0, (pw - f.w).max(0));
                        f.y = (d.orig_y + dy_pt).clamp(0, (ph - f.h).max(0));
                    }
                    DragMode::ResizeSE => {
                        let min_h = if f.kind == FrameKind::Rule { 2 } else { 18 };
                        f.w = (d.orig_w + dx_pt).clamp(24, (pw - f.x).max(24));
                        f.h = (d.orig_h + dy_pt).clamp(min_h, (ph - f.y).max(min_h));
                    }
                }
                return true;
            }
        }
        false
    }

    pub fn canvas_mouse_up(&mut self) {
        self.drag = None;
    }

    // --- Text Input Editing ---

    pub fn handle_text_char(&mut self, ch: char) -> bool {
        match self.focus {
            FocusField::None => false,
            FocusField::FrameText => {
                if self.active_frame().is_none() {
                    return false;
                }
                self.dirty = true;
                if let Some(f) = self.active_frame_mut() {
                    if ch == '\x7F' {
                        f.text.pop();
                    } else {
                        f.text.push(ch);
                    }
                }
                true
            }
            FocusField::MasterHeader => {
                self.dirty = true;
                if ch == '\x7F' {
                    self.pub_doc.master.header_text.pop();
                } else if ch != '\n' {
                    self.pub_doc.master.header_text.push(ch);
                }
                true
            }
            FocusField::MasterFooter => {
                self.dirty = true;
                if ch == '\x7F' {
                    self.pub_doc.master.footer_text.pop();
                } else if ch != '\n' {
                    self.pub_doc.master.footer_text.push(ch);
                }
                true
            }
            FocusField::FilePath => {
                if ch == '\x7F' {
                    self.file_path.pop();
                } else if ch != '\n' {
                    self.file_path.push(ch);
                }
                true
            }
        }
    }

    // --- Derived Export Paths & Click Handling ---

    fn derive_path(&self, ext: &str) -> String {
        let base = self.file_path.trim();
        let base = if base.is_empty() {
            "/home/magazine"
        } else {
            base
        };
        let stem = base
            .strip_suffix(".dpub")
            .or_else(|| base.strip_suffix(".DPUB"))
            .or_else(|| base.strip_suffix(".pdf"))
            .or_else(|| base.strip_suffix(".svg"))
            .or_else(|| base.strip_suffix(".png"))
            .unwrap_or(base);
        format!("{stem}.{ext}")
    }

    pub fn dpub_save_path(&self) -> String {
        self.derive_path("dpub")
    }

    pub fn pdf_export_path(&self) -> String {
        self.derive_path("pdf")
    }

    pub fn svg_export_path(&self) -> String {
        self.derive_path("svg")
    }

    pub fn png_export_path(&self) -> String {
        self.derive_path("png")
    }

    pub fn handle_click(&mut self, target: HitTarget) -> Option<PendingIo> {
        match target {
            HitTarget::BtnNew => {
                self.new_publication();
                None
            }
            HitTarget::BtnSave | HitTarget::BtnFilesSave => Some(PendingIo::SaveDpub(self.dpub_save_path())),
            HitTarget::BtnPdf | HitTarget::BtnFilesPdf => Some(PendingIo::ExportPdf(self.pdf_export_path())),
            HitTarget::BtnSvg | HitTarget::BtnFilesSvg => Some(PendingIo::ExportSvg(self.svg_export_path())),
            HitTarget::BtnPng | HitTarget::BtnFilesPng => Some(PendingIo::ExportPng(self.png_export_path())),
            HitTarget::BtnAddPage => {
                self.add_page();
                None
            }
            HitTarget::BtnDupPage => {
                self.duplicate_page();
                None
            }
            HitTarget::BtnDelPage => {
                self.delete_page();
                None
            }
            HitTarget::BtnViewMode | HitTarget::ChkSpread => {
                self.toggle_view_mode();
                None
            }
            HitTarget::BtnGuides | HitTarget::ChkGuides => {
                self.toggle_guides();
                None
            }
            HitTarget::BtnCrop | HitTarget::ChkCrop => {
                self.toggle_crop_marks();
                None
            }
            HitTarget::BtnPreset => {
                self.cycle_preset();
                None
            }
            HitTarget::BtnCols => {
                self.cycle_columns();
                None
            }
            HitTarget::BtnUndo => {
                self.undo();
                None
            }
            HitTarget::BtnRedo => {
                self.redo();
                None
            }
            HitTarget::BtnMaster | HitTarget::ChkMaster => {
                self.toggle_master_page();
                None
            }
            HitTarget::BtnPageUp => {
                self.move_page_up();
                None
            }
            HitTarget::BtnPageDown => {
                self.move_page_down();
                None
            }
            HitTarget::PageCard(vis) => {
                self.select_page(self.page_scroll + vis);
                None
            }
            HitTarget::BtnPagesPrev => {
                self.page_scroll = self.page_scroll.saturating_sub(1);
                None
            }
            HitTarget::BtnPagesNext => {
                if self.page_scroll + PAGE_VISIBLE < self.page_count() {
                    self.page_scroll += 1;
                }
                None
            }
            HitTarget::BtnAddText => {
                self.add_frame(FrameKind::Text);
                None
            }
            HitTarget::BtnAddShape => {
                self.add_frame(FrameKind::Shape);
                None
            }
            HitTarget::BtnAddQuote => {
                self.add_frame(FrameKind::PullQuote);
                None
            }
            HitTarget::BtnAddImage => {
                self.add_frame(FrameKind::ImagePlaceholder);
                None
            }
            HitTarget::BtnAddRule => {
                self.add_frame(FrameKind::Rule);
                None
            }
            HitTarget::Canvas => None,
            HitTarget::TabFrame => {
                self.inspector_tab = InspectorTab::Frame;
                self.focus = FocusField::None;
                None
            }
            HitTarget::TabLayout => {
                self.inspector_tab = InspectorTab::Layout;
                self.focus = FocusField::None;
                None
            }
            HitTarget::TabFiles => {
                self.inspector_tab = InspectorTab::Files;
                self.focus = FocusField::None;
                Some(PendingIo::RefreshFiles)
            }
            HitTarget::FrameRow(vis) => {
                self.select_frame(self.frame_scroll + vis);
                None
            }
            HitTarget::FrameTextInput => {
                self.focus = FocusField::FrameText;
                None
            }
            HitTarget::BtnStyle => {
                self.cycle_selected_style();
                None
            }
            HitTarget::BtnAlignL => {
                self.set_selected_align(TextAlign::Left);
                None
            }
            HitTarget::BtnAlignC => {
                self.set_selected_align(TextAlign::Center);
                None
            }
            HitTarget::BtnAlignR => {
                self.set_selected_align(TextAlign::Right);
                None
            }
            HitTarget::BtnLinkFlow => {
                self.toggle_link_selected_frame();
                None
            }
            HitTarget::BtnColorTarget => {
                self.color_target = self.color_target.next();
                self.set_status(StatusKind::Info, format!("Color swatch target: {}", self.color_target.name()));
                None
            }
            HitTarget::BtnZDown => {
                self.z_move_selected(false);
                None
            }
            HitTarget::BtnZUp => {
                self.z_move_selected(true);
                None
            }
            HitTarget::Swatch(idx) => {
                self.apply_swatch(idx);
                None
            }
            HitTarget::BtnMoveL => {
                self.nudge_selected(-12, 0);
                None
            }
            HitTarget::BtnMoveU => {
                self.nudge_selected(0, -12);
                None
            }
            HitTarget::BtnMoveD => {
                self.nudge_selected(0, 12);
                None
            }
            HitTarget::BtnMoveR => {
                self.nudge_selected(12, 0);
                None
            }
            HitTarget::BtnWDec => {
                self.resize_selected(-16, 0);
                None
            }
            HitTarget::BtnWInc => {
                self.resize_selected(16, 0);
                None
            }
            HitTarget::BtnHDec => {
                self.resize_selected(0, -16);
                None
            }
            HitTarget::BtnHInc => {
                self.resize_selected(0, 16);
                None
            }
            HitTarget::BtnSnapCol => {
                self.snap_selected_to_column();
                None
            }
            HitTarget::BtnDupFrame => {
                self.duplicate_selected_frame();
                None
            }
            HitTarget::BtnDelFrame => {
                self.delete_selected_frame();
                None
            }
            HitTarget::InputMasterHdr => {
                self.focus = FocusField::MasterHeader;
                None
            }
            HitTarget::InputMasterFtr => {
                self.focus = FocusField::MasterFooter;
                None
            }
            HitTarget::ChkFolio => {
                self.toggle_master_folio();
                None
            }
            HitTarget::BtnPresetA4 => {
                self.set_preset(PagePreset::A4);
                None
            }
            HitTarget::BtnPresetLetter => {
                self.set_preset(PagePreset::Letter);
                None
            }
            HitTarget::BtnPresetMag => {
                self.set_preset(PagePreset::Magazine);
                None
            }
            HitTarget::BtnCol1 => {
                self.set_columns(1);
                None
            }
            HitTarget::BtnCol2 => {
                self.set_columns(2);
                None
            }
            HitTarget::BtnCol3 => {
                self.set_columns(3);
                None
            }
            HitTarget::BtnMarginDec => {
                self.adjust_margins(-4);
                None
            }
            HitTarget::BtnMarginInc => {
                self.adjust_margins(4);
                None
            }
            HitTarget::BtnGutterDec => {
                self.adjust_gutter(-4);
                None
            }
            HitTarget::BtnGutterInc => {
                self.adjust_gutter(4);
                None
            }
            HitTarget::InputFilePath => {
                self.focus = FocusField::FilePath;
                None
            }
            HitTarget::BtnFilesRefresh => Some(PendingIo::RefreshFiles),
            HitTarget::FileRow(vis) => self
                .home_files
                .get(vis)
                .map(|f| PendingIo::LoadDpub(f.path.clone())),
        }
    }

    /// Execute disk I/O operations against `FsBackend` (`NativeFs` on FreeModOS, `MemoryFs` in host tests).
    #[cfg(not(target_os = "none"))]
    pub fn execute_io(&mut self, fs: &mut dyn FsBackend, op: PendingIo) {
        self.execute_io_with_actor(fs, op, LogActor::App);
    }

    pub fn execute_io_with_actor(
        &mut self,
        fs: &mut dyn FsBackend,
        op: PendingIo,
        actor: LogActor,
    ) {
        let ts = self.clock_ms;
        match op {
            PendingIo::RefreshFiles => {
                let mut found = Vec::new();
                for dir in ["/home", "/home/Documents"] {
                    if let Ok(entries) = fs.list_dir(dir) {
                        for e in entries {
                            if !e.is_dir && e.name.to_ascii_lowercase().ends_with(".dpub") {
                                let path = format!("{dir}/{}", e.name);
                                if !found.iter().any(|f: &HomeDpubFile| f.path == path) {
                                    found.push(HomeDpubFile {
                                        name: e.name,
                                        path,
                                        size: e.size,
                                    });
                                }
                            }
                        }
                    }
                }
                found.sort_by(|a, b| a.name.cmp(&b.name));
                let n = found.len();
                self.home_files = found;
                self.sem_log.log_file(
                    ts,
                    actor,
                    "files.refresh",
                    "/home",
                    &format!("{n} dpub"),
                );
            }
            PendingIo::LoadDpub(path) => match fs.read_file(&path, MAX_FILE_READ_BYTES) {
                Ok(bytes) => match parse_dpub(&bytes) {
                    Ok(doc) => {
                        let pc = doc.pages.len();
                        self.pub_doc = doc;
                        self.current_page = 0;
                        self.selected_frame = if self.pub_doc.pages[0].frames.is_empty() {
                            None
                        } else {
                            Some(0)
                        };
                        self.file_path = path.clone();
                        self.dirty = false;
                        self.undo_stack.clear();
                        self.redo_stack.clear();
                        self.clamp_selection();
                        self.set_status(StatusKind::Success, format!("Loaded {path} ({pc} pages)"));
                        self.sem_log.log_file(
                            ts,
                            actor,
                            "dpub.load",
                            &path,
                            &format!("{pc} pages {}B", bytes.len()),
                        );
                    }
                    Err(e) => {
                        self.set_status(StatusKind::Warning, format!("Parse error: {e}"));
                        self.sem_log
                            .log_error(ts, 0, "dpub.load", &path, &format!("parse: {e}"));
                    }
                },
                Err(e) => {
                    self.set_status(StatusKind::Warning, format!("Read failed: {e}"));
                    self.sem_log
                        .log_error(ts, 0, "dpub.load", &path, &format!("read: {e}"));
                }
            },
            PendingIo::SaveDpub(path) => {
                let bytes = serialize_dpub(&self.pub_doc);
                match fs.write_file(&path, &bytes) {
                    Ok(()) => {
                        self.file_path = path.clone();
                        self.dirty = false;
                        self.set_status(
                            StatusKind::Success,
                            format!("Saved {path} ({} B)", bytes.len()),
                        );
                        self.sem_log.log_file(
                            ts,
                            actor,
                            "dpub.save",
                            &path,
                            &format!("{} pages {}B", self.page_count(), bytes.len()),
                        );
                        self.execute_io_with_actor(fs, PendingIo::RefreshFiles, actor);
                    }
                    Err(e) => {
                        self.set_status(StatusKind::Warning, format!("Save failed: {e}"));
                        self.sem_log
                            .log_error(ts, 0, "dpub.save", &path, &format!("write: {e}"));
                    }
                }
            }
            PendingIo::ExportPdf(path) => {
                let bytes = export_pdf(&self.pub_doc);
                match fs.write_file(&path, &bytes) {
                    Ok(()) => {
                        self.set_status(
                            StatusKind::Success,
                            format!(
                                "Exported PDF 1.4: {path} ({} pages, {} B)",
                                self.page_count(),
                                bytes.len()
                            ),
                        );
                        self.sem_log.log_file(
                            ts,
                            actor,
                            "pdf.export",
                            &path,
                            &format!("{} pages {}B", self.page_count(), bytes.len()),
                        );
                    }
                    Err(e) => {
                        self.set_status(StatusKind::Warning, format!("PDF export failed: {e}"));
                        self.sem_log
                            .log_error(ts, 0, "pdf.export", &path, &format!("write: {e}"));
                    }
                }
            }
            PendingIo::ExportSvg(path) => {
                let bytes = export_svg(&self.pub_doc, self.current_page, self.view_mode);
                match fs.write_file(&path, &bytes) {
                    Ok(()) => {
                        self.set_status(
                            StatusKind::Success,
                            format!("Exported SVG 1.1: {path} ({} B)", bytes.len()),
                        );
                        self.sem_log.log_file(
                            ts,
                            actor,
                            "svg.export",
                            &path,
                            &format!("{}B", bytes.len()),
                        );
                    }
                    Err(e) => {
                        self.set_status(StatusKind::Warning, format!("SVG export failed: {e}"));
                        self.sem_log
                            .log_error(ts, 0, "svg.export", &path, &format!("write: {e}"));
                    }
                }
            }
            PendingIo::ExportPng(path) => {
                let bytes = export_png(&self.pub_doc, self.current_page, self.view_mode);
                match fs.write_file(&path, &bytes) {
                    Ok(()) => {
                        self.set_status(
                            StatusKind::Success,
                            format!("Exported PNG preview: {path} ({} B)", bytes.len()),
                        );
                        self.sem_log.log_file(
                            ts,
                            actor,
                            "png.export",
                            &path,
                            &format!("{}B", bytes.len()),
                        );
                    }
                    Err(e) => {
                        self.set_status(StatusKind::Warning, format!("PNG export failed: {e}"));
                        self.sem_log
                            .log_error(ts, 0, "png.export", &path, &format!("write: {e}"));
                    }
                }
            }
        }
    }
}

impl Default for DesignEngine {
    fn default() -> Self {
        Self::new()
    }
}

pub fn format_flow_badge(eng: &DesignEngine) -> String {
    let Some(f) = eng.active_frame() else {
        return "No frame selected".to_string();
    };
    let flows = eng.pub_doc.resolve_all_flows();
    if let Some(fl) = Publication::flow_for(&flows, f.id) {
        if fl.overset {
            format!("OVERSET (+{} lines) — Link frame!", fl.overset_lines)
        } else if let (Some(from), Some(to)) = (fl.linked_from, fl.linked_to) {
            format!("Linked chain: #{} -> #{} -> #{}", from, f.id, to)
        } else if let Some(to) = fl.linked_to {
            format!("Flow linked: #{} -> #{}", f.id, to)
        } else if let Some(from) = fl.linked_from {
            format!("Continued from #{}", from)
        } else {
            format!("Frame #{} · {} ({} lines)", f.id, f.kind.name(), fl.lines.len())
        }
    } else {
        format!("Frame #{} · {}", f.id, f.kind.name())
    }
}
