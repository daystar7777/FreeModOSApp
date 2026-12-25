//! Pure data model for DesignStudio Pro — multi-page DTP publication,
//! master pages, column/margin/bleed guides, frame-based typography, linked
//! text overflow chains, and the preloaded 4-page FreeModOS Editorial Magazine.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String, vec, vec::Vec};
use gui_core::Color;
use studio_io::{PdfColor, PdfFont, RgbaImage};

/// Pure integer RGB color value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn to_gui(self) -> Color {
        Color::rgb(self.r, self.g, self.b)
    }

    pub const fn to_pdf(self) -> PdfColor {
        PdfColor::rgb(self.r, self.g, self.b)
    }

    pub const fn to_rgba(self, a: u8) -> u32 {
        RgbaImage::pack(self.r, self.g, self.b, a)
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
        if hex.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }
}

/// Curated 6-swatch editorial print color palette.
pub const EDITORIAL_SWATCHES: [Rgb; 6] = [
    Rgb::new(24, 24, 27),    // 0: Ink Charcoal
    Rgb::new(190, 18, 60),   // 1: Editorial Crimson
    Rgb::new(30, 58, 95),    // 2: Deep Navy
    Rgb::new(217, 119, 6),   // 3: Warm Amber
    Rgb::new(15, 118, 110),  // 4: Slate Teal
    Rgb::new(245, 240, 230), // 5: Cream Paper
];

/// Standard print/editorial page size presets (in PDF points, 1 pt = 1/72 inch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagePreset {
    A4,
    Letter,
    Magazine,
}

impl PagePreset {
    pub const fn dimensions_pt(self) -> (i32, i32) {
        match self {
            Self::A4 => (595, 842),
            Self::Letter => (612, 792),
            Self::Magazine => (540, 720),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::Letter => "Letter",
            Self::Magazine => "Magazine",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::Letter => "Ltr",
            Self::Magazine => "Mag",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::A4 => Self::Letter,
            Self::Letter => Self::Magazine,
            Self::Magazine => Self::A4,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "a4" => Some(Self::A4),
            "letter" | "ltr" => Some(Self::Letter),
            "magazine" | "mag" => Some(Self::Magazine),
            _ => None,
        }
    }
}

/// Facing-page Spread view vs Single-Page view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Single,
    Spread,
}

impl ViewMode {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Single => Self::Spread,
            Self::Spread => Self::Single,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Single => "Single",
            Self::Spread => "Spread",
        }
    }
}

/// Margin, column, gutter, and bleed/crop-mark guide configuration (in PDF points).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideConfig {
    pub columns: u8,
    pub margin_top: i32,
    pub margin_bottom: i32,
    pub margin_inner: i32,
    pub margin_outer: i32,
    pub gutter: i32,
    pub bleed: i32,
    pub show_guides: bool,
    pub show_crop_marks: bool,
}

impl Default for GuideConfig {
    fn default() -> Self {
        Self {
            columns: 2,
            margin_top: 44,
            margin_bottom: 44,
            margin_inner: 42,
            margin_outer: 38,
            gutter: 18,
            bleed: 18,
            show_guides: true,
            show_crop_marks: false,
        }
    }
}

impl GuideConfig {
    /// Return the printable margin box `(x, y, w, h)` in page points, mirroring inner/outer
    /// margins on verso (left-hand) pages in facing spreads.
    pub fn margin_box(&self, page_w: i32, page_h: i32, is_left_page: bool) -> (i32, i32, i32, i32) {
        let ml = if is_left_page {
            self.margin_outer
        } else {
            self.margin_inner
        };
        let mr = if is_left_page {
            self.margin_inner
        } else {
            self.margin_outer
        };
        let x = ml.clamp(12, page_w / 3);
        let y = self.margin_top.clamp(24, page_h / 3);
        let w = (page_w - x - mr.clamp(12, page_w / 3)).max(40);
        let h = (page_h - y - self.margin_bottom.clamp(24, page_h / 3)).max(40);
        (x, y, w, h)
    }

    /// Compute exact column rectangles `(x, y, w, h)` for 1, 2, or 3 columns with gutter.
    pub fn column_rects(
        &self,
        page_w: i32,
        page_h: i32,
        is_left_page: bool,
    ) -> Vec<(i32, i32, i32, i32)> {
        let cols = self.columns.clamp(1, 3) as i32;
        let (mx, my, mw, mh) = self.margin_box(page_w, page_h, is_left_page);
        let g = self.gutter.clamp(4, 48);
        let total_gutters = (cols - 1) * g;
        let col_w = ((mw - total_gutters) / cols).max(24);
        let mut out = Vec::with_capacity(cols as usize);
        for i in 0..cols {
            let cx = mx + i * (col_w + g);
            let cw = if i == cols - 1 {
                (mx + mw - cx).max(24)
            } else {
                col_w
            };
            out.push((cx, my, cw, mh));
        }
        out
    }

    pub fn cycle_columns(&mut self) {
        self.columns = match self.columns {
            1 => 2,
            2 => 3,
            _ => 1,
        };
    }
}

/// Shared Master Page auto-rendered on every page (running header, footer, accent rule, auto folio).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MasterPage {
    pub enabled: bool,
    pub header_text: String,
    pub footer_text: String,
    pub show_folio: bool,
    pub accent_color: Rgb,
    pub text_color: Rgb,
}

impl Default for MasterPage {
    fn default() -> Self {
        Self {
            enabled: true,
            header_text: String::from("FREEMODOS EDITORIAL  |  ISSUE 05"),
            footer_text: String::from("DESIGNSTUDIO PRO  |  NATIVE RUST DTP"),
            show_folio: true,
            accent_color: Rgb::new(190, 18, 60),
            text_color: Rgb::new(100, 116, 139),
        }
    }
}

impl MasterPage {
    /// Formatted 2-digit folio page number (e.g. `"01"`, `"02"`).
    pub fn folio_label(&self, page_index: usize) -> String {
        format!("{:02}", page_index + 1)
    }
}

/// Editorial typography style preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextStyle {
    Display,
    Heading,
    Subhead,
    Body,
    Caption,
    PullQuote,
}

impl TextStyle {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Display => "Display",
            Self::Heading => "Heading",
            Self::Subhead => "Subhead",
            Self::Body => "Body",
            Self::Caption => "Caption",
            Self::PullQuote => "Pull-Quote",
        }
    }

    pub const fn font_size_pt(self) -> i32 {
        match self {
            Self::Display => 28,
            Self::Heading => 19,
            Self::Subhead => 13,
            Self::Body => 10,
            Self::Caption => 8,
            Self::PullQuote => 13,
        }
    }

    pub const fn leading_pt(self) -> i32 {
        match self {
            Self::Display => 32,
            Self::Heading => 23,
            Self::Subhead => 17,
            Self::Body => 14,
            Self::Caption => 11,
            Self::PullQuote => 18,
        }
    }

    pub const fn is_bold(self) -> bool {
        matches!(self, Self::Display | Self::Heading | Self::Subhead)
    }

    pub const fn is_italic(self) -> bool {
        matches!(self, Self::Caption | Self::PullQuote)
    }

    pub const fn pdf_font(self) -> PdfFont {
        match self {
            Self::Display | Self::Heading | Self::Subhead => PdfFont::HelveticaBold,
            Self::Body => PdfFont::Helvetica,
            Self::Caption | Self::PullQuote => PdfFont::HelveticaOblique,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Display => Self::Heading,
            Self::Heading => Self::Subhead,
            Self::Subhead => Self::Body,
            Self::Body => Self::Caption,
            Self::Caption => Self::PullQuote,
            Self::PullQuote => Self::Display,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "display" => Some(Self::Display),
            "heading" => Some(Self::Heading),
            "subhead" => Some(Self::Subhead),
            "body" => Some(Self::Body),
            "caption" => Some(Self::Caption),
            "pull-quote" | "pullquote" => Some(Self::PullQuote),
            _ => None,
        }
    }
}

/// Horizontal text alignment inside a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

impl TextAlign {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }

    pub const fn svg_anchor(self) -> &'static str {
        match self {
            Self::Left => "start",
            Self::Center => "middle",
            Self::Right => "end",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" | "l" => Some(Self::Left),
            "center" | "c" => Some(Self::Center),
            "right" | "r" => Some(Self::Right),
            _ => None,
        }
    }
}

/// Built-in vector illustration motif for Image/Graphic placeholder frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageMotif {
    EditorialHero,
    GridDiagram,
    BarChart,
    PlaceholderCross,
}

impl ImageMotif {
    pub const fn name(self) -> &'static str {
        match self {
            Self::EditorialHero => "EditorialHero",
            Self::GridDiagram => "GridDiagram",
            Self::BarChart => "BarChart",
            Self::PlaceholderCross => "PlaceholderCross",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::EditorialHero => Self::GridDiagram,
            Self::GridDiagram => Self::BarChart,
            Self::BarChart => Self::PlaceholderCross,
            Self::PlaceholderCross => Self::EditorialHero,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "editorialhero" => Some(Self::EditorialHero),
            "griddiagram" => Some(Self::GridDiagram),
            "barchart" => Some(Self::BarChart),
            "placeholdercross" => Some(Self::PlaceholderCross),
            _ => None,
        }
    }
}

/// Frame category on a publication page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    Text,
    Shape,
    PullQuote,
    ImagePlaceholder,
    Rule,
}

impl FrameKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Shape => "Shape",
            Self::PullQuote => "Quote",
            Self::ImagePlaceholder => "Image",
            Self::Rule => "Rule",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "text" => Some(Self::Text),
            "shape" => Some(Self::Shape),
            "quote" | "pullquote" => Some(Self::PullQuote),
            "image" | "imageplaceholder" => Some(Self::ImagePlaceholder),
            "rule" | "divider" => Some(Self::Rule),
            _ => None,
        }
    }
}

/// A single layout frame positioned in page points `(x, y, w, h)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub id: u32,
    pub kind: FrameKind,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub text: String,
    pub style: TextStyle,
    pub align: TextAlign,
    pub fill: Option<Rgb>,
    pub stroke: Option<Rgb>,
    pub text_color: Rgb,
    pub stroke_width_pt: i32,
    /// Optional target frame ID for linked multi-column / multi-page text overflow.
    pub next_frame_id: Option<u32>,
    /// Visual vector motif used when `kind == FrameKind::ImagePlaceholder`.
    pub motif: ImageMotif,
}

impl Frame {
    pub fn short_label(&self) -> String {
        let preview: String = self
            .text
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(16)
            .collect();
        if preview.is_empty() {
            format!("#{} {}", self.id, self.kind.name())
        } else {
            format!("#{} {}: {}", self.id, self.kind.name(), preview)
        }
    }

    /// Estimate pure-integer average character width in hundredths of a point.
    pub fn avg_char_w_100(&self) -> i32 {
        let pt = self.style.font_size_pt().max(6);
        let factor = if self.style.is_bold() { 58 } else { 52 };
        (pt * factor).max(320)
    }

    /// Maximum text characters per line and line capacity inside this frame.
    pub fn text_capacity(&self) -> (usize, usize) {
        let pad_x = match self.kind {
            FrameKind::PullQuote => 18,
            _ => 8,
        };
        let pad_y = match self.kind {
            FrameKind::PullQuote => 12,
            _ => 6,
        };
        let inner_w = (self.w - pad_x * 2).max(20);
        let inner_h = (self.h - pad_y * 2).max(self.style.leading_pt());
        let cw100 = self.avg_char_w_100();
        let max_chars = ((inner_w * 100) / cw100).max(4) as usize;
        let max_lines = (inner_h / self.style.leading_pt().max(8)).max(1) as usize;
        (max_chars, max_lines)
    }
}

/// A single page inside a `Publication`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub id: u32,
    pub label: String,
    pub paper_color: Rgb,
    pub frames: Vec<Frame>,
}

impl Page {
    pub fn new_blank(id: u32, label: &str) -> Self {
        Self {
            id,
            label: String::from(label),
            paper_color: Rgb::new(252, 250, 246),
            frames: Vec::new(),
        }
    }

    pub fn summary(&self) -> String {
        let mut texts = Vec::new();
        for f in &self.frames {
            let line = f.text.lines().next().unwrap_or("").trim();
            if !line.is_empty() {
                texts.push(line);
                if texts.len() >= 3 {
                    break;
                }
            }
        }
        if texts.is_empty() {
            format!("{} ({} frames)", self.label, self.frames.len())
        } else {
            format!("{} | {}", self.label, texts.join(" · "))
        }
    }
}

/// Resolved lines and flow metadata for one frame after evaluating all linked text chains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFrameFlow {
    pub frame_id: u32,
    pub lines: Vec<String>,
    pub linked_from: Option<u32>,
    pub linked_to: Option<u32>,
    pub overset: bool,
    pub overset_lines: usize,
}

/// Complete multi-page DTP publication document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publication {
    pub title: String,
    pub author: String,
    pub preset: PagePreset,
    pub guides: GuideConfig,
    pub master: MasterPage,
    pub pages: Vec<Page>,
    pub next_id: u32,
}

/// Pure-integer word wrapper by max characters per line, honoring explicit `\n` breaks.
pub fn wrap_text_chars(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(4);
    let mut lines = Vec::new();
    for para in text.split('\n') {
        if para.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        let mut cur_len = 0usize;
        for word in para.split_whitespace() {
            let wlen = word.chars().count();
            if cur.is_empty() {
                if wlen <= limit {
                    cur.push_str(word);
                    cur_len = wlen;
                } else {
                    // Hard-break extra-long token cleanly on char boundaries
                    let mut chunk = String::new();
                    let mut clen = 0usize;
                    for ch in word.chars() {
                        if clen >= limit {
                            lines.push(chunk);
                            chunk = String::new();
                            clen = 0;
                        }
                        chunk.push(ch);
                        clen += 1;
                    }
                    cur = chunk;
                    cur_len = clen;
                }
            } else if cur_len + 1 + wlen <= limit {
                cur.push(' ');
                cur.push_str(word);
                cur_len += 1 + wlen;
            } else {
                lines.push(cur);
                cur = String::from(word);
                cur_len = wlen;
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    lines
}

/// Take up to `max_lines` wrapped at `max_chars` while preserving paragraph breaks (`\n`)
/// in the remaining overflow text for downstream linked frames.
pub fn flow_take_lines(text: &str, max_chars: usize, max_lines: usize) -> (Vec<String>, String, usize) {
    if text.is_empty() || max_lines == 0 {
        let extra = if text.is_empty() {
            0
        } else {
            wrap_text_chars(text, max_chars).len()
        };
        return (Vec::new(), String::from(text), extra);
    }
    let mut taken: Vec<String> = Vec::new();
    let mut rest_paras: Vec<String> = Vec::new();
    let mut overflowed = false;
    let mut leftover_lines = 0usize;

    for para in text.split('\n') {
        if overflowed {
            let w = wrap_text_chars(para, max_chars);
            leftover_lines += w.len().max(1);
            rest_paras.push(String::from(para));
            continue;
        }
        if para.trim().is_empty() {
            if taken.len() < max_lines {
                if !taken.is_empty() {
                    taken.push(String::new());
                }
            } else {
                overflowed = true;
            }
            continue;
        }
        let w = wrap_text_chars(para, max_chars);
        let avail = max_lines.saturating_sub(taken.len());
        if w.len() <= avail {
            taken.extend(w);
        } else {
            taken.extend(w[..avail].iter().cloned());
            let rem = &w[avail..];
            leftover_lines += rem.len();
            rest_paras.push(rem.join(" "));
            overflowed = true;
        }
    }

    (taken, rest_paras.join("\n"), leftover_lines)
}

/// Estimate text width in PDF points using pure integer metrics (for Center/Right alignment).
pub fn estimate_text_width_pt(text: &str, style: TextStyle) -> i32 {
    let pt = style.font_size_pt().max(6);
    let factor = if style.is_bold() { 56 } else { 50 };
    let chars = text.chars().count() as i32;
    (chars * pt * factor) / 100
}

impl Publication {
    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    pub fn page_size_pt(&self) -> (i32, i32) {
        self.preset.dimensions_pt()
    }

    /// Return the visible page index(es) for `current_page` under `view_mode`.
    /// Facing-page magazine spreads pair Page 1 as recto cover `[0]`, Pages 2–3 as `[1, 2]`,
    /// Pages 4–5 as `[3, 4]`, etc.
    pub fn spread_indices(&self, current_page: usize, view_mode: ViewMode) -> Vec<usize> {
        let n = self.pages.len();
        if n == 0 {
            return Vec::new();
        }
        let cur = current_page.min(n - 1);
        if view_mode == ViewMode::Single || n == 1 {
            return vec![cur];
        }
        if cur == 0 {
            vec![0]
        } else if cur % 2 == 1 {
            if cur + 1 < n {
                vec![cur, cur + 1]
            } else {
                vec![cur]
            }
        } else {
            vec![cur - 1, cur]
        }
    }

    /// Determine whether a page index sits on the left (verso) side in facing spreads.
    pub fn is_verso_page(page_idx: usize) -> bool {
        page_idx > 0 && page_idx % 2 == 1
    }

    /// Look up any frame across all pages by unique ID.
    pub fn find_frame(&self, frame_id: u32) -> Option<(usize, usize, &Frame)> {
        for (pi, page) in self.pages.iter().enumerate() {
            for (fi, frame) in page.frames.iter().enumerate() {
                if frame.id == frame_id {
                    return Some((pi, fi, frame));
                }
            }
        }
        None
    }

    /// Resolve all text frames across the entire publication, flowing overflow text
    /// seamlessly through `next_frame_id` linked chains across columns and pages!
    pub fn resolve_all_flows(&self) -> Vec<ResolvedFrameFlow> {
        // Build incoming-link map: target_id -> source_id
        let mut incoming: Vec<(u32, u32)> = Vec::new();
        for p in &self.pages {
            for f in &p.frames {
                if f.kind == FrameKind::Text {
                    if let Some(next_id) = f.next_frame_id {
                        if next_id != f.id && self.find_frame(next_id).is_some() {
                            if !incoming.iter().any(|&(dst, _)| dst == next_id) {
                                incoming.push((next_id, f.id));
                            }
                        }
                    }
                }
            }
        }

        let mut results: Vec<ResolvedFrameFlow> = Vec::new();
        let mut processed: Vec<u32> = Vec::new();

        // Process every chain starting at head frames (frames with no incoming link)
        for p in &self.pages {
            for f in &p.frames {
                if f.kind != FrameKind::Text {
                    let (max_c, max_l) = f.text_capacity();
                    let all_lines = wrap_text_chars(&f.text, max_c);
                    let overset = all_lines.len() > max_l;
                    let overset_lines = all_lines.len().saturating_sub(max_l);
                    let lines = all_lines.into_iter().take(max_l).collect();
                    results.push(ResolvedFrameFlow {
                        frame_id: f.id,
                        lines,
                        linked_from: None,
                        linked_to: None,
                        overset,
                        overset_lines,
                    });
                    processed.push(f.id);
                    continue;
                }

                let has_incoming = incoming.iter().any(|&(dst, _)| dst == f.id);
                if has_incoming || processed.contains(&f.id) {
                    continue;
                }

                // Walk the linked chain starting at `f.id` (cycle-safe, max 32 links)
                let mut chain: Vec<u32> = Vec::new();
                let mut cur_id = Some(f.id);
                while let Some(id) = cur_id {
                    if chain.contains(&id) || chain.len() >= 32 {
                        break;
                    }
                    if let Some((_, _, cf)) = self.find_frame(id) {
                        if cf.kind != FrameKind::Text {
                            break;
                        }
                        chain.push(id);
                        cur_id = cf.next_frame_id.filter(|&nid| {
                            nid != id
                                && self
                                    .find_frame(nid)
                                    .is_some_and(|(_, _, nf)| nf.kind == FrameKind::Text)
                        });
                    } else {
                        break;
                    }
                }

                // Flow story paragraph-by-paragraph across each frame's exact (max_chars, max_lines)
                let mut remaining_text = f.text.clone();
                let chain_len = chain.len();
                for (ci, &cid) in chain.iter().enumerate() {
                    processed.push(cid);
                    let (_, _, cf) = self.find_frame(cid).unwrap();
                    let (max_c, max_l) = cf.text_capacity();
                    let (taken, rest, leftover_count) =
                        flow_take_lines(&remaining_text, max_c, max_l);
                    remaining_text = rest;

                    let linked_from = if ci > 0 { Some(chain[ci - 1]) } else { None };
                    let linked_to = if ci + 1 < chain_len {
                        Some(chain[ci + 1])
                    } else {
                        None
                    };
                    let is_last = ci + 1 == chain_len;
                    let overset = is_last && leftover_count > 0;
                    let overset_lines = if is_last { leftover_count } else { 0 };

                    results.push(ResolvedFrameFlow {
                        frame_id: cid,
                        lines: taken,
                        linked_from,
                        linked_to,
                        overset,
                        overset_lines,
                    });
                }
            }
        }

        // Catch any orphaned cycle frames that were skipped
        for p in &self.pages {
            for f in &p.frames {
                if !processed.contains(&f.id) {
                    let (max_c, max_l) = f.text_capacity();
                    let all_lines = wrap_text_chars(&f.text, max_c);
                    let overset = all_lines.len() > max_l;
                    let overset_lines = all_lines.len().saturating_sub(max_l);
                    results.push(ResolvedFrameFlow {
                        frame_id: f.id,
                        lines: all_lines.into_iter().take(max_l).collect(),
                        linked_from: None,
                        linked_to: f.next_frame_id,
                        overset,
                        overset_lines,
                    });
                }
            }
        }

        results
    }

    pub fn flow_for<'a>(
        flows: &'a [ResolvedFrameFlow],
        frame_id: u32,
    ) -> Option<&'a ResolvedFrameFlow> {
        flows.iter().find(|r| r.frame_id == frame_id)
    }

    /// Create a fresh 1-page blank publication with a starter headline and body frame.
    pub fn new_blank(preset: PagePreset) -> Self {
        let (pw, ph) = preset.dimensions_pt();
        let guides = GuideConfig::default();
        let cols = guides.column_rects(pw, ph, false);
        let (mx, my, mw, _) = guides.margin_box(pw, ph, false);
        let c0 = cols[0];

        let mut p1 = Page::new_blank(1, "Page 1");
        p1.frames.push(Frame {
            id: 101,
            kind: FrameKind::Text,
            x: mx,
            y: my + 8,
            w: mw,
            h: 48,
            text: String::from("UNTITLED PUBLICATION"),
            style: TextStyle::Heading,
            align: TextAlign::Left,
            fill: None,
            stroke: None,
            text_color: Rgb::new(24, 24, 27),
            stroke_width_pt: 0,
            next_frame_id: None,
            motif: ImageMotif::PlaceholderCross,
        });
        p1.frames.push(Frame {
            id: 102,
            kind: FrameKind::Rule,
            x: mx,
            y: my + 60,
            w: mw,
            h: 4,
            text: String::new(),
            style: TextStyle::Body,
            align: TextAlign::Left,
            fill: None,
            stroke: Some(Rgb::new(190, 18, 60)),
            text_color: Rgb::new(190, 18, 60),
            stroke_width_pt: 2,
            next_frame_id: None,
            motif: ImageMotif::PlaceholderCross,
        });
        p1.frames.push(Frame {
            id: 103,
            kind: FrameKind::Text,
            x: c0.0,
            y: my + 74,
            w: c0.2,
            h: 220,
            text: String::from(
                "Start writing your story here. Add columns, link text frames for automatic overflow, and export to multi-page PDF 1.4 or SVG 1.1.",
            ),
            style: TextStyle::Body,
            align: TextAlign::Left,
            fill: None,
            stroke: None,
            text_color: Rgb::new(39, 39, 42),
            stroke_width_pt: 0,
            next_frame_id: None,
            motif: ImageMotif::PlaceholderCross,
        });

        Self {
            title: String::from("Untitled Publication"),
            author: String::from("DesignStudio Pro"),
            preset,
            guides,
            master: MasterPage::default(),
            pages: vec![p1],
            next_id: 200,
        }
    }

    /// Preloaded crisp 4-page **FreeModOS Editorial Magazine** showcase ready on boot:
    /// - Page 1: Cover Page (masthead, editorial hero graphic, callout pull-quote)
    /// - Page 2: Feature Spread Left (2-column linked story starting in Col 1 -> flowing to Col 2)
    /// - Page 3: Feature Spread Right (grid diagram graphic, linked continuation from Pg 2, sidebar)
    /// - Page 4: Spec Sheet Back Page (technical metrics bar chart, 2-column specs, colophon)
    pub fn showcase() -> Self {
        let preset = PagePreset::Magazine; // 540 x 720 pt
        let guides = GuideConfig::default();
        let master = MasterPage::default();

        // --- PAGE 1: COVER PAGE ---
        let mut p1 = Page::new_blank(1, "Cover");
        p1.paper_color = Rgb::new(252, 250, 246);
        p1.frames = vec![
            // Deep navy top masthead backdrop
            Frame {
                id: 101,
                kind: FrameKind::Shape,
                x: 42,
                y: 44,
                w: 460,
                h: 122,
                text: String::new(),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: Some(Rgb::new(22, 34, 58)),
                stroke: Some(Rgb::new(15, 23, 42)),
                text_color: Rgb::new(255, 255, 255),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            // Crimson issue pill
            Frame {
                id: 102,
                kind: FrameKind::Shape,
                x: 56,
                y: 54,
                w: 196,
                h: 22,
                text: String::from("ISSUE 05  |  EDITORIAL EDITION"),
                style: TextStyle::Caption,
                align: TextAlign::Center,
                fill: Some(Rgb::new(190, 18, 60)),
                stroke: None,
                text_color: Rgb::new(255, 250, 250),
                stroke_width_pt: 0,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            // Display Masthead
            Frame {
                id: 103,
                kind: FrameKind::Text,
                x: 56,
                y: 82,
                w: 432,
                h: 42,
                text: String::from("FREEMODOS DESIGN"),
                style: TextStyle::Display,
                align: TextAlign::Left,
                fill: None,
                stroke: None,
                text_color: Rgb::new(248, 250, 252),
                stroke_width_pt: 0,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            // Cover Subhead Deck
            Frame {
                id: 104,
                kind: FrameKind::Text,
                x: 56,
                y: 126,
                w: 432,
                h: 34,
                text: String::from(
                    "Native Rust Desktop Publishing & Editorial Layout",
                ),
                style: TextStyle::Subhead,
                align: TextAlign::Left,
                fill: None,
                stroke: None,
                text_color: Rgb::new(203, 213, 225),
                stroke_width_pt: 0,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            // Hero Editorial Artwork Placeholder
            Frame {
                id: 105,
                kind: FrameKind::ImagePlaceholder,
                x: 42,
                y: 180,
                w: 460,
                h: 288,
                text: String::from("COVER FEATURE: PURE-INTEGER VECTOR PUBLISHING ARCHITECTURE"),
                style: TextStyle::Caption,
                align: TextAlign::Left,
                fill: Some(Rgb::new(238, 242, 248)),
                stroke: Some(Rgb::new(30, 58, 95)),
                text_color: Rgb::new(30, 41, 59),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::EditorialHero,
            },
            // Cover Feature Pull-Quote Callout
            Frame {
                id: 106,
                kind: FrameKind::PullQuote,
                x: 42,
                y: 484,
                w: 460,
                h: 112,
                text: String::from(
                    "Print-grade multi-page spreads, linked text columns, master folios, and standards-compliant PDF 1.4 inside a 64 KiB bare-metal stack.",
                ),
                style: TextStyle::PullQuote,
                align: TextAlign::Left,
                fill: Some(Rgb::new(248, 241, 238)),
                stroke: Some(Rgb::new(190, 18, 60)),
                text_color: Rgb::new(30, 41, 59),
                stroke_width_pt: 2,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            // Cover Accent Rule
            Frame {
                id: 107,
                kind: FrameKind::Rule,
                x: 42,
                y: 610,
                w: 460,
                h: 4,
                text: String::new(),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: None,
                stroke: Some(Rgb::new(190, 18, 60)),
                text_color: Rgb::new(190, 18, 60),
                stroke_width_pt: 2,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            // Cover Highlights Strip
            Frame {
                id: 108,
                kind: FrameKind::Text,
                x: 42,
                y: 620,
                w: 460,
                h: 44,
                text: String::from(
                    "INSIDE: 02 Feature Spread  |  03 Grid & Linked Flow  |  04 Spec Sheet",
                ),
                style: TextStyle::Caption,
                align: TextAlign::Center,
                fill: None,
                stroke: None,
                text_color: Rgb::new(71, 85, 105),
                stroke_width_pt: 0,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
        ];

        // --- PAGE 2: FEATURE SPREAD LEFT (VERSO) ---
        // Verso margins: outer left=38, inner right=42 -> usable x=38..498 (w=460), 2 cols of 221pt + 18pt gutter
        // Col 1: x=38, w=221 | Col 2: x=277, w=221
        let mut p2 = Page::new_blank(2, "Feature Left");
        p2.frames = vec![
            Frame {
                id: 201,
                kind: FrameKind::Text,
                x: 38,
                y: 48,
                w: 460,
                h: 58,
                text: String::from("PRECISION GRIDS &\nLINKED TYPOGRAPHY"),
                style: TextStyle::Heading,
                align: TextAlign::Left,
                fill: None,
                stroke: None,
                text_color: Rgb::new(24, 24, 27),
                stroke_width_pt: 0,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            Frame {
                id: 202,
                kind: FrameKind::Text,
                x: 38,
                y: 108,
                w: 460,
                h: 42,
                text: String::from(
                    "How DesignStudio Pro threads editorial prose across columns and facing spreads with deterministic pure-integer metrics.",
                ),
                style: TextStyle::Subhead,
                align: TextAlign::Left,
                fill: None,
                stroke: None,
                text_color: Rgb::new(190, 18, 60),
                stroke_width_pt: 0,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            Frame {
                id: 205,
                kind: FrameKind::Rule,
                x: 38,
                y: 156,
                w: 460,
                h: 4,
                text: String::new(),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: None,
                stroke: Some(Rgb::new(30, 58, 95)),
                text_color: Rgb::new(30, 58, 95),
                stroke_width_pt: 2,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            // Linked Text Frame #203 (Column 1) -> flows seamlessly into #204 (Column 2) -> #302 (Page 3)!
            Frame {
                id: 203,
                kind: FrameKind::Text,
                x: 38,
                y: 170,
                w: 221,
                h: 492,
                text: String::from(
                    "Modern desktop publishing relies on disciplined modular grids. Rather than treating every paragraph as an isolated block, editorial designers construct columns governed by margins, gutters, and shared master pages.\n\nIn DesignStudio Pro, every text frame participates in an explicit overflow chain. When a journalist expands a feature story or a layout artist tightens a column height to make room for an illustration, the remaining prose automatically pours into the next linked frame across the gutter or straight onto the facing right-hand page.\n\nBecause the layout engine operates in exact PDF points using pure integer arithmetic, every line break remains identical across the live FreeModOS uitk canvas, multi-page PDF 1.4 print files, SVG 1.1 vector proofs, and raster PNG previews.\n\nMaster Pages guarantee visual cohesion across long publications. Running headers, publication footers, accent rules, and auto-numbered folios update automatically whenever pages are added, duplicated, or reordered.\n\nFacing-page Spread View mirrors inner spine margins against outer trim margins so editors inspect two-page rhythm exactly as readers turn the printed magazine.\n\nFor automated workflows and accessibility, every frame, typography preset, alignment control, color swatch, and export pipeline is exposed through the native FreeModOS semantic tree without fragile screen coordinates.\n\nPress-ready output stays strictly self-contained. Vector text, crisp hairline rules, pull-quote callouts, and structured placeholder illustrations emit directly into FlateDecode PDF 1.4 streams without external runtime dependencies.\n\nOptional bleed frames and four-corner registration crop marks prepare any magazine, brochure, product catalog, or technical dossier for immediate print production while lossless .dpub JSON files keep every frame, style, and link editable.",
                ),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: None,
                stroke: Some(Rgb::new(226, 232, 240)),
                text_color: Rgb::new(39, 39, 42),
                stroke_width_pt: 1,
                next_frame_id: Some(204),
                motif: ImageMotif::PlaceholderCross,
            },
            // Linked Text Frame #204 (Column 2 top) -> continues from #203 and overflows into #302 on Page 3!
            Frame {
                id: 204,
                kind: FrameKind::Text,
                x: 277,
                y: 170,
                w: 221,
                h: 318,
                text: String::new(),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: None,
                stroke: Some(Rgb::new(226, 232, 240)),
                text_color: Rgb::new(39, 39, 42),
                stroke_width_pt: 1,
                next_frame_id: Some(302),
                motif: ImageMotif::PlaceholderCross,
            },
            // Editorial Pull-Quote below Column 2
            Frame {
                id: 206,
                kind: FrameKind::PullQuote,
                x: 277,
                y: 504,
                w: 221,
                h: 158,
                text: String::from(
                    "Great typography disappears into pure reading flow when grids, gutters, and master folios work in harmony.",
                ),
                style: TextStyle::PullQuote,
                align: TextAlign::Left,
                fill: Some(Rgb::new(241, 245, 249)),
                stroke: Some(Rgb::new(15, 118, 110)),
                text_color: Rgb::new(15, 23, 42),
                stroke_width_pt: 2,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
        ];

        // --- PAGE 3: FEATURE SPREAD RIGHT (RECTO) ---
        // Recto margins: inner left=42, outer right=38 -> usable x=42..502 (w=460)
        // Col 1: x=42, w=221 | Col 2: x=281, w=221
        let mut p3 = Page::new_blank(3, "Feature Right");
        p3.frames = vec![
            Frame {
                id: 301,
                kind: FrameKind::ImagePlaceholder,
                x: 42,
                y: 48,
                w: 460,
                h: 226,
                text: String::from("FIG 2. FACING-PAGE MIRROR MARGINS, COLUMN GUIDES & CROP MARKS"),
                style: TextStyle::Caption,
                align: TextAlign::Left,
                fill: Some(Rgb::new(241, 245, 249)),
                stroke: Some(Rgb::new(15, 118, 110)),
                text_color: Rgb::new(30, 41, 59),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::GridDiagram,
            },
            // Linked Text Frame #302 (Column 1) -> receives cross-page overflow from #204!
            Frame {
                id: 302,
                kind: FrameKind::Text,
                x: 42,
                y: 290,
                w: 221,
                h: 372,
                text: String::new(),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: None,
                stroke: Some(Rgb::new(226, 232, 240)),
                text_color: Rgb::new(39, 39, 42),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            // Sidebar Feature Box (Column 2)
            Frame {
                id: 303,
                kind: FrameKind::Shape,
                x: 281,
                y: 290,
                w: 221,
                h: 34,
                text: String::from("PREPRESS CHECKLIST"),
                style: TextStyle::Subhead,
                align: TextAlign::Center,
                fill: Some(Rgb::new(30, 58, 95)),
                stroke: None,
                text_color: Rgb::new(255, 255, 255),
                stroke_width_pt: 0,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            Frame {
                id: 304,
                kind: FrameKind::Text,
                x: 281,
                y: 326,
                w: 221,
                h: 274,
                text: String::from(
                    "1. Master Pages\nShared running headers, footers, and auto-numbered folios across every sheet.\n\n2. Linked Text Chains\nAutomatic multi-column and cross-page text reflow with overset indicators.\n\n3. Print & Web Export\nVector PDF 1.4 with optional crop marks, clean SVG 1.1 spreads, and PNG proofs.\n\n4. Native Persistence\nLossless .dpub JSON layout round-trip inside /home.",
                ),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: Some(Rgb::new(245, 240, 230)),
                stroke: Some(Rgb::new(217, 119, 6)),
                text_color: Rgb::new(39, 39, 42),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            Frame {
                id: 305,
                kind: FrameKind::Rule,
                x: 281,
                y: 614,
                w: 221,
                h: 4,
                text: String::new(),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: None,
                stroke: Some(Rgb::new(217, 119, 6)),
                text_color: Rgb::new(217, 119, 6),
                stroke_width_pt: 2,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            Frame {
                id: 306,
                kind: FrameKind::Text,
                x: 281,
                y: 624,
                w: 221,
                h: 38,
                text: String::from("Tip: Toggle Spread View (Ctrl+M) to inspect Pages 2-3 side by side."),
                style: TextStyle::Caption,
                align: TextAlign::Left,
                fill: None,
                stroke: None,
                text_color: Rgb::new(100, 116, 139),
                stroke_width_pt: 0,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
        ];

        // --- PAGE 4: SPEC SHEET BACK PAGE ---
        let mut p4 = Page::new_blank(4, "Spec Sheet");
        p4.frames = vec![
            Frame {
                id: 401,
                kind: FrameKind::Shape,
                x: 38,
                y: 48,
                w: 460,
                h: 56,
                text: String::from("DESIGNSTUDIO PRO  |  SPEC SHEET"),
                style: TextStyle::Heading,
                align: TextAlign::Center,
                fill: Some(Rgb::new(24, 24, 27)),
                stroke: Some(Rgb::new(190, 18, 60)),
                text_color: Rgb::new(250, 250, 250),
                stroke_width_pt: 2,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            Frame {
                id: 402,
                kind: FrameKind::ImagePlaceholder,
                x: 38,
                y: 118,
                w: 460,
                h: 192,
                text: String::from("FIG 3. VECTOR EXPORT PIPELINE & 64 KIB STACK BUDGET PROFILE"),
                style: TextStyle::Caption,
                align: TextAlign::Left,
                fill: Some(Rgb::new(248, 250, 252)),
                stroke: Some(Rgb::new(30, 58, 95)),
                text_color: Rgb::new(30, 41, 59),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::BarChart,
            },
            Frame {
                id: 403,
                kind: FrameKind::Text,
                x: 38,
                y: 326,
                w: 221,
                h: 224,
                text: String::from(
                    "LAYOUT ENGINE\n- Presets: A4, Letter, Magazine\n- Facing-page Spread & Single view\n- Master headers, footers & folios\n- 1, 2, or 3 column grid + gutter\n- Bleed & printer crop marks\n- Interactive drag & resize handles\n- 24-level Undo / Redo history",
                ),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: Some(Rgb::new(248, 250, 252)),
                stroke: Some(Rgb::new(203, 213, 225)),
                text_color: Rgb::new(30, 41, 59),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            Frame {
                id: 404,
                kind: FrameKind::Text,
                x: 277,
                y: 326,
                w: 221,
                h: 224,
                text: String::from(
                    "FORMATS & PLATFORM\n- Multi-page Vector PDF 1.4 (.pdf)\n- Standards SVG 1.1 spreads (.svg)\n- Crisp PNG raster proofs (.png)\n- Lossless .dpub JSON save/load\n- 5 Frame types + linked text flow\n- 6 Typography styles + L/C/R align\n- 100% MIT native no_std Rust",
                ),
                style: TextStyle::Body,
                align: TextAlign::Left,
                fill: Some(Rgb::new(248, 250, 252)),
                stroke: Some(Rgb::new(203, 213, 225)),
                text_color: Rgb::new(30, 41, 59),
                stroke_width_pt: 1,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
            Frame {
                id: 405,
                kind: FrameKind::PullQuote,
                x: 38,
                y: 566,
                w: 460,
                h: 94,
                text: String::from(
                    "Published natively with DesignStudio Pro on FreeModOS. 100% original MIT-licensed Rust desktop publishing.",
                ),
                style: TextStyle::PullQuote,
                align: TextAlign::Left,
                fill: Some(Rgb::new(245, 240, 230)),
                stroke: Some(Rgb::new(190, 18, 60)),
                text_color: Rgb::new(24, 24, 27),
                stroke_width_pt: 2,
                next_frame_id: None,
                motif: ImageMotif::PlaceholderCross,
            },
        ];

        Self {
            title: String::from("FreeModOS Editorial Magazine"),
            author: String::from("DesignStudio Pro"),
            preset,
            guides,
            master,
            pages: vec![p1, p2, p3, p4],
            next_id: 500,
        }
    }
}
