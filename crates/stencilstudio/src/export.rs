//! StencilStudio Pro — Industry-standard Plotter / Laser / CNC exporters (`no_std + alloc`):
//! 1. **SVG Cutting File** (`.svg` — exact `mm` `width`/`height`/`viewBox`, color-coded `Cut`/`Score`/`Engrave`/`Bridge` `<g>` groups, bridge-notched cut paths)
//! 2. **ASCII DXF** (`.dxf` — AutoCAD R12 `AC1009`, millimeter `$INSUNITS=4`, `CUT`/`SCORE`/`ENGRAVE`/`BRIDGE` layers)
//! 3. **Laser/Plotter G-Code** (`.gcode` — real `G21 G90 G17 G0/G1 M3/M5` feedrate/power toolpaths)
//! 4. **1:1 Print Template PDF 1.4** (`.pdf` — exact `1 mm = 72/25.4 pt` true-scale vector template with calibration ruler)

use alloc::{format, string::String, vec::Vec};
use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage, XmlWriter};

use crate::engine::{
    OpLayer, StencilDoc, CUT_FEED_MM_MIN, ENGRAVE_FEED_MM_MIN, RAPID_FEED_MM_MIN, SCORE_FEED_MM_MIN,
};
use crate::geom::Pt;

const PT_PER_MM: f32 = 72.0 / 25.4;

fn path_d_mm(pts: &[Pt], closed: bool) -> String {
    if pts.is_empty() {
        return String::new();
    }
    let mut d = String::with_capacity(pts.len() * 16);
    d.push_str(&format!("M {:.2} {:.2}", pts[0].x, pts[0].y));
    for p in &pts[1..] {
        d.push_str(&format!(" L {:.2} {:.2}", p.x, p.y));
    }
    if closed {
        d.push_str(" Z");
    }
    d
}

// ============================================================================
// 1. SVG Cutting File Export (Exact Millimeter Units + Color-Coded <g> Layers)
// ============================================================================

pub fn export_svg(doc: &StencilDoc) -> String {
    let w_str = format!("{:.2}mm", doc.mat_w_mm);
    let h_str = format!("{:.2}mm", doc.mat_h_mm);
    let vb = format!("0 0 {:.2} {:.2}", doc.mat_w_mm, doc.mat_h_mm);

    let mut w = XmlWriter::with_decl();
    w.open(
        "svg",
        &[
            ("xmlns", "http://www.w3.org/2000/svg"),
            ("version", "1.1"),
            ("width", &w_str),
            ("height", &h_str),
            ("viewBox", &vb),
        ],
    );
    w.raw("\n  ");
    w.elem_text(
        "title",
        &[],
        &format!(
            "StencilStudio Pro — {:.0}x{:.0} mm Cutting Layout (Cut {:.1} mm, Islands {})",
            doc.mat_w_mm,
            doc.mat_h_mm,
            doc.report.cut_length_mm,
            doc.report.floating_islands.len()
        ),
    );
    w.raw("\n");

    // 1. Engrave Layer (Amber)
    let engrave_paths = doc.toolpaths_for_layer(OpLayer::Engrave);
    w.raw("  ");
    w.open(
        "g",
        &[
            ("id", "layer-engrave"),
            ("data-name", "Engrave"),
            ("fill", "none"),
            ("stroke", OpLayer::Engrave.rgb_hex()),
            ("stroke-width", "0.25"),
            ("stroke-linecap", "round"),
            ("stroke-linejoin", "round"),
        ],
    );
    w.raw("\n");
    for (pts, closed) in &engrave_paths {
        let d = path_d_mm(pts, *closed);
        if !d.is_empty() {
            w.raw("    ");
            w.empty("path", &[("d", &d)]);
            w.raw("\n");
        }
    }
    w.raw("  ");
    w.close("g");
    w.raw("\n");

    // 2. Score Layer (Blue, dashed fold lines)
    let score_paths = doc.toolpaths_for_layer(OpLayer::Score);
    w.raw("  ");
    w.open(
        "g",
        &[
            ("id", "layer-score"),
            ("data-name", "Score"),
            ("fill", "none"),
            ("stroke", OpLayer::Score.rgb_hex()),
            ("stroke-width", "0.25"),
            ("stroke-dasharray", "3 2"),
        ],
    );
    w.raw("\n");
    for (pts, closed) in &score_paths {
        let d = path_d_mm(pts, *closed);
        if !d.is_empty() {
            w.raw("    ");
            w.empty("path", &[("d", &d)]);
            w.raw("\n");
        }
    }
    w.raw("  ");
    w.close("g");
    w.raw("\n");

    // 3. Cut Layer (Red, bridge-notched cut paths + optional weeding box!)
    let cut_paths = doc.toolpaths_for_layer(OpLayer::Cut);
    w.raw("  ");
    w.open(
        "g",
        &[
            ("id", "layer-cut"),
            ("data-name", "Cut"),
            ("fill", "none"),
            ("stroke", OpLayer::Cut.rgb_hex()),
            ("stroke-width", "0.25"),
            ("stroke-linecap", "round"),
            ("stroke-linejoin", "round"),
        ],
    );
    w.raw("\n");
    for (pts, closed) in &cut_paths {
        let d = path_d_mm(pts, *closed);
        if !d.is_empty() {
            w.raw("    ");
            w.empty("path", &[("d", &d)]);
            w.raw("\n");
        }
    }
    w.raw("  ");
    w.close("g");
    w.raw("\n");

    // 4. Bridge Reference Layer (Emerald guides showing intact stencil ties)
    let bridges = doc.active_bridges();
    if !bridges.is_empty() {
        w.raw("  ");
        w.open(
            "g",
            &[
                ("id", "layer-bridge"),
                ("data-name", "Bridge"),
                ("fill", OpLayer::Bridge.rgb_hex()),
                ("fill-opacity", "0.28"),
                ("stroke", OpLayer::Bridge.rgb_hex()),
                ("stroke-width", "0.20"),
            ],
        );
        w.raw("\n");
        for br in &bridges {
            let d = path_d_mm(&br.corners(), true);
            w.raw("    ");
            w.empty("path", &[("d", &d)]);
            w.raw("\n");
        }
        w.raw("  ");
        w.close("g");
        w.raw("\n");
    }

    // 5. Registration Marks Layer (Corner print-then-cut registration marks)
    let reg_segs = doc.registration_mark_segments();
    if !reg_segs.is_empty() {
        w.raw("  ");
        w.open(
            "g",
            &[
                ("id", "layer-registration"),
                ("data-name", "Registration"),
                ("fill", "none"),
                ("stroke", "#0f172a"),
                ("stroke-width", "0.35"),
            ],
        );
        w.raw("\n");
        for (a, b) in reg_segs {
            let x1 = format!("{:.2}", a.x);
            let y1 = format!("{:.2}", a.y);
            let x2 = format!("{:.2}", b.x);
            let y2 = format!("{:.2}", b.y);
            w.raw("    ");
            w.empty("line", &[("x1", &x1), ("y1", &y1), ("x2", &x2), ("y2", &y2)]);
            w.raw("\n");
        }
        w.raw("  ");
        w.close("g");
        w.raw("\n");
    }

    w.close("svg");
    w.raw("\n");
    w.finish()
}

// ============================================================================
// 2. ASCII DXF Export (AutoCAD R12 AC1009, Millimeters, CUT/SCORE/ENGRAVE)
// ============================================================================

fn dxf_push_layer(out: &mut String, name: &str, aci_color: u8) {
    out.push_str(&format!(
        "0\nLAYER\n2\n{name}\n70\n0\n62\n{aci_color}\n6\nCONTINUOUS\n"
    ));
}

fn dxf_push_polyline(out: &mut String, layer: &str, pts: &[Pt], closed: bool, mat_h: f32) {
    if pts.len() < 2 {
        return;
    }
    if pts.len() == 2 && !closed {
        let a = pts[0];
        let b = pts[1];
        out.push_str(&format!(
            "0\nLINE\n8\n{layer}\n10\n{:.3}\n20\n{:.3}\n30\n0.0\n11\n{:.3}\n21\n{:.3}\n31\n0.0\n",
            a.x,
            mat_h - a.y,
            b.x,
            mat_h - b.y
        ));
        return;
    }
    let flags = if closed { 1 } else { 0 };
    out.push_str(&format!(
        "0\nPOLYLINE\n8\n{layer}\n66\n1\n70\n{flags}\n"
    ));
    for p in pts {
        out.push_str(&format!(
            "0\nVERTEX\n8\n{layer}\n10\n{:.3}\n20\n{:.3}\n30\n0.0\n",
            p.x,
            mat_h - p.y
        ));
    }
    out.push_str(&format!("0\nSEQEND\n8\n{layer}\n"));
}

pub fn export_dxf(doc: &StencilDoc) -> String {
    let mut out = String::with_capacity(8192);
    // HEADER section (AC1009 = R12 universally supported, $INSUNITS=4 = millimeters)
    out.push_str("0\nSECTION\n2\nHEADER\n");
    out.push_str("9\n$ACADVER\n1\nAC1009\n");
    out.push_str("9\n$INSUNITS\n70\n4\n");
    out.push_str("9\n$EXTMIN\n10\n0.0\n20\n0.0\n30\n0.0\n");
    out.push_str(&format!(
        "9\n$EXTMAX\n10\n{:.3}\n20\n{:.3}\n30\n0.0\n",
        doc.mat_w_mm, doc.mat_h_mm
    ));
    out.push_str("0\nENDSEC\n");

    // TABLES section with explicit CUT, SCORE, ENGRAVE, BRIDGE, REGISTRATION layers
    out.push_str("0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n5\n");
    dxf_push_layer(&mut out, "CUT", 1); // ACI 1 = Red
    dxf_push_layer(&mut out, "SCORE", 5); // ACI 5 = Blue
    dxf_push_layer(&mut out, "ENGRAVE", 2); // ACI 2 = Yellow/Amber
    dxf_push_layer(&mut out, "BRIDGE", 3); // ACI 3 = Green
    dxf_push_layer(&mut out, "REGISTRATION", 7); // ACI 7 = White/Black
    out.push_str("0\nENDTAB\n0\nENDSEC\n");

    // ENTITIES section (Y flipped to CAD bottom-up coordinates)
    out.push_str("0\nSECTION\n2\nENTITIES\n");
    let mh = doc.mat_h_mm;
    for (layer, dxf_name) in [
        (OpLayer::Cut, "CUT"),
        (OpLayer::Score, "SCORE"),
        (OpLayer::Engrave, "ENGRAVE"),
    ] {
        for (pts, closed) in doc.toolpaths_for_layer(layer) {
            dxf_push_polyline(&mut out, dxf_name, &pts, closed, mh);
        }
    }
    for br in doc.active_bridges() {
        dxf_push_polyline(&mut out, "BRIDGE", &br.corners(), true, mh);
    }
    for (a, b) in doc.registration_mark_segments() {
        dxf_push_polyline(&mut out, "REGISTRATION", &[a, b], false, mh);
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

// ============================================================================
// 3. Laser / Plotter G-Code Export (GRBL / Marlin G21 G90 G0/G1 M3/M5)
// ============================================================================

pub fn export_gcode(doc: &StencilDoc) -> String {
    let mut out = String::with_capacity(8192);
    out.push_str("; StencilStudio Pro — Laser / Plotter CNC G-Code\n");
    out.push_str(&format!(
        "; Cutting Mat: {:.1} x {:.1} mm | HTV Mirror: {}\n",
        doc.mat_w_mm,
        doc.mat_h_mm,
        if doc.mirrored_htv { "ON" } else { "OFF" }
    ));
    out.push_str(&format!(
        "; Cut: {:.1} mm | Score: {:.1} mm | Engrave: {:.1} mm | Est Time: {}\n",
        doc.report.cut_length_mm,
        doc.report.score_length_mm,
        doc.report.engrave_length_mm,
        doc.report.format_time()
    ));
    out.push_str(&format!(
        "; Island Check: {} floating island(s), {} bridged\n",
        doc.report.floating_islands.len(),
        doc.report.bridged_islands
    ));
    out.push_str("G21 ; Millimeters\n");
    out.push_str("G90 ; Absolute positioning\n");
    out.push_str("G17 ; XY plane\n");
    out.push_str("M5  ; Laser off / Blade up\n");
    out.push_str(&format!("G0 X0.000 Y0.000 F{:.0}\n", RAPID_FEED_MM_MIN));

    let mh = doc.mat_h_mm;
    let ops = [
        (OpLayer::Engrave, "ENGRAVE", 350u16, ENGRAVE_FEED_MM_MIN),
        (OpLayer::Score, "SCORE", 550u16, SCORE_FEED_MM_MIN),
        (OpLayer::Cut, "CUT", 1000u16, CUT_FEED_MM_MIN),
    ];

    for (layer, tag, power_s, feed) in ops {
        let paths = doc.toolpaths_for_layer(layer);
        if paths.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "\n; === Layer: {tag} (Power S{power_s}, Feed F{feed:.0} mm/min, {} paths) ===\n",
            paths.len()
        ));
        for (pts, closed) in &paths {
            if pts.len() < 2 {
                continue;
            }
            let p0 = pts[0];
            out.push_str("M5\n");
            out.push_str(&format!("G0 X{:.3} Y{:.3}\n", p0.x, mh - p0.y));
            out.push_str(&format!("M3 S{power_s}\n"));
            let mut first_g1 = true;
            for p in &pts[1..] {
                if first_g1 {
                    out.push_str(&format!("G1 X{:.3} Y{:.3} F{:.0}\n", p.x, mh - p.y, feed));
                    first_g1 = false;
                } else {
                    out.push_str(&format!("G1 X{:.3} Y{:.3}\n", p.x, mh - p.y));
                }
            }
            if *closed {
                out.push_str(&format!("G1 X{:.3} Y{:.3}\n", p0.x, mh - p0.y));
            }
            out.push_str("M5\n");
        }
    }

    out.push_str("\n; === Program End ===\n");
    out.push_str("M5\n");
    out.push_str(&format!("G0 X0.000 Y0.000 F{:.0}\n", RAPID_FEED_MM_MIN));
    out.push_str("M2\n");
    out
}

// ============================================================================
// 4. 1:1 Physical Scale Print Template PDF 1.4 Export
// ============================================================================

pub fn export_pdf(doc: &StencilDoc) -> Vec<u8> {
    let margin_pt = libm::roundf(14.0 * PT_PER_MM) as i32; // ~40 pt
    let header_pt = 42i32;
    let footer_pt = 36i32;
    let mat_w_pt = libm::roundf(doc.mat_w_mm * PT_PER_MM) as i32;
    let mat_h_pt = libm::roundf(doc.mat_h_mm * PT_PER_MM) as i32;
    let page_w = mat_w_pt + margin_pt * 2;
    let page_h = mat_h_pt + header_pt + footer_pt + margin_pt;

    let mut pdf = PdfDoc::new("StencilStudio Pro — 1:1 Print Template");
    let mut page = PdfPage::new(page_w, page_h);

    // Header banner
    page.fill_rect(0, 0, page_w, header_pt, PdfColor::rgb(15, 23, 42));
    page.draw_text(
        margin_pt,
        26,
        14,
        PdfFont::HelveticaBold,
        PdfColor::rgb(248, 250, 252),
        &format!(
            "StencilStudio Pro  |  1:1 Scale Cutting Template ({:.0}x{:.0} mm)",
            doc.mat_w_mm, doc.mat_h_mm
        ),
    );
    let mirror_tag = if doc.mirrored_htv { "HTV MIRRORED" } else { "STANDARD" };
    page.draw_text(
        page_w - margin_pt - 240,
        26,
        10,
        PdfFont::Courier,
        PdfColor::rgb(148, 163, 184),
        &format!(
            "Print at 100% Scale | {} | Islands: {}",
            mirror_tag,
            doc.report.floating_islands.len()
        ),
    );

    let ox = margin_pt as f32;
    let oy = (header_pt + 10) as f32;
    let map_x = |mm_x: f32| -> i32 { libm::roundf(ox + mm_x * PT_PER_MM) as i32 };
    let map_y = |mm_y: f32| -> i32 { libm::roundf(oy + mm_y * PT_PER_MM) as i32 };

    // Cutting mat frame + light 50 mm reference grid
    page.stroke_rect(margin_pt, header_pt + 10, mat_w_pt, mat_h_pt, PdfColor::rgb(148, 163, 184), 8);
    let grid_col = PdfColor::rgb(226, 232, 240);
    let mut g = 50.0f32;
    while g < doc.mat_w_mm - 1.0 {
        let gx = map_x(g);
        page.draw_line(gx, map_y(0.0), gx, map_y(doc.mat_h_mm), grid_col, 3);
        g += 50.0;
    }
    let mut gy_mm = 50.0f32;
    while gy_mm < doc.mat_h_mm - 1.0 {
        let gy = map_y(gy_mm);
        page.draw_line(map_x(0.0), gy, map_x(doc.mat_w_mm), gy, grid_col, 3);
        gy_mm += 50.0;
    }

    // Registration Marks
    let reg_col = PdfColor::rgb(15, 23, 42);
    for (a, b) in doc.registration_mark_segments() {
        page.draw_line(map_x(a.x), map_y(a.y), map_x(b.x), map_y(b.y), reg_col, 10);
    }

    // Draw Bridge reference bars (emerald outline)
    let br_col = PdfColor::rgb(16, 185, 129);
    for br in doc.active_bridges() {
        let c = br.corners();
        for i in 0..4 {
            let p0 = c[i];
            let p1 = c[(i + 1) % 4];
            page.draw_line(map_x(p0.x), map_y(p0.y), map_x(p1.x), map_y(p1.y), br_col, 8);
        }
    }

    // Draw Engrave (amber), Score (blue), Cut (red, bridge-notched!)
    for (layer, col, width_tenths) in [
        (OpLayer::Engrave, PdfColor::rgb(245, 158, 11), 8),
        (OpLayer::Score, PdfColor::rgb(59, 130, 246), 8),
        (OpLayer::Cut, PdfColor::rgb(239, 68, 68), 10),
    ] {
        for (pts, closed) in doc.toolpaths_for_layer(layer) {
            if pts.len() < 2 {
                continue;
            }
            let segs = if closed { pts.len() } else { pts.len() - 1 };
            for i in 0..segs {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                page.draw_line(map_x(a.x), map_y(a.y), map_x(b.x), map_y(b.y), col, width_tenths);
            }
        }
    }

    // Footer: 50 mm physical scale calibration bar + Telemetry legend
    let fy = header_pt + 10 + mat_h_pt + 14;
    let bar_w = libm::roundf(50.0 * PT_PER_MM) as i32;
    page.fill_rect(margin_pt, fy, bar_w, 8, PdfColor::rgb(15, 23, 42));
    page.draw_text(
        margin_pt,
        fy + 20,
        9,
        PdfFont::Courier,
        PdfColor::rgb(51, 65, 85),
        "|<--- 50.0 mm (1.97 in) 1:1 Scale Check --->|",
    );
    page.draw_text(
        margin_pt + bar_w + 24,
        fy + 14,
        9,
        PdfFont::Helvetica,
        PdfColor::rgb(30, 41, 59),
        &format!(
            "RED=Cut ({:.1}mm)  BLUE=Score ({:.1}mm)  AMBER=Engrave ({:.1}mm)  GREEN=Bridge  |  Est: {}",
            doc.report.cut_length_mm,
            doc.report.score_length_mm,
            doc.report.engrave_length_mm,
            doc.report.format_time()
        ),
    );

    pdf.add_page(page);
    pdf.finish()
}
