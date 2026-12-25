//! Industry-standard exporters & persistence for DesignStudio Pro:
//! 1. Multi-Page Vector PDF 1.4 (`.pdf`) via `studio_io::PdfDoc`
//! 2. Standards-compliant SVG 1.1 (`.svg`) current page or facing spread via `studio_io::XmlWriter`
//! 3. Pure-integer PNG preview rasterizer (`.png`) via `studio_io::{RgbaImage, encode_png}` + `Font8x16`
//! 4. Lossless `.dpub` JSON layout save/load round-trip (pure `no_std + alloc`, zero float, stack-safe)

use alloc::{format, string::String, vec::Vec};
use gui_core::Font8x16;
use studio_io::{encode_png, PdfColor, PdfDoc, PdfFont, PdfPage, RgbaImage, XmlWriter};

use crate::model::{
    estimate_text_width_pt, Frame, FrameKind, GuideConfig, ImageMotif, MasterPage, Page,
    PagePreset, Publication, ResolvedFrameFlow, Rgb, TextAlign, TextStyle, ViewMode,
};

const CROP_PAD_PT: i32 = 24;

// ============================================================================
// 1. Multi-Page Vector PDF 1.4 Export
// ============================================================================

fn draw_pdf_crop_marks(
    pdf_page: &mut PdfPage,
    ox: i32,
    oy: i32,
    pw: i32,
    ph: i32,
    bleed: i32,
    page_num: usize,
) {
    let black = PdfColor::rgb(20, 20, 24);
    let bleed_col = PdfColor::rgb(236, 72, 153);
    let b = bleed.clamp(6, CROP_PAD_PT - 4);
    pdf_page.stroke_rect(ox - b, oy - b, pw + b * 2, ph + b * 2, bleed_col, 5);

    let gap = 4;
    let len = 14;
    // Top-Left
    pdf_page.draw_line(ox - gap - len, oy, ox - gap, oy, black, 5);
    pdf_page.draw_line(ox, oy - gap - len, ox, oy - gap, black, 5);
    // Top-Right
    pdf_page.draw_line(ox + pw + gap, oy, ox + pw + gap + len, oy, black, 5);
    pdf_page.draw_line(ox + pw, oy - gap - len, ox + pw, oy - gap, black, 5);
    // Bottom-Left
    pdf_page.draw_line(ox - gap - len, oy + ph, ox - gap, oy + ph, black, 5);
    pdf_page.draw_line(ox, oy + ph + gap, ox, oy + ph + gap + len, black, 5);
    // Bottom-Right
    pdf_page.draw_line(ox + pw + gap, oy + ph, ox + pw + gap + len, oy + ph, black, 5);
    pdf_page.draw_line(ox + pw, oy + ph + gap, ox + pw, oy + ph + gap + len, black, 5);

    let slug = format!(
        "DesignStudio Pro | Trim {}x{}pt | Bleed {}pt | Page {:02}",
        pw, ph, b, page_num
    );
    pdf_page.draw_text(
        ox + 4,
        oy + ph + 16,
        7,
        PdfFont::Courier,
        PdfColor::rgb(100, 116, 139),
        &slug,
    );
}

fn draw_pdf_master(
    pdf_page: &mut PdfPage,
    master: &MasterPage,
    guides: &GuideConfig,
    ox: i32,
    oy: i32,
    pw: i32,
    ph: i32,
    page_idx: usize,
) {
    if !master.enabled {
        return;
    }
    let is_left = Publication::is_verso_page(page_idx);
    let (mx, _, mw, _) = guides.margin_box(pw, ph, is_left);
    let hdr_y = oy + 24;
    let ftr_y = oy + ph - 18;
    let folio = master.folio_label(page_idx);
    let tc = master.text_color.to_pdf();
    let ac = master.accent_color.to_pdf();

    // Header text + subtle rule
    if !master.header_text.is_empty() {
        pdf_page.draw_text(ox + mx, hdr_y, 8, PdfFont::HelveticaBold, tc, &master.header_text);
    }
    if master.show_folio {
        let fx = ox + mx + mw - 18;
        pdf_page.draw_text(fx, hdr_y, 8, PdfFont::HelveticaBold, ac, &folio);
    }
    pdf_page.draw_line(ox + mx, oy + 31, ox + mx + mw, oy + 31, ac, 6);

    // Footer rule + footer text + bottom folio
    pdf_page.draw_line(
        ox + mx,
        oy + ph - 32,
        ox + mx + mw,
        oy + ph - 32,
        PdfColor::rgb(203, 213, 225),
        5,
    );
    if !master.footer_text.is_empty() {
        let fx = if is_left {
            ox + mx + 26
        } else {
            ox + mx
        };
        pdf_page.draw_text(fx, ftr_y, 8, PdfFont::Helvetica, tc, &master.footer_text);
    }
    if master.show_folio {
        let folio_str = format!("Page {}", folio);
        let fx = if is_left {
            ox + mx
        } else {
            ox + mx + mw - 38
        };
        let label = if is_left { folio } else { folio_str };
        pdf_page.draw_text(fx, ftr_y, 8, PdfFont::HelveticaBold, ac, &label);
    }
}

fn draw_pdf_image_motif(pdf_page: &mut PdfPage, fx: i32, fy: i32, fw: i32, fh: i32, motif: ImageMotif) {
    let art_h = (fh - 24).max(20);
    match motif {
        ImageMotif::EditorialHero => {
            pdf_page.fill_rect(fx + 6, fy + 6, fw - 12, art_h - 8, PdfColor::rgb(18, 28, 48));
            // Layered architectural editorial blocks + crimson geometric sweep
            pdf_page.fill_rect(
                fx + 22,
                fy + 22,
                (fw * 42) / 100,
                (art_h * 58) / 100,
                PdfColor::rgb(30, 58, 95),
            );
            pdf_page.fill_rect(
                fx + (fw * 36) / 100,
                fy + (art_h * 26) / 100,
                (fw * 44) / 100,
                (art_h * 52) / 100,
                PdfColor::rgb(190, 18, 60),
            );
            pdf_page.fill_rect(
                fx + (fw * 56) / 100,
                fy + 20,
                (fw * 28) / 100,
                (art_h * 34) / 100,
                PdfColor::rgb(217, 119, 6),
            );
            pdf_page.draw_bezier(
                fx + 18,
                fy + art_h - 18,
                fx + fw / 3,
                fy + 16,
                fx + (fw * 2) / 3,
                fy + art_h - 10,
                fx + fw - 18,
                fy + 28,
                PdfColor::rgb(248, 250, 252),
                18,
            );
            // Inner golden frame line
            pdf_page.stroke_rect(
                fx + 14,
                fy + 14,
                fw - 28,
                art_h - 24,
                PdfColor::rgb(148, 163, 184),
                6,
            );
        }
        ImageMotif::GridDiagram => {
            pdf_page.fill_rect(fx + 6, fy + 6, fw - 12, art_h - 8, PdfColor::rgb(248, 250, 252));
            let spread_w = (fw - 48).max(80);
            let half_w = spread_w / 2;
            let sy = fy + 18;
            let sh = (art_h - 32).max(40);
            let sx = fx + 24;
            // Verso & Recto page schematics
            pdf_page.fill_rect(sx, sy, half_w - 2, sh, PdfColor::rgb(255, 255, 255));
            pdf_page.fill_rect(sx + half_w + 2, sy, half_w - 2, sh, PdfColor::rgb(255, 255, 255));
            pdf_page.stroke_rect(sx, sy, half_w - 2, sh, PdfColor::rgb(30, 58, 95), 10);
            pdf_page.stroke_rect(sx + half_w + 2, sy, half_w - 2, sh, PdfColor::rgb(30, 58, 95), 10);
            // Cyan 2-column guide rects inside both pages
            let cw = ((half_w - 30) / 2).max(12);
            for side in 0..2 {
                let base_x = if side == 0 { sx + 10 } else { sx + half_w + 12 };
                pdf_page.stroke_rect(base_x, sy + 14, cw, sh - 28, PdfColor::rgb(56, 189, 248), 6);
                pdf_page.stroke_rect(
                    base_x + cw + 8,
                    sy + 14,
                    cw,
                    sh - 28,
                    PdfColor::rgb(56, 189, 248),
                    6,
                );
            }
            // Spine crease
            pdf_page.draw_line(
                sx + half_w,
                sy - 4,
                sx + half_w,
                sy + sh + 4,
                PdfColor::rgb(190, 18, 60),
                12,
            );
        }
        ImageMotif::BarChart => {
            pdf_page.fill_rect(fx + 6, fy + 6, fw - 12, art_h - 8, PdfColor::rgb(248, 250, 252));
            let base_y = fy + art_h - 20;
            pdf_page.draw_line(fx + 28, base_y, fx + fw - 20, base_y, PdfColor::rgb(71, 85, 105), 8);
            let bars: [(&str, i32, PdfColor); 5] = [
                ("PDF 1.4", 88, PdfColor::rgb(190, 18, 60)),
                ("SVG 1.1", 82, PdfColor::rgb(30, 58, 95)),
                ("PNG", 74, PdfColor::rgb(15, 118, 110)),
                (".dpub", 94, PdfColor::rgb(217, 119, 6)),
                ("Layout", 96, PdfColor::rgb(56, 189, 248)),
            ];
            let slot = ((fw - 64) / 5).max(20);
            let max_bh = (art_h - 46).max(24);
            for (i, (lbl, pct, col)) in bars.iter().enumerate() {
                let bx = fx + 34 + (i as i32) * slot;
                let bw = (slot - 18).max(12);
                let bh = (max_bh * pct) / 100;
                pdf_page.fill_rect(bx, base_y - bh, bw, bh, *col);
                pdf_page.draw_text(bx, base_y + 11, 7, PdfFont::HelveticaBold, PdfColor::rgb(51, 65, 85), lbl);
            }
        }
        ImageMotif::PlaceholderCross => {
            pdf_page.draw_line(fx + 4, fy + 4, fx + fw - 4, fy + art_h - 4, PdfColor::rgb(148, 163, 184), 6);
            pdf_page.draw_line(fx + fw - 4, fy + 4, fx + 4, fy + art_h - 4, PdfColor::rgb(148, 163, 184), 6);
        }
    }
}

fn draw_pdf_frame(
    pdf_page: &mut PdfPage,
    frame: &Frame,
    flow: Option<&ResolvedFrameFlow>,
    ox: i32,
    oy: i32,
) {
    let fx = ox + frame.x;
    let fy = oy + frame.y;
    let fw = frame.w.max(4);
    let fh = frame.h.max(2);

    match frame.kind {
        FrameKind::Rule => {
            let col = frame.stroke.unwrap_or(frame.text_color).to_pdf();
            let lw = (frame.stroke_width_pt.max(1) * 10).min(60);
            if fw >= fh {
                let mid_y = fy + fh / 2;
                pdf_page.draw_line(fx, mid_y, fx + fw, mid_y, col, lw);
            } else {
                let mid_x = fx + fw / 2;
                pdf_page.draw_line(mid_x, fy, mid_x, fy + fh, col, lw);
            }
        }
        FrameKind::Shape => {
            if let Some(fill) = frame.fill {
                pdf_page.fill_rect(fx, fy, fw, fh, fill.to_pdf());
            }
            if let Some(st) = frame.stroke {
                pdf_page.stroke_rect(fx, fy, fw, fh, st.to_pdf(), (frame.stroke_width_pt.max(1)) * 10);
            }
            if !frame.text.trim().is_empty() {
                let lines = flow
                    .map(|r| r.lines.as_slice())
                    .unwrap_or(&[]);
                let pt = frame.style.font_size_pt();
                let lh = frame.style.leading_pt();
                let total_h = (lines.len() as i32) * lh;
                let mut baseline_y = fy + ((fh - total_h) / 2).max(4) + pt;
                for line in lines {
                    if baseline_y > fy + fh - 2 {
                        break;
                    }
                    let tx = aligned_x(fx + 8, fw - 16, line, frame.style, frame.align);
                    pdf_page.draw_text(tx, baseline_y, pt, frame.style.pdf_font(), frame.text_color.to_pdf(), line);
                    baseline_y += lh;
                }
            }
        }
        FrameKind::PullQuote => {
            if let Some(fill) = frame.fill {
                pdf_page.fill_rect(fx, fy, fw, fh, fill.to_pdf());
            }
            let accent = frame.stroke.unwrap_or(Rgb::new(190, 18, 60)).to_pdf();
            // Thick editorial left bar
            pdf_page.fill_rect(fx, fy, 4, fh, accent);
            pdf_page.draw_text(fx + 12, fy + 20, 20, PdfFont::HelveticaBold, accent, "\"");
            let lines = flow.map(|r| r.lines.as_slice()).unwrap_or(&[]);
            let pt = frame.style.font_size_pt();
            let lh = frame.style.leading_pt();
            let mut baseline_y = fy + 24 + pt / 2;
            for line in lines {
                if baseline_y > fy + fh - 6 {
                    break;
                }
                let tx = aligned_x(fx + 18, fw - 28, line, frame.style, frame.align);
                pdf_page.draw_text(tx, baseline_y, pt, frame.style.pdf_font(), frame.text_color.to_pdf(), line);
                baseline_y += lh;
            }
        }
        FrameKind::ImagePlaceholder => {
            if let Some(fill) = frame.fill {
                pdf_page.fill_rect(fx, fy, fw, fh, fill.to_pdf());
            }
            draw_pdf_image_motif(pdf_page, fx, fy, fw, fh, frame.motif);
            if let Some(st) = frame.stroke {
                pdf_page.stroke_rect(fx, fy, fw, fh, st.to_pdf(), (frame.stroke_width_pt.max(1)) * 8);
            }
            if !frame.text.trim().is_empty() {
                pdf_page.fill_rect(fx + 1, fy + fh - 20, fw - 2, 19, PdfColor::rgb(241, 245, 249));
                pdf_page.draw_text(
                    fx + 8,
                    fy + fh - 7,
                    7,
                    PdfFont::HelveticaBold,
                    frame.text_color.to_pdf(),
                    &frame.text,
                );
            }
        }
        FrameKind::Text => {
            if let Some(fill) = frame.fill {
                pdf_page.fill_rect(fx, fy, fw, fh, fill.to_pdf());
            }
            if let Some(st) = frame.stroke {
                pdf_page.stroke_rect(fx, fy, fw, fh, st.to_pdf(), (frame.stroke_width_pt.max(1)) * 6);
            }
            let lines = flow.map(|r| r.lines.as_slice()).unwrap_or(&[]);
            let pt = frame.style.font_size_pt();
            let lh = frame.style.leading_pt();
            let mut baseline_y = fy + 6 + pt;
            for line in lines {
                if baseline_y > fy + fh - 3 {
                    break;
                }
                if !line.is_empty() {
                    let tx = aligned_x(fx + 8, fw - 16, line, frame.style, frame.align);
                    pdf_page.draw_text(
                        tx,
                        baseline_y,
                        pt,
                        frame.style.pdf_font(),
                        frame.text_color.to_pdf(),
                        line,
                    );
                }
                baseline_y += lh;
            }
        }
    }
}

fn aligned_x(left: i32, avail_w: i32, line: &str, style: TextStyle, align: TextAlign) -> i32 {
    let est_w = estimate_text_width_pt(line, style);
    match align {
        TextAlign::Left => left,
        TextAlign::Center => left + ((avail_w - est_w) / 2).max(0),
        TextAlign::Right => left + (avail_w - est_w).max(0),
    }
}

/// Export the entire multi-page publication as a standards-compliant PDF 1.4 byte stream.
pub fn export_pdf(pub_doc: &Publication) -> Vec<u8> {
    let mut doc = PdfDoc::new(&pub_doc.title);
    doc.author = pub_doc.author.clone();
    let (pw, ph) = pub_doc.page_size_pt();
    let flows = pub_doc.resolve_all_flows();
    let pad = if pub_doc.guides.show_crop_marks {
        CROP_PAD_PT
    } else {
        0
    };

    for (pi, page) in pub_doc.pages.iter().enumerate() {
        let mut pdf_page = PdfPage::new(pw + pad * 2, ph + pad * 2);
        // Paper sheet fill
        pdf_page.fill_rect(pad, pad, pw, ph, page.paper_color.to_pdf());
        if pad > 0 {
            draw_pdf_crop_marks(&mut pdf_page, pad, pad, pw, ph, pub_doc.guides.bleed, pi + 1);
        }
        draw_pdf_master(&mut pdf_page, &pub_doc.master, &pub_doc.guides, pad, pad, pw, ph, pi);
        for frame in &page.frames {
            let flow = Publication::flow_for(&flows, frame.id);
            draw_pdf_frame(&mut pdf_page, frame, flow, pad, pad);
        }
        doc.add_page(pdf_page);
    }
    doc.finish()
}

// ============================================================================
// 2. Standards-Compliant SVG 1.1 Export (Current Page or Facing Spread)
// ============================================================================

fn svg_draw_page(
    w: &mut XmlWriter,
    pub_doc: &Publication,
    page_idx: usize,
    flows: &[ResolvedFrameFlow],
    ox: i32,
    oy: i32,
) {
    let page = &pub_doc.pages[page_idx];
    let (pw, ph) = pub_doc.page_size_pt();
    let is_left = Publication::is_verso_page(page_idx);

    let ox_s = format!("{ox}");
    let oy_s = format!("{oy}");
    let pw_s = format!("{pw}");
    let ph_s = format!("{ph}");
    let bg_hex = page.paper_color.to_hex();

    w.open("g", &[("id", &format!("page-{}", page_idx + 1))]);
    w.empty(
        "rect",
        &[
            ("x", &ox_s),
            ("y", &oy_s),
            ("width", &pw_s),
            ("height", &ph_s),
            ("fill", &bg_hex),
            ("stroke", "#CBD5E1"),
            ("stroke-width", "1"),
        ],
    );

    // Optional margin & column guides
    if pub_doc.guides.show_guides {
        let cols = pub_doc.guides.column_rects(pw, ph, is_left);
        for (cx, cy, cw, ch) in cols {
            w.empty(
                "rect",
                &[
                    ("x", &format!("{}", ox + cx)),
                    ("y", &format!("{}", oy + cy)),
                    ("width", &format!("{cw}")),
                    ("height", &format!("{ch}")),
                    ("fill", "none"),
                    ("stroke", "#38BDF8"),
                    ("stroke-width", "0.75"),
                    ("stroke-dasharray", "4 3"),
                    ("opacity", "0.65"),
                ],
            );
        }
    }

    // Master Page
    if pub_doc.master.enabled {
        let (mx, _, mw, _) = pub_doc.guides.margin_box(pw, ph, is_left);
        let tc = pub_doc.master.text_color.to_hex();
        let ac = pub_doc.master.accent_color.to_hex();
        let folio = pub_doc.master.folio_label(page_idx);

        if !pub_doc.master.header_text.is_empty() {
            w.elem_text(
                "text",
                &[
                    ("x", &format!("{}", ox + mx)),
                    ("y", &format!("{}", oy + 24)),
                    ("font-family", "Helvetica, Arial, sans-serif"),
                    ("font-size", "8"),
                    ("font-weight", "bold"),
                    ("fill", &tc),
                ],
                &pub_doc.master.header_text,
            );
        }
        if pub_doc.master.show_folio {
            w.elem_text(
                "text",
                &[
                    ("x", &format!("{}", ox + mx + mw)),
                    ("y", &format!("{}", oy + 24)),
                    ("text-anchor", "end"),
                    ("font-family", "Helvetica, Arial, sans-serif"),
                    ("font-size", "8"),
                    ("font-weight", "bold"),
                    ("fill", &ac),
                ],
                &folio,
            );
        }
        w.empty(
            "line",
            &[
                ("x1", &format!("{}", ox + mx)),
                ("y1", &format!("{}", oy + 31)),
                ("x2", &format!("{}", ox + mx + mw)),
                ("y2", &format!("{}", oy + 31)),
                ("stroke", &ac),
                ("stroke-width", "0.8"),
            ],
        );
        w.empty(
            "line",
            &[
                ("x1", &format!("{}", ox + mx)),
                ("y1", &format!("{}", oy + ph - 32)),
                ("x2", &format!("{}", ox + mx + mw)),
                ("y2", &format!("{}", oy + ph - 32)),
                ("stroke", "#CBD5E1"),
                ("stroke-width", "0.7"),
            ],
        );
        if !pub_doc.master.footer_text.is_empty() {
            w.elem_text(
                "text",
                &[
                    ("x", &format!("{}", ox + mx)),
                    ("y", &format!("{}", oy + ph - 18)),
                    ("font-family", "Helvetica, Arial, sans-serif"),
                    ("font-size", "8"),
                    ("fill", &tc),
                ],
                &pub_doc.master.footer_text,
            );
        }
        if pub_doc.master.show_folio {
            w.elem_text(
                "text",
                &[
                    ("x", &format!("{}", ox + mx + mw)),
                    ("y", &format!("{}", oy + ph - 18)),
                    ("text-anchor", "end"),
                    ("font-family", "Helvetica, Arial, sans-serif"),
                    ("font-size", "8"),
                    ("font-weight", "bold"),
                    ("fill", &ac),
                ],
                &format!("Page {}", folio),
            );
        }
    }

    // Frames in Z-order
    for frame in &page.frames {
        let fx = ox + frame.x;
        let fy = oy + frame.y;
        let fw = frame.w.max(4);
        let fh = frame.h.max(2);
        let flow = Publication::flow_for(flows, frame.id);

        match frame.kind {
            FrameKind::Rule => {
                let col = frame.stroke.unwrap_or(frame.text_color).to_hex();
                let sw = format!("{}", frame.stroke_width_pt.max(1));
                if fw >= fh {
                    let my = fy + fh / 2;
                    w.empty(
                        "line",
                        &[
                            ("x1", &format!("{fx}")),
                            ("y1", &format!("{my}")),
                            ("x2", &format!("{}", fx + fw)),
                            ("y2", &format!("{my}")),
                            ("stroke", &col),
                            ("stroke-width", &sw),
                        ],
                    );
                } else {
                    let mx = fx + fw / 2;
                    w.empty(
                        "line",
                        &[
                            ("x1", &format!("{mx}")),
                            ("y1", &format!("{fy}")),
                            ("x2", &format!("{mx}")),
                            ("y2", &format!("{}", fy + fh)),
                            ("stroke", &col),
                            ("stroke-width", &sw),
                        ],
                    );
                }
            }
            FrameKind::Shape => {
                let fill = frame.fill.map(|c| c.to_hex()).unwrap_or_else(|| String::from("none"));
                let stroke = frame.stroke.map(|c| c.to_hex()).unwrap_or_else(|| String::from("none"));
                w.empty(
                    "rect",
                    &[
                        ("x", &format!("{fx}")),
                        ("y", &format!("{fy}")),
                        ("width", &format!("{fw}")),
                        ("height", &format!("{fh}")),
                        ("fill", &fill),
                        ("stroke", &stroke),
                        ("stroke-width", &format!("{}", frame.stroke_width_pt.max(1))),
                    ],
                );
                if let Some(fl) = flow {
                    svg_draw_text_lines(w, fx + 8, fy, fw - 16, fh, frame, &fl.lines, true);
                }
            }
            FrameKind::PullQuote => {
                let fill = frame.fill.map(|c| c.to_hex()).unwrap_or_else(|| String::from("#F8FAFC"));
                let accent = frame.stroke.unwrap_or(Rgb::new(190, 18, 60)).to_hex();
                w.empty(
                    "rect",
                    &[
                        ("x", &format!("{fx}")),
                        ("y", &format!("{fy}")),
                        ("width", &format!("{fw}")),
                        ("height", &format!("{fh}")),
                        ("fill", &fill),
                    ],
                );
                w.empty(
                    "rect",
                    &[
                        ("x", &format!("{fx}")),
                        ("y", &format!("{fy}")),
                        ("width", "4"),
                        ("height", &format!("{fh}")),
                        ("fill", &accent),
                    ],
                );
                if let Some(fl) = flow {
                    svg_draw_text_lines(w, fx + 18, fy + 10, fw - 28, fh - 16, frame, &fl.lines, false);
                }
            }
            FrameKind::ImagePlaceholder => {
                let fill = frame.fill.map(|c| c.to_hex()).unwrap_or_else(|| String::from("#EEF2F8"));
                let stroke = frame.stroke.map(|c| c.to_hex()).unwrap_or_else(|| String::from("#1E3A5F"));
                w.empty(
                    "rect",
                    &[
                        ("x", &format!("{fx}")),
                        ("y", &format!("{fy}")),
                        ("width", &format!("{fw}")),
                        ("height", &format!("{fh}")),
                        ("fill", &fill),
                        ("stroke", &stroke),
                        ("stroke-width", "1"),
                    ],
                );
                let art_h = (fh - 22).max(20);
                match frame.motif {
                    ImageMotif::EditorialHero => {
                        w.empty(
                            "rect",
                            &[
                                ("x", &format!("{}", fx + 6)),
                                ("y", &format!("{}", fy + 6)),
                                ("width", &format!("{}", fw - 12)),
                                ("height", &format!("{}", art_h - 8)),
                                ("fill", "#121C30"),
                            ],
                        );
                        w.empty(
                            "rect",
                            &[
                                ("x", &format!("{}", fx + 22)),
                                ("y", &format!("{}", fy + 22)),
                                ("width", &format!("{}", (fw * 42) / 100)),
                                ("height", &format!("{}", (art_h * 56) / 100)),
                                ("fill", "#1E3A5F"),
                            ],
                        );
                        w.empty(
                            "rect",
                            &[
                                ("x", &format!("{}", fx + (fw * 36) / 100)),
                                ("y", &format!("{}", fy + (art_h * 26) / 100)),
                                ("width", &format!("{}", (fw * 44) / 100)),
                                ("height", &format!("{}", (art_h * 50) / 100)),
                                ("fill", "#BE123C"),
                            ],
                        );
                        w.empty(
                            "rect",
                            &[
                                ("x", &format!("{}", fx + (fw * 56) / 100)),
                                ("y", &format!("{}", fy + 20)),
                                ("width", &format!("{}", (fw * 28) / 100)),
                                ("height", &format!("{}", (art_h * 32) / 100)),
                                ("fill", "#D97706"),
                            ],
                        );
                    }
                    ImageMotif::GridDiagram => {
                        let sw = (fw - 48).max(80);
                        let hw = sw / 2;
                        let sx = fx + 24;
                        let sy = fy + 16;
                        let sh = (art_h - 28).max(36);
                        w.empty("rect", &[("x", &format!("{sx}")), ("y", &format!("{sy}")), ("width", &format!("{}", hw - 2)), ("height", &format!("{sh}")), ("fill", "#FFFFFF"), ("stroke", "#1E3A5F"), ("stroke-width", "1")]);
                        w.empty("rect", &[("x", &format!("{}", sx + hw + 2)), ("y", &format!("{sy}")), ("width", &format!("{}", hw - 2)), ("height", &format!("{sh}")), ("fill", "#FFFFFF"), ("stroke", "#1E3A5F"), ("stroke-width", "1")]);
                        w.empty("line", &[("x1", &format!("{}", sx + hw)), ("y1", &format!("{}", sy - 4)), ("x2", &format!("{}", sx + hw)), ("y2", &format!("{}", sy + sh + 4)), ("stroke", "#BE123C"), ("stroke-width", "1.5")]);
                    }
                    ImageMotif::BarChart => {
                        let base_y = fy + art_h - 18;
                        let slot = ((fw - 60) / 5).max(18);
                        let max_bh = (art_h - 42).max(20);
                        for (i, &(pct, col)) in [(88, "#BE123C"), (82, "#1E3A5F"), (74, "#0F766E"), (94, "#D97706"), (96, "#38BDF8")].iter().enumerate() {
                            let bx = fx + 32 + (i as i32) * slot;
                            let bw = (slot - 16).max(10);
                            let bh = (max_bh * pct) / 100;
                            w.empty("rect", &[("x", &format!("{bx}")), ("y", &format!("{}", base_y - bh)), ("width", &format!("{bw}")), ("height", &format!("{bh}")), ("fill", col)]);
                        }
                    }
                    ImageMotif::PlaceholderCross => {
                        w.empty("line", &[("x1", &format!("{fx}")), ("y1", &format!("{fy}")), ("x2", &format!("{}", fx + fw)), ("y2", &format!("{}", fy + art_h)), ("stroke", "#94A3B8"), ("stroke-width", "1")]);
                        w.empty("line", &[("x1", &format!("{}", fx + fw)), ("y1", &format!("{fy}")), ("x2", &format!("{fx}")), ("y2", &format!("{}", fy + art_h)), ("stroke", "#94A3B8"), ("stroke-width", "1")]);
                    }
                }
                if !frame.text.trim().is_empty() {
                    w.empty(
                        "rect",
                        &[
                            ("x", &format!("{}", fx + 1)),
                            ("y", &format!("{}", fy + fh - 20)),
                            ("width", &format!("{}", fw - 2)),
                            ("height", "19"),
                            ("fill", "#F1F5F9"),
                        ],
                    );
                    w.elem_text(
                        "text",
                        &[
                            ("x", &format!("{}", fx + 8)),
                            ("y", &format!("{}", fy + fh - 7)),
                            ("font-family", "Helvetica, Arial, sans-serif"),
                            ("font-size", "7"),
                            ("font-weight", "bold"),
                            ("fill", &frame.text_color.to_hex()),
                        ],
                        &frame.text,
                    );
                }
            }
            FrameKind::Text => {
                if frame.fill.is_some() || frame.stroke.is_some() {
                    let fill = frame.fill.map(|c| c.to_hex()).unwrap_or_else(|| String::from("none"));
                    let stroke = frame.stroke.map(|c| c.to_hex()).unwrap_or_else(|| String::from("none"));
                    w.empty(
                        "rect",
                        &[
                            ("x", &format!("{fx}")),
                            ("y", &format!("{fy}")),
                            ("width", &format!("{fw}")),
                            ("height", &format!("{fh}")),
                            ("fill", &fill),
                            ("stroke", &stroke),
                            ("stroke-width", "0.7"),
                        ],
                    );
                }
                if let Some(fl) = flow {
                    svg_draw_text_lines(w, fx + 8, fy + 4, fw - 16, fh - 8, frame, &fl.lines, false);
                }
            }
        }
    }

    w.close("g");
}

fn svg_draw_text_lines(
    w: &mut XmlWriter,
    x: i32,
    y: i32,
    avail_w: i32,
    avail_h: i32,
    frame: &Frame,
    lines: &[String],
    vcenter: bool,
) {
    let pt = frame.style.font_size_pt();
    let lh = frame.style.leading_pt();
    let total_h = (lines.len() as i32) * lh;
    let mut baseline_y = if vcenter {
        y + ((avail_h - total_h) / 2).max(2) + pt
    } else {
        y + pt + 2
    };
    let anchor_x = match frame.align {
        TextAlign::Left => x,
        TextAlign::Center => x + avail_w / 2,
        TextAlign::Right => x + avail_w,
    };
    let weight = if frame.style.is_bold() { "bold" } else { "normal" };
    let fstyle = if frame.style.is_italic() { "italic" } else { "normal" };
    let fill = frame.text_color.to_hex();

    for line in lines {
        if baseline_y > y + avail_h {
            break;
        }
        if !line.is_empty() {
            w.elem_text(
                "text",
                &[
                    ("x", &format!("{anchor_x}")),
                    ("y", &format!("{baseline_y}")),
                    ("text-anchor", frame.align.svg_anchor()),
                    ("font-family", "Helvetica, Arial, sans-serif"),
                    ("font-size", &format!("{pt}")),
                    ("font-weight", weight),
                    ("font-style", fstyle),
                    ("fill", &fill),
                ],
                line,
            );
        }
        baseline_y += lh;
    }
}

/// Export the current page or facing-page spread as a clean SVG 1.1 document.
pub fn export_svg(pub_doc: &Publication, current_page: usize, view_mode: ViewMode) -> Vec<u8> {
    let indices = pub_doc.spread_indices(current_page, view_mode);
    let (pw, ph) = pub_doc.page_size_pt();
    let pad = if pub_doc.guides.show_crop_marks {
        CROP_PAD_PT
    } else {
        16
    };
    let count = indices.len().max(1) as i32;
    let total_w = pw * count + pad * 2;
    let total_h = ph + pad * 2;
    let flows = pub_doc.resolve_all_flows();

    let mut w = XmlWriter::with_decl();
    w.open(
        "svg",
        &[
            ("xmlns", "http://www.w3.org/2000/svg"),
            ("version", "1.1"),
            ("width", &format!("{total_w}")),
            ("height", &format!("{total_h}")),
            ("viewBox", &format!("0 0 {total_w} {total_h}")),
        ],
    );
    w.elem_text("title", &[], &pub_doc.title);
    // Subtle dark pasteboard backdrop
    w.empty(
        "rect",
        &[
            ("x", "0"),
            ("y", "0"),
            ("width", &format!("{total_w}")),
            ("height", &format!("{total_h}")),
            ("fill", "#181F2E"),
        ],
    );

    for (slot, &pi) in indices.iter().enumerate() {
        let ox = pad + (slot as i32) * pw;
        svg_draw_page(&mut w, pub_doc, pi, &flows, ox, pad);
    }

    // Center spine crease for 2-page facing spread
    if indices.len() == 2 {
        let sx = pad + pw;
        w.empty(
            "line",
            &[
                ("x1", &format!("{sx}")),
                ("y1", &format!("{pad}")),
                ("x2", &format!("{sx}")),
                ("y2", &format!("{}", pad + ph)),
                ("stroke", "#475569"),
                ("stroke-width", "1.5"),
            ],
        );
    }

    // Optional crop marks around outer trim box
    if pub_doc.guides.show_crop_marks {
        let tw = pw * count;
        let gap = 4;
        let len = 14;
        for &(x1, y1, x2, y2) in &[
            (pad - gap - len, pad, pad - gap, pad),
            (pad, pad - gap - len, pad, pad - gap),
            (pad + tw + gap, pad, pad + tw + gap + len, pad),
            (pad + tw, pad - gap - len, pad + tw, pad - gap),
            (pad - gap - len, pad + ph, pad - gap, pad + ph),
            (pad, pad + ph + gap, pad, pad + ph + gap + len),
            (pad + tw + gap, pad + ph, pad + tw + gap + len, pad + ph),
            (pad + tw, pad + ph + gap, pad + tw, pad + ph + gap + len),
        ] {
            w.empty(
                "line",
                &[
                    ("x1", &format!("{x1}")),
                    ("y1", &format!("{y1}")),
                    ("x2", &format!("{x2}")),
                    ("y2", &format!("{y2}")),
                    ("stroke", "#F8FAFC"),
                    ("stroke-width", "0.8"),
                ],
            );
        }
    }

    w.close("svg");
    w.finish_bytes()
}

// ============================================================================
// 3. Pure-Integer PNG Preview Renderer (Single Page or Facing Spread)
// ============================================================================

fn img_fill_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, col: Rgb) {
    let x0 = x.max(0).min(img.width as i32);
    let y0 = y.max(0).min(img.height as i32);
    let x1 = (x + w).max(0).min(img.width as i32);
    let y1 = (y + h).max(0).min(img.height as i32);
    let px = col.to_rgba(255);
    for py in y0..y1 {
        let row = (py as usize) * (img.width as usize);
        for px_x in x0..x1 {
            img.pixels[row + (px_x as usize)] = px;
        }
    }
}

fn img_stroke_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, col: Rgb, t: i32) {
    let th = t.max(1);
    img_fill_rect(img, x, y, w, th, col);
    img_fill_rect(img, x, y + h - th, w, th, col);
    img_fill_rect(img, x, y, th, h, col);
    img_fill_rect(img, x + w - th, y, th, h, col);
}

fn img_dashed_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, col: Rgb) {
    let px = col.to_rgba(255);
    let mut cx = x;
    while cx < x + w {
        if ((cx - x) / 4) % 2 == 0 {
            if cx >= 0 && cx < img.width as i32 {
                if y >= 0 && y < img.height as i32 {
                    img.set(cx as u32, y as u32, px);
                }
                if y + h - 1 >= 0 && y + h - 1 < img.height as i32 {
                    img.set(cx as u32, (y + h - 1) as u32, px);
                }
            }
        }
        cx += 1;
    }
    let mut cy = y;
    while cy < y + h {
        if ((cy - y) / 4) % 2 == 0 {
            if cy >= 0 && cy < img.height as i32 {
                if x >= 0 && x < img.width as i32 {
                    img.set(x as u32, cy as u32, px);
                }
                if x + w - 1 >= 0 && x + w - 1 < img.width as i32 {
                    img.set((x + w - 1) as u32, cy as u32, px);
                }
            }
        }
        cy += 1;
    }
}

fn img_draw_line(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, col: Rgb) {
    let px = col.to_rgba(255);
    let mut cx = x0;
    let mut cy = y0;
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..4096 {
        if cx >= 0 && cx < img.width as i32 && cy >= 0 && cy < img.height as i32 {
            img.set(cx as u32, cy as u32, px);
        }
        if cx == x1 && cy == y1 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            err += dx;
            cy += sy;
        }
    }
}

fn img_draw_text(
    img: &mut RgbaImage,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    scale: i32,
    bold: bool,
    col: Rgb,
    text: &str,
    clip_right: i32,
    clip_bottom: i32,
) {
    let sc = scale.clamp(1, 3);
    let adv = if sc == 1 { 6 } else { 8 * sc };
    let px = col.to_rgba(255);
    let mut cx = x;
    for ch in text.chars() {
        if cx + adv > clip_right {
            break;
        }
        let b = if (ch as u32) >= 0x20 && (ch as u32) <= 0x7E {
            ch as u8
        } else {
            b'?'
        };
        let glyph = font.glyph(b);
        for row in 0..16i32 {
            let bits = glyph[row as usize];
            if bits == 0 {
                continue;
            }
            for col_i in 0..8i32 {
                if (bits & (1u8 << (7 - col_i))) != 0 {
                    let gx = if sc == 1 {
                        cx + (col_i * 6) / 8
                    } else {
                        cx + col_i * sc
                    };
                    let gy = if sc == 1 {
                        y + (row * 10) / 16
                    } else {
                        y + row * sc
                    };
                    let sw = if bold { sc + 1 } else { sc };
                    for dy in 0..sc {
                        let py = gy + dy;
                        if py < 0 || py >= clip_bottom || py >= img.height as i32 {
                            continue;
                        }
                        for dx in 0..sw {
                            let px_x = gx + dx;
                            if px_x >= 0 && px_x < clip_right && px_x < img.width as i32 {
                                img.set(px_x as u32, py as u32, px);
                            }
                        }
                    }
                }
            }
        }
        cx += adv;
    }
}

fn png_render_page(
    img: &mut RgbaImage,
    font: &Font8x16<'_>,
    pub_doc: &Publication,
    page_idx: usize,
    flows: &[ResolvedFrameFlow],
    ox: i32,
    oy: i32,
) {
    let page = &pub_doc.pages[page_idx];
    let (pw, ph) = pub_doc.page_size_pt();
    let is_left = Publication::is_verso_page(page_idx);

    img_fill_rect(img, ox, oy, pw, ph, page.paper_color);
    img_stroke_rect(img, ox, oy, pw, ph, Rgb::new(203, 213, 225), 1);

    if pub_doc.guides.show_guides {
        for (cx, cy, cw, ch) in pub_doc.guides.column_rects(pw, ph, is_left) {
            img_dashed_rect(img, ox + cx, oy + cy, cw, ch, Rgb::new(56, 189, 248));
        }
    }

    if pub_doc.master.enabled {
        let (mx, _, mw, _) = pub_doc.guides.margin_box(pw, ph, is_left);
        let folio = pub_doc.master.folio_label(page_idx);
        img_draw_text(
            img,
            font,
            ox + mx,
            oy + 16,
            1,
            true,
            pub_doc.master.text_color,
            &pub_doc.master.header_text,
            ox + mx + mw - 24,
            oy + 30,
        );
        if pub_doc.master.show_folio {
            img_draw_text(
                img,
                font,
                ox + mx + mw - 16,
                oy + 16,
                1,
                true,
                pub_doc.master.accent_color,
                &folio,
                ox + mx + mw,
                oy + 30,
            );
        }
        img_fill_rect(img, ox + mx, oy + 31, mw, 1, pub_doc.master.accent_color);
        img_fill_rect(img, ox + mx, oy + ph - 32, mw, 1, Rgb::new(203, 213, 225));
        img_draw_text(
            img,
            font,
            ox + mx,
            oy + ph - 25,
            1,
            false,
            pub_doc.master.text_color,
            &pub_doc.master.footer_text,
            ox + mx + mw - 44,
            oy + ph - 6,
        );
        if pub_doc.master.show_folio {
            let flbl = format!("P.{}", folio);
            img_draw_text(
                img,
                font,
                ox + mx + mw - 32,
                oy + ph - 25,
                1,
                true,
                pub_doc.master.accent_color,
                &flbl,
                ox + mx + mw,
                oy + ph - 6,
            );
        }
    }

    for frame in &page.frames {
        let fx = ox + frame.x;
        let fy = oy + frame.y;
        let fw = frame.w.max(4);
        let fh = frame.h.max(2);
        let flow = Publication::flow_for(flows, frame.id);

        match frame.kind {
            FrameKind::Rule => {
                let col = frame.stroke.unwrap_or(frame.text_color);
                let t = frame.stroke_width_pt.max(1);
                if fw >= fh {
                    img_fill_rect(img, fx, fy + fh / 2, fw, t, col);
                } else {
                    img_fill_rect(img, fx + fw / 2, fy, t, fh, col);
                }
            }
            FrameKind::Shape => {
                if let Some(fill) = frame.fill {
                    img_fill_rect(img, fx, fy, fw, fh, fill);
                }
                if let Some(st) = frame.stroke {
                    img_stroke_rect(img, fx, fy, fw, fh, st, frame.stroke_width_pt.max(1));
                }
                if let Some(fl) = flow {
                    png_draw_lines(img, font, fx + 8, fy, fw - 16, fh, frame, &fl.lines, true);
                }
            }
            FrameKind::PullQuote => {
                if let Some(fill) = frame.fill {
                    img_fill_rect(img, fx, fy, fw, fh, fill);
                }
                let acc = frame.stroke.unwrap_or(Rgb::new(190, 18, 60));
                img_fill_rect(img, fx, fy, 4, fh, acc);
                if let Some(fl) = flow {
                    png_draw_lines(img, font, fx + 16, fy + 10, fw - 24, fh - 16, frame, &fl.lines, false);
                }
            }
            FrameKind::ImagePlaceholder => {
                if let Some(fill) = frame.fill {
                    img_fill_rect(img, fx, fy, fw, fh, fill);
                }
                let art_h = (fh - 22).max(20);
                match frame.motif {
                    ImageMotif::EditorialHero => {
                        img_fill_rect(img, fx + 6, fy + 6, fw - 12, art_h - 8, Rgb::new(18, 28, 48));
                        img_fill_rect(img, fx + 22, fy + 22, (fw * 42) / 100, (art_h * 56) / 100, Rgb::new(30, 58, 95));
                        img_fill_rect(img, fx + (fw * 36) / 100, fy + (art_h * 26) / 100, (fw * 44) / 100, (art_h * 50) / 100, Rgb::new(190, 18, 60));
                        img_fill_rect(img, fx + (fw * 56) / 100, fy + 20, (fw * 28) / 100, (art_h * 32) / 100, Rgb::new(217, 119, 6));
                        img_stroke_rect(img, fx + 14, fy + 14, fw - 28, art_h - 24, Rgb::new(148, 163, 184), 1);
                    }
                    ImageMotif::GridDiagram => {
                        let sw = (fw - 48).max(80);
                        let hw = sw / 2;
                        let sx = fx + 24;
                        let sy = fy + 16;
                        let sh = (art_h - 28).max(36);
                        img_fill_rect(img, sx, sy, hw - 2, sh, Rgb::new(255, 255, 255));
                        img_fill_rect(img, sx + hw + 2, sy, hw - 2, sh, Rgb::new(255, 255, 255));
                        img_stroke_rect(img, sx, sy, hw - 2, sh, Rgb::new(30, 58, 95), 1);
                        img_stroke_rect(img, sx + hw + 2, sy, hw - 2, sh, Rgb::new(30, 58, 95), 1);
                        img_fill_rect(img, sx + hw - 1, sy - 4, 2, sh + 8, Rgb::new(190, 18, 60));
                    }
                    ImageMotif::BarChart => {
                        let base_y = fy + art_h - 18;
                        let slot = ((fw - 60) / 5).max(18);
                        let max_bh = (art_h - 42).max(20);
                        let cols = [
                            (88, Rgb::new(190, 18, 60)),
                            (82, Rgb::new(30, 58, 95)),
                            (74, Rgb::new(15, 118, 110)),
                            (94, Rgb::new(217, 119, 6)),
                            (96, Rgb::new(56, 189, 248)),
                        ];
                        for (i, &(pct, c)) in cols.iter().enumerate() {
                            let bx = fx + 32 + (i as i32) * slot;
                            let bw = (slot - 16).max(10);
                            let bh = (max_bh * pct) / 100;
                            img_fill_rect(img, bx, base_y - bh, bw, bh, c);
                        }
                    }
                    ImageMotif::PlaceholderCross => {
                        img_draw_line(img, fx + 4, fy + 4, fx + fw - 4, fy + art_h - 4, Rgb::new(148, 163, 184));
                        img_draw_line(img, fx + fw - 4, fy + 4, fx + 4, fy + art_h - 4, Rgb::new(148, 163, 184));
                    }
                }
                if let Some(st) = frame.stroke {
                    img_stroke_rect(img, fx, fy, fw, fh, st, frame.stroke_width_pt.max(1));
                }
                if !frame.text.trim().is_empty() {
                    img_fill_rect(img, fx + 1, fy + fh - 20, fw - 2, 19, Rgb::new(241, 245, 249));
                    img_draw_text(
                        img,
                        font,
                        fx + 8,
                        fy + fh - 16,
                        1,
                        true,
                        frame.text_color,
                        &frame.text,
                        fx + fw - 6,
                        fy + fh - 2,
                    );
                }
            }
            FrameKind::Text => {
                if let Some(fill) = frame.fill {
                    img_fill_rect(img, fx, fy, fw, fh, fill);
                }
                if let Some(st) = frame.stroke {
                    img_stroke_rect(img, fx, fy, fw, fh, st, 1);
                }
                if let Some(fl) = flow {
                    png_draw_lines(img, font, fx + 8, fy + 6, fw - 16, fh - 10, frame, &fl.lines, false);
                }
            }
        }
    }
}

fn png_draw_lines(
    img: &mut RgbaImage,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    avail_w: i32,
    avail_h: i32,
    frame: &Frame,
    lines: &[String],
    vcenter: bool,
) {
    let sc = match frame.style {
        TextStyle::Display => 2,
        TextStyle::Heading => 2,
        _ => 1,
    };
    let adv = if sc == 1 { 6 } else { 8 * sc };
    let lh = frame.style.leading_pt().max(if sc == 1 { 12 } else { 22 });
    let total_h = (lines.len() as i32) * lh;
    let mut cy = if vcenter {
        y + ((avail_h - total_h) / 2).max(2)
    } else {
        y
    };
    for line in lines {
        if cy + 8 > y + avail_h {
            break;
        }
        let lw = (line.chars().count() as i32) * adv;
        let lx = match frame.align {
            TextAlign::Left => x,
            TextAlign::Center => x + ((avail_w - lw) / 2).max(0),
            TextAlign::Right => x + (avail_w - lw).max(0),
        };
        img_draw_text(
            img,
            font,
            lx,
            cy,
            sc,
            frame.style.is_bold(),
            frame.text_color,
            line,
            x + avail_w,
            y + avail_h,
        );
        cy += lh;
    }
}

/// Render current page or facing spread to an RGBA PNG image buffer.
pub fn export_png(pub_doc: &Publication, current_page: usize, view_mode: ViewMode) -> Vec<u8> {
    let indices = pub_doc.spread_indices(current_page, view_mode);
    let (pw, ph) = pub_doc.page_size_pt();
    let pad = 16i32;
    let count = indices.len().max(1) as i32;
    let w = (pw * count + pad * 2).min(2048) as u32;
    let h = (ph + pad * 2).min(2048) as u32;
    let mut img = RgbaImage::new(w, h, Rgb::new(24, 31, 46).to_rgba(255))
        .expect("PNG dimensions within MAX_IMAGE_DIM");
    let font = Font8x16::embedded();
    let flows = pub_doc.resolve_all_flows();

    for (slot, &pi) in indices.iter().enumerate() {
        let ox = pad + (slot as i32) * pw;
        png_render_page(&mut img, &font, pub_doc, pi, &flows, ox, pad);
    }
    if indices.len() == 2 {
        img_fill_rect(&mut img, pad + pw - 1, pad, 2, ph, Rgb::new(71, 85, 105));
    }
    encode_png(&img)
}

// ============================================================================
// 4. Lossless `.dpub` JSON Layout Format (Serialize & Parse, pure no_std)
// ============================================================================

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_opt_rgb(out: &mut String, c: Option<Rgb>) {
    match c {
        Some(rgb) => push_json_str(out, &rgb.to_hex()),
        None => out.push_str("null"),
    }
}

/// Serialize a `Publication` into clean, human-readable `.dpub` JSON.
pub fn serialize_dpub(pub_doc: &Publication) -> Vec<u8> {
    let mut s = String::with_capacity(4096);
    s.push_str("{\n  \"format\": \"designstudio-dpub\",\n  \"version\": 1,\n");
    s.push_str("  \"title\": ");
    push_json_str(&mut s, &pub_doc.title);
    s.push_str(",\n  \"author\": ");
    push_json_str(&mut s, &pub_doc.author);
    s.push_str(",\n  \"preset\": ");
    push_json_str(&mut s, pub_doc.preset.name());
    s.push_str(&format!(",\n  \"next_id\": {},\n", pub_doc.next_id));

    let g = &pub_doc.guides;
    s.push_str(&format!(
        "  \"guides\": {{\"columns\": {}, \"margin_top\": {}, \"margin_bottom\": {}, \"margin_inner\": {}, \"margin_outer\": {}, \"gutter\": {}, \"bleed\": {}, \"show_guides\": {}, \"show_crop_marks\": {}}},\n",
        g.columns,
        g.margin_top,
        g.margin_bottom,
        g.margin_inner,
        g.margin_outer,
        g.gutter,
        g.bleed,
        g.show_guides,
        g.show_crop_marks
    ));

    let m = &pub_doc.master;
    s.push_str("  \"master\": {\"enabled\": ");
    s.push_str(if m.enabled { "true" } else { "false" });
    s.push_str(", \"header_text\": ");
    push_json_str(&mut s, &m.header_text);
    s.push_str(", \"footer_text\": ");
    push_json_str(&mut s, &m.footer_text);
    s.push_str(", \"show_folio\": ");
    s.push_str(if m.show_folio { "true" } else { "false" });
    s.push_str(", \"accent_color\": ");
    push_json_str(&mut s, &m.accent_color.to_hex());
    s.push_str(", \"text_color\": ");
    push_json_str(&mut s, &m.text_color.to_hex());
    s.push_str("},\n  \"pages\": [\n");

    for (pi, page) in pub_doc.pages.iter().enumerate() {
        s.push_str("    {\"id\": ");
        s.push_str(&format!("{}", page.id));
        s.push_str(", \"label\": ");
        push_json_str(&mut s, &page.label);
        s.push_str(", \"paper_color\": ");
        push_json_str(&mut s, &page.paper_color.to_hex());
        s.push_str(", \"frames\": [\n");
        for (fi, f) in page.frames.iter().enumerate() {
            s.push_str("      {\"id\": ");
            s.push_str(&format!("{}", f.id));
            s.push_str(", \"kind\": ");
            push_json_str(&mut s, f.kind.name());
            s.push_str(&format!(
                ", \"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \"text\": ",
                f.x, f.y, f.w, f.h
            ));
            push_json_str(&mut s, &f.text);
            s.push_str(", \"style\": ");
            push_json_str(&mut s, f.style.name());
            s.push_str(", \"align\": ");
            push_json_str(&mut s, f.align.name());
            s.push_str(", \"fill\": ");
            push_opt_rgb(&mut s, f.fill);
            s.push_str(", \"stroke\": ");
            push_opt_rgb(&mut s, f.stroke);
            s.push_str(", \"text_color\": ");
            push_json_str(&mut s, &f.text_color.to_hex());
            s.push_str(&format!(", \"stroke_width_pt\": {}, \"next_frame_id\": ", f.stroke_width_pt));
            match f.next_frame_id {
                Some(nid) => s.push_str(&format!("{nid}")),
                None => s.push_str("null"),
            }
            s.push_str(", \"motif\": ");
            push_json_str(&mut s, f.motif.name());
            s.push('}');
            if fi + 1 < page.frames.len() {
                s.push(',');
            }
            s.push('\n');
        }
        s.push_str("    ]}");
        if pi + 1 < pub_doc.pages.len() {
            s.push(',');
        }
        s.push('\n');
    }
    s.push_str("  ]\n}\n");
    s.into_bytes()
}

// --- Lightweight Stack-Safe Pure-Rust JSON Parser for `.dpub` ---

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
    fn field(&self, k: &str) -> Option<&JVal> {
        if let Self::Obj(pairs) = self {
            pairs.iter().find(|(key, _)| key == k).map(|(_, v)| v)
        } else {
            None
        }
    }

    fn as_str(&self) -> Option<&str> {
        if let Self::Str(s) = self {
            Some(s.as_str())
        } else {
            None
        }
    }

    fn as_i32(&self) -> Option<i32> {
        if let Self::Num(n) = self {
            Some(*n as i32)
        } else {
            None
        }
    }

    fn as_u32(&self) -> Option<u32> {
        if let Self::Num(n) = self {
            if *n >= 0 {
                Some(*n as u32)
            } else {
                None
            }
        } else {
            None
        }
    }

    fn as_bool(&self) -> Option<bool> {
        if let Self::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }

    fn as_arr(&self) -> Option<&[JVal]> {
        if let Self::Arr(a) = self {
            Some(a.as_slice())
        } else {
            None
        }
    }
}

struct JParser<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> JParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.b.len() && matches!(self.b[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn parse_val(&mut self, depth: usize) -> Result<JVal, String> {
        if depth > 16 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        if self.pos >= self.b.len() {
            return Err(String::from("Unexpected EOF in JSON"));
        }
        match self.b[self.pos] {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => self.parse_str().map(JVal::Str),
            b't' => {
                if self.b[self.pos..].starts_with(b"true") {
                    self.pos += 4;
                    Ok(JVal::Bool(true))
                } else {
                    Err(String::from("Invalid true literal"))
                }
            }
            b'f' => {
                if self.b[self.pos..].starts_with(b"false") {
                    self.pos += 5;
                    Ok(JVal::Bool(false))
                } else {
                    Err(String::from("Invalid false literal"))
                }
            }
            b'n' => {
                if self.b[self.pos..].starts_with(b"null") {
                    self.pos += 4;
                    Ok(JVal::Null)
                } else {
                    Err(String::from("Invalid null literal"))
                }
            }
            b'-' | b'0'..=b'9' => self.parse_num().map(JVal::Num),
            _ => Err(format!("Unexpected token at byte {}", self.pos)),
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.b.get(self.pos) != Some(&b'"') {
            return Err(String::from("Expected opening quote"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.b.len() {
            let ch_b = self.b[self.pos];
            if ch_b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if ch_b == b'\\' {
                self.pos += 1;
                if self.pos >= self.b.len() {
                    return Err(String::from("Unterminated escape"));
                }
                match self.b[self.pos] {
                    b'"' => {
                        out.push('"');
                        self.pos += 1;
                    }
                    b'\\' => {
                        out.push('\\');
                        self.pos += 1;
                    }
                    b'/' => {
                        out.push('/');
                        self.pos += 1;
                    }
                    b'n' => {
                        out.push('\n');
                        self.pos += 1;
                    }
                    b'r' => {
                        out.push('\r');
                        self.pos += 1;
                    }
                    b't' => {
                        out.push('\t');
                        self.pos += 1;
                    }
                    b'u' => {
                        self.pos += 1;
                        if self.pos + 4 > self.b.len() {
                            return Err(String::from("Short \\u escape"));
                        }
                        let hex = core::str::from_utf8(&self.b[self.pos..self.pos + 4])
                            .map_err(|_| String::from("Invalid UTF-8 in \\u"))?;
                        let code = u32::from_str_radix(hex, 16)
                            .map_err(|_| String::from("Invalid hex in \\u"))?;
                        if let Some(c) = char::from_u32(code) {
                            out.push(c);
                        }
                        self.pos += 4;
                    }
                    _ => return Err(String::from("Unsupported JSON escape")),
                }
            } else {
                // Copy UTF-8 character safely
                let rest = core::str::from_utf8(&self.b[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                let c = rest.chars().next().ok_or_else(|| String::from("EOF in string"))?;
                out.push(c);
                self.pos += c.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_num(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.b.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.b.len() && self.b[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let slice = core::str::from_utf8(&self.b[start..self.pos])
            .map_err(|_| String::from("Invalid number"))?;
        slice.parse::<i64>().map_err(|_| String::from("Invalid integer"))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.b.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.b.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b']') => {
                    self.pos += 1;
                    return Ok(JVal::Arr(items));
                }
                _ => return Err(String::from("Expected ',' or ']' in array")),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '{'
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.b.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(JVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.b.get(self.pos) != Some(&b':') {
                return Err(String::from("Expected ':' in object"));
            }
            self.pos += 1;
            let v = self.parse_val(depth)?;
            pairs.push((k, v));
            self.skip_ws();
            match self.b.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b'}') => {
                    self.pos += 1;
                    return Ok(JVal::Obj(pairs));
                }
                _ => return Err(String::from("Expected ',' or '}' in object")),
            }
        }
    }
}

/// Parse a `.dpub` JSON document back into a complete `Publication`.
pub fn parse_dpub(data: &[u8]) -> Result<Publication, String> {
    if data.is_empty() {
        return Err(String::from("Empty .dpub file"));
    }
    let mut parser = JParser { b: data, pos: 0 };
    let root = parser.parse_val(0)?;
    if root.field("format").and_then(JVal::as_str) != Some("designstudio-dpub") {
        return Err(String::from("Not a DesignStudio .dpub file"));
    }

    let title = String::from(
        root.field("title")
            .and_then(JVal::as_str)
            .unwrap_or("Untitled Publication"),
    );
    let author = String::from(
        root.field("author")
            .and_then(JVal::as_str)
            .unwrap_or("DesignStudio Pro"),
    );
    let preset = root
        .field("preset")
        .and_then(JVal::as_str)
        .and_then(PagePreset::from_name)
        .unwrap_or(PagePreset::Magazine);

    let mut guides = GuideConfig::default();
    if let Some(go) = root.field("guides") {
        if let Some(v) = go.field("columns").and_then(JVal::as_i32) {
            guides.columns = v.clamp(1, 3) as u8;
        }
        if let Some(v) = go.field("margin_top").and_then(JVal::as_i32) {
            guides.margin_top = v;
        }
        if let Some(v) = go.field("margin_bottom").and_then(JVal::as_i32) {
            guides.margin_bottom = v;
        }
        if let Some(v) = go.field("margin_inner").and_then(JVal::as_i32) {
            guides.margin_inner = v;
        }
        if let Some(v) = go.field("margin_outer").and_then(JVal::as_i32) {
            guides.margin_outer = v;
        }
        if let Some(v) = go.field("gutter").and_then(JVal::as_i32) {
            guides.gutter = v;
        }
        if let Some(v) = go.field("bleed").and_then(JVal::as_i32) {
            guides.bleed = v;
        }
        if let Some(v) = go.field("show_guides").and_then(JVal::as_bool) {
            guides.show_guides = v;
        }
        if let Some(v) = go.field("show_crop_marks").and_then(JVal::as_bool) {
            guides.show_crop_marks = v;
        }
    }

    let mut master = MasterPage::default();
    if let Some(mo) = root.field("master") {
        if let Some(v) = mo.field("enabled").and_then(JVal::as_bool) {
            master.enabled = v;
        }
        if let Some(v) = mo.field("header_text").and_then(JVal::as_str) {
            master.header_text = String::from(v);
        }
        if let Some(v) = mo.field("footer_text").and_then(JVal::as_str) {
            master.footer_text = String::from(v);
        }
        if let Some(v) = mo.field("show_folio").and_then(JVal::as_bool) {
            master.show_folio = v;
        }
        if let Some(c) = mo.field("accent_color").and_then(JVal::as_str).and_then(Rgb::from_hex) {
            master.accent_color = c;
        }
        if let Some(c) = mo.field("text_color").and_then(JVal::as_str).and_then(Rgb::from_hex) {
            master.text_color = c;
        }
    }

    let pages_arr = root
        .field("pages")
        .and_then(JVal::as_arr)
        .ok_or_else(|| String::from("Missing pages array"))?;
    if pages_arr.is_empty() {
        return Err(String::from("Publication must contain at least 1 page"));
    }

    let mut pages = Vec::with_capacity(pages_arr.len());
    let mut max_id: u32 = root.field("next_id").and_then(JVal::as_u32).unwrap_or(500);

    for (pi, pv) in pages_arr.iter().enumerate() {
        let pid = pv.field("id").and_then(JVal::as_u32).unwrap_or((pi + 1) as u32);
        max_id = max_id.max(pid + 1);
        let label = String::from(
            pv.field("label")
                .and_then(JVal::as_str)
                .unwrap_or("Page"),
        );
        let paper_color = pv
            .field("paper_color")
            .and_then(JVal::as_str)
            .and_then(Rgb::from_hex)
            .unwrap_or(Rgb::new(252, 250, 246));

        let mut frames = Vec::new();
        if let Some(farr) = pv.field("frames").and_then(JVal::as_arr) {
            for fv in farr {
                let fid = fv.field("id").and_then(JVal::as_u32).unwrap_or(max_id);
                max_id = max_id.max(fid + 1);
                let kind = fv
                    .field("kind")
                    .and_then(JVal::as_str)
                    .and_then(FrameKind::from_name)
                    .unwrap_or(FrameKind::Text);
                let x = fv.field("x").and_then(JVal::as_i32).unwrap_or(40);
                let y = fv.field("y").and_then(JVal::as_i32).unwrap_or(40);
                let w = fv.field("w").and_then(JVal::as_i32).unwrap_or(180).max(8);
                let h = fv.field("h").and_then(JVal::as_i32).unwrap_or(80).max(4);
                let text = String::from(fv.field("text").and_then(JVal::as_str).unwrap_or(""));
                let style = fv
                    .field("style")
                    .and_then(JVal::as_str)
                    .and_then(TextStyle::from_name)
                    .unwrap_or(TextStyle::Body);
                let align = fv
                    .field("align")
                    .and_then(JVal::as_str)
                    .and_then(TextAlign::from_name)
                    .unwrap_or(TextAlign::Left);
                let fill = fv.field("fill").and_then(JVal::as_str).and_then(Rgb::from_hex);
                let stroke = fv.field("stroke").and_then(JVal::as_str).and_then(Rgb::from_hex);
                let text_color = fv
                    .field("text_color")
                    .and_then(JVal::as_str)
                    .and_then(Rgb::from_hex)
                    .unwrap_or(Rgb::new(24, 24, 27));
                let stroke_width_pt = fv.field("stroke_width_pt").and_then(JVal::as_i32).unwrap_or(1);
                let next_frame_id = fv.field("next_frame_id").and_then(JVal::as_u32);
                let motif = fv
                    .field("motif")
                    .and_then(JVal::as_str)
                    .and_then(ImageMotif::from_name)
                    .unwrap_or(ImageMotif::PlaceholderCross);
                frames.push(Frame {
                    id: fid,
                    kind,
                    x,
                    y,
                    w,
                    h,
                    text,
                    style,
                    align,
                    fill,
                    stroke,
                    text_color,
                    stroke_width_pt,
                    next_frame_id,
                    motif,
                });
            }
        }
        pages.push(Page {
            id: pid,
            label,
            paper_color,
            frames,
        });
    }

    Ok(Publication {
        title,
        author,
        preset,
        guides,
        master,
        pages,
        next_id: max_id,
    })
}
