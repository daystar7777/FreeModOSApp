//! VectorStudio Pro — Multi-layer vector document engine, tools, Bezier Pen drafting,
//! alignment, transforms, Undo/Redo, and FsBackend `.svg`/`.png`/`.pdf` I/O.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::SemanticLogger;

use studio_io::{encode_png, FsBackend};

use crate::geom::{
    normalize_angle, scale_shape, shape_bbox, shape_rotation_affine, translate_shape, BezierAnchor,
    ColorRgba, FillStyle, LinearGradient, Pt, Shape, ShapeKind, ShapeStyle, VectorLayer,
};
use crate::raster::render_to_image;
use crate::svg::{export_pdf, parse_svg, write_svg};

pub const DEFAULT_ARTBOARD_W: i32 = 640;
pub const DEFAULT_ARTBOARD_H: i32 = 420;
pub const GRID_STEP: f32 = 16.0;
const MAX_UNDO: usize = 40;

pub const SWATCH_COUNT: usize = 8;

pub const PALETTE: [(u32, &str); SWATCH_COUNT] = [
    (0x2563EB, "Royal Blue"),
    (0x06B6D4, "Cyan"),
    (0x10B981, "Emerald"),
    (0xF59E0B, "Amber"),
    (0xF43F5E, "Rose"),
    (0x8B5CF6, "Violet"),
    (0xF8FAFC, "White"),
    (0x0F172A, "Ink"),
];

pub fn swatch_color(idx: usize) -> ColorRgba {
    let (hex, _) = PALETTE[idx % SWATCH_COUNT];
    ColorRgba::from_hex(hex)
}

pub fn swatch_name(idx: usize) -> &'static str {
    PALETTE[idx % SWATCH_COUNT].1
}

/// Companion gradient stop color for a given primary palette swatch.
pub fn gradient_pair_color(idx: usize) -> ColorRgba {
    let pair = match idx % SWATCH_COUNT {
        0 => 0x06B6D4, // Blue -> Cyan
        1 => 0x10B981, // Cyan -> Emerald
        2 => 0x0EA5E9, // Emerald -> Sky
        3 => 0xF43F5E, // Amber -> Rose
        4 => 0x8B5CF6, // Rose -> Violet
        5 => 0xEC4899, // Violet -> Pink
        6 => 0xCBD5E1, // White -> Slate Light
        _ => 0x334155, // Ink -> Slate
    };
    ColorRgba::from_hex(pair)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Pen,
    Rect,
    RoundRect,
    Ellipse,
    StarPoly,
    Line,
    Text,
}

impl Tool {
    pub const ALL: [Tool; 8] = [
        Tool::Select,
        Tool::Pen,
        Tool::Rect,
        Tool::RoundRect,
        Tool::Ellipse,
        Tool::StarPoly,
        Tool::Line,
        Tool::Text,
    ];

    pub fn from_index(i: usize) -> Self {
        Self::ALL[i % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Pen => "Pen Bezier",
            Tool::Rect => "Rect",
            Tool::RoundRect => "RoundRect",
            Tool::Ellipse => "Ellipse",
            Tool::StarPoly => "Star/Poly",
            Tool::Line => "Line/Arrow",
            Tool::Text => "Text",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Tool::Select => "Sel",
            Tool::Pen => "Pen",
            Tool::Rect => "Rec",
            Tool::RoundRect => "Rnd",
            Tool::Ellipse => "Ell",
            Tool::StarPoly => "Str",
            Tool::Line => "Arr",
            Tool::Text => "Txt",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Tool::Select => "V",
            Tool::Pen => "P",
            Tool::Rect => "R",
            Tool::RoundRect => "U",
            Tool::Ellipse => "E",
            Tool::StarPoly => "S",
            Tool::Line => "L",
            Tool::Text => "T",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignKind {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
}

impl AlignKind {
    pub const ALL: [AlignKind; 6] = [
        AlignKind::Left,
        AlignKind::CenterH,
        AlignKind::Right,
        AlignKind::Top,
        AlignKind::CenterV,
        AlignKind::Bottom,
    ];

    pub fn short_label(self) -> &'static str {
        match self {
            AlignKind::Left => "L",
            AlignKind::CenterH => "C",
            AlignKind::Right => "R",
            AlignKind::Top => "T",
            AlignKind::CenterV => "M",
            AlignKind::Bottom => "B",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AlignKind::Left => "Align Left",
            AlignKind::CenterH => "Align Center H",
            AlignKind::Right => "Align Right",
            AlignKind::Top => "Align Top",
            AlignKind::CenterV => "Align Center V",
            AlignKind::Bottom => "Align Bottom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    LayersStyle,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    TextContent,
    Filename,
}

#[derive(Debug, Clone)]
struct DocSnapshot {
    layers: Vec<VectorLayer>,
    active_layer: usize,
    selected: Option<u32>,
    next_id: u32,
}

#[derive(Debug, Clone)]
pub enum DragState {
    MoveShape {
        shape_id: u32,
        last_pt: Pt,
        moved: bool,
    },
    MoveAnchor {
        shape_id: u32,
        anchor_idx: usize,
        moved: bool,
    },
    MoveInHandle {
        shape_id: u32,
        anchor_idx: usize,
        moved: bool,
    },
    MoveOutHandle {
        shape_id: u32,
        anchor_idx: usize,
        moved: bool,
    },
    CreateShape {
        tool: Tool,
        start: Pt,
        current: Pt,
    },
    PenPullHandle {
        anchor_idx: usize,
    },
}

pub struct Document {
    pub artboard_w: i32,
    pub artboard_h: i32,
    pub artboard_dark: bool,
    pub layers: Vec<VectorLayer>,
    pub active_layer: usize,
    pub selected: Option<u32>,
    pub next_id: u32,

    pub tool: Tool,
    pub fill_idx: usize,
    pub stroke_idx: usize,
    pub use_gradient: bool,
    pub gradient_angle: f32,
    pub stroke_width: f32,
    pub opacity: u8,
    pub star_mode: bool,

    pub snap_grid: bool,
    pub show_handles: bool,

    pub inspector_tab: InspectorTab,
    pub focus: FocusField,
    pub file_path: String,
    pub home_files: Vec<String>,
    pub status: String,
    pub dirty: bool,
    pub cursor_art: Pt,

    pub pen_draft: Vec<BezierAnchor>,
    pub drag: Option<DragState>,
    pub shape_scroll: usize,
    pub artboard_rev: u64,
    pub sem_log: SemanticLogger,

    undo_stack: Vec<DocSnapshot>,
    redo_stack: Vec<DocSnapshot>,
}

impl Document {
    pub fn new() -> Self {
        let mut doc = Self {
            artboard_w: DEFAULT_ARTBOARD_W,
            artboard_h: DEFAULT_ARTBOARD_H,
            artboard_dark: false,
            layers: Vec::new(),
            active_layer: 0,
            selected: None,
            next_id: 1,

            tool: Tool::Select,
            fill_idx: 0,
            stroke_idx: 7,
            use_gradient: false,
            gradient_angle: 35.0,
            stroke_width: 2.0,
            opacity: 100,
            star_mode: true,

            snap_grid: true,
            show_handles: true,

            inspector_tab: InspectorTab::LayersStyle,
            focus: FocusField::None,
            file_path: String::from("/home/artwork.svg"),
            home_files: Vec::new(),
            status: String::from("VectorStudio Pro ready — 3-layer vector illustration loaded"),
            dirty: false,
            cursor_art: Pt::new(320.0, 210.0),

            pen_draft: Vec::new(),
            drag: None,
            shape_scroll: 0,
            artboard_rev: 1,
            sem_log: SemanticLogger::new("vectorstudio"),

            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.load_starter_illustration();
        doc
    }

    #[inline]
    pub fn bump_artboard_rev(&mut self) {
        self.artboard_rev = self.artboard_rev.wrapping_add(1);
    }

    pub fn active_layer_shape_count(&self) -> usize {
        self.layers
            .get(self.active_layer)
            .map(|l| l.shapes.len())
            .unwrap_or(0)
    }

    pub fn max_shape_scroll(&self) -> usize {
        self.active_layer_shape_count()
            .saturating_sub(crate::layout::MAX_VISIBLE_SHAPES)
    }

    pub fn clamp_shape_scroll(&mut self) {
        self.shape_scroll = self.shape_scroll.min(self.max_shape_scroll());
    }

    pub fn scroll_shapes(&mut self, delta: isize) -> bool {
        let max_s = self.max_shape_scroll();
        let cur = self.shape_scroll.min(max_s);
        let next = if delta < 0 {
            cur.saturating_sub((-delta) as usize)
        } else {
            (cur + delta as usize).min(max_s)
        };
        self.shape_scroll = next;
        let total = self.active_layer_shape_count();
        if total > 0 {
            let start = next + 1;
            let end = (next + crate::layout::MAX_VISIBLE_SHAPES).min(total);
            self.status = format!("Objects: showing {start}-{end} of {total}");
        }
        next != cur
    }

    fn ensure_selected_visible_in_list(&mut self) {
        let Some(sid) = self.selected else {
            self.clamp_shape_scroll();
            return;
        };
        let Some(layer) = self.layers.get(self.active_layer) else {
            self.shape_scroll = 0;
            return;
        };
        let len = layer.shapes.len();
        if let Some(si) = layer.shapes.iter().position(|s| s.id == sid) {
            let disp = len - 1 - si;
            if disp < self.shape_scroll {
                self.shape_scroll = disp;
            } else if disp >= self.shape_scroll + crate::layout::MAX_VISIBLE_SHAPES {
                self.shape_scroll = disp + 1 - crate::layout::MAX_VISIBLE_SHAPES;
            }
        }
        self.clamp_shape_scroll();
    }

    pub fn artboard_bg(&self) -> ColorRgba {
        if self.artboard_dark {
            ColorRgba::from_hex(0x0B1120)
        } else {
            ColorRgba::from_hex(0xFFFFFF)
        }
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn snapshot(&self) -> DocSnapshot {
        DocSnapshot {
            layers: self.layers.clone(),
            active_layer: self.active_layer,
            selected: self.selected,
            next_id: self.next_id,
        }
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
        self.dirty = true;
        self.bump_artboard_rev();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.snapshot());
        self.layers = prev.layers;
        self.active_layer = prev.active_layer.min(self.layers.len().saturating_sub(1));
        self.selected = prev.selected;
        self.next_id = prev.next_id;
        self.pen_draft.clear();
        self.drag = None;
        self.clamp_shape_scroll();
        self.bump_artboard_rev();
        self.status = String::from("Undo");
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.snapshot());
        self.layers = next.layers;
        self.active_layer = next.active_layer.min(self.layers.len().saturating_sub(1));
        self.selected = next.selected;
        self.next_id = next.next_id;
        self.pen_draft.clear();
        self.drag = None;
        self.clamp_shape_scroll();
        self.bump_artboard_rev();
        self.status = String::from("Redo");
        true
    }

    pub fn total_shapes(&self) -> usize {
        self.layers.iter().map(|l| l.shapes.len()).sum()
    }

    /// Load the vibrant 3-layer showcase vector illustration on startup.
    pub fn load_starter_illustration(&mut self) {
        self.artboard_w = DEFAULT_ARTBOARD_W;
        self.artboard_h = DEFAULT_ARTBOARD_H;
        self.artboard_dark = false;
        self.layers.clear();
        self.next_id = 1;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.pen_draft.clear();
        self.drag = None;

        // Layer 1: Background
        let l1_id = self.alloc_id();
        let mut l1 = VectorLayer::new(l1_id, "Background");
        let card_id = self.alloc_id();
        l1.shapes.push(Shape {
            id: card_id,
            name: String::from("Gradient Card"),
            kind: ShapeKind::Rect { x: 20.0, y: 20.0, w: 600.0, h: 380.0, rx: 22.0 },
            style: ShapeStyle {
                fill: FillStyle::LinearGradient(LinearGradient::new(
                    ColorRgba::from_hex(0x1E3A8A),
                    ColorRgba::from_hex(0x0F172A),
                    135.0,
                )),
                stroke: Some(ColorRgba::from_hex(0x38BDF8)),
                stroke_width: 2.0,
                opacity: 100,
                rotation_deg: 0.0,
            },
        });
        let panel_id = self.alloc_id();
        l1.shapes.push(Shape {
            id: panel_id,
            name: String::from("Inner Frame"),
            kind: ShapeKind::Rect { x: 44.0, y: 104.0, w: 552.0, h: 252.0, rx: 16.0 },
            style: ShapeStyle {
                fill: FillStyle::Solid(ColorRgba::from_hex(0x0B1120)),
                stroke: Some(ColorRgba::from_hex(0x1E40AF)),
                stroke_width: 1.5,
                opacity: 58,
                rotation_deg: 0.0,
            },
        });
        let grid_line_id = self.alloc_id();
        l1.shapes.push(Shape {
            id: grid_line_id,
            name: String::from("Horizon Accent"),
            kind: ShapeKind::Line {
                x1: 58.0,
                y1: 288.0,
                x2: 582.0,
                y2: 288.0,
                arrow_end: false,
            },
            style: ShapeStyle {
                fill: FillStyle::None,
                stroke: Some(ColorRgba::from_hex(0x38BDF8)),
                stroke_width: 1.0,
                opacity: 30,
                rotation_deg: 0.0,
            },
        });
        self.layers.push(l1);

        // Layer 2: Vector Artwork
        let l2_id = self.alloc_id();
        let mut l2 = VectorLayer::new(l2_id, "Vector Artwork");

        // Translucent overlapping circles
        let c1_id = self.alloc_id();
        l2.shapes.push(Shape {
            id: c1_id,
            name: String::from("Violet Orb"),
            kind: ShapeKind::Ellipse { cx: 146.0, cy: 192.0, rx: 50.0, ry: 50.0 },
            style: ShapeStyle {
                fill: FillStyle::Solid(ColorRgba::from_hex(0x8B5CF6)),
                stroke: Some(ColorRgba::from_hex(0xDDD6FE)),
                stroke_width: 2.0,
                opacity: 68,
                rotation_deg: 0.0,
            },
        });
        let c2_id = self.alloc_id();
        l2.shapes.push(Shape {
            id: c2_id,
            name: String::from("Sky Orb"),
            kind: ShapeKind::Ellipse { cx: 196.0, cy: 212.0, rx: 40.0, ry: 40.0 },
            style: ShapeStyle {
                fill: FillStyle::Solid(ColorRgba::from_hex(0x38BDF8)),
                stroke: Some(ColorRgba::from_hex(0xE0F2FE)),
                stroke_width: 2.0,
                opacity: 58,
                rotation_deg: 0.0,
            },
        });

        // Flowing Cubic Bezier Ribbon Wave (selected by default to showcase Bezier handles!)
        let wave_id = self.alloc_id();
        l2.shapes.push(Shape {
            id: wave_id,
            name: String::from("Bezier Ribbon"),
            kind: ShapeKind::BezierPath {
                anchors: vec![
                    BezierAnchor::with_handles(74.0, 294.0, -24.0, 24.0, 44.0, -68.0),
                    BezierAnchor::with_handles(232.0, 212.0, -56.0, -14.0, 56.0, 14.0),
                    BezierAnchor::with_handles(396.0, 246.0, -48.0, 44.0, 44.0, -42.0),
                    BezierAnchor::with_handles(452.0, 286.0, 18.0, -24.0, -54.0, 44.0),
                    BezierAnchor::with_handles(220.0, 304.0, 66.0, -22.0, -66.0, 22.0),
                ],
                closed: true,
            },
            style: ShapeStyle {
                fill: FillStyle::LinearGradient(LinearGradient::new(
                    ColorRgba::from_hex(0x06B6D4),
                    ColorRgba::from_hex(0x10B981),
                    20.0,
                )),
                stroke: Some(ColorRgba::from_hex(0xE0F2FE)),
                stroke_width: 2.5,
                opacity: 92,
                rotation_deg: 0.0,
            },
        });

        // Open warm Bezier accent stroke
        let arc_id = self.alloc_id();
        l2.shapes.push(Shape {
            id: arc_id,
            name: String::from("Warm Curve"),
            kind: ShapeKind::BezierPath {
                anchors: vec![
                    BezierAnchor::with_handles(96.0, 154.0, 0.0, 0.0, 64.0, -32.0),
                    BezierAnchor::with_handles(268.0, 152.0, -54.0, 22.0, 54.0, -22.0),
                    BezierAnchor::with_handles(426.0, 166.0, -46.0, -18.0, 0.0, 0.0),
                ],
                closed: false,
            },
            style: ShapeStyle {
                fill: FillStyle::None,
                stroke: Some(ColorRgba::from_hex(0xF59E0B)),
                stroke_width: 3.5,
                opacity: 95,
                rotation_deg: 0.0,
            },
        });

        // 5-Point Star Emblem
        let star_id = self.alloc_id();
        l2.shapes.push(Shape {
            id: star_id,
            name: String::from("Gold Star"),
            kind: ShapeKind::Polygon {
                cx: 520.0,
                cy: 214.0,
                r: 46.0,
                sides: 5,
                inner_ratio: 0.45,
            },
            style: ShapeStyle {
                fill: FillStyle::LinearGradient(LinearGradient::new(
                    ColorRgba::from_hex(0xFBBF24),
                    ColorRgba::from_hex(0xF97316),
                    90.0,
                )),
                stroke: Some(ColorRgba::from_hex(0xFEF3C7)),
                stroke_width: 2.0,
                opacity: 100,
                rotation_deg: 0.0,
            },
        });

        // Vector Arrow callout
        let arrow_id = self.alloc_id();
        l2.shapes.push(Shape {
            id: arrow_id,
            name: String::from("Vector Arrow"),
            kind: ShapeKind::Line {
                x1: 356.0,
                y1: 326.0,
                x2: 492.0,
                y2: 274.0,
                arrow_end: true,
            },
            style: ShapeStyle {
                fill: FillStyle::None,
                stroke: Some(ColorRgba::from_hex(0x34D399)),
                stroke_width: 3.0,
                opacity: 100,
                rotation_deg: 0.0,
            },
        });
        self.layers.push(l2);

        // Layer 3: Typography
        let l3_id = self.alloc_id();
        let mut l3 = VectorLayer::new(l3_id, "Typography");

        let title_id = self.alloc_id();
        l3.shapes.push(Shape {
            id: title_id,
            name: String::from("Main Title"),
            kind: ShapeKind::Text {
                x: 48.0,
                y: 72.0,
                font_size: 26.0,
                content: String::from("FreeModOS Vector"),
            },
            style: ShapeStyle {
                fill: FillStyle::Solid(ColorRgba::from_hex(0xF8FAFC)),
                stroke: None,
                stroke_width: 0.0,
                opacity: 100,
                rotation_deg: 0.0,
            },
        });

        let badge_bg_id = self.alloc_id();
        l3.shapes.push(Shape {
            id: badge_bg_id,
            name: String::from("Badge Pill"),
            kind: ShapeKind::Rect { x: 446.0, y: 44.0, w: 148.0, h: 32.0, rx: 14.0 },
            style: ShapeStyle {
                fill: FillStyle::LinearGradient(LinearGradient::new(
                    ColorRgba::from_hex(0x0284C7),
                    ColorRgba::from_hex(0x6366F1),
                    0.0,
                )),
                stroke: Some(ColorRgba::from_hex(0x7DD3FC)),
                stroke_width: 1.5,
                opacity: 100,
                rotation_deg: 0.0,
            },
        });

        let badge_txt_id = self.alloc_id();
        l3.shapes.push(Shape {
            id: badge_txt_id,
            name: String::from("Badge Text"),
            kind: ShapeKind::Text {
                x: 464.0,
                y: 66.0,
                font_size: 14.0,
                content: String::from("SVG 1.1 Studio"),
            },
            style: ShapeStyle {
                fill: FillStyle::Solid(ColorRgba::from_hex(0xFFFFFF)),
                stroke: None,
                stroke_width: 0.0,
                opacity: 100,
                rotation_deg: 0.0,
            },
        });

        let sub_id = self.alloc_id();
        l3.shapes.push(Shape {
            id: sub_id,
            name: String::from("Subtitle"),
            kind: ShapeKind::Text {
                x: 48.0,
                y: 382.0,
                font_size: 13.0,
                content: String::from("Bezier Curves | Gradients | PDF & PNG"),
            },
            style: ShapeStyle {
                fill: FillStyle::Solid(ColorRgba::from_hex(0x94A3B8)),
                stroke: None,
                stroke_width: 0.0,
                opacity: 100,
                rotation_deg: 0.0,
            },
        });
        self.layers.push(l3);

        self.active_layer = 1; // "Vector Artwork"
        self.selected = Some(wave_id);
        self.shape_scroll = 0;
        self.dirty = false;
        self.bump_artboard_rev();
        self.status = String::from("Starter illustration ready (3 layers, 13 vector objects)");
    }

    pub fn new_blank_document(&mut self) {
        self.push_undo();
        self.artboard_w = DEFAULT_ARTBOARD_W;
        self.artboard_h = DEFAULT_ARTBOARD_H;
        self.layers.clear();
        let l1 = self.alloc_id();
        self.layers.push(VectorLayer::new(l1, "Layer 1"));
        self.active_layer = 0;
        self.selected = None;
        self.shape_scroll = 0;
        self.pen_draft.clear();
        self.drag = None;
        self.status = String::from("New 640x420 blank artboard created");
    }

    // ========================================================================
    // Selection & Layer Lookup Helpers
    // ========================================================================

    pub fn find_shape_pos(&self, id: u32) -> Option<(usize, usize)> {
        for (li, layer) in self.layers.iter().enumerate() {
            if let Some(si) = layer.shapes.iter().position(|s| s.id == id) {
                return Some((li, si));
            }
        }
        None
    }

    pub fn selected_shape(&self) -> Option<&Shape> {
        let id = self.selected?;
        let (li, si) = self.find_shape_pos(id)?;
        Some(&self.layers[li].shapes[si])
    }

    pub fn selected_shape_mut(&mut self) -> Option<&mut Shape> {
        let id = self.selected?;
        let (li, si) = self.find_shape_pos(id)?;
        Some(&mut self.layers[li].shapes[si])
    }

    pub fn select_shape(&mut self, id: Option<u32>) {
        self.selected = id;
        if let Some(sid) = id {
            if let Some((li, si)) = self.find_shape_pos(sid) {
                if self.active_layer != li {
                    self.active_layer = li;
                    self.shape_scroll = 0;
                }
                let st = self.layers[li].shapes[si].style.clone();
                self.stroke_width = st.stroke_width;
                self.opacity = st.opacity;
                self.use_gradient = matches!(st.fill, FillStyle::LinearGradient(_));
                if let FillStyle::LinearGradient(g) = st.fill {
                    self.gradient_angle = g.angle_deg;
                }
                self.ensure_selected_visible_in_list();
            }
        }
    }

    pub fn current_style(&self) -> ShapeStyle {
        let fill_col = swatch_color(self.fill_idx);
        let fill = if self.use_gradient {
            FillStyle::LinearGradient(LinearGradient::new(
                fill_col,
                gradient_pair_color(self.fill_idx),
                self.gradient_angle,
            ))
        } else {
            FillStyle::Solid(fill_col)
        };
        ShapeStyle {
            fill,
            stroke: Some(swatch_color(self.stroke_idx)),
            stroke_width: self.stroke_width,
            opacity: self.opacity,
            rotation_deg: 0.0,
        }
    }

    pub fn snap_pt(&self, p: Pt) -> Pt {
        if !self.snap_grid {
            return p;
        }
        Pt::new(
            libm::roundf(p.x / GRID_STEP) * GRID_STEP,
            libm::roundf(p.y / GRID_STEP) * GRID_STEP,
        )
    }

    // ========================================================================
    // Layer Operations
    // ========================================================================

    pub fn add_layer(&mut self) {
        self.add_layer_named(None);
    }

    pub fn add_layer_named(&mut self, custom_name: Option<&str>) {
        self.push_undo();
        let id = self.alloc_id();
        let name = match custom_name.map(str::trim).filter(|s| !s.is_empty()) {
            Some(n) => String::from(n),
            None => format!("Layer {}", self.layers.len() + 1),
        };
        self.layers.push(VectorLayer::new(id, name.clone()));
        self.active_layer = self.layers.len() - 1;
        self.shape_scroll = 0;
        self.status = format!("Added {name}");
    }

    pub fn delete_layer(&mut self, idx: usize) -> bool {
        if self.layers.len() <= 1 || idx >= self.layers.len() {
            return false;
        }
        self.push_undo();
        let removed = self.layers.remove(idx);
        if self.active_layer >= self.layers.len() {
            self.active_layer = self.layers.len() - 1;
        }
        if let Some(sid) = self.selected {
            if self.find_shape_pos(sid).is_none() {
                self.selected = self.layers[self.active_layer].shapes.last().map(|s| s.id);
            }
        }
        self.clamp_shape_scroll();
        self.status = format!("Deleted layer '{}'", removed.name);
        true
    }

    pub fn set_layer_visible(&mut self, idx: usize, visible: bool) -> bool {
        if idx >= self.layers.len() {
            return false;
        }
        if self.layers[idx].visible != visible {
            self.push_undo();
            self.layers[idx].visible = visible;
        }
        let vis = if visible { "shown" } else { "hidden" };
        let name = self.layers[idx].name.clone();
        self.status = format!("Layer '{name}' {vis}");
        true
    }

    pub fn select_layer(&mut self, idx: usize) {
        if idx < self.layers.len() {
            self.active_layer = idx;
            self.shape_scroll = 0;
            let name = self.layers[idx].name.clone();
            self.status = format!("Active layer: {name}");
        }
    }

    pub fn toggle_layer_visible(&mut self, idx: usize) {
        if idx < self.layers.len() {
            self.push_undo();
            self.layers[idx].visible = !self.layers[idx].visible;
            let vis = if self.layers[idx].visible { "shown" } else { "hidden" };
            let name = self.layers[idx].name.clone();
            self.status = format!("Layer '{name}' {vis}");
        }
    }

    // ========================================================================
    // Styling, Alignment, Z-Order, Transforms, Duplicate & Delete
    // ========================================================================

    pub fn set_fill_swatch(&mut self, idx: usize) {
        self.fill_idx = idx % SWATCH_COUNT;
        let col = swatch_color(self.fill_idx);
        let use_grad = self.use_gradient;
        let pair = gradient_pair_color(self.fill_idx);
        let ang = self.gradient_angle;
        if self.selected.is_some() {
            self.push_undo();
            if let Some(sh) = self.selected_shape_mut() {
                sh.style.fill = if use_grad {
                    FillStyle::LinearGradient(LinearGradient::new(col, pair, ang))
                } else {
                    FillStyle::Solid(col)
                };
            }
        }
        self.status = format!("Fill: {}", swatch_name(self.fill_idx));
    }

    pub fn set_stroke_swatch(&mut self, idx: usize) {
        self.stroke_idx = idx % SWATCH_COUNT;
        let col = swatch_color(self.stroke_idx);
        if self.selected.is_some() {
            self.push_undo();
            if let Some(sh) = self.selected_shape_mut() {
                sh.style.stroke = Some(col);
                if sh.style.stroke_width < 0.5 {
                    sh.style.stroke_width = 2.0;
                }
            }
        }
        self.status = format!("Stroke: {}", swatch_name(self.stroke_idx));
    }

    pub fn toggle_gradient(&mut self) {
        self.set_gradient_enabled(!self.use_gradient);
    }

    pub fn set_gradient_enabled(&mut self, enabled: bool) {
        self.use_gradient = enabled;
        let use_grad = self.use_gradient;
        let col = swatch_color(self.fill_idx);
        let pair = gradient_pair_color(self.fill_idx);
        let ang = self.gradient_angle;
        if self.selected.is_some() {
            self.push_undo();
            if let Some(sh) = self.selected_shape_mut() {
                let base = sh.style.fill.primary_color().unwrap_or(col);
                sh.style.fill = if use_grad {
                    FillStyle::LinearGradient(LinearGradient::new(base, pair, ang))
                } else {
                    FillStyle::Solid(base)
                };
            }
        }
        self.status = String::from(if self.use_gradient {
            "Fill mode: Linear Gradient"
        } else {
            "Fill mode: Solid Color"
        });
    }

    pub fn step_gradient_angle(&mut self) {
        self.set_gradient_angle(self.gradient_angle + 45.0);
    }

    pub fn set_gradient_angle(&mut self, deg: f32) {
        self.gradient_angle = normalize_angle(deg);
        let ang = self.gradient_angle;
        if self.selected.is_some() {
            self.push_undo();
            if let Some(sh) = self.selected_shape_mut() {
                if let FillStyle::LinearGradient(ref mut g) = sh.style.fill {
                    g.angle_deg = ang;
                }
            }
        }
        self.status = format!("Gradient angle: {} deg", ang as i32);
    }

    pub fn adjust_stroke_width(&mut self, delta: f32) {
        self.set_stroke_width(self.stroke_width + delta);
    }

    pub fn set_stroke_width(&mut self, width: f32) {
        self.stroke_width = width.clamp(0.0, 16.0);
        let sw = self.stroke_width;
        if self.selected.is_some() {
            self.push_undo();
            if let Some(sh) = self.selected_shape_mut() {
                sh.style.stroke_width = sw;
            }
        }
        self.status = format!("Stroke width: {}px", sw as i32);
    }

    pub fn adjust_opacity(&mut self, delta: i32) {
        self.set_opacity(((self.opacity as i32) + delta).clamp(10, 100) as u8);
    }

    pub fn set_opacity(&mut self, opacity: u8) {
        self.opacity = opacity.clamp(10, 100);
        let op = self.opacity;
        if self.selected.is_some() {
            self.push_undo();
            if let Some(sh) = self.selected_shape_mut() {
                sh.style.opacity = op;
            }
        }
        self.status = format!("Opacity: {}%", op);
    }

    pub fn align_selected(&mut self, kind: AlignKind) -> bool {
        let Some(id) = self.selected else { return false };
        let Some((li, si)) = self.find_shape_pos(id) else { return false };
        let bb = shape_bbox(&self.layers[li].shapes[si]);
        let margin = 16.0f32;
        let aw = self.artboard_w as f32;
        let ah = self.artboard_h as f32;
        let (dx, dy) = match kind {
            AlignKind::Left => (margin - bb.min_x, 0.0),
            AlignKind::CenterH => (aw * 0.5 - bb.center().x, 0.0),
            AlignKind::Right => ((aw - margin) - bb.max_x, 0.0),
            AlignKind::Top => (0.0, margin - bb.min_y),
            AlignKind::CenterV => (0.0, ah * 0.5 - bb.center().y),
            AlignKind::Bottom => (0.0, (ah - margin) - bb.max_y),
        };
        self.push_undo();
        translate_shape(&mut self.layers[li].shapes[si], dx, dy);
        self.status = format!("{}", kind.name());
        true
    }

    pub fn bring_to_front(&mut self) -> bool {
        let Some(id) = self.selected else { return false };
        let Some((li, si)) = self.find_shape_pos(id) else { return false };
        if si + 1 >= self.layers[li].shapes.len() {
            return false;
        }
        self.push_undo();
        let sh = self.layers[li].shapes.remove(si);
        self.layers[li].shapes.push(sh);
        self.status = String::from("Brought selected object to front");
        true
    }

    pub fn send_to_back(&mut self) -> bool {
        let Some(id) = self.selected else { return false };
        let Some((li, si)) = self.find_shape_pos(id) else { return false };
        if si == 0 {
            return false;
        }
        self.push_undo();
        let sh = self.layers[li].shapes.remove(si);
        self.layers[li].shapes.insert(0, sh);
        self.status = String::from("Sent selected object to back");
        true
    }

    pub fn duplicate_selected(&mut self) -> bool {
        let Some(id) = self.selected else { return false };
        let Some((li, si)) = self.find_shape_pos(id) else { return false };
        self.push_undo();
        let mut copy = self.layers[li].shapes[si].clone();
        copy.id = self.alloc_id();
        copy.name = format!("{} Copy", copy.kind.type_name());
        translate_shape(&mut copy, 18.0, 18.0);
        let new_id = copy.id;
        self.layers[li].shapes.push(copy);
        self.selected = Some(new_id);
        self.status = String::from("Duplicated object");
        true
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(id) = self.selected else { return false };
        let Some((li, si)) = self.find_shape_pos(id) else { return false };
        self.push_undo();
        self.layers[li].shapes.remove(si);
        self.selected = self.layers[li].shapes.last().map(|s| s.id);
        self.clamp_shape_scroll();
        self.status = String::from("Deleted selected object");
        true
    }

    pub fn rotate_selected(&mut self, delta_deg: f32) -> bool {
        if self.selected.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(sh) = self.selected_shape_mut() {
            sh.style.rotation_deg = normalize_angle(sh.style.rotation_deg + delta_deg);
            let deg = sh.style.rotation_deg as i32;
            self.status = format!("Rotated object to {} deg", deg);
            return true;
        }
        false
    }

    pub fn set_selected_rotation(&mut self, deg: f32) -> bool {
        if self.selected.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(sh) = self.selected_shape_mut() {
            sh.style.rotation_deg = normalize_angle(deg);
            let d = sh.style.rotation_deg as i32;
            self.status = format!("Rotation set to {} deg", d);
            return true;
        }
        false
    }

    pub fn draw_rect_shape(&mut self, x: f32, y: f32, w: f32, h: f32, rx: f32) -> u32 {
        self.push_undo();
        let id = self.alloc_id();
        let kind = ShapeKind::Rect {
            x,
            y,
            w: w.max(4.0),
            h: h.max(4.0),
            rx: rx.max(0.0),
        };
        let name = format!("{} {}", kind.type_name(), id);
        let sh = Shape {
            id,
            name: name.clone(),
            kind,
            style: self.current_style(),
        };
        self.push_shape_to_active_layer(sh);
        self.select_shape(Some(id));
        self.status = format!("Created {name}");
        id
    }

    pub fn draw_ellipse_shape(&mut self, cx: f32, cy: f32, rx: f32, ry: f32) -> u32 {
        self.push_undo();
        let id = self.alloc_id();
        let kind = ShapeKind::Ellipse {
            cx,
            cy,
            rx: rx.max(3.0),
            ry: ry.max(3.0),
        };
        let name = format!("{} {}", kind.type_name(), id);
        let sh = Shape {
            id,
            name: name.clone(),
            kind,
            style: self.current_style(),
        };
        self.push_shape_to_active_layer(sh);
        self.select_shape(Some(id));
        self.status = format!("Created {name}");
        id
    }

    pub fn draw_polygon_shape(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        sides: u8,
        inner_ratio: f32,
    ) -> u32 {
        self.push_undo();
        let id = self.alloc_id();
        let kind = ShapeKind::Polygon {
            cx,
            cy,
            r: r.max(6.0),
            sides: sides.clamp(3, 12),
            inner_ratio: inner_ratio.clamp(0.15, 1.0),
        };
        let name = format!("{} {}", kind.type_name(), id);
        let sh = Shape {
            id,
            name: name.clone(),
            kind,
            style: self.current_style(),
        };
        self.push_shape_to_active_layer(sh);
        self.select_shape(Some(id));
        self.status = format!("Created {name}");
        id
    }

    pub fn draw_line_shape(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        arrow_end: bool,
    ) -> u32 {
        self.push_undo();
        let id = self.alloc_id();
        let mut style = self.current_style();
        style.fill = FillStyle::None;
        if style.stroke_width < 1.5 {
            style.stroke_width = 2.5;
        }
        let kind = ShapeKind::Line {
            x1,
            y1,
            x2,
            y2,
            arrow_end,
        };
        let name = format!("{} {}", kind.type_name(), id);
        let sh = Shape {
            id,
            name: name.clone(),
            kind,
            style,
        };
        self.push_shape_to_active_layer(sh);
        self.select_shape(Some(id));
        self.status = format!("Created {name}");
        id
    }

    pub fn add_pen_anchor(
        &mut self,
        x: f32,
        y: f32,
        in_dx: f32,
        in_dy: f32,
        out_dx: f32,
        out_dy: f32,
    ) {
        self.pen_draft
            .push(BezierAnchor::with_handles(x, y, in_dx, in_dy, out_dx, out_dy));
        self.status = format!("Pen anchor {} added ({},{})", self.pen_draft.len(), x as i32, y as i32);
    }

    pub fn scale_selected(&mut self, factor: f32) -> bool {
        if self.selected.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(sh) = self.selected_shape_mut() {
            scale_shape(sh, factor);
            self.status = format!(
                "Scaled object {}%",
                libm::roundf(factor * 100.0) as i32
            );
            return true;
        }
        false
    }

    pub fn nudge_selected(&mut self, dx: f32, dy: f32) -> bool {
        if self.selected.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(sh) = self.selected_shape_mut() {
            translate_shape(sh, dx, dy);
            return true;
        }
        false
    }

    pub fn set_selected_text_content(&mut self, new_text: &str) -> bool {
        if let Some(sh) = self.selected_shape() {
            if matches!(sh.kind, ShapeKind::Text { .. }) {
                self.push_undo();
                if let Some(sh_mut) = self.selected_shape_mut() {
                    if let ShapeKind::Text { ref mut content, .. } = sh_mut.kind {
                        *content = String::from(new_text);
                    }
                }
                self.status = String::from("Updated text node");
                return true;
            }
        }
        // If no Text shape is selected, create one with the supplied text!
        if !new_text.is_empty() {
            self.add_text_shape(Pt::new(120.0, 180.0), new_text);
            return true;
        }
        false
    }

    pub fn selected_text_content(&self) -> &str {
        if let Some(sh) = self.selected_shape() {
            if let ShapeKind::Text { ref content, .. } = sh.kind {
                return content.as_str();
            }
        }
        ""
    }

    pub fn add_text_shape(&mut self, pt: Pt, text: &str) -> u32 {
        self.push_undo();
        let id = self.alloc_id();
        let mut st = self.current_style();
        st.stroke = None;
        st.stroke_width = 0.0;
        if matches!(st.fill, FillStyle::None) {
            st.fill = FillStyle::Solid(ColorRgba::from_hex(0x0F172A));
        }
        let sh = Shape {
            id,
            name: format!("Text {}", id),
            kind: ShapeKind::Text {
                x: pt.x,
                y: pt.y,
                font_size: 22.0,
                content: String::from(text),
            },
            style: st,
        };
        self.push_shape_to_active_layer(sh);
        self.selected = Some(id);
        self.status = format!("Added Text '{}'", text);
        id
    }

    /// Add a quick well-proportioned shape of the active tool (used by semantic actions & quick-add).
    pub fn add_quick_shape(&mut self, tool: Tool) -> u32 {
        self.push_undo();
        let id = self.alloc_id();
        let off = ((id % 6) as f32) * 14.0;
        let cx = 260.0 + off;
        let cy = 190.0 + off * 0.6;
        let mut style = self.current_style();
        let kind = match tool {
            Tool::Pen => ShapeKind::BezierPath {
                anchors: vec![
                    BezierAnchor::with_handles(cx - 80.0, cy + 30.0, 0.0, 0.0, 36.0, -56.0),
                    BezierAnchor::with_handles(cx, cy - 20.0, -34.0, -24.0, 34.0, 24.0),
                    BezierAnchor::with_handles(cx + 80.0, cy + 20.0, -36.0, 52.0, 0.0, 0.0),
                ],
                closed: false,
            },
            Tool::Rect => ShapeKind::Rect { x: cx - 60.0, y: cy - 38.0, w: 120.0, h: 76.0, rx: 0.0 },
            Tool::RoundRect => {
                ShapeKind::Rect { x: cx - 64.0, y: cy - 40.0, w: 128.0, h: 80.0, rx: 16.0 }
            }
            Tool::Ellipse => ShapeKind::Ellipse { cx, cy, rx: 56.0, ry: 40.0 },
            Tool::StarPoly => ShapeKind::Polygon {
                cx,
                cy,
                r: 48.0,
                sides: if self.star_mode { 5 } else { 6 },
                inner_ratio: if self.star_mode { 0.45 } else { 1.0 },
            },
            Tool::Line => {
                style.fill = FillStyle::None;
                ShapeKind::Line {
                    x1: cx - 70.0,
                    y1: cy + 20.0,
                    x2: cx + 70.0,
                    y2: cy - 20.0,
                    arrow_end: true,
                }
            }
            Tool::Text => {
                style.stroke = None;
                style.stroke_width = 0.0;
                ShapeKind::Text {
                    x: cx - 60.0,
                    y: cy,
                    font_size: 22.0,
                    content: String::from("Vector Label"),
                }
            }
            Tool::Select => ShapeKind::Rect { x: cx - 50.0, y: cy - 35.0, w: 100.0, h: 70.0, rx: 8.0 },
        };
        if matches!(kind, ShapeKind::BezierPath { closed: false, .. }) {
            style.fill = FillStyle::None;
            if style.stroke_width < 2.0 {
                style.stroke_width = 3.0;
            }
        }
        let name = format!("{} {}", kind.type_name(), id);
        let sh = Shape { id, name: name.clone(), kind, style };
        self.push_shape_to_active_layer(sh);
        self.selected = Some(id);
        self.status = format!("Added {name}");
        id
    }

    fn push_shape_to_active_layer(&mut self, sh: Shape) {
        if self.layers.is_empty() {
            let lid = self.alloc_id();
            self.layers.push(VectorLayer::new(lid, "Layer 1"));
            self.active_layer = 0;
        }
        let li = self.active_layer.min(self.layers.len() - 1);
        self.layers[li].visible = true;
        self.layers[li].shapes.push(sh);
    }

    // ========================================================================
    // Interactive Artboard Pointer Editing (Select, Bezier Handles, Pen, Shapes)
    // ========================================================================

    pub fn begin_canvas_press(&mut self, raw_pt: Pt) {
        self.focus = FocusField::None;
        let pt = self.snap_pt(raw_pt);
        self.cursor_art = pt;

        match self.tool {
            Tool::Select => {
                // 1. Check Bezier anchor/handle knobs on currently selected BezierPath
                if self.show_handles {
                    if let Some(sh) = self.selected_shape() {
                        if let ShapeKind::BezierPath { anchors, .. } = &sh.kind {
                            let rot = shape_rotation_affine(sh);
                            let sid = sh.id;
                            if rot.is_identity() {
                                for (ai, a) in anchors.iter().enumerate() {
                                    if a.has_in_handle() && raw_pt.dist(a.in_pt()) <= 8.0 {
                                        self.drag = Some(DragState::MoveInHandle {
                                            shape_id: sid,
                                            anchor_idx: ai,
                                            moved: false,
                                        });
                                        return;
                                    }
                                    if a.has_out_handle() && raw_pt.dist(a.out_pt()) <= 8.0 {
                                        self.drag = Some(DragState::MoveOutHandle {
                                            shape_id: sid,
                                            anchor_idx: ai,
                                            moved: false,
                                        });
                                        return;
                                    }
                                    if raw_pt.dist(a.pt()) <= 8.0 {
                                        self.drag = Some(DragState::MoveAnchor {
                                            shape_id: sid,
                                            anchor_idx: ai,
                                            moved: false,
                                        });
                                        return;
                                    }
                                }
                            }
                        }
                    }
                }

                // 2. Hit-test shapes front-to-back across visible unlocked layers
                let mut hit: Option<u32> = None;
                for layer in self.layers.iter().rev() {
                    if !layer.visible || layer.locked {
                        continue;
                    }
                    for shape in layer.shapes.iter().rev() {
                        if crate::geom::hit_test_shape(shape, raw_pt, 6.0) {
                            hit = Some(shape.id);
                            break;
                        }
                    }
                    if hit.is_some() {
                        break;
                    }
                }
                self.select_shape(hit);
                if let Some(sid) = hit {
                    self.drag = Some(DragState::MoveShape {
                        shape_id: sid,
                        last_pt: pt,
                        moved: false,
                    });
                    if let Some(sh) = self.selected_shape() {
                        self.status = format!("Selected {} (#{})", sh.name, sh.id);
                    }
                } else {
                    self.status = String::from("Selection cleared");
                }
            }
            Tool::Pen => {
                // Clicking near the first anchor closes and finishes the Bezier path
                if self.pen_draft.len() >= 3 && raw_pt.dist(self.pen_draft[0].pt()) <= 11.0 {
                    self.finish_pen_path(true);
                    return;
                }
                let idx = self.pen_draft.len();
                self.pen_draft.push(BezierAnchor::corner(pt.x, pt.y));
                self.drag = Some(DragState::PenPullHandle { anchor_idx: idx });
                self.status = format!(
                    "Pen anchor {} placed — drag for tangent handles, Enter to finish",
                    idx + 1
                );
            }
            Tool::Text => {
                self.add_text_shape(pt, "Vector Text");
                self.focus = FocusField::TextContent;
                self.inspector_tab = InspectorTab::LayersStyle;
            }
            tool => {
                self.drag = Some(DragState::CreateShape { tool, start: pt, current: pt });
            }
        }
    }

    pub fn update_canvas_drag(&mut self, raw_pt: Pt) -> bool {
        let pt = self.snap_pt(raw_pt);
        self.cursor_art = pt;
        let Some(drag) = self.drag.clone() else {
            return false;
        };
        match drag {
            DragState::MoveShape { shape_id, last_pt, moved } => {
                let dx = pt.x - last_pt.x;
                let dy = pt.y - last_pt.y;
                if libm::fabsf(dx) < 0.1 && libm::fabsf(dy) < 0.1 {
                    return false;
                }
                if !moved {
                    self.push_undo();
                } else {
                    self.bump_artboard_rev();
                }
                if let Some((li, si)) = self.find_shape_pos(shape_id) {
                    translate_shape(&mut self.layers[li].shapes[si], dx, dy);
                }
                self.drag = Some(DragState::MoveShape {
                    shape_id,
                    last_pt: pt,
                    moved: true,
                });
                true
            }
            DragState::MoveAnchor { shape_id, anchor_idx, moved } => {
                if !moved {
                    self.push_undo();
                } else {
                    self.bump_artboard_rev();
                }
                if let Some((li, si)) = self.find_shape_pos(shape_id) {
                    if let ShapeKind::BezierPath { ref mut anchors, .. } =
                        self.layers[li].shapes[si].kind
                    {
                        if let Some(a) = anchors.get_mut(anchor_idx) {
                            a.x = pt.x;
                            a.y = pt.y;
                        }
                    }
                }
                self.drag = Some(DragState::MoveAnchor { shape_id, anchor_idx, moved: true });
                true
            }
            DragState::MoveInHandle { shape_id, anchor_idx, moved } => {
                if !moved {
                    self.push_undo();
                } else {
                    self.bump_artboard_rev();
                }
                if let Some((li, si)) = self.find_shape_pos(shape_id) {
                    if let ShapeKind::BezierPath { ref mut anchors, .. } =
                        self.layers[li].shapes[si].kind
                    {
                        if let Some(a) = anchors.get_mut(anchor_idx) {
                            a.in_dx = raw_pt.x - a.x;
                            a.in_dy = raw_pt.y - a.y;
                        }
                    }
                }
                self.drag = Some(DragState::MoveInHandle { shape_id, anchor_idx, moved: true });
                true
            }
            DragState::MoveOutHandle { shape_id, anchor_idx, moved } => {
                if !moved {
                    self.push_undo();
                } else {
                    self.bump_artboard_rev();
                }
                if let Some((li, si)) = self.find_shape_pos(shape_id) {
                    if let ShapeKind::BezierPath { ref mut anchors, .. } =
                        self.layers[li].shapes[si].kind
                    {
                        if let Some(a) = anchors.get_mut(anchor_idx) {
                            a.out_dx = raw_pt.x - a.x;
                            a.out_dy = raw_pt.y - a.y;
                        }
                    }
                }
                self.drag = Some(DragState::MoveOutHandle { shape_id, anchor_idx, moved: true });
                true
            }
            DragState::CreateShape { tool, start, .. } => {
                self.drag = Some(DragState::CreateShape { tool, start, current: pt });
                true
            }
            DragState::PenPullHandle { anchor_idx } => {
                if let Some(a) = self.pen_draft.get_mut(anchor_idx) {
                    let dx = raw_pt.x - a.x;
                    let dy = raw_pt.y - a.y;
                    if dx * dx + dy * dy >= 9.0 {
                        a.out_dx = dx;
                        a.out_dy = dy;
                        a.in_dx = -dx;
                        a.in_dy = -dy;
                        return true;
                    }
                }
                false
            }
        }
    }

    pub fn finish_canvas_drag(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        if let DragState::CreateShape { tool, start, current } = drag {
            let x0 = start.x.min(current.x);
            let y0 = start.y.min(current.y);
            let w = libm::fabsf(current.x - start.x);
            let h = libm::fabsf(current.y - start.y);
            let min_drag = w >= 6.0 || h >= 6.0;
            if !min_drag {
                return false;
            }
            self.push_undo();
            let id = self.alloc_id();
            let mut style = self.current_style();
            let kind = match tool {
                Tool::Rect => ShapeKind::Rect { x: x0, y: y0, w: w.max(8.0), h: h.max(8.0), rx: 0.0 },
                Tool::RoundRect => ShapeKind::Rect {
                    x: x0,
                    y: y0,
                    w: w.max(12.0),
                    h: h.max(12.0),
                    rx: (w.min(h) * 0.22).clamp(6.0, 24.0),
                },
                Tool::Ellipse => ShapeKind::Ellipse {
                    cx: (start.x + current.x) * 0.5,
                    cy: (start.y + current.y) * 0.5,
                    rx: (w * 0.5).max(6.0),
                    ry: (h * 0.5).max(6.0),
                },
                Tool::StarPoly => {
                    let r = libm::sqrtf(w * w + h * h) * 0.5;
                    ShapeKind::Polygon {
                        cx: (start.x + current.x) * 0.5,
                        cy: (start.y + current.y) * 0.5,
                        r: r.max(12.0),
                        sides: if self.star_mode { 5 } else { 6 },
                        inner_ratio: if self.star_mode { 0.45 } else { 1.0 },
                    }
                }
                Tool::Line => {
                    style.fill = FillStyle::None;
                    if style.stroke_width < 1.5 {
                        style.stroke_width = 2.5;
                    }
                    ShapeKind::Line {
                        x1: start.x,
                        y1: start.y,
                        x2: current.x,
                        y2: current.y,
                        arrow_end: true,
                    }
                }
                _ => return false,
            };
            let name = format!("{} {}", kind.type_name(), id);
            let sh = Shape { id, name: name.clone(), kind, style };
            self.push_shape_to_active_layer(sh);
            self.selected = Some(id);
            self.status = format!("Created {name}");
            return true;
        }
        true
    }

    pub fn finish_pen_path(&mut self, closed: bool) -> bool {
        if self.pen_draft.len() < 2 {
            self.pen_draft.clear();
            return false;
        }
        self.push_undo();
        let anchors = core::mem::take(&mut self.pen_draft);
        let id = self.alloc_id();
        let mut style = self.current_style();
        if !closed {
            style.fill = FillStyle::None;
            if style.stroke_width < 1.5 {
                style.stroke_width = 2.5;
            }
        }
        let sh = Shape {
            id,
            name: format!("Bezier {}", id),
            kind: ShapeKind::BezierPath { anchors, closed },
            style,
        };
        self.push_shape_to_active_layer(sh);
        self.selected = Some(id);
        self.status = format!(
            "Committed {} Bezier path (#{})",
            if closed { "closed" } else { "open" },
            id
        );
        true
    }

    /// Build a live preview `Shape` for active `CreateShape` drag.
    pub fn preview_shape(&self) -> Option<Shape> {
        let DragState::CreateShape { tool, start, current } = self.drag.as_ref()? else {
            return None;
        };
        let x0 = start.x.min(current.x);
        let y0 = start.y.min(current.y);
        let w = libm::fabsf(current.x - start.x).max(2.0);
        let h = libm::fabsf(current.y - start.y).max(2.0);
        let mut style = self.current_style();
        style.opacity = style.opacity.min(80);
        let kind = match tool {
            Tool::Rect => ShapeKind::Rect { x: x0, y: y0, w, h, rx: 0.0 },
            Tool::RoundRect => ShapeKind::Rect { x: x0, y: y0, w, h, rx: (w.min(h) * 0.22).min(24.0) },
            Tool::Ellipse => ShapeKind::Ellipse {
                cx: (start.x + current.x) * 0.5,
                cy: (start.y + current.y) * 0.5,
                rx: (w * 0.5).max(2.0),
                ry: (h * 0.5).max(2.0),
            },
            Tool::StarPoly => ShapeKind::Polygon {
                cx: (start.x + current.x) * 0.5,
                cy: (start.y + current.y) * 0.5,
                r: (libm::sqrtf(w * w + h * h) * 0.5).max(4.0),
                sides: if self.star_mode { 5 } else { 6 },
                inner_ratio: if self.star_mode { 0.45 } else { 1.0 },
            },
            Tool::Line => {
                style.fill = FillStyle::None;
                ShapeKind::Line {
                    x1: start.x,
                    y1: start.y,
                    x2: current.x,
                    y2: current.y,
                    arrow_end: true,
                }
            }
            _ => return None,
        };
        Some(Shape { id: 0, name: String::new(), kind, style })
    }

    // ========================================================================
    // SVG / PNG / PDF Export & `/home/*.svg` Discovery
    // ========================================================================

    pub fn serialize_svg(&self) -> String {
        write_svg(self.artboard_w, self.artboard_h, self.artboard_bg(), &self.layers)
    }

    pub fn render_png_bytes(&self) -> Option<Vec<u8>> {
        let img = render_to_image(
            self.artboard_w.max(16) as u32,
            self.artboard_h.max(16) as u32,
            self.artboard_bg(),
            &self.layers,
        )?;
        Some(encode_png(&img))
    }

    pub fn render_pdf_bytes(&self) -> Vec<u8> {
        export_pdf(
            "VectorStudio Pro Artwork",
            self.artboard_w,
            self.artboard_h,
            self.artboard_bg(),
            &self.layers,
        )
    }

    pub fn load_svg_str(&mut self, xml: &str, source_label: &str) -> Result<usize, String> {
        let parsed = parse_svg(xml)?;
        self.artboard_w = parsed.width;
        self.artboard_h = parsed.height;
        if let Some(bg) = parsed.artboard_bg {
            let luma = (bg.r as u32 + bg.g as u32 + bg.b as u32) / 3;
            self.artboard_dark = luma < 96;
        }
        self.layers = parsed.layers;
        self.active_layer = 0;
        self.next_id = parsed.next_id;
        self.selected = self
            .layers
            .iter()
            .flat_map(|l| l.shapes.iter())
            .next()
            .map(|s| s.id);
        self.shape_scroll = 0;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.pen_draft.clear();
        self.drag = None;
        self.dirty = false;
        self.bump_artboard_rev();
        let count = self.total_shapes();
        self.status = format!(
            "Loaded {} ({} layers, {} objects)",
            source_label,
            self.layers.len(),
            count
        );
        Ok(count)
    }

    pub fn refresh_home_files(&mut self, fs: &dyn FsBackend) {
        let Ok(entries) = fs.list_dir("/home") else {
            return;
        };
        let mut svgs: Vec<String> = entries
            .into_iter()
            .filter(|e| !e.is_dir && e.name.to_ascii_lowercase().ends_with(".svg"))
            .map(|e| format!("/home/{}", e.name))
            .collect();
        svgs.sort();
        self.home_files = svgs;
    }

    pub fn normalized_svg_path(&self) -> String {
        let t = self.file_path.trim();
        let base = if t.is_empty() { "/home/artwork.svg" } else { t };
        let with_dir = if base.starts_with('/') {
            String::from(base)
        } else {
            format!("/home/{base}")
        };
        if with_dir.to_ascii_lowercase().ends_with(".svg") {
            with_dir
        } else {
            format!("{with_dir}.svg")
        }
    }

    pub fn export_path_with_ext(&self, ext: &str) -> String {
        let svg_path = self.normalized_svg_path();
        if let Some(stem) = svg_path.strip_suffix(".svg").or_else(|| svg_path.strip_suffix(".SVG")) {
            format!("{stem}.{ext}")
        } else {
            format!("{svg_path}.{ext}")
        }
    }

    pub fn save_svg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let path = self.normalized_svg_path();
        let svg = self.serialize_svg();
        let bytes = svg.as_bytes();
        fs.write_file(&path, bytes)?;
        self.file_path = path.clone();
        self.dirty = false;
        self.refresh_home_files(fs);
        self.status = format!("Saved {} ({} bytes)", path, bytes.len());
        Ok(bytes.len())
    }

    pub fn open_svg_from_fs(&mut self, fs: &dyn FsBackend, path: &str) -> Result<usize, String> {
        let bytes = fs.read_file(path, 2 * 1024 * 1024)?;
        let xml = String::from_utf8(bytes).map_err(|_| String::from("SVG file is not valid UTF-8"))?;
        let count = self.load_svg_str(&xml, path)?;
        self.file_path = String::from(path);
        Ok(count)
    }

    pub fn export_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(String, usize), String> {
        let path = self.export_path_with_ext("png");
        let bytes = self
            .render_png_bytes()
            .ok_or_else(|| String::from("PNG raster allocation failed"))?;
        fs.write_file(&path, &bytes)?;
        self.status = format!("Exported PNG {} ({} bytes)", path, bytes.len());
        Ok((path, bytes.len()))
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(String, usize), String> {
        let path = self.export_path_with_ext("pdf");
        let bytes = self.render_pdf_bytes();
        fs.write_file(&path, &bytes)?;
        self.status = format!("Exported PDF {} ({} bytes)", path, bytes.len());
        Ok((path, bytes.len()))
    }
}
