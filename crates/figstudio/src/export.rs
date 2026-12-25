//! FigStudio Pro — Real Standards Exporters & Project Round-Trip Codec:
//! 1. Standalone Interactive HTML + CSS (`.html`) with clickable prototype links & Back nav
//! 2. Standards-compliant SVG 1.1 (`.svg`) with frames, cards, typography & cyan flow connectors
//! 3. Lossless Project + Design Tokens JSON (`.fig.json`) serializer & zero-dependency parser

use alloc::{format, string::String, vec::Vec};
use studio_io::{escape_xml, XmlWriter};

use crate::model::{
    generate_tokens_css, node_world_rect, recompute_auto_layout, AutoLayoutMode, ColorRgba,
    CrossAlign, NodeKind, UiNode, DESIGN_TOKENS,
};

// ============================================================================
// 1. Standalone HTML + CSS Interactive Prototype Export (`.html`)
// ============================================================================

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn render_html_node_style(nodes: &[UiNode], n: &UiNode, is_root: bool) -> String {
    let parent_flex = n
        .parent_id
        .and_then(|pid| nodes.iter().find(|p| p.id == pid))
        .map(|p| p.auto_layout != AutoLayoutMode::None)
        .unwrap_or(false);

    let mut s = String::new();
    s.push_str("box-sizing:border-box;");
    if is_root {
        s.push_str(&format!("width:{}px;min-height:{}px;position:relative;", n.w, n.h));
    } else if parent_flex {
        s.push_str(&format!("width:{}px;min-height:{}px;flex-shrink:0;", n.w, n.h));
    } else {
        s.push_str(&format!(
            "position:absolute;left:{}px;top:{}px;width:{}px;height:{}px;",
            n.x, n.y, n.w, n.h
        ));
    }

    if n.kind == NodeKind::Frame {
        if let Some(dir) = n.auto_layout.css_flex_direction() {
            s.push_str(&format!(
                "display:flex;flex-direction:{dir};gap:{}px;padding:{}px {}px;align-items:{};",
                n.gap,
                n.pad_y,
                n.pad_x,
                n.align_items.css_value()
            ));
        } else {
            s.push_str("position:relative;");
        }
    } else {
        let justify = match n.kind {
            NodeKind::Button | NodeKind::Avatar | NodeKind::Badge => "center",
            _ => "flex-start",
        };
        let pad = match n.kind {
            NodeKind::Card => "14px 16px",
            NodeKind::Input => "0 14px",
            NodeKind::Button => "0 16px",
            NodeKind::Badge => "0 12px",
            _ => "0",
        };
        s.push_str(&format!(
            "display:flex;align-items:center;justify-content:{justify};padding:{pad};"
        ));
    }

    if n.fill.a > 0 {
        s.push_str(&format!("background:{};", n.fill.to_css()));
    }
    if let Some(st) = n.stroke {
        if n.stroke_width > 0 && st.a > 0 {
            s.push_str(&format!("border:{}px solid {};", n.stroke_width, st.to_css()));
        }
    } else if n.kind == NodeKind::Button {
        s.push_str("border:none;");
    }

    let rad = match n.kind {
        NodeKind::Avatar | NodeKind::Badge => 9999u16,
        _ => n.radius,
    };
    if rad > 0 {
        s.push_str(&format!("border-radius:{}px;", rad));
    }
    if n.shadow {
        s.push_str("box-shadow:0 8px 20px rgba(15,23,42,0.14);");
    }
    if n.opacity < 100 {
        s.push_str(&format!("opacity:0.{:02};", n.opacity));
    }
    s.push_str(&format!(
        "color:{};font-size:{}px;font-weight:{};",
        n.text_color.to_css(),
        n.font_size,
        if n.bold { 700 } else { 400 }
    ));
    if n.is_hotspot() {
        s.push_str("cursor:pointer;transition:transform 0.12s ease,filter 0.12s ease;");
    }
    s
}

/// Emit HTML subtree iteratively using an explicit open/close command stack (stack-safe).
fn emit_html_subtree(out: &mut String, nodes: &[UiNode], root_id: u32) {
    enum Cmd {
        Open(u32, bool),
        Close(&'static str),
    }
    let mut stack: Vec<Cmd> = Vec::new();
    stack.push(Cmd::Open(root_id, true));

    while let Some(cmd) = stack.pop() {
        match cmd {
            Cmd::Close(tag) => {
                out.push_str("</");
                out.push_str(tag);
                out.push_str(">\n");
            }
            Cmd::Open(id, is_root) => {
                let Some(n) = nodes.iter().find(|x| x.id == id && x.visible) else {
                    continue;
                };
                let style = render_html_node_style(nodes, n, is_root);
                let tag: &'static str = match n.kind {
                    NodeKind::Button => "button",
                    NodeKind::Frame if is_root => "section",
                    _ => "div",
                };
                let mut extra_cls = String::new();
                if is_root {
                    extra_cls.push_str("fig-screen");
                } else {
                    extra_cls.push_str("fig-node");
                }
                if n.is_hotspot() {
                    extra_cls.push_str(" fig-hotspot");
                }

                out.push_str(&format!(
                    "<{tag} id=\"node-{}\" class=\"{extra_cls}\" data-name=\"{}\" data-kind=\"{}\"",
                    n.id,
                    escape_html(&n.name),
                    n.kind.name()
                ));
                if is_root {
                    out.push_str(&format!(" data-screen-id=\"{}\"", n.id));
                }
                if n.kind == NodeKind::Button {
                    out.push_str(" type=\"button\"");
                }
                if let Some(tid) = n.link_target {
                    out.push_str(&format!(" data-link-target=\"{tid}\""));
                }
                if n.link_back {
                    out.push_str(" data-link-back=\"true\"");
                }
                out.push_str(&format!(" style=\"{style}\">"));

                if n.kind == NodeKind::Frame {
                    out.push('\n');
                    stack.push(Cmd::Close(tag));
                    // Push children in reverse order so they pop in document order
                    let children: Vec<u32> = nodes
                        .iter()
                        .filter(|c| c.parent_id == Some(n.id) && c.visible)
                        .map(|c| c.id)
                        .collect();
                    for cid in children.into_iter().rev() {
                        stack.push(Cmd::Open(cid, false));
                    }
                } else {
                    out.push_str(&escape_html(&n.text));
                    out.push_str("</");
                    out.push_str(tag);
                    out.push_str(">\n");
                }
            }
        }
    }
}

/// Export all screens as a standalone interactive HTML5 + CSS + vanilla JS prototype file.
pub fn export_html(title: &str, nodes: &[UiNode]) -> String {
    let screens: Vec<&UiNode> = nodes
        .iter()
        .filter(|n| n.is_top_frame() && n.visible)
        .collect();
    let first_id = screens.first().map(|s| s.id).unwrap_or(1);

    let mut out = String::with_capacity(4096);
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"UTF-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n");
    out.push_str(&format!("<title>{} — FigStudio Pro Prototype</title>\n", escape_html(title)));
    out.push_str("<style>\n");
    out.push_str(&generate_tokens_css());
    out.push_str(
        "\n* { box-sizing: border-box; }\n\
body { margin: 0; font-family: system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif; background: #0B1120; color: #F8FAFC; min-height: 100vh; }\n\
.fig-topbar { position: sticky; top: 0; z-index: 20; display: flex; align-items: center; gap: 10px; padding: 12px 20px; background: #111827; border-bottom: 1px solid #1E293B; flex-wrap: wrap; }\n\
.fig-topbar h1 { margin: 0 12px 0 0; font-size: 15px; font-weight: 700; color: #38BDF8; }\n\
.fig-nav-btn { background: #1E293B; color: #E2E8F0; border: 1px solid #334155; border-radius: 8px; padding: 6px 12px; font-size: 13px; cursor: pointer; }\n\
.fig-nav-btn.active { background: #2563EB; border-color: #60A5FA; color: #FFFFFF; font-weight: 600; }\n\
.fig-stage { display: flex; justify-content: center; align-items: flex-start; gap: 36px; padding: 32px 24px; flex-wrap: wrap; }\n\
.fig-screen { display: none; overflow: hidden; }\n\
.fig-screen.active { display: flex; }\n\
body.mode-all .fig-screen { display: flex; }\n\
.fig-hotspot:hover { filter: brightness(1.06); transform: translateY(-1px); outline: 2px solid #06B6D4; outline-offset: 2px; }\n\
</style>\n</head>\n<body>\n",
    );

    out.push_str("<header class=\"fig-topbar\">\n");
    out.push_str(&format!("  <h1>{}</h1>\n", escape_html(title)));
    out.push_str("  <button class=\"fig-nav-btn\" type=\"button\" id=\"btn-back\" onclick=\"figGoBack()\">&lt; Back</button>\n");
    for s in &screens {
        let active_cls = if s.id == first_id { " active" } else { "" };
        out.push_str(&format!(
            "  <button class=\"fig-nav-btn{active_cls}\" type=\"button\" data-tab-screen=\"{}\" onclick=\"figShowScreen({})\">{}</button>\n",
            s.id,
            s.id,
            escape_html(&s.name)
        ));
    }
    out.push_str("  <button class=\"fig-nav-btn\" type=\"button\" id=\"btn-mode\" onclick=\"figToggleAll()\">Show All Screens</button>\n");
    out.push_str("</header>\n<main class=\"fig-stage\">\n");

    for s in &screens {
        emit_html_subtree(&mut out, nodes, s.id);
    }

    out.push_str("</main>\n<script>\n");
    out.push_str(&format!("let figCurrent = {first_id};\nconst figHistory = [];\n"));
    out.push_str(
        "function figRender() {\n\
  document.querySelectorAll('.fig-screen').forEach(el => {\n\
    el.classList.toggle('active', Number(el.dataset.screenId) === figCurrent);\n\
  });\n\
  document.querySelectorAll('[data-tab-screen]').forEach(btn => {\n\
    btn.classList.toggle('active', Number(btn.dataset.tabScreen) === figCurrent);\n\
  });\n\
}\n\
function figShowScreen(id, pushHistory = true) {\n\
  if (pushHistory && figCurrent !== id) figHistory.push(figCurrent);\n\
  figCurrent = id;\n\
  document.body.classList.remove('mode-all');\n\
  figRender();\n\
}\n\
function figGoBack() {\n\
  if (figHistory.length > 0) { figCurrent = figHistory.pop(); figRender(); }\n\
}\n\
function figToggleAll() {\n\
  document.body.classList.toggle('mode-all');\n\
}\n\
document.addEventListener('click', (ev) => {\n\
  const hs = ev.target.closest('.fig-hotspot');\n\
  if (!hs) return;\n\
  if (hs.dataset.linkBack === 'true' && figHistory.length > 0) {\n\
    figGoBack();\n\
  } else if (hs.dataset.linkTarget) {\n\
    figShowScreen(Number(hs.dataset.linkTarget), true);\n\
  }\n\
});\n\
figRender();\n\
</script>\n</body>\n</html>\n",
    );
    out
}

// ============================================================================
// 2. Standards-Compliant SVG 1.1 Export (`.svg`)
// ============================================================================

/// Compute the bounding box across all visible top-level frames (`(min_x, min_y, width, height)`).
pub fn canvas_bounds(nodes: &[UiNode]) -> (i32, i32, i32, i32) {
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;

    for n in nodes.iter().filter(|n| n.is_top_frame() && n.visible) {
        min_x = min_x.min(n.x);
        min_y = min_y.min(n.y);
        max_x = max_x.max(n.x + n.w);
        max_y = max_y.max(n.y + n.h);
    }

    if min_x == i32::MAX {
        return (0, 0, 800, 600);
    }
    let pad = 40;
    let ox = min_x - pad;
    let oy = min_y - pad - 24; // room for screen titles above frames
    let w = (max_x - min_x + pad * 2).max(320);
    let h = (max_y - min_y + pad * 2 + 24).max(240);
    (ox, oy, w, h)
}

/// Export all screens, UI elements, and prototype flow arrows as standards-compliant SVG 1.1.
pub fn export_svg(title: &str, nodes: &[UiNode], show_flows: bool) -> String {
    let (ox, oy, cw, ch) = canvas_bounds(nodes);
    let mut w = XmlWriter::with_decl();
    let vb = format!("0 0 {cw} {ch}");
    let ws = format!("{cw}");
    let hs = format!("{ch}");
    w.open(
        "svg",
        &[
            ("xmlns", "http://www.w3.org/2000/svg"),
            ("version", "1.1"),
            ("viewBox", &vb),
            ("width", &ws),
            ("height", &hs),
        ],
    );
    w.raw("\n  ");
    w.elem_text("title", &[], title);
    w.raw("\n  ");

    // <defs> with arrowhead marker and soft shadow filter
    w.open("defs", &[]);
    w.raw("\n    ");
    w.open(
        "marker",
        &[
            ("id", "flow-arrow"),
            ("viewBox", "0 0 10 10"),
            ("refX", "8"),
            ("refY", "5"),
            ("markerWidth", "7"),
            ("markerHeight", "7"),
            ("orient", "auto-start-reverse"),
        ],
    );
    w.empty("path", &[("d", "M 0 1 L 10 5 L 0 9 z"), ("fill", "#06B6D4")]);
    w.close("marker");
    w.raw("\n  ");
    w.close("defs");
    w.raw("\n  ");

    // Canvas studio backdrop
    w.empty(
        "rect",
        &[("x", "0"), ("y", "0"), ("width", &ws), ("height", &hs), ("fill", "#0F172A")],
    );
    w.raw("\n");

    // Emit every top-level screen frame + its descendants in painter's order
    let screens: Vec<&UiNode> = nodes
        .iter()
        .filter(|n| n.is_top_frame() && n.visible)
        .collect();

    for screen in &screens {
        let gid = format!("frame-{}", screen.id);
        w.raw("  ");
        w.open("g", &[("id", &gid), ("data-name", &screen.name)]);
        w.raw("\n");

        // Screen label header above frame
        let lx = format!("{}", screen.x - ox + 4);
        let ly = format!("{}", screen.y - oy - 10);
        w.raw("    ");
        w.elem_text(
            "text",
            &[
                ("x", &lx),
                ("y", &ly),
                ("fill", "#94A3B8"),
                ("font-family", "sans-serif"),
                ("font-size", "14"),
                ("font-weight", "bold"),
            ],
            &screen.name,
        );
        w.raw("\n");

        // Iterative pre-order walk of screen and all visible descendants
        let mut stack: Vec<u32> = Vec::new();
        stack.push(screen.id);
        while let Some(nid) = stack.pop() {
            let Some(n) = nodes.iter().find(|x| x.id == nid && x.visible) else {
                continue;
            };
            let Some(wr) = node_world_rect(nodes, n.id) else {
                continue;
            };
            let rx = wr.x - ox;
            let ry = wr.y - oy;
            let rxs = format!("{rx}");
            let rys = format!("{ry}");
            let rws = format!("{}", wr.w);
            let rhs = format!("{}", wr.h);
            let op_s = if n.opacity < 100 {
                format!("0.{:02}", n.opacity)
            } else {
                String::from("1")
            };

            // Subtle drop shadow rectangle
            if n.shadow && n.fill.a > 0 {
                let sx = format!("{}", rx);
                let sy = format!("{}", ry + 6);
                let sr = format!("{}", n.radius);
                w.raw("    ");
                w.empty(
                    "rect",
                    &[
                        ("x", &sx),
                        ("y", &sy),
                        ("width", &rws),
                        ("height", &rhs),
                        ("rx", &sr),
                        ("fill", "#020617"),
                        ("fill-opacity", "0.22"),
                    ],
                );
                w.raw("\n");
            }

            let fill_str = if n.fill.a == 0 {
                String::from("none")
            } else {
                n.fill.to_hex_string()
            };
            let stroke_str = n
                .stroke
                .filter(|c| c.a > 0 && n.stroke_width > 0)
                .map(|c| c.to_hex_string())
                .unwrap_or_else(|| String::from("none"));
            let sw_str = format!("{}", n.stroke_width);

            match n.kind {
                NodeKind::Avatar => {
                    let cx = format!("{}", rx + wr.w / 2);
                    let cy = format!("{}", ry + wr.h / 2);
                    let rad = format!("{}", wr.w.min(wr.h) / 2);
                    w.raw("    ");
                    w.empty(
                        "circle",
                        &[
                            ("cx", &cx),
                            ("cy", &cy),
                            ("r", &rad),
                            ("fill", &fill_str),
                            ("stroke", &stroke_str),
                            ("stroke-width", &sw_str),
                            ("opacity", &op_s),
                        ],
                    );
                    w.raw("\n");
                }
                NodeKind::Text => {
                    // Text nodes only draw background if opaque fill set
                    if n.fill.a > 0 {
                        w.raw("    ");
                        w.empty(
                            "rect",
                            &[("x", &rxs), ("y", &rys), ("width", &rws), ("height", &rhs), ("fill", &fill_str)],
                        );
                        w.raw("\n");
                    }
                }
                _ => {
                    let eff_rad = if n.kind == NodeKind::Badge {
                        (wr.h / 2).max(1)
                    } else {
                        n.radius as i32
                    };
                    let rad_s = format!("{eff_rad}");
                    w.raw("    ");
                    w.empty(
                        "rect",
                        &[
                            ("x", &rxs),
                            ("y", &rys),
                            ("width", &rws),
                            ("height", &rhs),
                            ("rx", &rad_s),
                            ("fill", &fill_str),
                            ("stroke", &stroke_str),
                            ("stroke-width", &sw_str),
                            ("opacity", &op_s),
                        ],
                    );
                    w.raw("\n");
                }
            }

            if !n.text.is_empty() {
                let centered = matches!(n.kind, NodeKind::Button | NodeKind::Avatar | NodeKind::Badge);
                let tx = if centered {
                    rx + wr.w / 2
                } else if n.kind == NodeKind::Text {
                    rx + 2
                } else {
                    rx + 14
                };
                let ty = ry + wr.h / 2 + (n.font_size as i32) / 3;
                let txs = format!("{tx}");
                let tys = format!("{ty}");
                let fss = format!("{}", n.font_size);
                let tcol = n.text_color.to_hex_string();
                let anchor = if centered { "middle" } else { "start" };
                let weight = if n.bold { "bold" } else { "normal" };
                w.raw("    ");
                w.elem_text(
                    "text",
                    &[
                        ("x", &txs),
                        ("y", &tys),
                        ("fill", &tcol),
                        ("font-family", "sans-serif"),
                        ("font-size", &fss),
                        ("font-weight", weight),
                        ("text-anchor", anchor),
                    ],
                    &n.text,
                );
                w.raw("\n");
            }

            // Queue children in reverse order
            let children: Vec<u32> = nodes
                .iter()
                .filter(|c| c.parent_id == Some(n.id) && c.visible)
                .map(|c| c.id)
                .collect();
            for cid in children.into_iter().rev() {
                stack.push(cid);
            }
        }

        w.raw("  ");
        w.close("g");
        w.raw("\n");
    }

    // Prototype Flow Arrows Layer
    if show_flows {
        w.raw("  ");
        w.open("g", &[("id", "prototype-flows"), ("data-name", "Prototype Flows")]);
        w.raw("\n");
        let mut flow_idx = 0i32;
        for n in nodes.iter().filter(|n| n.visible && !n.link_back && n.link_target.is_some()) {
            let Some(tid) = n.link_target else { continue };
            let Some(src) = node_world_rect(nodes, n.id) else { continue };
            let Some(dst) = node_world_rect(nodes, tid) else { continue };
            let forward = dst.cx() >= src.cx();
            let x0 = if forward { src.right() - ox } else { src.x - ox };
            let y0 = src.cy() - oy;
            let x1 = if forward { dst.x - ox } else { dst.right() - ox };
            let span = (dst.cx() - src.cx()).abs();
            let y1_world = if span > 500 {
                dst.y + dst.h - 60 - (flow_idx % 3) * 28
            } else {
                src.cy().clamp(dst.y + 72, dst.y + dst.h - 64)
            };
            let y1 = y1_world - oy;
            let dx = ((x1 - x0).abs() / 2).clamp(36, 160) * if forward { 1 } else { -1 };
            let arch = if span > 500 { if forward { 120 } else { 145 } } else { 0 };
            let d = format!(
                "M {x0} {y0} C {} {} {} {} {x1} {y1}",
                x0 + dx,
                y0 + arch,
                x1 - dx,
                y1 + arch
            );
            let cx0 = format!("{x0}");
            let cy0 = format!("{y0}");
            w.raw("    ");
            w.empty(
                "path",
                &[
                    ("d", &d),
                    ("fill", "none"),
                    ("stroke", "#06B6D4"),
                    ("stroke-width", "2.5"),
                    ("marker-end", "url(#flow-arrow)"),
                ],
            );
            w.raw("\n    ");
            w.empty("circle", &[("cx", &cx0), ("cy", &cy0), ("r", "4"), ("fill", "#06B6D4")]);
            w.raw("\n");
            flow_idx += 1;
        }
        w.raw("  ");
        w.close("g");
        w.raw("\n");
    }

    w.close("svg");
    w.raw("\n");
    // Ensure escape_xml is referenced cleanly if needed
    let _ = escape_xml("");
    w.finish()
}

// ============================================================================
// 3. Project & Design Tokens JSON (`.fig.json`) Round-Trip Serializer & Parser
// ============================================================================

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn export_project_json(
    title: &str,
    canvas_dark: bool,
    active_frame_id: u32,
    nodes: &[UiNode],
) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str("  \"format\": \"figstudio-project\",\n");
    out.push_str("  \"version\": 1,\n");
    out.push_str(&format!("  \"title\": \"{}\",\n", escape_json_str(title)));
    out.push_str(&format!("  \"canvas_dark\": {},\n", if canvas_dark { "true" } else { "false" }));
    out.push_str(&format!("  \"active_frame_id\": {},\n", active_frame_id));

    out.push_str("  \"tokens\": [\n");
    for (i, t) in DESIGN_TOKENS.iter().enumerate() {
        let comma = if i + 1 < DESIGN_TOKENS.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"name\": \"{}\", \"css_var\": \"{}\", \"hex\": \"{}\"}}{comma}\n",
            t.name,
            t.css_var,
            t.color.to_hex_string()
        ));
    }
    out.push_str("  ],\n");

    out.push_str("  \"nodes\": [\n");
    for (i, n) in nodes.iter().enumerate() {
        let comma = if i + 1 < nodes.len() { "," } else { "" };
        let parent_s = match n.parent_id {
            Some(pid) => format!("{pid}"),
            None => String::from("null"),
        };
        let stroke_s = match n.stroke {
            Some(c) => format!("\"{}\"", c.to_hex_string()),
            None => String::from("null"),
        };
        let link_s = match n.link_target {
            Some(tid) => format!("{tid}"),
            None => String::from("null"),
        };
        let comp_s = match &n.component_tag {
            Some(tag) => format!("\"{}\"", escape_json_str(tag)),
            None => String::from("null"),
        };
        out.push_str(&format!(
            "    {{\"id\": {}, \"parent_id\": {}, \"name\": \"{}\", \"kind\": \"{}\", \
\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \
\"fill\": \"{}\", \"stroke\": {}, \"stroke_width\": {}, \
\"text_color\": \"{}\", \"text\": \"{}\", \"font_size\": {}, \"bold\": {}, \
\"radius\": {}, \"shadow\": {}, \"opacity\": {}, \"visible\": {}, \
\"auto_layout\": \"{}\", \"gap\": {}, \"pad_x\": {}, \"pad_y\": {}, \"align_items\": \"{}\", \
\"link_target\": {}, \"link_back\": {}, \"component_tag\": {}}}{comma}\n",
            n.id,
            parent_s,
            escape_json_str(&n.name),
            n.kind.name(),
            n.x,
            n.y,
            n.w,
            n.h,
            n.fill.to_hex_string(),
            stroke_s,
            n.stroke_width,
            n.text_color.to_hex_string(),
            escape_json_str(&n.text),
            n.font_size,
            if n.bold { "true" } else { "false" },
            n.radius,
            if n.shadow { "true" } else { "false" },
            n.opacity,
            if n.visible { "true" } else { "false" },
            n.auto_layout.name(),
            n.gap,
            n.pad_x,
            n.pad_y,
            n.align_items.name(),
            link_s,
            if n.link_back { "true" } else { "false" },
            comp_s
        ));
    }
    out.push_str("  ]\n}\n");
    out
}

#[derive(Debug, Clone)]
pub struct ParsedProject {
    pub title: String,
    pub canvas_dark: bool,
    pub active_frame_id: u32,
    pub nodes: Vec<UiNode>,
}

// ---- Minimal heap-safe JSON value parser (depth-bounded, zero dependencies) ----

#[derive(Debug, Clone)]
enum JVal {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
}

impl JVal {
    fn get(&self, key: &str) -> Option<&JVal> {
        match self {
            JVal::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            JVal::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            JVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JVal]> {
        match self {
            JVal::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.src.len()
            && matches!(self.src[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Result<JVal, String> {
        if depth > 16 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        let b = self.peek().ok_or_else(|| String::from("Unexpected EOF in JSON"))?;
        match b {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => self.parse_str().map(JVal::Str),
            b't' => self.expect_lit(b"true").map(|_| JVal::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JVal::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JVal::Null),
            b'-' | b'0'..=b'9' => self.parse_num().map(JVal::Num),
            _ => Err(format!("Unexpected JSON char at byte {}", self.pos)),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.src.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(String::from("Invalid JSON literal"))
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(String::from("Expected JSON string"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = self.peek().ok_or_else(|| String::from("Unterminated JSON escape"))?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if self.pos + 4 > self.src.len() {
                            return Err(String::from("Truncated \\u escape"));
                        }
                        let hex = core::str::from_utf8(&self.src[self.pos..self.pos + 4])
                            .map_err(|_| String::from("Invalid \\u utf8"))?;
                        let code = u32::from_str_radix(hex, 16)
                            .map_err(|_| String::from("Invalid \\u hex"))?;
                        self.pos += 4;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => out.push(esc as char),
                }
            } else {
                // Read full UTF-8 character safely (handles Korean / multi-byte UTF-8)
                let rem = core::str::from_utf8(&self.src[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 in JSON"))?;
                let ch = rem.chars().next().ok_or_else(|| String::from("Empty UTF-8 char"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_num(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let int_end = self.pos;
        // Skip optional fractional/exponent part cleanly
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let s = core::str::from_utf8(&self.src[start..int_end])
            .map_err(|_| String::from("Invalid number"))?;
        s.parse::<i64>().map_err(|_| String::from("Failed to parse JSON int"))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JVal::Arr(items));
                }
                _ => return Err(String::from("Expected ',' or ']' in JSON array")),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '{'
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(String::from("Expected ':' in JSON object"));
            }
            self.pos += 1;
            let v = self.parse_val(depth)?;
            pairs.push((k, v));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JVal::Obj(pairs));
                }
                _ => return Err(String::from("Expected ',' or '}' in JSON object")),
            }
        }
    }
}

pub fn import_project_json(input: &str) -> Result<ParsedProject, String> {
    let clean = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut parser = JsonParser {
        src: clean.as_bytes(),
        pos: 0,
    };
    let root = parser.parse_val(0)?;
    let title = root
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("FigStudio Project");
    let canvas_dark = root
        .get("canvas_dark")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let active_frame_id = root
        .get("active_frame_id")
        .and_then(|v| v.as_i64())
        .unwrap_or(1)
        .max(1) as u32;

    let arr = root
        .get("nodes")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| String::from("Missing 'nodes' array in .fig.json"))?;

    let mut nodes: Vec<UiNode> = Vec::with_capacity(arr.len());
    for item in arr {
        let id = item
            .get("id")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| String::from("Node missing numeric 'id'"))? as u32;
        let parent_id = item
            .get("parent_id")
            .and_then(|v| v.as_i64())
            .map(|n| n as u32);
        let name = String::from(item.get("name").and_then(|v| v.as_str()).unwrap_or("Layer"));
        let kind = NodeKind::from_str_tag(
            item.get("kind").and_then(|v| v.as_str()).unwrap_or("Card"),
        );
        let x = item.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let y = item.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let w = item.get("w").and_then(|v| v.as_i64()).unwrap_or(120).max(8) as i32;
        let h = item.get("h").and_then(|v| v.as_i64()).unwrap_or(40).max(8) as i32;
        let fill = item
            .get("fill")
            .and_then(|v| v.as_str())
            .and_then(ColorRgba::parse_hex)
            .unwrap_or(ColorRgba::WHITE);
        let stroke = item
            .get("stroke")
            .and_then(|v| v.as_str())
            .and_then(ColorRgba::parse_hex);
        let stroke_width = item
            .get("stroke_width")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .clamp(0, 16) as u8;
        let text_color = item
            .get("text_color")
            .and_then(|v| v.as_str())
            .and_then(ColorRgba::parse_hex)
            .unwrap_or(ColorRgba::INK);
        let text = String::from(item.get("text").and_then(|v| v.as_str()).unwrap_or(""));
        let font_size = item
            .get("font_size")
            .and_then(|v| v.as_i64())
            .unwrap_or(14)
            .clamp(8, 48) as u16;
        let bold = item.get("bold").and_then(|v| v.as_bool()).unwrap_or(false);
        let radius = item
            .get("radius")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .clamp(0, 200) as u16;
        let shadow = item.get("shadow").and_then(|v| v.as_bool()).unwrap_or(false);
        let opacity = item
            .get("opacity")
            .and_then(|v| v.as_i64())
            .unwrap_or(100)
            .clamp(0, 100) as u8;
        let visible = item.get("visible").and_then(|v| v.as_bool()).unwrap_or(true);
        let auto_layout = AutoLayoutMode::from_str_tag(
            item.get("auto_layout")
                .and_then(|v| v.as_str())
                .unwrap_or("None"),
        );
        let gap = item.get("gap").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let pad_x = item.get("pad_x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let pad_y = item.get("pad_y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let align_items = CrossAlign::from_str_tag(
            item.get("align_items")
                .and_then(|v| v.as_str())
                .unwrap_or("Start"),
        );
        let link_target = item
            .get("link_target")
            .and_then(|v| v.as_i64())
            .map(|n| n as u32);
        let link_back = item.get("link_back").and_then(|v| v.as_bool()).unwrap_or(false);
        let component_tag = item
            .get("component_tag")
            .and_then(|v| v.as_str())
            .map(String::from);

        nodes.push(UiNode {
            id,
            parent_id,
            name,
            kind,
            x,
            y,
            w,
            h,
            fill,
            stroke,
            stroke_width,
            text_color,
            text,
            font_size,
            bold,
            radius,
            shadow,
            opacity,
            visible,
            auto_layout,
            gap,
            pad_x,
            pad_y,
            align_items,
            link_target,
            link_back,
            component_tag,
        });
    }

    if nodes.is_empty() {
        return Err(String::from("Project JSON contains no UI nodes"));
    }
    recompute_auto_layout(&mut nodes);

    Ok(ParsedProject {
        title: String::from(title),
        canvas_dark,
        active_frame_id,
        nodes,
    })
}
