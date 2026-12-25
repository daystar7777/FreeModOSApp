//! CADStudio Pro — Precision SVG 1.1 (millimeter physical coordinates) and
//! Scale Technical PDF 1.4 exporters using `studio_io::XmlWriter` and `studio_io::PdfDoc`.

use alloc::{format, string::String, vec::Vec};
use core::f64::consts::PI;

use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage, XmlWriter};

use crate::cad::{
    aci_to_hex, aci_to_print_rgb, arc_sweep_deg, compute_dimension_geom, entity_bbox,
    is_layer_visible, rect_corners, resolve_entity_aci, resolve_entity_linetype,
    resolve_entity_lineweight, sample_arc_points, sample_circle_points, BBox, CadEntity, CadLayer,
    EntityKind, LineType, Pt,
};

fn drawing_bounds(layers: &[CadLayer], entities: &[CadEntity]) -> BBox {
    let mut bb = BBox::EMPTY;
    for ent in entities {
        if is_layer_visible(layers, &ent.layer) {
            bb.merge(entity_bbox(ent));
        }
    }
    if !bb.is_valid() {
        BBox { min_x: 0.0, min_y: 0.0, max_x: 297.0, max_y: 210.0 }
    } else {
        bb
    }
}

fn dash_array_svg(lt: LineType) -> Option<&'static str> {
    match lt {
        LineType::Continuous => None,
        LineType::Center => Some("8,2.5,2,2.5"),
        LineType::Dashed => Some("5,2.5"),
    }
}

fn f2(v: f64) -> String {
    format!("{v:.2}")
}

/// Export visible CAD layers & entities to precision millimeter SVG 1.1 (`.svg`).
pub fn export_svg(title: &str, layers: &[CadLayer], entities: &[CadEntity]) -> String {
    let bb = drawing_bounds(layers, entities);
    let pad = 10.0;
    let min_x = bb.min_x - pad;
    let min_y = bb.min_y - pad;
    let width = (bb.width() + pad * 2.0).max(50.0);
    let height = (bb.height() + pad * 2.0).max(50.0);
    let max_y = min_y + height;

    // Map right-handed CAD (+Y up) to SVG (+Y down)
    let map_x = |x: f64| -> f64 { x - min_x };
    let map_y = |y: f64| -> f64 { max_y - y };

    let mut w = XmlWriter::with_decl();
    let w_mm = format!("{width:.2}mm");
    let h_mm = format!("{height:.2}mm");
    let vb = format!("0 0 {width:.2} {height:.2}");

    w.open(
        "svg",
        &[
            ("xmlns", "http://www.w3.org/2000/svg"),
            ("version", "1.1"),
            ("width", &w_mm),
            ("height", &h_mm),
            ("viewBox", &vb),
        ],
    );
    w.elem_text("title", &[], title);

    // Dark CAD blueprint backdrop + 10mm drafting grid
    let ws = f2(width);
    let hs = f2(height);
    w.empty("rect", &[("x", "0"), ("y", "0"), ("width", &ws), ("height", &hs), ("fill", "#0B1524")]);

    w.open("g", &[("id", "cad-grid"), ("stroke", "#162A45"), ("stroke-width", "0.25")]);
    let mut gx = libm::ceil(min_x / 10.0) * 10.0;
    while gx <= min_x + width {
        let sx = f2(map_x(gx));
        w.empty("line", &[("x1", &sx), ("y1", "0"), ("x2", &sx), ("y2", &hs)]);
        gx += 10.0;
    }
    let mut gy = libm::ceil(min_y / 10.0) * 10.0;
    while gy <= max_y {
        let sy = f2(map_y(gy));
        w.empty("line", &[("x1", "0"), ("y1", &sy), ("x2", &ws), ("y2", &sy)]);
        gy += 10.0;
    }
    w.close("g");

    // Emit one <g> per visible CAD layer
    for layer in layers {
        if !layer.visible {
            continue;
        }
        let gid = format!("layer-{}", layer.name.replace(' ', "_"));
        w.open(
            "g",
            &[
                ("id", &gid),
                ("data-layer", &layer.name),
                ("fill", "none"),
                ("stroke-linecap", "round"),
                ("stroke-linejoin", "round"),
            ],
        );

        for ent in entities {
            if !ent.layer.eq_ignore_ascii_case(&layer.name) {
                continue;
            }
            let aci = resolve_entity_aci(ent, layers);
            let col = aci_to_hex(aci);
            let lt = resolve_entity_linetype(ent, layers);
            let sw = format!("{:.2}", resolve_entity_lineweight(ent, layers).max(0.35));
            let dash = dash_array_svg(lt);

            match &ent.kind {
                EntityKind::Line { p1, p2 } => {
                    let (x1, y1, x2, y2) = (f2(map_x(p1.x)), f2(map_y(p1.y)), f2(map_x(p2.x)), f2(map_y(p2.y)));
                    let mut attrs: Vec<(&str, &str)> = alloc::vec![
                        ("x1", x1.as_str()), ("y1", y1.as_str()),
                        ("x2", x2.as_str()), ("y2", y2.as_str()),
                        ("stroke", col.as_str()), ("stroke-width", sw.as_str()),
                    ];
                    if let Some(da) = dash {
                        attrs.push(("stroke-dasharray", da));
                    }
                    w.empty("line", &attrs);
                }
                EntityKind::LwPolyline { points, closed } => {
                    if points.len() < 2 {
                        continue;
                    }
                    let mut pts_s = String::new();
                    for (idx, p) in points.iter().enumerate() {
                        if idx > 0 { pts_s.push(' '); }
                        pts_s.push_str(&format!("{:.2},{:.2}", map_x(p.x), map_y(p.y)));
                    }
                    let tag = if *closed { "polygon" } else { "polyline" };
                    let mut attrs: Vec<(&str, &str)> = alloc::vec![
                        ("points", pts_s.as_str()),
                        ("fill", "none"),
                        ("stroke", col.as_str()),
                        ("stroke-width", sw.as_str()),
                    ];
                    if let Some(da) = dash {
                        attrs.push(("stroke-dasharray", da));
                    }
                    w.empty(tag, &attrs);
                }
                EntityKind::Circle { center, radius } => {
                    let (cx, cy, r) = (f2(map_x(center.x)), f2(map_y(center.y)), f2(libm::fabs(*radius)));
                    let mut attrs: Vec<(&str, &str)> = alloc::vec![
                        ("cx", cx.as_str()), ("cy", cy.as_str()), ("r", r.as_str()),
                        ("fill", "none"), ("stroke", col.as_str()), ("stroke-width", sw.as_str()),
                    ];
                    if let Some(da) = dash {
                        attrs.push(("stroke-dasharray", da));
                    }
                    w.empty("circle", &attrs);
                }
                EntityKind::Arc { center, radius, start_deg, end_deg } => {
                    let r = libm::fabs(*radius);
                    let sweep = arc_sweep_deg(*start_deg, *end_deg);
                    let a0 = start_deg * (PI / 180.0);
                    let a1 = (start_deg + sweep) * (PI / 180.0);
                    let sx = map_x(center.x + r * libm::cos(a0));
                    let sy = map_y(center.y + r * libm::sin(a0));
                    let ex = map_x(center.x + r * libm::cos(a1));
                    let ey = map_y(center.y + r * libm::sin(a1));
                    let large_arc = if sweep > 180.0 { 1 } else { 0 };
                    // CAD CCW maps to SVG sweep=0 because Y axis is inverted!
                    let d = format!(
                        "M {sx:.2} {sy:.2} A {r:.2} {r:.2} 0 {large_arc} 0 {ex:.2} {ey:.2}"
                    );
                    let mut attrs: Vec<(&str, &str)> = alloc::vec![
                        ("d", d.as_str()), ("fill", "none"),
                        ("stroke", col.as_str()), ("stroke-width", sw.as_str()),
                    ];
                    if let Some(da) = dash {
                        attrs.push(("stroke-dasharray", da));
                    }
                    w.empty("path", &attrs);
                }
                EntityKind::Rect { x, y, w: rw, h: rh } => {
                    let rx = f2(map_x(*x));
                    let ry = f2(map_y(*y + *rh));
                    let rws = f2(libm::fabs(*rw));
                    let rhs = f2(libm::fabs(*rh));
                    let mut attrs: Vec<(&str, &str)> = alloc::vec![
                        ("x", rx.as_str()), ("y", ry.as_str()),
                        ("width", rws.as_str()), ("height", rhs.as_str()),
                        ("fill", "none"), ("stroke", col.as_str()), ("stroke-width", sw.as_str()),
                    ];
                    if let Some(da) = dash {
                        attrs.push(("stroke-dasharray", da));
                    }
                    w.empty("rect", &attrs);
                }
                EntityKind::Dimension { p1, p2, offset, label_override } => {
                    let dg = compute_dimension_geom(*p1, *p2, *offset, label_override.as_deref());
                    w.open("g", &[("class", "dimension")]);
                    for (a, b, w_str) in [
                        (dg.ext1_a, dg.ext1_b, "0.28"),
                        (dg.ext2_a, dg.ext2_b, "0.28"),
                        (dg.dim_a, dg.dim_b, "0.40"),
                    ] {
                        let (x1, y1, x2, y2) = (f2(map_x(a.x)), f2(map_y(a.y)), f2(map_x(b.x)), f2(map_y(b.y)));
                        w.empty("line", &[
                            ("x1", &x1), ("y1", &y1), ("x2", &x2), ("y2", &y2),
                            ("stroke", &col), ("stroke-width", w_str),
                        ]);
                    }
                    // Arrowhead ticks at dim_a and dim_b
                    let tick_len = 2.6;
                    let tick_w = 1.0;
                    for (tip, dir_sign) in [(dg.dim_a, 1.0), (dg.dim_b, -1.0)] {
                        let base = Pt::new(
                            tip.x + dg.unit_dir.x * tick_len * dir_sign,
                            tip.y + dg.unit_dir.y * tick_len * dir_sign,
                        );
                        let p_l = Pt::new(base.x + dg.unit_normal.x * tick_w, base.y + dg.unit_normal.y * tick_w);
                        let p_r = Pt::new(base.x - dg.unit_normal.x * tick_w, base.y - dg.unit_normal.y * tick_w);
                        let pts = format!(
                            "{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}",
                            map_x(tip.x), map_y(tip.y),
                            map_x(p_l.x), map_y(p_l.y),
                            map_x(p_r.x), map_y(p_r.y)
                        );
                        w.empty("polygon", &[("points", &pts), ("fill", &col)]);
                    }
                    let tx = f2(map_x(dg.text_pos.x));
                    let ty = f2(map_y(dg.text_pos.y));
                    w.elem_text(
                        "text",
                        &[
                            ("x", &tx),
                            ("y", &ty),
                            ("fill", &col),
                            ("font-family", "monospace"),
                            ("font-size", "3.6"),
                            ("text-anchor", "middle"),
                        ],
                        &dg.label,
                    );
                    w.close("g");
                }
                EntityKind::Text { pos, height, rotation_deg, content } => {
                    let tx = f2(map_x(pos.x));
                    let ty = f2(map_y(pos.y));
                    let fs = f2(height.max(1.5));
                    if libm::fabs(*rotation_deg) > 0.1 {
                        let xf = format!("rotate({:.2} {tx} {ty})", -rotation_deg);
                        w.elem_text(
                            "text",
                            &[
                                ("x", &tx), ("y", &ty), ("fill", &col),
                                ("font-family", "monospace"), ("font-size", &fs),
                                ("transform", &xf),
                            ],
                            content,
                        );
                    } else {
                        w.elem_text(
                            "text",
                            &[
                                ("x", &tx), ("y", &ty), ("fill", &col),
                                ("font-family", "monospace"), ("font-size", &fs),
                            ],
                            content,
                        );
                    }
                }
            }
        }
        w.close("g");
    }

    w.close("svg");
    w.finish()
}

// ============================================================================
// Scale Technical PDF 1.4 Exporter (Landscape A4: 842 x 595 pt = 297 x 210 mm)
// ============================================================================

/// Draw a dashed or continuous line segment in PDF points.
fn pdf_draw_styled_line(
    page: &mut PdfPage,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    col: PdfColor,
    lw_tenths: i32,
    lt: LineType,
) {
    match lt {
        LineType::Continuous => {
            page.draw_line(
                libm::round(x1) as i32,
                libm::round(y1) as i32,
                libm::round(x2) as i32,
                libm::round(y2) as i32,
                col,
                lw_tenths,
            );
        }
        LineType::Dashed | LineType::Center => {
            let dx = x2 - x1;
            let dy = y2 - y1;
            let len = libm::sqrt(dx * dx + dy * dy);
            if len < 2.0 {
                page.draw_line(x1 as i32, y1 as i32, x2 as i32, y2 as i32, col, lw_tenths);
                return;
            }
            let pattern: &[f64] = match lt {
                LineType::Center => &[14.0, 4.0, 3.0, 4.0],
                _ => &[8.0, 4.0],
            };
            let mut dist = 0.0;
            let mut idx = 0usize;
            while dist < len {
                let seg = pattern[idx % pattern.len()];
                let next = (dist + seg).min(len);
                if idx % 2 == 0 {
                    let t0 = dist / len;
                    let t1 = next / len;
                    page.draw_line(
                        libm::round(x1 + dx * t0) as i32,
                        libm::round(y1 + dy * t0) as i32,
                        libm::round(x1 + dx * t1) as i32,
                        libm::round(y1 + dy * t1) as i32,
                        col,
                        lw_tenths,
                    );
                }
                dist = next;
                idx += 1;
            }
        }
    }
}

/// Export visible CAD entities to a Scale Technical PDF 1.4 A4 Landscape blueprint sheet.
pub fn export_pdf(title: &str, layers: &[CadLayer], entities: &[CadEntity]) -> Vec<u8> {
    // Landscape A4: 297 x 210 mm = 842 x 595 pt (exact 1 mm = 72 / 25.4 = 2.83465 pt)
    const PAGE_W: i32 = 842;
    const PAGE_H: i32 = 595;
    const MARGIN_X: f64 = 28.0;
    const MARGIN_TOP: f64 = 44.0;
    const MARGIN_BOT: f64 = 28.0;
    const PT_PER_MM: f64 = 72.0 / 25.4;

    let bb = drawing_bounds(layers, entities);
    let draw_w_mm = bb.width().max(10.0);
    let draw_h_mm = bb.height().max(10.0);

    let avail_w = (PAGE_W as f64) - 2.0 * MARGIN_X;
    let avail_h = (PAGE_H as f64) - MARGIN_TOP - MARGIN_BOT;

    // Use exact 1:1 millimeter scale when drawing fits comfortably; else fit cleanly
    let fit_scale = (avail_w / draw_w_mm).min(avail_h / draw_h_mm);
    let (scale_pt_per_mm, scale_label) = if fit_scale >= PT_PER_MM * 0.88 {
        (PT_PER_MM * 0.90, String::from("Scale 1:1 (A4 Landscape, mm)"))
    } else {
        let ratio = PT_PER_MM / fit_scale.max(0.01);
        (fit_scale * 0.94, format!("Scale 1:{ratio:.2} (Fit A4, mm)"))
    };

    let used_w = draw_w_mm * scale_pt_per_mm;
    let used_h = draw_h_mm * scale_pt_per_mm;
    let off_x = MARGIN_X + (avail_w - used_w) * 0.5;
    let off_y_top = MARGIN_TOP + (avail_h - used_h) * 0.5;

    let map_x = |wx: f64| -> f64 { off_x + (wx - bb.min_x) * scale_pt_per_mm };
    let map_y = |wy: f64| -> f64 { off_y_top + (bb.max_y - wy) * scale_pt_per_mm };

    let mut page = PdfPage::new(PAGE_W, PAGE_H);

    // Crisp technical paper white background & engineering sheet frame
    page.fill_rect(0, 0, PAGE_W, PAGE_H, PdfColor::rgb(255, 255, 255));
    page.fill_rect(0, 0, PAGE_W, 30, PdfColor::rgb(15, 23, 42));
    page.draw_text(
        18,
        20,
        12,
        PdfFont::HelveticaBold,
        PdfColor::rgb(248, 250, 252),
        &format!("CADStudio Pro Technical Sheet  |  {title}"),
    );
    page.draw_text(
        PAGE_W - 220,
        20,
        10,
        PdfFont::Courier,
        PdfColor::rgb(148, 163, 184),
        &scale_label,
    );
    page.stroke_rect(14, 34, PAGE_W - 28, PAGE_H - 48, PdfColor::rgb(51, 65, 85), 8);

    // Subtle 20mm engineering background grid
    let grid_col = PdfColor::rgb(236, 241, 247);
    let mut gx = libm::ceil(bb.min_x / 20.0) * 20.0;
    while gx <= bb.max_x {
        let px = libm::round(map_x(gx)) as i32;
        page.draw_line(px, 36, px, PAGE_H - 16, grid_col, 3);
        gx += 20.0;
    }
    let mut gy = libm::ceil(bb.min_y / 20.0) * 20.0;
    while gy <= bb.max_y {
        let py = libm::round(map_y(gy)) as i32;
        page.draw_line(16, py, PAGE_W - 16, py, grid_col, 3);
        gy += 20.0;
    }

    // Draw every visible entity as crisp PDF vectors
    for ent in entities {
        if !is_layer_visible(layers, &ent.layer) {
            continue;
        }
        let aci = resolve_entity_aci(ent, layers);
        let (r, g, b) = aci_to_print_rgb(aci);
        let col = PdfColor::rgb(r, g, b);
        let lt = resolve_entity_linetype(ent, layers);
        let lw_tenths = libm::round(resolve_entity_lineweight(ent, layers) * 28.0)
            .clamp(5.0, 24.0) as i32;

        match &ent.kind {
            EntityKind::Line { p1, p2 } => {
                pdf_draw_styled_line(
                    &mut page,
                    map_x(p1.x), map_y(p1.y),
                    map_x(p2.x), map_y(p2.y),
                    col, lw_tenths, lt,
                );
            }
            EntityKind::LwPolyline { points, closed } => {
                for w in points.windows(2) {
                    pdf_draw_styled_line(
                        &mut page,
                        map_x(w[0].x), map_y(w[0].y),
                        map_x(w[1].x), map_y(w[1].y),
                        col, lw_tenths, lt,
                    );
                }
                if *closed && points.len() >= 3 {
                    let a = points[points.len() - 1];
                    let b = points[0];
                    pdf_draw_styled_line(
                        &mut page,
                        map_x(a.x), map_y(a.y),
                        map_x(b.x), map_y(b.y),
                        col, lw_tenths, lt,
                    );
                }
            }
            EntityKind::Rect { x, y, w, h } => {
                let cs = rect_corners(*x, *y, *w, *h);
                for i in 0..4 {
                    let a = cs[i];
                    let b = cs[(i + 1) % 4];
                    pdf_draw_styled_line(
                        &mut page,
                        map_x(a.x), map_y(a.y),
                        map_x(b.x), map_y(b.y),
                        col, lw_tenths, lt,
                    );
                }
            }
            EntityKind::Circle { center, radius } => {
                let pts = sample_circle_points(*center, *radius, 48);
                for i in 0..pts.len() {
                    let a = pts[i];
                    let b = pts[(i + 1) % pts.len()];
                    pdf_draw_styled_line(
                        &mut page,
                        map_x(a.x), map_y(a.y),
                        map_x(b.x), map_y(b.y),
                        col, lw_tenths, lt,
                    );
                }
            }
            EntityKind::Arc { center, radius, start_deg, end_deg } => {
                let pts = sample_arc_points(*center, *radius, *start_deg, *end_deg, 32);
                for w in pts.windows(2) {
                    pdf_draw_styled_line(
                        &mut page,
                        map_x(w[0].x), map_y(w[0].y),
                        map_x(w[1].x), map_y(w[1].y),
                        col, lw_tenths, lt,
                    );
                }
            }
            EntityKind::Dimension { p1, p2, offset, label_override } => {
                let dg = compute_dimension_geom(*p1, *p2, *offset, label_override.as_deref());
                pdf_draw_styled_line(
                    &mut page,
                    map_x(dg.ext1_a.x), map_y(dg.ext1_a.y),
                    map_x(dg.ext1_b.x), map_y(dg.ext1_b.y),
                    col, 5, LineType::Continuous,
                );
                pdf_draw_styled_line(
                    &mut page,
                    map_x(dg.ext2_a.x), map_y(dg.ext2_a.y),
                    map_x(dg.ext2_b.x), map_y(dg.ext2_b.y),
                    col, 5, LineType::Continuous,
                );
                pdf_draw_styled_line(
                    &mut page,
                    map_x(dg.dim_a.x), map_y(dg.dim_a.y),
                    map_x(dg.dim_b.x), map_y(dg.dim_b.y),
                    col, 8, LineType::Continuous,
                );
                // Dimension arrowheads
                for (tip, dir_sign) in [(dg.dim_a, 1.0), (dg.dim_b, -1.0)] {
                    let base = Pt::new(
                        tip.x + dg.unit_dir.x * 2.5 * dir_sign,
                        tip.y + dg.unit_dir.y * 2.5 * dir_sign,
                    );
                    let p_l = Pt::new(base.x + dg.unit_normal.x * 0.9, base.y + dg.unit_normal.y * 0.9);
                    let p_r = Pt::new(base.x - dg.unit_normal.x * 0.9, base.y - dg.unit_normal.y * 0.9);
                    pdf_draw_styled_line(
                        &mut page,
                        map_x(tip.x), map_y(tip.y), map_x(p_l.x), map_y(p_l.y),
                        col, 7, LineType::Continuous,
                    );
                    pdf_draw_styled_line(
                        &mut page,
                        map_x(tip.x), map_y(tip.y), map_x(p_r.x), map_y(p_r.y),
                        col, 7, LineType::Continuous,
                    );
                }
                page.draw_text(
                    libm::round(map_x(dg.text_pos.x) - (dg.label.len() as f64) * 2.2) as i32,
                    libm::round(map_y(dg.text_pos.y)) as i32,
                    8,
                    PdfFont::Courier,
                    col,
                    &dg.label,
                );
            }
            EntityKind::Text { pos, height, content, .. } => {
                let sz = libm::round(*height * scale_pt_per_mm * 0.95).clamp(7.0, 18.0) as i32;
                page.draw_text(
                    libm::round(map_x(pos.x)) as i32,
                    libm::round(map_y(pos.y)) as i32,
                    sz,
                    PdfFont::HelveticaBold,
                    col,
                    content,
                );
            }
        }
    }

    let mut doc = PdfDoc::new(title);
    doc.author = String::from("CADStudio Pro (FreeModOS)");
    doc.add_page(page);
    doc.finish()
}
