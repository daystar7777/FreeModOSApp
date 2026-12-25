//! CADStudio Pro — Core 2D CAD millimeter geometry, ACI color palette, layers,
//! entities, OSNAP engine, ORTHO 90-degree lock, distance/area measurement, and hit-testing.
//!
//! Coordinate convention: right-handed millimeter world coordinates (+X right, +Y up),
//! matching AutoCAD DXF (`$INSUNITS = 4`, `$MEASUREMENT = 1`).

use alloc::{format, string::String, vec::Vec};
use core::f64::consts::PI;

/// 2D world point in millimeters (right-handed: +X right, +Y up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

impl Pt {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn dist_sq(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }

    #[inline]
    pub fn dist(self, other: Self) -> f64 {
        libm::sqrt(self.dist_sq(other))
    }

    #[inline]
    pub fn midpoint(self, other: Self) -> Self {
        Self::new((self.x + other.x) * 0.5, (self.y + other.y) * 0.5)
    }
}

/// Axis-aligned bounding box in world millimeters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BBox {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl BBox {
    pub const EMPTY: Self = Self {
        min_x: f64::INFINITY,
        min_y: f64::INFINITY,
        max_x: f64::NEG_INFINITY,
        max_y: f64::NEG_INFINITY,
    };

    #[inline]
    pub fn is_valid(self) -> bool {
        self.min_x <= self.max_x && self.min_y <= self.max_y
    }

    #[inline]
    pub fn include(&mut self, p: Pt) {
        if p.x < self.min_x { self.min_x = p.x; }
        if p.x > self.max_x { self.max_x = p.x; }
        if p.y < self.min_y { self.min_y = p.y; }
        if p.y > self.max_y { self.max_y = p.y; }
    }

    #[inline]
    pub fn merge(&mut self, other: Self) {
        if !other.is_valid() {
            return;
        }
        self.include(Pt::new(other.min_x, other.min_y));
        self.include(Pt::new(other.max_x, other.max_y));
    }

    #[inline]
    pub fn width(self) -> f64 {
        if self.is_valid() { (self.max_x - self.min_x).max(0.0) } else { 0.0 }
    }

    #[inline]
    pub fn height(self) -> f64 {
        if self.is_valid() { (self.max_y - self.min_y).max(0.0) } else { 0.0 }
    }

    #[inline]
    pub fn center(self) -> Pt {
        if self.is_valid() {
            Pt::new((self.min_x + self.max_x) * 0.5, (self.min_y + self.max_y) * 0.5)
        } else {
            Pt::ZERO
        }
    }
}

/// AutoCAD Color Index (ACI) display RGB for dark blueprint canvas.
pub fn aci_to_rgb(aci: u8) -> (u8, u8, u8) {
    match aci {
        1 => (248, 113, 113), // Red (CENTERLINES)
        2 => (250, 204, 21),  // Yellow (ANNOTATIONS)
        3 => (74, 222, 128),  // Green (DIMENSIONS)
        4 => (56, 189, 248),  // Cyan (WALLS)
        5 => (96, 165, 250),  // Blue
        6 => (232, 121, 249), // Magenta
        7 => (226, 232, 240), // White (Layer 0)
        8 => (148, 163, 184), // Gray
        9 => (203, 213, 225), // Light Gray
        30 => (251, 146, 60), // Orange
        _ => (226, 232, 240),
    }
}

/// High-contrast technical print RGB (for white-paper PDF export).
pub fn aci_to_print_rgb(aci: u8) -> (u8, u8, u8) {
    match aci {
        1 => (200, 32, 32),   // Technical Red
        2 => (161, 98, 7),    // Dark Ochre / Amber
        3 => (21, 128, 61),   // Forest Green
        4 => (2, 102, 166),   // Blueprint Deep Cyan
        5 => (29, 78, 216),   // Engineering Blue
        6 => (147, 51, 234),  // Violet
        7 => (15, 23, 42),    // Deep Technical Ink
        8 => (100, 116, 139), // Slate Gray
        9 => (148, 163, 184), // Mid Gray
        30 => (194, 65, 12),  // Burnt Orange
        _ => (15, 23, 42),
    }
}

pub fn aci_to_hex(aci: u8) -> String {
    let (r, g, b) = aci_to_rgb(aci);
    format!("#{:02X}{:02X}{:02X}", r, g, b)
}

/// Standard CAD line types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineType {
    Continuous,
    Center,
    Dashed,
}

impl LineType {
    pub const fn dxf_name(self) -> &'static str {
        match self {
            Self::Continuous => "CONTINUOUS",
            Self::Center => "CENTER",
            Self::Dashed => "DASHED",
        }
    }

    pub fn from_dxf_name(s: &str) -> Self {
        let up = s.trim();
        if up.eq_ignore_ascii_case("CENTER")
            || up.eq_ignore_ascii_case("CENTER2")
            || up.eq_ignore_ascii_case("CENTERX2")
        {
            Self::Center
        } else if up.eq_ignore_ascii_case("DASHED")
            || up.eq_ignore_ascii_case("HIDDEN")
            || up.eq_ignore_ascii_case("DASHED2")
        {
            Self::Dashed
        } else {
            Self::Continuous
        }
    }
}

/// CAD Layer definition with AutoCAD ACI color, visibility, lock, and linetype.
#[derive(Debug, Clone, PartialEq)]
pub struct CadLayer {
    pub name: String,
    pub aci_color: u8,
    pub visible: bool,
    pub locked: bool,
    pub linetype: LineType,
    pub lineweight_mm: f64,
}

impl CadLayer {
    pub fn new(
        name: &str,
        aci_color: u8,
        linetype: LineType,
        lineweight_mm: f64,
    ) -> Self {
        Self {
            name: String::from(name),
            aci_color,
            visible: true,
            locked: false,
            linetype,
            lineweight_mm,
        }
    }
}

/// Core 2D CAD entity primitives.
#[derive(Debug, Clone, PartialEq)]
pub enum EntityKind {
    Line {
        p1: Pt,
        p2: Pt,
    },
    LwPolyline {
        points: Vec<Pt>,
        closed: bool,
    },
    Circle {
        center: Pt,
        radius: f64,
    },
    Arc {
        center: Pt,
        radius: f64,
        start_deg: f64,
        end_deg: f64,
    },
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Dimension {
        p1: Pt,
        p2: Pt,
        /// Signed perpendicular offset (mm) from segment `p1 -> p2` to dimension line.
        offset: f64,
        label_override: Option<String>,
    },
    Text {
        pos: Pt,
        height: f64,
        rotation_deg: f64,
        content: String,
    },
}

impl EntityKind {
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::Line { .. } => "LINE",
            Self::LwPolyline { .. } => "LWPOLYLINE",
            Self::Circle { .. } => "CIRCLE",
            Self::Arc { .. } => "ARC",
            Self::Rect { .. } => "RECT",
            Self::Dimension { .. } => "DIMENSION",
            Self::Text { .. } => "TEXT",
        }
    }
}

/// CAD Entity with stable ID, layer assignment, optional ACI override, and geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct CadEntity {
    pub id: u32,
    pub layer: String,
    pub aci_override: Option<u8>,
    pub kind: EntityKind,
}

impl CadEntity {
    pub fn new(id: u32, layer: &str, kind: EntityKind) -> Self {
        Self {
            id,
            layer: String::from(layer),
            aci_override: None,
            kind,
        }
    }
}

/// Resolved linear dimension geometry (witness lines, dimension line, arrowheads, label pos).
#[derive(Debug, Clone, PartialEq)]
pub struct DimGeom {
    pub ext1_a: Pt,
    pub ext1_b: Pt,
    pub ext2_a: Pt,
    pub ext2_b: Pt,
    pub dim_a: Pt,
    pub dim_b: Pt,
    pub text_pos: Pt,
    pub length_mm: f64,
    pub label: String,
    pub unit_dir: Pt,
    pub unit_normal: Pt,
}

/// Compute witness lines, dimension line, and label placement for a `Dimension`.
pub fn compute_dimension_geom(
    p1: Pt,
    p2: Pt,
    offset: f64,
    label_override: Option<&str>,
) -> DimGeom {
    let dx = p2.x - p1.x;
    let dy = p2.y - p1.y;
    let len = libm::sqrt(dx * dx + dy * dy);
    let (ux, uy) = if len > 1e-6 {
        (dx / len, dy / len)
    } else {
        (1.0, 0.0)
    };
    let nx = -uy;
    let ny = ux;
    let off = if libm::fabs(offset) < 1e-3 { 12.0 } else { offset };
    let sign = if off >= 0.0 { 1.0 } else { -1.0 };

    let dim_a = Pt::new(p1.x + nx * off, p1.y + ny * off);
    let dim_b = Pt::new(p2.x + nx * off, p2.y + ny * off);

    let gap = 1.8 * sign;
    let overshoot = 2.6 * sign;
    let ext1_a = Pt::new(p1.x + nx * gap, p1.y + ny * gap);
    let ext1_b = Pt::new(dim_a.x + nx * overshoot, dim_a.y + ny * overshoot);
    let ext2_a = Pt::new(p2.x + nx * gap, p2.y + ny * gap);
    let ext2_b = Pt::new(dim_b.x + nx * overshoot, dim_b.y + ny * overshoot);

    let mid = dim_a.midpoint(dim_b);
    // Vertical dimensions center the label on the dimension line (with a clean
    // blueprint knockout break in the UI renderer) so labels stay inside sheet borders.
    let text_pos = if libm::fabs(uy) > libm::fabs(ux) {
        mid
    } else {
        Pt::new(mid.x + nx * (3.0 * sign), mid.y + ny * (3.0 * sign))
    };
    let label = match label_override {
        Some(s) if !s.trim().is_empty() => String::from(s.trim()),
        _ => format!("{:.1} mm", len),
    };

    DimGeom {
        ext1_a,
        ext1_b,
        ext2_a,
        ext2_b,
        dim_a,
        dim_b,
        text_pos,
        length_mm: len,
        label,
        unit_dir: Pt::new(ux, uy),
        unit_normal: Pt::new(nx, ny),
    }
}

/// Normalize angle in degrees to `[0, 360)`.
#[inline]
pub fn norm_deg(deg: f64) -> f64 {
    let mut a = deg % 360.0;
    if a < 0.0 {
        a += 360.0;
    }
    a
}

/// Counter-clockwise sweep angle from `start_deg` to `end_deg` in `(0, 360]`.
#[inline]
pub fn arc_sweep_deg(start_deg: f64, end_deg: f64) -> f64 {
    let mut s = norm_deg(end_deg) - norm_deg(start_deg);
    if s <= 1e-6 {
        s += 360.0;
    }
    s
}

/// Sample an arc into `segments + 1` points from `start_deg` CCW to `end_deg`.
pub fn sample_arc_points(
    center: Pt,
    radius: f64,
    start_deg: f64,
    end_deg: f64,
    segments: usize,
) -> Vec<Pt> {
    let n = segments.max(4);
    let sweep = arc_sweep_deg(start_deg, end_deg);
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let ang = (start_deg + sweep * (i as f64 / n as f64)) * (PI / 180.0);
        pts.push(Pt::new(
            center.x + radius * libm::cos(ang),
            center.y + radius * libm::sin(ang),
        ));
    }
    pts
}

/// Sample a full circle into `segments` perimeter points.
pub fn sample_circle_points(center: Pt, radius: f64, segments: usize) -> Vec<Pt> {
    let n = segments.max(12);
    let mut pts = Vec::with_capacity(n);
    for i in 0..n {
        let ang = (2.0 * PI) * (i as f64 / n as f64);
        pts.push(Pt::new(
            center.x + radius * libm::cos(ang),
            center.y + radius * libm::sin(ang),
        ));
    }
    pts
}

/// Corners of a `Rect` in CCW order starting at `(x, y)`.
#[inline]
pub fn rect_corners(x: f64, y: f64, w: f64, h: f64) -> [Pt; 4] {
    [
        Pt::new(x, y),
        Pt::new(x + w, y),
        Pt::new(x + w, y + h),
        Pt::new(x, y + h),
    ]
}

// ============================================================================
// Precision Distance, Shoelace Area, ORTHO Lock & OSNAP Engine
// ============================================================================

/// Euclidean distance in millimeters between two points.
#[inline]
pub fn distance_mm(a: Pt, b: Pt) -> f64 {
    a.dist(b)
}

/// Total path length (perimeter if `closed`) in millimeters.
pub fn polyline_length_mm(pts: &[Pt], closed: bool) -> f64 {
    if pts.len() < 2 {
        return 0.0;
    }
    let mut total = 0.0;
    for w in pts.windows(2) {
        total += w[0].dist(w[1]);
    }
    if closed && pts.len() >= 3 {
        total += pts[pts.len() - 1].dist(pts[0]);
    }
    total
}

/// Exact simple polygon area in mm² using the Gauss Shoelace formula.
/// Returns `0.0` if fewer than 3 vertices.
pub fn polygon_area_shoelace(pts: &[Pt]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    let n = pts.len();
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        sum += a.x * b.y - b.x * a.y;
    }
    0.5 * libm::fabs(sum)
}

/// Geometric length / perimeter of a CAD entity in millimeters.
pub fn entity_length_mm(ent: &CadEntity) -> f64 {
    match &ent.kind {
        EntityKind::Line { p1, p2 } => p1.dist(*p2),
        EntityKind::LwPolyline { points, closed } => polyline_length_mm(points, *closed),
        EntityKind::Circle { radius, .. } => 2.0 * PI * libm::fabs(*radius),
        EntityKind::Arc { radius, start_deg, end_deg, .. } => {
            libm::fabs(*radius) * arc_sweep_deg(*start_deg, *end_deg) * (PI / 180.0)
        }
        EntityKind::Rect { w, h, .. } => 2.0 * (libm::fabs(*w) + libm::fabs(*h)),
        EntityKind::Dimension { p1, p2, .. } => p1.dist(*p2),
        EntityKind::Text { .. } => 0.0,
    }
}

/// Enclosed area in mm² for closed CAD entities (`Circle`, `Rect`, closed `LwPolyline`).
pub fn entity_area_mm2(ent: &CadEntity) -> Option<f64> {
    match &ent.kind {
        EntityKind::Circle { radius, .. } => Some(PI * radius * radius),
        EntityKind::Rect { w, h, .. } => Some(libm::fabs(w * h)),
        EntityKind::LwPolyline { points, closed } if *closed && points.len() >= 3 => {
            Some(polygon_area_shoelace(points))
        }
        _ => None,
    }
}

/// Apply 90-degree ORTHO constraint relative to `anchor` (locks to X or Y axis).
#[inline]
pub fn apply_ortho(anchor: Pt, target: Pt) -> Pt {
    let dx = libm::fabs(target.x - anchor.x);
    let dy = libm::fabs(target.y - anchor.y);
    if dx >= dy {
        Pt::new(target.x, anchor.y)
    } else {
        Pt::new(anchor.x, target.y)
    }
}

/// Object Snap (OSNAP) type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsnapKind {
    Endpoint,
    Midpoint,
    Center,
    Grid,
}

impl OsnapKind {
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Endpoint => "END",
            Self::Midpoint => "MID",
            Self::Center => "CEN",
            Self::Grid => "GRID",
        }
    }
}

/// Configuration for OSNAP and Grid snapping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OsnapConfig {
    pub enabled: bool,
    pub endpoint: bool,
    pub midpoint: bool,
    pub center: bool,
    pub grid_snap: bool,
    pub grid_step_mm: f64,
}

impl Default for OsnapConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            endpoint: true,
            midpoint: true,
            center: true,
            grid_snap: true,
            grid_step_mm: 10.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapHit {
    pub point: Pt,
    pub kind: OsnapKind,
}

/// Resolve layer visibility by name.
pub fn is_layer_visible(layers: &[CadLayer], name: &str) -> bool {
    layers
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(name))
        .map(|l| l.visible)
        .unwrap_or(true)
}

/// Resolve layer lock flag by name.
pub fn is_layer_locked(layers: &[CadLayer], name: &str) -> bool {
    layers
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(name))
        .map(|l| l.locked)
        .unwrap_or(false)
}

/// Resolve effective ACI color for an entity (entity override or layer color).
pub fn resolve_entity_aci(ent: &CadEntity, layers: &[CadLayer]) -> u8 {
    if let Some(c) = ent.aci_override {
        return c;
    }
    layers
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(&ent.layer))
        .map(|l| l.aci_color)
        .unwrap_or(7)
}

/// Resolve effective linetype for an entity's layer.
pub fn resolve_entity_linetype(ent: &CadEntity, layers: &[CadLayer]) -> LineType {
    layers
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(&ent.layer))
        .map(|l| l.linetype)
        .unwrap_or(LineType::Continuous)
}

/// Resolve effective lineweight (mm) for an entity's layer.
pub fn resolve_entity_lineweight(ent: &CadEntity, layers: &[CadLayer]) -> f64 {
    layers
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(&ent.layer))
        .map(|l| l.lineweight_mm)
        .unwrap_or(0.25)
}

/// Find best OSNAP point (Endpoint, Midpoint, Center) within `tolerance_mm`, falling back to Grid.
pub fn find_osnap(
    raw: Pt,
    tolerance_mm: f64,
    entities: &[CadEntity],
    layers: &[CadLayer],
    cfg: OsnapConfig,
) -> Option<SnapHit> {
    let mut best: Option<(f64, SnapHit)> = None;
    let tol_sq = tolerance_mm * tolerance_mm;

    let mut consider = |p: Pt, kind: OsnapKind| {
        let d2 = raw.dist_sq(p);
        if d2 <= tol_sq {
            let replace = match best {
                None => true,
                Some((bd2, _)) => d2 < bd2,
            };
            if replace {
                best = Some((d2, SnapHit { point: p, kind }));
            }
        }
    };

    if cfg.enabled {
        for ent in entities {
            if !is_layer_visible(layers, &ent.layer) {
                continue;
            }
            match &ent.kind {
                EntityKind::Line { p1, p2 } => {
                    if cfg.endpoint {
                        consider(*p1, OsnapKind::Endpoint);
                        consider(*p2, OsnapKind::Endpoint);
                    }
                    if cfg.midpoint {
                        consider(p1.midpoint(*p2), OsnapKind::Midpoint);
                    }
                }
                EntityKind::LwPolyline { points, closed } => {
                    if cfg.endpoint {
                        for &p in points {
                            consider(p, OsnapKind::Endpoint);
                        }
                    }
                    if cfg.midpoint && points.len() >= 2 {
                        for w in points.windows(2) {
                            consider(w[0].midpoint(w[1]), OsnapKind::Midpoint);
                        }
                        if *closed && points.len() >= 3 {
                            consider(
                                points[points.len() - 1].midpoint(points[0]),
                                OsnapKind::Midpoint,
                            );
                        }
                    }
                    if cfg.center && *closed && points.len() >= 3 {
                        let mut sx = 0.0;
                        let mut sy = 0.0;
                        for &p in points {
                            sx += p.x;
                            sy += p.y;
                        }
                        let inv = 1.0 / (points.len() as f64);
                        consider(Pt::new(sx * inv, sy * inv), OsnapKind::Center);
                    }
                }
                EntityKind::Circle { center, radius } => {
                    if cfg.center {
                        consider(*center, OsnapKind::Center);
                    }
                    if cfg.endpoint {
                        // Quadrant points of circle
                        consider(Pt::new(center.x + *radius, center.y), OsnapKind::Endpoint);
                        consider(Pt::new(center.x - *radius, center.y), OsnapKind::Endpoint);
                        consider(Pt::new(center.x, center.y + *radius), OsnapKind::Endpoint);
                        consider(Pt::new(center.x, center.y - *radius), OsnapKind::Endpoint);
                    }
                }
                EntityKind::Arc { center, radius, start_deg, end_deg } => {
                    if cfg.center {
                        consider(*center, OsnapKind::Center);
                    }
                    let a0 = start_deg * (PI / 180.0);
                    let a1 = end_deg * (PI / 180.0);
                    if cfg.endpoint {
                        consider(
                            Pt::new(center.x + radius * libm::cos(a0), center.y + radius * libm::sin(a0)),
                            OsnapKind::Endpoint,
                        );
                        consider(
                            Pt::new(center.x + radius * libm::cos(a1), center.y + radius * libm::sin(a1)),
                            OsnapKind::Endpoint,
                        );
                    }
                    if cfg.midpoint {
                        let am = (start_deg + 0.5 * arc_sweep_deg(*start_deg, *end_deg)) * (PI / 180.0);
                        consider(
                            Pt::new(center.x + radius * libm::cos(am), center.y + radius * libm::sin(am)),
                            OsnapKind::Midpoint,
                        );
                    }
                }
                EntityKind::Rect { x, y, w, h } => {
                    let cs = rect_corners(*x, *y, *w, *h);
                    if cfg.endpoint {
                        for c in cs {
                            consider(c, OsnapKind::Endpoint);
                        }
                    }
                    if cfg.midpoint {
                        for i in 0..4 {
                            consider(cs[i].midpoint(cs[(i + 1) % 4]), OsnapKind::Midpoint);
                        }
                    }
                    if cfg.center {
                        consider(Pt::new(x + w * 0.5, y + h * 0.5), OsnapKind::Center);
                    }
                }
                EntityKind::Dimension { p1, p2, .. } => {
                    if cfg.endpoint {
                        consider(*p1, OsnapKind::Endpoint);
                        consider(*p2, OsnapKind::Endpoint);
                    }
                }
                EntityKind::Text { pos, .. } => {
                    if cfg.endpoint {
                        consider(*pos, OsnapKind::Endpoint);
                    }
                }
            }
        }
    }

    if let Some((_, hit)) = best {
        return Some(hit);
    }

    if cfg.grid_snap && cfg.grid_step_mm > 1e-6 {
        let step = cfg.grid_step_mm;
        let gx = libm::round(raw.x / step) * step;
        let gy = libm::round(raw.y / step) * step;
        return Some(SnapHit {
            point: Pt::new(gx, gy),
            kind: OsnapKind::Grid,
        });
    }

    None
}

// ============================================================================
// Bounding Box, Hit-Testing & Translation
// ============================================================================

/// Compute exact world bounding box for any CAD entity.
pub fn entity_bbox(ent: &CadEntity) -> BBox {
    let mut bb = BBox::EMPTY;
    match &ent.kind {
        EntityKind::Line { p1, p2 } => {
            bb.include(*p1);
            bb.include(*p2);
        }
        EntityKind::LwPolyline { points, .. } => {
            for &p in points {
                bb.include(p);
            }
        }
        EntityKind::Circle { center, radius } => {
            let r = libm::fabs(*radius);
            bb.include(Pt::new(center.x - r, center.y - r));
            bb.include(Pt::new(center.x + r, center.y + r));
        }
        EntityKind::Arc { center, radius, start_deg, end_deg } => {
            for p in sample_arc_points(*center, *radius, *start_deg, *end_deg, 24) {
                bb.include(p);
            }
        }
        EntityKind::Rect { x, y, w, h } => {
            for c in rect_corners(*x, *y, *w, *h) {
                bb.include(c);
            }
        }
        EntityKind::Dimension { p1, p2, offset, label_override } => {
            let dg = compute_dimension_geom(*p1, *p2, *offset, label_override.as_deref());
            bb.include(*p1);
            bb.include(*p2);
            bb.include(dg.ext1_b);
            bb.include(dg.ext2_b);
            bb.include(dg.text_pos);
        }
        EntityKind::Text { pos, height, content, .. } => {
            let est_w = (content.chars().count().max(1) as f64) * (*height * 0.65);
            bb.include(*pos);
            bb.include(Pt::new(pos.x + est_w, pos.y + *height));
        }
    }
    bb
}

/// Squared distance from point `p` to line segment `a -> b`.
pub fn point_to_segment_dist_sq(p: Pt, a: Pt, b: Pt) -> f64 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len2 = abx * abx + aby * aby;
    if len2 <= 1e-12 {
        return p.dist_sq(a);
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len2).clamp(0.0, 1.0);
    let q = Pt::new(a.x + abx * t, a.y + aby * t);
    p.dist_sq(q)
}

/// Compute shortest distance (mm) from `pt` to an entity's boundary/stroke.
pub fn distance_to_entity(pt: Pt, ent: &CadEntity) -> f64 {
    match &ent.kind {
        EntityKind::Line { p1, p2 } => libm::sqrt(point_to_segment_dist_sq(pt, *p1, *p2)),
        EntityKind::LwPolyline { points, closed } => {
            if points.is_empty() {
                return f64::INFINITY;
            }
            if points.len() == 1 {
                return pt.dist(points[0]);
            }
            let mut best = f64::INFINITY;
            for w in points.windows(2) {
                let d2 = point_to_segment_dist_sq(pt, w[0], w[1]);
                if d2 < best { best = d2; }
            }
            if *closed && points.len() >= 3 {
                let d2 = point_to_segment_dist_sq(pt, points[points.len() - 1], points[0]);
                if d2 < best { best = d2; }
            }
            libm::sqrt(best)
        }
        EntityKind::Circle { center, radius } => libm::fabs(pt.dist(*center) - libm::fabs(*radius)),
        EntityKind::Arc { center, radius, start_deg, end_deg } => {
            let pts = sample_arc_points(*center, *radius, *start_deg, *end_deg, 24);
            let mut best = f64::INFINITY;
            for w in pts.windows(2) {
                let d2 = point_to_segment_dist_sq(pt, w[0], w[1]);
                if d2 < best { best = d2; }
            }
            libm::sqrt(best)
        }
        EntityKind::Rect { x, y, w, h } => {
            let cs = rect_corners(*x, *y, *w, *h);
            let mut best = f64::INFINITY;
            for i in 0..4 {
                let d2 = point_to_segment_dist_sq(pt, cs[i], cs[(i + 1) % 4]);
                if d2 < best { best = d2; }
            }
            libm::sqrt(best)
        }
        EntityKind::Dimension { p1, p2, offset, label_override } => {
            let dg = compute_dimension_geom(*p1, *p2, *offset, label_override.as_deref());
            let d1 = point_to_segment_dist_sq(pt, dg.dim_a, dg.dim_b);
            let d2 = point_to_segment_dist_sq(pt, dg.ext1_a, dg.ext1_b);
            let d3 = point_to_segment_dist_sq(pt, dg.ext2_a, dg.ext2_b);
            libm::sqrt(d1.min(d2).min(d3))
        }
        EntityKind::Text { .. } => {
            let bb = entity_bbox(ent);
            let cx = pt.x.clamp(bb.min_x, bb.max_x);
            let cy = pt.y.clamp(bb.min_y, bb.max_y);
            pt.dist(Pt::new(cx, cy))
        }
    }
}

/// Find closest visible entity within `tol_mm` of world point `pt`.
pub fn hit_test_entity(
    pt: Pt,
    tol_mm: f64,
    entities: &[CadEntity],
    layers: &[CadLayer],
) -> Option<u32> {
    let mut best: Option<(f64, u32)> = None;
    for ent in entities.iter().rev() {
        if !is_layer_visible(layers, &ent.layer) {
            continue;
        }
        let d = distance_to_entity(pt, ent);
        if d <= tol_mm {
            match best {
                None => best = Some((d, ent.id)),
                Some((bd, _)) if d < bd => best = Some((d, ent.id)),
                _ => {}
            }
        }
    }
    best.map(|(_, id)| id)
}

/// Translate an entity by `(dx, dy)` millimeters.
pub fn translate_entity(ent: &mut CadEntity, dx: f64, dy: f64) {
    match &mut ent.kind {
        EntityKind::Line { p1, p2 } => {
            p1.x += dx; p1.y += dy;
            p2.x += dx; p2.y += dy;
        }
        EntityKind::LwPolyline { points, .. } => {
            for p in points.iter_mut() {
                p.x += dx; p.y += dy;
            }
        }
        EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. } => {
            center.x += dx; center.y += dy;
        }
        EntityKind::Rect { x, y, .. } => {
            *x += dx; *y += dy;
        }
        EntityKind::Dimension { p1, p2, .. } => {
            p1.x += dx; p1.y += dy;
            p2.x += dx; p2.y += dy;
        }
        EntityKind::Text { pos, .. } => {
            pos.x += dx; pos.y += dy;
        }
    }
}
