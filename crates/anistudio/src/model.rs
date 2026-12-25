//! AniStudio Pro — Core 2D vector animation data model, geometry helpers,
//! shape tween interpolation, and heap-safe `.ani.json` serialization/parsing.

use alloc::{format, string::String, vec, vec::Vec};
use core::f32::consts::PI;
use gui_core::Color;

pub const STAGE_W: i32 = 480;
pub const STAGE_H: i32 = 300;
pub const LAYER_COUNT: usize = 3;
pub const LAYER_BG: usize = 0;
pub const LAYER_CHAR: usize = 1;
pub const LAYER_FX: usize = 2;
pub const MAX_FRAMES: usize = 48;
pub const SWATCH_COUNT: usize = 8;

/// 2D floating-point coordinate in stage space (`0..480 x 0..300`).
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
    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
        }
    }

    #[inline]
    pub fn dist_sq(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }
}

/// Straight-alpha RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl ColorRgba {
    #[inline]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[cfg(test)]
    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[inline]
    pub const fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
            a: 255,
        }
    }

    #[inline]
    pub fn to_gui_color(self) -> Color {
        Color::rgb(self.r, self.g, self.b)
    }

    #[inline]
    pub fn to_hex_string(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    #[inline]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let tc = t.clamp(0.0, 1.0);
        let ch = |a: u8, b: u8| -> u8 {
            libm::roundf(a as f32 + (b as f32 - a as f32) * tc).clamp(0.0, 255.0) as u8
        };
        Self {
            r: ch(self.r, other.r),
            g: ch(self.g, other.g),
            b: ch(self.b, other.b),
            a: ch(self.a, other.a),
        }
    }

    pub fn parse_hex(s: &str) -> Option<Self> {
        let t = s.trim().strip_prefix('#')?;
        if t.len() == 6 {
            let v = u32::from_str_radix(t, 16).ok()?;
            Some(Self::from_hex(v))
        } else if t.len() == 8 {
            let v = u32::from_str_radix(t, 16).ok()?;
            Some(Self::rgba(
                ((v >> 24) & 0xFF) as u8,
                ((v >> 16) & 0xFF) as u8,
                ((v >> 8) & 0xFF) as u8,
                (v & 0xFF) as u8,
            ))
        } else {
            None
        }
    }
}

pub const SWATCH_PALETTE: [(u32, &str); SWATCH_COUNT] = [
    (0xF43F5E, "Coral"),
    (0xF59E0B, "Amber"),
    (0x10B981, "Emerald"),
    (0x38BDF8, "Sky Cyan"),
    (0x6366F1, "Indigo"),
    (0xA855F7, "Violet"),
    (0xF8FAFC, "Snow White"),
    (0x1E293B, "Deep Slate"),
];

#[inline]
pub fn swatch_color(idx: usize) -> ColorRgba {
    ColorRgba::from_hex(SWATCH_PALETTE[idx % SWATCH_COUNT].0)
}

#[inline]
pub fn swatch_name(idx: usize) -> &'static str {
    SWATCH_PALETTE[idx % SWATCH_COUNT].1
}

/// Axis-aligned bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BBox {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl BBox {
    pub fn from_points(pts: &[Pt]) -> Option<Self> {
        let first = *pts.first()?;
        let mut bb = Self {
            min_x: first.x,
            min_y: first.y,
            max_x: first.x,
            max_y: first.y,
        };
        for &p in &pts[1..] {
            if p.x < bb.min_x { bb.min_x = p.x; }
            if p.y < bb.min_y { bb.min_y = p.y; }
            if p.x > bb.max_x { bb.max_x = p.x; }
            if p.y > bb.max_y { bb.max_y = p.y; }
        }
        Some(bb)
    }

    #[inline]
    pub fn width(self) -> f32 {
        (self.max_x - self.min_x).max(0.0)
    }

    #[inline]
    pub fn height(self) -> f32 {
        (self.max_y - self.min_y).max(0.0)
    }

    #[cfg(test)]
    #[inline]
    pub fn center(self) -> Pt {
        Pt::new((self.min_x + self.max_x) * 0.5, (self.min_y + self.max_y) * 0.5)
    }

    #[inline]
    pub fn contains_padded(self, p: Pt, pad: f32) -> bool {
        p.x >= self.min_x - pad
            && p.x <= self.max_x + pad
            && p.y >= self.min_y - pad
            && p.y <= self.max_y + pad
    }
}

/// Vector primitive kind stored in an animation cell.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
    Brush {
        pts: Vec<Pt>,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    Ellipse {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
    },
    StarPoly {
        cx: f32,
        cy: f32,
        outer_r: f32,
        inner_r: f32,
        points: u8,
        rotation_deg: f32,
    },
}

impl ShapeKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            ShapeKind::Brush { .. } => "Brush",
            ShapeKind::Line { .. } => "Line",
            ShapeKind::Rect { .. } => "Rect",
            ShapeKind::Ellipse { .. } => "Ellipse",
            ShapeKind::StarPoly { .. } => "Star",
        }
    }

    pub fn kind_discriminant(&self) -> u8 {
        match self {
            ShapeKind::Brush { .. } => 0,
            ShapeKind::Line { .. } => 1,
            ShapeKind::Rect { .. } => 2,
            ShapeKind::Ellipse { .. } => 3,
            ShapeKind::StarPoly { .. } => 4,
        }
    }
}

/// A single 2D vector element on a frame/layer.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimShape {
    pub id: u32,
    /// Stable identity across keyframes so Auto Tween matches corresponding shapes.
    pub track_id: u32,
    pub kind: ShapeKind,
    pub fill: Option<ColorRgba>,
    pub stroke: Option<ColorRgba>,
    pub stroke_width: f32,
    /// Opacity `0..=100`.
    pub opacity: u8,
}

impl AnimShape {
    pub fn translate(&mut self, dx: f32, dy: f32) {
        match &mut self.kind {
            ShapeKind::Brush { pts } => {
                for p in pts {
                    p.x += dx;
                    p.y += dy;
                }
            }
            ShapeKind::Line { x1, y1, x2, y2 } => {
                *x1 += dx;
                *y1 += dy;
                *x2 += dx;
                *y2 += dy;
            }
            ShapeKind::Rect { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            ShapeKind::Ellipse { cx, cy, .. } => {
                *cx += dx;
                *cy += dy;
            }
            ShapeKind::StarPoly { cx, cy, .. } => {
                *cx += dx;
                *cy += dy;
            }
        }
    }

    pub fn bbox(&self) -> BBox {
        match &self.kind {
            ShapeKind::Brush { pts } => BBox::from_points(pts).unwrap_or(BBox {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 0.0,
                max_y: 0.0,
            }),
            ShapeKind::Line { x1, y1, x2, y2 } => BBox {
                min_x: x1.min(*x2),
                min_y: y1.min(*y2),
                max_x: x1.max(*x2),
                max_y: y1.max(*y2),
            },
            ShapeKind::Rect { x, y, w, h } => BBox {
                min_x: *x,
                min_y: *y,
                max_x: *x + *w,
                max_y: *y + *h,
            },
            ShapeKind::Ellipse { cx, cy, rx, ry } => BBox {
                min_x: *cx - *rx,
                min_y: *cy - *ry,
                max_x: *cx + *rx,
                max_y: *cy + *ry,
            },
            ShapeKind::StarPoly { cx, cy, outer_r, .. } => BBox {
                min_x: *cx - *outer_r,
                min_y: *cy - *outer_r,
                max_x: *cx + *outer_r,
                max_y: *cy + *outer_r,
            },
        }
    }
}

/// Metadata for one of the 3 animation layers (`Background`, `Character`, `FX`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerMeta {
    pub name: String,
    pub visible: bool,
}

/// One timeline frame holding shapes for each of the 3 layers.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub layers: [Vec<AnimShape>; LAYER_COUNT],
}

impl Frame {
    pub fn blank() -> Self {
        Self {
            layers: [Vec::new(), Vec::new(), Vec::new()],
        }
    }

    pub fn total_shapes(&self) -> usize {
        self.layers.iter().map(|v| v.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.total_shapes() == 0
    }
}

/// Generate star or regular polygon vertices in stage space.
pub fn star_poly_points(
    cx: f32,
    cy: f32,
    outer_r: f32,
    inner_r: f32,
    points: u8,
    rotation_deg: f32,
) -> Vec<Pt> {
    let n = (points as usize).max(3);
    let base_rad = (rotation_deg - 90.0) * (PI / 180.0);
    let is_star = libm::fabsf(outer_r - inner_r) > 0.5 && inner_r < outer_r * 0.95;
    if is_star {
        let total = n * 2;
        let mut out = Vec::with_capacity(total);
        for i in 0..total {
            let r = if i % 2 == 0 { outer_r } else { inner_r };
            let ang = base_rad + (i as f32) * (PI / n as f32);
            out.push(Pt::new(cx + libm::cosf(ang) * r, cy + libm::sinf(ang) * r));
        }
        out
    } else {
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let ang = base_rad + (i as f32) * (2.0 * PI / n as f32);
            out.push(Pt::new(cx + libm::cosf(ang) * outer_r, cy + libm::sinf(ang) * outer_r));
        }
        out
    }
}

/// Generate smooth polygon vertices for an ellipse.
pub fn ellipse_points(cx: f32, cy: f32, rx: f32, ry: f32, segs: usize) -> Vec<Pt> {
    let n = segs.clamp(12, 64);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let ang = (i as f32) * (2.0 * PI / n as f32);
        out.push(Pt::new(cx + libm::cosf(ang) * rx, cy + libm::sinf(ang) * ry));
    }
    out
}

/// Distance squared from point `p` to segment `a..b`.
#[inline]
pub fn point_to_segment_dist_sq(p: Pt, a: Pt, b: Pt) -> f32 {
    let vx = b.x - a.x;
    let vy = b.y - a.y;
    let wx = p.x - a.x;
    let wy = p.y - a.y;
    let len_sq = vx * vx + vy * vy;
    if len_sq < 1e-6 {
        return wx * wx + wy * wy;
    }
    let t = ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0);
    let px = a.x + vx * t;
    let py = a.y + vy * t;
    let dx = p.x - px;
    let dy = p.y - py;
    dx * dx + dy * dy
}

/// Smooth a freehand brush polyline with Chaikin corner-cutting (keeping endpoints).
pub fn smooth_brush_stroke(raw: &[Pt]) -> Vec<Pt> {
    if raw.len() <= 2 {
        return raw.to_vec();
    }
    // Distance filter first so closely spaced points don't clump
    let mut filtered = Vec::with_capacity(raw.len());
    filtered.push(raw[0]);
    for &p in &raw[1..raw.len() - 1] {
        if filtered.last().unwrap().dist_sq(p) >= 9.0 {
            filtered.push(p);
        }
    }
    filtered.push(*raw.last().unwrap());
    if filtered.len() <= 2 {
        return filtered;
    }
    // One Chaikin smoothing pass (capped to <= 96 vertices for compact JSON/SVG)
    let mut smooth = Vec::with_capacity((filtered.len() * 2).min(96));
    smooth.push(filtered[0]);
    for i in 0..filtered.len() - 1 {
        let a = filtered[i];
        let b = filtered[i + 1];
        if smooth.len() + 2 < 95 {
            smooth.push(a.lerp(b, 0.25));
            smooth.push(a.lerp(b, 0.75));
        }
    }
    smooth.push(*filtered.last().unwrap());
    smooth
}

/// Hit-test a stage point against a single `AnimShape`.
pub fn hit_test_shape(shape: &AnimShape, p: Pt, tol: f32) -> bool {
    let pad = tol + shape.stroke_width * 0.5;
    if !shape.bbox().contains_padded(p, pad) {
        return false;
    }
    match &shape.kind {
        ShapeKind::Brush { pts } => {
            if pts.len() == 1 {
                return pts[0].dist_sq(p) <= pad * pad;
            }
            for i in 0..pts.len().saturating_sub(1) {
                if point_to_segment_dist_sq(p, pts[i], pts[i + 1]) <= pad * pad {
                    return true;
                }
            }
            false
        }
        ShapeKind::Line { x1, y1, x2, y2 } => {
            point_to_segment_dist_sq(p, Pt::new(*x1, *y1), Pt::new(*x2, *y2)) <= pad * pad
        }
        ShapeKind::Rect { x, y, w, h } => {
            if shape.fill.is_some() {
                p.x >= *x - pad && p.x <= *x + *w + pad && p.y >= *y - pad && p.y <= *y + *h + pad
            } else {
                let r = [
                    Pt::new(*x, *y),
                    Pt::new(*x + *w, *y),
                    Pt::new(*x + *w, *y + *h),
                    Pt::new(*x, *y + *h),
                ];
                (0..4).any(|i| point_to_segment_dist_sq(p, r[i], r[(i + 1) % 4]) <= pad * pad)
            }
        }
        ShapeKind::Ellipse { cx, cy, rx, ry } => {
            let rxp = rx.max(1.0) + pad;
            let ryp = ry.max(1.0) + pad;
            let dx = (p.x - *cx) / rxp;
            let dy = (p.y - *cy) / ryp;
            let d = dx * dx + dy * dy;
            if shape.fill.is_some() {
                d <= 1.0
            } else {
                let rxi = (rx - pad).max(0.5);
                let ryi = (ry - pad).max(0.5);
                let dxi = (p.x - *cx) / rxi;
                let dyi = (p.y - *cy) / ryi;
                d <= 1.0 && (dxi * dxi + dyi * dyi) >= 0.75
            }
        }
        ShapeKind::StarPoly { cx, cy, outer_r, .. } => {
            let r = outer_r + pad;
            Pt::new(*cx, *cy).dist_sq(p) <= r * r
        }
    }
}

// ============================================================================
// Shape & Frame Auto Tween Interpolation
// ============================================================================

#[inline]
fn lerpf(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_opt_color(a: Option<ColorRgba>, b: Option<ColorRgba>, t: f32) -> Option<ColorRgba> {
    match (a, b) {
        (Some(ca), Some(cb)) => Some(ca.lerp(cb, t)),
        (Some(ca), None) => {
            let alpha = libm::roundf(ca.a as f32 * (1.0 - t)).clamp(0.0, 255.0) as u8;
            if alpha == 0 { None } else { Some(ColorRgba::rgba(ca.r, ca.g, ca.b, alpha)) }
        }
        (None, Some(cb)) => {
            let alpha = libm::roundf(cb.a as f32 * t).clamp(0.0, 255.0) as u8;
            if alpha == 0 { None } else { Some(ColorRgba::rgba(cb.r, cb.g, cb.b, alpha)) }
        }
        (None, None) => None,
    }
}

/// Resample a polyline to exactly `count` evenly parameterized points for smooth morphing.
fn resample_polyline(pts: &[Pt], count: usize) -> Vec<Pt> {
    if pts.is_empty() || count == 0 {
        return Vec::new();
    }
    if pts.len() == 1 || count == 1 {
        return vec![pts[0]; count];
    }
    let mut out = Vec::with_capacity(count);
    let last_idx = (pts.len() - 1) as f32;
    for i in 0..count {
        let u = (i as f32) / ((count - 1) as f32) * last_idx;
        let idx = (libm::floorf(u) as usize).min(pts.len() - 2);
        let frac = u - idx as f32;
        out.push(pts[idx].lerp(pts[idx + 1], frac));
    }
    out
}

/// Smoothly interpolate position, size, rotation, stroke width, opacity, and color between
/// two matching vector shapes at factor `t` in `[0.0, 1.0]`.
pub fn interpolate_shape(a: &AnimShape, b: &AnimShape, t: f32, new_id: u32) -> Option<AnimShape> {
    let tc = t.clamp(0.0, 1.0);
    let kind = match (&a.kind, &b.kind) {
        (ShapeKind::Rect { x: x1, y: y1, w: w1, h: h1 }, ShapeKind::Rect { x: x2, y: y2, w: w2, h: h2 }) => {
            ShapeKind::Rect {
                x: lerpf(*x1, *x2, tc),
                y: lerpf(*y1, *y2, tc),
                w: lerpf(*w1, *w2, tc).max(1.0),
                h: lerpf(*h1, *h2, tc).max(1.0),
            }
        }
        (
            ShapeKind::Ellipse { cx: cx1, cy: cy1, rx: rx1, ry: ry1 },
            ShapeKind::Ellipse { cx: cx2, cy: cy2, rx: rx2, ry: ry2 },
        ) => ShapeKind::Ellipse {
            cx: lerpf(*cx1, *cx2, tc),
            cy: lerpf(*cy1, *cy2, tc),
            rx: lerpf(*rx1, *rx2, tc).max(1.0),
            ry: lerpf(*ry1, *ry2, tc).max(1.0),
        },
        (
            ShapeKind::StarPoly { cx: cx1, cy: cy1, outer_r: o1, inner_r: i1, points: p1, rotation_deg: r1 },
            ShapeKind::StarPoly { cx: cx2, cy: cy2, outer_r: o2, inner_r: i2, points: p2, rotation_deg: r2 },
        ) => ShapeKind::StarPoly {
            cx: lerpf(*cx1, *cx2, tc),
            cy: lerpf(*cy1, *cy2, tc),
            outer_r: lerpf(*o1, *o2, tc).max(1.0),
            inner_r: lerpf(*i1, *i2, tc).max(0.5),
            points: if tc < 0.5 { *p1 } else { *p2 },
            rotation_deg: lerpf(*r1, *r2, tc),
        },
        (
            ShapeKind::Line { x1: ax1, y1: ay1, x2: ax2, y2: ay2 },
            ShapeKind::Line { x1: bx1, y1: by1, x2: bx2, y2: by2 },
        ) => ShapeKind::Line {
            x1: lerpf(*ax1, *bx1, tc),
            y1: lerpf(*ay1, *by1, tc),
            x2: lerpf(*ax2, *bx2, tc),
            y2: lerpf(*ay2, *by2, tc),
        },
        (ShapeKind::Brush { pts: pa }, ShapeKind::Brush { pts: pb }) => {
            let count = pa.len().max(pb.len()).clamp(2, 64);
            let ra = resample_polyline(pa, count);
            let rb = resample_polyline(pb, count);
            let pts = ra.iter().zip(rb.iter()).map(|(&u, &v)| u.lerp(v, tc)).collect();
            ShapeKind::Brush { pts }
        }
        _ => return None,
    };

    Some(AnimShape {
        id: new_id,
        track_id: a.track_id,
        kind,
        fill: lerp_opt_color(a.fill, b.fill, tc),
        stroke: lerp_opt_color(a.stroke, b.stroke, tc),
        stroke_width: lerpf(a.stroke_width, b.stroke_width, tc).clamp(0.5, 16.0),
        opacity: libm::roundf(lerpf(a.opacity as f32, b.opacity as f32, tc)).clamp(0.0, 100.0) as u8,
    })
}

/// Interpolate all 3 layers between two keyframes `a` and `b` at factor `t`.
/// Matches shapes first by `track_id`, then by matching shape kind & order.
pub fn interpolate_frames(a: &Frame, b: &Frame, t: f32, next_id: &mut u32) -> Frame {
    let mut out = Frame::blank();
    for li in 0..LAYER_COUNT {
        let la = &a.layers[li];
        let lb = &b.layers[li];
        let mut used_b = vec![false; lb.len()];

        for (ai, sa) in la.iter().enumerate() {
            // 1) Exact track_id + compatible kind match
            let mut match_bi = lb
                .iter()
                .enumerate()
                .find(|(bi, sb)| {
                    !used_b[*bi]
                        && sb.track_id == sa.track_id
                        && sb.kind.kind_discriminant() == sa.kind.kind_discriminant()
                })
                .map(|(bi, _)| bi);

            // 2) Fallback: same index + same kind
            if match_bi.is_none() && ai < lb.len() && !used_b[ai]
                && lb[ai].kind.kind_discriminant() == sa.kind.kind_discriminant()
            {
                match_bi = Some(ai);
            }

            // 3) Fallback: first unused shape of the same kind
            if match_bi.is_none() {
                match_bi = lb
                    .iter()
                    .enumerate()
                    .find(|(bi, sb)| {
                        !used_b[*bi] && sb.kind.kind_discriminant() == sa.kind.kind_discriminant()
                    })
                    .map(|(bi, _)| bi);
            }

            let id = *next_id;
            *next_id += 1;
            if let Some(bi) = match_bi {
                used_b[bi] = true;
                if let Some(interp) = interpolate_shape(sa, &lb[bi], t, id) {
                    out.layers[li].push(interp);
                }
            } else {
                // Unmatched shape from keyframe A holds smoothly
                let mut cloned = sa.clone();
                cloned.id = id;
                out.layers[li].push(cloned);
            }
        }
    }
    out
}

// ============================================================================
// `.ani.json` Project Serialization & Deserialization (zero external JSON deps)
// ============================================================================

#[derive(Debug, Clone)]
pub struct ProjectData {
    pub width: i32,
    pub height: i32,
    pub fps: u8,
    pub loop_playback: bool,
    pub onion_skin: bool,
    pub bg_color: ColorRgba,
    pub layers: [LayerMeta; LAYER_COUNT],
    pub frames: Vec<Frame>,
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn fmt_f32(v: f32) -> String {
    let rounded = libm::roundf(v * 100.0) as i32;
    let neg = rounded < 0;
    let abs = rounded.unsigned_abs();
    let whole = abs / 100;
    let frac = abs % 100;
    if frac == 0 {
        if neg { format!("-{whole}") } else { format!("{whole}") }
    } else if neg {
        format!("-{whole}.{frac:02}")
    } else {
        format!("{whole}.{frac:02}")
    }
}

fn push_opt_color_json(out: &mut String, col: Option<ColorRgba>) {
    match col {
        Some(c) => {
            if c.a == 255 {
                out.push_str(&format!("\"#{:02X}{:02X}{:02X}\"", c.r, c.g, c.b));
            } else {
                out.push_str(&format!("\"#{:02X}{:02X}{:02X}{:02X}\"", c.r, c.g, c.b, c.a));
            }
        }
        None => out.push_str("null"),
    }
}

pub fn serialize_project_json(proj: &ProjectData) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str("  \"format\": \"anistudio-v1\",\n");
    out.push_str(&format!("  \"width\": {},\n", proj.width));
    out.push_str(&format!("  \"height\": {},\n", proj.height));
    out.push_str(&format!("  \"fps\": {},\n", proj.fps));
    out.push_str(&format!("  \"loop\": {},\n", proj.loop_playback));
    out.push_str(&format!("  \"onion_skin\": {},\n", proj.onion_skin));
    out.push_str(&format!("  \"bg\": \"{}\",\n", proj.bg_color.to_hex_string()));
    out.push_str("  \"layers\": [\n");
    for (i, lm) in proj.layers.iter().enumerate() {
        out.push_str(&format!(
            "    {{\"name\": {}, \"visible\": {}}}{}\n",
            json_escape(&lm.name),
            lm.visible,
            if i + 1 < LAYER_COUNT { "," } else { "" }
        ));
    }
    out.push_str("  ],\n");
    out.push_str("  \"frames\": [\n");
    for (fi, frame) in proj.frames.iter().enumerate() {
        out.push_str("    {\"layers\": [\n");
        for (li, shapes) in frame.layers.iter().enumerate() {
            out.push_str("      [");
            for (si, sh) in shapes.iter().enumerate() {
                if si > 0 {
                    out.push_str(", ");
                }
                out.push_str(&format!("{{\"id\":{},\"tid\":{},", sh.id, sh.track_id));
                match &sh.kind {
                    ShapeKind::Brush { pts } => {
                        out.push_str("\"type\":\"brush\",\"pts\":[");
                        for (pi, p) in pts.iter().enumerate() {
                            if pi > 0 { out.push(','); }
                            out.push_str(&format!("[{},{}]", fmt_f32(p.x), fmt_f32(p.y)));
                        }
                        out.push_str("],");
                    }
                    ShapeKind::Line { x1, y1, x2, y2 } => {
                        out.push_str(&format!(
                            "\"type\":\"line\",\"x1\":{},\"y1\":{},\"x2\":{},\"y2\":{},",
                            fmt_f32(*x1), fmt_f32(*y1), fmt_f32(*x2), fmt_f32(*y2)
                        ));
                    }
                    ShapeKind::Rect { x, y, w, h } => {
                        out.push_str(&format!(
                            "\"type\":\"rect\",\"x\":{},\"y\":{},\"w\":{},\"h\":{},",
                            fmt_f32(*x), fmt_f32(*y), fmt_f32(*w), fmt_f32(*h)
                        ));
                    }
                    ShapeKind::Ellipse { cx, cy, rx, ry } => {
                        out.push_str(&format!(
                            "\"type\":\"ellipse\",\"cx\":{},\"cy\":{},\"rx\":{},\"ry\":{},",
                            fmt_f32(*cx), fmt_f32(*cy), fmt_f32(*rx), fmt_f32(*ry)
                        ));
                    }
                    ShapeKind::StarPoly { cx, cy, outer_r, inner_r, points, rotation_deg } => {
                        out.push_str(&format!(
                            "\"type\":\"star\",\"cx\":{},\"cy\":{},\"or\":{},\"ir\":{},\"pts_n\":{},\"rot\":{},",
                            fmt_f32(*cx), fmt_f32(*cy), fmt_f32(*outer_r), fmt_f32(*inner_r),
                            points, fmt_f32(*rotation_deg)
                        ));
                    }
                }
                out.push_str("\"fill\":");
                push_opt_color_json(&mut out, sh.fill);
                out.push_str(",\"stroke\":");
                push_opt_color_json(&mut out, sh.stroke);
                out.push_str(&format!(
                    ",\"sw\":{},\"op\":{}}}",
                    fmt_f32(sh.stroke_width),
                    sh.opacity
                ));
            }
            out.push_str(if li + 1 < LAYER_COUNT { "],\n" } else { "]\n" });
        }
        out.push_str(if fi + 1 < proj.frames.len() { "    ]},\n" } else { "    ]}\n" });
    }
    out.push_str("  ]\n}\n");
    out
}

// ============================================================================
// Minimal, Stack-Safe JSON Parser for `.ani.json`
// ============================================================================

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(f32),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn as_obj(&self) -> Option<&[(String, JsonVal)]> {
        match self {
            JsonVal::Obj(v) => Some(v),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(v) => Some(v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_num(&self) -> Option<f32> {
        match self {
            JsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn field(&self, key: &str) -> Option<&JsonVal> {
        self.as_obj()?.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

struct JsonParser<'a> {
    s: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self { s: input.as_bytes(), pos: 0, depth: 0 }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.s.len() && matches!(self.s[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn parse_val(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        if self.pos >= self.s.len() {
            return Err(String::from("Unexpected EOF in JSON"));
        }
        if self.depth > 16 {
            return Err(String::from("JSON nesting too deep"));
        }
        match self.s[self.pos] {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => self.parse_str().map(JsonVal::Str),
            b't' => self.expect_lit(b"true").map(|_| JsonVal::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JsonVal::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_num().map(JsonVal::Num),
            other => Err(format!("Unexpected JSON byte 0x{other:02X}")),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.s.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(String::from("Invalid JSON literal"))
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.s.get(self.pos) != Some(&b'"') {
            return Err(String::from("Expected JSON string"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.s.len() {
            let b = self.s[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.s.len() {
                    return Err(String::from("Unterminated JSON escape"));
                }
                let esc = self.s[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    _ => out.push(esc as char),
                }
            } else if b < 0x80 {
                out.push(b as char);
            } else {
                // Multi-byte UTF-8 sequence
                let start = self.pos - 1;
                let rest = core::str::from_utf8(&self.s[start..])
                    .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                let ch = rest.chars().next().ok_or_else(|| String::from("UTF-8 char"))?;
                out.push(ch);
                self.pos = start + ch.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_num(&mut self) -> Result<f32, String> {
        let start = self.pos;
        if self.pos < self.s.len() && self.s[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos < self.s.len() && self.s[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.s.len() && self.s[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.pos < self.s.len() && matches!(self.s[self.pos], b'e' | b'E') {
            self.pos += 1;
            if self.pos < self.s.len() && matches!(self.s[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            while self.pos < self.s.len() && self.s[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let slice = core::str::from_utf8(&self.s[start..self.pos])
            .map_err(|_| String::from("Bad number UTF-8"))?;
        slice.parse::<f32>().map_err(|_| format!("Invalid number: {slice}"))
    }

    fn parse_arr(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        self.depth += 1;
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.pos >= self.s.len() {
                return Err(String::from("Unterminated JSON array"));
            }
            if self.s[self.pos] == b']' {
                self.pos += 1;
                break;
            }
            items.push(self.parse_val()?);
            self.skip_ws();
            if self.pos < self.s.len() && self.s[self.pos] == b',' {
                self.pos += 1;
            } else if self.pos < self.s.len() && self.s[self.pos] == b']' {
                self.pos += 1;
                break;
            } else {
                return Err(String::from("Expected ',' or ']' in JSON array"));
            }
        }
        self.depth -= 1;
        Ok(JsonVal::Arr(items))
    }

    fn parse_obj(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        self.depth += 1;
        let mut fields = Vec::new();
        loop {
            self.skip_ws();
            if self.pos >= self.s.len() {
                return Err(String::from("Unterminated JSON object"));
            }
            if self.s[self.pos] == b'}' {
                self.pos += 1;
                break;
            }
            let key = self.parse_str()?;
            self.skip_ws();
            if self.pos >= self.s.len() || self.s[self.pos] != b':' {
                return Err(String::from("Expected ':' in JSON object"));
            }
            self.pos += 1;
            let val = self.parse_val()?;
            fields.push((key, val));
            self.skip_ws();
            if self.pos < self.s.len() && self.s[self.pos] == b',' {
                self.pos += 1;
            } else if self.pos < self.s.len() && self.s[self.pos] == b'}' {
                self.pos += 1;
                break;
            } else {
                return Err(String::from("Expected ',' or '}' in JSON object"));
            }
        }
        self.depth -= 1;
        Ok(JsonVal::Obj(fields))
    }
}

fn parse_opt_color(v: Option<&JsonVal>) -> Option<ColorRgba> {
    match v? {
        JsonVal::Str(s) => ColorRgba::parse_hex(s),
        _ => None,
    }
}

pub fn parse_project_json(input: &str) -> Result<ProjectData, String> {
    let mut parser = JsonParser::new(input);
    let root = parser.parse_val()?;
    let width = root.field("width").and_then(|v| v.as_num()).unwrap_or(STAGE_W as f32) as i32;
    let height = root.field("height").and_then(|v| v.as_num()).unwrap_or(STAGE_H as f32) as i32;
    let fps = match root.field("fps").and_then(|v| v.as_num()).unwrap_or(12.0) as u8 {
        6 => 6,
        24 => 24,
        _ => 12,
    };
    let loop_playback = root.field("loop").and_then(|v| v.as_bool()).unwrap_or(true);
    let onion_skin = root.field("onion_skin").and_then(|v| v.as_bool()).unwrap_or(true);
    let bg_color = parse_opt_color(root.field("bg")).unwrap_or(ColorRgba::from_hex(0x0F172A));

    let mut layers = [
        LayerMeta { name: String::from("Background"), visible: true },
        LayerMeta { name: String::from("Character"), visible: true },
        LayerMeta { name: String::from("FX"), visible: true },
    ];
    if let Some(arr) = root.field("layers").and_then(|v| v.as_arr()) {
        for (i, item) in arr.iter().take(LAYER_COUNT).enumerate() {
            if let Some(nm) = item.field("name").and_then(|v| v.as_str()) {
                layers[i].name = String::from(nm);
            }
            if let Some(vis) = item.field("visible").and_then(|v| v.as_bool()) {
                layers[i].visible = vis;
            }
        }
    }

    let frames_arr = root
        .field("frames")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| String::from("Missing 'frames' array in .ani.json"))?;
    let mut frames = Vec::with_capacity(frames_arr.len().min(MAX_FRAMES));
    let mut fallback_id = 1u32;

    for fval in frames_arr.iter().take(MAX_FRAMES) {
        let mut frame = Frame::blank();
        if let Some(larr) = fval.field("layers").and_then(|v| v.as_arr()) {
            for (li, sh_arr_val) in larr.iter().take(LAYER_COUNT).enumerate() {
                if let Some(sh_arr) = sh_arr_val.as_arr() {
                    for sh_val in sh_arr {
                        let id = sh_val.field("id").and_then(|v| v.as_num()).map(|n| n as u32).unwrap_or(fallback_id);
                        fallback_id = fallback_id.max(id + 1);
                        let track_id = sh_val.field("tid").and_then(|v| v.as_num()).map(|n| n as u32).unwrap_or(id);
                        let stype = sh_val.field("type").and_then(|v| v.as_str()).unwrap_or("");
                        let kind = match stype {
                            "brush" => {
                                let mut pts = Vec::new();
                                if let Some(parr) = sh_val.field("pts").and_then(|v| v.as_arr()) {
                                    for pt_v in parr {
                                        if let Some(pair) = pt_v.as_arr() {
                                            if pair.len() >= 2 {
                                                let x = pair[0].as_num().unwrap_or(0.0);
                                                let y = pair[1].as_num().unwrap_or(0.0);
                                                pts.push(Pt::new(x, y));
                                            }
                                        }
                                    }
                                }
                                if pts.is_empty() { continue; }
                                ShapeKind::Brush { pts }
                            }
                            "line" => ShapeKind::Line {
                                x1: sh_val.field("x1").and_then(|v| v.as_num()).unwrap_or(0.0),
                                y1: sh_val.field("y1").and_then(|v| v.as_num()).unwrap_or(0.0),
                                x2: sh_val.field("x2").and_then(|v| v.as_num()).unwrap_or(10.0),
                                y2: sh_val.field("y2").and_then(|v| v.as_num()).unwrap_or(10.0),
                            },
                            "rect" => ShapeKind::Rect {
                                x: sh_val.field("x").and_then(|v| v.as_num()).unwrap_or(0.0),
                                y: sh_val.field("y").and_then(|v| v.as_num()).unwrap_or(0.0),
                                w: sh_val.field("w").and_then(|v| v.as_num()).unwrap_or(20.0).max(1.0),
                                h: sh_val.field("h").and_then(|v| v.as_num()).unwrap_or(20.0).max(1.0),
                            },
                            "ellipse" => ShapeKind::Ellipse {
                                cx: sh_val.field("cx").and_then(|v| v.as_num()).unwrap_or(0.0),
                                cy: sh_val.field("cy").and_then(|v| v.as_num()).unwrap_or(0.0),
                                rx: sh_val.field("rx").and_then(|v| v.as_num()).unwrap_or(10.0).max(1.0),
                                ry: sh_val.field("ry").and_then(|v| v.as_num()).unwrap_or(10.0).max(1.0),
                            },
                            "star" => ShapeKind::StarPoly {
                                cx: sh_val.field("cx").and_then(|v| v.as_num()).unwrap_or(0.0),
                                cy: sh_val.field("cy").and_then(|v| v.as_num()).unwrap_or(0.0),
                                outer_r: sh_val.field("or").and_then(|v| v.as_num()).unwrap_or(16.0).max(1.0),
                                inner_r: sh_val.field("ir").and_then(|v| v.as_num()).unwrap_or(8.0).max(0.5),
                                points: sh_val.field("pts_n").and_then(|v| v.as_num()).unwrap_or(5.0).clamp(3.0, 12.0) as u8,
                                rotation_deg: sh_val.field("rot").and_then(|v| v.as_num()).unwrap_or(0.0),
                            },
                            _ => continue,
                        };
                        let fill = parse_opt_color(sh_val.field("fill"));
                        let stroke = parse_opt_color(sh_val.field("stroke"));
                        let stroke_width = sh_val.field("sw").and_then(|v| v.as_num()).unwrap_or(3.0).clamp(0.5, 16.0);
                        let opacity = sh_val.field("op").and_then(|v| v.as_num()).unwrap_or(100.0).clamp(0.0, 100.0) as u8;
                        frame.layers[li].push(AnimShape {
                            id,
                            track_id,
                            kind,
                            fill,
                            stroke,
                            stroke_width,
                            opacity,
                        });
                    }
                }
            }
        }
        frames.push(frame);
    }

    if frames.is_empty() {
        frames.push(Frame::blank());
    }

    Ok(ProjectData {
        width: width.clamp(64, 1024),
        height: height.clamp(64, 1024),
        fps,
        loop_playback,
        onion_skin,
        bg_color,
        layers,
        frames,
    })
}
