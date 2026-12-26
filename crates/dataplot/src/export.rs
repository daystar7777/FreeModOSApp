//! DataPlot industry-standard exporters & `.dataplot.json` lossless project codec:
//! - Publication Vector SVG (`/home/chart.svg`)
//! - High-Res Chart PNG (`/home/chart.png`) via `studio_io::encode_png`
//! - A4 Statistical Report PDF 1.4 (`/home/data_report.pdf`) via `studio_io::PdfDoc`
//! - Clean RFC-4180 CSV (`/home/data_export.csv`)
//! - Lossless `.dataplot.json` round-trip project codec

use alloc::{format, string::String, vec::Vec};
use gui_core::Rect;
use studio_io::{encode_png, escape_xml, PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::chart::{build_chart_scene, render_chart_rgba, ChartBody};
use crate::data::{parse_json, table_from_json_val, Cell, DataTable, JsonVal};
use crate::fixed::{fmt_milli, fmt_q2, fmt_q2_compact, fmt_signed_milli};
use crate::model::{ChartKind, ColorPalette, DataPlotDoc};

fn hex_rgb(rgb: (u8, u8, u8)) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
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
    out
}

/// Export a standalone publication-grade Vector SVG (`/home/chart.svg`).
pub fn export_svg(doc: &DataPlotDoc, width: i32, height: i32) -> String {
    let w = width.clamp(400, 1600);
    let h = height.clamp(280, 1200);
    let card = Rect::new(16, 16, w - 16, h - 42);
    let scene = build_chart_scene(doc, card);
    let pr = scene.plot_rect;

    let mut out = String::with_capacity(4096);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n"
    ));
    out.push_str(&format!(
        "  <rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"#0E1521\"/>\n"
    ));
    out.push_str(&format!(
        "  <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"10\" fill=\"#162132\" stroke=\"#364A62\" stroke-width=\"1\"/>\n",
        12, 12, w - 24, h - 24
    ));
    out.push_str(&format!(
        "  <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"4\" fill=\"#101927\"/>\n",
        pr.left, pr.top, pr.width(), pr.height()
    ));

    // Title & Subtitle
    out.push_str(&format!(
        "  <text x=\"{}\" y=\"{}\" fill=\"#F0F6FC\" font-family=\"sans-serif\" font-size=\"15\" font-weight=\"700\">{}</text>\n",
        card.left + 12,
        card.top + 16,
        escape_xml(&scene.title)
    ));
    out.push_str(&format!(
        "  <text x=\"{}\" y=\"{}\" fill=\"#9CB2CA\" font-family=\"sans-serif\" font-size=\"11\">{}</text>\n",
        card.left + 12,
        card.top + 31,
        escape_xml(&scene.subtitle)
    ));

    // Legend
    let mut lx = card.right - 12;
    for (lbl, rgb, dashed) in scene.legend.iter().rev() {
        let lw = (lbl.len().min(20) as i32) * 7 + 20;
        lx -= lw + 10;
        let ly = card.top + 14;
        if *dashed {
            out.push_str(&format!(
                "  <line x1=\"{lx}\" y1=\"{ly}\" x2=\"{}\" y2=\"{ly}\" stroke=\"{}\" stroke-width=\"2\" stroke-dasharray=\"5,3\"/>\n",
                lx + 14,
                hex_rgb(*rgb)
            ));
        } else {
            out.push_str(&format!(
                "  <rect x=\"{lx}\" y=\"{}\" width=\"10\" height=\"10\" rx=\"2\" fill=\"{}\"/>\n",
                ly - 5,
                hex_rgb(*rgb)
            ));
        }
        out.push_str(&format!(
            "  <text x=\"{}\" y=\"{}\" fill=\"#E2E8F0\" font-family=\"sans-serif\" font-size=\"11\">{}</text>\n",
            lx + 16,
            ly + 4,
            escape_xml(lbl)
        ));
    }

    // Gridlines & Y ticks
    for (py, lbl) in &scene.y_ticks {
        if scene.show_grid {
            out.push_str(&format!(
                "  <line x1=\"{}\" y1=\"{py}\" x2=\"{}\" y2=\"{py}\" stroke=\"#26364C\" stroke-width=\"1\"/>\n",
                pr.left, pr.right
            ));
        }
        out.push_str(&format!(
            "  <text x=\"{}\" y=\"{}\" text-anchor=\"end\" fill=\"#9CB2CA\" font-family=\"monospace\" font-size=\"10\">{}</text>\n",
            pr.left - 6,
            py + 4,
            escape_xml(lbl)
        ));
    }

    // Axes
    out.push_str(&format!(
        "  <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#607894\" stroke-width=\"1\"/>\n",
        pr.left, pr.top, pr.left, pr.bottom
    ));
    out.push_str(&format!(
        "  <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#607894\" stroke-width=\"1\"/>\n",
        pr.left, pr.bottom, pr.right, pr.bottom
    ));

    // Chart body elements
    match &scene.body {
        ChartBody::Bars { items, trend, .. } => {
            for b in items {
                out.push_str(&format!(
                    "  <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"2\" fill=\"{}\"/>\n",
                    b.rect.left,
                    b.rect.top,
                    b.rect.width(),
                    b.rect.height(),
                    hex_rgb(b.color)
                ));
                if scene.show_labels {
                    out.push_str(&format!(
                        "  <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#F0F6FC\" font-family=\"monospace\" font-size=\"9\">{}</text>\n",
                        (b.rect.left + b.rect.right) / 2,
                        (b.rect.top - 4).max(pr.top + 10),
                        escape_xml(&b.value_label)
                    ));
                }
            }
            if let Some((x0, y0, x1, y1)) = trend {
                out.push_str(&format!(
                    "  <line x1=\"{x0}\" y1=\"{y0}\" x2=\"{x1}\" y2=\"{y1}\" stroke=\"{}\" stroke-width=\"2\" stroke-dasharray=\"6,4\"/>\n",
                    hex_rgb(scene.trend_color)
                ));
            }
        }
        ChartBody::Lines { series, trend } => {
            for s in series {
                let mut pts = String::new();
                for (i, p) in s.points.iter().enumerate() {
                    if i > 0 {
                        pts.push(' ');
                    }
                    pts.push_str(&format!("{},{}", p.0, p.1));
                }
                if !pts.is_empty() {
                    out.push_str(&format!(
                        "  <polyline fill=\"none\" stroke=\"{}\" stroke-width=\"2\" points=\"{pts}\"/>\n",
                        hex_rgb(s.color)
                    ));
                }
                for (px, py, lbl, _) in &s.points {
                    out.push_str(&format!(
                        "  <circle cx=\"{px}\" cy=\"{py}\" r=\"3\" fill=\"{}\"/>\n",
                        hex_rgb(s.color)
                    ));
                    if scene.show_labels {
                        out.push_str(&format!(
                            "  <text x=\"{px}\" y=\"{}\" text-anchor=\"middle\" fill=\"#F0F6FC\" font-family=\"monospace\" font-size=\"9\">{}</text>\n",
                            (py - 7).max(pr.top + 10),
                            escape_xml(lbl)
                        ));
                    }
                }
            }
            if let Some((x0, y0, x1, y1)) = trend {
                out.push_str(&format!(
                    "  <line x1=\"{x0}\" y1=\"{y0}\" x2=\"{x1}\" y2=\"{y1}\" stroke=\"{}\" stroke-width=\"2\" stroke-dasharray=\"6,4\"/>\n",
                    hex_rgb(scene.trend_color)
                ));
            }
        }
        ChartBody::Scatter { points, trend } => {
            if let Some((x0, y0, x1, y1)) = trend {
                out.push_str(&format!(
                    "  <line x1=\"{x0}\" y1=\"{y0}\" x2=\"{x1}\" y2=\"{y1}\" stroke=\"{}\" stroke-width=\"2\" stroke-dasharray=\"6,4\"/>\n",
                    hex_rgb(scene.trend_color)
                ));
            }
            for pt in points {
                out.push_str(&format!(
                    "  <circle cx=\"{}\" cy=\"{}\" r=\"4\" fill=\"{}\"/>\n",
                    pt.x,
                    pt.y,
                    hex_rgb(pt.color)
                ));
            }
        }
        ChartBody::Histogram { bars } => {
            for b in bars {
                out.push_str(&format!(
                    "  <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"2\" fill=\"{}\"/>\n",
                    b.rect.left,
                    b.rect.top,
                    b.rect.width(),
                    b.rect.height(),
                    hex_rgb(b.color)
                ));
                if b.count > 0 {
                    out.push_str(&format!(
                        "  <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#F0F6FC\" font-family=\"monospace\" font-size=\"10\">{}</text>\n",
                        (b.rect.left + b.rect.right) / 2,
                        (b.rect.top - 4).max(pr.top + 10),
                        b.count
                    ));
                }
            }
        }
        ChartBody::BoxPlots { boxes } => {
            for b in boxes {
                let col = hex_rgb(b.color);
                let top = b.y_q3.min(b.y_q1);
                let bh = (b.y_q1 - b.y_q3).abs().max(4);
                out.push_str(&format!(
                    "  <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{col}\" stroke-width=\"2\"/>\n",
                    b.cx, b.y_whi, b.cx, b.y_wlo
                ));
                out.push_str(&format!(
                    "  <rect x=\"{}\" y=\"{top}\" width=\"{}\" height=\"{bh}\" fill=\"{col}\" fill-opacity=\"0.4\" stroke=\"{col}\" stroke-width=\"2\"/>\n",
                    b.cx - b.half_w,
                    b.half_w * 2
                ));
                out.push_str(&format!(
                    "  <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"2\"/>\n",
                    b.cx - b.half_w,
                    b.y_med,
                    b.cx + b.half_w,
                    b.y_med,
                    hex_rgb(scene.trend_color)
                ));
                for &oy in &b.outliers_y {
                    out.push_str(&format!(
                        "  <circle cx=\"{}\" cy=\"{oy}\" r=\"3\" fill=\"{}\"/>\n",
                        b.cx,
                        hex_rgb(scene.trend_color)
                    ));
                }
            }
        }
        ChartBody::Heatmap {
            cells,
            row_labels,
            col_labels,
        } => {
            for cell in cells {
                out.push_str(&format!(
                    "  <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"2\" fill=\"{}\"/>\n",
                    cell.rect.left,
                    cell.rect.top,
                    cell.rect.width(),
                    cell.rect.height(),
                    hex_rgb(cell.bg)
                ));
                let ink = if cell.dark_text { "#0F172A" } else { "#F8FAFC" };
                out.push_str(&format!(
                    "  <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"{ink}\" font-family=\"monospace\" font-size=\"9\">{}</text>\n",
                    (cell.rect.left + cell.rect.right) / 2,
                    (cell.rect.top + cell.rect.bottom) / 2 + 3,
                    escape_xml(&cell.text)
                ));
            }
            for (ry, lbl) in row_labels {
                out.push_str(&format!(
                    "  <text x=\"{}\" y=\"{}\" text-anchor=\"end\" fill=\"#9CB2CA\" font-family=\"monospace\" font-size=\"10\">{}</text>\n",
                    pr.left - 6,
                    ry + 4,
                    escape_xml(lbl)
                ));
            }
            for (cx, lbl) in col_labels {
                out.push_str(&format!(
                    "  <text x=\"{cx}\" y=\"{}\" text-anchor=\"middle\" fill=\"#9CB2CA\" font-family=\"sans-serif\" font-size=\"10\">{}</text>\n",
                    pr.bottom + 14,
                    escape_xml(lbl)
                ));
            }
        }
    }

    if !matches!(scene.body, ChartBody::Heatmap { .. }) {
        for (px, lbl) in &scene.x_ticks {
            out.push_str(&format!(
                "  <text x=\"{px}\" y=\"{}\" text-anchor=\"middle\" fill=\"#9CB2CA\" font-family=\"monospace\" font-size=\"10\">{}</text>\n",
                pr.bottom + 15,
                escape_xml(lbl)
            ));
        }
    }

    // Footer summary
    if let Some(st) = doc.active_y_stats() {
        let reg_part = doc
            .active_regression()
            .map(|r| format!(" | r={} | {}", fmt_signed_milli(r.pearson_r_milli), r.equation_string()))
            .unwrap_or_default();
        let foot = format!(
            "N={} | Mean={} | Median={} | StdDev={} | IQR={}{}",
            st.count,
            fmt_q2_compact(st.mean),
            fmt_q2_compact(st.median),
            fmt_q2_compact(st.stddev),
            fmt_q2_compact(st.iqr),
            reg_part
        );
        out.push_str(&format!(
            "  <text x=\"28\" y=\"{}\" fill=\"#9CB2CA\" font-family=\"monospace\" font-size=\"10\">{}</text>\n",
            h - 20,
            escape_xml(&foot)
        ));
    }
    out.push_str("</svg>\n");
    out
}

/// Export High-Res Chart PNG (`/home/chart.png`) via `studio_io::encode_png`.
pub fn export_png(doc: &DataPlotDoc, width: u32, height: u32) -> Vec<u8> {
    let img = render_chart_rgba(doc, width, height);
    encode_png(&img)
}

/// Export A4 Statistical Report PDF 1.4 (`/home/data_report.pdf`) with embedded chart & stats table.
pub fn export_pdf(doc: &DataPlotDoc) -> Vec<u8> {
    let mut pdf = PdfDoc::new(&format!("DataPlot Report — {}", doc.table.title));
    let mut page = PdfPage::a4(); // 595 x 842 pt

    // Header Banner
    page.fill_rect(36, 32, 523, 52, PdfColor::rgb(20, 32, 50));
    page.draw_text(
        50,
        54,
        16,
        PdfFont::HelveticaBold,
        PdfColor::rgb(240, 246, 252),
        &doc.table.title,
    );
    page.draw_text(
        50,
        72,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(148, 178, 210),
        &format!(
            "Chart: {}  |  Palette: {}  |  Rows: {}  |  Columns: {}  |  Y: {}",
            doc.chart_kind.name(),
            doc.palette.name(),
            doc.table.row_count(),
            doc.table.col_count(),
            doc.col_name(doc.y_col)
        ),
    );

    // Embedded high-res chart image (523 x 296 pt)
    let chart_img = render_chart_rgba(doc, 720, 410);
    page.draw_image(36, 96, 523, 298, &chart_img);
    page.stroke_rect(36, 96, 523, 298, PdfColor::rgb(64, 83, 105), 8);

    // Statistical Summary Section
    let mut y = 414;
    page.draw_text(
        36,
        y,
        12,
        PdfFont::HelveticaBold,
        PdfColor::rgb(20, 32, 50),
        &format!("Summary Statistics — {}", doc.col_name(doc.y_col)),
    );
    y += 10;
    page.fill_rect(36, y, 523, 18, PdfColor::rgb(230, 238, 247));
    page.draw_text(44, y + 13, 9, PdfFont::HelveticaBold, PdfColor::rgb(20, 32, 50), "Metric");
    page.draw_text(165, y + 13, 9, PdfFont::HelveticaBold, PdfColor::rgb(20, 32, 50), "Value");
    page.draw_text(305, y + 13, 9, PdfFont::HelveticaBold, PdfColor::rgb(20, 32, 50), "Metric");
    page.draw_text(425, y + 13, 9, PdfFont::HelveticaBold, PdfColor::rgb(20, 32, 50), "Value");
    y += 18;

    let pairs: Vec<(&str, String, &str, String)> = if let Some(st) = doc.active_y_stats() {
        let (r_str, r2_str, eq_str) = if let Some(rg) = doc.active_regression() {
            (
                fmt_signed_milli(rg.pearson_r_milli),
                fmt_milli(rg.r_squared_milli),
                rg.equation_string(),
            )
        } else {
            (String::from("N/A"), String::from("N/A"), String::from("N/A"))
        };
        alloc::vec![
            ("Count (N)", format!("{}", st.count), "Sum", fmt_q2(st.sum)),
            ("Mean", fmt_q2(st.mean), "Median", fmt_q2(st.median)),
            ("Min", fmt_q2(st.min), "Max", fmt_q2(st.max)),
            ("StdDev (s)", fmt_q2(st.stddev), "IQR (Q3-Q1)", fmt_q2(st.iqr)),
            ("Q1 / Q3", format!("{} / {}", fmt_q2_compact(st.q1), fmt_q2_compact(st.q3)), "Pearson r / R2", format!("{} / {}", r_str, r2_str)),
            ("OLS Fit", eq_str, "Active X / Y", format!("{} / {}", doc.col_name(doc.x_col), doc.col_name(doc.y_col))),
        ]
    } else {
        alloc::vec![("Status", String::from("No numeric data"), "Rows", format!("{}", doc.table.row_count()))]
    };

    for (ri, (k1, v1, k2, v2)) in pairs.iter().enumerate() {
        if ri % 2 == 1 {
            page.fill_rect(36, y, 523, 17, PdfColor::rgb(246, 249, 252));
        }
        page.draw_text(44, y + 12, 9, PdfFont::HelveticaBold, PdfColor::rgb(51, 65, 85), k1);
        page.draw_text(165, y + 12, 9, PdfFont::Courier, PdfColor::rgb(15, 23, 42), v1);
        page.draw_text(305, y + 12, 9, PdfFont::HelveticaBold, PdfColor::rgb(51, 65, 85), k2);
        page.draw_text(425, y + 12, 9, PdfFont::Courier, PdfColor::rgb(15, 23, 42), v2);
        y += 17;
    }
    page.stroke_rect(36, 424, 523, y - 424, PdfColor::rgb(180, 194, 210), 6);

    // Compact Data Table Preview (first 14 rows)
    y += 22;
    page.draw_text(
        36,
        y,
        12,
        PdfFont::HelveticaBold,
        PdfColor::rgb(20, 32, 50),
        &format!("Data Preview (showing {} of {} rows)", doc.table.row_count().min(14), doc.table.row_count()),
    );
    y += 10;
    let show_cols = doc.table.col_count().min(6);
    if show_cols > 0 {
        let col_w = 515 / (show_cols as i32);
        page.fill_rect(36, y, 523, 17, PdfColor::rgb(30, 48, 72));
        for c in 0..show_cols {
            let hdr = truncate_ascii(doc.col_name(c), 12);
            page.draw_text(
                42 + c as i32 * col_w,
                y + 12,
                8,
                PdfFont::HelveticaBold,
                PdfColor::rgb(255, 255, 255),
                &hdr,
            );
        }
        y += 17;
        for (ri, row) in doc.table.rows.iter().take(14).enumerate() {
            if y > 795 {
                break;
            }
            if ri % 2 == 1 {
                page.fill_rect(36, y, 523, 15, PdfColor::rgb(245, 248, 252));
            }
            for c in 0..show_cols {
                let txt = row
                    .get(c)
                    .map(Cell::display_string)
                    .unwrap_or_default();
                let clean = truncate_ascii(&txt, 13);
                page.draw_text(
                    42 + c as i32 * col_w,
                    y + 11,
                    8,
                    PdfFont::Courier,
                    PdfColor::rgb(30, 41, 59),
                    &clean,
                );
            }
            y += 15;
        }
    }

    page.draw_line(36, 814, 559, 814, PdfColor::rgb(180, 194, 210), 6);
    page.draw_text(
        36,
        828,
        8,
        PdfFont::HelveticaOblique,
        PdfColor::rgb(100, 116, 139),
        "Generated by DataPlot — FreeModOS Native Pure-Integer Data Visualization & Statistics Studio",
    );

    pdf.add_page(page);
    pdf.finish()
}

fn truncate_ascii(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            break;
        }
        out.push(if ch.is_ascii() { ch } else { '?' });
    }
    out
}

/// Export RFC-4180 clean CSV string (`/home/data_export.csv`).
pub fn export_csv(table: &DataTable) -> String {
    let mut out = String::with_capacity(256 + table.row_count() * 48);
    for (i, h) in table.headers.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&csv_escape(h));
    }
    out.push('\n');
    for row in &table.rows {
        for (i, cell) in row.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let s = cell.display_string();
            out.push_str(&csv_escape(&s));
        }
        out.push('\n');
    }
    out
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for ch in s.chars() {
            if ch == '"' {
                out.push_str("\"\"");
            } else {
                out.push(ch);
            }
        }
        out.push('"');
        out
    } else {
        String::from(s)
    }
}

/// Serialize full workspace state into lossless `.dataplot.json` format (zero floats).
pub fn export_project_json(doc: &DataPlotDoc) -> String {
    let mut out = String::with_capacity(1024 + doc.table.row_count() * 64);
    out.push_str("{\n");
    out.push_str("  \"format\": \"dataplot-v1\",\n");
    out.push_str(&format!("  \"title\": \"{}\",\n", json_escape(&doc.table.title)));
    out.push_str(&format!("  \"chart\": \"{}\",\n", doc.chart_kind.slug()));
    out.push_str(&format!("  \"palette\": \"{}\",\n", doc.palette.slug()));
    out.push_str(&format!("  \"x_col\": {},\n", doc.x_col));
    out.push_str(&format!("  \"y_col\": {},\n", doc.y_col));
    out.push_str(&format!("  \"y2_col\": {},\n", doc.y2_col));
    out.push_str(&format!("  \"show_y2\": {},\n", doc.show_y2));
    out.push_str(&format!("  \"show_grid\": {},\n", doc.show_grid));
    out.push_str(&format!("  \"show_trendline\": {},\n", doc.show_trendline));
    out.push_str(&format!("  \"show_labels\": {},\n", doc.show_labels));
    out.push_str(&format!("  \"hist_bins\": {},\n", doc.hist_bins));

    out.push_str("  \"headers\": [");
    for (i, h) in doc.table.headers.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push('"');
        out.push_str(&json_escape(h));
        out.push('"');
    }
    out.push_str("],\n  \"rows\": [\n");
    for (ri, row) in doc.table.rows.iter().enumerate() {
        out.push_str("    [");
        for (ci, cell) in row.iter().enumerate() {
            if ci > 0 {
                out.push_str(", ");
            }
            match cell {
                Cell::Num(v) => out.push_str(&fmt_q2_compact(*v)),
                Cell::Text(s) => {
                    out.push('"');
                    out.push_str(&json_escape(s));
                    out.push('"');
                }
                Cell::Empty => out.push_str("null"),
            }
        }
        let comma = if ri + 1 < doc.table.rows.len() { "," } else { "" };
        out.push_str(&format!("]{comma}\n"));
    }
    out.push_str("  ]\n}\n");
    out
}

pub struct ProjectData {
    pub table: DataTable,
    pub chart_kind: ChartKind,
    pub palette: ColorPalette,
    pub x_col: usize,
    pub y_col: usize,
    pub y2_col: usize,
    pub show_y2: bool,
    pub show_grid: bool,
    pub show_trendline: bool,
    pub show_labels: bool,
    pub hist_bins: usize,
}

/// Parse a `.dataplot.json` project file back into exact `ProjectData`.
pub fn import_project_json(src: &str) -> Result<ProjectData, String> {
    let root = parse_json(src)?;
    let fmt = root
        .get("format")
        .and_then(JsonVal::as_str)
        .ok_or_else(|| String::from("Not a dataplot-v1 project"))?;
    if fmt != "dataplot-v1" {
        return Err(String::from("Unsupported project format"));
    }
    let table = table_from_json_val(&root, "DataPlot Project")?;
    let chart_kind = root
        .get("chart")
        .and_then(JsonVal::as_str)
        .and_then(ChartKind::from_slug)
        .unwrap_or(ChartKind::Bar);
    let palette = root
        .get("palette")
        .and_then(JsonVal::as_str)
        .and_then(ColorPalette::from_slug)
        .unwrap_or(ColorPalette::Ocean);
    let x_col = root.get("x_col").and_then(JsonVal::as_i64_int).unwrap_or(0).max(0) as usize;
    let y_col = root.get("y_col").and_then(JsonVal::as_i64_int).unwrap_or(1).max(0) as usize;
    let y2_col = root.get("y2_col").and_then(JsonVal::as_i64_int).unwrap_or(2).max(0) as usize;
    let show_y2 = root.get("show_y2").and_then(JsonVal::as_bool).unwrap_or(false);
    let show_grid = root.get("show_grid").and_then(JsonVal::as_bool).unwrap_or(true);
    let show_trendline = root
        .get("show_trendline")
        .and_then(JsonVal::as_bool)
        .unwrap_or(true);
    let show_labels = root
        .get("show_labels")
        .and_then(JsonVal::as_bool)
        .unwrap_or(false);
    let hist_bins = root
        .get("hist_bins")
        .and_then(JsonVal::as_i64_int)
        .unwrap_or(6)
        .clamp(4, 12) as usize;

    Ok(ProjectData {
        table,
        chart_kind,
        palette,
        x_col,
        y_col,
        y2_col,
        show_y2,
        show_grid,
        show_trendline,
        show_labels,
        hist_bins,
    })
}
