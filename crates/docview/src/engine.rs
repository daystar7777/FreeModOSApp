//! Pure `no_std + alloc` state machine, zero-float layout geometry, hit-testing,
//! live search, bookmarks, and deterministic page layout for DocView Reader.

use alloc::{
    format,
    string::String,
    vec::Vec,
};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;

use crate::doc_parse::{
    builtin_welcome_document, parse_document, BlockKind, DocFormat, Document, BUILTIN_GUIDE_NAME,
    BUILTIN_GUIDE_PATH,
};

/// Cross-target monotonic/wall timestamp in milliseconds (pure integer, zero float).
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

pub const DEFAULT_EXPORT_PATH: &str = "/home/.appdata/docview/export.txt";
pub const DEFAULT_PRINT_PATH: &str = "/home/.appdata/docview/print_job.txt";

pub const WIN_W: u32 = 840;
pub const WIN_H: u32 = 580;
pub const WIN_X: i32 = 92;
pub const WIN_Y: i32 = 48;
pub const TITLEBAR_H: i32 = 32;

pub const SIDEBAR_VISIBLE_ROWS: usize = 10;
pub const ZOOM_LEVELS: [u16; 6] = [75, 90, 100, 115, 130, 150];
pub const DEFAULT_ZOOM_IDX: usize = 2; // 100%
pub const MAX_SEARCH_QUERY: usize = 64;
pub const MAX_BOOKMARKS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Outline,
    Files,
    Bookmarks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub format: DocFormat,
    pub built_in: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkEntry {
    pub doc_path: String,
    pub doc_title: String,
    pub page_index: usize,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchHit {
    pub page_index: usize,
    pub block_index: usize,
    pub occurrence_in_block: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingIo {
    LoadFile { name: String, path: String },
    RefreshFiles,
    ExportText { path: String, page_only: bool },
    PrintJob { path: String, page_only: Option<usize> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    BtnToggleOutline,
    BtnPrevPage,
    BtnNextPage,
    BtnZoomOut,
    BtnZoomIn,
    BtnBookmark,
    BtnTheme,
    SearchInput,
    BtnNextHit,
    TabOutline,
    TabFiles,
    TabBookmarks,
    BtnRefreshFiles,
    SidebarRow(usize),
    BtnSidebarUp,
    BtnSidebarDown,
    Canvas,
}

#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub app_control: Rect,
    pub toolbar: Rect,
    pub btn_outline: Rect,
    pub btn_prev: Rect,
    pub page_badge: Rect,
    pub btn_next: Rect,
    pub btn_zoom_out: Rect,
    pub zoom_badge: Rect,
    pub btn_zoom_in: Rect,
    pub btn_bookmark: Rect,
    pub btn_theme: Rect,
    pub search_input: Rect,
    pub search_badge: Rect,
    pub btn_next_hit: Rect,

    pub sidebar: Rect,
    pub tab_outline: Rect,
    pub tab_files: Rect,
    pub tab_bookmarks: Rect,
    pub sidebar_subhdr: Rect,
    pub btn_refresh_files: Rect,
    pub sidebar_list: Rect,
    pub btn_sb_up: Rect,
    pub sb_scroll_badge: Rect,
    pub btn_sb_dn: Rect,

    pub viewport: Rect,
    pub status_bar: Rect,
}

impl Layout {
    pub const fn compute(sidebar_open: bool) -> Self {
        let viewport = if sidebar_open {
            Rect::new(224, 72, 838, 550)
        } else {
            Rect::new(2, 72, 838, 550)
        };
        Self {
            app_control: Rect::from_xywh(1, 1, WIN_W as i32 - 2, TITLEBAR_H - 2),
            toolbar: Rect::new(2, TITLEBAR_H, 838, TITLEBAR_H + 40),
            btn_outline: Rect::from_xywh(10, 38, 68, 28),
            btn_prev: Rect::from_xywh(88, 38, 48, 28),
            page_badge: Rect::from_xywh(140, 38, 58, 28),
            btn_next: Rect::from_xywh(202, 38, 48, 28),
            btn_zoom_out: Rect::from_xywh(262, 38, 30, 28),
            zoom_badge: Rect::from_xywh(296, 38, 48, 28),
            btn_zoom_in: Rect::from_xywh(348, 38, 30, 28),
            btn_bookmark: Rect::from_xywh(390, 38, 78, 28),
            btn_theme: Rect::from_xywh(474, 38, 74, 28),
            search_input: Rect::from_xywh(560, 38, 152, 28),
            search_badge: Rect::from_xywh(716, 38, 48, 28),
            btn_next_hit: Rect::from_xywh(768, 38, 62, 28),

            sidebar: Rect::new(2, 72, 224, 550),
            tab_outline: Rect::from_xywh(8, 80, 68, 28),
            tab_files: Rect::from_xywh(79, 80, 58, 28),
            tab_bookmarks: Rect::from_xywh(140, 80, 78, 28),
            sidebar_subhdr: Rect::new(8, 114, 218, 136),
            btn_refresh_files: Rect::from_xywh(160, 114, 58, 22),
            sidebar_list: Rect::new(8, 140, 218, 504),
            btn_sb_up: Rect::from_xywh(8, 518, 60, 24),
            sb_scroll_badge: Rect::from_xywh(72, 518, 82, 24),
            btn_sb_dn: Rect::from_xywh(158, 518, 60, 24),

            viewport,
            status_bar: Rect::new(2, 550, 838, 578),
        }
    }

    pub const fn sidebar_row(&self, visible_idx: usize) -> Rect {
        Rect::from_xywh(8, 140 + (visible_idx as i32) * 36, 210, 32)
    }

    pub fn page_card_rect(&self, zoom_pct: u16) -> Rect {
        let avail_w = (self.viewport.width() - 36).max(260);
        let scaled = (540 * (zoom_pct as i32)) / 100;
        let card_w = scaled.clamp(340.min(avail_w), avail_w);
        let usable_left = self.viewport.left + 12;
        let usable_right = self.viewport.right - 22;
        let left = usable_left + ((usable_right - usable_left) - card_w).max(0) / 2;
        Rect::new(left, self.viewport.top + 12, left + card_w, self.viewport.bottom - 12)
    }

    pub fn page_body_rect(&self, zoom_pct: u16) -> Rect {
        let card = self.page_card_rect(zoom_pct);
        Rect::new(card.left + 26, card.top + 42, card.right - 26, card.bottom - 30)
    }

    pub fn scrollbar_track_rect(&self) -> Rect {
        Rect::new(
            self.viewport.right - 14,
            self.viewport.top + 12,
            self.viewport.right - 6,
            self.viewport.bottom - 12,
        )
    }

    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        sidebar_open: bool,
        sidebar_tab: SidebarTab,
        visible_sidebar_items: usize,
    ) -> Option<HitTarget> {
        if self.btn_outline.contains_point(x, y) {
            return Some(HitTarget::BtnToggleOutline);
        }
        if self.btn_prev.contains_point(x, y) {
            return Some(HitTarget::BtnPrevPage);
        }
        if self.btn_next.contains_point(x, y) {
            return Some(HitTarget::BtnNextPage);
        }
        if self.btn_zoom_out.contains_point(x, y) {
            return Some(HitTarget::BtnZoomOut);
        }
        if self.btn_zoom_in.contains_point(x, y) {
            return Some(HitTarget::BtnZoomIn);
        }
        if self.btn_bookmark.contains_point(x, y) {
            return Some(HitTarget::BtnBookmark);
        }
        if self.btn_theme.contains_point(x, y) {
            return Some(HitTarget::BtnTheme);
        }
        if self.search_input.contains_point(x, y) {
            return Some(HitTarget::SearchInput);
        }
        if self.btn_next_hit.contains_point(x, y) {
            return Some(HitTarget::BtnNextHit);
        }

        if sidebar_open && self.sidebar.contains_point(x, y) {
            if self.tab_outline.contains_point(x, y) {
                return Some(HitTarget::TabOutline);
            }
            if self.tab_files.contains_point(x, y) {
                return Some(HitTarget::TabFiles);
            }
            if self.tab_bookmarks.contains_point(x, y) {
                return Some(HitTarget::TabBookmarks);
            }
            if sidebar_tab == SidebarTab::Files && self.btn_refresh_files.contains_point(x, y) {
                return Some(HitTarget::BtnRefreshFiles);
            }
            if self.btn_sb_up.contains_point(x, y) {
                return Some(HitTarget::BtnSidebarUp);
            }
            if self.btn_sb_dn.contains_point(x, y) {
                return Some(HitTarget::BtnSidebarDown);
            }
            let max_rows = visible_sidebar_items.min(SIDEBAR_VISIBLE_ROWS);
            for i in 0..max_rows {
                if self.sidebar_row(i).contains_point(x, y) {
                    return Some(HitTarget::SidebarRow(i));
                }
            }
            return None;
        }

        if self.viewport.contains_point(x, y) {
            return Some(HitTarget::Canvas);
        }
        None
    }
}

// ============================================================================
// Deterministic Zero-Float Page Layout Engine
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualLine {
    pub block_index: usize,
    pub kind: BlockKind,
    pub text: String,
    pub y_offset: i32,
    pub line_height: i32,
    pub font_px: u16,
    pub bold: bool,
    pub indent: i32,
    pub is_first_of_block: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PageLayout {
    pub lines: Vec<VisualLine>,
    pub total_height: i32,
}

pub fn font_metrics_for_zoom(kind: BlockKind, zoom_pct: u16) -> (u16, i32, bool) {
    // Choose crisp baked MDF sizes (12, 14, 16, 20, 24) and generous integer line height.
    match kind {
        BlockKind::Heading1 => match zoom_pct {
            0..=90 => (20, 28, true),
            91..=115 => (24, 32, true),
            _ => (24, 34, true),
        },
        BlockKind::Heading2 => match zoom_pct {
            0..=90 => (16, 24, true),
            91..=115 => (20, 28, true),
            _ => (24, 32, true),
        },
        BlockKind::Heading3 => match zoom_pct {
            0..=90 => (14, 22, true),
            91..=115 => (16, 24, true),
            _ => (20, 28, true),
        },
        BlockKind::CodeLine => match zoom_pct {
            0..=90 => (12, 18, false),
            91..=115 => (12, 19, false),
            _ => (14, 22, false),
        },
        BlockKind::Paragraph | BlockKind::Bullet => match zoom_pct {
            0..=90 => (12, 19, false),
            91..=105 => (14, 22, false),
            106..=135 => (16, 25, false),
            _ => (20, 29, false),
        },
        BlockKind::Rule => (12, 14, false),
        BlockKind::Blank => (12, 10, false),
    }
}

fn approx_char_width(px: u16, bold: bool, is_code: bool) -> i32 {
    if is_code {
        return 8;
    }
    let base = match px {
        0..=12 => 7,
        13..=14 => 8,
        15..=16 => 9,
        17..=20 => 11,
        _ => 13,
    };
    if bold {
        base + 1
    } else {
        base
    }
}

/// Deterministic integer word-wrapper (never splits inside a UTF-8 char).
pub fn wrap_text_chars(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(12);
    if text.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0usize;

    for word in text.split_whitespace() {
        let wlen = word.chars().count();
        if cur_len == 0 {
            if wlen <= limit {
                cur.push_str(word);
                cur_len = wlen;
            } else {
                // Hard-break an overlong token cleanly on char boundaries.
                let mut chunk = String::new();
                let mut clen = 0usize;
                for ch in word.chars() {
                    if clen >= limit {
                        out.push(core::mem::take(&mut chunk));
                        clen = 0;
                    }
                    chunk.push(ch);
                    clen += 1;
                }
                if !chunk.is_empty() {
                    cur = chunk;
                    cur_len = clen;
                }
            }
        } else if cur_len + 1 + wlen <= limit {
            cur.push(' ');
            cur.push_str(word);
            cur_len += 1 + wlen;
        } else {
            out.push(core::mem::take(&mut cur));
            if wlen <= limit {
                cur.push_str(word);
                cur_len = wlen;
            } else {
                let mut chunk = String::new();
                let mut clen = 0usize;
                for ch in word.chars() {
                    if clen >= limit {
                        out.push(core::mem::take(&mut chunk));
                        clen = 0;
                    }
                    chunk.push(ch);
                    clen += 1;
                }
                cur = chunk;
                cur_len = clen;
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn wrap_code_line(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(16);
    if text.is_empty() {
        return alloc::vec![String::new()];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut len = 0usize;
    for ch in text.chars() {
        if len >= limit {
            out.push(core::mem::take(&mut cur));
            len = 0;
        }
        cur.push(ch);
        len += 1;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn build_page_layout(doc: &Document, page_index: usize, body_width: i32, zoom_pct: u16) -> PageLayout {
    let Some(page) = doc.page(page_index) else {
        return PageLayout::default();
    };
    let mut lines = Vec::new();
    let mut y: i32 = 4;

    for (bi, blk) in page.blocks.iter().enumerate() {
        let (px, lh, bold) = font_metrics_for_zoom(blk.kind, zoom_pct);
        match blk.kind {
            BlockKind::Blank => {
                y += lh;
            }
            BlockKind::Rule => {
                lines.push(VisualLine {
                    block_index: bi,
                    kind: BlockKind::Rule,
                    text: String::new(),
                    y_offset: y,
                    line_height: lh,
                    font_px: px,
                    bold: false,
                    indent: 0,
                    is_first_of_block: true,
                });
                y += lh;
            }
            BlockKind::CodeLine => {
                let indent = 12;
                let avail = (body_width - indent * 2).max(120);
                let max_chars = (avail / approx_char_width(px, false, true)).max(18) as usize;
                for (li, seg) in wrap_code_line(&blk.text, max_chars).into_iter().enumerate() {
                    lines.push(VisualLine {
                        block_index: bi,
                        kind: BlockKind::CodeLine,
                        text: seg,
                        y_offset: y,
                        line_height: lh,
                        font_px: px,
                        bold: false,
                        indent,
                        is_first_of_block: li == 0,
                    });
                    y += lh;
                }
            }
            _ => {
                if matches!(blk.kind, BlockKind::Heading1 | BlockKind::Heading2 | BlockKind::Heading3)
                    && !lines.is_empty()
                {
                    y += 6;
                }
                let indent = if blk.kind == BlockKind::Bullet { 18 } else { 0 };
                let avail = (body_width - indent).max(120);
                let max_chars = (avail / approx_char_width(px, bold, false)).max(16) as usize;
                let wrapped = wrap_text_chars(&blk.text, max_chars);
                for (li, seg) in wrapped.into_iter().enumerate() {
                    lines.push(VisualLine {
                        block_index: bi,
                        kind: blk.kind,
                        text: seg,
                        y_offset: y,
                        line_height: lh,
                        font_px: px,
                        bold,
                        indent,
                        is_first_of_block: li == 0,
                    });
                    y += lh;
                }
                if matches!(blk.kind, BlockKind::Heading1 | BlockKind::Heading2) {
                    y += 4;
                } else {
                    y += 2;
                }
            }
        }
    }

    PageLayout {
        lines,
        total_height: y + 12,
    }
}

/// Find all case-insensitive occurrences of `query` inside `haystack` as valid UTF-8 byte ranges.
pub fn find_ci_ranges(haystack: &str, query: &str) -> Vec<(usize, usize)> {
    let q_trimmed = query.trim();
    if q_trimmed.is_empty() || haystack.is_empty() {
        return Vec::new();
    }
    let needle: Vec<char> = q_trimmed.chars().map(|c| c.to_ascii_lowercase()).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let hay_chars: Vec<(usize, char)> = haystack
        .char_indices()
        .map(|(idx, ch)| (idx, ch.to_ascii_lowercase()))
        .collect();
    if hay_chars.len() < needle.len() {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut i = 0usize;
    while i + needle.len() <= hay_chars.len() {
        let mut matched = true;
        for k in 0..needle.len() {
            if hay_chars[i + k].1 != needle[k] {
                matched = false;
                break;
            }
        }
        if matched {
            let start_byte = hay_chars[i].0;
            let end_byte = if i + needle.len() < hay_chars.len() {
                hay_chars[i + needle.len()].0
            } else {
                haystack.len()
            };
            ranges.push((start_byte, end_byte));
            i += needle.len();
        } else {
            i += 1;
        }
    }
    ranges
}

// ============================================================================
// Reader Engine State Machine
// ============================================================================

pub struct ReaderEngine {
    pub doc: Document,
    pub current_page: usize,
    pub scroll_y: i32,
    pub zoom_idx: usize,
    pub sidebar_open: bool,
    pub sidebar_tab: SidebarTab,
    pub sidebar_scroll: usize,
    pub paper_theme: bool,
    pub search_query: String,
    pub search_focused: bool,
    pub search_hits: Vec<SearchHit>,
    pub active_hit: usize,
    pub files: Vec<FileEntry>,
    pub bookmarks: Vec<BookmarkEntry>,
    pub status_msg: String,
    pub status_kind: StatusKind,
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
    pub sem_log: SemanticLogger,
}

impl ReaderEngine {
    pub fn new() -> Self {
        let doc = builtin_welcome_document();
        let guide_size = doc.meta.byte_size as u64;
        let pages = doc.page_count();
        let title = doc.meta.title.clone();
        let files = alloc::vec![FileEntry {
            name: String::from(BUILTIN_GUIDE_NAME),
            path: String::from(BUILTIN_GUIDE_PATH),
            size: guide_size,
            format: DocFormat::Markdown,
            built_in: true,
        }];
        let mut sem_log = SemanticLogger::new("docview");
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
            "docview",
            &format!("doc={} pages={}", title, pages),
        );
        let mut engine = Self {
            doc,
            current_page: 0,
            scroll_y: 0,
            zoom_idx: DEFAULT_ZOOM_IDX,
            sidebar_open: true,
            sidebar_tab: SidebarTab::Outline,
            sidebar_scroll: 0,
            paper_theme: true,
            search_query: String::new(),
            search_focused: false,
            search_hits: Vec::new(),
            active_hit: 0,
            files,
            bookmarks: Vec::new(),
            status_msg: String::from("Loaded FreeModOS Welcome & Keyboard Guide (3 pages)"),
            status_kind: StatusKind::Info,
            hover: None,
            pressed: None,
            sem_log,
        };
        engine.clamp_scroll();
        engine
    }

    pub fn layout(&self) -> Layout {
        Layout::compute(self.sidebar_open)
    }

    pub fn zoom_pct(&self) -> u16 {
        ZOOM_LEVELS[self.zoom_idx.min(ZOOM_LEVELS.len() - 1)]
    }

    pub fn page_count(&self) -> usize {
        self.doc.page_count()
    }

    pub fn set_status(&mut self, kind: StatusKind, msg: impl Into<String>) {
        self.status_kind = kind;
        self.status_msg = msg.into();
    }

    pub fn active_page_layout(&self) -> PageLayout {
        let lay = self.layout();
        let body = lay.page_body_rect(self.zoom_pct());
        build_page_layout(&self.doc, self.current_page, body.width(), self.zoom_pct())
    }

    pub fn max_scroll_y(&self) -> i32 {
        let lay = self.layout();
        let body = lay.page_body_rect(self.zoom_pct());
        let pl = build_page_layout(&self.doc, self.current_page, body.width(), self.zoom_pct());
        (pl.total_height - body.height()).max(0)
    }

    pub fn clamp_scroll(&mut self) {
        let max_y = self.max_scroll_y();
        self.scroll_y = self.scroll_y.clamp(0, max_y);
    }

    pub fn scroll_to_block(&mut self, block_index: usize) {
        let pl = self.active_page_layout();
        if let Some(line) = pl.lines.iter().find(|l| l.block_index == block_index) {
            self.scroll_y = (line.y_offset - 12).max(0);
            self.clamp_scroll();
        } else {
            self.scroll_y = 0;
        }
    }

    pub fn goto_page(&mut self, idx: usize) -> bool {
        let clamped = idx.min(self.page_count().saturating_sub(1));
        let changed = clamped != self.current_page || self.scroll_y != 0;
        self.current_page = clamped;
        self.scroll_y = 0;
        if changed {
            self.set_status(
                StatusKind::Info,
                format!("Page {} of {}", self.current_page + 1, self.page_count()),
            );
        }
        changed
    }

    pub fn prev_page(&mut self) -> bool {
        if self.current_page > 0 {
            self.goto_page(self.current_page - 1)
        } else {
            false
        }
    }

    pub fn next_page(&mut self) -> bool {
        if self.current_page + 1 < self.page_count() {
            self.goto_page(self.current_page + 1)
        } else {
            false
        }
    }

    pub fn scroll_by(&mut self, delta_y: i32) -> bool {
        let max_y = self.max_scroll_y();
        if delta_y > 0 {
            if self.scroll_y < max_y {
                self.scroll_y = (self.scroll_y + delta_y).min(max_y);
                return true;
            } else if self.current_page + 1 < self.page_count() {
                return self.next_page();
            }
        } else if delta_y < 0 {
            if self.scroll_y > 0 {
                self.scroll_y = (self.scroll_y + delta_y).max(0);
                return true;
            } else if self.current_page > 0 {
                self.current_page -= 1;
                self.scroll_y = self.max_scroll_y();
                self.set_status(
                    StatusKind::Info,
                    format!("Page {} of {}", self.current_page + 1, self.page_count()),
                );
                return true;
            }
        }
        false
    }

    pub fn zoom_in(&mut self) -> bool {
        if self.zoom_idx + 1 < ZOOM_LEVELS.len() {
            self.zoom_idx += 1;
            self.clamp_scroll();
            self.set_status(StatusKind::Info, format!("Zoom {}%", self.zoom_pct()));
            true
        } else {
            false
        }
    }

    pub fn zoom_out(&mut self) -> bool {
        if self.zoom_idx > 0 {
            self.zoom_idx -= 1;
            self.clamp_scroll();
            self.set_status(StatusKind::Info, format!("Zoom {}%", self.zoom_pct()));
            true
        } else {
            false
        }
    }

    pub fn zoom_reset(&mut self) -> bool {
        if self.zoom_idx != DEFAULT_ZOOM_IDX {
            self.zoom_idx = DEFAULT_ZOOM_IDX;
            self.clamp_scroll();
            self.set_status(StatusKind::Info, format!("Zoom reset to {}%", self.zoom_pct()));
            true
        } else {
            false
        }
    }

    pub fn set_zoom_pct(&mut self, pct: u16) -> bool {
        let mut best_idx = 0usize;
        let mut best_diff = u16::MAX;
        for (i, &lvl) in ZOOM_LEVELS.iter().enumerate() {
            let d = lvl.abs_diff(pct);
            if d < best_diff {
                best_diff = d;
                best_idx = i;
            }
        }
        let changed = self.zoom_idx != best_idx;
        self.zoom_idx = best_idx;
        self.clamp_scroll();
        self.set_status(StatusKind::Info, format!("Zoom {}%", self.zoom_pct()));
        changed
    }

    pub fn set_sidebar_open(&mut self, open: bool) {
        self.sidebar_open = open;
        self.clamp_scroll();
        self.set_status(
            StatusKind::Info,
            if self.sidebar_open {
                "Sidebar shown"
            } else {
                "Sidebar hidden (full-width reading)"
            },
        );
    }

    pub fn set_paper_theme(&mut self, paper: bool) {
        self.paper_theme = paper;
        self.set_status(
            StatusKind::Info,
            if self.paper_theme {
                "Reading theme: Paper Light"
            } else {
                "Reading theme: Dark Slate"
            },
        );
    }

    pub fn scroll_to_y(&mut self, y: i32) -> bool {
        let clamped = y.clamp(0, self.max_scroll_y());
        if self.scroll_y == clamped {
            return false;
        }
        self.scroll_y = clamped;
        true
    }

    pub fn export_plain_text(&self, page_only: bool) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "# {} [{}]\n",
            self.doc.meta.title,
            self.doc.meta.format.short_label()
        ));
        if !self.doc.meta.author.is_empty() {
            out.push_str(&format!("Author: {}\n", self.doc.meta.author));
        }
        out.push_str(&format!("Source: {}\n\n", self.doc.meta.source_path));
        let range = if page_only {
            self.current_page..=(self.current_page.min(self.page_count().saturating_sub(1)))
        } else {
            0..=self.page_count().saturating_sub(1)
        };
        for pi in range {
            if let Some(page) = self.doc.page(pi) {
                out.push_str(&format!("=== Page {} / {} ===\n", pi + 1, self.page_count()));
                for blk in &page.blocks {
                    match blk.kind {
                        BlockKind::Heading1 => out.push_str(&format!("# {}\n", blk.text)),
                        BlockKind::Heading2 => out.push_str(&format!("## {}\n", blk.text)),
                        BlockKind::Heading3 => out.push_str(&format!("### {}\n", blk.text)),
                        BlockKind::Bullet => out.push_str(&format!("- {}\n", blk.text)),
                        BlockKind::CodeLine => out.push_str(&format!("    {}\n", blk.text)),
                        BlockKind::Rule => out.push_str("---\n"),
                        BlockKind::Blank => out.push('\n'),
                        BlockKind::Paragraph => out.push_str(&format!("{}\n", blk.text)),
                    }
                }
                out.push('\n');
            }
        }
        out
    }

    pub fn format_print_spool(&self, page_only: Option<usize>) -> String {
        let mut out = String::new();
        out.push_str("========================================================================\n");
        out.push_str(&format!(
            "  DOCVIEW PRINT JOB  |  {} ({})\n",
            self.doc.meta.title,
            self.doc.meta.format.short_label()
        ));
        out.push_str("========================================================================\n\n");
        let range = match page_only {
            Some(p) => {
                let idx = p.min(self.page_count().saturating_sub(1));
                idx..=idx
            }
            None => 0..=self.page_count().saturating_sub(1),
        };
        for pi in range {
            if let Some(page) = self.doc.page(pi) {
                out.push_str(&format!(
                    "--- Page {} of {} ---\n",
                    pi + 1,
                    self.page_count()
                ));
                for blk in &page.blocks {
                    match blk.kind {
                        BlockKind::Rule => out.push_str("------------------------------------------------------------\n"),
                        BlockKind::Blank => out.push('\n'),
                        BlockKind::Bullet => out.push_str(&format!("  * {}\n", blk.text)),
                        BlockKind::CodeLine => out.push_str(&format!("    {}\n", blk.text)),
                        _ => out.push_str(&format!("{}\n", blk.text)),
                    }
                }
                out.push('\n');
            }
        }
        out
    }

    pub fn status_summary(&self) -> String {
        format!(
            "{} [{}] | p.{}/{} | {}% | {} | hits:{} | y={}/{}",
            self.doc.meta.title,
            self.doc.meta.format.short_label(),
            self.current_page + 1,
            self.page_count(),
            self.zoom_pct(),
            if self.paper_theme { "Paper" } else { "Dark" },
            self.search_hits.len(),
            self.scroll_y,
            self.max_scroll_y()
        )
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_open = !self.sidebar_open;
        self.clamp_scroll();
        self.set_status(
            StatusKind::Info,
            if self.sidebar_open {
                "Sidebar shown"
            } else {
                "Sidebar hidden (full-width reading)"
            },
        );
    }

    pub fn set_sidebar_tab(&mut self, tab: SidebarTab) {
        self.sidebar_open = true;
        self.sidebar_tab = tab;
        self.sidebar_scroll = 0;
        let label = match tab {
            SidebarTab::Outline => "Outline",
            SidebarTab::Files => "Files",
            SidebarTab::Bookmarks => "Bookmarks",
        };
        self.set_status(StatusKind::Info, format!("Sidebar: {}", label));
    }

    pub fn toggle_theme(&mut self) {
        self.paper_theme = !self.paper_theme;
        self.set_status(
            StatusKind::Info,
            if self.paper_theme {
                "Reading theme: Paper Light"
            } else {
                "Reading theme: Dark Slate"
            },
        );
    }

    pub fn is_current_page_bookmarked(&self) -> bool {
        self.bookmarks.iter().any(|b| {
            b.doc_path == self.doc.meta.source_path && b.page_index == self.current_page
        })
    }

    pub fn toggle_bookmark(&mut self) {
        if let Some(pos) = self.bookmarks.iter().position(|b| {
            b.doc_path == self.doc.meta.source_path && b.page_index == self.current_page
        }) {
            self.bookmarks.remove(pos);
            self.set_status(
                StatusKind::Info,
                format!("Removed bookmark on page {}", self.current_page + 1),
            );
            return;
        }
        if self.bookmarks.len() >= MAX_BOOKMARKS {
            self.set_status(StatusKind::Warning, "Bookmark limit reached (64)");
            return;
        }
        let snippet = self
            .doc
            .page(self.current_page)
            .and_then(|p| p.blocks.iter().find(|b| !b.text.trim().is_empty()))
            .map(|b| {
                let mut s = String::new();
                for (i, ch) in b.text.trim().chars().enumerate() {
                    if i >= 24 {
                        s.push_str("...");
                        break;
                    }
                    s.push(ch);
                }
                s
            })
            .unwrap_or_else(|| format!("Page {}", self.current_page + 1));
        self.bookmarks.push(BookmarkEntry {
            doc_path: self.doc.meta.source_path.clone(),
            doc_title: self.doc.meta.title.clone(),
            page_index: self.current_page,
            label: format!("P{}: {}", self.current_page + 1, snippet),
        });
        self.set_status(
            StatusKind::Success,
            format!("Bookmarked page {}", self.current_page + 1),
        );
    }

    pub fn current_doc_bookmarks(&self) -> Vec<&BookmarkEntry> {
        self.bookmarks
            .iter()
            .filter(|b| b.doc_path == self.doc.meta.source_path)
            .collect()
    }

    pub fn sidebar_item_count(&self) -> usize {
        match self.sidebar_tab {
            SidebarTab::Outline => self.doc.outline.len(),
            SidebarTab::Files => self.files.len(),
            SidebarTab::Bookmarks => self.current_doc_bookmarks().len(),
        }
    }

    pub fn scroll_sidebar(&mut self, delta: isize) -> bool {
        let total = self.sidebar_item_count();
        let max_off = total.saturating_sub(SIDEBAR_VISIBLE_ROWS);
        let next = if delta < 0 {
            self.sidebar_scroll.saturating_sub((-delta) as usize)
        } else {
            (self.sidebar_scroll + delta as usize).min(max_off)
        };
        if next != self.sidebar_scroll {
            self.sidebar_scroll = next;
            true
        } else {
            false
        }
    }

    pub fn set_search_query(&mut self, query: &str) {
        let mut clean = String::new();
        for ch in query.chars() {
            if ch == '\n' || ch == '\r' || ch == '\t' || (ch as u32) < 0x20 || (ch as u32) == 0x7F {
                continue;
            }
            if clean.len() + ch.len_utf8() > MAX_SEARCH_QUERY {
                break;
            }
            clean.push(ch);
        }
        self.search_query = clean;
        self.recompute_search_hits(true);
    }

    pub fn handle_search_char(&mut self, ch: u8) -> bool {
        match ch {
            0x08 | 0x7F => {
                if self.search_query.pop().is_some() {
                    self.recompute_search_hits(true);
                    return true;
                }
                false
            }
            b'\r' | b'\n' => self.next_search_hit(),
            0x20..=0x7E => {
                if self.search_query.len() < MAX_SEARCH_QUERY {
                    self.search_query.push(ch as char);
                    self.recompute_search_hits(true);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    pub fn recompute_search_hits(&mut self, jump_to_match: bool) {
        self.search_hits.clear();
        self.active_hit = 0;
        let q = self.search_query.trim();
        if q.is_empty() {
            return;
        }
        for (pi, page) in self.doc.pages.iter().enumerate() {
            for (bi, blk) in page.blocks.iter().enumerate() {
                let ranges = find_ci_ranges(&blk.text, q);
                for occ in 0..ranges.len() {
                    self.search_hits.push(SearchHit {
                        page_index: pi,
                        block_index: bi,
                        occurrence_in_block: occ,
                    });
                }
            }
        }
        if self.search_hits.is_empty() {
            self.set_status(StatusKind::Warning, format!("No matches for \"{}\"", q));
        } else {
            let best = self
                .search_hits
                .iter()
                .position(|h| h.page_index >= self.current_page)
                .unwrap_or(0);
            self.active_hit = best;
            if jump_to_match {
                self.jump_to_active_hit();
            }
        }
    }

    fn jump_to_active_hit(&mut self) {
        if let Some(hit) = self.search_hits.get(self.active_hit).copied() {
            self.current_page = hit.page_index.min(self.page_count().saturating_sub(1));
            self.scroll_to_block(hit.block_index);
            self.set_status(
                StatusKind::Success,
                format!(
                    "Match {} of {} on page {}",
                    self.active_hit + 1,
                    self.search_hits.len(),
                    self.current_page + 1
                ),
            );
        }
    }

    pub fn next_search_hit(&mut self) -> bool {
        if self.search_hits.is_empty() {
            return false;
        }
        self.active_hit = (self.active_hit + 1) % self.search_hits.len();
        self.jump_to_active_hit();
        true
    }

    pub fn prev_search_hit(&mut self) -> bool {
        if self.search_hits.is_empty() {
            return false;
        }
        self.active_hit = if self.active_hit == 0 {
            self.search_hits.len() - 1
        } else {
            self.active_hit - 1
        };
        self.jump_to_active_hit();
        true
    }

    pub fn search_counter_text(&self) -> String {
        if self.search_query.trim().is_empty() {
            String::from("Find")
        } else if self.search_hits.is_empty() {
            String::from("0/0")
        } else {
            format!("{}/{}", self.active_hit + 1, self.search_hits.len())
        }
    }

    pub fn refresh_home_files(&mut self, discovered: &[(String, String, u64)]) {
        let mut next = Vec::with_capacity(discovered.len() + 1);
        next.push(FileEntry {
            name: String::from(BUILTIN_GUIDE_NAME),
            path: String::from(BUILTIN_GUIDE_PATH),
            size: builtin_welcome_document().meta.byte_size as u64,
            format: DocFormat::Markdown,
            built_in: true,
        });
        for (name, path, size) in discovered {
            let lower = name.to_ascii_lowercase();
            let format = if lower.ends_with(".pdf") {
                DocFormat::Pdf
            } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
                DocFormat::Markdown
            } else {
                DocFormat::PlainText
            };
            if !next.iter().any(|e| e.path == *path) {
                next.push(FileEntry {
                    name: name.clone(),
                    path: path.clone(),
                    size: *size,
                    format,
                    built_in: false,
                });
            }
        }
        self.files = next;
        if self.sidebar_tab == SidebarTab::Files {
            self.sidebar_scroll = 0;
        }
    }

    pub fn load_builtin_welcome(&mut self) {
        self.doc = builtin_welcome_document();
        self.current_page = 0;
        self.scroll_y = 0;
        self.sidebar_scroll = 0;
        self.recompute_search_hits(false);
        self.set_status(
            StatusKind::Success,
            format!("Opened {} ({} pages)", self.doc.meta.title, self.page_count()),
        );
    }

    pub fn load_bytes(&mut self, name: &str, source_path: &str, data: &[u8]) {
        self.doc = parse_document(name, source_path, data);
        self.current_page = 0;
        self.scroll_y = 0;
        self.sidebar_scroll = 0;
        self.recompute_search_hits(false);
        self.set_status(
            StatusKind::Success,
            format!(
                "Opened {} [{} | {} pages]",
                self.doc.meta.title,
                self.doc.meta.format.short_label(),
                self.page_count()
            ),
        );
    }

    pub fn activate_sidebar_item(&mut self, abs_index: usize) -> Option<PendingIo> {
        match self.sidebar_tab {
            SidebarTab::Outline => {
                if let Some(item) = self.doc.outline.get(abs_index).cloned() {
                    self.current_page = item.page_index.min(self.page_count().saturating_sub(1));
                    self.scroll_to_block(item.block_index);
                    self.set_status(
                        StatusKind::Info,
                        format!("Jumped to \"{}\" (p.{})", item.title, self.current_page + 1),
                    );
                }
                None
            }
            SidebarTab::Files => {
                let entry = self.files.get(abs_index)?.clone();
                if entry.built_in {
                    self.load_builtin_welcome();
                    None
                } else {
                    Some(PendingIo::LoadFile {
                        name: entry.name,
                        path: entry.path,
                    })
                }
            }
            SidebarTab::Bookmarks => {
                let target_page = self
                    .current_doc_bookmarks()
                    .get(abs_index)
                    .map(|b| b.page_index);
                if let Some(pg) = target_page {
                    self.goto_page(pg);
                }
                None
            }
        }
    }

    pub fn handle_click(&mut self, target: HitTarget) -> Option<PendingIo> {
        if target != HitTarget::SearchInput {
            self.search_focused = false;
        }
        match target {
            HitTarget::BtnToggleOutline => {
                self.toggle_sidebar();
                None
            }
            HitTarget::BtnPrevPage => {
                self.prev_page();
                None
            }
            HitTarget::BtnNextPage => {
                self.next_page();
                None
            }
            HitTarget::BtnZoomOut => {
                self.zoom_out();
                None
            }
            HitTarget::BtnZoomIn => {
                self.zoom_in();
                None
            }
            HitTarget::BtnBookmark => {
                self.toggle_bookmark();
                None
            }
            HitTarget::BtnTheme => {
                self.toggle_theme();
                None
            }
            HitTarget::SearchInput => {
                self.search_focused = true;
                self.set_status(StatusKind::Info, "Type to search document (Enter = Next Hit)");
                None
            }
            HitTarget::BtnNextHit => {
                self.next_search_hit();
                None
            }
            HitTarget::TabOutline => {
                self.set_sidebar_tab(SidebarTab::Outline);
                None
            }
            HitTarget::TabFiles => {
                self.set_sidebar_tab(SidebarTab::Files);
                None
            }
            HitTarget::TabBookmarks => {
                self.set_sidebar_tab(SidebarTab::Bookmarks);
                None
            }
            HitTarget::BtnRefreshFiles => {
                self.set_status(StatusKind::Info, "Scanning /home for documents...");
                Some(PendingIo::RefreshFiles)
            }
            HitTarget::SidebarRow(vis) => {
                let abs = self.sidebar_scroll + vis;
                self.activate_sidebar_item(abs)
            }
            HitTarget::BtnSidebarUp => {
                self.scroll_sidebar(-3);
                None
            }
            HitTarget::BtnSidebarDown => {
                self.scroll_sidebar(3);
                None
            }
            HitTarget::Canvas => None,
        }
    }

    /// Handle printable ASCII shortcut when search box is NOT focused.
    pub fn handle_shortcut_ascii(&mut self, ch: u8, ctrl: bool) -> (bool, Option<PendingIo>) {
        let lower = ch.to_ascii_lowercase();
        if ctrl {
            return match lower {
                b'f' => {
                    self.search_focused = true;
                    self.set_status(StatusKind::Info, "Search focused");
                    (true, None)
                }
                b'b' => {
                    self.toggle_bookmark();
                    (true, None)
                }
                b'0' => (self.zoom_reset(), None),
                b'=' | b'+' => (self.zoom_in(), None),
                b'-' => (self.zoom_out(), None),
                _ => (false, None),
            };
        }
        match ch {
            b'/' => {
                self.search_focused = true;
                self.set_status(StatusKind::Info, "Search focused");
                (true, None)
            }
            b'+' | b'=' => (self.zoom_in(), None),
            b'-' | b'_' => (self.zoom_out(), None),
            b'0' => (self.zoom_reset(), None),
            b'b' | b'B' => {
                self.toggle_bookmark();
                (true, None)
            }
            b'o' | b'O' => {
                self.toggle_sidebar();
                (true, None)
            }
            b't' | b'T' => {
                self.toggle_theme();
                (true, None)
            }
            b'n' => (self.next_search_hit(), None),
            b'N' => (self.prev_search_hit(), None),
            b'r' | b'R' => {
                self.set_status(StatusKind::Info, "Refreshing /home documents...");
                (true, Some(PendingIo::RefreshFiles))
            }
            b' ' => (self.scroll_by(180), None),
            _ => (false, None),
        }
    }

    pub fn active_page_preview_text(&self) -> String {
        let mut out = String::new();
        if let Some(page) = self.doc.page(self.current_page) {
            for blk in &page.blocks {
                let t = blk.text.trim();
                if t.is_empty() {
                    continue;
                }
                if !out.is_empty() {
                    out.push_str(" | ");
                }
                out.push_str(t);
                if out.len() >= 96 {
                    break;
                }
            }
        }
        out
    }
}

impl Default for ReaderEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_state_loads_three_page_welcome_guide() {
        let eng = ReaderEngine::new();
        assert_eq!(eng.page_count(), 3);
        assert_eq!(eng.current_page, 0);
        assert_eq!(eng.zoom_pct(), 100);
        assert!(eng.sidebar_open);
        assert!(eng.paper_theme);
        assert_eq!(eng.sidebar_tab, SidebarTab::Outline);
        assert!(eng.doc.outline.len() >= 6);
    }

    #[test]
    fn page_navigation_and_zoom_bounds() {
        let mut eng = ReaderEngine::new();
        assert!(!eng.prev_page());
        assert!(eng.next_page());
        assert_eq!(eng.current_page, 1);
        assert!(eng.next_page());
        assert_eq!(eng.current_page, 2);
        assert!(!eng.next_page());
        assert!(eng.prev_page());
        assert_eq!(eng.current_page, 1);

        for _ in 0..10 {
            eng.zoom_in();
        }
        assert_eq!(eng.zoom_pct(), 150);
        for _ in 0..10 {
            eng.zoom_out();
        }
        assert_eq!(eng.zoom_pct(), 75);
        assert!(eng.zoom_reset());
        assert_eq!(eng.zoom_pct(), 100);
    }

    #[test]
    fn live_search_finds_hits_and_cycles_pages() {
        let mut eng = ReaderEngine::new();
        eng.set_search_query("FlateDecode");
        assert!(!eng.search_hits.is_empty());
        assert_eq!(eng.active_hit, 0);
        assert_eq!(eng.search_counter_text(), format!("1/{}", eng.search_hits.len()));

        eng.set_search_query("Paper Light");
        assert!(eng.search_hits.len() >= 2);
        let first_pg = eng.current_page;
        assert!(eng.next_search_hit());
        assert_eq!(eng.active_hit, 1);
        assert!(eng.current_page >= first_pg || eng.search_hits.len() > 1);
        assert!(eng.prev_search_hit());
        assert_eq!(eng.active_hit, 0);
    }

    #[test]
    fn bookmarks_toggle_and_jump_via_sidebar() {
        let mut eng = ReaderEngine::new();
        eng.goto_page(2);
        assert!(!eng.is_current_page_bookmarked());
        eng.toggle_bookmark();
        assert!(eng.is_current_page_bookmarked());
        assert_eq!(eng.current_doc_bookmarks().len(), 1);

        eng.goto_page(0);
        eng.set_sidebar_tab(SidebarTab::Bookmarks);
        eng.activate_sidebar_item(0);
        assert_eq!(eng.current_page, 2);

        eng.toggle_bookmark();
        assert!(!eng.is_current_page_bookmarked());
    }

    #[test]
    fn outline_click_jumps_to_heading_page() {
        let mut eng = ReaderEngine::new();
        let target_idx = eng
            .doc
            .outline
            .iter()
            .position(|o| o.page_index == 2)
            .expect("page 3 outline entry");
        eng.activate_sidebar_item(target_idx);
        assert_eq!(eng.current_page, 2);
    }

    #[test]
    fn files_tab_lists_home_docs_and_requests_load() {
        let mut eng = ReaderEngine::new();
        eng.refresh_home_files(&[
            (String::from("manual.pdf"), String::from("/home/manual.pdf"), 4096),
            (String::from("notes.md"), String::from("/home/notes.md"), 512),
        ]);
        assert_eq!(eng.files.len(), 3);
        eng.set_sidebar_tab(SidebarTab::Files);
        let op = eng.activate_sidebar_item(1);
        assert_eq!(
            op,
            Some(PendingIo::LoadFile {
                name: String::from("manual.pdf"),
                path: String::from("/home/manual.pdf")
            })
        );
    }

    #[test]
    fn theme_and_sidebar_layout_hit_testing_stay_in_bounds() {
        let mut eng = ReaderEngine::new();
        let lay_open = eng.layout();
        assert_eq!(
            lay_open.hit_test(
                lay_open.btn_theme.left + 4,
                lay_open.btn_theme.top + 4,
                true,
                SidebarTab::Outline,
                5
            ),
            Some(HitTarget::BtnTheme)
        );
        assert_eq!(
            lay_open.hit_test(
                lay_open.tab_files.left + 4,
                lay_open.tab_files.top + 4,
                true,
                SidebarTab::Outline,
                5
            ),
            Some(HitTarget::TabFiles)
        );
        eng.toggle_theme();
        assert!(!eng.paper_theme);
        eng.toggle_sidebar();
        assert!(!eng.sidebar_open);
        let lay_closed = eng.layout();
        assert!(lay_closed.viewport.width() > lay_open.viewport.width());
    }

    #[test]
    fn ci_search_handles_utf8_without_panicking() {
        let ranges = find_ci_ranges("Hello FreeModOS — 문서 뷰어 docview!", "DOCVIEW");
        assert_eq!(ranges.len(), 1);
        let (s, e) = ranges[0];
        assert_eq!(&"Hello FreeModOS — 문서 뷰어 docview!"[s..e], "docview");
    }

    #[test]
    fn shortcuts_and_scroll_step_across_pages_cleanly() {
        let mut eng = ReaderEngine::new();
        let (changed, op) = eng.handle_shortcut_ascii(b't', false);
        assert!(changed);
        assert!(op.is_none());
        assert!(!eng.paper_theme);

        let (changed, op) = eng.handle_shortcut_ascii(b'r', false);
        assert!(changed);
        assert_eq!(op, Some(PendingIo::RefreshFiles));

        let (changed, _) = eng.handle_shortcut_ascii(b'/', false);
        assert!(changed);
        assert!(eng.search_focused);
        assert!(eng.handle_search_char(b'P'));
        assert!(eng.handle_search_char(b'D'));
        assert!(eng.handle_search_char(b'F'));
        assert_eq!(eng.search_query, "PDF");
        assert!(!eng.search_hits.is_empty());
        assert!(eng.handle_search_char(0x7F));
        assert_eq!(eng.search_query, "PD");

        // Scroll past bottom advances page smoothly
        eng.goto_page(0);
        for _ in 0..20 {
            eng.scroll_by(120);
        }
        assert_eq!(eng.current_page, 2);
        // Scroll back up past top returns to page 0
        for _ in 0..20 {
            eng.scroll_by(-120);
        }
        assert_eq!(eng.current_page, 0);
        assert_eq!(eng.scroll_y, 0);
    }

    #[test]
    fn load_flate_pdf_into_engine_supports_search_and_outline() {
        let stream = b"BT /F1 20 Tf 72 720 Td (FreeModOS Manual) Tj /F1 12 Tf 0 -22 Td (Compressed stream verified.) Tj ET";
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(stream, 6);
        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n");
        pdf.extend_from_slice(b"2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n");
        pdf.extend_from_slice(b"3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R >> endobj\n");
        pdf.extend_from_slice(
            format!("4 0 obj << /Filter /FlateDecode /Length {} >>\nstream\n", compressed.len())
                .as_bytes(),
        );
        pdf.extend_from_slice(&compressed);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
        pdf.extend_from_slice(b"5 0 obj << /Title (System Manual) /Author (Core Team) >> endobj\n");
        pdf.extend_from_slice(b"trailer << /Root 1 0 R /Info 5 0 R >>\n%%EOF\n");

        let mut eng = ReaderEngine::new();
        eng.load_bytes("manual.pdf", "/home/manual.pdf", &pdf);
        assert_eq!(eng.doc.meta.format, DocFormat::Pdf);
        assert_eq!(eng.doc.meta.title, "System Manual");
        assert_eq!(eng.doc.meta.author, "Core Team");
        assert_eq!(eng.page_count(), 1);
        eng.set_search_query("verified");
        assert_eq!(eng.search_hits.len(), 1);
    }
}
