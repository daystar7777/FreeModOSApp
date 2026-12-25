//! Core presentation data model for DeckStudio Pro.
//!
//! 100% original MIT-licensed `no_std + alloc` presentation model using exact
//! integer 16:9 logical coordinates (`960 x 540`, where `1 unit = 12,700 EMU = 1 pt`).

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use gui_core::Color;
use studio_io::PdfColor;

/// Logical 16:9 widescreen slide dimensions (`1 unit = 12,700 EMU = 1 PDF point`).
pub const SLIDE_W: i32 = 960;
pub const SLIDE_H: i32 = 540;

/// Exact ECMA-376 Widescreen 16:9 EMU dimensions (`13.333 in x 7.5 in`).
pub const EMU_PER_UNIT: i64 = 12_700;
pub const EMU_SLIDE_W: i64 = (SLIDE_W as i64) * EMU_PER_UNIT; // 12_192_000
pub const EMU_SLIDE_H: i64 = (SLIDE_H as i64) * EMU_PER_UNIT; //  6_858_000

/// Pack RGB channels into `0x00RRGGBB`.
#[inline]
pub const fn xrgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
pub const fn to_gui_color(c: u32) -> Color {
    Color::from_xrgb_u32(c)
}

#[inline]
pub const fn to_pdf_color(c: u32) -> PdfColor {
    PdfColor::from_xrgb(c)
}

/// Format `0x00RRGGBB` as uppercase 6-digit hex string for OOXML `<a:srgbClr val="..."/>`.
pub fn to_hex6(c: u32) -> String {
    format!("{:06X}", c & 0x00FF_FFFF)
}

/// Parse 6-digit hex color string (with optional leading `#`) into `0x00RRGGBB`.
pub fn parse_hex6(s: &str) -> Option<u32> {
    let trimmed = s.trim().trim_start_matches('#');
    if trimmed.len() == 6 {
        u32::from_str_radix(trimmed, 16).ok()
    } else {
        None
    }
}

/// Perceived luminance in `0..=255` (exact integer approximation).
#[inline]
pub const fn luma(c: u32) -> u32 {
    let r = (c >> 16) & 0xFF;
    let g = (c >> 8) & 0xFF;
    let b = c & 0xFF;
    (r * 77 + g * 150 + b * 29) >> 8
}

/// Five curated executive slide themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeKind {
    MidnightPro,
    CleanPaper,
    CorporateBlue,
    EmeraldTech,
    WarmSunset,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 5] = [
        Self::MidnightPro,
        Self::CleanPaper,
        Self::CorporateBlue,
        Self::EmeraldTech,
        Self::WarmSunset,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::MidnightPro => "Midnight Pro",
            Self::CleanPaper => "Clean Paper",
            Self::CorporateBlue => "Corporate Blue",
            Self::EmeraldTech => "Emerald Tech",
            Self::WarmSunset => "Warm Sunset",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::MidnightPro => Self::CleanPaper,
            Self::CleanPaper => Self::CorporateBlue,
            Self::CorporateBlue => Self::EmeraldTech,
            Self::EmeraldTech => Self::WarmSunset,
            Self::WarmSunset => Self::MidnightPro,
        }
    }

    pub const fn palette(self) -> ThemePalette {
        match self {
            Self::MidnightPro => ThemePalette {
                name: "Midnight Pro",
                bg: xrgb(15, 23, 42),
                surface: xrgb(30, 41, 59),
                surface_alt: xrgb(22, 33, 52),
                accent: xrgb(56, 189, 248),
                accent2: xrgb(245, 158, 11),
                text: xrgb(248, 250, 252),
                muted: xrgb(148, 163, 184),
                border: xrgb(51, 65, 85),
                header_bg: xrgb(2, 132, 199),
                header_fg: xrgb(255, 255, 255),
                on_accent: xrgb(15, 23, 42),
            },
            Self::CleanPaper => ThemePalette {
                name: "Clean Paper",
                bg: xrgb(248, 250, 252),
                surface: xrgb(255, 255, 255),
                surface_alt: xrgb(241, 245, 249),
                accent: xrgb(37, 99, 235),
                accent2: xrgb(13, 148, 136),
                text: xrgb(15, 23, 42),
                muted: xrgb(71, 85, 105),
                border: xrgb(203, 213, 225),
                header_bg: xrgb(30, 64, 175),
                header_fg: xrgb(255, 255, 255),
                on_accent: xrgb(255, 255, 255),
            },
            Self::CorporateBlue => ThemePalette {
                name: "Corporate Blue",
                bg: xrgb(239, 246, 255),
                surface: xrgb(255, 255, 255),
                surface_alt: xrgb(219, 234, 254),
                accent: xrgb(30, 58, 138),
                accent2: xrgb(2, 132, 199),
                text: xrgb(15, 23, 42),
                muted: xrgb(51, 65, 85),
                border: xrgb(147, 197, 253),
                header_bg: xrgb(30, 58, 138),
                header_fg: xrgb(255, 255, 255),
                on_accent: xrgb(255, 255, 255),
            },
            Self::EmeraldTech => ThemePalette {
                name: "Emerald Tech",
                bg: xrgb(9, 28, 26),
                surface: xrgb(17, 45, 42),
                surface_alt: xrgb(13, 36, 33),
                accent: xrgb(16, 185, 129),
                accent2: xrgb(52, 211, 153),
                text: xrgb(236, 253, 245),
                muted: xrgb(153, 213, 201),
                border: xrgb(31, 78, 72),
                header_bg: xrgb(5, 150, 105),
                header_fg: xrgb(255, 255, 255),
                on_accent: xrgb(6, 28, 22),
            },
            Self::WarmSunset => ThemePalette {
                name: "Warm Sunset",
                bg: xrgb(30, 20, 18),
                surface: xrgb(48, 32, 28),
                surface_alt: xrgb(39, 26, 22),
                accent: xrgb(234, 88, 12),
                accent2: xrgb(245, 158, 11),
                text: xrgb(255, 247, 237),
                muted: xrgb(214, 184, 168),
                border: xrgb(92, 58, 48),
                header_bg: xrgb(194, 65, 12),
                header_fg: xrgb(255, 255, 255),
                on_accent: xrgb(255, 247, 237),
            },
        }
    }

    pub fn from_bg_color(bg: u32) -> Self {
        let r = ((bg >> 16) & 0xFF) as i32;
        let g = ((bg >> 8) & 0xFF) as i32;
        let b = (bg & 0xFF) as i32;
        let mut best = Self::MidnightPro;
        let mut best_dist = i32::MAX;
        for t in Self::ALL {
            let p = t.palette().bg;
            let pr = ((p >> 16) & 0xFF) as i32;
            let pg = ((p >> 8) & 0xFF) as i32;
            let pb = (p & 0xFF) as i32;
            let d = (r - pr).abs() + (g - pg).abs() + (b - pb).abs();
            if d < best_dist {
                best_dist = d;
                best = t;
            }
        }
        best
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub name: &'static str,
    pub bg: u32,
    pub surface: u32,
    pub surface_alt: u32,
    pub accent: u32,
    pub accent2: u32,
    pub text: u32,
    pub muted: u32,
    pub border: u32,
    pub header_bg: u32,
    pub header_fg: u32,
    pub on_accent: u32,
}

impl ThemePalette {
    /// Six curated inspector swatches matching the active theme.
    pub const fn swatches(self) -> [u32; 6] {
        [
            self.accent,
            self.accent2,
            self.text,
            self.surface,
            xrgb(239, 68, 68),
            xrgb(16, 185, 129),
        ]
    }
}

/// Five one-click slide layout presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutKind {
    TitleCover,
    TitleBullets,
    TwoColumn,
    KpiMetrics,
    DataTable,
}

impl LayoutKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::TitleCover => "Title Cover",
            Self::TitleBullets => "Title & Bullets",
            Self::TwoColumn => "Two Column",
            Self::KpiMetrics => "KPI Metrics",
            Self::DataTable => "Data Table",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::TitleCover => Self::TitleBullets,
            Self::TitleBullets => Self::TwoColumn,
            Self::TwoColumn => Self::KpiMetrics,
            Self::KpiMetrics => Self::DataTable,
            Self::DataTable => Self::TitleCover,
        }
    }
}

/// Preset OOXML DrawingML shape geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Rect,
    RoundRect,
    Ellipse,
    Arrow,
}

impl ShapeKind {
    pub const fn ooxml_prst(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::RoundRect => "roundRect",
            Self::Ellipse => "ellipse",
            Self::Arrow => "rightArrow",
        }
    }

    pub fn from_ooxml_prst(prst: &str) -> Self {
        match prst {
            "roundRect" | "snipRoundRect" | "round2SameRect" => Self::RoundRect,
            "ellipse" | "oval" => Self::Ellipse,
            "rightArrow" | "leftArrow" | "upArrow" | "downArrow" | "bentArrow" | "chevron" => {
                Self::Arrow
            }
            _ => Self::Rect,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Rect => "Rect",
            Self::RoundRect => "Rounded",
            Self::Ellipse => "Ellipse",
            Self::Arrow => "Arrow",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Rect => Self::RoundRect,
            Self::RoundRect => Self::Ellipse,
            Self::Ellipse => Self::Arrow,
            Self::Arrow => Self::Rect,
        }
    }
}

/// Semantic typography role of a TextBox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    Title,
    Subtitle,
    Bullets,
    Body,
}

impl TextRole {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Subtitle => "Subtitle",
            Self::Bullets => "Bullets",
            Self::Body => "Body",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Title => Self::Subtitle,
            Self::Subtitle => Self::Bullets,
            Self::Bullets => Self::Body,
            Self::Body => Self::Title,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElementKind {
    TextBox {
        text: String,
        role: TextRole,
        font_size: u16,
        bold: bool,
        color: u32,
        fill: Option<u32>,
        border: Option<u32>,
    },
    Shape {
        shape: ShapeKind,
        fill: u32,
        stroke: Option<u32>,
        label: String,
        label_color: u32,
        font_size: u16,
        bold: bool,
    },
    Table {
        rows: Vec<Vec<String>>,
        header_bg: u32,
        header_fg: u32,
        cell_bg: u32,
        cell_alt_bg: u32,
        cell_fg: u32,
        border: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideElement {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub kind: ElementKind,
}

impl SlideElement {
    pub fn contains_logical(&self, lx: i32, ly: i32) -> bool {
        lx >= self.x && lx < self.x + self.w && ly >= self.y && ly < self.y + self.h
    }

    pub fn clamp_to_slide(&mut self) {
        self.w = self.w.clamp(40, SLIDE_W);
        self.h = self.h.clamp(24, SLIDE_H);
        self.x = self.x.clamp(0, SLIDE_W - self.w);
        self.y = self.y.clamp(0, SLIDE_H - self.h);
    }

    /// Plain editable text representation of this element (for inspector & semantic textbox).
    pub fn text_value(&self) -> String {
        match &self.kind {
            ElementKind::TextBox { text, .. } => text.clone(),
            ElementKind::Shape { label, .. } => label.clone(),
            ElementKind::Table { rows, .. } => rows
                .iter()
                .map(|r| r.join(" | "))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }

    /// Replace this element's text content (parses `|`-delimited rows for `Table`).
    pub fn set_text_value(&mut self, value: &str) {
        match &mut self.kind {
            ElementKind::TextBox { text, .. } => {
                *text = String::from(value);
            }
            ElementKind::Shape { label, .. } => {
                *label = String::from(value);
            }
            ElementKind::Table { rows, .. } => {
                let mut parsed: Vec<Vec<String>> = value
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .map(|line| {
                        line.split('|')
                            .map(|cell| String::from(cell.trim()))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                if parsed.is_empty() {
                    parsed.push(vec![String::from("Header 1"), String::from("Header 2")]);
                }
                let max_cols = parsed.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
                for row in &mut parsed {
                    while row.len() < max_cols {
                        row.push(String::new());
                    }
                }
                *rows = parsed;
            }
        }
    }

    pub fn short_label(&self) -> String {
        match &self.kind {
            ElementKind::TextBox { role, text, .. } => {
                let first = text.lines().next().unwrap_or("").trim();
                if first.is_empty() {
                    format!("{}", role.label())
                } else {
                    format!("{}: {}", role.label(), first)
                }
            }
            ElementKind::Shape { shape, label, .. } => {
                let first = label.lines().next().unwrap_or("").trim();
                if first.is_empty() {
                    format!("Shape ({})", shape.label())
                } else {
                    format!("{}: {}", shape.label(), first)
                }
            }
            ElementKind::Table { rows, .. } => {
                let r = rows.len();
                let c = rows.first().map(|row| row.len()).unwrap_or(0);
                format!("Table ({r}x{c})")
            }
        }
    }

    pub fn font_size(&self) -> u16 {
        match &self.kind {
            ElementKind::TextBox { font_size, .. } => *font_size,
            ElementKind::Shape { font_size, .. } => *font_size,
            ElementKind::Table { .. } => 13,
        }
    }

    pub fn adjust_font_size(&mut self, delta: i32) {
        match &mut self.kind {
            ElementKind::TextBox { font_size, .. } | ElementKind::Shape { font_size, .. } => {
                let next = (*font_size as i32 + delta).clamp(10, 48);
                *font_size = next as u16;
            }
            ElementKind::Table { .. } => {}
        }
    }

    pub fn is_bold(&self) -> bool {
        match &self.kind {
            ElementKind::TextBox { bold, .. } | ElementKind::Shape { bold, .. } => *bold,
            ElementKind::Table { .. } => true,
        }
    }

    pub fn toggle_bold(&mut self) {
        match &mut self.kind {
            ElementKind::TextBox { bold, .. } | ElementKind::Shape { bold, .. } => {
                *bold = !*bold;
            }
            ElementKind::Table { .. } => {}
        }
    }

    pub fn cycle_style(&mut self) {
        match &mut self.kind {
            ElementKind::TextBox { role, .. } => {
                *role = role.next();
            }
            ElementKind::Shape { shape, .. } => {
                *shape = shape.next();
            }
            ElementKind::Table { rows, .. } => {
                // Append a new row (up to 8 rows)
                if rows.len() < 8 {
                    let cols = rows.first().map(|r| r.len()).unwrap_or(3).max(1);
                    let idx = rows.len();
                    let mut new_row = Vec::with_capacity(cols);
                    for c in 0..cols {
                        new_row.push(format!("Item {idx}.{}", c + 1));
                    }
                    rows.push(new_row);
                }
            }
        }
    }

    pub fn apply_color(&mut self, color: u32) {
        match &mut self.kind {
            ElementKind::TextBox { color: fg, .. } => *fg = color,
            ElementKind::Shape {
                fill, label_color, ..
            } => {
                *fill = color;
                *label_color = if luma(color) > 155 {
                    xrgb(15, 23, 42)
                } else {
                    xrgb(248, 250, 252)
                };
            }
            ElementKind::Table {
                header_bg,
                header_fg,
                ..
            } => {
                *header_bg = color;
                *header_fg = if luma(color) > 155 {
                    xrgb(15, 23, 42)
                } else {
                    xrgb(255, 255, 255)
                };
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slide {
    pub id: u32,
    pub layout: LayoutKind,
    pub bg_color: u32,
    pub elements: Vec<SlideElement>,
    pub notes: String,
}

impl Slide {
    /// Extract a clean human-readable title for filmstrip & semantic summaries.
    pub fn title_text(&self) -> String {
        for el in &self.elements {
            if let ElementKind::TextBox {
                role: TextRole::Title,
                text,
                ..
            } = &el.kind
            {
                let first = text.lines().next().unwrap_or("").trim();
                if !first.is_empty() {
                    return first.to_string();
                }
            }
        }
        for el in &self.elements {
            let txt = el.text_value();
            let first = txt.lines().next().unwrap_or("").trim();
            if !first.is_empty() {
                return first.to_string();
            }
        }
        String::from("Untitled Slide")
    }

    /// Plain summary of all text on this slide (for semantic `Role::Document`).
    pub fn content_summary(&self) -> String {
        let mut parts = Vec::new();
        for el in &self.elements {
            let t = el.text_value();
            let first = t.lines().next().unwrap_or("").trim();
            if !first.is_empty() {
                parts.push(String::from(first));
            }
        }
        if parts.is_empty() {
            format!("{} ({} elements)", self.layout.name(), self.elements.len())
        } else {
            parts.join(" | ")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deck {
    pub title: String,
    pub author: String,
    pub theme: ThemeKind,
    pub slides: Vec<Slide>,
    pub next_id: u32,
}

impl Deck {
    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        id
    }

    /// Create a fresh 1-slide cover deck using the given theme.
    pub fn new_blank(theme: ThemeKind) -> Self {
        let mut deck = Self {
            title: String::from("Untitled Presentation"),
            author: String::from("DeckStudio Pro"),
            theme,
            slides: Vec::new(),
            next_id: 1,
        };
        let slide = deck.build_layout_slide(LayoutKind::TitleCover, 1);
        deck.slides.push(slide);
        deck
    }

    /// Built-in vibrant 4-slide executive showcase deck shown on launch.
    pub fn showcase() -> Self {
        let theme = ThemeKind::MidnightPro;
        let pal = theme.palette();
        let mut deck = Self {
            title: String::from("FreeModOS Studio Deck"),
            author: String::from("DeckStudio Pro"),
            theme,
            slides: Vec::new(),
            next_id: 1,
        };

        // --- Slide 1: Executive Title Cover ---
        let s1_id = deck.alloc_id();
        let s1 = Slide {
            id: s1_id,
            layout: LayoutKind::TitleCover,
            bg_color: pal.bg,
            elements: vec![
                SlideElement {
                    id: deck.alloc_id(),
                    x: 0,
                    y: 0,
                    w: 18,
                    h: SLIDE_H,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::Rect,
                        fill: pal.accent,
                        stroke: None,
                        label: String::new(),
                        label_color: pal.on_accent,
                        font_size: 12,
                        bold: false,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 72,
                    y: 78,
                    w: 224,
                    h: 36,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::RoundRect,
                        fill: pal.accent2,
                        stroke: None,
                        label: String::from("DECKSTUDIO PRO v1.0"),
                        label_color: xrgb(15, 23, 42),
                        font_size: 13,
                        bold: true,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 72,
                    y: 146,
                    w: 816,
                    h: 112,
                    kind: ElementKind::TextBox {
                        text: String::from("FreeModOS Studio Deck"),
                        role: TextRole::Title,
                        font_size: 40,
                        bold: true,
                        color: pal.text,
                        fill: None,
                        border: None,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 72,
                    y: 266,
                    w: 760,
                    h: 72,
                    kind: ElementKind::TextBox {
                        text: String::from(
                            "Native OOXML .pptx Presentation Studio, Layout Engine & Presenter",
                        ),
                        role: TextRole::Subtitle,
                        font_size: 20,
                        bold: false,
                        color: pal.muted,
                        fill: None,
                        border: None,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 72,
                    y: 382,
                    w: 320,
                    h: 76,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::RoundRect,
                        fill: pal.surface,
                        stroke: Some(pal.border),
                        label: String::from("16:9 Widescreen OOXML\nPowerPoint & LibreOffice Ready"),
                        label_color: pal.accent,
                        font_size: 14,
                        bold: true,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 420,
                    y: 398,
                    w: 116,
                    h: 44,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::Arrow,
                        fill: pal.accent,
                        stroke: None,
                        label: String::from("F5"),
                        label_color: pal.on_accent,
                        font_size: 15,
                        bold: true,
                    },
                },
            ],
            notes: String::from(
                "Welcome to DeckStudio Pro on FreeModOS. Press F5 to start fullscreen Presenter Mode, or click any element on the canvas to edit.",
            ),
        };
        deck.slides.push(s1);

        // --- Slide 2: Architecture & Key Bullets ---
        let s2_id = deck.alloc_id();
        let s2 = Slide {
            id: s2_id,
            layout: LayoutKind::TitleBullets,
            bg_color: pal.bg,
            elements: vec![
                SlideElement {
                    id: deck.alloc_id(),
                    x: 56,
                    y: 36,
                    w: 848,
                    h: 64,
                    kind: ElementKind::TextBox {
                        text: String::from("Architecture & Key Capabilities"),
                        role: TextRole::Title,
                        font_size: 30,
                        bold: true,
                        color: pal.text,
                        fill: None,
                        border: None,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 56,
                    y: 102,
                    w: 180,
                    h: 6,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::Rect,
                        fill: pal.accent,
                        stroke: None,
                        label: String::new(),
                        label_color: pal.on_accent,
                        font_size: 10,
                        bold: false,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 56,
                    y: 132,
                    w: 540,
                    h: 344,
                    kind: ElementKind::TextBox {
                        text: String::from(
                            "Full ECMA-376 OOXML .pptx reader and writer\n64 KiB bare-metal stack-safe zero-float engine\nCurated themes, 5 instant layouts, and live shapes\nMulti-page 16:9 vector PDF 1.4 export\nOS-Native Semantic UI for keyboard and agent control",
                        ),
                        role: TextRole::Bullets,
                        font_size: 18,
                        bold: false,
                        color: pal.text,
                        fill: Some(pal.surface),
                        border: Some(pal.border),
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 626,
                    y: 132,
                    w: 278,
                    h: 162,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::RoundRect,
                        fill: pal.surface,
                        stroke: Some(pal.accent),
                        label: String::from("Zero-Float Integer\nRenderer\n960 x 540 Stage"),
                        label_color: pal.accent,
                        font_size: 16,
                        bold: true,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 626,
                    y: 314,
                    w: 278,
                    h: 162,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::Ellipse,
                        fill: pal.header_bg,
                        stroke: Some(pal.accent),
                        label: String::from("MIT Licensed\n100% Native Rust"),
                        label_color: pal.header_fg,
                        font_size: 15,
                        bold: true,
                    },
                },
            ],
            notes: String::from(
                "Highlight that every ZIP/XML/PDF pipeline is strictly heap-allocated and verified against python-pptx and pypdf.",
            ),
        };
        deck.slides.push(s2);

        // --- Slide 3: Performance KPI Metrics ---
        let s3_id = deck.alloc_id();
        let s3 = Slide {
            id: s3_id,
            layout: LayoutKind::KpiMetrics,
            bg_color: pal.bg,
            elements: vec![
                SlideElement {
                    id: deck.alloc_id(),
                    x: 56,
                    y: 36,
                    w: 848,
                    h: 64,
                    kind: ElementKind::TextBox {
                        text: String::from("Performance & Engineering KPIs"),
                        role: TextRole::Title,
                        font_size: 30,
                        bold: true,
                        color: pal.text,
                        fill: None,
                        border: None,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 56,
                    y: 136,
                    w: 264,
                    h: 210,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::RoundRect,
                        fill: pal.surface,
                        stroke: Some(pal.accent),
                        label: String::from("< 12 ms\n\nFrame Paint Latency"),
                        label_color: pal.accent,
                        font_size: 20,
                        bold: true,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 348,
                    y: 136,
                    w: 264,
                    h: 210,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::RoundRect,
                        fill: pal.surface,
                        stroke: Some(pal.accent2),
                        label: String::from("100%\n\nOOXML .pptx Spec"),
                        label_color: pal.accent2,
                        font_size: 20,
                        bold: true,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 640,
                    y: 136,
                    w: 264,
                    h: 210,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::RoundRect,
                        fill: pal.surface,
                        stroke: Some(xrgb(16, 185, 129)),
                        label: String::from("64 KiB\n\nBare-Metal Stack"),
                        label_color: xrgb(52, 211, 153),
                        font_size: 20,
                        bold: true,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 56,
                    y: 382,
                    w: 848,
                    h: 96,
                    kind: ElementKind::TextBox {
                        text: String::from(
                            "Every generated .pptx preserves exact 16:9 widescreen dimensions (12192000 x 6858000 EMU), rich text runs, preset vector shapes, tables, and speaker notes.",
                        ),
                        role: TextRole::Body,
                        font_size: 16,
                        bold: false,
                        color: pal.muted,
                        fill: Some(pal.surface_alt),
                        border: Some(pal.border),
                    },
                },
            ],
            notes: String::from(
                "Walk through the three KPI pillars: responsive frame times, 100% standards compliance, and strict bare-metal stack discipline.",
            ),
        };
        deck.slides.push(s3);

        // --- Slide 4: Comparison Table & Speaker Notes ---
        let s4_id = deck.alloc_id();
        let s4 = Slide {
            id: s4_id,
            layout: LayoutKind::DataTable,
            bg_color: pal.bg,
            elements: vec![
                SlideElement {
                    id: deck.alloc_id(),
                    x: 56,
                    y: 34,
                    w: 848,
                    h: 60,
                    kind: ElementKind::TextBox {
                        text: String::from("Office Suite Compatibility Matrix"),
                        role: TextRole::Title,
                        font_size: 28,
                        bold: true,
                        color: pal.text,
                        fill: None,
                        border: None,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 56,
                    y: 112,
                    w: 848,
                    h: 288,
                    kind: ElementKind::Table {
                        rows: vec![
                            vec![
                                String::from("Capability"),
                                String::from("DeckStudio Pro"),
                                String::from("PowerPoint"),
                                String::from("LibreOffice"),
                            ],
                            vec![
                                String::from("16:9 OOXML .pptx"),
                                String::from("Native Read/Write"),
                                String::from("Compatible"),
                                String::from("Compatible"),
                            ],
                            vec![
                                String::from("Shapes & Text Runs"),
                                String::from("Full EMU Layout"),
                                String::from("Preserved"),
                                String::from("Preserved"),
                            ],
                            vec![
                                String::from("Tables & Speaker Notes"),
                                String::from("Full XML Support"),
                                String::from("Preserved"),
                                String::from("Preserved"),
                            ],
                            vec![
                                String::from("16:9 Vector PDF 1.4"),
                                String::from("One-Click Export"),
                                String::from("Viewable"),
                                String::from("Viewable"),
                            ],
                        ],
                        header_bg: pal.header_bg,
                        header_fg: pal.header_fg,
                        cell_bg: pal.surface,
                        cell_alt_bg: pal.surface_alt,
                        cell_fg: pal.text,
                        border: pal.border,
                    },
                },
                SlideElement {
                    id: deck.alloc_id(),
                    x: 56,
                    y: 424,
                    w: 848,
                    h: 64,
                    kind: ElementKind::TextBox {
                        text: String::from(
                            "Save to /home/presentation.pptx (Ctrl+S) or export slides to PDF (Ctrl+E).",
                        ),
                        role: TextRole::Subtitle,
                        font_size: 16,
                        bold: false,
                        color: pal.accent,
                        fill: None,
                        border: None,
                    },
                },
            ],
            notes: String::from(
                "Final slide summarizing interoperability across PowerPoint, Keynote, LibreOffice Impress, and python-pptx. Q&A ready!",
            ),
        };
        deck.slides.push(s4);

        deck
    }

    /// Generate a clean pre-composed slide for any of the 5 layout templates.
    pub fn build_layout_slide(&mut self, layout: LayoutKind, slide_num: usize) -> Slide {
        let pal = self.theme.palette();
        let sid = self.alloc_id();
        let elements = match layout {
            LayoutKind::TitleCover => vec![
                SlideElement {
                    id: self.alloc_id(),
                    x: 0,
                    y: 0,
                    w: 18,
                    h: SLIDE_H,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::Rect,
                        fill: pal.accent,
                        stroke: None,
                        label: String::new(),
                        label_color: pal.on_accent,
                        font_size: 12,
                        bold: false,
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 72,
                    y: 160,
                    w: 816,
                    h: 100,
                    kind: ElementKind::TextBox {
                        text: format!("Slide {slide_num} Headline"),
                        role: TextRole::Title,
                        font_size: 38,
                        bold: true,
                        color: pal.text,
                        fill: None,
                        border: None,
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 72,
                    y: 274,
                    w: 760,
                    h: 72,
                    kind: ElementKind::TextBox {
                        text: String::from("Subtitle and key presentation takeaway"),
                        role: TextRole::Subtitle,
                        font_size: 20,
                        bold: false,
                        color: pal.muted,
                        fill: None,
                        border: None,
                    },
                },
            ],
            LayoutKind::TitleBullets => vec![
                SlideElement {
                    id: self.alloc_id(),
                    x: 56,
                    y: 36,
                    w: 848,
                    h: 64,
                    kind: ElementKind::TextBox {
                        text: format!("Slide {slide_num}: Key Points"),
                        role: TextRole::Title,
                        font_size: 30,
                        bold: true,
                        color: pal.text,
                        fill: None,
                        border: None,
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 56,
                    y: 104,
                    w: 160,
                    h: 6,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::Rect,
                        fill: pal.accent,
                        stroke: None,
                        label: String::new(),
                        label_color: pal.on_accent,
                        font_size: 10,
                        bold: false,
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 56,
                    y: 132,
                    w: 848,
                    h: 344,
                    kind: ElementKind::TextBox {
                        text: String::from(
                            "First core takeaway with clear executive context\nSecond supporting point backed by metrics\nThird milestone and next action item",
                        ),
                        role: TextRole::Bullets,
                        font_size: 18,
                        bold: false,
                        color: pal.text,
                        fill: Some(pal.surface),
                        border: Some(pal.border),
                    },
                },
            ],
            LayoutKind::TwoColumn => vec![
                SlideElement {
                    id: self.alloc_id(),
                    x: 56,
                    y: 36,
                    w: 848,
                    h: 64,
                    kind: ElementKind::TextBox {
                        text: format!("Slide {slide_num}: Two-Column Overview"),
                        role: TextRole::Title,
                        font_size: 28,
                        bold: true,
                        color: pal.text,
                        fill: None,
                        border: None,
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 56,
                    y: 124,
                    w: 404,
                    h: 356,
                    kind: ElementKind::TextBox {
                        text: String::from(
                            "Left Column Focus\nCurrent baseline and goals\nCore architecture strengths",
                        ),
                        role: TextRole::Bullets,
                        font_size: 17,
                        bold: false,
                        color: pal.text,
                        fill: Some(pal.surface),
                        border: Some(pal.accent),
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 500,
                    y: 124,
                    w: 404,
                    h: 356,
                    kind: ElementKind::TextBox {
                        text: String::from(
                            "Right Column Focus\nTarget outcomes and KPIs\nDelivery timeline and owners",
                        ),
                        role: TextRole::Bullets,
                        font_size: 17,
                        bold: false,
                        color: pal.text,
                        fill: Some(pal.surface),
                        border: Some(pal.accent2),
                    },
                },
            ],
            LayoutKind::KpiMetrics => vec![
                SlideElement {
                    id: self.alloc_id(),
                    x: 56,
                    y: 36,
                    w: 848,
                    h: 64,
                    kind: ElementKind::TextBox {
                        text: format!("Slide {slide_num}: Key Metrics"),
                        role: TextRole::Title,
                        font_size: 28,
                        bold: true,
                        color: pal.text,
                        fill: None,
                        border: None,
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 56,
                    y: 136,
                    w: 264,
                    h: 220,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::RoundRect,
                        fill: pal.surface,
                        stroke: Some(pal.accent),
                        label: String::from("99.9%\n\nReliability"),
                        label_color: pal.accent,
                        font_size: 20,
                        bold: true,
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 348,
                    y: 136,
                    w: 264,
                    h: 220,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::RoundRect,
                        fill: pal.surface,
                        stroke: Some(pal.accent2),
                        label: String::from("3.4x\n\nThroughput"),
                        label_color: pal.accent2,
                        font_size: 20,
                        bold: true,
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 640,
                    y: 136,
                    w: 264,
                    h: 220,
                    kind: ElementKind::Shape {
                        shape: ShapeKind::RoundRect,
                        fill: pal.surface,
                        stroke: Some(pal.border),
                        label: String::from("0 ms\n\nCold Overhead"),
                        label_color: pal.text,
                        font_size: 20,
                        bold: true,
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 56,
                    y: 388,
                    w: 848,
                    h: 88,
                    kind: ElementKind::TextBox {
                        text: String::from("Summary insight and metric commentary."),
                        role: TextRole::Body,
                        font_size: 16,
                        bold: false,
                        color: pal.muted,
                        fill: Some(pal.surface_alt),
                        border: Some(pal.border),
                    },
                },
            ],
            LayoutKind::DataTable => vec![
                SlideElement {
                    id: self.alloc_id(),
                    x: 56,
                    y: 36,
                    w: 848,
                    h: 60,
                    kind: ElementKind::TextBox {
                        text: format!("Slide {slide_num}: Data Table"),
                        role: TextRole::Title,
                        font_size: 28,
                        bold: true,
                        color: pal.text,
                        fill: None,
                        border: None,
                    },
                },
                SlideElement {
                    id: self.alloc_id(),
                    x: 56,
                    y: 118,
                    w: 848,
                    h: 320,
                    kind: ElementKind::Table {
                        rows: vec![
                            vec![
                                String::from("Metric"),
                                String::from("Q1"),
                                String::from("Q2"),
                                String::from("Target"),
                            ],
                            vec![
                                String::from("Adoption"),
                                String::from("42%"),
                                String::from("68%"),
                                String::from("85%"),
                            ],
                            vec![
                                String::from("Latency"),
                                String::from("18 ms"),
                                String::from("11 ms"),
                                String::from("< 10 ms"),
                            ],
                            vec![
                                String::from("Score"),
                                String::from("4.6 / 5"),
                                String::from("4.8 / 5"),
                                String::from("4.9 / 5"),
                            ],
                        ],
                        header_bg: pal.header_bg,
                        header_fg: pal.header_fg,
                        cell_bg: pal.surface,
                        cell_alt_bg: pal.surface_alt,
                        cell_fg: pal.text,
                        border: pal.border,
                    },
                },
            ],
        };

        Slide {
            id: sid,
            layout,
            bg_color: pal.bg,
            elements,
            notes: format!("Speaker notes for Slide {slide_num} ({}).", layout.name()),
        }
    }

    /// Re-harmonize all slides when switching themes while preserving text & geometry.
    pub fn apply_theme(&mut self, new_theme: ThemeKind) {
        let old = self.theme.palette();
        let pal = new_theme.palette();
        self.theme = new_theme;

        let remap = |c: u32| -> u32 {
            if c == old.bg {
                pal.bg
            } else if c == old.surface {
                pal.surface
            } else if c == old.surface_alt {
                pal.surface_alt
            } else if c == old.accent {
                pal.accent
            } else if c == old.accent2 {
                pal.accent2
            } else if c == old.text {
                pal.text
            } else if c == old.muted {
                pal.muted
            } else if c == old.border {
                pal.border
            } else if c == old.header_bg {
                pal.header_bg
            } else if c == old.header_fg {
                pal.header_fg
            } else if c == old.on_accent {
                pal.on_accent
            } else {
                c
            }
        };

        for slide in &mut self.slides {
            slide.bg_color = pal.bg;
            for el in &mut slide.elements {
                match &mut el.kind {
                    ElementKind::TextBox {
                        color,
                        fill,
                        border,
                        ..
                    } => {
                        *color = remap(*color);
                        if let Some(f) = fill {
                            *f = remap(*f);
                        }
                        if let Some(b) = border {
                            *b = remap(*b);
                        }
                    }
                    ElementKind::Shape {
                        fill,
                        stroke,
                        label_color,
                        ..
                    } => {
                        *fill = remap(*fill);
                        if let Some(s) = stroke {
                            *s = remap(*s);
                        }
                        *label_color = remap(*label_color);
                    }
                    ElementKind::Table {
                        header_bg,
                        header_fg,
                        cell_bg,
                        cell_alt_bg,
                        cell_fg,
                        border,
                        ..
                    } => {
                        *header_bg = pal.header_bg;
                        *header_fg = pal.header_fg;
                        *cell_bg = pal.surface;
                        *cell_alt_bg = pal.surface_alt;
                        *cell_fg = pal.text;
                        *border = pal.border;
                    }
                }
            }
        }
    }
}
