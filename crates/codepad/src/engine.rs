//! Pure `no_std + alloc` multi-tab source code editor engine and integer layout
//! for CodePad Editor. Compiles cleanly on both host (`cargo test`) and
//! FreeModOS bare-metal (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::SemanticLogger;
use gui_core::{Rect, FONT_W};

use crate::highlight::Language;

// ---------------------------------------------------------------------------
// Window & Layout Constants (strictly integer math, fits inside 1024x768)
// ---------------------------------------------------------------------------

pub const WIN_W: u32 = 840;
pub const WIN_H: u32 = 580;
pub const WIN_X: i32 = 92;
pub const WIN_Y: i32 = 48;

pub const TABBAR_TOP: i32 = 32;
pub const TABBAR_H: i32 = 32;
pub const TOOLBAR_TOP: i32 = 64;
pub const TOOLBAR_H: i32 = 36;
pub const FINDBAR_TOP: i32 = 100;
pub const FINDBAR_H: i32 = 36;
pub const STATUSBAR_H: i32 = 26;
pub const STATUSBAR_TOP: i32 = WIN_H as i32 - STATUSBAR_H; // 554

pub const DRAWER_W: i32 = 216;
pub const DRAWER_HEADER_H: i32 = 30;
pub const DRAWER_ROW_H: i32 = 26;
pub const MAX_DRAWER_ROWS: usize = 14;

pub const GUTTER_W: i32 = 52;
pub const TEXT_PAD_X: i32 = 6;
pub const TEXT_PAD_Y: i32 = 6;
pub const LINE_H: i32 = 18;
pub const SCROLLBAR_W: i32 = 10;

pub const MAX_VISIBLE_TABS: usize = 5;
pub const MAX_TABS: usize = 12;
pub const MAX_UNDO: usize = 64;
pub const MAX_DOC_BYTES: usize = 256 * 1024;
pub const MAX_QUERY_BYTES: usize = 96;

// ---------------------------------------------------------------------------
// Layout & Hit-Testing (Single Source of Truth for ui.rs & semantic.rs)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarId {
    New,
    OpenHome,
    Save,
    Undo,
    Redo,
    Find,
    WordWrap,
    Language,
    Copy,
    Paste,
}

impl ToolbarId {
    pub const ALL: [ToolbarId; 10] = [
        ToolbarId::New,
        ToolbarId::OpenHome,
        ToolbarId::Save,
        ToolbarId::Undo,
        ToolbarId::Redo,
        ToolbarId::Find,
        ToolbarId::WordWrap,
        ToolbarId::Language,
        ToolbarId::Copy,
        ToolbarId::Paste,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Tab(usize),
    TabClose(usize),
    TabNew,
    Toolbar(ToolbarId),
    FindInput,
    ReplaceInput,
    FindNext,
    ReplaceOne,
    ReplaceAll,
    FindClose,
    DrawerRefresh,
    DrawerClose,
    DrawerFile(usize),
    EditorArea,
    Scrollbar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Editor,
    FindInput,
    ReplaceInput,
}

pub struct Layout;

impl Layout {
    pub fn app_control_rect() -> Rect {
        Rect::from_xywh(0, 0, WIN_W as i32, TABBAR_TOP)
    }

    pub fn tabbar_rect() -> Rect {
        Rect::new(1, TABBAR_TOP, WIN_W as i32 - 1, TABBAR_TOP + TABBAR_H)
    }

    pub fn toolbar_rect() -> Rect {
        Rect::new(1, TOOLBAR_TOP, WIN_W as i32 - 1, TOOLBAR_TOP + TOOLBAR_H)
    }

    pub fn findbar_rect() -> Rect {
        Rect::new(1, FINDBAR_TOP, WIN_W as i32 - 1, FINDBAR_TOP + FINDBAR_H)
    }

    pub fn workspace_top(find_open: bool) -> i32 {
        if find_open {
            FINDBAR_TOP + FINDBAR_H
        } else {
            TOOLBAR_TOP + TOOLBAR_H
        }
    }

    pub fn statusbar_rect() -> Rect {
        Rect::new(1, STATUSBAR_TOP, WIN_W as i32 - 1, WIN_H as i32 - 1)
    }

    pub fn status_left_rect() -> Rect {
        Rect::new(10, STATUSBAR_TOP + 2, 438, WIN_H as i32 - 2)
    }

    pub fn status_right_rect() -> Rect {
        Rect::new(444, STATUSBAR_TOP + 2, WIN_W as i32 - 10, WIN_H as i32 - 2)
    }

    /// Compute `(tab_width, visible_count)` for the tab bar.
    pub fn tab_metrics(total_tabs: usize, tab_scroll: usize) -> (i32, usize) {
        let vis = total_tabs.saturating_sub(tab_scroll).min(MAX_VISIBLE_TABS).max(1);
        let avail = 758 - ((vis as i32 - 1) * 4);
        let w = (avail / vis as i32).clamp(112, 158);
        (w, vis)
    }

    /// Full visual rect for visible tab slot `slot` (`0..vis`).
    pub fn tab_full_rect(slot: usize, total_tabs: usize, tab_scroll: usize) -> Rect {
        let (w, _) = Self::tab_metrics(total_tabs, tab_scroll);
        let x = 8 + (slot as i32) * (w + 4);
        Rect::from_xywh(x, TABBAR_TOP + 4, w, TABBAR_H - 4)
    }

    /// Clickable tab body rect (excludes the close `x` button so semantic rects never overlap).
    pub fn tab_select_rect(slot: usize, total_tabs: usize, tab_scroll: usize) -> Rect {
        let r = Self::tab_full_rect(slot, total_tabs, tab_scroll);
        Rect::new(r.left, r.top, (r.right - 24).max(r.left + 20), r.bottom)
    }

    /// Close `x` button rect inside visible tab slot `slot`.
    pub fn tab_close_rect(slot: usize, total_tabs: usize, tab_scroll: usize) -> Rect {
        let r = Self::tab_full_rect(slot, total_tabs, tab_scroll);
        Rect::from_xywh(r.right - 22, r.top + 5, 18, 18)
    }

    /// `+ New` tab button immediately to the right of visible tabs.
    pub fn tab_new_rect(total_tabs: usize, tab_scroll: usize) -> Rect {
        let (w, vis) = Self::tab_metrics(total_tabs, tab_scroll);
        let x = (8 + (vis as i32) * (w + 4)).min(WIN_W as i32 - 66);
        Rect::from_xywh(x, TABBAR_TOP + 6, 56, 22)
    }

    pub fn toolbar_rect_for(id: ToolbarId) -> Rect {
        let y = TOOLBAR_TOP + 5;
        let h = 26;
        match id {
            ToolbarId::New => Rect::from_xywh(10, y, 50, h),
            ToolbarId::OpenHome => Rect::from_xywh(66, y, 94, h),
            ToolbarId::Save => Rect::from_xywh(166, y, 54, h),
            ToolbarId::Undo => Rect::from_xywh(236, y, 54, h),
            ToolbarId::Redo => Rect::from_xywh(296, y, 54, h),
            ToolbarId::Find => Rect::from_xywh(366, y, 54, h),
            ToolbarId::WordWrap => Rect::from_xywh(436, y, 104, h),
            ToolbarId::Language => Rect::from_xywh(556, y, 122, h),
            ToolbarId::Copy => Rect::from_xywh(694, y, 64, h),
            ToolbarId::Paste => Rect::from_xywh(764, y, 66, h),
        }
    }

    pub fn find_input_rect() -> Rect {
        Rect::from_xywh(46, FINDBAR_TOP + 5, 210, 26)
    }

    pub fn find_matches_rect() -> Rect {
        Rect::from_xywh(262, FINDBAR_TOP + 7, 68, 22)
    }

    pub fn replace_input_rect() -> Rect {
        Rect::from_xywh(374, FINDBAR_TOP + 5, 200, 26)
    }

    pub fn find_next_rect() -> Rect {
        Rect::from_xywh(580, FINDBAR_TOP + 5, 56, 26)
    }

    pub fn replace_one_rect() -> Rect {
        Rect::from_xywh(642, FINDBAR_TOP + 5, 70, 26)
    }

    pub fn replace_all_rect() -> Rect {
        Rect::from_xywh(718, FINDBAR_TOP + 5, 78, 26)
    }

    pub fn find_close_rect() -> Rect {
        Rect::from_xywh(802, FINDBAR_TOP + 5, 28, 26)
    }

    pub fn drawer_rect(find_open: bool) -> Rect {
        let top = Self::workspace_top(find_open);
        Rect::new(1, top, 1 + DRAWER_W, STATUSBAR_TOP)
    }

    pub fn drawer_heading_rect(find_open: bool) -> Rect {
        let top = Self::workspace_top(find_open);
        Rect::new(10, top + 4, 122, top + DRAWER_HEADER_H - 4)
    }

    pub fn drawer_refresh_rect(find_open: bool) -> Rect {
        let top = Self::workspace_top(find_open);
        Rect::from_xywh(124, top + 4, 58, 22)
    }

    pub fn drawer_close_rect(find_open: bool) -> Rect {
        let top = Self::workspace_top(find_open);
        Rect::from_xywh(186, top + 4, 24, 22)
    }

    pub fn drawer_row_rect(find_open: bool, row: usize) -> Rect {
        let top = Self::workspace_top(find_open) + DRAWER_HEADER_H + 4 + (row as i32) * DRAWER_ROW_H;
        Rect::new(6, top, DRAWER_W - 4, top + DRAWER_ROW_H - 2)
    }

    pub fn drawer_list_rect(find_open: bool) -> Rect {
        let top = Self::workspace_top(find_open) + DRAWER_HEADER_H;
        Rect::new(2, top, DRAWER_W, STATUSBAR_TOP - 1)
    }

    pub fn editor_panel_rect(find_open: bool, drawer_open: bool) -> Rect {
        let left = if drawer_open { 1 + DRAWER_W } else { 1 };
        let top = Self::workspace_top(find_open);
        Rect::new(left, top, WIN_W as i32 - 1, STATUSBAR_TOP)
    }

    pub fn gutter_rect(find_open: bool, drawer_open: bool) -> Rect {
        let ep = Self::editor_panel_rect(find_open, drawer_open);
        Rect::new(ep.left, ep.top, ep.left + GUTTER_W, ep.bottom)
    }

    pub fn code_text_rect(find_open: bool, drawer_open: bool) -> Rect {
        let ep = Self::editor_panel_rect(find_open, drawer_open);
        Rect::new(
            ep.left + GUTTER_W + TEXT_PAD_X,
            ep.top + TEXT_PAD_Y,
            ep.right - SCROLLBAR_W - 4,
            ep.bottom - 4,
        )
    }

    pub fn scrollbar_rect(find_open: bool, drawer_open: bool) -> Rect {
        let ep = Self::editor_panel_rect(find_open, drawer_open);
        Rect::new(ep.right - SCROLLBAR_W - 1, ep.top + 2, ep.right - 2, ep.bottom - 2)
    }

    pub fn visible_rows(find_open: bool) -> usize {
        let h = STATUSBAR_TOP - Self::workspace_top(find_open) - TEXT_PAD_Y - 4;
        (h / LINE_H).max(1) as usize
    }

    pub fn visible_cols(find_open: bool, drawer_open: bool) -> usize {
        let tr = Self::code_text_rect(find_open, drawer_open);
        (tr.width() / FONT_W).max(12) as usize
    }
}

// ---------------------------------------------------------------------------
// UTF-8 Safe Text Helpers
// ---------------------------------------------------------------------------

pub fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let i = clamp_char_boundary(s, idx);
    if i == 0 {
        return 0;
    }
    let mut p = i - 1;
    while p > 0 && !s.is_char_boundary(p) {
        p -= 1;
    }
    p
}

pub fn next_char_boundary(s: &str, idx: usize) -> usize {
    let i = clamp_char_boundary(s, idx);
    if i >= s.len() {
        return s.len();
    }
    match s[i..].chars().next() {
        Some(ch) => i + ch.len_utf8(),
        None => s.len(),
    }
}

pub fn normalize_line_endings(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_DOC_BYTES));
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                let _ = chars.next();
            }
            if out.len() + 1 > MAX_DOC_BYTES {
                break;
            }
            out.push('\n');
        } else if ch == '\t' {
            if out.len() + 4 > MAX_DOC_BYTES {
                break;
            }
            out.push_str("    ");
        } else if ch == '\n' || (!ch.is_control()) {
            let need = ch.len_utf8();
            if out.len() + need > MAX_DOC_BYTES {
                break;
            }
            out.push(ch);
        }
    }
    out
}

pub fn sanitize_home_filename(title: &str) -> String {
    let base = title.rsplit('/').next().unwrap_or(title).trim();
    let mut clean = String::new();
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            clean.push(ch);
        } else if ch == ' ' {
            clean.push('_');
        }
        if clean.len() >= 48 {
            break;
        }
    }
    let trimmed = clean.trim_matches('.');
    if trimmed.is_empty() {
        String::from("untitled.txt")
    } else {
        String::from(trimmed)
    }
}

// ---------------------------------------------------------------------------
// Visual Row Projection (Supports Word Wrap & Unwrapped Monospace Grid)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualRow {
    pub line_idx: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub char_col_start: usize,
    pub is_wrap_continuation: bool,
}

pub fn build_visual_rows(text: &str, wrap_cols: Option<usize>) -> Vec<VisualRow> {
    let mut rows = Vec::new();
    let mut line_idx = 0usize;
    let mut line_start = 0usize;
    let max_cols = wrap_cols.map(|c| c.max(8));

    loop {
        let line_end = match text[line_start..].find('\n') {
            Some(rel) => line_start + rel,
            None => text.len(),
        };
        let line = &text[line_start..line_end];

        match max_cols {
            None => {
                rows.push(VisualRow {
                    line_idx,
                    byte_start: line_start,
                    byte_end: line_end,
                    char_col_start: 0,
                    is_wrap_continuation: false,
                });
            }
            Some(limit) => {
                if line.is_empty() {
                    rows.push(VisualRow {
                        line_idx,
                        byte_start: line_start,
                        byte_end: line_end,
                        char_col_start: 0,
                        is_wrap_continuation: false,
                    });
                } else {
                    let mut seg_start = 0usize;
                    let mut seg_col_start = 0usize;
                    let mut col_count = 0usize;
                    let mut cont = false;
                    for (ci, ch) in line.char_indices() {
                        if col_count >= limit && ci > seg_start {
                            rows.push(VisualRow {
                                line_idx,
                                byte_start: line_start + seg_start,
                                byte_end: line_start + ci,
                                char_col_start: seg_col_start,
                                is_wrap_continuation: cont,
                            });
                            seg_col_start += col_count;
                            seg_start = ci;
                            col_count = 0;
                            cont = true;
                        }
                        let _ = ch;
                        col_count += 1;
                    }
                    rows.push(VisualRow {
                        line_idx,
                        byte_start: line_start + seg_start,
                        byte_end: line_end,
                        char_col_start: seg_col_start,
                        is_wrap_continuation: cont,
                    });
                }
            }
        }

        if line_end >= text.len() {
            break;
        }
        line_start = line_end + 1;
        line_idx += 1;
    }

    if rows.is_empty() {
        rows.push(VisualRow {
            line_idx: 0,
            byte_start: 0,
            byte_end: 0,
            char_col_start: 0,
            is_wrap_continuation: false,
        });
    }
    rows
}

// ---------------------------------------------------------------------------
// Document Buffer & Undo/Redo Stack
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoSnapshot {
    pub text: String,
    pub cursor: usize,
}

#[derive(Debug, Clone)]
pub struct DocumentTab {
    pub title: String,
    pub path: Option<String>,
    pub language: Language,
    pub text: String,
    pub cursor: usize,
    pub selection_anchor: Option<usize>,
    pub preferred_col: Option<usize>,
    pub scroll_y: usize,
    pub scroll_x: usize,
    pub dirty: bool,
    pub undo_stack: Vec<UndoSnapshot>,
    pub redo_stack: Vec<UndoSnapshot>,
}

impl DocumentTab {
    pub fn new(title: &str, path: Option<String>, language: Language, content: &str) -> Self {
        let text = normalize_line_endings(content);
        Self {
            title: String::from(title),
            path,
            language,
            text,
            cursor: 0,
            selection_anchor: None,
            preferred_col: None,
            scroll_y: 0,
            scroll_x: 0,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnapshot {
            text: self.text.clone(),
            cursor: self.cursor,
        });
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let a = clamp_char_boundary(&self.text, self.selection_anchor?);
        let b = clamp_char_boundary(&self.text, self.cursor);
        if a == b {
            None
        } else if a < b {
            Some((a, b))
        } else {
            Some((b, a))
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection_anchor = None;
    }

    pub fn cursor_line_col(&self) -> (usize, usize) {
        let c = clamp_char_boundary(&self.text, self.cursor);
        let prefix = &self.text[..c];
        let mut line = 1usize;
        let mut last_nl = 0usize;
        for (idx, b) in prefix.bytes().enumerate() {
            if b == b'\n' {
                line += 1;
                last_nl = idx + 1;
            }
        }
        let col = prefix[last_nl..].chars().count() + 1;
        (line, col)
    }

    pub fn current_line_bounds(&self) -> (usize, usize) {
        let c = clamp_char_boundary(&self.text, self.cursor);
        let start = self.text[..c].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let end = self.text[c..].find('\n').map(|i| c + i).unwrap_or(self.text.len());
        (start, end)
    }

    pub fn delete_selection_no_undo(&mut self) -> bool {
        if let Some((a, b)) = self.selection_range() {
            self.text.replace_range(a..b, "");
            self.cursor = a;
            self.selection_anchor = None;
            return true;
        }
        false
    }
}

// ---------------------------------------------------------------------------
// /home File Browser Entry
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskFileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
}

// ---------------------------------------------------------------------------
// Starter Buffers
// ---------------------------------------------------------------------------

pub const SAMPLE_WELCOME_RS: &str = "\
//! CodePad Editor - Native FreeModOS Source Editor
// Press Ctrl+F to Find/Replace, Ctrl+S to Save to /home, Ctrl+N for a New Tab.

use alloc::vec::Vec;

#[derive(Debug, Clone)]
pub struct BufferStats {
    pub lines: usize,
    pub words: usize,
    pub bytes: usize,
}

/// Analyze a UTF-8 document without floating-point arithmetic.
pub fn analyze_buffer(src: &str) -> BufferStats {
    let lines = src.bytes().filter(|&b| b == b'\\n').count() + 1;
    let words = src.split_whitespace().count();
    BufferStats {
        lines,
        words,
        bytes: src.len(),
    }
}

pub fn greet(target: &str) -> Vec<&'static str> {
    let modes = vec![\"Rust\", \"C/C++\", \"Python\", \"JSON\", \"Markdown\", \"TOML\"];
    let _count: usize = 0x06;
    if target.is_empty() {
        return Vec::new();
    }
    modes
}
";

pub const SAMPLE_NOTES_MD: &str = "\
# CodePad Editor Guide

Welcome to **CodePad**, a 100% original MIT-licensed native `uitk` code editor for FreeModOS.

## Keyboard Shortcuts
- `Ctrl+N` - Open a new buffer tab
- `Ctrl+W` - Close the active tab
- `Ctrl+S` - Save active document to `/home`
- `Ctrl+O` - Toggle `/home` file browser drawer
- `Ctrl+F` / `Ctrl+H` - Toggle Find & Replace bar (`F3` for Next)
- `Ctrl+Z` / `Ctrl+Y` - Multi-level Undo & Redo
- `Ctrl+C` / `Ctrl+X` / `Ctrl+V` - Clipboard Copy, Cut & Paste
- `Ctrl+A` - Select entire buffer
- `Alt+Z` - Toggle Word Wrap
- `Alt+F4` - Close CodePad cleanly

## Syntax Highlighting
Switch languages anytime via the toolbar `Lang` button:
```rust
fn main() {
    let status = \"Ready to code on FreeModOS!\";
}
```

> Tip: If `/home/sample.txt` exists on disk, CodePad loads it automatically on launch!
";

pub const SAMPLE_CONFIG_TOML: &str = "\
# CodePad Default Workspace Configuration
[editor]
tab_width = 4
word_wrap = false
auto_indent = true
encoding = \"UTF-8\"

[theme]
style = \"dark-glass\"
accent = \"emerald\"
line_numbers = true

[files]
default_dir = \"/home\"
autoload_sample = \"/home/sample.txt\"
max_undo_levels = 64
";

// ---------------------------------------------------------------------------
// Core Multi-Tab CodePad Engine
// ---------------------------------------------------------------------------

pub struct CodePadState {
    pub tabs: Vec<DocumentTab>,
    pub active_tab: usize,
    pub tab_scroll: usize,
    pub next_untitled: usize,
    pub word_wrap: bool,
    pub find_bar_open: bool,
    pub find_query: String,
    pub find_cursor: usize,
    pub replace_query: String,
    pub replace_cursor: usize,
    pub find_matches: Vec<(usize, usize)>,
    pub current_match: Option<usize>,
    pub open_drawer_open: bool,
    pub home_files: Vec<DiskFileEntry>,
    pub drawer_scroll: usize,
    pub focus: FocusTarget,
    pub status_msg: String,
    pub status_is_error: bool,
    pub sem_log: SemanticLogger,
}

impl CodePadState {
    /// Initialize CodePad with 3 crisp ready-to-edit tabs:
    /// 1. `welcome.rs` (Rust sample code)
    /// 2. `notes.md` (Markdown guide)
    /// 3. `/home/sample.txt` if present on disk, otherwise `config.toml`.
    pub fn new(sample_from_disk: Option<(&str, &str)>) -> Self {
        let tab0 = DocumentTab::new("welcome.rs", None, Language::Rust, SAMPLE_WELCOME_RS);
        let tab1 = DocumentTab::new("notes.md", None, Language::Markdown, SAMPLE_NOTES_MD);
        let (tab2, status) = match sample_from_disk {
            Some((path, content)) => {
                let name = path.rsplit('/').next().unwrap_or("sample.txt");
                let lang = Language::from_filename(name);
                (
                    DocumentTab::new(name, Some(String::from(path)), lang, content),
                    format!("Ready — loaded {path} ({} B)", content.len()),
                )
            }
            None => (
                DocumentTab::new("config.toml", None, Language::Toml, SAMPLE_CONFIG_TOML),
                String::from("Ready — 3 tabs open (Ctrl+F Find, Ctrl+S Save to /home)"),
            ),
        };

        Self {
            tabs: vec![tab0, tab1, tab2],
            active_tab: 0,
            tab_scroll: 0,
            next_untitled: 1,
            word_wrap: false,
            find_bar_open: false,
            find_query: String::new(),
            find_cursor: 0,
            replace_query: String::new(),
            replace_cursor: 0,
            find_matches: Vec::new(),
            current_match: None,
            open_drawer_open: false,
            home_files: Vec::new(),
            drawer_scroll: 0,
            focus: FocusTarget::Editor,
            status_msg: status,
            status_is_error: false,
            sem_log: SemanticLogger::new("codepad"),
        }
    }

    pub fn doc(&self) -> &DocumentTab {
        let idx = self.active_tab.min(self.tabs.len().saturating_sub(1));
        &self.tabs[idx]
    }

    pub fn doc_mut(&mut self) -> &mut DocumentTab {
        let idx = self.active_tab.min(self.tabs.len().saturating_sub(1));
        self.active_tab = idx;
        &mut self.tabs[idx]
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_msg = msg.into();
        self.status_is_error = is_error;
    }

    pub fn status_right_text(&self) -> String {
        let d = self.doc();
        let (ln, col) = d.cursor_line_col();
        let wrap = if self.word_wrap { "Wrap" } else { "NoWrap" };
        let saved = if d.dirty { "Modified" } else { "Saved" };
        format!("Ln {ln}, Col {col} | UTF-8 | {} | {wrap} | {saved}", d.language.label())
    }

    pub fn visible_tab_range(&self) -> (usize, usize) {
        let start = self.tab_scroll.min(self.tabs.len().saturating_sub(1));
        let end = (start + MAX_VISIBLE_TABS).min(self.tabs.len());
        (start, end)
    }

    fn ensure_active_tab_visible(&mut self) {
        if self.active_tab < self.tab_scroll {
            self.tab_scroll = self.active_tab;
        } else if self.active_tab >= self.tab_scroll + MAX_VISIBLE_TABS {
            self.tab_scroll = self.active_tab + 1 - MAX_VISIBLE_TABS;
        }
        let max_scroll = self.tabs.len().saturating_sub(MAX_VISIBLE_TABS);
        if self.tab_scroll > max_scroll {
            self.tab_scroll = max_scroll;
        }
    }

    pub fn visual_rows_for_active(&self) -> Vec<VisualRow> {
        let wrap_cols = if self.word_wrap {
            Some(Layout::visible_cols(self.find_bar_open, self.open_drawer_open))
        } else {
            None
        };
        build_visual_rows(&self.doc().text, wrap_cols)
    }

    /// Locate `(visual_row_index, col_in_visual_row)` for the active tab's cursor.
    pub fn cursor_visual_pos(&self, rows: &[VisualRow]) -> (usize, usize) {
        let doc = self.doc();
        let cur = clamp_char_boundary(&doc.text, doc.cursor);
        for (ri, r) in rows.iter().enumerate() {
            let is_last_of_line = rows.get(ri + 1).map(|n| n.line_idx != r.line_idx).unwrap_or(true);
            if cur >= r.byte_start && (cur < r.byte_end || (is_last_of_line && cur == r.byte_end)) {
                let col = doc.text[r.byte_start..cur].chars().count();
                return (ri, col);
            }
        }
        let last = rows.len().saturating_sub(1);
        let r = &rows[last];
        let col = doc.text[r.byte_start..r.byte_end].chars().count();
        (last, col)
    }

    pub fn ensure_cursor_visible(&mut self) {
        let vis_rows = Layout::visible_rows(self.find_bar_open);
        let vis_cols = Layout::visible_cols(self.find_bar_open, self.open_drawer_open);
        let rows = self.visual_rows_for_active();
        let (vrow, vcol) = self.cursor_visual_pos(&rows);
        let wrap = self.word_wrap;
        let doc = self.doc_mut();

        if vrow < doc.scroll_y {
            doc.scroll_y = vrow;
        } else if vrow >= doc.scroll_y + vis_rows {
            doc.scroll_y = vrow + 1 - vis_rows;
        }
        let max_sy = rows.len().saturating_sub(vis_rows);
        if doc.scroll_y > max_sy {
            doc.scroll_y = max_sy;
        }

        if wrap {
            doc.scroll_x = 0;
        } else if vcol < doc.scroll_x {
            doc.scroll_x = vcol;
        } else if vcol >= doc.scroll_x + vis_cols.saturating_sub(1) {
            doc.scroll_x = vcol + 1 - vis_cols.saturating_sub(1).max(1);
        }
    }

    // -----------------------------------------------------------------------
    // Tab Management
    // -----------------------------------------------------------------------

    pub fn new_tab(&mut self) -> bool {
        if self.tabs.len() >= MAX_TABS {
            self.set_status(format!("Tab limit reached ({MAX_TABS} open tabs)"), true);
            return false;
        }
        let title = format!("untitled-{}.txt", self.next_untitled);
        self.next_untitled += 1;
        self.tabs.push(DocumentTab::new(&title, None, Language::Plain, ""));
        self.active_tab = self.tabs.len() - 1;
        self.ensure_active_tab_visible();
        self.focus = FocusTarget::Editor;
        self.recompute_matches();
        self.set_status(format!("Created new tab {title}"), false);
        true
    }

    pub fn select_tab(&mut self, idx: usize) -> bool {
        if idx >= self.tabs.len() {
            return false;
        }
        self.active_tab = idx;
        self.ensure_active_tab_visible();
        self.recompute_matches();
        self.ensure_cursor_visible();
        let title = self.doc().title.clone();
        self.set_status(format!("Switched to {title}"), false);
        true
    }

    pub fn next_tab(&mut self) {
        if !self.tabs.is_empty() {
            let next = (self.active_tab + 1) % self.tabs.len();
            self.select_tab(next);
        }
    }

    pub fn prev_tab(&mut self) {
        if !self.tabs.is_empty() {
            let prev = if self.active_tab == 0 {
                self.tabs.len() - 1
            } else {
                self.active_tab - 1
            };
            self.select_tab(prev);
        }
    }

    pub fn close_tab(&mut self, idx: usize) -> bool {
        if idx >= self.tabs.len() {
            return false;
        }
        let closed_name = self.tabs[idx].title.clone();
        if self.tabs.len() == 1 {
            let title = format!("untitled-{}.txt", self.next_untitled);
            self.next_untitled += 1;
            self.tabs[0] = DocumentTab::new(&title, None, Language::Plain, "");
            self.active_tab = 0;
            self.tab_scroll = 0;
            self.recompute_matches();
            self.set_status(format!("Closed {closed_name}; opened fresh {title}"), false);
            return true;
        }
        self.tabs.remove(idx);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if idx < self.active_tab {
            self.active_tab -= 1;
        }
        self.ensure_active_tab_visible();
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status(format!("Closed {closed_name}"), false);
        true
    }

    pub fn open_disk_file(&mut self, path: &str, content: &str) {
        if let Some(existing) = self
            .tabs
            .iter()
            .position(|t| t.path.as_deref() == Some(path))
        {
            let norm = normalize_line_endings(content);
            let tab = &mut self.tabs[existing];
            tab.text = norm;
            tab.cursor = 0;
            tab.selection_anchor = None;
            tab.dirty = false;
            tab.scroll_y = 0;
            tab.scroll_x = 0;
            self.active_tab = existing;
            self.ensure_active_tab_visible();
            self.recompute_matches();
            self.focus = FocusTarget::Editor;
            self.set_status(format!("Reloaded {path} ({} B)", content.len()), false);
            return;
        }

        let name = path.rsplit('/').next().unwrap_or("file.txt");
        let lang = Language::from_filename(name);
        let new_doc = DocumentTab::new(name, Some(String::from(path)), lang, content);

        if self.tabs.len() >= MAX_TABS {
            // Reuse active tab if at cap
            self.tabs[self.active_tab] = new_doc;
        } else {
            self.tabs.push(new_doc);
            self.active_tab = self.tabs.len() - 1;
        }
        self.ensure_active_tab_visible();
        self.recompute_matches();
        self.focus = FocusTarget::Editor;
        self.set_status(format!("Opened {path} ({} B)", content.len()), false);
    }

    pub fn save_target_path(&self) -> String {
        if let Some(ref p) = self.doc().path {
            if p.starts_with('/') {
                return p.clone();
            }
        }
        format!("/home/{}", sanitize_home_filename(&self.doc().title))
    }

    pub fn mark_saved(&mut self, path: String, bytes: usize) {
        let name = String::from(path.rsplit('/').next().unwrap_or(&self.doc().title));
        let doc = self.doc_mut();
        doc.path = Some(path.clone());
        doc.title = name;
        doc.dirty = false;
        self.set_status(format!("Saved {path} ({bytes} B)"), false);
    }

    // -----------------------------------------------------------------------
    // Toolbar Toggles & Modes
    // -----------------------------------------------------------------------

    pub fn toggle_word_wrap(&mut self) {
        self.word_wrap = !self.word_wrap;
        self.ensure_cursor_visible();
        let mode = if self.word_wrap { "ON" } else { "OFF" };
        self.set_status(format!("Word Wrap {mode}"), false);
    }

    pub fn cycle_language(&mut self) {
        let next = self.doc().language.next();
        self.doc_mut().language = next;
        self.set_status(format!("Syntax language: {}", next.label()), false);
    }

    pub fn set_language(&mut self, lang: Language) {
        self.doc_mut().language = lang;
        self.set_status(format!("Syntax language: {}", lang.label()), false);
    }

    pub fn goto_line_col(&mut self, line_1based: usize, col_1based: usize) {
        let target_line = line_1based.max(1);
        let target_col = col_1based.max(1);
        let doc = self.doc_mut();
        let mut cur_line = 1usize;
        let mut line_start = 0usize;
        if target_line > 1 {
            for (idx, b) in doc.text.bytes().enumerate() {
                if b == b'\n' {
                    cur_line += 1;
                    line_start = idx + 1;
                    if cur_line == target_line {
                        break;
                    }
                }
            }
        }
        let line_end = doc.text[line_start..]
            .find('\n')
            .map(|r| line_start + r)
            .unwrap_or(doc.text.len());
        let line_slice = &doc.text[line_start..line_end];
        let mut byte_pos = line_end;
        for (ci, (off, _)) in line_slice.char_indices().enumerate() {
            if ci + 1 >= target_col {
                byte_pos = line_start + off;
                break;
            }
        }
        doc.cursor = byte_pos;
        doc.selection_anchor = None;
        doc.preferred_col = None;
        self.focus = FocusTarget::Editor;
        self.ensure_cursor_visible();
        let (ln, col) = self.doc().cursor_line_col();
        self.set_status(format!("Cursor at Ln {ln}, Col {col}"), false);
    }

    pub fn toggle_find_bar(&mut self) {
        self.find_bar_open = !self.find_bar_open;
        if self.find_bar_open {
            self.focus = FocusTarget::FindInput;
            self.recompute_matches();
            self.set_status("Find & Replace open (Enter = Next, Esc = Close)", false);
        } else {
            self.focus = FocusTarget::Editor;
            self.set_status("Closed Find & Replace", false);
        }
        self.ensure_cursor_visible();
    }

    pub fn open_find_bar(&mut self, focus_replace: bool) {
        self.find_bar_open = true;
        self.focus = if focus_replace {
            FocusTarget::ReplaceInput
        } else {
            FocusTarget::FindInput
        };
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status("Find & Replace open", false);
    }

    pub fn close_find_bar(&mut self) {
        if self.find_bar_open {
            self.find_bar_open = false;
            self.focus = FocusTarget::Editor;
            self.ensure_cursor_visible();
            self.set_status("Closed Find & Replace", false);
        }
    }

    pub fn toggle_open_drawer(&mut self) {
        self.open_drawer_open = !self.open_drawer_open;
        self.drawer_scroll = 0;
        self.ensure_cursor_visible();
        if self.open_drawer_open {
            let n = self.home_files.len();
            self.set_status(format!("/home browser open ({n} file(s))"), false);
        } else {
            self.set_status("Closed /home browser", false);
        }
    }

    // -----------------------------------------------------------------------
    // Editor Text Mutation & Undo / Redo
    // -----------------------------------------------------------------------

    pub fn replace_document_text(&mut self, new_text: &str) {
        let norm = normalize_line_endings(new_text);
        let doc = self.doc_mut();
        doc.push_undo();
        doc.text = norm;
        doc.cursor = doc.text.len();
        doc.selection_anchor = None;
        doc.preferred_col = None;
        doc.dirty = true;
        self.recompute_matches();
        self.ensure_cursor_visible();
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        match self.focus {
            FocusTarget::FindInput => {
                if ch == '\n' || ch == '\r' || ch.is_control() {
                    return false;
                }
                if self.find_query.len() + ch.len_utf8() > MAX_QUERY_BYTES {
                    return false;
                }
                let pos = clamp_char_boundary(&self.find_query, self.find_cursor);
                self.find_query.insert(pos, ch);
                self.find_cursor = pos + ch.len_utf8();
                self.recompute_matches();
                true
            }
            FocusTarget::ReplaceInput => {
                if ch == '\n' || ch == '\r' || ch.is_control() {
                    return false;
                }
                if self.replace_query.len() + ch.len_utf8() > MAX_QUERY_BYTES {
                    return false;
                }
                let pos = clamp_char_boundary(&self.replace_query, self.replace_cursor);
                self.replace_query.insert(pos, ch);
                self.replace_cursor = pos + ch.len_utf8();
                true
            }
            FocusTarget::Editor => {
                if ch == '\n' {
                    return self.insert_newline_auto_indent();
                }
                if ch == '\t' {
                    return self.insert_tab();
                }
                if ch.is_control() {
                    return false;
                }
                let doc = self.doc_mut();
                if doc.text.len() + ch.len_utf8() > MAX_DOC_BYTES && doc.selection_range().is_none() {
                    self.set_status("Buffer size limit reached (256 KiB)", true);
                    return false;
                }
                doc.push_undo();
                doc.delete_selection_no_undo();
                let pos = clamp_char_boundary(&doc.text, doc.cursor);
                doc.text.insert(pos, ch);
                doc.cursor = pos + ch.len_utf8();
                doc.preferred_col = None;
                doc.dirty = true;
                self.recompute_matches();
                self.ensure_cursor_visible();
                true
            }
        }
    }

    pub fn insert_tab(&mut self) -> bool {
        if self.focus != FocusTarget::Editor {
            return false;
        }
        self.insert_str_editor("    ")
    }

    pub fn insert_newline_auto_indent(&mut self) -> bool {
        if self.focus != FocusTarget::Editor {
            return false;
        }
        let lang = self.doc().language;
        let indent = {
            let doc = self.doc();
            let pos = doc
                .selection_range()
                .map(|(a, _)| a)
                .unwrap_or_else(|| clamp_char_boundary(&doc.text, doc.cursor));
            let line_start = doc.text[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let before = &doc.text[line_start..pos];
            let mut ws = String::new();
            for ch in before.chars() {
                if ch == ' ' || ch == '\t' {
                    ws.push(ch);
                } else {
                    break;
                }
            }
            let trimmed = before.trim_end();
            let extra = (lang.uses_brace_indent()
                && (trimmed.ends_with('{') || trimmed.ends_with('[')))
                || (lang.uses_colon_indent() && trimmed.ends_with(':'));
            if extra && ws.len() < 48 {
                ws.push_str("    ");
            }
            ws
        };
        let mut insert = String::with_capacity(1 + indent.len());
        insert.push('\n');
        insert.push_str(&indent);
        self.insert_str_editor(&insert)
    }

    pub fn insert_str_editor(&mut self, s: &str) -> bool {
        let norm = normalize_line_endings(s);
        if norm.is_empty() {
            return false;
        }
        let doc = self.doc_mut();
        let sel_len = doc.selection_range().map(|(a, b)| b - a).unwrap_or(0);
        if doc.text.len().saturating_sub(sel_len) + norm.len() > MAX_DOC_BYTES {
            self.set_status("Buffer size limit reached (256 KiB)", true);
            return false;
        }
        doc.push_undo();
        doc.delete_selection_no_undo();
        let pos = clamp_char_boundary(&doc.text, doc.cursor);
        doc.text.insert_str(pos, &norm);
        doc.cursor = pos + norm.len();
        doc.preferred_col = None;
        doc.dirty = true;
        self.recompute_matches();
        self.ensure_cursor_visible();
        true
    }

    pub fn paste_text(&mut self, raw: &str) -> bool {
        match self.focus {
            FocusTarget::FindInput => {
                let flat: String = raw
                    .chars()
                    .filter(|&c| !c.is_control())
                    .take(MAX_QUERY_BYTES)
                    .collect();
                if flat.is_empty() {
                    return false;
                }
                let pos = clamp_char_boundary(&self.find_query, self.find_cursor);
                let avail = MAX_QUERY_BYTES.saturating_sub(self.find_query.len());
                let slice = &flat[..clamp_char_boundary(&flat, avail)];
                self.find_query.insert_str(pos, slice);
                self.find_cursor = pos + slice.len();
                self.recompute_matches();
                true
            }
            FocusTarget::ReplaceInput => {
                let flat: String = raw
                    .chars()
                    .filter(|&c| !c.is_control())
                    .take(MAX_QUERY_BYTES)
                    .collect();
                if flat.is_empty() {
                    return false;
                }
                let pos = clamp_char_boundary(&self.replace_query, self.replace_cursor);
                let avail = MAX_QUERY_BYTES.saturating_sub(self.replace_query.len());
                let slice = &flat[..clamp_char_boundary(&flat, avail)];
                self.replace_query.insert_str(pos, slice);
                self.replace_cursor = pos + slice.len();
                true
            }
            FocusTarget::Editor => {
                let ok = self.insert_str_editor(raw);
                if ok {
                    self.set_status(format!("Pasted {} byte(s)", raw.len()), false);
                }
                ok
            }
        }
    }

    pub fn copy_text(&self) -> String {
        match self.focus {
            FocusTarget::FindInput => self.find_query.clone(),
            FocusTarget::ReplaceInput => self.replace_query.clone(),
            FocusTarget::Editor => {
                let doc = self.doc();
                if let Some((a, b)) = doc.selection_range() {
                    String::from(&doc.text[a..b])
                } else {
                    let (ls, le) = doc.current_line_bounds();
                    String::from(&doc.text[ls..le])
                }
            }
        }
    }

    pub fn cut_text(&mut self) -> Option<String> {
        match self.focus {
            FocusTarget::FindInput => {
                if self.find_query.is_empty() {
                    return None;
                }
                let out = core::mem::take(&mut self.find_query);
                self.find_cursor = 0;
                self.recompute_matches();
                Some(out)
            }
            FocusTarget::ReplaceInput => {
                if self.replace_query.is_empty() {
                    return None;
                }
                let out = core::mem::take(&mut self.replace_query);
                self.replace_cursor = 0;
                Some(out)
            }
            FocusTarget::Editor => {
                let doc = self.doc_mut();
                if let Some((a, b)) = doc.selection_range() {
                    let out = String::from(&doc.text[a..b]);
                    doc.push_undo();
                    doc.text.replace_range(a..b, "");
                    doc.cursor = a;
                    doc.selection_anchor = None;
                    doc.preferred_col = None;
                    doc.dirty = true;
                    self.recompute_matches();
                    self.ensure_cursor_visible();
                    self.set_status(format!("Cut {} byte(s)", out.len()), false);
                    return Some(out);
                }
                let (ls, le) = doc.current_line_bounds();
                let del_end = if le < doc.text.len() { le + 1 } else { le };
                if ls == del_end {
                    return None;
                }
                let out = String::from(&doc.text[ls..le]);
                doc.push_undo();
                doc.text.replace_range(ls..del_end, "");
                doc.cursor = ls.min(doc.text.len());
                doc.preferred_col = None;
                doc.dirty = true;
                self.recompute_matches();
                self.ensure_cursor_visible();
                self.set_status("Cut current line", false);
                Some(out)
            }
        }
    }

    pub fn backspace(&mut self) -> bool {
        match self.focus {
            FocusTarget::FindInput => {
                let pos = clamp_char_boundary(&self.find_query, self.find_cursor);
                if pos == 0 {
                    return false;
                }
                let prev = prev_char_boundary(&self.find_query, pos);
                self.find_query.replace_range(prev..pos, "");
                self.find_cursor = prev;
                self.recompute_matches();
                true
            }
            FocusTarget::ReplaceInput => {
                let pos = clamp_char_boundary(&self.replace_query, self.replace_cursor);
                if pos == 0 {
                    return false;
                }
                let prev = prev_char_boundary(&self.replace_query, pos);
                self.replace_query.replace_range(prev..pos, "");
                self.replace_cursor = prev;
                true
            }
            FocusTarget::Editor => {
                let doc = self.doc_mut();
                if doc.selection_range().is_some() {
                    doc.push_undo();
                    doc.delete_selection_no_undo();
                    doc.preferred_col = None;
                    doc.dirty = true;
                    self.recompute_matches();
                    self.ensure_cursor_visible();
                    return true;
                }
                let pos = clamp_char_boundary(&doc.text, doc.cursor);
                if pos == 0 {
                    return false;
                }
                let prev = prev_char_boundary(&doc.text, pos);
                doc.push_undo();
                doc.text.replace_range(prev..pos, "");
                doc.cursor = prev;
                doc.preferred_col = None;
                doc.dirty = true;
                self.recompute_matches();
                self.ensure_cursor_visible();
                true
            }
        }
    }

    pub fn delete_forward(&mut self) -> bool {
        match self.focus {
            FocusTarget::FindInput => {
                let pos = clamp_char_boundary(&self.find_query, self.find_cursor);
                if pos >= self.find_query.len() {
                    return false;
                }
                let next = next_char_boundary(&self.find_query, pos);
                self.find_query.replace_range(pos..next, "");
                self.recompute_matches();
                true
            }
            FocusTarget::ReplaceInput => {
                let pos = clamp_char_boundary(&self.replace_query, self.replace_cursor);
                if pos >= self.replace_query.len() {
                    return false;
                }
                let next = next_char_boundary(&self.replace_query, pos);
                self.replace_query.replace_range(pos..next, "");
                true
            }
            FocusTarget::Editor => {
                let doc = self.doc_mut();
                if doc.selection_range().is_some() {
                    doc.push_undo();
                    doc.delete_selection_no_undo();
                    doc.preferred_col = None;
                    doc.dirty = true;
                    self.recompute_matches();
                    self.ensure_cursor_visible();
                    return true;
                }
                let pos = clamp_char_boundary(&doc.text, doc.cursor);
                if pos >= doc.text.len() {
                    return false;
                }
                let next = next_char_boundary(&doc.text, pos);
                doc.push_undo();
                doc.text.replace_range(pos..next, "");
                doc.preferred_col = None;
                doc.dirty = true;
                self.recompute_matches();
                self.ensure_cursor_visible();
                true
            }
        }
    }

    pub fn undo(&mut self) -> bool {
        let doc = self.doc_mut();
        let Some(prev) = doc.undo_stack.pop() else {
            self.set_status("Nothing to undo", false);
            return false;
        };
        if doc.redo_stack.len() >= MAX_UNDO {
            doc.redo_stack.remove(0);
        }
        doc.redo_stack.push(UndoSnapshot {
            text: doc.text.clone(),
            cursor: doc.cursor,
        });
        doc.text = prev.text;
        doc.cursor = clamp_char_boundary(&doc.text, prev.cursor);
        doc.selection_anchor = None;
        doc.preferred_col = None;
        doc.dirty = true;
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status("Undid last edit", false);
        true
    }

    pub fn redo(&mut self) -> bool {
        let doc = self.doc_mut();
        let Some(next) = doc.redo_stack.pop() else {
            self.set_status("Nothing to redo", false);
            return false;
        };
        if doc.undo_stack.len() >= MAX_UNDO {
            doc.undo_stack.remove(0);
        }
        doc.undo_stack.push(UndoSnapshot {
            text: doc.text.clone(),
            cursor: doc.cursor,
        });
        doc.text = next.text;
        doc.cursor = clamp_char_boundary(&doc.text, next.cursor);
        doc.selection_anchor = None;
        doc.preferred_col = None;
        doc.dirty = true;
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status("Redid edit", false);
        true
    }

    // -----------------------------------------------------------------------
    // Cursor Navigation & Selection
    // -----------------------------------------------------------------------

    fn prepare_selection(doc: &mut DocumentTab, extend_sel: bool) {
        if extend_sel {
            if doc.selection_anchor.is_none() {
                doc.selection_anchor = Some(doc.cursor);
            }
        } else {
            doc.selection_anchor = None;
        }
    }

    pub fn select_all(&mut self) {
        match self.focus {
            FocusTarget::Editor => {
                let len = {
                    let doc = self.doc_mut();
                    doc.selection_anchor = Some(0);
                    doc.cursor = doc.text.len();
                    doc.preferred_col = None;
                    doc.text.len()
                };
                self.set_status(format!("Selected all ({len} B)"), false);
            }
            FocusTarget::FindInput => {
                self.find_cursor = self.find_query.len();
            }
            FocusTarget::ReplaceInput => {
                self.replace_cursor = self.replace_query.len();
            }
        }
    }

    pub fn move_left(&mut self, extend_sel: bool) {
        match self.focus {
            FocusTarget::FindInput => {
                self.find_cursor = prev_char_boundary(&self.find_query, self.find_cursor);
            }
            FocusTarget::ReplaceInput => {
                self.replace_cursor = prev_char_boundary(&self.replace_query, self.replace_cursor);
            }
            FocusTarget::Editor => {
                let doc = self.doc_mut();
                if !extend_sel {
                    if let Some((a, _)) = doc.selection_range() {
                        doc.cursor = a;
                        doc.selection_anchor = None;
                        doc.preferred_col = None;
                        self.ensure_cursor_visible();
                        return;
                    }
                }
                Self::prepare_selection(doc, extend_sel);
                doc.cursor = prev_char_boundary(&doc.text, doc.cursor);
                doc.preferred_col = None;
                self.ensure_cursor_visible();
            }
        }
    }

    pub fn move_right(&mut self, extend_sel: bool) {
        match self.focus {
            FocusTarget::FindInput => {
                self.find_cursor = next_char_boundary(&self.find_query, self.find_cursor);
            }
            FocusTarget::ReplaceInput => {
                self.replace_cursor = next_char_boundary(&self.replace_query, self.replace_cursor);
            }
            FocusTarget::Editor => {
                let doc = self.doc_mut();
                if !extend_sel {
                    if let Some((_, b)) = doc.selection_range() {
                        doc.cursor = b;
                        doc.selection_anchor = None;
                        doc.preferred_col = None;
                        self.ensure_cursor_visible();
                        return;
                    }
                }
                Self::prepare_selection(doc, extend_sel);
                doc.cursor = next_char_boundary(&doc.text, doc.cursor);
                doc.preferred_col = None;
                self.ensure_cursor_visible();
            }
        }
    }

    pub fn move_vertical(&mut self, delta: i32, extend_sel: bool) {
        if self.focus != FocusTarget::Editor {
            return;
        }
        let rows = self.visual_rows_for_active();
        let (cur_vrow, cur_vcol) = self.cursor_visual_pos(&rows);
        let doc = self.doc_mut();
        Self::prepare_selection(doc, extend_sel);
        let desired_col = doc.preferred_col.unwrap_or(cur_vcol);
        doc.preferred_col = Some(desired_col);

        let target_vrow = if delta < 0 {
            cur_vrow.saturating_sub((-delta) as usize)
        } else {
            (cur_vrow + delta as usize).min(rows.len().saturating_sub(1))
        };
        let r = &rows[target_vrow];
        let seg = &doc.text[r.byte_start..r.byte_end];
        let mut col = 0usize;
        let mut target_byte = r.byte_end;
        for (off, _) in seg.char_indices() {
            if col >= desired_col {
                target_byte = r.byte_start + off;
                break;
            }
            col += 1;
        }
        doc.cursor = target_byte;
        self.ensure_cursor_visible();
    }

    pub fn move_home(&mut self, extend_sel: bool) {
        match self.focus {
            FocusTarget::FindInput => self.find_cursor = 0,
            FocusTarget::ReplaceInput => self.replace_cursor = 0,
            FocusTarget::Editor => {
                let doc = self.doc_mut();
                Self::prepare_selection(doc, extend_sel);
                let (ls, _) = doc.current_line_bounds();
                doc.cursor = ls;
                doc.preferred_col = None;
                self.ensure_cursor_visible();
            }
        }
    }

    pub fn move_end(&mut self, extend_sel: bool) {
        match self.focus {
            FocusTarget::FindInput => self.find_cursor = self.find_query.len(),
            FocusTarget::ReplaceInput => self.replace_cursor = self.replace_query.len(),
            FocusTarget::Editor => {
                let doc = self.doc_mut();
                Self::prepare_selection(doc, extend_sel);
                let (_, le) = doc.current_line_bounds();
                doc.cursor = le;
                doc.preferred_col = None;
                self.ensure_cursor_visible();
            }
        }
    }

    pub fn move_doc_start(&mut self, extend_sel: bool) {
        if self.focus != FocusTarget::Editor {
            self.move_home(extend_sel);
            return;
        }
        let doc = self.doc_mut();
        Self::prepare_selection(doc, extend_sel);
        doc.cursor = 0;
        doc.preferred_col = None;
        self.ensure_cursor_visible();
    }

    pub fn move_doc_end(&mut self, extend_sel: bool) {
        if self.focus != FocusTarget::Editor {
            self.move_end(extend_sel);
            return;
        }
        let doc = self.doc_mut();
        Self::prepare_selection(doc, extend_sel);
        doc.cursor = doc.text.len();
        doc.preferred_col = None;
        self.ensure_cursor_visible();
    }

    pub fn page_move(&mut self, up: bool, extend_sel: bool) {
        let step = Layout::visible_rows(self.find_bar_open).saturating_sub(2).max(1) as i32;
        self.move_vertical(if up { -step } else { step }, extend_sel);
    }

    pub fn scroll_editor(&mut self, delta_rows: i32) {
        let vis = Layout::visible_rows(self.find_bar_open);
        let rows = self.visual_rows_for_active();
        let max_s = rows.len().saturating_sub(vis);
        let doc = self.doc_mut();
        if delta_rows < 0 {
            doc.scroll_y = doc.scroll_y.saturating_sub((-delta_rows) as usize);
        } else {
            doc.scroll_y = (doc.scroll_y + delta_rows as usize).min(max_s);
        }
    }

    pub fn scroll_drawer(&mut self, delta_rows: i32) {
        let max_s = self.home_files.len().saturating_sub(MAX_DRAWER_ROWS);
        if delta_rows < 0 {
            self.drawer_scroll = self.drawer_scroll.saturating_sub((-delta_rows) as usize);
        } else {
            self.drawer_scroll = (self.drawer_scroll + delta_rows as usize).min(max_s);
        }
    }

    pub fn place_cursor_from_pixel(&mut self, px: i32, py: i32, extend_sel: bool) {
        let tr = Layout::code_text_rect(self.find_bar_open, self.open_drawer_open);
        let rows = self.visual_rows_for_active();
        if rows.is_empty() {
            return;
        }
        let rel_row = ((py - tr.top) / LINE_H).max(0) as usize;
        let vrow = (self.doc().scroll_y + rel_row).min(rows.len() - 1);
        let rel_col = ((px - tr.left + FONT_W / 2) / FONT_W).max(0) as usize;
        let target_col = if self.word_wrap {
            rel_col
        } else {
            self.doc().scroll_x + rel_col
        };

        let r = &rows[vrow];
        let doc = self.doc_mut();
        Self::prepare_selection(doc, extend_sel);
        let seg = &doc.text[r.byte_start..r.byte_end];
        let mut col = 0usize;
        let mut byte_pos = r.byte_end;
        for (off, _) in seg.char_indices() {
            if col >= target_col {
                byte_pos = r.byte_start + off;
                break;
            }
            col += 1;
        }
        doc.cursor = byte_pos;
        doc.preferred_col = None;
    }

    // -----------------------------------------------------------------------
    // Find & Replace Engine
    // -----------------------------------------------------------------------

    pub fn recompute_matches(&mut self) {
        self.find_matches.clear();
        self.current_match = None;
        if self.find_query.is_empty() {
            return;
        }
        let qlen = self.find_query.len();
        let active_idx = self.active_tab.min(self.tabs.len().saturating_sub(1));
        let text = &self.tabs[active_idx].text;
        for (idx, _) in text.match_indices(&self.find_query) {
            self.find_matches.push((idx, idx + qlen));
            if self.find_matches.len() >= 2000 {
                break;
            }
        }
        if !self.find_matches.is_empty() {
            let cur = self.doc().cursor;
            let pos = self
                .find_matches
                .iter()
                .position(|&(s, e)| cur >= s && cur <= e)
                .or_else(|| self.find_matches.iter().position(|&(s, _)| s >= cur))
                .unwrap_or(0);
            self.current_match = Some(pos);
        }
    }

    pub fn set_find_query(&mut self, query: &str) {
        let mut clean = String::new();
        for ch in query.chars() {
            if !ch.is_control() && clean.len() + ch.len_utf8() <= MAX_QUERY_BYTES {
                clean.push(ch);
            }
        }
        self.find_query = clean;
        self.find_cursor = self.find_query.len();
        self.recompute_matches();
        if self.find_query.is_empty() {
            self.set_status("Find cleared", false);
        } else {
            let n = self.find_matches.len();
            self.set_status(format!("Found {n} match(es) for '{}'", self.find_query), n == 0);
        }
    }

    pub fn set_replace_query(&mut self, repl: &str) {
        let mut clean = String::new();
        for ch in repl.chars() {
            if !ch.is_control() && clean.len() + ch.len_utf8() <= MAX_QUERY_BYTES {
                clean.push(ch);
            }
        }
        self.replace_query = clean;
        self.replace_cursor = self.replace_query.len();
    }

    pub fn match_counter_text(&self) -> String {
        if self.find_query.is_empty() {
            return String::from("0 / 0");
        }
        let total = self.find_matches.len();
        if total == 0 {
            return String::from("0 hits");
        }
        let idx = self.current_match.unwrap_or(0) + 1;
        format!("{idx} / {total}")
    }

    pub fn find_next(&mut self) -> bool {
        self.recompute_matches();
        if self.find_matches.is_empty() {
            if self.find_query.is_empty() {
                self.set_status("Enter search text first", true);
            } else {
                self.set_status(format!("No matches for '{}'", self.find_query), true);
            }
            return false;
        }
        let cur = self.doc().cursor;
        let next_idx = self
            .find_matches
            .iter()
            .position(|&(s, _)| s > cur)
            .unwrap_or(0);
        let (s, e) = self.find_matches[next_idx];
        self.current_match = Some(next_idx);
        let doc = self.doc_mut();
        doc.selection_anchor = Some(s);
        doc.cursor = e;
        doc.preferred_col = None;
        self.ensure_cursor_visible();
        let total = self.find_matches.len();
        self.set_status(format!("Match {} of {total}", next_idx + 1), false);
        true
    }

    pub fn replace_current(&mut self) -> bool {
        self.recompute_matches();
        if self.find_matches.is_empty() {
            self.set_status("No match to replace", true);
            return false;
        }
        // Prefer active selection if it exactly equals find_query, else current_match
        let target_range = if let Some((a, b)) = self.doc().selection_range() {
            if self.doc().text.get(a..b) == Some(self.find_query.as_str()) {
                (a, b)
            } else {
                self.find_matches[self.current_match.unwrap_or(0)]
            }
        } else {
            self.find_matches[self.current_match.unwrap_or(0)]
        };

        let repl = self.replace_query.clone();
        let (s, e) = target_range;
        let doc = self.doc_mut();
        if doc.text.len().saturating_sub(e - s) + repl.len() > MAX_DOC_BYTES {
            self.set_status("Replace would exceed 256 KiB limit", true);
            return false;
        }
        let new_cursor = s + repl.len();
        doc.push_undo();
        doc.text.replace_range(s..e, &repl);
        doc.cursor = new_cursor;
        doc.selection_anchor = None;
        doc.preferred_col = None;
        doc.dirty = true;

        self.recompute_matches();
        // Highlight next match if any remain
        if !self.find_matches.is_empty() {
            let next_idx = self
                .find_matches
                .iter()
                .position(|&(ms, _)| ms >= new_cursor)
                .unwrap_or(0);
            let (ns, ne) = self.find_matches[next_idx];
            self.current_match = Some(next_idx);
            let doc2 = self.doc_mut();
            doc2.selection_anchor = Some(ns);
            doc2.cursor = ne;
        }
        self.ensure_cursor_visible();
        let rem = self.find_matches.len();
        self.set_status(format!("Replaced 1 occurrence ({rem} remaining)"), false);
        true
    }

    pub fn replace_all(&mut self) -> usize {
        self.recompute_matches();
        let count = self.find_matches.len();
        if count == 0 {
            self.set_status("No matches to replace", true);
            return 0;
        }
        let query = self.find_query.clone();
        let repl = self.replace_query.clone();
        let replaced = self.doc().text.replace(&query, &repl);
        if replaced.len() > MAX_DOC_BYTES {
            self.set_status("Replace All would exceed 256 KiB limit", true);
            return 0;
        }
        let doc = self.doc_mut();
        doc.push_undo();
        doc.text = replaced;
        doc.cursor = clamp_char_boundary(&doc.text, doc.cursor);
        doc.selection_anchor = None;
        doc.preferred_col = None;
        doc.dirty = true;
        self.recompute_matches();
        self.ensure_cursor_visible();
        self.set_status(format!("Replaced all {count} occurrence(s)"), false);
        count
    }

    // -----------------------------------------------------------------------
    // Pointer Hit Testing
    // -----------------------------------------------------------------------

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        // 1. Tab bar
        if Layout::tabbar_rect().contains_point(x, y) {
            let (start, end) = self.visible_tab_range();
            for (slot, tab_idx) in (start..end).enumerate() {
                if Layout::tab_close_rect(slot, self.tabs.len(), self.tab_scroll)
                    .contains_point(x, y)
                {
                    return Some(HitTarget::TabClose(tab_idx));
                }
                if Layout::tab_full_rect(slot, self.tabs.len(), self.tab_scroll)
                    .contains_point(x, y)
                {
                    return Some(HitTarget::Tab(tab_idx));
                }
            }
            if Layout::tab_new_rect(self.tabs.len(), self.tab_scroll).contains_point(x, y) {
                return Some(HitTarget::TabNew);
            }
            return None;
        }

        // 2. Toolbar
        if Layout::toolbar_rect().contains_point(x, y) {
            for id in ToolbarId::ALL {
                if Layout::toolbar_rect_for(id).contains_point(x, y) {
                    return Some(HitTarget::Toolbar(id));
                }
            }
            return None;
        }

        // 3. Find/Replace bar
        if self.find_bar_open && Layout::findbar_rect().contains_point(x, y) {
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
            return None;
        }

        // 4. Open /home drawer
        if self.open_drawer_open && Layout::drawer_rect(self.find_bar_open).contains_point(x, y) {
            if Layout::drawer_refresh_rect(self.find_bar_open).contains_point(x, y) {
                return Some(HitTarget::DrawerRefresh);
            }
            if Layout::drawer_close_rect(self.find_bar_open).contains_point(x, y) {
                return Some(HitTarget::DrawerClose);
            }
            let vis = self
                .home_files
                .len()
                .saturating_sub(self.drawer_scroll)
                .min(MAX_DRAWER_ROWS);
            for row in 0..vis {
                if Layout::drawer_row_rect(self.find_bar_open, row).contains_point(x, y) {
                    return Some(HitTarget::DrawerFile(self.drawer_scroll + row));
                }
            }
            return None;
        }

        // 5. Editor viewport & scrollbar
        if Layout::scrollbar_rect(self.find_bar_open, self.open_drawer_open).contains_point(x, y) {
            return Some(HitTarget::Scrollbar);
        }
        if Layout::editor_panel_rect(self.find_bar_open, self.open_drawer_open).contains_point(x, y)
        {
            return Some(HitTarget::EditorArea);
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_loads_three_tabs_and_autoloads_home_sample() {
        let st_default = CodePadState::new(None);
        assert_eq!(st_default.tabs.len(), 3);
        assert_eq!(st_default.tabs[0].title, "welcome.rs");
        assert_eq!(st_default.tabs[0].language, Language::Rust);
        assert_eq!(st_default.tabs[1].title, "notes.md");
        assert_eq!(st_default.tabs[1].language, Language::Markdown);
        assert_eq!(st_default.tabs[2].title, "config.toml");

        let st_disk = CodePadState::new(Some(("/home/sample.txt", "hello\r\nfrom disk")));
        assert_eq!(st_disk.tabs.len(), 3);
        assert_eq!(st_disk.tabs[2].title, "sample.txt");
        assert_eq!(st_disk.tabs[2].path.as_deref(), Some("/home/sample.txt"));
        assert_eq!(st_disk.tabs[2].text, "hello\nfrom disk");
        assert!(!st_disk.tabs[2].dirty);
    }

    #[test]
    fn tab_create_switch_and_close_preserve_non_empty_invariant() {
        let mut st = CodePadState::new(None);
        assert!(st.new_tab());
        assert_eq!(st.tabs.len(), 4);
        assert_eq!(st.active_tab, 3);
        assert_eq!(st.doc().title, "untitled-1.txt");

        assert!(st.select_tab(1));
        assert_eq!(st.doc().title, "notes.md");

        assert!(st.close_tab(1));
        assert_eq!(st.tabs.len(), 3);

        // Closing down to the very last tab spawns a fresh untitled tab instead of panicking
        st.close_tab(0);
        st.close_tab(0);
        assert_eq!(st.tabs.len(), 1);
        st.close_tab(0);
        assert_eq!(st.tabs.len(), 1);
        assert!(st.doc().text.is_empty());
    }

    #[test]
    fn editing_auto_indent_tab_and_multilevel_undo_redo() {
        let mut st = CodePadState::new(None);
        st.replace_document_text("fn demo() {");
        assert!(st.doc().dirty);
        assert!(st.insert_newline_auto_indent());
        assert_eq!(st.doc().text, "fn demo() {\n    ");
        assert!(st.insert_tab());
        assert_eq!(st.doc().text, "fn demo() {\n        ");
        assert!(st.insert_char('x'));
        assert_eq!(st.doc().text, "fn demo() {\n        x");

        assert!(st.backspace());
        assert_eq!(st.doc().text, "fn demo() {\n        ");

        // Multi-level undo
        assert!(st.undo()); // restores 'x'
        assert_eq!(st.doc().text, "fn demo() {\n        x");
        assert!(st.undo()); // removes 'x'
        assert_eq!(st.doc().text, "fn demo() {\n        ");
        assert!(st.undo()); // removes tab
        assert_eq!(st.doc().text, "fn demo() {\n    ");
        // Redo restores step by step
        assert!(st.redo());
        assert_eq!(st.doc().text, "fn demo() {\n        ");
        assert!(st.redo());
        assert_eq!(st.doc().text, "fn demo() {\n        x");
    }

    #[test]
    fn find_next_replace_and_replace_all_are_undoable() {
        let mut st = CodePadState::new(None);
        st.replace_document_text("alpha beta alpha gamma alpha");
        st.doc_mut().cursor = 0;
        st.open_find_bar(false);
        st.set_find_query("alpha");
        assert_eq!(st.find_matches.len(), 3);
        assert_eq!(st.match_counter_text(), "1 / 3");

        assert!(st.find_next());
        assert_eq!(st.doc().selection_range(), Some((11, 16)));

        st.set_replace_query("DELTA");
        assert!(st.replace_current());
        assert_eq!(st.doc().text, "alpha beta DELTA gamma alpha");
        assert_eq!(st.find_matches.len(), 2);

        let replaced = st.replace_all();
        assert_eq!(replaced, 2);
        assert_eq!(st.doc().text, "DELTA beta DELTA gamma DELTA");
        assert_eq!(st.find_matches.len(), 0);

        // Replace All is a single undo step
        assert!(st.undo());
        assert_eq!(st.doc().text, "alpha beta DELTA gamma alpha");
    }

    #[test]
    fn cursor_navigation_selection_copy_cut_paste_and_word_wrap() {
        let mut st = CodePadState::new(None);
        st.replace_document_text("first line\nsecond line\nthird line");
        st.move_doc_start(false);
        assert_eq!(st.doc().cursor_line_col(), (1, 1));

        st.move_end(true); // select "first line"
        assert_eq!(st.copy_text(), "first line");
        let cut = st.cut_text().unwrap();
        assert_eq!(cut, "first line");
        assert_eq!(st.doc().text, "\nsecond line\nthird line");

        st.move_doc_end(false);
        st.paste_text(" + pasted");
        assert!(st.doc().text.ends_with("third line + pasted"));

        // Word wrap splits long lines into multiple visual rows
        let long = "a".repeat(200);
        st.replace_document_text(&long);
        st.word_wrap = false;
        assert_eq!(st.visual_rows_for_active().len(), 1);
        st.toggle_word_wrap();
        assert!(st.word_wrap);
        assert!(st.visual_rows_for_active().len() >= 2);
    }

    #[test]
    fn hit_test_covers_toolbar_tabs_find_and_drawer_within_bounds() {
        let mut st = CodePadState::new(None);
        st.open_find_bar(false);
        st.home_files.push(DiskFileEntry {
            name: String::from("sample.txt"),
            path: String::from("/home/sample.txt"),
            size: 128,
        });
        st.toggle_open_drawer();

        let r_save = Layout::toolbar_rect_for(ToolbarId::Save);
        assert_eq!(
            st.hit_test(r_save.left + 5, r_save.top + 5),
            Some(HitTarget::Toolbar(ToolbarId::Save))
        );
        let r_find = Layout::find_input_rect();
        assert_eq!(st.hit_test(r_find.left + 5, r_find.top + 5), Some(HitTarget::FindInput));
        let r_row0 = Layout::drawer_row_rect(true, 0);
        assert_eq!(
            st.hit_test(r_row0.left + 5, r_row0.top + 5),
            Some(HitTarget::DrawerFile(0))
        );
        // Out of bounds click never panics
        assert_eq!(st.hit_test(-50, -50), None);
        assert_eq!(st.hit_test(9999, 9999), None);
    }

    #[test]
    fn pixel_cursor_placement_handles_empty_and_multibyte_utf8() {
        let mut st = CodePadState::new(None);
        st.replace_document_text("");
        st.place_cursor_from_pixel(-10, -10, false);
        assert_eq!(st.doc().cursor, 0);

        st.replace_document_text("한글abc\nsecond");
        let tr = Layout::code_text_rect(false, false);
        st.place_cursor_from_pixel(tr.left + FONT_W * 2, tr.top + 2, false);
        assert!(st.doc().text.is_char_boundary(st.doc().cursor));
        assert_eq!(st.doc().cursor_line_col(), (1, 3));

        st.place_cursor_from_pixel(tr.left + FONT_W * 3, tr.top + LINE_H + 2, false);
        assert_eq!(st.doc().cursor_line_col(), (2, 4));
    }

    #[test]
    fn save_target_path_sanitizes_and_marks_saved() {
        let mut st = CodePadState::new(None);
        assert_eq!(st.save_target_path(), "/home/welcome.rs");
        st.doc_mut().dirty = true;
        st.mark_saved(String::from("/home/welcome.rs"), 420);
        assert!(!st.doc().dirty);
        assert_eq!(st.doc().path.as_deref(), Some("/home/welcome.rs"));
        assert_eq!(sanitize_home_filename("../../../evil name!.rs"), "evil_name.rs");
    }

    #[test]
    fn python_colon_auto_indent_and_page_home_end_navigation() {
        let mut st = CodePadState::new(None);
        st.doc_mut().language = Language::Python;
        st.replace_document_text("def fib(n):");
        assert!(st.insert_newline_auto_indent());
        assert_eq!(st.doc().text, "def fib(n):\n    ");

        // Multi-line document navigation (Home, End, PgUp, PgDn, Ctrl+Home, Ctrl+End)
        let mut big = String::new();
        for i in 1..=60 {
            big.push_str(&format!("line_{i:02} value\n"));
        }
        st.replace_document_text(&big);
        st.move_doc_start(false);
        assert_eq!(st.doc().cursor_line_col(), (1, 1));
        st.move_end(false);
        assert_eq!(st.doc().cursor_line_col(), (1, 14));
        st.move_home(false);
        assert_eq!(st.doc().cursor_line_col(), (1, 1));

        st.page_move(false, false);
        let (ln_after_pgdn, _) = st.doc().cursor_line_col();
        assert!(ln_after_pgdn > 10);
        st.page_move(true, false);
        assert_eq!(st.doc().cursor_line_col().0, 1);

        st.move_doc_end(false);
        assert_eq!(st.doc().cursor, st.doc().text.len());
    }

    #[test]
    fn open_disk_file_deduplicates_existing_path_and_detects_language() {
        let mut st = CodePadState::new(None);
        assert_eq!(st.tabs.len(), 3);
        st.open_disk_file("/home/script.py", "print('v1')\r\n");
        assert_eq!(st.tabs.len(), 4);
        assert_eq!(st.active_tab, 3);
        assert_eq!(st.doc().language, Language::Python);
        assert_eq!(st.doc().text, "print('v1')\n");
        assert!(!st.doc().dirty);

        // Opening the same path reloads in place without creating a duplicate tab
        st.select_tab(0);
        st.open_disk_file("/home/script.py", "print('v2')\n");
        assert_eq!(st.tabs.len(), 4);
        assert_eq!(st.active_tab, 3);
        assert_eq!(st.doc().text, "print('v2')\n");
    }

    #[test]
    fn delete_forward_and_empty_find_never_panic() {
        let mut st = CodePadState::new(None);
        st.replace_document_text("abc");
        st.move_doc_start(false);
        assert!(st.delete_forward());
        assert_eq!(st.doc().text, "bc");
        st.move_doc_end(false);
        assert!(!st.delete_forward());

        st.open_find_bar(false);
        st.set_find_query("");
        assert!(!st.find_next());
        assert!(!st.replace_current());
        assert_eq!(st.replace_all(), 0);
    }
}
