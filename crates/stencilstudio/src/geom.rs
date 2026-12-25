//! StencilStudio Pro — 2D cutting-mat millimeter geometry, point-in-polygon containment,
//! bridge-bar intersection & Liang-Barsky bridge notching (`no_std + alloc`).

use alloc::{vec, vec::Vec};
use core::f32::consts::PI;

pub const MM_PER_INCH: f32 = 25.4;

/// Fast `(cos(deg), sin(deg))` with zero-trig fast paths for axis-aligned angles (`0, ±90, ±180`).
#[inline]
pub fn rot_cos_sin(deg: f32) -> (f32, f32) {
    let a = deg % 360.0;
    if libm::fabsf(a) < 1e-4 {
        (1.0, 0.0)
    } else if libm::fabsf(a - 90.0) < 1e-4 || libm::fabsf(a + 270.0) < 1e-4 {
        (0.0, 1.0)
    } else if libm::fabsf(a + 90.0) < 1e-4 || libm::fabsf(a - 270.0) < 1e-4 {
        (0.0, -1.0)
    } else if libm::fabsf(a - 180.0) < 1e-4 || libm::fabsf(a + 180.0) < 1e-4 {
        (-1.0, 0.0)
    } else {
        let rad = deg * (PI / 180.0);
        (libm::cosf(rad), libm::sinf(rad))
    }
}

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
    pub fn dist(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        libm::sqrtf(dx * dx + dy * dy)
    }

    #[inline]
    pub fn dist_sq(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }

    #[inline]
    pub fn rotate_around(self, center: Self, deg: f32) -> Self {
        if libm::fabsf(deg) < 1e-4 {
            return self;
        }
        let (c, s) = rot_cos_sin(deg);
        let dx = self.x - center.x;
        let dy = self.y - center.y;
        Self::new(center.x + dx * c - dy * s, center.y + dx * s + dy * c)
    }

    #[inline]
    pub fn rotate_around_cs(self, center: Self, c: f32, s: f32) -> Self {
        let dx = self.x - center.x;
        let dy = self.y - center.y;
        Self::new(center.x + dx * c - dy * s, center.y + dx * s + dy * c)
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
    pub fn from_points(pts: &[Pt]) -> Option<Self> {
        let first = *pts.first()?;
        let mut bb = Self {
            min_x: first.x,
            min_y: first.y,
            max_x: first.x,
            max_y: first.y,
        };
        for &p in &pts[1..] {
            bb.min_x = bb.min_x.min(p.x);
            bb.min_y = bb.min_y.min(p.y);
            bb.max_x = bb.max_x.max(p.x);
            bb.max_y = bb.max_y.max(p.y);
        }
        Some(bb)
    }

    #[inline]
    pub fn union(self, other: Self) -> Self {
        Self {
            min_x: self.min_x.min(other.min_x),
            min_y: self.min_y.min(other.min_y),
            max_x: self.max_x.max(other.max_x),
            max_y: self.max_y.max(other.max_y),
        }
    }

    #[inline]
    pub fn expand(self, margin: f32) -> Self {
        Self {
            min_x: self.min_x - margin,
            min_y: self.min_y - margin,
            max_x: self.max_x + margin,
            max_y: self.max_y + margin,
        }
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
    pub fn contains_pt(self, p: Pt, tol: f32) -> bool {
        p.x >= self.min_x - tol
            && p.x <= self.max_x + tol
            && p.y >= self.min_y - tol
            && p.y <= self.max_y + tol
    }

    #[inline]
    pub fn contains_bbox(self, inner: Self, tol: f32) -> bool {
        inner.min_x >= self.min_x - tol
            && inner.max_x <= self.max_x + tol
            && inner.min_y >= self.min_y - tol
            && inner.max_y <= self.max_y + tol
    }
}

/// Signed shoelace polygon area (positive for CCW in Y-down, magnitude = true area in mm²).
pub fn polygon_signed_area(poly: &[Pt]) -> f32 {
    if poly.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0f32;
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        sum += a.x * b.y - b.x * a.y;
    }
    sum * 0.5
}

#[inline]
pub fn polygon_area(poly: &[Pt]) -> f32 {
    libm::fabsf(polygon_signed_area(poly))
}

/// Area-weighted centroid of a simple polygon, falling back to bbox center if degenerate.
pub fn polygon_centroid(poly: &[Pt]) -> Pt {
    if poly.is_empty() {
        return Pt::new(0.0, 0.0);
    }
    let a = polygon_signed_area(poly);
    if libm::fabsf(a) < 1e-4 {
        return BBox::from_points(poly).map(|b| b.center()).unwrap_or(poly[0]);
    }
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let n = poly.len();
    for i in 0..n {
        let p0 = poly[i];
        let p1 = poly[(i + 1) % n];
        let cross = p0.x * p1.y - p1.x * p0.y;
        cx += (p0.x + p1.x) * cross;
        cy += (p0.y + p1.y) * cross;
    }
    let inv = 1.0 / (6.0 * a);
    Pt::new(cx * inv, cy * inv)
}

/// Standard ray-casting point-in-polygon test.
pub fn point_in_polygon(p: Pt, poly: &[Pt]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let pi = poly[i];
        let pj = poly[j];
        let cond = (pi.y > p.y) != (pj.y > p.y);
        if cond {
            let x_int = (pj.x - pi.x) * (p.y - pi.y) / (pj.y - pi.y) + pi.x;
            if p.x < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Find a guaranteed point strictly inside `poly` (tries centroid first, then edge-inward probe).
pub fn polygon_interior_point(poly: &[Pt]) -> Pt {
    let c = polygon_centroid(poly);
    if point_in_polygon(c, poly) {
        return c;
    }
    if let Some(bb) = BBox::from_points(poly) {
        let bc = bb.center();
        if point_in_polygon(bc, poly) {
            return bc;
        }
        // Horizontal scanline through vertical center
        let sy = bc.y;
        let mut xs: Vec<f32> = Vec::new();
        let n = poly.len();
        let mut j = n - 1;
        for i in 0..n {
            let a = poly[i];
            let b = poly[j];
            if (a.y <= sy && b.y > sy) || (b.y <= sy && a.y > sy) {
                xs.push(a.x + (sy - a.y) * (b.x - a.x) / (b.y - a.y));
            }
            j = i;
        }
        xs.sort_by(|u, v| u.total_cmp(v));
        if xs.len() >= 2 {
            let probe = Pt::new((xs[0] + xs[1]) * 0.5, sy);
            if point_in_polygon(probe, poly) {
                return probe;
            }
        }
    }
    poly.first().copied().unwrap_or(Pt::new(0.0, 0.0))
}

/// Squared distance from point `p` to segment `[a, b]`.
pub fn point_to_segment_dist_sq(p: Pt, a: Pt, b: Pt) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq < 1e-8 {
        return p.dist_sq(a);
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len_sq).clamp(0.0, 1.0);
    let proj = Pt::new(a.x + abx * t, a.y + aby * t);
    p.dist_sq(proj)
}

/// Minimum distance from point `p` to polyline boundary.
pub fn point_to_polyline_dist(p: Pt, pts: &[Pt], closed: bool) -> f32 {
    if pts.is_empty() {
        return 1e9;
    }
    if pts.len() == 1 {
        return p.dist(pts[0]);
    }
    let segs = if closed { pts.len() } else { pts.len() - 1 };
    let mut best = 1e18f32;
    for i in 0..segs {
        let d2 = point_to_segment_dist_sq(p, pts[i], pts[(i + 1) % pts.len()]);
        if d2 < best {
            best = d2;
        }
    }
    libm::sqrtf(best)
}

#[inline]
fn cross2(o: Pt, a: Pt, b: Pt) -> f32 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

#[inline]
fn on_segment(a: Pt, b: Pt, p: Pt) -> bool {
    p.x >= a.x.min(b.x) - 1e-4
        && p.x <= a.x.max(b.x) + 1e-4
        && p.y >= a.y.min(b.y) - 1e-4
        && p.y <= a.y.max(b.y) + 1e-4
}

/// Test whether two closed segments `[a1, a2]` and `[b1, b2]` intersect.
pub fn segments_intersect(a1: Pt, a2: Pt, b1: Pt, b2: Pt) -> bool {
    let d1 = cross2(b1, b2, a1);
    let d2 = cross2(b1, b2, a2);
    let d3 = cross2(a1, a2, b1);
    let d4 = cross2(a1, a2, b2);
    if ((d1 > 1e-5 && d2 < -1e-5) || (d1 < -1e-5 && d2 > 1e-5))
        && ((d3 > 1e-5 && d4 < -1e-5) || (d3 < -1e-5 && d4 > 1e-5))
    {
        return true;
    }
    if libm::fabsf(d1) <= 1e-5 && on_segment(b1, b2, a1) {
        return true;
    }
    if libm::fabsf(d2) <= 1e-5 && on_segment(b1, b2, a2) {
        return true;
    }
    if libm::fabsf(d3) <= 1e-5 && on_segment(a1, a2, b1) {
        return true;
    }
    if libm::fabsf(d4) <= 1e-5 && on_segment(a1, a2, b2) {
        return true;
    }
    false
}

/// Test whether any edge of polygon `a` crosses any edge of polygon `b`.
pub fn polygons_edges_intersect(a: &[Pt], b: &[Pt]) -> bool {
    if a.len() < 2 || b.len() < 2 {
        return false;
    }
    let na = a.len();
    let nb = b.len();
    for i in 0..na {
        let a1 = a[i];
        let a2 = a[(i + 1) % na];
        for j in 0..nb {
            let b1 = b[j];
            let b2 = b[(j + 1) % nb];
            if segments_intersect(a1, a2, b1, b2) {
                return true;
            }
        }
    }
    false
}

/// Test whether closed polygon `inner` is strictly nested inside closed polygon `outer`.
pub fn polygon_nested_inside(inner: &[Pt], outer: &[Pt], inner_bb: BBox, outer_bb: BBox) -> bool {
    if inner.len() < 3 || outer.len() < 3 {
        return false;
    }
    if !outer_bb.contains_bbox(inner_bb, 0.5) {
        return false;
    }
    let area_in = polygon_area(inner);
    let area_out = polygon_area(outer);
    if area_in < 1.0 || area_out <= area_in * 1.02 {
        return false;
    }
    let rep = polygon_interior_point(inner);
    if !point_in_polygon(rep, outer) {
        return false;
    }
    // Check sample vertices of `inner` are also inside `outer` (allowing touching only rarely)
    let step = (inner.len() / 12).max(1);
    let mut inside_cnt = 0usize;
    let mut total_cnt = 0usize;
    let mut idx = 0usize;
    while idx < inner.len() {
        total_cnt += 1;
        if point_in_polygon(inner[idx], outer) {
            inside_cnt += 1;
        }
        idx += step;
    }
    total_cnt > 0 && inside_cnt * 4 >= total_cnt * 3
}

/// Oriented bridge rectangle used for island checking & Liang-Barsky cut-path notching.
#[derive(Debug, Clone, Copy)]
pub struct BridgeRect {
    pub cx: f32,
    pub cy: f32,
    pub length: f32,
    pub width: f32,
    pub angle_deg: f32,
}

impl BridgeRect {
    pub fn corners(self) -> [Pt; 4] {
        let hl = self.length * 0.5;
        let hw = self.width * 0.5;
        let (c, s) = rot_cos_sin(self.angle_deg);
        let center = Pt::new(self.cx, self.cy);
        [
            Pt::new(self.cx - hl, self.cy - hw).rotate_around_cs(center, c, s),
            Pt::new(self.cx + hl, self.cy - hw).rotate_around_cs(center, c, s),
            Pt::new(self.cx + hl, self.cy + hw).rotate_around_cs(center, c, s),
            Pt::new(self.cx - hl, self.cy + hw).rotate_around_cs(center, c, s),
        ]
    }

    pub fn endpoints(self) -> (Pt, Pt) {
        let hl = self.length * 0.5;
        let (c, s) = rot_cos_sin(self.angle_deg);
        let center = Pt::new(self.cx, self.cy);
        (
            Pt::new(self.cx - hl, self.cy).rotate_around_cs(center, c, s),
            Pt::new(self.cx + hl, self.cy).rotate_around_cs(center, c, s),
        )
    }

    /// Transform world point into bridge local coordinates (`[-hl..hl] x [-hw..hw]`).
    #[allow(dead_code)]
    #[inline]
    pub fn to_local(self, p: Pt) -> Pt {
        let (c, s) = rot_cos_sin(-self.angle_deg);
        let dx = p.x - self.cx;
        let dy = p.y - self.cy;
        Pt::new(dx * c - dy * s, dx * s + dy * c)
    }

    /// Check whether this bridge bar structurally ties floating `island` across its
    /// enclosing `parent` cut contour to the outer stencil body!
    pub fn bridges_island_to_parent(self, island: &[Pt], parent: &[Pt]) -> bool {
        let corners = self.corners();
        let (e0, e1) = self.endpoints();
        let mid = Pt::new(self.cx, self.cy);
        let samples = [e0, e1, mid, corners[0], corners[1], corners[2], corners[3]];

        // 1. Bridge must anchor into / intersect the inner island
        let touches_island = samples.iter().any(|&p| point_in_polygon(p, island))
            || polygons_edges_intersect(&corners, island);
        if !touches_island {
            return false;
        }

        // 2. Bridge must cross or reach outside the enclosing parent cut contour
        let reaches_outside_parent = samples.iter().any(|&p| !point_in_polygon(p, parent))
            || polygons_edges_intersect(&corners, parent);
        reaches_outside_parent
    }

    /// Liang-Barsky clip of segment `[a, b]` against this bridge rectangle.
    /// Returns `Some((t0, t1))` with `0 <= t0 < t1 <= 1` for the portion INSIDE the bridge.
    #[allow(dead_code)]
    pub fn clip_segment_inside(self, a: Pt, b: Pt) -> Option<(f32, f32)> {
        let (c, s) = rot_cos_sin(-self.angle_deg);
        clip_segment_inside_cs(self.cx, self.cy, self.length * 0.5, self.width * 0.5, c, s, a, b)
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn clip_segment_inside_cs(
    cx: f32,
    cy: f32,
    hl: f32,
    hw: f32,
    c: f32,
    s: f32,
    a: Pt,
    b: Pt,
) -> Option<(f32, f32)> {
    let dax = a.x - cx;
    let day = a.y - cy;
    let la = Pt::new(dax * c - day * s, dax * s + day * c);
    let dbx = b.x - cx;
    let dby = b.y - cy;
    let lb = Pt::new(dbx * c - dby * s, dbx * s + dby * c);
    let dx = lb.x - la.x;
    let dy = lb.y - la.y;

    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    let p = [-dx, dx, -dy, dy];
    let q = [la.x + hl, hl - la.x, la.y + hw, hw - la.y];
    for i in 0..4 {
        if libm::fabsf(p[i]) < 1e-7 {
            if q[i] < 0.0 {
                return None;
            }
        } else {
            let r = q[i] / p[i];
            if p[i] < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    if t1 > t0 + 1e-4 {
        Some((t0, t1))
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct PreparedBridge {
    cx: f32,
    cy: f32,
    hl: f32,
    hw: f32,
    cos_neg: f32,
    sin_neg: f32,
    bb: BBox,
}

impl PreparedBridge {
    fn from_bridge(br: BridgeRect) -> Self {
        let (cos_neg, sin_neg) = rot_cos_sin(-br.angle_deg);
        let hl = br.length * 0.5;
        let hw = br.width * 0.5;
        let ex = hl * libm::fabsf(cos_neg) + hw * libm::fabsf(sin_neg) + 0.1;
        let ey = hl * libm::fabsf(sin_neg) + hw * libm::fabsf(cos_neg) + 0.1;
        Self {
            cx: br.cx,
            cy: br.cy,
            hl,
            hw,
            cos_neg,
            sin_neg,
            bb: BBox {
                min_x: br.cx - ex,
                min_y: br.cy - ey,
                max_x: br.cx + ex,
                max_y: br.cy + ey,
            },
        }
    }

    #[inline]
    fn clip_segment_inside(self, a: Pt, b: Pt) -> Option<(f32, f32)> {
        if a.x.max(b.x) < self.bb.min_x
            || a.x.min(b.x) > self.bb.max_x
            || a.y.max(b.y) < self.bb.min_y
            || a.y.min(b.y) > self.bb.max_y
        {
            return None;
        }
        clip_segment_inside_cs(self.cx, self.cy, self.hl, self.hw, self.cos_neg, self.sin_neg, a, b)
    }
}

/// Subtract all `bridges` from a Cut polyline so laser/blade toolpaths physically leave
/// uncut bridge tabs in place! Returns continuous cut sub-polylines (`(pts, closed)`).
pub fn notch_polyline_by_bridges(
    pts: &[Pt],
    closed: bool,
    bridges: &[BridgeRect],
) -> Vec<(Vec<Pt>, bool)> {
    if pts.len() < 2 {
        return Vec::new();
    }
    if bridges.is_empty() {
        return vec![(pts.to_vec(), closed)];
    }

    let pbridges: Vec<PreparedBridge> = bridges
        .iter()
        .copied()
        .map(PreparedBridge::from_bridge)
        .collect();

    // Fast check: does any segment actually intersect any bridge?
    let seg_count = if closed { pts.len() } else { pts.len() - 1 };
    let mut any_hit = false;
    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        if pbridges.iter().any(|br| br.clip_segment_inside(a, b).is_some()) {
            any_hit = true;
            break;
        }
    }
    if !any_hit {
        return vec![(pts.to_vec(), closed)];
    }

    // Clip every segment against all bridges and stitch adjacent surviving subsegments
    let mut out: Vec<(Vec<Pt>, bool)> = Vec::new();
    let mut cur: Vec<Pt> = Vec::new();

    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let mut keep: Vec<(f32, f32)> = vec![(0.0, 1.0)];
        for br in &pbridges {
            if let Some((c0, c1)) = br.clip_segment_inside(a, b) {
                let mut next = Vec::with_capacity(keep.len() + 1);
                for (k0, k1) in keep {
                    if c1 <= k0 + 1e-4 || c0 >= k1 - 1e-4 {
                        next.push((k0, k1));
                    } else {
                        if c0 > k0 + 1e-4 {
                            next.push((k0, c0));
                        }
                        if c1 < k1 - 1e-4 {
                            next.push((c1, k1));
                        }
                    }
                }
                keep = next;
                if keep.is_empty() {
                    break;
                }
            }
        }

        for (k0, k1) in keep {
            let p0 = Pt::new(a.x + (b.x - a.x) * k0, a.y + (b.y - a.y) * k0);
            let p1 = Pt::new(a.x + (b.x - a.x) * k1, a.y + (b.y - a.y) * k1);
            if p0.dist_sq(p1) < 0.0025 {
                continue;
            }
            if let Some(&last) = cur.last() {
                if last.dist_sq(p0) < 0.0225 {
                    cur.push(p1);
                    continue;
                } else {
                    if cur.len() >= 2 {
                        out.push((core::mem::take(&mut cur), false));
                    } else {
                        cur.clear();
                    }
                }
            }
            cur.push(p0);
            cur.push(p1);
        }
    }
    if cur.len() >= 2 {
        out.push((cur, false));
    }

    // If originally closed and first & last open chains meet seamlessly, merge them!
    if closed && out.len() >= 2 {
        let first_pt = out[0].0[0];
        let last_pt = *out.last().unwrap().0.last().unwrap();
        if first_pt.dist_sq(last_pt) < 0.0225 {
            let mut last_chain = out.pop().unwrap().0;
            let first_chain = out.remove(0).0;
            last_chain.extend_from_slice(&first_chain[1..]);
            out.insert(0, (last_chain, false));
        }
    }

    out
}

/// Ray intersection distance along unit direction `(dx, dy)` starting at `origin` against a closed polygon.
/// Returns `(min_pos_t, max_pos_t)` among all positive intersections, if any.
pub fn ray_polygon_hit_range(origin: Pt, dx: f32, dy: f32, poly: &[Pt]) -> Option<(f32, f32)> {
    let n = poly.len();
    if n < 3 {
        return None;
    }
    let mut min_t = 1e9f32;
    let mut max_t = -1.0f32;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let ex = b.x - a.x;
        let ey = b.y - a.y;
        let denom = dx * ey - dy * ex;
        if libm::fabsf(denom) < 1e-7 {
            continue;
        }
        let rx = a.x - origin.x;
        let ry = a.y - origin.y;
        let t = (rx * ey - ry * ex) / denom;
        let u = (rx * dy - ry * dx) / denom;
        if t > 1e-4 && (-1e-4..=1.0001).contains(&u) {
            if t < min_t {
                min_t = t;
            }
            if t > max_t {
                max_t = t;
            }
        }
    }
    if max_t > 0.0 {
        Some((min_t, max_t))
    } else {
        None
    }
}

/// Compute total Euclidean polyline length in millimeters.
pub fn polyline_length_mm(pts: &[Pt], closed: bool) -> f32 {
    if pts.len() < 2 {
        return 0.0;
    }
    let segs = if closed { pts.len() } else { pts.len() - 1 };
    let mut total = 0.0f32;
    for i in 0..segs {
        total += pts[i].dist(pts[(i + 1) % pts.len()]);
    }
    total
}

/// Generate a regular rounded rectangle polygon centered at `(cx, cy)`.
/// Uses a precomputed 7-point quarter-circle lookup table and hoisted rotation (`<= 2` trig ops total).
pub fn make_rounded_rect(cx: f32, cy: f32, w: f32, h: f32, r: f32, rot_deg: f32) -> Vec<Pt> {
    const Q_COS: [f32; 7] = [
        1.0,
        0.965_925_8,
        0.866_025_4,
        0.707_106_77,
        0.5,
        0.258_819_04,
        0.0,
    ];
    const Q_SIN: [f32; 7] = [
        0.0,
        0.258_819_04,
        0.5,
        0.707_106_77,
        0.866_025_4,
        0.965_925_8,
        1.0,
    ];

    let hw = (w * 0.5).max(1.0);
    let hh = (h * 0.5).max(1.0);
    let cr = r.clamp(0.0, hw.min(hh) * 0.95);
    let center = Pt::new(cx, cy);
    let has_rot = libm::fabsf(rot_deg) >= 1e-4;
    let (rc, rs) = if has_rot { rot_cos_sin(rot_deg) } else { (1.0, 0.0) };
    let emit = |px: f32, py: f32| -> Pt {
        if has_rot {
            Pt::new(px, py).rotate_around_cs(center, rc, rs)
        } else {
            Pt::new(px, py)
        }
    };

    if cr < 0.5 {
        return vec![
            emit(cx - hw, cy - hh),
            emit(cx + hw, cy - hh),
            emit(cx + hw, cy + hh),
            emit(cx - hw, cy + hh),
        ];
    }

    let mut pts = Vec::with_capacity(28);
    let rx = cx + hw - cr;
    let lx = cx - hw + cr;
    let ty = cy - hh + cr;
    let by = cy + hh - cr;
    // Top-right (-PI/2 .. 0): (sin, -cos)
    for s in 0..=6 {
        pts.push(emit(rx + Q_SIN[s] * cr, ty - Q_COS[s] * cr));
    }
    // Bottom-right (0 .. PI/2): (cos, sin)
    for s in 0..=6 {
        pts.push(emit(rx + Q_COS[s] * cr, by + Q_SIN[s] * cr));
    }
    // Bottom-left (PI/2 .. PI): (-sin, cos)
    for s in 0..=6 {
        pts.push(emit(lx - Q_SIN[s] * cr, by + Q_COS[s] * cr));
    }
    // Top-left (PI .. 3*PI/2): (-cos, -sin)
    for s in 0..=6 {
        pts.push(emit(lx - Q_COS[s] * cr, ty - Q_SIN[s] * cr));
    }
    pts
}

/// Generate a smooth circle polygon centered at `(cx, cy)` using trigonometric recurrence (2 trig ops).
pub fn make_circle(cx: f32, cy: f32, r: f32, segments: usize) -> Vec<Pt> {
    let n = segments.clamp(12, 64);
    let rad = r.max(1.0);
    let step = 2.0 * PI / (n as f32);
    let cd = libm::cosf(step);
    let sd = libm::sinf(step);
    let mut c = 1.0f32;
    let mut s = 0.0f32;
    let mut pts = Vec::with_capacity(n);
    for _ in 0..n {
        pts.push(Pt::new(cx + c * rad, cy + s * rad));
        let nc = c * cd - s * sd;
        let ns = s * cd + c * sd;
        c = nc;
        s = ns;
    }
    pts
}

/// Generate a star polygon centered at `(cx, cy)` using trigonometric recurrence (<= 4 trig ops).
pub fn make_star(cx: f32, cy: f32, r_outer: f32, r_inner: f32, points: usize, rot_deg: f32) -> Vec<Pt> {
    let n = points.clamp(3, 12);
    let ro = r_outer.max(2.0);
    let ri = r_inner.clamp(1.0, ro * 0.9);
    let (mut c, mut s) = rot_cos_sin(rot_deg - 90.0);
    let step = PI / (n as f32);
    let cd = libm::cosf(step);
    let sd = libm::sinf(step);
    let mut pts = Vec::with_capacity(n * 2);
    for i in 0..(n * 2) {
        let r = if i % 2 == 0 { ro } else { ri };
        pts.push(Pt::new(cx + c * r, cy + s * r));
        let nc = c * cd - s * sd;
        let ns = s * cd + c * sd;
        c = nc;
        s = ns;
    }
    pts
}

/// Generate a regular polygon (e.g. hexagon with `sides = 6`, octagon with `sides = 8`).
pub fn make_regular_polygon(cx: f32, cy: f32, radius: f32, sides: usize, rot_deg: f32) -> Vec<Pt> {
    let n = sides.clamp(3, 32);
    let r = radius.max(2.0);
    let (mut c, mut s) = rot_cos_sin(rot_deg - 90.0);
    let step = 2.0 * PI / (n as f32);
    let cd = libm::cosf(step);
    let sd = libm::sinf(step);
    let mut pts = Vec::with_capacity(n);
    for _ in 0..n {
        pts.push(Pt::new(cx + c * r, cy + s * r));
        let nc = c * cd - s * sd;
        let ns = s * cd + c * sd;
        c = nc;
        s = ns;
    }
    pts
}
