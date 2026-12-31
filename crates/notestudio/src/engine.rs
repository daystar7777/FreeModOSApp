//! Pure `no_std + alloc` engine, layout geometry, hit-testing, 24-level Undo/Redo,
//! 3-level hierarchy CRUD, freeform canvas drag/resize, sketch ink, search & tags,
//! and `FsBackend` local persistence/import/export for NoteStudio Pro.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::Rect;
use studio_io::FsBackend;

use crate::io_formats::{
    export_notebook_pdf, export_page_html, export_page_markdown, import_markdown_as_page,
    parse_workspace_json, serialize_workspace_json,
};
use crate::model::{
    next_code_language, pop_utf8_char, to_ascii_lower, BlockKind, CanvasGrid, ChecklistItem,
    NoteBlock, NotePage, NoteSection, Notebook, NotebookColor, SketchStroke, StickyColor,
    ThemeMode, ViewMode, Workspace, BUILTIN_TAGS, MAX_BLOCKS_PER_PAGE, MAX_CHECKLIST_ITEMS,
    MAX_NOTEBOOKS, MAX_PAGES, MAX_SECTIONS, MAX_SKETCH_POINTS, MAX_SKETCH_STROKES, MAX_TABLE_COLS,
    MAX_TABLE_ROWS, SKETCH_INKS,
};

// ===========================================================================
// Window & Layout Constants (900 x 600 at (62, 48), strictly integer math)
// ===========================================================================

pub const WIN_W: u32 = 900;
pub const WIN_H: u32 = 600;
pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;

pub const RIBBON1_TOP: i32 = 32;
pub const RIBBON1_H: i32 = 34;
pub const RIBBON2_TOP: i32 = 66;
pub const RIBBON2_H: i32 = 34;

pub const WORK_TOP: i32 = 100;
pub const SIDEBAR_W: i32 = 227;
pub const SIDEBAR_RIGHT: i32 = 1 + SIDEBAR_W; // 228

pub const PAGE_HDR_TOP: i32 = 100;
pub const PAGE_HDR_H: i32 = 36;
pub const VIEWPORT_TOP: i32 = PAGE_HDR_TOP + PAGE_HDR_H; // 136
pub const INSPECTOR_H: i32 = 40;
pub const STATUSBAR_H: i32 = 26;
pub const STATUSBAR_TOP: i32 = WIN_H as i32 - STATUSBAR_H; // 574
pub const INSPECTOR_TOP: i32 = STATUSBAR_TOP - INSPECTOR_H; // 534
pub const VIEWPORT_BOTTOM: i32 = INSPECTOR_TOP; // 534
pub const SCROLLBAR_W: i32 = 11;

pub const NB_ZONE_TOP: i32 = 100;
pub const NB_ZONE_H: i32 = 126;
pub const SEC_ZONE_TOP: i32 = 226;
pub const SEC_ZONE_H: i32 = 126;
pub const PAGE_ZONE_TOP: i32 = 352;
pub const PAGE_ZONE_H: i32 = STATUSBAR_TOP - PAGE_ZONE_TOP; // 222

pub const MAX_VIS_NOTEBOOKS: usize = 4;
pub const MAX_VIS_SECTIONS: usize = 4;
pub const MAX_VIS_PAGES: usize = 5;
pub const CARD_HDR_H: i32 = 26;

pub const MAX_UNDO: usize = 24;
pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
pub const DEFAULT_WORKSPACE_PATH: &str = "/home/.appdata/notestudio/workspace.notestudio.json";
pub const DEFAULT_EXPORT_DIR: &str = "/home/.appdata/notestudio";

// ===========================================================================
// UI Identifiers & Targets
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ribbon1Btn {
    Save,
    Load,
    ImportMd,
    ExportMd,
    ExportHtml,
    ExportPdf,
    Undo,
    Redo,
    ViewMode,
    Grid,
    Theme,
}

impl Ribbon1Btn {
    pub const ALL: [Self; 11] = [
        Self::Save,
        Self::Load,
        Self::ImportMd,
        Self::ExportMd,
        Self::ExportHtml,
        Self::ExportPdf,
        Self::Undo,
        Self::Redo,
        Self::ViewMode,
        Self::Grid,
        Self::Theme,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ribbon2Btn {
    AddNote,
    AddChecklist,
    AddCode,
    AddSticky,
    AddTable,
    AddSketch,
    DeleteBlock,
    ClearSearch,
}

impl Ribbon2Btn {
    pub const ALL: [Self; 8] = [
        Self::AddNote,
        Self::AddChecklist,
        Self::AddCode,
        Self::AddSticky,
        Self::AddTable,
        Self::AddSketch,
        Self::DeleteBlock,
        Self::ClearSearch,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarCrud {
    AddNotebook,
    RenameNotebook,
    DeleteNotebook,
    AddSection,
    RenameSection,
    DeleteSection,
    AddPage,
    RenamePage,
    DeletePage,
}

impl SidebarCrud {
    pub const ALL: [Self; 9] = [
        Self::AddNotebook,
        Self::RenameNotebook,
        Self::DeleteNotebook,
        Self::AddSection,
        Self::RenameSection,
        Self::DeleteSection,
        Self::AddPage,
        Self::RenamePage,
        Self::DeletePage,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameTarget {
    Page,
    Notebook,
    Section,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    CanvasBody,
    PathInput,
    SearchInput,
    HeaderTitleInput,
    BlockTitleInput,
    BlockBodyInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Ribbon1(Ribbon1Btn),
    PathInput,
    Ribbon2(Ribbon2Btn),
    SearchInput,
    TagFilter(usize), // 0 = All, 1..=4 = BUILTIN_TAGS[i-1]
    SidebarCrud(SidebarCrud),
    NotebookRow(usize),
    SectionRow(usize),
    PageRow(usize),
    HeaderTitleInput,
    PageTagToggle(usize), // 0..4
    BlockDrag(usize),
    BlockResize(usize),
    ChecklistRow(usize, usize), // (block_idx, item_idx)
    SketchPad(usize),
    TableCell(usize, usize, usize), // (block_idx, row, col)
    BlockBody(usize),
    CanvasEmpty,
    Scrollbar,
    BlockTitleInput,
    BlockBodyInput,
    InspectorAction(usize), // 0..4
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilteredPageRef {
    pub nb_idx: usize,
    pub sec_idx: usize,
    pub page_idx: usize,
    pub cross_notebook: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum DragOp {
    MoveCard {
        block_idx: usize,
        start_px: i32,
        start_py: i32,
        orig_x: i32,
        orig_y: i32,
        pushed_undo: bool,
    },
    ResizeCard {
        block_idx: usize,
        start_px: i32,
        start_py: i32,
        orig_w: i32,
        orig_h: i32,
        pushed_undo: bool,
    },
    DrawSketch {
        block_idx: usize,
    },
}

#[derive(Debug, Clone)]
struct UndoEntry {
    workspace: Workspace,
    nb_idx: usize,
    sec_idx: usize,
    page_idx: usize,
    selected_block: Option<usize>,
}

// ===========================================================================
// Single-Source-of-Truth Layout Geometry
// ===========================================================================

pub struct Layout;

impl Layout {
    pub fn ribbon1_bar() -> Rect {
        Rect::from_xywh(1, RIBBON1_TOP, WIN_W as i32 - 2, RIBBON1_H)
    }

    pub fn ribbon2_bar() -> Rect {
        Rect::from_xywh(1, RIBBON2_TOP, WIN_W as i32 - 2, RIBBON2_H)
    }

    pub fn ribbon1_btn(btn: Ribbon1Btn) -> Rect {
        let y = RIBBON1_TOP + 4;
        let h = 26;
        let (x, w) = match btn {
            Ribbon1Btn::Save => (8, 46),
            Ribbon1Btn::Load => (58, 46),
            Ribbon1Btn::ImportMd => (108, 54),
            Ribbon1Btn::ExportMd => (166, 54),
            Ribbon1Btn::ExportHtml => (224, 48),
            Ribbon1Btn::ExportPdf => (276, 42),
            Ribbon1Btn::Undo => (328, 44),
            Ribbon1Btn::Redo => (376, 44),
            Ribbon1Btn::ViewMode => (430, 58),
            Ribbon1Btn::Grid => (492, 52),
            Ribbon1Btn::Theme => (548, 52),
        };
        Rect::from_xywh(x, y, w, h)
    }

    pub fn path_input_rect() -> Rect {
        Rect::from_xywh(608, RIBBON1_TOP + 4, 284, 26)
    }

    pub fn ribbon2_btn(btn: Ribbon2Btn) -> Rect {
        let y = RIBBON2_TOP + 4;
        let h = 26;
        let (x, w) = match btn {
            Ribbon2Btn::AddNote => (8, 50),
            Ribbon2Btn::AddChecklist => (62, 56),
            Ribbon2Btn::AddCode => (122, 50),
            Ribbon2Btn::AddSticky => (176, 58),
            Ribbon2Btn::AddTable => (238, 54),
            Ribbon2Btn::AddSketch => (296, 62),
            Ribbon2Btn::DeleteBlock => (362, 54),
            Ribbon2Btn::ClearSearch => (604, 24),
        };
        Rect::from_xywh(x, y, w, h)
    }

    pub fn search_input_rect() -> Rect {
        Rect::from_xywh(424, RIBBON2_TOP + 4, 176, 26)
    }

    /// `idx = 0` -> "All", `idx = 1..=4` -> `BUILTIN_TAGS[idx - 1]`
    pub fn tag_filter_rect(idx: usize) -> Rect {
        let y = RIBBON2_TOP + 4;
        let h = 26;
        let (x, w) = match idx {
            0 => (634, 34),
            1 => (672, 48),
            2 => (724, 46),
            3 => (774, 48),
            _ => (826, 66),
        };
        Rect::from_xywh(x, y, w, h)
    }

    pub fn sidebar_rect() -> Rect {
        Rect::new(1, WORK_TOP, SIDEBAR_RIGHT, STATUSBAR_TOP)
    }

    pub fn notebook_zone() -> Rect {
        Rect::from_xywh(1, NB_ZONE_TOP, SIDEBAR_W, NB_ZONE_H)
    }

    pub fn section_zone() -> Rect {
        Rect::from_xywh(1, SEC_ZONE_TOP, SIDEBAR_W, SEC_ZONE_H)
    }

    pub fn page_zone() -> Rect {
        Rect::from_xywh(1, PAGE_ZONE_TOP, SIDEBAR_W, PAGE_ZONE_H)
    }

    pub fn sidebar_crud_rect(btn: SidebarCrud) -> Rect {
        let (y, x, w) = match btn {
            SidebarCrud::AddNotebook => (NB_ZONE_TOP + 3, 134, 26),
            SidebarCrud::RenameNotebook => (NB_ZONE_TOP + 3, 163, 30),
            SidebarCrud::DeleteNotebook => (NB_ZONE_TOP + 3, 196, 26),
            SidebarCrud::AddSection => (SEC_ZONE_TOP + 3, 134, 26),
            SidebarCrud::RenameSection => (SEC_ZONE_TOP + 3, 163, 30),
            SidebarCrud::DeleteSection => (SEC_ZONE_TOP + 3, 196, 26),
            SidebarCrud::AddPage => (PAGE_ZONE_TOP + 3, 134, 26),
            SidebarCrud::RenamePage => (PAGE_ZONE_TOP + 3, 163, 30),
            SidebarCrud::DeletePage => (PAGE_ZONE_TOP + 3, 196, 26),
        };
        Rect::from_xywh(x, y, w, 20)
    }

    pub fn notebook_row_rect(slot: usize) -> Rect {
        Rect::from_xywh(6, NB_ZONE_TOP + 26 + (slot as i32) * 24, SIDEBAR_W - 12, 22)
    }

    pub fn section_row_rect(slot: usize) -> Rect {
        Rect::from_xywh(6, SEC_ZONE_TOP + 26 + (slot as i32) * 24, SIDEBAR_W - 12, 22)
    }

    pub fn page_row_rect(slot: usize) -> Rect {
        Rect::from_xywh(6, PAGE_ZONE_TOP + 26 + (slot as i32) * 36, SIDEBAR_W - 12, 34)
    }

    pub fn page_header_bar() -> Rect {
        Rect::new(SIDEBAR_RIGHT, PAGE_HDR_TOP, WIN_W as i32 - 1, VIEWPORT_TOP)
    }

    pub fn header_title_input_rect() -> Rect {
        Rect::from_xywh(SIDEBAR_RIGHT + 8, PAGE_HDR_TOP + 5, 268, 26)
    }

    pub fn header_timestamp_rect() -> Rect {
        Rect::from_xywh(SIDEBAR_RIGHT + 282, PAGE_HDR_TOP + 5, 118, 26)
    }

    pub fn page_tag_toggle_rect(idx: usize) -> Rect {
        let base_x = SIDEBAR_RIGHT + 406;
        let (dx, w) = match idx {
            0 => (0, 56),
            1 => (60, 54),
            2 => (118, 56),
            _ => (178, 78),
        };
        Rect::from_xywh(base_x + dx, PAGE_HDR_TOP + 6, w, 24)
    }

    pub fn viewport_rect() -> Rect {
        Rect::new(
            SIDEBAR_RIGHT,
            VIEWPORT_TOP,
            WIN_W as i32 - 1 - SCROLLBAR_W,
            VIEWPORT_BOTTOM,
        )
    }

    pub fn scrollbar_rect() -> Rect {
        Rect::new(
            WIN_W as i32 - 1 - SCROLLBAR_W,
            VIEWPORT_TOP,
            WIN_W as i32 - 1,
            VIEWPORT_BOTTOM,
        )
    }

    pub fn inspector_bar() -> Rect {
        Rect::new(SIDEBAR_RIGHT, INSPECTOR_TOP, WIN_W as i32 - 1, STATUSBAR_TOP)
    }

    pub fn block_title_input_rect() -> Rect {
        Rect::from_xywh(SIDEBAR_RIGHT + 8, INSPECTOR_TOP + 7, 152, 26)
    }

    pub fn block_body_input_rect() -> Rect {
        Rect::from_xywh(SIDEBAR_RIGHT + 166, INSPECTOR_TOP + 7, 260, 26)
    }

    pub fn inspector_action_rect(idx: usize) -> Rect {
        let x = SIDEBAR_RIGHT + 432 + (idx as i32) * 59;
        Rect::from_xywh(x, INSPECTOR_TOP + 7, 55, 26)
    }

    pub fn status_bar() -> Rect {
        Rect::new(1, STATUSBAR_TOP, WIN_W as i32 - 1, WIN_H as i32 - 1)
    }

    pub fn status_left_rect() -> Rect {
        Rect::from_xywh(8, STATUSBAR_TOP + 3, 440, 20)
    }

    pub fn status_right_rect() -> Rect {
        Rect::from_xywh(452, STATUSBAR_TOP + 3, 440, 20)
    }
}

// ===========================================================================
// Main Application State
// ===========================================================================

pub struct NoteStudioState {
    pub workspace: Workspace,
    pub nb_idx: usize,
    pub sec_idx: usize,
    pub page_idx: usize,
    pub selected_block: Option<usize>,
    pub selected_checklist_item: usize,
    pub selected_table_cell: (usize, usize),
    pub sketch_ink_idx: usize,

    pub view_mode: ViewMode,
    pub grid: CanvasGrid,
    pub theme: ThemeMode,

    pub scroll_x: i32,
    pub scroll_y: i32,
    pub nb_scroll: usize,
    pub sec_scroll: usize,
    pub page_scroll: usize,

    pub search_query: String,
    pub tag_filter: Option<String>,

    pub focus: FocusTarget,
    pub rename_target: RenameTarget,
    pub workspace_path: String,

    pub dirty: bool,
    pub status_msg: String,
    pub status_is_err: bool,
    pub drag: Option<DragOp>,
    pub sem_log: SemanticLogger,

    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,
}

impl NoteStudioState {
    pub fn new() -> Self {
        let mut sem_log = SemanticLogger::new("notestudio");
        sem_log.record(
            0,
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            "app.start",
            "notestudio",
            "NoteStudio Pro started",
        );
        Self {
            workspace: Workspace::showcase(),
            nb_idx: 0,
            sec_idx: 0,
            page_idx: 0,
            selected_block: Some(0),
            selected_checklist_item: 0,
            selected_table_cell: (0, 0),
            sketch_ink_idx: 0,
            view_mode: ViewMode::Canvas,
            grid: CanvasGrid::Dots,
            theme: ThemeMode::LightPaper,
            scroll_x: 0,
            scroll_y: 0,
            nb_scroll: 0,
            sec_scroll: 0,
            page_scroll: 0,
            search_query: String::new(),
            tag_filter: None,
            focus: FocusTarget::CanvasBody,
            rename_target: RenameTarget::Page,
            workspace_path: String::from(DEFAULT_WORKSPACE_PATH),
            dirty: false,
            status_msg: String::from("Ready — Drag canvas cards, toggle checklists, or draw in Sketch!"),
            status_is_err: false,
            drag: None,
            sem_log,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_err: bool) {
        self.status_msg = msg.into();
        self.status_is_err = is_err;
    }

    fn clamp_indices(&mut self) {
        if self.workspace.notebooks.is_empty() {
            let id_p = self.workspace.alloc_id();
            let id_s = self.workspace.alloc_id();
            let id_n = self.workspace.alloc_id();
            self.workspace.notebooks.push(Notebook {
                id: id_n,
                name: String::from("Personal"),
                color: NotebookColor::Cobalt,
                sections: vec![NoteSection {
                    id: id_s,
                    name: String::from("Quick Notes"),
                    color: NotebookColor::Cobalt,
                    pages: vec![NotePage {
                        id: id_p,
                        title: String::from("Welcome Page"),
                        created_at: String::from("2026-12-25 12:00"),
                        updated_at: String::from("2026-12-25 12:00"),
                        tags: Vec::new(),
                        blocks: Vec::new(),
                    }],
                }],
            });
        }
        self.nb_idx = self.nb_idx.min(self.workspace.notebooks.len() - 1);
        if self.workspace.notebooks[self.nb_idx].sections.is_empty() {
            let id_p = self.workspace.alloc_id();
            let id_s = self.workspace.alloc_id();
            self.workspace.notebooks[self.nb_idx]
                .sections
                .push(NoteSection {
                    id: id_s,
                    name: String::from("General"),
                    color: NotebookColor::Teal,
                    pages: vec![NotePage {
                        id: id_p,
                        title: String::from("New Page"),
                        created_at: String::from("2026-12-25 12:00"),
                        updated_at: String::from("2026-12-25 12:00"),
                        tags: Vec::new(),
                        blocks: Vec::new(),
                    }],
                });
        }
        self.sec_idx = self
            .sec_idx
            .min(self.workspace.notebooks[self.nb_idx].sections.len() - 1);
        if self.workspace.notebooks[self.nb_idx].sections[self.sec_idx]
            .pages
            .is_empty()
        {
            let id_p = self.workspace.alloc_id();
            self.workspace.notebooks[self.nb_idx].sections[self.sec_idx]
                .pages
                .push(NotePage {
                    id: id_p,
                    title: String::from("Untitled Page"),
                    created_at: String::from("2026-12-25 12:00"),
                    updated_at: String::from("2026-12-25 12:00"),
                    tags: Vec::new(),
                    blocks: Vec::new(),
                });
        }
        self.page_idx = self
            .page_idx
            .min(self.workspace.notebooks[self.nb_idx].sections[self.sec_idx].pages.len() - 1);

        let blen = self.active_page().blocks.len();
        self.selected_block = match self.selected_block {
            Some(i) if i < blen => Some(i),
            _ if blen > 0 => Some(0),
            _ => None,
        };
    }

    pub fn active_notebook(&self) -> &Notebook {
        &self.workspace.notebooks[self.nb_idx]
    }

    pub fn active_section(&self) -> &NoteSection {
        &self.workspace.notebooks[self.nb_idx].sections[self.sec_idx]
    }

    pub fn active_page(&self) -> &NotePage {
        &self.workspace.notebooks[self.nb_idx].sections[self.sec_idx].pages[self.page_idx]
    }

    pub fn active_page_mut(&mut self) -> &mut NotePage {
        &mut self.workspace.notebooks[self.nb_idx].sections[self.sec_idx].pages[self.page_idx]
    }

    pub fn active_block(&self) -> Option<&NoteBlock> {
        let idx = self.selected_block?;
        self.active_page().blocks.get(idx)
    }

    pub fn active_block_mut(&mut self) -> Option<&mut NoteBlock> {
        let idx = self.selected_block?;
        self.active_page_mut().blocks.get_mut(idx)
    }

    // -----------------------------------------------------------------------
    // 24-Level Undo / Redo
    // -----------------------------------------------------------------------

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn push_undo(&mut self) {
        let snap = UndoEntry {
            workspace: self.workspace.clone(),
            nb_idx: self.nb_idx,
            sec_idx: self.sec_idx,
            page_idx: self.page_idx,
            selected_block: self.selected_block,
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.set_status("Nothing to undo", false);
            return false;
        };
        let cur = UndoEntry {
            workspace: self.workspace.clone(),
            nb_idx: self.nb_idx,
            sec_idx: self.sec_idx,
            page_idx: self.page_idx,
            selected_block: self.selected_block,
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.workspace = prev.workspace;
        self.nb_idx = prev.nb_idx;
        self.sec_idx = prev.sec_idx;
        self.page_idx = prev.page_idx;
        self.selected_block = prev.selected_block;
        self.clamp_indices();
        self.dirty = true;
        self.set_status("Undo applied", false);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.set_status("Nothing to redo", false);
            return false;
        };
        let cur = UndoEntry {
            workspace: self.workspace.clone(),
            nb_idx: self.nb_idx,
            sec_idx: self.sec_idx,
            page_idx: self.page_idx,
            selected_block: self.selected_block,
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.workspace = next.workspace;
        self.nb_idx = next.nb_idx;
        self.sec_idx = next.sec_idx;
        self.page_idx = next.page_idx;
        self.selected_block = next.selected_block;
        self.clamp_indices();
        self.dirty = true;
        self.set_status("Redo applied", false);
        true
    }

    // -----------------------------------------------------------------------
    // 3-Level Hierarchy CRUD & Navigation
    // -----------------------------------------------------------------------

    pub fn select_notebook(&mut self, idx: usize) {
        if idx < self.workspace.notebooks.len() {
            self.nb_idx = idx;
            self.sec_idx = 0;
            self.page_idx = 0;
            self.sec_scroll = 0;
            self.page_scroll = 0;
            self.scroll_x = 0;
            self.scroll_y = 0;
            self.rename_target = RenameTarget::Page;
            self.clamp_indices();
            let name = self.active_notebook().name.clone();
            self.set_status(format!("Notebook: {name}"), false);
        }
    }

    pub fn select_section(&mut self, idx: usize) {
        if idx < self.active_notebook().sections.len() {
            self.sec_idx = idx;
            self.page_idx = 0;
            self.page_scroll = 0;
            self.scroll_x = 0;
            self.scroll_y = 0;
            self.rename_target = RenameTarget::Page;
            self.clamp_indices();
            let name = self.active_section().name.clone();
            self.set_status(format!("Section: {name}"), false);
        }
    }

    pub fn select_page_ref(&mut self, pref: &FilteredPageRef) {
        if pref.nb_idx < self.workspace.notebooks.len()
            && pref.sec_idx < self.workspace.notebooks[pref.nb_idx].sections.len()
            && pref.page_idx < self.workspace.notebooks[pref.nb_idx].sections[pref.sec_idx].pages.len()
        {
            self.nb_idx = pref.nb_idx;
            self.sec_idx = pref.sec_idx;
            self.page_idx = pref.page_idx;
            self.scroll_x = 0;
            self.scroll_y = 0;
            self.rename_target = RenameTarget::Page;
            self.clamp_indices();
            let title = self.active_page().title.clone();
            self.set_status(format!("Page: {title}"), false);
        }
    }

    pub fn add_notebook(&mut self, custom_name: Option<&str>) {
        if self.workspace.notebooks.len() >= MAX_NOTEBOOKS {
            self.set_status("Notebook limit reached", true);
            return;
        }
        self.push_undo();
        let idx = self.workspace.notebooks.len();
        let color = NotebookColor::by_index(idx);
        let nb_id = self.workspace.alloc_id();
        let sec_id = self.workspace.alloc_id();
        let page_id = self.workspace.alloc_id();
        let blk_id = self.workspace.alloc_id();
        let name = custom_name
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("Notebook {}", idx + 1));
        self.workspace.notebooks.push(Notebook {
            id: nb_id,
            name: name.clone(),
            color,
            sections: vec![NoteSection {
                id: sec_id,
                name: String::from("General"),
                color,
                pages: vec![NotePage {
                    id: page_id,
                    title: String::from("Overview"),
                    created_at: String::from("2026-12-25 12:00"),
                    updated_at: String::from("2026-12-25 12:00"),
                    tags: vec![String::from("#idea")],
                    blocks: vec![NoteBlock {
                        id: blk_id,
                        title: String::from("Welcome Note"),
                        x: 16,
                        y: 16,
                        w: 310,
                        h: 120,
                        kind: BlockKind::Note {
                            body: format!("Start organizing ideas in {name}."),
                        },
                    }],
                }],
            }],
        });
        self.nb_idx = self.workspace.notebooks.len() - 1;
        self.sec_idx = 0;
        self.page_idx = 0;
        self.selected_block = Some(0);
        if self.nb_idx >= self.nb_scroll + MAX_VIS_NOTEBOOKS {
            self.nb_scroll = self.nb_idx + 1 - MAX_VIS_NOTEBOOKS;
        }
        self.set_status(format!("Added notebook '{name}'"), false);
    }

    pub fn delete_active_notebook(&mut self) {
        if self.workspace.notebooks.len() <= 1 {
            self.set_status("Cannot delete the last notebook", true);
            return;
        }
        self.push_undo();
        let removed = self.workspace.notebooks.remove(self.nb_idx);
        self.nb_idx = self.nb_idx.saturating_sub(1);
        self.sec_idx = 0;
        self.page_idx = 0;
        self.clamp_indices();
        self.set_status(format!("Deleted notebook '{}'", removed.name), false);
    }

    pub fn add_section(&mut self, custom_name: Option<&str>) {
        if self.active_notebook().sections.len() >= MAX_SECTIONS {
            self.set_status("Section limit reached", true);
            return;
        }
        self.push_undo();
        let idx = self.active_notebook().sections.len();
        let color = NotebookColor::by_index(idx + self.nb_idx);
        let sec_id = self.workspace.alloc_id();
        let page_id = self.workspace.alloc_id();
        let blk_id = self.workspace.alloc_id();
        let name = custom_name
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("Section {}", idx + 1));
        self.workspace.notebooks[self.nb_idx]
            .sections
            .push(NoteSection {
                id: sec_id,
                name: name.clone(),
                color,
                pages: vec![NotePage {
                    id: page_id,
                    title: format!("{name} — Notes"),
                    created_at: String::from("2026-12-25 12:00"),
                    updated_at: String::from("2026-12-25 12:00"),
                    tags: Vec::new(),
                    blocks: vec![NoteBlock {
                        id: blk_id,
                        title: String::from("Quick Capture"),
                        x: 16,
                        y: 16,
                        w: 300,
                        h: 116,
                        kind: BlockKind::Note {
                            body: String::from("Click any toolbar block button to add notes, checklists, code, stickies, tables, or sketches."),
                        },
                    }],
                }],
            });
        self.sec_idx = self.workspace.notebooks[self.nb_idx].sections.len() - 1;
        self.page_idx = 0;
        self.selected_block = Some(0);
        if self.sec_idx >= self.sec_scroll + MAX_VIS_SECTIONS {
            self.sec_scroll = self.sec_idx + 1 - MAX_VIS_SECTIONS;
        }
        self.set_status(format!("Added section '{name}'"), false);
    }

    pub fn delete_active_section(&mut self) {
        if self.active_notebook().sections.len() <= 1 {
            self.set_status("Cannot delete the last section", true);
            return;
        }
        self.push_undo();
        let removed = self.workspace.notebooks[self.nb_idx]
            .sections
            .remove(self.sec_idx);
        self.sec_idx = self.sec_idx.saturating_sub(1);
        self.page_idx = 0;
        self.clamp_indices();
        self.set_status(format!("Deleted section '{}'", removed.name), false);
    }

    pub fn add_page(&mut self, custom_title: Option<&str>) {
        if self.active_section().pages.len() >= MAX_PAGES {
            self.set_status("Page limit reached", true);
            return;
        }
        self.push_undo();
        let idx = self.active_section().pages.len();
        let page_id = self.workspace.alloc_id();
        let blk_id = self.workspace.alloc_id();
        let title = custom_title
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("Untitled Page {}", idx + 1));
        self.workspace.notebooks[self.nb_idx].sections[self.sec_idx]
            .pages
            .push(NotePage {
                id: page_id,
                title: title.clone(),
                created_at: String::from("2026-12-25 12:30"),
                updated_at: String::from("2026-12-25 12:30"),
                tags: Vec::new(),
                blocks: vec![NoteBlock {
                    id: blk_id,
                    title: String::from("Note Card"),
                    x: 16,
                    y: 16,
                    w: 300,
                    h: 120,
                    kind: BlockKind::Note {
                        body: String::from("Start typing here..."),
                    },
                }],
            });
        self.page_idx = self.workspace.notebooks[self.nb_idx].sections[self.sec_idx]
            .pages
            .len()
            - 1;
        self.selected_block = Some(0);
        self.search_query.clear();
        self.tag_filter = None;
        self.set_status(format!("Added page '{title}'"), false);
    }

    pub fn delete_active_page(&mut self) {
        if self.active_section().pages.len() <= 1 {
            self.set_status("Cannot delete the last page in section", true);
            return;
        }
        self.push_undo();
        let removed = self.workspace.notebooks[self.nb_idx].sections[self.sec_idx]
            .pages
            .remove(self.page_idx);
        self.page_idx = self.page_idx.saturating_sub(1);
        self.clamp_indices();
        self.set_status(format!("Deleted page '{}'", removed.title), false);
    }

    pub fn begin_rename(&mut self, target: RenameTarget) {
        self.rename_target = target;
        self.focus = FocusTarget::HeaderTitleInput;
        let lbl = match target {
            RenameTarget::Notebook => "Renaming Notebook (press Enter to confirm)",
            RenameTarget::Section => "Renaming Section (press Enter to confirm)",
            RenameTarget::Page => "Editing Page Title",
        };
        self.set_status(lbl, false);
    }

    pub fn header_input_text(&self) -> &str {
        match self.rename_target {
            RenameTarget::Notebook => &self.active_notebook().name,
            RenameTarget::Section => &self.active_section().name,
            RenameTarget::Page => &self.active_page().title,
        }
    }

    pub fn set_header_input_text(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        self.push_undo();
        match self.rename_target {
            RenameTarget::Notebook => {
                self.workspace.notebooks[self.nb_idx].name = String::from(trimmed);
                self.set_status(format!("Renamed notebook to '{trimmed}'"), false);
            }
            RenameTarget::Section => {
                self.workspace.notebooks[self.nb_idx].sections[self.sec_idx].name =
                    String::from(trimmed);
                self.set_status(format!("Renamed section to '{trimmed}'"), false);
            }
            RenameTarget::Page => {
                self.active_page_mut().title = String::from(trimmed);
                self.set_status(format!("Renamed page to '{trimmed}'"), false);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Full-Text Search & Tag Filtering
    // -----------------------------------------------------------------------

    pub fn is_filtering(&self) -> bool {
        !self.search_query.trim().is_empty() || self.tag_filter.is_some()
    }

    pub fn set_search_query(&mut self, q: &str) {
        self.search_query = String::from(q);
        self.page_scroll = 0;
        let matches = self.filtered_pages();
        if self.is_filtering() {
            self.set_status(format!("Search: {} matching page(s)", matches.len()), false);
        } else {
            self.set_status("Search cleared", false);
        }
    }

    pub fn set_tag_filter(&mut self, tag: Option<&str>) {
        self.tag_filter = tag.map(String::from);
        self.page_scroll = 0;
        let matches = self.filtered_pages();
        match &self.tag_filter {
            Some(t) => self.set_status(format!("Filter {t}: {} page(s)", matches.len()), false),
            None => self.set_status("Showing all pages", false),
        }
    }

    pub fn clear_search_and_filter(&mut self) {
        self.search_query.clear();
        self.tag_filter = None;
        self.page_scroll = 0;
        self.set_status("Cleared search and tag filter", false);
    }

    pub fn toggle_active_page_tag(&mut self, tag: &str) {
        self.push_undo();
        let added = self.active_page_mut().toggle_tag(tag);
        self.set_status(
            if added {
                format!("Added tag {tag}")
            } else {
                format!("Removed tag {tag}")
            },
            false,
        );
    }

    /// Returns either the active section's pages (when no search/tag filter is active)
    /// OR global matches across ALL notebooks & sections!
    pub fn filtered_pages(&self) -> Vec<FilteredPageRef> {
        let q = to_ascii_lower(self.search_query.trim());
        let tag = self.tag_filter.as_deref();
        let mut out = Vec::new();
        if q.is_empty() && tag.is_none() {
            let pages = &self.active_section().pages;
            for pi in 0..pages.len() {
                out.push(FilteredPageRef {
                    nb_idx: self.nb_idx,
                    sec_idx: self.sec_idx,
                    page_idx: pi,
                    cross_notebook: false,
                });
            }
            return out;
        }
        for (ni, nb) in self.workspace.notebooks.iter().enumerate() {
            for (si, sec) in nb.sections.iter().enumerate() {
                for (pi, page) in sec.pages.iter().enumerate() {
                    let tag_ok = match tag {
                        Some(t) => page.has_tag(t),
                        None => true,
                    };
                    if tag_ok && page.matches_query(&q) {
                        out.push(FilteredPageRef {
                            nb_idx: ni,
                            sec_idx: si,
                            page_idx: pi,
                            cross_notebook: true,
                        });
                    }
                }
            }
        }
        out
    }

    // -----------------------------------------------------------------------
    // Freeform Canvas & Clean Page Block Geometry
    // -----------------------------------------------------------------------

    /// Compute rendered card rectangle in **viewport screen coordinates**.
    pub fn card_screen_rect(&self, block_idx: usize) -> Option<Rect> {
        let vp = Layout::viewport_rect();
        let page = self.active_page();
        let blk = page.blocks.get(block_idx)?;
        match self.view_mode {
            ViewMode::Canvas => Some(Rect::from_xywh(
                vp.left + blk.x - self.scroll_x,
                vp.top + blk.y - self.scroll_y,
                blk.w,
                blk.h,
            )),
            ViewMode::CleanPage => {
                let mut cy = 14i32;
                let col_w = (vp.width() - 36).max(320);
                for (i, b) in page.blocks.iter().enumerate() {
                    let ch = Self::clean_page_card_height(b);
                    if i == block_idx {
                        return Some(Rect::from_xywh(
                            vp.left + 18,
                            vp.top + cy - self.scroll_y,
                            col_w,
                            ch,
                        ));
                    }
                    cy += ch + 14;
                }
                None
            }
        }
    }

    fn clean_page_card_height(blk: &NoteBlock) -> i32 {
        match &blk.kind {
            BlockKind::Note { body } | BlockKind::Sticky { body, .. } => {
                let lines = body.lines().count().max(2) as i32;
                (44 + lines * 18).clamp(96, 220)
            }
            BlockKind::Checklist { items } => (56 + items.len().max(1) as i32 * 22).clamp(98, 260),
            BlockKind::Code { code, .. } => {
                let lines = code.lines().count().max(2) as i32;
                (42 + lines * 16).clamp(96, 220)
            }
            BlockKind::Table { rows } => (44 + rows.len().max(1) as i32 * 22).clamp(96, 240),
            BlockKind::Sketch { .. } => 152,
        }
    }

    pub fn total_content_height(&self) -> i32 {
        let page = self.active_page();
        match self.view_mode {
            ViewMode::Canvas => {
                let max_b = page
                    .blocks
                    .iter()
                    .map(|b| b.y + b.h + 48)
                    .max()
                    .unwrap_or(420);
                max_b.max(420)
            }
            ViewMode::CleanPage => {
                let sum: i32 = page
                    .blocks
                    .iter()
                    .map(|b| Self::clean_page_card_height(b) + 14)
                    .sum();
                (sum + 28).max(400)
            }
        }
    }

    pub fn scroll_viewport(&mut self, dy: i32) {
        let vp_h = Layout::viewport_rect().height();
        let max_s = (self.total_content_height() - vp_h).max(0);
        self.scroll_y = (self.scroll_y + dy).clamp(0, max_s);
    }

    pub fn sketch_pad_rect_for_card(card: Rect) -> Rect {
        Rect::new(card.left + 8, card.top + CARD_HDR_H + 6, card.right - 8, card.bottom - 8)
    }

    pub fn checklist_item_rect_for_card(card: Rect, item_idx: usize) -> Rect {
        let y = card.top + CARD_HDR_H + 22 + (item_idx as i32) * 20;
        Rect::from_xywh(card.left + 8, y, (card.width() - 16).max(10), 18)
    }

    // -----------------------------------------------------------------------
    // Block Creation, Editing, Checklist, Table, Sticky, Sketch
    // -----------------------------------------------------------------------

    fn next_spawn_pos(&self) -> (i32, i32) {
        let n = self.active_page().blocks.len() as i32;
        let col = n % 2;
        let row = n / 2;
        (16 + col * 316, 16 + row * 154)
    }

    pub fn add_block(&mut self, kind: BlockKind, title: &str, w: i32, h: i32) {
        if self.active_page().blocks.len() >= MAX_BLOCKS_PER_PAGE {
            self.set_status("Maximum blocks reached on this page", true);
            return;
        }
        self.push_undo();
        let (x, y) = self.next_spawn_pos();
        let id = self.workspace.alloc_id();
        let kname = kind.kind_name();
        self.active_page_mut().blocks.push(NoteBlock {
            id,
            title: String::from(title),
            x,
            y,
            w,
            h,
            kind,
        });
        let new_idx = self.active_page().blocks.len() - 1;
        self.selected_block = Some(new_idx);
        self.selected_checklist_item = 0;
        self.selected_table_cell = (0, 0);
        self.set_status(format!("Added {kname} card '{title}'"), false);
    }

    pub fn add_note_card(&mut self) {
        self.add_block(
            BlockKind::Note {
                body: String::from("Write your note here..."),
            },
            "Note Card",
            300,
            124,
        );
    }

    pub fn add_checklist_card(&mut self) {
        self.add_block(
            BlockKind::Checklist {
                items: vec![
                    ChecklistItem::new("First task item", false),
                    ChecklistItem::new("Second task item", false),
                ],
            },
            "Checklist",
            300,
            128,
        );
    }

    pub fn add_code_card(&mut self) {
        self.add_block(
            BlockKind::Code {
                language: String::from("rust"),
                code: String::from("fn main() {\n    println!(\"Hello FreeModOS!\");\n}"),
            },
            "Code Snippet",
            300,
            126,
        );
    }

    pub fn add_sticky_card(&mut self) {
        self.add_block(
            BlockKind::Sticky {
                color: StickyColor::Yellow,
                body: String::from("Important callout or quick reminder!"),
            },
            "Sticky Callout",
            280,
            108,
        );
    }

    pub fn add_table_card(&mut self) {
        self.add_block(
            BlockKind::Table {
                rows: vec![
                    vec![String::from("Item"), String::from("Owner"), String::from("Status")],
                    vec![String::from("Task A"), String::from("Team"), String::from("Open")],
                    vec![String::from("Task B"), String::from("Team"), String::from("Done")],
                ],
            },
            "Mini Table",
            300,
            132,
        );
    }

    pub fn add_sketch_card(&mut self) {
        self.add_block(
            BlockKind::Sketch {
                strokes: Vec::new(),
            },
            "Ink Sketch",
            300,
            142,
        );
    }

    pub fn delete_selected_block(&mut self) {
        let Some(idx) = self.selected_block else {
            self.set_status("No block selected", true);
            return;
        };
        if idx >= self.active_page().blocks.len() {
            return;
        }
        self.push_undo();
        let removed = self.active_page_mut().blocks.remove(idx);
        let blen = self.active_page().blocks.len();
        self.selected_block = if blen == 0 {
            None
        } else {
            Some(idx.min(blen - 1))
        };
        self.set_status(format!("Deleted card '{}'", removed.title), false);
    }

    pub fn move_block_to(&mut self, block_idx: usize, x: i32, y: i32) {
        if block_idx >= self.active_page().blocks.len() {
            return;
        }
        self.push_undo();
        if let Some(blk) = self.active_page_mut().blocks.get_mut(block_idx) {
            blk.x = x.clamp(4, 1400);
            blk.y = y.clamp(4, 2000);
        }
    }

    pub fn resize_block_to(&mut self, block_idx: usize, w: i32, h: i32) {
        if block_idx >= self.active_page().blocks.len() {
            return;
        }
        self.push_undo();
        if let Some(blk) = self.active_page_mut().blocks.get_mut(block_idx) {
            blk.w = w.clamp(160, 640);
            blk.h = h.clamp(96, 520);
        }
    }

    pub fn toggle_checklist_item(&mut self, block_idx: usize, item_idx: usize) -> bool {
        let ok = self
            .active_page()
            .blocks
            .get(block_idx)
            .map(|b| matches!(&b.kind, BlockKind::Checklist { items } if item_idx < items.len()))
            .unwrap_or(false);
        if !ok {
            return false;
        }
        self.push_undo();
        self.selected_block = Some(block_idx);
        self.selected_checklist_item = item_idx;
        let (checked, done, total) = {
            let blk = &mut self.active_page_mut().blocks[block_idx];
            if let BlockKind::Checklist { items } = &mut blk.kind {
                items[item_idx].checked = !items[item_idx].checked;
                let done = items.iter().filter(|it| it.checked).count();
                (items[item_idx].checked, done, items.len())
            } else {
                return false;
            }
        };
        self.set_status(
            format!(
                "Checklist item {} ({done}/{total} done)",
                if checked { "checked" } else { "unchecked" }
            ),
            false,
        );
        true
    }

    pub fn inspector_action_labels(&self) -> [&'static str; 4] {
        match self.active_block().map(|b| &b.kind) {
            Some(BlockKind::Checklist { .. }) => ["+Item", "Toggle", "-Item", "Tidy"],
            Some(BlockKind::Sticky { .. }) => ["Color", "Tidy", "Front", "Dup"],
            Some(BlockKind::Table { .. }) => ["+Row", "+Col", "-Row", "NextC"],
            Some(BlockKind::Sketch { .. }) => ["Ink", "UndoSk", "Clear", "Demo"],
            Some(BlockKind::Code { .. }) => ["Lang", "Tidy", "Front", "Dup"],
            _ => ["Tidy", "Front", "Dup", "Del"],
        }
    }

    pub fn run_inspector_action(&mut self, slot: usize) {
        let Some(blk_idx) = self.selected_block else {
            self.set_status("Select a block first", true);
            return;
        };
        let kind_tag = match self.active_page().blocks.get(blk_idx).map(|b| &b.kind) {
            Some(BlockKind::Checklist { .. }) => 1,
            Some(BlockKind::Sticky { .. }) => 2,
            Some(BlockKind::Table { .. }) => 3,
            Some(BlockKind::Sketch { .. }) => 4,
            Some(BlockKind::Code { .. }) => 5,
            Some(BlockKind::Note { .. }) => 0,
            None => return,
        };
        match (kind_tag, slot) {
            // Checklist: +Item / Toggle / -Item / Tidy
            (1, 0) => {
                self.push_undo();
                if let Some(BlockKind::Checklist { items }) =
                    self.active_page_mut().blocks.get_mut(blk_idx).map(|b| &mut b.kind)
                {
                    if items.len() < MAX_CHECKLIST_ITEMS {
                        let n = items.len() + 1;
                        items.push(ChecklistItem::new(&format!("New task {n}"), false));
                        self.selected_checklist_item = items.len() - 1;
                    }
                }
                if let Some(blk) = self.active_page_mut().blocks.get_mut(blk_idx) {
                    if let BlockKind::Checklist { items } = &blk.kind {
                        blk.h = blk.h.max(60 + items.len() as i32 * 20);
                    }
                }
                self.set_status("Added checklist item", false);
            }
            (1, 1) => {
                let idx = self.selected_checklist_item;
                self.toggle_checklist_item(blk_idx, idx);
            }
            (1, 2) => {
                self.push_undo();
                let mut new_sel = self.selected_checklist_item;
                if let Some(BlockKind::Checklist { items }) =
                    self.active_page_mut().blocks.get_mut(blk_idx).map(|b| &mut b.kind)
                {
                    if items.len() > 1 {
                        let rm = new_sel.min(items.len() - 1);
                        items.remove(rm);
                        new_sel = rm.min(items.len() - 1);
                    }
                }
                self.selected_checklist_item = new_sel;
                self.set_status("Removed checklist item", false);
            }
            (1, 3) => self.auto_arrange_canvas(),

            // Sticky: Color / Tidy / Front / Dup
            (2, 0) => {
                self.push_undo();
                let mut label = "Yellow";
                if let Some(BlockKind::Sticky { color, .. }) =
                    self.active_page_mut().blocks.get_mut(blk_idx).map(|b| &mut b.kind)
                {
                    *color = color.next();
                    label = color.label();
                }
                self.set_status(format!("Sticky color -> {label}"), false);
            }
            (2, 1) => self.auto_arrange_canvas(),
            (2, 2) => self.bring_block_to_front(blk_idx),
            (2, 3) => self.duplicate_block(blk_idx),

            // Table: +Row / +Col / -Row / NextC
            (3, 0) => {
                self.push_undo();
                if let Some(blk) = self.active_page_mut().blocks.get_mut(blk_idx) {
                    if let BlockKind::Table { rows } = &mut blk.kind {
                        if rows.len() < MAX_TABLE_ROWS {
                            let cols = rows.first().map(|r| r.len()).unwrap_or(2).max(1);
                            rows.push(vec![String::from("-"); cols]);
                            blk.h = blk.h.max(52 + rows.len() as i32 * 22);
                        }
                    }
                }
                self.set_status("Added table row", false);
            }
            (3, 1) => {
                self.push_undo();
                if let Some(BlockKind::Table { rows }) =
                    self.active_page_mut().blocks.get_mut(blk_idx).map(|b| &mut b.kind)
                {
                    let cur_cols = rows.first().map(|r| r.len()).unwrap_or(0);
                    if cur_cols < MAX_TABLE_COLS {
                        for (ri, r) in rows.iter_mut().enumerate() {
                            r.push(if ri == 0 {
                                format!("Col {}", cur_cols + 1)
                            } else {
                                String::from("-")
                            });
                        }
                    }
                }
                self.set_status("Added table column", false);
            }
            (3, 2) => {
                self.push_undo();
                let mut new_row = self.selected_table_cell.0;
                if let Some(BlockKind::Table { rows }) =
                    self.active_page_mut().blocks.get_mut(blk_idx).map(|b| &mut b.kind)
                {
                    if rows.len() > 2 {
                        rows.pop();
                        new_row = new_row.min(rows.len() - 1);
                    }
                }
                self.selected_table_cell.0 = new_row;
                self.set_status("Removed table row", false);
            }
            (3, 3) => {
                if let Some(BlockKind::Table { rows }) =
                    self.active_page().blocks.get(blk_idx).map(|b| &b.kind)
                {
                    let rlen = rows.len().max(1);
                    let clen = rows.first().map(|r| r.len()).unwrap_or(1).max(1);
                    let (mut r, mut c) = self.selected_table_cell;
                    c += 1;
                    if c >= clen {
                        c = 0;
                        r = (r + 1) % rlen;
                    }
                    self.selected_table_cell = (r, c);
                    self.set_status(format!("Table cell R{}C{}", r + 1, c + 1), false);
                }
            }

            // Sketch: Ink / UndoSk / Clear / Demo
            (4, 0) => {
                self.sketch_ink_idx = (self.sketch_ink_idx + 1) % SKETCH_INKS.len();
                let (name, _) = SKETCH_INKS[self.sketch_ink_idx];
                self.set_status(format!("Sketch ink -> {name}"), false);
            }
            (4, 1) => {
                self.push_undo();
                if let Some(BlockKind::Sketch { strokes }) =
                    self.active_page_mut().blocks.get_mut(blk_idx).map(|b| &mut b.kind)
                {
                    strokes.pop();
                }
                self.set_status("Undid last ink stroke", false);
            }
            (4, 2) => {
                self.push_undo();
                if let Some(BlockKind::Sketch { strokes }) =
                    self.active_page_mut().blocks.get_mut(blk_idx).map(|b| &mut b.kind)
                {
                    strokes.clear();
                }
                self.set_status("Cleared sketch canvas", false);
            }
            (4, 3) => {
                self.push_undo();
                let (_, col) = SKETCH_INKS[self.sketch_ink_idx];
                if let Some(BlockKind::Sketch { strokes }) =
                    self.active_page_mut().blocks.get_mut(blk_idx).map(|b| &mut b.kind)
                {
                    if strokes.len() < MAX_SKETCH_STROKES {
                        strokes.push(SketchStroke {
                            color_xrgb: col,
                            points: vec![
                                (24, 58),
                                (74, 22),
                                (124, 58),
                                (74, 94),
                                (24, 58),
                            ],
                        });
                    }
                }
                self.set_status("Added vector shape stroke to sketch", false);
            }

            // Code: Lang / Tidy / Front / Dup
            (5, 0) => {
                self.push_undo();
                let mut next = "rust";
                if let Some(BlockKind::Code { language, .. }) =
                    self.active_page_mut().blocks.get_mut(blk_idx).map(|b| &mut b.kind)
                {
                    next = next_code_language(language);
                    *language = String::from(next);
                }
                self.set_status(format!("Code language -> {next}"), false);
            }
            (5, 1) => self.auto_arrange_canvas(),
            (5, 2) => self.bring_block_to_front(blk_idx),
            (5, 3) => self.duplicate_block(blk_idx),

            // Note: Tidy / Front / Dup / Del
            (_, 0) => self.auto_arrange_canvas(),
            (_, 1) => self.bring_block_to_front(blk_idx),
            (_, 2) => self.duplicate_block(blk_idx),
            _ => self.delete_selected_block(),
        }
    }

    pub fn auto_arrange_canvas(&mut self) {
        self.push_undo();
        let mut col_y = [14i32, 14i32];
        for blk in &mut self.active_page_mut().blocks {
            let col = if col_y[0] <= col_y[1] { 0 } else { 1 };
            blk.x = 16 + (col as i32) * 316;
            blk.y = col_y[col];
            blk.w = 300;
            col_y[col] += blk.h + 14;
        }
        self.scroll_x = 0;
        self.scroll_y = 0;
        self.set_status("Auto-arranged canvas cards in tidy 2-column grid", false);
    }

    pub fn bring_block_to_front(&mut self, blk_idx: usize) {
        let len = self.active_page().blocks.len();
        if blk_idx + 1 >= len {
            return;
        }
        self.push_undo();
        let blk = self.active_page_mut().blocks.remove(blk_idx);
        self.active_page_mut().blocks.push(blk);
        self.selected_block = Some(len - 1);
        self.set_status("Brought card to front", false);
    }

    pub fn duplicate_block(&mut self, blk_idx: usize) {
        if self.active_page().blocks.len() >= MAX_BLOCKS_PER_PAGE {
            self.set_status("Block limit reached", true);
            return;
        }
        let Some(mut cloned) = self.active_page().blocks.get(blk_idx).cloned() else {
            return;
        };
        self.push_undo();
        cloned.id = self.workspace.alloc_id();
        cloned.x += 20;
        cloned.y += 20;
        self.active_page_mut().blocks.push(cloned);
        self.selected_block = Some(self.active_page().blocks.len() - 1);
        self.set_status("Duplicated card", false);
    }

    // -----------------------------------------------------------------------
    // Active Block Text Editing (works with keyboard + semantic SetValue)
    // -----------------------------------------------------------------------

    pub fn active_block_title(&self) -> String {
        self.active_block()
            .map(|b| b.title.clone())
            .unwrap_or_default()
    }

    pub fn set_active_block_title(&mut self, title: &str) {
        if self.selected_block.is_none() {
            return;
        }
        self.push_undo();
        if let Some(blk) = self.active_block_mut() {
            blk.title = String::from(title);
        }
    }

    pub fn active_block_body_preview(&self) -> String {
        let Some(blk) = self.active_block() else {
            return String::new();
        };
        match &blk.kind {
            BlockKind::Note { body } | BlockKind::Sticky { body, .. } => body.clone(),
            BlockKind::Code { code, .. } => code.clone(),
            BlockKind::Checklist { items } => items
                .get(self.selected_checklist_item)
                .or_else(|| items.first())
                .map(|it| it.text.clone())
                .unwrap_or_default(),
            BlockKind::Table { rows } => {
                let (r, c) = self.selected_table_cell;
                rows.get(r)
                    .and_then(|row| row.get(c))
                    .cloned()
                    .unwrap_or_default()
            }
            BlockKind::Sketch { strokes } => format!("{} ink stroke(s)", strokes.len()),
        }
    }

    pub fn set_active_block_body(&mut self, text: &str) {
        let Some(blk_idx) = self.selected_block else {
            return;
        };
        self.push_undo();
        let item_idx = self.selected_checklist_item;
        let (tr, tc) = self.selected_table_cell;
        if let Some(blk) = self.active_page_mut().blocks.get_mut(blk_idx) {
            match &mut blk.kind {
                BlockKind::Note { body } | BlockKind::Sticky { body, .. } => {
                    *body = String::from(text);
                }
                BlockKind::Code { code, .. } => {
                    *code = String::from(text);
                }
                BlockKind::Checklist { items } => {
                    if let Some(it) = items.get_mut(item_idx) {
                        it.text = String::from(text);
                    }
                }
                BlockKind::Table { rows } => {
                    if let Some(cell) = rows.get_mut(tr).and_then(|r| r.get_mut(tc)) {
                        *cell = String::from(text);
                    }
                }
                BlockKind::Sketch { .. } => {}
            }
        }
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        match self.focus {
            FocusTarget::PathInput => {
                if self.workspace_path.len() < 160 {
                    self.workspace_path.push(ch);
                }
                true
            }
            FocusTarget::SearchInput => {
                if self.search_query.len() < 80 {
                    self.search_query.push(ch);
                    self.page_scroll = 0;
                }
                true
            }
            FocusTarget::HeaderTitleInput => {
                match self.rename_target {
                    RenameTarget::Notebook => {
                        if self.workspace.notebooks[self.nb_idx].name.len() < 48 {
                            self.workspace.notebooks[self.nb_idx].name.push(ch);
                            self.dirty = true;
                        }
                    }
                    RenameTarget::Section => {
                        if self.workspace.notebooks[self.nb_idx].sections[self.sec_idx]
                            .name
                            .len()
                            < 48
                        {
                            self.workspace.notebooks[self.nb_idx].sections[self.sec_idx]
                                .name
                                .push(ch);
                            self.dirty = true;
                        }
                    }
                    RenameTarget::Page => {
                        if self.active_page().title.len() < 64 {
                            self.active_page_mut().title.push(ch);
                            self.dirty = true;
                        }
                    }
                }
                true
            }
            FocusTarget::BlockTitleInput => {
                if let Some(blk) = self.active_block_mut() {
                    if blk.title.len() < 56 {
                        blk.title.push(ch);
                        self.dirty = true;
                        return true;
                    }
                }
                false
            }
            FocusTarget::BlockBodyInput | FocusTarget::CanvasBody => {
                let item_idx = self.selected_checklist_item;
                let (tr, tc) = self.selected_table_cell;
                if let Some(blk) = self.active_block_mut() {
                    match &mut blk.kind {
                        BlockKind::Note { body } | BlockKind::Sticky { body, .. } => {
                            if body.len() < 2048 {
                                body.push(ch);
                                self.dirty = true;
                                return true;
                            }
                        }
                        BlockKind::Code { code, .. } => {
                            if code.len() < 2048 {
                                code.push(ch);
                                self.dirty = true;
                                return true;
                            }
                        }
                        BlockKind::Checklist { items } => {
                            if let Some(it) = items.get_mut(item_idx) {
                                if it.text.len() < 120 {
                                    it.text.push(ch);
                                    self.dirty = true;
                                    return true;
                                }
                            }
                        }
                        BlockKind::Table { rows } => {
                            if let Some(cell) = rows.get_mut(tr).and_then(|r| r.get_mut(tc)) {
                                if cell.len() < 48 {
                                    cell.push(ch);
                                    self.dirty = true;
                                    return true;
                                }
                            }
                        }
                        BlockKind::Sketch { .. } => {}
                    }
                }
                false
            }
        }
    }

    pub fn backspace(&mut self) -> bool {
        match self.focus {
            FocusTarget::PathInput => pop_utf8_char(&mut self.workspace_path),
            FocusTarget::SearchInput => {
                let changed = pop_utf8_char(&mut self.search_query);
                if changed {
                    self.page_scroll = 0;
                }
                changed
            }
            FocusTarget::HeaderTitleInput => {
                let changed = match self.rename_target {
                    RenameTarget::Notebook => {
                        pop_utf8_char(&mut self.workspace.notebooks[self.nb_idx].name)
                    }
                    RenameTarget::Section => pop_utf8_char(
                        &mut self.workspace.notebooks[self.nb_idx].sections[self.sec_idx].name,
                    ),
                    RenameTarget::Page => pop_utf8_char(&mut self.active_page_mut().title),
                };
                if changed {
                    self.dirty = true;
                }
                changed
            }
            FocusTarget::BlockTitleInput => {
                let changed = self
                    .active_block_mut()
                    .map(|b| pop_utf8_char(&mut b.title))
                    .unwrap_or(false);
                if changed {
                    self.dirty = true;
                }
                changed
            }
            FocusTarget::BlockBodyInput | FocusTarget::CanvasBody => {
                let item_idx = self.selected_checklist_item;
                let (tr, tc) = self.selected_table_cell;
                let changed = if let Some(blk) = self.active_block_mut() {
                    match &mut blk.kind {
                        BlockKind::Note { body } | BlockKind::Sticky { body, .. } => {
                            pop_utf8_char(body)
                        }
                        BlockKind::Code { code, .. } => pop_utf8_char(code),
                        BlockKind::Checklist { items } => items
                            .get_mut(item_idx)
                            .map(|it| pop_utf8_char(&mut it.text))
                            .unwrap_or(false),
                        BlockKind::Table { rows } => rows
                            .get_mut(tr)
                            .and_then(|r| r.get_mut(tc))
                            .map(pop_utf8_char)
                            .unwrap_or(false),
                        BlockKind::Sketch { .. } => false,
                    }
                } else {
                    false
                };
                if changed {
                    self.dirty = true;
                }
                changed
            }
        }
    }

    pub fn insert_newline(&mut self) -> bool {
        match self.focus {
            FocusTarget::HeaderTitleInput => {
                self.rename_target = RenameTarget::Page;
                self.focus = FocusTarget::CanvasBody;
                self.set_status("Name updated", false);
                true
            }
            FocusTarget::BlockBodyInput | FocusTarget::CanvasBody => self.insert_char('\n'),
            _ => {
                self.focus = FocusTarget::CanvasBody;
                true
            }
        }
    }

    // -----------------------------------------------------------------------
    // Interactive Canvas Drag, Resize & Freehand Sketch Pointer Logic
    // -----------------------------------------------------------------------

    pub fn begin_sketch_stroke(&mut self, block_idx: usize, px: i32, py: i32) {
        let Some(card) = self.card_screen_rect(block_idx) else {
            return;
        };
        let pad = Self::sketch_pad_rect_for_card(card);
        if pad.width() <= 0 || pad.height() <= 0 {
            return;
        }
        let lx = (((px - pad.left) * 296) / pad.width()).clamp(0, 296) as i16;
        let ly = (((py - pad.top) * 116) / pad.height()).clamp(0, 116) as i16;
        let (_, ink) = SKETCH_INKS[self.sketch_ink_idx];
        self.push_undo();
        self.selected_block = Some(block_idx);
        if let Some(BlockKind::Sketch { strokes }) = self
            .active_page_mut()
            .blocks
            .get_mut(block_idx)
            .map(|b| &mut b.kind)
        {
            if strokes.len() < MAX_SKETCH_STROKES {
                strokes.push(SketchStroke {
                    color_xrgb: ink,
                    points: vec![(lx, ly)],
                });
            }
        }
        self.drag = Some(DragOp::DrawSketch { block_idx });
    }

    pub fn update_drag(&mut self, px: i32, py: i32) -> bool {
        let Some(mut op) = self.drag else {
            return false;
        };
        let mut changed = false;
        match &mut op {
            DragOp::MoveCard {
                block_idx,
                start_px,
                start_py,
                orig_x,
                orig_y,
                pushed_undo,
            } => {
                if self.view_mode == ViewMode::Canvas {
                    let nx = (*orig_x + (px - *start_px)).clamp(4, 1400);
                    let ny = (*orig_y + (py - *start_py)).clamp(4, 2000);
                    let bidx = *block_idx;
                    if let Some(cur) = self.active_page().blocks.get(bidx) {
                        if cur.x != nx || cur.y != ny {
                            if !*pushed_undo {
                                self.push_undo();
                                *pushed_undo = true;
                            }
                            if let Some(blk) = self.active_page_mut().blocks.get_mut(bidx) {
                                blk.x = nx;
                                blk.y = ny;
                                changed = true;
                            }
                        }
                    }
                }
            }
            DragOp::ResizeCard {
                block_idx,
                start_px,
                start_py,
                orig_w,
                orig_h,
                pushed_undo,
            } => {
                if self.view_mode == ViewMode::Canvas {
                    let nw = (*orig_w + (px - *start_px)).clamp(160, 620);
                    let nh = (*orig_h + (py - *start_py)).clamp(84, 420);
                    let bidx = *block_idx;
                    if let Some(cur) = self.active_page().blocks.get(bidx) {
                        if cur.w != nw || cur.h != nh {
                            if !*pushed_undo {
                                self.push_undo();
                                *pushed_undo = true;
                            }
                            if let Some(blk) = self.active_page_mut().blocks.get_mut(bidx) {
                                blk.w = nw;
                                blk.h = nh;
                                changed = true;
                            }
                        }
                    }
                }
            }
            DragOp::DrawSketch { block_idx } => {
                let bidx = *block_idx;
                if let Some(card) = self.card_screen_rect(bidx) {
                    let pad = Self::sketch_pad_rect_for_card(card);
                    if pad.width() > 0 && pad.height() > 0 {
                        let lx = (((px - pad.left) * 296) / pad.width()).clamp(0, 296) as i16;
                        let ly = (((py - pad.top) * 116) / pad.height()).clamp(0, 116) as i16;
                        if let Some(BlockKind::Sketch { strokes }) = self
                            .active_page_mut()
                            .blocks
                            .get_mut(bidx)
                            .map(|b| &mut b.kind)
                        {
                            if let Some(last) = strokes.last_mut() {
                                let should_add = match last.points.last() {
                                    Some(&(ox, oy)) => {
                                        (ox - lx).abs() + (oy - ly).abs() >= 3
                                    }
                                    None => true,
                                };
                                if should_add && last.points.len() < MAX_SKETCH_POINTS {
                                    last.points.push((lx, ly));
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
        }
        self.drag = Some(op);
        changed
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    // -----------------------------------------------------------------------
    // Hit Testing
    // -----------------------------------------------------------------------

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        for btn in Ribbon1Btn::ALL {
            if Layout::ribbon1_btn(btn).contains_point(x, y) {
                return Some(HitTarget::Ribbon1(btn));
            }
        }
        if Layout::path_input_rect().contains_point(x, y) {
            return Some(HitTarget::PathInput);
        }

        for btn in Ribbon2Btn::ALL {
            if Layout::ribbon2_btn(btn).contains_point(x, y) {
                return Some(HitTarget::Ribbon2(btn));
            }
        }
        if Layout::search_input_rect().contains_point(x, y) {
            return Some(HitTarget::SearchInput);
        }
        for ti in 0..5 {
            if Layout::tag_filter_rect(ti).contains_point(x, y) {
                return Some(HitTarget::TagFilter(ti));
            }
        }

        for crud in SidebarCrud::ALL {
            if Layout::sidebar_crud_rect(crud).contains_point(x, y) {
                return Some(HitTarget::SidebarCrud(crud));
            }
        }
        let nb_vis = self
            .workspace
            .notebooks
            .len()
            .saturating_sub(self.nb_scroll)
            .min(MAX_VIS_NOTEBOOKS);
        for slot in 0..nb_vis {
            if Layout::notebook_row_rect(slot).contains_point(x, y) {
                return Some(HitTarget::NotebookRow(self.nb_scroll + slot));
            }
        }
        let sec_vis = self
            .active_notebook()
            .sections
            .len()
            .saturating_sub(self.sec_scroll)
            .min(MAX_VIS_SECTIONS);
        for slot in 0..sec_vis {
            if Layout::section_row_rect(slot).contains_point(x, y) {
                return Some(HitTarget::SectionRow(self.sec_scroll + slot));
            }
        }
        let filtered = self.filtered_pages();
        let p_vis = filtered
            .len()
            .saturating_sub(self.page_scroll)
            .min(MAX_VIS_PAGES);
        for slot in 0..p_vis {
            if Layout::page_row_rect(slot).contains_point(x, y) {
                return Some(HitTarget::PageRow(self.page_scroll + slot));
            }
        }

        if Layout::header_title_input_rect().contains_point(x, y) {
            return Some(HitTarget::HeaderTitleInput);
        }
        for ti in 0..BUILTIN_TAGS.len() {
            if Layout::page_tag_toggle_rect(ti).contains_point(x, y) {
                return Some(HitTarget::PageTagToggle(ti));
            }
        }

        if Layout::block_title_input_rect().contains_point(x, y) {
            return Some(HitTarget::BlockTitleInput);
        }
        if Layout::block_body_input_rect().contains_point(x, y) {
            return Some(HitTarget::BlockBodyInput);
        }
        for ai in 0..4 {
            if Layout::inspector_action_rect(ai).contains_point(x, y) {
                return Some(HitTarget::InspectorAction(ai));
            }
        }

        if Layout::scrollbar_rect().contains_point(x, y) {
            return Some(HitTarget::Scrollbar);
        }

        let vp = Layout::viewport_rect();
        if vp.contains_point(x, y) {
            // Check blocks top-down (last drawn = highest z-order)
            let page = self.active_page();
            for bi in (0..page.blocks.len()).rev() {
                let Some(card) = self.card_screen_rect(bi) else {
                    continue;
                };
                if !card.contains_point(x, y) {
                    continue;
                }
                if self.view_mode == ViewMode::Canvas {
                    let grip = Rect::new(card.right - 14, card.bottom - 14, card.right, card.bottom);
                    if grip.contains_point(x, y) {
                        return Some(HitTarget::BlockResize(bi));
                    }
                    let hdr = Rect::new(card.left, card.top, card.right, card.top + CARD_HDR_H);
                    if hdr.contains_point(x, y) {
                        return Some(HitTarget::BlockDrag(bi));
                    }
                }
                match &page.blocks[bi].kind {
                    BlockKind::Checklist { items } => {
                        for (ii, _) in items.iter().enumerate() {
                            let ir = Self::checklist_item_rect_for_card(card, ii);
                            if ir.bottom <= card.bottom && ir.contains_point(x, y) {
                                return Some(HitTarget::ChecklistRow(bi, ii));
                            }
                        }
                    }
                    BlockKind::Sketch { .. } => {
                        if Self::sketch_pad_rect_for_card(card).contains_point(x, y) {
                            return Some(HitTarget::SketchPad(bi));
                        }
                    }
                    BlockKind::Table { rows } => {
                        let cols = rows.first().map(|r| r.len()).unwrap_or(1).max(1) as i32;
                        let body = Rect::new(
                            card.left + 8,
                            card.top + CARD_HDR_H + 6,
                            card.right - 8,
                            card.bottom - 8,
                        );
                        if body.contains_point(x, y) {
                            let r = ((y - body.top) / 22).max(0) as usize;
                            let cw = (body.width() / cols).max(1);
                            let c = ((x - body.left) / cw).max(0) as usize;
                            if r < rows.len() && c < rows[r].len() {
                                return Some(HitTarget::TableCell(bi, r, c));
                            }
                        }
                    }
                    _ => {}
                }
                return Some(HitTarget::BlockBody(bi));
            }
            return Some(HitTarget::CanvasEmpty);
        }

        None
    }

    // -----------------------------------------------------------------------
    // FsBackend Local Persistence & Real Open-Format Import / Export
    // -----------------------------------------------------------------------

    pub fn save_workspace<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        let path = if self.workspace_path.trim().is_empty() {
            String::from(DEFAULT_WORKSPACE_PATH)
        } else {
            self.workspace_path.clone()
        };
        let json = serialize_workspace_json(&self.workspace);
        match fs.write_file(&path, json.as_bytes()) {
            Ok(()) => {
                self.dirty = false;
                self.set_status(format!("Saved workspace ({} B) -> {path}", json.len()), false);
                true
            }
            Err(e) => {
                self.set_status(format!("Save failed: {e}"), true);
                false
            }
        }
    }

    pub fn load_workspace<F: FsBackend>(&mut self, fs: &F) -> bool {
        let path = if self.workspace_path.trim().is_empty() {
            String::from(DEFAULT_WORKSPACE_PATH)
        } else {
            self.workspace_path.clone()
        };
        let bytes = match fs.read_file(&path, MAX_FILE_BYTES) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(format!("Load failed: {e}"), true);
                return false;
            }
        };
        let Ok(text) = core::str::from_utf8(&bytes) else {
            self.set_status("Load failed: invalid UTF-8", true);
            return false;
        };
        match parse_workspace_json(text) {
            Ok(ws) => {
                self.push_undo();
                self.workspace = ws;
                self.nb_idx = 0;
                self.sec_idx = 0;
                self.page_idx = 0;
                self.selected_block = Some(0);
                self.clamp_indices();
                self.dirty = false;
                self.set_status(
                    format!(
                        "Loaded {} notebook(s), {} page(s) from {path}",
                        self.workspace.notebooks.len(),
                        self.workspace.total_pages()
                    ),
                    false,
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Parse JSON failed: {e}"), true);
                false
            }
        }
    }

    fn export_base_dir(&self) -> String {
        if let Some(dir) = studio_io::parent_dir(&self.workspace_path) {
            if !dir.is_empty() && dir != "/" {
                return dir;
            }
        }
        String::from(DEFAULT_EXPORT_DIR)
    }

    pub fn export_markdown_file<F: FsBackend>(&mut self, fs: &mut F) -> Option<String> {
        let dir = self.export_base_dir();
        let out_path = format!("{dir}/page.md");
        let nb_name = self.active_notebook().name.clone();
        let sec_name = self.active_section().name.clone();
        let md = export_page_markdown(self.active_page(), &nb_name, &sec_name);
        match fs.write_file(&out_path, md.as_bytes()) {
            Ok(()) => {
                self.set_status(format!("Exported Markdown ({} B) -> {out_path}", md.len()), false);
                Some(out_path)
            }
            Err(e) => {
                self.set_status(format!("Export MD failed: {e}"), true);
                None
            }
        }
    }

    pub fn export_html_file<F: FsBackend>(&mut self, fs: &mut F) -> Option<String> {
        let dir = self.export_base_dir();
        let out_path = format!("{dir}/page.html");
        let nb_name = self.active_notebook().name.clone();
        let sec_name = self.active_section().name.clone();
        let accent = self.active_section().color.xrgb();
        let html = export_page_html(self.active_page(), &nb_name, &sec_name, accent);
        match fs.write_file(&out_path, html.as_bytes()) {
            Ok(()) => {
                self.set_status(format!("Exported HTML ({} B) -> {out_path}", html.len()), false);
                Some(out_path)
            }
            Err(e) => {
                self.set_status(format!("Export HTML failed: {e}"), true);
                None
            }
        }
    }

    pub fn export_pdf_file<F: FsBackend>(&mut self, fs: &mut F) -> Option<String> {
        let dir = self.export_base_dir();
        let out_path = format!("{dir}/notebook.pdf");
        let pdf = export_notebook_pdf(self.active_notebook());
        match fs.write_file(&out_path, &pdf) {
            Ok(()) => {
                self.set_status(format!("Exported PDF 1.4 ({} B) -> {out_path}", pdf.len()), false);
                Some(out_path)
            }
            Err(e) => {
                self.set_status(format!("Export PDF failed: {e}"), true);
                None
            }
        }
    }

    pub fn import_markdown_or_text<F: FsBackend>(&mut self, fs: &F, path_override: Option<&str>) -> bool {
        let path = match path_override {
            Some(p) if !p.trim().is_empty() => String::from(p),
            _ => {
                if self.workspace_path.ends_with(".md") || self.workspace_path.ends_with(".txt") {
                    self.workspace_path.clone()
                } else {
                    format!("{}/page.md", self.export_base_dir())
                }
            }
        };
        let bytes = match fs.read_file(&path, MAX_FILE_BYTES) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(format!("Import failed ({path}): {e}"), true);
                return false;
            }
        };
        let Ok(text) = core::str::from_utf8(&bytes) else {
            self.set_status("Import failed: non-UTF8 text", true);
            return false;
        };
        let fallback_title = path
            .rsplit('/')
            .next()
            .unwrap_or("Imported Note")
            .trim_end_matches(".md")
            .trim_end_matches(".txt");
        self.push_undo();
        let page = import_markdown_as_page(&mut self.workspace, fallback_title, text);
        let ptitle = page.title.clone();
        let nblks = page.blocks.len();
        self.workspace.notebooks[self.nb_idx].sections[self.sec_idx]
            .pages
            .push(page);
        self.page_idx = self.workspace.notebooks[self.nb_idx].sections[self.sec_idx]
            .pages
            .len()
            - 1;
        self.selected_block = Some(0);
        self.clear_search_and_filter();
        self.set_status(format!("Imported '{ptitle}' ({nblks} card(s)) from {path}"), false);
        true
    }
}
