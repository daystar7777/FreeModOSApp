//! Real standards-compliant exports for GraphLab via `studio-io`:
//! - Clean Vector SVG 1.1 (`/home/graph.svg`)
//! - High-Res PNG (`/home/graph.png`) via `studio_io::encode_png`
//! - A4 Math Worksheet PDF 1.4 (`/home/graph_sheet.pdf`) via `studio_io::PdfDoc`

use alloc::{format, string::String, vec::Vec};
use studio_io::{encode_png, escape_xml, PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::expr::EvalEnv;
use crate::fixed::{fmt_q16, fmt_q16_compact, q_cos, q_mul, q_sin, ONE, Q16};
use crate::model::{CoordMode, GraphDocument};
use crate::plot::{nice_grid_step, render_plot_rgba, sample_curve_runs, world_to_px};

fn hex_rgb(rgb: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2)
}

/// Build a clean, standalone Vector SVG 1.1 document (`880 x 560`).
pub fn build_svg(doc: &GraphDocument) -> String {
    let vw = 880i32;
    let vh = 560i32;
    let px_x = 40i32;
    let px_y = 66i32;
    let pw = 800i32;
    let ph = 372i32;

    let mut out = String::with_capacity(8192);
    out.push_str(&format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {vw} {vh}\" width=\"{vw}\" height=\"{vh}\">\n"
    ));
    out.push_str("  <defs>\n");
    out.push_str(&format!(
        "    <clipPath id=\"plotClip\"><rect x=\"{px_x}\" y=\"{px_y}\" width=\"{pw}\" height=\"{ph}\" rx=\"6\"/></clipPath>\n"
    ));
    out.push_str("  </defs>\n");

    // Dark-glass card backdrop
    out.push_str(&format!(
        "  <rect x=\"0\" y=\"0\" width=\"{vw}\" height=\"{vh}\" fill=\"#0b1220\"/>\n"
    ));
    out.push_str(&format!(
        "  <rect x=\"{px_x}\" y=\"{px_y}\" width=\"{pw}\" height=\"{ph}\" rx=\"6\" fill=\"#0f182a\" stroke=\"#2c3e59\" stroke-width=\"1.5\"/>\n"
    ));

    // Header
    out.push_str(&format!(
        "  <text x=\"40\" y=\"34\" fill=\"#f0f5f8\" font-family=\"sans-serif\" font-size=\"20\" font-weight=\"bold\">GraphLab — {}</text>\n",
        escape_xml(doc.mode.label())
    ));
    out.push_str(&format!(
        "  <text x=\"40\" y=\"53\" fill=\"#94a3b8\" font-family=\"monospace\" font-size=\"12\">a={}  b={}  c={}  |  X:[{}, {}]  Y:[{}, {}]</text>\n",
        fmt_q16(doc.params[0], 2),
        fmt_q16(doc.params[1], 2),
        fmt_q16(doc.params[2], 2),
        fmt_q16_compact(doc.x_min),
        fmt_q16_compact(doc.x_max),
        fmt_q16_compact(doc.y_min),
        fmt_q16_compact(doc.y_max),
    ));

    // Clipped plot group
    out.push_str("  <g clip-path=\"url(#plotClip)\">\n");
    let x_span = (doc.x_max - doc.x_min).max(ONE / 4);
    let y_span = (doc.y_max - doc.y_min).max(ONE / 4);
    let step_x = nice_grid_step(x_span);
    let step_y = nice_grid_step(y_span);
    let (ox0, oy0) = world_to_px(0, 0, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
    let ox = px_x + ox0;
    let oy = px_y + oy0;

    // Grid
    if doc.show_grid {
        let mut mx = (doc.x_min / step_x) * step_x;
        let mut g = 0;
        while mx <= doc.x_max && g < 40 {
            let (gx, _) = world_to_px(mx, 0, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
            let sx = px_x + gx;
            out.push_str(&format!(
                "    <line x1=\"{sx}\" y1=\"{px_y}\" x2=\"{sx}\" y2=\"{}\" stroke=\"#22334e\" stroke-width=\"1\"/>\n",
                px_y + ph
            ));
            mx += step_x;
            g += 1;
        }
        let mut my = (doc.y_min / step_y) * step_y;
        g = 0;
        while my <= doc.y_max && g < 40 {
            let (_, gy) = world_to_px(0, my, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
            let sy = px_y + gy;
            out.push_str(&format!(
                "    <line x1=\"{px_x}\" y1=\"{sy}\" x2=\"{}\" y2=\"{sy}\" stroke=\"#22334e\" stroke-width=\"1\"/>\n",
                px_x + pw
            ));
            my += step_y;
            g += 1;
        }
    }

    // Integral shaded polygon
    if doc.show_integral {
        let slot = &doc.slots[doc.active_fn];
        if let Some(expr) = slot.expr() {
            let lo = doc.int_a.min(doc.int_b);
            let hi_b = doc.int_a.max(doc.int_b);
            let col = hex_rgb(slot.color);
            let mut pts = String::new();
            if doc.mode == CoordMode::Polar {
                pts.push_str(&format!("{ox},{oy} "));
                for i in 0..=80 {
                    let t = (lo as i128 + ((hi_b as i128 - lo as i128) * i) / 80) as Q16;
                    if let Some(r) = expr.eval(EvalEnv::polar(t, doc.params[0], doc.params[1], doc.params[2])) {
                        if let (Some(wx), Some(wy)) = (q_mul(r, q_cos(t)), q_mul(r, q_sin(t))) {
                            let (gx, gy) = world_to_px(wx, wy, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
                            pts.push_str(&format!("{},{} ", px_x + gx, px_y + gy));
                        }
                    }
                }
            } else {
                let (x_start, _) = world_to_px(lo, 0, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
                let (x_end, _) = world_to_px(hi_b, 0, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
                pts.push_str(&format!("{},{} ", px_x + x_start, oy));
                for i in 0..=80 {
                    let wx = (lo as i128 + ((hi_b as i128 - lo as i128) * i) / 80) as Q16;
                    if let Some(wy) = expr.eval(EvalEnv::cartesian(wx, doc.params[0], doc.params[1], doc.params[2])) {
                        let (gx, gy) = world_to_px(wx, wy, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
                        pts.push_str(&format!("{},{} ", px_x + gx, px_y + gy));
                    }
                }
                pts.push_str(&format!("{},{}", px_x + x_end, oy));
            }
            if !pts.is_empty() {
                out.push_str(&format!(
                    "    <polygon points=\"{}\" fill=\"{col}\" fill-opacity=\"0.24\" stroke=\"{col}\" stroke-opacity=\"0.55\" stroke-dasharray=\"4 3\" stroke-width=\"1\"/>\n",
                    pts.trim()
                ));
            }
        }
    }

    // Axes
    if doc.show_axes {
        out.push_str(&format!(
            "    <line x1=\"{px_x}\" y1=\"{oy}\" x2=\"{}\" y2=\"{oy}\" stroke=\"#8ba3c7\" stroke-width=\"1.5\"/>\n",
            px_x + pw
        ));
        out.push_str(&format!(
            "    <line x1=\"{ox}\" y1=\"{px_y}\" x2=\"{ox}\" y2=\"{}\" stroke=\"#8ba3c7\" stroke-width=\"1.5\"/>\n",
            px_y + ph
        ));
    }

    // Function curves
    for (idx, slot) in doc.slots.iter().enumerate() {
        if !slot.visible || slot.expr().is_none() {
            continue;
        }
        let col = hex_rgb(slot.color);
        let sw = if idx == doc.active_fn { "2.8" } else { "2.2" };
        let runs = sample_curve_runs(doc, idx, px_x, px_y, pw, ph);
        for run in runs {
            let mut d = String::new();
            for (k, (x, y)) in run.iter().enumerate() {
                if k == 0 {
                    d.push_str(&format!("M {x} {y}"));
                } else {
                    d.push_str(&format!(" L {x} {y}"));
                }
            }
            out.push_str(&format!(
                "    <path d=\"{d}\" fill=\"none\" stroke=\"{col}\" stroke-width=\"{sw}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n"
            ));
        }
    }

    // Tangent line
    if doc.show_tangent && doc.mode == CoordMode::Cartesian {
        if let (Some(y0), Some(slope)) = (doc.analysis.trace_y, doc.analysis.trace_deriv) {
            let half = x_span / 3;
            let xa = doc.trace_x.saturating_sub(half);
            let xb = doc.trace_x.saturating_add(half);
            if let (Some(dya), Some(dyb)) = (
                q_mul(slope, xa - doc.trace_x),
                q_mul(slope, xb - doc.trace_x),
            ) {
                let (ax, ay) = world_to_px(xa, y0 + dya, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
                let (bx, by) = world_to_px(xb, y0 + dyb, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
                let (tx, ty) = world_to_px(doc.trace_x, y0, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
                out.push_str(&format!(
                    "    <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#fae882\" stroke-width=\"2\" stroke-dasharray=\"6 4\"/>\n",
                    px_x + ax, px_y + ay, px_x + bx, px_y + by
                ));
                out.push_str(&format!(
                    "    <circle cx=\"{}\" cy=\"{}\" r=\"5\" fill=\"#fae882\" stroke=\"#0b1220\" stroke-width=\"2\"/>\n",
                    px_x + tx, px_y + ty
                ));
            }
        }
    }

    // Key points (Roots, Extrema, Intersections)
    if doc.show_points && doc.mode == CoordMode::Cartesian {
        for pt in &doc.analysis.roots {
            let (gx, gy) = world_to_px(pt.x, pt.y, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
            out.push_str(&format!(
                "    <circle cx=\"{}\" cy=\"{}\" r=\"4.5\" fill=\"#34d399\" stroke=\"#f8fafc\" stroke-width=\"1.5\"/>\n",
                px_x + gx, px_y + gy
            ));
        }
        for pt in &doc.analysis.extrema {
            let (gx, gy) = world_to_px(pt.x, pt.y, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
            out.push_str(&format!(
                "    <circle cx=\"{}\" cy=\"{}\" r=\"4.5\" fill=\"#a78bfa\" stroke=\"#f8fafc\" stroke-width=\"1.5\"/>\n",
                px_x + gx, px_y + gy
            ));
        }
        for pt in &doc.analysis.intersections {
            let (gx, gy) = world_to_px(pt.x, pt.y, doc.x_min, doc.x_max, doc.y_min, doc.y_max, pw, ph);
            out.push_str(&format!(
                "    <circle cx=\"{}\" cy=\"{}\" r=\"5\" fill=\"#fbbf24\" stroke=\"#f8fafc\" stroke-width=\"1.5\"/>\n",
                px_x + gx, px_y + gy
            ));
        }
    }
    out.push_str("  </g>\n");

    // Legend & Calculus Summary Footer
    let mut lx = 40;
    for (i, slot) in doc.slots.iter().enumerate() {
        if !slot.visible || slot.text.trim().is_empty() {
            continue;
        }
        let col = hex_rgb(slot.color);
        out.push_str(&format!(
            "  <rect x=\"{lx}\" y=\"456\" width=\"12\" height=\"12\" rx=\"3\" fill=\"{col}\"/>\n"
        ));
        let lbl = format!("f{}: {}", i + 1, slot.text);
        out.push_str(&format!(
            "  <text x=\"{}\" y=\"466\" fill=\"#e2e8f0\" font-family=\"monospace\" font-size=\"12\">{}</text>\n",
            lx + 18,
            escape_xml(&lbl)
        ));
        lx += 205;
        if lx > 800 {
            break;
        }
    }

    let y_str = doc
        .analysis
        .trace_y
        .map(|v| fmt_q16(v, 3))
        .unwrap_or_else(|| String::from("undef"));
    let d_str = doc
        .analysis
        .trace_deriv
        .map(|v| fmt_q16(v, 3))
        .unwrap_or_else(|| String::from("undef"));
    let int_str = doc
        .analysis
        .integral
        .map(|v| fmt_q16(v, 3))
        .unwrap_or_else(|| String::from("undef"));
    out.push_str(&format!(
        "  <text x=\"40\" y=\"502\" fill=\"#cbd5e1\" font-family=\"monospace\" font-size=\"12\">Active f{}  |  {}0={}  f={}  f'={}  |  Integral[{}, {}] = {}</text>\n",
        doc.active_fn + 1,
        doc.mode.var_name(),
        fmt_q16(doc.trace_x, 2),
        y_str,
        d_str,
        fmt_q16(doc.int_a, 2),
        fmt_q16(doc.int_b, 2),
        int_str,
    ));
    out.push_str(&format!(
        "  <text x=\"40\" y=\"526\" fill=\"#94a3b8\" font-family=\"monospace\" font-size=\"11\">Roots: {}  |  Extrema: {}  |  f1 n f2 Intersections: {}  |  Generated by FreeModOS GraphLab (Q16.16)</text>\n",
        doc.analysis.roots.len(),
        doc.analysis.extrema.len(),
        doc.analysis.intersections.len(),
    ));
    out.push_str("</svg>\n");
    out
}

/// Build a crisp high-resolution `960 x 540` PNG via `studio_io::encode_png`.
pub fn build_png(doc: &GraphDocument) -> Vec<u8> {
    let img = render_plot_rgba(doc, 960, 540, true);
    encode_png(&img)
}

/// Build a structured A4 Math Worksheet PDF 1.4 (`595 x 842` pt) via `studio_io::PdfDoc`.
pub fn build_pdf(doc: &GraphDocument) -> Vec<u8> {
    let mut pdf = PdfDoc::new("GraphLab Math & Calculus Worksheet");
    let mut page = PdfPage::a4();

    // Header Banner
    page.fill_rect(0, 0, 595, 74, PdfColor::rgb(15, 23, 42));
    page.fill_rect(0, 74, 595, 3, PdfColor::rgb(34, 211, 238));
    page.draw_text(
        36,
        36,
        20,
        PdfFont::HelveticaBold,
        PdfColor::rgb(248, 250, 252),
        "GraphLab — Calculus & Graphing Worksheet",
    );
    let sub = format!(
        "Mode: {}   |   Domain X:[{}, {}]   Y:[{}, {}]   |   a={}, b={}, c={}",
        doc.mode.label(),
        fmt_q16_compact(doc.x_min),
        fmt_q16_compact(doc.x_max),
        fmt_q16_compact(doc.y_min),
        fmt_q16_compact(doc.y_max),
        fmt_q16(doc.params[0], 2),
        fmt_q16(doc.params[1], 2),
        fmt_q16(doc.params[2], 2),
    );
    page.draw_text(36, 58, 10, PdfFont::Courier, PdfColor::rgb(148, 163, 184), &sub);

    // Embedded High-Res Plot Image (clean light-background worksheet look? Actually dark-glass looks crisp & iconic!)
    let plot_img = render_plot_rgba(doc, 640, 360, true);
    page.stroke_rect(35, 92, 525, 297, PdfColor::rgb(51, 65, 85), 10);
    page.draw_image(36, 93, 523, 295, &plot_img);

    // Section 1: Expressions Table
    let mut y = 414;
    page.draw_text(36, y, 13, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), "1. Functions & Expressions");
    y += 10;
    page.draw_line(36, y, 559, y, PdfColor::rgb(203, 213, 225), 10);
    y += 18;

    for (i, slot) in doc.slots.iter().enumerate() {
        let col = PdfColor::rgb(slot.color.0, slot.color.1, slot.color.2);
        page.fill_rect(36, y - 9, 10, 10, col);
        let vis = if slot.visible { "Visible" } else { "Hidden" };
        let act = if i == doc.active_fn { " [ACTIVE]" } else { "" };
        let status = match &slot.compiled {
            Ok(_) => "OK",
            Err(_) => "ERR",
        };
        let line = format!(
            "f{}({}) = {:<26}  [{} | {}]{}",
            i + 1,
            doc.mode.var_name(),
            if slot.text.is_empty() { "<empty>" } else { &slot.text },
            vis,
            status,
            act
        );
        page.draw_text(54, y, 10, PdfFont::Courier, PdfColor::rgb(30, 41, 59), &line);
        y += 18;
    }

    // Section 2: Live Calculus Analysis
    y += 14;
    page.draw_text(36, y, 13, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), "2. Numerical Calculus Summary (Q16.16 Pure Integer)");
    y += 10;
    page.draw_line(36, y, 559, y, PdfColor::rgb(203, 213, 225), 10);
    y += 20;

    let fx_val = doc.analysis.trace_y.map(|v| fmt_q16(v, 3)).unwrap_or_else(|| String::from("undef"));
    let df_val = doc.analysis.trace_deriv.map(|v| fmt_q16(v, 3)).unwrap_or_else(|| String::from("undef"));
    let int_val = doc.analysis.integral.map(|v| fmt_q16(v, 3)).unwrap_or_else(|| String::from("undef"));

    page.fill_rect(36, y - 12, 252, 54, PdfColor::rgb(241, 245, 249));
    page.stroke_rect(36, y - 12, 252, 54, PdfColor::rgb(203, 213, 225), 8);
    page.draw_text(46, y + 4, 10, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), &format!("Derivative & Trace (f{})", doc.active_fn + 1));
    page.draw_text(
        46,
        y + 20,
        10,
        PdfFont::Courier,
        PdfColor::rgb(30, 41, 59),
        &format!("{}0 = {}   f = {}", doc.mode.var_name(), fmt_q16(doc.trace_x, 2), fx_val),
    );
    page.draw_text(
        46,
        y + 34,
        10,
        PdfFont::Courier,
        PdfColor::rgb(14, 116, 144),
        &format!("f'({}0) = {}", doc.mode.var_name(), df_val),
    );

    page.fill_rect(306, y - 12, 253, 54, PdfColor::rgb(241, 245, 249));
    page.stroke_rect(306, y - 12, 253, 54, PdfColor::rgb(203, 213, 225), 8);
    let int_hdr = if doc.mode == CoordMode::Polar {
        format!("Polar Area 0.5*Int r^2 dt (f{})", doc.active_fn + 1)
    } else {
        format!("Definite Integral (f{}, Simpson N=128)", doc.active_fn + 1)
    };
    page.draw_text(316, y + 4, 10, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), &int_hdr);
    page.draw_text(
        316,
        y + 20,
        10,
        PdfFont::Courier,
        PdfColor::rgb(30, 41, 59),
        &format!("Interval: [{}, {}]", fmt_q16(doc.int_a, 2), fmt_q16(doc.int_b, 2)),
    );
    page.draw_text(
        316,
        y + 34,
        11,
        PdfFont::HelveticaBold,
        PdfColor::rgb(14, 116, 144),
        &format!("Result = {}", int_val),
    );

    y += 66;
    page.draw_text(36, y, 13, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), "3. Detected Key Points (Visible Domain)");
    y += 10;
    page.draw_line(36, y, 559, y, PdfColor::rgb(203, 213, 225), 10);
    y += 18;

    let fmt_pts = |pts: &[crate::calculus::AnalysisPoint], xy: bool| -> String {
        if pts.is_empty() {
            return String::from("None in visible window");
        }
        let items: Vec<String> = pts
            .iter()
            .take(5)
            .map(|p| {
                if xy {
                    format!("({}, {})", fmt_q16(p.x, 2), fmt_q16(p.y, 2))
                } else {
                    format!("x = {}", fmt_q16(p.x, 2))
                }
            })
            .collect();
        items.join(",  ")
    };

    page.draw_text(
        36,
        y,
        10,
        PdfFont::Courier,
        PdfColor::rgb(5, 150, 105),
        &format!("Roots (f{}):      {}", doc.active_fn + 1, fmt_pts(&doc.analysis.roots, false)),
    );
    y += 18;
    page.draw_text(
        36,
        y,
        10,
        PdfFont::Courier,
        PdfColor::rgb(109, 40, 217),
        &format!("Extrema (f{}):    {}", doc.active_fn + 1, fmt_pts(&doc.analysis.extrema, true)),
    );
    y += 18;
    page.draw_text(
        36,
        y,
        10,
        PdfFont::Courier,
        PdfColor::rgb(180, 83, 9),
        &format!("f1 n f2 Intersect: {}", fmt_pts(&doc.analysis.intersections, true)),
    );

    // Footer
    page.draw_line(36, 796, 559, 796, PdfColor::rgb(203, 213, 225), 8);
    page.draw_text(
        36,
        814,
        9,
        PdfFont::HelveticaOblique,
        PdfColor::rgb(100, 116, 139),
        "Generated natively on FreeModOS by GraphLab (MIT) — Pure Integer Q16.16 Math Engine",
    );

    pdf.add_page(page);
    pdf.finish()
}
