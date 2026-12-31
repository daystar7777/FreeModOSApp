//! Core WikiNote personal knowledge base engine.
//! Pure `no_std + alloc`, zero floating-point arithmetic.
//! Compiles on both host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::Rect;

use crate::layout::{QuickInsert, ViewMode};

pub const MAX_UNDO: usize = 48;
pub const MAX_HISTORY: usize = 64;
pub const MAX_NOTE_BYTES: usize = 64 * 1024;

// 64-step sin lookup table scaled by 1000 (angle = idx * 2pi / 64).
const SIN64: [i32; 64] = [
    0, 98, 195, 290, 383, 471, 556, 634, 707, 773, 831, 882, 924, 957, 981, 995, 1000, 995, 981,
    957, 924, 882, 831, 773, 707, 634, 556, 471, 383, 290, 195, 98, 0, -98, -195, -290, -383, -471,
    -556, -634, -707, -773, -831, -882, -924, -957, -981, -995, -1000, -995, -981, -957, -924,
    -882, -831, -773, -707, -634, -556, -471, -383, -290, -195, -98,
];

fn sin_milli(idx64: usize) -> i32 {
    SIN64[idx64 & 63]
}

fn cos_milli(idx64: usize) -> i32 {
    SIN64[(idx64 + 16) & 63]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Editor,
    Search,
    Title,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub slug: String,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    pub dirty: bool,
}

impl Note {
    #[cfg(test)]
    pub fn new(title: &str, body: &str, pinned: bool) -> Self {
        let slug = slugify_title(title);
        Self {
            slug,
            title: String::from(title.trim()),
            body: String::from(body),
            pinned,
            dirty: false,
        }
    }

    pub fn filename(&self) -> String {
        format!("{}.md", self.slug)
    }

    pub fn word_count(&self) -> usize {
        self.body.split_whitespace().count()
    }

    pub fn line_count(&self) -> usize {
        self.body.bytes().filter(|&b| b == b'\n').count() + 1
    }

    pub fn task_counts(&self) -> (usize, usize) {
        let mut done = 0usize;
        let mut total = 0usize;
        let mut in_code = false;
        for line in self.body.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") {
                in_code = !in_code;
                continue;
            }
            if in_code {
                continue;
            }
            if trimmed.starts_with("- [x] ") || trimmed.starts_with("- [X] ") {
                done += 1;
                total += 1;
            } else if trimmed.starts_with("- [ ] ") {
                total += 1;
            }
        }
        (done, total)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLink {
    pub target: String,
    pub display: String,
    pub norm_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingLink {
    pub target: String,
    pub display: String,
    pub resolved_idx: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklinkRef {
    pub source_idx: usize,
    pub source_title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineItem {
    pub level: u8,
    pub text: String,
    pub line_idx: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagCount {
    pub tag: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading { level: u8, text: String, line_idx: usize },
    TaskItem { checked: bool, text: String, line_idx: usize },
    BulletItem { text: String, line_idx: usize },
    NumberedItem { prefix: String, text: String, line_idx: usize },
    BlockQuote { text: String, line_idx: usize },
    CodeLine { text: String, line_idx: usize },
    Rule { line_idx: usize },
    Paragraph { text: String, line_idx: usize },
    Blank,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineSpan {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
    WikiLink { target: String, display: String },
    Tag(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphNode {
    pub label: String,
    pub note_idx: Option<usize>, // None for unresolved stub
    pub cx: i32,
    pub cy: i32,
    pub radius: i32,
    pub degree: usize,
    pub is_active: bool,
    pub is_neighbor: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphEdge {
    pub from: usize,
    pub to: usize,
    pub touches_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphStats {
    pub total_notes: usize,
    pub total_links: usize,
    pub unique_tags: usize,
    pub orphan_count: usize,
    pub unresolved_count: usize,
    pub top_hub_title: String,
    pub top_hub_degree: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualEditorRow {
    pub line_idx: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub is_continuation: bool,
}

#[derive(Debug, Clone)]
struct UndoEntry {
    slug: String,
    body: String,
    cursor: usize,
}

// ============================================================================
// Pure String, Slug, Link, Tag & Markdown Parsers
// ============================================================================

/// Normalize a link target or title into a canonical case-insensitive key.
pub fn normalize_link_key(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = true;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if ch == '-' || ch == '_' || ch.is_whitespace() {
            if !prev_sep {
                out.push('-');
                prev_sep = true;
            }
        } else if !ch.is_ascii() {
            out.push(ch);
            prev_sep = false;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Safe lowercase ASCII filename stem (no slashes, no `..`, non-empty).
pub fn slugify_title(title: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = true;
    for ch in title.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == ' ' || ch == '-' || ch == '_') && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        String::from("untitled")
    } else {
        out
    }
}

/// Convert a `.md` filename into a readable default note title.
pub fn title_from_filename(filename: &str) -> String {
    let stem = filename
        .strip_suffix(".md")
        .or_else(|| filename.strip_suffix(".MD"))
        .unwrap_or(filename);
    let mut out = String::new();
    let mut cap_next = true;
    for ch in stem.chars() {
        if ch == '-' || ch == '_' {
            out.push(' ');
            cap_next = true;
        } else if cap_next && ch.is_ascii_lowercase() {
            out.push(ch.to_ascii_uppercase());
            cap_next = false;
        } else {
            out.push(ch);
            cap_next = false;
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        String::from("Untitled")
    } else {
        String::from(trimmed)
    }
}

/// Extract title from first `# Heading` if present, otherwise fallback to filename title.
pub fn infer_note_title(filename: &str, body: &str) -> String {
    for line in body.lines().take(6) {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("# ") {
            let clean = rest.trim();
            if !clean.is_empty() {
                return String::from(clean);
            }
        }
    }
    title_from_filename(filename)
}

/// Clamp `idx` to a valid UTF-8 character boundary `<= s.len()`.
pub fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Extract unique `[[Target]]` and `[[Target|Alias]]` wikilinks, ignoring code fences & inline code.
pub fn extract_wikilinks(body: &str) -> Vec<WikiLink> {
    let mut out: Vec<WikiLink> = Vec::new();
    let mut in_fence = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let bytes = line.as_bytes();
        let mut i = 0usize;
        let mut in_code = false;
        while i < bytes.len() {
            if bytes[i] == b'`' {
                in_code = !in_code;
                i += 1;
                continue;
            }
            if !in_code && i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
                if let Some(rel_end) = line[i + 2..].find("]]") {
                    let inner = &line[i + 2..i + 2 + rel_end];
                    if !inner.contains('[') && !inner.contains(']') && !inner.trim().is_empty() {
                        let (target_raw, display_raw) = match inner.split_once('|') {
                            Some((t, a)) => (t.trim(), a.trim()),
                            None => (inner.trim(), inner.trim()),
                        };
                        let norm = normalize_link_key(target_raw);
                        if !norm.is_empty() && !out.iter().any(|w| w.norm_key == norm) {
                            out.push(WikiLink {
                                target: String::from(target_raw),
                                display: if display_raw.is_empty() {
                                    String::from(target_raw)
                                } else {
                                    String::from(display_raw)
                                },
                                norm_key: norm,
                            });
                        }
                    }
                    i = i + 2 + rel_end + 2;
                    continue;
                }
            }
            i += 1;
        }
    }
    out
}

/// Extract unique lowercase `#tags`, skipping Markdown headings, fenced code, and inline code.
pub fn extract_tags(body: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let mut in_fence = false;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let bytes = line.as_bytes();
        let mut i = 0usize;
        let mut in_code = false;
        while i < bytes.len() {
            if bytes[i] == b'`' {
                in_code = !in_code;
                i += 1;
                continue;
            }
            if !in_code && bytes[i] == b'#' {
                let valid_before = i == 0
                    || matches!(bytes[i - 1], b' ' | b'\t' | b'(' | b'[' | b',' | b';');
                if valid_before && i + 1 < bytes.len() && bytes[i + 1].is_ascii_alphabetic() {
                    let start = i + 1;
                    let mut end = start;
                    while end < bytes.len()
                        && (bytes[end].is_ascii_alphanumeric()
                            || bytes[end] == b'-'
                            || bytes[end] == b'_')
                    {
                        end += 1;
                    }
                    if end > start && end - start <= 24 {
                        let tag = line[start..end].to_ascii_lowercase();
                        if !tags.iter().any(|t| t == &tag) {
                            tags.push(tag);
                        }
                    }
                    i = end;
                    continue;
                }
            }
            i += 1;
        }
    }
    tags.sort();
    tags
}

/// Extract H1/H2/H3 outline headings (ignoring fenced code blocks).
pub fn extract_outline(body: &str) -> Vec<OutlineItem> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for (line_idx, line) in body.lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(rest) = t.strip_prefix("### ") {
            out.push(OutlineItem {
                level: 3,
                text: String::from(rest.trim()),
                line_idx,
            });
        } else if let Some(rest) = t.strip_prefix("## ") {
            out.push(OutlineItem {
                level: 2,
                text: String::from(rest.trim()),
                line_idx,
            });
        } else if let Some(rest) = t.strip_prefix("# ") {
            out.push(OutlineItem {
                level: 1,
                text: String::from(rest.trim()),
                line_idx,
            });
        }
    }
    out
}

/// Parse Markdown document into renderable block elements.
pub fn parse_markdown_blocks(body: &str) -> Vec<MdBlock> {
    let mut blocks = Vec::new();
    let mut in_fence = false;
    for (line_idx, line) in body.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            blocks.push(MdBlock::CodeLine {
                text: String::from(line),
                line_idx,
            });
            continue;
        }
        if trimmed.is_empty() {
            blocks.push(MdBlock::Blank);
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            blocks.push(MdBlock::Rule { line_idx });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            blocks.push(MdBlock::Heading {
                level: 3,
                text: String::from(rest.trim()),
                line_idx,
            });
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            blocks.push(MdBlock::Heading {
                level: 2,
                text: String::from(rest.trim()),
                line_idx,
            });
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            blocks.push(MdBlock::Heading {
                level: 1,
                text: String::from(rest.trim()),
                line_idx,
            });
        } else if let Some(rest) = trimmed.strip_prefix("- [x] ").or_else(|| trimmed.strip_prefix("- [X] ")) {
            blocks.push(MdBlock::TaskItem {
                checked: true,
                text: String::from(rest),
                line_idx,
            });
        } else if let Some(rest) = trimmed.strip_prefix("- [ ] ") {
            blocks.push(MdBlock::TaskItem {
                checked: false,
                text: String::from(rest),
                line_idx,
            });
        } else if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            blocks.push(MdBlock::BulletItem {
                text: String::from(rest),
                line_idx,
            });
        } else if let Some(rest) = trimmed.strip_prefix("> ") {
            blocks.push(MdBlock::BlockQuote {
                text: String::from(rest),
                line_idx,
            });
        } else if let Some((prefix, rest)) = parse_numbered_prefix(trimmed) {
            blocks.push(MdBlock::NumberedItem {
                prefix,
                text: String::from(rest),
                line_idx,
            });
        } else {
            blocks.push(MdBlock::Paragraph {
                text: String::from(trimmed),
                line_idx,
            });
        }
    }
    blocks
}

fn parse_numbered_prefix(s: &str) -> Option<(String, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() && i < 3 {
        i += 1;
    }
    if i > 0 && i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1] == b' ' {
        Some((String::from(&s[..=i]), &s[i + 2..]))
    } else {
        None
    }
}

/// Parse inline Markdown spans: `[[wikilinks]]`, `#tags`, `**bold**`, `*italic*`, and `` `code` ``.
pub fn parse_inline_spans(text: &str) -> Vec<InlineSpan> {
    let mut spans: Vec<InlineSpan> = Vec::new();
    let mut plain = String::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;

    let flush_plain = |plain: &mut String, spans: &mut Vec<InlineSpan>| {
        if !plain.is_empty() {
            spans.push(InlineSpan::Text(core::mem::take(plain)));
        }
    };

    while i < bytes.len() {
        // [[Target]] or [[Target|Alias]]
        if i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            if let Some(rel_end) = text[i + 2..].find("]]") {
                let inner = &text[i + 2..i + 2 + rel_end];
                if !inner.is_empty() && !inner.contains('[') {
                    flush_plain(&mut plain, &mut spans);
                    let (target, display) = match inner.split_once('|') {
                        Some((t, a)) => (t.trim(), if a.trim().is_empty() { t.trim() } else { a.trim() }),
                        None => (inner.trim(), inner.trim()),
                    };
                    spans.push(InlineSpan::WikiLink {
                        target: String::from(target),
                        display: String::from(display),
                    });
                    i = i + 2 + rel_end + 2;
                    continue;
                }
            }
        }

        // `inline code`
        if bytes[i] == b'`' {
            if let Some(rel_end) = text[i + 1..].find('`') {
                if rel_end > 0 {
                    flush_plain(&mut plain, &mut spans);
                    spans.push(InlineSpan::Code(String::from(&text[i + 1..i + 1 + rel_end])));
                    i = i + 1 + rel_end + 1;
                    continue;
                }
            }
        }

        // **bold**
        if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'*' {
            if let Some(rel_end) = text[i + 2..].find("**") {
                if rel_end > 0 {
                    flush_plain(&mut plain, &mut spans);
                    spans.push(InlineSpan::Bold(String::from(&text[i + 2..i + 2 + rel_end])));
                    i = i + 2 + rel_end + 2;
                    continue;
                }
            }
        }

        // *italic*
        if bytes[i] == b'*' && (i + 1 >= bytes.len() || bytes[i + 1] != b'*') {
            if let Some(rel_end) = text[i + 1..].find('*') {
                if rel_end > 0 {
                    flush_plain(&mut plain, &mut spans);
                    spans.push(InlineSpan::Italic(String::from(&text[i + 1..i + 1 + rel_end])));
                    i = i + 1 + rel_end + 1;
                    continue;
                }
            }
        }

        // #tag
        if bytes[i] == b'#' {
            let valid_before =
                i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b'(' | b'[' | b',' | b';');
            if valid_before && i + 1 < bytes.len() && bytes[i + 1].is_ascii_alphabetic() {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-' || bytes[end] == b'_')
                {
                    end += 1;
                }
                if end > start && end - start <= 24 {
                    flush_plain(&mut plain, &mut spans);
                    spans.push(InlineSpan::Tag(text[start..end].to_ascii_lowercase()));
                    i = end;
                    continue;
                }
            }
        }

        // Regular UTF-8 char
        let ch = text[i..].chars().next().unwrap_or(' ');
        plain.push(ch);
        i += ch.len_utf8();
    }

    flush_plain(&mut plain, &mut spans);
    spans
}

/// Soft-wrap Markdown body lines into visual rows fitting `max_width_px`.
pub fn wrap_editor_lines<F>(body: &str, max_width_px: i32, measure: F) -> Vec<VisualEditorRow>
where
    F: Fn(&str) -> i32,
{
    let limit = max_width_px.max(32);
    let mut rows = Vec::new();
    let bytes = body.as_bytes();
    let mut line_idx = 0usize;
    let mut line_start = 0usize;

    loop {
        let mut line_end = line_start;
        while line_end < bytes.len() && bytes[line_end] != b'\n' {
            line_end += 1;
        }
        let line_slice = &body[line_start..line_end];
        if line_slice.is_empty() {
            rows.push(VisualEditorRow {
                line_idx,
                byte_start: line_start,
                byte_end: line_start,
                is_continuation: false,
            });
        } else {
            let mut seg_start = 0usize;
            let mut first = true;
            while seg_start < line_slice.len() {
                let rest = &line_slice[seg_start..];
                if measure(rest) <= limit {
                    rows.push(VisualEditorRow {
                        line_idx,
                        byte_start: line_start + seg_start,
                        byte_end: line_start + line_slice.len(),
                        is_continuation: !first,
                    });
                    break;
                }
                // Find widest prefix fitting within limit (prefer breaking at space).
                let mut last_fit = 0usize;
                let mut last_space = 0usize;
                for (off, ch) in rest.char_indices() {
                    let next = off + ch.len_utf8();
                    if measure(&rest[..next]) > limit {
                        break;
                    }
                    last_fit = next;
                    if ch == ' ' {
                        last_space = next;
                    }
                }
                let cut = if last_space > 0 && last_space * 2 >= last_fit {
                    last_space
                } else if last_fit > 0 {
                    last_fit
                } else {
                    rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1)
                };
                rows.push(VisualEditorRow {
                    line_idx,
                    byte_start: line_start + seg_start,
                    byte_end: line_start + seg_start + cut,
                    is_continuation: !first,
                });
                seg_start += cut;
                first = false;
            }
        }

        if line_end >= bytes.len() {
            break;
        }
        line_start = line_end + 1;
        line_idx += 1;
    }

    if rows.is_empty() {
        rows.push(VisualEditorRow {
            line_idx: 0,
            byte_start: 0,
            byte_end: 0,
            is_continuation: false,
        });
    }
    rows
}

// ============================================================================
// Vault Engine
// ============================================================================

pub struct VaultEngine {
    pub notes: Vec<Note>,
    pub active_idx: usize,
    pub view_mode: ViewMode,
    pub focus: FocusArea,
    pub cursor: usize,
    pub editor_scroll: usize,
    pub preview_scroll: i32,
    pub note_list_scroll: usize,
    pub search_query: String,
    pub active_tag: Option<String>,
    pub title_draft: String,
    pub history: Vec<String>, // note slugs
    pub history_pos: usize,
    pub delete_armed: bool,
    pub status_msg: String,
    pub status_ok: bool,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,
}

impl VaultEngine {
    #[cfg(test)]
    pub fn new_starter() -> Self {
        let notes = starter_notes();
        Self::from_notes(notes, Some("welcome"))
    }

    pub fn from_notes(mut notes: Vec<Note>, preferred_slug: Option<&str>) -> Self {
        if notes.is_empty() {
            notes = starter_notes();
        }
        let active_idx = preferred_slug
            .and_then(|s| notes.iter().position(|n| n.slug == s))
            .unwrap_or(0);
        let title_draft = notes[active_idx].title.clone();
        let active_slug = notes[active_idx].slug.clone();
        let cursor = notes[active_idx]
            .body
            .find('\n')
            .unwrap_or(notes[active_idx].body.len());
        let count = notes.len();
        let mut sem_log = SemanticLogger::new("wikinote");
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
            "wikinote",
            &format!("Vault ready ({count} notes)"),
        );
        Self {
            notes,
            active_idx,
            view_mode: ViewMode::Split,
            focus: FocusArea::Editor,
            cursor,
            editor_scroll: 0,
            preview_scroll: 0,
            note_list_scroll: 0,
            search_query: String::new(),
            active_tag: None,
            title_draft,
            history: vec![active_slug],
            history_pos: 0,
            delete_armed: false,
            status_msg: format!("Vault ready — {count} linked notes in /home/.appdata/wikinote"),
            status_ok: true,
            sem_log,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn active_note(&self) -> &Note {
        &self.notes[self.active_idx.min(self.notes.len().saturating_sub(1))]
    }

    pub fn active_note_mut(&mut self) -> &mut Note {
        let idx = self.active_idx.min(self.notes.len().saturating_sub(1));
        self.active_idx = idx;
        &mut self.notes[idx]
    }

    pub fn set_status(&mut self, msg: impl Into<String>, ok: bool) {
        self.status_msg = msg.into();
        self.status_ok = ok;
    }

    pub fn can_go_back(&self) -> bool {
        self.history_pos > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.history_pos + 1 < self.history.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn set_view_mode(&mut self, mode: ViewMode) {
        self.view_mode = mode;
        self.delete_armed = false;
        if matches!(mode, ViewMode::Split | ViewMode::Edit) {
            self.focus = FocusArea::Editor;
        } else if self.focus == FocusArea::Editor {
            self.focus = FocusArea::None;
        }
        self.set_status(format!("View switched to {}", mode.label()), true);
    }

    /// Select note by index, optionally recording in back/forward history.
    pub fn select_note(&mut self, idx: usize, record_history: bool) {
        if idx >= self.notes.len() {
            return;
        }
        self.active_idx = idx;
        self.cursor = self.notes[idx]
            .body
            .find('\n')
            .unwrap_or(self.notes[idx].body.len());
        self.editor_scroll = 0;
        self.preview_scroll = 0;
        self.title_draft = self.notes[idx].title.clone();
        self.delete_armed = false;
        let slug = self.notes[idx].slug.clone();
        if record_history {
            if self.history.get(self.history_pos).map(String::as_str) != Some(slug.as_str()) {
                self.history.truncate(self.history_pos + 1);
                self.history.push(slug);
                if self.history.len() > MAX_HISTORY {
                    self.history.remove(0);
                }
                self.history_pos = self.history.len().saturating_sub(1);
            }
        }
        let title = self.notes[idx].title.clone();
        self.set_status(format!("Opened {title}"), true);
        self.ensure_active_in_sidebar_scroll(crate::layout::SIDEBAR_VISIBLE_NOTES);
    }

    pub fn ensure_active_in_sidebar_scroll(&mut self, visible_rows: usize) {
        let filtered = self.filtered_note_indices();
        let vis = visible_rows.max(1);
        if let Some(pos) = filtered.iter().position(|&i| i == self.active_idx) {
            if pos < self.note_list_scroll {
                self.note_list_scroll = pos;
            } else if pos >= self.note_list_scroll + vis {
                self.note_list_scroll = pos + 1 - vis;
            }
        }
        let max_scroll = filtered.len().saturating_sub(vis);
        if self.note_list_scroll > max_scroll {
            self.note_list_scroll = max_scroll;
        }
    }

    /// Select previous (`delta < 0`) or next (`delta > 0`) note in the current filtered list.
    pub fn select_filtered_delta(&mut self, delta: i32) -> bool {
        let filtered = self.filtered_note_indices();
        if filtered.is_empty() {
            return false;
        }
        let cur_pos = filtered
            .iter()
            .position(|&i| i == self.active_idx)
            .unwrap_or(0);
        let next_pos = if delta < 0 {
            if cur_pos == 0 {
                filtered.len() - 1
            } else {
                cur_pos - 1
            }
        } else {
            (cur_pos + 1) % filtered.len()
        };
        let target_idx = filtered[next_pos];
        if target_idx == self.active_idx && filtered.len() == 1 {
            return false;
        }
        self.select_note(target_idx, true);
        true
    }

    pub fn nav_back(&mut self) -> bool {
        if !self.can_go_back() {
            return false;
        }
        while self.history_pos > 0 {
            self.history_pos -= 1;
            let slug = self.history[self.history_pos].clone();
            if let Some(idx) = self.notes.iter().position(|n| n.slug == slug) {
                self.select_note(idx, false);
                self.set_status(format!("Back -> {}", self.notes[idx].title), true);
                return true;
            }
        }
        false
    }

    pub fn nav_forward(&mut self) -> bool {
        if !self.can_go_forward() {
            return false;
        }
        while self.history_pos + 1 < self.history.len() {
            self.history_pos += 1;
            let slug = self.history[self.history_pos].clone();
            if let Some(idx) = self.notes.iter().position(|n| n.slug == slug) {
                self.select_note(idx, false);
                self.set_status(format!("Forward -> {}", self.notes[idx].title), true);
                return true;
            }
        }
        false
    }

    /// Resolve a `[[wikilink]]` target to a note index by normalized title or slug.
    pub fn resolve_link_target(&self, target: &str) -> Option<usize> {
        let key = normalize_link_key(target);
        if key.is_empty() {
            return None;
        }
        self.notes.iter().position(|n| {
            normalize_link_key(&n.title) == key || normalize_link_key(&n.slug) == key
        })
    }

    /// Navigate to a `[[wikilink]]`, automatically creating a new note if it doesn't exist yet!
    /// Returns `Some(created_note_index)` if a brand-new note was created.
    pub fn open_or_create_wikilink(&mut self, target: &str) -> Option<usize> {
        let clean = target.trim();
        if clean.is_empty() {
            return None;
        }
        if let Some(idx) = self.resolve_link_target(clean) {
            self.select_note(idx, true);
            let title = self.notes[idx].title.clone();
            self.set_status(format!("Followed [[{title}]]"), true);
            return None;
        }
        let referrer = self.active_note().title.clone();
        let slug = self.unique_slug(&slugify_title(clean));
        let body = format!(
            "# {clean}\n\nCreated from [[{referrer}]].\n\n## Notes\n- [ ] Add details for {clean}\n\n#wiki\n"
        );
        let note = Note {
            slug,
            title: String::from(clean),
            body,
            pinned: false,
            dirty: true,
        };
        self.notes.push(note);
        let new_idx = self.notes.len() - 1;
        self.select_note(new_idx, true);
        if self.view_mode == ViewMode::Graph {
            self.view_mode = ViewMode::Split;
            self.focus = FocusArea::Editor;
        }
        self.set_status(format!("Created note from stub [[{clean}]]"), true);
        Some(new_idx)
    }

    /// Create a brand-new note with an explicit title (or numbered default if empty) and select it.
    pub fn create_note_titled(&mut self, custom_title: Option<&str>, custom_body: Option<&str>) -> usize {
        let clean_title = custom_title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().filter(|&c| c != '\n' && c != '\r').take(48).collect::<String>());
        let title = match clean_title {
            Some(t) => t,
            None => {
                let mut n = self.notes.len() + 1;
                loop {
                    let candidate = format!("Note {n}");
                    if self.resolve_link_target(&candidate).is_none() {
                        break candidate;
                    }
                    n += 1;
                }
            }
        };
        let active_title = self.active_note().title.clone();
        let slug = self.unique_slug(&slugify_title(&title));
        let body = match custom_body {
            Some(b) if !b.is_empty() => String::from(b),
            _ => format!(
                "# {title}\n\nLinked from [[{active_title}]].\n\n## Ideas\n- [ ] Capture key thoughts\n\n#wiki\n"
            ),
        };
        self.notes.push(Note {
            slug,
            title: title.clone(),
            body,
            pinned: false,
            dirty: true,
        });
        let idx = self.notes.len() - 1;
        self.search_query.clear();
        self.active_tag = None;
        self.select_note(idx, true);
        if self.view_mode == ViewMode::Graph || self.view_mode == ViewMode::Preview {
            self.view_mode = ViewMode::Split;
        }
        self.focus = FocusArea::Editor;
        self.set_status(format!("Created new note: {title}"), true);
        idx
    }

    /// Create a brand-new numbered note and select it for editing.
    pub fn create_new_note(&mut self) -> usize {
        self.create_note_titled(None, None)
    }

    /// Rename active note from `title_draft`. Returns `Some((old_slug, new_slug))` if slug changed.
    pub fn commit_title_rename(&mut self) -> Option<(String, String)> {
        let clean = self.title_draft.trim().to_string();
        if clean.is_empty() {
            self.title_draft = self.active_note().title.clone();
            return None;
        }
        let old_slug = self.active_note().slug.clone();
        let old_title = self.active_note().title.clone();
        if clean == old_title {
            return None;
        }
        let desired = slugify_title(&clean);
        let new_slug = if desired == old_slug {
            old_slug.clone()
        } else {
            self.unique_slug(&desired)
        };
        let note = self.active_note_mut();
        note.title = clean.clone();
        note.slug = new_slug.clone();
        note.dirty = true;
        // Update history entries pointing to old slug
        for h in &mut self.history {
            if h == &old_slug {
                *h = new_slug.clone();
            }
        }
        self.set_status(format!("Renamed to {clean}"), true);
        if old_slug != new_slug {
            Some((old_slug, new_slug))
        } else {
            None
        }
    }

    pub fn toggle_pin_active(&mut self) {
        let next = !self.active_note().pinned;
        self.set_pin_active(next);
    }

    pub fn set_pin_active(&mut self, pinned: bool) {
        let note = self.active_note_mut();
        note.pinned = pinned;
        let title = note.title.clone();
        self.set_status(
            if pinned {
                format!("Pinned {title}")
            } else {
                format!("Unpinned {title}")
            },
            true,
        );
    }

    /// Append text onto the end of the active note body with undo snapshot & size guard.
    pub fn append_active_body(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let need_nl = !self.active_note().body.is_empty()
            && !self.active_note().body.ends_with('\n');
        let extra = usize::from(need_nl) + text.len();
        if self.active_note().body.len().saturating_add(extra) > MAX_NOTE_BYTES {
            self.set_status("Note size limit (64 KiB) reached", false);
            return false;
        }
        self.push_undo();
        let note = self.active_note_mut();
        if need_nl {
            note.body.push('\n');
        }
        note.body.push_str(text);
        note.dirty = true;
        self.cursor = note.body.len();
        self.delete_armed = false;
        let words = self.active_note().word_count();
        self.set_status(format!("Appended text ({words}w)"), true);
        true
    }

    /// Toggle the Nth checklist task (`0`-based) in the active note.
    pub fn toggle_task_by_index(&mut self, task_idx: usize) -> bool {
        let mut seen = 0usize;
        let mut in_code = false;
        let mut target_line = None;
        for (line_idx, line) in self.active_note().body.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") {
                in_code = !in_code;
                continue;
            }
            if in_code {
                continue;
            }
            if trimmed.starts_with("- [ ] ")
                || trimmed.starts_with("- [x] ")
                || trimmed.starts_with("- [X] ")
            {
                if seen == task_idx {
                    target_line = Some(line_idx);
                    break;
                }
                seen += 1;
            }
        }
        match target_line {
            Some(line_idx) => self.toggle_checkbox_at_line(line_idx),
            None => false,
        }
    }

    /// Export active note as standalone Markdown.
    pub fn export_active_markdown(&self) -> String {
        let note = self.active_note();
        if note.body.trim_start().starts_with("# ") {
            note.body.clone()
        } else {
            format!("# {}\n\n{}", note.title, note.body)
        }
    }

    /// Export all notes in the vault as a single bundled Markdown document.
    pub fn export_vault_markdown(&self) -> String {
        let gs = self.graph_stats();
        let mut out = format!(
            "# WikiNote Vault Export\n\n> {} notes · {} wikilinks · {} tags\n\n",
            gs.total_notes, gs.total_links, gs.unique_tags
        );
        for (idx, note) in self.notes.iter().enumerate() {
            if idx > 0 {
                out.push_str("\n---\n\n");
            }
            if !note.body.trim_start().starts_with("# ") {
                out.push_str(&format!("# {}\n\n", note.title));
            }
            out.push_str(note.body.trim_end());
            out.push('\n');
        }
        out
    }

    /// Two-step safe delete: first call arms confirmation, second deletes and returns removed slug.
    pub fn request_delete_active(&mut self) -> Option<String> {
        if self.notes.len() <= 1 {
            self.delete_armed = false;
            self.set_status("Cannot delete the last remaining note", false);
            return None;
        }
        if !self.delete_armed {
            self.delete_armed = true;
            let title = self.active_note().title.clone();
            self.set_status(format!("Click Del again to delete '{title}'"), false);
            return None;
        }
        let removed = self.notes.remove(self.active_idx);
        self.delete_armed = false;
        let next_idx = self.active_idx.min(self.notes.len().saturating_sub(1));
        self.select_note(next_idx, true);
        self.set_status(format!("Deleted {}", removed.title), true);
        Some(removed.slug)
    }

    fn unique_slug(&self, base: &str) -> String {
        if !self.notes.iter().any(|n| n.slug == base) {
            return String::from(base);
        }
        let mut i = 2usize;
        loop {
            let candidate = format!("{base}-{i}");
            if !self.notes.iter().any(|n| n.slug == candidate) {
                return candidate;
            }
            i += 1;
        }
    }

    // ========================================================================
    // Filtering, Tags, Links & Graph Analytics
    // ========================================================================

    /// Filtered note indices sorted with pinned notes first, then alphabetical.
    pub fn filtered_note_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut list: Vec<usize> = (0..self.notes.len())
            .filter(|&i| {
                let n = &self.notes[i];
                if let Some(ref tag) = self.active_tag {
                    let tags = extract_tags(&n.body);
                    if !tags.iter().any(|t| t == tag) {
                        return false;
                    }
                }
                if !q.is_empty() {
                    let in_title = n.title.to_ascii_lowercase().contains(&q);
                    let in_body = n.body.to_ascii_lowercase().contains(&q);
                    let in_slug = n.slug.to_ascii_lowercase().contains(&q);
                    if !in_title && !in_body && !in_slug {
                        return false;
                    }
                }
                true
            })
            .collect();

        list.sort_by(|&a, &b| {
            self.notes[b]
                .pinned
                .cmp(&self.notes[a].pinned)
                .then_with(|| {
                    self.notes[a]
                        .title
                        .to_ascii_lowercase()
                        .cmp(&self.notes[b].title.to_ascii_lowercase())
                })
        });
        list
    }

    /// All tags across the entire vault, sorted by descending count then alphabetically.
    pub fn all_tags(&self) -> Vec<TagCount> {
        let mut counts: Vec<TagCount> = Vec::new();
        for note in &self.notes {
            for tag in extract_tags(&note.body) {
                if let Some(existing) = counts.iter_mut().find(|tc| tc.tag == tag) {
                    existing.count += 1;
                } else {
                    counts.push(TagCount { tag, count: 1 });
                }
            }
        }
        counts.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.tag.cmp(&b.tag)));
        counts
    }

    pub fn toggle_tag_filter(&mut self, tag: &str) {
        let lower = tag.to_ascii_lowercase();
        if self.active_tag.as_deref() == Some(lower.as_str()) {
            self.active_tag = None;
            self.set_status("Cleared tag filter", true);
        } else {
            self.active_tag = Some(lower.clone());
            self.note_list_scroll = 0;
            self.set_status(format!("Filtered by #{lower}"), true);
        }
    }

    /// Outgoing `[[wikilinks]]` from `note_idx` with resolution status.
    pub fn outgoing_links_for(&self, note_idx: usize) -> Vec<OutgoingLink> {
        let Some(note) = self.notes.get(note_idx) else {
            return Vec::new();
        };
        extract_wikilinks(&note.body)
            .into_iter()
            .map(|w| {
                let resolved_idx = self.resolve_link_target(&w.target);
                OutgoingLink {
                    target: w.target,
                    display: w.display,
                    resolved_idx,
                }
            })
            .collect()
    }

    /// Incoming backlinks pointing to `note_idx` from other notes in the vault.
    pub fn backlinks_for(&self, note_idx: usize) -> Vec<BacklinkRef> {
        let Some(target) = self.notes.get(note_idx) else {
            return Vec::new();
        };
        let key_title = normalize_link_key(&target.title);
        let key_slug = normalize_link_key(&target.slug);
        let mut refs = Vec::new();
        for (i, note) in self.notes.iter().enumerate() {
            if i == note_idx {
                continue;
            }
            let links = extract_wikilinks(&note.body);
            if links
                .iter()
                .any(|w| w.norm_key == key_title || w.norm_key == key_slug)
            {
                let snippet = first_link_snippet(&note.body, &key_title, &key_slug);
                refs.push(BacklinkRef {
                    source_idx: i,
                    source_title: note.title.clone(),
                    snippet,
                });
            }
        }
        refs
    }

    /// Total link count (outgoing + incoming) for sidebar badge display.
    pub fn link_degree(&self, note_idx: usize) -> usize {
        self.outgoing_links_for(note_idx).len() + self.backlinks_for(note_idx).len()
    }

    /// Vault-wide link graph statistics.
    pub fn graph_stats(&self) -> GraphStats {
        let total_notes = self.notes.len();
        let mut total_links = 0usize;
        let mut unresolved_keys: Vec<String> = Vec::new();
        let mut in_deg = vec![0usize; total_notes];
        let mut out_deg = vec![0usize; total_notes];

        for (i, note) in self.notes.iter().enumerate() {
            let links = extract_wikilinks(&note.body);
            out_deg[i] = links.len();
            total_links += links.len();
            for link in links {
                if let Some(dst) = self.resolve_link_target(&link.target) {
                    if dst != i {
                        in_deg[dst] += 1;
                    }
                } else if !unresolved_keys.contains(&link.norm_key) {
                    unresolved_keys.push(link.norm_key);
                }
            }
        }

        let mut orphan_count = 0usize;
        let mut top_idx = 0usize;
        let mut top_degree = 0usize;
        for i in 0..total_notes {
            let deg = in_deg[i] + out_deg[i];
            if deg == 0 {
                orphan_count += 1;
            }
            if deg > top_degree {
                top_degree = deg;
                top_idx = i;
            }
        }

        let top_hub_title = self
            .notes
            .get(top_idx)
            .map(|n| n.title.clone())
            .unwrap_or_else(|| String::from("None"));

        GraphStats {
            total_notes,
            total_links,
            unique_tags: self.all_tags().len(),
            orphan_count,
            unresolved_count: unresolved_keys.len(),
            top_hub_title,
            top_hub_degree: top_degree,
        }
    }

    /// Compute deterministic integer node & edge coordinates inside `canvas`.
    pub fn compute_graph_layout(&self, canvas: Rect) -> GraphData {
        let mut nodes: Vec<GraphNode> = Vec::new();
        let mut stub_keys: Vec<(String, String)> = Vec::new(); // (norm_key, label)

        // Collect all vault notes + up to 4 unresolved stub targets
        for (i, note) in self.notes.iter().enumerate() {
            let deg = self.link_degree(i);
            nodes.push(GraphNode {
                label: note.title.clone(),
                note_idx: Some(i),
                cx: 0,
                cy: 0,
                radius: 12 + (deg.min(6) as i32),
                degree: deg,
                is_active: i == self.active_idx,
                is_neighbor: false,
            });
            for link in extract_wikilinks(&note.body) {
                if self.resolve_link_target(&link.target).is_none()
                    && stub_keys.len() < 4
                    && !stub_keys.iter().any(|(k, _)| k == &link.norm_key)
                {
                    stub_keys.push((link.norm_key, link.target));
                }
            }
        }

        for (_, label) in &stub_keys {
            nodes.push(GraphNode {
                label: label.clone(),
                note_idx: None,
                cx: 0,
                cy: 0,
                radius: 10,
                degree: 1,
                is_active: false,
                is_neighbor: false,
            });
        }

        // Build directed edges
        let mut edges: Vec<GraphEdge> = Vec::new();
        for (i, note) in self.notes.iter().enumerate() {
            for link in extract_wikilinks(&note.body) {
                let dst_opt = if let Some(dst_note) = self.resolve_link_target(&link.target) {
                    Some(dst_note)
                } else {
                    stub_keys
                        .iter()
                        .position(|(k, _)| k == &link.norm_key)
                        .map(|sidx| self.notes.len() + sidx)
                };
                if let Some(dst) = dst_opt {
                    if dst != i && !edges.iter().any(|e| e.from == i && e.to == dst) {
                        let touches = i == self.active_idx || dst == self.active_idx;
                        if i == self.active_idx && dst < nodes.len() {
                            nodes[dst].is_neighbor = true;
                        }
                        if dst == self.active_idx && i < nodes.len() {
                            nodes[i].is_neighbor = true;
                        }
                        edges.push(GraphEdge {
                            from: i,
                            to: dst,
                            touches_active: touches,
                        });
                    }
                }
            }
        }

        // Deterministic layout: top hub at center, remaining nodes on an ellipse
        let center_x = (canvas.left + canvas.right) / 2;
        let center_y = (canvas.top + canvas.bottom) / 2;
        let rx = ((canvas.width() / 2) - 56).max(40);
        let ry = ((canvas.height() / 2) - 42).max(36);

        if nodes.len() == 1 {
            nodes[0].cx = center_x;
            nodes[0].cy = center_y;
        } else if !nodes.is_empty() {
            // Find highest-degree vault note to anchor in center (ties -> index 0).
            let hub = (0..self.notes.len())
                .max_by(|&a, &b| nodes[a].degree.cmp(&nodes[b].degree).then_with(|| b.cmp(&a)))
                .unwrap_or(0);
            nodes[hub].cx = center_x;
            nodes[hub].cy = center_y;

            let ring_count = nodes.len() - 1;
            let mut ring_pos = 0usize;
            for (idx, node) in nodes.iter_mut().enumerate() {
                if idx == hub {
                    continue;
                }
                // Even angle around 64-step circle starting near top-left (-12 steps)
                let step = ((ring_pos * 64) / ring_count.max(1) + 52) & 63;
                // Slight radius modulation for stubs or odd indices to avoid overlapping labels
                let scale_pct = if node.note_idx.is_none() {
                    104
                } else if ring_pos % 2 == 0 {
                    96
                } else {
                    88
                };
                let dx = (rx * scale_pct * cos_milli(step)) / 100_000;
                let dy = (ry * scale_pct * sin_milli(step)) / 100_000;
                node.cx = (center_x + dx).clamp(canvas.left + 44, canvas.right - 44);
                node.cy = (center_y + dy).clamp(canvas.top + 26, canvas.bottom - 28);
                ring_pos += 1;
            }
        }

        GraphData { nodes, edges }
    }

    /// Hit-test a pointer coordinate against graph nodes inside `canvas`.
    pub fn hit_test_graph_node(&self, canvas: Rect, x: i32, y: i32) -> Option<GraphNode> {
        let graph = self.compute_graph_layout(canvas);
        for node in graph.nodes.into_iter().rev() {
            let dx = (x - node.cx) as i64;
            let dy = (y - node.cy) as i64;
            let hit_r = (node.radius + 8) as i64;
            if dx * dx + dy * dy <= hit_r * hit_r {
                return Some(node);
            }
        }
        None
    }

    // ========================================================================
    // Editor Operations, Undo/Redo, Checkboxes & Quick Insert
    // ========================================================================

    fn push_undo(&mut self) {
        let slug = self.active_note().slug.clone();
        let body = self.active_note().body.clone();
        let cursor = self.cursor;
        if let Some(last) = self.undo_stack.last() {
            if last.slug == slug && last.body == body {
                return;
            }
        }
        self.undo_stack.push(UndoEntry { slug, body, cursor });
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(entry) = self.undo_stack.pop() else {
            return false;
        };
        if let Some(idx) = self.notes.iter().position(|n| n.slug == entry.slug) {
            self.active_idx = idx;
            let cur_body = self.notes[idx].body.clone();
            let cur_cursor = self.cursor;
            self.redo_stack.push(UndoEntry {
                slug: entry.slug,
                body: cur_body,
                cursor: cur_cursor,
            });
            self.notes[idx].body = entry.body;
            self.notes[idx].dirty = true;
            self.cursor = clamp_char_boundary(&self.notes[idx].body, entry.cursor);
            self.title_draft = self.notes[idx].title.clone();
            self.set_status("Undid last edit", true);
            return true;
        }
        false
    }

    pub fn redo(&mut self) -> bool {
        let Some(entry) = self.redo_stack.pop() else {
            return false;
        };
        if let Some(idx) = self.notes.iter().position(|n| n.slug == entry.slug) {
            self.active_idx = idx;
            let cur_body = self.notes[idx].body.clone();
            let cur_cursor = self.cursor;
            self.undo_stack.push(UndoEntry {
                slug: entry.slug,
                body: cur_body,
                cursor: cur_cursor,
            });
            self.notes[idx].body = entry.body;
            self.notes[idx].dirty = true;
            self.cursor = clamp_char_boundary(&self.notes[idx].body, entry.cursor);
            self.title_draft = self.notes[idx].title.clone();
            self.set_status("Redid edit", true);
            return true;
        }
        false
    }

    pub fn cursor_line_col(&self) -> (usize, usize) {
        let body = &self.active_note().body;
        let cur = clamp_char_boundary(body, self.cursor);
        let prefix = &body[..cur];
        let line = prefix.bytes().filter(|&b| b == b'\n').count();
        let line_start = prefix.rfind('\n').map(|p| p + 1).unwrap_or(0);
        let col = prefix[line_start..].chars().count();
        (line + 1, col + 1)
    }

    pub fn insert_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let cur_len = self.active_note().body.len();
        if cur_len.saturating_add(text.len()) > MAX_NOTE_BYTES {
            self.set_status("Note size limit (64 KiB) reached", false);
            return false;
        }
        self.push_undo();
        let cur = clamp_char_boundary(&self.active_note().body, self.cursor);
        let note = self.active_note_mut();
        note.body.insert_str(cur, text);
        note.dirty = true;
        self.cursor = cur + text.len();
        self.delete_armed = false;
        true
    }

    /// Replace the active note's Markdown body (with undo snapshot and size limit guard).
    pub fn replace_active_body(&mut self, text: &str) -> bool {
        if text.len() > MAX_NOTE_BYTES {
            self.set_status("Note size limit (64 KiB) reached", false);
            return false;
        }
        self.push_undo();
        let note = self.active_note_mut();
        note.body.clear();
        note.body.push_str(text);
        note.dirty = true;
        self.cursor = note.body.len();
        self.editor_scroll = 0;
        self.preview_scroll = 0;
        self.delete_armed = false;
        let words = self.active_note().word_count();
        self.set_status(format!("Updated note content ({words}w)"), true);
        true
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        self.insert_text(s)
    }

    pub fn backspace(&mut self) -> bool {
        let cur = clamp_char_boundary(&self.active_note().body, self.cursor);
        if cur == 0 {
            return false;
        }
        self.push_undo();
        let prev = self.active_note().body[..cur]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0);
        let note = self.active_note_mut();
        note.body.drain(prev..cur);
        note.dirty = true;
        self.cursor = prev;
        self.delete_armed = false;
        true
    }

    pub fn delete_forward(&mut self) -> bool {
        let cur = clamp_char_boundary(&self.active_note().body, self.cursor);
        let len = self.active_note().body.len();
        if cur >= len {
            return false;
        }
        self.push_undo();
        let next_len = self.active_note().body[cur..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(0);
        if next_len == 0 {
            return false;
        }
        let note = self.active_note_mut();
        note.body.drain(cur..cur + next_len);
        note.dirty = true;
        self.delete_armed = false;
        true
    }

    pub fn move_left(&mut self) {
        let body = &self.active_note().body;
        let cur = clamp_char_boundary(body, self.cursor);
        if cur > 0 {
            self.cursor = body[..cur]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
        }
    }

    pub fn move_right(&mut self) {
        let body = &self.active_note().body;
        let cur = clamp_char_boundary(body, self.cursor);
        if cur < body.len() {
            let step = body[cur..].chars().next().map(|c| c.len_utf8()).unwrap_or(0);
            self.cursor = (cur + step).min(body.len());
        }
    }

    pub fn move_home(&mut self) {
        let body = &self.active_note().body;
        let cur = clamp_char_boundary(body, self.cursor);
        self.cursor = body[..cur].rfind('\n').map(|p| p + 1).unwrap_or(0);
    }

    pub fn move_end(&mut self) {
        let body = &self.active_note().body;
        let cur = clamp_char_boundary(body, self.cursor);
        self.cursor = body[cur..]
            .find('\n')
            .map(|rel| cur + rel)
            .unwrap_or(body.len());
    }

    pub fn move_vertical(&mut self, delta: i32) {
        let body = &self.active_note().body;
        let cur = clamp_char_boundary(body, self.cursor);
        let line_start = body[..cur].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let col_chars = body[line_start..cur].chars().count();

        let target_start = if delta < 0 {
            if line_start == 0 {
                0
            } else {
                let prev_end = line_start - 1;
                body[..prev_end].rfind('\n').map(|p| p + 1).unwrap_or(0)
            }
        } else {
            match body[cur..].find('\n') {
                Some(rel) => (cur + rel + 1).min(body.len()),
                None => return,
            }
        };

        let target_end = body[target_start..]
            .find('\n')
            .map(|rel| target_start + rel)
            .unwrap_or(body.len());

        let mut new_cur = target_start;
        for (i, ch) in body[target_start..target_end].chars().enumerate() {
            if i >= col_chars {
                break;
            }
            new_cur += ch.len_utf8();
        }
        self.cursor = new_cur;
    }

    pub fn jump_to_line(&mut self, target_line: usize) {
        let body = &self.active_note().body;
        let mut off = 0usize;
        for (i, line) in body.split('\n').enumerate() {
            if i == target_line {
                self.cursor = off;
                self.editor_scroll = target_line.saturating_sub(2);
                self.preview_scroll = (target_line as i32 * 22).saturating_sub(24).max(0);
                return;
            }
            off += line.len() + 1;
        }
    }

    /// Toggle `- [ ] ` <-> `- [x] ` at a specific 0-based line index (used by live preview click!).
    pub fn toggle_checkbox_at_line(&mut self, target_line: usize) -> bool {
        let body = self.active_note().body.clone();
        let mut off = 0usize;
        for (idx, line) in body.split('\n').enumerate() {
            if idx == target_line {
                let lead = line.len() - line.trim_start().len();
                let trimmed = &line[lead..];
                let replacement = if trimmed.starts_with("- [ ] ") {
                    "- [x] "
                } else if trimmed.starts_with("- [x] ") || trimmed.starts_with("- [X] ") {
                    "- [ ] "
                } else {
                    return false;
                };
                self.push_undo();
                let start = off + lead;
                let end = start + 6;
                let note = self.active_note_mut();
                if end <= note.body.len() {
                    note.body.replace_range(start..end, replacement);
                    note.dirty = true;
                    let toggled = if replacement == "- [x] " { "Completed" } else { "Unchecked" };
                    self.set_status(format!("{toggled} task on line {}", target_line + 1), true);
                    return true;
                }
                return false;
            }
            off += line.len() + 1;
        }
        false
    }

    /// Apply a QuickInsert toolbar action into the active note.
    pub fn apply_quick_insert(&mut self, kind: QuickInsert) -> bool {
        if self.view_mode == ViewMode::Graph || self.view_mode == ViewMode::Preview {
            self.view_mode = ViewMode::Split;
        }
        self.focus = FocusArea::Editor;
        let cur = clamp_char_boundary(&self.active_note().body, self.cursor);
        let need_nl = cur > 0 && !self.active_note().body[..cur].ends_with('\n');
        let (snippet, back_chars) = match kind {
            QuickInsert::Heading2 => (if need_nl { "\n## Heading\n" } else { "## Heading\n" }, 0),
            QuickInsert::Bold => ("**bold**", 2),
            QuickInsert::WikiLink => ("[[Welcome to WikiNote]]", 0),
            QuickInsert::Task => (if need_nl { "\n- [ ] New task\n" } else { "- [ ] New task\n" }, 0),
            QuickInsert::Tag => (" #notes", 0),
        };
        if self.insert_text(snippet) {
            for _ in 0..back_chars {
                self.move_left();
            }
            self.set_status(format!("Inserted {}", kind.label()), true);
            true
        } else {
            false
        }
    }

    /// Ensure cursor stays inside visible visual rows `[editor_scroll .. editor_scroll + visible_rows)`.
    pub fn ensure_cursor_visible(&mut self, rows: &[VisualEditorRow], visible_rows: usize) {
        let cur = clamp_char_boundary(&self.active_note().body, self.cursor);
        let cur_row = rows
            .iter()
            .rposition(|r| cur >= r.byte_start && cur <= r.byte_end)
            .unwrap_or(0);
        let vis = visible_rows.max(1);
        if cur_row < self.editor_scroll {
            self.editor_scroll = cur_row;
        } else if cur_row >= self.editor_scroll + vis {
            self.editor_scroll = cur_row + 1 - vis;
        }
    }

    // ========================================================================
    // Config Serialization (`/home/.appdata/wikinote/.wikinote.cfg`)
    // ========================================================================

    pub fn serialize_config(&self) -> String {
        let mut out = String::from("WIKINOTE1\n");
        out.push_str(&format!("active={}\n", self.active_note().slug));
        out.push_str(&format!("view={}\n", self.view_mode.index()));
        for note in &self.notes {
            if note.pinned {
                out.push_str(&format!("pin={}\n", note.slug));
            }
        }
        out
    }

    pub fn apply_config(&mut self, raw: &str) -> bool {
        let mut lines = raw.lines();
        if lines.next() != Some("WIKINOTE1") {
            return false;
        }
        let mut active_slug: Option<String> = None;
        let mut pins: Vec<String> = Vec::new();
        for line in lines {
            if let Some(val) = line.strip_prefix("active=") {
                active_slug = Some(String::from(val.trim()));
            } else if let Some(val) = line.strip_prefix("view=") {
                if let Ok(v) = val.trim().parse::<usize>() {
                    self.view_mode = ViewMode::from_index(v);
                }
            } else if let Some(val) = line.strip_prefix("pin=") {
                pins.push(String::from(val.trim()));
            }
        }
        if !pins.is_empty() {
            for note in &mut self.notes {
                note.pinned = pins.iter().any(|p| p == &note.slug);
            }
        }
        if let Some(slug) = active_slug {
            if let Some(idx) = self.notes.iter().position(|n| n.slug == slug) {
                self.select_note(idx, false);
                self.history = vec![slug];
                self.history_pos = 0;
            }
        }
        true
    }
}

fn first_link_snippet(body: &str, key_title: &str, key_slug: &str) -> String {
    for line in body.lines() {
        let links = extract_wikilinks(line);
        if links
            .iter()
            .any(|w| w.norm_key == key_title || w.norm_key == key_slug)
        {
            let clean = line.trim().trim_start_matches(['-', '*', '>', ' ']);
            return String::from(clean);
        }
    }
    String::new()
}

pub fn starter_notes() -> Vec<Note> {
    vec![
        Note {
            slug: String::from("welcome"),
            title: String::from("Welcome to WikiNote"),
            body: String::from(
"# Welcome to WikiNote

Your local Markdown **knowledge base** on FreeModOS.
Notes persist under `/home/.appdata/wikinote`.

## Quick Links
- Read [[FreeModOS Guide]] for system tips
- Explore [[Rust Systems]] for low-level patterns
- Check [[Daily Journal]] for active tasks
- Inspect [[Link Graph]] analytics
- Click [[Scratchpad]] to create a stub note

## Starter Checklist
- [x] Explore live rendered Markdown preview
- [ ] Click any `[[wikilink]]` or backlink
- [ ] Switch to Graph view (`Alt+4`)
- [ ] Filter vault notes by `#tags`

> Tip: Press Ctrl+S to save, Ctrl+N for a new note, or Alt+1..4 to switch views.

#wiki #freemodos #tips
",
            ),
            pinned: true,
            dirty: false,
        },
        Note {
            slug: String::from("freemodos-guide"),
            title: String::from("FreeModOS Guide"),
            body: String::from(
"# FreeModOS Guide

Notes on the native `uitk` desktop and local VFS layout.

## Key Directories
- `/home` — User home files
- `/home/.appdata/wikinote` — Local Markdown vault
- `/sys/fonts` — System Noto Sans & CJK fonts

## Related Pages
- Back to [[Welcome to WikiNote|Home]]
- See [[Architecture]] for graph model
- Reference [[Shortcuts]] for hotkeys

## Tasks
- [x] Verify offline local persistence
- [ ] Organize project specs by #design

#freemodos #design
",
            ),
            pinned: true,
            dirty: false,
        },
        Note {
            slug: String::from("rust-systems"),
            title: String::from("Rust Systems"),
            body: String::from(
"# Rust Systems

Patterns for `no_std + alloc` GUI apps on FreeModOS.

## Zero-Float Rendering
Use integer `Rect` math and fixed-point angles:
```
let r = Rect::from_xywh(10, 20, 120, 28);
surf.fill_rounded_rect(r, 6, accent);
```

## Connected Notes
- [[Architecture]] — Three-pane design
- [[FreeModOS Guide]] — VFS and syscalls
- [[Welcome to WikiNote]]

#rust #design
",
            ),
            pinned: false,
            dirty: false,
        },
        Note {
            slug: String::from("daily-journal"),
            title: String::from("Daily Journal"),
            body: String::from(
"# Daily Journal

## Focus Today
- [x] Review [[Architecture]] milestones
- [x] Update [[Rust Systems]] snippets
- [ ] Brainstorm ideas in [[Scratchpad]]
- [ ] Tidy up #wiki topics

## Reflection
> Connected notes compound faster than isolated folders.

Linked from [[Welcome to WikiNote]].

#daily #wiki
",
            ),
            pinned: false,
            dirty: false,
        },
        Note {
            slug: String::from("architecture"),
            title: String::from("Architecture"),
            body: String::from(
"# Architecture

WikiNote indexes local `.md` files and computes links live.

## Graph Engine
- Forward links parsed from `[[Target]]` and `[[Target|Alias]]`
- Backlinks resolved dynamically across all notes
- Tags indexed from `#topic` tokens outside code blocks

## Connected Notes
- [[Rust Systems]]
- [[Link Graph]]
- [[Shortcuts]]

#design #rust
",
            ),
            pinned: false,
            dirty: false,
        },
        Note {
            slug: String::from("link-graph"),
            title: String::from("Link Graph"),
            body: String::from(
"# Link Graph

Switch to **Graph** view (`Alt+4`) to explore clusters.

## Vault Metrics
- Total notes, directed links, and unique tags
- Most connected hub note & degree count
- Unresolved stub links and orphan notes

## Explore
- Return to [[Welcome to WikiNote]]
- Inspect [[Architecture]] and [[Shortcuts]]

#wiki #tips
",
            ),
            pinned: false,
            dirty: false,
        },
        Note {
            slug: String::from("shortcuts"),
            title: String::from("Shortcuts"),
            body: String::from(
"# Shortcuts

Fast keyboard workflow for **WikiNote**:

## Views & History
- `Alt+1` Split editor and preview
- `Alt+2` Full Markdown editor
- `Alt+3` Full rendered preview
- `Alt+4` Interactive link graph
- `Alt+Left` / `Alt+Right` Navigate history

## Editing & Vault
- `Ctrl+S` Save active note to disk
- `Ctrl+N` Create new note
- `Ctrl+F` Search notes
- `Ctrl+Z` / `Ctrl+Y` Undo and redo

Back to [[Welcome to WikiNote]] or [[FreeModOS Guide]].

#tips #wiki
",
            ),
            pinned: false,
            dirty: false,
        },
    ]
}

// ============================================================================
// Thorough Host Unit Tests (`cargo test`)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{self, HitTarget};

    #[test]
    fn extracts_wikilinks_with_aliases_and_ignores_code() {
        let md = "\
# Title
Link to [[Rust Systems]] and [[Welcome to WikiNote|Home]].
Duplicate [[rust-systems]] should dedupe.
Ignore inline `[[Not A Link]]`.
```
[[Fenced Link]]
```
Valid [[Scratchpad]].
";
        let links = extract_wikilinks(md);
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].target, "Rust Systems");
        assert_eq!(links[0].display, "Rust Systems");
        assert_eq!(links[1].target, "Welcome to WikiNote");
        assert_eq!(links[1].display, "Home");
        assert_eq!(links[2].target, "Scratchpad");
    }

    #[test]
    fn extracts_tags_ignoring_headings_and_code() {
        let md = "\
# Heading One
## Subheading
Body with #Rust, #wiki and (#Daily-Log).
Ignore `#code-tag` and foo#notatag.
```
#fenced-tag
```
Repeat #rust.
";
        let tags = extract_tags(md);
        assert_eq!(tags, vec!["daily-log", "rust", "wiki"]);
    }

    #[test]
    fn backlinks_and_outgoing_links_match_starter_graph() {
        let eng = VaultEngine::new_starter();
        let welcome_idx = eng.resolve_link_target("Welcome to WikiNote").unwrap();
        let out = eng.outgoing_links_for(welcome_idx);
        assert!(out.iter().any(|l| l.target == "FreeModOS Guide" && l.resolved_idx.is_some()));
        assert!(out.iter().any(|l| l.target == "Scratchpad" && l.resolved_idx.is_none()));

        let bl = eng.backlinks_for(welcome_idx);
        assert!(bl.len() >= 4, "Expected >=4 backlinks to Welcome, got {}", bl.len());
        assert!(bl.iter().any(|b| b.source_title == "FreeModOS Guide"));
        assert!(bl.iter().any(|b| b.source_title == "Daily Journal"));
    }

    #[test]
    fn clicking_unresolved_stub_creates_and_opens_note() {
        let mut eng = VaultEngine::new_starter();
        let before = eng.notes.len();
        let created = eng.open_or_create_wikilink("Scratchpad");
        assert!(created.is_some());
        assert_eq!(eng.notes.len(), before + 1);
        assert_eq!(eng.active_note().title, "Scratchpad");
        assert_eq!(eng.active_note().slug, "scratchpad");
        assert!(eng.active_note().dirty);
        assert!(eng.can_go_back());

        assert!(eng.nav_back());
        assert_eq!(eng.active_note().slug, "welcome");
        assert!(eng.nav_forward());
        assert_eq!(eng.active_note().slug, "scratchpad");
    }

    #[test]
    fn markdown_block_and_inline_parser_handles_rich_syntax() {
        let md = "# H1\n## H2\n- [x] Done\n- [ ] Todo [[Arch|A]] #dev\n> Quote **bold** `code`\n---\n";
        let blocks = parse_markdown_blocks(md);
        assert!(matches!(blocks[0], MdBlock::Heading { level: 1, .. }));
        assert!(matches!(blocks[1], MdBlock::Heading { level: 2, .. }));
        assert!(matches!(blocks[2], MdBlock::TaskItem { checked: true, .. }));
        assert!(matches!(blocks[3], MdBlock::TaskItem { checked: false, .. }));
        assert!(matches!(blocks[4], MdBlock::BlockQuote { .. }));
        assert!(matches!(blocks[5], MdBlock::Rule { .. }));

        let spans = parse_inline_spans("See **bold** and `fn()` via [[Arch|A]] #dev");
        assert!(spans.contains(&InlineSpan::Bold(String::from("bold"))));
        assert!(spans.contains(&InlineSpan::Code(String::from("fn()"))));
        assert!(spans.contains(&InlineSpan::WikiLink {
            target: String::from("Arch"),
            display: String::from("A"),
        }));
        assert!(spans.contains(&InlineSpan::Tag(String::from("dev"))));
    }

    #[test]
    fn checkbox_toggle_and_undo_redo_work_cleanly() {
        let mut eng = VaultEngine::new_starter();
        let (done0, total0) = eng.active_note().task_counts();
        assert_eq!((done0, total0), (1, 4));

        // Find first unchecked task line
        let todo_line = eng
            .active_note()
            .body
            .lines()
            .position(|l| l.trim_start().starts_with("- [ ] "))
            .unwrap();
        assert!(eng.toggle_checkbox_at_line(todo_line));
        assert_eq!(eng.active_note().task_counts(), (2, 4));
        assert!(eng.active_note().dirty);

        // Undo restores original checkbox state
        assert!(eng.undo());
        assert_eq!(eng.active_note().task_counts(), (1, 4));
        assert!(eng.redo());
        assert_eq!(eng.active_note().task_counts(), (2, 4));
    }

    #[test]
    fn editor_cursor_insertion_deletion_and_navigation() {
        let mut eng = VaultEngine::from_notes(vec![Note::new("Test", "abc\ndef", false)], None);
        eng.cursor = 3; // end of "abc"
        assert_eq!(eng.cursor_line_col(), (1, 4));
        assert!(eng.insert_text("12"));
        assert_eq!(eng.active_note().body, "abc12\ndef");
        assert!(eng.backspace());
        assert_eq!(eng.active_note().body, "abc1\ndef");
        eng.move_home();
        assert_eq!(eng.cursor, 0);
        eng.move_vertical(1);
        assert_eq!(eng.cursor_line_col(), (2, 1));
        eng.move_end();
        assert_eq!(eng.cursor_line_col(), (2, 4));
        eng.move_left();
        assert!(eng.delete_forward());
        assert_eq!(eng.active_note().body, "abc1\nde");
    }

    #[test]
    fn search_and_tag_filtering_and_pinned_sorting() {
        let mut eng = VaultEngine::new_starter();
        let all = eng.filtered_note_indices();
        assert_eq!(all.len(), 7);
        // Pinned notes come first
        assert!(eng.notes[all[0]].pinned);
        assert!(eng.notes[all[1]].pinned);

        eng.toggle_tag_filter("rust");
        let rust_notes = eng.filtered_note_indices();
        assert_eq!(rust_notes.len(), 2);

        eng.search_query = String::from("zero-float");
        let narrowed = eng.filtered_note_indices();
        assert_eq!(narrowed.len(), 1);
        assert_eq!(eng.notes[narrowed[0]].slug, "rust-systems");
    }

    #[test]
    fn graph_stats_and_layout_within_canvas_bounds() {
        let eng = VaultEngine::new_starter();
        let stats = eng.graph_stats();
        assert_eq!(stats.total_notes, 7);
        assert!(stats.total_links >= 14);
        assert!(stats.unique_tags >= 5);
        assert_eq!(stats.unresolved_count, 1); // Scratchpad
        assert_eq!(stats.orphan_count, 0);
        assert_eq!(stats.top_hub_title, "Welcome to WikiNote");

        let canvas = layout::graph_canvas_rect();
        let graph = eng.compute_graph_layout(canvas);
        assert_eq!(graph.nodes.len(), 8); // 7 notes + 1 stub
        assert!(!graph.edges.is_empty());
        for node in &graph.nodes {
            assert!(canvas.contains_point(node.cx, node.cy));
            let hit = eng.hit_test_graph_node(canvas, node.cx, node.cy);
            assert!(hit.is_some());
        }
    }

    #[test]
    fn config_roundtrip_and_safe_slugification() {
        assert_eq!(slugify_title("  ../../Evil / Title?! "), "evil-title");
        assert_eq!(slugify_title("   "), "untitled");

        let mut eng = VaultEngine::new_starter();
        eng.set_view_mode(ViewMode::Graph);
        let arch = eng.resolve_link_target("Architecture").unwrap();
        eng.select_note(arch, true);
        eng.toggle_pin_active();
        let cfg = eng.serialize_config();

        let mut eng2 = VaultEngine::new_starter();
        assert!(eng2.apply_config(&cfg));
        assert_eq!(eng2.view_mode, ViewMode::Graph);
        assert_eq!(eng2.active_note().slug, "architecture");
        assert!(eng2.active_note().pinned);
    }

    #[test]
    fn layout_hit_testing_and_graph_tab_coordinates() {
        let graph_btn = layout::view_tab_rect(ViewMode::Graph);
        let gx = (graph_btn.left + graph_btn.right) / 2;
        let gy = (graph_btn.top + graph_btn.bottom) / 2;
        let hit = layout::hit_test(gx, gy, ViewMode::Split, false, false, 7, 6, 4, 4, 3);
        assert_eq!(hit, Some(HitTarget::ViewTab(ViewMode::Graph)));
        // Verify screen coord stays well within 1024x768
        assert!(layout::WIN_X + layout::WIN_W as i32 <= 1024);
        assert!(layout::WIN_Y + layout::WIN_H as i32 <= 768);
    }

    #[test]
    fn two_step_delete_and_wrap_editor_lines() {
        let mut eng = VaultEngine::new_starter();
        let start_n = eng.notes.len();
        assert!(eng.request_delete_active().is_none()); // First click arms
        assert!(eng.delete_armed);
        assert!(eng.request_delete_active().is_some()); // Second click deletes
        assert_eq!(eng.notes.len(), start_n - 1);

        let rows = wrap_editor_lines("hello world this is a long line\n\nshort", 100, |s| {
            (s.chars().count() as i32) * 8
        });
        assert!(rows.len() >= 4);
        assert!(rows.iter().any(|r| r.line_idx == 1 && r.byte_start == r.byte_end));
    }

    #[test]
    fn new_note_rename_outline_and_quick_insert() {
        let mut eng = VaultEngine::new_starter();
        let idx = eng.create_new_note();
        assert_eq!(eng.active_idx, idx);
        assert!(eng.active_note().dirty);

        eng.title_draft = String::from("Project Roadmap");
        let renamed = eng.commit_title_rename();
        assert!(renamed.is_some());
        assert_eq!(eng.active_note().slug, "project-roadmap");
        assert_eq!(eng.active_note().filename(), "project-roadmap.md");

        assert!(eng.apply_quick_insert(QuickInsert::Heading2));
        assert!(eng.apply_quick_insert(QuickInsert::Task));
        assert!(eng.apply_quick_insert(QuickInsert::Tag));
        let outline = extract_outline(&eng.active_note().body);
        assert!(outline.iter().any(|o| o.level == 2 && o.text == "Heading"));
        assert!(extract_tags(&eng.active_note().body).iter().any(|t| t == "notes"));

        assert_eq!(infer_note_title("my-note.md", "plain text"), "My Note");
        assert_eq!(infer_note_title("my-note.md", "# Real Title\nbody"), "Real Title");
    }
}
