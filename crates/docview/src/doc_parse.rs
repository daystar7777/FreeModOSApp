//! Pure `no_std + alloc` Document & PDF Engine for DocView Reader.
//!
//! Capabilities:
//! - Native PDF parser: detects `%PDF-`, scans indirect objects & dictionaries,
//!   resolves `/Catalog` -> `/Pages` -> `/Kids` page trees and `/Info` metadata
//!   (`/Title`, `/Author`), decompresses `/FlateDecode` streams via `miniz_oxide::inflate`,
//!   and decodes `BT...ET`, `Tf`, `TL`, `Td`, `TD`, `Tm`, `T*`, `Tj`, `TJ`, `'`, `"`
//!   text operators into structured pages and headings.
//! - Native Markdown & plain-text paginator: extracts `#`/`##`/`###` headings into a
//!   clickable outline, paragraphs, bullet lists, fenced code blocks, and horizontal rules.
//! - Built-in 3-page "FreeModOS Welcome & Keyboard Guide" ready immediately on launch.

use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

const MAX_PDF_OBJECTS: usize = 4096;
const MAX_PDF_PAGES: usize = 256;
const MAX_INFLATE_STREAM_BYTES: usize = 512 * 1024;
const MAX_TOTAL_TEXT_BYTES: usize = 1024 * 1024;
const MAX_TREE_DEPTH: usize = 24;
const MD_PAGE_LINE_BUDGET: usize = 36;
const TXT_PAGE_LINE_BUDGET: usize = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocFormat {
    Pdf,
    Markdown,
    PlainText,
}

impl DocFormat {
    pub fn short_label(self) -> &'static str {
        match self {
            DocFormat::Pdf => "PDF",
            DocFormat::Markdown => "MD",
            DocFormat::PlainText => "TXT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    Heading1,
    Heading2,
    Heading3,
    Paragraph,
    Bullet,
    CodeLine,
    Rule,
    Blank,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocBlock {
    pub kind: BlockKind,
    pub text: String,
    pub outline_idx: Option<usize>,
}

impl DocBlock {
    pub fn new(kind: BlockKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            outline_idx: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocPage {
    pub page_num: usize,
    pub blocks: Vec<DocBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineItem {
    pub title: String,
    pub level: u8,
    pub page_index: usize,
    pub block_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocMeta {
    pub title: String,
    pub author: String,
    pub format: DocFormat,
    pub source_path: String,
    pub byte_size: usize,
    pub pdf_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub meta: DocMeta,
    pub pages: Vec<DocPage>,
    pub outline: Vec<OutlineItem>,
}

impl Document {
    pub fn page_count(&self) -> usize {
        self.pages.len().max(1)
    }

    pub fn page(&self, idx: usize) -> Option<&DocPage> {
        self.pages.get(idx)
    }
}

/// Detect whether raw bytes look like a PDF document (`%PDF-` within first 1024 bytes).
pub fn is_pdf_bytes(data: &[u8]) -> bool {
    find_pdf_header(data).is_some()
}

fn find_pdf_header(data: &[u8]) -> Option<usize> {
    let limit = data.len().min(1024);
    if limit < 5 {
        return None;
    }
    data[..limit].windows(5).position(|w| w == b"%PDF-")
}

/// Check if a filename is a supported readable document (`.pdf`, `.md`, `.markdown`, `.txt`).
pub fn is_supported_doc_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".pdf")
        || lower.ends_with(".md")
        || lower.ends_with(".markdown")
        || lower.ends_with(".txt")
}

/// Auto-detect format by magic bytes first, then filename extension, and parse safely.
pub fn parse_document(name: &str, source_path: &str, data: &[u8]) -> Document {
    if is_pdf_bytes(data) {
        return parse_pdf(name, source_path, data);
    }
    let text = String::from_utf8_lossy(data);
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".markdown") {
        parse_markdown(name, source_path, &text, data.len())
    } else {
        parse_plain_text(name, source_path, &text, data.len())
    }
}

// ============================================================================
// Built-in 3-Page Welcome & Keyboard Guide
// ============================================================================

pub const BUILTIN_GUIDE_NAME: &str = "Welcome Guide.md";
pub const BUILTIN_GUIDE_PATH: &str = "builtin://welcome-guide.md";

const WELCOME_GUIDE_MD: &str = "\
# FreeModOS DocView Reader

Welcome to DocView Reader, a native MIT-licensed PDF, Markdown, and plain-text reader built for FreeModOS.

---

## Core Capabilities

- Native PDF parser supporting uncompressed and FlateDecode streams
- Decodes BT..ET text blocks, Tj/TJ strings, Td/TD/Tm/T* positioning, and /Title /Author metadata
- Markdown parser with live Outline navigation, lists, rules, and code blocks
- Auto-discovers .pdf, .md, and .txt files directly from /home
- Instant full-document search with hit highlighting and match counter
- Toggleable Paper Light and Dark Slate reading modes

## Quick Architecture Preview

```
/home/*.pdf  --->  PDF Object & FlateDecode Engine  --->  Crisp Page Canvas
/home/*.md   --->  Markdown Outline & Paginator     --->  Outline / Search
/home/*.txt  --->  Plain-Text Line Paginator        --->  Bookmarks / Zoom
```

Use the toolbar above or keyboard shortcuts on Page 2 to navigate rapidly.

---page---

# Keyboard Shortcuts & Controls

DocView Reader supports complete keyboard-first navigation alongside mouse and OS-native Semantic UI actions.

## Navigation & Zoom

- PgDn / Right Arrow : Jump to Next Page
- PgUp / Left Arrow  : Jump to Previous Page
- Up / Down Arrow    : Smooth vertical scroll inside current page
- Home / End         : Jump to First or Last Page
- + / - / 0          : Zoom In, Zoom Out, or Reset to 100%

## Reading Tools & Search

- / or Ctrl+F        : Focus live Search box
- Enter / F3         : Jump to Next Search Match
- Shift+Enter        : Jump to Previous Search Match
- B                  : Bookmark or unbookmark current page
- O                  : Toggle left Outline / Files / Bookmarks sidebar
- T                  : Switch between Paper Light and Dark reading themes
- Alt+F4             : Close DocView Reader cleanly

## Supported PDF Text Operators

```
BT /F1 18 Tf 72 720 Td (Heading Title) Tj ET
BT /F1 12 Tf 0 -20 Td [(Doc) -120 (View)] TJ T* (Next line) Tj ET
```

---page---

# Opening /home Files & Tips

DocView automatically scans /home on startup so your documents are one click away in the Files sidebar tab.

## Browsing Your Documents

- Click the Files tab in the left sidebar to see all .pdf, .md, and .txt files in /home
- Click Refresh in the Files sidebar after exporting or saving new documents
- Select Welcome Guide.md at any time to return to this reference guide

## Paper Light vs Dark Mode

- Paper Light renders a high-contrast archival paper page card for daytime reading
- Dark Mode renders a low-glare slate page card that blends with the FreeModOS desktop
- Click the Paper/Dark toggle in the toolbar or press T at any time

## Bookmarks & Semantic UI

- Press B or click Bookmark to save key pages in the Bookmarks tab
- Every toolbar button, tab, search field, sidebar row, and page preview is published through FreeModOS Semantic UI

---

DocView Reader v0.1.0 - 100% original MIT-licensed software for FreeModOS.
";

pub fn builtin_welcome_document() -> Document {
    let mut doc = parse_markdown(
        BUILTIN_GUIDE_NAME,
        BUILTIN_GUIDE_PATH,
        WELCOME_GUIDE_MD,
        WELCOME_GUIDE_MD.len(),
    );
    doc.meta.title = String::from("FreeModOS Welcome & Keyboard Guide");
    doc.meta.author = String::from("FreeModOS Project");
    doc
}

// ============================================================================
// Markdown & Plain-Text Paginator
// ============================================================================

fn clean_inline_markdown(line: &str) -> String {
    // Strip common inline delimiters (`**`, `__`, `` ` ``) cleanly while preserving text.
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len()
            && ((bytes[i] == b'*' && bytes[i + 1] == b'*')
                || (bytes[i] == b'_' && bytes[i + 1] == b'_'))
        {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            i += 1;
            continue;
        }
        if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    if trimmed.len() < 3 {
        return false;
    }
    let mut ch_kind: Option<u8> = None;
    let mut count = 0usize;
    for b in trimmed.bytes() {
        if b == b' ' || b == b'\t' {
            continue;
        }
        if b == b'-' || b == b'*' || b == b'_' {
            match ch_kind {
                None => ch_kind = Some(b),
                Some(k) if k != b => return false,
                _ => {}
            }
            count += 1;
        } else {
            return false;
        }
    }
    count >= 3
}

fn is_bullet_line(trimmed: &str) -> Option<&str> {
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
    {
        return Some(rest.trim());
    }
    // Numbered list: `1. text`
    let mut digits = 0usize;
    for b in trimmed.bytes() {
        if b.is_ascii_digit() {
            digits += 1;
        } else {
            break;
        }
    }
    if digits > 0 && digits <= 3 {
        let rem = &trimmed[digits..];
        if let Some(rest) = rem.strip_prefix(". ").or_else(|| rem.strip_prefix(") ")) {
            return Some(rest.trim());
        }
    }
    None
}

fn block_line_weight(kind: BlockKind, text: &str) -> usize {
    let wrapped = (text.chars().count() / 62).max(1);
    match kind {
        BlockKind::Heading1 => wrapped + 2,
        BlockKind::Heading2 => wrapped + 1,
        BlockKind::Heading3 => wrapped + 1,
        BlockKind::Paragraph | BlockKind::Bullet => wrapped,
        BlockKind::CodeLine => 1,
        BlockKind::Rule => 1,
        BlockKind::Blank => 1,
    }
}

pub fn parse_markdown(name: &str, source_path: &str, text: &str, byte_size: usize) -> Document {
    let mut pages: Vec<DocPage> = Vec::new();
    let mut outline: Vec<OutlineItem> = Vec::new();
    let mut current_blocks: Vec<DocBlock> = Vec::new();
    let mut current_weight: usize = 0;
    let mut in_code = false;
    let mut detected_title: Option<String> = None;

    let flush_page = |pages: &mut Vec<DocPage>,
                      current_blocks: &mut Vec<DocBlock>,
                      current_weight: &mut usize| {
        while matches!(current_blocks.last().map(|b| b.kind), Some(BlockKind::Blank)) {
            current_blocks.pop();
        }
        if !current_blocks.is_empty() {
            let page_num = pages.len() + 1;
            pages.push(DocPage {
                page_num,
                blocks: core::mem::take(current_blocks),
            });
            *current_weight = 0;
        }
    };

    for raw_line in text.split('\n') {
        let line = raw_line.trim_end_matches('\r');

        // Explicit form feed or `---page---` separator forces a clean page break.
        if !in_code && (line.trim() == "---page---" || line.contains('\x0c')) {
            flush_page(&mut pages, &mut current_blocks, &mut current_weight);
            continue;
        }

        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }

        if in_code {
            let blk = DocBlock::new(BlockKind::CodeLine, line);
            let w = block_line_weight(blk.kind, &blk.text);
            if current_weight + w > MD_PAGE_LINE_BUDGET && !current_blocks.is_empty() {
                flush_page(&mut pages, &mut current_blocks, &mut current_weight);
            }
            current_blocks.push(blk);
            current_weight += w;
            continue;
        }

        if trimmed.is_empty() {
            if !current_blocks.is_empty()
                && !matches!(current_blocks.last().map(|b| b.kind), Some(BlockKind::Blank))
            {
                current_blocks.push(DocBlock::new(BlockKind::Blank, ""));
                current_weight += 1;
            }
            continue;
        }

        let (kind, cleaned, heading_level) = if let Some(h) = trimmed.strip_prefix("### ") {
            (BlockKind::Heading3, clean_inline_markdown(h.trim()), Some(3u8))
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            (BlockKind::Heading2, clean_inline_markdown(h.trim()), Some(2u8))
        } else if let Some(h) = trimmed.strip_prefix("# ") {
            let title = clean_inline_markdown(h.trim());
            if detected_title.is_none() && !title.is_empty() {
                detected_title = Some(title.clone());
            }
            (BlockKind::Heading1, title, Some(1u8))
        } else if is_horizontal_rule(trimmed) {
            (BlockKind::Rule, String::new(), None)
        } else if let Some(item) = is_bullet_line(trimmed) {
            (BlockKind::Bullet, clean_inline_markdown(item), None)
        } else {
            (BlockKind::Paragraph, clean_inline_markdown(trimmed), None)
        };

        let w = block_line_weight(kind, &cleaned);
        // Avoid orphaned heading at very bottom of page.
        let need_break = if heading_level.is_some() {
            current_weight + w + 3 > MD_PAGE_LINE_BUDGET && !current_blocks.is_empty()
        } else {
            current_weight + w > MD_PAGE_LINE_BUDGET && !current_blocks.is_empty()
        };
        if need_break {
            flush_page(&mut pages, &mut current_blocks, &mut current_weight);
        }

        // Skip leading blanks on a fresh page.
        if current_blocks.is_empty() && kind == BlockKind::Blank {
            continue;
        }

        let page_index = pages.len();
        let block_index = current_blocks.len();
        let mut blk = DocBlock::new(kind, cleaned);
        if let Some(level) = heading_level {
            if !blk.text.is_empty() {
                let idx = outline.len();
                outline.push(OutlineItem {
                    title: blk.text.clone(),
                    level,
                    page_index,
                    block_index,
                });
                blk.outline_idx = Some(idx);
            }
        }
        current_blocks.push(blk);
        current_weight += w;
    }

    flush_page(&mut pages, &mut current_blocks, &mut current_weight);

    if pages.is_empty() {
        pages.push(DocPage {
            page_num: 1,
            blocks: vec![DocBlock::new(
                BlockKind::Paragraph,
                "(Empty Markdown document)",
            )],
        });
    }
    if outline.is_empty() {
        for (i, _) in pages.iter().enumerate() {
            outline.push(OutlineItem {
                title: format!("Page {}", i + 1),
                level: 1,
                page_index: i,
                block_index: 0,
            });
        }
    }

    let title = detected_title.unwrap_or_else(|| strip_extension(name));
    Document {
        meta: DocMeta {
            title,
            author: String::new(),
            format: DocFormat::Markdown,
            source_path: source_path.to_string(),
            byte_size,
            pdf_version: None,
        },
        pages,
        outline,
    }
}

pub fn parse_plain_text(name: &str, source_path: &str, text: &str, byte_size: usize) -> Document {
    let mut pages: Vec<DocPage> = Vec::new();
    let mut outline: Vec<OutlineItem> = Vec::new();
    let mut current_blocks: Vec<DocBlock> = Vec::new();
    let mut current_weight: usize = 0;

    let flush_page = |pages: &mut Vec<DocPage>,
                      current_blocks: &mut Vec<DocBlock>,
                      current_weight: &mut usize| {
        if !current_blocks.is_empty() {
            let page_num = pages.len() + 1;
            pages.push(DocPage {
                page_num,
                blocks: core::mem::take(current_blocks),
            });
            *current_weight = 0;
        }
    };

    for raw_line in text.split('\n') {
        let line_no_cr = raw_line.trim_end_matches('\r');
        let mut first_seg = true;
        for seg in line_no_cr.split('\x0c') {
            if !first_seg {
                flush_page(&mut pages, &mut current_blocks, &mut current_weight);
            }
            first_seg = false;
            if seg.is_empty() && line_no_cr.contains('\x0c') {
                continue;
            }
            let kind = if seg.trim().is_empty() {
                BlockKind::Blank
            } else {
                BlockKind::Paragraph
            };
            let w = block_line_weight(kind, seg);
            if current_weight + w > TXT_PAGE_LINE_BUDGET && !current_blocks.is_empty() {
                flush_page(&mut pages, &mut current_blocks, &mut current_weight);
            }
            if current_blocks.is_empty() && kind == BlockKind::Blank {
                continue;
            }
            current_blocks.push(DocBlock::new(kind, seg));
            current_weight += w;
        }
    }

    flush_page(&mut pages, &mut current_blocks, &mut current_weight);

    if pages.is_empty() {
        pages.push(DocPage {
            page_num: 1,
            blocks: vec![DocBlock::new(BlockKind::Paragraph, "(Empty text file)")],
        });
    }

    for (i, p) in pages.iter().enumerate() {
        let snippet = p
            .blocks
            .iter()
            .find(|b| !b.text.trim().is_empty())
            .map(|b| truncate_title(&b.text, 28))
            .unwrap_or_else(|| format!("Page {}", i + 1));
        outline.push(OutlineItem {
            title: format!("P{}: {}", i + 1, snippet),
            level: 1,
            page_index: i,
            block_index: 0,
        });
    }

    Document {
        meta: DocMeta {
            title: strip_extension(name),
            author: String::new(),
            format: DocFormat::PlainText,
            source_path: source_path.to_string(),
            byte_size,
            pdf_version: None,
        },
        pages,
        outline,
    }
}

fn strip_extension(name: &str) -> String {
    if let Some(dot) = name.rfind('.') {
        if dot > 0 {
            return name[..dot].to_string();
        }
    }
    name.to_string()
}

fn truncate_title(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    let mut out = String::new();
    for (i, ch) in trimmed.chars().enumerate() {
        if i >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

// ============================================================================
// Native PDF Parser (Zero-Float, Zero-Panic, Uncompressed & /FlateDecode)
// ============================================================================

#[derive(Debug, Clone)]
struct PdfObject<'a> {
    body: &'a [u8],
    stream: Option<&'a [u8]>,
}

fn is_pdf_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0C | 0x00)
}

fn is_pdf_delim(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn skip_pdf_ws_and_comments(data: &[u8], mut i: usize) -> usize {
    while i < data.len() {
        if is_pdf_ws(data[i]) {
            i += 1;
        } else if data[i] == b'%' {
            while i < data.len() && data[i] != b'\n' && data[i] != b'\r' {
                i += 1;
            }
        } else {
            break;
        }
    }
    i
}

fn parse_u32_at(data: &[u8], i: usize) -> Option<(u32, usize)> {
    let mut j = i;
    let mut val: u32 = 0;
    let mut saw = false;
    while j < data.len() && data[j].is_ascii_digit() {
        saw = true;
        val = val.saturating_mul(10).saturating_add((data[j] - b'0') as u32);
        j += 1;
    }
    if saw {
        Some((val, j))
    } else {
        None
    }
}

fn parse_i32_scaled10(token: &[u8]) -> Option<i32> {
    // Parse integer or decimal like `-14.5` into fixed-point tenths (-145) with zero floats.
    if token.is_empty() {
        return None;
    }
    let mut i = 0;
    let neg = if token[0] == b'-' {
        i += 1;
        true
    } else if token[0] == b'+' {
        i += 1;
        false
    } else {
        false
    };
    let mut int_part: i32 = 0;
    let mut frac_tenth: i32 = 0;
    let mut saw_digit = false;
    while i < token.len() && token[i].is_ascii_digit() {
        saw_digit = true;
        int_part = int_part
            .saturating_mul(10)
            .saturating_add((token[i] - b'0') as i32);
        i += 1;
    }
    if i < token.len() && token[i] == b'.' {
        i += 1;
        if i < token.len() && token[i].is_ascii_digit() {
            saw_digit = true;
            frac_tenth = (token[i] - b'0') as i32;
            i += 1;
        }
        while i < token.len() && token[i].is_ascii_digit() {
            i += 1;
        }
    }
    if !saw_digit || i != token.len() {
        return None;
    }
    let total = int_part.saturating_mul(10).saturating_add(frac_tenth);
    Some(if neg { -total } else { total })
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Find a `/Key` inside a PDF dictionary slice (avoiding matches inside literal strings).
fn find_dict_key_value_pos(dict: &[u8], key: &[u8]) -> Option<usize> {
    let mut i = 0;
    let mut paren_depth: i32 = 0;
    while i < dict.len() {
        let b = dict[i];
        if paren_depth > 0 {
            if b == b'\\' && i + 1 < dict.len() {
                i += 2;
                continue;
            }
            if b == b'(' {
                paren_depth += 1;
            } else if b == b')' {
                paren_depth -= 1;
            }
            i += 1;
            continue;
        }
        if b == b'(' {
            paren_depth = 1;
            i += 1;
            continue;
        }
        if b == b'%' {
            while i < dict.len() && dict[i] != b'\n' && dict[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + key.len() <= dict.len() && &dict[i..i + key.len()] == key {
            let after = i + key.len();
            if after == dict.len() || is_pdf_ws(dict[after]) || is_pdf_delim(dict[after]) {
                return Some(skip_pdf_ws_and_comments(dict, after));
            }
        }
        i += 1;
    }
    None
}

fn parse_indirect_ref(data: &[u8], pos: usize) -> Option<(u32, usize)> {
    let p0 = skip_pdf_ws_and_comments(data, pos);
    let (obj_num, p1) = parse_u32_at(data, p0)?;
    let p2 = skip_pdf_ws_and_comments(data, p1);
    let (_gen_num, p3) = parse_u32_at(data, p2)?;
    let p4 = skip_pdf_ws_and_comments(data, p3);
    if p4 < data.len() && data[p4] == b'R' {
        let next = p4 + 1;
        if next == data.len() || is_pdf_ws(data[next]) || is_pdf_delim(data[next]) {
            return Some((obj_num, next));
        }
    }
    None
}

fn parse_direct_length(dict: &[u8]) -> Option<usize> {
    let pos = find_dict_key_value_pos(dict, b"/Length")?;
    // Ensure it is NOT an indirect reference (`N G R`)
    if parse_indirect_ref(dict, pos).is_some() {
        return None;
    }
    let (len, _) = parse_u32_at(dict, pos)?;
    Some(len as usize)
}

fn scan_pdf_objects<'a>(data: &'a [u8]) -> BTreeMap<u32, PdfObject<'a>> {
    let mut map = BTreeMap::new();
    let mut i = 0;

    while i < data.len() && map.len() < MAX_PDF_OBJECTS {
        i = skip_pdf_ws_and_comments(data, i);
        if i >= data.len() {
            break;
        }
        // Try matching `<num> <gen> obj`
        let start = i;
        if let Some((obj_num, p1)) = parse_u32_at(data, start) {
            let p2 = skip_pdf_ws_and_comments(data, p1);
            if p2 > p1 {
                if let Some((_gen, p3)) = parse_u32_at(data, p2) {
                    let p4 = skip_pdf_ws_and_comments(data, p3);
                    if p4 > p3
                        && p4 + 3 <= data.len()
                        && &data[p4..p4 + 3] == b"obj"
                        && (p4 + 3 == data.len()
                            || is_pdf_ws(data[p4 + 3])
                            || is_pdf_delim(data[p4 + 3]))
                    {
                        let content_start = skip_pdf_ws_and_comments(data, p4 + 3);
                        let (body, stream, next_pos) =
                            parse_single_object_body(data, content_start);
                        map.insert(obj_num, PdfObject { body, stream });
                        i = next_pos;
                        continue;
                    }
                }
            }
        }

        // Advance past current line or token safely
        while i < data.len() && data[i] != b'\n' && data[i] != b'\r' && !is_pdf_ws(data[i]) {
            i += 1;
        }
        if i == start {
            i += 1;
        }
    }
    map
}

fn parse_single_object_body<'a>(
    data: &'a [u8],
    start: usize,
) -> (&'a [u8], Option<&'a [u8]>, usize) {
    let mut i = start;
    let mut paren_depth: i32 = 0;

    while i < data.len() {
        let b = data[i];
        if paren_depth > 0 {
            if b == b'\\' && i + 1 < data.len() {
                i += 2;
                continue;
            }
            if b == b'(' {
                paren_depth += 1;
            } else if b == b')' {
                paren_depth -= 1;
            }
            i += 1;
            continue;
        }
        if b == b'(' {
            paren_depth = 1;
            i += 1;
            continue;
        }
        if b == b'%' {
            while i < data.len() && data[i] != b'\n' && data[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        // Check `stream` keyword
        if i + 6 <= data.len()
            && &data[i..i + 6] == b"stream"
            && (i == start || is_pdf_ws(data[i - 1]) || is_pdf_delim(data[i - 1]))
            && (i + 6 < data.len() && (data[i + 6] == b'\r' || data[i + 6] == b'\n'))
        {
            let body = &data[start..i];
            let mut s_start = i + 6;
            if s_start + 1 < data.len() && data[s_start] == b'\r' && data[s_start + 1] == b'\n' {
                s_start += 2;
            } else if s_start < data.len() && (data[s_start] == b'\n' || data[s_start] == b'\r') {
                s_start += 1;
            }

            // Use direct `/Length` if available and valid; otherwise search for `endstream`.
            let s_end = if let Some(len) = parse_direct_length(body) {
                let candidate = s_start.saturating_add(len);
                if candidate <= data.len() {
                    let after = skip_pdf_ws_and_comments(data, candidate);
                    if after + 9 <= data.len() && &data[after..after + 9] == b"endstream" {
                        candidate
                    } else if let Some(rel) = find_bytes(&data[s_start..], b"endstream") {
                        trim_stream_end(&data[s_start..s_start + rel], s_start)
                    } else {
                        candidate.min(data.len())
                    }
                } else if let Some(rel) = find_bytes(&data[s_start..], b"endstream") {
                    trim_stream_end(&data[s_start..s_start + rel], s_start)
                } else {
                    data.len()
                }
            } else if let Some(rel) = find_bytes(&data[s_start..], b"endstream") {
                trim_stream_end(&data[s_start..s_start + rel], s_start)
            } else {
                data.len()
            };

            let stream_slice = &data[s_start..s_end.min(data.len())];
            let search_after = s_end.min(data.len());
            let next_pos = if let Some(rel_end) = find_bytes(&data[search_after..], b"endobj") {
                search_after + rel_end + 6
            } else {
                data.len()
            };
            return (body, Some(stream_slice), next_pos);
        }

        // Check `endobj` keyword
        if i + 6 <= data.len()
            && &data[i..i + 6] == b"endobj"
            && (i == start || is_pdf_ws(data[i - 1]) || is_pdf_delim(data[i - 1]))
            && (i + 6 == data.len() || is_pdf_ws(data[i + 6]) || is_pdf_delim(data[i + 6]))
        {
            return (&data[start..i], None, i + 6);
        }
        i += 1;
    }
    (&data[start..], None, data.len())
}

fn trim_stream_end(raw: &[u8], s_start: usize) -> usize {
    let mut len = raw.len();
    if len >= 2 && raw[len - 2] == b'\r' && raw[len - 1] == b'\n' {
        len -= 2;
    } else if len >= 1 && (raw[len - 1] == b'\n' || raw[len - 1] == b'\r') {
        len -= 1;
    }
    s_start + len
}

fn decode_pdf_bytes_to_string(raw: &[u8]) -> String {
    // Handle UTF-16BE BOM (0xFE 0xFF)
    if raw.len() >= 2 && raw[0] == 0xFE && raw[1] == 0xFF {
        let mut units = Vec::with_capacity((raw.len() - 2) / 2);
        let mut i = 2;
        while i + 1 < raw.len() {
            units.push(u16::from_be_bytes([raw[i], raw[i + 1]]));
            i += 2;
        }
        return char::decode_utf16(units)
            .map(|r| r.unwrap_or(' '))
            .collect();
    }
    // Check if valid UTF-8 first
    if let Ok(s) = core::str::from_utf8(raw) {
        return s.to_string();
    }
    // Fall back to WinAnsi / Latin-1 mapping
    let mut out = String::with_capacity(raw.len());
    for &b in raw {
        let ch = match b {
            0x80 => '\u{20AC}',
            0x91 | 0x92 => '\'',
            0x93 | 0x94 => '"',
            0x95 => '-',
            0x96 | 0x97 => '-',
            0xA0 => ' ',
            0x20..=0x7E | 0xA1..=0xFF => b as char,
            b'\t' | b'\n' | b'\r' => ' ',
            _ => continue,
        };
        out.push(ch);
    }
    out
}

fn parse_pdf_literal_string(data: &[u8], start: usize) -> Option<(String, usize)> {
    if start >= data.len() || data[start] != b'(' {
        return None;
    }
    let mut i = start + 1;
    let mut depth: i32 = 1;
    let mut raw: Vec<u8> = Vec::new();
    while i < data.len() && depth > 0 {
        let b = data[i];
        if b == b'\\' && i + 1 < data.len() {
            let next = data[i + 1];
            match next {
                b'n' => {
                    raw.push(b'\n');
                    i += 2;
                }
                b'r' => {
                    raw.push(b'\r');
                    i += 2;
                }
                b't' => {
                    raw.push(b'\t');
                    i += 2;
                }
                b'b' => {
                    raw.push(0x08);
                    i += 2;
                }
                b'f' => {
                    raw.push(0x0C);
                    i += 2;
                }
                b'(' | b')' | b'\\' => {
                    raw.push(next);
                    i += 2;
                }
                b'\r' => {
                    i += if i + 2 < data.len() && data[i + 2] == b'\n' {
                        3
                    } else {
                        2
                    };
                }
                b'\n' => {
                    i += 2;
                }
                b'0'..=b'7' => {
                    let mut val: u16 = 0;
                    let mut k = 0;
                    let mut j = i + 1;
                    while k < 3 && j < data.len() && (b'0'..=b'7').contains(&data[j]) {
                        val = (val << 3) | ((data[j] - b'0') as u16);
                        j += 1;
                        k += 1;
                    }
                    raw.push((val & 0xFF) as u8);
                    i = j;
                }
                _ => {
                    raw.push(next);
                    i += 2;
                }
            }
            continue;
        }
        if b == b'(' {
            depth += 1;
            raw.push(b);
            i += 1;
        } else if b == b')' {
            depth -= 1;
            if depth > 0 {
                raw.push(b);
            }
            i += 1;
        } else {
            raw.push(b);
            i += 1;
        }
    }
    Some((decode_pdf_bytes_to_string(&raw), i))
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_pdf_hex_string(data: &[u8], start: usize) -> Option<(String, usize)> {
    if start >= data.len() || data[start] != b'<' {
        return None;
    }
    if start + 1 < data.len() && data[start + 1] == b'<' {
        return None;
    }
    let mut i = start + 1;
    let mut raw: Vec<u8> = Vec::new();
    let mut high: Option<u8> = None;
    while i < data.len() && data[i] != b'>' {
        if let Some(n) = hex_nibble(data[i]) {
            if let Some(h) = high.take() {
                raw.push((h << 4) | n);
            } else {
                high = Some(n);
            }
        }
        i += 1;
    }
    if let Some(h) = high {
        raw.push(h << 4);
    }
    if i < data.len() && data[i] == b'>' {
        i += 1;
    }
    Some((decode_pdf_bytes_to_string(&raw), i))
}

fn extract_dict_string(
    dict: &[u8],
    key: &[u8],
    objects: &BTreeMap<u32, PdfObject<'_>>,
) -> Option<String> {
    let pos = find_dict_key_value_pos(dict, key)?;
    if pos >= dict.len() {
        return None;
    }
    if dict[pos] == b'(' {
        return parse_pdf_literal_string(dict, pos).map(|(s, _)| s);
    }
    if dict[pos] == b'<' {
        return parse_pdf_hex_string(dict, pos).map(|(s, _)| s);
    }
    if let Some((obj_num, _)) = parse_indirect_ref(dict, pos) {
        if let Some(obj) = objects.get(&obj_num) {
            let p = skip_pdf_ws_and_comments(obj.body, 0);
            if p < obj.body.len() {
                if obj.body[p] == b'(' {
                    return parse_pdf_literal_string(obj.body, p).map(|(s, _)| s);
                }
                if obj.body[p] == b'<' {
                    return parse_pdf_hex_string(obj.body, p).map(|(s, _)| s);
                }
            }
        }
    }
    None
}

fn dict_has_type(dict: &[u8], expected: &[u8]) -> bool {
    let Some(pos) = find_dict_key_value_pos(dict, b"/Type") else {
        return false;
    };
    if pos + expected.len() > dict.len() {
        return false;
    }
    if &dict[pos..pos + expected.len()] != expected {
        return false;
    }
    let after = pos + expected.len();
    after == dict.len() || is_pdf_ws(dict[after]) || is_pdf_delim(dict[after])
}

fn parse_ref_array(dict: &[u8], pos: usize) -> Vec<u32> {
    let mut out = Vec::new();
    let p = skip_pdf_ws_and_comments(dict, pos);
    if p >= dict.len() || dict[p] != b'[' {
        if let Some((r, _)) = parse_indirect_ref(dict, p) {
            out.push(r);
        }
        return out;
    }
    let mut i = p + 1;
    while i < dict.len() {
        i = skip_pdf_ws_and_comments(dict, i);
        if i >= dict.len() || dict[i] == b']' {
            break;
        }
        if let Some((r, next)) = parse_indirect_ref(dict, i) {
            out.push(r);
            i = next;
        } else {
            i += 1;
        }
    }
    out
}

fn collect_page_tree(
    node_id: u32,
    objects: &BTreeMap<u32, PdfObject<'_>>,
    visited: &mut Vec<u32>,
    out_pages: &mut Vec<u32>,
    depth: usize,
) {
    if depth >= MAX_TREE_DEPTH || out_pages.len() >= MAX_PDF_PAGES || visited.contains(&node_id) {
        return;
    }
    visited.push(node_id);
    let Some(obj) = objects.get(&node_id) else {
        return;
    };
    if dict_has_type(obj.body, b"/Pages") || find_dict_key_value_pos(obj.body, b"/Kids").is_some() {
        if let Some(kids_pos) = find_dict_key_value_pos(obj.body, b"/Kids") {
            for kid in parse_ref_array(obj.body, kids_pos) {
                collect_page_tree(kid, objects, visited, out_pages, depth + 1);
            }
        }
    } else if dict_has_type(obj.body, b"/Page")
        || find_dict_key_value_pos(obj.body, b"/Contents").is_some()
    {
        out_pages.push(node_id);
    }
}

fn has_flate_filter(dict: &[u8]) -> bool {
    if let Some(pos) = find_dict_key_value_pos(dict, b"/Filter") {
        let slice = &dict[pos..dict.len().min(pos + 128)];
        return find_bytes(slice, b"FlateDecode").is_some() || find_bytes(slice, b"/Fl").is_some();
    }
    false
}

fn decode_pdf_stream(obj: &PdfObject<'_>) -> Vec<u8> {
    let Some(raw) = obj.stream else {
        return Vec::new();
    };
    if raw.is_empty() {
        return Vec::new();
    }
    if has_flate_filter(obj.body) {
        if let Ok(decompressed) =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(raw, MAX_INFLATE_STREAM_BYTES)
        {
            return decompressed;
        }
        if let Ok(decompressed) =
            miniz_oxide::inflate::decompress_to_vec_with_limit(raw, MAX_INFLATE_STREAM_BYTES)
        {
            return decompressed;
        }
        // If decompression fails on malformed stream, return empty safely without panicking.
        return Vec::new();
    }
    let take = raw.len().min(MAX_INFLATE_STREAM_BYTES);
    raw[..take].to_vec()
}

#[derive(Debug, Clone)]
enum StreamToken {
    Str(String),
    Array(Vec<StreamToken>),
    Num(i32), // scaled by 10 (e.g. 12.0 -> 120)
    Name,
    Op(String),
}

fn tokenize_content_stream(stream: &[u8]) -> Vec<StreamToken> {
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut total_text = 0usize;

    while i < stream.len() && total_text < MAX_TOTAL_TEXT_BYTES {
        i = skip_pdf_ws_and_comments(stream, i);
        if i >= stream.len() {
            break;
        }
        let b = stream[i];
        if b == b'(' {
            if let Some((s, next)) = parse_pdf_literal_string(stream, i) {
                total_text += s.len();
                tokens.push(StreamToken::Str(s));
                i = next;
            } else {
                i += 1;
            }
        } else if b == b'<' {
            if i + 1 < stream.len() && stream[i + 1] == b'<' {
                i += 2;
            } else if let Some((s, next)) = parse_pdf_hex_string(stream, i) {
                total_text += s.len();
                tokens.push(StreamToken::Str(s));
                i = next;
            } else {
                i += 1;
            }
        } else if b == b'>' {
            i += 1;
        } else if b == b'[' {
            let (arr, next) = parse_stream_array(stream, i + 1, &mut total_text);
            tokens.push(StreamToken::Array(arr));
            i = next;
        } else if b == b']' {
            i += 1;
        } else if b == b'/' {
            let start = i + 1;
            let mut j = start;
            while j < stream.len() && !is_pdf_ws(stream[j]) && !is_pdf_delim(stream[j]) {
                j += 1;
            }
            tokens.push(StreamToken::Name);
            i = j;
        } else {
            let start = i;
            let mut j = start;
            while j < stream.len() && !is_pdf_ws(stream[j]) && !is_pdf_delim(stream[j]) {
                j += 1;
            }
            if j == start {
                i += 1;
                continue;
            }
            let word = &stream[start..j];
            if let Some(n) = parse_i32_scaled10(word) {
                tokens.push(StreamToken::Num(n));
            } else if let Ok(op) = core::str::from_utf8(word) {
                tokens.push(StreamToken::Op(op.to_string()));
            }
            i = j;
        }
    }
    tokens
}

fn parse_stream_array(
    stream: &[u8],
    mut i: usize,
    total_text: &mut usize,
) -> (Vec<StreamToken>, usize) {
    let mut items = Vec::new();
    while i < stream.len() && *total_text < MAX_TOTAL_TEXT_BYTES {
        i = skip_pdf_ws_and_comments(stream, i);
        if i >= stream.len() {
            break;
        }
        let b = stream[i];
        if b == b']' {
            return (items, i + 1);
        }
        if b == b'(' {
            if let Some((s, next)) = parse_pdf_literal_string(stream, i) {
                *total_text += s.len();
                items.push(StreamToken::Str(s));
                i = next;
            } else {
                i += 1;
            }
        } else if b == b'<' {
            if let Some((s, next)) = parse_pdf_hex_string(stream, i) {
                *total_text += s.len();
                items.push(StreamToken::Str(s));
                i = next;
            } else {
                i += 1;
            }
        } else {
            let start = i;
            while i < stream.len() && !is_pdf_ws(stream[i]) && !is_pdf_delim(stream[i]) {
                i += 1;
            }
            if i == start {
                i += 1;
            } else if let Some(n) = parse_i32_scaled10(&stream[start..i]) {
                items.push(StreamToken::Num(n));
            }
        }
    }
    (items, i)
}

#[derive(Debug)]
struct ExtractedPdfLine {
    text: String,
    font_size10: i32, // e.g., 120 = 12pt
    gap_before: bool,
}

fn extract_lines_from_content_stream(stream: &[u8]) -> Vec<ExtractedPdfLine> {
    let tokens = tokenize_content_stream(stream);
    let mut lines: Vec<ExtractedPdfLine> = Vec::new();
    let mut operands: Vec<StreamToken> = Vec::new();

    let mut in_text = false;
    let mut font_size10: i32 = 120;
    let mut cur_line = String::new();
    let mut cur_line_font10: i32 = 120;
    let mut pending_gap = false;
    let mut last_tm_y10: Option<i32> = None;

    let flush_line = |lines: &mut Vec<ExtractedPdfLine>,
                      cur_line: &mut String,
                      cur_line_font10: i32,
                      pending_gap: &mut bool| {
        let trimmed = cur_line.trim();
        if !trimmed.is_empty() {
            lines.push(ExtractedPdfLine {
                text: trimmed.to_string(),
                font_size10: cur_line_font10,
                gap_before: *pending_gap,
            });
            *pending_gap = false;
        }
        cur_line.clear();
    };

    for tok in tokens {
        match tok {
            StreamToken::Op(ref op) => {
                match op.as_str() {
                    "BT" => {
                        in_text = true;
                        last_tm_y10 = None;
                    }
                    "ET" => {
                        flush_line(&mut lines, &mut cur_line, cur_line_font10, &mut pending_gap);
                        in_text = false;
                        last_tm_y10 = None;
                    }
                    "Tf" => {
                        if let Some(StreamToken::Num(sz)) = operands.last() {
                            if *sz > 0 {
                                font_size10 = *sz;
                                if cur_line.is_empty() {
                                    cur_line_font10 = font_size10;
                                }
                            }
                        }
                    }
                    "Td" | "TD" if in_text => {
                        let ty = match operands.last() {
                            Some(StreamToken::Num(v)) => *v,
                            _ => 0,
                        };
                        let tx = if operands.len() >= 2 {
                            match &operands[operands.len() - 2] {
                                StreamToken::Num(v) => *v,
                                _ => 0,
                            }
                        } else {
                            0
                        };
                        if ty.abs() >= 20 {
                            flush_line(
                                &mut lines,
                                &mut cur_line,
                                cur_line_font10,
                                &mut pending_gap,
                            );
                            if ty.abs() > (font_size10 * 18) / 10 {
                                pending_gap = true;
                            }
                            cur_line_font10 = font_size10;
                        } else if tx > 20 && !cur_line.is_empty() && !cur_line.ends_with(' ') {
                            cur_line.push(' ');
                        }
                    }
                    "Tm" if in_text => {
                        if operands.len() >= 6 {
                            let new_y = match operands.last() {
                                Some(StreamToken::Num(v)) => *v,
                                _ => 0,
                            };
                            if let Some(prev_y) = last_tm_y10 {
                                let dy = (prev_y - new_y).abs();
                                if dy >= 20 {
                                    flush_line(
                                        &mut lines,
                                        &mut cur_line,
                                        cur_line_font10,
                                        &mut pending_gap,
                                    );
                                    if dy > (font_size10 * 18) / 10 {
                                        pending_gap = true;
                                    }
                                    cur_line_font10 = font_size10;
                                } else if !cur_line.is_empty() && !cur_line.ends_with(' ') {
                                    cur_line.push(' ');
                                }
                            }
                            last_tm_y10 = Some(new_y);
                        }
                    }
                    "T*" if in_text => {
                        flush_line(&mut lines, &mut cur_line, cur_line_font10, &mut pending_gap);
                        cur_line_font10 = font_size10;
                    }
                    "Tj" if in_text => {
                        if let Some(StreamToken::Str(s)) = operands.last() {
                            if cur_line.is_empty() {
                                cur_line_font10 = font_size10;
                            }
                            cur_line.push_str(s);
                        }
                    }
                    "'" if in_text => {
                        flush_line(&mut lines, &mut cur_line, cur_line_font10, &mut pending_gap);
                        cur_line_font10 = font_size10;
                        if let Some(StreamToken::Str(s)) = operands.last() {
                            cur_line.push_str(s);
                        }
                    }
                    "\"" if in_text => {
                        flush_line(&mut lines, &mut cur_line, cur_line_font10, &mut pending_gap);
                        cur_line_font10 = font_size10;
                        if let Some(StreamToken::Str(s)) = operands.last() {
                            cur_line.push_str(s);
                        }
                    }
                    "TJ" if in_text => {
                        if let Some(StreamToken::Array(arr)) = operands.last() {
                            if cur_line.is_empty() {
                                cur_line_font10 = font_size10;
                            }
                            for item in arr {
                                match item {
                                    StreamToken::Str(s) => cur_line.push_str(s),
                                    StreamToken::Num(adj) => {
                                        // Negative adjustment in PDF TJ shifts right; <= -120 units (=-1200 in *10) is a word space.
                                        if *adj <= -1200
                                            && !cur_line.is_empty()
                                            && !cur_line.ends_with(' ')
                                        {
                                            cur_line.push(' ');
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    _ => {}
                }
                operands.clear();
            }
            other => {
                if operands.len() >= 16 {
                    operands.clear();
                }
                operands.push(other);
            }
        }
    }

    flush_line(&mut lines, &mut cur_line, cur_line_font10, &mut pending_gap);
    lines
}

fn extract_pdf_version(data: &[u8]) -> Option<String> {
    let pos = find_pdf_header(data)?;
    let start = pos + 5;
    let mut end = start;
    while end < data.len()
        && end < start + 8
        && (data[end].is_ascii_digit() || data[end] == b'.')
    {
        end += 1;
    }
    if end > start {
        core::str::from_utf8(&data[start..end])
            .ok()
            .map(String::from)
    } else {
        None
    }
}

fn find_trailer_ref(data: &[u8], key: &[u8]) -> Option<u32> {
    // Search from the last `trailer` marker if present, else scan full file tail.
    let search_slice = if let Some(pos) = data.windows(7).rposition(|w| w == b"trailer") {
        &data[pos..]
    } else {
        let start = data.len().saturating_sub(4096);
        &data[start..]
    };
    let pos = find_dict_key_value_pos(search_slice, key)?;
    parse_indirect_ref(search_slice, pos).map(|(id, _)| id)
}

pub fn parse_pdf(name: &str, source_path: &str, data: &[u8]) -> Document {
    let pdf_version = extract_pdf_version(data);
    let objects = scan_pdf_objects(data);

    // 1. Extract metadata (/Title, /Author) from /Info object or any object containing them.
    let mut meta_title = String::new();
    let mut meta_author = String::new();
    if let Some(info_id) = find_trailer_ref(data, b"/Info") {
        if let Some(info_obj) = objects.get(&info_id) {
            if let Some(t) = extract_dict_string(info_obj.body, b"/Title", &objects) {
                meta_title = t.trim().to_string();
            }
            if let Some(a) = extract_dict_string(info_obj.body, b"/Author", &objects) {
                meta_author = a.trim().to_string();
            }
        }
    }
    if meta_title.is_empty() || meta_author.is_empty() {
        for obj in objects.values() {
            if meta_title.is_empty() {
                if let Some(t) = extract_dict_string(obj.body, b"/Title", &objects) {
                    let t = t.trim();
                    if !t.is_empty() {
                        meta_title = t.to_string();
                    }
                }
            }
            if meta_author.is_empty() {
                if let Some(a) = extract_dict_string(obj.body, b"/Author", &objects) {
                    let a = a.trim();
                    if !a.is_empty() {
                        meta_author = a.to_string();
                    }
                }
            }
            if !meta_title.is_empty() && !meta_author.is_empty() {
                break;
            }
        }
    }

    // 2. Discover page objects via /Root -> /Catalog -> /Pages -> /Kids.
    let mut page_ids: Vec<u32> = Vec::new();
    let catalog_id = find_trailer_ref(data, b"/Root").or_else(|| {
        objects
            .iter()
            .find(|(_, o)| dict_has_type(o.body, b"/Catalog"))
            .map(|(id, _)| *id)
    });

    if let Some(cat_id) = catalog_id {
        if let Some(cat_obj) = objects.get(&cat_id) {
            if let Some(pages_pos) = find_dict_key_value_pos(cat_obj.body, b"/Pages") {
                if let Some((pages_root, _)) = parse_indirect_ref(cat_obj.body, pages_pos) {
                    let mut visited = Vec::new();
                    collect_page_tree(pages_root, &objects, &mut visited, &mut page_ids, 0);
                }
            }
        }
    }

    // Fallback: collect all `/Type /Page` objects in ascending object-id order.
    if page_ids.is_empty() {
        for (&id, obj) in &objects {
            if dict_has_type(obj.body, b"/Page") && !dict_has_type(obj.body, b"/Pages") {
                page_ids.push(id);
                if page_ids.len() >= MAX_PDF_PAGES {
                    break;
                }
            }
        }
    }

    let mut pages: Vec<DocPage> = Vec::new();
    let mut outline: Vec<OutlineItem> = Vec::new();

    if !page_ids.is_empty() {
        for (idx, &pid) in page_ids.iter().enumerate() {
            let mut combined_stream: Vec<u8> = Vec::new();
            if let Some(page_obj) = objects.get(&pid) {
                if let Some(cpos) = find_dict_key_value_pos(page_obj.body, b"/Contents") {
                    for stream_id in parse_ref_array(page_obj.body, cpos) {
                        if let Some(stream_obj) = objects.get(&stream_id) {
                            let decoded = decode_pdf_stream(stream_obj);
                            if !decoded.is_empty() {
                                combined_stream.extend_from_slice(&decoded);
                                combined_stream.push(b'\n');
                            }
                        }
                    }
                }
            }
            let (blocks, page_headings) =
                build_pdf_page_blocks(idx, &combined_stream, outline.len());
            for h in page_headings {
                outline.push(h);
            }
            pages.push(DocPage {
                page_num: idx + 1,
                blocks,
            });
        }
    } else {
        // Fallback for header-only or stream-only PDF fragments: scan any stream with BT..ET.
        let mut page_idx = 0usize;
        for obj in objects.values() {
            if obj.stream.is_some() {
                let decoded = decode_pdf_stream(obj);
                if find_bytes(&decoded, b"BT").is_some() {
                    let (blocks, page_headings) =
                        build_pdf_page_blocks(page_idx, &decoded, outline.len());
                    for h in page_headings {
                        outline.push(h);
                    }
                    pages.push(DocPage {
                        page_num: page_idx + 1,
                        blocks,
                    });
                    page_idx += 1;
                    if page_idx >= MAX_PDF_PAGES {
                        break;
                    }
                }
            }
        }
    }

    if pages.is_empty() {
        pages.push(DocPage {
            page_num: 1,
            blocks: vec![DocBlock::new(
                BlockKind::Paragraph,
                "PDF header detected, but no readable text pages were found.",
            )],
        });
    }

    if outline.is_empty() {
        for (i, p) in pages.iter().enumerate() {
            let label = p
                .blocks
                .iter()
                .find(|b| !b.text.trim().is_empty())
                .map(|b| format!("Page {}: {}", i + 1, truncate_title(&b.text, 22)))
                .unwrap_or_else(|| format!("Page {}", i + 1));
            outline.push(OutlineItem {
                title: label,
                level: 1,
                page_index: i,
                block_index: 0,
            });
        }
    }

    let title = if !meta_title.is_empty() {
        meta_title
    } else {
        strip_extension(name)
    };

    Document {
        meta: DocMeta {
            title,
            author: meta_author,
            format: DocFormat::Pdf,
            source_path: source_path.to_string(),
            byte_size: data.len(),
            pdf_version,
        },
        pages,
        outline,
    }
}

fn build_pdf_page_blocks(
    page_index: usize,
    stream: &[u8],
    outline_base: usize,
) -> (Vec<DocBlock>, Vec<OutlineItem>) {
    let lines = extract_lines_from_content_stream(stream);
    let mut blocks: Vec<DocBlock> = Vec::new();
    let mut headings: Vec<OutlineItem> = Vec::new();

    if lines.is_empty() {
        blocks.push(DocBlock::new(
            BlockKind::Paragraph,
            format!(
                "[Page {}: No extractable text operators in content stream]",
                page_index + 1
            ),
        ));
        return (blocks, headings);
    }

    for line in lines {
        if line.gap_before && !blocks.is_empty() {
            blocks.push(DocBlock::new(BlockKind::Blank, ""));
        }
        let (kind, level) = if line.font_size10 >= 170 {
            (BlockKind::Heading1, Some(1u8))
        } else if line.font_size10 >= 140 {
            (BlockKind::Heading2, Some(2u8))
        } else if let Some(rest) = line
            .text
            .strip_prefix("- ")
            .or_else(|| line.text.strip_prefix("* "))
            .or_else(|| line.text.strip_prefix("\u{2022} "))
        {
            blocks.push(DocBlock::new(BlockKind::Bullet, rest.trim()));
            continue;
        } else {
            (BlockKind::Paragraph, None)
        };

        let block_index = blocks.len();
        let mut blk = DocBlock::new(kind, line.text);
        if let Some(lvl) = level {
            if headings.len() < 8 {
                let idx = outline_base + headings.len();
                headings.push(OutlineItem {
                    title: truncate_title(&blk.text, 34),
                    level: lvl,
                    page_index,
                    block_index,
                });
                blk.outline_idx = Some(idx);
            }
        }
        blocks.push(blk);
    }

    (blocks, headings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::compress_to_vec_zlib;

    fn build_sample_pdf(compress: bool) -> Vec<u8> {
        let p1_stream = b"BT /F1 20 Tf 72 720 Td (Quarterly Report) Tj /F1 12 Tf 0 -24 Td (Revenue grew strongly.) Tj T* [(Doc) -180 (View) -180 (Ready)] TJ ET";
        let p2_stream = b"BT /F1 16 Tf 72 720 Td (Appendix Notes) Tj /F1 12 Tf 0 -20 Td (- Verified FlateDecode) Tj ET";

        let (s1_bytes, s1_filter) = if compress {
            (compress_to_vec_zlib(p1_stream, 6), "/Filter /FlateDecode ")
        } else {
            (p1_stream.to_vec(), "")
        };
        let (s2_bytes, s2_filter) = if compress {
            (compress_to_vec_zlib(p2_stream, 6), "/Filter /FlateDecode ")
        } else {
            (p2_stream.to_vec(), "")
        };

        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n");
        out.extend_from_slice(b"1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n");
        out.extend_from_slice(b"2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >> endobj\n");
        out.extend_from_slice(b"3 0 obj << /Type /Page /Parent 2 0 R /Contents 5 0 R >> endobj\n");
        out.extend_from_slice(b"4 0 obj << /Type /Page /Parent 2 0 R /Contents 6 0 R >> endobj\n");

        out.extend_from_slice(
            format!("5 0 obj << {}/Length {} >>\nstream\n", s1_filter, s1_bytes.len()).as_bytes(),
        );
        out.extend_from_slice(&s1_bytes);
        out.extend_from_slice(b"\nendstream\nendobj\n");

        out.extend_from_slice(
            format!("6 0 obj << {}/Length {} >>\nstream\n", s2_filter, s2_bytes.len()).as_bytes(),
        );
        out.extend_from_slice(&s2_bytes);
        out.extend_from_slice(b"\nendstream\nendobj\n");

        out.extend_from_slice(
            b"7 0 obj << /Title (Annual Summary \\(2026\\)) /Author (Ada Lovelace) >> endobj\n",
        );
        out.extend_from_slice(b"trailer << /Root 1 0 R /Info 7 0 R >>\n%%EOF\n");
        out
    }

    #[test]
    fn parses_uncompressed_pdf_with_metadata_and_operators() {
        let raw = build_sample_pdf(false);
        assert!(is_pdf_bytes(&raw));
        let doc = parse_document("report.pdf", "/home/report.pdf", &raw);
        assert_eq!(doc.meta.format, DocFormat::Pdf);
        assert_eq!(doc.meta.title, "Annual Summary (2026)");
        assert_eq!(doc.meta.author, "Ada Lovelace");
        assert_eq!(doc.meta.pdf_version.as_deref(), Some("1.4"));
        assert_eq!(doc.pages.len(), 2);
        assert!(doc.pages[0]
            .blocks
            .iter()
            .any(|b| b.kind == BlockKind::Heading1 && b.text == "Quarterly Report"));
        assert!(doc.pages[0]
            .blocks
            .iter()
            .any(|b| b.text.contains("Doc View Ready")));
        assert!(doc.pages[1]
            .blocks
            .iter()
            .any(|b| b.kind == BlockKind::Bullet && b.text == "Verified FlateDecode"));
        assert_eq!(doc.outline.len(), 2);
    }

    #[test]
    fn parses_flate_compressed_pdf_streams() {
        let raw = build_sample_pdf(true);
        let doc = parse_document("compressed.pdf", "/home/compressed.pdf", &raw);
        assert_eq!(doc.meta.format, DocFormat::Pdf);
        assert_eq!(doc.pages.len(), 2);
        assert!(doc.pages[0]
            .blocks
            .iter()
            .any(|b| b.text.contains("Revenue grew strongly.")));
        assert!(doc.pages[1]
            .blocks
            .iter()
            .any(|b| b.text.contains("Appendix Notes")));
    }

    #[test]
    fn malformed_pdf_never_panics() {
        let cases: &[&[u8]] = &[
            b"%PDF-1.7\n",
            b"%PDF-1.4\n1 0 obj << /Filter /FlateDecode /Length 99999 >>\nstream\n\xFF\x00bad",
            b"%PDF-1.5\n1 0 obj << /Type /Pages /Kids [1 0 R] >> endobj\ntrailer << /Root 1 0 R >>",
            b"",
        ];
        for raw in cases {
            let doc = parse_document("broken.pdf", "/home/broken.pdf", raw);
            assert!(doc.page_count() >= 1);
            assert!(!doc.outline.is_empty());
        }
    }

    #[test]
    fn builtin_welcome_guide_has_three_pages_and_rich_outline() {
        let doc = builtin_welcome_document();
        assert_eq!(doc.meta.format, DocFormat::Markdown);
        assert_eq!(doc.pages.len(), 3);
        assert!(doc.outline.len() >= 6);
        assert!(doc.outline.iter().any(|o| o.page_index == 0));
        assert!(doc.outline.iter().any(|o| o.page_index == 1));
        assert!(doc.outline.iter().any(|o| o.page_index == 2));
    }

    #[test]
    fn markdown_and_plain_text_auto_paginate_and_parse_blocks() {
        let mut md = String::from("# Guide Root\n\n---\n\n```rust\nlet x = 42;\n```\n\n");
        for i in 0..45 {
            md.push_str(&format!("- Bullet line number {} with sample content\n", i));
        }
        md.push_str("\n## Second Section\n\n### Detail Subheading\n\nFinal paragraph.\n");
        let doc = parse_document("notes.md", "/home/notes.md", md.as_bytes());
        assert_eq!(doc.meta.format, DocFormat::Markdown);
        assert!(doc.pages.len() >= 2);
        assert!(doc.outline.len() >= 3);
        assert!(doc.pages[0].blocks.iter().any(|b| b.kind == BlockKind::Rule));
        assert!(doc.pages[0].blocks.iter().any(|b| b.kind == BlockKind::CodeLine));

        let txt = "First page line 1\nFirst page line 2\x0cSecond page line 1\n";
        let tdoc = parse_document("readme.txt", "/home/readme.txt", txt.as_bytes());
        assert_eq!(tdoc.meta.format, DocFormat::PlainText);
        assert_eq!(tdoc.pages.len(), 2);
        assert_eq!(tdoc.outline.len(), 2);
    }
}
