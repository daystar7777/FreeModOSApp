//! Pure `no_std + alloc` rich document editing engine, deterministic A4 paper layout,
//! Find & Replace, multi-level Undo/Redo, and FsBackend I/O for WordStudio Pro.
//!
//! Compiles identically on both host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::Rect;
use studio_io::FsBackend;

use crate::docx::{
    export_html, export_markdown, export_pdf, parse_docx, parse_markdown, parse_plain_text,
    write_docx,
};
#[cfg(not(target_os = "none"))]
use crate::docx::export_plain_text;
use crate::model::{
    clamp_char_boundary, color_label, next_char_boundary, next_palette_color, prev_char_boundary,
    Align, DocBlock, Document, OutlineItem, ParaStyle, Paragraph, RunFormat, TableBlock,
    MAX_BLOCKS,
};

// ===========================================================================
// Window & Layout Constants (900 x 600 at (62, 48), strictly integer math)
// ===========================================================================

pub const WIN_W: u32 = 900;
pub const WIN_H: u32 = 600;
pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;

pub const RIBBON1_TOP: i32 = 32;
pub const RIBBON1_H: i32 = 36;
pub const RIBBON2_TOP: i32 = 68;
pub const RIBBON2_H: i32 = 34;
pub const FINDBAR_TOP: i32 = 102;
pub const FINDBAR_H: i32 = 34;
pub const STATUSBAR_H: i32 = 26;
pub const STATUSBAR_TOP: i32 = WIN_H as i32 - STATUSBAR_H; // 574

pub const SIDEBAR_W: i32 = 200;
pub const SIDEBAR_TAB_H: i32 = 30;
pub const SIDEBAR_ROW_H: i32 = 28;
pub const MAX_SIDEBAR_ROWS: usize = 12;

pub const SCROLLBAR_W: i32 = 11;
pub const PAPER_W: i32 = 620;
pub const PAPER_MARGIN_X: i32 = 40;
pub const PAPER_CONTENT_W: i32 = PAPER_W - PAPER_MARGIN_X * 2; // 540
pub const PAPER_TOP_PAD: i32 = 38;
pub const PAPER_BOTTOM_PAD: i32 = 44;
pub const PAPER_OUTER_PAD_Y: i32 = 16;

pub const MAX_UNDO: usize = 48;
pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_INPUT_BYTES: usize = 128;

// ===========================================================================
// UI Identifiers & Hit Targets (Single Source of Truth for ui.rs & semantic.rs)
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ribbon1Btn {
    New,
    OpenHome,
    SaveDocx,
    ExportPdf,
    ExportMd,
    Undo,
    Redo,
    Find,
    Theme,
}

impl Ribbon1Btn {
    pub const ALL: [Self; 9] = [
        Self::New,
        Self::OpenHome,
        Self::SaveDocx,
        Self::ExportPdf,
        Self::ExportMd,
        Self::Undo,
        Self::Redo,
        Self::Find,
        Self::Theme,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ribbon2Btn {
    Normal,
    H1,
    H2,
    H3,
    Quote,
    Code,
    Bold,
    Italic,
    Underline,
    Color,
    Bullet,
    Numbered,
    Align,
    InsertTable,
    AddRow,
    AddCol,
    DelRow,
    PageBreak,
}

impl Ribbon2Btn {
    pub const ALL: [Self; 18] = [
        Self::Normal,
        Self::H1,
        Self::H2,
        Self::H3,
        Self::Quote,
        Self::Code,
        Self::Bold,
        Self::Italic,
        Self::Underline,
        Self::Color,
        Self::Bullet,
        Self::Numbered,
        Self::Align,
        Self::InsertTable,
        Self::AddRow,
        Self::AddCol,
        Self::DelRow,
        Self::PageBreak,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Outline,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaperTheme {
    PaperLight,
    StudioDark,
}

impl PaperTheme {
    pub fn toggle(self) -> Self {
        match self {
            Self::PaperLight => Self::StudioDark,
            Self::StudioDark => Self::PaperLight,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PaperLight => "Paper",
            Self::StudioDark => "Dark",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Editor,
    PathInput,
    FindInput,
    ReplaceInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Ribbon1(Ribbon1Btn),
    PathInput,
    Ribbon2(Ribbon2Btn),
    FindInput,
    ReplaceInput,
    FindNext,
    ReplaceOne,
    ReplaceAll,
    FindClose,
    SidebarTab(SidebarTab),
    SidebarRefresh,
    OutlineRow(usize),
    FileRow(usize),
    PaperCanvas,
    Scrollbar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeFileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub kind_badge: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DocCursor {
    pub block: usize,
    pub offset: usize,
    pub cell_row: usize,
    pub cell_col: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindMatch {
    pub block_idx: usize,
    pub cell_row: usize,
    pub cell_col: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone)]
struct UndoSnapshot {
    doc: Document,
    cursor: DocCursor,
}

// ===========================================================================
// Layout Geometry
// ===========================================================================

pub struct Layout;

impl Layout {
    pub fn app_control_rect() -> Rect {
        Rect::from_xywh(0, 0, WIN_W as i32, RIBBON1_TOP)
    }

    pub fn ribbon1_bar() -> Rect {
        Rect::from_xywh(1, RIBBON1_TOP, WIN_W as i32 - 2, RIBBON1_H)
    }

    pub fn ribbon2_bar() -> Rect {
        Rect::from_xywh(1, RIBBON2_TOP, WIN_W as i32 - 2, RIBBON2_H)
    }

    pub fn ribbon1_btn(btn: Ribbon1Btn) -> Rect {
        let y = RIBBON1_TOP + 5;
        let h = 26;
        let (x, w) = match btn {
            Ribbon1Btn::New => (10, 42),
            Ribbon1Btn::OpenHome => (56, 46),
            Ribbon1Btn::SaveDocx => (106, 76),
            Ribbon1Btn::ExportPdf => (186, 76),
            Ribbon1Btn::ExportMd => (266, 72),
            Ribbon1Btn::Undo => (348, 44),
            Ribbon1Btn::Redo => (396, 44),
            Ribbon1Btn::Find => (444, 44),
            Ribbon1Btn::Theme => (492, 60),
        };
        Rect::from_xywh(x, y, w, h)
    }

    pub fn path_input_rect() -> Rect {
        Rect::from_xywh(558, RIBBON1_TOP + 5, 332, 26)
    }

    pub fn ribbon2_btn(btn: Ribbon2Btn) -> Rect {
        let y = RIBBON2_TOP + 5;
        let h = 24;
        let (x, w) = match btn {
            Ribbon2Btn::Normal => (10, 56),
            Ribbon2Btn::H1 => (70, 32),
            Ribbon2Btn::H2 => (106, 32),
            Ribbon2Btn::H3 => (142, 32),
            Ribbon2Btn::Quote => (178, 48),
            Ribbon2Btn::Code => (230, 44),
            Ribbon2Btn::Bold => (284, 28),
            Ribbon2Btn::Italic => (316, 28),
            Ribbon2Btn::Underline => (348, 28),
            Ribbon2Btn::Color => (380, 48),
            Ribbon2Btn::Bullet => (438, 48),
            Ribbon2Btn::Numbered => (490, 40),
            Ribbon2Btn::Align => (534, 54),
            Ribbon2Btn::InsertTable => (598, 60),
            Ribbon2Btn::AddRow => (662, 50),
            Ribbon2Btn::AddCol => (716, 48),
            Ribbon2Btn::DelRow => (768, 48),
            Ribbon2Btn::PageBreak => (820, 70),
        };
        Rect::from_xywh(x, y, w, h)
    }

    pub fn find_bar() -> Rect {
        Rect::from_xywh(1, FINDBAR_TOP, WIN_W as i32 - 2, FINDBAR_H)
    }

    pub fn find_input_rect() -> Rect {
        Rect::from_xywh(50, FINDBAR_TOP + 5, 218, 24)
    }

    pub fn find_matches_rect() -> Rect {
        Rect::from_xywh(272, FINDBAR_TOP + 5, 76, 24)
    }

    pub fn replace_input_rect() -> Rect {
        Rect::from_xywh(412, FINDBAR_TOP + 5, 200, 24)
    }

    pub fn find_next_rect() -> Rect {
        Rect::from_xywh(618, FINDBAR_TOP + 5, 52, 24)
    }

    pub fn replace_one_rect() -> Rect {
        Rect::from_xywh(674, FINDBAR_TOP + 5, 68, 24)
    }

    pub fn replace_all_rect() -> Rect {
        Rect::from_xywh(746, FINDBAR_TOP + 5, 64, 24)
    }

    pub fn find_close_rect() -> Rect {
        Rect::from_xywh(858, FINDBAR_TOP + 5, 30, 24)
    }

    pub fn body_top(find_open: bool) -> i32 {
        if find_open {
            FINDBAR_TOP + FINDBAR_H
        } else {
            RIBBON2_TOP + RIBBON2_H
        }
    }

    pub fn sidebar_rect(find_open: bool) -> Rect {
        let top = Self::body_top(find_open);
        Rect::new(1, top, 1 + SIDEBAR_W, STATUSBAR_TOP)
    }

    pub fn sidebar_tab_rect(tab: SidebarTab, find_open: bool) -> Rect {
        let top = Self::body_top(find_open) + 3;
        match tab {
            SidebarTab::Outline => Rect::from_xywh(5, top, 94, 24),
            SidebarTab::Files => Rect::from_xywh(103, top, 94, 24),
        }
    }

    pub fn sidebar_refresh_rect(find_open: bool) -> Rect {
        let top = Self::body_top(find_open) + SIDEBAR_TAB_H + 4;
        Rect::from_xywh(8, top, SIDEBAR_W - 16, 24)
    }

    pub fn sidebar_list_top(tab: SidebarTab, find_open: bool) -> i32 {
        let base = Self::body_top(find_open) + SIDEBAR_TAB_H + 4;
        match tab {
            SidebarTab::Outline => base,
            SidebarTab::Files => base + 28,
        }
    }

    pub fn sidebar_list_rect(tab: SidebarTab, find_open: bool) -> Rect {
        let top = Self::sidebar_list_top(tab, find_open);
        Rect::new(4, top, SIDEBAR_W - 2, STATUSBAR_TOP - 2)
    }

    pub fn sidebar_row_rect(tab: SidebarTab, find_open: bool, slot: usize) -> Rect {
        let top = Self::sidebar_list_top(tab, find_open) + (slot as i32) * SIDEBAR_ROW_H;
        Rect::from_xywh(6, top, SIDEBAR_W - 12, SIDEBAR_ROW_H - 2)
    }

    pub fn viewport_rect(find_open: bool) -> Rect {
        let top = Self::body_top(find_open);
        Rect::new(1 + SIDEBAR_W, top, WIN_W as i32 - 1 - SCROLLBAR_W, STATUSBAR_TOP)
    }

    pub fn scrollbar_rect(find_open: bool) -> Rect {
        let top = Self::body_top(find_open);
        Rect::new(WIN_W as i32 - 1 - SCROLLBAR_W, top, WIN_W as i32 - 1, STATUSBAR_TOP)
    }

    pub fn paper_left(find_open: bool) -> i32 {
        let vp = Self::viewport_rect(find_open);
        vp.left + ((vp.width() - PAPER_W) / 2).max(8)
    }

    pub fn statusbar_rect() -> Rect {
        Rect::from_xywh(1, STATUSBAR_TOP, WIN_W as i32 - 2, STATUSBAR_H - 1)
    }

    pub fn status_left_rect() -> Rect {
        Rect::from_xywh(8, STATUSBAR_TOP + 3, 410, STATUSBAR_H - 6)
    }

    pub fn status_right_rect() -> Rect {
        Rect::from_xywh(424, STATUSBAR_TOP + 3, 468, STATUSBAR_H - 6)
    }
}

// ===========================================================================
// Deterministic Paper Layout Engine
// ===========================================================================

#[derive(Debug, Clone)]
pub struct WrappedLine {
    pub byte_start: usize,
    pub byte_end: usize,
    pub y: i32,
    pub width_est: i32,
}

#[derive(Debug, Clone)]
pub enum BlockLayoutKind {
    Paragraph {
        lines: Vec<WrappedLine>,
        line_h: i32,
        indent_x: i32,
        prefix_w: i32,
    },
    Table {
        cols: usize,
        col_widths: Vec<i32>,
        row_heights: Vec<i32>,
        rows: usize,
    },
    PageBreak,
}

#[derive(Debug, Clone)]
pub struct BlockLayout {
    pub block_idx: usize,
    pub top: i32,
    pub height: i32,
    pub kind: BlockLayoutKind,
}

#[derive(Debug, Clone, Default)]
pub struct PaperLayout {
    pub total_height: i32,
    pub blocks: Vec<BlockLayout>,
}

/// Deterministic integer character width estimate (handles Hangul/CJK wide glyphs cleanly).
pub fn char_width_est(ch: char, font_px: u16) -> i32 {
    let px = font_px as i32;
    if ch == '\t' {
        return ((px * 52) / 100).max(5) * 4;
    }
    let code = ch as u32;
    // Hangul, CJK Unified, Fullwidth forms
    if (0x1100..=0x11FF).contains(&code)
        || (0x3000..=0x9FFF).contains(&code)
        || (0xAC00..=0xD7AF).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0xFF00..=0xFFEF).contains(&code)
    {
        return px;
    }
    match ch {
        'i' | 'l' | 'I' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' => (px * 36 / 100).max(4),
        'f' | 'j' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' | ' ' => (px * 44 / 100).max(5),
        'm' | 'w' | 'M' | 'W' | '@' | '%' => (px * 86 / 100).max(9),
        _ => (px * 62 / 100).max(7),
    }
}

pub fn str_width_est(s: &str, font_px: u16) -> i32 {
    s.chars().map(|c| char_width_est(c, font_px)).sum()
}

/// Wrap `text` into byte-range lines fitting inside `max_w` pixels.
pub fn wrap_paragraph_lines(text: &str, font_px: u16, max_w: i32, start_y: i32, line_h: i32) -> Vec<WrappedLine> {
    let max_w = max_w.max(60);
    let mut lines: Vec<WrappedLine> = Vec::new();
    let mut y = start_y;

    if text.is_empty() {
        lines.push(WrappedLine {
            byte_start: 0,
            byte_end: 0,
            y,
            width_est: 0,
        });
        return lines;
    }

    let bytes = text.as_bytes();
    let mut line_start = 0usize;
    let mut pos = 0usize;
    let mut cur_w = 0i32;
    let mut last_space_after: Option<(usize, i32)> = None;

    while pos < bytes.len() {
        let ch = text[pos..].chars().next().unwrap_or(' ');
        let clen = ch.len_utf8();
        if ch == '\n' {
            lines.push(WrappedLine {
                byte_start: line_start,
                byte_end: pos,
                y,
                width_est: cur_w,
            });
            y += line_h;
            pos += clen;
            line_start = pos;
            cur_w = 0;
            last_space_after = None;
            continue;
        }
        let cw = char_width_est(ch, font_px);
        if cur_w + cw > max_w && pos > line_start {
            if let Some((sp_end, sp_w)) = last_space_after {
                if sp_end > line_start {
                    lines.push(WrappedLine {
                        byte_start: line_start,
                        byte_end: sp_end,
                        y,
                        width_est: sp_w,
                    });
                    y += line_h;
                    line_start = sp_end;
                    // Recompute width from line_start..pos
                    cur_w = str_width_est(&text[line_start..pos], font_px);
                    last_space_after = None;
                    cur_w += cw;
                    if ch == ' ' {
                        last_space_after = Some((pos + clen, cur_w));
                    }
                    pos += clen;
                    continue;
                }
            }
            lines.push(WrappedLine {
                byte_start: line_start,
                byte_end: pos,
                y,
                width_est: cur_w,
            });
            y += line_h;
            line_start = pos;
            cur_w = cw;
            last_space_after = if ch == ' ' {
                Some((pos + clen, cur_w))
            } else {
                None
            };
            pos += clen;
            continue;
        }
        cur_w += cw;
        if ch == ' ' {
            last_space_after = Some((pos + clen, cur_w));
        }
        pos += clen;
    }

    if line_start <= bytes.len() {
        lines.push(WrappedLine {
            byte_start: line_start,
            byte_end: bytes.len(),
            y,
            width_est: cur_w,
        });
    }
    lines
}

fn compute_table_col_widths(tbl: &TableBlock, cols: usize, total_w: i32) -> Vec<i32> {
    let cols = cols.max(1);
    let mut weights = alloc::vec![64i32; cols];
    for row in &tbl.rows {
        for (c_idx, w) in weights.iter_mut().enumerate() {
            if let Some(cell) = row.get(c_idx) {
                let est = (str_width_est(cell, 12) + 18).clamp(64, 280);
                if est > *w {
                    *w = est;
                }
            }
        }
    }
    let sum_w: i32 = weights.iter().sum::<i32>().max(1);
    let min_col = (total_w / (cols as i32)).min(60).max(24);
    let mut widths = Vec::with_capacity(cols);
    let mut used = 0i32;
    for (i, &wt) in weights.iter().enumerate() {
        if i + 1 == cols {
            widths.push((total_w - used).max(min_col));
        } else {
            let rem_cols = (cols - 1 - i) as i32;
            let max_this = (total_w - used - rem_cols * min_col).max(min_col);
            let w = ((wt * total_w) / sum_w).clamp(min_col, max_this);
            widths.push(w);
            used += w;
        }
    }
    widths
}

pub fn compute_paper_layout(doc: &Document) -> PaperLayout {
    let mut blocks = Vec::with_capacity(doc.blocks.len());
    let mut y = PAPER_TOP_PAD;

    for (idx, block) in doc.blocks.iter().enumerate() {
        match block {
            DocBlock::Paragraph(p) => {
                let (space_before, space_after, indent_x, prefix_w, extra_pad) = match p.style {
                    ParaStyle::Heading1 => (10, 10, 0, 0, 4),
                    ParaStyle::Heading2 => (10, 6, 0, 0, 2),
                    ParaStyle::Heading3 => (8, 4, 0, 0, 0),
                    ParaStyle::Bullet | ParaStyle::Numbered => (2, 4, 14, 22, 0),
                    ParaStyle::Quote => (6, 8, 18, 0, 10),
                    ParaStyle::Code => (4, 6, 12, 0, 10),
                    ParaStyle::Normal => (2, 6, 0, 0, 0),
                };
                y += space_before;
                let top = y;
                let line_h = p.style.line_height();
                let avail_w = (PAPER_CONTENT_W - indent_x - prefix_w - if p.style == ParaStyle::Code { 16 } else { 0 }).max(80);
                let plain = p.plain_text();
                let text_start_y = top + extra_pad / 2;
                let lines = wrap_paragraph_lines(&plain, p.style.font_px(), avail_w, text_start_y, line_h);
                let h = (lines.len() as i32) * line_h + extra_pad;
                blocks.push(BlockLayout {
                    block_idx: idx,
                    top,
                    height: h,
                    kind: BlockLayoutKind::Paragraph {
                        lines,
                        line_h,
                        indent_x,
                        prefix_w,
                    },
                });
                y = top + h + space_after;
            }
            DocBlock::Table(tbl) => {
                y += 8;
                let top = y;
                let cols = tbl.col_count().max(1);
                let col_widths = compute_table_col_widths(tbl, cols, PAPER_CONTENT_W);
                let rows = tbl.row_count().max(1);
                let mut row_heights = Vec::with_capacity(rows);
                let mut total_h = 0i32;
                for r_idx in 0..rows {
                    let mut max_lines = 1usize;
                    if let Some(row) = tbl.rows.get(r_idx) {
                        for (c_idx, cw) in col_widths.iter().enumerate() {
                            let txt = row.get(c_idx).map(|s| s.as_str()).unwrap_or("");
                            if !txt.is_empty() {
                                let wrapped =
                                    wrap_paragraph_lines(txt, 12, (*cw - 12).max(24), 0, 16);
                                max_lines = max_lines.max(wrapped.len().max(1));
                            }
                        }
                    }
                    let rh = ((max_lines as i32) * 16 + 12).max(28);
                    row_heights.push(rh);
                    total_h += rh;
                }
                blocks.push(BlockLayout {
                    block_idx: idx,
                    top,
                    height: total_h,
                    kind: BlockLayoutKind::Table {
                        cols,
                        col_widths,
                        row_heights,
                        rows,
                    },
                });
                y = top + total_h + 10;
            }
            DocBlock::PageBreak => {
                y += 8;
                let top = y;
                let h = 26;
                blocks.push(BlockLayout {
                    block_idx: idx,
                    top,
                    height: h,
                    kind: BlockLayoutKind::PageBreak,
                });
                y = top + h + 8;
            }
        }
    }

    let total_height = (y + PAPER_BOTTOM_PAD).max(520);
    PaperLayout {
        total_height,
        blocks,
    }
}

// ===========================================================================
// Main Application State
// ===========================================================================

pub struct WordStudioState {
    pub doc: Document,
    pub cursor: DocCursor,
    pub sel_anchor: Option<usize>,
    pub typing_fmt: RunFormat,

    pub file_path: String,
    pub dirty: bool,
    pub theme: PaperTheme,

    pub focus: FocusTarget,
    pub sidebar_tab: SidebarTab,
    pub sidebar_scroll: usize,
    pub home_files: Vec<HomeFileEntry>,

    pub find_bar_open: bool,
    pub find_query: String,
    pub replace_query: String,
    pub find_matches: Vec<FindMatch>,
    pub active_match: usize,

    pub scroll_y: i32,
    pub status_msg: String,
    pub status_is_err: bool,
    pub sem_log: SemanticLogger,

    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

impl WordStudioState {
    pub fn new() -> Self {
        let mut sem_log = SemanticLogger::new("wordstudio");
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
            "wordstudio",
            "WordStudio Pro started",
        );
        let mut st = Self {
            doc: Document::starter(),
            cursor: DocCursor::default(),
            sel_anchor: None,
            typing_fmt: RunFormat::default(),
            file_path: String::from("/home/document.docx"),
            dirty: false,
            theme: PaperTheme::PaperLight,
            focus: FocusTarget::Editor,
            sidebar_tab: SidebarTab::Outline,
            sidebar_scroll: 0,
            home_files: Vec::new(),
            find_bar_open: false,
            find_query: String::new(),
            replace_query: String::new(),
            find_matches: Vec::new(),
            active_match: 0,
            scroll_y: 0,
            status_msg: String::from("Ready — starter specification loaded"),
            status_is_err: false,
            sem_log,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        st.sync_typing_fmt();
        st
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_err: bool) {
        self.status_msg = msg.into();
        self.status_is_err = is_err;
    }

    pub fn layout(&self) -> PaperLayout {
        compute_paper_layout(&self.doc)
    }

    pub fn outline(&self) -> Vec<OutlineItem> {
        self.doc.outline()
    }

    pub fn active_block(&self) -> &DocBlock {
        let idx = self.cursor.block.min(self.doc.blocks.len().saturating_sub(1));
        &self.doc.blocks[idx]
    }

    pub fn active_style(&self) -> Option<ParaStyle> {
        self.active_block().as_para().map(|p| p.style)
    }

    pub fn active_align(&self) -> Align {
        self.active_block()
            .as_para()
            .map(|p| p.align)
            .unwrap_or(Align::Left)
    }

    pub fn active_text(&self) -> String {
        match self.active_block() {
            DocBlock::Paragraph(p) => p.plain_text(),
            DocBlock::Table(t) => String::from(
                t.cell(self.cursor.cell_row, self.cursor.cell_col)
                    .unwrap_or(""),
            ),
            DocBlock::PageBreak => String::from("--- Page Break ---"),
        }
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let a = self.sel_anchor?;
        let b = self.cursor.offset;
        if a == b {
            None
        } else {
            Some((a.min(b), a.max(b)))
        }
    }

    pub fn clear_selection(&mut self) {
        self.sel_anchor = None;
    }

    pub fn clamp_cursor(&mut self) {
        self.doc.ensure_non_empty();
        if self.cursor.block >= self.doc.blocks.len() {
            self.cursor.block = self.doc.blocks.len() - 1;
        }
        match &self.doc.blocks[self.cursor.block] {
            DocBlock::Paragraph(p) => {
                let plain = p.plain_text();
                self.cursor.offset = clamp_char_boundary(&plain, self.cursor.offset);
                self.cursor.cell_row = 0;
                self.cursor.cell_col = 0;
            }
            DocBlock::Table(t) => {
                self.cursor.cell_row = self.cursor.cell_row.min(t.row_count().saturating_sub(1));
                self.cursor.cell_col = self.cursor.cell_col.min(t.col_count().saturating_sub(1));
                let cell = t
                    .cell(self.cursor.cell_row, self.cursor.cell_col)
                    .unwrap_or("");
                self.cursor.offset = clamp_char_boundary(cell, self.cursor.offset);
                self.sel_anchor = None;
            }
            DocBlock::PageBreak => {
                self.cursor.offset = 0;
                self.cursor.cell_row = 0;
                self.cursor.cell_col = 0;
                self.sel_anchor = None;
            }
        }
    }

    pub fn sync_typing_fmt(&mut self) {
        self.clamp_cursor();
        if let Some(p) = self.doc.blocks.get(self.cursor.block).and_then(|b| b.as_para()) {
            let probe = self.cursor.offset.saturating_sub(1);
            self.typing_fmt = p.format_at(probe);
        }
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnapshot {
            doc: self.doc.clone(),
            cursor: self.cursor,
        });
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.set_status("Nothing to undo", false);
            return false;
        };
        self.redo_stack.push(UndoSnapshot {
            doc: self.doc.clone(),
            cursor: self.cursor,
        });
        self.doc = prev.doc;
        self.cursor = prev.cursor;
        self.sel_anchor = None;
        self.sync_typing_fmt();
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status("Undid last change", false);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.set_status("Nothing to redo", false);
            return false;
        };
        self.undo_stack.push(UndoSnapshot {
            doc: self.doc.clone(),
            cursor: self.cursor,
        });
        self.doc = next.doc;
        self.cursor = next.cursor;
        self.sel_anchor = None;
        self.sync_typing_fmt();
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status("Redid change", false);
        true
    }

    // -----------------------------------------------------------------------
    // Document Lifecycle & File I/O
    // -----------------------------------------------------------------------

    pub fn new_document(&mut self) {
        self.push_undo();
        self.doc = Document::blank();
        self.cursor = DocCursor::default();
        self.sel_anchor = None;
        self.typing_fmt = RunFormat::default();
        self.file_path = String::from("/home/document.docx");
        self.dirty = false;
        self.scroll_y = 0;
        self.focus = FocusTarget::Editor;
        self.recompute_matches();
        self.set_status("Created new blank document", false);
    }

    pub fn toggle_theme(&mut self) {
        self.set_theme(self.theme.toggle());
    }

    pub fn set_theme(&mut self, theme: PaperTheme) {
        self.theme = theme;
        self.set_status(format!("Theme switched to {}", self.theme.label()), false);
    }

    pub fn set_doc_title(&mut self, title: &str) {
        let clean = title.trim();
        if !clean.is_empty() {
            self.push_undo();
            self.doc.title = String::from(&clean[..clamp_char_boundary(clean, MAX_INPUT_BYTES)]);
            self.set_status(format!("Document title -> {}", self.doc.title), false);
        }
    }

    pub fn set_doc_header(&mut self, header: &str) {
        let clean = header.trim();
        self.push_undo();
        self.doc.header_text = String::from(&clean[..clamp_char_boundary(clean, MAX_INPUT_BYTES)]);
        self.set_status(format!("Header updated: {}", self.doc.header_text), false);
    }

    pub fn set_doc_footer(&mut self, footer: &str) {
        let clean = footer.trim();
        self.push_undo();
        self.doc.footer_text = String::from(&clean[..clamp_char_boundary(clean, MAX_INPUT_BYTES)]);
        self.set_status(format!("Footer updated: {}", self.doc.footer_text), false);
    }

    pub fn set_file_path(&mut self, path: &str) {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            self.file_path = String::from(&trimmed[..clamp_char_boundary(trimmed, MAX_INPUT_BYTES)]);
        }
    }

    pub fn refresh_home_files<F: FsBackend>(&mut self, fs: &F) {
        let mut out = Vec::new();
        if let Ok(entries) = fs.list_dir("/home") {
            for ent in entries {
                if ent.is_dir || ent.name.starts_with('.') {
                    continue;
                }
                let low = ent.name.to_ascii_lowercase();
                let badge = if low.ends_with(".docx") {
                    "DOCX"
                } else if low.ends_with(".md") || low.ends_with(".markdown") {
                    "MD"
                } else if low.ends_with(".txt") {
                    "TXT"
                } else if low.ends_with(".pdf") {
                    "PDF"
                } else if low.ends_with(".html") || low.ends_with(".htm") {
                    "HTML"
                } else {
                    continue;
                };
                out.push(HomeFileEntry {
                    path: format!("/home/{}", ent.name),
                    name: ent.name,
                    size: ent.size,
                    kind_badge: badge,
                });
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        self.home_files = out;
        if self.sidebar_scroll >= self.home_files.len() {
            self.sidebar_scroll = 0;
        }
    }

    pub fn open_file<F: FsBackend>(&mut self, fs: &F, path: &str) -> bool {
        let raw = match fs.read_file(path, MAX_FILE_BYTES) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(format!("Open failed: {e}"), true);
                return false;
            }
        };
        let filename = path.rsplit('/').next().unwrap_or(path);
        let low = path.to_ascii_lowercase();
        let loaded = if low.ends_with(".docx") || raw.starts_with(b"PK\x03\x04") {
            match parse_docx(&raw) {
                Ok(d) => d,
                Err(e) => {
                    self.set_status(format!("Invalid .docx: {e}"), true);
                    return false;
                }
            }
        } else {
            let text = match String::from_utf8(raw) {
                Ok(s) => s,
                Err(e) => String::from(String::from_utf8_lossy(e.as_bytes()).as_ref()),
            };
            if low.ends_with(".md") || low.ends_with(".markdown") {
                parse_markdown(&text, filename)
            } else {
                parse_plain_text(&text, filename)
            }
        };
        self.push_undo();
        self.doc = loaded;
        self.cursor = DocCursor::default();
        self.sel_anchor = None;
        self.file_path = String::from(path);
        self.dirty = false;
        self.scroll_y = 0;
        self.focus = FocusTarget::Editor;
        self.sync_typing_fmt();
        self.recompute_matches();
        self.set_status(
            format!(
                "Opened {path} ({} words, {} tables)",
                self.doc.word_count(),
                self.doc.table_count()
            ),
            false,
        );
        true
    }

    fn derive_path_with_ext(&self, ext: &str) -> String {
        let base = self.file_path.trim();
        let base = if base.is_empty() {
            "/home/document"
        } else {
            base
        };
        let stripped = base
            .strip_suffix(".docx")
            .or_else(|| base.strip_suffix(".DOCX"))
            .or_else(|| base.strip_suffix(".pdf"))
            .or_else(|| base.strip_suffix(".PDF"))
            .or_else(|| base.strip_suffix(".html"))
            .or_else(|| base.strip_suffix(".HTML"))
            .or_else(|| base.strip_suffix(".md"))
            .or_else(|| base.strip_suffix(".MD"))
            .or_else(|| base.strip_suffix(".txt"))
            .or_else(|| base.strip_suffix(".TXT"))
            .unwrap_or(base);
        format!("{stripped}.{ext}")
    }

    pub fn save_docx_file<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        let target = self.derive_path_with_ext("docx");
        let bytes = write_docx(&self.doc);
        match fs.write_file(&target, &bytes) {
            Ok(()) => {
                self.file_path = target.clone();
                self.dirty = false;
                self.refresh_home_files(fs);
                self.set_status(format!("Saved {target} ({} B)", bytes.len()), false);
                true
            }
            Err(e) => {
                self.set_status(format!("Save DOCX failed: {e}"), true);
                false
            }
        }
    }

    pub fn export_pdf_file<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        let target = self.derive_path_with_ext("pdf");
        let bytes = export_pdf(&self.doc);
        match fs.write_file(&target, &bytes) {
            Ok(()) => {
                self.refresh_home_files(fs);
                self.set_status(format!("Exported PDF {target} ({} B)", bytes.len()), false);
                true
            }
            Err(e) => {
                self.set_status(format!("Export PDF failed: {e}"), true);
                false
            }
        }
    }

    pub fn export_html_file<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        let target = self.derive_path_with_ext("html");
        let html = export_html(&self.doc);
        match fs.write_file(&target, html.as_bytes()) {
            Ok(()) => {
                self.refresh_home_files(fs);
                self.set_status(format!("Exported HTML {target} ({} B)", html.len()), false);
                true
            }
            Err(e) => {
                self.set_status(format!("Export HTML failed: {e}"), true);
                false
            }
        }
    }

    pub fn export_markdown_file<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        let target = self.derive_path_with_ext("md");
        let md = export_markdown(&self.doc);
        match fs.write_file(&target, md.as_bytes()) {
            Ok(()) => {
                self.refresh_home_files(fs);
                self.set_status(format!("Exported MD {target} ({} B)", md.len()), false);
                true
            }
            Err(e) => {
                self.set_status(format!("Export MD failed: {e}"), true);
                false
            }
        }
    }

    // -----------------------------------------------------------------------
    // Text Editing (Paragraph, Table Cell, and Input Boxes)
    // -----------------------------------------------------------------------

    pub fn insert_char(&mut self, ch: char) -> bool {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        self.insert_str(s)
    }

    pub fn insert_str(&mut self, s: &str) -> bool {
        if s.is_empty() {
            return false;
        }
        match self.focus {
            FocusTarget::PathInput => {
                for ch in s.chars() {
                    if ch != '\n' && ch != '\r' && self.file_path.len() + ch.len_utf8() <= MAX_INPUT_BYTES {
                        self.file_path.push(ch);
                    }
                }
                true
            }
            FocusTarget::FindInput => {
                for ch in s.chars() {
                    if ch != '\n' && ch != '\r' && self.find_query.len() + ch.len_utf8() <= MAX_INPUT_BYTES {
                        self.find_query.push(ch);
                    }
                }
                self.recompute_matches();
                true
            }
            FocusTarget::ReplaceInput => {
                for ch in s.chars() {
                    if ch != '\n' && ch != '\r' && self.replace_query.len() + ch.len_utf8() <= MAX_INPUT_BYTES {
                        self.replace_query.push(ch);
                    }
                }
                true
            }
            FocusTarget::Editor => {
                self.clamp_cursor();
                self.push_undo();
                let sel = self.selection_range();
                let fmt = self.typing_fmt;
                match &mut self.doc.blocks[self.cursor.block] {
                    DocBlock::Paragraph(p) => {
                        if let Some((a, b)) = sel {
                            self.cursor.offset = p.delete_range(a, b);
                            self.sel_anchor = None;
                        }
                        self.cursor.offset = p.insert_str(self.cursor.offset, s, fmt);
                    }
                    DocBlock::Table(t) => {
                        let clean = s.replace('\r', "");
                        if let Some(cell) = t.cell_mut(self.cursor.cell_row, self.cursor.cell_col) {
                            let pos = clamp_char_boundary(cell, self.cursor.offset);
                            cell.insert_str(pos, &clean);
                            self.cursor.offset = pos + clean.len();
                        }
                    }
                    DocBlock::PageBreak => {
                        // Insert a paragraph right after the page break and type into it
                        let mut para = Paragraph::empty(ParaStyle::Normal);
                        let end = para.insert_str(0, s, self.typing_fmt);
                        let next_idx = self.cursor.block + 1;
                        self.doc.blocks.insert(next_idx, DocBlock::Paragraph(para));
                        self.cursor = DocCursor {
                            block: next_idx,
                            offset: end,
                            cell_row: 0,
                            cell_col: 0,
                        };
                    }
                }
                self.recompute_matches();
                self.ensure_cursor_visible();
                true
            }
        }
    }

    /// Replace the entire text of the active paragraph or active table cell (used by Semantic UI `SetValue`).
    pub fn set_active_block_text(&mut self, text: &str) -> bool {
        self.clamp_cursor();
        self.push_undo();
        match &mut self.doc.blocks[self.cursor.block] {
            DocBlock::Paragraph(p) => {
                p.set_plain_text(text);
                self.cursor.offset = p.byte_len();
                self.sel_anchor = None;
            }
            DocBlock::Table(t) => {
                if let Some(cell) = t.cell_mut(self.cursor.cell_row, self.cursor.cell_col) {
                    *cell = String::from(text);
                    self.cursor.offset = cell.len();
                }
            }
            DocBlock::PageBreak => {
                let mut para = Paragraph::empty(ParaStyle::Normal);
                para.set_plain_text(text);
                let len = para.byte_len();
                let next_idx = self.cursor.block + 1;
                self.doc.blocks.insert(next_idx, DocBlock::Paragraph(para));
                self.cursor = DocCursor {
                    block: next_idx,
                    offset: len,
                    cell_row: 0,
                    cell_col: 0,
                };
            }
        }
        self.recompute_matches();
        self.ensure_cursor_visible();
        true
    }

    pub fn backspace(&mut self) -> bool {
        match self.focus {
            FocusTarget::PathInput => {
                self.file_path.pop();
                true
            }
            FocusTarget::FindInput => {
                self.find_query.pop();
                self.recompute_matches();
                true
            }
            FocusTarget::ReplaceInput => {
                self.replace_query.pop();
                true
            }
            FocusTarget::Editor => {
                self.clamp_cursor();
                if let Some((a, b)) = self.selection_range() {
                    self.push_undo();
                    if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
                        self.cursor.offset = p.delete_range(a, b);
                    }
                    self.sel_anchor = None;
                    self.recompute_matches();
                    return true;
                }
                match &self.doc.blocks[self.cursor.block] {
                    DocBlock::Paragraph(p) => {
                        if self.cursor.offset > 0 {
                            let plain = p.plain_text();
                            let prev = prev_char_boundary(&plain, self.cursor.offset);
                            let cur = self.cursor.offset;
                            self.push_undo();
                            if let Some(pm) = self.doc.blocks[self.cursor.block].as_para_mut() {
                                self.cursor.offset = pm.delete_range(prev, cur);
                            }
                            self.sync_typing_fmt();
                            self.recompute_matches();
                            self.ensure_cursor_visible();
                            return true;
                        }
                        // Offset 0: if styled as list/quote/heading on empty line, first revert to Normal
                        if p.style != ParaStyle::Normal && p.byte_len() == 0 {
                            self.push_undo();
                            if let Some(pm) = self.doc.blocks[self.cursor.block].as_para_mut() {
                                pm.style = ParaStyle::Normal;
                            }
                            return true;
                        }
                        if self.cursor.block == 0 {
                            return false;
                        }
                        let prev_idx = self.cursor.block - 1;
                        match &self.doc.blocks[prev_idx] {
                            DocBlock::Paragraph(_) => {
                                self.push_undo();
                                let cur_block = self.doc.blocks.remove(self.cursor.block);
                                if let (DocBlock::Paragraph(prev_p), DocBlock::Paragraph(cur_p)) =
                                    (&mut self.doc.blocks[prev_idx], cur_block)
                                {
                                    let join_pos = prev_p.byte_len();
                                    prev_p.append_runs(cur_p);
                                    self.cursor.block = prev_idx;
                                    self.cursor.offset = join_pos;
                                }
                                self.sync_typing_fmt();
                                self.recompute_matches();
                                self.ensure_cursor_visible();
                                true
                            }
                            DocBlock::PageBreak => {
                                self.push_undo();
                                self.doc.blocks.remove(prev_idx);
                                self.cursor.block = prev_idx;
                                self.recompute_matches();
                                self.ensure_cursor_visible();
                                true
                            }
                            DocBlock::Table(t) => {
                                let lr = t.row_count().saturating_sub(1);
                                let lc = t.col_count().saturating_sub(1);
                                let len = t.cell(lr, lc).map(|s| s.len()).unwrap_or(0);
                                self.cursor = DocCursor {
                                    block: prev_idx,
                                    offset: len,
                                    cell_row: lr,
                                    cell_col: lc,
                                };
                                self.ensure_cursor_visible();
                                true
                            }
                        }
                    }
                    DocBlock::Table(_) => {
                        if self.cursor.offset == 0 {
                            return false;
                        }
                        self.push_undo();
                        if let Some(t) = self.doc.blocks[self.cursor.block].as_table_mut() {
                            if let Some(cell) = t.cell_mut(self.cursor.cell_row, self.cursor.cell_col) {
                                let prev = prev_char_boundary(cell, self.cursor.offset);
                                let cur = clamp_char_boundary(cell, self.cursor.offset);
                                if prev < cur {
                                    cell.drain(prev..cur);
                                    self.cursor.offset = prev;
                                }
                            }
                        }
                        self.recompute_matches();
                        true
                    }
                    DocBlock::PageBreak => {
                        if self.doc.blocks.len() <= 1 {
                            return false;
                        }
                        self.push_undo();
                        self.doc.blocks.remove(self.cursor.block);
                        self.cursor.block = self.cursor.block.saturating_sub(1);
                        self.clamp_cursor();
                        self.recompute_matches();
                        true
                    }
                }
            }
        }
    }

    pub fn delete_forward(&mut self) -> bool {
        if self.focus != FocusTarget::Editor {
            return false;
        }
        self.clamp_cursor();
        if let Some((a, b)) = self.selection_range() {
            self.push_undo();
            if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
                self.cursor.offset = p.delete_range(a, b);
            }
            self.sel_anchor = None;
            self.recompute_matches();
            return true;
        }
        match &self.doc.blocks[self.cursor.block] {
            DocBlock::Paragraph(p) => {
                let plain = p.plain_text();
                if self.cursor.offset < plain.len() {
                    let next = next_char_boundary(&plain, self.cursor.offset);
                    let cur = self.cursor.offset;
                    self.push_undo();
                    if let Some(pm) = self.doc.blocks[self.cursor.block].as_para_mut() {
                        pm.delete_range(cur, next);
                    }
                    self.recompute_matches();
                    return true;
                }
                if self.cursor.block + 1 < self.doc.blocks.len() {
                    match &self.doc.blocks[self.cursor.block + 1] {
                        DocBlock::Paragraph(_) => {
                            self.push_undo();
                            let next_blk = self.doc.blocks.remove(self.cursor.block + 1);
                            if let (DocBlock::Paragraph(cur_p), DocBlock::Paragraph(next_p)) =
                                (&mut self.doc.blocks[self.cursor.block], next_blk)
                            {
                                cur_p.append_runs(next_p);
                            }
                            self.recompute_matches();
                            return true;
                        }
                        DocBlock::PageBreak => {
                            self.push_undo();
                            self.doc.blocks.remove(self.cursor.block + 1);
                            return true;
                        }
                        DocBlock::Table(_) => return false,
                    }
                }
                false
            }
            DocBlock::Table(_) => {
                self.push_undo();
                let mut changed = false;
                if let Some(t) = self.doc.blocks[self.cursor.block].as_table_mut() {
                    if let Some(cell) = t.cell_mut(self.cursor.cell_row, self.cursor.cell_col) {
                        let cur = clamp_char_boundary(cell, self.cursor.offset);
                        if cur < cell.len() {
                            let next = next_char_boundary(cell, cur);
                            cell.drain(cur..next);
                            changed = true;
                        }
                    }
                }
                if !changed {
                    self.undo_stack.pop();
                } else {
                    self.recompute_matches();
                }
                changed
            }
            DocBlock::PageBreak => self.backspace(),
        }
    }

    pub fn insert_newline(&mut self) -> bool {
        match self.focus {
            FocusTarget::FindInput => {
                self.find_next();
                true
            }
            FocusTarget::ReplaceInput => self.replace_current(),
            FocusTarget::PathInput => {
                self.focus = FocusTarget::Editor;
                true
            }
            FocusTarget::Editor => {
                self.clamp_cursor();
                if self.doc.blocks.len() >= MAX_BLOCKS {
                    self.set_status("Maximum block limit reached", true);
                    return false;
                }
                match &self.doc.blocks[self.cursor.block] {
                    DocBlock::Paragraph(p) => {
                        // Pressing Enter on an empty bullet/numbered item returns to Normal style
                        if matches!(p.style, ParaStyle::Bullet | ParaStyle::Numbered)
                            && p.byte_len() == 0
                        {
                            self.push_undo();
                            if let Some(pm) = self.doc.blocks[self.cursor.block].as_para_mut() {
                                pm.style = ParaStyle::Normal;
                            }
                            return true;
                        }
                        self.push_undo();
                        let split_pos = if let Some((a, b)) = self.selection_range() {
                            self.sel_anchor = None;
                            if let Some(pm) = self.doc.blocks[self.cursor.block].as_para_mut() {
                                pm.delete_range(a, b)
                            } else {
                                self.cursor.offset
                            }
                        } else {
                            self.cursor.offset
                        };
                        let tail = if let Some(pm) = self.doc.blocks[self.cursor.block].as_para_mut()
                        {
                            pm.split_at(split_pos)
                        } else {
                            Paragraph::empty(ParaStyle::Normal)
                        };
                        let next_idx = self.cursor.block + 1;
                        self.doc.blocks.insert(next_idx, DocBlock::Paragraph(tail));
                        self.cursor = DocCursor {
                            block: next_idx,
                            offset: 0,
                            cell_row: 0,
                            cell_col: 0,
                        };
                        self.sync_typing_fmt();
                        self.recompute_matches();
                        self.ensure_cursor_visible();
                        true
                    }
                    DocBlock::Table(t) => {
                        let rows = t.row_count();
                        if self.cursor.cell_row + 1 < rows {
                            self.cursor.cell_row += 1;
                            let len = t
                                .cell(self.cursor.cell_row, self.cursor.cell_col)
                                .map(|s| s.len())
                                .unwrap_or(0);
                            self.cursor.offset = len;
                            self.ensure_cursor_visible();
                            true
                        } else {
                            self.table_add_row()
                        }
                    }
                    DocBlock::PageBreak => {
                        self.push_undo();
                        let next_idx = self.cursor.block + 1;
                        self.doc
                            .blocks
                            .insert(next_idx, DocBlock::Paragraph(Paragraph::empty(ParaStyle::Normal)));
                        self.cursor = DocCursor {
                            block: next_idx,
                            offset: 0,
                            cell_row: 0,
                            cell_col: 0,
                        };
                        self.ensure_cursor_visible();
                        true
                    }
                }
            }
        }
    }

    pub fn handle_tab(&mut self, shift: bool) -> bool {
        match self.focus {
            FocusTarget::FindInput => {
                self.focus = FocusTarget::ReplaceInput;
                true
            }
            FocusTarget::ReplaceInput | FocusTarget::PathInput => {
                self.focus = FocusTarget::Editor;
                true
            }
            FocusTarget::Editor => {
                self.clamp_cursor();
                if let DocBlock::Table(t) = &self.doc.blocks[self.cursor.block] {
                    let rows = t.row_count();
                    let cols = t.col_count();
                    if shift {
                        if self.cursor.cell_col > 0 {
                            self.cursor.cell_col -= 1;
                        } else if self.cursor.cell_row > 0 {
                            self.cursor.cell_row -= 1;
                            self.cursor.cell_col = cols.saturating_sub(1);
                        } else if self.cursor.block > 0 {
                            self.cursor.block -= 1;
                            self.cursor.offset = 0;
                            self.clamp_cursor();
                            return true;
                        }
                    } else if self.cursor.cell_col + 1 < cols {
                        self.cursor.cell_col += 1;
                    } else if self.cursor.cell_row + 1 < rows {
                        self.cursor.cell_row += 1;
                        self.cursor.cell_col = 0;
                    } else {
                        // Tab at bottom-right cell adds a new row (standard Word behavior!)
                        self.table_add_row();
                        self.cursor.cell_col = 0;
                        self.cursor.offset = 0;
                        return true;
                    }
                    if let Some(t2) = self.doc.blocks[self.cursor.block].as_table() {
                        self.cursor.offset = t2
                            .cell(self.cursor.cell_row, self.cursor.cell_col)
                            .map(|s| s.len())
                            .unwrap_or(0);
                    }
                    self.ensure_cursor_visible();
                    return true;
                }
                self.insert_str("\t")
            }
        }
    }

    // -----------------------------------------------------------------------
    // Navigation & Selection
    // -----------------------------------------------------------------------

    pub fn select_all_active(&mut self) {
        self.clamp_cursor();
        if let DocBlock::Paragraph(p) = &self.doc.blocks[self.cursor.block] {
            self.sel_anchor = Some(0);
            self.cursor.offset = p.byte_len();
        }
    }

    pub fn move_left(&mut self, shift: bool) {
        if self.focus != FocusTarget::Editor {
            return;
        }
        self.clamp_cursor();
        if shift {
            if self.sel_anchor.is_none() {
                self.sel_anchor = Some(self.cursor.offset);
            }
        } else {
            self.sel_anchor = None;
        }
        match &self.doc.blocks[self.cursor.block] {
            DocBlock::Paragraph(p) => {
                if self.cursor.offset > 0 {
                    let plain = p.plain_text();
                    self.cursor.offset = prev_char_boundary(&plain, self.cursor.offset);
                } else if self.cursor.block > 0 {
                    self.sel_anchor = None;
                    self.cursor.block -= 1;
                    self.move_to_block_end();
                }
            }
            DocBlock::Table(t) => {
                let cell = t.cell(self.cursor.cell_row, self.cursor.cell_col).unwrap_or("");
                if self.cursor.offset > 0 {
                    self.cursor.offset = prev_char_boundary(cell, self.cursor.offset);
                } else if self.cursor.cell_col > 0 {
                    self.cursor.cell_col -= 1;
                    self.cursor.offset = t
                        .cell(self.cursor.cell_row, self.cursor.cell_col)
                        .map(|s| s.len())
                        .unwrap_or(0);
                }
            }
            DocBlock::PageBreak => {
                if self.cursor.block > 0 {
                    self.cursor.block -= 1;
                    self.move_to_block_end();
                }
            }
        }
        self.sync_typing_fmt();
        self.ensure_cursor_visible();
    }

    pub fn move_right(&mut self, shift: bool) {
        if self.focus != FocusTarget::Editor {
            return;
        }
        self.clamp_cursor();
        if shift {
            if self.sel_anchor.is_none() {
                self.sel_anchor = Some(self.cursor.offset);
            }
        } else {
            self.sel_anchor = None;
        }
        match &self.doc.blocks[self.cursor.block] {
            DocBlock::Paragraph(p) => {
                let plain = p.plain_text();
                if self.cursor.offset < plain.len() {
                    self.cursor.offset = next_char_boundary(&plain, self.cursor.offset);
                } else if self.cursor.block + 1 < self.doc.blocks.len() {
                    self.sel_anchor = None;
                    self.cursor.block += 1;
                    self.cursor.offset = 0;
                    self.cursor.cell_row = 0;
                    self.cursor.cell_col = 0;
                }
            }
            DocBlock::Table(t) => {
                let cell = t.cell(self.cursor.cell_row, self.cursor.cell_col).unwrap_or("");
                if self.cursor.offset < cell.len() {
                    self.cursor.offset = next_char_boundary(cell, self.cursor.offset);
                } else if self.cursor.cell_col + 1 < t.col_count() {
                    self.cursor.cell_col += 1;
                    self.cursor.offset = 0;
                }
            }
            DocBlock::PageBreak => {
                if self.cursor.block + 1 < self.doc.blocks.len() {
                    self.cursor.block += 1;
                    self.cursor.offset = 0;
                }
            }
        }
        self.sync_typing_fmt();
        self.ensure_cursor_visible();
    }

    fn move_to_block_end(&mut self) {
        self.clamp_cursor();
        match &self.doc.blocks[self.cursor.block] {
            DocBlock::Paragraph(p) => self.cursor.offset = p.byte_len(),
            DocBlock::Table(t) => {
                self.cursor.cell_row = t.row_count().saturating_sub(1);
                self.cursor.cell_col = t.col_count().saturating_sub(1);
                self.cursor.offset = t
                    .cell(self.cursor.cell_row, self.cursor.cell_col)
                    .map(|s| s.len())
                    .unwrap_or(0);
            }
            DocBlock::PageBreak => self.cursor.offset = 0,
        }
    }

    pub fn move_home(&mut self, shift: bool) {
        if self.focus != FocusTarget::Editor {
            return;
        }
        if shift {
            if self.sel_anchor.is_none() {
                self.sel_anchor = Some(self.cursor.offset);
            }
        } else {
            self.sel_anchor = None;
        }
        self.cursor.offset = 0;
        self.sync_typing_fmt();
    }

    pub fn move_end(&mut self, shift: bool) {
        if self.focus != FocusTarget::Editor {
            return;
        }
        self.clamp_cursor();
        if shift {
            if self.sel_anchor.is_none() {
                self.sel_anchor = Some(self.cursor.offset);
            }
        } else {
            self.sel_anchor = None;
        }
        match &self.doc.blocks[self.cursor.block] {
            DocBlock::Paragraph(p) => self.cursor.offset = p.byte_len(),
            DocBlock::Table(t) => {
                self.cursor.offset = t
                    .cell(self.cursor.cell_row, self.cursor.cell_col)
                    .map(|s| s.len())
                    .unwrap_or(0);
            }
            DocBlock::PageBreak => self.cursor.offset = 0,
        }
        self.sync_typing_fmt();
    }

    pub fn move_up(&mut self) {
        if self.focus != FocusTarget::Editor {
            return;
        }
        self.clamp_cursor();
        self.sel_anchor = None;
        if let DocBlock::Table(t) = &self.doc.blocks[self.cursor.block] {
            if self.cursor.cell_row > 0 {
                self.cursor.cell_row -= 1;
                self.cursor.offset = t
                    .cell(self.cursor.cell_row, self.cursor.cell_col)
                    .map(|s| s.len())
                    .unwrap_or(0);
                self.ensure_cursor_visible();
                return;
            }
        }
        if self.cursor.block > 0 {
            self.cursor.block -= 1;
            self.cursor.cell_row = match &self.doc.blocks[self.cursor.block] {
                DocBlock::Table(t) => t.row_count().saturating_sub(1),
                _ => 0,
            };
            self.cursor.offset = match &self.doc.blocks[self.cursor.block] {
                DocBlock::Paragraph(p) => p.byte_len(),
                DocBlock::Table(t) => t
                    .cell(self.cursor.cell_row, self.cursor.cell_col)
                    .map(|s| s.len())
                    .unwrap_or(0),
                DocBlock::PageBreak => 0,
            };
            self.sync_typing_fmt();
            self.ensure_cursor_visible();
        }
    }

    pub fn move_down(&mut self) {
        if self.focus != FocusTarget::Editor {
            return;
        }
        self.clamp_cursor();
        self.sel_anchor = None;
        if let DocBlock::Table(t) = &self.doc.blocks[self.cursor.block] {
            if self.cursor.cell_row + 1 < t.row_count() {
                self.cursor.cell_row += 1;
                self.cursor.offset = t
                    .cell(self.cursor.cell_row, self.cursor.cell_col)
                    .map(|s| s.len())
                    .unwrap_or(0);
                self.ensure_cursor_visible();
                return;
            }
        }
        if self.cursor.block + 1 < self.doc.blocks.len() {
            self.cursor.block += 1;
            self.cursor.cell_row = 0;
            self.cursor.cell_col = 0;
            self.cursor.offset = 0;
            self.sync_typing_fmt();
            self.ensure_cursor_visible();
        }
    }

    pub fn max_scroll_y(&self) -> i32 {
        let lay = self.layout();
        let vp_h = Layout::viewport_rect(self.find_bar_open).height();
        (lay.total_height + PAPER_OUTER_PAD_Y * 2 - vp_h).max(0)
    }

    pub fn set_scroll_y(&mut self, y: i32) {
        let max_scroll = self.max_scroll_y();
        self.scroll_y = y.clamp(0, max_scroll);
    }

    pub fn scroll_paper(&mut self, delta_px: i32) {
        let max_scroll = self.max_scroll_y();
        self.scroll_y = (self.scroll_y + delta_px).clamp(0, max_scroll);
    }

    pub fn page_move(&mut self, up: bool) {
        let step = (Layout::viewport_rect(self.find_bar_open).height() - 60).max(120);
        self.scroll_paper(if up { -step } else { step });
    }

    pub fn jump_to_block(&mut self, block_idx: usize) {
        if block_idx < self.doc.blocks.len() {
            self.cursor = DocCursor {
                block: block_idx,
                offset: 0,
                cell_row: 0,
                cell_col: 0,
            };
            self.sel_anchor = None;
            self.focus = FocusTarget::Editor;
            self.sync_typing_fmt();
            self.ensure_cursor_visible();
        }
    }

    pub fn ensure_cursor_visible(&mut self) {
        let lay = self.layout();
        let vp_h = Layout::viewport_rect(self.find_bar_open).height();
        if let Some(bl) = lay.blocks.get(self.cursor.block) {
            let block_top = PAPER_OUTER_PAD_Y + bl.top;
            let block_bot = block_top + bl.height;
            if block_top < self.scroll_y + 12 {
                self.scroll_y = (block_top - 24).max(0);
            } else if block_bot > self.scroll_y + vp_h - 12 {
                self.scroll_y = (block_bot - vp_h + 36).max(0);
            }
        }
        let max_scroll = (lay.total_height + PAPER_OUTER_PAD_Y * 2 - vp_h).max(0);
        self.scroll_y = self.scroll_y.clamp(0, max_scroll);
    }

    // -----------------------------------------------------------------------
    // Formatting, Tables & Page Breaks
    // -----------------------------------------------------------------------

    pub fn set_para_style(&mut self, style: ParaStyle) -> bool {
        self.clamp_cursor();
        if !matches!(self.doc.blocks[self.cursor.block], DocBlock::Paragraph(_)) {
            self.set_status("Select a paragraph to apply a style", false);
            return false;
        }
        self.push_undo();
        if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
            p.style = style;
        }
        self.set_status(format!("Applied style: {}", style.label()), false);
        self.ensure_cursor_visible();
        true
    }

    fn should_toggle_typing_only(&self) -> bool {
        if self.selection_range().is_some() {
            return false;
        }
        let Some(p) = self.doc.blocks[self.cursor.block].as_para() else {
            return true;
        };
        let plain = p.plain_text();
        if plain.is_empty() {
            return true;
        }
        // If caret is at end right after whitespace, toggle typing_fmt for the next word
        if self.cursor.offset == plain.len()
            && plain.chars().last().is_some_and(|c| c == ' ' || c == '\t')
        {
            return true;
        }
        false
    }

    pub fn toggle_bold(&mut self) -> bool {
        self.clamp_cursor();
        if self.should_toggle_typing_only() {
            self.typing_fmt.bold = !self.typing_fmt.bold;
            self.set_status(
                if self.typing_fmt.bold { "Bold ON" } else { "Bold OFF" },
                false,
            );
            return true;
        }
        let sel = self.selection_range();
        let next = match self.doc.blocks[self.cursor.block].as_para() {
            Some(p) => !p.range_all_bold(sel),
            None => return false,
        };
        self.push_undo();
        if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
            p.apply_format(sel, |r| r.bold = next);
        }
        self.typing_fmt.bold = next;
        self.set_status(if next { "Bold ON" } else { "Bold OFF" }, false);
        true
    }

    pub fn toggle_italic(&mut self) -> bool {
        self.clamp_cursor();
        if self.should_toggle_typing_only() {
            self.typing_fmt.italic = !self.typing_fmt.italic;
            self.set_status(
                if self.typing_fmt.italic { "Italic ON" } else { "Italic OFF" },
                false,
            );
            return true;
        }
        let sel = self.selection_range();
        let next = match self.doc.blocks[self.cursor.block].as_para() {
            Some(p) => !p.range_all_italic(sel),
            None => return false,
        };
        self.push_undo();
        if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
            p.apply_format(sel, |r| r.italic = next);
        }
        self.typing_fmt.italic = next;
        self.set_status(if next { "Italic ON" } else { "Italic OFF" }, false);
        true
    }

    pub fn toggle_underline(&mut self) -> bool {
        self.clamp_cursor();
        if self.should_toggle_typing_only() {
            self.typing_fmt.underline = !self.typing_fmt.underline;
            self.set_status(
                if self.typing_fmt.underline { "Underline ON" } else { "Underline OFF" },
                false,
            );
            return true;
        }
        let sel = self.selection_range();
        let next = match self.doc.blocks[self.cursor.block].as_para() {
            Some(p) => !p.range_all_underline(sel),
            None => return false,
        };
        self.push_undo();
        if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
            p.apply_format(sel, |r| r.underline = next);
        }
        self.typing_fmt.underline = next;
        self.set_status(if next { "Underline ON" } else { "Underline OFF" }, false);
        true
    }

    pub fn set_bold(&mut self, on: bool) -> bool {
        self.clamp_cursor();
        self.typing_fmt.bold = on;
        if !self.should_toggle_typing_only() && self.doc.blocks[self.cursor.block].as_para().is_some() {
            let sel = self.selection_range();
            self.push_undo();
            if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
                p.apply_format(sel, |r| r.bold = on);
            }
        }
        self.set_status(if on { "Bold ON" } else { "Bold OFF" }, false);
        true
    }

    pub fn set_italic(&mut self, on: bool) -> bool {
        self.clamp_cursor();
        self.typing_fmt.italic = on;
        if !self.should_toggle_typing_only() && self.doc.blocks[self.cursor.block].as_para().is_some() {
            let sel = self.selection_range();
            self.push_undo();
            if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
                p.apply_format(sel, |r| r.italic = on);
            }
        }
        self.set_status(if on { "Italic ON" } else { "Italic OFF" }, false);
        true
    }

    pub fn set_underline(&mut self, on: bool) -> bool {
        self.clamp_cursor();
        self.typing_fmt.underline = on;
        if !self.should_toggle_typing_only() && self.doc.blocks[self.cursor.block].as_para().is_some() {
            let sel = self.selection_range();
            self.push_undo();
            if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
                p.apply_format(sel, |r| r.underline = on);
            }
        }
        self.set_status(if on { "Underline ON" } else { "Underline OFF" }, false);
        true
    }

    pub fn set_text_color(&mut self, color: Option<u32>) -> bool {
        self.clamp_cursor();
        self.typing_fmt.color_xrgb = color;
        if !self.should_toggle_typing_only() && self.doc.blocks[self.cursor.block].as_para().is_some() {
            let sel = self.selection_range();
            self.push_undo();
            if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
                p.apply_format(sel, |r| r.color_xrgb = color);
            }
        }
        self.set_status(format!("Text ink: {}", color_label(color)), false);
        true
    }

    pub fn set_align(&mut self, align: Align) -> bool {
        self.clamp_cursor();
        if self.doc.blocks[self.cursor.block].as_para().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
            p.align = align;
        }
        self.set_status(format!("Alignment: {}", align.short_label()), false);
        true
    }

    pub fn append_paragraph(&mut self, style: ParaStyle, text: &str) -> bool {
        self.clamp_cursor();
        if self.doc.blocks.len() >= MAX_BLOCKS {
            self.set_status("Maximum block limit reached", true);
            return false;
        }
        self.push_undo();
        let idx = self.cursor.block + 1;
        let para = Paragraph::plain(style, text);
        let len = para.byte_len();
        self.doc.blocks.insert(idx, DocBlock::Paragraph(para));
        self.cursor = DocCursor {
            block: idx,
            offset: len,
            cell_row: 0,
            cell_col: 0,
        };
        self.sel_anchor = None;
        self.focus = FocusTarget::Editor;
        self.sync_typing_fmt();
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status(format!("Added {} block", style.label()), false);
        true
    }

    pub fn delete_active_block(&mut self) -> bool {
        self.clamp_cursor();
        self.push_undo();
        if self.doc.blocks.len() <= 1 {
            self.doc.blocks[0] = DocBlock::Paragraph(Paragraph::empty(ParaStyle::Normal));
            self.cursor = DocCursor::default();
        } else {
            self.doc.blocks.remove(self.cursor.block);
            self.cursor.block = self.cursor.block.min(self.doc.blocks.len() - 1);
            self.cursor.offset = 0;
            self.cursor.cell_row = 0;
            self.cursor.cell_col = 0;
        }
        self.sel_anchor = None;
        self.sync_typing_fmt();
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status("Deleted active block", false);
        true
    }

    pub fn select_table_cell(&mut self, row: usize, col: usize, text: Option<&str>) -> bool {
        self.clamp_cursor();
        let Some((rows, cols)) = self
            .doc
            .blocks[self.cursor.block]
            .as_table()
            .map(|t| (t.row_count(), t.col_count()))
        else {
            self.set_status("Place cursor inside a table first", false);
            return false;
        };
        if row >= rows || col >= cols {
            return false;
        }
        self.cursor.cell_row = row;
        self.cursor.cell_col = col;
        self.focus = FocusTarget::Editor;
        if let Some(val) = text {
            self.set_active_block_text(val);
            self.set_status(format!("Updated cell R{}C{}", row + 1, col + 1), false);
        } else if let Some(t) = self.doc.blocks[self.cursor.block].as_table() {
            self.cursor.offset = t.cell(row, col).map(|s| s.len()).unwrap_or(0);
            self.set_status(format!("Selected cell R{}C{}", row + 1, col + 1), false);
        }
        self.ensure_cursor_visible();
        true
    }

    pub fn cycle_text_color(&mut self) -> bool {
        self.clamp_cursor();
        let next = next_palette_color(self.typing_fmt.color_xrgb);
        self.typing_fmt.color_xrgb = next;
        if !self.should_toggle_typing_only() {
            let sel = self.selection_range();
            if self.doc.blocks[self.cursor.block].as_para().is_some() {
                self.push_undo();
                if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
                    p.apply_format(sel, |r| r.color_xrgb = next);
                }
            }
        }
        self.set_status(format!("Text ink: {}", color_label(next)), false);
        true
    }

    pub fn cycle_align(&mut self) -> bool {
        self.clamp_cursor();
        let next = self.active_align().next();
        if self.doc.blocks[self.cursor.block].as_para().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(p) = self.doc.blocks[self.cursor.block].as_para_mut() {
            p.align = next;
        }
        self.set_status(format!("Alignment: {}", next.short_label()), false);
        true
    }

    pub fn insert_table(&mut self, rows: usize, cols: usize) -> bool {
        self.clamp_cursor();
        if self.doc.blocks.len() >= MAX_BLOCKS {
            return false;
        }
        self.push_undo();
        let idx = self.cursor.block + 1;
        self.doc
            .blocks
            .insert(idx, DocBlock::Table(TableBlock::new(rows, cols, true)));
        self.cursor = DocCursor {
            block: idx,
            offset: 0,
            cell_row: 0,
            cell_col: 0,
        };
        if let Some(t) = self.doc.blocks[idx].as_table() {
            self.cursor.offset = t.cell(0, 0).map(|s| s.len()).unwrap_or(0);
        }
        self.sel_anchor = None;
        self.focus = FocusTarget::Editor;
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status(format!("Inserted {rows}x{cols} table"), false);
        true
    }

    pub fn table_add_row(&mut self) -> bool {
        self.clamp_cursor();
        if self.doc.blocks[self.cursor.block].as_table().is_none() {
            self.set_status("Place cursor inside a table to add a row", false);
            return false;
        }
        self.push_undo();
        let mut added = false;
        if let Some(t) = self.doc.blocks[self.cursor.block].as_table_mut() {
            if t.add_row() {
                self.cursor.cell_row = t.row_count() - 1;
                self.cursor.offset = 0;
                added = true;
            }
        }
        if added {
            self.ensure_cursor_visible();
            self.set_status("Added table row", false);
        } else {
            self.undo_stack.pop();
        }
        added
    }

    pub fn table_add_col(&mut self) -> bool {
        self.clamp_cursor();
        if self.doc.blocks[self.cursor.block].as_table().is_none() {
            self.set_status("Place cursor inside a table to add a column", false);
            return false;
        }
        self.push_undo();
        let mut added = false;
        if let Some(t) = self.doc.blocks[self.cursor.block].as_table_mut() {
            if t.add_col() {
                self.cursor.cell_col = t.col_count() - 1;
                self.cursor.offset = t
                    .cell(self.cursor.cell_row, self.cursor.cell_col)
                    .map(|s| s.len())
                    .unwrap_or(0);
                added = true;
            }
        }
        if added {
            self.set_status("Added table column", false);
        } else {
            self.undo_stack.pop();
        }
        added
    }

    pub fn table_delete_row(&mut self) -> bool {
        self.clamp_cursor();
        if self.doc.blocks[self.cursor.block].as_table().is_none() {
            self.set_status("Place cursor inside a table to delete a row", false);
            return false;
        }
        self.push_undo();
        let mut deleted = false;
        if let Some(t) = self.doc.blocks[self.cursor.block].as_table_mut() {
            if t.delete_row(self.cursor.cell_row) {
                self.cursor.cell_row = self.cursor.cell_row.min(t.row_count().saturating_sub(1));
                self.cursor.offset = 0;
                deleted = true;
            }
        }
        if deleted {
            self.recompute_matches();
            self.set_status("Deleted table row", false);
        } else {
            self.undo_stack.pop();
            self.set_status("Cannot delete the last remaining row", false);
        }
        deleted
    }

    pub fn insert_page_break(&mut self) -> bool {
        self.clamp_cursor();
        if self.doc.blocks.len() + 2 > MAX_BLOCKS {
            return false;
        }
        self.push_undo();
        let idx = self.cursor.block + 1;
        self.doc.blocks.insert(idx, DocBlock::PageBreak);
        self.doc
            .blocks
            .insert(idx + 1, DocBlock::Paragraph(Paragraph::empty(ParaStyle::Normal)));
        self.cursor = DocCursor {
            block: idx + 1,
            offset: 0,
            cell_row: 0,
            cell_col: 0,
        };
        self.sel_anchor = None;
        self.ensure_cursor_visible();
        self.set_status("Inserted page break", false);
        true
    }

    // -----------------------------------------------------------------------
    // Find & Replace
    // -----------------------------------------------------------------------

    pub fn open_find_bar(&mut self, focus_replace: bool) {
        self.find_bar_open = true;
        self.focus = if focus_replace {
            FocusTarget::ReplaceInput
        } else {
            FocusTarget::FindInput
        };
        self.recompute_matches();
    }

    pub fn toggle_find_bar(&mut self) {
        if self.find_bar_open {
            self.close_find_bar();
        } else {
            self.open_find_bar(false);
        }
    }

    pub fn close_find_bar(&mut self) {
        self.find_bar_open = false;
        if matches!(self.focus, FocusTarget::FindInput | FocusTarget::ReplaceInput) {
            self.focus = FocusTarget::Editor;
        }
    }

    pub fn set_find_query(&mut self, q: &str) {
        self.find_query = String::from(&q[..clamp_char_boundary(q, MAX_INPUT_BYTES)]);
        self.recompute_matches();
    }

    pub fn set_replace_query(&mut self, q: &str) {
        self.replace_query = String::from(&q[..clamp_char_boundary(q, MAX_INPUT_BYTES)]);
    }

    pub fn recompute_matches(&mut self) {
        self.find_matches.clear();
        if self.find_query.is_empty() {
            self.active_match = 0;
            return;
        }
        let needle_low = self.find_query.to_ascii_lowercase();
        let nlen = needle_low.len();
        if nlen == 0 {
            return;
        }
        for (bi, block) in self.doc.blocks.iter().enumerate() {
            match block {
                DocBlock::Paragraph(p) => {
                    let plain = p.plain_text();
                    find_all_ci(&plain, &needle_low, |s, e| {
                        self.find_matches.push(FindMatch {
                            block_idx: bi,
                            cell_row: 0,
                            cell_col: 0,
                            start: s,
                            end: e,
                        });
                    });
                }
                DocBlock::Table(t) => {
                    for (ri, row) in t.rows.iter().enumerate() {
                        for (ci, cell) in row.iter().enumerate() {
                            find_all_ci(cell, &needle_low, |s, e| {
                                self.find_matches.push(FindMatch {
                                    block_idx: bi,
                                    cell_row: ri,
                                    cell_col: ci,
                                    start: s,
                                    end: e,
                                });
                            });
                        }
                    }
                }
                DocBlock::PageBreak => {}
            }
        }
        if self.active_match >= self.find_matches.len() {
            self.active_match = 0;
        }
    }

    pub fn find_next(&mut self) -> bool {
        self.recompute_matches();
        if self.find_matches.is_empty() {
            self.set_status("No matches found", false);
            return false;
        }
        let idx = self.active_match % self.find_matches.len();
        let m = self.find_matches[idx].clone();
        self.cursor = DocCursor {
            block: m.block_idx,
            offset: m.end,
            cell_row: m.cell_row,
            cell_col: m.cell_col,
        };
        if matches!(self.doc.blocks[m.block_idx], DocBlock::Paragraph(_)) {
            self.sel_anchor = Some(m.start);
        } else {
            self.sel_anchor = None;
        }
        self.active_match = (idx + 1) % self.find_matches.len();
        self.ensure_cursor_visible();
        self.set_status(
            format!("Match {} of {}", idx + 1, self.find_matches.len()),
            false,
        );
        true
    }

    pub fn replace_current(&mut self) -> bool {
        self.recompute_matches();
        if self.find_matches.is_empty() {
            self.set_status("No match to replace", false);
            return false;
        }
        let idx = self.active_match % self.find_matches.len();
        let m = self.find_matches[idx].clone();
        let repl = self.replace_query.clone();
        self.push_undo();
        match &mut self.doc.blocks[m.block_idx] {
            DocBlock::Paragraph(p) => {
                let fmt = p.format_at(m.start);
                let pos = p.delete_range(m.start, m.end);
                let new_end = p.insert_str(pos, &repl, fmt);
                self.cursor = DocCursor {
                    block: m.block_idx,
                    offset: new_end,
                    cell_row: 0,
                    cell_col: 0,
                };
                self.sel_anchor = None;
            }
            DocBlock::Table(t) => {
                if let Some(cell) = t.cell_mut(m.cell_row, m.cell_col) {
                    let s = clamp_char_boundary(cell, m.start);
                    let e = clamp_char_boundary(cell, m.end);
                    if s <= e {
                        cell.replace_range(s..e, &repl);
                        self.cursor = DocCursor {
                            block: m.block_idx,
                            offset: s + repl.len(),
                            cell_row: m.cell_row,
                            cell_col: m.cell_col,
                        };
                    }
                }
            }
            DocBlock::PageBreak => {}
        }
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status("Replaced 1 occurrence", false);
        true
    }

    pub fn replace_all(&mut self) -> usize {
        self.recompute_matches();
        if self.find_matches.is_empty() {
            self.set_status("No matches to replace", false);
            return 0;
        }
        let repl = self.replace_query.clone();
        let matches = self.find_matches.clone();
        let count = matches.len();
        self.push_undo();
        // Apply in reverse order so byte offsets stay valid within each paragraph/cell
        for m in matches.into_iter().rev() {
            match &mut self.doc.blocks[m.block_idx] {
                DocBlock::Paragraph(p) => {
                    let fmt = p.format_at(m.start);
                    let pos = p.delete_range(m.start, m.end);
                    p.insert_str(pos, &repl, fmt);
                }
                DocBlock::Table(t) => {
                    if let Some(cell) = t.cell_mut(m.cell_row, m.cell_col) {
                        let s = clamp_char_boundary(cell, m.start);
                        let e = clamp_char_boundary(cell, m.end);
                        if s <= e {
                            cell.replace_range(s..e, &repl);
                        }
                    }
                }
                DocBlock::PageBreak => {}
            }
        }
        self.sel_anchor = None;
        self.clamp_cursor();
        self.recompute_matches();
        self.set_status(format!("Replaced {count} occurrence(s)"), false);
        count
    }

    // -----------------------------------------------------------------------
    // Clipboard
    // -----------------------------------------------------------------------

    pub fn copy_text(&self) -> String {
        match self.focus {
            FocusTarget::PathInput => self.file_path.clone(),
            FocusTarget::FindInput => self.find_query.clone(),
            FocusTarget::ReplaceInput => self.replace_query.clone(),
            FocusTarget::Editor => {
                if let Some((a, b)) = self.selection_range() {
                    if let Some(p) = self.active_block().as_para() {
                        let plain = p.plain_text();
                        let lo = clamp_char_boundary(&plain, a);
                        let hi = clamp_char_boundary(&plain, b);
                        return String::from(&plain[lo..hi]);
                    }
                }
                self.active_text()
            }
        }
    }

    pub fn paste_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        if self.focus != FocusTarget::Editor {
            return self.insert_str(text);
        }
        let cleaned = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines = cleaned.split('\n');
        let Some(first) = lines.next() else {
            return false;
        };
        self.insert_str(first);
        for next_line in lines {
            if matches!(self.active_block(), DocBlock::Table(_)) {
                self.insert_str(" ");
                self.insert_str(next_line);
            } else {
                self.insert_newline();
                self.insert_str(next_line);
            }
        }
        true
    }

    // -----------------------------------------------------------------------
    // Hit Testing & Click-to-Cursor Placement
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
        if self.find_bar_open {
            if Layout::find_input_rect().contains_point(x, y) {
                return Some(HitTarget::FindInput);
            }
            if Layout::replace_input_rect().contains_point(x, y) {
                return Some(HitTarget::ReplaceInput);
            }
            if Layout::find_next_rect().contains_point(x, y) {
                return Some(HitTarget::FindNext);
            }
            if Layout::replace_one_rect().contains_point(x, y) {
                return Some(HitTarget::ReplaceOne);
            }
            if Layout::replace_all_rect().contains_point(x, y) {
                return Some(HitTarget::ReplaceAll);
            }
            if Layout::find_close_rect().contains_point(x, y) {
                return Some(HitTarget::FindClose);
            }
        }
        if Layout::sidebar_tab_rect(SidebarTab::Outline, self.find_bar_open).contains_point(x, y) {
            return Some(HitTarget::SidebarTab(SidebarTab::Outline));
        }
        if Layout::sidebar_tab_rect(SidebarTab::Files, self.find_bar_open).contains_point(x, y) {
            return Some(HitTarget::SidebarTab(SidebarTab::Files));
        }
        if self.sidebar_tab == SidebarTab::Files
            && Layout::sidebar_refresh_rect(self.find_bar_open).contains_point(x, y)
        {
            return Some(HitTarget::SidebarRefresh);
        }
        if Layout::sidebar_rect(self.find_bar_open).contains_point(x, y) {
            match self.sidebar_tab {
                SidebarTab::Outline => {
                    let outline = self.outline();
                    let vis = outline.len().saturating_sub(self.sidebar_scroll).min(MAX_SIDEBAR_ROWS);
                    for slot in 0..vis {
                        if Layout::sidebar_row_rect(SidebarTab::Outline, self.find_bar_open, slot)
                            .contains_point(x, y)
                        {
                            return Some(HitTarget::OutlineRow(self.sidebar_scroll + slot));
                        }
                    }
                }
                SidebarTab::Files => {
                    let vis = self
                        .home_files
                        .len()
                        .saturating_sub(self.sidebar_scroll)
                        .min(MAX_SIDEBAR_ROWS);
                    for slot in 0..vis {
                        if Layout::sidebar_row_rect(SidebarTab::Files, self.find_bar_open, slot)
                            .contains_point(x, y)
                        {
                            return Some(HitTarget::FileRow(self.sidebar_scroll + slot));
                        }
                    }
                }
            }
        }
        if Layout::scrollbar_rect(self.find_bar_open).contains_point(x, y) {
            return Some(HitTarget::Scrollbar);
        }
        if Layout::viewport_rect(self.find_bar_open).contains_point(x, y) {
            return Some(HitTarget::PaperCanvas);
        }
        None
    }

    /// Map a mouse click `(px, py)` inside the viewport to the exact block, cell, and character caret.
    pub fn place_cursor_from_pixel(&mut self, px: i32, py: i32) {
        let vp = Layout::viewport_rect(self.find_bar_open);
        let paper_x = Layout::paper_left(self.find_bar_open);
        let content_left = paper_x + PAPER_MARGIN_X;
        let doc_y = (py - vp.top) + self.scroll_y - PAPER_OUTER_PAD_Y;
        let lay = self.layout();
        if lay.blocks.is_empty() {
            return;
        }

        // Find block containing doc_y (or closest block)
        let mut chosen = lay.blocks.len() - 1;
        for bl in &lay.blocks {
            if doc_y < bl.top + bl.height {
                chosen = bl.block_idx;
                break;
            }
        }
        let bl = &lay.blocks[chosen];
        self.cursor.block = chosen;
        self.sel_anchor = None;
        self.focus = FocusTarget::Editor;

        match (&self.doc.blocks[chosen], &bl.kind) {
            (
                DocBlock::Paragraph(p),
                BlockLayoutKind::Paragraph {
                    lines,
                    line_h,
                    indent_x,
                    prefix_w,
                },
            ) => {
                let plain = p.plain_text();
                let font_px = p.style.font_px();
                let mut target_line = lines.last().unwrap();
                for ln in lines {
                    if doc_y < ln.y + *line_h {
                        target_line = ln;
                        break;
                    }
                }
                let text_left = match p.align {
                    Align::Left => content_left + *indent_x + *prefix_w,
                    Align::Center => {
                        content_left + ((PAPER_CONTENT_W - target_line.width_est).max(0) / 2)
                    }
                    Align::Right => {
                        (content_left + PAPER_CONTENT_W - target_line.width_est).max(content_left)
                    }
                };
                let rel_x = (px - text_left).max(0);
                let slice = &plain[target_line.byte_start..target_line.byte_end];
                let mut acc = 0i32;
                let mut best_off = target_line.byte_end;
                for (bi, ch) in slice.char_indices() {
                    let cw = char_width_est(ch, font_px);
                    if rel_x < acc + cw / 2 {
                        best_off = target_line.byte_start + bi;
                        break;
                    }
                    acc += cw;
                }
                self.cursor.offset = best_off;
                self.cursor.cell_row = 0;
                self.cursor.cell_col = 0;
            }
            (
                DocBlock::Table(t),
                BlockLayoutKind::Table {
                    cols,
                    col_widths,
                    row_heights,
                    rows,
                },
            ) => {
                let mut r_found = rows.saturating_sub(1);
                let mut ry = bl.top;
                for (ri, &rh) in row_heights.iter().enumerate() {
                    if doc_y < ry + rh {
                        r_found = ri;
                        break;
                    }
                    ry += rh;
                }
                let mut c_found = cols.saturating_sub(1);
                let mut cx = content_left;
                let mut cw_found = col_widths.last().copied().unwrap_or(PAPER_CONTENT_W);
                for (ci, &cw) in col_widths.iter().enumerate() {
                    if px < cx + cw {
                        c_found = ci;
                        cw_found = cw;
                        break;
                    }
                    cx += cw;
                }
                self.cursor.cell_row = r_found.min(rows.saturating_sub(1));
                self.cursor.cell_col = c_found.min(cols.saturating_sub(1));
                let cell = t
                    .cell(self.cursor.cell_row, self.cursor.cell_col)
                    .unwrap_or("");
                let lines = wrap_paragraph_lines(cell, 12, (cw_found - 12).max(24), 0, 16);
                let rh_found = row_heights.get(self.cursor.cell_row).copied().unwrap_or(28);
                let text_top = ry + ((rh_found - (lines.len() as i32) * 16) / 2).max(3);
                let line_idx = (((doc_y - text_top).max(0)) / 16) as usize;
                let target_line = lines.get(line_idx).or_else(|| lines.last());
                let rel_x = (px - (cx + 6)).max(0);
                let mut best_off = cell.len();
                if let Some(ln) = target_line {
                    let slice = &cell[ln.byte_start..ln.byte_end];
                    best_off = ln.byte_end;
                    let mut acc = 0i32;
                    for (bi, ch) in slice.char_indices() {
                        let cw = char_width_est(ch, 12);
                        if rel_x < acc + cw / 2 {
                            best_off = ln.byte_start + bi;
                            break;
                        }
                        acc += cw;
                    }
                }
                self.cursor.offset = best_off;
            }
            _ => {
                self.cursor.offset = 0;
            }
        }
        self.sync_typing_fmt();
    }

    #[cfg(not(target_os = "none"))]
    pub fn export_text_preview(&self) -> String {
        export_plain_text(&self.doc)
    }
}

impl Default for WordStudioState {
    fn default() -> Self {
        Self::new()
    }
}

/// ASCII case-insensitive substring matcher preserving exact UTF-8 byte offsets in `haystack`.
fn find_all_ci<F: FnMut(usize, usize)>(haystack: &str, needle_ascii_low: &str, mut cb: F) {
    let hb = haystack.as_bytes();
    let nb = needle_ascii_low.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return;
    }
    let mut i = 0usize;
    while i + nb.len() <= hb.len() {
        if haystack.is_char_boundary(i) && haystack.is_char_boundary(i + nb.len()) {
            let mut matched = true;
            for j in 0..nb.len() {
                if hb[i + j].to_ascii_lowercase() != nb[j] {
                    matched = false;
                    break;
                }
            }
            if matched {
                cb(i, i + nb.len());
                i += nb.len();
                continue;
            }
        }
        i += 1;
    }
}
