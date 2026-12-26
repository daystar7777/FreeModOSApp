//! Pure-integer unified Chart Geometry builder (`ChartScene`) and high-res `RgbaImage`
//! rasterizer for all 6 visualization modes (`Bar`, `Line`, `Scatter + Regression`,
//! `Histogram`, `Box Plot`, `Heatmap`). Zero floating-point arithmetic.

use alloc::{format, string::String, vec::Vec};
use gui_core::{Font8x16, Rect};
use studio_io::RgbaImage;

use crate::data::Cell;
use crate::fixed::{
    axis_ticks, fmt_axis_tick, fmt_q2_compact, fmt_signed_milli, map_linear, nice_axis_bounds,
    SCALE,
};
use crate::model::{ChartKind, DataPlotDoc};
use crate::stats::{compute_histogram, ColumnStats};

#[derive(Debug, Clone)]
pub struct BarItem {
    pub rect: Rect,
    pub color: (u8, u8, u8),
    pub value_label: String,
    pub row_idx: usize,
}

#[derive(Debug, Clone)]
pub struct LineSeries {
    pub color: (u8, u8, u8),
    pub points: Vec<(i32, i32, String, usize)>,
}

#[derive(Debug, Clone)]
pub struct ScatterPt {
    pub x: i32,
    pub y: i32,
    pub color: (u8, u8, u8),
    pub label: String,
    pub row_idx: usize,
}

#[derive(Debug, Clone)]
pub struct HistBar {
    pub rect: Rect,
    pub color: (u8, u8, u8),
    pub count: usize,
}

#[derive(Debug, Clone)]
pub struct BoxItem {
    pub cx: i32,
    pub half_w: i32,
    pub y_q1: i32,
    pub y_med: i32,
    pub y_q3: i32,
    pub y_wlo: i32,
    pub y_whi: i32,
    pub outliers_y: Vec<i32>,
    pub color: (u8, u8, u8),
    pub med_label: String,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct HeatCell {
    pub rect: Rect,
    pub bg: (u8, u8, u8),
    pub dark_text: bool,
    pub text: String,
    pub row_idx: usize,
}

#[derive(Debug, Clone)]
pub enum ChartBody {
    Bars {
        items: Vec<BarItem>,
        zero_y: i32,
        trend: Option<(i32, i32, i32, i32)>,
    },
    Lines {
        series: Vec<LineSeries>,
        trend: Option<(i32, i32, i32, i32)>,
    },
    Scatter {
        points: Vec<ScatterPt>,
        trend: Option<(i32, i32, i32, i32)>,
    },
    Histogram {
        bars: Vec<HistBar>,
    },
    BoxPlots {
        boxes: Vec<BoxItem>,
    },
    Heatmap {
        cells: Vec<HeatCell>,
        row_labels: Vec<(i32, String)>,
        col_labels: Vec<(i32, String)>,
    },
}

#[derive(Debug, Clone)]
pub struct ChartScene {
    pub plot_rect: Rect,
    pub title: String,
    pub subtitle: String,
    pub legend: Vec<(String, (u8, u8, u8), bool)>,
    pub y_ticks: Vec<(i32, String)>,
    pub x_ticks: Vec<(i32, String)>,
    pub trend_color: (u8, u8, u8),
    pub selected_row: usize,
    pub show_grid: bool,
    pub show_labels: bool,
    pub body: ChartBody,
}

/// Build the pure-integer geometry for the active chart inside `card_rect`.
pub fn build_chart_scene(doc: &DataPlotDoc, card_rect: Rect) -> ChartScene {
    let title = doc.table.title.clone();
    let pal = doc.palette;
    let trend_color = pal.trend_rgb();
    let y_name = doc.col_name(doc.y_col);
    let y2_name = doc.col_name(doc.y2_col);
    let x_name = doc.col_name(doc.x_col);
    let has_y2 = doc.has_distinct_y2();

    let left_pad = match doc.chart_kind {
        ChartKind::Heatmap => 56,
        _ => 52,
    };
    let top_pad = 38;
    let right_pad = 16;
    let bottom_pad = 28;
    let plot_rect = Rect::new(
        card_rect.left + left_pad,
        card_rect.top + top_pad,
        (card_rect.right - right_pad).max(card_rect.left + left_pad + 40),
        (card_rect.bottom - bottom_pad).max(card_rect.top + top_pad + 40),
    );

    let mut legend: Vec<(String, (u8, u8, u8), bool)> = Vec::new();
    let mut y_ticks: Vec<(i32, String)> = Vec::new();
    let mut x_ticks: Vec<(i32, String)> = Vec::new();

    let subtitle = match doc.chart_kind {
        ChartKind::Bar | ChartKind::Line => {
            if has_y2 {
                format!("{} · {} & {} vs {}", doc.chart_kind.short_label(), y_name, y2_name, x_name)
            } else {
                format!("{} · {} vs {}", doc.chart_kind.short_label(), y_name, x_name)
            }
        }
        ChartKind::Scatter => {
            if let Some(reg) = doc.active_regression() {
                format!(
                    "Scatter · {} vs {} (r={})",
                    y_name,
                    x_name,
                    fmt_signed_milli(reg.pearson_r_milli)
                )
            } else {
                format!("Scatter · {} vs {}", y_name, x_name)
            }
        }
        ChartKind::Histogram => format!("Histogram · {} ({} bins)", y_name, doc.hist_bins),
        ChartKind::BoxPlot => String::from("Box Plot · Numeric Column Quartiles (Q1/Med/Q3)"),
        ChartKind::Heatmap => String::from("Heatmap · Normalized Feature Intensity Matrix"),
    };

    let body = match doc.chart_kind {
        ChartKind::Bar => {
            let n = doc.table.row_count().min(20);
            let mut min_v = 0i64;
            let mut max_v = 0i64;
            let mut any = false;
            for ri in 0..n {
                if let Some(Cell::Num(v)) = doc.table.rows[ri].get(doc.y_col) {
                    if !any {
                        min_v = *v;
                        max_v = *v;
                        any = true;
                    } else {
                        min_v = min_v.min(*v);
                        max_v = max_v.max(*v);
                    }
                }
                if has_y2 {
                    if let Some(Cell::Num(v)) = doc.table.rows[ri].get(doc.y2_col) {
                        min_v = min_v.min(*v);
                        max_v = max_v.max(*v);
                    }
                }
            }
            let (ax_min, ax_max, step) = nice_axis_bounds(min_v, max_v, true, 5);
            for tv in axis_ticks(ax_min, ax_max, step) {
                let py = map_linear(tv, ax_min, ax_max, plot_rect.bottom, plot_rect.top);
                y_ticks.push((py, fmt_axis_tick(tv)));
            }
            let zero_y = map_linear(0, ax_min, ax_max, plot_rect.bottom, plot_rect.top);

            legend.push((String::from(y_name), pal.series_rgb(0), false));
            if has_y2 {
                legend.push((String::from(y2_name), pal.series_rgb(1), false));
            }

            let mut items = Vec::new();
            let mut y1_centers: Vec<(i32, i64)> = Vec::new();
            let slot_w = if n > 0 { plot_rect.width() / (n as i32) } else { 20 };
            let label_stride = compute_label_stride(n, plot_rect.width(), 44);

            for ri in 0..n {
                let slot_l = plot_rect.left + (ri as i32 * plot_rect.width()) / (n as i32);
                let slot_r = plot_rect.left + (((ri + 1) as i32) * plot_rect.width()) / (n as i32);
                let cx = (slot_l + slot_r) / 2;
                if ri % label_stride == 0 || ri + 1 == n {
                    x_ticks.push((cx, doc.table.x_label(doc.x_col, ri)));
                }
                let pad = (slot_w / 7).clamp(2, 8);
                let inner_l = slot_l + pad;
                let inner_w = (slot_r - slot_l - 2 * pad).max(4);

                if has_y2 {
                    let gap = 2.min(inner_w / 4);
                    let bw = ((inner_w - gap) / 2).max(2);
                    if let Some(Cell::Num(v)) = doc.table.rows[ri].get(doc.y_col) {
                        let py = map_linear(*v, ax_min, ax_max, plot_rect.bottom, plot_rect.top);
                        let top = py.min(zero_y);
                        let bot = py.max(zero_y).max(top + 2);
                        items.push(BarItem {
                            rect: Rect::new(inner_l, top, inner_l + bw, bot),
                            color: pal.series_rgb(0),
                            value_label: fmt_axis_tick(*v),
                            row_idx: ri,
                        });
                        y1_centers.push((inner_l + bw / 2, *v));
                    }
                    if let Some(Cell::Num(v2)) = doc.table.rows[ri].get(doc.y2_col) {
                        let py = map_linear(*v2, ax_min, ax_max, plot_rect.bottom, plot_rect.top);
                        let top = py.min(zero_y);
                        let bot = py.max(zero_y).max(top + 2);
                        let x2 = inner_l + bw + gap;
                        items.push(BarItem {
                            rect: Rect::new(x2, top, x2 + bw, bot),
                            color: pal.series_rgb(1),
                            value_label: fmt_axis_tick(*v2),
                            row_idx: ri,
                        });
                    }
                } else if let Some(Cell::Num(v)) = doc.table.rows[ri].get(doc.y_col) {
                    let py = map_linear(*v, ax_min, ax_max, plot_rect.bottom, plot_rect.top);
                    let top = py.min(zero_y);
                    let bot = py.max(zero_y).max(top + 2);
                    items.push(BarItem {
                        rect: Rect::new(inner_l, top, inner_l + inner_w, bot),
                        color: pal.series_rgb(ri % 3),
                        value_label: fmt_axis_tick(*v),
                        row_idx: ri,
                    });
                    y1_centers.push((cx, *v));
                }
            }

            let trend = if doc.show_trendline && y1_centers.len() >= 2 {
                let xs_idx: Vec<i64> = (0..y1_centers.len())
                    .map(|i| ((i as i64) + 1) * SCALE)
                    .collect();
                let ys_val: Vec<i64> = y1_centers.iter().map(|p| p.1).collect();
                if let Some(reg) = crate::stats::RegressionStats::compute(&xs_idx, &ys_val) {
                    legend.push((String::from("OLS Trend"), trend_color, true));
                    let x0_px = y1_centers[0].0;
                    let x1_px = y1_centers[y1_centers.len() - 1].0;
                    let y0_val = reg.predict_y(SCALE);
                    let y1_val = reg.predict_y((y1_centers.len() as i64) * SCALE);
                    let y0_px = map_linear(y0_val, ax_min, ax_max, plot_rect.bottom, plot_rect.top)
                        .clamp(plot_rect.top, plot_rect.bottom);
                    let y1_px = map_linear(y1_val, ax_min, ax_max, plot_rect.bottom, plot_rect.top)
                        .clamp(plot_rect.top, plot_rect.bottom);
                    Some((x0_px, y0_px, x1_px, y1_px))
                } else {
                    None
                }
            } else {
                None
            };

            ChartBody::Bars {
                items,
                zero_y,
                trend,
            }
        }
        ChartKind::Line => {
            let n = doc.table.row_count();
            let mut vals: Vec<i64> = doc.table.column_values(doc.y_col);
            if has_y2 {
                vals.extend(doc.table.column_values(doc.y2_col));
            }
            let min_v = vals.iter().copied().min().unwrap_or(0);
            let max_v = vals.iter().copied().max().unwrap_or(1000);
            let (ax_min, ax_max, step) = nice_axis_bounds(min_v, max_v, false, 5);
            for tv in axis_ticks(ax_min, ax_max, step) {
                let py = map_linear(tv, ax_min, ax_max, plot_rect.bottom, plot_rect.top);
                y_ticks.push((py, fmt_axis_tick(tv)));
            }

            let label_stride = compute_label_stride(n, plot_rect.width(), 46);
            let x_for_row = |ri: usize| -> i32 {
                if n <= 1 {
                    (plot_rect.left + plot_rect.right) / 2
                } else {
                    let pad = 12;
                    let l = plot_rect.left + pad;
                    let r = plot_rect.right - pad;
                    l + ((ri as i32) * (r - l)) / ((n - 1) as i32)
                }
            };
            for ri in 0..n {
                if ri % label_stride == 0 || ri + 1 == n {
                    x_ticks.push((x_for_row(ri), doc.table.x_label(doc.x_col, ri)));
                }
            }

            let mut series = Vec::new();
            let mut s1_pts = Vec::new();
            let mut y1_idx_xs = Vec::new();
            let mut y1_vals = Vec::new();
            for ri in 0..n {
                if let Some(Cell::Num(v)) = doc.table.rows[ri].get(doc.y_col) {
                    let px = x_for_row(ri);
                    let py = map_linear(*v, ax_min, ax_max, plot_rect.bottom, plot_rect.top);
                    s1_pts.push((px, py, fmt_axis_tick(*v), ri));
                    y1_idx_xs.push(((ri as i64) + 1) * SCALE);
                    y1_vals.push(*v);
                }
            }
            legend.push((String::from(y_name), pal.series_rgb(0), false));
            series.push(LineSeries {
                color: pal.series_rgb(0),
                points: s1_pts,
            });

            if has_y2 {
                let mut s2_pts = Vec::new();
                for ri in 0..n {
                    if let Some(Cell::Num(v)) = doc.table.rows[ri].get(doc.y2_col) {
                        let px = x_for_row(ri);
                        let py = map_linear(*v, ax_min, ax_max, plot_rect.bottom, plot_rect.top);
                        s2_pts.push((px, py, fmt_axis_tick(*v), ri));
                    }
                }
                legend.push((String::from(y2_name), pal.series_rgb(1), false));
                series.push(LineSeries {
                    color: pal.series_rgb(1),
                    points: s2_pts,
                });
            }

            let trend = if doc.show_trendline && y1_idx_xs.len() >= 2 {
                if let Some(reg) = crate::stats::RegressionStats::compute(&y1_idx_xs, &y1_vals) {
                    legend.push((String::from("OLS Trend"), trend_color, true));
                    let x0_px = x_for_row(0);
                    let x1_px = x_for_row(n.saturating_sub(1));
                    let y0_px = map_linear(
                        reg.predict_y(SCALE),
                        ax_min,
                        ax_max,
                        plot_rect.bottom,
                        plot_rect.top,
                    )
                    .clamp(plot_rect.top, plot_rect.bottom);
                    let y1_px = map_linear(
                        reg.predict_y((n as i64) * SCALE),
                        ax_min,
                        ax_max,
                        plot_rect.bottom,
                        plot_rect.top,
                    )
                    .clamp(plot_rect.top, plot_rect.bottom);
                    Some((x0_px, y0_px, x1_px, y1_px))
                } else {
                    None
                }
            } else {
                None
            };

            ChartBody::Lines { series, trend }
        }
        ChartKind::Scatter => {
            let pairs = doc.table.paired_xy(doc.x_col, doc.y_col);
            let min_x = pairs.iter().map(|p| p.0).min().unwrap_or(0);
            let max_x = pairs.iter().map(|p| p.0).max().unwrap_or(1000);
            let min_y = pairs.iter().map(|p| p.1).min().unwrap_or(0);
            let max_y = pairs.iter().map(|p| p.1).max().unwrap_or(1000);

            let (x_min, x_max, x_step) = nice_axis_bounds(min_x, max_x, false, 5);
            let (y_min, y_max, y_step) = nice_axis_bounds(min_y, max_y, false, 5);

            for tv in axis_ticks(y_min, y_max, y_step) {
                let py = map_linear(tv, y_min, y_max, plot_rect.bottom, plot_rect.top);
                y_ticks.push((py, fmt_axis_tick(tv)));
            }
            for tv in axis_ticks(x_min, x_max, x_step) {
                let px = map_linear(tv, x_min, x_max, plot_rect.left + 8, plot_rect.right - 8);
                x_ticks.push((px, fmt_axis_tick(tv)));
            }

            legend.push((format!("{} vs {}", y_name, x_name), pal.series_rgb(0), false));
            let mut points = Vec::with_capacity(pairs.len());
            for (xv, yv, ri) in &pairs {
                let px = map_linear(*xv, x_min, x_max, plot_rect.left + 8, plot_rect.right - 8);
                let py = map_linear(*yv, y_min, y_max, plot_rect.bottom, plot_rect.top);
                points.push(ScatterPt {
                    x: px,
                    y: py,
                    color: pal.series_rgb(0),
                    label: fmt_axis_tick(*yv),
                    row_idx: *ri,
                });
            }

            let trend = if doc.show_trendline {
                if let Some(reg) = doc.active_regression() {
                    legend.push((reg.equation_string(), trend_color, true));
                    let x0_px =
                        map_linear(min_x, x_min, x_max, plot_rect.left + 8, plot_rect.right - 8);
                    let x1_px =
                        map_linear(max_x, x_min, x_max, plot_rect.left + 8, plot_rect.right - 8);
                    let y0_px = map_linear(
                        reg.predict_y(min_x),
                        y_min,
                        y_max,
                        plot_rect.bottom,
                        plot_rect.top,
                    )
                    .clamp(plot_rect.top, plot_rect.bottom);
                    let y1_px = map_linear(
                        reg.predict_y(max_x),
                        y_min,
                        y_max,
                        plot_rect.bottom,
                        plot_rect.top,
                    )
                    .clamp(plot_rect.top, plot_rect.bottom);
                    Some((x0_px, y0_px, x1_px, y1_px))
                } else {
                    None
                }
            } else {
                None
            };

            ChartBody::Scatter { points, trend }
        }
        ChartKind::Histogram => {
            let vals = doc.table.column_values(doc.y_col);
            let bins = compute_histogram(&vals, doc.hist_bins);
            let max_c = bins.iter().map(|b| b.count).max().unwrap_or(1).max(1) as i64;
            let (ax_min, ax_max, step) = nice_axis_bounds(0, max_c * SCALE, true, 4);
            for tv in axis_ticks(ax_min, ax_max, step) {
                let py = map_linear(tv, ax_min, ax_max, plot_rect.bottom, plot_rect.top);
                y_ticks.push((py, fmt_axis_tick(tv)));
            }
            legend.push((format!("{} Freq", y_name), pal.series_rgb(0), false));

            let mut bars = Vec::with_capacity(bins.len());
            let k = bins.len().max(1);
            for (bi, b) in bins.iter().enumerate() {
                let bl = plot_rect.left + (bi as i32 * plot_rect.width()) / (k as i32) + 3;
                let br = plot_rect.left + (((bi + 1) as i32) * plot_rect.width()) / (k as i32) - 3;
                let py = map_linear(
                    (b.count as i64) * SCALE,
                    ax_min,
                    ax_max,
                    plot_rect.bottom,
                    plot_rect.top,
                );
                let cx = (bl + br) / 2;
                x_ticks.push((cx, fmt_axis_tick((b.lo_q2 + b.hi_q2) / 2)));
                bars.push(HistBar {
                    rect: Rect::new(bl, py, br.max(bl + 2), plot_rect.bottom),
                    color: pal.series_rgb(bi % 3),
                    count: b.count,
                });
            }
            ChartBody::Histogram { bars }
        }
        ChartKind::BoxPlot => {
            let num_cols: Vec<usize> = doc.table.numeric_columns().into_iter().take(5).collect();
            let mut col_stats: Vec<(usize, ColumnStats)> = Vec::new();
            let mut g_min = i64::MAX;
            let mut g_max = i64::MIN;
            for &ci in &num_cols {
                let vals = doc.table.column_values(ci);
                if let Some(st) = ColumnStats::compute(&vals) {
                    g_min = g_min.min(st.min);
                    g_max = g_max.max(st.max);
                    col_stats.push((ci, st));
                }
            }
            if col_stats.is_empty() {
                g_min = 0;
                g_max = 1000;
            }
            let (ax_min, ax_max, step) = nice_axis_bounds(g_min, g_max, false, 5);
            for tv in axis_ticks(ax_min, ax_max, step) {
                let py = map_linear(tv, ax_min, ax_max, plot_rect.bottom, plot_rect.top);
                y_ticks.push((py, fmt_axis_tick(tv)));
            }
            legend.push((String::from("IQR Box (Q1-Q3)"), pal.series_rgb(0), false));
            legend.push((String::from("Median"), trend_color, false));

            let m = col_stats.len().max(1);
            let slot_w = plot_rect.width() / (m as i32);
            let half_w = (slot_w / 4).clamp(10, 26);
            let mut boxes = Vec::with_capacity(col_stats.len());
            for (bi, (ci, st)) in col_stats.iter().enumerate() {
                let cx = plot_rect.left + (bi as i32 * plot_rect.width() + plot_rect.width() / 2) / (m as i32);
                let col_lbl = String::from(doc.col_name(*ci));
                x_ticks.push((cx, col_lbl.clone()));
                let map_y = |v: i64| map_linear(v, ax_min, ax_max, plot_rect.bottom, plot_rect.top);
                let outliers_y: Vec<i32> = st.outliers.iter().map(|&v| map_y(v)).collect();
                boxes.push(BoxItem {
                    cx,
                    half_w,
                    y_q1: map_y(st.q1),
                    y_med: map_y(st.median),
                    y_q3: map_y(st.q3),
                    y_wlo: map_y(st.whisker_low),
                    y_whi: map_y(st.whisker_high),
                    outliers_y,
                    color: pal.series_rgb(bi),
                    med_label: fmt_axis_tick(st.median),
                    is_active: *ci == doc.y_col,
                });
            }
            ChartBody::BoxPlots { boxes }
        }
        ChartKind::Heatmap => {
            let num_cols: Vec<usize> = doc.table.numeric_columns().into_iter().take(6).collect();
            let max_rows = doc.table.row_count().min(12);
            let cols_n = num_cols.len();
            let mut cells = Vec::new();
            let mut row_labels = Vec::new();
            let mut col_labels = Vec::new();

            if cols_n > 0 && max_rows > 0 {
                // Compute per-column min/max AND check whether global scale is comparable
                let mut col_minmax: Vec<(i64, i64)> = Vec::with_capacity(cols_n);
                let mut g_min = i64::MAX;
                let mut g_max = i64::MIN;
                for &ci in &num_cols {
                    let mut cmin = i64::MAX;
                    let mut cmax = i64::MIN;
                    for ri in 0..max_rows {
                        if let Some(Cell::Num(v)) = doc.table.rows[ri].get(ci) {
                            cmin = cmin.min(*v);
                            cmax = cmax.max(*v);
                            g_min = g_min.min(*v);
                            g_max = g_max.max(*v);
                        }
                    }
                    if cmin > cmax {
                        cmin = 0;
                        cmax = 100;
                    }
                    col_minmax.push((cmin, cmax));
                }
                let max_col_span = col_minmax
                    .iter()
                    .map(|(a, b)| (*b as i128 - *a as i128).max(1))
                    .max()
                    .unwrap_or(1);
                let min_col_span = col_minmax
                    .iter()
                    .map(|(a, b)| (*b as i128 - *a as i128).max(1))
                    .min()
                    .unwrap_or(1);
                let use_global = max_col_span <= min_col_span.saturating_mul(4);

                legend.push((String::from("Low"), pal.heatmap_rgb(100), false));
                legend.push((String::from("Mid"), pal.heatmap_rgb(550), false));
                legend.push((String::from("High"), pal.heatmap_rgb(950), false));

                for (ci_pos, &ci) in num_cols.iter().enumerate() {
                    let x0 = plot_rect.left + (ci_pos as i32 * plot_rect.width()) / (cols_n as i32);
                    let x1 =
                        plot_rect.left + (((ci_pos + 1) as i32) * plot_rect.width()) / (cols_n as i32);
                    col_labels.push(((x0 + x1) / 2, String::from(doc.col_name(ci))));
                }
                for ri in 0..max_rows {
                    let y0 =
                        plot_rect.top + (ri as i32 * plot_rect.height()) / (max_rows as i32);
                    let y1 = plot_rect.top
                        + (((ri + 1) as i32) * plot_rect.height()) / (max_rows as i32);
                    row_labels.push(((y0 + y1) / 2, doc.table.x_label(doc.x_col, ri)));
                    for (ci_pos, &ci) in num_cols.iter().enumerate() {
                        let x0 = plot_rect.left
                            + (ci_pos as i32 * plot_rect.width()) / (cols_n as i32);
                        let x1 = plot_rect.left
                            + (((ci_pos + 1) as i32) * plot_rect.width()) / (cols_n as i32);
                        let (lo, hi) = if use_global {
                            (g_min, g_max)
                        } else {
                            col_minmax[ci_pos]
                        };
                        let val_opt = doc.table.rows[ri].get(ci).and_then(Cell::as_num);
                        let (t_milli, txt) = match val_opt {
                            Some(v) => {
                                let span = (hi as i128 - lo as i128).max(1);
                                let t = (((v as i128 - lo as i128) * 1000) / span)
                                    .clamp(0, 1000) as i32;
                                (t, fmt_q2_compact(v))
                            }
                            None => (0, String::from("-")),
                        };
                        let bg = pal.heatmap_rgb(t_milli);
                        // Pure-integer perceived luminance (0..255)
                        let lum = (bg.0 as u32 * 299 + bg.1 as u32 * 587 + bg.2 as u32 * 114) / 1000;
                        cells.push(HeatCell {
                            rect: Rect::new(x0 + 1, y0 + 1, (x1 - 1).max(x0 + 2), (y1 - 1).max(y0 + 2)),
                            bg,
                            dark_text: lum > 145,
                            text: txt,
                            row_idx: ri,
                        });
                    }
                }
            }
            ChartBody::Heatmap {
                cells,
                row_labels,
                col_labels,
            }
        }
    };

    ChartScene {
        plot_rect,
        title,
        subtitle,
        legend,
        y_ticks,
        x_ticks,
        trend_color,
        selected_row: doc.selected_row,
        show_grid: doc.show_grid,
        show_labels: doc.show_labels,
        body,
    }
}

fn compute_label_stride(n: usize, width: i32, min_px_per_label: i32) -> usize {
    if n <= 1 {
        return 1;
    }
    let max_labels = (width / min_px_per_label).max(2) as usize;
    if n <= max_labels {
        1
    } else {
        n.div_ceil(max_labels)
    }
}

/// Hit-test a pointer click inside the chart card to select the corresponding table row.
pub fn hit_chart_row(scene: &ChartScene, px: i32, py: i32) -> Option<usize> {
    if !scene.plot_rect.contains_point(px, py) {
        return None;
    }
    match &scene.body {
        ChartBody::Bars { items, .. } => {
            for b in items {
                if b.rect.contains_point(px, py) {
                    return Some(b.row_idx);
                }
            }
            // Fall back to nearest bar horizontally
            items
                .iter()
                .min_by_key(|b| ((b.rect.left + b.rect.right) / 2 - px).abs())
                .map(|b| b.row_idx)
        }
        ChartBody::Lines { series, .. } => series
            .first()
            .and_then(|s| {
                s.points
                    .iter()
                    .min_by_key(|p| {
                        let dx = p.0 - px;
                        let dy = p.1 - py;
                        dx * dx + dy * dy
                    })
                    .map(|p| p.3)
            }),
        ChartBody::Scatter { points, .. } => points
            .iter()
            .min_by_key(|p| {
                let dx = p.x - px;
                let dy = p.y - py;
                dx * dx + dy * dy
            })
            .map(|p| p.row_idx),
        ChartBody::Heatmap { cells, .. } => cells
            .iter()
            .find(|c| c.rect.contains_point(px, py))
            .or_else(|| {
                cells.iter().min_by_key(|c| {
                    let dx = (c.rect.left + c.rect.right) / 2 - px;
                    let dy = (c.rect.top + c.rect.bottom) / 2 - py;
                    dx * dx + dy * dy
                })
            })
            .map(|c| c.row_idx),
        ChartBody::Histogram { .. } | ChartBody::BoxPlots { .. } => None,
    }
}

// ============================================================================
// Pure-Integer High-Res `RgbaImage` Chart Rasterizer (PNG / PDF / Host Tests)
// ============================================================================

const BG_OUTER: u32 = RgbaImage::pack(14, 21, 33, 255);
const BG_CARD: u32 = RgbaImage::pack(22, 33, 50, 255);
const BG_PLOT: u32 = RgbaImage::pack(16, 25, 39, 255);
const BORDER_CARD: u32 = RgbaImage::pack(54, 74, 98, 255);
const GRID_COL: u32 = RgbaImage::pack(38, 54, 76, 255);
const AXIS_COL: u32 = RgbaImage::pack(96, 120, 148, 255);
const TEXT_HI: u32 = RgbaImage::pack(240, 246, 252, 255);
const TEXT_MUTED: u32 = RgbaImage::pack(156, 178, 202, 255);
const TEXT_DARK: u32 = RgbaImage::pack(15, 23, 42, 255);

#[inline]
fn pack_rgb(rgb: (u8, u8, u8)) -> u32 {
    RgbaImage::pack(rgb.0, rgb.1, rgb.2, 255)
}

#[inline]
fn pack_rgba(rgb: (u8, u8, u8), a: u8) -> u32 {
    RgbaImage::pack(rgb.0, rgb.1, rgb.2, a)
}

fn blend_px(img: &mut RgbaImage, x: i32, y: i32, argb: u32) {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 {
        return;
    }
    let (sr, sg, sb, sa) = RgbaImage::unpack(argb);
    if sa == 0 {
        return;
    }
    if sa == 255 {
        img.set(x as u32, y as u32, argb);
        return;
    }
    let dst = img.get(x as u32, y as u32);
    let (dr, dg, db, _) = RgbaImage::unpack(dst);
    let a = sa as u32;
    let inv = 255 - a;
    let nr = ((sr as u32 * a + dr as u32 * inv + 127) / 255) as u8;
    let ng = ((sg as u32 * a + dg as u32 * inv + 127) / 255) as u8;
    let nb = ((sb as u32 * a + db as u32 * inv + 127) / 255) as u8;
    img.set(x as u32, y as u32, RgbaImage::pack(nr, ng, nb, 255));
}

fn fill_rect_img(img: &mut RgbaImage, rect: Rect, argb: u32) {
    let x0 = rect.left.max(0);
    let y0 = rect.top.max(0);
    let x1 = rect.right.min(img.width as i32);
    let y1 = rect.bottom.min(img.height as i32);
    for y in y0..y1 {
        for x in x0..x1 {
            blend_px(img, x, y, argb);
        }
    }
}

fn stroke_rect_img(img: &mut RgbaImage, rect: Rect, argb: u32) {
    fill_rect_img(img, Rect::new(rect.left, rect.top, rect.right, rect.top + 1), argb);
    fill_rect_img(img, Rect::new(rect.left, rect.bottom - 1, rect.right, rect.bottom), argb);
    fill_rect_img(img, Rect::new(rect.left, rect.top, rect.left + 1, rect.bottom), argb);
    fill_rect_img(img, Rect::new(rect.right - 1, rect.top, rect.right, rect.bottom), argb);
}

fn fill_circle_img(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, argb: u32) {
    let r2 = r * r;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r2 {
                blend_px(img, cx + dx, cy + dy, argb);
            }
        }
    }
}

fn draw_line_img(
    img: &mut RgbaImage,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    argb: u32,
    thickness: i32,
    dashed: bool,
) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut step = 0i32;
    let rad = (thickness - 1).max(0);
    loop {
        if !dashed || (step % 10) < 6 {
            for oy in -rad..=rad {
                for ox in -rad..=rad {
                    if ox * ox + oy * oy <= rad * rad + rad {
                        blend_px(img, x0 + ox, y0 + oy, argb);
                    }
                }
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
        step += 1;
        if step > 4096 {
            break;
        }
    }
}

/// Draw crisp embedded 8x16 ASCII text into `RgbaImage`, clipped cleanly to `max_w`.
fn draw_text_img(img: &mut RgbaImage, x: i32, y: i32, text: &str, argb: u32, max_w: i32) {
    let font = Font8x16::embedded();
    let max_chars = (max_w / 8).max(0) as usize;
    let mut pen_x = x;
    let mut count = 0usize;
    for ch in text.chars() {
        if count >= max_chars {
            break;
        }
        let code = if ch.is_ascii() { ch as u8 } else { b'?' };
        let glyph = font.glyph(code);
        for (row, &bits) in glyph.iter().enumerate() {
            let py = y + row as i32;
            for col in 0..8 {
                if (bits & (0x80 >> col)) != 0 {
                    blend_px(img, pen_x + col, py, argb);
                }
            }
        }
        pen_x += 8;
        count += 1;
    }
}

/// Render any of the 6 charts into a crisp standalone `RgbaImage` (`width x height`).
pub fn render_chart_rgba(doc: &DataPlotDoc, width: u32, height: u32) -> RgbaImage {
    let w = width.clamp(320, 1600);
    let h = height.clamp(220, 1200);
    let mut img = RgbaImage::new(w, h, BG_OUTER).expect("valid chart dimensions");
    let card = Rect::new(12, 12, w as i32 - 12, h as i32 - 12);
    fill_rect_img(&mut img, card, BG_CARD);
    stroke_rect_img(&mut img, card, BORDER_CARD);

    // Reserve footer strip for live stats summary
    let chart_card = Rect::new(card.left, card.top, card.right, card.bottom - 26);
    let scene = build_chart_scene(doc, chart_card);

    // Header title & subtitle
    draw_text_img(
        &mut img,
        chart_card.left + 12,
        chart_card.top + 6,
        &scene.title,
        TEXT_HI,
        chart_card.width() / 2,
    );
    draw_text_img(
        &mut img,
        chart_card.left + 12,
        chart_card.top + 22,
        &scene.subtitle,
        TEXT_MUTED,
        chart_card.width() - 24,
    );

    // Legend (top-right)
    let mut lx = chart_card.right - 12;
    for (lbl, rgb, dashed) in scene.legend.iter().rev() {
        let lw = (lbl.len().min(18) as i32) * 8 + 18;
        lx -= lw + 8;
        if lx < chart_card.left + chart_card.width() / 2 {
            break;
        }
        let ly = chart_card.top + 12;
        if *dashed {
            draw_line_img(&mut img, lx, ly + 2, lx + 12, ly + 2, pack_rgb(*rgb), 2, true);
        } else {
            fill_rect_img(&mut img, Rect::from_xywh(lx, ly - 2, 10, 10), pack_rgb(*rgb));
        }
        draw_text_img(&mut img, lx + 14, ly - 5, lbl, TEXT_HI, lw - 14);
    }

    // Plot area background
    let pr = scene.plot_rect;
    fill_rect_img(&mut img, pr, BG_PLOT);

    // Gridlines & Y ticks
    for (py, lbl) in &scene.y_ticks {
        if scene.show_grid {
            draw_line_img(&mut img, pr.left, *py, pr.right, *py, GRID_COL, 1, false);
        }
        let tw = (lbl.len().min(6) as i32) * 8;
        draw_text_img(
            &mut img,
            (pr.left - tw - 6).max(chart_card.left + 2),
            *py - 7,
            lbl,
            TEXT_MUTED,
            pr.left - chart_card.left - 4,
        );
    }

    // Axes frame
    draw_line_img(&mut img, pr.left, pr.top, pr.left, pr.bottom, AXIS_COL, 1, false);
    draw_line_img(&mut img, pr.left, pr.bottom, pr.right, pr.bottom, AXIS_COL, 1, false);

    // Chart body
    match &scene.body {
        ChartBody::Bars { items, zero_y, trend } => {
            draw_line_img(&mut img, pr.left, *zero_y, pr.right, *zero_y, AXIS_COL, 1, false);
            for b in items {
                fill_rect_img(&mut img, b.rect, pack_rgb(b.color));
                if b.row_idx == scene.selected_row {
                    stroke_rect_img(&mut img, b.rect, TEXT_HI);
                }
                if scene.show_labels {
                    let lw = (b.value_label.len() as i32) * 8;
                    let tx = (b.rect.left + b.rect.right - lw) / 2;
                    draw_text_img(&mut img, tx, (b.rect.top - 16).max(pr.top), &b.value_label, TEXT_HI, lw);
                }
            }
            if let Some((x0, y0, x1, y1)) = trend {
                draw_line_img(&mut img, *x0, *y0, *x1, *y1, pack_rgb(scene.trend_color), 2, true);
            }
        }
        ChartBody::Lines { series, trend } => {
            for s in series {
                let col = pack_rgb(s.color);
                for win in s.points.windows(2) {
                    draw_line_img(&mut img, win[0].0, win[0].1, win[1].0, win[1].1, col, 2, false);
                }
                for (px, py, lbl, ri) in &s.points {
                    let r = if *ri == scene.selected_row { 5 } else { 3 };
                    fill_circle_img(&mut img, *px, *py, r, col);
                    if *ri == scene.selected_row {
                        fill_circle_img(&mut img, *px, *py, 2, TEXT_HI);
                    }
                    if scene.show_labels {
                        draw_text_img(&mut img, *px - 12, (*py - 18).max(pr.top), lbl, TEXT_HI, 48);
                    }
                }
            }
            if let Some((x0, y0, x1, y1)) = trend {
                draw_line_img(&mut img, *x0, *y0, *x1, *y1, pack_rgb(scene.trend_color), 2, true);
            }
        }
        ChartBody::Scatter { points, trend } => {
            if let Some((x0, y0, x1, y1)) = trend {
                draw_line_img(&mut img, *x0, *y0, *x1, *y1, pack_rgb(scene.trend_color), 2, true);
            }
            for pt in points {
                let is_sel = pt.row_idx == scene.selected_row;
                if is_sel {
                    fill_circle_img(&mut img, pt.x, pt.y, 7, pack_rgba(scene.trend_color, 180));
                }
                fill_circle_img(&mut img, pt.x, pt.y, 4, pack_rgb(pt.color));
                if scene.show_labels {
                    draw_text_img(&mut img, pt.x + 6, (pt.y - 8).max(pr.top), &pt.label, TEXT_HI, 48);
                }
            }
        }
        ChartBody::Histogram { bars } => {
            for b in bars {
                fill_rect_img(&mut img, b.rect, pack_rgb(b.color));
                stroke_rect_img(&mut img, b.rect, BG_PLOT);
                if b.count > 0 {
                    let cs = format!("{}", b.count);
                    let tx = (b.rect.left + b.rect.right - (cs.len() as i32 * 8)) / 2;
                    draw_text_img(&mut img, tx, (b.rect.top - 16).max(pr.top), &cs, TEXT_HI, 32);
                }
            }
        }
        ChartBody::BoxPlots { boxes } => {
            for b in boxes {
                let col = pack_rgb(b.color);
                // Whiskers
                draw_line_img(&mut img, b.cx, b.y_whi, b.cx, b.y_q3, col, 2, false);
                draw_line_img(&mut img, b.cx, b.y_q1, b.cx, b.y_wlo, col, 2, false);
                draw_line_img(&mut img, b.cx - b.half_w / 2, b.y_whi, b.cx + b.half_w / 2, b.y_whi, col, 2, false);
                draw_line_img(&mut img, b.cx - b.half_w / 2, b.y_wlo, b.cx + b.half_w / 2, b.y_wlo, col, 2, false);
                // Q1..Q3 Box
                let top = b.y_q3.min(b.y_q1);
                let bot = b.y_q1.max(b.y_q3).max(top + 4);
                let box_r = Rect::new(b.cx - b.half_w, top, b.cx + b.half_w, bot);
                fill_rect_img(&mut img, box_r, pack_rgba(b.color, 110));
                stroke_rect_img(&mut img, box_r, if b.is_active { TEXT_HI } else { col });
                // Median line
                draw_line_img(
                    &mut img,
                    b.cx - b.half_w,
                    b.y_med,
                    b.cx + b.half_w,
                    b.y_med,
                    pack_rgb(scene.trend_color),
                    2,
                    false,
                );
                for &oy in &b.outliers_y {
                    fill_circle_img(&mut img, b.cx, oy, 3, pack_rgb(scene.trend_color));
                }
            }
        }
        ChartBody::Heatmap {
            cells,
            row_labels,
            col_labels,
        } => {
            for cell in cells {
                fill_rect_img(&mut img, cell.rect, pack_rgb(cell.bg));
                if cell.row_idx == scene.selected_row {
                    stroke_rect_img(&mut img, cell.rect, TEXT_HI);
                }
                if cell.rect.width() >= 30 && cell.rect.height() >= 16 {
                    let ink = if cell.dark_text { TEXT_DARK } else { TEXT_HI };
                    let tw = (cell.text.len().min(5) as i32) * 8;
                    let tx = cell.rect.left + ((cell.rect.width() - tw) / 2).max(2);
                    let ty = cell.rect.top + (cell.rect.height() - 16) / 2;
                    draw_text_img(&mut img, tx, ty, &cell.text, ink, cell.rect.width() - 4);
                }
            }
            for (ry, lbl) in row_labels {
                let tw = (lbl.len().min(6) as i32) * 8;
                draw_text_img(
                    &mut img,
                    (pr.left - tw - 4).max(chart_card.left + 2),
                    *ry - 8,
                    lbl,
                    TEXT_MUTED,
                    pr.left - chart_card.left - 4,
                );
            }
            for (cx, lbl) in col_labels {
                let tw = (lbl.len().min(9) as i32) * 8;
                draw_text_img(&mut img, *cx - tw / 2, pr.bottom + 6, lbl, TEXT_MUTED, 76);
            }
        }
    }

    // X ticks (non-heatmap)
    if !matches!(scene.body, ChartBody::Heatmap { .. }) {
        for (px, lbl) in &scene.x_ticks {
            draw_line_img(&mut img, *px, pr.bottom, *px, pr.bottom + 4, AXIS_COL, 1, false);
            let max_c = 7usize;
            let tw = (lbl.len().min(max_c) as i32) * 8;
            let tx = (*px - tw / 2).clamp(card.left + 4, card.right - tw - 4);
            draw_text_img(&mut img, tx, pr.bottom + 6, lbl, TEXT_MUTED, tw);
        }
    }

    // Stats Footer inside card
    let foot_y = card.bottom - 22;
    draw_line_img(&mut img, card.left + 8, foot_y - 4, card.right - 8, foot_y - 4, GRID_COL, 1, false);
    let stats_line = if let Some(st) = doc.active_y_stats() {
        let r_part = doc
            .active_regression()
            .map(|rg| format!(" | r={} | {}", fmt_signed_milli(rg.pearson_r_milli), rg.equation_string()))
            .unwrap_or_default();
        format!(
            "N={} | Mean={} | Med={} | SD={} | Min..Max={}..{}{}",
            st.count,
            fmt_q2_compact(st.mean),
            fmt_q2_compact(st.median),
            fmt_q2_compact(st.stddev),
            fmt_q2_compact(st.min),
            fmt_q2_compact(st.max),
            r_part
        )
    } else {
        String::from("DataPlot — FreeModOS Pure-Integer Analytics Studio")
    };
    draw_text_img(&mut img, card.left + 12, foot_y, &stats_line, TEXT_MUTED, card.width() - 24);

    img
}
