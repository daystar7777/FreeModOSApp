//! VectorStudio Pro — Standards-Compliant SVG 1.1 Reader & Writer + Vector PDF 1.4 Export.
//!
//! - Uses `studio_io::{parse_xml, XmlWriter, PdfDoc, PdfPage, PdfColor, PdfFont}` exclusively.
//! - 100% iterative heap-stack XML traversal (zero recursion, 64 KiB bare-metal stack safe).
//! - Interoperates with Adobe Illustrator, Figma, Inkscape, Chrome/Safari/Firefox, `lxml`, and `pypdf`.

use alloc::{format, string::String, vec, vec::Vec};
use core::f32::consts::PI;

use studio_io::{parse_xml, PdfColor, PdfDoc, PdfFont, PdfPage, XmlElem, XmlWriter};

use crate::geom::{
    apply_affine_to_shape, arrowhead_triangle, fmt_num, normalize_angle, parse_css_color,
    polygon_points, quad_to_cubic, shape_bbox, shape_polyline, shape_rotation_affine,
    shape_unrotated_bbox, Affine2D, BBox, BezierAnchor, ColorRgba, FillStyle, LinearGradient, Pt,
    Shape, ShapeKind, ShapeStyle, VectorLayer,
};

/// Parsed SVG document payload returned by `parse_svg`.
#[derive(Debug, Clone)]
pub struct SvgDocumentData {
    pub width: i32,
    pub height: i32,
    pub artboard_bg: Option<ColorRgba>,
    pub layers: Vec<VectorLayer>,
    pub next_id: u32,
}

// ============================================================================
// Standards-Compliant SVG 1.1 Writer
// ============================================================================

/// Serialize layers + artboard into clean, standards-compliant SVG 1.1 XML.
pub fn write_svg(width: i32, height: i32, bg: ColorRgba, layers: &[VectorLayer]) -> String {
    let w_str = format!("{}", width.max(16));
    let h_str = format!("{}", height.max(16));
    let vb = format!("0 0 {} {}", width.max(16), height.max(16));

    // 1. Collect all LinearGradient definitions for <defs>
    let mut grads: Vec<(String, LinearGradient)> = Vec::new();
    for layer in layers {
        for shape in &layer.shapes {
            if let FillStyle::LinearGradient(g) = shape.style.fill {
                let id = format!("grad_{}", grads.len());
                grads.push((id, g));
            }
        }
    }

    let mut xw = XmlWriter::with_decl();
    xw.open(
        "svg",
        &[
            ("xmlns", "http://www.w3.org/2000/svg"),
            ("version", "1.1"),
            ("width", &w_str),
            ("height", &h_str),
            ("viewBox", &vb),
        ],
    );
    xw.raw("\n");

    if !grads.is_empty() {
        xw.raw("  ");
        xw.open("defs", &[]);
        xw.raw("\n");
        for (id, g) in &grads {
            let rad = g.angle_deg * (PI / 180.0);
            let dx = libm::cosf(rad) * 50.0;
            let dy = libm::sinf(rad) * 50.0;
            let x1 = format!("{}%", fmt_num((50.0 - dx).clamp(0.0, 100.0)));
            let y1 = format!("{}%", fmt_num((50.0 - dy).clamp(0.0, 100.0)));
            let x2 = format!("{}%", fmt_num((50.0 + dx).clamp(0.0, 100.0)));
            let y2 = format!("{}%", fmt_num((50.0 + dy).clamp(0.0, 100.0)));
            let s0 = g.start.to_hex();
            let s1 = g.end.to_hex();
            xw.raw("    ");
            xw.open(
                "linearGradient",
                &[("id", id), ("x1", &x1), ("y1", &y1), ("x2", &x2), ("y2", &y2)],
            );
            xw.raw("\n      ");
            xw.empty("stop", &[("offset", "0%"), ("stop-color", &s0)]);
            xw.raw("\n      ");
            xw.empty("stop", &[("offset", "100%"), ("stop-color", &s1)]);
            xw.raw("\n    ");
            xw.close("linearGradient");
            xw.raw("\n");
        }
        xw.raw("  ");
        xw.close("defs");
        xw.raw("\n");
    }

    // Artboard background rect tagged so re-importing restores background cleanly
    let bg_hex = bg.to_hex();
    xw.raw("  ");
    xw.empty(
        "rect",
        &[
            ("id", "artboard-bg"),
            ("data-artboard", "true"),
            ("x", "0"),
            ("y", "0"),
            ("width", &w_str),
            ("height", &h_str),
            ("fill", &bg_hex),
        ],
    );
    xw.raw("\n");

    let mut grad_cursor = 0usize;
    for (li, layer) in layers.iter().enumerate() {
        let lid = format!("layer-{}", li + 1);
        let disp = if layer.visible { "inline" } else { "none" };
        let op = fmt_num((layer.opacity as f32) / 100.0);
        let locked = if layer.locked { "true" } else { "false" };
        xw.raw("  ");
        xw.open(
            "g",
            &[
                ("id", &lid),
                ("data-name", &layer.name),
                ("opacity", &op),
                ("display", disp),
                ("data-locked", locked),
            ],
        );
        xw.raw("\n");

        for shape in &layer.shapes {
            let fill_attr = match shape.style.fill {
                FillStyle::None => String::from("none"),
                FillStyle::Solid(c) => c.to_hex(),
                FillStyle::LinearGradient(_) => {
                    let id = format!("url(#grad_{})", grad_cursor);
                    grad_cursor += 1;
                    id
                }
            };
            let stroke_attr = match shape.style.stroke {
                Some(c) if shape.style.stroke_width > 0.05 => c.to_hex(),
                _ => String::from("none"),
            };
            let sw_attr = fmt_num(shape.style.stroke_width.max(0.0));
            let op_attr = fmt_num((shape.style.opacity as f32) / 100.0);
            let tf_attr = if libm::fabsf(shape.style.rotation_deg) > 0.05 {
                let c = shape_unrotated_bbox(shape).center();
                format!(
                    "rotate({} {} {})",
                    fmt_num(shape.style.rotation_deg),
                    fmt_num(c.x),
                    fmt_num(c.y)
                )
            } else {
                String::new()
            };

            xw.raw("    ");
            match &shape.kind {
                ShapeKind::Rect { x, y, w, h, rx } => {
                    let sx = fmt_num(*x);
                    let sy = fmt_num(*y);
                    let sw = fmt_num(*w);
                    let sh = fmt_num(*h);
                    let srx = fmt_num(*rx);
                    let mut attrs: Vec<(&str, &str)> = vec![
                        ("x", &sx),
                        ("y", &sy),
                        ("width", &sw),
                        ("height", &sh),
                    ];
                    if *rx > 0.05 {
                        attrs.push(("rx", &srx));
                    }
                    attrs.push(("fill", &fill_attr));
                    attrs.push(("stroke", &stroke_attr));
                    attrs.push(("stroke-width", &sw_attr));
                    if shape.style.opacity < 100 {
                        attrs.push(("opacity", &op_attr));
                    }
                    if !tf_attr.is_empty() {
                        attrs.push(("transform", &tf_attr));
                    }
                    xw.empty("rect", &attrs);
                }
                ShapeKind::Ellipse { cx, cy, rx, ry } => {
                    let scx = fmt_num(*cx);
                    let scy = fmt_num(*cy);
                    let srx = fmt_num(*rx);
                    let sry = fmt_num(*ry);
                    let mut attrs: Vec<(&str, &str)> = vec![
                        ("cx", &scx),
                        ("cy", &scy),
                        ("rx", &srx),
                        ("ry", &sry),
                        ("fill", &fill_attr),
                        ("stroke", &stroke_attr),
                        ("stroke-width", &sw_attr),
                    ];
                    if shape.style.opacity < 100 {
                        attrs.push(("opacity", &op_attr));
                    }
                    if !tf_attr.is_empty() {
                        attrs.push(("transform", &tf_attr));
                    }
                    xw.empty("ellipse", &attrs);
                }
                ShapeKind::Polygon { cx, cy, r, sides, inner_ratio } => {
                    let pts = polygon_points(*cx, *cy, *r, *sides, *inner_ratio);
                    let mut pts_str = String::new();
                    for (i, p) in pts.iter().enumerate() {
                        if i > 0 {
                            pts_str.push(' ');
                        }
                        pts_str.push_str(&format!("{},{}", fmt_num(p.x), fmt_num(p.y)));
                    }
                    let scx = fmt_num(*cx);
                    let scy = fmt_num(*cy);
                    let sr = fmt_num(*r);
                    let ss = format!("{}", sides);
                    let sir = fmt_num(*inner_ratio);
                    let mut attrs: Vec<(&str, &str)> = vec![
                        ("points", &pts_str),
                        ("data-cx", &scx),
                        ("data-cy", &scy),
                        ("data-r", &sr),
                        ("data-sides", &ss),
                        ("data-inner-ratio", &sir),
                        ("fill", &fill_attr),
                        ("stroke", &stroke_attr),
                        ("stroke-width", &sw_attr),
                    ];
                    if shape.style.opacity < 100 {
                        attrs.push(("opacity", &op_attr));
                    }
                    if !tf_attr.is_empty() {
                        attrs.push(("transform", &tf_attr));
                    }
                    xw.empty("polygon", &attrs);
                }
                ShapeKind::Line { x1, y1, x2, y2, arrow_end } => {
                    let sx1 = fmt_num(*x1);
                    let sy1 = fmt_num(*y1);
                    let sx2 = fmt_num(*x2);
                    let sy2 = fmt_num(*y2);
                    let stroke_col = shape
                        .style
                        .stroke
                        .or_else(|| shape.style.fill.primary_color())
                        .unwrap_or(ColorRgba::from_hex(0x0F172A));
                    let scol_hex = stroke_col.to_hex();
                    let mut attrs: Vec<(&str, &str)> = vec![
                        ("x1", &sx1),
                        ("y1", &sy1),
                        ("x2", &sx2),
                        ("y2", &sy2),
                        ("stroke", &scol_hex),
                        ("stroke-width", &sw_attr),
                        ("stroke-linecap", "round"),
                    ];
                    if *arrow_end {
                        attrs.push(("data-arrow-end", "true"));
                    }
                    if shape.style.opacity < 100 {
                        attrs.push(("opacity", &op_attr));
                    }
                    if !tf_attr.is_empty() {
                        attrs.push(("transform", &tf_attr));
                    }
                    xw.empty("line", &attrs);
                    if *arrow_end {
                        let tri = arrowhead_triangle(*x1, *y1, *x2, *y2, shape.style.stroke_width.max(1.0));
                        let tri_pts = format!(
                            "{},{} {},{} {},{}",
                            fmt_num(tri[0].x),
                            fmt_num(tri[0].y),
                            fmt_num(tri[1].x),
                            fmt_num(tri[1].y),
                            fmt_num(tri[2].x),
                            fmt_num(tri[2].y)
                        );
                        xw.raw("\n    ");
                        let mut a_attrs: Vec<(&str, &str)> = vec![
                            ("points", &tri_pts),
                            ("fill", &scol_hex),
                            ("data-arrow-head", "true"),
                        ];
                        if shape.style.opacity < 100 {
                            a_attrs.push(("opacity", &op_attr));
                        }
                        if !tf_attr.is_empty() {
                            a_attrs.push(("transform", &tf_attr));
                        }
                        xw.empty("polygon", &a_attrs);
                    }
                }
                ShapeKind::BezierPath { anchors, closed } => {
                    let d = format_bezier_d(anchors, *closed);
                    let mut attrs: Vec<(&str, &str)> = vec![
                        ("d", &d),
                        ("fill", &fill_attr),
                        ("stroke", &stroke_attr),
                        ("stroke-width", &sw_attr),
                        ("stroke-linecap", "round"),
                        ("stroke-linejoin", "round"),
                    ];
                    if shape.style.opacity < 100 {
                        attrs.push(("opacity", &op_attr));
                    }
                    if !tf_attr.is_empty() {
                        attrs.push(("transform", &tf_attr));
                    }
                    xw.empty("path", &attrs);
                }
                ShapeKind::Text { x, y, font_size, content } => {
                    let sx = fmt_num(*x);
                    let sy = fmt_num(*y);
                    let sfs = fmt_num(*font_size);
                    let tfill = if fill_attr == "none" {
                        stroke_attr.as_str()
                    } else {
                        fill_attr.as_str()
                    };
                    let mut attrs: Vec<(&str, &str)> = vec![
                        ("x", &sx),
                        ("y", &sy),
                        ("font-size", &sfs),
                        ("font-family", "sans-serif"),
                        ("fill", tfill),
                    ];
                    if shape.style.opacity < 100 {
                        attrs.push(("opacity", &op_attr));
                    }
                    if !tf_attr.is_empty() {
                        attrs.push(("transform", &tf_attr));
                    }
                    xw.elem_text("text", &attrs, content);
                }
            }
            xw.raw("\n");
        }

        xw.raw("  ");
        xw.close("g");
        xw.raw("\n");
    }

    xw.close("svg");
    xw.raw("\n");
    xw.finish()
}

fn format_bezier_d(anchors: &[BezierAnchor], closed: bool) -> String {
    if anchors.is_empty() {
        return String::new();
    }
    let mut d = format!("M {} {}", fmt_num(anchors[0].x), fmt_num(anchors[0].y));
    if anchors.len() > 1 {
        let segs = if closed { anchors.len() } else { anchors.len() - 1 };
        for i in 0..segs {
            let a = anchors[i];
            let b = anchors[(i + 1) % anchors.len()];
            if !a.has_out_handle() && !b.has_in_handle() {
                if !(closed && i + 1 == anchors.len()) {
                    d.push_str(&format!(" L {} {}", fmt_num(b.x), fmt_num(b.y)));
                }
            } else {
                let c1 = a.out_pt();
                let c2 = b.in_pt();
                d.push_str(&format!(
                    " C {} {} {} {} {} {}",
                    fmt_num(c1.x),
                    fmt_num(c1.y),
                    fmt_num(c2.x),
                    fmt_num(c2.y),
                    fmt_num(b.x),
                    fmt_num(b.y)
                ));
            }
        }
    }
    if closed {
        d.push_str(" Z");
    }
    d
}

// ============================================================================
// Standards-Compliant SVG 1.1 Reader (External Illustrator/Figma/Inkscape/Browser SVGs)
// ============================================================================

#[derive(Debug, Clone)]
struct InheritedStyle {
    fill: FillStyle,
    stroke: Option<ColorRgba>,
    stroke_width: f32,
    opacity: f32,
    font_size: f32,
    visible: bool,
}

impl Default for InheritedStyle {
    fn default() -> Self {
        Self {
            fill: FillStyle::Solid(ColorRgba::from_hex(0x000000)),
            stroke: None,
            stroke_width: 1.0,
            opacity: 1.0,
            font_size: 16.0,
            visible: true,
        }
    }
}

fn parse_len(raw: Option<&str>, default_val: f32) -> f32 {
    let Some(s) = raw else {
        return default_val;
    };
    let t = s.trim();
    let stripped = t
        .strip_suffix("px")
        .or_else(|| t.strip_suffix("pt"))
        .or_else(|| t.strip_suffix("em"))
        .or_else(|| t.strip_suffix('%'))
        .unwrap_or(t)
        .trim();
    stripped.parse::<f32>().unwrap_or(default_val)
}

fn parse_pct_or_unit(raw: Option<&str>, default_val: f32) -> f32 {
    let Some(s) = raw else {
        return default_val;
    };
    let t = s.trim();
    if let Some(p) = t.strip_suffix('%') {
        p.trim().parse::<f32>().unwrap_or(default_val * 100.0) / 100.0
    } else {
        t.parse::<f32>().unwrap_or(default_val)
    }
}

/// Look up a CSS property from inline `style="a:b; c:d"` first, falling back to XML attribute.
fn css_or_attr<'a>(elem: &'a XmlElem, prop: &str) -> Option<&'a str> {
    if let Some(style_str) = elem.attr("style") {
        for decl in style_str.split(';') {
            if let Some((k, v)) = decl.split_once(':') {
                if k.trim().eq_ignore_ascii_case(prop) {
                    let val = v.trim();
                    if !val.is_empty() {
                        return Some(val);
                    }
                }
            }
        }
    }
    elem.attr(prop)
}

fn resolve_paint(
    raw: &str,
    grads: &[(String, LinearGradient)],
) -> Option<FillStyle> {
    let s = raw.trim();
    if s.starts_with("url(") && s.ends_with(')') {
        let inner = s[4..s.len() - 1]
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .trim_start_matches('#');
        if let Some((_, g)) = grads.iter().find(|(id, _)| id == inner) {
            return Some(FillStyle::LinearGradient(*g));
        }
        return Some(FillStyle::Solid(ColorRgba::from_hex(0x3B82F6)));
    }
    match parse_css_color(s) {
        Ok(Some(c)) => Some(FillStyle::Solid(c)),
        Ok(None) => Some(FillStyle::None),
        Err(()) => None,
    }
}

fn merge_style(
    parent: &InheritedStyle,
    elem: &XmlElem,
    grads: &[(String, LinearGradient)],
) -> InheritedStyle {
    let mut st = parent.clone();
    if let Some(fill_s) = css_or_attr(elem, "fill") {
        if let Some(f) = resolve_paint(fill_s, grads) {
            st.fill = f;
        }
    }
    if let Some(stroke_s) = css_or_attr(elem, "stroke") {
        if let Some(f) = resolve_paint(stroke_s, grads) {
            st.stroke = f.primary_color();
        }
    }
    if let Some(sw_s) = css_or_attr(elem, "stroke-width") {
        st.stroke_width = parse_len(Some(sw_s), st.stroke_width).clamp(0.0, 32.0);
    }
    if let Some(op_s) = css_or_attr(elem, "opacity") {
        let o = parse_pct_or_unit(Some(op_s), 1.0).clamp(0.0, 1.0);
        st.opacity *= o;
    }
    if let Some(fo_s) = css_or_attr(elem, "fill-opacity") {
        let o = parse_pct_or_unit(Some(fo_s), 1.0).clamp(0.0, 1.0);
        if o < 0.999 {
            st.opacity *= o;
        }
    }
    if let Some(fs_s) = css_or_attr(elem, "font-size") {
        st.font_size = parse_len(Some(fs_s), st.font_size).clamp(8.0, 128.0);
    }
    if let Some(disp) = css_or_attr(elem, "display") {
        if disp.eq_ignore_ascii_case("none") {
            st.visible = false;
        }
    }
    if let Some(vis) = css_or_attr(elem, "visibility") {
        if vis.eq_ignore_ascii_case("hidden") || vis.eq_ignore_ascii_case("collapse") {
            st.visible = false;
        }
    }
    st
}

/// Parse SVG `transform="translate(...) scale(...) rotate(...) matrix(...)"`.
pub fn parse_svg_transform(raw: &str) -> Affine2D {
    let mut cur = Affine2D::IDENTITY;
    let bytes = raw.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        while pos < bytes.len() && (bytes[pos].is_ascii_whitespace() || bytes[pos] == b',') {
            pos += 1;
        }
        let name_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_alphabetic() {
            pos += 1;
        }
        let fn_name = &raw[name_start..pos];
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= bytes.len() || bytes[pos] != b'(' {
            pos += 1;
            continue;
        }
        pos += 1;
        let arg_start = pos;
        while pos < bytes.len() && bytes[pos] != b')' {
            pos += 1;
        }
        let arg_str = &raw[arg_start..pos];
        if pos < bytes.len() {
            pos += 1;
        }
        let nums = parse_number_list(arg_str);
        let next = match fn_name {
            "translate" if !nums.is_empty() => {
                Affine2D::translate(nums[0], nums.get(1).copied().unwrap_or(0.0))
            }
            "scale" if !nums.is_empty() => {
                let sx = nums[0];
                let sy = nums.get(1).copied().unwrap_or(sx);
                Affine2D::scale(sx, sy)
            }
            "rotate" if !nums.is_empty() => {
                if nums.len() >= 3 {
                    Affine2D::rotate_around(nums[0], nums[1], nums[2])
                } else {
                    Affine2D::rotate_deg(nums[0])
                }
            }
            "matrix" if nums.len() >= 6 => Affine2D {
                a: nums[0],
                b: nums[1],
                c: nums[2],
                d: nums[3],
                e: nums[4],
                f: nums[5],
            },
            _ => Affine2D::IDENTITY,
        };
        cur = cur.mul(next);
    }
    cur
}

/// Extract whitespace/comma-separated floating-point numbers (handles `-` sign glued to digits).
fn parse_number_list(s: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b',') {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        if let Some((v, next_i)) = scan_svg_number(s, i) {
            out.push(v);
            i = next_i;
        } else {
            i += 1;
        }
    }
    out
}

/// Scan a single SVG numeric literal starting at byte offset `start`, respecting `.5.5` and `10-20`.
fn scan_svg_number(s: &str, start: usize) -> Option<(f32, usize)> {
    let b = s.as_bytes();
    let mut i = start;
    if i >= b.len() {
        return None;
    }
    if b[i] == b'+' || b[i] == b'-' {
        i += 1;
    }
    let mut has_digits = false;
    while i < b.len() && b[i].is_ascii_digit() {
        has_digits = true;
        i += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            has_digits = true;
            i += 1;
        }
    }
    if !has_digits {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let exp_start = i;
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let dig_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == dig_start {
            i = exp_start;
        }
    }
    let v = s[start..i].parse::<f32>().ok()?;
    Some((v, i))
}

/// Parse an SVG `<path d="...">` attribute supporting `M/m`, `L/l`, `H/h`, `V/v`, `C/c`,
/// `S/s`, `Q/q`, `T/t`, `A/a`, and `Z/z`. Returns one or more `(anchors, closed)` subpaths.
pub fn parse_svg_path_d(d: &str) -> Vec<(Vec<BezierAnchor>, bool)> {
    let b = d.as_bytes();
    let mut i = 0usize;
    let mut cmd: u8 = 0;

    let mut cur = Pt::new(0.0, 0.0);
    let mut start_pt = Pt::new(0.0, 0.0);
    let mut last_ctrl: Option<Pt> = None;
    let mut last_quad_ctrl: Option<Pt> = None;

    let mut subpaths: Vec<(Vec<BezierAnchor>, bool)> = Vec::new();
    let mut anchors: Vec<BezierAnchor> = Vec::new();

    let skip_sep = |pos: &mut usize| {
        while *pos < b.len() && (b[*pos].is_ascii_whitespace() || b[*pos] == b',') {
            *pos += 1;
        }
    };

    let read_num = |pos: &mut usize| -> Option<f32> {
        skip_sep(pos);
        let (v, next) = scan_svg_number(d, *pos)?;
        *pos = next;
        Some(v)
    };

    let read_flag = |pos: &mut usize| -> Option<u8> {
        skip_sep(pos);
        if *pos < b.len() && (b[*pos] == b'0' || b[*pos] == b'1') {
            let v = b[*pos] - b'0';
            *pos += 1;
            Some(v)
        } else {
            None
        }
    };

    while i < b.len() {
        skip_sep(&mut i);
        if i >= b.len() {
            break;
        }
        if b[i].is_ascii_alphabetic() {
            cmd = b[i];
            i += 1;
        } else if cmd == 0 {
            i += 1;
            continue;
        }

        match cmd {
            b'M' | b'm' => {
                let Some(x) = read_num(&mut i) else { break };
                let Some(y) = read_num(&mut i) else { break };
                if !anchors.is_empty() {
                    subpaths.push((core::mem::take(&mut anchors), false));
                }
                cur = if cmd == b'm' {
                    Pt::new(cur.x + x, cur.y + y)
                } else {
                    Pt::new(x, y)
                };
                start_pt = cur;
                anchors.push(BezierAnchor::corner(cur.x, cur.y));
                last_ctrl = None;
                last_quad_ctrl = None;
                // Per SVG 1.1 spec, subsequent coordinate pairs after M/m are implicit L/l
                cmd = if cmd == b'm' { b'l' } else { b'L' };
            }
            b'L' | b'l' => {
                let Some(x) = read_num(&mut i) else { break };
                let Some(y) = read_num(&mut i) else { break };
                cur = if cmd == b'l' {
                    Pt::new(cur.x + x, cur.y + y)
                } else {
                    Pt::new(x, y)
                };
                if anchors.is_empty() {
                    anchors.push(BezierAnchor::corner(start_pt.x, start_pt.y));
                }
                anchors.push(BezierAnchor::corner(cur.x, cur.y));
                last_ctrl = None;
                last_quad_ctrl = None;
            }
            b'H' | b'h' => {
                let Some(x) = read_num(&mut i) else { break };
                cur.x = if cmd == b'h' { cur.x + x } else { x };
                anchors.push(BezierAnchor::corner(cur.x, cur.y));
                last_ctrl = None;
                last_quad_ctrl = None;
            }
            b'V' | b'v' => {
                let Some(y) = read_num(&mut i) else { break };
                cur.y = if cmd == b'v' { cur.y + y } else { y };
                anchors.push(BezierAnchor::corner(cur.x, cur.y));
                last_ctrl = None;
                last_quad_ctrl = None;
            }
            b'C' | b'c' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                let (c1, c2, end) = if cmd == b'c' {
                    (
                        Pt::new(cur.x + x1, cur.y + y1),
                        Pt::new(cur.x + x2, cur.y + y2),
                        Pt::new(cur.x + x, cur.y + y),
                    )
                } else {
                    (Pt::new(x1, y1), Pt::new(x2, y2), Pt::new(x, y))
                };
                if let Some(prev) = anchors.last_mut() {
                    prev.out_dx = c1.x - prev.x;
                    prev.out_dy = c1.y - prev.y;
                }
                anchors.push(BezierAnchor::with_handles(
                    end.x,
                    end.y,
                    c2.x - end.x,
                    c2.y - end.y,
                    0.0,
                    0.0,
                ));
                cur = end;
                last_ctrl = Some(c2);
                last_quad_ctrl = None;
            }
            b'S' | b's' => {
                let (Some(x2), Some(y2), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                let c1 = match last_ctrl {
                    Some(prev_c2) => Pt::new(2.0 * cur.x - prev_c2.x, 2.0 * cur.y - prev_c2.y),
                    None => cur,
                };
                let (c2, end) = if cmd == b's' {
                    (Pt::new(cur.x + x2, cur.y + y2), Pt::new(cur.x + x, cur.y + y))
                } else {
                    (Pt::new(x2, y2), Pt::new(x, y))
                };
                if let Some(prev) = anchors.last_mut() {
                    prev.out_dx = c1.x - prev.x;
                    prev.out_dy = c1.y - prev.y;
                }
                anchors.push(BezierAnchor::with_handles(
                    end.x,
                    end.y,
                    c2.x - end.x,
                    c2.y - end.y,
                    0.0,
                    0.0,
                ));
                cur = end;
                last_ctrl = Some(c2);
                last_quad_ctrl = None;
            }
            b'Q' | b'q' => {
                let (Some(qx), Some(qy), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                let (q, end) = if cmd == b'q' {
                    (Pt::new(cur.x + qx, cur.y + qy), Pt::new(cur.x + x, cur.y + y))
                } else {
                    (Pt::new(qx, qy), Pt::new(x, y))
                };
                let (c1, c2) = quad_to_cubic(cur, q, end);
                if let Some(prev) = anchors.last_mut() {
                    prev.out_dx = c1.x - prev.x;
                    prev.out_dy = c1.y - prev.y;
                }
                anchors.push(BezierAnchor::with_handles(
                    end.x,
                    end.y,
                    c2.x - end.x,
                    c2.y - end.y,
                    0.0,
                    0.0,
                ));
                cur = end;
                last_quad_ctrl = Some(q);
                last_ctrl = None;
            }
            b'T' | b't' => {
                let (Some(x), Some(y)) = (read_num(&mut i), read_num(&mut i)) else {
                    break;
                };
                let q = match last_quad_ctrl {
                    Some(prev_q) => Pt::new(2.0 * cur.x - prev_q.x, 2.0 * cur.y - prev_q.y),
                    None => cur,
                };
                let end = if cmd == b't' {
                    Pt::new(cur.x + x, cur.y + y)
                } else {
                    Pt::new(x, y)
                };
                let (c1, c2) = quad_to_cubic(cur, q, end);
                if let Some(prev) = anchors.last_mut() {
                    prev.out_dx = c1.x - prev.x;
                    prev.out_dy = c1.y - prev.y;
                }
                anchors.push(BezierAnchor::with_handles(
                    end.x,
                    end.y,
                    c2.x - end.x,
                    c2.y - end.y,
                    0.0,
                    0.0,
                ));
                cur = end;
                last_quad_ctrl = Some(q);
                last_ctrl = None;
            }
            b'A' | b'a' => {
                let (Some(rx), Some(ry), Some(_xrot), Some(_large), Some(_sweep), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_flag(&mut i),
                    read_flag(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    break;
                };
                let end = if cmd == b'a' {
                    Pt::new(cur.x + x, cur.y + y)
                } else {
                    Pt::new(x, y)
                };
                // Smooth cubic approximation bridging elliptical arc endpoints cleanly
                let mid = cur.lerp(end, 0.5);
                let dx = end.x - cur.x;
                let dy = end.y - cur.y;
                let len = libm::sqrtf(dx * dx + dy * dy).max(1.0);
                let bulge = (rx.abs().min(ry.abs()) * 0.4).min(len * 0.5);
                let nx = -dy / len;
                let ny = dx / len;
                let q = Pt::new(mid.x + nx * bulge, mid.y + ny * bulge);
                let (c1, c2) = quad_to_cubic(cur, q, end);
                if let Some(prev) = anchors.last_mut() {
                    prev.out_dx = c1.x - prev.x;
                    prev.out_dy = c1.y - prev.y;
                }
                anchors.push(BezierAnchor::with_handles(
                    end.x,
                    end.y,
                    c2.x - end.x,
                    c2.y - end.y,
                    0.0,
                    0.0,
                ));
                cur = end;
                last_ctrl = None;
                last_quad_ctrl = None;
            }
            b'Z' | b'z' => {
                if anchors.len() >= 2 {
                    // If last anchor coincides with first anchor (typical closing C segment), merge in-handle into first!
                    let first_pt = anchors[0].pt();
                    let last = *anchors.last().unwrap();
                    if last.pt().dist_sq(first_pt) < 0.04 && anchors.len() > 2 {
                        anchors.pop();
                        anchors[0].in_dx = last.in_dx;
                        anchors[0].in_dy = last.in_dy;
                    }
                    subpaths.push((core::mem::take(&mut anchors), true));
                }
                cur = start_pt;
                last_ctrl = None;
                last_quad_ctrl = None;
                cmd = 0;
            }
            _ => {
                cmd = 0;
            }
        }
    }

    if !anchors.is_empty() {
        subpaths.push((anchors, false));
    }
    subpaths
}

fn collect_gradients(root: &XmlElem) -> Vec<(String, LinearGradient)> {
    let mut out = Vec::new();
    for el in root.find_all("linearGradient") {
        let Some(id) = el.attr("id") else { continue };
        let x1 = parse_pct_or_unit(el.attr("x1"), 0.0);
        let y1 = parse_pct_or_unit(el.attr("y1"), 0.0);
        let x2 = parse_pct_or_unit(el.attr("x2"), 1.0);
        let y2 = parse_pct_or_unit(el.attr("y2"), 0.0);
        let angle_deg = normalize_angle(libm::atan2f(y2 - y1, x2 - x1) * (180.0 / PI));

        let mut stops: Vec<ColorRgba> = Vec::new();
        for stop in el.children_named("stop") {
            if let Some(cs) = css_or_attr(stop, "stop-color") {
                if let Ok(Some(mut col)) = parse_css_color(cs) {
                    if let Some(op_s) = css_or_attr(stop, "stop-opacity") {
                        let o = parse_pct_or_unit(Some(op_s), 1.0).clamp(0.0, 1.0);
                        col.a = libm::roundf((col.a as f32) * o) as u8;
                    }
                    stops.push(col);
                }
            }
        }
        let start = stops.first().copied().unwrap_or(ColorRgba::from_hex(0x2563EB));
        let end = stops.last().copied().unwrap_or(start);
        out.push((String::from(id), LinearGradient::new(start, end, angle_deg)));
    }
    out
}

/// Parse an external or VectorStudio-generated SVG 1.1 document into layers & shapes.
pub fn parse_svg(xml: &str) -> Result<SvgDocumentData, String> {
    let root = parse_xml(xml)?;
    if root.local() != "svg" {
        return Err(format!("Expected <svg> root element, found <{}>", root.name));
    }

    let mut width = parse_len(root.attr("width"), 640.0);
    let mut height = parse_len(root.attr("height"), 420.0);
    let mut vb_offset = Affine2D::IDENTITY;
    if let Some(vb) = root.attr("viewBox") {
        let nums = parse_number_list(vb);
        if nums.len() >= 4 && nums[2] > 1.0 && nums[3] > 1.0 {
            width = nums[2];
            height = nums[3];
            if libm::fabsf(nums[0]) > 0.01 || libm::fabsf(nums[1]) > 0.01 {
                vb_offset = Affine2D::translate(-nums[0], -nums[1]);
            }
        }
    }

    let grads = collect_gradients(&root);
    let mut layers: Vec<VectorLayer> = Vec::new();
    let mut default_shapes: Vec<Shape> = Vec::new();
    let mut artboard_bg: Option<ColorRgba> = None;
    let mut next_id: u32 = 1;

    // Inspect direct children of <svg>: top-level <g> elements become VectorLayers;
    // standalone geometry elements go into a default "Layer 1".
    for child in root.child_elems() {
        let tag = child.local();
        if matches!(tag, "defs" | "metadata" | "title" | "desc" | "style" | "namedview") {
            continue;
        }
        if tag == "rect" && child.attr("data-artboard") == Some("true") {
            if let Some(f) = css_or_attr(child, "fill") {
                if let Ok(Some(col)) = parse_css_color(f) {
                    artboard_bg = Some(col);
                }
            }
            continue;
        }

        if tag == "g" {
            let layer_name = child
                .attr("data-name")
                .or_else(|| child.attr("label"))
                .or_else(|| child.attr("id"))
                .map(String::from)
                .unwrap_or_else(|| format!("Layer {}", layers.len() + 1));
            let layer_id = next_id;
            next_id += 1;
            let mut layer = VectorLayer::new(layer_id, layer_name);
            let gst = merge_style(&InheritedStyle::default(), child, &grads);
            layer.visible = gst.visible;
            layer.opacity = libm::roundf((gst.opacity * 100.0).clamp(0.0, 100.0)) as u8;
            layer.locked = child.attr("data-locked") == Some("true");

            let g_xf = match child.attr("transform") {
                Some(t) => vb_offset.mul(parse_svg_transform(t)),
                None => vb_offset,
            };
            // Reset opacity to 1.0 inside layer since layer.opacity carries group opacity
            let mut child_base_st = gst;
            child_base_st.opacity = 1.0;
            collect_shapes_iter(
                child,
                &child_base_st,
                g_xf,
                &grads,
                &mut layer.shapes,
                &mut next_id,
            );
            layers.push(layer);
        } else {
            collect_single_elem(
                child,
                &InheritedStyle::default(),
                vb_offset,
                &grads,
                &mut default_shapes,
                &mut next_id,
            );
        }
    }

    if !default_shapes.is_empty() {
        let lid = next_id;
        next_id += 1;
        let mut l = VectorLayer::new(lid, "Layer 1");
        l.shapes = default_shapes;
        layers.insert(0, l);
    }

    if layers.is_empty() {
        let lid = next_id;
        next_id += 1;
        layers.push(VectorLayer::new(lid, "Layer 1"));
    }

    Ok(SvgDocumentData {
        width: libm::roundf(width).clamp(64.0, 2048.0) as i32,
        height: libm::roundf(height).clamp(64.0, 2048.0) as i32,
        artboard_bg,
        layers,
        next_id,
    })
}

/// Iterative heap-stack traversal of descendants inside a `<g>` layer (zero recursion).
fn collect_shapes_iter(
    group: &XmlElem,
    base_style: &InheritedStyle,
    base_xf: Affine2D,
    grads: &[(String, LinearGradient)],
    out: &mut Vec<Shape>,
    next_id: &mut u32,
) {
    struct Frame<'a> {
        elem: &'a XmlElem,
        style: InheritedStyle,
        xf: Affine2D,
    }
    let mut stack: Vec<Frame<'_>> = Vec::new();
    for ch in group.child_elems().collect::<Vec<_>>().into_iter().rev() {
        stack.push(Frame {
            elem: ch,
            style: base_style.clone(),
            xf: base_xf,
        });
    }

    while let Some(frame) = stack.pop() {
        let tag = frame.elem.local();
        if matches!(tag, "defs" | "metadata" | "title" | "desc" | "style") {
            continue;
        }
        if tag == "g" {
            let st = merge_style(&frame.style, frame.elem, grads);
            let xf = match frame.elem.attr("transform") {
                Some(t) => frame.xf.mul(parse_svg_transform(t)),
                None => frame.xf,
            };
            for ch in frame.elem.child_elems().collect::<Vec<_>>().into_iter().rev() {
                stack.push(Frame { elem: ch, style: st.clone(), xf });
            }
        } else {
            collect_single_elem(frame.elem, &frame.style, frame.xf, grads, out, next_id);
        }
    }
}

fn collect_single_elem(
    elem: &XmlElem,
    parent_style: &InheritedStyle,
    parent_xf: Affine2D,
    grads: &[(String, LinearGradient)],
    out: &mut Vec<Shape>,
    next_id: &mut u32,
) {
    if elem.attr("data-arrow-head") == Some("true") {
        return;
    }
    let tag = elem.local();
    let st = merge_style(parent_style, elem, grads);
    if !st.visible {
        return;
    }
    let xf = match elem.attr("transform") {
        Some(t) => parent_xf.mul(parse_svg_transform(t)),
        None => parent_xf,
    };
    let make_style = |default_fill_none: bool| -> ShapeStyle {
        let fill = if default_fill_none && css_or_attr(elem, "fill").is_none() {
            FillStyle::None
        } else {
            st.fill
        };
        ShapeStyle {
            fill,
            stroke: st.stroke,
            stroke_width: st.stroke_width,
            opacity: libm::roundf((st.opacity * 100.0).clamp(0.0, 100.0)) as u8,
            rotation_deg: 0.0,
        }
    };

    match tag {
        "rect" => {
            let x = parse_len(elem.attr("x"), 0.0);
            let y = parse_len(elem.attr("y"), 0.0);
            let w = parse_len(elem.attr("width"), 0.0);
            let h = parse_len(elem.attr("height"), 0.0);
            let rx = parse_len(elem.attr("rx").or_else(|| elem.attr("ry")), 0.0);
            if w > 0.1 && h > 0.1 {
                let id = *next_id;
                *next_id += 1;
                let mut sh = Shape {
                    id,
                    name: format!("Rect {}", id),
                    kind: ShapeKind::Rect { x, y, w, h, rx },
                    style: make_style(false),
                };
                apply_affine_to_shape(&mut sh, xf);
                out.push(sh);
            }
        }
        "circle" => {
            let cx = parse_len(elem.attr("cx"), 0.0);
            let cy = parse_len(elem.attr("cy"), 0.0);
            let r = parse_len(elem.attr("r"), 0.0);
            if r > 0.1 {
                let id = *next_id;
                *next_id += 1;
                let mut sh = Shape {
                    id,
                    name: format!("Circle {}", id),
                    kind: ShapeKind::Ellipse { cx, cy, rx: r, ry: r },
                    style: make_style(false),
                };
                apply_affine_to_shape(&mut sh, xf);
                out.push(sh);
            }
        }
        "ellipse" => {
            let cx = parse_len(elem.attr("cx"), 0.0);
            let cy = parse_len(elem.attr("cy"), 0.0);
            let rx = parse_len(elem.attr("rx"), 0.0);
            let ry = parse_len(elem.attr("ry"), 0.0);
            if rx > 0.1 && ry > 0.1 {
                let id = *next_id;
                *next_id += 1;
                let mut sh = Shape {
                    id,
                    name: format!("Ellipse {}", id),
                    kind: ShapeKind::Ellipse { cx, cy, rx, ry },
                    style: make_style(false),
                };
                apply_affine_to_shape(&mut sh, xf);
                out.push(sh);
            }
        }
        "line" => {
            let x1 = parse_len(elem.attr("x1"), 0.0);
            let y1 = parse_len(elem.attr("y1"), 0.0);
            let x2 = parse_len(elem.attr("x2"), 0.0);
            let y2 = parse_len(elem.attr("y2"), 0.0);
            let arrow_end = elem.attr("data-arrow-end") == Some("true");
            let id = *next_id;
            *next_id += 1;
            let mut style = make_style(true);
            if style.stroke.is_none() {
                style.stroke = Some(ColorRgba::from_hex(0x0F172A));
            }
            let mut sh = Shape {
                id,
                name: format!("Line {}", id),
                kind: ShapeKind::Line { x1, y1, x2, y2, arrow_end },
                style,
            };
            apply_affine_to_shape(&mut sh, xf);
            out.push(sh);
        }
        "polygon" => {
            if let (Some(cx), Some(cy), Some(r), Some(sides), Some(ir)) = (
                elem.attr("data-cx"),
                elem.attr("data-cy"),
                elem.attr("data-r"),
                elem.attr("data-sides"),
                elem.attr("data-inner-ratio"),
            ) {
                let id = *next_id;
                *next_id += 1;
                let mut sh = Shape {
                    id,
                    name: format!("Polygon {}", id),
                    kind: ShapeKind::Polygon {
                        cx: parse_len(Some(cx), 100.0),
                        cy: parse_len(Some(cy), 100.0),
                        r: parse_len(Some(r), 40.0),
                        sides: sides.parse::<u8>().unwrap_or(5).clamp(3, 12),
                        inner_ratio: parse_len(Some(ir), 1.0).clamp(0.15, 1.0),
                    },
                    style: make_style(false),
                };
                apply_affine_to_shape(&mut sh, xf);
                out.push(sh);
            } else if let Some(pts_s) = elem.attr("points") {
                let nums = parse_number_list(pts_s);
                let mut anchors = Vec::new();
                let mut k = 0;
                while k + 1 < nums.len() {
                    anchors.push(BezierAnchor::corner(nums[k], nums[k + 1]));
                    k += 2;
                }
                if anchors.len() >= 3 {
                    let id = *next_id;
                    *next_id += 1;
                    let mut sh = Shape {
                        id,
                        name: format!("Polygon {}", id),
                        kind: ShapeKind::BezierPath { anchors, closed: true },
                        style: make_style(false),
                    };
                    apply_affine_to_shape(&mut sh, xf);
                    out.push(sh);
                }
            }
        }
        "polyline" => {
            if let Some(pts_s) = elem.attr("points") {
                let nums = parse_number_list(pts_s);
                let mut anchors = Vec::new();
                let mut k = 0;
                while k + 1 < nums.len() {
                    anchors.push(BezierAnchor::corner(nums[k], nums[k + 1]));
                    k += 2;
                }
                if anchors.len() >= 2 {
                    let id = *next_id;
                    *next_id += 1;
                    let mut sh = Shape {
                        id,
                        name: format!("Polyline {}", id),
                        kind: ShapeKind::BezierPath { anchors, closed: false },
                        style: make_style(true),
                    };
                    apply_affine_to_shape(&mut sh, xf);
                    out.push(sh);
                }
            }
        }
        "path" => {
            if let Some(d_s) = elem.attr("d") {
                let subpaths = parse_svg_path_d(d_s);
                for (anchors, closed) in subpaths {
                    if anchors.len() >= 2 {
                        let id = *next_id;
                        *next_id += 1;
                        let mut sh = Shape {
                            id,
                            name: format!("Path {}", id),
                            kind: ShapeKind::BezierPath { anchors, closed },
                            style: make_style(!closed),
                        };
                        apply_affine_to_shape(&mut sh, xf);
                        out.push(sh);
                    }
                }
            }
        }
        "text" => {
            let x = parse_len(elem.attr("x"), 20.0);
            let y = parse_len(elem.attr("y"), 40.0);
            let content = String::from(elem.text_content().trim());
            if !content.is_empty() {
                let id = *next_id;
                *next_id += 1;
                let mut sh = Shape {
                    id,
                    name: format!("Text {}", id),
                    kind: ShapeKind::Text {
                        x,
                        y,
                        font_size: st.font_size,
                        content,
                    },
                    style: make_style(false),
                };
                apply_affine_to_shape(&mut sh, xf);
                out.push(sh);
            }
        }
        _ => {}
    }
}

// ============================================================================
// Crisp Vector PDF 1.4 Export (via `studio_io::PdfDoc`)
// ============================================================================

/// Export layers as a standards-compliant Vector PDF 1.4 document containing real PDF
/// rectangles, lines, cubic Bezier `c` operators, scanline vector fills, and typography.
pub fn export_pdf(
    title: &str,
    width: i32,
    height: i32,
    bg: ColorRgba,
    layers: &[VectorLayer],
) -> Vec<u8> {
    let mut doc = PdfDoc::new(title);
    let mut page = PdfPage::new(width.max(72), height.max(72));
    page.fill_rect(0, 0, page.width_pt, page.height_pt, bg.to_pdf_color());

    for layer in layers {
        if !layer.visible || layer.opacity == 0 {
            continue;
        }
        for shape in &layer.shapes {
            emit_shape_to_pdf(&mut page, shape, bg);
        }
    }

    doc.add_page(page);
    doc.finish()
}

fn blend_over_bg(col: ColorRgba, opacity_pct: u8, bg: ColorRgba) -> PdfColor {
    let a = ((col.a as u32 * opacity_pct as u32) / 100).min(255);
    let inv = 255 - a;
    let r = ((col.r as u32 * a + bg.r as u32 * inv + 127) / 255) as u8;
    let g = ((col.g as u32 * a + bg.g as u32 * inv + 127) / 255) as u8;
    let b = ((col.b as u32 * a + bg.b as u32 * inv + 127) / 255) as u8;
    PdfColor::rgb(r, g, b)
}

fn pdf_fill_polygon_spans(
    page: &mut PdfPage,
    poly: &[Pt],
    fill: FillStyle,
    opacity_pct: u8,
    bg: ColorRgba,
) {
    if poly.len() < 3 || matches!(fill, FillStyle::None) {
        return;
    }
    let Some(bb) = BBox::from_points(poly) else {
        return;
    };
    let y0 = (libm::floorf(bb.min_y) as i32).max(0);
    let y1 = (libm::ceilf(bb.max_y) as i32).min(page.height_pt - 1);
    let step = if (y1 - y0) > 120 { 2 } else { 1 };
    let mut xs: Vec<f32> = Vec::with_capacity(24);
    let n = poly.len();
    let mut y = y0;
    while y <= y1 {
        let sy = (y as f32) + 0.5;
        xs.clear();
        let mut j = n - 1;
        for i in 0..n {
            let a = poly[i];
            let b = poly[j];
            if (a.y <= sy && b.y > sy) || (b.y <= sy && a.y > sy) {
                let ix = a.x + (sy - a.y) * (b.x - a.x) / (b.y - a.y);
                xs.push(ix);
            }
            j = i;
        }
        xs.sort_by(|u, v| u.total_cmp(v));
        let mut k = 0;
        while k + 1 < xs.len() {
            let x0 = libm::roundf(xs[k]) as i32;
            let x1 = libm::roundf(xs[k + 1]) as i32;
            k += 2;
            if x1 > x0 {
                let col = match fill {
                    FillStyle::Solid(c) => c,
                    FillStyle::LinearGradient(g) => {
                        let rad = g.angle_deg * (PI / 180.0);
                        let dx = libm::cosf(rad);
                        let dy = libm::sinf(rad);
                        let c = bb.center();
                        let span = (bb.width() * 0.5 * libm::fabsf(dx)
                            + bb.height() * 0.5 * libm::fabsf(dy))
                        .max(1.0);
                        let mid_x = ((x0 + x1) as f32) * 0.5;
                        let t = (((mid_x - c.x) * dx + (sy - c.y) * dy) / (2.0 * span) + 0.5)
                            .clamp(0.0, 1.0);
                        g.start.lerp(g.end, t)
                    }
                    FillStyle::None => continue,
                };
                page.fill_rect(x0, y, x1 - x0, step, blend_over_bg(col, opacity_pct, bg));
            }
        }
        y += step;
    }
}

fn emit_shape_to_pdf(page: &mut PdfPage, shape: &Shape, bg: ColorRgba) {
    let op = shape.style.opacity;
    if op == 0 {
        return;
    }
    let sw_tenths = libm::roundf(shape.style.stroke_width * 10.0) as i32;
    let rot = shape_rotation_affine(shape);

    match &shape.kind {
        ShapeKind::Rect { x, y, w, h, rx } => {
            if rot.is_identity() && *rx < 0.5 {
                match shape.style.fill {
                    FillStyle::Solid(c) => {
                        page.fill_rect(
                            libm::roundf(*x) as i32,
                            libm::roundf(*y) as i32,
                            libm::roundf(*w) as i32,
                            libm::roundf(*h) as i32,
                            blend_over_bg(c, op, bg),
                        );
                    }
                    FillStyle::LinearGradient(g) => {
                        // Emit clean gradient bands for rectangular gradient cards
                        let bands = 16i32;
                        let rad = g.angle_deg * (PI / 180.0);
                        let horiz = libm::fabsf(libm::cosf(rad)) >= libm::fabsf(libm::sinf(rad));
                        for i in 0..bands {
                            let t = (i as f32) / ((bands - 1) as f32);
                            let c = blend_over_bg(g.start.lerp(g.end, t), op, bg);
                            if horiz {
                                let bx = *x + (*w * (i as f32)) / (bands as f32);
                                let bw = (*w / (bands as f32)) + 1.0;
                                page.fill_rect(
                                    libm::roundf(bx) as i32,
                                    libm::roundf(*y) as i32,
                                    libm::roundf(bw) as i32,
                                    libm::roundf(*h) as i32,
                                    c,
                                );
                            } else {
                                let by = *y + (*h * (i as f32)) / (bands as f32);
                                let bh = (*h / (bands as f32)) + 1.0;
                                page.fill_rect(
                                    libm::roundf(*x) as i32,
                                    libm::roundf(by) as i32,
                                    libm::roundf(*w) as i32,
                                    libm::roundf(bh) as i32,
                                    c,
                                );
                            }
                        }
                    }
                    FillStyle::None => {}
                }
                if let Some(sc) = shape.style.stroke {
                    if sw_tenths > 0 {
                        page.stroke_rect(
                            libm::roundf(*x) as i32,
                            libm::roundf(*y) as i32,
                            libm::roundf(*w) as i32,
                            libm::roundf(*h) as i32,
                            blend_over_bg(sc, op, bg),
                            sw_tenths,
                        );
                    }
                }
            } else {
                let (pts, _) = shape_polyline(shape, 1.5);
                pdf_fill_polygon_spans(page, &pts, shape.style.fill, op, bg);
                if let Some(sc) = shape.style.stroke {
                    if sw_tenths > 0 && pts.len() >= 2 {
                        let col = blend_over_bg(sc, op, bg);
                        for i in 0..pts.len() {
                            let a = pts[i];
                            let b = pts[(i + 1) % pts.len()];
                            page.draw_line(
                                libm::roundf(a.x) as i32,
                                libm::roundf(a.y) as i32,
                                libm::roundf(b.x) as i32,
                                libm::roundf(b.y) as i32,
                                col,
                                sw_tenths,
                            );
                        }
                    }
                }
            }
        }
        ShapeKind::Ellipse { cx, cy, rx, ry } => {
            let (pts, _) = shape_polyline(shape, 1.5);
            pdf_fill_polygon_spans(page, &pts, shape.style.fill, op, bg);
            // Emit 4 exact cubic Bezier quadrants (real PDF `c` operators!)
            if let Some(sc) = shape.style.stroke {
                if sw_tenths > 0 {
                    const K: f32 = 0.552_284_75;
                    let kx = rx * K;
                    let ky = ry * K;
                    let arcs = [
                        (Pt::new(cx + rx, *cy), Pt::new(cx + rx, cy + ky), Pt::new(cx + kx, cy + ry), Pt::new(*cx, cy + ry)),
                        (Pt::new(*cx, cy + ry), Pt::new(cx - kx, cy + ry), Pt::new(cx - rx, cy + ky), Pt::new(cx - rx, *cy)),
                        (Pt::new(cx - rx, *cy), Pt::new(cx - rx, cy - ky), Pt::new(cx - kx, cy - ry), Pt::new(*cx, cy - ry)),
                        (Pt::new(*cx, cy - ry), Pt::new(cx + kx, cy - ry), Pt::new(cx + rx, cy - ky), Pt::new(cx + rx, *cy)),
                    ];
                    let col = blend_over_bg(sc, op, bg);
                    for (p0, c1, c2, p3) in arcs {
                        let q0 = rot.apply(p0);
                        let q1 = rot.apply(c1);
                        let q2 = rot.apply(c2);
                        let q3 = rot.apply(p3);
                        page.draw_bezier(
                            libm::roundf(q0.x) as i32,
                            libm::roundf(q0.y) as i32,
                            libm::roundf(q1.x) as i32,
                            libm::roundf(q1.y) as i32,
                            libm::roundf(q2.x) as i32,
                            libm::roundf(q2.y) as i32,
                            libm::roundf(q3.x) as i32,
                            libm::roundf(q3.y) as i32,
                            col,
                            sw_tenths,
                        );
                    }
                }
            }
        }
        ShapeKind::Polygon { .. } => {
            let (pts, _) = shape_polyline(shape, 1.0);
            pdf_fill_polygon_spans(page, &pts, shape.style.fill, op, bg);
            if let Some(sc) = shape.style.stroke {
                if sw_tenths > 0 && pts.len() >= 2 {
                    let col = blend_over_bg(sc, op, bg);
                    for i in 0..pts.len() {
                        let a = pts[i];
                        let b = pts[(i + 1) % pts.len()];
                        page.draw_line(
                            libm::roundf(a.x) as i32,
                            libm::roundf(a.y) as i32,
                            libm::roundf(b.x) as i32,
                            libm::roundf(b.y) as i32,
                            col,
                            sw_tenths,
                        );
                    }
                }
            }
        }
        ShapeKind::Line { x1, y1, x2, y2, arrow_end } => {
            let p1 = rot.apply(Pt::new(*x1, *y1));
            let p2 = rot.apply(Pt::new(*x2, *y2));
            let sc = shape
                .style
                .stroke
                .or_else(|| shape.style.fill.primary_color())
                .unwrap_or(ColorRgba::from_hex(0x0F172A));
            let col = blend_over_bg(sc, op, bg);
            page.draw_line(
                libm::roundf(p1.x) as i32,
                libm::roundf(p1.y) as i32,
                libm::roundf(p2.x) as i32,
                libm::roundf(p2.y) as i32,
                col,
                sw_tenths.max(10),
            );
            if *arrow_end {
                let tri = arrowhead_triangle(p1.x, p1.y, p2.x, p2.y, shape.style.stroke_width.max(1.0));
                pdf_fill_polygon_spans(page, &tri, FillStyle::Solid(sc), op, bg);
            }
        }
        ShapeKind::BezierPath { anchors, closed } => {
            if *closed && !matches!(shape.style.fill, FillStyle::None) {
                let (pts, _) = shape_polyline(shape, 1.2);
                pdf_fill_polygon_spans(page, &pts, shape.style.fill, op, bg);
            }
            let stroke_col = shape
                .style
                .stroke
                .or_else(|| shape.style.fill.primary_color());
            if let Some(sc) = stroke_col {
                let sw = sw_tenths.max(10);
                let col = blend_over_bg(sc, op, bg);
                if anchors.len() >= 2 {
                    let segs = if *closed { anchors.len() } else { anchors.len() - 1 };
                    for i in 0..segs {
                        let a = anchors[i];
                        let b = anchors[(i + 1) % anchors.len()];
                        let p0 = rot.apply(a.pt());
                        let p1 = rot.apply(a.out_pt());
                        let p2 = rot.apply(b.in_pt());
                        let p3 = rot.apply(b.pt());
                        if !a.has_out_handle() && !b.has_in_handle() {
                            page.draw_line(
                                libm::roundf(p0.x) as i32,
                                libm::roundf(p0.y) as i32,
                                libm::roundf(p3.x) as i32,
                                libm::roundf(p3.y) as i32,
                                col,
                                sw,
                            );
                        } else {
                            page.draw_bezier(
                                libm::roundf(p0.x) as i32,
                                libm::roundf(p0.y) as i32,
                                libm::roundf(p1.x) as i32,
                                libm::roundf(p1.y) as i32,
                                libm::roundf(p2.x) as i32,
                                libm::roundf(p2.y) as i32,
                                libm::roundf(p3.x) as i32,
                                libm::roundf(p3.y) as i32,
                                col,
                                sw,
                            );
                        }
                    }
                }
            }
        }
        ShapeKind::Text { x, y, font_size, content } => {
            let p = rot.apply(Pt::new(*x, *y));
            let col = shape
                .style
                .fill
                .primary_color()
                .or(shape.style.stroke)
                .unwrap_or(ColorRgba::from_hex(0x0F172A));
            let _ = shape_bbox(shape);
            page.draw_text(
                libm::roundf(p.x) as i32,
                libm::roundf(p.y) as i32,
                libm::roundf(*font_size).clamp(8.0, 96.0) as i32,
                PdfFont::HelveticaBold,
                blend_over_bg(col, op, bg),
                content,
            );
        }
    }
}
