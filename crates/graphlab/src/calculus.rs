//! Live pure-integer Q16.16 calculus & numerical analysis engine.
//!
//! Computes:
//! - Automatic root finding via sign-change scanning + 20-step bisection
//! - Local extrema (maxima / minima) via slope sign-change + ternary refinement
//! - Pairwise intersection detection between `f1(x)` and `f2(x)`
//! - Numerical central-difference derivative `f'(x0)` (exact power-of-2 step)
//! - Composite Simpson's rule (with trapezoid fallback on domain gaps) definite integral
//!   (and polar sector area `0.5 * ∫ r(t)^2 dt` in Polar mode).

use alloc::vec::Vec;

use crate::expr::{CompiledExpr, EvalEnv};
use crate::fixed::{q_abs, q_cos, q_mul, q_sin, q_sub, HALF, ONE, Q16};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointKind {
    Root,
    LocalMax,
    LocalMin,
    Intersection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalysisPoint {
    pub x: Q16,
    pub y: Q16,
    pub kind: PointKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnalysisSummary {
    pub trace_y: Option<Q16>,
    pub trace_deriv: Option<Q16>,
    /// Polar `(x, y)` coordinates at `t = trace_x`, if in Polar mode.
    pub trace_polar_xy: Option<(Q16, Q16)>,
    pub integral: Option<Q16>,
    pub roots: Vec<AnalysisPoint>,
    pub extrema: Vec<AnalysisPoint>,
    pub intersections: Vec<AnalysisPoint>,
}

const SCAN_STEPS: i64 = 240;
const BISECT_ITERS: usize = 20;
const DEDUP_EPS: Q16 = 1_600; // ~0.024
const ROOT_TOL: Q16 = 3_276; // 0.05 (rejects vertical asymptotes)
const MAX_FOUND_PER_KIND: usize = 6;

/// Central-difference derivative `f'(x0)` with exact power-of-2 step `h = 1/128` (`512` Q16).
/// Falls back to one-sided difference near domain boundaries (e.g. `sqrt(x)` at `x=0`).
pub fn numerical_derivative(expr: &CompiledExpr, x0: Q16, a: Q16, b: Q16, c: Q16) -> Option<Q16> {
    let h: Q16 = 512; // 2^-7 = 1/128; 2*h = 2^-6 => multiply diff by 64 (`<< 6`)
    let yp = expr.eval(EvalEnv::cartesian(x0.saturating_add(h), a, b, c));
    let ym = expr.eval(EvalEnv::cartesian(x0.saturating_sub(h), a, b, c));
    match (yp, ym) {
        (Some(p), Some(m)) => {
            let diff = (p as i128) - (m as i128);
            let slope = diff << 6;
            if slope.abs() > (crate::fixed::MAX_VAL as i128) {
                None
            } else {
                Some(slope as Q16)
            }
        }
        (Some(p), None) => {
            let y0 = expr.eval(EvalEnv::cartesian(x0, a, b, c))?;
            let diff = (p as i128) - (y0 as i128);
            let slope = diff << 7;
            if slope.abs() > (crate::fixed::MAX_VAL as i128) {
                None
            } else {
                Some(slope as Q16)
            }
        }
        (None, Some(m)) => {
            let y0 = expr.eval(EvalEnv::cartesian(x0, a, b, c))?;
            let diff = (y0 as i128) - (m as i128);
            let slope = diff << 7;
            if slope.abs() > (crate::fixed::MAX_VAL as i128) {
                None
            } else {
                Some(slope as Q16)
            }
        }
        (None, None) => None,
    }
}

/// Composite Simpson's rule (`N = 128` subintervals) with `i128` accumulation,
/// automatically falling back to composite trapezoid if any sample is outside domain.
pub fn definite_integral(
    expr: &CompiledExpr,
    xa: Q16,
    xb: Q16,
    a: Q16,
    b: Q16,
    c: Q16,
    polar_area: bool,
) -> Option<Q16> {
    if xa == xb {
        return Some(0);
    }
    let n: i64 = 128;
    let span = (xb as i128) - (xa as i128);
    let eval_integrand = |u: Q16| -> Option<Q16> {
        let v = if polar_area {
            let r = expr.eval(EvalEnv::polar(u, a, b, c))?;
            let r2 = q_mul(r, r)?;
            q_mul(HALF, r2)?
        } else {
            expr.eval(EvalEnv::cartesian(u, a, b, c))?
        };
        Some(v)
    };

    // Sample all n + 1 nodes
    let mut vals: Vec<Option<Q16>> = Vec::with_capacity((n + 1) as usize);
    let mut all_valid = true;
    for i in 0..=n {
        let x = (xa as i128) + (span * (i as i128)) / (n as i128);
        let v = eval_integrand(x as Q16);
        if v.is_none() {
            all_valid = false;
        }
        vals.push(v);
    }

    if all_valid {
        let mut weighted: i128 = 0;
        for i in 0..=n as usize {
            let w: i128 = if i == 0 || i == n as usize {
                1
            } else if i % 2 == 1 {
                4
            } else {
                2
            };
            weighted += w * (vals[i].unwrap_or(0) as i128);
        }
        // integral = (span / (3 * n)) * weighted / 65536
        let num = span * weighted;
        let den = 3i128 * (n as i128) * (ONE as i128);
        let res = if num >= 0 {
            (num + (den >> 1)) / den
        } else {
            -((-num + (den >> 1)) / den)
        };
        if res.abs() > crate::fixed::MAX_VAL as i128 {
            None
        } else {
            Some(res as Q16)
        }
    } else {
        // Trapezoid fallback across valid adjacent pairs
        let mut acc: i128 = 0;
        let mut valid_pairs = 0i64;
        for i in 0..n as usize {
            if let (Some(y0), Some(y1)) = (vals[i], vals[i + 1]) {
                acc += (y0 as i128) + (y1 as i128);
                valid_pairs += 1;
            }
        }
        if valid_pairs == 0 {
            return None;
        }
        let num = span * acc;
        let den = 2i128 * (n as i128) * (ONE as i128);
        let res = if num >= 0 {
            (num + (den >> 1)) / den
        } else {
            -((-num + (den >> 1)) / den)
        };
        if res.abs() > crate::fixed::MAX_VAL as i128 {
            None
        } else {
            Some(res as Q16)
        }
    }
}

fn push_unique_point(out: &mut Vec<AnalysisPoint>, pt: AnalysisPoint) {
    if out.len() >= MAX_FOUND_PER_KIND {
        return;
    }
    if out.iter().any(|p| (p.x - pt.x).abs() < DEDUP_EPS) {
        return;
    }
    out.push(pt);
}

/// Find roots of `expr` on `[x_min, x_max]` via sign-change scan + bisection.
pub fn find_roots(
    expr: &CompiledExpr,
    x_min: Q16,
    x_max: Q16,
    y_span: Q16,
    a: Q16,
    b: Q16,
    c: Q16,
) -> Vec<AnalysisPoint> {
    let mut out = Vec::new();
    let span = (x_max as i128) - (x_min as i128);
    if span <= 0 {
        return out;
    }
    let jump_guard = (y_span.abs().max(ONE) as i128) * 12;

    let mut prev_x = x_min;
    let mut prev_y = expr.eval(EvalEnv::cartesian(prev_x, a, b, c));

    for i in 1..=SCAN_STEPS {
        let cur_x = ((x_min as i128) + (span * (i as i128)) / (SCAN_STEPS as i128)) as Q16;
        let cur_y = expr.eval(EvalEnv::cartesian(cur_x, a, b, c));

        if let (Some(y0), Some(y1)) = (prev_y, cur_y) {
            if y0 == 0 {
                push_unique_point(
                    &mut out,
                    AnalysisPoint {
                        x: prev_x,
                        y: 0,
                        kind: PointKind::Root,
                    },
                );
            } else if (y0 < 0 && y1 > 0) || (y0 > 0 && y1 < 0) {
                // Reject vertical asymptotes (e.g. tan(x), 1/x)
                if ((y1 as i128) - (y0 as i128)).abs() <= jump_guard {
                    let mut lo = prev_x;
                    let mut hi = cur_x;
                    let mut y_lo = y0;
                    for _ in 0..BISECT_ITERS {
                        let mid = lo + ((hi - lo) >> 1);
                        if mid == lo || mid == hi {
                            break;
                        }
                        let Some(ym) = expr.eval(EvalEnv::cartesian(mid, a, b, c)) else {
                            break;
                        };
                        if ym == 0 {
                            lo = mid;
                            hi = mid;
                            break;
                        }
                        if (y_lo < 0 && ym < 0) || (y_lo > 0 && ym > 0) {
                            lo = mid;
                            y_lo = ym;
                        } else {
                            hi = mid;
                        }
                    }
                    let rx = lo + ((hi - lo) >> 1);
                    if let Some(ry) = expr.eval(EvalEnv::cartesian(rx, a, b, c)) {
                        if q_abs(ry) <= ROOT_TOL {
                            push_unique_point(
                                &mut out,
                                AnalysisPoint {
                                    x: rx,
                                    y: 0,
                                    kind: PointKind::Root,
                                },
                            );
                        }
                    }
                }
            }
        }
        prev_x = cur_x;
        prev_y = cur_y;
    }
    out
}

/// Find local maxima and minima of `expr` on `[x_min, x_max]` via discrete slope sign-change + ternary refinement.
pub fn find_extrema(
    expr: &CompiledExpr,
    x_min: Q16,
    x_max: Q16,
    y_span: Q16,
    a: Q16,
    b: Q16,
    c: Q16,
) -> Vec<AnalysisPoint> {
    let mut out = Vec::new();
    let span = (x_max as i128) - (x_min as i128);
    if span <= 0 {
        return out;
    }
    let jump_guard = (y_span.abs().max(ONE) as i128) * 8;

    let mut xs = Vec::with_capacity((SCAN_STEPS + 1) as usize);
    let mut ys = Vec::with_capacity((SCAN_STEPS + 1) as usize);
    for i in 0..=SCAN_STEPS {
        let x = ((x_min as i128) + (span * (i as i128)) / (SCAN_STEPS as i128)) as Q16;
        xs.push(x);
        ys.push(expr.eval(EvalEnv::cartesian(x, a, b, c)));
    }

    for i in 1..SCAN_STEPS as usize {
        let (Some(y0), Some(y1), Some(y2)) = (ys[i - 1], ys[i], ys[i + 1]) else {
            continue;
        };
        let d1 = (y1 as i128) - (y0 as i128);
        let d2 = (y2 as i128) - (y1 as i128);
        if d1.abs() > jump_guard || d2.abs() > jump_guard {
            continue;
        }
        let is_max = d1 > 8 && d2 < -8;
        let is_min = d1 < -8 && d2 > 8;
        if !is_max && !is_min {
            continue;
        }
        // Refine extremum on [xs[i-1], xs[i+1]]:
        // Prefer derivative sign-change bisection (exact even on flat quadratic bottoms),
        // with symmetric ternary search fallback.
        let mut lo = xs[i - 1];
        let mut hi = xs[i + 1];
        let d_lo_opt = numerical_derivative(expr, lo, a, b, c);
        let d_hi_opt = numerical_derivative(expr, hi, a, b, c);
        let deriv_brackets = match (d_lo_opt, d_hi_opt) {
            (Some(dl), Some(dh)) => (is_max && dl > 0 && dh < 0) || (!is_max && dl < 0 && dh > 0),
            _ => false,
        };
        if deriv_brackets {
            let mut d_lo = d_lo_opt.unwrap_or(0);
            for _ in 0..18 {
                let mid = lo + ((hi - lo) >> 1);
                if mid == lo || mid == hi {
                    break;
                }
                let Some(dm) = numerical_derivative(expr, mid, a, b, c) else {
                    break;
                };
                if dm == 0 {
                    lo = mid;
                    hi = mid;
                    break;
                }
                if (d_lo > 0 && dm > 0) || (d_lo < 0 && dm < 0) {
                    lo = mid;
                    d_lo = dm;
                } else {
                    hi = mid;
                }
            }
        } else {
            for _ in 0..18 {
                let third = (hi - lo) / 3;
                if third <= 1 {
                    break;
                }
                let m1 = lo + third;
                let m2 = hi - third;
                let (Some(ym1), Some(ym2)) = (
                    expr.eval(EvalEnv::cartesian(m1, a, b, c)),
                    expr.eval(EvalEnv::cartesian(m2, a, b, c)),
                ) else {
                    break;
                };
                if ym1 == ym2 {
                    lo = m1;
                    hi = m2;
                } else if is_max {
                    if ym1 < ym2 {
                        lo = m1;
                    } else {
                        hi = m2;
                    }
                } else if ym1 > ym2 {
                    lo = m1;
                } else {
                    hi = m2;
                }
            }
        }
        let ex = lo + ((hi - lo) >> 1);
        if let Some(ey) = expr.eval(EvalEnv::cartesian(ex, a, b, c)) {
            push_unique_point(
                &mut out,
                AnalysisPoint {
                    x: ex,
                    y: ey,
                    kind: if is_max {
                        PointKind::LocalMax
                    } else {
                        PointKind::LocalMin
                    },
                },
            );
        }
    }
    out
}

/// Detect intersections between `f1` and `f2` on `[x_min, x_max]` via sign-change bisection on `f1(x) - f2(x)`.
pub fn find_intersections(
    f1: &CompiledExpr,
    f2: &CompiledExpr,
    x_min: Q16,
    x_max: Q16,
    y_span: Q16,
    a: Q16,
    b: Q16,
    c: Q16,
) -> Vec<AnalysisPoint> {
    let mut out = Vec::new();
    let span = (x_max as i128) - (x_min as i128);
    if span <= 0 {
        return out;
    }
    let jump_guard = (y_span.abs().max(ONE) as i128) * 12;
    let diff_at = |x: Q16| -> Option<Q16> {
        let env = EvalEnv::cartesian(x, a, b, c);
        q_sub(f1.eval(env)?, f2.eval(env)?)
    };

    let mut prev_x = x_min;
    let mut prev_d = diff_at(prev_x);
    for i in 1..=SCAN_STEPS {
        let cur_x = ((x_min as i128) + (span * (i as i128)) / (SCAN_STEPS as i128)) as Q16;
        let cur_d = diff_at(cur_x);
        if let (Some(d0), Some(d1)) = (prev_d, cur_d) {
            if d0 == 0 {
                if let Some(y) = f1.eval(EvalEnv::cartesian(prev_x, a, b, c)) {
                    push_unique_point(
                        &mut out,
                        AnalysisPoint {
                            x: prev_x,
                            y,
                            kind: PointKind::Intersection,
                        },
                    );
                }
            } else if (d0 < 0 && d1 > 0) || (d0 > 0 && d1 < 0) {
                if ((d1 as i128) - (d0 as i128)).abs() <= jump_guard {
                    let mut lo = prev_x;
                    let mut hi = cur_x;
                    let mut d_lo = d0;
                    for _ in 0..BISECT_ITERS {
                        let mid = lo + ((hi - lo) >> 1);
                        if mid == lo || mid == hi {
                            break;
                        }
                        let Some(dm) = diff_at(mid) else {
                            break;
                        };
                        if dm == 0 {
                            lo = mid;
                            hi = mid;
                            break;
                        }
                        if (d_lo < 0 && dm < 0) || (d_lo > 0 && dm > 0) {
                            lo = mid;
                            d_lo = dm;
                        } else {
                            hi = mid;
                        }
                    }
                    let ix = lo + ((hi - lo) >> 1);
                    if let (Some(y1), Some(y2)) = (
                        f1.eval(EvalEnv::cartesian(ix, a, b, c)),
                        f2.eval(EvalEnv::cartesian(ix, a, b, c)),
                    ) {
                        if (y1 - y2).abs() <= ROOT_TOL {
                            push_unique_point(
                                &mut out,
                                AnalysisPoint {
                                    x: ix,
                                    y: y1,
                                    kind: PointKind::Intersection,
                                },
                            );
                        }
                    }
                }
            }
        }
        prev_x = cur_x;
        prev_d = cur_d;
    }
    out
}

/// Run the full calculus analysis for the current active expression, `f1`/`f2` pair, and viewport.
#[allow(clippy::too_many_arguments)]
pub fn compute_analysis(
    active_expr: Option<&CompiledExpr>,
    f1_visible: Option<&CompiledExpr>,
    f2_visible: Option<&CompiledExpr>,
    polar_mode: bool,
    x_min: Q16,
    x_max: Q16,
    y_min: Q16,
    y_max: Q16,
    trace_x: Q16,
    int_a: Q16,
    int_b: Q16,
    a: Q16,
    b: Q16,
    c: Q16,
) -> AnalysisSummary {
    let mut sum = AnalysisSummary::default();
    let y_span = (y_max - y_min).abs().max(ONE);

    if let Some(expr) = active_expr {
        if polar_mode {
            let r = expr.eval(EvalEnv::polar(trace_x, a, b, c));
            sum.trace_y = r;
            if let Some(rv) = r {
                if let (Some(px), Some(py)) = (q_mul(rv, q_cos(trace_x)), q_mul(rv, q_sin(trace_x))) {
                    sum.trace_polar_xy = Some((px, py));
                }
            }
            // dr/dt at trace_x
            sum.trace_deriv = numerical_derivative(expr, trace_x, a, b, c);
            // Polar area: 0.5 * ∫ r(t)^2 dt
            sum.integral = definite_integral(expr, int_a, int_b, a, b, c, true);
        } else {
            sum.trace_y = expr.eval(EvalEnv::cartesian(trace_x, a, b, c));
            sum.trace_deriv = numerical_derivative(expr, trace_x, a, b, c);
            sum.integral = definite_integral(expr, int_a, int_b, a, b, c, false);
            sum.roots = find_roots(expr, x_min, x_max, y_span, a, b, c);
            sum.extrema = find_extrema(expr, x_min, x_max, y_span, a, b, c);
        }
    }

    if !polar_mode {
        if let (Some(e1), Some(e2)) = (f1_visible, f2_visible) {
            sum.intersections = find_intersections(e1, e2, x_min, x_max, y_span, a, b, c);
        }
    }

    sum
}
