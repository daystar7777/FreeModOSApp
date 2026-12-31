//! Presentation editing engine, layout geometry, undo/redo, file I/O, and Presenter Mode.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use app_semantic::{LogActor, SemanticLogger};
use gui_core::Rect;
use studio_io::FsBackend;

use crate::{
    model::{
        Deck, ElementKind, LayoutKind, ShapeKind, Slide, SlideElement, TextRole, ThemeKind,
        SLIDE_H, SLIDE_W,
    },
    pptx::{export_pdf, parse_pptx, write_pptx},
};

pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;
pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;

pub const THUMB_VISIBLE: usize = 5;
pub const ELEM_VISIBLE: usize = 4;
pub const FILES_VISIBLE: usize = 8;
pub const MAX_UNDO: usize = 32;
pub const MAX_FILE_READ_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Element,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    ElementText,
    SpeakerNotes,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomePptxFile {
    pub name: String,
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingIo {
    RefreshFiles,
    LoadFile(String),
    SavePptx(String),
    ExportPdf(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    // Top toolbar
    BtnNew,
    BtnOpen,
    BtnSave,
    BtnPdf,
    BtnPresent,
    BtnAddSlide,
    BtnDupSlide,
    BtnDelSlide,
    BtnTheme,
    BtnLayout,
    BtnAddText,
    BtnAddShape,
    BtnAddTable,
    BtnUndo,
    BtnRedo,

    // Left filmstrip
    BtnSlideUp,
    BtnSlideDown,
    Thumb(usize),
    BtnFilmPrev,
    BtnFilmNext,

    // Center stage & notes
    Canvas,
    NotesInput,

    // Right inspector tabs & controls
    TabElement,
    TabFiles,
    ElemRow(usize),
    ElemTextInput,
    BtnFontDec,
    BtnFontInc,
    BtnBold,
    BtnCycleStyle,
    Swatch(usize),
    BtnMoveL,
    BtnMoveU,
    BtnMoveD,
    BtnMoveR,
    BtnWDec,
    BtnWInc,
    BtnHDec,
    BtnHInc,
    BtnRemoveElem,

    // Files tab
    FilePathInput,
    BtnFilesSave,
    BtnFilesPdf,
    BtnFilesRefresh,
    FileRow(usize),

    // Presenter mode controls
    PresPrev,
    PresNext,
    PresExit,
    PresCanvas,
}

/// Deterministic window-local layout geometry (`900 x 600`).
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub toolbar: Rect,
    pub btn_new: Rect,
    pub btn_open: Rect,
    pub btn_save: Rect,
    pub btn_pdf: Rect,
    pub btn_present: Rect,
    pub btn_add_slide: Rect,
    pub btn_dup_slide: Rect,
    pub btn_del_slide: Rect,
    pub btn_theme: Rect,
    pub btn_layout: Rect,
    pub btn_add_text: Rect,
    pub btn_add_shape: Rect,
    pub btn_add_table: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,

    pub filmstrip: Rect,
    pub filmstrip_hdr: Rect,
    pub btn_slide_up: Rect,
    pub btn_slide_down: Rect,
    pub btn_film_prev: Rect,
    pub btn_film_next: Rect,

    pub stage: Rect,
    pub stage_bar: Rect,
    pub canvas: Rect,
    pub notes_hdr: Rect,
    pub notes_input: Rect,

    pub inspector: Rect,
    pub tab_element: Rect,
    pub tab_files: Rect,
    pub elem_text_hdr: Rect,
    pub elem_text_input: Rect,
    pub btn_font_dec: Rect,
    pub font_badge: Rect,
    pub btn_font_inc: Rect,
    pub btn_bold: Rect,
    pub btn_cycle_style: Rect,
    pub btn_move_l: Rect,
    pub btn_move_u: Rect,
    pub btn_move_d: Rect,
    pub btn_move_r: Rect,
    pub btn_w_dec: Rect,
    pub btn_w_inc: Rect,
    pub btn_h_dec: Rect,
    pub btn_h_inc: Rect,
    pub btn_remove_elem: Rect,

    pub file_path_input: Rect,
    pub btn_files_save: Rect,
    pub btn_files_pdf: Rect,
    pub btn_files_refresh: Rect,

    pub status_bar: Rect,

    pub pres_canvas: Rect,
    pub btn_pres_prev: Rect,
    pub pres_counter: Rect,
    pub btn_pres_next: Rect,
    pub btn_pres_exit: Rect,
}

impl Layout {
    pub const fn compute() -> Self {
        Self {
            toolbar: Rect::from_xywh(0, 32, WIN_W, 36),
            btn_new: Rect::from_xywh(8, 37, 42, 26),
            btn_open: Rect::from_xywh(54, 37, 48, 26),
            btn_save: Rect::from_xywh(106, 37, 50, 26),
            btn_pdf: Rect::from_xywh(160, 37, 44, 26),
            btn_present: Rect::from_xywh(210, 37, 70, 26),
            btn_add_slide: Rect::from_xywh(290, 37, 58, 26),
            btn_dup_slide: Rect::from_xywh(352, 37, 44, 26),
            btn_del_slide: Rect::from_xywh(400, 37, 42, 26),
            btn_theme: Rect::from_xywh(452, 37, 58, 26),
            btn_layout: Rect::from_xywh(514, 37, 60, 26),
            btn_add_text: Rect::from_xywh(584, 37, 54, 26),
            btn_add_shape: Rect::from_xywh(642, 37, 62, 26),
            btn_add_table: Rect::from_xywh(708, 37, 60, 26),
            btn_undo: Rect::from_xywh(778, 37, 52, 26),
            btn_redo: Rect::from_xywh(834, 37, 52, 26),

            filmstrip: Rect::from_xywh(0, 68, 148, 506),
            filmstrip_hdr: Rect::from_xywh(8, 72, 80, 22),
            btn_slide_up: Rect::from_xywh(92, 72, 24, 22),
            btn_slide_down: Rect::from_xywh(120, 72, 22, 22),
            btn_film_prev: Rect::from_xywh(10, 536, 60, 26),
            btn_film_next: Rect::from_xywh(78, 536, 60, 26),

            stage: Rect::from_xywh(148, 68, 520, 506),
            stage_bar: Rect::from_xywh(156, 72, 504, 24),
            canvas: Rect::from_xywh(160, 104, 496, 279),
            notes_hdr: Rect::from_xywh(160, 394, 496, 20),
            notes_input: Rect::from_xywh(160, 416, 496, 148),

            inspector: Rect::from_xywh(668, 68, 232, 506),
            tab_element: Rect::from_xywh(676, 74, 106, 26),
            tab_files: Rect::from_xywh(786, 74, 106, 26),
            elem_text_hdr: Rect::from_xywh(676, 212, 216, 18),
            elem_text_input: Rect::from_xywh(676, 232, 216, 86),
            btn_font_dec: Rect::from_xywh(676, 326, 32, 26),
            font_badge: Rect::from_xywh(712, 326, 42, 26),
            btn_font_inc: Rect::from_xywh(758, 326, 32, 26),
            btn_bold: Rect::from_xywh(794, 326, 34, 26),
            btn_cycle_style: Rect::from_xywh(832, 326, 60, 26),
            btn_move_l: Rect::from_xywh(676, 434, 51, 26),
            btn_move_u: Rect::from_xywh(731, 434, 51, 26),
            btn_move_d: Rect::from_xywh(786, 434, 51, 26),
            btn_move_r: Rect::from_xywh(841, 434, 51, 26),
            btn_w_dec: Rect::from_xywh(676, 466, 51, 26),
            btn_w_inc: Rect::from_xywh(731, 466, 51, 26),
            btn_h_dec: Rect::from_xywh(786, 466, 51, 26),
            btn_h_inc: Rect::from_xywh(841, 466, 51, 26),
            btn_remove_elem: Rect::from_xywh(676, 526, 216, 28),

            file_path_input: Rect::from_xywh(676, 128, 216, 28),
            btn_files_save: Rect::from_xywh(676, 164, 106, 26),
            btn_files_pdf: Rect::from_xywh(786, 164, 106, 26),
            btn_files_refresh: Rect::from_xywh(818, 200, 74, 24),

            status_bar: Rect::from_xywh(0, 574, WIN_W, 26),

            pres_canvas: Rect::from_xywh(10, 42, 880, 495),
            btn_pres_prev: Rect::from_xywh(260, 550, 86, 34),
            pres_counter: Rect::from_xywh(354, 550, 192, 34),
            btn_pres_next: Rect::from_xywh(554, 550, 86, 34),
            btn_pres_exit: Rect::from_xywh(776, 550, 114, 34),
        }
    }

    pub const fn thumb_rect(&self, vis: usize) -> Rect {
        Rect::from_xywh(10, 100 + (vis as i32) * 86, 128, 78)
    }

    pub const fn elem_row(&self, vis: usize) -> Rect {
        Rect::from_xywh(676, 108 + (vis as i32) * 25, 216, 22)
    }

    pub const fn swatch(&self, idx: usize) -> Rect {
        Rect::from_xywh(676 + (idx as i32) * 36, 378, 32, 24)
    }

    pub const fn file_row(&self, vis: usize) -> Rect {
        Rect::from_xywh(676, 232 + (vis as i32) * 36, 216, 32)
    }

    /// Reserved non-overlapping Semantic Control v3 `NID_APP_CTL` rect inside titlebar.
    pub const fn app_control_rect(&self) -> Rect {
        Rect::from_xywh(8, 4, WIN_W - 88, 24)
    }

    /// Filmstrip `Role::ScrollArea` bounding rect containing visible slide thumbnails.
    pub const fn filmstrip_list_rect(&self) -> Rect {
        Rect::from_xywh(8, 96, 132, 436)
    }

    /// Inspector elements `Role::ScrollArea` bounding rect containing visible element rows.
    pub const fn elem_list_rect(&self) -> Rect {
        Rect::from_xywh(676, 106, 216, 102)
    }

    /// Inspector files `Role::List` bounding rect containing visible `.pptx` file rows.
    pub const fn file_list_rect(&self) -> Rect {
        Rect::from_xywh(676, 228, 216, 294)
    }

    /// Map a logical `(960 x 540)` rectangle onto a destination canvas `Rect` using exact integer math.
    pub fn map_logical_rect(dst: Rect, lx: i32, ly: i32, lw: i32, lh: i32) -> Rect {
        let x0 = dst.left + ((lx as i64 * dst.width() as i64 + (SLIDE_W as i64) / 2) / SLIDE_W as i64) as i32;
        let y0 = dst.top + ((ly as i64 * dst.height() as i64 + (SLIDE_H as i64) / 2) / SLIDE_H as i64) as i32;
        let x1 = dst.left
            + (((lx + lw) as i64 * dst.width() as i64 + (SLIDE_W as i64) / 2) / SLIDE_W as i64)
                as i32;
        let y1 = dst.top
            + (((ly + lh) as i64 * dst.height() as i64 + (SLIDE_H as i64) / 2) / SLIDE_H as i64)
                as i32;
        Rect::new(x0, y0, x1.max(x0 + 1), y1.max(y0 + 1))
    }

    /// Map screen pointer `(px, py)` inside `self.canvas` back to logical `(0..960, 0..540)`.
    pub fn canvas_to_logical(&self, px: i32, py: i32) -> Option<(i32, i32)> {
        if !self.canvas.contains_point(px, py) {
            return None;
        }
        let lx = (((px - self.canvas.left) as i64) * (SLIDE_W as i64)
            / (self.canvas.width().max(1) as i64)) as i32;
        let ly = (((py - self.canvas.top) as i64) * (SLIDE_H as i64)
            / (self.canvas.height().max(1) as i64)) as i32;
        Some((lx.clamp(0, SLIDE_W - 1), ly.clamp(0, SLIDE_H - 1)))
    }

    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        presenting: bool,
        tab: InspectorTab,
        vis_thumbs: usize,
        vis_elems: usize,
        vis_files: usize,
    ) -> Option<HitTarget> {
        if presenting {
            if self.btn_pres_prev.contains_point(x, y) {
                return Some(HitTarget::PresPrev);
            }
            if self.btn_pres_next.contains_point(x, y) {
                return Some(HitTarget::PresNext);
            }
            if self.btn_pres_exit.contains_point(x, y) {
                return Some(HitTarget::PresExit);
            }
            if self.pres_canvas.contains_point(x, y) {
                return Some(HitTarget::PresCanvas);
            }
            return None;
        }

        // Toolbar
        let tb = [
            (self.btn_new, HitTarget::BtnNew),
            (self.btn_open, HitTarget::BtnOpen),
            (self.btn_save, HitTarget::BtnSave),
            (self.btn_pdf, HitTarget::BtnPdf),
            (self.btn_present, HitTarget::BtnPresent),
            (self.btn_add_slide, HitTarget::BtnAddSlide),
            (self.btn_dup_slide, HitTarget::BtnDupSlide),
            (self.btn_del_slide, HitTarget::BtnDelSlide),
            (self.btn_theme, HitTarget::BtnTheme),
            (self.btn_layout, HitTarget::BtnLayout),
            (self.btn_add_text, HitTarget::BtnAddText),
            (self.btn_add_shape, HitTarget::BtnAddShape),
            (self.btn_add_table, HitTarget::BtnAddTable),
            (self.btn_undo, HitTarget::BtnUndo),
            (self.btn_redo, HitTarget::BtnRedo),
        ];
        for (r, t) in tb {
            if r.contains_point(x, y) {
                return Some(t);
            }
        }

        // Filmstrip
        if self.btn_slide_up.contains_point(x, y) {
            return Some(HitTarget::BtnSlideUp);
        }
        if self.btn_slide_down.contains_point(x, y) {
            return Some(HitTarget::BtnSlideDown);
        }
        if self.btn_film_prev.contains_point(x, y) {
            return Some(HitTarget::BtnFilmPrev);
        }
        if self.btn_film_next.contains_point(x, y) {
            return Some(HitTarget::BtnFilmNext);
        }
        for vis in 0..vis_thumbs.min(THUMB_VISIBLE) {
            if self.thumb_rect(vis).contains_point(x, y) {
                return Some(HitTarget::Thumb(vis));
            }
        }

        // Stage & Notes
        if self.canvas.contains_point(x, y) {
            return Some(HitTarget::Canvas);
        }
        if self.notes_input.contains_point(x, y) {
            return Some(HitTarget::NotesInput);
        }

        // Inspector tabs
        if self.tab_element.contains_point(x, y) {
            return Some(HitTarget::TabElement);
        }
        if self.tab_files.contains_point(x, y) {
            return Some(HitTarget::TabFiles);
        }

        match tab {
            InspectorTab::Element => {
                for vis in 0..vis_elems.min(ELEM_VISIBLE) {
                    if self.elem_row(vis).contains_point(x, y) {
                        return Some(HitTarget::ElemRow(vis));
                    }
                }
                if self.elem_text_input.contains_point(x, y) {
                    return Some(HitTarget::ElemTextInput);
                }
                let el_btns = [
                    (self.btn_font_dec, HitTarget::BtnFontDec),
                    (self.btn_font_inc, HitTarget::BtnFontInc),
                    (self.btn_bold, HitTarget::BtnBold),
                    (self.btn_cycle_style, HitTarget::BtnCycleStyle),
                    (self.btn_move_l, HitTarget::BtnMoveL),
                    (self.btn_move_u, HitTarget::BtnMoveU),
                    (self.btn_move_d, HitTarget::BtnMoveD),
                    (self.btn_move_r, HitTarget::BtnMoveR),
                    (self.btn_w_dec, HitTarget::BtnWDec),
                    (self.btn_w_inc, HitTarget::BtnWInc),
                    (self.btn_h_dec, HitTarget::BtnHDec),
                    (self.btn_h_inc, HitTarget::BtnHInc),
                    (self.btn_remove_elem, HitTarget::BtnRemoveElem),
                ];
                for (r, t) in el_btns {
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
            InspectorTab::Files => {
                if self.file_path_input.contains_point(x, y) {
                    return Some(HitTarget::FilePathInput);
                }
                if self.btn_files_save.contains_point(x, y) {
                    return Some(HitTarget::BtnFilesSave);
                }
                if self.btn_files_pdf.contains_point(x, y) {
                    return Some(HitTarget::BtnFilesPdf);
                }
                if self.btn_files_refresh.contains_point(x, y) {
                    return Some(HitTarget::BtnFilesRefresh);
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
struct Snapshot {
    deck: Deck,
    current_slide: usize,
    selected_elem: Option<usize>,
}

pub struct DeckEngine {
    pub deck: Deck,
    pub current_slide: usize,
    pub selected_elem: Option<usize>,
    pub film_scroll: usize,
    pub elem_scroll: usize,
    pub inspector_tab: InspectorTab,
    pub focus: FocusField,
    pub presenting: bool,
    pub file_path: String,
    pub home_files: Vec<HomePptxFile>,
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
    pub status_kind: StatusKind,
    pub status_msg: String,
    pub dirty: bool,
    pub drag_elem: Option<(i32, i32, i32, i32)>, // (start_lx, start_ly, orig_x, orig_y)
    pub sem_log: SemanticLogger,
    pub clock_ms: u64,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    typing_snapshotted: bool,
}

impl DeckEngine {
    pub fn new() -> Self {
        let deck = Deck::showcase();
        let initial_sel = deck
            .slides
            .first()
            .and_then(|s| s.elements.iter().position(|e| matches!(e.kind, ElementKind::TextBox { .. })))
            .or_else(|| if deck.slides.first().is_some_and(|s| !s.elements.is_empty()) { Some(0) } else { None });
        Self {
            deck,
            current_slide: 0,
            selected_elem: initial_sel,
            film_scroll: 0,
            elem_scroll: 0,
            inspector_tab: InspectorTab::Element,
            focus: FocusField::None,
            presenting: false,
            file_path: String::from("/home/presentation.pptx"),
            home_files: Vec::new(),
            hover: None,
            pressed: None,
            status_kind: StatusKind::Info,
            status_msg: String::from("Ready — 4 slides (16:9 OOXML .pptx) · Press F5 to present"),
            dirty: false,
            drag_elem: None,
            sem_log: SemanticLogger::new("deckstudio"),
            clock_ms: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            typing_snapshotted: false,
        }
    }

    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.clock_ms = ts_ms;
    }

    pub const fn layout(&self) -> Layout {
        Layout::compute()
    }

    pub fn slide_count(&self) -> usize {
        self.deck.slides.len()
    }

    pub fn active_slide(&self) -> &Slide {
        let idx = self.current_slide.min(self.deck.slides.len().saturating_sub(1));
        &self.deck.slides[idx]
    }

    pub fn active_slide_mut(&mut self) -> &mut Slide {
        let idx = self.current_slide.min(self.deck.slides.len().saturating_sub(1));
        self.current_slide = idx;
        &mut self.deck.slides[idx]
    }

    pub fn active_element(&self) -> Option<&SlideElement> {
        let idx = self.selected_elem?;
        self.active_slide().elements.get(idx)
    }

    pub fn active_element_mut(&mut self) -> Option<&mut SlideElement> {
        let idx = self.selected_elem?;
        self.active_slide_mut().elements.get_mut(idx)
    }

    pub fn set_status(&mut self, kind: StatusKind, msg: impl Into<String>) {
        self.status_kind = kind;
        self.status_msg = msg.into();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(Snapshot {
            deck: self.deck.clone(),
            current_slide: self.current_slide,
            selected_elem: self.selected_elem,
        });
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(Snapshot {
            deck: self.deck.clone(),
            current_slide: self.current_slide,
            selected_elem: self.selected_elem,
        });
        self.deck = prev.deck;
        self.current_slide = prev.current_slide.min(self.deck.slides.len().saturating_sub(1));
        self.selected_elem = prev
            .selected_elem
            .filter(|&i| i < self.active_slide().elements.len());
        self.typing_snapshotted = false;
        self.sync_scrolls();
        self.set_status(StatusKind::Info, "Undid last change");
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(Snapshot {
            deck: self.deck.clone(),
            current_slide: self.current_slide,
            selected_elem: self.selected_elem,
        });
        self.deck = next.deck;
        self.current_slide = next.current_slide.min(self.deck.slides.len().saturating_sub(1));
        self.selected_elem = next
            .selected_elem
            .filter(|&i| i < self.active_slide().elements.len());
        self.typing_snapshotted = false;
        self.sync_scrolls();
        self.set_status(StatusKind::Info, "Redid change");
        true
    }

    fn sync_scrolls(&mut self) {
        let total = self.slide_count();
        if self.current_slide >= total {
            self.current_slide = total.saturating_sub(1);
        }
        if self.current_slide < self.film_scroll {
            self.film_scroll = self.current_slide;
        } else if self.current_slide >= self.film_scroll + THUMB_VISIBLE {
            self.film_scroll = self.current_slide + 1 - THUMB_VISIBLE;
        }
        let max_film = total.saturating_sub(THUMB_VISIBLE);
        if self.film_scroll > max_film {
            self.film_scroll = max_film;
        }

        let ec = self.active_slide().elements.len();
        if let Some(sel) = self.selected_elem {
            if sel >= ec {
                self.selected_elem = if ec > 0 { Some(ec - 1) } else { None };
            }
        }
        if let Some(sel) = self.selected_elem {
            if sel < self.elem_scroll {
                self.elem_scroll = sel;
            } else if sel >= self.elem_scroll + ELEM_VISIBLE {
                self.elem_scroll = sel + 1 - ELEM_VISIBLE;
            }
        }
        let max_el = ec.saturating_sub(ELEM_VISIBLE);
        if self.elem_scroll > max_el {
            self.elem_scroll = max_el;
        }
    }

    fn auto_select_first_element(&mut self) {
        let s = self.active_slide();
        self.selected_elem = s
            .elements
            .iter()
            .position(|e| matches!(e.kind, ElementKind::TextBox { .. }))
            .or_else(|| if !s.elements.is_empty() { Some(0) } else { None });
        self.elem_scroll = 0;
        self.sync_scrolls();
    }

    // --- Slide Operations ---

    pub fn new_deck(&mut self) {
        self.push_undo();
        self.deck = Deck::new_blank(self.deck.theme);
        self.current_slide = 0;
        self.film_scroll = 0;
        self.focus = FocusField::None;
        self.typing_snapshotted = false;
        self.auto_select_first_element();
        self.set_status(StatusKind::Success, "Created new 16:9 presentation");
    }

    pub fn select_slide(&mut self, index: usize) -> bool {
        if index >= self.slide_count() {
            return false;
        }
        self.current_slide = index;
        self.typing_snapshotted = false;
        self.auto_select_first_element();
        self.sync_scrolls();
        self.set_status(
            StatusKind::Info,
            format!(
                "Slide {} / {} — {}",
                self.current_slide + 1,
                self.slide_count(),
                self.active_slide().title_text()
            ),
        );
        true
    }

    pub fn prev_slide(&mut self) -> bool {
        if self.current_slide > 0 {
            self.select_slide(self.current_slide - 1)
        } else {
            false
        }
    }

    pub fn next_slide(&mut self) -> bool {
        if self.current_slide + 1 < self.slide_count() {
            self.select_slide(self.current_slide + 1)
        } else {
            false
        }
    }

    pub fn add_slide(&mut self, layout: LayoutKind) {
        self.push_undo();
        let insert_at = (self.current_slide + 1).min(self.deck.slides.len());
        let slide = self.deck.build_layout_slide(layout, insert_at + 1);
        self.deck.slides.insert(insert_at, slide);
        self.current_slide = insert_at;
        self.typing_snapshotted = false;
        self.auto_select_first_element();
        self.sync_scrolls();
        self.set_status(
            StatusKind::Success,
            format!("Added Slide {} ({})", insert_at + 1, layout.name()),
        );
    }

    pub fn duplicate_slide(&mut self) {
        self.push_undo();
        let mut copy = self.active_slide().clone();
        copy.id = self.deck.alloc_id();
        for el in &mut copy.elements {
            el.id = self.deck.alloc_id();
        }
        let insert_at = self.current_slide + 1;
        self.deck.slides.insert(insert_at, copy);
        self.current_slide = insert_at;
        self.typing_snapshotted = false;
        self.sync_scrolls();
        self.set_status(
            StatusKind::Success,
            format!("Duplicated to Slide {}", insert_at + 1),
        );
    }

    pub fn delete_slide(&mut self) -> bool {
        if self.deck.slides.len() <= 1 {
            self.set_status(StatusKind::Warning, "Cannot delete the only slide");
            return false;
        }
        self.push_undo();
        self.deck.slides.remove(self.current_slide);
        if self.current_slide >= self.deck.slides.len() {
            self.current_slide = self.deck.slides.len() - 1;
        }
        self.typing_snapshotted = false;
        self.auto_select_first_element();
        self.sync_scrolls();
        self.set_status(
            StatusKind::Info,
            format!("Deleted slide — {} slide(s) remain", self.deck.slides.len()),
        );
        true
    }

    pub fn move_slide_up(&mut self) -> bool {
        if self.current_slide == 0 {
            return false;
        }
        self.push_undo();
        self.deck.slides.swap(self.current_slide, self.current_slide - 1);
        self.current_slide -= 1;
        self.sync_scrolls();
        self.set_status(
            StatusKind::Info,
            format!("Moved slide up to position {}", self.current_slide + 1),
        );
        true
    }

    pub fn move_slide_down(&mut self) -> bool {
        if self.current_slide + 1 >= self.deck.slides.len() {
            return false;
        }
        self.push_undo();
        self.deck.slides.swap(self.current_slide, self.current_slide + 1);
        self.current_slide += 1;
        self.sync_scrolls();
        self.set_status(
            StatusKind::Info,
            format!("Moved slide down to position {}", self.current_slide + 1),
        );
        true
    }

    pub fn cycle_theme(&mut self) {
        let next = self.deck.theme.next();
        self.set_theme(next);
    }

    pub fn set_theme(&mut self, theme: ThemeKind) {
        self.push_undo();
        self.deck.apply_theme(theme);
        self.set_status(StatusKind::Success, format!("Theme: {}", theme.name()));
    }

    pub fn cycle_layout(&mut self) {
        let next = self.active_slide().layout.next();
        self.set_layout(next);
    }

    pub fn set_layout(&mut self, next: LayoutKind) {
        self.push_undo();
        let keep_title = self.active_slide().title_text();
        let keep_notes = self.active_slide().notes.clone();
        let num = self.current_slide + 1;
        let mut rebuilt = self.deck.build_layout_slide(next, num);
        rebuilt.notes = keep_notes;
        // Preserve the existing slide title into the new layout's title box
        if !keep_title.is_empty() && keep_title != "Untitled Slide" {
            for el in &mut rebuilt.elements {
                if let ElementKind::TextBox {
                    role: TextRole::Title,
                    text,
                    ..
                } = &mut el.kind
                {
                    *text = keep_title;
                    break;
                }
            }
        }
        self.deck.slides[self.current_slide] = rebuilt;
        self.auto_select_first_element();
        self.set_status(StatusKind::Success, format!("Layout: {}", next.name()));
    }

    pub fn scroll_filmstrip(&mut self, delta: i32) {
        let max_s = self.slide_count().saturating_sub(THUMB_VISIBLE);
        if delta < 0 {
            self.film_scroll = self.film_scroll.saturating_sub((-delta) as usize);
        } else {
            self.film_scroll = (self.film_scroll + delta as usize).min(max_s);
        }
    }

    pub fn scroll_elements(&mut self, delta: i32) {
        let max_s = self.active_slide().elements.len().saturating_sub(ELEM_VISIBLE);
        if delta < 0 {
            self.elem_scroll = self.elem_scroll.saturating_sub((-delta) as usize);
        } else {
            self.elem_scroll = (self.elem_scroll + delta as usize).min(max_s);
        }
    }

    // --- Element Operations ---

    pub fn add_textbox(&mut self) {
        self.push_undo();
        let pal = self.deck.theme.palette();
        let id = self.deck.alloc_id();
        let offset = ((self.active_slide().elements.len() as i32) % 5) * 24;
        let mut el = SlideElement {
            id,
            x: 120 + offset,
            y: 160 + offset,
            w: 440,
            h: 110,
            kind: ElementKind::TextBox {
                text: String::from("New Text Box"),
                role: TextRole::Body,
                font_size: 20,
                bold: false,
                color: pal.text,
                fill: Some(pal.surface),
                border: Some(pal.accent),
            },
        };
        el.clamp_to_slide();
        self.active_slide_mut().elements.push(el);
        self.selected_elem = Some(self.active_slide().elements.len() - 1);
        self.inspector_tab = InspectorTab::Element;
        self.sync_scrolls();
        self.set_status(StatusKind::Success, "Added TextBox element");
    }

    pub fn add_shape(&mut self) {
        self.push_undo();
        let pal = self.deck.theme.palette();
        let id = self.deck.alloc_id();
        let count = self.active_slide().elements.len();
        let kind = match count % 4 {
            0 => ShapeKind::RoundRect,
            1 => ShapeKind::Ellipse,
            2 => ShapeKind::Arrow,
            _ => ShapeKind::Rect,
        };
        let offset = ((count as i32) % 5) * 26;
        let mut el = SlideElement {
            id,
            x: 240 + offset,
            y: 180 + offset,
            w: 240,
            h: 120,
            kind: ElementKind::Shape {
                shape: kind,
                fill: pal.accent,
                stroke: Some(pal.border),
                label: String::from("Callout"),
                label_color: pal.on_accent,
                font_size: 16,
                bold: true,
            },
        };
        el.clamp_to_slide();
        self.active_slide_mut().elements.push(el);
        self.selected_elem = Some(self.active_slide().elements.len() - 1);
        self.inspector_tab = InspectorTab::Element;
        self.sync_scrolls();
        self.set_status(StatusKind::Success, format!("Added {} shape", kind.label()));
    }

    pub fn add_table(&mut self) {
        self.push_undo();
        let pal = self.deck.theme.palette();
        let id = self.deck.alloc_id();
        let mut el = SlideElement {
            id,
            x: 80,
            y: 150,
            w: 800,
            h: 240,
            kind: ElementKind::Table {
                rows: vec![
                    vec![
                        String::from("Item"),
                        String::from("Status"),
                        String::from("Owner"),
                    ],
                    vec![
                        String::from("Core Engine"),
                        String::from("Complete"),
                        String::from("Platform"),
                    ],
                    vec![
                        String::from("OOXML Export"),
                        String::from("Verified"),
                        String::from("Studio"),
                    ],
                ],
                header_bg: pal.header_bg,
                header_fg: pal.header_fg,
                cell_bg: pal.surface,
                cell_alt_bg: pal.surface_alt,
                cell_fg: pal.text,
                border: pal.border,
            },
        };
        el.clamp_to_slide();
        self.active_slide_mut().elements.push(el);
        self.selected_elem = Some(self.active_slide().elements.len() - 1);
        self.inspector_tab = InspectorTab::Element;
        self.sync_scrolls();
        self.set_status(StatusKind::Success, "Added 3x3 Data Table");
    }

    pub fn remove_selected_element(&mut self) -> bool {
        let Some(idx) = self.selected_elem else {
            return false;
        };
        if idx >= self.active_slide().elements.len() {
            return false;
        }
        self.push_undo();
        self.active_slide_mut().elements.remove(idx);
        let len = self.active_slide().elements.len();
        self.selected_elem = if len == 0 {
            None
        } else {
            Some(idx.min(len - 1))
        };
        if self.focus == FocusField::ElementText {
            self.focus = FocusField::None;
        }
        self.sync_scrolls();
        self.set_status(StatusKind::Info, "Removed element");
        true
    }

    pub fn select_element(&mut self, index: usize) -> bool {
        if index >= self.active_slide().elements.len() {
            return false;
        }
        self.selected_elem = Some(index);
        self.typing_snapshotted = false;
        self.sync_scrolls();
        true
    }

    pub fn nudge_selected(&mut self, dx: i32, dy: i32) -> bool {
        if self.selected_elem.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            el.x += dx;
            el.y += dy;
            el.clamp_to_slide();
            return true;
        }
        false
    }

    pub fn resize_selected(&mut self, dw: i32, dh: i32) -> bool {
        if self.selected_elem.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            el.w += dw;
            el.h += dh;
            el.clamp_to_slide();
            return true;
        }
        false
    }

    pub fn set_selected_text(&mut self, text: &str) -> bool {
        if self.selected_elem.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            el.set_text_value(text);
            self.typing_snapshotted = false;
            return true;
        }
        false
    }

    pub fn set_speaker_notes(&mut self, notes: &str) {
        self.push_undo();
        self.active_slide_mut().notes = String::from(notes);
        self.typing_snapshotted = false;
    }

    pub fn adjust_selected_font(&mut self, delta: i32) -> bool {
        if self.selected_elem.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            el.adjust_font_size(delta);
            return true;
        }
        false
    }

    pub fn set_selected_font_size(&mut self, pt: u16) -> bool {
        if self.selected_elem.is_none() {
            return false;
        }
        let clamped = pt.clamp(10, 48);
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            match &mut el.kind {
                ElementKind::TextBox { font_size, .. } | ElementKind::Shape { font_size, .. } => {
                    *font_size = clamped;
                }
                ElementKind::Table { .. } => {}
            }
            return true;
        }
        false
    }

    pub fn set_selected_bold(&mut self, value: bool) -> bool {
        if self.selected_elem.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            match &mut el.kind {
                ElementKind::TextBox { bold, .. } | ElementKind::Shape { bold, .. } => {
                    *bold = value;
                }
                ElementKind::Table { .. } => {}
            }
            return true;
        }
        false
    }

    pub fn set_selected_bounds(
        &mut self,
        x: Option<i32>,
        y: Option<i32>,
        w: Option<i32>,
        h: Option<i32>,
    ) -> bool {
        if self.selected_elem.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            if let Some(nx) = x {
                el.x = nx;
            }
            if let Some(ny) = y {
                el.y = ny;
            }
            if let Some(nw) = w {
                el.w = nw;
            }
            if let Some(nh) = h {
                el.h = nh;
            }
            el.clamp_to_slide();
            return true;
        }
        false
    }

    pub fn set_selected_color(&mut self, color: u32) -> bool {
        if self.selected_elem.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            el.apply_color(color);
            return true;
        }
        false
    }

    pub fn toggle_selected_bold(&mut self) -> bool {
        if self.selected_elem.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            el.toggle_bold();
            return true;
        }
        false
    }

    pub fn cycle_selected_style(&mut self) -> bool {
        if self.selected_elem.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            el.cycle_style();
            return true;
        }
        false
    }

    pub fn apply_swatch(&mut self, idx: usize) -> bool {
        if self.selected_elem.is_none() || idx >= 6 {
            return false;
        }
        let color = self.deck.theme.palette().swatches()[idx];
        self.push_undo();
        if let Some(el) = self.active_element_mut() {
            el.apply_color(color);
            return true;
        }
        false
    }

    // --- Presenter Mode ---

    pub fn enter_presenter(&mut self) {
        self.presenting = true;
        self.focus = FocusField::None;
        self.drag_elem = None;
        self.set_status(
            StatusKind::Success,
            format!(
                "Presenting Slide {} / {} (Arrows/Space to advance, Esc to exit)",
                self.current_slide + 1,
                self.slide_count()
            ),
        );
    }

    pub fn exit_presenter(&mut self) {
        self.presenting = false;
        self.set_status(StatusKind::Info, "Exited Presenter Mode");
    }

    pub fn toggle_presenter(&mut self) {
        if self.presenting {
            self.exit_presenter();
        } else {
            self.enter_presenter();
        }
    }

    // --- Text Editing (Keyboard) ---

    pub fn handle_text_char(&mut self, ch: char) -> bool {
        match self.focus {
            FocusField::None => false,
            FocusField::ElementText => {
                if self.selected_elem.is_none() {
                    return false;
                }
                if !self.typing_snapshotted {
                    self.push_undo();
                    self.typing_snapshotted = true;
                }
                if let Some(el) = self.active_element_mut() {
                    let mut val = el.text_value();
                    if ch == '\x7F' || ch == '\x08' {
                        val.pop();
                    } else if ch == '\r' || ch == '\n' {
                        if val.len() < 1024 {
                            val.push('\n');
                        }
                    } else if !ch.is_control() && val.len() + ch.len_utf8() <= 1024 {
                        val.push(ch);
                    } else {
                        return false;
                    }
                    el.set_text_value(&val);
                    return true;
                }
                false
            }
            FocusField::SpeakerNotes => {
                if !self.typing_snapshotted {
                    self.push_undo();
                    self.typing_snapshotted = true;
                }
                let notes = &mut self.active_slide_mut().notes;
                if ch == '\x7F' || ch == '\x08' {
                    notes.pop();
                } else if ch == '\r' || ch == '\n' {
                    if notes.len() < 1024 {
                        notes.push('\n');
                    }
                } else if !ch.is_control() && notes.len() + ch.len_utf8() <= 1024 {
                    notes.push(ch);
                } else {
                    return false;
                }
                true
            }
            FocusField::FilePath => {
                if ch == '\x7F' || ch == '\x08' {
                    self.file_path.pop();
                    true
                } else if !ch.is_control() && self.file_path.len() + ch.len_utf8() <= 180 {
                    self.file_path.push(ch);
                    true
                } else {
                    false
                }
            }
        }
    }

    // --- Pointer Canvas Selection & Drag ---

    pub fn canvas_mouse_down(&mut self, px: i32, py: i32) -> bool {
        let lay = self.layout();
        let Some((lx, ly)) = lay.canvas_to_logical(px, py) else {
            return false;
        };
        let hit_idx = self
            .active_slide()
            .elements
            .iter()
            .enumerate()
            .rev()
            .find(|(_, el)| el.contains_logical(lx, ly))
            .map(|(i, _)| i);
        self.focus = FocusField::None;
        self.typing_snapshotted = false;
        if let Some(idx) = hit_idx {
            self.selected_elem = Some(idx);
            self.inspector_tab = InspectorTab::Element;
            self.sync_scrolls();
            let (el_x, el_y, el_label) = {
                let el = &self.active_slide().elements[idx];
                (el.x, el.y, el.short_label())
            };
            self.drag_elem = Some((lx, ly, el_x, el_y));
            self.set_status(StatusKind::Info, format!("Selected {el_label}"));
        } else {
            self.selected_elem = None;
            self.drag_elem = None;
        }
        true
    }

    pub fn canvas_mouse_drag(&mut self, px: i32, py: i32) -> bool {
        let Some((start_lx, start_ly, orig_x, orig_y)) = self.drag_elem else {
            return false;
        };
        let lay = self.layout();
        let Some((lx, ly)) = lay.canvas_to_logical(px, py) else {
            return false;
        };
        let dx = lx - start_lx;
        let dy = ly - start_ly;
        if dx == 0 && dy == 0 {
            return false;
        }
        if !self.typing_snapshotted {
            self.push_undo();
            self.typing_snapshotted = true;
        }
        if let Some(el) = self.active_element_mut() {
            el.x = orig_x + dx;
            el.y = orig_y + dy;
            el.clamp_to_slide();
            return true;
        }
        false
    }

    pub fn canvas_mouse_up(&mut self) {
        self.drag_elem = None;
        self.typing_snapshotted = false;
    }

    // --- Click Dispatcher ---

    pub fn pdf_export_path(&self) -> String {
        let p = self.file_path.trim();
        if p.is_empty() {
            return String::from("/home/presentation.pdf");
        }
        if let Some(stem) = p.strip_suffix(".pptx") {
            format!("{stem}.pdf")
        } else if let Some(stem) = p.strip_suffix(".PPTX") {
            format!("{stem}.pdf")
        } else if p.ends_with(".pdf") || p.ends_with(".PDF") {
            String::from(p)
        } else {
            format!("{p}.pdf")
        }
    }

    pub fn pptx_save_path(&self) -> String {
        let p = self.file_path.trim();
        if p.is_empty() {
            return String::from("/home/presentation.pptx");
        }
        if p.ends_with(".pptx") || p.ends_with(".PPTX") {
            String::from(p)
        } else if let Some(stem) = p.strip_suffix(".pdf") {
            format!("{stem}.pptx")
        } else {
            format!("{p}.pptx")
        }
    }

    pub fn handle_click(&mut self, target: HitTarget) -> Option<PendingIo> {
        match target {
            HitTarget::BtnNew => {
                self.new_deck();
                None
            }
            HitTarget::BtnOpen => {
                self.inspector_tab = InspectorTab::Files;
                self.focus = FocusField::None;
                Some(PendingIo::RefreshFiles)
            }
            HitTarget::BtnSave | HitTarget::BtnFilesSave => {
                Some(PendingIo::SavePptx(self.pptx_save_path()))
            }
            HitTarget::BtnPdf | HitTarget::BtnFilesPdf => {
                Some(PendingIo::ExportPdf(self.pdf_export_path()))
            }
            HitTarget::BtnPresent => {
                self.enter_presenter();
                None
            }
            HitTarget::BtnAddSlide => {
                let next_layout = self.active_slide().layout.next();
                self.add_slide(next_layout);
                None
            }
            HitTarget::BtnDupSlide => {
                self.duplicate_slide();
                None
            }
            HitTarget::BtnDelSlide => {
                self.delete_slide();
                None
            }
            HitTarget::BtnTheme => {
                self.cycle_theme();
                None
            }
            HitTarget::BtnLayout => {
                self.cycle_layout();
                None
            }
            HitTarget::BtnAddText => {
                self.add_textbox();
                None
            }
            HitTarget::BtnAddShape => {
                self.add_shape();
                None
            }
            HitTarget::BtnAddTable => {
                self.add_table();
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
            HitTarget::BtnSlideUp => {
                self.move_slide_up();
                None
            }
            HitTarget::BtnSlideDown => {
                self.move_slide_down();
                None
            }
            HitTarget::Thumb(vis) => {
                self.select_slide(self.film_scroll + vis);
                None
            }
            HitTarget::BtnFilmPrev => {
                self.film_scroll = self.film_scroll.saturating_sub(1);
                None
            }
            HitTarget::BtnFilmNext => {
                let max_s = self.slide_count().saturating_sub(THUMB_VISIBLE);
                if self.film_scroll < max_s {
                    self.film_scroll += 1;
                }
                None
            }
            HitTarget::Canvas => None, // handled on mouse down for immediate selection/drag
            HitTarget::NotesInput => {
                self.focus = FocusField::SpeakerNotes;
                self.typing_snapshotted = false;
                None
            }
            HitTarget::TabElement => {
                self.inspector_tab = InspectorTab::Element;
                None
            }
            HitTarget::TabFiles => {
                self.inspector_tab = InspectorTab::Files;
                Some(PendingIo::RefreshFiles)
            }
            HitTarget::ElemRow(vis) => {
                self.select_element(self.elem_scroll + vis);
                None
            }
            HitTarget::ElemTextInput => {
                if self.selected_elem.is_some() {
                    self.focus = FocusField::ElementText;
                    self.typing_snapshotted = false;
                }
                None
            }
            HitTarget::BtnFontDec => {
                self.adjust_selected_font(-2);
                None
            }
            HitTarget::BtnFontInc => {
                self.adjust_selected_font(2);
                None
            }
            HitTarget::BtnBold => {
                self.toggle_selected_bold();
                None
            }
            HitTarget::BtnCycleStyle => {
                self.cycle_selected_style();
                None
            }
            HitTarget::Swatch(i) => {
                self.apply_swatch(i);
                None
            }
            HitTarget::BtnMoveL => {
                self.nudge_selected(-20, 0);
                None
            }
            HitTarget::BtnMoveU => {
                self.nudge_selected(0, -20);
                None
            }
            HitTarget::BtnMoveD => {
                self.nudge_selected(0, 20);
                None
            }
            HitTarget::BtnMoveR => {
                self.nudge_selected(20, 0);
                None
            }
            HitTarget::BtnWDec => {
                self.resize_selected(-24, 0);
                None
            }
            HitTarget::BtnWInc => {
                self.resize_selected(24, 0);
                None
            }
            HitTarget::BtnHDec => {
                self.resize_selected(0, -20);
                None
            }
            HitTarget::BtnHInc => {
                self.resize_selected(0, 20);
                None
            }
            HitTarget::BtnRemoveElem => {
                self.remove_selected_element();
                None
            }
            HitTarget::FilePathInput => {
                self.focus = FocusField::FilePath;
                None
            }
            HitTarget::BtnFilesRefresh => Some(PendingIo::RefreshFiles),
            HitTarget::FileRow(vis) => self
                .home_files
                .get(vis)
                .map(|f| PendingIo::LoadFile(f.path.clone())),
            HitTarget::PresPrev => {
                self.prev_slide();
                None
            }
            HitTarget::PresNext | HitTarget::PresCanvas => {
                if !self.next_slide() {
                    self.exit_presenter();
                }
                None
            }
            HitTarget::PresExit => {
                self.exit_presenter();
                None
            }
        }
    }

    // --- Filesystem I/O via studio_io::FsBackend ---

    #[cfg(not(target_os = "none"))]
    pub fn execute_io<F: FsBackend>(&mut self, fs: &mut F, op: PendingIo) {
        self.execute_io_with_actor(fs, op, LogActor::App);
    }

    pub fn execute_io_with_actor<F: FsBackend>(
        &mut self,
        fs: &mut F,
        op: PendingIo,
        actor: LogActor,
    ) {
        let ts = self.clock_ms;
        match op {
            PendingIo::RefreshFiles => {
                let mut found: Vec<HomePptxFile> = Vec::new();
                for dir in ["/home", "/home/Documents"] {
                    if let Ok(entries) = fs.list_dir(dir) {
                        for e in entries {
                            if e.is_dir {
                                continue;
                            }
                            if e.name.to_ascii_lowercase().ends_with(".pptx") {
                                let full = format!("{}/{}", dir.trim_end_matches('/'), e.name);
                                if !found.iter().any(|x| x.path == full) {
                                    found.push(HomePptxFile {
                                        name: e.name,
                                        path: full,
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
                self.set_status(
                    StatusKind::Info,
                    format!("Scanned /home — found {n} .pptx presentation(s)"),
                );
                self.sem_log.log_file(
                    ts,
                    actor,
                    "files.refresh",
                    "/home",
                    &format!("{n} pptx"),
                );
            }
            PendingIo::LoadFile(path) => {
                if !path.starts_with('/') || path.contains("..") {
                    self.set_status(StatusKind::Warning, format!("Invalid path: {path}"));
                    self.sem_log
                        .log_error(ts, 0, "pptx.load", &path, "invalid path");
                    return;
                }
                match fs.read_file(&path, MAX_FILE_READ_BYTES) {
                    Ok(bytes) => match parse_pptx(&bytes) {
                        Ok(loaded) => {
                            self.push_undo();
                            let n = loaded.slides.len();
                            self.deck = loaded;
                            self.file_path = path.clone();
                            self.current_slide = 0;
                            self.film_scroll = 0;
                            self.dirty = false;
                            self.auto_select_first_element();
                            self.set_status(
                                StatusKind::Success,
                                format!("Opened {path} ({n} slides)"),
                            );
                            self.sem_log.log_file(
                                ts,
                                actor,
                                "pptx.load",
                                &path,
                                &format!("{n} slides {}B", bytes.len()),
                            );
                        }
                        Err(e) => {
                            self.set_status(
                                StatusKind::Warning,
                                format!("Failed to parse {path}: {e}"),
                            );
                            self.sem_log
                                .log_error(ts, 0, "pptx.load", &path, &format!("parse: {e}"));
                        }
                    },
                    Err(e) => {
                        self.set_status(StatusKind::Warning, format!("Read failed ({path}): {e}"));
                        self.sem_log
                            .log_error(ts, 0, "pptx.load", &path, &format!("read: {e}"));
                    }
                }
            }
            PendingIo::SavePptx(path) => {
                if !path.starts_with('/') || path.contains("..") {
                    self.set_status(StatusKind::Warning, format!("Invalid path: {path}"));
                    self.sem_log
                        .log_error(ts, 0, "pptx.save", &path, "invalid path");
                    return;
                }
                let bytes = write_pptx(&self.deck);
                match fs.write_file(&path, &bytes) {
                    Ok(()) => {
                        self.file_path = path.clone();
                        self.dirty = false;
                        self.set_status(
                            StatusKind::Success,
                            format!(
                                "Saved {path} ({} slides, {} B)",
                                self.slide_count(),
                                bytes.len()
                            ),
                        );
                        self.sem_log.log_file(
                            ts,
                            actor,
                            "pptx.save",
                            &path,
                            &format!("{} slides {}B", self.slide_count(), bytes.len()),
                        );
                        // Refresh file listing quietly
                        let mut found = self.home_files.clone();
                        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                        if let Some(slot) = found.iter_mut().find(|f| f.path == path) {
                            slot.size = bytes.len() as u64;
                        } else if path.starts_with("/home/") {
                            found.push(HomePptxFile {
                                name,
                                path,
                                size: bytes.len() as u64,
                            });
                            found.sort_by(|a, b| a.name.cmp(&b.name));
                        }
                        self.home_files = found;
                    }
                    Err(e) => {
                        self.set_status(StatusKind::Warning, format!("Save failed ({path}): {e}"));
                        self.sem_log
                            .log_error(ts, 0, "pptx.save", &path, &format!("write: {e}"));
                    }
                }
            }
            PendingIo::ExportPdf(path) => {
                if !path.starts_with('/') || path.contains("..") {
                    self.set_status(StatusKind::Warning, format!("Invalid path: {path}"));
                    self.sem_log
                        .log_error(ts, 0, "pdf.export", &path, "invalid path");
                    return;
                }
                let pdf = export_pdf(&self.deck);
                match fs.write_file(&path, &pdf) {
                    Ok(()) => {
                        self.set_status(
                            StatusKind::Success,
                            format!(
                                "Exported PDF {path} ({} pages, {} B)",
                                self.slide_count(),
                                pdf.len()
                            ),
                        );
                        self.sem_log.log_file(
                            ts,
                            actor,
                            "pdf.export",
                            &path,
                            &format!("{} pages {}B", self.slide_count(), pdf.len()),
                        );
                    }
                    Err(e) => {
                        self.set_status(
                            StatusKind::Warning,
                            format!("PDF export failed ({path}): {e}"),
                        );
                        self.sem_log
                            .log_error(ts, 0, "pdf.export", &path, &format!("write: {e}"));
                    }
                }
            }
        }
    }
}
