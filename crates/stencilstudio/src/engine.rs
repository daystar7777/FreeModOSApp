//! StencilStudio Pro — Core cutting-mat document model, Botanical Badge starter project,
//! automatic stencil island/bridge analyzer, auto-bridge generator, HTV mirror, undo/redo,
//! cut telemetry, and `/home` filesystem integration (`no_std + alloc`).

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::SemanticLogger;
use studio_io::{decode_image, FsBackend};

use crate::export;
use crate::geom::{
    make_circle, make_regular_polygon, make_rounded_rect, make_star, notch_polyline_by_bridges,
    point_in_polygon, point_to_polyline_dist, polygon_area, polygon_interior_point,
    polygon_nested_inside, polyline_length_mm, ray_polygon_hit_range, rot_cos_sin, BBox,
    BridgeRect, Pt, MM_PER_INCH,
};
use crate::stencil_font::{engrave_text_polylines, stencil_letter_loops};
use crate::trace::{make_demo_trace_image, trace_image_to_contours};

pub const DEFAULT_MAT_MM: f32 = 300.0;
pub const GRID_STEP_MM: f32 = 10.0;
pub const GRID_STEP_IN_MM: f32 = 6.35; // 0.25 inch
pub const MAX_UNDO: usize = 24;
pub const MAX_ITEMS: usize = 128;

// Laser / Plotter feedrates (mm/min & mm/s) for realistic time estimates & G-Code
pub const CUT_FEED_MM_MIN: f32 = 900.0; // 15 mm/s
pub const SCORE_FEED_MM_MIN: f32 = 1500.0; // 25 mm/s
pub const ENGRAVE_FEED_MM_MIN: f32 = 2400.0; // 40 mm/s
pub const RAPID_FEED_MM_MIN: f32 = 6000.0; // 100 mm/s

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitMode {
    Mm,
    Inch,
}

impl UnitMode {
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Inch => "in",
        }
    }

    pub fn format_len(self, mm: f32) -> String {
        match self {
            Self::Mm => format!("{:.1} mm", mm),
            Self::Inch => format!("{:.2} in", mm / MM_PER_INCH),
        }
    }

    pub fn grid_step_mm(self) -> f32 {
        match self {
            Self::Mm => GRID_STEP_MM,
            Self::Inch => GRID_STEP_IN_MM,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpLayer {
    Cut,
    Score,
    Engrave,
    Bridge,
}

impl OpLayer {
    pub const ALL: [Self; 4] = [Self::Cut, Self::Score, Self::Engrave, Self::Bridge];

    pub const fn index(self) -> usize {
        match self {
            Self::Cut => 0,
            Self::Score => 1,
            Self::Engrave => 2,
            Self::Bridge => 3,
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Cut,
            1 => Self::Score,
            2 => Self::Engrave,
            _ => Self::Bridge,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let s = name.trim();
        if s.eq_ignore_ascii_case("cut") || s == "0" {
            Some(Self::Cut)
        } else if s.eq_ignore_ascii_case("score") || s.eq_ignore_ascii_case("scr") || s == "1" {
            Some(Self::Score)
        } else if s.eq_ignore_ascii_case("engrave") || s.eq_ignore_ascii_case("eng") || s == "2" {
            Some(Self::Engrave)
        } else if s.eq_ignore_ascii_case("bridge") || s.eq_ignore_ascii_case("brg") || s == "3" {
            Some(Self::Bridge)
        } else {
            None
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Cut => "Cut",
            Self::Score => "Score",
            Self::Engrave => "Engrave",
            Self::Bridge => "Bridge",
        }
    }

    pub const fn short(self) -> &'static str {
        match self {
            Self::Cut => "CUT",
            Self::Score => "SCR",
            Self::Engrave => "ENG",
            Self::Bridge => "BRG",
        }
    }

    pub const fn rgb_hex(self) -> &'static str {
        match self {
            Self::Cut => "#ef4444",
            Self::Score => "#3b82f6",
            Self::Engrave => "#f59e0b",
            Self::Bridge => "#10b981",
        }
    }

    pub const fn rgb_tuple(self) -> (u8, u8, u8) {
        match self {
            Self::Cut => (239, 68, 68),
            Self::Score => (59, 130, 246),
            Self::Engrave => (245, 158, 11),
            Self::Bridge => (16, 185, 129),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Bridge,
    Rect,
    Circle,
    Star,
    Hex,
    Ring,
    StencilLetter,
    ScoreLine,
    EngraveText,
}

impl Tool {
    pub const ALL: [Self; 10] = [
        Self::Select,
        Self::Bridge,
        Self::Rect,
        Self::Circle,
        Self::Star,
        Self::Hex,
        Self::Ring,
        Self::StencilLetter,
        Self::ScoreLine,
        Self::EngraveText,
    ];

    pub const fn from_index(i: usize) -> Self {
        if i < Self::ALL.len() {
            Self::ALL[i]
        } else {
            Self::Select
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let s = name.trim();
        if s.eq_ignore_ascii_case("select") || s.eq_ignore_ascii_case("sel") {
            Some(Self::Select)
        } else if s.eq_ignore_ascii_case("bridge") || s.eq_ignore_ascii_case("brdg") {
            Some(Self::Bridge)
        } else if s.eq_ignore_ascii_case("rect") || s.eq_ignore_ascii_case("rectangle") {
            Some(Self::Rect)
        } else if s.eq_ignore_ascii_case("circle") || s.eq_ignore_ascii_case("circ") {
            Some(Self::Circle)
        } else if s.eq_ignore_ascii_case("star") {
            Some(Self::Star)
        } else if s.eq_ignore_ascii_case("hex") || s.eq_ignore_ascii_case("hexagon") {
            Some(Self::Hex)
        } else if s.eq_ignore_ascii_case("ring") {
            Some(Self::Ring)
        } else if s.eq_ignore_ascii_case("letter") || s.eq_ignore_ascii_case("stencil_letter") {
            Some(Self::StencilLetter)
        } else if s.eq_ignore_ascii_case("line") || s.eq_ignore_ascii_case("score_line") || s.eq_ignore_ascii_case("fold") {
            Some(Self::ScoreLine)
        } else if s.eq_ignore_ascii_case("text") || s.eq_ignore_ascii_case("engrave_text") {
            Some(Self::EngraveText)
        } else {
            None
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Select => "Select / Move",
            Self::Bridge => "Add Bridge",
            Self::Rect => "Add Rect",
            Self::Circle => "Add Circle",
            Self::Star => "Add Star",
            Self::Hex => "Add Hex",
            Self::Ring => "Add Ring",
            Self::StencilLetter => "Add Stencil-Letter",
            Self::ScoreLine => "Add Fold Line",
            Self::EngraveText => "Add Engrave Text",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Select => "Sel",
            Self::Bridge => "Brdg",
            Self::Rect => "Rect",
            Self::Circle => "Circ",
            Self::Star => "Star",
            Self::Hex => "Hex",
            Self::Ring => "Ring",
            Self::StencilLetter => "Letr",
            Self::ScoreLine => "Line",
            Self::EngraveText => "Text",
        }
    }

    pub const fn shortcut(self) -> &'static str {
        match self {
            Self::Select => "V",
            Self::Bridge => "B",
            Self::Rect => "R",
            Self::Circle => "C",
            Self::Star => "S",
            Self::Hex => "H",
            Self::Ring => "O",
            Self::StencilLetter => "T",
            Self::ScoreLine => "L",
            Self::EngraveText => "E",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Stencil,
    Trace,
    Export,
}

impl InspectorTab {
    pub fn from_name(name: &str) -> Option<Self> {
        let s = name.trim();
        if s.eq_ignore_ascii_case("stencil") || s.eq_ignore_ascii_case("islands") || s == "0" {
            Some(Self::Stencil)
        } else if s.eq_ignore_ascii_case("trace") || s.eq_ignore_ascii_case("image") || s == "1" {
            Some(Self::Trace)
        } else if s.eq_ignore_ascii_case("export") || s.eq_ignore_ascii_case("plotter") || s == "2" {
            Some(Self::Export)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    TextInput,
    OutputPath,
    ImagePath,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StencilKind {
    Rect { cx: f32, cy: f32, w: f32, h: f32, r: f32 },
    Circle { cx: f32, cy: f32, r: f32 },
    Star { cx: f32, cy: f32, r_outer: f32, r_inner: f32, points: usize },
    Hex { cx: f32, cy: f32, r: f32, sides: usize },
    Ring { cx: f32, cy: f32, r_outer: f32, r_inner: f32 },
    StencilLetter { cx: f32, cy: f32, size: f32, ch: char },
    Line { x1: f32, y1: f32, x2: f32, y2: f32 },
    EngraveText { cx: f32, cy: f32, size: f32, text: String },
    TracedPoly { pts: Vec<Pt> },
    Bridge { cx: f32, cy: f32, length: f32, width: f32, angle_deg: f32 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct StencilItem {
    pub id: u32,
    pub name: String,
    pub layer: OpLayer,
    pub kind: StencilKind,
    pub rotation_deg: f32,
    pub mirrored: bool,
}

impl StencilItem {
    pub fn type_name(&self) -> &'static str {
        match &self.kind {
            StencilKind::Rect { .. } => "Rect",
            StencilKind::Circle { .. } => "Circle",
            StencilKind::Star { .. } => "Star",
            StencilKind::Hex { .. } => "Hex",
            StencilKind::Ring { .. } => "Ring",
            StencilKind::StencilLetter { .. } => "Letter",
            StencilKind::Line { .. } => "Line",
            StencilKind::EngraveText { .. } => "Text",
            StencilKind::TracedPoly { .. } => "Trace",
            StencilKind::Bridge { .. } => "Bridge",
        }
    }

    /// Generate vector polylines (`(pts, closed)`) in cutting-mat millimeter space.
    pub fn polylines(&self) -> Vec<(Vec<Pt>, bool)> {
        let mut out: Vec<(Vec<Pt>, bool)> = match &self.kind {
            StencilKind::Rect { cx, cy, w, h, r } => {
                vec![(make_rounded_rect(*cx, *cy, *w, *h, *r, self.rotation_deg), true)]
            }
            StencilKind::Circle { cx, cy, r } => {
                vec![(make_circle(*cx, *cy, *r, 40), true)]
            }
            StencilKind::Star { cx, cy, r_outer, r_inner, points } => {
                vec![(make_star(*cx, *cy, *r_outer, *r_inner, *points, self.rotation_deg), true)]
            }
            StencilKind::Hex { cx, cy, r, sides } => {
                vec![(make_regular_polygon(*cx, *cy, *r, *sides, self.rotation_deg), true)]
            }
            StencilKind::Ring { cx, cy, r_outer, r_inner } => {
                vec![
                    (make_circle(*cx, *cy, *r_outer, 40), true),
                    (make_circle(*cx, *cy, *r_inner, 36), true),
                ]
            }
            StencilKind::StencilLetter { cx, cy, size, ch } => {
                stencil_letter_loops(*ch, *cx, *cy, *size, self.rotation_deg)
                    .into_iter()
                    .map(|p| (p, true))
                    .collect()
            }
            StencilKind::Line { x1, y1, x2, y2 } => {
                let c = Pt::new((*x1 + *x2) * 0.5, (*y1 + *y2) * 0.5);
                let a = Pt::new(*x1, *y1).rotate_around(c, self.rotation_deg);
                let b = Pt::new(*x2, *y2).rotate_around(c, self.rotation_deg);
                vec![(vec![a, b], false)]
            }
            StencilKind::EngraveText { cx, cy, size, text } => {
                engrave_text_polylines(text, *cx, *cy, *size, self.rotation_deg)
                    .into_iter()
                    .map(|p| (p, false))
                    .collect()
            }
            StencilKind::TracedPoly { pts } => {
                if let Some(bb) = BBox::from_points(pts) {
                    if libm::fabsf(self.rotation_deg) < 1e-4 {
                        vec![(pts.clone(), true)]
                    } else {
                        let c = bb.center();
                        let (rc, rs) = rot_cos_sin(self.rotation_deg);
                        let rpts = pts
                            .iter()
                            .map(|&p| p.rotate_around_cs(c, rc, rs))
                            .collect();
                        vec![(rpts, true)]
                    }
                } else {
                    Vec::new()
                }
            }
            StencilKind::Bridge { cx, cy, length, width, angle_deg } => {
                let br = BridgeRect {
                    cx: *cx,
                    cy: *cy,
                    length: *length,
                    width: *width,
                    angle_deg: *angle_deg + self.rotation_deg,
                };
                vec![(br.corners().to_vec(), true)]
            }
        };

        // Apply exact local horizontal mirror for center-based parametric shapes
        if self.mirrored {
            if let Some(cx) = self.parametric_center_x() {
                for (pts, _) in &mut out {
                    for p in pts {
                        p.x = 2.0 * cx - p.x;
                    }
                }
            }
        }
        out
    }

    fn parametric_center_x(&self) -> Option<f32> {
        match &self.kind {
            StencilKind::Rect { cx, .. }
            | StencilKind::Circle { cx, .. }
            | StencilKind::Star { cx, .. }
            | StencilKind::Hex { cx, .. }
            | StencilKind::Ring { cx, .. }
            | StencilKind::StencilLetter { cx, .. }
            | StencilKind::EngraveText { cx, .. } => Some(*cx),
            StencilKind::Line { .. }
            | StencilKind::TracedPoly { .. }
            | StencilKind::Bridge { .. } => None,
        }
    }

    pub fn as_bridge_rect(&self) -> Option<BridgeRect> {
        if self.layer != OpLayer::Bridge {
            return None;
        }
        match &self.kind {
            StencilKind::Bridge { cx, cy, length, width, angle_deg } => Some(BridgeRect {
                cx: *cx,
                cy: *cy,
                length: *length,
                width: *width,
                angle_deg: *angle_deg + self.rotation_deg,
            }),
            StencilKind::Rect { cx, cy, w, h, .. } => Some(BridgeRect {
                cx: *cx,
                cy: *cy,
                length: *w,
                width: *h,
                angle_deg: self.rotation_deg,
            }),
            _ => None,
        }
    }

    pub fn bbox(&self) -> BBox {
        // Fast analytic O(1) bounding boxes for common unrotated/radial primitives
        match &self.kind {
            StencilKind::Circle { cx, cy, r } => {
                let rad = r.max(1.0);
                return BBox {
                    min_x: *cx - rad,
                    min_y: *cy - rad,
                    max_x: *cx + rad,
                    max_y: *cy + rad,
                };
            }
            StencilKind::Ring { cx, cy, r_outer, .. } => {
                let rad = r_outer.max(1.0);
                return BBox {
                    min_x: *cx - rad,
                    min_y: *cy - rad,
                    max_x: *cx + rad,
                    max_y: *cy + rad,
                };
            }
            StencilKind::Rect { cx, cy, w, h, .. } if libm::fabsf(self.rotation_deg) < 1e-4 => {
                let hw = (*w * 0.5).max(1.0);
                let hh = (*h * 0.5).max(1.0);
                return BBox {
                    min_x: *cx - hw,
                    min_y: *cy - hh,
                    max_x: *cx + hw,
                    max_y: *cy + hh,
                };
            }
            StencilKind::Line { x1, y1, x2, y2 } if libm::fabsf(self.rotation_deg) < 1e-4 => {
                return BBox {
                    min_x: x1.min(*x2),
                    min_y: y1.min(*y2),
                    max_x: x1.max(*x2),
                    max_y: y1.max(*y2),
                };
            }
            StencilKind::TracedPoly { pts } if libm::fabsf(self.rotation_deg) < 1e-4 => {
                if let Some(bb) = BBox::from_points(pts) {
                    return bb;
                }
            }
            _ => {}
        }
        let mut acc: Option<BBox> = None;
        for (pts, _) in self.polylines() {
            if let Some(b) = BBox::from_points(&pts) {
                acc = Some(match acc {
                    Some(cur) => cur.union(b),
                    None => b,
                });
            }
        }
        acc.unwrap_or(BBox { min_x: 0.0, min_y: 0.0, max_x: 1.0, max_y: 1.0 })
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        match &mut self.kind {
            StencilKind::Rect { cx, cy, .. }
            | StencilKind::Circle { cx, cy, .. }
            | StencilKind::Star { cx, cy, .. }
            | StencilKind::Hex { cx, cy, .. }
            | StencilKind::Ring { cx, cy, .. }
            | StencilKind::StencilLetter { cx, cy, .. }
            | StencilKind::EngraveText { cx, cy, .. }
            | StencilKind::Bridge { cx, cy, .. } => {
                *cx += dx;
                *cy += dy;
            }
            StencilKind::Line { x1, y1, x2, y2 } => {
                *x1 += dx;
                *y1 += dy;
                *x2 += dx;
                *y2 += dy;
            }
            StencilKind::TracedPoly { pts } => {
                for p in pts {
                    p.x += dx;
                    p.y += dy;
                }
            }
        }
    }

    pub fn scale(&mut self, factor: f32) {
        let f = factor.clamp(0.4, 2.5);
        match &mut self.kind {
            StencilKind::Rect { w, h, r, .. } => {
                *w = (*w * f).clamp(6.0, 280.0);
                *h = (*h * f).clamp(6.0, 280.0);
                *r = (*r * f).clamp(0.0, w.min(*h) * 0.48);
            }
            StencilKind::Circle { r, .. } => {
                *r = (*r * f).clamp(3.0, 140.0);
            }
            StencilKind::Star { r_outer, r_inner, .. } => {
                *r_outer = (*r_outer * f).clamp(6.0, 140.0);
                *r_inner = (*r_inner * f).clamp(3.0, *r_outer * 0.85);
            }
            StencilKind::Hex { r, .. } => {
                *r = (*r * f).clamp(5.0, 140.0);
            }
            StencilKind::Ring { r_outer, r_inner, .. } => {
                *r_outer = (*r_outer * f).clamp(8.0, 140.0);
                *r_inner = (*r_inner * f).clamp(3.0, *r_outer - 3.0);
            }
            StencilKind::StencilLetter { size, .. } => {
                *size = (*size * f).clamp(14.0, 180.0);
            }
            StencilKind::EngraveText { size, .. } => {
                *size = (*size * f).clamp(5.0, 60.0);
            }
            StencilKind::Line { x1, y1, x2, y2 } => {
                let cx = (*x1 + *x2) * 0.5;
                let cy = (*y1 + *y2) * 0.5;
                *x1 = cx + (*x1 - cx) * f;
                *y1 = cy + (*y1 - cy) * f;
                *x2 = cx + (*x2 - cx) * f;
                *y2 = cy + (*y2 - cy) * f;
            }
            StencilKind::TracedPoly { pts } => {
                if let Some(bb) = BBox::from_points(pts) {
                    let c = bb.center();
                    for p in pts {
                        p.x = c.x + (p.x - c.x) * f;
                        p.y = c.y + (p.y - c.y) * f;
                    }
                }
            }
            StencilKind::Bridge { length, width, .. } => {
                *length = (*length * f).clamp(6.0, 260.0);
                *width = (*width * f).clamp(2.0, 24.0);
            }
        }
    }

    pub fn mirror_horizontal(&mut self, mat_w: f32) {
        match &mut self.kind {
            StencilKind::Rect { cx, .. }
            | StencilKind::Circle { cx, .. }
            | StencilKind::Star { cx, .. }
            | StencilKind::Hex { cx, .. }
            | StencilKind::Ring { cx, .. }
            | StencilKind::StencilLetter { cx, .. }
            | StencilKind::EngraveText { cx, .. } => {
                *cx = mat_w - *cx;
                self.mirrored = !self.mirrored;
            }
            StencilKind::Bridge { cx, angle_deg, .. } => {
                *cx = mat_w - *cx;
                *angle_deg = -*angle_deg;
                self.rotation_deg = -self.rotation_deg;
            }
            StencilKind::Line { x1, x2, .. } => {
                *x1 = mat_w - *x1;
                *x2 = mat_w - *x2;
                self.rotation_deg = -self.rotation_deg;
            }
            StencilKind::TracedPoly { pts } => {
                for p in pts {
                    p.x = mat_w - p.x;
                }
                self.rotation_deg = -self.rotation_deg;
            }
        }
    }

    pub fn hit_test(&self, p: Pt, tol_mm: f32) -> bool {
        let bb = self.bbox();
        if !bb.contains_pt(p, tol_mm + 2.0) {
            return false;
        }
        for (pts, closed) in self.polylines() {
            if point_to_polyline_dist(p, &pts, closed) <= tol_mm {
                return true;
            }
            if closed && self.layer == OpLayer::Bridge && point_in_polygon(p, &pts) {
                return true;
            }
        }
        // For solid-clickable interiors (letters/small icons), allow click inside interior too
        if matches!(self.kind, StencilKind::EngraveText { .. }) {
            return bb.contains_pt(p, tol_mm);
        }
        false
    }
}

/// Detected floating inner island (closed Cut loop nested inside another Cut loop with no crossing Bridge).
#[derive(Debug, Clone)]
pub struct FloatingIsland {
    pub shape_id: u32,
    pub island_pts: Vec<Pt>,
    pub parent_pts: Vec<Pt>,
    pub bbox: BBox,
    pub center: Pt,
}

/// Live Stencil Diagnostics & Laser/Plotter Cut Telemetry.
#[derive(Debug, Clone, Default)]
pub struct IslandReport {
    pub total_cut_loops: usize,
    pub nested_loops: usize,
    pub bridged_islands: usize,
    pub floating_islands: Vec<FloatingIsland>,
    pub cut_length_mm: f32,
    pub score_length_mm: f32,
    pub engrave_length_mm: f32,
    pub travel_length_mm: f32,
    pub est_time_sec: f32,
}

impl IslandReport {
    pub fn format_time(&self) -> String {
        let secs = libm::roundf(self.est_time_sec).max(0.0) as u32;
        if secs >= 60 {
            format!("{}m {:02}s", secs / 60, secs % 60)
        } else {
            format!("{}s", secs)
        }
    }
}

#[derive(Debug, Clone)]
struct Snapshot {
    items: Vec<StencilItem>,
    selected: Option<u32>,
    mirrored_htv: bool,
    registration_marks: bool,
    weeding_box: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum DragState {
    MoveItem { id: u32, last_mm: Pt, moved: bool },
    CreateShape { start_mm: Pt, cur_mm: Pt, tool: Tool },
}

pub struct StencilDoc {
    pub mat_w_mm: f32,
    pub mat_h_mm: f32,
    pub units: UnitMode,
    pub snap_grid: bool,
    pub registration_marks: bool,
    pub weeding_box: bool,
    pub mirrored_htv: bool,

    pub layer_visible: [bool; 4],
    pub active_layer: OpLayer,
    pub tool: Tool,
    pub bridge_width_mm: f32,

    pub items: Vec<StencilItem>,
    pub selected: Option<u32>,
    pub obj_scroll: usize,
    pub next_id: u32,
    pub report: IslandReport,

    pub inspector_tab: InspectorTab,
    pub focus: FocusField,
    pub text_draft: String,
    pub output_base_path: String,
    pub image_path: String,
    pub trace_threshold: u8,
    pub trace_invert: bool,
    pub last_trace_summary: String,

    pub home_images: Vec<String>,
    pub home_exports: Vec<String>,

    pub drag: Option<DragState>,
    pub cursor_mm: Pt,
    pub dirty: bool,
    pub status: String,
    pub mat_rev: u64,
    pub sem_log: SemanticLogger,

    cached_weeding_box: Option<BBox>,
    cached_toolpaths: [Vec<(Vec<Pt>, bool)>; 3],

    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl StencilDoc {
    pub fn new() -> Self {
        let mut doc = Self {
            mat_w_mm: DEFAULT_MAT_MM,
            mat_h_mm: DEFAULT_MAT_MM,
            units: UnitMode::Mm,
            snap_grid: true,
            registration_marks: true,
            weeding_box: true,
            mirrored_htv: false,

            layer_visible: [true; 4],
            active_layer: OpLayer::Cut,
            tool: Tool::Select,
            bridge_width_mm: 5.0,

            items: Vec::new(),
            selected: None,
            obj_scroll: 0,
            next_id: 1,
            report: IslandReport::default(),

            inspector_tab: InspectorTab::Stencil,
            focus: FocusField::None,
            text_draft: String::from("O"),
            output_base_path: String::from("/home/stencil"),
            image_path: String::from("/home/logo.png"),
            trace_threshold: 128,
            trace_invert: false,
            last_trace_summary: String::from("Ready — load .png/.bmp/.ppm or click Demo Trace"),

            home_images: Vec::new(),
            home_exports: Vec::new(),

            drag: None,
            cursor_mm: Pt::new(150.0, 150.0),
            dirty: false,
            status: String::new(),
            mat_rev: 1,
            sem_log: SemanticLogger::new("stencilstudio"),

            cached_weeding_box: None,
            cached_toolpaths: [Vec::new(), Vec::new(), Vec::new()],

            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.load_botanical_starter();
        doc
    }

    #[inline]
    pub fn cached_weeding_box(&self) -> Option<BBox> {
        self.cached_weeding_box
    }

    #[inline]
    pub fn cached_layer_toolpaths(&self, layer: OpLayer) -> &[(Vec<Pt>, bool)] {
        match layer {
            OpLayer::Cut => &self.cached_toolpaths[0],
            OpLayer::Score => &self.cached_toolpaths[1],
            OpLayer::Engrave => &self.cached_toolpaths[2],
            OpLayer::Bridge => &[],
        }
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(Snapshot {
            items: self.items.clone(),
            selected: self.selected,
            mirrored_htv: self.mirrored_htv,
            registration_marks: self.registration_marks,
            weeding_box: self.weeding_box,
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
        let Some(snap) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(Snapshot {
            items: core::mem::replace(&mut self.items, snap.items),
            selected: core::mem::replace(&mut self.selected, snap.selected),
            mirrored_htv: core::mem::replace(&mut self.mirrored_htv, snap.mirrored_htv),
            registration_marks: core::mem::replace(&mut self.registration_marks, snap.registration_marks),
            weeding_box: core::mem::replace(&mut self.weeding_box, snap.weeding_box),
        });
        self.recompute_analysis();
        self.clamp_obj_scroll();
        self.status = format!("Undo ({} islands)", self.report.floating_islands.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(Snapshot {
            items: core::mem::replace(&mut self.items, snap.items),
            selected: core::mem::replace(&mut self.selected, snap.selected),
            mirrored_htv: core::mem::replace(&mut self.mirrored_htv, snap.mirrored_htv),
            registration_marks: core::mem::replace(&mut self.registration_marks, snap.registration_marks),
            weeding_box: core::mem::replace(&mut self.weeding_box, snap.weeding_box),
        });
        self.recompute_analysis();
        self.clamp_obj_scroll();
        self.status = format!("Redo ({} islands)", self.report.floating_islands.len());
        true
    }

    pub fn clamp_obj_scroll(&mut self) {
        let max_scroll = self.items.len().saturating_sub(crate::layout::MAX_VISIBLE_OBJECTS);
        if self.obj_scroll > max_scroll {
            self.obj_scroll = max_scroll;
        }
    }

    pub fn scroll_objects(&mut self, delta: i32) -> bool {
        let max_scroll = self.items.len().saturating_sub(crate::layout::MAX_VISIBLE_OBJECTS);
        let next = if delta < 0 {
            self.obj_scroll.saturating_sub((-delta) as usize)
        } else {
            self.obj_scroll.saturating_add(delta as usize).min(max_scroll)
        };
        if next != self.obj_scroll {
            self.obj_scroll = next;
            true
        } else {
            false
        }
    }

    /// Load the preloaded **Botanical Badge & Stencil Emblem** starter project:
    /// Cut outer badge frame + 4 corner leaves + Score fold lines + Engrave crest & text +
    /// 1 intentional floating inner medallion island immediately highlighted for one-click Auto-Bridge!
    pub fn load_botanical_starter(&mut self) {
        self.items.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.obj_scroll = 0;
        self.next_id = 1;
        self.mirrored_htv = false;
        self.registration_marks = true;
        self.weeding_box = true;
        self.layer_visible = [true; 4];

        // 1. Score Fold Lines (blue) — precision tri-fold / card hinge crease guides
        let fold_bot = self.alloc_id();
        self.items.push(StencilItem {
            id: fold_bot,
            name: String::from("Bottom Card Fold"),
            layer: OpLayer::Score,
            kind: StencilKind::Line { x1: 36.0, y1: 256.0, x2: 264.0, y2: 256.0 },
            rotation_deg: 0.0,
            mirrored: false,
        });
        let fold_l = self.alloc_id();
        self.items.push(StencilItem {
            id: fold_l,
            name: String::from("Left Hinge Score"),
            layer: OpLayer::Score,
            kind: StencilKind::Line { x1: 42.0, y1: 42.0, x2: 42.0, y2: 256.0 },
            rotation_deg: 0.0,
            mirrored: false,
        });
        let fold_r = self.alloc_id();
        self.items.push(StencilItem {
            id: fold_r,
            name: String::from("Right Hinge Score"),
            layer: OpLayer::Score,
            kind: StencilKind::Line { x1: 258.0, y1: 42.0, x2: 258.0, y2: 256.0 },
            rotation_deg: 0.0,
            mirrored: false,
        });

        // 2. Cut Outer Botanical Badge Frame (red) — 8-sided sculpted medallion frame
        let outer_id = self.alloc_id();
        self.items.push(StencilItem {
            id: outer_id,
            name: String::from("Outer Badge Frame"),
            layer: OpLayer::Cut,
            kind: StencilKind::Hex { cx: 150.0, cy: 138.0, r: 78.0, sides: 8 },
            rotation_deg: 22.5,
            mirrored: false,
        });

        // 3. Four Botanical Corner Leaves outside the badge frame (red, Cut, depth 0)
        for (lbl, lx, ly, rot) in [
            ("NW Leaf Accent", 74.0, 62.0, -45.0),
            ("NE Leaf Accent", 226.0, 62.0, 45.0),
            ("SW Leaf Accent", 74.0, 214.0, 45.0),
            ("SE Leaf Accent", 226.0, 214.0, -45.0),
        ] {
            let lid = self.alloc_id();
            self.items.push(StencilItem {
                id: lid,
                name: String::from(lbl),
                layer: OpLayer::Cut,
                kind: StencilKind::Rect { cx: lx, cy: ly, w: 26.0, h: 12.0, r: 5.5 },
                rotation_deg: rot,
                mirrored: false,
            });
        }

        // 4. Intentional Floating Inner Emblem Island (red, Cut — nested inside Outer Badge Frame!)
        let island_id = self.alloc_id();
        self.items.push(StencilItem {
            id: island_id,
            name: String::from("Inner Emblem Core"),
            layer: OpLayer::Cut,
            kind: StencilKind::Circle { cx: 150.0, cy: 138.0, r: 42.0 },
            rotation_deg: 0.0,
            mirrored: false,
        });

        // 5. Engrave Botanical Crest & Text (amber)
        let crest_id = self.alloc_id();
        self.items.push(StencilItem {
            id: crest_id,
            name: String::from("Botanical Star Crest"),
            layer: OpLayer::Engrave,
            kind: StencilKind::Star { cx: 150.0, cy: 124.0, r_outer: 16.0, r_inner: 7.0, points: 6 },
            rotation_deg: 0.0,
            mirrored: false,
        });
        let flora_id = self.alloc_id();
        self.items.push(StencilItem {
            id: flora_id,
            name: String::from("Engrave: FLORA"),
            layer: OpLayer::Engrave,
            kind: StencilKind::EngraveText { cx: 150.0, cy: 154.0, size: 11.0, text: String::from("FLORA") },
            rotation_deg: 0.0,
            mirrored: false,
        });
        let title_id = self.alloc_id();
        self.items.push(StencilItem {
            id: title_id,
            name: String::from("Engrave: BOTANICAL BADGE"),
            layer: OpLayer::Engrave,
            kind: StencilKind::EngraveText {
                cx: 150.0,
                cy: 236.0,
                size: 11.5,
                text: String::from("BOTANICAL BADGE 2026"),
            },
            rotation_deg: 0.0,
            mirrored: false,
        });

        self.selected = Some(island_id);
        self.dirty = false;
        self.recompute_analysis();
        self.status = format!(
            "Botanical Badge loaded: {} floating island detected — click Auto-Bridge!",
            self.report.floating_islands.len()
        );
    }

    pub fn new_blank_mat(&mut self) {
        self.push_undo();
        self.items.clear();
        self.selected = None;
        self.obj_scroll = 0;
        self.mirrored_htv = false;
        self.recompute_analysis();
        self.status = format!("New {}x{} mm blank cutting mat", self.mat_w_mm as i32, self.mat_h_mm as i32);
    }

    pub fn set_mat_size(&mut self, size_mm: f32) {
        self.mat_w_mm = size_mm.clamp(100.0, 600.0);
        self.mat_h_mm = size_mm.clamp(100.0, 600.0);
        self.recompute_analysis();
        self.status = format!(
            "Cutting mat set to {} x {}",
            self.units.format_len(self.mat_w_mm),
            self.units.format_len(self.mat_h_mm)
        );
    }

    pub fn selected_item(&self) -> Option<&StencilItem> {
        let sid = self.selected?;
        self.items.iter().find(|i| i.id == sid)
    }

    pub fn selected_item_mut(&mut self) -> Option<&mut StencilItem> {
        let sid = self.selected?;
        self.items.iter_mut().find(|i| i.id == sid)
    }

    pub fn snap_val(&self, v: f32) -> f32 {
        if !self.snap_grid {
            return v;
        }
        let step = self.units.grid_step_mm();
        libm::roundf(v / step) * step
    }

    pub fn snap_pt(&self, p: Pt) -> Pt {
        Pt::new(
            self.snap_val(p.x).clamp(6.0, self.mat_w_mm - 6.0),
            self.snap_val(p.y).clamp(6.0, self.mat_h_mm - 6.0),
        )
    }

    /// Active visible `BridgeRect` bars across the cutting mat.
    pub fn active_bridges(&self) -> Vec<BridgeRect> {
        if !self.layer_visible[OpLayer::Bridge.index()] {
            return Vec::new();
        }
        self.items.iter().filter_map(|i| i.as_bridge_rect()).collect()
    }

    /// Tight bounding box of all visible Cut/Score/Engrave items padded by `8 mm` for vinyl weeding.
    pub fn weeding_box_rect(&self) -> Option<BBox> {
        if !self.weeding_box {
            return None;
        }
        let mut acc: Option<BBox> = None;
        for item in &self.items {
            if item.layer == OpLayer::Bridge || !self.layer_visible[item.layer.index()] {
                continue;
            }
            let b = item.bbox();
            acc = Some(match acc {
                Some(cur) => cur.union(b),
                None => b,
            });
        }
        acc.map(|b| {
            let e = b.expand(8.0);
            BBox {
                min_x: e.min_x.max(4.0),
                min_y: e.min_y.max(4.0),
                max_x: e.max_x.min(self.mat_w_mm - 4.0),
                max_y: e.max_y.min(self.mat_h_mm - 4.0),
            }
        })
    }

    /// Corner Registration Marks (4 L-brackets + bullseye crosshairs inset 12 mm from mat corners).
    pub fn registration_mark_segments(&self) -> Vec<(Pt, Pt)> {
        if !self.registration_marks {
            return Vec::new();
        }
        let m = 12.0f32;
        let arm = 10.0f32;
        let w = self.mat_w_mm;
        let h = self.mat_h_mm;
        let mut segs = Vec::with_capacity(24);
        let corners = [
            (m, m, 1.0, 1.0),
            (w - m, m, -1.0, 1.0),
            (m, h - m, 1.0, -1.0),
            (w - m, h - m, -1.0, -1.0),
        ];
        for (cx, cy, sx, sy) in corners {
            // Outer L-bracket
            segs.push((Pt::new(cx, cy), Pt::new(cx + sx * arm, cy)));
            segs.push((Pt::new(cx, cy), Pt::new(cx, cy + sy * arm)));
            // Precision bullseye crosshair
            let bx = cx + sx * 4.5;
            let by = cy + sy * 4.5;
            segs.push((Pt::new(bx - 2.5, by), Pt::new(bx + 2.5, by)));
            segs.push((Pt::new(bx, by - 2.5), Pt::new(bx, by + 2.5)));
        }
        segs
    }

    /// Compute notched cut/score/engrave toolpaths ready for preview, telemetry, SVG, DXF, G-Code, and PDF.
    pub fn toolpaths_for_layer(&self, layer: OpLayer) -> Vec<(Vec<Pt>, bool)> {
        if !self.layer_visible[layer.index()] {
            return Vec::new();
        }
        let bridges = if layer == OpLayer::Cut {
            self.active_bridges()
        } else {
            Vec::new()
        };

        let mut out: Vec<(Vec<Pt>, bool)> = Vec::new();
        for item in &self.items {
            if item.layer != layer {
                continue;
            }
            for (pts, closed) in item.polylines() {
                if pts.len() < 2 {
                    continue;
                }
                if layer == OpLayer::Cut && !bridges.is_empty() {
                    out.extend(notch_polyline_by_bridges(&pts, closed, &bridges));
                } else {
                    out.push((pts, closed));
                }
            }
        }

        // Weeding box is emitted last on the Cut layer (never notched by inner stencil bridges)
        if layer == OpLayer::Cut {
            if let Some(wb) = self.weeding_box_rect() {
                out.push((
                    vec![
                        Pt::new(wb.min_x, wb.min_y),
                        Pt::new(wb.max_x, wb.min_y),
                        Pt::new(wb.max_x, wb.max_y),
                        Pt::new(wb.min_x, wb.max_y),
                    ],
                    true,
                ));
            }
        }
        out
    }

    /// Run geometric point-in-polygon Stencil Island Analyzer & real Cut Path Length/Time calculator!
    /// Computes each visible item's polylines ONCE and caches weeding box + per-layer toolpaths
    /// so cutting-mat rasterization performs zero redundant geometry generation.
    pub fn recompute_analysis(&mut self) {
        let mut rep = IslandReport::default();

        struct CutLoop {
            shape_id: u32,
            pts: Vec<Pt>,
            bbox: BBox,
            area: f32,
        }

        let bridges = self.active_bridges();
        let mut loops: Vec<CutLoop> = Vec::new();
        let mut cut_paths: Vec<(Vec<Pt>, bool)> = Vec::new();
        let mut score_paths: Vec<(Vec<Pt>, bool)> = Vec::new();
        let mut engrave_paths: Vec<(Vec<Pt>, bool)> = Vec::new();
        let mut weeding_acc: Option<BBox> = None;

        // 1. Single pass over visible items: generate polylines ONCE for loops, weeding box, and toolpaths
        for item in &self.items {
            if item.layer == OpLayer::Bridge || !self.layer_visible[item.layer.index()] {
                continue;
            }
            let polys = item.polylines();
            for (pts, closed) in polys {
                if self.weeding_box {
                    if let Some(b) = BBox::from_points(&pts) {
                        weeding_acc = Some(match weeding_acc {
                            Some(cur) => cur.union(b),
                            None => b,
                        });
                    }
                }
                if pts.len() < 2 {
                    continue;
                }
                match item.layer {
                    OpLayer::Cut => {
                        if closed && pts.len() >= 3 {
                            if let Some(bbox) = BBox::from_points(&pts) {
                                let area = polygon_area(&pts);
                                if area >= 2.0 {
                                    loops.push(CutLoop {
                                        shape_id: item.id,
                                        pts: pts.clone(),
                                        bbox,
                                        area,
                                    });
                                }
                            }
                        }
                        if !bridges.is_empty() {
                            cut_paths.extend(notch_polyline_by_bridges(&pts, closed, &bridges));
                        } else {
                            cut_paths.push((pts, closed));
                        }
                    }
                    OpLayer::Score => score_paths.push((pts, closed)),
                    OpLayer::Engrave => engrave_paths.push((pts, closed)),
                    OpLayer::Bridge => {}
                }
            }
        }
        rep.total_cut_loops = loops.len();

        let weeding_box = if self.weeding_box {
            weeding_acc.map(|b| {
                let e = b.expand(8.0);
                BBox {
                    min_x: e.min_x.max(4.0),
                    min_y: e.min_y.max(4.0),
                    max_x: e.max_x.min(self.mat_w_mm - 4.0),
                    max_y: e.max_y.min(self.mat_h_mm - 4.0),
                }
            })
        } else {
            None
        };

        if self.layer_visible[OpLayer::Cut.index()] {
            if let Some(wb) = weeding_box {
                cut_paths.push((
                    vec![
                        Pt::new(wb.min_x, wb.min_y),
                        Pt::new(wb.max_x, wb.min_y),
                        Pt::new(wb.max_x, wb.max_y),
                        Pt::new(wb.min_x, wb.max_y),
                    ],
                    true,
                ));
            }
        }

        // 2. For every Cut loop, detect immediate smallest enclosing Cut parent -> check Bridges!
        for i in 0..loops.len() {
            let mut parent_idx: Option<usize> = None;
            let mut parent_area = 1e18f32;
            for j in 0..loops.len() {
                if i == j {
                    continue;
                }
                if loops[j].area < parent_area
                    && polygon_nested_inside(
                        &loops[i].pts,
                        &loops[j].pts,
                        loops[i].bbox,
                        loops[j].bbox,
                    )
                {
                    parent_area = loops[j].area;
                    parent_idx = Some(j);
                }
            }
            if let Some(pj) = parent_idx {
                rep.nested_loops += 1;
                let has_bridge = bridges
                    .iter()
                    .any(|b| b.bridges_island_to_parent(&loops[i].pts, &loops[pj].pts));
                if has_bridge {
                    rep.bridged_islands += 1;
                } else {
                    let center = polygon_interior_point(&loops[i].pts);
                    rep.floating_islands.push(FloatingIsland {
                        shape_id: loops[i].shape_id,
                        island_pts: loops[i].pts.clone(),
                        parent_pts: loops[pj].pts.clone(),
                        bbox: loops[i].bbox,
                        center,
                    });
                }
            }
        }

        // 3. Exact path length (mm) & CNC laser/plotter time estimate (seconds)
        let mut pen = Pt::new(0.0, 0.0);
        let mut plunges = 0usize;
        for (layer, feed_mm_min, paths) in [
            (OpLayer::Engrave, ENGRAVE_FEED_MM_MIN, &engrave_paths),
            (OpLayer::Score, SCORE_FEED_MM_MIN, &score_paths),
            (OpLayer::Cut, CUT_FEED_MM_MIN, &cut_paths),
        ] {
            let mut layer_len = 0.0f32;
            for (pts, closed) in paths {
                if pts.len() < 2 {
                    continue;
                }
                rep.travel_length_mm += pen.dist(pts[0]);
                let plen = polyline_length_mm(pts, *closed);
                layer_len += plen;
                pen = if *closed { pts[0] } else { *pts.last().unwrap() };
                plunges += 1;
            }
            match layer {
                OpLayer::Cut => rep.cut_length_mm = layer_len,
                OpLayer::Score => rep.score_length_mm = layer_len,
                OpLayer::Engrave => rep.engrave_length_mm = layer_len,
                OpLayer::Bridge => {}
            }
            rep.est_time_sec += layer_len / (feed_mm_min / 60.0);
        }
        rep.est_time_sec += rep.travel_length_mm / (RAPID_FEED_MM_MIN / 60.0);
        rep.est_time_sec += (plunges as f32) * 0.22;

        self.cached_weeding_box = weeding_box;
        self.cached_toolpaths = [cut_paths, score_paths, engrave_paths];
        self.report = rep;
        self.mat_rev = self.mat_rev.wrapping_add(1);
    }

    /// Run explicit Island Check & update human-readable diagnostic status.
    pub fn run_island_check(&mut self) -> usize {
        self.recompute_analysis();
        let n = self.report.floating_islands.len();
        if n == 0 {
            self.status = format!(
                "Island Check PASS: 0 floating islands ({} bridged, Cut {})",
                self.report.bridged_islands,
                self.units.format_len(self.report.cut_length_mm)
            );
        } else {
            if let Some(first) = self.report.floating_islands.first() {
                self.selected = Some(first.shape_id);
            }
            self.status = format!(
                "WARNING: {} floating island(s) detected! Click Auto-Bridge All to fix.",
                n
            );
        }
        n
    }

    /// Automatically generate horizontal/vertical structural bridge bars connecting EVERY
    /// floating inner island across its enclosing Cut contour to the outer stencil body!
    pub fn auto_bridge_all(&mut self) -> usize {
        self.recompute_analysis();
        let islands = self.report.floating_islands.clone();
        if islands.is_empty() {
            self.status = String::from("Auto-Bridge: No floating islands — stencil is already cut-ready!");
            return 0;
        }
        self.push_undo();
        self.layer_visible[OpLayer::Bridge.index()] = true;

        let mut added = 0usize;
        for (idx, isl) in islands.iter().enumerate() {
            let origin = isl.center;
            let isl_min_dim = isl.bbox.width().min(isl.bbox.height()).max(4.0);
            let bw = self.bridge_width_mm.clamp(2.5, 16.0).min(isl_min_dim * 0.42).max(2.2);

            // Compute cardinal ray spans (+X, -X, +Y, -Y)
            let ray_bridge = |dx: f32, dy: f32, angle_deg: f32| -> Option<(f32, BridgeRect)> {
                let (_, in_far) = ray_polygon_hit_range(origin, dx, dy, &isl.island_pts)?;
                let (_, out_far) = ray_polygon_hit_range(origin, dx, dy, &isl.parent_pts)?;
                if out_far <= in_far + 0.5 {
                    return None;
                }
                let gap = out_far - in_far;
                let anchor_in = (in_far * 0.42).min(4.5).max(1.5);
                let anchor_out = 5.5f32;
                let t0 = (in_far - anchor_in).max(0.5);
                let t1 = out_far + anchor_out;
                let t_mid = (t0 + t1) * 0.5;
                let len = (t1 - t0).max(6.0);
                let br = BridgeRect {
                    cx: origin.x + dx * t_mid,
                    cy: origin.y + dy * t_mid,
                    length: len,
                    width: bw,
                    angle_deg,
                };
                if br.bridges_island_to_parent(&isl.island_pts, &isl.parent_pts) {
                    Some((gap, br))
                } else {
                    None
                }
            };

            let right = ray_bridge(1.0, 0.0, 0.0);
            let left = ray_bridge(-1.0, 0.0, 0.0);
            let down = ray_bridge(0.0, 1.0, 90.0);
            let up = ray_bridge(0.0, -1.0, 90.0);

            let h_score = match (left, right) {
                (Some((gl, _)), Some((gr, _))) => Some(gl + gr),
                _ => None,
            };
            let v_score = match (up, down) {
                (Some((gu, _)), Some((gd, _))) => Some(gu + gd),
                _ => None,
            };

            let mut chosen: Vec<(BridgeRect, &'static str)> = Vec::new();
            match (h_score, v_score) {
                (Some(hs), Some(vs)) if hs <= vs + 2.0 => {
                    chosen.push((left.unwrap().1, "H-Left"));
                    chosen.push((right.unwrap().1, "H-Right"));
                }
                (_, Some(_)) => {
                    chosen.push((up.unwrap().1, "V-Top"));
                    chosen.push((down.unwrap().1, "V-Bot"));
                }
                (Some(_), None) => {
                    chosen.push((left.unwrap().1, "H-Left"));
                    chosen.push((right.unwrap().1, "H-Right"));
                }
                (None, None) => {
                    // Single-ray fallback or horizontal bbox span
                    if let Some((_, b)) = right.or(left).or(down).or(up) {
                        chosen.push((b, "Tie"));
                    } else if let Some(pbb) = BBox::from_points(&isl.parent_pts) {
                        let x0 = pbb.min_x - 5.0;
                        let x1 = isl.bbox.min_x + 3.0;
                        chosen.push((
                            BridgeRect {
                                cx: (x0 + x1) * 0.5,
                                cy: origin.y,
                                length: libm::fabsf(x1 - x0).max(8.0),
                                width: bw,
                                angle_deg: 0.0,
                            },
                            "H-Tie",
                        ));
                    }
                }
            }

            for (br, tag) in chosen {
                if self.items.len() >= MAX_ITEMS {
                    break;
                }
                let bid = self.alloc_id();
                self.items.push(StencilItem {
                    id: bid,
                    name: format!("Auto-Bridge #{} ({})", idx + 1, tag),
                    layer: OpLayer::Bridge,
                    kind: StencilKind::Bridge {
                        cx: br.cx,
                        cy: br.cy,
                        length: br.length,
                        width: br.width,
                        angle_deg: br.angle_deg,
                    },
                    rotation_deg: 0.0,
                    mirrored: false,
                });
                self.selected = Some(bid);
                added += 1;
            }
        }

        self.recompute_analysis();
        self.status = format!(
            "Auto-Bridge added {} structural bar(s) — {} floating islands remaining!",
            added,
            self.report.floating_islands.len()
        );
        added
    }

    pub fn clear_all_bridges(&mut self) -> usize {
        let before = self.items.len();
        if !self.items.iter().any(|i| i.layer == OpLayer::Bridge) {
            self.status = String::from("No bridges to clear");
            return 0;
        }
        self.push_undo();
        self.items.retain(|i| i.layer != OpLayer::Bridge);
        let removed = before - self.items.len();
        if let Some(sid) = self.selected {
            if !self.items.iter().any(|i| i.id == sid) {
                self.selected = self.items.last().map(|i| i.id);
            }
        }
        self.recompute_analysis();
        self.clamp_obj_scroll();
        self.status = format!(
            "Cleared {} bridge(s) — {} floating island(s) detected",
            removed,
            self.report.floating_islands.len()
        );
        removed
    }

    /// Mirror the entire cutting design horizontally for Heat-Transfer Vinyl (HTV)!
    pub fn mirror_horizontal(&mut self) {
        self.push_undo();
        let w = self.mat_w_mm;
        for item in &mut self.items {
            item.mirror_horizontal(w);
        }
        self.mirrored_htv = !self.mirrored_htv;
        self.recompute_analysis();
        self.status = String::from(if self.mirrored_htv {
            "HTV Horizontal Mirror ON (ready for heat-transfer vinyl)"
        } else {
            "HTV Horizontal Mirror OFF (standard orientation)"
        });
    }

    /// Quick-add a shape or bridge for the given `Tool` (used by toolbar, `+ Add`, and Semantic UI).
    pub fn add_quick_item(&mut self, tool: Tool) -> u32 {
        if self.items.len() >= MAX_ITEMS {
            self.status = String::from("Item limit reached (128)");
            return 0;
        }
        self.push_undo();
        let offset = ((self.items.len() % 5) as f32 - 2.0) * 14.0;
        let cx = (self.mat_w_mm * 0.5 + offset).clamp(40.0, self.mat_w_mm - 40.0);
        let cy = (self.mat_h_mm * 0.5 + offset * 0.6).clamp(40.0, self.mat_h_mm - 40.0);
        let id = self.alloc_id();

        let item = match tool {
            Tool::Bridge => {
                // If an unsupported island exists, intelligently punch a horizontal bridge across it!
                if let Some(isl) = self.report.floating_islands.first().cloned() {
                    let origin = isl.center;
                    let (_, in_far) = ray_polygon_hit_range(origin, 1.0, 0.0, &isl.island_pts)
                        .unwrap_or((10.0, 20.0));
                    let (_, out_far) = ray_polygon_hit_range(origin, 1.0, 0.0, &isl.parent_pts)
                        .unwrap_or((35.0, 45.0));
                    let t0 = (in_far - 4.0).max(1.0);
                    let t1 = out_far + 5.5;
                    StencilItem {
                        id,
                        name: format!("Bridge #{id}"),
                        layer: OpLayer::Bridge,
                        kind: StencilKind::Bridge {
                            cx: origin.x + (t0 + t1) * 0.5,
                            cy: origin.y,
                            length: (t1 - t0).max(10.0),
                            width: self.bridge_width_mm,
                            angle_deg: 0.0,
                        },
                        rotation_deg: 0.0,
                        mirrored: false,
                    }
                } else {
                    StencilItem {
                        id,
                        name: format!("Bridge #{id}"),
                        layer: OpLayer::Bridge,
                        kind: StencilKind::Bridge {
                            cx,
                            cy,
                            length: 36.0,
                            width: self.bridge_width_mm,
                            angle_deg: 0.0,
                        },
                        rotation_deg: 0.0,
                        mirrored: false,
                    }
                }
            }
            Tool::Rect | Tool::Select => StencilItem {
                id,
                name: format!("Rect #{id}"),
                layer: self.default_draw_layer(),
                kind: StencilKind::Rect { cx, cy, w: 68.0, h: 48.0, r: 4.0 },
                rotation_deg: 0.0,
                mirrored: false,
            },
            Tool::Circle => StencilItem {
                id,
                name: format!("Circle #{id}"),
                layer: self.default_draw_layer(),
                kind: StencilKind::Circle { cx, cy, r: 26.0 },
                rotation_deg: 0.0,
                mirrored: false,
            },
            Tool::Star => StencilItem {
                id,
                name: format!("Star #{id}"),
                layer: self.default_draw_layer(),
                kind: StencilKind::Star { cx, cy, r_outer: 28.0, r_inner: 12.0, points: 5 },
                rotation_deg: 0.0,
                mirrored: false,
            },
            Tool::Hex => StencilItem {
                id,
                name: format!("Hex #{id}"),
                layer: self.default_draw_layer(),
                kind: StencilKind::Hex { cx, cy, r: 30.0, sides: 6 },
                rotation_deg: 0.0,
                mirrored: false,
            },
            Tool::Ring => StencilItem {
                id,
                name: format!("Ring #{id}"),
                layer: OpLayer::Cut,
                kind: StencilKind::Ring { cx, cy, r_outer: 36.0, r_inner: 18.0 },
                rotation_deg: 0.0,
                mirrored: false,
            },
            Tool::StencilLetter => {
                let ch = self.text_draft.chars().next().unwrap_or('O').to_ascii_uppercase();
                StencilItem {
                    id,
                    name: format!("Letter '{ch}' #{id}"),
                    layer: OpLayer::Cut,
                    kind: StencilKind::StencilLetter { cx, cy, size: 54.0, ch },
                    rotation_deg: 0.0,
                    mirrored: false,
                }
            }
            Tool::ScoreLine => StencilItem {
                id,
                name: format!("Fold Line #{id}"),
                layer: OpLayer::Score,
                kind: StencilKind::Line { x1: cx - 50.0, y1: cy, x2: cx + 50.0, y2: cy },
                rotation_deg: 0.0,
                mirrored: false,
            },
            Tool::EngraveText => {
                let txt = if self.text_draft.trim().is_empty() {
                    String::from("STENCIL")
                } else {
                    self.text_draft.clone()
                };
                StencilItem {
                    id,
                    name: format!("Engrave: {txt}"),
                    layer: OpLayer::Engrave,
                    kind: StencilKind::EngraveText { cx, cy, size: 14.0, text: txt },
                    rotation_deg: 0.0,
                    mirrored: false,
                }
            }
        };

        let label = item.name.clone();
        self.layer_visible[item.layer.index()] = true;
        self.items.push(item);
        self.selected = Some(id);
        self.recompute_analysis();
        self.status = format!(
            "Added {} ({} floating islands)",
            label,
            self.report.floating_islands.len()
        );
        id
    }

    fn default_draw_layer(&self) -> OpLayer {
        if self.active_layer == OpLayer::Bridge {
            OpLayer::Cut
        } else {
            self.active_layer
        }
    }

    pub fn set_active_layer(&mut self, layer: OpLayer) {
        self.active_layer = layer;
        self.layer_visible[layer.index()] = true;
        if layer == OpLayer::Bridge {
            self.tool = Tool::Bridge;
        }
        // If a non-bridge item is selected and target layer isn't Bridge (or converting Rect->Bridge), update its op layer!
        if let Some(sid) = self.selected {
            let can_change = self.items.iter().find(|i| i.id == sid).map(|i| {
                let is_bridge_kind = matches!(i.kind, StencilKind::Bridge { .. });
                if layer == OpLayer::Bridge {
                    is_bridge_kind || matches!(i.kind, StencilKind::Rect { .. })
                } else {
                    !is_bridge_kind
                }
            }).unwrap_or(false);
            if can_change {
                self.push_undo();
                if let Some(it) = self.items.iter_mut().find(|i| i.id == sid) {
                    it.layer = layer;
                }
                self.recompute_analysis();
            }
        }
        self.status = format!("Active Layer: {}", layer.name());
    }

    pub fn toggle_layer_visible(&mut self, layer: OpLayer) {
        let idx = layer.index();
        self.layer_visible[idx] = !self.layer_visible[idx];
        self.recompute_analysis();
        self.status = format!(
            "Layer {} {}",
            layer.name(),
            if self.layer_visible[idx] { "Visible" } else { "Hidden" }
        );
    }

    pub fn duplicate_selected(&mut self) -> bool {
        let Some(mut clone) = self.selected_item().cloned() else {
            return false;
        };
        if self.items.len() >= MAX_ITEMS {
            return false;
        }
        self.push_undo();
        clone.id = self.alloc_id();
        clone.name = format!("{} Copy", clone.name);
        clone.translate(14.0, 14.0);
        let new_id = clone.id;
        self.items.push(clone);
        self.selected = Some(new_id);
        self.recompute_analysis();
        self.status = format!("Duplicated item #{new_id}");
        true
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(sid) = self.selected else {
            return false;
        };
        let Some(pos) = self.items.iter().position(|i| i.id == sid) else {
            return false;
        };
        self.push_undo();
        let removed = self.items.remove(pos);
        self.selected = self.items.last().map(|i| i.id);
        self.recompute_analysis();
        self.clamp_obj_scroll();
        self.status = format!("Deleted {}", removed.name);
        true
    }

    pub fn rotate_selected(&mut self, delta_deg: f32) -> bool {
        if self.selected.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(it) = self.selected_item_mut() {
            it.rotation_deg = (it.rotation_deg + delta_deg) % 360.0;
        }
        self.recompute_analysis();
        self.status = format!("Rotated selected +{delta_deg:.0} deg");
        true
    }

    pub fn scale_selected(&mut self, factor: f32) -> bool {
        if self.selected.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(it) = self.selected_item_mut() {
            it.scale(factor);
        }
        self.recompute_analysis();
        self.status = format!("Scaled selected x{factor:.2}");
        true
    }

    pub fn nudge_selected(&mut self, dx: f32, dy: f32) -> bool {
        if self.selected.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(it) = self.selected_item_mut() {
            it.translate(dx, dy);
        }
        self.recompute_analysis();
        true
    }

    pub fn adjust_bridge_width(&mut self, delta: f32) {
        self.set_bridge_width(self.bridge_width_mm + delta);
    }

    pub fn set_bridge_width(&mut self, width_mm: f32) {
        self.bridge_width_mm = width_mm.clamp(2.0, 16.0);
        // If a Bridge is selected, update its width live too!
        let is_bridge = self
            .selected_item()
            .map(|i| matches!(i.kind, StencilKind::Bridge { .. }))
            .unwrap_or(false);
        if is_bridge {
            self.push_undo();
            let bw = self.bridge_width_mm;
            if let Some(it) = self.selected_item_mut() {
                if let StencilKind::Bridge { width, .. } = &mut it.kind {
                    *width = bw;
                }
            }
            self.recompute_analysis();
        }
        self.status = format!("Bridge Width: {}", self.units.format_len(self.bridge_width_mm));
    }

    /// Add a parametric shape at explicit millimeter coordinates (used by Semantic Control v3 `add` command).
    #[allow(clippy::too_many_arguments)]
    pub fn add_parametric_item(
        &mut self,
        tool: Tool,
        cx: f32,
        cy: f32,
        w: Option<f32>,
        h: Option<f32>,
        r: Option<f32>,
        angle_deg: f32,
        text: Option<&str>,
    ) -> u32 {
        if self.items.len() >= MAX_ITEMS {
            self.status = String::from("Item limit reached (128)");
            return 0;
        }
        self.push_undo();
        let id = self.alloc_id();
        let px = cx.clamp(10.0, self.mat_w_mm - 10.0);
        let py = cy.clamp(10.0, self.mat_h_mm - 10.0);
        let layer = self.default_draw_layer();
        let item = match tool {
            Tool::Bridge => StencilItem {
                id,
                name: format!("Bridge #{id}"),
                layer: OpLayer::Bridge,
                kind: StencilKind::Bridge {
                    cx: px,
                    cy: py,
                    length: w.unwrap_or(36.0).clamp(6.0, 200.0),
                    width: h.unwrap_or(self.bridge_width_mm).clamp(2.0, 20.0),
                    angle_deg,
                },
                rotation_deg: 0.0,
                mirrored: false,
            },
            Tool::Rect | Tool::Select => StencilItem {
                id,
                name: format!("Rect #{id}"),
                layer,
                kind: StencilKind::Rect {
                    cx: px,
                    cy: py,
                    w: w.unwrap_or(68.0).clamp(6.0, 280.0),
                    h: h.unwrap_or(48.0).clamp(6.0, 280.0),
                    r: r.unwrap_or(4.0).clamp(0.0, 40.0),
                },
                rotation_deg: angle_deg,
                mirrored: false,
            },
            Tool::Circle => StencilItem {
                id,
                name: format!("Circle #{id}"),
                layer,
                kind: StencilKind::Circle {
                    cx: px,
                    cy: py,
                    r: r.or(w.map(|v| v * 0.5)).unwrap_or(26.0).clamp(4.0, 140.0),
                },
                rotation_deg: angle_deg,
                mirrored: false,
            },
            Tool::Star => {
                let ro = r.unwrap_or(28.0).clamp(6.0, 140.0);
                StencilItem {
                    id,
                    name: format!("Star #{id}"),
                    layer,
                    kind: StencilKind::Star {
                        cx: px,
                        cy: py,
                        r_outer: ro,
                        r_inner: ro * 0.44,
                        points: 5,
                    },
                    rotation_deg: angle_deg,
                    mirrored: false,
                }
            }
            Tool::Hex => StencilItem {
                id,
                name: format!("Hex #{id}"),
                layer,
                kind: StencilKind::Hex {
                    cx: px,
                    cy: py,
                    r: r.unwrap_or(30.0).clamp(6.0, 140.0),
                    sides: 6,
                },
                rotation_deg: angle_deg,
                mirrored: false,
            },
            Tool::Ring => {
                let ro = r.unwrap_or(36.0).clamp(10.0, 140.0);
                StencilItem {
                    id,
                    name: format!("Ring #{id}"),
                    layer: OpLayer::Cut,
                    kind: StencilKind::Ring {
                        cx: px,
                        cy: py,
                        r_outer: ro,
                        r_inner: (ro * 0.52).max(4.0),
                    },
                    rotation_deg: angle_deg,
                    mirrored: false,
                }
            }
            Tool::StencilLetter => {
                let ch = text
                    .and_then(|t| t.trim().chars().next())
                    .or_else(|| self.text_draft.chars().next())
                    .unwrap_or('O')
                    .to_ascii_uppercase();
                StencilItem {
                    id,
                    name: format!("Letter '{ch}' #{id}"),
                    layer: OpLayer::Cut,
                    kind: StencilKind::StencilLetter {
                        cx: px,
                        cy: py,
                        size: h.or(r).unwrap_or(54.0).clamp(16.0, 160.0),
                        ch,
                    },
                    rotation_deg: angle_deg,
                    mirrored: false,
                }
            }
            Tool::ScoreLine => {
                let half = w.unwrap_or(100.0).clamp(8.0, 280.0) * 0.5;
                StencilItem {
                    id,
                    name: format!("Fold Line #{id}"),
                    layer: OpLayer::Score,
                    kind: StencilKind::Line {
                        x1: (px - half).max(4.0),
                        y1: py,
                        x2: (px + half).min(self.mat_w_mm - 4.0),
                        y2: py,
                    },
                    rotation_deg: angle_deg,
                    mirrored: false,
                }
            }
            Tool::EngraveText => {
                let txt = text
                    .map(|t| t.trim())
                    .filter(|t| !t.is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| {
                        if self.text_draft.trim().is_empty() {
                            String::from("STENCIL")
                        } else {
                            self.text_draft.clone()
                        }
                    });
                StencilItem {
                    id,
                    name: format!("Engrave: {txt}"),
                    layer: OpLayer::Engrave,
                    kind: StencilKind::EngraveText {
                        cx: px,
                        cy: py,
                        size: h.unwrap_or(14.0).clamp(6.0, 60.0),
                        text: txt,
                    },
                    rotation_deg: angle_deg,
                    mirrored: false,
                }
            }
        };
        let label = item.name.clone();
        self.layer_visible[item.layer.index()] = true;
        self.items.push(item);
        self.selected = Some(id);
        self.recompute_analysis();
        self.status = format!(
            "Added {} ({} floating islands)",
            label,
            self.report.floating_islands.len()
        );
        id
    }

    pub fn selected_text_or_draft(&self) -> &str {
        if let Some(it) = self.selected_item() {
            match &it.kind {
                StencilKind::EngraveText { text, .. } => return text.as_str(),
                _ => {}
            }
        }
        &self.text_draft
    }

    pub fn set_text_or_letter(&mut self, val: &str) {
        let clean = val.trim();
        self.text_draft = String::from(clean);
        if let Some(sid) = self.selected {
            let needs_update = self.items.iter().find(|i| i.id == sid).map(|i| {
                matches!(i.kind, StencilKind::EngraveText { .. } | StencilKind::StencilLetter { .. })
            }).unwrap_or(false);
            if needs_update && !clean.is_empty() {
                self.push_undo();
                if let Some(it) = self.items.iter_mut().find(|i| i.id == sid) {
                    match &mut it.kind {
                        StencilKind::EngraveText { text, .. } => {
                            *text = String::from(clean);
                            it.name = format!("Engrave: {clean}");
                        }
                        StencilKind::StencilLetter { ch, .. } => {
                            let c = clean.chars().next().unwrap_or('O').to_ascii_uppercase();
                            *ch = c;
                            it.name = format!("Letter '{c}' #{}", it.id);
                        }
                        _ => {}
                    }
                }
                self.recompute_analysis();
                self.status = format!("Updated text/letter: {clean}");
                return;
            }
        }
        self.status = format!("Next letter/text: {clean}");
    }

    /// Trace an in-memory `RgbaImage` using threshold contour vectorization and add to the Cutting Mat!
    pub fn trace_rgba_image(&mut self, img: &studio_io::RgbaImage, source_label: &str) -> usize {
        let tr = trace_image_to_contours(
            img,
            self.trace_threshold,
            self.trace_invert,
            self.mat_w_mm * 0.5,
            self.mat_h_mm * 0.5,
            160.0,
        );
        if tr.contours.is_empty() {
            self.last_trace_summary = format!("No contours at threshold {}", self.trace_threshold);
            self.status = self.last_trace_summary.clone();
            return 0;
        }
        self.push_undo();
        self.items.clear();
        self.obj_scroll = 0;
        self.layer_visible[OpLayer::Cut.index()] = true;
        let mut added = 0usize;
        for (idx, pts) in tr.contours.into_iter().enumerate() {
            if self.items.len() >= MAX_ITEMS {
                break;
            }
            let id = self.alloc_id();
            self.items.push(StencilItem {
                id,
                name: format!("Trace Contour #{}", idx + 1),
                layer: OpLayer::Cut,
                kind: StencilKind::TracedPoly { pts },
                rotation_deg: 0.0,
                mirrored: false,
            });
            self.selected = Some(id);
            added += 1;
        }
        self.recompute_analysis();
        self.last_trace_summary = format!(
            "{} ({}x{}) Thr:{} -> {} contours, {} islands",
            source_label,
            tr.src_w,
            tr.src_h,
            self.trace_threshold,
            added,
            self.report.floating_islands.len()
        );
        self.status = self.last_trace_summary.clone();
        added
    }

    /// Run built-in procedural high-contrast Demo Trace (produces nested contours + floating island!).
    pub fn run_demo_trace(&mut self) -> usize {
        let img = make_demo_trace_image();
        self.trace_rgba_image(&img, "demo_emblem.png")
    }

    /// Load a `.png`/`.bmp`/`.ppm` image from `FsBackend` and trace threshold contours!
    pub fn load_and_trace_image(&mut self, fs: &dyn FsBackend, path: &str) -> Result<usize, String> {
        let bytes = fs.read_file(path, 8 * 1024 * 1024)?;
        let img = decode_image(&bytes)?;
        self.image_path = String::from(path);
        let name = path.rsplit('/').next().unwrap_or(path);
        Ok(self.trace_rgba_image(&img, name))
    }

    /// Scan `/home` for `.png`/`.bmp`/`.ppm` images and exported `.svg`/`.dxf`/`.gcode`/`.pdf` files.
    pub fn refresh_home_files(&mut self, fs: &dyn FsBackend) {
        self.home_images.clear();
        self.home_exports.clear();
        if let Ok(entries) = fs.list_dir("/home") {
            let mut imgs = Vec::new();
            let mut exps = Vec::new();
            for e in entries {
                if e.is_dir {
                    continue;
                }
                let lower = e.name.to_ascii_lowercase();
                let full = format!("/home/{}", e.name);
                if lower.ends_with(".png")
                    || lower.ends_with(".bmp")
                    || lower.ends_with(".ppm")
                    || lower.ends_with(".jpg")
                    || lower.ends_with(".jpeg")
                {
                    imgs.push(full);
                } else if lower.ends_with(".svg")
                    || lower.ends_with(".dxf")
                    || lower.ends_with(".gcode")
                    || lower.ends_with(".nc")
                    || lower.ends_with(".pdf")
                {
                    exps.push(full);
                }
            }
            imgs.sort();
            exps.sort();
            self.home_images = imgs;
            self.home_exports = exps;
        }
    }

    /// Normalize base output path (strip known export extensions so `.svg`/`.dxf`/`.gcode`/`.pdf` append cleanly).
    pub fn base_path(&self) -> String {
        let mut p = String::from(self.output_base_path.trim());
        if p.is_empty() {
            p = String::from("/home/stencil");
        }
        if !p.starts_with('/') {
            p = format!("/home/{p}");
        }
        for ext in [".svg", ".dxf", ".gcode", ".pdf"] {
            if p.to_ascii_lowercase().ends_with(ext) {
                let keep = p.len() - ext.len();
                p.truncate(keep);
                break;
            }
        }
        p
    }

    pub fn export_svg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = format!("{}.svg", self.base_path());
        let svg = export::export_svg(self);
        fs.write_file(&path, svg.as_bytes())?;
        self.dirty = false;
        self.refresh_home_files(fs);
        self.status = format!("Exported SVG ({} B): {path}", svg.len());
        Ok(path)
    }

    pub fn export_dxf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = format!("{}.dxf", self.base_path());
        let dxf = export::export_dxf(self);
        fs.write_file(&path, dxf.as_bytes())?;
        self.refresh_home_files(fs);
        self.status = format!("Exported DXF ({} B): {path}", dxf.len());
        Ok(path)
    }

    pub fn export_gcode_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = format!("{}.gcode", self.base_path());
        let gcode = export::export_gcode(self);
        fs.write_file(&path, gcode.as_bytes())?;
        self.refresh_home_files(fs);
        self.status = format!("Exported G-Code ({} B): {path}", gcode.len());
        Ok(path)
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = format!("{}.pdf", self.base_path());
        let pdf = export::export_pdf(self);
        fs.write_file(&path, &pdf)?;
        self.refresh_home_files(fs);
        self.status = format!("Exported 1:1 PDF ({} B): {path}", pdf.len());
        Ok(path)
    }

    pub fn export_all_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        self.export_svg_to_fs(fs)?;
        self.export_dxf_to_fs(fs)?;
        self.export_gcode_to_fs(fs)?;
        self.export_pdf_to_fs(fs)?;
        self.status = format!("Exported SVG + DXF + G-Code + 1:1 PDF to {}.*", self.base_path());
        Ok(())
    }

    // ========================================================================
    // Pointer Interaction on the Cutting Mat
    // ========================================================================

    pub fn begin_mat_press(&mut self, raw_pt: Pt) {
        self.focus = FocusField::None;
        let pt = Pt::new(
            raw_pt.x.clamp(0.0, self.mat_w_mm),
            raw_pt.y.clamp(0.0, self.mat_h_mm),
        );
        self.cursor_mm = pt;

        match self.tool {
            Tool::Select => {
                // Hit-test topmost first (bridges first so they are easy to grab!)
                let hit = self
                    .items
                    .iter()
                    .rev()
                    .find(|i| self.layer_visible[i.layer.index()] && i.hit_test(pt, 5.5))
                    .map(|i| i.id);
                self.selected = hit;
                if let Some(id) = hit {
                    self.drag = Some(DragState::MoveItem {
                        id,
                        last_mm: pt,
                        moved: false,
                    });
                    if let Some(it) = self.selected_item() {
                        self.status = format!("Selected {} [{}]", it.name, it.layer.short());
                    }
                } else {
                    self.status = String::from("Selection cleared");
                }
            }
            tool => {
                let start = self.snap_pt(pt);
                self.drag = Some(DragState::CreateShape {
                    start_mm: start,
                    cur_mm: start,
                    tool,
                });
            }
        }
    }

    pub fn update_mat_drag(&mut self, raw_pt: Pt) -> bool {
        let pt = Pt::new(
            raw_pt.x.clamp(0.0, self.mat_w_mm),
            raw_pt.y.clamp(0.0, self.mat_h_mm),
        );
        self.cursor_mm = pt;
        match self.drag {
            Some(DragState::MoveItem { id, last_mm, moved }) => {
                let dx = pt.x - last_mm.x;
                let dy = pt.y - last_mm.y;
                if libm::fabsf(dx) < 0.1 && libm::fabsf(dy) < 0.1 {
                    return false;
                }
                if !moved {
                    self.push_undo();
                }
                if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
                    it.translate(dx, dy);
                }
                self.drag = Some(DragState::MoveItem {
                    id,
                    last_mm: pt,
                    moved: true,
                });
                self.recompute_analysis();
                true
            }
            Some(DragState::CreateShape { start_mm, tool, .. }) => {
                let cur = self.snap_pt(pt);
                self.drag = Some(DragState::CreateShape {
                    start_mm,
                    cur_mm: cur,
                    tool,
                });
                true
            }
            None => false,
        }
    }

    pub fn finish_mat_drag(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        match drag {
            DragState::MoveItem { moved, .. } => {
                if moved {
                    self.recompute_analysis();
                }
                moved
            }
            DragState::CreateShape { start_mm, cur_mm, tool } => {
                if let Some(mut item) = self.build_drag_item(start_mm, cur_mm, tool) {
                    if self.items.len() < MAX_ITEMS {
                        self.push_undo();
                        item.id = self.alloc_id();
                        let id = item.id;
                        let nm = item.name.clone();
                        self.layer_visible[item.layer.index()] = true;
                        self.items.push(item);
                        self.selected = Some(id);
                        self.recompute_analysis();
                        self.status = format!(
                            "Placed {} ({} islands)",
                            nm,
                            self.report.floating_islands.len()
                        );
                        return true;
                    }
                }
                false
            }
        }
    }

    pub fn preview_drag_item(&self) -> Option<StencilItem> {
        if let Some(DragState::CreateShape { start_mm, cur_mm, tool }) = self.drag {
            self.build_drag_item(start_mm, cur_mm, tool)
        } else {
            None
        }
    }

    fn build_drag_item(&self, a: Pt, b: Pt, tool: Tool) -> Option<StencilItem> {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let dist = libm::sqrtf(dx * dx + dy * dy);
        let cx = (a.x + b.x) * 0.5;
        let cy = (a.y + b.y) * 0.5;
        let layer = self.default_draw_layer();

        let (item_layer, name, kind) = match tool {
            Tool::Select => return None,
            Tool::Bridge => {
                let len = if dist < 4.0 { 32.0 } else { dist.max(8.0) };
                let angle = if dist < 4.0 {
                    0.0
                } else {
                    libm::atan2f(dy, dx) * (180.0 / core::f32::consts::PI)
                };
                let (bx, by) = if dist < 4.0 { (a.x, a.y) } else { (cx, cy) };
                (
                    OpLayer::Bridge,
                    String::from("Bridge"),
                    StencilKind::Bridge {
                        cx: bx,
                        cy: by,
                        length: len,
                        width: self.bridge_width_mm,
                        angle_deg: angle,
                    },
                )
            }
            Tool::Rect => {
                let w = if dist < 4.0 { 64.0 } else { libm::fabsf(dx).max(10.0) };
                let h = if dist < 4.0 { 44.0 } else { libm::fabsf(dy).max(10.0) };
                let (rx, ry) = if dist < 4.0 { (a.x, a.y) } else { (cx, cy) };
                (layer, String::from("Rect"), StencilKind::Rect { cx: rx, cy: ry, w, h, r: 3.0 })
            }
            Tool::Circle => {
                let r = if dist < 4.0 { 24.0 } else { (dist * 0.5).max(6.0) };
                let (px, py) = if dist < 4.0 { (a.x, a.y) } else { (cx, cy) };
                (layer, String::from("Circle"), StencilKind::Circle { cx: px, cy: py, r })
            }
            Tool::Star => {
                let r = if dist < 4.0 { 26.0 } else { (dist * 0.5).max(8.0) };
                let (px, py) = if dist < 4.0 { (a.x, a.y) } else { (cx, cy) };
                (
                    layer,
                    String::from("Star"),
                    StencilKind::Star { cx: px, cy: py, r_outer: r, r_inner: r * 0.44, points: 5 },
                )
            }
            Tool::Hex => {
                let r = if dist < 4.0 { 28.0 } else { (dist * 0.5).max(8.0) };
                let (px, py) = if dist < 4.0 { (a.x, a.y) } else { (cx, cy) };
                (layer, String::from("Hex"), StencilKind::Hex { cx: px, cy: py, r, sides: 6 })
            }
            Tool::Ring => {
                let ro = if dist < 4.0 { 34.0 } else { (dist * 0.5).max(12.0) };
                let (px, py) = if dist < 4.0 { (a.x, a.y) } else { (cx, cy) };
                (
                    OpLayer::Cut,
                    String::from("Ring"),
                    StencilKind::Ring { cx: px, cy: py, r_outer: ro, r_inner: ro * 0.52 },
                )
            }
            Tool::StencilLetter => {
                let ch = self.text_draft.chars().next().unwrap_or('O').to_ascii_uppercase();
                let size = if dist < 4.0 { 52.0 } else { dist.clamp(20.0, 140.0) };
                (
                    OpLayer::Cut,
                    format!("Letter '{ch}'"),
                    StencilKind::StencilLetter { cx: a.x, cy: a.y, size, ch },
                )
            }
            Tool::ScoreLine => {
                let (p1, p2) = if dist < 4.0 {
                    (Pt::new(a.x - 45.0, a.y), Pt::new(a.x + 45.0, a.y))
                } else {
                    (a, b)
                };
                (
                    OpLayer::Score,
                    String::from("Fold Line"),
                    StencilKind::Line { x1: p1.x, y1: p1.y, x2: p2.x, y2: p2.y },
                )
            }
            Tool::EngraveText => {
                let txt = if self.text_draft.trim().is_empty() {
                    String::from("STENCIL")
                } else {
                    self.text_draft.clone()
                };
                (
                    OpLayer::Engrave,
                    format!("Engrave: {txt}"),
                    StencilKind::EngraveText { cx: a.x, cy: a.y, size: 14.0, text: txt },
                )
            }
        };

        Some(StencilItem {
            id: 0,
            name,
            layer: item_layer,
            kind,
            rotation_deg: 0.0,
            mirrored: false,
        })
    }
}
