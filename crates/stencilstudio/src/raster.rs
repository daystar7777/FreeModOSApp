//! StencilStudio Pro — Pure-integer Q8/Q16 fixed-point anti-aliased line, dashed-line,
//! and scanline polygon rasterizer for `gui_core::SurfaceMut` (`no_std + alloc`).
//!
//! Zero per-pixel floating-point math (`libm::sqrtf`, `roundf`, float divisions) so every
//! cutting-mat frame completes in a few milliseconds even on `+soft-float` `x86_64-unknown-none`.

use alloc::vec::Vec;
use gui_core::{Color, Rect, SurfaceMut};

use crate::geom::Pt;
use crate::layout::MatView;

/// Fast pure-integer floor square root (`floor(sqrt(n))`), zero floating-point ops.
#[inline]
pub fn isqrt_u64(n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    let shift = (64 - n.leading_zeros() + 1) >> 1;
    let mut x = 1u64 << shift;
    loop {
        let nx = (x + n / x) >> 1;
        if nx >= x {
            return x;
        }
        x = nx;
    }
}

/// Fast branch-only round-to-nearest `i32` (avoids `libm::roundf` call overhead).
#[inline]
pub fn round_f32_i32(v: f32) -> i32 {
    if v >= 0.0 {
        (v + 0.5) as i32
    } else {
        (v - 0.5) as i32
    }
}

/// Fast branch-only floor to `i32` (avoids `libm::floorf`).
#[inline]
pub fn floor_f32_i32(v: f32) -> i32 {
    let i = v as i32;
    if v < (i as f32) { i - 1 } else { i }
}

/// Fast branch-only ceil to `i32` (avoids `libm::ceilf`).
#[inline]
pub fn ceil_f32_i32(v: f32) -> i32 {
    let i = v as i32;
    if v > (i as f32) { i + 1 } else { i }
}

/// Clamp screen coordinate in Q8 (`1/256 px`) so squared distances never overflow `i64`.
#[inline]
fn to_q8_clamped(v: f32) -> i64 {
    round_f32_i32((v * 256.0).clamp(-4_194_304.0, 4_194_304.0)) as i64
}

/// Precomputed capsule segment rasterization in 100% pure integer Q8/Q16 fixed-point math.
///
/// - Interior capsule body uses pure incremental integer additions + shifts (zero mul, zero sqrt).
/// - Circular endcaps use squared-distance early-out and integer `isqrt_u64` only on the 1px AA fringe.
#[allow(clippy::too_many_arguments)]
fn draw_aa_segment_q8_prepared(
    surf: &mut SurfaceMut<'_>,
    clip: Rect,
    ax_q8: i64,
    ay_q8: i64,
    bx_q8: i64,
    by_q8: i64,
    seg_len_q8: i64,
    ux_q16: i64,
    uy_q16: i64,
    outer_q8: i64,
    inner_q8: i64,
    col: Color,
    alpha_max: u8,
) {
    if alpha_max == 0 || clip.is_empty() {
        return;
    }
    let pad_q8 = outer_q8 + 128;
    let min_x_all = ax_q8.min(bx_q8);
    let max_x_all = ax_q8.max(bx_q8);
    let (top_x, top_y, bot_x, bot_y) = if ay_q8 <= by_q8 {
        (ax_q8, ay_q8, bx_q8, by_q8)
    } else {
        (bx_q8, by_q8, ax_q8, ay_q8)
    };

    // Fast clip-rect bounding box rejection
    if (((max_x_all + pad_q8) >> 8) as i32) < clip.left
        || (((min_x_all - pad_q8) >> 8) as i32) >= clip.right
    {
        return;
    }
    let y0 = (((top_y - pad_q8) >> 8) as i32).max(clip.top);
    let y1 = ((((bot_y + pad_q8) + 255) >> 8) as i32).min(clip.bottom - 1);
    if y0 > y1 {
        return;
    }

    let dy_tb = bot_y - top_y;
    let dx_tb = bot_x - top_x;
    let dx_ab = bx_q8 - ax_q8;
    let has_len = seg_len_q8 > 0;
    let outer_sq = outer_q8 * outer_q8;
    let inner_sq = inner_q8 * inner_q8;
    let ux_step = ux_q16 << 8;
    let uy_step = uy_q16 << 8;
    let alpha_i64 = alpha_max as i64;

    for y in y0..=y1 {
        let py_q8 = ((y as i64) << 8) + 128;
        let (rx0_q8, rx1_q8) = if dy_tb < 128 {
            (min_x_all - pad_q8, max_x_all + pad_q8)
        } else if dx_tb == 0 {
            (top_x - pad_q8, top_x + pad_q8)
        } else {
            let num0 = (py_q8 - pad_q8 - top_y).clamp(0, dy_tb);
            let num1 = (py_q8 + pad_q8 - top_y).clamp(0, dy_tb);
            let xa = top_x + (dx_tb * num0) / dy_tb;
            let xb = top_x + (dx_tb * num1) / dy_tb;
            (xa.min(xb) - pad_q8, xa.max(xb) + pad_q8)
        };
        let x0 = ((rx0_q8 >> 8) as i32).max(clip.left);
        let x1 = (((rx1_q8 + 255) >> 8) as i32).min(clip.right - 1);
        if x0 > x1 {
            continue;
        }

        let apy = py_q8 - ay_q8;
        let bpy = py_q8 - by_q8;
        let apy_sq = apy * apy;
        let bpy_sq = bpy * bpy;
        let mut apx = ((x0 as i64) << 8) + 128 - ax_q8;

        if !has_len {
            for x in x0..=x1 {
                let d_sq = apx * apx + apy_sq;
                if d_sq < outer_sq {
                    let al = if d_sq <= inner_sq {
                        alpha_max
                    } else {
                        let d_q8 = isqrt_u64(d_sq as u64) as i64;
                        let cov = (outer_q8 - d_q8).clamp(0, 256);
                        ((alpha_i64 * cov + 128) >> 8).min(255) as u8
                    };
                    if al > 0 {
                        surf.blend_pixel(x, y, col, al);
                    }
                }
                apx += 256;
            }
            continue;
        }

        let mut proj_num = apx * ux_q16 + apy * uy_q16;
        let mut perp_num = apx * uy_q16 - apy * ux_q16;

        for x in x0..=x1 {
            let proj_q8 = proj_num >> 16;
            if proj_q8 > 0 && proj_q8 < seg_len_q8 {
                // Interior capsule body: pure integer shift + compare (zero mul, zero sqrt!)
                let perp_q8 = (perp_num.abs() + 32768) >> 16;
                if perp_q8 < outer_q8 {
                    let al = if perp_q8 <= inner_q8 {
                        alpha_max
                    } else {
                        let cov = (outer_q8 - perp_q8).clamp(0, 256);
                        ((alpha_i64 * cov + 128) >> 8).min(255) as u8
                    };
                    if al > 0 {
                        surf.blend_pixel(x, y, col, al);
                    }
                }
            } else if proj_q8 <= 0 {
                // Endcap A
                let d_sq = apx * apx + apy_sq;
                if d_sq < outer_sq {
                    let al = if d_sq <= inner_sq {
                        alpha_max
                    } else {
                        let d_q8 = isqrt_u64(d_sq as u64) as i64;
                        let cov = (outer_q8 - d_q8).clamp(0, 256);
                        ((alpha_i64 * cov + 128) >> 8).min(255) as u8
                    };
                    if al > 0 {
                        surf.blend_pixel(x, y, col, al);
                    }
                }
            } else {
                // Endcap B
                let bpx = apx - dx_ab;
                let d_sq = bpx * bpx + bpy_sq;
                if d_sq < outer_sq {
                    let al = if d_sq <= inner_sq {
                        alpha_max
                    } else {
                        let d_q8 = isqrt_u64(d_sq as u64) as i64;
                        let cov = (outer_q8 - d_q8).clamp(0, 256);
                        ((alpha_i64 * cov + 128) >> 8).min(255) as u8
                    };
                    if al > 0 {
                        surf.blend_pixel(x, y, col, al);
                    }
                }
            }

            apx += 256;
            proj_num += ux_step;
            perp_num += uy_step;
        }
    }
}

/// Draw an anti-aliased capsule segment given Q8 (`1/256 px`) endpoints and width.
#[allow(clippy::too_many_arguments)]
pub fn draw_aa_segment_q8(
    surf: &mut SurfaceMut<'_>,
    clip: Rect,
    ax_q8: i64,
    ay_q8: i64,
    bx_q8: i64,
    by_q8: i64,
    width_q8: i64,
    col: Color,
    alpha_max: u8,
) {
    if alpha_max == 0 || clip.is_empty() {
        return;
    }
    let half_w_q8 = (width_q8 >> 1).max(128);
    let outer_q8 = half_w_q8 + 141; // half_w + 0.55 px
    let inner_q8 = (outer_q8 - 256).max(0);
    let dx = bx_q8 - ax_q8;
    let dy = by_q8 - ay_q8;
    let len_sq = (dx * dx + dy * dy) as u64;
    let seg_len_q8 = isqrt_u64(len_sq) as i64;
    let (ux_q16, uy_q16) = if seg_len_q8 > 0 {
        ((dx << 16) / seg_len_q8, (dy << 16) / seg_len_q8)
    } else {
        (0, 0)
    };
    draw_aa_segment_q8_prepared(
        surf, clip, ax_q8, ay_q8, bx_q8, by_q8, seg_len_q8, ux_q16, uy_q16, outer_q8, inner_q8,
        col, alpha_max,
    );
}

/// Draw an anti-aliased capsule segment between screen-space points `a` and `b`.
pub fn draw_aa_segment(
    surf: &mut SurfaceMut<'_>,
    clip: Rect,
    a: Pt,
    b: Pt,
    width: f32,
    col: Color,
    alpha_max: u8,
) {
    let width_q8 = round_f32_i32((width * 256.0).clamp(64.0, 16384.0)) as i64;
    draw_aa_segment_q8(
        surf,
        clip,
        to_q8_clamped(a.x),
        to_q8_clamped(a.y),
        to_q8_clamped(b.x),
        to_q8_clamped(b.y),
        width_q8,
        col,
        alpha_max,
    );
}

/// Draw a dashed anti-aliased segment in pure integer Q8/Q16 math, hoisting segment
/// length & unit direction ONCE across all dashes along the line.
#[allow(clippy::too_many_arguments)]
pub fn draw_dashed_segment_q8(
    surf: &mut SurfaceMut<'_>,
    clip: Rect,
    ax_q8: i64,
    ay_q8: i64,
    bx_q8: i64,
    by_q8: i64,
    dash_q8: i64,
    gap_q8: i64,
    width_q8: i64,
    col: Color,
    alpha: u8,
) {
    if alpha == 0 || clip.is_empty() {
        return;
    }
    let dx = bx_q8 - ax_q8;
    let dy = by_q8 - ay_q8;
    let seg_len_q8 = isqrt_u64((dx * dx + dy * dy) as u64) as i64;
    if seg_len_q8 < 128 {
        return;
    }
    let half_w_q8 = (width_q8 >> 1).max(128);
    let outer_q8 = half_w_q8 + 141;
    let inner_q8 = (outer_q8 - 256).max(0);
    let ux_q16 = (dx << 16) / seg_len_q8;
    let uy_q16 = (dy << 16) / seg_len_q8;
    let step_q8 = (dash_q8 + gap_q8).max(512);

    let mut t_q8 = 0i64;
    while t_q8 < seg_len_q8 {
        let t1_q8 = (t_q8 + dash_q8).min(seg_len_q8);
        let dash_len_q8 = t1_q8 - t_q8;
        let p0x = ax_q8 + ((ux_q16 * t_q8) >> 16);
        let p0y = ay_q8 + ((uy_q16 * t_q8) >> 16);
        let p1x = ax_q8 + ((ux_q16 * t1_q8) >> 16);
        let p1y = ay_q8 + ((uy_q16 * t1_q8) >> 16);
        draw_aa_segment_q8_prepared(
            surf,
            clip,
            p0x,
            p0y,
            p1x,
            p1y,
            dash_len_q8,
            ux_q16,
            uy_q16,
            outer_q8,
            inner_q8,
            col,
            alpha,
        );
        t_q8 += step_q8;
    }
}

/// Stroke an open or closed millimeter-space polyline through `view` onto `surf`
/// using pure-integer Q8/Q16 anti-aliased segments.
#[allow(clippy::too_many_arguments)]
pub fn draw_polyline(
    surf: &mut SurfaceMut<'_>,
    clip: Rect,
    view: MatView,
    pts: &[Pt],
    closed: bool,
    width: f32,
    col: Color,
    alpha: u8,
    dashed: bool,
) {
    if pts.len() < 2 || alpha == 0 || clip.is_empty() {
        return;
    }
    let width_q8 = round_f32_i32((width * 256.0).clamp(64.0, 16384.0)) as i64;
    let ox_q8 = view.ox * 256.0;
    let oy_q8 = view.oy * 256.0;
    let sc_q8 = view.px_per_mm * 256.0;
    let map_pt = |p: Pt| -> (i64, i64) {
        (
            round_f32_i32((ox_q8 + p.x * sc_q8).clamp(-4_194_304.0, 4_194_304.0)) as i64,
            round_f32_i32((oy_q8 + p.y * sc_q8).clamp(-4_194_304.0, 4_194_304.0)) as i64,
        )
    };

    let first = map_pt(pts[0]);
    let mut prev = first;
    for &p in &pts[1..] {
        let cur = map_pt(p);
        if dashed {
            draw_dashed_segment_q8(surf, clip, prev.0, prev.1, cur.0, cur.1, 1280, 896, width_q8, col, alpha);
        } else {
            draw_aa_segment_q8(surf, clip, prev.0, prev.1, cur.0, cur.1, width_q8, col, alpha);
        }
        prev = cur;
    }
    if closed {
        if dashed {
            draw_dashed_segment_q8(surf, clip, prev.0, prev.1, first.0, first.1, 1280, 896, width_q8, col, alpha);
        } else {
            draw_aa_segment_q8(surf, clip, prev.0, prev.1, first.0, first.1, width_q8, col, alpha);
        }
    }
}

#[derive(Clone, Copy)]
struct ScanEdge {
    y_min_q8: i64,
    y_max_q8: i64,
    x_at_min_q8: i64,
    dx_dy_q16: i64,
}

/// Pure-integer Q8/Q16 scanline polygon fill using fast `SurfaceMut::fill_rect_alpha` spans.
pub fn fill_polygon_alpha(
    surf: &mut SurfaceMut<'_>,
    clip: Rect,
    view: MatView,
    pts: &[Pt],
    col: Color,
    alpha: u8,
) {
    if pts.len() < 3 || alpha == 0 || clip.is_empty() {
        return;
    }
    let ox_q8 = view.ox * 256.0;
    let oy_q8 = view.oy * 256.0;
    let sc_q8 = view.px_per_mm * 256.0;

    let mut qpts: Vec<(i64, i64)> = Vec::with_capacity(pts.len());
    let mut min_y_q8 = i64::MAX;
    let mut max_y_q8 = i64::MIN;
    for &p in pts {
        let xq = round_f32_i32((ox_q8 + p.x * sc_q8).clamp(-4_194_304.0, 4_194_304.0)) as i64;
        let yq = round_f32_i32((oy_q8 + p.y * sc_q8).clamp(-4_194_304.0, 4_194_304.0)) as i64;
        if yq < min_y_q8 {
            min_y_q8 = yq;
        }
        if yq > max_y_q8 {
            max_y_q8 = yq;
        }
        qpts.push((xq, yq));
    }

    let y0 = ((min_y_q8 >> 8) as i32).max(clip.top);
    let y1 = (((max_y_q8 + 255) >> 8) as i32).min(clip.bottom - 1);
    if y0 > y1 {
        return;
    }

    let n = qpts.len();
    let mut edges: Vec<ScanEdge> = Vec::with_capacity(n);
    let mut j = n - 1;
    for i in 0..n {
        let a = qpts[i];
        let b = qpts[j];
        if a.1 != b.1 {
            let (top, bot) = if a.1 < b.1 { (a, b) } else { (b, a) };
            let dy = bot.1 - top.1;
            let dx_dy_q16 = ((bot.0 - top.0) << 16) / dy;
            edges.push(ScanEdge {
                y_min_q8: top.1,
                y_max_q8: bot.1,
                x_at_min_q8: top.0,
                dx_dy_q16,
            });
        }
        j = i;
    }
    if edges.is_empty() {
        return;
    }

    let mut xs: Vec<i32> = Vec::with_capacity(16);
    for y in y0..=y1 {
        let sy_q8 = ((y as i64) << 8) + 128;
        xs.clear();
        for e in &edges {
            if e.y_min_q8 <= sy_q8 && sy_q8 < e.y_max_q8 {
                let ix_q8 = e.x_at_min_q8 + (((sy_q8 - e.y_min_q8) * e.dx_dy_q16) >> 16);
                xs.push(ix_q8 as i32);
            }
        }
        if xs.len() < 2 {
            continue;
        }
        xs.sort_unstable();
        let mut k = 0;
        while k + 1 < xs.len() {
            let left_q8 = xs[k];
            let right_q8 = xs[k + 1];
            k += 2;
            if right_q8 <= left_q8 {
                continue;
            }
            let x0 = (((left_q8 - 128) + 255) >> 8).max(clip.left);
            let x1 = ((right_q8 - 128) >> 8).min(clip.right - 1);
            if x0 <= x1 {
                surf.fill_rect_alpha(Rect::new(x0, y, x1 + 1, y + 1), col, alpha);
            }
        }
    }
}
