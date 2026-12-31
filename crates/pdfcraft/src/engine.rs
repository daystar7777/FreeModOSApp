//! Pure `no_std + alloc` workbench state, page manipulation, layout geometry, hit-testing, and tests.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use app_semantic::SemanticLogger;
use gui_core::Rect;

use crate::pdf::{
    estimate_pdf_stats, parse_pdf, verify_pdf_structure, write_pdf, PageKind, PageSize,
    PdfDocumentMeta, PdfPageSpec, Rotation,
};

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

pub const GRID_COLS: usize = 3;
pub const GRID_VISIBLE_ROWS: usize = 2;
pub const GRID_VISIBLE_SLOTS: usize = GRID_COLS * GRID_VISIBLE_ROWS;
pub const LIB_VISIBLE_ROWS: usize = 5;
const MAX_UNDO: usize = 32;
const MAX_PAGES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    DocName,
    PageTitle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackId {
    Q4Packet,
    TechSpecs,
    InvoiceKit,
    BlankSheet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibrarySource {
    DiskFile { size_bytes: u64 },
    BuiltinPack(PackId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    pub filename: String,
    pub label: String,
    pub detail: String,
    pub source: LibrarySource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub id: u32,
    pub spec: PdfPageSpec,
    pub selected: bool,
    pub split_after: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UndoSnapshot {
    pages: Vec<Page>,
    focused_page: usize,
    scroll_row: usize,
    label: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    // Top toolbar
    BtnNewPage,
    BtnMerge,
    BtnRotL,
    BtnRotR,
    BtnMoveLeft,
    BtnMoveRight,
    BtnDuplicate,
    BtnSplitToggle,
    BtnDelete,
    BtnUndo,
    BtnReverse,
    BtnExport,

    // Left sidebar
    InputDocName,
    BtnSelectAll,
    BtnSelectOdd,
    BtnSelectEven,
    BtnSelectInvert,
    BtnExtractSelected,
    BtnSplitExport,
    BtnLibUp,
    BtnLibDown,
    BtnRefreshLib,
    LibRow(usize),
    BtnLibLoad,
    BtnLibMerge,

    // Center canvas
    BtnScrollUp,
    BtnScrollDown,
    PageCard(usize),
    PageCheck(usize),
    PageSplitBar(usize),

    // Right inspector
    InputPageTitle,
    BtnSizeA4,
    BtnSizeLetter,
    BtnSizeSlide,
    BtnInspRotL,
    BtnInspRotR,
    BtnInspRot180,
    BtnInspCrop,
    BtnInspSplit,
    BtnInspLayout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingFsOp {
    ExportSingle {
        filename: String,
        bytes: Vec<u8>,
        page_count: usize,
        obj_count: usize,
        kind_label: &'static str,
    },
    ExportSplitParts {
        parts: Vec<(String, Vec<u8>, usize)>,
    },
    LoadDiskFile {
        filename: String,
        merge: bool,
    },
    RefreshDiskFiles,
}

/// Exact integer layout geometry for PDFCraft (820 x 560).
pub struct Layout {
    // Structural regions
    pub toolbar: Rect,
    pub left_panel: Rect,
    pub center_panel: Rect,
    pub center_header: Rect,
    pub right_panel: Rect,
    pub status_bar: Rect,

    // Top toolbar buttons
    pub btn_new_page: Rect,
    pub btn_merge: Rect,
    pub btn_rot_l: Rect,
    pub btn_rot_r: Rect,
    pub btn_move_l: Rect,
    pub btn_move_r: Rect,
    pub btn_dup: Rect,
    pub btn_split: Rect,
    pub btn_del: Rect,
    pub btn_undo: Rect,
    pub btn_reverse: Rect,
    pub btn_export: Rect,

    // Left sidebar controls
    pub input_doc_name: Rect,
    pub btn_sel_all: Rect,
    pub btn_sel_odd: Rect,
    pub btn_sel_even: Rect,
    pub btn_sel_inv: Rect,
    pub btn_extract: Rect,
    pub btn_split_export: Rect,
    pub btn_lib_up: Rect,
    pub btn_lib_dn: Rect,
    pub btn_refresh_lib: Rect,
    pub lib_rows: [Rect; LIB_VISIBLE_ROWS],
    pub btn_lib_load: Rect,
    pub btn_lib_merge: Rect,

    // Center scroll controls & 3x2 visible card slots
    pub btn_scroll_up: Rect,
    pub btn_scroll_dn: Rect,
    pub card_slots: [Rect; GRID_VISIBLE_SLOTS],
    pub check_slots: [Rect; GRID_VISIBLE_SLOTS],
    pub split_slots: [Rect; GRID_VISIBLE_SLOTS],

    // Right inspector controls
    pub input_page_title: Rect,
    pub meta_box: Rect,
    pub btn_size_a4: Rect,
    pub btn_size_letter: Rect,
    pub btn_size_slide: Rect,
    pub btn_insp_rot_l: Rect,
    pub btn_insp_rot_r: Rect,
    pub btn_insp_rot_180: Rect,
    pub btn_insp_crop: Rect,
    pub btn_insp_split: Rect,
    pub btn_insp_layout: Rect,
    pub preview_box: Rect,
}

impl Layout {
    pub const fn compute() -> Self {
        let w = WIN_W as i32;
        let h = WIN_H as i32;

        let toolbar = Rect::new(1, TITLEBAR_H, w - 1, 72);
        let status_bar = Rect::new(1, h - 26, w - 1, h - 1);
        let left_panel = Rect::new(1, 72, 188, h - 26);
        let center_panel = Rect::new(188, 72, 620, h - 26);
        let center_header = Rect::new(188, 72, 620, 98);
        let right_panel = Rect::new(620, 72, w - 1, h - 26);

        // Top toolbar buttons (y = 39..65, h = 26)
        let ty = 39;
        let th = 26;
        let btn_new_page = Rect::from_xywh(10, ty, 60, th);
        let btn_merge = Rect::from_xywh(75, ty, 58, th);
        let btn_rot_l = Rect::from_xywh(144, ty, 54, th);
        let btn_rot_r = Rect::from_xywh(203, ty, 54, th);
        let btn_move_l = Rect::from_xywh(262, ty, 52, th);
        let btn_move_r = Rect::from_xywh(319, ty, 52, th);
        let btn_dup = Rect::from_xywh(376, ty, 44, th);
        let btn_split = Rect::from_xywh(425, ty, 50, th);
        let btn_del = Rect::from_xywh(480, ty, 44, th);
        let btn_undo = Rect::from_xywh(535, ty, 52, th);
        let btn_reverse = Rect::from_xywh(592, ty, 54, th);
        let btn_export = Rect::from_xywh(704, ty, 106, th);

        // Left sidebar (x = 10..178, inner width = 168)
        let input_doc_name = Rect::from_xywh(10, 98, 168, 26);
        let btn_sel_all = Rect::from_xywh(10, 152, 81, 24);
        let btn_sel_odd = Rect::from_xywh(97, 152, 81, 24);
        let btn_sel_even = Rect::from_xywh(10, 181, 81, 24);
        let btn_sel_inv = Rect::from_xywh(97, 181, 81, 24);
        let btn_extract = Rect::from_xywh(10, 211, 81, 24);
        let btn_split_export = Rect::from_xywh(97, 211, 81, 24);

        let btn_lib_up = Rect::from_xywh(92, 244, 19, 20);
        let btn_lib_dn = Rect::from_xywh(113, 244, 19, 20);
        let btn_refresh_lib = Rect::from_xywh(135, 244, 43, 20);
        let mut lib_rows = [Rect::EMPTY; LIB_VISIBLE_ROWS];
        let mut ri = 0;
        while ri < LIB_VISIBLE_ROWS {
            lib_rows[ri] = Rect::from_xywh(10, 270 + (ri as i32) * 42, 168, 38);
            ri += 1;
        }
        let btn_lib_load = Rect::from_xywh(10, 492, 81, 28);
        let btn_lib_merge = Rect::from_xywh(97, 492, 81, 28);

        // Center scroll buttons & 3x2 card slots
        let btn_scroll_up = Rect::from_xywh(548, 75, 30, 20);
        let btn_scroll_dn = Rect::from_xywh(582, 75, 30, 20);

        let mut card_slots = [Rect::EMPTY; GRID_VISIBLE_SLOTS];
        let mut check_slots = [Rect::EMPTY; GRID_VISIBLE_SLOTS];
        let mut split_slots = [Rect::EMPTY; GRID_VISIBLE_SLOTS];
        let mut s = 0;
        while s < GRID_VISIBLE_SLOTS {
            let row = (s / GRID_COLS) as i32;
            let col = (s % GRID_COLS) as i32;
            let cx = 196 + col * 142;
            let cy = 104 + row * 218;
            card_slots[s] = Rect::from_xywh(cx, cy, 130, 204);
            check_slots[s] = Rect::from_xywh(cx + 106, cy + 4, 20, 20);
            let split_w = if col == (GRID_COLS as i32 - 1) { 9 } else { 12 };
            split_slots[s] = Rect::from_xywh(cx + 130, cy + 16, split_w, 172);
            s += 1;
        }

        // Right inspector (x = 630..809, inner width = 179)
        let input_page_title = Rect::from_xywh(630, 120, 179, 26);
        let meta_box = Rect::from_xywh(630, 154, 179, 64);

        let btn_size_a4 = Rect::from_xywh(630, 242, 56, 24);
        let btn_size_letter = Rect::from_xywh(691, 242, 56, 24);
        let btn_size_slide = Rect::from_xywh(752, 242, 57, 24);

        let btn_insp_rot_l = Rect::from_xywh(630, 290, 56, 24);
        let btn_insp_rot_r = Rect::from_xywh(691, 290, 56, 24);
        let btn_insp_rot_180 = Rect::from_xywh(752, 290, 57, 24);

        let btn_insp_crop = Rect::from_xywh(630, 320, 87, 24);
        let btn_insp_split = Rect::from_xywh(722, 320, 87, 24);

        let btn_insp_layout = Rect::from_xywh(630, 368, 179, 24);
        let preview_box = Rect::from_xywh(630, 416, 179, 72);

        Self {
            toolbar,
            left_panel,
            center_panel,
            center_header,
            right_panel,
            status_bar,
            btn_new_page,
            btn_merge,
            btn_rot_l,
            btn_rot_r,
            btn_move_l,
            btn_move_r,
            btn_dup,
            btn_split,
            btn_del,
            btn_undo,
            btn_reverse,
            btn_export,
            input_doc_name,
            btn_sel_all,
            btn_sel_odd,
            btn_sel_even,
            btn_sel_inv,
            btn_extract,
            btn_split_export,
            btn_lib_up,
            btn_lib_dn,
            btn_refresh_lib,
            lib_rows,
            btn_lib_load,
            btn_lib_merge,
            btn_scroll_up,
            btn_scroll_dn,
            card_slots,
            check_slots,
            split_slots,
            input_page_title,
            meta_box,
            btn_size_a4,
            btn_size_letter,
            btn_size_slide,
            btn_insp_rot_l,
            btn_insp_rot_r,
            btn_insp_rot_180,
            btn_insp_crop,
            btn_insp_split,
            btn_insp_layout,
            preview_box,
        }
    }

    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        scroll_row: usize,
        page_count: usize,
        lib_scroll: usize,
        lib_count: usize,
    ) -> Option<HitTarget> {
        let btns: [(Rect, HitTarget); 31] = [
            (self.btn_new_page, HitTarget::BtnNewPage),
            (self.btn_merge, HitTarget::BtnMerge),
            (self.btn_rot_l, HitTarget::BtnRotL),
            (self.btn_rot_r, HitTarget::BtnRotR),
            (self.btn_move_l, HitTarget::BtnMoveLeft),
            (self.btn_move_r, HitTarget::BtnMoveRight),
            (self.btn_dup, HitTarget::BtnDuplicate),
            (self.btn_split, HitTarget::BtnSplitToggle),
            (self.btn_del, HitTarget::BtnDelete),
            (self.btn_undo, HitTarget::BtnUndo),
            (self.btn_reverse, HitTarget::BtnReverse),
            (self.btn_export, HitTarget::BtnExport),
            (self.input_doc_name, HitTarget::InputDocName),
            (self.btn_sel_all, HitTarget::BtnSelectAll),
            (self.btn_sel_odd, HitTarget::BtnSelectOdd),
            (self.btn_sel_even, HitTarget::BtnSelectEven),
            (self.btn_sel_inv, HitTarget::BtnSelectInvert),
            (self.btn_extract, HitTarget::BtnExtractSelected),
            (self.btn_split_export, HitTarget::BtnSplitExport),
            (self.btn_lib_up, HitTarget::BtnLibUp),
            (self.btn_lib_dn, HitTarget::BtnLibDown),
            (self.btn_refresh_lib, HitTarget::BtnRefreshLib),
            (self.btn_lib_load, HitTarget::BtnLibLoad),
            (self.btn_lib_merge, HitTarget::BtnLibMerge),
            (self.btn_scroll_up, HitTarget::BtnScrollUp),
            (self.btn_scroll_dn, HitTarget::BtnScrollDown),
            (self.input_page_title, HitTarget::InputPageTitle),
            (self.btn_size_a4, HitTarget::BtnSizeA4),
            (self.btn_size_letter, HitTarget::BtnSizeLetter),
            (self.btn_size_slide, HitTarget::BtnSizeSlide),
            (self.btn_insp_rot_l, HitTarget::BtnInspRotL),
        ];
        for (r, target) in btns {
            if r.contains_point(x, y) {
                return Some(target);
            }
        }
        let insp_more: [(Rect, HitTarget); 5] = [
            (self.btn_insp_rot_r, HitTarget::BtnInspRotR),
            (self.btn_insp_rot_180, HitTarget::BtnInspRot180),
            (self.btn_insp_crop, HitTarget::BtnInspCrop),
            (self.btn_insp_split, HitTarget::BtnInspSplit),
            (self.btn_insp_layout, HitTarget::BtnInspLayout),
        ];
        for (r, target) in insp_more {
            if r.contains_point(x, y) {
                return Some(target);
            }
        }

        for (slot, r) in self.lib_rows.iter().enumerate() {
            let idx = lib_scroll + slot;
            if idx < lib_count && r.contains_point(x, y) {
                return Some(HitTarget::LibRow(idx));
            }
        }

        let first_idx = scroll_row * GRID_COLS;
        for slot in 0..GRID_VISIBLE_SLOTS {
            let page_idx = first_idx + slot;
            if page_idx >= page_count {
                break;
            }
            if self.check_slots[slot].contains_point(x, y) {
                return Some(HitTarget::PageCheck(page_idx));
            }
            if self.card_slots[slot].contains_point(x, y) {
                return Some(HitTarget::PageCard(page_idx));
            }
            if page_idx + 1 < page_count && self.split_slots[slot].contains_point(x, y) {
                return Some(HitTarget::PageSplitBar(page_idx));
            }
        }

        None
    }
}

pub const LAYOUT: Layout = Layout::compute();

pub fn pack_pages(pack: PackId) -> Vec<PdfPageSpec> {
    match pack {
        PackId::Q4Packet => vec![
            PdfPageSpec {
                title: String::from("Q4 Launch Plan"),
                subtitle: String::from("FreeModOS Platform Release Brief"),
                body_lines: vec![
                    String::from("Prepared by Product Engineering"),
                    String::from("Milestone: Native App Store Wave 2"),
                    String::from("Distribution: Signed Hybrid .fmp"),
                    String::from("Status: Ready for Final Review"),
                ],
                source_doc: String::from("Q4_Launch_Plan.pdf"),
                source_page: 1,
                size: PageSize::A4,
                rotation: Rotation::Deg0,
                kind: PageKind::Cover,
                accent_idx: 0,
                crop_pct: 0,
            },
            PdfPageSpec {
                title: String::from("Executive Summary"),
                subtitle: String::from("Key objectives & release scope"),
                body_lines: vec![
                    String::from("- Zero-copy uitk rendering at 60 FPS"),
                    String::from("- Hybrid Ed25519 + ML-DSA-65 signing"),
                    String::from("- Offline-first VFS storage under /home"),
                    String::from("- Verified on live x86_64 QEMU desktop"),
                ],
                source_doc: String::from("Q4_Launch_Plan.pdf"),
                source_page: 2,
                size: PageSize::A4,
                rotation: Rotation::Deg0,
                kind: PageKind::Report,
                accent_idx: 0,
                crop_pct: 0,
            },
            PdfPageSpec {
                title: String::from("Throughput Metrics"),
                subtitle: String::from("Monthly package installs & boot time"),
                body_lines: vec![
                    String::from("Q1: 12.4k   Q2: 19.8k   Q3: 27.1k"),
                    String::from("Q4 Target: 36.5k verified installs"),
                    String::from("Median app launch latency: 42 ms"),
                ],
                source_doc: String::from("Q4_Launch_Plan.pdf"),
                source_page: 3,
                size: PageSize::A4,
                rotation: Rotation::Deg0,
                kind: PageKind::Chart,
                accent_idx: 1,
                crop_pct: 0,
            },
            PdfPageSpec {
                title: String::from("Budget Breakdown"),
                subtitle: String::from("FY2026 Infrastructure & QA Allocation"),
                body_lines: vec![
                    String::from("ITEM                 Q3        Q4"),
                    String::from("Build Runners     4,200     5,100"),
                    String::from("Security Audits   6,500     7,800"),
                    String::from("Test Devices      3,100     4,400"),
                    String::from("TOTAL            13,800    17,300"),
                ],
                source_doc: String::from("Budget_2026.pdf"),
                source_page: 1,
                size: PageSize::A4,
                rotation: Rotation::Deg0,
                kind: PageKind::Table,
                accent_idx: 2,
                crop_pct: 0,
            },
            PdfPageSpec {
                title: String::from("Vendor Invoice #408"),
                subtitle: String::from("Hardware QA Lab Services"),
                body_lines: vec![
                    String::from("Invoice Date: 2026-12-18  Net 30"),
                    String::from("QEMU CI Cluster Hosting    2,400.00"),
                    String::from("Signing HSM Key Ceremony   1,850.00"),
                    String::from("Amount Due (USD):          4,250.00"),
                ],
                source_doc: String::from("Budget_2026.pdf"),
                source_page: 2,
                size: PageSize::Letter,
                rotation: Rotation::Deg0,
                kind: PageKind::Invoice,
                accent_idx: 3,
                crop_pct: 0,
            },
            PdfPageSpec {
                title: String::from("Sign-Off & Notes"),
                subtitle: String::from("Action items before shipping"),
                body_lines: vec![
                    String::from("[x] Run host cargo test suite"),
                    String::from("[x] Validate PDF 1.4 xref offsets"),
                    String::from("[ ] Finalize release changelog"),
                    String::from("Reviewer: Engineering Lead"),
                ],
                source_doc: String::from("Q4_Launch_Plan.pdf"),
                source_page: 4,
                size: PageSize::A4,
                rotation: Rotation::Deg0,
                kind: PageKind::Notes,
                accent_idx: 4,
                crop_pct: 0,
            },
        ],
        PackId::TechSpecs => vec![
            PdfPageSpec {
                title: String::from("Architecture Deck"),
                subtitle: String::from("PDF 1.4 Native Pipeline Overview"),
                body_lines: vec![
                    String::from("Stream-based page object builder"),
                    String::from("Zero-float deterministic layout"),
                ],
                source_doc: String::from("Tech_Specs.pdf"),
                source_page: 1,
                size: PageSize::Slide16x9,
                rotation: Rotation::Deg0,
                kind: PageKind::Cover,
                accent_idx: 1,
                crop_pct: 0,
            },
            PdfPageSpec {
                title: String::from("Benchmark Chart"),
                subtitle: String::from("Write speed vs document size"),
                body_lines: vec![
                    String::from("10 pages: < 1 ms serialization"),
                    String::from("64 pages: < 4 ms with full xref"),
                ],
                source_doc: String::from("Tech_Specs.pdf"),
                source_page: 2,
                size: PageSize::Slide16x9,
                rotation: Rotation::Deg0,
                kind: PageKind::Chart,
                accent_idx: 1,
                crop_pct: 0,
            },
            PdfPageSpec {
                title: String::from("Compatibility Matrix"),
                subtitle: String::from("PDF 1.4 / ISO 32000-1 compliance"),
                body_lines: vec![
                    String::from("FEATURE            STATUS"),
                    String::from("MediaBox / Crop    Full"),
                    String::from("Page /Rotate       0/90/180/270"),
                    String::from("20-byte XRef       Strict"),
                ],
                source_doc: String::from("Tech_Specs.pdf"),
                source_page: 3,
                size: PageSize::A4,
                rotation: Rotation::Deg0,
                kind: PageKind::Table,
                accent_idx: 1,
                crop_pct: 0,
            },
        ],
        PackId::InvoiceKit => vec![
            PdfPageSpec {
                title: String::from("Invoice #2026-19"),
                subtitle: String::from("Consulting Services Statement"),
                body_lines: vec![
                    String::from("Client: Meridian Labs"),
                    String::from("Kernel & UI Engineering    6,400.00"),
                    String::from("Documentation & QA         1,200.00"),
                    String::from("TOTAL DUE:                 7,600.00"),
                ],
                source_doc: String::from("Invoice_Kit.pdf"),
                source_page: 1,
                size: PageSize::Letter,
                rotation: Rotation::Deg0,
                kind: PageKind::Invoice,
                accent_idx: 3,
                crop_pct: 0,
            },
            PdfPageSpec {
                title: String::from("Payment Terms"),
                subtitle: String::from("Wire instructions & schedule"),
                body_lines: vec![
                    String::from("Terms: Net 15 business days"),
                    String::from("Reference: INV-2026-19"),
                    String::from("Thank you for your partnership."),
                ],
                source_doc: String::from("Invoice_Kit.pdf"),
                source_page: 2,
                size: PageSize::Letter,
                rotation: Rotation::Deg0,
                kind: PageKind::Notes,
                accent_idx: 3,
                crop_pct: 0,
            },
        ],
        PackId::BlankSheet => vec![PdfPageSpec {
            title: String::from("Blank A4 Page"),
            subtitle: String::from("Spacer / Divider Sheet"),
            body_lines: Vec::new(),
            source_doc: String::from("Blank_Sheet.pdf"),
            source_page: 1,
            size: PageSize::A4,
            rotation: Rotation::Deg0,
            kind: PageKind::Blank,
            accent_idx: 2,
            crop_pct: 0,
        }],
    }
}

pub struct Workbench {
    pub doc_name: String,
    pub author: String,
    pub watermark: String,
    pub sem_log: SemanticLogger,
    pub pages: Vec<Page>,
    next_page_id: u32,
    pub focused_page: usize,
    pub scroll_row: usize,
    pub library: Vec<LibraryEntry>,
    pub selected_lib: usize,
    pub lib_scroll: usize,
    pub focus_field: FocusField,
    pub status_text: String,
    pub status_kind: StatusKind,
    undo_stack: Vec<UndoSnapshot>,
    pub dirty: bool,
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
    pub drag_page: Option<usize>,
    pub drag_over_page: Option<usize>,
    pub drag_moved: bool,
}

impl Workbench {
    pub fn new() -> Self {
        let mut wb = Self {
            doc_name: String::from("q4_packet"),
            author: String::from("FreeModOS User"),
            watermark: String::new(),
            sem_log: SemanticLogger::new("pdfcraft"),
            pages: Vec::new(),
            next_page_id: 1,
            focused_page: 0,
            scroll_row: 0,
            library: Vec::new(),
            selected_lib: 0,
            lib_scroll: 0,
            focus_field: FocusField::None,
            status_text: String::new(),
            status_kind: StatusKind::Info,
            undo_stack: Vec::new(),
            dirty: false,
            hover: None,
            pressed: None,
            drag_page: None,
            drag_over_page: None,
            drag_moved: false,
        };
        wb.load_pack_internal(PackId::Q4Packet, false);
        wb.undo_stack.clear();
        wb.dirty = false;
        wb.refresh_library_entries(&[]);
        // Default selected library entry to Tech_Specs.pdf so clicking Merge adds new content!
        wb.selected_lib = wb
            .library
            .iter()
            .position(|e| matches!(e.source, LibrarySource::BuiltinPack(PackId::TechSpecs)))
            .unwrap_or(0);
        let (_, est_bytes) = wb.estimate_output();
        wb.set_status(
            StatusKind::Info,
            format!(
                "Ready | {} pages | PDF 1.4 (~{} KB) | Drag or use toolbar to organize",
                wb.pages.len(),
                (est_bytes + 512) / 1024
            ),
        );
        wb
    }

    pub fn set_status(&mut self, kind: StatusKind, msg: String) {
        self.status_kind = kind;
        self.status_text = msg;
    }

    pub fn refresh_library_entries(&mut self, disk_files: &[(String, u64)]) {
        let prev_name = self
            .library
            .get(self.selected_lib)
            .map(|e| e.filename.clone());
        let mut list = Vec::new();
        for (name, size) in disk_files {
            let kb = (*size + 512) / 1024;
            let detail = if kb == 0 {
                format!("{} B", size)
            } else {
                format!("{} KB", kb)
            };
            list.push(LibraryEntry {
                filename: name.clone(),
                label: name.clone(),
                detail,
                source: LibrarySource::DiskFile { size_bytes: *size },
            });
        }
        let packs = [
            (PackId::Q4Packet, "q4_packet.pdf", "Q4 Launch Packet", "6p A4/LTR"),
            (PackId::TechSpecs, "tech_specs.pdf", "Tech Specs Deck", "3p 16:9"),
            (PackId::InvoiceKit, "invoice_kit.pdf", "Invoice Kit", "2p LTR"),
            (PackId::BlankSheet, "blank_a4.pdf", "Blank A4 Sheet", "1p A4"),
        ];
        for (id, fname, label, detail) in packs {
            list.push(LibraryEntry {
                filename: fname.to_string(),
                label: label.to_string(),
                detail: detail.to_string(),
                source: LibrarySource::BuiltinPack(id),
            });
        }
        self.library = list;
        if let Some(prev) = prev_name {
            if let Some(pos) = self.library.iter().position(|e| e.filename == prev) {
                self.selected_lib = pos;
                self.ensure_lib_visible();
                return;
            }
        }
        if self.selected_lib >= self.library.len() {
            self.selected_lib = 0;
        }
        self.clamp_lib_scroll();
    }

    pub fn max_lib_scroll(&self) -> usize {
        self.library.len().saturating_sub(LIB_VISIBLE_ROWS)
    }

    pub fn clamp_lib_scroll(&mut self) {
        self.lib_scroll = self.lib_scroll.min(self.max_lib_scroll());
    }

    pub fn ensure_lib_visible(&mut self) {
        if self.library.is_empty() {
            self.lib_scroll = 0;
            return;
        }
        if self.selected_lib < self.lib_scroll {
            self.lib_scroll = self.selected_lib;
        } else if self.selected_lib >= self.lib_scroll + LIB_VISIBLE_ROWS {
            self.lib_scroll = self.selected_lib + 1 - LIB_VISIBLE_ROWS;
        }
        self.clamp_lib_scroll();
    }

    pub fn scroll_lib_by(&mut self, delta: i32) {
        let prev = self.lib_scroll;
        if delta < 0 {
            self.lib_scroll = self.lib_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.lib_scroll = self.lib_scroll.saturating_add(delta as usize);
        }
        self.clamp_lib_scroll();
        if self.lib_scroll != prev {
            let end = (self.lib_scroll + LIB_VISIBLE_ROWS).min(self.library.len());
            self.set_status(
                StatusKind::Info,
                format!(
                    "Documents {}-{} of {}",
                    self.lib_scroll + 1,
                    end,
                    self.library.len()
                ),
            );
        }
    }

    pub fn select_library(&mut self, idx: usize) {
        if idx < self.library.len() {
            self.selected_lib = idx;
            self.ensure_lib_visible();
            let label = self.library[idx].label.clone();
            self.set_status(
                StatusKind::Info,
                format!("Library selected: {} (Open or +Merge)", label),
            );
        }
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_page_id;
        self.next_page_id = self.next_page_id.wrapping_add(1).max(1);
        id
    }

    fn push_undo(&mut self, label: &'static str) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnapshot {
            pages: self.pages.clone(),
            focused_page: self.focused_page,
            scroll_row: self.scroll_row,
            label,
        });
        self.dirty = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            self.set_status(StatusKind::Warning, String::from("Nothing to undo"));
            return false;
        };
        self.pages = snap.pages;
        self.focused_page = snap.focused_page.min(self.pages.len().saturating_sub(1));
        self.scroll_row = snap.scroll_row;
        self.clamp_scroll();
        self.set_status(StatusKind::Info, format!("Undid {}", snap.label));
        true
    }

    pub fn selected_indices(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .pages
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.selected.then_some(i))
            .collect();
        if out.is_empty() && !self.pages.is_empty() {
            out.push(self.focused_page.min(self.pages.len() - 1));
        }
        out
    }

    pub fn selected_count(&self) -> usize {
        self.pages.iter().filter(|p| p.selected).count()
    }

    pub fn split_part_count(&self) -> usize {
        if self.pages.is_empty() {
            return 0;
        }
        let cuts = self
            .pages
            .iter()
            .take(self.pages.len().saturating_sub(1))
            .filter(|p| p.split_after)
            .count();
        cuts + 1
    }

    pub fn split_ranges(&self) -> Vec<(usize, usize)> {
        if self.pages.is_empty() {
            return Vec::new();
        }
        let mut ranges = Vec::new();
        let mut start = 0usize;
        for (i, p) in self.pages.iter().enumerate() {
            if p.split_after && i + 1 < self.pages.len() {
                ranges.push((start, i + 1));
                start = i + 1;
            }
        }
        ranges.push((start, self.pages.len()));
        ranges
    }

    pub fn total_rows(&self) -> usize {
        (self.pages.len() + GRID_COLS - 1) / GRID_COLS
    }

    pub fn max_scroll_row(&self) -> usize {
        self.total_rows().saturating_sub(GRID_VISIBLE_ROWS)
    }

    pub fn clamp_scroll(&mut self) {
        self.scroll_row = self.scroll_row.min(self.max_scroll_row());
    }

    pub fn ensure_focused_visible(&mut self) {
        if self.pages.is_empty() {
            self.scroll_row = 0;
            return;
        }
        let row = self.focused_page / GRID_COLS;
        if row < self.scroll_row {
            self.scroll_row = row;
        } else if row >= self.scroll_row + GRID_VISIBLE_ROWS {
            self.scroll_row = row + 1 - GRID_VISIBLE_ROWS;
        }
        self.clamp_scroll();
    }

    pub fn scroll_by(&mut self, delta_rows: i32) {
        let prev = self.scroll_row;
        if delta_rows < 0 {
            self.scroll_row = self.scroll_row.saturating_sub(delta_rows.unsigned_abs() as usize);
        } else {
            self.scroll_row = self.scroll_row.saturating_add(delta_rows as usize);
        }
        self.clamp_scroll();
        if self.scroll_row != prev {
            self.set_status(
                StatusKind::Info,
                format!(
                    "Viewing page row {}/{}",
                    self.scroll_row + 1,
                    self.max_scroll_row() + 1
                ),
            );
        }
    }

    pub fn set_author(&mut self, value: &str) {
        let mut clean = String::new();
        for ch in value.trim().chars() {
            if ch.is_ascii() && (0x20..=0x7E).contains(&(ch as u8)) {
                clean.push(ch);
            }
            if clean.len() >= 40 {
                break;
            }
        }
        self.author = if clean.is_empty() {
            String::from("FreeModOS User")
        } else {
            clean
        };
        self.dirty = true;
        self.set_status(
            StatusKind::Success,
            format!("PDF author set to '{}'", self.author),
        );
    }

    pub fn set_watermark(&mut self, value: &str) {
        let trimmed = value.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("clear")
            || trimmed.eq_ignore_ascii_case("none")
            || trimmed.eq_ignore_ascii_case("off")
        {
            self.watermark.clear();
            self.dirty = true;
            self.set_status(StatusKind::Info, String::from("Watermark cleared"));
            return;
        }
        let mut clean = String::new();
        for ch in trimmed.chars() {
            if ch.is_ascii() && (0x20..=0x7E).contains(&(ch as u8)) {
                clean.push(ch);
            }
            if clean.len() >= 40 {
                break;
            }
        }
        self.watermark = clean;
        self.dirty = true;
        self.set_status(
            StatusKind::Success,
            format!("Watermark set to '{}'", self.watermark),
        );
    }

    pub fn set_selected_rotation(&mut self, rot: Rotation) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        self.push_undo("set rotation");
        for &i in &targets {
            self.pages[i].spec.rotation = rot;
        }
        self.set_status(
            StatusKind::Success,
            format!("Set {} page(s) rotation to {} deg", targets.len(), rot.degrees()),
        );
    }

    pub fn set_selected_crop_pct(&mut self, pct: u8) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        let clamped = pct.min(25);
        self.push_undo("set crop margins");
        for &i in &targets {
            self.pages[i].spec.crop_pct = clamped;
        }
        self.set_status(
            StatusKind::Success,
            format!("Set crop margin to {}% on {} page(s)", clamped, targets.len()),
        );
    }

    pub fn set_selected_layout(&mut self, kind: PageKind) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        self.push_undo("set layout style");
        for &i in &targets {
            self.pages[i].spec.kind = kind;
        }
        self.set_status(
            StatusKind::Success,
            format!("Set layout to {} on {} page(s)", kind.label(), targets.len()),
        );
    }

    pub fn set_focused_subtitle(&mut self, value: &str) -> bool {
        if self.focused_page >= self.pages.len() {
            return false;
        }
        let mut clean = String::new();
        for ch in value.trim().chars() {
            if ch.is_ascii() && (0x20..=0x7E).contains(&(ch as u8)) {
                clean.push(ch);
            }
            if clean.len() >= 48 {
                break;
            }
        }
        self.push_undo("edit subtitle");
        self.pages[self.focused_page].spec.subtitle = clean;
        self.set_status(
            StatusKind::Success,
            format!("Updated subtitle on page #{}", self.focused_page + 1),
        );
        true
    }

    pub fn set_doc_name(&mut self, value: &str) {
        let mut clean = String::new();
        let trimmed = value
            .trim()
            .strip_suffix(".pdf")
            .or_else(|| value.trim().strip_suffix(".PDF"))
            .unwrap_or(value.trim());
        for ch in trimmed.chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | ' ') {
                clean.push(ch);
            }
            if clean.len() >= 24 {
                break;
            }
        }
        self.doc_name = clean;
        self.focus_field = FocusField::DocName;
        self.dirty = true;
        self.set_status(
            StatusKind::Info,
            format!("Output file set to {}", self.output_filename()),
        );
    }

    pub fn set_focused_page_title(&mut self, value: &str) -> bool {
        if self.focused_page >= self.pages.len() {
            return false;
        }
        let mut clean = String::new();
        for ch in value.trim().chars() {
            if ch.is_ascii() && (0x20..=0x7E).contains(&(ch as u8)) {
                clean.push(ch);
            }
            if clean.len() >= 28 {
                break;
            }
        }
        self.push_undo("rename page");
        self.pages[self.focused_page].spec.title = clean;
        self.focus_field = FocusField::PageTitle;
        let title_now = self.pages[self.focused_page].spec.title.clone();
        self.set_status(
            StatusKind::Success,
            format!("Renamed page #{} to '{}'", self.focused_page + 1, title_now),
        );
        true
    }

    pub fn focus_doc_name(&mut self) {
        self.focus_field = FocusField::DocName;
        self.set_status(
            StatusKind::Info,
            String::from("Editing output PDF filename (Tab: next, Enter/Esc: done)"),
        );
    }

    pub fn focus_page_title(&mut self) {
        self.focus_field = FocusField::PageTitle;
        self.set_status(
            StatusKind::Info,
            format!(
                "Editing page #{} title (Tab: next, Enter/Esc: done)",
                self.focused_page + 1
            ),
        );
    }

    pub fn cycle_focus_field(&mut self, reverse: bool) {
        self.focus_field = match (self.focus_field, reverse) {
            (FocusField::None, false) => FocusField::DocName,
            (FocusField::DocName, false) => FocusField::PageTitle,
            (FocusField::PageTitle, false) => FocusField::None,
            (FocusField::None, true) => FocusField::PageTitle,
            (FocusField::PageTitle, true) => FocusField::DocName,
            (FocusField::DocName, true) => FocusField::None,
        };
        match self.focus_field {
            FocusField::DocName => self.focus_doc_name(),
            FocusField::PageTitle => self.focus_page_title(),
            FocusField::None => {
                self.set_status(
                    StatusKind::Info,
                    format!(
                        "Page grid focused (Page #{} of {} | Arrows/R/D/S/Ctrl+S)",
                        self.focused_page + 1,
                        self.pages.len()
                    ),
                );
            }
        }
    }

    pub fn estimate_output(&self) -> (usize, usize) {
        let specs: Vec<PdfPageSpec> = self.pages.iter().map(|p| p.spec.clone()).collect();
        estimate_pdf_stats(&specs)
    }

    pub fn sanitized_doc_stem(&self) -> String {
        let mut s = String::new();
        for ch in self.doc_name.chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-') {
                s.push(ch.to_ascii_lowercase());
            } else if ch == ' ' && !s.ends_with('_') {
                s.push('_');
            }
            if s.len() >= 28 {
                break;
            }
        }
        let trimmed = s.trim_matches(|c| c == '_' || c == '-');
        if trimmed.is_empty() {
            String::from("document")
        } else {
            trimmed.to_string()
        }
    }

    pub fn output_filename(&self) -> String {
        format!("{}.pdf", self.sanitized_doc_stem())
    }

    pub fn select_single(&mut self, idx: usize) {
        if idx >= self.pages.len() {
            return;
        }
        for (i, p) in self.pages.iter_mut().enumerate() {
            p.selected = i == idx;
        }
        self.focused_page = idx;
        self.ensure_focused_visible();
        self.set_status(
            StatusKind::Info,
            format!(
                "Selected page #{} ({}) | {} {} deg",
                idx + 1,
                self.pages[idx].spec.title,
                self.pages[idx].spec.size.short_label(),
                self.pages[idx].spec.rotation.degrees()
            ),
        );
    }

    pub fn toggle_select(&mut self, idx: usize) {
        if idx >= self.pages.len() {
            return;
        }
        self.pages[idx].selected = !self.pages[idx].selected;
        self.focused_page = idx;
        self.ensure_focused_visible();
        let cnt = self.selected_count();
        self.set_status(
            StatusKind::Info,
            format!("{} of {} pages selected", cnt, self.pages.len()),
        );
    }

    pub fn select_all(&mut self) {
        for p in &mut self.pages {
            p.selected = true;
        }
        self.set_status(
            StatusKind::Info,
            format!("Selected all {} pages", self.pages.len()),
        );
    }

    pub fn select_odd(&mut self) {
        for (i, p) in self.pages.iter_mut().enumerate() {
            p.selected = i % 2 == 0; // 1-based odd pages
        }
        if let Some(first) = self.pages.iter().position(|p| p.selected) {
            self.focused_page = first;
        }
        self.set_status(
            StatusKind::Info,
            format!("Selected {} odd pages (1, 3, 5...)", self.selected_count()),
        );
    }

    pub fn select_even(&mut self) {
        if self.pages.len() < 2 {
            self.set_status(
                StatusKind::Warning,
                String::from("No even pages (only 1 page in document)"),
            );
            return;
        }
        for (i, p) in self.pages.iter_mut().enumerate() {
            p.selected = i % 2 == 1; // 1-based even pages
        }
        if let Some(first) = self.pages.iter().position(|p| p.selected) {
            self.focused_page = first;
            self.ensure_focused_visible();
        }
        self.set_status(
            StatusKind::Info,
            format!("Selected {} even pages (2, 4, 6...)", self.selected_count()),
        );
    }

    pub fn select_invert(&mut self) {
        for p in &mut self.pages {
            p.selected = !p.selected;
        }
        if let Some(first) = self.pages.iter().position(|p| p.selected) {
            self.focused_page = first;
        }
        self.set_status(
            StatusKind::Info,
            format!("Inverted selection ({} selected)", self.selected_count()),
        );
    }

    pub fn rotate_selected_cw(&mut self) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        self.push_undo("rotate clockwise");
        for &i in &targets {
            self.pages[i].spec.rotation = self.pages[i].spec.rotation.cw();
        }
        let deg = self.pages[targets[0]].spec.rotation.degrees();
        self.set_status(
            StatusKind::Success,
            format!("Rotated {} page(s) clockwise to {} deg", targets.len(), deg),
        );
    }

    pub fn rotate_selected_ccw(&mut self) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        self.push_undo("rotate counter-clockwise");
        for &i in &targets {
            self.pages[i].spec.rotation = self.pages[i].spec.rotation.ccw();
        }
        let deg = self.pages[targets[0]].spec.rotation.degrees();
        self.set_status(
            StatusKind::Success,
            format!("Rotated {} page(s) CCW to {} deg", targets.len(), deg),
        );
    }

    pub fn rotate_selected_180(&mut self) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        self.push_undo("rotate 180 deg");
        for &i in &targets {
            self.pages[i].spec.rotation = self.pages[i].spec.rotation.flip180();
        }
        let deg = self.pages[targets[0]].spec.rotation.degrees();
        self.set_status(
            StatusKind::Success,
            format!("Flipped {} page(s) 180 deg (now {} deg)", targets.len(), deg),
        );
    }

    pub fn move_selected_left(&mut self) {
        let targets = self.selected_indices();
        if targets.is_empty() || targets[0] == 0 {
            self.set_status(StatusKind::Warning, String::from("Already at start of document"));
            return;
        }
        self.push_undo("move earlier");
        let focused_moved = targets.contains(&self.focused_page);
        for &i in &targets {
            self.pages.swap(i - 1, i);
        }
        if focused_moved {
            self.focused_page = self.focused_page.saturating_sub(1);
        }
        self.ensure_focused_visible();
        self.set_status(
            StatusKind::Success,
            format!("Moved {} page(s) earlier", targets.len()),
        );
    }

    pub fn move_selected_right(&mut self) {
        let targets = self.selected_indices();
        if targets.is_empty() || *targets.last().unwrap_or(&0) + 1 >= self.pages.len() {
            self.set_status(StatusKind::Warning, String::from("Already at end of document"));
            return;
        }
        self.push_undo("move later");
        let focused_moved = targets.contains(&self.focused_page);
        for &i in targets.iter().rev() {
            self.pages.swap(i, i + 1);
        }
        if focused_moved {
            self.focused_page = (self.focused_page + 1).min(self.pages.len() - 1);
        }
        self.ensure_focused_visible();
        self.set_status(
            StatusKind::Success,
            format!("Moved {} page(s) later", targets.len()),
        );
    }

    pub fn reorder_page(&mut self, from: usize, to: usize) {
        if from >= self.pages.len() || to >= self.pages.len() || from == to {
            return;
        }
        self.push_undo("drag reorder");
        let page = self.pages.remove(from);
        self.pages.insert(to, page);
        self.focused_page = to;
        for (i, p) in self.pages.iter_mut().enumerate() {
            p.selected = i == to;
        }
        self.ensure_focused_visible();
        self.set_status(
            StatusKind::Success,
            format!("Moved page #{} -> position #{}", from + 1, to + 1),
        );
    }

    pub fn duplicate_selected(&mut self) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        if self.pages.len() + targets.len() > MAX_PAGES {
            self.set_status(
                StatusKind::Warning,
                format!("Page limit reached (max {} pages)", MAX_PAGES),
            );
            return;
        }
        self.push_undo("duplicate");
        let insert_at = *targets.last().unwrap_or(&0) + 1;
        let mut clones = Vec::with_capacity(targets.len());
        for &i in &targets {
            let mut spec = self.pages[i].spec.clone();
            if !spec.title.ends_with(" (Copy)") && spec.title.len() < 24 {
                spec.title.push_str(" (Copy)");
            }
            let id = self.alloc_id();
            clones.push(Page {
                id,
                spec,
                selected: true,
                split_after: false,
            });
        }
        for p in &mut self.pages {
            p.selected = false;
        }
        for (offset, p) in clones.into_iter().enumerate() {
            self.pages.insert(insert_at + offset, p);
        }
        self.focused_page = insert_at;
        self.ensure_focused_visible();
        self.set_status(
            StatusKind::Success,
            format!(
                "Duplicated {} page(s) (total {} pages)",
                targets.len(),
                self.pages.len()
            ),
        );
    }

    pub fn delete_selected(&mut self) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        if targets.len() >= self.pages.len() {
            self.set_status(
                StatusKind::Warning,
                String::from("Keep at least 1 page (or add a new page first)"),
            );
            return;
        }
        self.push_undo("delete");
        for &i in targets.iter().rev() {
            self.pages.remove(i);
        }
        self.focused_page = self.focused_page.min(self.pages.len().saturating_sub(1));
        if let Some(p) = self.pages.get_mut(self.focused_page) {
            p.selected = true;
        }
        if let Some(last) = self.pages.last_mut() {
            last.split_after = false;
        }
        self.clamp_scroll();
        self.ensure_focused_visible();
        self.set_status(
            StatusKind::Info,
            format!(
                "Deleted {} page(s) ({} remaining, Ctrl+Z to undo)",
                targets.len(),
                self.pages.len()
            ),
        );
    }

    pub fn add_new_page(&mut self) {
        if self.pages.len() >= MAX_PAGES {
            self.set_status(
                StatusKind::Warning,
                format!("Page limit reached (max {} pages)", MAX_PAGES),
            );
            return;
        }
        self.push_undo("insert page");
        let insert_at = if self.pages.is_empty() {
            0
        } else {
            (self.focused_page + 1).min(self.pages.len())
        };
        let n = self.pages.len() + 1;
        let kind = match n % 4 {
            0 => PageKind::Blank,
            1 => PageKind::Notes,
            2 => PageKind::Report,
            _ => PageKind::Table,
        };
        let id = self.alloc_id();
        let new_page = Page {
            id,
            spec: PdfPageSpec {
                title: format!("New Page {}", n),
                subtitle: String::from("Created in PDFCraft"),
                body_lines: if kind == PageKind::Blank {
                    Vec::new()
                } else {
                    vec![
                        String::from("- Added directly on FreeModOS"),
                        String::from("- Edit title or layout in Inspector"),
                        String::from("- Export to standards-compliant PDF 1.4"),
                    ]
                },
                source_doc: String::from("PDFCraft_New.pdf"),
                source_page: n as u16,
                size: PageSize::A4,
                rotation: Rotation::Deg0,
                kind,
                accent_idx: (n % 5) as u8,
                crop_pct: 0,
            },
            selected: true,
            split_after: false,
        };
        for p in &mut self.pages {
            p.selected = false;
        }
        self.pages.insert(insert_at, new_page);
        self.focused_page = insert_at;
        self.ensure_focused_visible();
        self.set_status(
            StatusKind::Success,
            format!(
                "Inserted {} at position #{} ({} total)",
                kind.label(),
                insert_at + 1,
                self.pages.len()
            ),
        );
    }

    pub fn reverse_order(&mut self) {
        if self.pages.len() < 2 {
            return;
        }
        self.push_undo("reverse order");
        for p in &mut self.pages {
            p.split_after = false;
        }
        self.pages.reverse();
        self.focused_page = self.pages.len() - 1 - self.focused_page;
        self.ensure_focused_visible();
        self.set_status(
            StatusKind::Success,
            format!("Reversed all {} pages", self.pages.len()),
        );
    }

    pub fn toggle_split_after(&mut self, idx: usize) {
        if self.pages.len() < 2 || idx + 1 >= self.pages.len() {
            self.set_status(
                StatusKind::Warning,
                String::from("Select a page before the last page to place a split cut"),
            );
            return;
        }
        self.push_undo("toggle split cut");
        self.pages[idx].split_after = !self.pages[idx].split_after;
        let state = if self.pages[idx].split_after { "Added" } else { "Removed" };
        self.set_status(
            StatusKind::Success,
            format!(
                "{} split cut after page #{} ({} part(s))",
                state,
                idx + 1,
                self.split_part_count()
            ),
        );
    }

    pub fn set_selected_size(&mut self, size: PageSize) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        self.push_undo("change page size");
        for &i in &targets {
            self.pages[i].spec.size = size;
        }
        let (w, h) = size.points();
        self.set_status(
            StatusKind::Success,
            format!(
                "Set {} page(s) to {} ({}x{} pt)",
                targets.len(),
                size.short_label(),
                w,
                h
            ),
        );
    }

    pub fn cycle_selected_crop(&mut self) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        self.push_undo("toggle crop margins");
        let cur = self.pages[targets[0]].spec.crop_pct;
        let next = match cur {
            0 => 6,
            6 => 12,
            _ => 0,
        };
        for &i in &targets {
            self.pages[i].spec.crop_pct = next;
        }
        self.set_status(
            StatusKind::Success,
            format!("Set crop margin to {}% on {} page(s)", next, targets.len()),
        );
    }

    pub fn cycle_focused_layout(&mut self) {
        let targets = self.selected_indices();
        if targets.is_empty() {
            return;
        }
        self.push_undo("change layout style");
        let next = self.pages[targets[0]].spec.kind.next();
        for &i in &targets {
            self.pages[i].spec.kind = next;
        }
        self.set_status(
            StatusKind::Success,
            format!("Changed layout to {} on {} page(s)", next.label(), targets.len()),
        );
    }

    fn load_pack_internal(&mut self, pack: PackId, merge: bool) {
        let specs = pack_pages(pack);
        if merge {
            if self.pages.len() + specs.len() > MAX_PAGES {
                self.set_status(
                    StatusKind::Warning,
                    format!("Cannot merge: exceeds max {} pages", MAX_PAGES),
                );
                return;
            }
            self.push_undo("merge pack");
            let first_new = self.pages.len();
            for p in &mut self.pages {
                p.selected = false;
            }
            for spec in specs {
                let id = self.alloc_id();
                self.pages.push(Page {
                    id,
                    spec,
                    selected: true,
                    split_after: false,
                });
            }
            self.focused_page = first_new;
            self.ensure_focused_visible();
            self.set_status(
                StatusKind::Success,
                format!(
                    "Merged {} page(s) (total {} pages)",
                    self.pages.len() - first_new,
                    self.pages.len()
                ),
            );
        } else {
            if !self.pages.is_empty() {
                self.push_undo("load document");
            }
            self.pages.clear();
            for (i, spec) in specs.into_iter().enumerate() {
                let id = self.alloc_id();
                self.pages.push(Page {
                    id,
                    spec,
                    selected: i == 0,
                    split_after: false,
                });
            }
            self.focused_page = 0;
            self.scroll_row = 0;
            self.doc_name = match pack {
                PackId::Q4Packet => String::from("q4_packet"),
                PackId::TechSpecs => String::from("tech_specs"),
                PackId::InvoiceKit => String::from("invoice_kit"),
                PackId::BlankSheet => String::from("blank_a4"),
            };
            self.set_status(
                StatusKind::Success,
                format!("Loaded {} ({} pages)", self.output_filename(), self.pages.len()),
            );
        }
    }

    pub fn load_or_merge_selected_library(&mut self, merge: bool) -> Option<PendingFsOp> {
        let entry = self.library.get(self.selected_lib)?.clone();
        match entry.source {
            LibrarySource::BuiltinPack(pack) => {
                self.load_pack_internal(pack, merge);
                None
            }
            LibrarySource::DiskFile { .. } => Some(PendingFsOp::LoadDiskFile {
                filename: entry.filename,
                merge,
            }),
        }
    }

    pub fn on_disk_pdf_loaded(&mut self, filename: &str, bytes: &[u8], merge: bool) {
        match parse_pdf(bytes, filename) {
            Ok(parsed) => {
                if merge {
                    if self.pages.len() + parsed.pages.len() > MAX_PAGES {
                        self.set_status(
                            StatusKind::Warning,
                            format!("Cannot merge {}: exceeds {} pages", filename, MAX_PAGES),
                        );
                        return;
                    }
                    self.push_undo("merge disk PDF");
                    let first_new = self.pages.len();
                    for p in &mut self.pages {
                        p.selected = false;
                    }
                    for spec in parsed.pages {
                        let id = self.alloc_id();
                        self.pages.push(Page {
                            id,
                            spec,
                            selected: true,
                            split_after: false,
                        });
                    }
                    self.focused_page = first_new;
                    self.ensure_focused_visible();
                    self.set_status(
                        StatusKind::Success,
                        format!(
                            "Merged {} (+{} pages, total {})",
                            filename,
                            self.pages.len() - first_new,
                            self.pages.len()
                        ),
                    );
                } else {
                    if !self.pages.is_empty() {
                        self.push_undo("open disk PDF");
                    }
                    self.pages.clear();
                    for (i, spec) in parsed.pages.into_iter().enumerate() {
                        let id = self.alloc_id();
                        self.pages.push(Page {
                            id,
                            spec,
                            selected: i == 0,
                            split_after: false,
                        });
                    }
                    self.focused_page = 0;
                    self.scroll_row = 0;
                    self.doc_name = filename
                        .strip_suffix(".pdf")
                        .or_else(|| filename.strip_suffix(".PDF"))
                        .unwrap_or(filename)
                        .to_string();
                    if !parsed.meta.author.is_empty() {
                        self.author = parsed.meta.author;
                    }
                    self.watermark = parsed.meta.watermark;
                    self.set_status(
                        StatusKind::Success,
                        format!(
                            "Opened {} (PDF 1.{}, {} pages)",
                            filename,
                            parsed.version_minor,
                            self.pages.len()
                        ),
                    );
                }
            }
            Err(_) => {
                self.set_status(
                    StatusKind::Warning,
                    format!("Could not parse {} as PDF 1.x", filename),
                );
            }
        }
    }

    pub fn build_full_export(&mut self) -> Option<PendingFsOp> {
        let specs: Vec<PdfPageSpec> = self.pages.iter().map(|p| p.spec.clone()).collect();
        let meta = PdfDocumentMeta {
            title: self.doc_name.clone(),
            author: self.author.clone(),
            watermark: self.watermark.clone(),
        };
        match write_pdf(&meta, &specs) {
            Ok((bytes, stats)) => {
                if verify_pdf_structure(&bytes).is_err() {
                    self.set_status(
                        StatusKind::Warning,
                        String::from("Internal PDF xref verification failed"),
                    );
                    return None;
                }
                Some(PendingFsOp::ExportSingle {
                    filename: self.output_filename(),
                    bytes,
                    page_count: stats.page_count,
                    obj_count: stats.object_count,
                    kind_label: "Exported",
                })
            }
            Err(_) => {
                self.set_status(StatusKind::Warning, String::from("Document has no pages to export"));
                None
            }
        }
    }

    pub fn build_extract_export(&mut self) -> Option<PendingFsOp> {
        let indices = self.selected_indices();
        let specs: Vec<PdfPageSpec> = indices
            .iter()
            .filter_map(|&i| self.pages.get(i).map(|p| p.spec.clone()))
            .collect();
        let stem = self.sanitized_doc_stem();
        let filename = format!("{}_extract.pdf", stem);
        let meta = PdfDocumentMeta {
            title: format!("{} (Extracted)", self.doc_name),
            author: self.author.clone(),
            watermark: self.watermark.clone(),
        };
        match write_pdf(&meta, &specs) {
            Ok((bytes, stats)) => Some(PendingFsOp::ExportSingle {
                filename,
                bytes,
                page_count: stats.page_count,
                obj_count: stats.object_count,
                kind_label: "Extracted",
            }),
            Err(_) => {
                self.set_status(StatusKind::Warning, String::from("No selected pages to extract"));
                None
            }
        }
    }

    pub fn build_split_export(&mut self) -> Option<PendingFsOp> {
        if self.pages.len() < 2 {
            self.set_status(
                StatusKind::Warning,
                String::from("Need at least 2 pages to split"),
            );
            return None;
        }
        let mut ranges = self.split_ranges();
        // If user hasn't placed any split cuts yet, split cleanly after focused page (or midpoint).
        if ranges.len() == 1 {
            let cut = if self.focused_page + 1 < self.pages.len() {
                self.focused_page + 1
            } else {
                self.pages.len() / 2
            };
            ranges = vec![(0, cut), (cut, self.pages.len())];
        }
        let stem = self.sanitized_doc_stem();
        let mut parts = Vec::with_capacity(ranges.len());
        for (idx, (start, end)) in ranges.into_iter().enumerate() {
            let specs: Vec<PdfPageSpec> = self.pages[start..end]
                .iter()
                .map(|p| p.spec.clone())
                .collect();
            let meta = PdfDocumentMeta {
                title: format!("{} Part {}", self.doc_name, idx + 1),
                author: self.author.clone(),
                watermark: self.watermark.clone(),
            };
            if let Ok((bytes, stats)) = write_pdf(&meta, &specs) {
                parts.push((format!("{}_part{}.pdf", stem, idx + 1), bytes, stats.page_count));
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(PendingFsOp::ExportSplitParts { parts })
        }
    }

    pub fn on_export_single_done(
        &mut self,
        ok: bool,
        kind_label: &str,
        filename: &str,
        byte_len: usize,
        page_count: usize,
        obj_count: usize,
    ) {
        if ok {
            self.dirty = false;
            self.set_status(
                StatusKind::Success,
                format!(
                    "{} {} ({} B, {}p, {} PDF objs)",
                    kind_label, filename, byte_len, page_count, obj_count
                ),
            );
        } else {
            self.set_status(
                StatusKind::Warning,
                format!("Write failed for /home/.appdata/pdfcraft/{}", filename),
            );
        }
    }

    pub fn on_split_export_done(&mut self, written: usize, total_bytes: usize) {
        if written > 0 {
            self.set_status(
                StatusKind::Success,
                format!(
                    "Split into {} PDF 1.4 files ({} B total) in .appdata/pdfcraft",
                    written, total_bytes
                ),
            );
        } else {
            self.set_status(
                StatusKind::Warning,
                String::from("Split export failed to write files"),
            );
        }
    }

    pub fn handle_click(&mut self, target: HitTarget, shift_or_ctrl: bool) -> Option<PendingFsOp> {
        // Clicking anything other than a text input unfocuses text inputs.
        match target {
            HitTarget::InputDocName => {
                self.focus_doc_name();
                return None;
            }
            HitTarget::InputPageTitle => {
                self.focus_page_title();
                return None;
            }
            _ => {
                self.focus_field = FocusField::None;
            }
        }

        match target {
            HitTarget::BtnNewPage => self.add_new_page(),
            HitTarget::BtnMerge => return self.load_or_merge_selected_library(true),
            HitTarget::BtnRotL | HitTarget::BtnInspRotL => self.rotate_selected_ccw(),
            HitTarget::BtnRotR | HitTarget::BtnInspRotR => self.rotate_selected_cw(),
            HitTarget::BtnInspRot180 => self.rotate_selected_180(),
            HitTarget::BtnMoveLeft => self.move_selected_left(),
            HitTarget::BtnMoveRight => self.move_selected_right(),
            HitTarget::BtnDuplicate => self.duplicate_selected(),
            HitTarget::BtnSplitToggle | HitTarget::BtnInspSplit => {
                let idx = self.focused_page;
                self.toggle_split_after(idx);
            }
            HitTarget::BtnDelete => self.delete_selected(),
            HitTarget::BtnUndo => {
                self.undo();
            }
            HitTarget::BtnReverse => self.reverse_order(),
            HitTarget::BtnExport => return self.build_full_export(),
            HitTarget::BtnSelectAll => self.select_all(),
            HitTarget::BtnSelectOdd => self.select_odd(),
            HitTarget::BtnSelectEven => self.select_even(),
            HitTarget::BtnSelectInvert => self.select_invert(),
            HitTarget::BtnExtractSelected => return self.build_extract_export(),
            HitTarget::BtnSplitExport => return self.build_split_export(),
            HitTarget::BtnLibUp => self.scroll_lib_by(-1),
            HitTarget::BtnLibDown => self.scroll_lib_by(1),
            HitTarget::BtnRefreshLib => {
                self.set_status(StatusKind::Info, String::from("Refreshed /home/.appdata/pdfcraft"));
                return Some(PendingFsOp::RefreshDiskFiles);
            }
            HitTarget::LibRow(i) => self.select_library(i),
            HitTarget::BtnLibLoad => return self.load_or_merge_selected_library(false),
            HitTarget::BtnLibMerge => return self.load_or_merge_selected_library(true),
            HitTarget::BtnScrollUp => self.scroll_by(-1),
            HitTarget::BtnScrollDown => self.scroll_by(1),
            HitTarget::PageCard(idx) => {
                if shift_or_ctrl {
                    self.toggle_select(idx);
                } else {
                    self.select_single(idx);
                }
            }
            HitTarget::PageCheck(idx) => self.toggle_select(idx),
            HitTarget::PageSplitBar(idx) => self.toggle_split_after(idx),
            HitTarget::BtnSizeA4 => self.set_selected_size(PageSize::A4),
            HitTarget::BtnSizeLetter => self.set_selected_size(PageSize::Letter),
            HitTarget::BtnSizeSlide => self.set_selected_size(PageSize::Slide16x9),
            HitTarget::BtnInspCrop => self.cycle_selected_crop(),
            HitTarget::BtnInspLayout => self.cycle_focused_layout(),
            HitTarget::InputDocName | HitTarget::InputPageTitle => {}
        }
        None
    }

    pub fn handle_text_char(&mut self, ch: u8) -> bool {
        match self.focus_field {
            FocusField::None => false,
            FocusField::DocName => {
                if ch == 0x7F || ch == 0x08 {
                    self.doc_name.pop();
                    true
                } else if ch == b'\r' {
                    self.focus_field = FocusField::None;
                    self.set_status(
                        StatusKind::Info,
                        format!("Output file set to {}", self.output_filename()),
                    );
                    true
                } else if (ch.is_ascii_alphanumeric() || matches!(ch, b'_' | b'-' | b' '))
                    && self.doc_name.len() < 24
                {
                    self.doc_name.push(ch as char);
                    true
                } else {
                    false
                }
            }
            FocusField::PageTitle => {
                let Some(page) = self.pages.get_mut(self.focused_page) else {
                    return false;
                };
                if ch == 0x7F || ch == 0x08 {
                    page.spec.title.pop();
                    self.dirty = true;
                    true
                } else if ch == b'\r' {
                    self.focus_field = FocusField::None;
                    self.set_status(StatusKind::Success, String::from("Updated page title"));
                    true
                } else if (0x20..=0x7E).contains(&ch) && page.spec.title.len() < 28 {
                    page.spec.title.push(ch as char);
                    self.dirty = true;
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn navigate(&mut self, delta: isize) {
        if self.pages.is_empty() {
            return;
        }
        let next = (self.focused_page as isize + delta)
            .clamp(0, (self.pages.len() - 1) as isize) as usize;
        self.select_single(next);
    }

    /// Handle an ASCII shortcut when no text input is focused.
    pub fn handle_shortcut_ascii(&mut self, ch: u8, ctrl: bool) -> (bool, Option<PendingFsOp>) {
        if ctrl {
            match ch.to_ascii_lowercase() {
                b'z' => return (self.undo(), None),
                b'a' => {
                    self.select_all();
                    return (true, None);
                }
                b's' => return (true, self.build_full_export()),
                b'd' => {
                    self.duplicate_selected();
                    return (true, None);
                }
                b'l' => {
                    self.focus_doc_name();
                    return (true, None);
                }
                _ => return (false, None),
            }
        }
        match ch.to_ascii_lowercase() {
            b'r' | b']' => {
                self.rotate_selected_cw();
                (true, None)
            }
            b'l' | b'[' => {
                self.rotate_selected_ccw();
                (true, None)
            }
            b'd' => {
                self.duplicate_selected();
                (true, None)
            }
            b'n' => {
                self.add_new_page();
                (true, None)
            }
            b's' => {
                let idx = self.focused_page;
                self.toggle_split_after(idx);
                (true, None)
            }
            b'm' => (true, self.load_or_merge_selected_library(true)),
            b'e' => (true, self.build_full_export()),
            b'u' => (self.undo(), None),
            b'x' => {
                self.delete_selected();
                (true, None)
            }
            b'v' => {
                self.reverse_order();
                (true, None)
            }
            b'c' => {
                self.cycle_selected_crop();
                (true, None)
            }
            b',' => {
                self.move_selected_left();
                (true, None)
            }
            b'.' => {
                self.move_selected_right();
                (true, None)
            }
            b' ' => {
                let idx = self.focused_page;
                self.toggle_select(idx);
                (true, None)
            }
            _ => (false, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{parse_pdf, verify_pdf_structure, PdfError};

    #[test]
    fn starter_workbench_has_six_rich_pages_and_valid_pdf14_export() {
        let mut wb = Workbench::new();
        assert_eq!(wb.pages.len(), 6);
        assert_eq!(wb.focused_page, 0);
        assert_eq!(wb.selected_count(), 1);
        assert_eq!(wb.split_part_count(), 1);

        let op = wb.build_full_export().expect("should export");
        let PendingFsOp::ExportSingle {
            filename,
            bytes,
            page_count,
            obj_count,
            ..
        } = op
        else {
            panic!("expected ExportSingle");
        };
        assert_eq!(filename, "q4_packet.pdf");
        assert_eq!(page_count, 6);
        assert_eq!(obj_count, 6 + 6 * 2);

        let stats = verify_pdf_structure(&bytes).expect("PDF 1.4 xref must validate strictly");
        assert_eq!(stats.page_count, 6);
        assert_eq!(stats.object_count, obj_count);
        assert_eq!(stats.byte_len, bytes.len());
    }

    #[test]
    fn pdf14_round_trip_preserves_rotation_size_crop_kind_and_text() {
        let mut wb = Workbench::new();
        wb.rotate_selected_cw(); // page 0 -> 90 deg
        wb.cycle_selected_crop(); // page 0 -> 6% crop
        wb.select_single(2);
        wb.set_selected_size(PageSize::Slide16x9);
        wb.rotate_selected_180();

        let PendingFsOp::ExportSingle { bytes, .. } = wb.build_full_export().unwrap() else {
            panic!("expected ExportSingle");
        };
        verify_pdf_structure(&bytes).expect("valid xref");

        let parsed = parse_pdf(&bytes, "roundtrip.pdf").expect("round-trip parse");
        assert_eq!(parsed.pages.len(), 6);
        assert_eq!(parsed.pages[0].rotation, Rotation::Deg90);
        assert_eq!(parsed.pages[0].crop_pct, 6);
        assert_eq!(parsed.pages[0].kind, PageKind::Cover);
        assert_eq!(parsed.pages[0].title, "Q4 Launch Plan");
        assert_eq!(parsed.pages[2].size, PageSize::Slide16x9);
        assert_eq!(parsed.pages[2].rotation, Rotation::Deg180);
        assert_eq!(parsed.pages[2].kind, PageKind::Chart);
    }

    #[test]
    fn rotate_move_drag_reorder_and_reverse_work_with_undo() {
        let mut wb = Workbench::new();
        let orig_titles: Vec<String> = wb.pages.iter().map(|p| p.spec.title.clone()).collect();

        // Move page 0 right twice
        wb.move_selected_right();
        assert_eq!(wb.pages[1].spec.title, orig_titles[0]);
        assert_eq!(wb.focused_page, 1);

        // Drag reorder page 5 to index 0
        wb.reorder_page(5, 0);
        assert_eq!(wb.pages[0].spec.title, orig_titles[5]);
        assert_eq!(wb.focused_page, 0);

        // Reverse order
        wb.reverse_order();
        assert_eq!(wb.pages[5].spec.title, orig_titles[5]);

        // Undo 3 times restores exact original order
        assert!(wb.undo());
        assert!(wb.undo());
        assert!(wb.undo());
        let restored: Vec<String> = wb.pages.iter().map(|p| p.spec.title.clone()).collect();
        assert_eq!(restored, orig_titles);
        assert!(!wb.can_undo());
    }

    #[test]
    fn duplicate_delete_and_last_page_guard() {
        let mut wb = Workbench::new();
        wb.select_odd(); // pages 0, 2, 4 (3 pages)
        assert_eq!(wb.selected_count(), 3);

        wb.duplicate_selected();
        assert_eq!(wb.pages.len(), 9);
        assert_eq!(wb.selected_count(), 3);

        wb.delete_selected();
        assert_eq!(wb.pages.len(), 6);

        // Selecting all and trying to delete must safely refuse to empty the document
        wb.select_all();
        wb.delete_selected();
        assert_eq!(wb.pages.len(), 6);
        assert_eq!(wb.status_kind, StatusKind::Warning);
    }

    #[test]
    fn split_markers_and_split_export_generate_multiple_valid_pdfs() {
        let mut wb = Workbench::new();
        wb.toggle_split_after(1); // cut after page 2 -> [0..2, 2..6]
        wb.toggle_split_after(3); // cut after page 4 -> [0..2, 2..4, 4..6]
        assert_eq!(wb.split_part_count(), 3);
        assert_eq!(wb.split_ranges(), vec![(0, 2), (2, 4), (4, 6)]);

        let PendingFsOp::ExportSplitParts { parts } = wb.build_split_export().unwrap() else {
            panic!("expected ExportSplitParts");
        };
        assert_eq!(parts.len(), 3);
        for (idx, (fname, bytes, count)) in parts.iter().enumerate() {
            assert_eq!(*fname, format!("q4_packet_part{}.pdf", idx + 1));
            assert_eq!(*count, 2);
            let stats = verify_pdf_structure(bytes).expect("every split PDF must be valid PDF 1.4");
            assert_eq!(stats.page_count, 2);
        }
    }

    #[test]
    fn merge_library_pack_and_extract_selection() {
        let mut wb = Workbench::new();
        // Default selected library entry is TechSpecs (3 pages)
        assert!(wb.load_or_merge_selected_library(true).is_none());
        assert_eq!(wb.pages.len(), 9);
        assert_eq!(wb.selected_count(), 3); // Newly merged pages selected

        let PendingFsOp::ExportSingle {
            filename,
            bytes,
            page_count,
            ..
        } = wb.build_extract_export().unwrap()
        else {
            panic!("expected ExportSingle");
        };
        assert_eq!(filename, "q4_packet_extract.pdf");
        assert_eq!(page_count, 3);
        let parsed = parse_pdf(&bytes, &filename).expect("parse extracted pdf");
        assert_eq!(parsed.pages.len(), 3);
        assert_eq!(parsed.pages[0].title, "Architecture Deck");
    }

    #[test]
    fn parser_handles_corrupt_and_external_pdf_safely() {
        assert_eq!(parse_pdf(b"not a pdf at all", "bad.pdf"), Err(PdfError::NotPdf));
        assert_eq!(parse_pdf(b"%PDF-1.4\n%%EOF\n", "empty.pdf"), Err(PdfError::NoPages));

        // Minimal third-party PDF without PDFCraft comments
        let external = b"%PDF-1.4\n\
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >> endobj\n\
3 0 obj << /Type /Page /Parent 2 0 R /Rotate 90 /Contents 4 0 R >> endobj\n\
4 0 obj << /Length 34 >>\nstream\nBT (Hello External PDF) Tj ET\nendstream\nendobj\n";
        let parsed = parse_pdf(external, "ext.pdf").expect("should parse minimal external pdf");
        assert_eq!(parsed.pages.len(), 1);
        assert_eq!(parsed.pages[0].size, PageSize::Letter);
        assert_eq!(parsed.pages[0].rotation, Rotation::Deg90);
        assert_eq!(parsed.pages[0].title, "Hello External PDF");
    }

    #[test]
    fn layout_hit_testing_and_non_overlapping_buttons() {
        let layout = Layout::compute();
        let toolbar_rects = [
            layout.btn_new_page,
            layout.btn_merge,
            layout.btn_rot_l,
            layout.btn_rot_r,
            layout.btn_move_l,
            layout.btn_move_r,
            layout.btn_dup,
            layout.btn_split,
            layout.btn_del,
            layout.btn_undo,
            layout.btn_reverse,
            layout.btn_export,
        ];
        for i in 0..toolbar_rects.len() {
            assert!(toolbar_rects[i].right <= WIN_W as i32);
            for j in (i + 1)..toolbar_rects.len() {
                assert!(
                    toolbar_rects[i].intersect(toolbar_rects[j]).is_empty(),
                    "toolbar buttons {} and {} overlap",
                    i,
                    j
                );
            }
        }
        // Verify exact hit-test on Rot R, Export, Page 1 card, Page 1 checkbox
        let rot_cx = (layout.btn_rot_r.left + layout.btn_rot_r.right) / 2;
        let rot_cy = (layout.btn_rot_r.top + layout.btn_rot_r.bottom) / 2;
        assert_eq!(layout.hit_test(rot_cx, rot_cy, 0, 6, 0, 4), Some(HitTarget::BtnRotR));

        let exp_cx = (layout.btn_export.left + layout.btn_export.right) / 2;
        let exp_cy = (layout.btn_export.top + layout.btn_export.bottom) / 2;
        assert_eq!(layout.hit_test(exp_cx, exp_cy, 0, 6, 0, 4), Some(HitTarget::BtnExport));

        let card0_cx = (layout.card_slots[0].left + layout.card_slots[0].right) / 2;
        let card0_cy = (layout.card_slots[0].top + layout.card_slots[0].bottom) / 2;
        assert_eq!(layout.hit_test(card0_cx, card0_cy, 0, 6, 0, 4), Some(HitTarget::PageCard(0)));

        let chk0_cx = (layout.check_slots[0].left + layout.check_slots[0].right) / 2;
        let chk0_cy = (layout.check_slots[0].top + layout.check_slots[0].bottom) / 2;
        assert_eq!(layout.hit_test(chk0_cx, chk0_cy, 0, 6, 0, 4), Some(HitTarget::PageCheck(0)));

        // Verify left sidebar header buttons don't overlap and scrolled library rows hit-test properly
        let lib_hdr = [layout.btn_lib_up, layout.btn_lib_dn, layout.btn_refresh_lib];
        for i in 0..lib_hdr.len() {
            assert!(lib_hdr[i].right <= layout.left_panel.right);
            for j in (i + 1)..lib_hdr.len() {
                assert!(
                    lib_hdr[i].intersect(lib_hdr[j]).is_empty(),
                    "library header buttons {} and {} overlap",
                    i,
                    j
                );
            }
        }
        let row0_cx = (layout.lib_rows[0].left + layout.lib_rows[0].right) / 2;
        let row0_cy = (layout.lib_rows[0].top + layout.lib_rows[0].bottom) / 2;
        assert_eq!(layout.hit_test(row0_cx, row0_cy, 0, 6, 2, 7), Some(HitTarget::LibRow(2)));
    }

    #[test]
    fn keyboard_shortcuts_and_text_editing_work_cleanly() {
        let mut wb = Workbench::new();
        let (changed, op) = wb.handle_shortcut_ascii(b'r', false);
        assert!(changed);
        assert!(op.is_none());
        assert_eq!(wb.pages[0].spec.rotation, Rotation::Deg90);

        let (changed, op) = wb.handle_shortcut_ascii(b's', false);
        assert!(changed);
        assert!(op.is_none());
        assert_eq!(wb.split_part_count(), 2);

        let (changed, op) = wb.handle_shortcut_ascii(b'e', false);
        assert!(changed);
        assert!(matches!(op, Some(PendingFsOp::ExportSingle { .. })));

        // Focus document name and edit
        wb.handle_click(HitTarget::InputDocName, false);
        assert_eq!(wb.focus_field, FocusField::DocName);
        assert!(wb.handle_text_char(0x7F)); // backspace
        assert!(wb.handle_text_char(b'2'));
        assert!(wb.handle_text_char(b'\r'));
        assert_eq!(wb.focus_field, FocusField::None);
        assert_eq!(wb.output_filename(), "q4_packe2.pdf");
    }

    #[test]
    fn disk_pdf_open_merge_and_navigation_round_trip() {
        let mut wb = Workbench::new();
        assert!(!Rotation::Deg0.swaps_axes());
        assert!(Rotation::Deg90.swaps_axes());
        assert!(!Rotation::Deg180.swaps_axes());
        assert!(Rotation::Deg270.swaps_axes());

        wb.navigate(3);
        assert_eq!(wb.focused_page, 3);
        wb.navigate(-2);
        assert_eq!(wb.focused_page, 1);

        let PendingFsOp::ExportSingle { bytes, .. } = wb.build_full_export().unwrap() else {
            panic!("expected ExportSingle");
        };
        // Open exported bytes as a disk file
        wb.on_disk_pdf_loaded("saved_copy.pdf", &bytes, false);
        assert_eq!(wb.pages.len(), 6);
        assert_eq!(wb.output_filename(), "saved_copy.pdf");

        // Merge same exported bytes onto current document -> 12 pages
        wb.on_disk_pdf_loaded("saved_copy.pdf", &bytes, true);
        assert_eq!(wb.pages.len(), 12);
        assert_eq!(wb.total_rows(), 4);
        assert_eq!(wb.max_scroll_row(), 2);

        wb.on_export_single_done(true, "Exported", "saved_copy.pdf", bytes.len(), 12, 30);
        assert_eq!(wb.status_kind, StatusKind::Success);
        wb.on_split_export_done(2, bytes.len());
        assert_eq!(wb.status_kind, StatusKind::Success);
    }
}
