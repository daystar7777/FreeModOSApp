//! Core vector whiteboard engine, presets, undo/redo, serialization, and SVG export.
//! Pure `no_std + alloc` zero-float logic; compiles on host for `cargo test` and on FreeModOS.

use alloc::{
    format,
    string::String,
    vec::Vec,
};
use core::fmt::Write as _;
use gui_core::{Color, Rect};

use crate::layout::{CANVAS_RECT, MAX_VISIBLE_LAYERS};

pub const GRID_STEP: i32 = 20;
pub const MAX_HISTORY: usize = 40;
pub const MAX_LABEL_LEN: usize = 48;
pub const MAX_ELEMENTS: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Rect,
    Ellipse,
    Diamond,
    Line,
    Arrow,
    Text,
}

impl Tool {
    pub const ALL: [Self; 7] = [
        Self::Select,
        Self::Rect,
        Self::Ellipse,
        Self::Diamond,
        Self::Line,
        Self::Arrow,
        Self::Text,
    ];

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Select)
    }

    pub fn from_name(s: &str) -> Option<Self> {
        if s.eq_ignore_ascii_case("select") {
            Some(Self::Select)
        } else if s.eq_ignore_ascii_case("rect") || s.eq_ignore_ascii_case("box") {
            Some(Self::Rect)
        } else if s.eq_ignore_ascii_case("ellipse") || s.eq_ignore_ascii_case("oval") {
            Some(Self::Ellipse)
        } else if s.eq_ignore_ascii_case("diamond") {
            Some(Self::Diamond)
        } else if s.eq_ignore_ascii_case("line") {
            Some(Self::Line)
        } else if s.eq_ignore_ascii_case("arrow") {
            Some(Self::Arrow)
        } else if s.eq_ignore_ascii_case("text") {
            Some(Self::Text)
        } else {
            None
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Rect => "Rect",
            Self::Ellipse => "Ellipse",
            Self::Diamond => "Diamond",
            Self::Line => "Line",
            Self::Arrow => "Arrow",
            Self::Text => "Text",
        }
    }

    pub fn shape_kind(self) -> Option<ShapeKind> {
        match self {
            Self::Select => None,
            Self::Rect => Some(ShapeKind::Rect),
            Self::Ellipse => Some(ShapeKind::Ellipse),
            Self::Diamond => Some(ShapeKind::Diamond),
            Self::Line => Some(ShapeKind::Line),
            Self::Arrow => Some(ShapeKind::Arrow),
            Self::Text => Some(ShapeKind::Text),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Rect,
    Ellipse,
    Diamond,
    Line,
    Arrow,
    Text,
}

impl ShapeKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::Ellipse => "ellipse",
            Self::Diamond => "diamond",
            Self::Line => "line",
            Self::Arrow => "arrow",
            Self::Text => "text",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Rect => "BOX",
            Self::Ellipse => "OVL",
            Self::Diamond => "DIA",
            Self::Line => "LIN",
            Self::Arrow => "ARR",
            Self::Text => "TXT",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "rect" => Some(Self::Rect),
            "ellipse" => Some(Self::Ellipse),
            "diamond" => Some(Self::Diamond),
            "line" => Some(Self::Line),
            "arrow" => Some(Self::Arrow),
            "text" => Some(Self::Text),
            _ => None,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        if s.eq_ignore_ascii_case("rect") || s.eq_ignore_ascii_case("box") {
            Some(Self::Rect)
        } else if s.eq_ignore_ascii_case("ellipse") || s.eq_ignore_ascii_case("oval") {
            Some(Self::Ellipse)
        } else if s.eq_ignore_ascii_case("diamond") {
            Some(Self::Diamond)
        } else if s.eq_ignore_ascii_case("line") {
            Some(Self::Line)
        } else if s.eq_ignore_ascii_case("arrow") {
            Some(Self::Arrow)
        } else if s.eq_ignore_ascii_case("text") {
            Some(Self::Text)
        } else {
            None
        }
    }

    pub fn is_linear(self) -> bool {
        matches!(self, Self::Line | Self::Arrow)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeStyle {
    Solid,
    Dashed,
    Sketch,
}

impl StrokeStyle {
    pub const ALL: [Self; 3] = [Self::Solid, Self::Dashed, Self::Sketch];

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Solid)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Dashed => "dashed",
            Self::Sketch => "sketch",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Dashed => "Dash",
            Self::Sketch => "Sketch",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "dashed" => Self::Dashed,
            "sketch" => Self::Sketch,
            _ => Self::Solid,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        if s.eq_ignore_ascii_case("solid") {
            Some(Self::Solid)
        } else if s.eq_ignore_ascii_case("dash") || s.eq_ignore_ascii_case("dashed") {
            Some(Self::Dashed)
        } else if s.eq_ignore_ascii_case("sketch") {
            Some(Self::Sketch)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasTheme {
    Dark,
    Paper,
}

impl CanvasTheme {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Paper,
            Self::Paper => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Paper",
            Self::Paper => "Paper",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Paper => "Paper",
        }
    }

    pub fn bg(self) -> Color {
        match self {
            Self::Dark => Color::rgb(15, 22, 34),
            Self::Paper => Color::rgb(248, 250, 252),
        }
    }

    pub fn grid_minor(self) -> Color {
        match self {
            Self::Dark => Color::rgb(31, 45, 68),
            Self::Paper => Color::rgb(212, 221, 232),
        }
    }

    pub fn grid_major(self) -> Color {
        match self {
            Self::Dark => Color::rgb(46, 66, 98),
            Self::Paper => Color::rgb(176, 190, 209),
        }
    }

    pub fn bg_hex(self) -> &'static str {
        match self {
            Self::Dark => "#0F1622",
            Self::Paper => "#F8FAFC",
        }
    }
}

/// 6 curated vector stroke colors that adapt slightly for crisp contrast on Dark vs Paper boards.
pub fn stroke_color(idx: u8, theme: CanvasTheme) -> Color {
    match (idx % 6, theme) {
        (0, CanvasTheme::Dark) => Color::rgb(232, 240, 248),
        (0, CanvasTheme::Paper) => Color::rgb(30, 41, 59),
        (1, CanvasTheme::Dark) => Color::rgb(56, 189, 248),
        (1, CanvasTheme::Paper) => Color::rgb(2, 132, 199),
        (2, CanvasTheme::Dark) => Color::rgb(52, 211, 153),
        (2, CanvasTheme::Paper) => Color::rgb(5, 150, 105),
        (3, CanvasTheme::Dark) => Color::rgb(251, 191, 36),
        (3, CanvasTheme::Paper) => Color::rgb(217, 119, 6),
        (4, CanvasTheme::Dark) => Color::rgb(251, 113, 133),
        (4, CanvasTheme::Paper) => Color::rgb(225, 29, 72),
        (_, CanvasTheme::Dark) => Color::rgb(167, 139, 250),
        (_, CanvasTheme::Paper) => Color::rgb(124, 58, 237),
    }
}

pub fn stroke_hex(idx: u8, theme: CanvasTheme) -> String {
    let c = stroke_color(idx, theme);
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

/// 6 background fill swatches (index 0 = transparent None, 1..5 = tinted fills).
pub fn fill_color(idx: u8, theme: CanvasTheme) -> Option<Color> {
    match (idx % 6, theme) {
        (0, _) => None,
        (1, CanvasTheme::Dark) => Some(Color::rgb(21, 50, 78)),
        (1, CanvasTheme::Paper) => Some(Color::rgb(224, 242, 254)),
        (2, CanvasTheme::Dark) => Some(Color::rgb(17, 56, 51)),
        (2, CanvasTheme::Paper) => Some(Color::rgb(209, 250, 229)),
        (3, CanvasTheme::Dark) => Some(Color::rgb(64, 43, 18)),
        (3, CanvasTheme::Paper) => Some(Color::rgb(254, 243, 199)),
        (4, CanvasTheme::Dark) => Some(Color::rgb(68, 24, 40)),
        (4, CanvasTheme::Paper) => Some(Color::rgb(255, 228, 230)),
        (_, CanvasTheme::Dark) => Some(Color::rgb(46, 30, 82)),
        (_, CanvasTheme::Paper) => Some(Color::rgb(237, 233, 254)),
    }
}

pub fn stroke_color_name(idx: u8) -> &'static str {
    match idx % 6 {
        0 => "Neutral",
        1 => "Sky",
        2 => "Emerald",
        3 => "Amber",
        4 => "Rose",
        _ => "Violet",
    }
}

pub fn fill_color_name(idx: u8) -> &'static str {
    match idx % 6 {
        0 => "Transparent",
        1 => "Blue",
        2 => "Emerald",
        3 => "Amber",
        4 => "Rose",
        _ => "Violet",
    }
}

pub fn fill_hex(idx: u8, theme: CanvasTheme) -> String {
    match fill_color(idx, theme) {
        None => String::from("none"),
        Some(c) => format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub id: u32,
    pub kind: ShapeKind,
    /// World coordinates. For Box/Ellipse/Diamond/Text, `(x, y)` is top-left and `(w, h)` is positive size.
    /// For Line/Arrow, `(x, y)` is start point and `(x + w, y + h)` is end point (`w, h` may be negative).
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub stroke_idx: u8,
    pub fill_idx: u8,
    pub stroke_width: u8,
    pub style: StrokeStyle,
    pub label: String,
}

impl Element {
    /// Axis-aligned bounding box in world coordinates.
    pub fn world_bounds(&self) -> Rect {
        if self.kind.is_linear() {
            let x0 = self.x.min(self.x + self.w);
            let y0 = self.y.min(self.y + self.h);
            let x1 = self.x.max(self.x + self.w);
            let y1 = self.y.max(self.y + self.h);
            Rect::new(x0, y0, x1.max(x0 + 4), y1.max(y0 + 4))
        } else if self.kind == ShapeKind::Text {
            let text_w = ((self.label.chars().count().max(4) as i32) * 9 + 16).max(self.w);
            Rect::from_xywh(self.x, self.y, text_w, self.h.max(26))
        } else {
            let w = self.w.max(12);
            let h = self.h.max(12);
            Rect::from_xywh(self.x, self.y, w, h)
        }
    }

    pub fn end_point(&self) -> (i32, i32) {
        (self.x + self.w, self.y + self.h)
    }

    pub fn display_title(&self) -> &str {
        if self.label.is_empty() {
            match self.kind {
                ShapeKind::Rect => "Rectangle",
                ShapeKind::Ellipse => "Ellipse",
                ShapeKind::Diamond => "Diamond",
                ShapeKind::Line => "Connector",
                ShapeKind::Arrow => "Arrow",
                ShapeKind::Text => "Label",
            }
        } else {
            &self.label
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    NW,
    NE,
    SW,
    SE,
    LineStart,
    LineEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    OsArchitecture,
    CiPipeline,
    MindMap,
}

impl PresetKind {
    pub const ALL: [Self; 3] = [Self::OsArchitecture, Self::CiPipeline, Self::MindMap];

    pub fn from_index(i: usize) -> Option<Self> {
        Self::ALL.get(i).copied()
    }

    pub fn next(self) -> Self {
        match self {
            Self::OsArchitecture => Self::CiPipeline,
            Self::CiPipeline => Self::MindMap,
            Self::MindMap => Self::OsArchitecture,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OsArchitecture => "OS Arch",
            Self::CiPipeline => "CI Flow",
            Self::MindMap => "MindMap",
        }
    }
}

#[derive(Debug, Clone)]
pub enum DragOp {
    Creating {
        kind: ShapeKind,
        start_wx: i32,
        start_wy: i32,
        cur_wx: i32,
        cur_wy: i32,
    },
    Moving {
        id: u32,
        grab_wx: i32,
        grab_wy: i32,
        orig_x: i32,
        orig_y: i32,
        snapshot_taken: bool,
    },
    Resizing {
        id: u32,
        handle: Handle,
        orig_x: i32,
        orig_y: i32,
        orig_w: i32,
        orig_h: i32,
        snapshot_taken: bool,
    },
    Panning {
        start_sx: i32,
        start_sy: i32,
        orig_pan_x: i32,
        orig_pan_y: i32,
    },
}

#[derive(Debug, Clone)]
pub struct Document {
    pub elements: Vec<Element>,
    pub next_id: u32,
    pub selected: Option<u32>,
    pub tool: Tool,
    pub active_stroke: u8,
    pub active_fill: u8,
    pub active_width: u8,
    pub active_style: StrokeStyle,
    pub show_grid: bool,
    pub snap_grid: bool,
    pub canvas_theme: CanvasTheme,
    pub preset: PresetKind,
    /// Zoom percentage: 75, 100, 125, or 150.
    pub zoom_pct: i32,
    pub pan_x: i32,
    pub pan_y: i32,
    pub editing_label: bool,
    pub label_undo_pushed: bool,
    pub drag: Option<DragOp>,
    pub undo_stack: Vec<Vec<Element>>,
    pub redo_stack: Vec<Vec<Element>>,
    pub status: String,
    pub status_is_ok: bool,
    pub dirty: bool,
}

impl Document {
    pub fn new() -> Self {
        let mut doc = Self {
            elements: Vec::new(),
            next_id: 1,
            selected: None,
            tool: Tool::Select,
            active_stroke: 1, // Sky cyan
            active_fill: 1,   // Soft blue tint
            active_width: 2,
            active_style: StrokeStyle::Sketch,
            show_grid: true,
            snap_grid: true,
            canvas_theme: CanvasTheme::Dark,
            preset: PresetKind::OsArchitecture,
            zoom_pct: 100,
            pan_x: 0,
            pan_y: 0,
            editing_label: false,
            label_undo_pushed: false,
            drag: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            status: String::from("Ready - drag shapes or press 2-7 to draw"),
            status_is_ok: false,
            dirty: false,
        };
        doc.load_preset(PresetKind::OsArchitecture, false);
        doc
    }

    pub fn snap(&self, v: i32) -> i32 {
        if !self.snap_grid {
            return v;
        }
        let half = GRID_STEP / 2;
        if v >= 0 {
            ((v + half) / GRID_STEP) * GRID_STEP
        } else {
            ((v - half) / GRID_STEP) * GRID_STEP
        }
    }

    /// Convert world coordinate `(wx, wy)` to window-local screen coordinate `(sx, sy)`.
    pub fn world_to_screen(&self, wx: i32, wy: i32) -> (i32, i32) {
        let sx = CANVAS_RECT.left + self.pan_x + (wx * self.zoom_pct) / 100;
        let sy = CANVAS_RECT.top + self.pan_y + (wy * self.zoom_pct) / 100;
        (sx, sy)
    }

    /// Convert window-local screen coordinate `(sx, sy)` to world coordinate `(wx, wy)`.
    pub fn screen_to_world(&self, sx: i32, sy: i32) -> (i32, i32) {
        let z = self.zoom_pct.max(25);
        let wx = ((sx - CANVAS_RECT.left - self.pan_x) * 100) / z;
        let wy = ((sy - CANVAS_RECT.top - self.pan_y) * 100) / z;
        (wx, wy)
    }

    pub fn world_rect_to_screen(&self, r: Rect) -> Rect {
        let (l, t) = self.world_to_screen(r.left, r.top);
        let (ri, b) = self.world_to_screen(r.right, r.bottom);
        Rect::new(l, t, ri, b)
    }

    pub fn set_status(&mut self, msg: impl Into<String>, ok: bool) {
        self.status = msg.into();
        self.status_is_ok = ok;
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.elements.clone());
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.set_status("Nothing to undo", false);
            return false;
        };
        self.redo_stack.push(self.elements.clone());
        self.elements = prev;
        if let Some(sel) = self.selected {
            if !self.elements.iter().any(|e| e.id == sel) {
                self.selected = self.elements.last().map(|e| e.id);
            }
        }
        self.sync_inspector_from_selected();
        self.set_editing_label(false);
        self.set_status("Undid last change", false);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.set_status("Nothing to redo", false);
            return false;
        };
        self.undo_stack.push(self.elements.clone());
        self.elements = next;
        if let Some(sel) = self.selected {
            if !self.elements.iter().any(|e| e.id == sel) {
                self.selected = self.elements.last().map(|e| e.id);
            }
        }
        self.sync_inspector_from_selected();
        self.set_editing_label(false);
        self.set_status("Redid change", false);
        true
    }

    pub fn selected_element(&self) -> Option<&Element> {
        let id = self.selected?;
        self.elements.iter().find(|e| e.id == id)
    }

    #[cfg(test)]
    pub fn selected_element_mut(&mut self) -> Option<&mut Element> {
        let id = self.selected?;
        self.elements.iter_mut().find(|e| e.id == id)
    }

    pub fn sync_inspector_from_selected(&mut self) {
        if let Some(el) = self.selected_element().cloned() {
            self.active_stroke = el.stroke_idx;
            self.active_fill = el.fill_idx;
            self.active_width = el.stroke_width;
            self.active_style = el.style;
        }
    }

    pub fn set_editing_label(&mut self, editing: bool) {
        self.editing_label = editing;
        self.label_undo_pushed = false;
    }

    pub fn select_id(&mut self, id: Option<u32>) {
        self.selected = id;
        self.set_editing_label(false);
        self.sync_inspector_from_selected();
    }

    pub fn add_element(&mut self, mut el: Element, record_undo: bool) -> u32 {
        if self.elements.len() >= MAX_ELEMENTS {
            self.set_status("Element limit reached (96)", false);
            return 0;
        }
        if record_undo {
            self.push_undo();
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        el.id = id;
        self.elements.push(el);
        self.selected = Some(id);
        self.sync_inspector_from_selected();
        id
    }

    pub fn set_stroke(&mut self, idx: u8) {
        self.active_stroke = idx % 6;
        if let Some(id) = self.selected {
            self.push_undo();
            if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
                el.stroke_idx = self.active_stroke;
            }
        }
    }

    pub fn set_fill(&mut self, idx: u8) {
        self.active_fill = idx % 6;
        if let Some(id) = self.selected {
            self.push_undo();
            if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
                el.fill_idx = self.active_fill;
            }
        }
    }

    pub fn set_width(&mut self, w: u8) {
        self.active_width = w.clamp(1, 3);
        if let Some(id) = self.selected {
            self.push_undo();
            if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
                el.stroke_width = self.active_width;
            }
        }
    }

    pub fn set_style(&mut self, style: StrokeStyle) {
        self.active_style = style;
        if let Some(id) = self.selected {
            self.push_undo();
            if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
                el.style = style;
            }
        }
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        if let Some(pos) = self.elements.iter().position(|e| e.id == id) {
            self.push_undo();
            self.elements.remove(pos);
            self.selected = self.elements.last().map(|e| e.id);
            self.set_editing_label(false);
            self.sync_inspector_from_selected();
            self.set_status("Deleted element", false);
            return true;
        }
        false
    }

    pub fn duplicate_selected(&mut self) -> bool {
        let Some(orig) = self.selected_element().cloned() else {
            return false;
        };
        let mut copy = orig;
        copy.x += GRID_STEP;
        copy.y += GRID_STEP;
        let id = self.add_element(copy, true);
        if id != 0 {
            self.set_status("Duplicated element", true);
            return true;
        }
        false
    }

    pub fn bring_to_front(&mut self) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        if let Some(pos) = self.elements.iter().position(|e| e.id == id) {
            if pos + 1 < self.elements.len() {
                self.push_undo();
                let el = self.elements.remove(pos);
                self.elements.push(el);
                self.set_status("Brought to front", false);
                return true;
            }
        }
        false
    }

    pub fn send_to_back(&mut self) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        if let Some(pos) = self.elements.iter().position(|e| e.id == id) {
            if pos > 0 {
                self.push_undo();
                let el = self.elements.remove(pos);
                self.elements.insert(0, el);
                self.set_status("Sent to back", false);
                return true;
            }
        }
        false
    }

    pub fn clear_all(&mut self) {
        if self.elements.is_empty() {
            return;
        }
        self.push_undo();
        self.elements.clear();
        self.selected = None;
        self.set_editing_label(false);
        self.set_status("Cleared canvas", false);
    }

    pub fn nudge_selected(&mut self, dx: i32, dy: i32) -> bool {
        let Some(id) = self.selected else {
            self.pan_x = (self.pan_x + dx).clamp(-400, 400);
            self.pan_y = (self.pan_y + dy).clamp(-400, 400);
            return true;
        };
        self.push_undo();
        if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
            el.x = (el.x + dx).clamp(-2000, 4000);
            el.y = (el.y + dy).clamp(-2000, 4000);
            return true;
        }
        false
    }

    /// Create a shape at explicit world coordinates (used by Semantic Control v3 `draw` command).
    pub fn draw_shape(
        &mut self,
        kind: ShapeKind,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        label: Option<&str>,
    ) -> Option<u32> {
        let cx = x.clamp(-2000, 4000);
        let cy = y.clamp(-2000, 4000);
        let (cw, ch) = if kind.is_linear() {
            (w.clamp(-2000, 2000), h.clamp(-2000, 2000))
        } else {
            (w.clamp(12, 2000), h.clamp(12, 2000))
        };
        let clean_label = match label {
            Some(raw) => sanitize_label(raw),
            None => {
                if kind == ShapeKind::Text {
                    String::from("Note")
                } else {
                    String::new()
                }
            }
        };
        let el = Element {
            id: 0,
            kind,
            x: cx,
            y: cy,
            w: cw,
            h: ch,
            stroke_idx: self.active_stroke,
            fill_idx: if kind.is_linear() || kind == ShapeKind::Text {
                0
            } else {
                self.active_fill
            },
            stroke_width: self.active_width,
            style: if kind == ShapeKind::Text {
                StrokeStyle::Solid
            } else {
                self.active_style
            },
            label: clean_label,
        };
        let id = self.add_element(el, true);
        if id == 0 {
            return None;
        }
        self.set_editing_label(false);
        self.set_status(
            format!("Created {} #{} ({},{} {}x{})", kind.code(), id, cx, cy, cw, ch),
            true,
        );
        Some(id)
    }

    /// Move the currently selected element by `(dx, dy)` in world coordinates.
    pub fn move_selected(&mut self, dx: i32, dy: i32) -> bool {
        let Some(id) = self.selected else {
            self.set_status("No element selected to move", false);
            return false;
        };
        self.push_undo();
        if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
            el.x = (el.x + dx).clamp(-2000, 4000);
            el.y = (el.y + dy).clamp(-2000, 4000);
            let (nx, ny) = (el.x, el.y);
            self.set_status(format!("Moved #{} to ({},{})", id, nx, ny), true);
            return true;
        }
        false
    }

    /// Resize the currently selected element to explicit world `(w, h)`.
    pub fn resize_selected(&mut self, new_w: Option<i32>, new_h: Option<i32>) -> bool {
        let Some(id) = self.selected else {
            self.set_status("No element selected to resize", false);
            return false;
        };
        if new_w.is_none() && new_h.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
            if el.kind.is_linear() {
                if let Some(w) = new_w {
                    el.w = w.clamp(-2000, 2000);
                }
                if let Some(h) = new_h {
                    el.h = h.clamp(-2000, 2000);
                }
            } else {
                if let Some(w) = new_w {
                    el.w = w.clamp(12, 2000);
                }
                if let Some(h) = new_h {
                    el.h = h.clamp(12, 2000);
                }
            }
            let (rw, rh) = (el.w, el.h);
            self.set_status(format!("Resized #{} to {}x{}", id, rw, rh), true);
            return true;
        }
        false
    }

    /// Pan the canvas viewport by `(dx, dy)` screen pixels.
    pub fn pan_by(&mut self, dx: i32, dy: i32) {
        self.pan_x = (self.pan_x + dx).clamp(-400, 400);
        self.pan_y = (self.pan_y + dy).clamp(-400, 400);
        self.set_status(format!("Pan ({},{})", self.pan_x, self.pan_y), false);
    }

    /// Set zoom percentage cleanly clamped to `75..=150`.
    pub fn set_zoom(&mut self, pct: i32) {
        self.zoom_pct = pct.clamp(75, 150);
        self.set_status(format!("Zoom {}%", self.zoom_pct), false);
    }

    pub fn cycle_selection(&mut self) {
        if self.elements.is_empty() {
            self.selected = None;
            return;
        }
        let next = match self.selected.and_then(|id| self.elements.iter().position(|e| e.id == id)) {
            Some(idx) => self.elements[(idx + 1) % self.elements.len()].id,
            None => self.elements[0].id,
        };
        self.select_id(Some(next));
    }

    pub fn cycle_selection_prev(&mut self) {
        if self.elements.is_empty() {
            self.selected = None;
            return;
        }
        let len = self.elements.len();
        let prev = match self.selected.and_then(|id| self.elements.iter().position(|e| e.id == id)) {
            Some(idx) => self.elements[(idx + len - 1) % len].id,
            None => self.elements[len - 1].id,
        };
        self.select_id(Some(prev));
    }

    pub fn reset_view(&mut self) {
        self.zoom_pct = 100;
        self.pan_x = 0;
        self.pan_y = 0;
        self.set_status("Reset view (100%)", false);
    }

    /// Keep `layer_scroll` clamped and scroll so the selected element is visible in the layer list.
    pub fn ensure_layer_scroll(&self, layer_scroll: &mut usize) {
        let len = self.elements.len();
        let max_scroll = len.saturating_sub(MAX_VISIBLE_LAYERS);
        if *layer_scroll > max_scroll {
            *layer_scroll = max_scroll;
        }
        if let Some(sel_id) = self.selected {
            if let Some(pos) = self.elements.iter().position(|e| e.id == sel_id) {
                let rev_idx = len - 1 - pos;
                if rev_idx < *layer_scroll {
                    *layer_scroll = rev_idx;
                } else if rev_idx >= *layer_scroll + MAX_VISIBLE_LAYERS {
                    *layer_scroll = (rev_idx + 1 - MAX_VISIBLE_LAYERS).min(max_scroll);
                }
            }
        }
    }

    /// Insert a default element for the currently active drawing tool (used by keyboard / Semantic UI).
    pub fn quick_insert_for_active_tool(&mut self) -> bool {
        let Some(kind) = self.tool.shape_kind() else {
            return false;
        };
        let slot = (self.next_id as i32) % 6;
        let x = self.snap(80 + slot * 40);
        let y = self.snap(80 + (slot % 3) * 60);
        let (w, h, default_label) = match kind {
            ShapeKind::Rect => (132, 64, "Node"),
            ShapeKind::Ellipse => (132, 72, "Store"),
            ShapeKind::Diamond => (120, 84, "Check?"),
            ShapeKind::Line => (120, 0, ""),
            ShapeKind::Arrow => (120, 0, "flow"),
            ShapeKind::Text => (140, 26, "Note"),
        };
        let el = Element {
            id: 0,
            kind,
            x,
            y,
            w,
            h,
            stroke_idx: self.active_stroke,
            fill_idx: if kind.is_linear() || kind == ShapeKind::Text {
                0
            } else {
                self.active_fill
            },
            stroke_width: self.active_width,
            style: if kind == ShapeKind::Text {
                StrokeStyle::Solid
            } else {
                self.active_style
            },
            label: String::from(default_label),
        };
        let id = self.add_element(el, true);
        if id == 0 {
            return false;
        }
        self.tool = Tool::Select;
        self.set_status(format!("Created {} #{}", kind.code(), id), true);
        true
    }

    pub fn zoom_in(&mut self) {
        self.zoom_pct = (self.zoom_pct + 25).min(150);
        self.set_status(format!("Zoom {}%", self.zoom_pct), false);
    }

    pub fn zoom_out(&mut self) {
        self.zoom_pct = (self.zoom_pct - 25).max(75);
        self.set_status(format!("Zoom {}%", self.zoom_pct), false);
    }

    pub fn append_label_char(&mut self, ch: char) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        let can_append = self
            .elements
            .iter()
            .find(|e| e.id == id)
            .is_some_and(|e| e.label.chars().count() < MAX_LABEL_LEN);
        if !can_append {
            return false;
        }
        if !self.label_undo_pushed {
            self.push_undo();
            self.label_undo_pushed = true;
        }
        if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
            el.label.push(ch);
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn backspace_label(&mut self) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        let has_chars = self
            .elements
            .iter()
            .find(|e| e.id == id)
            .is_some_and(|e| !e.label.is_empty());
        if !has_chars {
            return false;
        }
        if !self.label_undo_pushed {
            self.push_undo();
            self.label_undo_pushed = true;
        }
        if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
            if el.label.pop().is_some() {
                self.dirty = true;
                return true;
            }
        }
        false
    }

    pub fn clear_selected_label(&mut self) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        let non_empty = self
            .elements
            .iter()
            .find(|e| e.id == id)
            .is_some_and(|e| !e.label.is_empty());
        if !non_empty {
            return false;
        }
        if !self.label_undo_pushed {
            self.push_undo();
            self.label_undo_pushed = true;
        }
        if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
            el.label.clear();
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn set_selected_label(&mut self, raw: &str) -> bool {
        if self.selected.is_none() {
            if let Some(first) = self.elements.first() {
                let first_id = first.id;
                self.select_id(Some(first_id));
            } else {
                return false;
            }
        }
        let Some(id) = self.selected else {
            return false;
        };
        let clean = sanitize_label(raw);
        let changed = self
            .elements
            .iter()
            .find(|e| e.id == id)
            .is_some_and(|e| e.label != clean);
        if changed {
            self.push_undo();
            if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
                el.label = clean.clone();
            }
            self.dirty = true;
        }
        self.set_editing_label(false);
        if clean.is_empty() {
            self.set_status("Cleared element label", true);
        } else {
            self.set_status(format!("Label set to '{}'", clean), true);
        }
        true
    }

    /// Screen-space resize handles for the currently selected element.
    pub fn selection_handles(&self) -> Vec<(Handle, i32, i32)> {
        let mut out = Vec::new();
        let Some(el) = self.selected_element() else {
            return out;
        };
        if el.kind.is_linear() {
            let (sx0, sy0) = self.world_to_screen(el.x, el.y);
            let (sx1, sy1) = self.world_to_screen(el.x + el.w, el.y + el.h);
            out.push((Handle::LineStart, sx0, sy0));
            out.push((Handle::LineEnd, sx1, sy1));
        } else {
            let r = self.world_rect_to_screen(el.world_bounds());
            out.push((Handle::NW, r.left - 4, r.top - 4));
            out.push((Handle::NE, r.right + 4, r.top - 4));
            out.push((Handle::SW, r.left - 4, r.bottom + 4));
            out.push((Handle::SE, r.right + 4, r.bottom + 4));
        }
        out
    }

    pub fn hit_handle(&self, sx: i32, sy: i32) -> Option<Handle> {
        for (h, hx, hy) in self.selection_handles() {
            if (sx - hx).abs() <= 6 && (sy - hy).abs() <= 6 {
                return Some(h);
            }
        }
        None
    }

    /// Top-most element hit test at screen coordinate `(sx, sy)`.
    pub fn hit_element(&self, sx: i32, sy: i32) -> Option<u32> {
        let (wx, wy) = self.screen_to_world(sx, sy);
        for el in self.elements.iter().rev() {
            if hit_single_element(el, wx, wy) {
                return Some(el.id);
            }
        }
        None
    }

    pub fn begin_canvas_press(&mut self, sx: i32, sy: i32, middle_pan: bool) {
        self.set_editing_label(false);
        if middle_pan {
            self.drag = Some(DragOp::Panning {
                start_sx: sx,
                start_sy: sy,
                orig_pan_x: self.pan_x,
                orig_pan_y: self.pan_y,
            });
            return;
        }

        let (raw_wx, raw_wy) = self.screen_to_world(sx, sy);
        if self.tool == Tool::Select {
            if let Some(handle) = self.hit_handle(sx, sy) {
                if let Some(el) = self.selected_element().cloned() {
                    self.drag = Some(DragOp::Resizing {
                        id: el.id,
                        handle,
                        orig_x: el.x,
                        orig_y: el.y,
                        orig_w: el.w,
                        orig_h: el.h,
                        snapshot_taken: false,
                    });
                    return;
                }
            }
            if let Some(hit_id) = self.hit_element(sx, sy) {
                self.select_id(Some(hit_id));
                if let Some(el) = self.selected_element().cloned() {
                    self.drag = Some(DragOp::Moving {
                        id: hit_id,
                        grab_wx: raw_wx,
                        grab_wy: raw_wy,
                        orig_x: el.x,
                        orig_y: el.y,
                        snapshot_taken: false,
                    });
                }
            } else {
                self.select_id(None);
            }
        } else if self.tool == Tool::Text {
            let wx = self.snap(raw_wx);
            let wy = self.snap(raw_wy);
            let el = Element {
                id: 0,
                kind: ShapeKind::Text,
                x: wx,
                y: wy,
                w: 120,
                h: 26,
                stroke_idx: self.active_stroke,
                fill_idx: 0,
                stroke_width: self.active_width,
                style: StrokeStyle::Solid,
                label: String::from("Note"),
            };
            self.add_element(el, true);
            self.tool = Tool::Select;
            self.set_editing_label(true);
            self.set_status("Placed text label - type to edit", true);
        } else if let Some(kind) = self.tool.shape_kind() {
            let wx = self.snap(raw_wx);
            let wy = self.snap(raw_wy);
            self.drag = Some(DragOp::Creating {
                kind,
                start_wx: wx,
                start_wy: wy,
                cur_wx: wx,
                cur_wy: wy,
            });
        }
    }

    pub fn update_canvas_drag(&mut self, sx: i32, sy: i32) -> bool {
        let Some(op) = self.drag.clone() else {
            return false;
        };
        match op {
            DragOp::Panning {
                start_sx,
                start_sy,
                orig_pan_x,
                orig_pan_y,
            } => {
                self.pan_x = (orig_pan_x + (sx - start_sx)).clamp(-400, 400);
                self.pan_y = (orig_pan_y + (sy - start_sy)).clamp(-400, 400);
                true
            }
            DragOp::Creating {
                kind,
                start_wx,
                start_wy,
                ..
            } => {
                let (wx, wy) = self.screen_to_world(sx, sy);
                let cur_wx = self.snap(wx);
                let cur_wy = self.snap(wy);
                self.drag = Some(DragOp::Creating {
                    kind,
                    start_wx,
                    start_wy,
                    cur_wx,
                    cur_wy,
                });
                true
            }
            DragOp::Moving {
                id,
                grab_wx,
                grab_wy,
                orig_x,
                orig_y,
                snapshot_taken,
            } => {
                let (wx, wy) = self.screen_to_world(sx, sy);
                let dx = wx - grab_wx;
                let dy = wy - grab_wy;
                if dx.abs() < 2 && dy.abs() < 2 && !snapshot_taken {
                    return false;
                }
                if !snapshot_taken {
                    self.push_undo();
                    self.drag = Some(DragOp::Moving {
                        id,
                        grab_wx,
                        grab_wy,
                        orig_x,
                        orig_y,
                        snapshot_taken: true,
                    });
                }
                let nx = self.snap(orig_x + dx);
                let ny = self.snap(orig_y + dy);
                if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
                    el.x = nx;
                    el.y = ny;
                }
                true
            }
            DragOp::Resizing {
                id,
                handle,
                orig_x,
                orig_y,
                orig_w,
                orig_h,
                snapshot_taken,
            } => {
                let (raw_wx, raw_wy) = self.screen_to_world(sx, sy);
                let wx = self.snap(raw_wx);
                let wy = self.snap(raw_wy);
                if !snapshot_taken {
                    self.push_undo();
                    self.drag = Some(DragOp::Resizing {
                        id,
                        handle,
                        orig_x,
                        orig_y,
                        orig_w,
                        orig_h,
                        snapshot_taken: true,
                    });
                }
                if let Some(el) = self.elements.iter_mut().find(|e| e.id == id) {
                    match handle {
                        Handle::LineStart => {
                            let end_x = orig_x + orig_w;
                            let end_y = orig_y + orig_h;
                            el.x = wx;
                            el.y = wy;
                            el.w = end_x - wx;
                            el.h = end_y - wy;
                        }
                        Handle::LineEnd => {
                            el.w = wx - orig_x;
                            el.h = wy - orig_y;
                        }
                        Handle::SE => {
                            el.w = (wx - orig_x).max(24);
                            el.h = (wy - orig_y).max(24);
                        }
                        Handle::SW => {
                            let right = orig_x + orig_w;
                            let nx = wx.min(right - 24);
                            el.x = nx;
                            el.w = right - nx;
                            el.h = (wy - orig_y).max(24);
                        }
                        Handle::NE => {
                            let bottom = orig_y + orig_h;
                            let ny = wy.min(bottom - 24);
                            el.y = ny;
                            el.h = bottom - ny;
                            el.w = (wx - orig_x).max(24);
                        }
                        Handle::NW => {
                            let right = orig_x + orig_w;
                            let bottom = orig_y + orig_h;
                            let nx = wx.min(right - 24);
                            let ny = wy.min(bottom - 24);
                            el.x = nx;
                            el.y = ny;
                            el.w = right - nx;
                            el.h = bottom - ny;
                        }
                    }
                }
                true
            }
        }
    }

    pub fn finish_canvas_drag(&mut self) -> bool {
        let Some(op) = self.drag.take() else {
            return false;
        };
        if let DragOp::Creating {
            kind,
            start_wx,
            start_wy,
            cur_wx,
            cur_wy,
        } = op
        {
            let (x, y, w, h) = if kind.is_linear() {
                let dx = cur_wx - start_wx;
                let dy = cur_wy - start_wy;
                if dx.abs() < 12 && dy.abs() < 12 {
                    (start_wx, start_wy, 100, 0)
                } else {
                    (start_wx, start_wy, dx, dy)
                }
            } else {
                let x0 = start_wx.min(cur_wx);
                let y0 = start_wy.min(cur_wy);
                let bw = (cur_wx - start_wx).abs();
                let bh = (cur_wy - start_wy).abs();
                if bw < 16 && bh < 16 {
                    let (dw, dh) = match kind {
                        ShapeKind::Diamond => (120, 80),
                        ShapeKind::Ellipse => (120, 72),
                        _ => (120, 60),
                    };
                    (start_wx, start_wy, dw, dh)
                } else {
                    (x0, y0, bw.max(24), bh.max(24))
                }
            };
            let default_label = match kind {
                ShapeKind::Rect => "Node",
                ShapeKind::Ellipse => "Store",
                ShapeKind::Diamond => "Check?",
                ShapeKind::Line | ShapeKind::Arrow => "",
                ShapeKind::Text => "Label",
            };
            let el = Element {
                id: 0,
                kind,
                x,
                y,
                w,
                h,
                stroke_idx: self.active_stroke,
                fill_idx: if kind.is_linear() { 0 } else { self.active_fill },
                stroke_width: self.active_width,
                style: self.active_style,
                label: String::from(default_label),
            };
            self.add_element(el, true);
            self.tool = Tool::Select;
            self.set_status(format!("Created {}", kind.code()), true);
            return true;
        }
        true
    }

    pub fn load_preset(&mut self, preset: PresetKind, record_undo: bool) {
        if record_undo && !self.elements.is_empty() {
            self.push_undo();
        }
        self.elements.clear();
        self.next_id = 1;
        self.pan_x = 0;
        self.pan_y = 0;
        self.zoom_pct = 100;
        self.preset = preset;
        self.set_editing_label(false);

        let mut push = |kind, x, y, w, h, stroke, fill, width, style, label: &str| {
            let id = self.next_id;
            self.next_id += 1;
            self.elements.push(Element {
                id,
                kind,
                x,
                y,
                w,
                h,
                stroke_idx: stroke,
                fill_idx: fill,
                stroke_width: width,
                style,
                label: String::from(label),
            });
            id
        };

        match preset {
            PresetKind::OsArchitecture => {
                push(
                    ShapeKind::Text,
                    36,
                    22,
                    310,
                    28,
                    1,
                    0,
                    2,
                    StrokeStyle::Solid,
                    "FreeModOS Display & Storage Pipeline",
                );
                let first_box = push(
                    ShapeKind::Rect,
                    36,
                    152,
                    132,
                    66,
                    1,
                    1,
                    2,
                    StrokeStyle::Sketch,
                    "uitk Client",
                );
                push(
                    ShapeKind::Arrow,
                    168,
                    185,
                    56,
                    0,
                    1,
                    0,
                    2,
                    StrokeStyle::Solid,
                    "IPC",
                );
                push(
                    ShapeKind::Diamond,
                    224,
                    135,
                    116,
                    100,
                    3,
                    3,
                    2,
                    StrokeStyle::Sketch,
                    "Cap Gate",
                );
                push(
                    ShapeKind::Arrow,
                    340,
                    185,
                    76,
                    -73,
                    2,
                    0,
                    2,
                    StrokeStyle::Solid,
                    "SHM",
                );
                push(
                    ShapeKind::Rect,
                    416,
                    80,
                    152,
                    64,
                    2,
                    2,
                    2,
                    StrokeStyle::Sketch,
                    "Compositor",
                );
                push(
                    ShapeKind::Arrow,
                    492,
                    144,
                    0,
                    68,
                    4,
                    0,
                    2,
                    StrokeStyle::Solid,
                    "FB",
                );
                push(
                    ShapeKind::Rect,
                    416,
                    212,
                    152,
                    64,
                    4,
                    4,
                    2,
                    StrokeStyle::Sketch,
                    "Display 32bpp",
                );
                push(
                    ShapeKind::Arrow,
                    282,
                    235,
                    0,
                    77,
                    5,
                    0,
                    2,
                    StrokeStyle::Dashed,
                    "VFS",
                );
                push(
                    ShapeKind::Ellipse,
                    212,
                    312,
                    140,
                    72,
                    5,
                    5,
                    2,
                    StrokeStyle::Sketch,
                    ".appdata",
                );
                push(
                    ShapeKind::Line,
                    102,
                    218,
                    110,
                    130,
                    0,
                    0,
                    1,
                    StrokeStyle::Dashed,
                    "save",
                );
                self.selected = Some(first_box);
                self.sync_inspector_from_selected();
                self.set_status("Loaded OS Architecture diagram", true);
            }
            PresetKind::CiPipeline => {
                push(
                    ShapeKind::Text,
                    40,
                    24,
                    260,
                    28,
                    2,
                    0,
                    2,
                    StrokeStyle::Solid,
                    "App Store Release Pipeline",
                );
                let first = push(
                    ShapeKind::Rect,
                    40,
                    140,
                    120,
                    64,
                    1,
                    1,
                    2,
                    StrokeStyle::Solid,
                    "cargo test",
                );
                push(
                    ShapeKind::Arrow,
                    160,
                    172,
                    50,
                    0,
                    1,
                    0,
                    2,
                    StrokeStyle::Solid,
                    "",
                );
                push(
                    ShapeKind::Diamond,
                    210,
                    120,
                    120,
                    104,
                    3,
                    3,
                    2,
                    StrokeStyle::Sketch,
                    "ELF Valid?",
                );
                push(
                    ShapeKind::Arrow,
                    330,
                    172,
                    55,
                    0,
                    2,
                    0,
                    2,
                    StrokeStyle::Solid,
                    "yes",
                );
                push(
                    ShapeKind::Rect,
                    385,
                    140,
                    155,
                    64,
                    2,
                    2,
                    2,
                    StrokeStyle::Solid,
                    "Hybrid Sign .fmp",
                );
                push(
                    ShapeKind::Arrow,
                    270,
                    224,
                    0,
                    66,
                    4,
                    0,
                    2,
                    StrokeStyle::Dashed,
                    "fix",
                );
                push(
                    ShapeKind::Ellipse,
                    200,
                    290,
                    140,
                    68,
                    4,
                    4,
                    2,
                    StrokeStyle::Sketch,
                    "Diagnostics",
                );
                push(
                    ShapeKind::Arrow,
                    462,
                    204,
                    0,
                    86,
                    5,
                    0,
                    2,
                    StrokeStyle::Solid,
                    "ship",
                );
                push(
                    ShapeKind::Ellipse,
                    392,
                    290,
                    140,
                    68,
                    5,
                    5,
                    2,
                    StrokeStyle::Solid,
                    "QEMU Verify",
                );
                self.selected = Some(first);
                self.sync_inspector_from_selected();
                self.set_status("Loaded CI Release Pipeline preset", true);
            }
            PresetKind::MindMap => {
                push(
                    ShapeKind::Text,
                    40,
                    24,
                    240,
                    28,
                    5,
                    0,
                    2,
                    StrokeStyle::Solid,
                    "DrawBoard Feature MindMap",
                );
                let center = push(
                    ShapeKind::Ellipse,
                    230,
                    175,
                    150,
                    84,
                    1,
                    1,
                    3,
                    StrokeStyle::Sketch,
                    "DrawBoard",
                );
                push(
                    ShapeKind::Arrow,
                    252,
                    187,
                    -82,
                    -53,
                    2,
                    0,
                    2,
                    StrokeStyle::Sketch,
                    "",
                );
                push(
                    ShapeKind::Rect,
                    45,
                    80,
                    125,
                    54,
                    2,
                    2,
                    2,
                    StrokeStyle::Sketch,
                    "Vector Shapes",
                );
                push(
                    ShapeKind::Arrow,
                    358,
                    187,
                    77,
                    -53,
                    3,
                    0,
                    2,
                    StrokeStyle::Sketch,
                    "",
                );
                push(
                    ShapeKind::Rect,
                    435,
                    80,
                    130,
                    54,
                    3,
                    3,
                    2,
                    StrokeStyle::Sketch,
                    "Sketch Mode",
                );
                push(
                    ShapeKind::Arrow,
                    252,
                    247,
                    -82,
                    68,
                    4,
                    0,
                    2,
                    StrokeStyle::Sketch,
                    "",
                );
                push(
                    ShapeKind::Rect,
                    45,
                    315,
                    125,
                    54,
                    4,
                    4,
                    2,
                    StrokeStyle::Sketch,
                    "Undo & Redo",
                );
                push(
                    ShapeKind::Arrow,
                    358,
                    247,
                    77,
                    68,
                    5,
                    0,
                    2,
                    StrokeStyle::Sketch,
                    "",
                );
                push(
                    ShapeKind::Rect,
                    435,
                    315,
                    130,
                    54,
                    5,
                    5,
                    2,
                    StrokeStyle::Sketch,
                    "Clean .SVG",
                );
                self.selected = Some(center);
                self.sync_inspector_from_selected();
                self.set_status("Loaded MindMap preset", true);
            }
        }
    }

    /// Serialize scene into resilient line-based UTF-8 `.dbd` format.
    pub fn serialize_scene(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "DRAWBOARD_V1|{}|{}|{}",
            if self.canvas_theme == CanvasTheme::Paper {
                "paper"
            } else {
                "dark"
            },
            if self.show_grid { 1 } else { 0 },
            if self.snap_grid { 1 } else { 0 },
        );
        for el in &self.elements {
            let escaped = escape_field(&el.label);
            let _ = writeln!(
                out,
                "E|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                el.kind.code(),
                el.x,
                el.y,
                el.w,
                el.h,
                el.stroke_idx,
                el.fill_idx,
                el.stroke_width,
                el.style.code(),
                escaped
            );
        }
        out
    }

    /// Deserialize a `.dbd` scene string; returns `true` if at least header is valid.
    pub fn deserialize_scene(&mut self, text: &str) -> bool {
        let mut lines = text.lines();
        let Some(header) = lines.next() else {
            return false;
        };
        let mut hdr = header.split('|');
        if hdr.next() != Some("DRAWBOARD_V1") {
            return false;
        }
        let theme = match hdr.next() {
            Some("paper") => CanvasTheme::Paper,
            _ => CanvasTheme::Dark,
        };
        let show_grid = hdr.next() != Some("0");
        let snap_grid = hdr.next() != Some("0");

        let mut loaded = Vec::new();
        let mut next_id = 1u32;
        for line in lines {
            if loaded.len() >= MAX_ELEMENTS {
                break;
            }
            let parts: Vec<&str> = line.splitn(11, '|').collect();
            if parts.len() < 11 || parts[0] != "E" {
                continue;
            }
            let Some(kind) = ShapeKind::from_code(parts[1]) else {
                continue;
            };
            let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                parts[2].parse::<i32>(),
                parts[3].parse::<i32>(),
                parts[4].parse::<i32>(),
                parts[5].parse::<i32>(),
            ) else {
                continue;
            };
            let stroke_idx = parts[6].parse::<u8>().unwrap_or(1) % 6;
            let fill_idx = parts[7].parse::<u8>().unwrap_or(0) % 6;
            let stroke_width = parts[8].parse::<u8>().unwrap_or(2).clamp(1, 3);
            let style = StrokeStyle::from_code(parts[9]);
            let label = unescape_field(parts[10]);

            loaded.push(Element {
                id: next_id,
                kind,
                x: x.clamp(-2000, 4000),
                y: y.clamp(-2000, 4000),
                w: w.clamp(-2000, 2000),
                h: h.clamp(-2000, 2000),
                stroke_idx,
                fill_idx,
                stroke_width,
                style,
                label,
            });
            next_id += 1;
        }

        self.canvas_theme = theme;
        self.show_grid = show_grid;
        self.snap_grid = snap_grid;
        self.elements = loaded;
        self.next_id = next_id;
        self.selected = self.elements.first().map(|e| e.id);
        self.sync_inspector_from_selected();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.set_editing_label(false);
        self.dirty = false;
        true
    }

    /// Generate a clean, standalone standards-compliant SVG 1.1 document.
    pub fn export_svg(&self) -> String {
        let mut min_x = 0i32;
        let mut min_y = 0i32;
        let mut max_x = 640i32;
        let mut max_y = 460i32;
        if !self.elements.is_empty() {
            min_x = i32::MAX;
            min_y = i32::MAX;
            max_x = i32::MIN;
            max_y = i32::MIN;
            for el in &self.elements {
                let b = el.world_bounds();
                min_x = min_x.min(b.left);
                min_y = min_y.min(b.top);
                max_x = max_x.max(b.right);
                max_y = max_y.max(b.bottom);
            }
            min_x -= 32;
            min_y -= 32;
            max_x += 32;
            max_y += 32;
        }
        let vw = (max_x - min_x).max(320);
        let vh = (max_y - min_y).max(240);

        let mut svg = String::new();
        let _ = writeln!(svg, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
        let _ = writeln!(
            svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {} {}" width="{}" height="{}">"#,
            min_x, min_y, vw, vh, vw, vh
        );
        let _ = writeln!(svg, "  <defs>");
        for idx in 0..6u8 {
            let col = stroke_hex(idx, self.canvas_theme);
            let _ = writeln!(
                svg,
                r#"    <marker id="arr-{}" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M 0 1 L 10 5 L 0 9 z" fill="{}"/></marker>"#,
                idx, col
            );
        }
        if self.show_grid {
            let dot = self.canvas_theme.grid_minor();
            let dot_hex = format!("#{:02X}{:02X}{:02X}", dot.r, dot.g, dot.b);
            let _ = writeln!(
                svg,
                r#"    <pattern id="grid" width="{}" height="{}" patternUnits="userSpaceOnUse"><circle cx="1" cy="1" r="1" fill="{}"/></pattern>"#,
                GRID_STEP, GRID_STEP, dot_hex
            );
        }
        let _ = writeln!(svg, "  </defs>");
        let _ = writeln!(
            svg,
            r#"  <rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
            min_x,
            min_y,
            vw,
            vh,
            self.canvas_theme.bg_hex()
        );
        if self.show_grid {
            let _ = writeln!(
                svg,
                r#"  <rect x="{}" y="{}" width="{}" height="{}" fill="url(#grid)"/>"#,
                min_x, min_y, vw, vh
            );
        }

        let label_ink = if self.canvas_theme == CanvasTheme::Dark {
            "#F0F5F8"
        } else {
            "#1E293B"
        };

        for el in &self.elements {
            let stroke = stroke_hex(el.stroke_idx, self.canvas_theme);
            let fill = fill_hex(el.fill_idx, self.canvas_theme);
            let dash = match el.style {
                StrokeStyle::Dashed => r#" stroke-dasharray="8 5""#,
                _ => "",
            };
            let sw = el.stroke_width.clamp(1, 3);
            let escaped_label = escape_xml(&el.label);

            match el.kind {
                ShapeKind::Rect => {
                    let _ = writeln!(
                        svg,
                        r#"  <rect x="{}" y="{}" width="{}" height="{}" rx="10" fill="{}" stroke="{}" stroke-width="{}"{}/>"#,
                        el.x, el.y, el.w.max(12), el.h.max(12), fill, stroke, sw, dash
                    );
                    if el.style == StrokeStyle::Sketch {
                        let _ = writeln!(
                            svg,
                            r#"  <rect x="{}" y="{}" width="{}" height="{}" rx="9" fill="none" stroke="{}" stroke-width="1" opacity="0.45"/>"#,
                            el.x + 2, el.y - 1, el.w.max(12) - 2, el.h.max(12) + 2, stroke
                        );
                    }
                    if !escaped_label.is_empty() {
                        let cx = el.x + el.w / 2;
                        let cy = el.y + el.h / 2 + 5;
                        let _ = writeln!(
                            svg,
                            r#"  <text x="{}" y="{}" fill="{}" font-family="sans-serif" font-size="14" text-anchor="middle">{}</text>"#,
                            cx, cy, label_ink, escaped_label
                        );
                    }
                }
                ShapeKind::Ellipse => {
                    let cx = el.x + el.w / 2;
                    let cy = el.y + el.h / 2;
                    let rx = (el.w / 2).max(6);
                    let ry = (el.h / 2).max(6);
                    let _ = writeln!(
                        svg,
                        r#"  <ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="{}" stroke="{}" stroke-width="{}"{}/>"#,
                        cx, cy, rx, ry, fill, stroke, sw, dash
                    );
                    if !escaped_label.is_empty() {
                        let _ = writeln!(
                            svg,
                            r#"  <text x="{}" y="{}" fill="{}" font-family="sans-serif" font-size="14" text-anchor="middle">{}</text>"#,
                            cx, cy + 5, label_ink, escaped_label
                        );
                    }
                }
                ShapeKind::Diamond => {
                    let cx = el.x + el.w / 2;
                    let cy = el.y + el.h / 2;
                    let x1 = el.x + el.w;
                    let y1 = el.y + el.h;
                    let _ = writeln!(
                        svg,
                        r#"  <polygon points="{},{} {},{} {},{} {},{}" fill="{}" stroke="{}" stroke-width="{}"{}/>"#,
                        cx, el.y, x1, cy, cx, y1, el.x, cy, fill, stroke, sw, dash
                    );
                    if !escaped_label.is_empty() {
                        let _ = writeln!(
                            svg,
                            r#"  <text x="{}" y="{}" fill="{}" font-family="sans-serif" font-size="13" text-anchor="middle">{}</text>"#,
                            cx, cy + 5, label_ink, escaped_label
                        );
                    }
                }
                ShapeKind::Line => {
                    let (x2, y2) = el.end_point();
                    let _ = writeln!(
                        svg,
                        r#"  <line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{}" stroke-linecap="round"{}/>"#,
                        el.x, el.y, x2, y2, stroke, sw, dash
                    );
                    if !escaped_label.is_empty() {
                        let mx = (el.x + x2) / 2;
                        let my = (el.y + y2) / 2 - 6;
                        let _ = writeln!(
                            svg,
                            r#"  <text x="{}" y="{}" fill="{}" font-family="sans-serif" font-size="12" text-anchor="middle">{}</text>"#,
                            mx, my, stroke, escaped_label
                        );
                    }
                }
                ShapeKind::Arrow => {
                    let (x2, y2) = el.end_point();
                    let _ = writeln!(
                        svg,
                        r#"  <line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{}" stroke-linecap="round" marker-end="url(#arr-{})"{}/>"#,
                        el.x, el.y, x2, y2, stroke, sw, el.stroke_idx % 6, dash
                    );
                    if !escaped_label.is_empty() {
                        let mx = (el.x + x2) / 2;
                        let my = (el.y + y2) / 2 - 6;
                        let _ = writeln!(
                            svg,
                            r#"  <text x="{}" y="{}" fill="{}" font-family="sans-serif" font-size="12" text-anchor="middle">{}</text>"#,
                            mx, my, stroke, escaped_label
                        );
                    }
                }
                ShapeKind::Text => {
                    let _ = writeln!(
                        svg,
                        r#"  <text x="{}" y="{}" fill="{}" font-family="sans-serif" font-weight="bold" font-size="16">{}</text>"#,
                        el.x, el.y + 18, stroke, escaped_label
                    );
                }
            }
        }
        let _ = writeln!(svg, "</svg>");
        svg
    }
}

fn sanitize_label(raw: &str) -> String {
    let mut clean = String::new();
    for ch in raw.chars() {
        let mapped = match ch {
            '\n' | '\r' | '\t' => ' ',
            c if (c as u32) < 0x20 || (c as u32) == 0x7F => continue,
            c => c,
        };
        if clean.chars().count() >= MAX_LABEL_LEN {
            break;
        }
        clean.push(mapped);
    }
    clean
}

fn hit_single_element(el: &Element, wx: i32, wy: i32) -> bool {
    match el.kind {
        ShapeKind::Rect | ShapeKind::Text => {
            let b = el.world_bounds();
            wx >= b.left - 3 && wx <= b.right + 3 && wy >= b.top - 3 && wy <= b.bottom + 3
        }
        ShapeKind::Ellipse => {
            let rx = (el.w / 2).max(6) as i64;
            let ry = (el.h / 2).max(6) as i64;
            let cx = (el.x + el.w / 2) as i64;
            let cy = (el.y + el.h / 2) as i64;
            let dx = (wx as i64) - cx;
            let dy = (wy as i64) - cy;
            dx * dx * ry * ry + dy * dy * rx * rx <= (rx + 3) * (rx + 3) * (ry + 3) * (ry + 3)
        }
        ShapeKind::Diamond => {
            let rx = (el.w / 2).max(6) as i64;
            let ry = (el.h / 2).max(6) as i64;
            let cx = (el.x + el.w / 2) as i64;
            let cy = (el.y + el.h / 2) as i64;
            let dx = ((wx as i64) - cx).abs();
            let dy = ((wy as i64) - cy).abs();
            dx * ry + dy * rx <= (rx + 4) * (ry + 4)
        }
        ShapeKind::Line | ShapeKind::Arrow => {
            let (x2, y2) = el.end_point();
            point_segment_dist_sq(wx, wy, el.x, el.y, x2, y2) <= 100 // within 10px
        }
    }
}

/// Exact integer squared distance from point `(px, py)` to segment `(x1, y1)-(x2, y2)`.
pub fn point_segment_dist_sq(px: i32, py: i32, x1: i32, y1: i32, x2: i32, y2: i32) -> i64 {
    let vx = (x2 - x1) as i64;
    let vy = (y2 - y1) as i64;
    let wx = (px - x1) as i64;
    let wy = (py - y1) as i64;
    let len_sq = vx * vx + vy * vy;
    if len_sq == 0 {
        return wx * wx + wy * wy;
    }
    let dot = wx * vx + wy * vy;
    if dot <= 0 {
        return wx * wx + wy * wy;
    }
    if dot >= len_sq {
        let ex = (px - x2) as i64;
        let ey = (py - y2) as i64;
        return ex * ex + ey * ey;
    }
    // Distance^2 = (cross^2) / len_sq
    let cross = wx * vy - wy * vx;
    (cross * cross) / len_sq
}

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\p"),
            '\n' | '\r' => {}
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('p') => out.push('|'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::*;
    use crate::raster;
    use gui_core::{PixelFormat, SurfaceMut};

    #[test]
    fn default_document_loads_rich_starter_diagram() {
        let doc = Document::new();
        assert!(doc.elements.len() >= 9);
        assert!(doc.selected.is_some());
        assert!(doc.elements.iter().any(|e| e.kind == ShapeKind::Rect));
        assert!(doc.elements.iter().any(|e| e.kind == ShapeKind::Diamond));
        assert!(doc.elements.iter().any(|e| e.kind == ShapeKind::Ellipse));
        assert!(doc.elements.iter().any(|e| e.kind == ShapeKind::Arrow));
        assert!(doc.elements.iter().any(|e| e.kind == ShapeKind::Line));
        assert!(doc.elements.iter().any(|e| e.kind == ShapeKind::Text));
    }

    #[test]
    fn create_move_resize_and_hit_testing() {
        let mut doc = Document::new();
        doc.clear_all();
        doc.snap_grid = true;

        // Draw a rectangle via drag
        doc.tool = Tool::Rect;
        let (sx0, sy0) = doc.world_to_screen(42, 62);
        let (sx1, sy1) = doc.world_to_screen(182, 142);
        doc.begin_canvas_press(sx0, sy0, false);
        assert!(doc.update_canvas_drag(sx1, sy1));
        assert!(doc.finish_canvas_drag());
        assert_eq!(doc.elements.len(), 1);
        let el = &doc.elements[0];
        assert_eq!((el.x, el.y, el.w, el.h), (40, 60, 140, 80));

        // Hit-test inside the created rectangle
        let (mid_x, mid_y) = doc.world_to_screen(100, 100);
        assert_eq!(doc.hit_element(mid_x, mid_y), Some(el.id));

        // Move by dragging +40, +20
        doc.begin_canvas_press(mid_x, mid_y, false);
        let (dst_x, dst_y) = doc.world_to_screen(140, 120);
        assert!(doc.update_canvas_drag(dst_x, dst_y));
        assert!(doc.finish_canvas_drag());
        assert_eq!((doc.elements[0].x, doc.elements[0].y), (80, 80));

        // Resize via SE handle
        let handles = doc.selection_handles();
        let (_, se_x, se_y) = handles.iter().copied().find(|h| h.0 == Handle::SE).unwrap();
        assert_eq!(doc.hit_handle(se_x, se_y), Some(Handle::SE));
        doc.begin_canvas_press(se_x, se_y, false);
        let (new_se_x, new_se_y) = doc.world_to_screen(280, 220);
        assert!(doc.update_canvas_drag(new_se_x, new_se_y));
        assert!(doc.finish_canvas_drag());
        assert_eq!((doc.elements[0].w, doc.elements[0].h), (200, 140));
    }

    #[test]
    fn undo_redo_restores_full_history() {
        let mut doc = Document::new();
        let initial_count = doc.elements.len();
        assert!(doc.duplicate_selected());
        assert_eq!(doc.elements.len(), initial_count + 1);
        assert!(doc.delete_selected());
        assert_eq!(doc.elements.len(), initial_count);
        assert!(doc.undo());
        assert_eq!(doc.elements.len(), initial_count + 1);
        assert!(doc.undo());
        assert_eq!(doc.elements.len(), initial_count);
        assert!(doc.redo());
        assert_eq!(doc.elements.len(), initial_count + 1);
    }

    #[test]
    fn z_order_style_and_label_editing() {
        let mut doc = Document::new();
        let first_id = doc.elements[1].id; // "uitk Client"
        doc.select_id(Some(first_id));
        assert!(doc.bring_to_front());
        assert_eq!(doc.elements.last().unwrap().id, first_id);
        assert!(doc.send_to_back());
        assert_eq!(doc.elements[0].id, first_id);

        doc.set_stroke(4);
        doc.set_fill(3);
        doc.set_width(3);
        doc.set_style(StrokeStyle::Dashed);
        let el = doc.selected_element().unwrap();
        assert_eq!(el.stroke_idx, 4);
        assert_eq!(el.fill_idx, 3);
        assert_eq!(el.stroke_width, 3);
        assert_eq!(el.style, StrokeStyle::Dashed);

        let orig_len = el.label.len();
        assert!(doc.append_label_char('2'));
        assert_eq!(doc.selected_element().unwrap().label.len(), orig_len + 1);
        assert!(doc.backspace_label());
        assert_eq!(doc.selected_element().unwrap().label.len(), orig_len);

        // Nudge & selection cycling
        let orig_x = doc.selected_element().unwrap().x;
        assert!(doc.nudge_selected(20, 0));
        assert_eq!(doc.selected_element().unwrap().x, orig_x + 20);
        doc.cycle_selection();
        assert_ne!(doc.selected, Some(first_id));
    }

    #[test]
    fn serialize_and_deserialize_round_trip_with_special_chars() {
        let mut doc = Document::new();
        doc.canvas_theme = CanvasTheme::Paper;
        doc.show_grid = false;
        if let Some(el) = doc.selected_element_mut() {
            el.label = String::from("Pipe | A \\ B");
        }
        let saved = doc.serialize_scene();
        let mut restored = Document::new();
        assert!(restored.deserialize_scene(&saved));
        assert_eq!(restored.canvas_theme, CanvasTheme::Paper);
        assert!(!restored.show_grid);
        assert_eq!(restored.elements.len(), doc.elements.len());
        assert!(restored.elements.iter().any(|e| e.label == "Pipe | A \\ B"));

        // Corrupt input is rejected safely without panicking
        assert!(!restored.deserialize_scene("BAD_HEADER\nE|rect|x|y"));
    }

    #[test]
    fn svg_export_generates_valid_xml_for_all_shapes() {
        let mut doc = Document::new();
        if let Some(el) = doc.selected_element_mut() {
            el.label = String::from("A < B & C");
        }
        let svg = doc.export_svg();
        assert!(svg.starts_with("<?xml version=\"1.0\""));
        assert!(svg.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.contains("<rect "));
        assert!(svg.contains("<ellipse "));
        assert!(svg.contains("<polygon "));
        assert!(svg.contains("<line "));
        assert!(svg.contains("marker-end=\"url(#arr-"));
        assert!(svg.contains("A &lt; B &amp; C"));
        assert!(svg.trim_end().ends_with("</svg>"));
    }

    #[test]
    fn diamond_ellipse_and_arrow_hit_geometry() {
        let mut doc = Document::new();
        doc.clear_all();
        let dia = doc.add_element(
            Element {
                id: 0,
                kind: ShapeKind::Diamond,
                x: 100,
                y: 100,
                w: 100,
                h: 100,
                stroke_idx: 3,
                fill_idx: 3,
                stroke_width: 2,
                style: StrokeStyle::Solid,
                label: String::from("Decision"),
            },
            false,
        );
        // Center hits diamond, far corner of bounding box misses diamond
        let (cx, cy) = doc.world_to_screen(150, 150);
        let (corner_x, corner_y) = doc.world_to_screen(102, 102);
        assert_eq!(doc.hit_element(cx, cy), Some(dia));
        assert_eq!(doc.hit_element(corner_x, corner_y), None);

        // Arrow diagonal segment hit
        let arr = doc.add_element(
            Element {
                id: 0,
                kind: ShapeKind::Arrow,
                x: 300,
                y: 100,
                w: 100,
                h: 100,
                stroke_idx: 1,
                fill_idx: 0,
                stroke_width: 2,
                style: StrokeStyle::Solid,
                label: String::new(),
            },
            false,
        );
        let (on_line_x, on_line_y) = doc.world_to_screen(350, 150);
        let (off_line_x, off_line_y) = doc.world_to_screen(350, 180);
        assert_eq!(doc.hit_element(on_line_x, on_line_y), Some(arr));
        assert_eq!(doc.hit_element(off_line_x, off_line_y), None);
    }

    #[test]
    fn presets_cycle_cleanly_and_zoom_clamps() {
        let mut doc = Document::new();
        assert_eq!(doc.preset, PresetKind::OsArchitecture);
        let p2 = doc.preset.next();
        doc.load_preset(p2, true);
        assert_eq!(doc.preset, PresetKind::CiPipeline);
        assert!(doc.elements.len() >= 8);
        let p3 = doc.preset.next();
        doc.load_preset(p3, true);
        assert_eq!(doc.preset, PresetKind::MindMap);
        assert!(doc.elements.len() >= 9);

        doc.zoom_in();
        assert_eq!(doc.zoom_pct, 125);
        doc.zoom_in();
        assert_eq!(doc.zoom_pct, 150);
        doc.zoom_in();
        assert_eq!(doc.zoom_pct, 150);
        doc.zoom_out();
        doc.zoom_out();
        doc.zoom_out();
        assert_eq!(doc.zoom_pct, 75);
        doc.zoom_out();
        assert_eq!(doc.zoom_pct, 75);
    }

    #[test]
    fn layout_controls_fit_inside_window_without_overlap() {
        let win_bounds = Rect::from_xywh(0, 0, WIN_W as i32, WIN_H as i32);
        let toolbar_rects = [
            tool_rect(0),
            tool_rect(1),
            tool_rect(2),
            tool_rect(3),
            tool_rect(4),
            tool_rect(5),
            tool_rect(6),
            undo_rect(),
            redo_rect(),
            grid_rect(),
            snap_rect(),
            theme_rect(),
            preset_rect(),
            save_rect(),
            export_svg_rect(),
        ];
        for (i, a) in toolbar_rects.iter().enumerate() {
            assert_eq!(a.intersect(win_bounds), *a, "toolbar rect {i} out of bounds");
            assert_eq!(a.intersect(TOOLBAR_RECT), *a, "toolbar rect {i} outside toolbar");
            for (j, b) in toolbar_rects.iter().enumerate() {
                if i < j {
                    assert!(a.intersect(*b).is_empty(), "toolbar overlap {i} vs {j}");
                }
            }
        }
        assert_eq!(hit_ui(preset_rect().left + 10, preset_rect().top + 10, 5), Some(UiTarget::PresetCycle));
        assert_eq!(hit_ui(export_svg_rect().left + 10, export_svg_rect().top + 10, 5), Some(UiTarget::ExportSvgBtn));
        assert_eq!(hit_ui(label_input_rect().left + 10, label_input_rect().top + 10, 5), Some(UiTarget::LabelInput));
        assert_eq!(hit_ui(layer_scroll_up_rect().left + 5, layer_scroll_up_rect().top + 5, 7), Some(UiTarget::LayerScrollUp));
        assert_eq!(hit_ui(layer_scroll_down_rect().left + 5, layer_scroll_down_rect().top + 5, 7), Some(UiTarget::LayerScrollDown));
        assert_eq!(hit_ui(zoom_label_rect().left + 5, zoom_label_rect().top + 5, 5), Some(UiTarget::ZoomReset));
        assert_eq!(hit_ui(CANVAS_RECT.left + 40, CANVAS_RECT.top + 40, 5), Some(UiTarget::Canvas));

        // Sidebar header & zoom controls have zero overlap and fit in bounds
        let sidebar_hdr_rects = [
            layers_header_rect(),
            layer_scroll_up_rect(),
            layer_scroll_down_rect(),
            clear_btn_rect(),
        ];
        for (i, a) in sidebar_hdr_rects.iter().enumerate() {
            assert_eq!(a.intersect(SIDEBAR_RECT), *a, "sidebar hdr {i} outside sidebar");
            for (j, b) in sidebar_hdr_rects.iter().enumerate() {
                if i < j {
                    assert!(a.intersect(*b).is_empty(), "sidebar hdr overlap {i} vs {j}");
                }
            }
        }
        let zoom_rects = [zoom_out_rect(), zoom_label_rect(), zoom_in_rect()];
        for (i, a) in zoom_rects.iter().enumerate() {
            assert_eq!(a.intersect(CANVAS_RECT), *a, "zoom rect {i} outside canvas");
            for (j, b) in zoom_rects.iter().enumerate() {
                if i < j {
                    assert!(a.intersect(*b).is_empty(), "zoom overlap {i} vs {j}");
                }
            }
        }
    }

    #[test]
    fn label_edit_undo_grouping_and_view_reset() {
        let mut doc = Document::new();
        let orig = doc.selected_element().unwrap().label.clone();
        doc.set_editing_label(true);
        assert!(doc.append_label_char('!'));
        assert!(doc.append_label_char('!'));
        assert_eq!(doc.undo_stack.len(), 1, "typing session should group into one undo snapshot");
        assert!(doc.undo());
        assert_eq!(doc.selected_element().unwrap().label, orig);

        assert!(doc.set_selected_label("Clean\nTitle\t2"));
        assert_eq!(doc.selected_element().unwrap().label, "Clean Title 2");

        let before_sel = doc.selected;
        doc.cycle_selection();
        assert_ne!(doc.selected, before_sel);
        doc.cycle_selection_prev();
        assert_eq!(doc.selected, before_sel);

        doc.zoom_in();
        doc.pan_x = 40;
        doc.pan_y = -20;
        doc.reset_view();
        assert_eq!((doc.zoom_pct, doc.pan_x, doc.pan_y), (100, 0, 0));
    }

    #[test]
    fn rasterizer_renders_scene_onto_surface_without_panicking() {
        let doc = Document::new();
        let mut pixels = alloc::vec![0u8; (WIN_W * WIN_H * 4) as usize];
        let mut surf = SurfaceMut::new(
            WIN_W,
            WIN_H,
            (WIN_W * 4) as usize,
            PixelFormat::Bgrx,
            &mut pixels,
        )
        .unwrap();
        raster::paint_canvas_geometry(&mut surf, &doc);
        for (i, t) in Tool::ALL.iter().copied().enumerate() {
            raster::draw_tool_icon(&mut surf, tool_rect(i), t, Color::rgb(240, 245, 250));
        }
        // Verify canvas pixels were actually painted (not all zero)
        let non_zero = pixels.iter().filter(|&&b| b != 0).count();
        assert!(non_zero > 50_000, "expected painted canvas pixels, got {non_zero}");
    }
}
