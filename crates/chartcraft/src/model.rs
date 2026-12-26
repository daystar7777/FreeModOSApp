//! ChartCraft — Core pure-integer graph model, node shapes, accent palette,
//! edge routing, arrowhead geometry, and hit-testing math.
//! Zero floating-point arithmetic (`#![deny(clippy::float_arithmetic)]`).

use alloc::{string::String, vec, vec::Vec};
use gui_core::Rect;

pub const CANVAS_WORLD_W: i32 = 640;
pub const CANVAS_WORLD_H: i32 = 344;
pub const GRID_STEP: i32 = 16;
pub const MAX_UNDO: usize = 24;
pub const MAX_NODES_GRAPH: usize = 48;
pub const MAX_EDGES_GRAPH: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagramMode {
    Flowchart,
    Sequence,
    Erd,
    Architecture,
}

impl DiagramMode {
    pub const ALL: [Self; 4] = [
        Self::Flowchart,
        Self::Sequence,
        Self::Erd,
        Self::Architecture,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::Flowchart)
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Flowchart => "Flow",
            Self::Sequence => "Seq",
            Self::Erd => "ERD",
            Self::Architecture => "Arch",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Flowchart => "Flowchart",
            Self::Sequence => "Sequence",
            Self::Erd => "ERD",
            Self::Architecture => "Architecture",
        }
    }

    pub const fn preset_title(self) -> &'static str {
        match self {
            Self::Flowchart => "FreeModOS AI Agent Architecture",
            Self::Sequence => "OAuth2 + PQC Store Publish",
            Self::Erd => "App Store Relational Schema",
            Self::Architecture => "Host Player <-> Microkernel",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutDir {
    Lr,
    Td,
}

impl LayoutDir {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Lr => "LR",
            Self::Td => "TD",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeShape {
    Rect,
    Rounded,
    Diamond,
    Cylinder,
    Stadium,
}

impl NodeShape {
    pub const ALL: [Self; 5] = [
        Self::Rect,
        Self::Rounded,
        Self::Diamond,
        Self::Cylinder,
        Self::Stadium,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::Rect)
    }

    #[cfg(test)]
    pub fn index(self) -> usize {
        match self {
            Self::Rect => 0,
            Self::Rounded => 1,
            Self::Diamond => 2,
            Self::Cylinder => 3,
            Self::Stadium => 4,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Rect => "Rect",
            Self::Rounded => "Rnd",
            Self::Diamond => "Dia",
            Self::Cylinder => "Cyl",
            Self::Stadium => "Pill",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Rect => "Rectangle [Label]",
            Self::Rounded => "Rounded (Label)",
            Self::Diamond => "Diamond {Label}",
            Self::Cylinder => "Cylinder [(Label)]",
            Self::Stadium => "Stadium ([Label])",
        }
    }

    pub const fn default_height(self) -> i32 {
        match self {
            Self::Rect => 44,
            Self::Rounded => 46,
            Self::Diamond => 58,
            Self::Cylinder => 56,
            Self::Stadium => 42,
        }
    }

    pub const fn serialize_key(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::Rounded => "rounded",
            Self::Diamond => "diamond",
            Self::Cylinder => "cylinder",
            Self::Stadium => "stadium",
        }
    }

    pub fn parse_key(s: &str) -> Self {
        match s {
            "rounded" => Self::Rounded,
            "diamond" => Self::Diamond,
            "cylinder" => Self::Cylinder,
            "stadium" => Self::Stadium,
            _ => Self::Rect,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccentSpec {
    pub name: &'static str,
    pub stroke: u32,
    pub fill: u32,
    pub cap_fill: u32,
    pub hex: &'static str,
    pub fill_hex: &'static str,
    pub cap_hex: &'static str,
}

/// 6 vibrant dark-glass technical diagram accent colors.
pub const ACCENT_PALETTE: [AccentSpec; 6] = [
    AccentSpec {
        name: "Cyan",
        stroke: 0x22D3EE,
        fill: 0x102A3A,
        cap_fill: 0x163C50,
        hex: "#22D3EE",
        fill_hex: "#102A3A",
        cap_hex: "#163C50",
    },
    AccentSpec {
        name: "Indigo",
        stroke: 0x818CF8,
        fill: 0x1A2142,
        cap_fill: 0x242D5A,
        hex: "#818CF8",
        fill_hex: "#1A2142",
        cap_hex: "#242D5A",
    },
    AccentSpec {
        name: "Emerald",
        stroke: 0x34D399,
        fill: 0x102E2A,
        cap_fill: 0x16423B,
        hex: "#34D399",
        fill_hex: "#102E2A",
        cap_hex: "#16423B",
    },
    AccentSpec {
        name: "Amber",
        stroke: 0xFBBF24,
        fill: 0x332712,
        cap_fill: 0x473618,
        hex: "#FBBF24",
        fill_hex: "#332712",
        cap_hex: "#473618",
    },
    AccentSpec {
        name: "Rose",
        stroke: 0xFB7185,
        fill: 0x361724,
        cap_fill: 0x4B2032,
        hex: "#FB7185",
        fill_hex: "#361724",
        cap_hex: "#4B2032",
    },
    AccentSpec {
        name: "Violet",
        stroke: 0xC084FC,
        fill: 0x26183D,
        cap_fill: 0x362257,
        hex: "#C084FC",
        fill_hex: "#26183D",
        cap_hex: "#362257",
    },
];

pub fn accent_spec(idx: usize) -> AccentSpec {
    ACCENT_PALETTE[idx % ACCENT_PALETTE.len()]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramNode {
    pub id: u32,
    pub code_id: String,
    pub label: String,
    pub shape: NodeShape,
    pub color_idx: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl DiagramNode {
    #[inline]
    pub fn rect(&self) -> Rect {
        Rect::from_xywh(self.x, self.y, self.w, self.h)
    }

    #[inline]
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramEdge {
    pub id: u32,
    pub from: u32,
    pub to: u32,
    pub label: String,
    pub dashed: bool,
    pub erd_rel: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    NodeLabel,
    EdgeLabel,
    MermaidCode,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragState {
    pub node_id: u32,
    pub grab_dx: i32,
    pub grab_dy: i32,
    pub orig_x: i32,
    pub orig_y: i32,
    pub moved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub mode: DiagramMode,
    pub title: String,
    pub layout_dir: LayoutDir,
    pub orthogonal: bool,
    pub nodes: Vec<DiagramNode>,
    pub edges: Vec<DiagramEdge>,
    pub selected_node: Option<u32>,
    pub selected_edge: Option<u32>,
    pub next_node_id: u32,
    pub next_edge_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeRoute {
    pub points: Vec<(i32, i32)>,
    pub label_pos: (i32, i32),
}

/// Pure-integer grid snap (rounds to nearest multiple of `grid`).
#[inline]
pub fn snap_coord(v: i32, grid: i32) -> i32 {
    if grid <= 1 {
        return v;
    }
    if v >= 0 {
        ((v + grid / 2) / grid) * grid
    } else {
        ((v - grid / 2) / grid) * grid
    }
}

/// Compute a sensible node width for a label string without floats.
pub fn recommended_node_width(label: &str, shape: NodeShape) -> i32 {
    let chars = label.chars().count() as i32;
    let base = match shape {
        NodeShape::Diamond => chars * 8 + 38,
        NodeShape::Stadium => chars * 7 + 34,
        NodeShape::Cylinder => chars * 7 + 32,
        _ => chars * 7 + 28,
    };
    base.clamp(88, 148)
}

/// Pure-integer ray intersection from node center toward `(tx, ty)`.
pub fn boundary_point(node: &DiagramNode, tx: i32, ty: i32) -> (i32, i32) {
    let (cx, cy) = node.center();
    let dx = (tx - cx) as i64;
    let dy = (ty - cy) as i64;
    if dx == 0 && dy == 0 {
        return (cx, cy);
    }
    let hw = (node.w / 2).max(1) as i64;
    let hh = (node.h / 2).max(1) as i64;
    let adx = dx.abs();
    let ady = dy.abs();

    if node.shape == NodeShape::Diamond {
        // Diamond boundary satisfies |x|/hw + |y|/hh = 1 => t = (hw * hh) / (adx * hh + ady * hw)
        let denom = (adx * hh + ady * hw).max(1);
        let ix = cx + ((dx * hw * hh) / denom) as i32;
        let iy = cy + ((dy * hw * hh) / denom) as i32;
        return (ix, iy);
    }

    // Rectangular / rounded / stadium / cylinder bounding box intersection.
    if adx * hh >= ady * hw {
        let sx = if dx > 0 { hw } else { -hw };
        let iy = cy + ((dy * hw) / adx.max(1)) as i32;
        (cx + sx as i32, iy.clamp(node.y, node.y + node.h))
    } else {
        let sy = if dy > 0 { hh } else { -hh };
        let ix = cx + ((dx * hh) / ady.max(1)) as i32;
        (ix.clamp(node.x, node.x + node.w), cy + sy as i32)
    }
}

/// Compute orthogonal or direct routed polyline + label position between two nodes.
pub fn compute_edge_route(
    from: &DiagramNode,
    to: &DiagramNode,
    orthogonal: bool,
    has_reverse: bool,
    reverse_sign: i32,
) -> EdgeRoute {
    let (ax, ay) = from.center();
    let (bx, by) = to.center();

    if from.id == to.id {
        // Self-loop above top edge
        let x1 = from.x + from.w / 3;
        let x2 = from.x + (from.w * 2) / 3;
        let top = (from.y - 22).max(8);
        let pts = vec![(x1, from.y), (x1, top), (x2, top), (x2, from.y)];
        return EdgeRoute {
            points: pts,
            label_pos: ((x1 + x2) / 2, top - 2),
        };
    }

    let dx = bx - ax;
    let dy = by - ay;
    let offset = if has_reverse { reverse_sign * 9 } else { 0 };

    if !orthogonal {
        let (mut sx, mut sy) = boundary_point(from, bx, by);
        let (mut ex, mut ey) = boundary_point(to, ax, ay);
        if has_reverse {
            // Right-hand normal of (dx, dy) naturally points to opposite sides for A->B vs B->A.
            let len = (((dx as i64) * (dx as i64) + (dy as i64) * (dy as i64)).isqrt() as i32).max(1);
            let ox = (-dy * 9) / len;
            let oy = (dx * 9) / len;
            sx += ox;
            sy += oy;
            ex += ox;
            ey += oy;
        }
        return EdgeRoute {
            points: vec![(sx, sy), (ex, ey)],
            label_pos: ((sx + ex) / 2, (sy + ey) / 2),
        };
    }

    // Orthogonal routing
    let adx = dx.abs();
    let ady = dy.abs();

    if adx >= ady {
        // Primarily horizontal
        let (sx, ex) = if dx >= 0 {
            (from.x + from.w, to.x)
        } else {
            (from.x, to.x + to.w)
        };
        let sy = (ay + offset).clamp(from.y + 6, from.y + from.h - 6);
        let ey = (by + offset).clamp(to.y + 6, to.y + to.h - 6);

        if (sy - ey).abs() <= 8 {
            let y_mid = (sy + ey) / 2;
            EdgeRoute {
                points: vec![(sx, y_mid), (ex, y_mid)],
                label_pos: ((sx + ex) / 2, y_mid - 10),
            }
        } else {
            let mid_x = (sx + ex) / 2;
            let pts = vec![(sx, sy), (mid_x, sy), (mid_x, ey), (ex, ey)];
            // Place label on middle vertical leg if tall enough, otherwise on longer horizontal leg
            let label_pos = if (ey - sy).abs() >= 36 {
                (mid_x, (sy + ey) / 2)
            } else {
                ((mid_x + ex) / 2, ey - 10)
            };
            EdgeRoute {
                points: pts,
                label_pos,
            }
        }
    } else {
        // Primarily vertical
        let (sy, ey) = if dy >= 0 {
            (from.y + from.h, to.y)
        } else {
            (from.y, to.y + to.h)
        };
        let sx = (ax + offset).clamp(from.x + 8, from.x + from.w - 8);
        let ex = (bx + offset).clamp(to.x + 8, to.x + to.w - 8);

        if (sx - ex).abs() <= 8 {
            let x_mid = (sx + ex) / 2;
            EdgeRoute {
                points: vec![(x_mid, sy), (x_mid, ey)],
                label_pos: (x_mid, (sy + ey) / 2),
            }
        } else {
            let mid_y = (sy + ey) / 2;
            let pts = vec![(sx, sy), (sx, mid_y), (ex, mid_y), (ex, ey)];
            let label_pos = ((sx + ex) / 2, mid_y);
            EdgeRoute {
                points: pts,
                label_pos,
            }
        }
    }
}

/// Pure-integer filled arrowhead triangle at tip `(tx, ty)` arriving from `(px, py)`.
pub fn arrowhead_triangle(
    px: i32,
    py: i32,
    tx: i32,
    ty: i32,
    alen: i32,
    awid: i32,
) -> [(i32, i32); 3] {
    let vx = (tx - px) as i64;
    let vy = (ty - py) as i64;
    let len = ((vx * vx + vy * vy).isqrt()).max(1);
    let al = alen as i64;
    let aw = awid as i64;
    let bx = tx as i64 - (vx * al) / len;
    let by = ty as i64 - (vy * al) / len;
    let nx = -vy;
    let ny = vx;
    let lx = (bx + (nx * aw) / len) as i32;
    let ly = (by + (ny * aw) / len) as i32;
    let rx = (bx - (nx * aw) / len) as i32;
    let ry = (by - (ny * aw) / len) as i32;
    [(tx, ty), (lx, ly), (rx, ry)]
}

/// Exact point-in-node test in canvas world coordinates.
pub fn point_in_node(node: &DiagramNode, px: i32, py: i32) -> bool {
    if !node.rect().contains_point(px, py) {
        return false;
    }
    if node.shape == NodeShape::Diamond {
        let (cx, cy) = node.center();
        let hw = (node.w / 2).max(1) as i64;
        let hh = (node.h / 2).max(1) as i64;
        let dx = (px - cx).abs() as i64;
        let dy = (py - cy).abs() as i64;
        return dx * hh + dy * hw <= hw * hh;
    }
    true
}

/// Pure-integer point-to-segment distance check (`dist <= tol`).
pub fn point_near_segment(
    px: i32,
    py: i32,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    tol: i32,
) -> bool {
    let min_x = x1.min(x2) - tol;
    let max_x = x1.max(x2) + tol;
    let min_y = y1.min(y2) - tol;
    let max_y = y1.max(y2) + tol;
    if px < min_x || px > max_x || py < min_y || py > max_y {
        return false;
    }
    let dx = (x2 - x1) as i64;
    let dy = (y2 - y1) as i64;
    let len2 = dx * dx + dy * dy;
    let tol2 = (tol as i64) * (tol as i64);
    if len2 == 0 {
        let rx = (px - x1) as i64;
        let ry = (py - y1) as i64;
        return rx * rx + ry * ry <= tol2;
    }
    let vx = (px - x1) as i64;
    let vy = (py - y1) as i64;
    let dot = vx * dx + vy * dy;
    if dot <= 0 {
        return vx * vx + vy * vy <= tol2;
    }
    if dot >= len2 {
        let ex = (px - x2) as i64;
        let ey = (py - y2) as i64;
        return ex * ex + ey * ey <= tol2;
    }
    // Distance squared to infinite line = (vx * dy - vy * dx)^2 / len2
    let cross = vx * dy - vy * dx;
    cross * cross <= tol2 * len2
}

/// Check if an edge polyline or label pill is hit by `(px, py)` in canvas coordinates.
pub fn point_hits_edge(route: &EdgeRoute, px: i32, py: i32, has_label: bool) -> bool {
    if has_label {
        let (lx, ly) = route.label_pos;
        if (px - lx).abs() <= 28 && (py - ly).abs() <= 11 {
            return true;
        }
    }
    for seg in route.points.windows(2) {
        if point_near_segment(px, py, seg[0].0, seg[0].1, seg[1].0, seg[1].1, 7) {
            return true;
        }
    }
    false
}
