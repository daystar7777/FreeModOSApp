//! VectorStudio Pro — Core 2D vector geometry, Bezier curve flattening, affine transforms,
//! color parsing/formatting, and hit-testing (100% original MIT-licensed, heap-safe `no_std + alloc`).

use alloc::{format, string::String, vec, vec::Vec};
use core::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

impl Pt {
    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn dist_sq(self, other: Pt) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }

    #[inline]
    pub fn dist(self, other: Pt) -> f32 {
        libm::sqrtf(self.dist_sq(other))
    }

    #[inline]
    pub fn lerp(self, other: Pt, t: f32) -> Pt {
        Pt::new(self.x + (other.x - self.x) * t, self.y + (other.y - self.y) * t)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BBox {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl BBox {
    pub const fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self { min_x, min_y, max_x, max_y }
    }

    #[inline]
    pub fn width(self) -> f32 {
        (self.max_x - self.min_x).max(0.0)
    }

    #[inline]
    pub fn height(self) -> f32 {
        (self.max_y - self.min_y).max(0.0)
    }

    #[inline]
    pub fn center(self) -> Pt {
        Pt::new((self.min_x + self.max_x) * 0.5, (self.min_y + self.max_y) * 0.5)
    }

    #[inline]
    pub fn contains(self, p: Pt, pad: f32) -> bool {
        p.x >= self.min_x - pad
            && p.x <= self.max_x + pad
            && p.y >= self.min_y - pad
            && p.y <= self.max_y + pad
    }

    pub fn from_points(pts: &[Pt]) -> Option<Self> {
        let first = *pts.first()?;
        let mut b = Self::new(first.x, first.y, first.x, first.y);
        for &p in &pts[1..] {
            if p.x < b.min_x { b.min_x = p.x; }
            if p.y < b.min_y { b.min_y = p.y; }
            if p.x > b.max_x { b.max_x = p.x; }
            if p.y > b.max_y { b.max_y = p.y; }
        }
        Some(b)
    }
}

/// 2D affine matrix `[a c e; b d f; 0 0 1]` matching SVG `matrix(a,b,c,d,e,f)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine2D {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Affine2D {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub const fn translate(tx: f32, ty: f32) -> Self {
        Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: tx, f: ty }
    }

    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self { a: sx, b: 0.0, c: 0.0, d: sy, e: 0.0, f: 0.0 }
    }

    pub fn rotate_deg(deg: f32) -> Self {
        let rad = deg * (PI / 180.0);
        let cos = libm::cosf(rad);
        let sin = libm::sinf(rad);
        Self { a: cos, b: sin, c: -sin, d: cos, e: 0.0, f: 0.0 }
    }

    pub fn rotate_around(deg: f32, cx: f32, cy: f32) -> Self {
        Self::translate(cx, cy)
            .mul(Self::rotate_deg(deg))
            .mul(Self::translate(-cx, -cy))
    }

    #[inline]
    pub fn mul(self, rhs: Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            e: self.a * rhs.e + self.c * rhs.f + self.e,
            f: self.b * rhs.e + self.d * rhs.f + self.f,
        }
    }

    #[inline]
    pub fn apply(self, p: Pt) -> Pt {
        Pt::new(self.a * p.x + self.c * p.y + self.e, self.b * p.x + self.d * p.y + self.f)
    }

    #[inline]
    pub fn is_identity(self) -> bool {
        libm::fabsf(self.a - 1.0) < 1e-4
            && libm::fabsf(self.b) < 1e-4
            && libm::fabsf(self.c) < 1e-4
            && libm::fabsf(self.d - 1.0) < 1e-4
            && libm::fabsf(self.e) < 1e-4
            && libm::fabsf(self.f) < 1e-4
    }

    pub fn approx_scale(self) -> f32 {
        let sx = libm::sqrtf(self.a * self.a + self.b * self.b);
        let sy = libm::sqrtf(self.c * self.c + self.d * self.d);
        (sx + sy) * 0.5
    }

    pub fn approx_rotation_deg(self) -> f32 {
        libm::atan2f(self.b, self.a) * (180.0 / PI)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl ColorRgba {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn from_hex(hex: u32) -> Self {
        Self::rgb(((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8)
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let u = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| -> u8 {
            let v = (a as f32) + ((b as f32) - (a as f32)) * u;
            libm::roundf(v).clamp(0.0, 255.0) as u8
        };
        Self {
            r: mix(self.r, other.r),
            g: mix(self.g, other.g),
            b: mix(self.b, other.b),
            a: mix(self.a, other.a),
        }
    }

    #[inline]
    pub const fn to_gui_color(self) -> gui_core::Color {
        gui_core::Color::rgba(self.r, self.g, self.b, self.a)
    }

    #[inline]
    pub const fn to_pdf_color(self) -> studio_io::PdfColor {
        studio_io::PdfColor::rgb(self.r, self.g, self.b)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearGradient {
    pub start: ColorRgba,
    pub end: ColorRgba,
    pub angle_deg: f32,
}

impl LinearGradient {
    pub const fn new(start: ColorRgba, end: ColorRgba, angle_deg: f32) -> Self {
        Self { start, end, angle_deg }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FillStyle {
    None,
    Solid(ColorRgba),
    LinearGradient(LinearGradient),
}

impl FillStyle {
    pub fn primary_color(self) -> Option<ColorRgba> {
        match self {
            FillStyle::None => None,
            FillStyle::Solid(c) => Some(c),
            FillStyle::LinearGradient(g) => Some(g.start),
        }
    }
}

/// Illustrator-style Bezier anchor with relative incoming & outgoing tangent handles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BezierAnchor {
    pub x: f32,
    pub y: f32,
    pub in_dx: f32,
    pub in_dy: f32,
    pub out_dx: f32,
    pub out_dy: f32,
}

impl BezierAnchor {
    pub const fn corner(x: f32, y: f32) -> Self {
        Self { x, y, in_dx: 0.0, in_dy: 0.0, out_dx: 0.0, out_dy: 0.0 }
    }

    pub const fn with_handles(
        x: f32,
        y: f32,
        in_dx: f32,
        in_dy: f32,
        out_dx: f32,
        out_dy: f32,
    ) -> Self {
        Self { x, y, in_dx, in_dy, out_dx, out_dy }
    }

    #[inline]
    pub const fn pt(self) -> Pt {
        Pt::new(self.x, self.y)
    }

    #[inline]
    pub fn in_pt(self) -> Pt {
        Pt::new(self.x + self.in_dx, self.y + self.in_dy)
    }

    #[inline]
    pub fn out_pt(self) -> Pt {
        Pt::new(self.x + self.out_dx, self.y + self.out_dy)
    }

    #[inline]
    pub fn has_in_handle(self) -> bool {
        libm::fabsf(self.in_dx) > 0.05 || libm::fabsf(self.in_dy) > 0.05
    }

    #[inline]
    pub fn has_out_handle(self) -> bool {
        libm::fabsf(self.out_dx) > 0.05 || libm::fabsf(self.out_dy) > 0.05
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rx: f32,
    },
    Ellipse {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
    },
    Polygon {
        cx: f32,
        cy: f32,
        r: f32,
        sides: u8,
        /// `1.0` for regular polygon, `< 1.0` (e.g. `0.45`) for multi-point star.
        inner_ratio: f32,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        arrow_end: bool,
    },
    BezierPath {
        anchors: Vec<BezierAnchor>,
        closed: bool,
    },
    Text {
        x: f32,
        y: f32,
        font_size: f32,
        content: String,
    },
}

impl ShapeKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            ShapeKind::Rect { rx, .. } if *rx > 0.5 => "RoundRect",
            ShapeKind::Rect { .. } => "Rect",
            ShapeKind::Ellipse { .. } => "Ellipse",
            ShapeKind::Polygon { inner_ratio, .. } if *inner_ratio < 0.95 => "Star",
            ShapeKind::Polygon { .. } => "Polygon",
            ShapeKind::Line { arrow_end: true, .. } => "Arrow",
            ShapeKind::Line { .. } => "Line",
            ShapeKind::BezierPath { .. } => "Bezier",
            ShapeKind::Text { .. } => "Text",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapeStyle {
    pub fill: FillStyle,
    pub stroke: Option<ColorRgba>,
    pub stroke_width: f32,
    pub opacity: u8,
    pub rotation_deg: f32,
}

impl Default for ShapeStyle {
    fn default() -> Self {
        Self {
            fill: FillStyle::Solid(ColorRgba::from_hex(0x2563EB)),
            stroke: Some(ColorRgba::from_hex(0x0F172A)),
            stroke_width: 2.0,
            opacity: 100,
            rotation_deg: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub id: u32,
    pub name: String,
    pub kind: ShapeKind,
    pub style: ShapeStyle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorLayer {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: u8,
    pub shapes: Vec<Shape>,
}

impl VectorLayer {
    pub fn new(id: u32, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            visible: true,
            locked: false,
            opacity: 100,
            shapes: Vec::new(),
        }
    }
}

// ============================================================================
// Iterative Heap-Safe Bezier Flattening & Geometry Generation
// ============================================================================

/// Iteratively flatten a cubic Bezier segment `(p0, p1, p2, p3)` onto `out` (excluding `p0`,
/// including `p3`) using an explicit heap stack — zero recursion, 64 KiB stack safe!
pub fn flatten_cubic_into(p0: Pt, p1: Pt, p2: Pt, p3: Pt, tolerance: f32, out: &mut Vec<Pt>) {
    let tol_sq = (tolerance.max(0.15)) * (tolerance.max(0.15));
    let mut stack: Vec<(Pt, Pt, Pt, Pt, u8)> = Vec::with_capacity(32);
    stack.push((p0, p1, p2, p3, 0));

    while let Some((a, b, c, d, depth)) = stack.pop() {
        // Measure deviation of control points b and c from chord a->d
        let dx = d.x - a.x;
        let dy = d.y - a.y;
        let len_sq = dx * dx + dy * dy;
        let flat = if len_sq < 1e-6 {
            a.dist_sq(b) <= tol_sq && a.dist_sq(c) <= tol_sq
        } else {
            let d1 = (b.x - a.x) * dy - (b.y - a.y) * dx;
            let d2 = (c.x - a.x) * dy - (c.y - a.y) * dx;
            (d1 * d1) / len_sq <= tol_sq && (d2 * d2) / len_sq <= tol_sq
        };

        if flat || depth >= 6 {
            out.push(d);
        } else {
            // De Casteljau midpoint subdivision
            let ab = a.lerp(b, 0.5);
            let bc = b.lerp(c, 0.5);
            let cd = c.lerp(d, 0.5);
            let abc = ab.lerp(bc, 0.5);
            let bcd = bc.lerp(cd, 0.5);
            let mid = abc.lerp(bcd, 0.5);
            // Push right half first so left half pops first (in-order output)
            stack.push((mid, bcd, cd, d, depth + 1));
            stack.push((a, ab, abc, mid, depth + 1));
        }
    }
}

/// Convert quadratic Bezier `(p0, q, p2)` to exact equivalent cubic control points `(c1, c2)`.
#[inline]
pub fn quad_to_cubic(p0: Pt, q: Pt, p2: Pt) -> (Pt, Pt) {
    let c1 = Pt::new(p0.x + (2.0 / 3.0) * (q.x - p0.x), p0.y + (2.0 / 3.0) * (q.y - p0.y));
    let c2 = Pt::new(p2.x + (2.0 / 3.0) * (q.x - p2.x), p2.y + (2.0 / 3.0) * (q.y - p2.y));
    (c1, c2)
}

/// Generate rounded-rectangle perimeter polygon (unrotated).
pub fn rounded_rect_points(x: f32, y: f32, w: f32, h: f32, rx: f32) -> Vec<Pt> {
    let r = rx.max(0.0).min(w * 0.5).min(h * 0.5);
    if r < 0.5 {
        return vec![
            Pt::new(x, y),
            Pt::new(x + w, y),
            Pt::new(x + w, y + h),
            Pt::new(x, y + h),
        ];
    }
    let segs = 6usize;
    let mut pts = Vec::with_capacity((segs + 1) * 4);
    let corners = [
        (x + w - r, y + r, -PI * 0.5, 0.0),
        (x + w - r, y + h - r, 0.0, PI * 0.5),
        (x + r, y + h - r, PI * 0.5, PI),
        (x + r, y + r, PI, PI * 1.5),
    ];
    for (cx, cy, a0, a1) in corners {
        for i in 0..=segs {
            let t = (i as f32) / (segs as f32);
            let ang = a0 + (a1 - a0) * t;
            pts.push(Pt::new(cx + libm::cosf(ang) * r, cy + libm::sinf(ang) * r));
        }
    }
    pts
}

/// Generate smooth ellipse perimeter polygon (unrotated).
pub fn ellipse_points(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Pt> {
    let rx = libm::fabsf(rx).max(0.5);
    let ry = libm::fabsf(ry).max(0.5);
    let segs = ((rx + ry) * 0.5).clamp(24.0, 64.0) as usize;
    let mut pts = Vec::with_capacity(segs);
    for i in 0..segs {
        let ang = (i as f32) * (2.0 * PI / (segs as f32));
        pts.push(Pt::new(cx + libm::cosf(ang) * rx, cy + libm::sinf(ang) * ry));
    }
    pts
}

/// Generate regular polygon or star vertices (unrotated).
pub fn polygon_points(cx: f32, cy: f32, r: f32, sides: u8, inner_ratio: f32) -> Vec<Pt> {
    let n = (sides.max(3)) as usize;
    let is_star = inner_ratio < 0.98;
    let count = if is_star { n * 2 } else { n };
    let mut pts = Vec::with_capacity(count);
    let start_ang = -PI * 0.5;
    for i in 0..count {
        let rad = if is_star && (i & 1) == 1 {
            r * inner_ratio.clamp(0.15, 0.95)
        } else {
            r
        };
        let ang = start_ang + (i as f32) * (2.0 * PI / (count as f32));
        pts.push(Pt::new(cx + libm::cosf(ang) * rad, cy + libm::sinf(ang) * rad));
    }
    pts
}

/// Flatten a `BezierPath` into polyline vertices (unrotated).
pub fn flatten_bezier_anchors(anchors: &[BezierAnchor], closed: bool, tolerance: f32) -> Vec<Pt> {
    if anchors.is_empty() {
        return Vec::new();
    }
    let mut pts = Vec::with_capacity(anchors.len() * 10);
    pts.push(anchors[0].pt());
    if anchors.len() == 1 {
        return pts;
    }
    let seg_count = if closed { anchors.len() } else { anchors.len() - 1 };
    for i in 0..seg_count {
        let a = anchors[i];
        let b = anchors[(i + 1) % anchors.len()];
        if !a.has_out_handle() && !b.has_in_handle() {
            pts.push(b.pt());
        } else {
            flatten_cubic_into(a.pt(), a.out_pt(), b.in_pt(), b.pt(), tolerance, &mut pts);
        }
    }
    pts
}

/// Compute arrowhead triangle at `(x2, y2)` pointing from `(x1, y1)`.
pub fn arrowhead_triangle(x1: f32, y1: f32, x2: f32, y2: f32, stroke_width: f32) -> [Pt; 3] {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len = libm::sqrtf(dx * dx + dy * dy).max(1e-4);
    let ux = dx / len;
    let uy = dy / len;
    let size = (stroke_width * 3.8).clamp(10.0, 26.0);
    let half_w = size * 0.48;
    let bx = x2 - ux * size;
    let by = y2 - uy * size;
    [
        Pt::new(x2, y2),
        Pt::new(bx - uy * half_w, by + ux * half_w),
        Pt::new(bx + uy * half_w, by - ux * half_w),
    ]
}

/// Compute unrotated local bounding box of a shape.
pub fn shape_unrotated_bbox(shape: &Shape) -> BBox {
    match &shape.kind {
        ShapeKind::Rect { x, y, w, h, .. } => BBox::new(*x, *y, *x + *w, *y + *h),
        ShapeKind::Ellipse { cx, cy, rx, ry } => {
            let rx = libm::fabsf(*rx);
            let ry = libm::fabsf(*ry);
            BBox::new(cx - rx, cy - ry, cx + rx, cy + ry)
        }
        ShapeKind::Polygon { cx, cy, r, sides, inner_ratio } => {
            let pts = polygon_points(*cx, *cy, *r, *sides, *inner_ratio);
            BBox::from_points(&pts).unwrap_or(BBox::new(cx - r, cy - r, cx + r, cy + r))
        }
        ShapeKind::Line { x1, y1, x2, y2, .. } => {
            BBox::new(x1.min(*x2), y1.min(*y2), x1.max(*x2), y1.max(*y2))
        }
        ShapeKind::BezierPath { anchors, closed } => {
            let pts = flatten_bezier_anchors(anchors, *closed, 1.0);
            BBox::from_points(&pts).unwrap_or(BBox::new(0.0, 0.0, 1.0, 1.0))
        }
        ShapeKind::Text { x, y, font_size, content } => {
            let fs = font_size.max(8.0);
            let mut width = 0.0f32;
            for ch in content.chars() {
                // Approximate wide CJK/Hangul vs Latin glyph widths
                if (ch as u32) >= 0x1100 {
                    width += fs * 0.92;
                } else {
                    width += fs * 0.58;
                }
            }
            let w = width.max(fs * 0.8);
            // SVG text y is baseline; box sits above baseline
            BBox::new(*x, *y - fs * 0.85, *x + w, *y + fs * 0.25)
        }
    }
}

/// Build shape rotation affine around its unrotated center.
pub fn shape_rotation_affine(shape: &Shape) -> Affine2D {
    if libm::fabsf(shape.style.rotation_deg) < 0.05 {
        return Affine2D::IDENTITY;
    }
    let c = shape_unrotated_bbox(shape).center();
    Affine2D::rotate_around(shape.style.rotation_deg, c.x, c.y)
}

/// Produce flattened outline vertices in artboard coordinates (with `rotation_deg` applied).
/// Returns `(points, is_closed)`.
pub fn shape_polyline(shape: &Shape, tolerance: f32) -> (Vec<Pt>, bool) {
    let (mut pts, closed) = match &shape.kind {
        ShapeKind::Rect { x, y, w, h, rx } => (rounded_rect_points(*x, *y, *w, *h, *rx), true),
        ShapeKind::Ellipse { cx, cy, rx, ry } => (ellipse_points(*cx, *cy, *rx, *ry), true),
        ShapeKind::Polygon { cx, cy, r, sides, inner_ratio } => {
            (polygon_points(*cx, *cy, *r, *sides, *inner_ratio), true)
        }
        ShapeKind::Line { x1, y1, x2, y2, .. } => (vec![Pt::new(*x1, *y1), Pt::new(*x2, *y2)], false),
        ShapeKind::BezierPath { anchors, closed } => {
            (flatten_bezier_anchors(anchors, *closed, tolerance), *closed)
        }
        ShapeKind::Text { .. } => {
            let b = shape_unrotated_bbox(shape);
            (
                vec![
                    Pt::new(b.min_x, b.min_y),
                    Pt::new(b.max_x, b.min_y),
                    Pt::new(b.max_x, b.max_y),
                    Pt::new(b.min_x, b.max_y),
                ],
                true,
            )
        }
    };
    let xf = shape_rotation_affine(shape);
    if !xf.is_identity() {
        for p in &mut pts {
            *p = xf.apply(*p);
        }
    }
    (pts, closed)
}

/// World-space bounding box of a shape (including rotation).
pub fn shape_bbox(shape: &Shape) -> BBox {
    let (pts, _) = shape_polyline(shape, 1.2);
    BBox::from_points(&pts).unwrap_or_else(|| shape_unrotated_bbox(shape))
}

/// Translate a shape by `(dx, dy)` in artboard space.
pub fn translate_shape(shape: &mut Shape, dx: f32, dy: f32) {
    match &mut shape.kind {
        ShapeKind::Rect { x, y, .. } => {
            *x += dx;
            *y += dy;
        }
        ShapeKind::Ellipse { cx, cy, .. } => {
            *cx += dx;
            *cy += dy;
        }
        ShapeKind::Polygon { cx, cy, .. } => {
            *cx += dx;
            *cy += dy;
        }
        ShapeKind::Line { x1, y1, x2, y2, .. } => {
            *x1 += dx;
            *y1 += dy;
            *x2 += dx;
            *y2 += dy;
        }
        ShapeKind::BezierPath { anchors, .. } => {
            for a in anchors {
                a.x += dx;
                a.y += dy;
            }
        }
        ShapeKind::Text { x, y, .. } => {
            *x += dx;
            *y += dy;
        }
    }
}

/// Uniformly scale a shape around its center by `factor`.
pub fn scale_shape(shape: &mut Shape, factor: f32) {
    let f = factor.clamp(0.25, 4.0);
    let center = shape_unrotated_bbox(shape).center();
    match &mut shape.kind {
        ShapeKind::Rect { x, y, w, h, rx } => {
            let nw = (*w * f).clamp(8.0, 2000.0);
            let nh = (*h * f).clamp(8.0, 2000.0);
            *x = center.x - nw * 0.5;
            *y = center.y - nh * 0.5;
            *w = nw;
            *h = nh;
            *rx = (*rx * f).min(nw * 0.5).min(nh * 0.5);
        }
        ShapeKind::Ellipse { rx, ry, .. } => {
            *rx = (*rx * f).clamp(4.0, 1000.0);
            *ry = (*ry * f).clamp(4.0, 1000.0);
        }
        ShapeKind::Polygon { r, .. } => {
            *r = (*r * f).clamp(6.0, 1000.0);
        }
        ShapeKind::Line { x1, y1, x2, y2, .. } => {
            *x1 = center.x + (*x1 - center.x) * f;
            *y1 = center.y + (*y1 - center.y) * f;
            *x2 = center.x + (*x2 - center.x) * f;
            *y2 = center.y + (*y2 - center.y) * f;
        }
        ShapeKind::BezierPath { anchors, .. } => {
            for a in anchors {
                a.x = center.x + (a.x - center.x) * f;
                a.y = center.y + (a.y - center.y) * f;
                a.in_dx *= f;
                a.in_dy *= f;
                a.out_dx *= f;
                a.out_dy *= f;
            }
        }
        ShapeKind::Text { font_size, .. } => {
            *font_size = (*font_size * f).clamp(10.0, 96.0);
        }
    }
}

/// Apply an arbitrary `Affine2D` transform permanently into a shape's geometry (used on SVG import).
pub fn apply_affine_to_shape(shape: &mut Shape, xf: Affine2D) {
    if xf.is_identity() {
        return;
    }
    let scale = xf.approx_scale().max(0.01);
    let rot = xf.approx_rotation_deg();
    let is_axis_aligned = libm::fabsf(xf.b) < 1e-3 && libm::fabsf(xf.c) < 1e-3;
    match &mut shape.kind {
        ShapeKind::Rect { x, y, w, h, rx } => {
            if is_axis_aligned {
                let p0 = xf.apply(Pt::new(*x, *y));
                let p1 = xf.apply(Pt::new(*x + *w, *y + *h));
                *x = p0.x.min(p1.x);
                *y = p0.y.min(p1.y);
                *w = libm::fabsf(p1.x - p0.x);
                *h = libm::fabsf(p1.y - p0.y);
                *rx *= scale;
            } else {
                let c = xf.apply(Pt::new(*x + *w * 0.5, *y + *h * 0.5));
                let sx = libm::sqrtf(xf.a * xf.a + xf.b * xf.b);
                let sy = libm::sqrtf(xf.c * xf.c + xf.d * xf.d);
                *w *= sx;
                *h *= sy;
                *x = c.x - *w * 0.5;
                *y = c.y - *h * 0.5;
                *rx *= scale;
                shape.style.rotation_deg = normalize_angle(shape.style.rotation_deg + rot);
            }
        }
        ShapeKind::Ellipse { cx, cy, rx, ry } => {
            let nc = xf.apply(Pt::new(*cx, *cy));
            let sx = libm::sqrtf(xf.a * xf.a + xf.b * xf.b);
            let sy = libm::sqrtf(xf.c * xf.c + xf.d * xf.d);
            *cx = nc.x;
            *cy = nc.y;
            *rx *= sx;
            *ry *= sy;
            if !is_axis_aligned {
                shape.style.rotation_deg = normalize_angle(shape.style.rotation_deg + rot);
            }
        }
        ShapeKind::Polygon { cx, cy, r, .. } => {
            let nc = xf.apply(Pt::new(*cx, *cy));
            *cx = nc.x;
            *cy = nc.y;
            *r *= scale;
            if !is_axis_aligned {
                shape.style.rotation_deg = normalize_angle(shape.style.rotation_deg + rot);
            }
        }
        ShapeKind::Line { x1, y1, x2, y2, .. } => {
            let p1 = xf.apply(Pt::new(*x1, *y1));
            let p2 = xf.apply(Pt::new(*x2, *y2));
            *x1 = p1.x;
            *y1 = p1.y;
            *x2 = p2.x;
            *y2 = p2.y;
        }
        ShapeKind::BezierPath { anchors, .. } => {
            for a in anchors {
                let p = xf.apply(a.pt());
                let pi = xf.apply(a.in_pt());
                let po = xf.apply(a.out_pt());
                a.x = p.x;
                a.y = p.y;
                a.in_dx = pi.x - p.x;
                a.in_dy = pi.y - p.y;
                a.out_dx = po.x - p.x;
                a.out_dy = po.y - p.y;
            }
        }
        ShapeKind::Text { x, y, font_size, .. } => {
            let p = xf.apply(Pt::new(*x, *y));
            *x = p.x;
            *y = p.y;
            *font_size = (*font_size * scale).clamp(8.0, 128.0);
            if !is_axis_aligned {
                shape.style.rotation_deg = normalize_angle(shape.style.rotation_deg + rot);
            }
        }
    }
}

pub fn normalize_angle(mut deg: f32) -> f32 {
    while deg >= 360.0 {
        deg -= 360.0;
    }
    while deg < 0.0 {
        deg += 360.0;
    }
    deg
}

// ============================================================================
// Hit Testing (Point-in-Polygon + Segment Distance)
// ============================================================================

pub fn point_to_segment_dist_sq(p: Pt, a: Pt, b: Pt) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-6 {
        return p.dist_sq(a);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len_sq).clamp(0.0, 1.0);
    let proj = Pt::new(a.x + t * dx, a.y + t * dy);
    p.dist_sq(proj)
}

pub fn point_in_polygon(p: Pt, poly: &[Pt]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[j];
        let cond = (a.y > p.y) != (b.y > p.y);
        if cond {
            let x_int = (b.x - a.x) * (p.y - a.y) / ((b.y - a.y) + 1e-7) + a.x;
            if p.x < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

pub fn hit_test_shape(shape: &Shape, p: Pt, tol: f32) -> bool {
    let bb = shape_bbox(shape);
    let pad = tol.max(shape.style.stroke_width * 0.5 + 4.0);
    if !bb.contains(p, pad) {
        return false;
    }
    if matches!(shape.kind, ShapeKind::Text { .. }) {
        return true;
    }
    let (pts, closed) = shape_polyline(shape, 1.5);
    if closed && shape.style.fill != FillStyle::None && point_in_polygon(p, &pts) {
        return true;
    }
    let hit_r = (shape.style.stroke_width * 0.5 + tol).max(5.0);
    let hit_r_sq = hit_r * hit_r;
    if pts.len() >= 2 {
        let segs = if closed { pts.len() } else { pts.len() - 1 };
        for i in 0..segs {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            if point_to_segment_dist_sq(p, a, b) <= hit_r_sq {
                return true;
            }
        }
    }
    false
}

// ============================================================================
// CSS / SVG Color Parsing
// ============================================================================

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hex_byte(a: u8, b: u8) -> Option<u8> {
    Some((hex_nibble(a)? << 4) | hex_nibble(b)?)
}

/// Parse `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(...)`, `rgba(...)`, `none`, or standard CSS color names.
/// Returns `Ok(None)` for `"none"` / `"transparent"`, `Ok(Some(color))` for valid colors, `Err(())` otherwise.
pub fn parse_css_color(raw: &str) -> Result<Option<ColorRgba>, ()> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(());
    }
    if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        return Ok(None);
    }
    if let Some(hex) = s.strip_prefix('#') {
        let b = hex.as_bytes();
        match b.len() {
            3 => {
                let r = hex_nibble(b[0]).ok_or(())? * 17;
                let g = hex_nibble(b[1]).ok_or(())? * 17;
                let bl = hex_nibble(b[2]).ok_or(())? * 17;
                return Ok(Some(ColorRgba::rgb(r, g, bl)));
            }
            4 => {
                let r = hex_nibble(b[0]).ok_or(())? * 17;
                let g = hex_nibble(b[1]).ok_or(())? * 17;
                let bl = hex_nibble(b[2]).ok_or(())? * 17;
                let a = hex_nibble(b[3]).ok_or(())? * 17;
                return Ok(Some(ColorRgba::rgba(r, g, bl, a)));
            }
            6 => {
                let r = hex_byte(b[0], b[1]).ok_or(())?;
                let g = hex_byte(b[2], b[3]).ok_or(())?;
                let bl = hex_byte(b[4], b[5]).ok_or(())?;
                return Ok(Some(ColorRgba::rgb(r, g, bl)));
            }
            8 => {
                let r = hex_byte(b[0], b[1]).ok_or(())?;
                let g = hex_byte(b[2], b[3]).ok_or(())?;
                let bl = hex_byte(b[4], b[5]).ok_or(())?;
                let a = hex_byte(b[6], b[7]).ok_or(())?;
                return Ok(Some(ColorRgba::rgba(r, g, bl, a)));
            }
            _ => return Err(()),
        }
    }

    // rgb(...) / rgba(...)
    let lower = s.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgb(")
        .or_else(|| lower.strip_prefix("rgba("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner
            .split(|c: char| c == ',' || c == '/' || c.is_ascii_whitespace())
            .filter(|t| !t.is_empty())
            .collect();
        if parts.len() >= 3 {
            let parse_chan = |tok: &str| -> Option<u8> {
                if let Some(pct) = tok.strip_suffix('%') {
                    let v = pct.parse::<f32>().ok()?;
                    Some(libm::roundf((v * 2.55).clamp(0.0, 255.0)) as u8)
                } else {
                    let v = tok.parse::<f32>().ok()?;
                    Some(libm::roundf(v.clamp(0.0, 255.0)) as u8)
                }
            };
            let r = parse_chan(parts[0]).ok_or(())?;
            let g = parse_chan(parts[1]).ok_or(())?;
            let bl = parse_chan(parts[2]).ok_or(())?;
            let a = if parts.len() >= 4 {
                if let Some(pct) = parts[3].strip_suffix('%') {
                    let v = pct.parse::<f32>().unwrap_or(100.0);
                    libm::roundf((v * 2.55).clamp(0.0, 255.0)) as u8
                } else {
                    let v = parts[3].parse::<f32>().unwrap_or(1.0);
                    let scaled = if v <= 1.0 { v * 255.0 } else { v };
                    libm::roundf(scaled.clamp(0.0, 255.0)) as u8
                }
            } else {
                255
            };
            return Ok(Some(ColorRgba::rgba(r, g, bl, a)));
        }
        return Err(());
    }

    let named = match lower.as_str() {
        "black" => Some(0x000000),
        "white" => Some(0xFFFFFF),
        "red" => Some(0xFF0000),
        "green" => Some(0x008000),
        "lime" => Some(0x00FF00),
        "blue" => Some(0x0000FF),
        "yellow" => Some(0xFFFF00),
        "cyan" | "aqua" => Some(0x00FFFF),
        "magenta" | "fuchsia" => Some(0xFF00FF),
        "silver" => Some(0xC0C0C0),
        "gray" | "grey" => Some(0x808080),
        "darkgray" | "darkgrey" => Some(0xA9A9A9),
        "lightgray" | "lightgrey" => Some(0xD3D3D3),
        "maroon" => Some(0x800000),
        "olive" => Some(0x808000),
        "purple" => Some(0x800080),
        "teal" => Some(0x008080),
        "navy" => Some(0x000080),
        "orange" => Some(0xFFA500),
        "gold" => Some(0xFFD700),
        "coral" => Some(0xFF7F50),
        "tomato" => Some(0xFF6347),
        "crimson" => Some(0xDC143C),
        "pink" => Some(0xFFC0CB),
        "indigo" => Some(0x4B0082),
        "violet" => Some(0xEE82EE),
        "skyblue" => Some(0x87CEEB),
        "steelblue" => Some(0x4682B4),
        "slategray" | "slategrey" => Some(0x708090),
        "darkblue" => Some(0x00008B),
        "darkgreen" => Some(0x006400),
        "darkred" => Some(0x8B0000),
        "dodgerblue" => Some(0x1E90FF),
        "mediumseagreen" => Some(0x3CB371),
        "royalblue" => Some(0x4169E1),
        "rebeccapurple" => Some(0x663399),
        _ => None,
    };
    named.map(|h| Some(ColorRgba::from_hex(h))).ok_or(())
}

/// Format an `f32` cleanly without trailing `.00` noise (compact, standard SVG decimal).
pub fn fmt_num(v: f32) -> String {
    if !v.is_finite() {
        return String::from("0");
    }
    let hundredths = libm::roundf(v * 100.0) as i64;
    if hundredths == 0 {
        return String::from("0");
    }
    let neg = hundredths < 0;
    let a = hundredths.unsigned_abs();
    let whole = a / 100;
    let frac = a % 100;
    let sign = if neg { "-" } else { "" };
    if frac == 0 {
        format!("{sign}{whole}")
    } else if frac % 10 == 0 {
        format!("{sign}{whole}.{}", frac / 10)
    } else {
        format!("{sign}{whole}.{frac:02}")
    }
}
