//! StencilStudio Pro — Heap-safe Image-to-Stencil Threshold Contour Vectorizer (`no_std + alloc`).
//!
//! Converts any decoded `.png`/`.bmp`/`.ppm` (`studio_io::RgbaImage`) into clean simplified closed
//! vector cutting contours via luminance thresholding, directed boundary chaining, collinear merge,
//! and iterative Ramer-Douglas-Peucker simplification (zero stack recursion!).

use alloc::{vec, vec::Vec};
use studio_io::RgbaImage;

use crate::geom::{point_to_segment_dist_sq, polygon_area, Pt};

const MAX_GRID_DIM: usize = 72;
const MAX_TRACED_CONTOURS: usize = 20;

#[derive(Debug, Clone)]
pub struct TraceResult {
    pub src_w: u32,
    pub src_h: u32,
    pub contours: Vec<Vec<Pt>>,
}

/// Trace thresholded contours from `img` and fit them cleanly inside `[cx-max_span/2 .. cx+max_span/2]`.
pub fn trace_image_to_contours(
    img: &RgbaImage,
    threshold: u8,
    invert: bool,
    cx: f32,
    cy: f32,
    target_size_mm: f32,
) -> TraceResult {
    let sw = img.width.max(1) as usize;
    let sh = img.height.max(1) as usize;
    let scale_down = ((sw.max(sh) + MAX_GRID_DIM - 1) / MAX_GRID_DIM).max(1);
    let gw = (sw / scale_down).max(2);
    let gh = (sh / scale_down).max(2);

    // Build binary foreground mask (1 = dark / cut region)
    let mut mask = vec![0u8; gw * gh];
    for gy in 0..gh {
        let sy = ((gy * sh) / gh).min(sh - 1) as u32;
        for gx in 0..gw {
            let sx = ((gx * sw) / gw).min(sw - 1) as u32;
            let (r, g, b, a) = RgbaImage::unpack(img.get(sx, sy));
            let lum = ((r as u32 * 77 + g as u32 * 150 + b as u32 * 29) >> 8) as u8;
            let dark = a >= 96 && lum < threshold;
            let fg = if invert { !dark } else { dark };
            mask[gy * gw + gx] = if fg { 1 } else { 0 };
        }
    }

    // Collect directed boundary unit edges around foreground pixels.
    // Vertex coordinates live on lattice (0..=gw) x (0..=gh).
    #[derive(Clone, Copy)]
    struct Edge {
        x0: i16,
        y0: i16,
        x1: i16,
        y1: i16,
        dir: u8, // 0=E, 1=S, 2=W, 3=N
        used: bool,
    }

    let is_fg = |x: isize, y: isize| -> bool {
        if x < 0 || y < 0 || x >= gw as isize || y >= gh as isize {
            return false;
        }
        mask[(y as usize) * gw + (x as usize)] != 0
    };

    let mut edges: Vec<Edge> = Vec::with_capacity(gw * gh);
    let stride = gw + 1;
    // Bucket outgoing edges per vertex (at most 2 outgoing edges per lattice vertex)
    let mut vert_edges: Vec<Vec<usize>> = vec![Vec::new(); (gw + 1) * (gh + 1)];

    let mut add_edge = |x0: usize, y0: usize, x1: usize, y1: usize, dir: u8| {
        let idx = edges.len();
        edges.push(Edge {
            x0: x0 as i16,
            y0: y0 as i16,
            x1: x1 as i16,
            y1: y1 as i16,
            dir,
            used: false,
        });
        vert_edges[y0 * stride + x0].push(idx);
    };

    for y in 0..gh {
        for x in 0..gw {
            if !is_fg(x as isize, y as isize) {
                continue;
            }
            if !is_fg(x as isize, y as isize - 1) {
                add_edge(x, y, x + 1, y, 0);
            }
            if !is_fg(x as isize + 1, y as isize) {
                add_edge(x + 1, y, x + 1, y + 1, 1);
            }
            if !is_fg(x as isize, y as isize + 1) {
                add_edge(x + 1, y + 1, x, y + 1, 2);
            }
            if !is_fg(x as isize - 1, y as isize) {
                add_edge(x, y + 1, x, y, 3);
            }
        }
    }

    // Chain edges into closed loops (preferring right-turn on saddle vertices)
    let mut raw_loops: Vec<Vec<Pt>> = Vec::new();
    for start_idx in 0..edges.len() {
        if edges[start_idx].used {
            continue;
        }
        let mut loop_pts: Vec<Pt> = Vec::new();
        let mut cur_idx = start_idx;
        let sx = edges[start_idx].x0;
        let sy = edges[start_idx].y0;
        let mut guard = 0usize;
        let max_steps = edges.len() + 2;

        loop {
            if guard > max_steps {
                break;
            }
            guard += 1;
            let e = edges[cur_idx];
            edges[cur_idx].used = true;
            loop_pts.push(Pt::new(e.x0 as f32, e.y0 as f32));
            if e.x1 == sx && e.y1 == sy {
                break;
            }
            let v_idx = (e.y1 as usize) * stride + (e.x1 as usize);
            let cands = &vert_edges[v_idx];
            // Turn preference: right (+1), straight (0), left (+3), back (+2)
            let pref = [(e.dir + 1) & 3, e.dir, (e.dir + 3) & 3, (e.dir + 2) & 3];
            let mut next_opt = None;
            for &want_dir in &pref {
                if let Some(&ei) = cands.iter().find(|&&ei| !edges[ei].used && edges[ei].dir == want_dir) {
                    next_opt = Some(ei);
                    break;
                }
            }
            match next_opt {
                Some(ni) => cur_idx = ni,
                None => break,
            }
        }

        if loop_pts.len() >= 4 {
            let merged = merge_collinear_closed(&loop_pts);
            let simp = rdp_simplify_closed(&merged, 0.72);
            if simp.len() >= 3 && polygon_area(&simp) >= 3.0 {
                raw_loops.push(simp);
            }
        }
    }

    // Sort largest area first & cap to MAX_TRACED_CONTOURS
    raw_loops.sort_by(|a, b| polygon_area(b).total_cmp(&polygon_area(a)));
    raw_loops.truncate(MAX_TRACED_CONTOURS);

    // Map grid coordinates to cutting mat millimeters
    let scale = target_size_mm / (gw.max(gh) as f32);
    let draw_w = (gw as f32) * scale;
    let draw_h = (gh as f32) * scale;
    let ox = cx - draw_w * 0.5;
    let oy = cy - draw_h * 0.5;

    let contours = raw_loops
        .into_iter()
        .map(|pts| {
            pts.into_iter()
                .map(|p| Pt::new(ox + p.x * scale, oy + p.y * scale))
                .collect()
        })
        .collect();

    TraceResult {
        src_w: img.width,
        src_h: img.height,
        contours,
    }
}

fn merge_collinear_closed(pts: &[Pt]) -> Vec<Pt> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let cur = pts[i];
        let next = pts[(i + 1) % n];
        let cross = (cur.x - prev.x) * (next.y - cur.y) - (cur.y - prev.y) * (next.x - cur.x);
        if libm::fabsf(cross) > 1e-4 {
            out.push(cur);
        }
    }
    out
}

/// Iterative heap-stack Ramer-Douglas-Peucker simplification for closed polygons (zero recursion).
fn rdp_simplify_closed(pts: &[Pt], eps: f32) -> Vec<Pt> {
    let n = pts.len();
    if n <= 4 {
        return pts.to_vec();
    }
    // Split closed loop at two farthest points for symmetric RDP
    let mut far_idx = 1usize;
    let mut far_d = -1.0f32;
    for i in 1..n {
        let d = pts[0].dist_sq(pts[i]);
        if d > far_d {
            far_d = d;
            far_idx = i;
        }
    }
    let mut chain1 = Vec::with_capacity(far_idx + 1);
    chain1.extend_from_slice(&pts[0..=far_idx]);
    let mut chain2 = Vec::with_capacity(n - far_idx + 1);
    chain2.extend_from_slice(&pts[far_idx..n]);
    chain2.push(pts[0]);

    let s1 = rdp_open(&chain1, eps);
    let s2 = rdp_open(&chain2, eps);

    let mut out = Vec::with_capacity(s1.len() + s2.len());
    out.extend_from_slice(&s1);
    if s2.len() > 2 {
        out.extend_from_slice(&s2[1..s2.len() - 1]);
    }
    out
}

fn rdp_open(pts: &[Pt], eps: f32) -> Vec<Pt> {
    let n = pts.len();
    if n <= 2 {
        return pts.to_vec();
    }
    let eps_sq = eps * eps;
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack: Vec<(usize, usize)> = vec![(0, n - 1)];

    while let Some((lo, hi)) = stack.pop() {
        if hi <= lo + 1 {
            continue;
        }
        let a = pts[lo];
        let b = pts[hi];
        let mut best_idx = lo;
        let mut best_d2 = -1.0f32;
        for i in (lo + 1)..hi {
            let d2 = point_to_segment_dist_sq(pts[i], a, b);
            if d2 > best_d2 {
                best_d2 = d2;
                best_idx = i;
            }
        }
        if best_d2 > eps_sq {
            keep[best_idx] = true;
            stack.push((lo, best_idx));
            stack.push((best_idx, hi));
        }
    }

    let mut out = Vec::new();
    for i in 0..n {
        if keep[i] {
            out.push(pts[i]);
        }
    }
    out
}

/// Generate a crisp built-in monochrome emblem image (ring + inner island) for instant Demo Trace!
pub fn make_demo_trace_image() -> RgbaImage {
    let w = 64u32;
    let h = 64u32;
    let white = RgbaImage::pack(250, 250, 250, 255);
    let black = RgbaImage::pack(18, 24, 34, 255);
    let mut img = RgbaImage::new(w, h, white).expect("demo trace image");
    let cx = 31.5f32;
    let cy = 31.5f32;
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let r = libm::sqrtf(dx * dx + dy * dy);
            // Outer dark ring (r in 13..26) + clean white center hole -> produces nested outer+inner contours!
            if (13.0..=26.0).contains(&r) {
                img.set(x, y, black);
            }
        }
    }
    img
}
