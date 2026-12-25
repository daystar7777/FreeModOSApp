//! Rich document model for WordStudio Pro (`no_std + alloc`).
//!
//! 100% original MIT-licensed data structures representing paragraphs with
//! semantic styles, alignment, inline formatted text runs, tables, and page breaks.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const MAX_BLOCKS: usize = 1024;
pub const MAX_TABLE_ROWS: usize = 64;
pub const MAX_TABLE_COLS: usize = 12;

/// Built-in accent ink colors cycled by the toolbar color button (`0x00RRGGBB`).
pub const TEXT_COLORS: &[Option<u32>] = &[
    None,             // Default theme ink
    Some(0x001D_4ED8), // Royal Blue
    Some(0x00B9_1C1C), // Crimson Red
    Some(0x0015_803D), // Forest Green
    Some(0x007E_22CE), // Deep Violet
    Some(0x00B4_5309), // Amber Ochre
];

pub fn color_label(c: Option<u32>) -> &'static str {
    match c {
        None => "Auto",
        Some(0x001D_4ED8) => "Blue",
        Some(0x00B9_1C1C) => "Red",
        Some(0x0015_803D) => "Green",
        Some(0x007E_22CE) => "Violet",
        Some(0x00B4_5309) => "Amber",
        Some(_) => "Custom",
    }
}

pub fn next_palette_color(cur: Option<u32>) -> Option<u32> {
    for (i, &slot) in TEXT_COLORS.iter().enumerate() {
        if slot == cur {
            return TEXT_COLORS[(i + 1) % TEXT_COLORS.len()];
        }
    }
    TEXT_COLORS[1]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParaStyle {
    Normal,
    Heading1,
    Heading2,
    Heading3,
    Bullet,
    Numbered,
    Quote,
    Code,
}

impl ParaStyle {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Heading1 => "Heading 1",
            Self::Heading2 => "Heading 2",
            Self::Heading3 => "Heading 3",
            Self::Bullet => "Bullet List",
            Self::Numbered => "Numbered List",
            Self::Quote => "Quote",
            Self::Code => "Code Block",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Heading1 => "H1",
            Self::Heading2 => "H2",
            Self::Heading3 => "H3",
            Self::Bullet => "Bullet",
            Self::Numbered => "Num",
            Self::Quote => "Quote",
            Self::Code => "Code",
        }
    }

    pub fn docx_style_id(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Heading1 => "Heading1",
            Self::Heading2 => "Heading2",
            Self::Heading3 => "Heading3",
            Self::Bullet => "ListBullet",
            Self::Numbered => "ListNumber",
            Self::Quote => "Quote",
            Self::Code => "CodeBlock",
        }
    }

    pub fn is_heading(self) -> bool {
        matches!(self, Self::Heading1 | Self::Heading2 | Self::Heading3)
    }

    pub fn heading_level(self) -> Option<u8> {
        match self {
            Self::Heading1 => Some(1),
            Self::Heading2 => Some(2),
            Self::Heading3 => Some(3),
            _ => None,
        }
    }

    pub fn font_px(self) -> u16 {
        match self {
            Self::Heading1 => 24,
            Self::Heading2 => 20,
            Self::Heading3 => 16,
            Self::Code => 12,
            Self::Normal | Self::Bullet | Self::Numbered | Self::Quote => 14,
        }
    }

    pub fn line_height(self) -> i32 {
        match self {
            Self::Heading1 => 32,
            Self::Heading2 => 26,
            Self::Heading3 => 22,
            Self::Code => 18,
            Self::Normal | Self::Bullet | Self::Numbered | Self::Quote => 21,
        }
    }

    pub fn docx_half_pt(self) -> u16 {
        match self {
            Self::Heading1 => 40, // 20 pt
            Self::Heading2 => 32, // 16 pt
            Self::Heading3 => 26, // 13 pt
            Self::Code => 20,     // 10 pt
            Self::Normal | Self::Bullet | Self::Numbered | Self::Quote => 22, // 11 pt
        }
    }

    pub fn default_bold(self) -> bool {
        self.is_heading()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    pub fn docx_val(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }

    pub fn from_docx_val(v: &str) -> Self {
        match v {
            "center" => Self::Center,
            "right" | "end" => Self::Right,
            _ => Self::Left,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Left => Self::Center,
            Self::Center => Self::Right,
            Self::Right => Self::Left,
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RunFormat {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub color_xrgb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub color_xrgb: Option<u32>,
}

impl TextRun {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            bold: false,
            italic: false,
            underline: false,
            color_xrgb: None,
        }
    }

    pub fn styled(text: impl Into<String>, fmt: RunFormat) -> Self {
        Self {
            text: text.into(),
            bold: fmt.bold,
            italic: fmt.italic,
            underline: fmt.underline,
            color_xrgb: fmt.color_xrgb,
        }
    }

    pub fn format(&self) -> RunFormat {
        RunFormat {
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            color_xrgb: self.color_xrgb,
        }
    }

    pub fn same_format(&self, other: &Self) -> bool {
        self.bold == other.bold
            && self.italic == other.italic
            && self.underline == other.underline
            && self.color_xrgb == other.color_xrgb
    }
}

/// Clamp `idx` to a valid UTF-8 character boundary within `s`.
pub fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Step one UTF-8 character backward from `idx`.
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

/// Step one UTF-8 character forward from `idx`.
pub fn next_char_boundary(s: &str, idx: usize) -> usize {
    let i = clamp_char_boundary(s, idx);
    if i >= s.len() {
        return s.len();
    }
    let ch = s[i..].chars().next().unwrap_or(' ');
    (i + ch.len_utf8()).min(s.len())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paragraph {
    pub style: ParaStyle,
    pub align: Align,
    pub runs: Vec<TextRun>,
}

impl Paragraph {
    pub fn empty(style: ParaStyle) -> Self {
        Self {
            style,
            align: Align::Left,
            runs: vec![TextRun::plain("")],
        }
    }

    pub fn plain(style: ParaStyle, text: impl Into<String>) -> Self {
        Self {
            style,
            align: Align::Left,
            runs: vec![TextRun::plain(text)],
        }
    }

    pub fn with_runs(style: ParaStyle, align: Align, runs: Vec<TextRun>) -> Self {
        let mut p = Self { style, align, runs };
        p.normalize_runs();
        p
    }

    /// Merge adjacent runs with identical formatting and ensure at least one run exists.
    pub fn normalize_runs(&mut self) {
        let mut merged: Vec<TextRun> = Vec::with_capacity(self.runs.len().max(1));
        for run in self.runs.drain(..) {
            if run.text.is_empty() && !merged.is_empty() {
                continue;
            }
            if let Some(last) = merged.last_mut() {
                if last.text.is_empty() {
                    *last = run;
                    continue;
                }
                if last.same_format(&run) {
                    last.text.push_str(&run.text);
                    continue;
                }
            }
            merged.push(run);
        }
        if merged.is_empty() {
            merged.push(TextRun::plain(""));
        }
        self.runs = merged;
    }

    pub fn plain_text(&self) -> String {
        let total: usize = self.runs.iter().map(|r| r.text.len()).sum();
        let mut out = String::with_capacity(total);
        for r in &self.runs {
            out.push_str(&r.text);
        }
        out
    }

    pub fn byte_len(&self) -> usize {
        self.runs.iter().map(|r| r.text.len()).sum()
    }

    pub fn char_count(&self) -> usize {
        self.runs.iter().map(|r| r.text.chars().count()).sum()
    }

    pub fn word_count(&self) -> usize {
        let txt = self.plain_text();
        txt.split_whitespace().count()
    }

    /// Replace full text while preserving the first run's formatting.
    pub fn set_plain_text(&mut self, text: &str) {
        let fmt = self.runs.first().map(|r| r.format()).unwrap_or_default();
        self.runs.clear();
        self.runs.push(TextRun::styled(text, fmt));
    }

    /// Inspect the formatting active at byte offset `byte_pos`.
    pub fn format_at(&self, byte_pos: usize) -> RunFormat {
        let mut acc = 0usize;
        for run in &self.runs {
            let end = acc + run.text.len();
            if byte_pos <= end {
                return run.format();
            }
            acc = end;
        }
        self.runs.last().map(|r| r.format()).unwrap_or_default()
    }

    /// Split runs cleanly at a given paragraph byte offset so `byte_pos` falls on a run boundary.
    fn split_run_at(&mut self, byte_pos: usize) -> usize {
        let mut acc = 0usize;
        for idx in 0..self.runs.len() {
            let len = self.runs[idx].text.len();
            if byte_pos == acc {
                return idx;
            }
            if byte_pos < acc + len {
                let local = clamp_char_boundary(&self.runs[idx].text, byte_pos - acc);
                if local == 0 {
                    return idx;
                }
                if local == len {
                    return idx + 1;
                }
                let fmt = self.runs[idx].format();
                let tail = String::from(&self.runs[idx].text[local..]);
                self.runs[idx].text.truncate(local);
                self.runs.insert(idx + 1, TextRun::styled(tail, fmt));
                return idx + 1;
            }
            acc += len;
        }
        self.runs.len()
    }

    /// Insert text at `byte_pos` with explicit `fmt`, returning the new byte offset.
    pub fn insert_str(&mut self, byte_pos: usize, s: &str, fmt: RunFormat) -> usize {
        if s.is_empty() {
            return byte_pos.min(self.byte_len());
        }
        let pos = byte_pos.min(self.byte_len());
        if self.byte_len() == 0 {
            self.runs.clear();
            self.runs.push(TextRun::styled(s, fmt));
            return s.len();
        }
        let insert_idx = self.split_run_at(pos);
        self.runs.insert(insert_idx, TextRun::styled(s, fmt));
        self.normalize_runs();
        pos + s.len()
    }

    /// Delete byte range `[start..end)` (clamped to char boundaries), returning `start`.
    pub fn delete_range(&mut self, start: usize, end: usize) -> usize {
        let plain = self.plain_text();
        let a = clamp_char_boundary(&plain, start.min(end));
        let b = clamp_char_boundary(&plain, start.max(end));
        if a >= b {
            return a;
        }
        let i0 = self.split_run_at(a);
        let i1 = self.split_run_at(b);
        if i0 < i1 && i1 <= self.runs.len() {
            self.runs.drain(i0..i1);
        }
        self.normalize_runs();
        a
    }

    /// Split paragraph at `byte_pos`, returning the trailing paragraph.
    pub fn split_at(&mut self, byte_pos: usize) -> Paragraph {
        let plain = self.plain_text();
        let pos = clamp_char_boundary(&plain, byte_pos);
        let idx = self.split_run_at(pos);
        let tail_runs: Vec<TextRun> = self.runs.drain(idx..).collect();
        self.normalize_runs();
        let next_style = match self.style {
            ParaStyle::Heading1 | ParaStyle::Heading2 | ParaStyle::Heading3 => ParaStyle::Normal,
            other => other,
        };
        Paragraph::with_runs(next_style, self.align, tail_runs)
    }

    /// Append another paragraph's runs onto this paragraph.
    pub fn append_runs(&mut self, other: Paragraph) {
        self.runs.extend(other.runs);
        self.normalize_runs();
    }

    /// Apply a formatting transform to byte range `[start..end)` (or all runs if `range` is `None`).
    pub fn apply_format<F: FnMut(&mut TextRun)>(&mut self, range: Option<(usize, usize)>, mut f: F) {
        match range {
            Some((a, b)) if a != b => {
                let plain = self.plain_text();
                let lo = clamp_char_boundary(&plain, a.min(b));
                let hi = clamp_char_boundary(&plain, a.max(b));
                let i0 = self.split_run_at(lo);
                let i1 = self.split_run_at(hi);
                for run in &mut self.runs[i0..i1] {
                    f(run);
                }
            }
            _ => {
                for run in &mut self.runs {
                    f(run);
                }
            }
        }
        self.normalize_runs();
    }

    pub fn range_all_bold(&self, range: Option<(usize, usize)>) -> bool {
        let mut p = self.clone();
        match range {
            Some((a, b)) if a != b => {
                let plain = p.plain_text();
                let lo = clamp_char_boundary(&plain, a.min(b));
                let hi = clamp_char_boundary(&plain, a.max(b));
                let i0 = p.split_run_at(lo);
                let i1 = p.split_run_at(hi);
                i0 < i1 && p.runs[i0..i1].iter().all(|r| r.bold)
            }
            _ => !p.runs.is_empty() && p.runs.iter().all(|r| r.bold),
        }
    }

    pub fn range_all_italic(&self, range: Option<(usize, usize)>) -> bool {
        let mut p = self.clone();
        match range {
            Some((a, b)) if a != b => {
                let plain = p.plain_text();
                let lo = clamp_char_boundary(&plain, a.min(b));
                let hi = clamp_char_boundary(&plain, a.max(b));
                let i0 = p.split_run_at(lo);
                let i1 = p.split_run_at(hi);
                i0 < i1 && p.runs[i0..i1].iter().all(|r| r.italic)
            }
            _ => !p.runs.is_empty() && p.runs.iter().all(|r| r.italic),
        }
    }

    pub fn range_all_underline(&self, range: Option<(usize, usize)>) -> bool {
        let mut p = self.clone();
        match range {
            Some((a, b)) if a != b => {
                let plain = p.plain_text();
                let lo = clamp_char_boundary(&plain, a.min(b));
                let hi = clamp_char_boundary(&plain, a.max(b));
                let i0 = p.split_run_at(lo);
                let i1 = p.split_run_at(hi);
                i0 < i1 && p.runs[i0..i1].iter().all(|r| r.underline)
            }
            _ => !p.runs.is_empty() && p.runs.iter().all(|r| r.underline),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableBlock {
    pub rows: Vec<Vec<String>>,
    pub header_row: bool,
}

impl TableBlock {
    pub fn new(row_count: usize, col_count: usize, header_row: bool) -> Self {
        let r = row_count.clamp(1, MAX_TABLE_ROWS);
        let c = col_count.clamp(1, MAX_TABLE_COLS);
        let mut rows = Vec::with_capacity(r);
        for ri in 0..r {
            let mut row = Vec::with_capacity(c);
            for ci in 0..c {
                if header_row && ri == 0 {
                    row.push(format!("Column {}", ci + 1));
                } else {
                    row.push(String::new());
                }
            }
            rows.push(row);
        }
        Self { rows, header_row }
    }

    pub fn from_rows(mut rows: Vec<Vec<String>>, header_row: bool) -> Self {
        if rows.is_empty() {
            return Self::new(2, 2, header_row);
        }
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).clamp(1, MAX_TABLE_COLS);
        rows.truncate(MAX_TABLE_ROWS);
        for r in &mut rows {
            r.truncate(cols);
            while r.len() < cols {
                r.push(String::new());
            }
        }
        Self { rows, header_row }
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn col_count(&self) -> usize {
        self.rows.first().map(|r| r.len()).unwrap_or(0)
    }

    pub fn cell(&self, row: usize, col: usize) -> Option<&str> {
        self.rows.get(row)?.get(col).map(|s| s.as_str())
    }

    pub fn cell_mut(&mut self, row: usize, col: usize) -> Option<&mut String> {
        self.rows.get_mut(row)?.get_mut(col)
    }

    pub fn add_row(&mut self) -> bool {
        if self.rows.len() >= MAX_TABLE_ROWS {
            return false;
        }
        let cols = self.col_count().max(1);
        self.rows.push(vec![String::new(); cols]);
        true
    }

    pub fn delete_row(&mut self, row: usize) -> bool {
        if self.rows.len() <= 1 || row >= self.rows.len() {
            return false;
        }
        self.rows.remove(row);
        true
    }

    pub fn add_col(&mut self) -> bool {
        let cols = self.col_count();
        if cols >= MAX_TABLE_COLS {
            return false;
        }
        for (ri, row) in self.rows.iter_mut().enumerate() {
            if self.header_row && ri == 0 {
                row.push(format!("Column {}", cols + 1));
            } else {
                row.push(String::new());
            }
        }
        true
    }

    pub fn word_count(&self) -> usize {
        self.rows
            .iter()
            .flat_map(|r| r.iter())
            .map(|c| c.split_whitespace().count())
            .sum()
    }

    pub fn char_count(&self) -> usize {
        self.rows
            .iter()
            .flat_map(|r| r.iter())
            .map(|c| c.chars().count())
            .sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocBlock {
    Paragraph(Paragraph),
    Table(TableBlock),
    PageBreak,
}

impl DocBlock {
    pub fn as_para(&self) -> Option<&Paragraph> {
        match self {
            Self::Paragraph(p) => Some(p),
            _ => None,
        }
    }

    pub fn as_para_mut(&mut self) -> Option<&mut Paragraph> {
        match self {
            Self::Paragraph(p) => Some(p),
            _ => None,
        }
    }

    pub fn as_table(&self) -> Option<&TableBlock> {
        match self {
            Self::Table(t) => Some(t),
            _ => None,
        }
    }

    pub fn as_table_mut(&mut self) -> Option<&mut TableBlock> {
        match self {
            Self::Table(t) => Some(t),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineItem {
    pub block_idx: usize,
    pub level: u8,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub header_text: String,
    pub footer_text: String,
    pub blocks: Vec<DocBlock>,
}

impl Document {
    pub fn blank() -> Self {
        Self {
            title: String::from("Untitled Document"),
            author: String::from("WordStudio Pro"),
            subject: String::from("FreeModOS Document"),
            header_text: String::from("WordStudio Pro"),
            footer_text: String::from("Created with WordStudio Pro"),
            blocks: vec![DocBlock::Paragraph(Paragraph::empty(ParaStyle::Normal))],
        }
    }

    /// Rich starter document showcasing headings, inline styles, lists, tables, quotes,
    /// page breaks, and UTF-8 Korean typography.
    pub fn starter() -> Self {
        let mut blocks = Vec::new();
        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Heading1,
            "FreeModOS Product Specification",
        )));

        blocks.push(DocBlock::Paragraph(Paragraph::with_runs(
            ParaStyle::Normal,
            Align::Left,
            vec![
                TextRun::plain("WordStudio Pro is a native "),
                TextRun::styled(
                    "ECMA-376 OOXML (.docx)",
                    RunFormat {
                        bold: true,
                        italic: false,
                        underline: false,
                        color_xrgb: Some(0x001D_4ED8),
                    },
                ),
                TextRun::plain(" document processor built for "),
                TextRun::styled(
                    "fast, distraction-free writing",
                    RunFormat {
                        bold: false,
                        italic: true,
                        underline: false,
                        color_xrgb: None,
                    },
                ),
                TextRun::plain(" with "),
                TextRun::styled(
                    "live headings, tables, and PDF 1.4 publishing",
                    RunFormat {
                        bold: false,
                        italic: false,
                        underline: true,
                        color_xrgb: None,
                    },
                ),
                TextRun::plain("."),
            ],
        )));

        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Heading2,
            "Key Architecture Highlights",
        )));
        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Bullet,
            "100% standards-compliant .docx ZIP/XML interoperability with Word and LibreOffice.",
        )));
        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Bullet,
            "Interactive tables with Tab cell navigation, row/column insertion, and clean borders.",
        )));
        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Bullet,
            "Instant Outline jumping, Find & Replace, multi-level Undo/Redo, and Paper/Dark themes.",
        )));

        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Heading2,
            "Feature Comparison Matrix",
        )));
        blocks.push(DocBlock::Table(TableBlock::from_rows(
            vec![
                vec![
                    String::from("Capability"),
                    String::from("WordStudio Pro"),
                    String::from("Format"),
                    String::from("Status"),
                ],
                vec![
                    String::from("Rich OOXML"),
                    String::from("Styles, Runs, Lists, Tables"),
                    String::from(".docx"),
                    String::from("Verified"),
                ],
                vec![
                    String::from("Vector Print"),
                    String::from("Multi-page A4 Pagination"),
                    String::from(".pdf"),
                    String::from("Verified"),
                ],
                vec![
                    String::from("Interchange"),
                    String::from("Headings, Lists, GFM Tables"),
                    String::from(".md / .txt"),
                    String::from("Verified"),
                ],
            ],
            true,
        )));

        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Quote,
            "Great tools disappear behind your words — crisp typography, predictable files, and zero lock-in.",
        )));

        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Heading2,
            "Release Milestones",
        )));
        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Numbered,
            "Core OOXML .docx package serializer, parser, and rich block editor.",
        )));
        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Numbered,
            "Interactive table grid editing, Find & Replace, and Markdown roundtrip.",
        )));
        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Numbered,
            "Multi-page A4 PDF 1.4 export and full OS-native Semantic UI automation.",
        )));

        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Code,
            "wordstudio --open /home/specification.docx --export /home/specification.pdf",
        )));

        blocks.push(DocBlock::PageBreak);

        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Heading2,
            "Multilingual Readiness (한국어 문서 지원)",
        )));
        blocks.push(DocBlock::Paragraph(Paragraph::plain(
            ParaStyle::Normal,
            "FreeModOS Sans renders crisp Latin and UTF-8 Korean (한글 문서 편집 및 OOXML .docx 완벽 호환) seamlessly.",
        )));

        Self {
            title: String::from("FreeModOS Product Specification"),
            author: String::from("WordStudio Pro"),
            subject: String::from("Product Specification & OOXML Showcase"),
            header_text: String::from("FreeModOS Product Specification"),
            footer_text: String::from("WordStudio Pro | FreeModOS Native Office"),
            blocks,
        }
    }

    pub fn ensure_non_empty(&mut self) {
        if self.blocks.is_empty() {
            self.blocks
                .push(DocBlock::Paragraph(Paragraph::empty(ParaStyle::Normal)));
        }
    }

    pub fn word_count(&self) -> usize {
        self.blocks
            .iter()
            .map(|b| match b {
                DocBlock::Paragraph(p) => p.word_count(),
                DocBlock::Table(t) => t.word_count(),
                DocBlock::PageBreak => 0,
            })
            .sum()
    }

    pub fn char_count(&self) -> usize {
        self.blocks
            .iter()
            .map(|b| match b {
                DocBlock::Paragraph(p) => p.char_count(),
                DocBlock::Table(t) => t.char_count(),
                DocBlock::PageBreak => 0,
            })
            .sum()
    }

    pub fn paragraph_count(&self) -> usize {
        self.blocks
            .iter()
            .filter(|b| matches!(b, DocBlock::Paragraph(_)))
            .count()
    }

    pub fn table_count(&self) -> usize {
        self.blocks
            .iter()
            .filter(|b| matches!(b, DocBlock::Table(_)))
            .count()
    }

    pub fn page_count(&self) -> usize {
        1 + self
            .blocks
            .iter()
            .filter(|b| matches!(b, DocBlock::PageBreak))
            .count()
    }

    /// 1-based page number of `block_idx` (counting explicit page breaks).
    pub fn page_of_block(&self, block_idx: usize) -> usize {
        1 + self
            .blocks
            .iter()
            .take(block_idx.min(self.blocks.len()))
            .filter(|b| matches!(b, DocBlock::PageBreak))
            .count()
    }

    /// 1-based ordinal index for a `ParaStyle::Numbered` paragraph within its contiguous list.
    pub fn numbered_ordinal(&self, block_idx: usize) -> usize {
        let mut count = 0usize;
        let mut i = block_idx;
        loop {
            match self.blocks.get(i) {
                Some(DocBlock::Paragraph(p)) if p.style == ParaStyle::Numbered => count += 1,
                _ => break,
            }
            if i == 0 {
                break;
            }
            i -= 1;
        }
        count.max(1)
    }

    /// Auto-indexed document outline containing every Heading 1-3 block.
    pub fn outline(&self) -> Vec<OutlineItem> {
        let mut items = Vec::new();
        for (idx, b) in self.blocks.iter().enumerate() {
            if let DocBlock::Paragraph(p) = b {
                if let Some(level) = p.style.heading_level() {
                    let raw = p.plain_text();
                    let trimmed = raw.trim();
                    let title = if trimmed.is_empty() {
                        format!("(Untitled H{level})")
                    } else {
                        String::from(trimmed)
                    };
                    items.push(OutlineItem {
                        block_idx: idx,
                        level,
                        title,
                    });
                }
            }
        }
        items
    }
}
