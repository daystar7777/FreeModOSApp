//! Core BookRead application state, reading themes, word-wrapping layout engine,
//! bookmarks, search, persistence serialization, and hit-testing.
//! Pure `no_std + alloc` (zero float) so it runs identically on host `cargo test`
//! and FreeModOS `x86_64-unknown-none`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Rect};

use crate::epub::{BlockKind, Book, BookFormat};
use crate::library;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
pub const WIN_X: i32 = 90;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

pub const FONT_SIZES: [u16; 4] = [12, 14, 16, 20];
pub const DEFAULT_FONT_IDX: usize = 1; // 14px

pub const CHAPTER_ROW_H: i32 = 38;
pub const BOOKMARK_ROW_H: i32 = 58;
pub const LIBRARY_BOOK_ROW_H: i32 = 52;
pub const LIBRARY_FILE_ROW_H: i32 = 42;
pub const LIBRARY_SECTION_H: i32 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadingTheme {
    Dark,
    Sepia,
    Light,
}

impl ReadingTheme {
    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Sepia => "Sepia",
            Self::Light => "Light",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Sepia => "sepia",
            Self::Light => "light",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim() {
            "sepia" => Self::Sepia,
            "light" => Self::Light,
            _ => Self::Dark,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Sepia,
            Self::Sepia => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            Self::Dark => ThemePalette {
                chrome_bg: Color::rgb(19, 25, 38),
                sidebar_bg: Color::rgb(23, 31, 48),
                sidebar_card: Color::rgb(30, 40, 61),
                page_surround: Color::rgb(15, 21, 33),
                page_bg: Color::rgb(24, 33, 50),
                page_border: Color::rgb(44, 59, 87),
                ink: Color::rgb(230, 237, 247),
                heading: Color::rgb(248, 250, 252),
                muted: Color::rgb(148, 166, 194),
                accent: Color::rgb(245, 158, 11),
                accent_soft: Color::rgb(58, 44, 20),
                accent_text: Color::rgb(253, 230, 138),
                quote_bg: Color::rgb(30, 41, 64),
                code_bg: Color::rgb(14, 20, 32),
                line: Color::rgb(42, 55, 80),
                btn_bg: Color::rgb(34, 46, 69),
                btn_hover: Color::rgb(44, 59, 88),
                btn_active: Color::rgb(146, 64, 14),
                btn_active_text: Color::rgb(254, 243, 199),
                ribbon: Color::rgb(245, 158, 11),
                match_bg: Color::rgb(92, 65, 16),
                status_bg: Color::rgb(17, 23, 36),
                input_bg: Color::rgb(13, 19, 31),
                danger: Color::rgb(248, 113, 113),
            },
            Self::Sepia => ThemePalette {
                chrome_bg: Color::rgb(229, 216, 193),
                sidebar_bg: Color::rgb(236, 225, 205),
                sidebar_card: Color::rgb(244, 236, 220),
                page_surround: Color::rgb(223, 209, 184),
                page_bg: Color::rgb(248, 242, 228),
                page_border: Color::rgb(206, 190, 162),
                ink: Color::rgb(59, 46, 34),
                heading: Color::rgb(35, 25, 17),
                muted: Color::rgb(122, 103, 82),
                accent: Color::rgb(180, 83, 9),
                accent_soft: Color::rgb(238, 217, 183),
                accent_text: Color::rgb(120, 53, 15),
                quote_bg: Color::rgb(239, 229, 209),
                code_bg: Color::rgb(235, 224, 202),
                line: Color::rgb(208, 192, 164),
                btn_bg: Color::rgb(233, 220, 198),
                btn_hover: Color::rgb(221, 204, 175),
                btn_active: Color::rgb(146, 64, 14),
                btn_active_text: Color::rgb(255, 251, 235),
                ribbon: Color::rgb(194, 65, 12),
                match_bg: Color::rgb(253, 230, 138),
                status_bg: Color::rgb(225, 211, 186),
                input_bg: Color::rgb(250, 245, 234),
                danger: Color::rgb(185, 28, 28),
            },
            Self::Light => ThemePalette {
                chrome_bg: Color::rgb(238, 242, 247),
                sidebar_bg: Color::rgb(244, 247, 251),
                sidebar_card: Color::rgb(255, 255, 255),
                page_surround: Color::rgb(229, 235, 243),
                page_bg: Color::rgb(255, 255, 255),
                page_border: Color::rgb(203, 213, 225),
                ink: Color::rgb(30, 41, 59),
                heading: Color::rgb(15, 23, 42),
                muted: Color::rgb(100, 116, 139),
                accent: Color::rgb(3, 105, 161),
                accent_soft: Color::rgb(224, 242, 254),
                accent_text: Color::rgb(12, 74, 110),
                quote_bg: Color::rgb(241, 245, 249),
                code_bg: Color::rgb(241, 245, 249),
                line: Color::rgb(203, 213, 225),
                btn_bg: Color::rgb(226, 232, 240),
                btn_hover: Color::rgb(203, 213, 225),
                btn_active: Color::rgb(3, 105, 161),
                btn_active_text: Color::rgb(255, 255, 255),
                ribbon: Color::rgb(220, 38, 38),
                match_bg: Color::rgb(254, 240, 138),
                status_bg: Color::rgb(230, 236, 244),
                input_bg: Color::rgb(255, 255, 255),
                danger: Color::rgb(220, 38, 38),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub chrome_bg: Color,
    pub sidebar_bg: Color,
    pub sidebar_card: Color,
    pub page_surround: Color,
    pub page_bg: Color,
    pub page_border: Color,
    pub ink: Color,
    pub heading: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub accent_text: Color,
    pub quote_bg: Color,
    pub code_bg: Color,
    pub line: Color,
    pub btn_bg: Color,
    pub btn_hover: Color,
    pub btn_active: Color,
    pub btn_active_text: Color,
    pub ribbon: Color,
    pub match_bg: Color,
    pub status_bg: Color,
    pub input_bg: Color,
    pub danger: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Chapters,
    Bookmarks,
    Library,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusZone {
    ReadingPane,
    SearchBox,
    SidebarList,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingOsAction {
    PickFile,
    ScanLocalFiles,
    OpenLocalFile(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub id: u32,
    pub book_id: String,
    pub book_title: String,
    pub chapter_idx: usize,
    pub chapter_title: String,
    pub scroll_y: i32,
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedPosition {
    pub book_id: String,
    pub chapter_idx: usize,
    pub scroll_y: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalFileEntry {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub format: BookFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub chapter_idx: usize,
    pub block_idx: usize,
    pub snippet: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStyle {
    ChapterKicker,
    ChapterTitle,
    ChapterRule,
    Heading2,
    Heading3,
    Paragraph,
    Quote,
    BulletFirst,
    BulletCont,
    Code,
    Rule,
    Spacer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedLine {
    pub y: i32,
    pub height: i32,
    pub style: LineStyle,
    pub text: String,
    pub block_idx: Option<usize>,
}

/// Deterministic layout rectangles shared by painting and hit-testing.
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub toolbar: Rect,
    pub btn_toc: Rect,
    pub tab_chapters: Rect,
    pub tab_bookmarks: Rect,
    pub tab_library: Rect,
    pub btn_theme_light: Rect,
    pub btn_theme_sepia: Rect,
    pub btn_theme_dark: Rect,
    pub btn_font_down: Rect,
    pub font_badge: Rect,
    pub btn_font_up: Rect,
    pub btn_bookmark: Rect,
    pub btn_open: Rect,

    pub sidebar: Rect,
    pub book_card: Rect,
    pub search_box: Rect,
    pub search_prev: Rect,
    pub search_next: Rect,
    pub chapter_list: Rect,

    pub bm_add_btn: Rect,
    pub bm_list: Rect,

    pub lib_pick_btn: Rect,
    pub lib_scan_btn: Rect,
    pub lib_list: Rect,

    pub reading_pane: Rect,
    pub page_card: Rect,
    pub page_text: Rect,
    pub scrollbar: Rect,
    pub btn_prev_ch: Rect,
    pub btn_prev_pg: Rect,
    pub btn_next_pg: Rect,
    pub btn_next_ch: Rect,

    pub progress_bar: Rect,
    pub status_bar: Rect,
}

impl Layout {
    pub fn compute(sidebar_open: bool) -> Self {
        let w = WIN_W as i32;
        let h = WIN_H as i32;
        let toolbar = Rect::new(1, TITLEBAR_H, w - 1, TITLEBAR_H + 40);
        let ty = TITLEBAR_H + 6;
        let th = 28;

        let sidebar = if sidebar_open {
            Rect::new(1, toolbar.bottom, 232, h - 32)
        } else {
            Rect::EMPTY
        };

        let pane_left = if sidebar_open { sidebar.right } else { 1 };
        let reading_pane = Rect::new(pane_left, toolbar.bottom, w - 1, h - 32);

        let page_card = if sidebar_open {
            Rect::new(pane_left + 12, toolbar.bottom + 10, w - 20, reading_pane.bottom - 42)
        } else {
            Rect::new(60, toolbar.bottom + 10, w - 60, reading_pane.bottom - 42)
        };
        let page_text = Rect::new(
            page_card.left + 26,
            page_card.top + 14,
            page_card.right - 26,
            page_card.bottom - 12,
        );
        let scrollbar = Rect::new(w - 14, page_card.top + 2, w - 6, page_card.bottom - 2);

        let nav_y = page_card.bottom + 6;
        let nav_h = 28;

        Self {
            toolbar,
            btn_toc: Rect::from_xywh(10, ty, 46, th),
            tab_chapters: Rect::from_xywh(64, ty, 80, th),
            tab_bookmarks: Rect::from_xywh(148, ty, 88, th),
            tab_library: Rect::from_xywh(240, ty, 70, th),
            btn_theme_light: Rect::from_xywh(330, ty, 60, th),
            btn_theme_sepia: Rect::from_xywh(394, ty, 62, th),
            btn_theme_dark: Rect::from_xywh(460, ty, 58, th),
            btn_font_down: Rect::from_xywh(530, ty, 32, th),
            font_badge: Rect::from_xywh(564, ty, 42, th),
            btn_font_up: Rect::from_xywh(608, ty, 32, th),
            btn_bookmark: Rect::from_xywh(650, ty, 84, th),
            btn_open: Rect::from_xywh(742, ty, 66, th),

            sidebar,
            book_card: Rect::new(10, toolbar.bottom + 8, 222, toolbar.bottom + 86),
            search_box: Rect::new(10, toolbar.bottom + 94, 174, toolbar.bottom + 122),
            search_prev: Rect::new(178, toolbar.bottom + 94, 199, toolbar.bottom + 122),
            search_next: Rect::new(201, toolbar.bottom + 94, 222, toolbar.bottom + 122),
            chapter_list: Rect::new(8, toolbar.bottom + 130, 224, reading_pane.bottom - 6),

            bm_add_btn: Rect::new(10, toolbar.bottom + 8, 222, toolbar.bottom + 38),
            bm_list: Rect::new(8, toolbar.bottom + 46, 224, reading_pane.bottom - 6),

            lib_pick_btn: Rect::new(10, toolbar.bottom + 8, 122, toolbar.bottom + 36),
            lib_scan_btn: Rect::new(128, toolbar.bottom + 8, 222, toolbar.bottom + 36),
            lib_list: Rect::new(8, toolbar.bottom + 44, 224, reading_pane.bottom - 6),

            reading_pane,
            page_card,
            page_text,
            scrollbar,
            btn_prev_ch: Rect::from_xywh(page_card.left, nav_y, 114, nav_h),
            btn_prev_pg: Rect::from_xywh(page_card.left + 122, nav_y, 32, nav_h),
            btn_next_pg: Rect::from_xywh(page_card.right - 154, nav_y, 32, nav_h),
            btn_next_ch: Rect::from_xywh(page_card.right - 114, nav_y, 114, nav_h),

            progress_bar: Rect::new(1, h - 32, w - 1, h - 29),
            status_bar: Rect::new(1, h - 29, w - 1, h - 1),
        }
    }

    pub fn page_nav_mid(&self) -> Rect {
        Rect::new(
            self.btn_prev_pg.right + 6,
            self.btn_prev_ch.top,
            self.btn_next_pg.left - 6,
            self.btn_prev_ch.bottom,
        )
    }

    pub fn app_control_rect(&self) -> Rect {
        Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H)
    }

    pub fn status_left(&self) -> Rect {
        Rect::new(
            self.status_bar.left + 12,
            self.status_bar.top,
            280,
            self.status_bar.bottom,
        )
    }

    pub fn status_mid(&self) -> Rect {
        Rect::new(286, self.status_bar.top, 560, self.status_bar.bottom)
    }

    #[cfg_attr(not(target_os = "none"), allow(dead_code))]
    pub fn status_right(&self) -> Rect {
        Rect::new(
            564,
            self.status_bar.top,
            self.status_bar.right - 8,
            self.status_bar.bottom,
        )
    }

    pub fn chapter_row_rect(&self, idx: usize, sidebar_scroll: i32) -> Rect {
        let row_y = self.chapter_list.top + (idx as i32) * CHAPTER_ROW_H - sidebar_scroll;
        Rect::new(
            self.chapter_list.left + 2,
            row_y + 2,
            self.chapter_list.right - 2,
            row_y + CHAPTER_ROW_H - 2,
        )
    }

    pub fn bookmark_row_rect(&self, idx: usize, sidebar_scroll: i32) -> Rect {
        let row_y = self.bm_list.top + (idx as i32) * BOOKMARK_ROW_H - sidebar_scroll;
        Rect::new(
            self.bm_list.left + 2,
            row_y + 2,
            self.bm_list.right - 2,
            row_y + BOOKMARK_ROW_H - 3,
        )
    }

    pub fn bookmark_delete_rect(&self, idx: usize, sidebar_scroll: i32) -> Rect {
        let row = self.bookmark_row_rect(idx, sidebar_scroll);
        Rect::new(row.right - 24, row.top + 5, row.right - 4, row.top + 25)
    }

    pub fn library_book_row_rect(&self, idx: usize, sidebar_scroll: i32) -> Rect {
        let y = self.lib_list.top - sidebar_scroll
            + LIBRARY_SECTION_H
            + (idx as i32) * LIBRARY_BOOK_ROW_H;
        Rect::new(
            self.lib_list.left + 2,
            y + 2,
            self.lib_list.right - 2,
            y + LIBRARY_BOOK_ROW_H - 2,
        )
    }

    pub fn library_file_row_rect(
        &self,
        book_count: usize,
        file_idx: usize,
        sidebar_scroll: i32,
    ) -> Rect {
        let y = self.lib_list.top - sidebar_scroll
            + LIBRARY_SECTION_H
            + (book_count as i32) * LIBRARY_BOOK_ROW_H
            + 8
            + LIBRARY_SECTION_H
            + (file_idx as i32) * LIBRARY_FILE_ROW_H;
        Rect::new(
            self.lib_list.left + 2,
            y + 2,
            self.lib_list.right - 2,
            y + LIBRARY_FILE_ROW_H - 2,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    ToggleSidebar,
    Tab(SidebarTab),
    Theme(ReadingTheme),
    FontDown,
    FontUp,
    ToggleBookmark,
    OpenLibrary,
    SearchBox,
    SearchPrev,
    SearchNext,
    ChapterRow(usize),
    AddBookmarkBtn,
    BookmarkJump(usize),
    BookmarkDelete(usize),
    PickFileBtn,
    RescanBtn,
    LibraryBook(usize),
    LibraryLocalFile(usize),
    PrevChapter,
    NextChapter,
    PrevPage,
    NextPage,
    Scrollbar(i32),
    ReadingCanvas,
}

#[derive(Debug, Clone)]
pub struct ReaderState {
    pub books: Vec<Book>,
    pub local_files: Vec<LocalFileEntry>,
    pub active_book: usize,
    pub chapter_idx: usize,
    pub scroll_y: i32,
    pub content_height: i32,
    pub lines: Vec<RenderedLine>,
    pub layout_dirty: bool,

    pub theme: ReadingTheme,
    pub font_idx: usize,
    pub sidebar_open: bool,
    pub sidebar_tab: SidebarTab,
    pub sidebar_scroll: i32,

    pub bookmarks: Vec<Bookmark>,
    pub next_bookmark_id: u32,
    pub positions: Vec<SavedPosition>,

    pub search_query: String,
    pub focus: FocusZone,
    pub sidebar_cursor: usize,
    pub search_hits: Vec<SearchHit>,
    pub search_cursor: usize,
    pub highlight_block: Option<usize>,

    pub status_msg: String,
    pub dirty_persist: bool,
    pub pending_os_action: Option<PendingOsAction>,
    pub sem_log: SemanticLogger,
}

impl ReaderState {
    pub fn new() -> Self {
        let books = library::starter_books();
        let mut sem_log = SemanticLogger::new("bookread");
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
            "bookread",
            "4 starter books loaded",
        );
        let mut st = Self {
            books,
            local_files: Vec::new(),
            active_book: 0,
            chapter_idx: 0,
            scroll_y: 0,
            content_height: 0,
            lines: Vec::new(),
            layout_dirty: true,
            theme: ReadingTheme::Dark,
            font_idx: DEFAULT_FONT_IDX,
            sidebar_open: true,
            sidebar_tab: SidebarTab::Chapters,
            sidebar_scroll: 0,
            bookmarks: Vec::new(),
            next_bookmark_id: 1,
            positions: Vec::new(),
            search_query: String::new(),
            focus: FocusZone::ReadingPane,
            sidebar_cursor: 0,
            search_hits: Vec::new(),
            search_cursor: 0,
            highlight_block: None,
            status_msg: String::from("Ready — 4 starter books loaded"),
            dirty_persist: false,
            pending_os_action: None,
            sem_log,
        };
        st.seed_default_bookmarks();
        st
    }

    pub fn search_focused(&self) -> bool {
        self.sidebar_open
            && self.sidebar_tab == SidebarTab::Chapters
            && self.focus == FocusZone::SearchBox
    }

    pub fn can_page_up(&self) -> bool {
        self.scroll_y > 0 || self.chapter_idx > 0
    }

    pub fn can_page_down(&self) -> bool {
        self.scroll_y < self.max_scroll()
            || self.chapter_idx + 1 < self.current_book().chapters.len()
    }

    pub fn sidebar_item_count(&self) -> usize {
        match self.sidebar_tab {
            SidebarTab::Chapters => self.current_book().chapters.len(),
            SidebarTab::Bookmarks => self.bookmarks.len(),
            SidebarTab::Library => self.books.len() + self.local_files.len(),
        }
    }

    pub fn clamp_sidebar_cursor(&mut self) {
        let n = self.sidebar_item_count();
        if n == 0 {
            self.sidebar_cursor = 0;
        } else if self.sidebar_cursor >= n {
            self.sidebar_cursor = n - 1;
        }
    }

    pub fn ensure_sidebar_cursor_visible(&mut self) {
        let l = self.layout();
        let (row, clip) = match self.sidebar_tab {
            SidebarTab::Chapters => (
                l.chapter_row_rect(self.sidebar_cursor, self.sidebar_scroll),
                l.chapter_list,
            ),
            SidebarTab::Bookmarks => (
                l.bookmark_row_rect(self.sidebar_cursor, self.sidebar_scroll),
                l.bm_list,
            ),
            SidebarTab::Library => {
                let r = if self.sidebar_cursor < self.books.len() {
                    l.library_book_row_rect(self.sidebar_cursor, self.sidebar_scroll)
                } else {
                    l.library_file_row_rect(
                        self.books.len(),
                        self.sidebar_cursor - self.books.len(),
                        self.sidebar_scroll,
                    )
                };
                (r, l.lib_list)
            }
        };
        if row.top < clip.top {
            self.scroll_sidebar_by(row.top - clip.top - 4);
        } else if row.bottom > clip.bottom {
            self.scroll_sidebar_by(row.bottom - clip.bottom + 4);
        }
    }

    pub fn move_sidebar_cursor(&mut self, delta: i32) {
        let n = self.sidebar_item_count();
        if n == 0 {
            self.sidebar_cursor = 0;
            return;
        }
        let next = (self.sidebar_cursor as i32 + delta).clamp(0, (n - 1) as i32) as usize;
        self.sidebar_cursor = next;
        self.ensure_sidebar_cursor_visible();
        match self.sidebar_tab {
            SidebarTab::Chapters => {
                if let Some(ch) = self.current_book().chapters.get(next) {
                    self.status_msg = format!("Selected Ch {}: {}", next + 1, ch.title);
                }
            }
            SidebarTab::Bookmarks => {
                if let Some(bm) = self.bookmarks.get(next) {
                    self.status_msg = format!("Selected bookmark: {}", bm.chapter_title);
                }
            }
            SidebarTab::Library => {
                if let Some(book) = self.books.get(next) {
                    self.status_msg = format!("Selected book: {}", book.title);
                } else if let Some(f) = self.local_files.get(next.saturating_sub(self.books.len())) {
                    self.status_msg = format!("Selected file: {}", f.name);
                }
            }
        }
    }

    pub fn activate_sidebar_cursor(&mut self) {
        self.clamp_sidebar_cursor();
        let idx = self.sidebar_cursor;
        match self.sidebar_tab {
            SidebarTab::Chapters => {
                if idx < self.current_book().chapters.len() {
                    self.select_chapter(idx);
                    self.focus = FocusZone::ReadingPane;
                }
            }
            SidebarTab::Bookmarks => {
                if idx < self.bookmarks.len() {
                    self.jump_to_bookmark(idx);
                    self.focus = FocusZone::ReadingPane;
                }
            }
            SidebarTab::Library => {
                if idx < self.books.len() {
                    self.open_book_index(idx);
                    self.set_tab(SidebarTab::Chapters);
                    self.focus = FocusZone::ReadingPane;
                } else {
                    let fidx = idx - self.books.len();
                    if let Some(f) = self.local_files.get(fidx) {
                        let path = f.path.clone();
                        let name = f.name.clone();
                        self.pending_os_action = Some(PendingOsAction::OpenLocalFile(path));
                        self.status_msg = format!("Opening {name}...");
                        self.focus = FocusZone::ReadingPane;
                    }
                }
            }
        }
    }

    pub fn cycle_focus(&mut self, reverse: bool) {
        if !self.sidebar_open {
            self.sidebar_open = true;
            self.layout_dirty = true;
            self.focus = FocusZone::SidebarList;
            self.clamp_sidebar_cursor();
            self.status_msg = String::from("Focus: Sidebar list (Up/Down + Enter)");
            return;
        }
        let next = match (self.focus, self.sidebar_tab, reverse) {
            (FocusZone::ReadingPane, SidebarTab::Chapters, false) => FocusZone::SearchBox,
            (FocusZone::ReadingPane, _, false) => FocusZone::SidebarList,
            (FocusZone::SearchBox, _, false) => FocusZone::SidebarList,
            (FocusZone::SidebarList, _, false) => FocusZone::ReadingPane,

            (FocusZone::ReadingPane, _, true) => FocusZone::SidebarList,
            (FocusZone::SidebarList, SidebarTab::Chapters, true) => FocusZone::SearchBox,
            (FocusZone::SidebarList, _, true) => FocusZone::ReadingPane,
            (FocusZone::SearchBox, _, true) => FocusZone::ReadingPane,
        };
        self.focus = next;
        if next == FocusZone::SidebarList {
            self.clamp_sidebar_cursor();
        }
        self.status_msg = match next {
            FocusZone::ReadingPane => String::from("Focus: Reading pane"),
            FocusZone::SearchBox => String::from("Focus: Search in book"),
            FocusZone::SidebarList => String::from("Focus: Sidebar list (Up/Down + Enter)"),
        };
    }

    /// Plain-text snippet of the currently visible reading content for Semantic UI.
    pub fn visible_page_preview(&self) -> String {
        let vh = self.viewport_height();
        let mut out = String::new();
        for line in &self.lines {
            if line.y + line.height <= self.scroll_y {
                continue;
            }
            if line.y >= self.scroll_y + vh {
                break;
            }
            if matches!(
                line.style,
                LineStyle::ChapterKicker | LineStyle::ChapterRule | LineStyle::Spacer | LineStyle::Rule
            ) {
                continue;
            }
            let t = line.text.trim();
            if t.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(t);
            if out.len() >= 96 {
                break;
            }
        }
        if out.is_empty() {
            let ch = self.current_chapter();
            out.push_str(&ch.title);
            if let Some(first) = ch.blocks.first() {
                let t = first.text.trim();
                if !t.is_empty() {
                    out.push_str(": ");
                    out.push_str(t);
                }
            }
        }
        out
    }

    pub fn seed_default_bookmarks(&mut self) {
        if !self.bookmarks.is_empty() {
            return;
        }
        self.bookmarks.push(Bookmark {
            id: 1,
            book_id: String::from("builtin:systems-craft"),
            book_title: String::from("The Art of Systems Craft"),
            chapter_idx: 2,
            chapter_title: String::from("Typography on Pixel Grids"),
            scroll_y: 0,
            excerpt: String::from("Good typography is invisible until it is absent..."),
        });
        self.bookmarks.push(Bookmark {
            id: 2,
            book_id: String::from("builtin:meditations"),
            book_title: String::from("Meditations (Selections)"),
            chapter_idx: 3,
            chapter_title: String::from("Book IV: The River of Time"),
            scroll_y: 0,
            excerpt: String::from("Time is a sort of river of passing events..."),
        });
        self.next_bookmark_id = 3;
    }

    pub fn current_book(&self) -> &Book {
        &self.books[self.active_book.min(self.books.len().saturating_sub(1))]
    }

    pub fn current_chapter(&self) -> &crate::epub::Chapter {
        let book = self.current_book();
        let idx = self.chapter_idx.min(book.chapters.len().saturating_sub(1));
        &book.chapters[idx]
    }

    pub fn font_px(&self) -> u16 {
        FONT_SIZES[self.font_idx.min(FONT_SIZES.len() - 1)]
    }

    pub fn layout(&self) -> Layout {
        Layout::compute(self.sidebar_open)
    }

    pub fn viewport_height(&self) -> i32 {
        self.layout().page_text.height().max(120)
    }

    pub fn max_scroll(&self) -> i32 {
        (self.content_height - self.viewport_height()).max(0)
    }

    pub fn save_current_position(&mut self) {
        let book_id = self.current_book().id.clone();
        let ch = self.chapter_idx;
        let sy = self.scroll_y;
        if let Some(pos) = self.positions.iter_mut().find(|p| p.book_id == book_id) {
            pos.chapter_idx = ch;
            pos.scroll_y = sy;
        } else {
            self.positions.push(SavedPosition {
                book_id,
                chapter_idx: ch,
                scroll_y: sy,
            });
        }
        self.dirty_persist = true;
    }

    pub fn open_book_index(&mut self, index: usize) {
        if index >= self.books.len() {
            return;
        }
        self.save_current_position();
        self.active_book = index;
        let book_id = self.books[index].id.clone();
        let ch_count = self.books[index].chapters.len().max(1);
        if let Some(saved) = self.positions.iter().find(|p| p.book_id == book_id) {
            self.chapter_idx = saved.chapter_idx.min(ch_count - 1);
            self.scroll_y = saved.scroll_y.max(0);
        } else {
            self.chapter_idx = 0;
            self.scroll_y = 0;
        }
        self.highlight_block = None;
        self.layout_dirty = true;
        self.recompute_search();
        let title = self.books[index].title.clone();
        let ch_n = self.books[index].chapters.len();
        let words = self.books[index].total_words();
        self.status_msg = format!("Opened \"{title}\" ({ch_n} ch, {words} words)");
        self.dirty_persist = true;
    }

    pub fn add_or_open_book(&mut self, book: Book) {
        if let Some(idx) = self.books.iter().position(|b| b.id == book.id) {
            self.books[idx] = book;
            self.open_book_index(idx);
        } else {
            self.books.push(book);
            let idx = self.books.len() - 1;
            self.open_book_index(idx);
        }
        self.sidebar_tab = SidebarTab::Chapters;
        self.sidebar_scroll = 0;
    }

    pub fn select_chapter(&mut self, idx: usize) {
        let count = self.current_book().chapters.len();
        if idx >= count {
            return;
        }
        self.chapter_idx = idx;
        if self.sidebar_tab == SidebarTab::Chapters {
            self.sidebar_cursor = idx;
        }
        self.scroll_y = 0;
        self.highlight_block = None;
        self.layout_dirty = true;
        self.save_current_position();
        let title = self.current_chapter().title.clone();
        self.status_msg = format!("Chapter {} — {title}", idx + 1);
    }

    pub fn next_chapter(&mut self) -> bool {
        let count = self.current_book().chapters.len();
        if self.chapter_idx + 1 < count {
            self.select_chapter(self.chapter_idx + 1);
            true
        } else {
            self.status_msg = String::from("Already at the final chapter");
            false
        }
    }

    pub fn prev_chapter(&mut self) -> bool {
        if self.chapter_idx > 0 {
            self.select_chapter(self.chapter_idx - 1);
            true
        } else {
            self.status_msg = String::from("Already at Chapter 1");
            false
        }
    }

    pub fn scroll_by(&mut self, delta: i32) {
        let max_s = self.max_scroll();
        let next = (self.scroll_y + delta).clamp(0, max_s);
        if next != self.scroll_y {
            self.scroll_y = next;
            self.save_current_position();
        }
    }

    pub fn page_down(&mut self) {
        let step = (self.viewport_height() - 40).max(80);
        if self.scroll_y >= self.max_scroll() {
            if !self.next_chapter() {
                self.status_msg = String::from("End of book reached");
            }
        } else {
            self.scroll_by(step);
            let (cur, tot) = self.page_numbers();
            self.status_msg = format!("Page {cur} of {tot} (Ch {})", self.chapter_idx + 1);
        }
    }

    pub fn page_up(&mut self) {
        let step = (self.viewport_height() - 40).max(80);
        if self.scroll_y <= 0 {
            if self.chapter_idx > 0 {
                self.select_chapter(self.chapter_idx - 1);
            } else {
                self.status_msg = String::from("Already at start of book");
            }
        } else {
            self.scroll_by(-step);
            let (cur, tot) = self.page_numbers();
            self.status_msg = format!("Page {cur} of {tot} (Ch {})", self.chapter_idx + 1);
        }
    }

    pub fn set_theme(&mut self, theme: ReadingTheme) {
        self.theme = theme;
        self.status_msg = format!("Reading theme: {}", theme.name());
        self.dirty_persist = true;
    }

    pub fn cycle_theme(&mut self) {
        self.set_theme(self.theme.next());
    }

    pub fn increase_font(&mut self) {
        if self.font_idx + 1 < FONT_SIZES.len() {
            self.font_idx += 1;
            self.layout_dirty = true;
            self.status_msg = format!("Font size: {}px", self.font_px());
            self.dirty_persist = true;
        } else {
            self.status_msg = format!("Font size already at maximum ({}px)", self.font_px());
        }
    }

    pub fn decrease_font(&mut self) {
        if self.font_idx > 0 {
            self.font_idx -= 1;
            self.layout_dirty = true;
            self.status_msg = format!("Font size: {}px", self.font_px());
            self.dirty_persist = true;
        } else {
            self.status_msg = format!("Font size already at minimum ({}px)", self.font_px());
        }
    }

    pub fn set_font_idx(&mut self, idx: usize) {
        let clamped = idx.min(FONT_SIZES.len() - 1);
        self.font_idx = clamped;
        self.layout_dirty = true;
        self.status_msg = format!("Font size: {}px", self.font_px());
        self.dirty_persist = true;
    }

    pub fn set_scroll_pct(&mut self, pct: i32) {
        let clamped = pct.clamp(0, 100);
        let max_s = self.max_scroll();
        self.scroll_y = ((clamped as i64 * max_s as i64) / 100) as i32;
        self.save_current_position();
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_open = !self.sidebar_open;
        if !self.sidebar_open {
            self.focus = FocusZone::ReadingPane;
        }
        self.layout_dirty = true;
        self.status_msg = if self.sidebar_open {
            String::from("Sidebar shown")
        } else {
            String::from("Focus reading mode (press S to show sidebar)")
        };
        self.dirty_persist = true;
    }

    pub fn set_tab(&mut self, tab: SidebarTab) {
        self.sidebar_open = true;
        self.sidebar_tab = tab;
        self.sidebar_scroll = 0;
        if self.focus == FocusZone::SearchBox && tab != SidebarTab::Chapters {
            self.focus = FocusZone::ReadingPane;
        }
        self.sidebar_cursor = match tab {
            SidebarTab::Chapters => self.chapter_idx,
            SidebarTab::Bookmarks => 0,
            SidebarTab::Library => self.active_book,
        };
        self.clamp_sidebar_cursor();
        self.layout_dirty = true;
        self.status_msg = match tab {
            SidebarTab::Chapters => {
                format!("Chapters ({} in book)", self.current_book().chapters.len())
            }
            SidebarTab::Bookmarks => format!("Bookmarks ({} saved)", self.bookmarks.len()),
            SidebarTab::Library => format!(
                "Library ({} books, {} local files)",
                self.books.len(),
                self.local_files.len()
            ),
        };
    }

    /// Returns index in `self.bookmarks` if current book + chapter + near current scroll is bookmarked.
    pub fn current_bookmark_index(&self) -> Option<usize> {
        let bid = &self.current_book().id;
        let ch = self.chapter_idx;
        let sy = self.scroll_y;
        self.bookmarks.iter().position(|bm| {
            bm.book_id == *bid && bm.chapter_idx == ch && (bm.scroll_y - sy).abs() <= 64
        })
    }

    pub fn chapter_has_bookmark(&self, ch_idx: usize) -> bool {
        let bid = &self.current_book().id;
        self.bookmarks
            .iter()
            .any(|bm| bm.book_id == *bid && bm.chapter_idx == ch_idx)
    }

    pub fn toggle_bookmark(&mut self) -> bool {
        if let Some(idx) = self.current_bookmark_index() {
            self.bookmarks.remove(idx);
            self.status_msg = String::from("Bookmark removed");
            self.dirty_persist = true;
            return false;
        }
        self.add_bookmark_here();
        true
    }

    pub fn add_bookmark_here(&mut self) {
        let excerpt = self.current_excerpt();
        let book_id = self.current_book().id.clone();
        let book_title = self.current_book().title.clone();
        let chapter_title = self.current_chapter().title.clone();
        let id = self.next_bookmark_id;
        self.next_bookmark_id = self.next_bookmark_id.saturating_add(1);
        self.bookmarks.insert(
            0,
            Bookmark {
                id,
                book_id,
                book_title,
                chapter_idx: self.chapter_idx,
                chapter_title: chapter_title.clone(),
                scroll_y: self.scroll_y,
                excerpt,
            },
        );
        self.status_msg = format!("Bookmarked: {chapter_title}");
        self.dirty_persist = true;
    }

    pub fn delete_bookmark(&mut self, index: usize) {
        if index < self.bookmarks.len() {
            self.bookmarks.remove(index);
            self.clamp_sidebar_cursor();
            self.status_msg = String::from("Bookmark deleted");
            self.dirty_persist = true;
        }
    }

    pub fn jump_to_bookmark(&mut self, index: usize) -> bool {
        let Some(bm) = self.bookmarks.get(index).cloned() else {
            return false;
        };
        let Some(book_idx) = self.books.iter().position(|b| b.id == bm.book_id) else {
            self.status_msg = format!("Book not loaded: {}", bm.book_title);
            return false;
        };
        self.save_current_position();
        self.active_book = book_idx;
        let max_ch = self.books[book_idx].chapters.len().saturating_sub(1);
        self.chapter_idx = bm.chapter_idx.min(max_ch);
        self.scroll_y = bm.scroll_y.max(0);
        self.highlight_block = None;
        self.layout_dirty = true;
        self.recompute_search();
        self.status_msg = format!("Jumped to bookmark: {}", bm.chapter_title);
        self.dirty_persist = true;
        true
    }

    fn current_excerpt(&self) -> String {
        for line in &self.lines {
            if line.y + line.height >= self.scroll_y
                && matches!(
                    line.style,
                    LineStyle::Paragraph | LineStyle::Quote | LineStyle::BulletFirst | LineStyle::Heading2
                )
                && !line.text.trim().is_empty()
            {
                return truncate_chars(line.text.trim(), 56);
            }
        }
        self.current_chapter()
            .blocks
            .first()
            .map(|b| truncate_chars(b.text.trim(), 56))
            .unwrap_or_else(|| self.current_chapter().title.clone())
    }

    /// Overall reading progress in the active book as an integer percentage `0..=100`.
    pub fn book_progress_pct(&self) -> u32 {
        let book = self.current_book();
        let n = book.chapters.len().max(1) as u64;
        let ch = (self.chapter_idx.min(book.chapters.len().saturating_sub(1))) as u64;
        let ch_frac = if self.max_scroll() <= 0 {
            100u64
        } else {
            ((self.scroll_y.max(0) as u64) * 100 / (self.max_scroll() as u64)).min(100)
        };
        let pct = (ch * 100 + ch_frac) / n;
        pct.min(100) as u32
    }

    /// Saved progress percentage for any book by id (shown in Library view).
    pub fn progress_pct_for_book(&self, book_idx: usize) -> u32 {
        if book_idx == self.active_book {
            return self.book_progress_pct();
        }
        let Some(book) = self.books.get(book_idx) else {
            return 0;
        };
        let Some(pos) = self.positions.iter().find(|p| p.book_id == book.id) else {
            return 0;
        };
        let n = book.chapters.len().max(1);
        let pct = ((pos.chapter_idx + 1).min(n) * 100) / n;
        pct as u32
    }

    /// Current page and total pages in the active chapter (1-indexed).
    pub fn page_numbers(&self) -> (usize, usize) {
        let vh = self.viewport_height().max(1);
        let total = ((self.content_height + vh - 1) / vh).max(1) as usize;
        let cur = if self.max_scroll() <= 0 {
            1
        } else {
            let p = ((self.scroll_y + vh / 2) / vh) as usize + 1;
            p.clamp(1, total)
        };
        (cur, total)
    }

    /// Rough reading time remaining in minutes (assuming ~200 words/min).
    pub fn est_minutes_left(&self) -> usize {
        let book = self.current_book();
        let rem_words: usize = book
            .chapters
            .iter()
            .skip(self.chapter_idx)
            .map(|c| c.word_count())
            .sum();
        ((rem_words + 199) / 200).max(1)
    }

    // ========================================================================
    // In-Book Text Search
    // ========================================================================

    pub fn set_search_query(&mut self, query: String) {
        let was_non_empty = !self.search_query.trim().is_empty();
        self.search_query = query;
        self.recompute_search();
        if !self.search_hits.is_empty() {
            self.search_cursor = 0;
            self.jump_to_search_hit(0);
        } else if !self.search_query.trim().is_empty() {
            self.highlight_block = None;
            self.status_msg = format!("No matches for \"{}\"", self.search_query.trim());
        } else {
            self.highlight_block = None;
            if was_non_empty {
                self.status_msg = String::from("Search cleared");
            }
        }
    }

    pub fn recompute_search(&mut self) {
        self.search_hits.clear();
        let q = self.search_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return;
        }
        let idx = self.active_book.min(self.books.len().saturating_sub(1));
        for (ci, ch) in self.books[idx].chapters.iter().enumerate() {
            for (bi, blk) in ch.blocks.iter().enumerate() {
                if blk.text.to_ascii_lowercase().contains(&q) {
                    self.search_hits.push(SearchHit {
                        chapter_idx: ci,
                        block_idx: bi,
                        snippet: truncate_chars(&blk.text, 44),
                    });
                    if self.search_hits.len() >= 200 {
                        return;
                    }
                }
            }
        }
    }

    pub fn search_next(&mut self) {
        if self.search_hits.is_empty() {
            self.status_msg = if self.search_query.trim().is_empty() {
                String::from("Enter text in Search box first")
            } else {
                format!("No matches for \"{}\"", self.search_query.trim())
            };
            return;
        }
        let next = (self.search_cursor + 1) % self.search_hits.len();
        self.jump_to_search_hit(next);
    }

    pub fn search_prev(&mut self) {
        if self.search_hits.is_empty() {
            self.status_msg = if self.search_query.trim().is_empty() {
                String::from("Enter text in Search box first")
            } else {
                format!("No matches for \"{}\"", self.search_query.trim())
            };
            return;
        }
        let prev = if self.search_cursor == 0 {
            self.search_hits.len() - 1
        } else {
            self.search_cursor - 1
        };
        self.jump_to_search_hit(prev);
    }

    pub fn jump_to_search_hit(&mut self, hit_idx: usize) {
        let Some(hit) = self.search_hits.get(hit_idx).cloned() else {
            return;
        };
        self.search_cursor = hit_idx;
        if self.chapter_idx != hit.chapter_idx {
            self.chapter_idx = hit.chapter_idx;
            self.scroll_y = 0;
            self.layout_dirty = true;
        }
        self.highlight_block = Some(hit.block_idx);
        if !self.layout_dirty {
            if let Some(first_line) = self.lines.iter().find(|l| l.block_idx == Some(hit.block_idx)) {
                self.scroll_y = (first_line.y - 48).clamp(0, self.max_scroll());
                self.save_current_position();
            }
        }
        self.status_msg = format!(
            "Match {}/{} in Ch {}",
            hit_idx + 1,
            self.search_hits.len(),
            hit.chapter_idx + 1
        );
    }

    // ========================================================================
    // Word-Wrapping & Chapter Line Layout
    // ========================================================================

    /// Rebuild `self.lines` and `self.content_height` using a font width measurer
    /// `measure(bold, px, text) -> i32`.
    pub fn rebuild_layout<F>(&mut self, mut measure: F)
    where
        F: FnMut(bool, u16, &str) -> i32,
    {
        let layout = self.layout();
        let max_w = layout.page_text.width().max(180);
        let body_px = self.font_px();
        let body_lh = i32::from(body_px) + 9;
        let h2_px = (body_px + 4).min(20);
        let h2_lh = i32::from(h2_px) + 10;
        let h3_px = (body_px + 2).min(20);
        let h3_lh = i32::from(h3_px) + 9;
        let title_px = 20u16;
        let title_lh = 30i32;

        let ch_idx = self.chapter_idx;
        let ch_count = self.current_book().chapters.len().max(1);
        let chapter = self.current_chapter().clone();

        let mut lines: Vec<RenderedLine> = Vec::new();
        let mut y = 6i32;

        // Chapter kicker + title + decorative rule
        lines.push(RenderedLine {
            y,
            height: 20,
            style: LineStyle::ChapterKicker,
            text: format!("CHAPTER {} OF {}", ch_idx + 1, ch_count),
            block_idx: None,
        });
        y += 22;

        for tline in wrap_text(&chapter.title, max_w, |s| measure(true, title_px, s)) {
            lines.push(RenderedLine {
                y,
                height: title_lh,
                style: LineStyle::ChapterTitle,
                text: tline,
                block_idx: None,
            });
            y += title_lh;
        }
        y += 4;
        lines.push(RenderedLine {
            y,
            height: 12,
            style: LineStyle::ChapterRule,
            text: String::new(),
            block_idx: None,
        });
        y += 18;

        for (bi, blk) in chapter.blocks.iter().enumerate() {
            match blk.kind {
                BlockKind::Heading2 => {
                    y += 8;
                    for l in wrap_text(&blk.text, max_w, |s| measure(true, h2_px, s)) {
                        lines.push(RenderedLine {
                            y,
                            height: h2_lh,
                            style: LineStyle::Heading2,
                            text: l,
                            block_idx: Some(bi),
                        });
                        y += h2_lh;
                    }
                    y += 6;
                }
                BlockKind::Heading3 => {
                    y += 6;
                    for l in wrap_text(&blk.text, max_w, |s| measure(true, h3_px, s)) {
                        lines.push(RenderedLine {
                            y,
                            height: h3_lh,
                            style: LineStyle::Heading3,
                            text: l,
                            block_idx: Some(bi),
                        });
                        y += h3_lh;
                    }
                    y += 4;
                }
                BlockKind::Paragraph => {
                    for l in wrap_text(&blk.text, max_w, |s| measure(false, body_px, s)) {
                        lines.push(RenderedLine {
                            y,
                            height: body_lh,
                            style: LineStyle::Paragraph,
                            text: l,
                            block_idx: Some(bi),
                        });
                        y += body_lh;
                    }
                    y += 10;
                }
                BlockKind::Quote => {
                    y += 4;
                    let q_w = (max_w - 30).max(120);
                    for l in wrap_text(&blk.text, q_w, |s| measure(false, body_px, s)) {
                        lines.push(RenderedLine {
                            y,
                            height: body_lh,
                            style: LineStyle::Quote,
                            text: l,
                            block_idx: Some(bi),
                        });
                        y += body_lh;
                    }
                    y += 12;
                }
                BlockKind::Bullet => {
                    let b_w = (max_w - 22).max(120);
                    let wrapped = wrap_text(&blk.text, b_w, |s| measure(false, body_px, s));
                    for (idx, l) in wrapped.into_iter().enumerate() {
                        lines.push(RenderedLine {
                            y,
                            height: body_lh,
                            style: if idx == 0 {
                                LineStyle::BulletFirst
                            } else {
                                LineStyle::BulletCont
                            },
                            text: l,
                            block_idx: Some(bi),
                        });
                        y += body_lh;
                    }
                    y += 6;
                }
                BlockKind::Code => {
                    y += 4;
                    let code_lh = 19;
                    let max_chars = ((max_w - 24) / 8).max(20) as usize;
                    for raw_line in blk.text.lines() {
                        for chunk in wrap_monospace(raw_line, max_chars) {
                            lines.push(RenderedLine {
                                y,
                                height: code_lh,
                                style: LineStyle::Code,
                                text: chunk,
                                block_idx: Some(bi),
                            });
                            y += code_lh;
                        }
                    }
                    y += 10;
                }
                BlockKind::Rule => {
                    y += 4;
                    lines.push(RenderedLine {
                        y,
                        height: 18,
                        style: LineStyle::Rule,
                        text: String::from("*   *   *"),
                        block_idx: Some(bi),
                    });
                    y += 22;
                }
            }
        }

        lines.push(RenderedLine {
            y,
            height: 24,
            style: LineStyle::Spacer,
            text: String::new(),
            block_idx: None,
        });
        y += 24;

        self.lines = lines;
        self.content_height = y;
        self.layout_dirty = false;

        // If a search match is targeted in this chapter, scroll smoothly to it.
        if let Some(target_blk) = self.highlight_block {
            if let Some(first_line) = self.lines.iter().find(|l| l.block_idx == Some(target_blk)) {
                let target_y = (first_line.y - 48).clamp(0, self.max_scroll());
                self.scroll_y = target_y;
            }
        } else {
            self.scroll_y = self.scroll_y.clamp(0, self.max_scroll());
        }
    }

    // ========================================================================
    // Pointer Hit-Testing
    // ========================================================================

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        let l = self.layout();

        if l.btn_toc.contains_point(x, y) {
            return Some(HitTarget::ToggleSidebar);
        }
        if l.tab_chapters.contains_point(x, y) {
            return Some(HitTarget::Tab(SidebarTab::Chapters));
        }
        if l.tab_bookmarks.contains_point(x, y) {
            return Some(HitTarget::Tab(SidebarTab::Bookmarks));
        }
        if l.tab_library.contains_point(x, y) {
            return Some(HitTarget::Tab(SidebarTab::Library));
        }
        if l.btn_theme_light.contains_point(x, y) {
            return Some(HitTarget::Theme(ReadingTheme::Light));
        }
        if l.btn_theme_sepia.contains_point(x, y) {
            return Some(HitTarget::Theme(ReadingTheme::Sepia));
        }
        if l.btn_theme_dark.contains_point(x, y) {
            return Some(HitTarget::Theme(ReadingTheme::Dark));
        }
        if l.btn_font_down.contains_point(x, y) {
            return Some(HitTarget::FontDown);
        }
        if l.btn_font_up.contains_point(x, y) {
            return Some(HitTarget::FontUp);
        }
        if l.btn_bookmark.contains_point(x, y) {
            return Some(HitTarget::ToggleBookmark);
        }
        if l.btn_open.contains_point(x, y) {
            return Some(HitTarget::OpenLibrary);
        }

        if l.btn_prev_ch.contains_point(x, y) {
            return Some(HitTarget::PrevChapter);
        }
        if l.btn_prev_pg.contains_point(x, y) {
            return Some(HitTarget::PrevPage);
        }
        if l.btn_next_pg.contains_point(x, y) {
            return Some(HitTarget::NextPage);
        }
        if l.btn_next_ch.contains_point(x, y) {
            return Some(HitTarget::NextChapter);
        }

        if self.sidebar_open && l.sidebar.contains_point(x, y) {
            match self.sidebar_tab {
                SidebarTab::Chapters => {
                    if l.search_box.contains_point(x, y) {
                        return Some(HitTarget::SearchBox);
                    }
                    if l.search_prev.contains_point(x, y) {
                        return Some(HitTarget::SearchPrev);
                    }
                    if l.search_next.contains_point(x, y) {
                        return Some(HitTarget::SearchNext);
                    }
                    if l.chapter_list.contains_point(x, y) {
                        for idx in 0..self.current_book().chapters.len() {
                            let row = l
                                .chapter_row_rect(idx, self.sidebar_scroll)
                                .intersect(l.chapter_list);
                            if row.contains_point(x, y) {
                                return Some(HitTarget::ChapterRow(idx));
                            }
                        }
                    }
                }
                SidebarTab::Bookmarks => {
                    if l.bm_add_btn.contains_point(x, y) {
                        return Some(HitTarget::AddBookmarkBtn);
                    }
                    if l.bm_list.contains_point(x, y) {
                        for idx in 0..self.bookmarks.len() {
                            let row = l.bookmark_row_rect(idx, self.sidebar_scroll).intersect(l.bm_list);
                            if row.contains_point(x, y) {
                                let del = l.bookmark_delete_rect(idx, self.sidebar_scroll).intersect(l.bm_list);
                                if del.contains_point(x, y) {
                                    return Some(HitTarget::BookmarkDelete(idx));
                                }
                                return Some(HitTarget::BookmarkJump(idx));
                            }
                        }
                    }
                }
                SidebarTab::Library => {
                    if l.lib_pick_btn.contains_point(x, y) {
                        return Some(HitTarget::PickFileBtn);
                    }
                    if l.lib_scan_btn.contains_point(x, y) {
                        return Some(HitTarget::RescanBtn);
                    }
                    if l.lib_list.contains_point(x, y) {
                        for i in 0..self.books.len() {
                            let row = l
                                .library_book_row_rect(i, self.sidebar_scroll)
                                .intersect(l.lib_list);
                            if row.contains_point(x, y) {
                                return Some(HitTarget::LibraryBook(i));
                            }
                        }
                        for i in 0..self.local_files.len() {
                            let row = l
                                .library_file_row_rect(self.books.len(), i, self.sidebar_scroll)
                                .intersect(l.lib_list);
                            if row.contains_point(x, y) {
                                return Some(HitTarget::LibraryLocalFile(i));
                            }
                        }
                    }
                }
            }
        }

        if l.scrollbar.contains_point(x, y) {
            return Some(HitTarget::Scrollbar(y - l.scrollbar.top));
        }
        if l.page_card.contains_point(x, y) {
            return Some(HitTarget::ReadingCanvas);
        }
        None
    }

    pub fn scroll_sidebar_by(&mut self, delta: i32) {
        let max_s = self.max_sidebar_scroll();
        self.sidebar_scroll = (self.sidebar_scroll + delta).clamp(0, max_s);
    }

    pub fn max_sidebar_scroll(&self) -> i32 {
        let l = self.layout();
        match self.sidebar_tab {
            SidebarTab::Chapters => {
                let total = (self.current_book().chapters.len() as i32) * CHAPTER_ROW_H;
                (total - l.chapter_list.height()).max(0)
            }
            SidebarTab::Bookmarks => {
                let total = (self.bookmarks.len() as i32) * BOOKMARK_ROW_H;
                (total - l.bm_list.height()).max(0)
            }
            SidebarTab::Library => {
                let total = LIBRARY_SECTION_H
                    + (self.books.len() as i32) * LIBRARY_BOOK_ROW_H
                    + 8
                    + LIBRARY_SECTION_H
                    + (self.local_files.len() as i32) * LIBRARY_FILE_ROW_H
                    + 24;
                (total - l.lib_list.height()).max(0)
            }
        }
    }

    /// Map a click y offset inside the scrollbar track to a scroll_y value.
    pub fn scroll_to_track_y(&mut self, track_rel_y: i32) {
        let track_h = self.layout().scrollbar.height().max(1);
        let max_s = self.max_scroll();
        if max_s <= 0 {
            return;
        }
        let clamped = track_rel_y.clamp(0, track_h);
        self.scroll_y = ((clamped as i64 * max_s as i64) / track_h as i64) as i32;
        self.save_current_position();
    }

    // ========================================================================
    // Persistence Serialization (plain TSV text, zero-panic)
    // ========================================================================

    pub fn serialize_state(&self) -> String {
        let mut out = String::new();
        out.push_str("V1\n");
        out.push_str(&format!("theme={}\n", self.theme.key()));
        out.push_str(&format!("font_idx={}\n", self.font_idx));
        out.push_str(&format!(
            "sidebar={}\n",
            if self.sidebar_open { 1 } else { 0 }
        ));
        out.push_str(&format!("active_book={}\n", escape_tsv(&self.current_book().id)));
        out.push_str(&format!("next_bm_id={}\n", self.next_bookmark_id));

        for pos in &self.positions {
            out.push_str(&format!(
                "pos\t{}\t{}\t{}\n",
                escape_tsv(&pos.book_id),
                pos.chapter_idx,
                pos.scroll_y
            ));
        }
        for bm in &self.bookmarks {
            out.push_str(&format!(
                "bm\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                bm.id,
                escape_tsv(&bm.book_id),
                escape_tsv(&bm.book_title),
                bm.chapter_idx,
                escape_tsv(&bm.chapter_title),
                bm.scroll_y,
                escape_tsv(&bm.excerpt)
            ));
        }
        out
    }

    pub fn deserialize_state(&mut self, raw: &str) {
        let mut loaded_positions: Vec<SavedPosition> = Vec::new();
        let mut loaded_bookmarks: Vec<Bookmark> = Vec::new();
        let mut saw_bm_header = false;
        let mut active_id: Option<String> = None;

        for line in raw.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() || line == "V1" {
                saw_bm_header = true;
                continue;
            }
            if let Some(v) = line.strip_prefix("theme=") {
                self.theme = ReadingTheme::from_key(v);
            } else if let Some(v) = line.strip_prefix("font_idx=") {
                if let Ok(idx) = v.parse::<usize>() {
                    self.font_idx = idx.min(FONT_SIZES.len() - 1);
                }
            } else if let Some(v) = line.strip_prefix("sidebar=") {
                self.sidebar_open = v != "0";
            } else if let Some(v) = line.strip_prefix("active_book=") {
                active_id = Some(unescape_tsv(v));
            } else if let Some(v) = line.strip_prefix("next_bm_id=") {
                if let Ok(id) = v.parse::<u32>() {
                    self.next_bookmark_id = id.max(1);
                }
            } else if let Some(rest) = line.strip_prefix("pos\t") {
                let parts: Vec<&str> = rest.split('\t').collect();
                if parts.len() >= 3 {
                    let book_id = unescape_tsv(parts[0]);
                    let chapter_idx = parts[1].parse::<usize>().unwrap_or(0);
                    let scroll_y = parts[2].parse::<i32>().unwrap_or(0).max(0);
                    loaded_positions.push(SavedPosition {
                        book_id,
                        chapter_idx,
                        scroll_y,
                    });
                }
            } else if let Some(rest) = line.strip_prefix("bm\t") {
                let parts: Vec<&str> = rest.split('\t').collect();
                if parts.len() >= 7 {
                    let id = parts[0].parse::<u32>().unwrap_or(0);
                    let book_id = unescape_tsv(parts[1]);
                    let book_title = unescape_tsv(parts[2]);
                    let chapter_idx = parts[3].parse::<usize>().unwrap_or(0);
                    let chapter_title = unescape_tsv(parts[4]);
                    let scroll_y = parts[5].parse::<i32>().unwrap_or(0).max(0);
                    let excerpt = unescape_tsv(parts[6]);
                    loaded_bookmarks.push(Bookmark {
                        id,
                        book_id,
                        book_title,
                        chapter_idx,
                        chapter_title,
                        scroll_y,
                        excerpt,
                    });
                }
            }
        }

        if saw_bm_header {
            self.positions = loaded_positions;
            self.bookmarks = loaded_bookmarks;
            let max_id = self.bookmarks.iter().map(|b| b.id).max().unwrap_or(0);
            self.next_bookmark_id = self.next_bookmark_id.max(max_id + 1);
        }

        if let Some(aid) = active_id {
            if let Some(idx) = self.books.iter().position(|b| b.id == aid) {
                self.active_book = idx;
                if let Some(pos) = self.positions.iter().find(|p| p.book_id == aid) {
                    let max_ch = self.books[idx].chapters.len().saturating_sub(1);
                    self.chapter_idx = pos.chapter_idx.min(max_ch);
                    self.scroll_y = pos.scroll_y.max(0);
                }
            }
        }
        self.layout_dirty = true;
    }
}

fn escape_tsv(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_tsv(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut count = 0usize;
    let mut end = 0usize;
    for (idx, ch) in s.char_indices() {
        if count >= max_chars {
            let mut out = String::from(&s[..end]);
            out.push_str("...");
            return out;
        }
        end = idx + ch.len_utf8();
        count += 1;
    }
    String::from(s)
}

/// Proportional word-wrapper supporting both ASCII words and CJK characters.
pub fn wrap_text<F>(text: &str, max_width: i32, mut measure: F) -> Vec<String>
where
    F: FnMut(&str) -> i32,
{
    let max_w = max_width.max(40);
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();

    for word in text.split_whitespace() {
        if cur.is_empty() {
            if measure(word) <= max_w {
                cur.push_str(word);
            } else {
                push_broken_word(word, max_w, &mut measure, &mut cur, &mut out);
            }
        } else {
            let mut candidate = String::with_capacity(cur.len() + 1 + word.len());
            candidate.push_str(&cur);
            candidate.push(' ');
            candidate.push_str(word);
            if measure(&candidate) <= max_w {
                cur = candidate;
            } else {
                out.push(core::mem::take(&mut cur));
                if measure(word) <= max_w {
                    cur.push_str(word);
                } else {
                    push_broken_word(word, max_w, &mut measure, &mut cur, &mut out);
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn push_broken_word<F>(
    word: &str,
    max_w: i32,
    measure: &mut F,
    cur: &mut String,
    out: &mut Vec<String>,
) where
    F: FnMut(&str) -> i32,
{
    for ch in word.chars() {
        let mut next = cur.clone();
        next.push(ch);
        if !cur.is_empty() && measure(&next) > max_w {
            out.push(core::mem::take(cur));
        }
        cur.push(ch);
    }
}

fn wrap_monospace(line: &str, max_chars: usize) -> Vec<String> {
    if line.is_empty() {
        return vec![String::new()];
    }
    let limit = max_chars.max(8);
    let chars: Vec<char> = line.chars().collect();
    if chars.len() <= limit {
        return vec![String::from(line)];
    }

    let mut out = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let remaining = chars.len() - start;
        if remaining <= limit {
            let s: String = chars[start..].iter().collect();
            out.push(s);
            break;
        }
        // Prefer breaking at the last whitespace within the window to avoid slicing words.
        let end = start + limit;
        let min_break = start + limit / 3;
        let mut split_at = None;
        for i in (min_break..=end).rev() {
            if chars[i - 1].is_whitespace() {
                split_at = Some(i);
                break;
            }
        }
        if let Some(pos) = split_at {
            let chunk: String = chars[start..pos].iter().collect();
            out.push(String::from(chunk.trim_end()));
            start = pos;
            while start < chars.len() && chars[start].is_whitespace() {
                start += 1;
            }
        } else {
            let chunk: String = chars[start..end].iter().collect();
            out.push(chunk);
            start = end;
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Deterministic estimator used on host when system MDF faces are unavailable.
#[cfg(not(target_os = "none"))]
pub fn estimate_text_width(_bold: bool, px: u16, s: &str) -> i32 {
    let mut w = 0i32;
    let ascii_w = (i32::from(px) * 58) / 100;
    let wide_w = i32::from(px);
    for ch in s.chars() {
        w += if ch.is_ascii() { ascii_w.max(6) } else { wide_w };
    }
    w
}

// ============================================================================
// Comprehensive Host Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::epub::{decode_entities, inflate_raw, load_book_bytes, parse_markdown, parse_plain_text};

    /// Build a minimal valid ZIP archive in memory (Stored or Deflate entries) for EPUB testing.
    fn build_test_zip(files: &[(&str, u16, &[u8], usize)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, method, payload, uncomp_len) in files {
            let local_off = out.len() as u32;
            let nb = name.as_bytes();
            // Local file header
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes()); // version
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes()); // time/date
            out.extend_from_slice(&0u32.to_le_bytes()); // crc
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(uncomp_len as u32).to_le_bytes());
            out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(nb);
            out.extend_from_slice(payload);

            // Central directory header
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(uncomp_len as u32).to_le_bytes());
            cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes()); // extra
            cd.extend_from_slice(&0u16.to_le_bytes()); // comment
            cd.extend_from_slice(&0u16.to_le_bytes()); // disk
            cd.extend_from_slice(&0u16.to_le_bytes()); // int attr
            cd.extend_from_slice(&0u32.to_le_bytes()); // ext attr
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(nb);
        }
        let cd_off = out.len() as u32;
        let cd_len = cd.len() as u32;
        out.extend_from_slice(&cd);
        // End of central directory
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn test_epub_parsing_stored_and_deflated() {
        let container = br#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;

        let opf = br#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Starlight &amp; Logic</dc:title>
    <dc:creator>Ada Lovelace</dc:creator>
  </metadata>
  <manifest>
    <item id="c1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="c2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="c1"/>
    <itemref idref="c2"/>
  </spine>
</package>"#;

        let ch1 = br#"<html><head><title>Ignored Head</title><style>p{color:red}</style></head>
<body><h1>Chapter One: Engines</h1>
<p>Analytical engines weave algebraic patterns &mdash; just as the Jacquard loom weaves flowers.</p>
<blockquote>Music &amp; mathematics share deep symmetry.</blockquote>
</body></html>"#;

        // A valid fixed-Huffman DEFLATE stream encoding "<h1>Ch Two</h1><p>Hello EPUB!</p>"
        // Let's test stored DEFLATE block (BTYPE=00) as well as real fixed Huffman stream below!
        let ch2_plain = b"<html><body><h1>Chapter Two: Looms</h1><p>Compressed stream works &#x2605;!</p></body></html>";
        let mut ch2_deflate_stored = Vec::new();
        ch2_deflate_stored.push(0x01); // BFINAL=1, BTYPE=00
        let n = ch2_plain.len() as u16;
        ch2_deflate_stored.extend_from_slice(&n.to_le_bytes());
        ch2_deflate_stored.extend_from_slice(&(!n).to_le_bytes());
        ch2_deflate_stored.extend_from_slice(ch2_plain);

        let epub_bytes = build_test_zip(&[
            ("META-INF/container.xml", 0, container, container.len()),
            ("OEBPS/content.opf", 0, opf, opf.len()),
            ("OEBPS/text/ch1.xhtml", 0, ch1, ch1.len()),
            ("OEBPS/text/ch2.xhtml", 8, &ch2_deflate_stored, ch2_plain.len()),
        ]);

        let book = load_book_bytes("/home/starlight.epub", &epub_bytes).expect("parse epub");
        assert_eq!(book.format, BookFormat::Epub);
        assert_eq!(book.title, "Starlight & Logic");
        assert_eq!(book.author, "Ada Lovelace");
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(book.chapters[0].title, "Chapter One: Engines");
        assert!(book.chapters[0].blocks[0].text.contains("—"));
        assert_eq!(book.chapters[0].blocks[1].kind, BlockKind::Quote);
        assert_eq!(book.chapters[1].title, "Chapter Two: Looms");
        assert!(book.chapters[1].blocks[0].text.contains("★"));
    }

    #[test]
    fn test_deflate_fixed_and_dynamic_huffman_inflate() {
        // 1. Fixed Huffman (BTYPE=01) with LZ77 back-reference: "hello hello hello!"
        let fixed: &[u8] = &[203, 72, 205, 201, 201, 87, 200, 64, 144, 138, 0];
        let out = inflate_raw(fixed, 1024).expect("inflate fixed huffman");
        assert_eq!(out, b"hello hello hello!");

        // 2. Dynamic Huffman (BTYPE=10) compressing an 888-byte XHTML chapter into 143 bytes
        let dynamic: &[u8] = &[
            237, 206, 75, 10, 194, 48, 20, 133, 225, 173, 220, 21, 24, 58, 112, 32, 92, 50, 104,
            85, 28, 74, 193, 5, 196, 228, 148, 20, 243, 34, 73, 209, 186, 122, 235, 99, 21, 210,
            241, 225, 63, 124, 108, 171, 119, 146, 175, 209, 204, 146, 109, 35, 247, 115, 80, 126,
            212, 116, 56, 95, 90, 234, 172, 74, 21, 153, 197, 50, 112, 146, 109, 140, 183, 30, 202,
            144, 129, 142, 62, 101, 148, 130, 66, 25, 202, 145, 249, 101, 167, 105, 24, 188, 10,
            212, 31, 59, 106, 118, 219, 134, 74, 93, 118, 95, 72, 59, 168, 224, 102, 186, 143, 213,
            210, 19, 57, 18, 30, 203, 117, 120, 183, 72, 8, 6, 65, 143, 40, 27, 226, 21, 180, 130,
            254, 14, 36, 146, 100, 241, 245, 136, 15, 238, 5,
        ];
        let dyn_out = inflate_raw(dynamic, 4096).expect("inflate dynamic huffman");
        let dyn_str = core::str::from_utf8(&dyn_out).expect("valid utf8");
        assert_eq!(dyn_out.len(), 888);
        assert!(dyn_str.starts_with("<html><body><h1>Dynamic EPUB Chapter</h1>"));
        assert!(dyn_str.ends_with("</p></body></html>"));
    }

    #[test]
    fn test_navigation_paging_sidebar_and_progress() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);
        assert!(st.current_book().total_words() > 200);
        assert_eq!(st.current_book().format.badge(), "BOOK");
        assert!(st.est_minutes_left() >= 1);
        assert!(st.chapter_has_bookmark(2));
        assert!(!st.chapter_has_bookmark(0));

        let (p1, tot) = st.page_numbers();
        assert_eq!(p1, 1);
        assert!(tot >= 1);

        st.scroll_to_track_y(st.layout().scrollbar.height());
        let pct_end_ch1 = st.book_progress_pct();
        assert!(pct_end_ch1 > 0);

        st.page_down();
        assert_eq!(st.chapter_idx, 1);
        assert!(st.prev_chapter());
        assert_eq!(st.chapter_idx, 0);
        assert!(st.next_chapter());
        assert_eq!(st.chapter_idx, 1);
        st.page_up();
        assert_eq!(st.chapter_idx, 0);

        st.toggle_sidebar();
        assert!(!st.sidebar_open);
        assert!(st.layout().page_text.width() > 600);
        st.set_tab(SidebarTab::Library);
        assert!(st.sidebar_open);
        assert_eq!(st.progress_pct_for_book(0), st.book_progress_pct());
        st.scroll_sidebar_by(50);

        // Test adding a loaded book
        let custom = parse_plain_text("file:/home/demo.txt", "Demo", Some(String::from("/home/demo.txt")), "Hello world");
        st.add_or_open_book(custom);
        assert_eq!(st.current_book().title, "Demo");
    }

    #[test]
    fn test_markdown_and_plain_text_chapterizing() {
        let md = "# My Guide\n\n## First Part\n\nHello **world** with [a link](https://example.com).\n\n> Quoted wisdom\n\n- Point one\n\n```\nlet x = 1;\n```\n\n## Second Part\n\nFinal thoughts.\n";
        let book = parse_markdown("test:md", "Fallback", None, md);
        assert_eq!(book.title, "My Guide");
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(book.chapters[0].title, "First Part");
        assert!(book.chapters[0].blocks.iter().any(|b| b.kind == BlockKind::Quote));
        assert!(book.chapters[0].blocks.iter().any(|b| b.kind == BlockKind::Code));
        assert!(book.chapters[0].blocks[0].text.contains("Hello world with a link."));
        assert_eq!(book.chapters[1].title, "Second Part");

        let txt = "CHAPTER 1\n\nIt was a bright cold day.\n\nCHAPTER 2\n\nThe clocks were striking thirteen.\n";
        let tbook = parse_plain_text("test:txt", "Nineteen", None, txt);
        assert_eq!(tbook.chapters.len(), 2);
        assert_eq!(tbook.chapters[0].title, "CHAPTER 1");
        assert_eq!(tbook.chapters[1].title, "CHAPTER 2");
    }

    #[test]
    fn test_html_entity_decoding() {
        assert_eq!(
            decode_entities("A &amp; B &lt;C&gt; &mdash; &#65; &#x1F4D6;"),
            "A & B <C> — A 📖"
        );
    }

    #[test]
    fn test_word_wrapping_and_font_size_reflow() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);
        let h_default = st.content_height;
        assert!(h_default > 150);
        assert!(!st.lines.is_empty());

        st.increase_font(); // 16px
        st.increase_font(); // 20px
        st.increase_font(); // clamped at 20px
        assert_eq!(st.font_px(), 20);
        st.rebuild_layout(estimate_text_width);
        assert!(st.content_height > h_default);

        st.decrease_font();
        st.decrease_font();
        st.decrease_font();
        st.decrease_font(); // clamped at 12px
        assert_eq!(st.font_px(), 12);

        // Monospace wrapping avoids splitting identifiers mid-word when spaces exist.
        let wrapped = wrap_monospace(
            "fn read_bounded(len: usize, limit: usize) -> Result<usize, Error> {",
            60,
        );
        assert_eq!(wrapped.len(), 2);
        assert_eq!(wrapped[0], "fn read_bounded(len: usize, limit: usize) -> Result<usize,");
        assert_eq!(wrapped[1], "Error> {");
    }

    #[test]
    fn test_themes_and_distinct_palettes() {
        let mut st = ReaderState::new();
        assert_eq!(st.theme, ReadingTheme::Dark);
        let dark_bg = st.theme.palette().page_bg;

        st.cycle_theme();
        assert_eq!(st.theme, ReadingTheme::Sepia);
        let sepia_bg = st.theme.palette().page_bg;

        st.cycle_theme();
        assert_eq!(st.theme, ReadingTheme::Light);
        let light_bg = st.theme.palette().page_bg;

        assert_ne!(dark_bg, sepia_bg);
        assert_ne!(sepia_bg, light_bg);
        assert_ne!(dark_bg, light_bg);
    }

    #[test]
    fn test_bookmarks_toggle_jump_and_delete() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);
        let initial_cnt = st.bookmarks.len();
        assert!(st.current_bookmark_index().is_none());

        // Add bookmark at current position
        assert!(st.toggle_bookmark());
        assert_eq!(st.bookmarks.len(), initial_cnt + 1);
        assert!(st.current_bookmark_index().is_some());

        // Toggling again at same position removes it
        assert!(!st.toggle_bookmark());
        assert_eq!(st.bookmarks.len(), initial_cnt);

        // Jump to seeded bookmark on Meditations Book IV
        let med_idx = st
            .bookmarks
            .iter()
            .position(|b| b.book_id == "builtin:meditations")
            .expect("seeded meditations bookmark");
        assert!(st.jump_to_bookmark(med_idx));
        assert_eq!(st.current_book().id, "builtin:meditations");
        assert_eq!(st.chapter_idx, 3);

        st.delete_bookmark(med_idx);
        assert_eq!(st.bookmarks.len(), initial_cnt - 1);
    }

    #[test]
    fn test_in_book_search_and_cycling() {
        let mut st = ReaderState::new();
        st.set_search_query(String::from("typography"));
        assert!(!st.search_hits.is_empty());
        let first_ch = st.chapter_idx;
        assert!(st.highlight_block.is_some());
        if st.search_hits.len() > 1 {
            st.search_next();
            assert_eq!(st.search_cursor, 1);
            st.search_prev();
            assert_eq!(st.search_cursor, 0);
            assert_eq!(st.chapter_idx, first_ch);
        }
    }

    #[test]
    fn test_persistence_roundtrip_and_position_restore() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);
        st.set_theme(ReadingTheme::Sepia);
        st.increase_font();
        st.select_chapter(3);
        st.rebuild_layout(estimate_text_width);
        st.scroll_by(40);
        st.toggle_bookmark();

        // Switch to second book, then back -> position should restore
        st.open_book_index(1);
        assert_eq!(st.active_book, 1);
        st.select_chapter(2);

        let dumped = st.serialize_state();
        let mut restored = ReaderState::new();
        restored.deserialize_state(&dumped);
        assert_eq!(restored.theme, ReadingTheme::Sepia);
        assert_eq!(restored.font_idx, 2);
        assert_eq!(restored.active_book, 1);
        assert_eq!(restored.chapter_idx, 2);

        // Switching back to book 0 restores saved chapter 3!
        restored.open_book_index(0);
        assert_eq!(restored.chapter_idx, 3);

        // Corrupt input must never panic
        restored.deserialize_state("garbage\nbm\tbroken\npos\tx\tnotanumber\t-99\n");
    }

    #[test]
    fn test_layout_non_overlap_and_hit_testing() {
        let st = ReaderState::new();
        let l = st.layout();

        let toolbar_rects = [
            l.btn_toc,
            l.tab_chapters,
            l.tab_bookmarks,
            l.tab_library,
            l.btn_theme_light,
            l.btn_theme_sepia,
            l.btn_theme_dark,
            l.btn_font_down,
            l.font_badge,
            l.btn_font_up,
            l.btn_bookmark,
            l.btn_open,
        ];
        for i in 0..toolbar_rects.len() {
            assert!(toolbar_rects[i].right < WIN_W as i32);
            for j in (i + 1)..toolbar_rects.len() {
                assert!(
                    toolbar_rects[i].intersect(toolbar_rects[j]).is_empty(),
                    "toolbar overlap between {i} and {j}"
                );
            }
        }

        // Verify exact hit-testing of Sepia theme button center
        let sx = (l.btn_theme_sepia.left + l.btn_theme_sepia.right) / 2;
        let sy = (l.btn_theme_sepia.top + l.btn_theme_sepia.bottom) / 2;
        assert_eq!(st.hit_test(sx, sy), Some(HitTarget::Theme(ReadingTheme::Sepia)));

        // Verify chapter row 1 hit-test
        let cx = l.chapter_list.left + 40;
        let cy = l.chapter_list.top + CHAPTER_ROW_H + 10;
        assert_eq!(st.hit_test(cx, cy), Some(HitTarget::ChapterRow(1)));

        // Verify next chapter button hit-test
        let nx = (l.btn_next_ch.left + l.btn_next_ch.right) / 2;
        let ny = (l.btn_next_ch.top + l.btn_next_ch.bottom) / 2;
        assert_eq!(st.hit_test(nx, ny), Some(HitTarget::NextChapter));
    }
}
