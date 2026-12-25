//! Crisp zero-float integer `uitk` renderer for DesignStudio Pro.
//!
//! Renders obsidian editorial chrome, left live-thumbnail page navigator & frame tool palette,
//! center Single-Page / Facing-Page Spread pasteboard with margin/column guides, crop marks,
//! master headers/footers/folios, linked text overflow badges, and 3-tab right inspector.

#![cfg(target_os = "none")]
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec::Vec};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{
    fonts::{self, Weight},
    widgets,
};

use crate::{
    engine::{
        format_flow_badge, DesignEngine, FocusField, HitTarget, InspectorTab, Layout, StatusKind,
        FILES_VISIBLE, FRAME_VISIBLE, PAGE_VISIBLE,
    },
    model::{
        Frame, FrameKind, ImageMotif, Page, Publication, ResolvedFrameFlow, Rgb, TextAlign,
        TextStyle, ViewMode, EDITORIAL_SWATCHES,
    },
};

// Editorial dark-obsidian studio palette with crimson/rose & cyan accents
const BG_TOOLBAR_TOP: Color = Color::rgb(26, 28, 40);
const BG_TOOLBAR_BOT: Color = Color::rgb(18, 20, 30);
const BG_SIDEBAR: Color = Color::rgb(16, 19, 29);
const BG_STAGE: Color = Color::rgb(12, 14, 22);
const BG_INSPECTOR: Color = Color::rgb(17, 20, 31);
const BG_STATUS: Color = Color::rgb(11, 13, 21);
const BG_INSET: Color = Color::rgb(9, 11, 18);
const BG_ROW: Color = Color::rgb(24, 28, 42);
const BG_ROW_HOVER: Color = Color::rgb(35, 41, 60);
const BG_ROW_ACTIVE: Color = Color::rgb(54, 30, 44);

const BORDER_SUBTLE: Color = Color::rgb(44, 50, 72);
const BORDER_BRIGHT: Color = Color::rgb(86, 98, 132);
const ACCENT_CRIMSON: Color = Color::rgb(225, 29, 72);
const ACCENT_ROSE: Color = Color::rgb(251, 113, 133);
const ACCENT_SKY: Color = Color::rgb(56, 189, 248);
const ACCENT_TEAL: Color = Color::rgb(20, 184, 166);
const ACCENT_EMERALD: Color = Color::rgb(52, 211, 153);
const ACCENT_AMBER: Color = Color::rgb(245, 158, 11);

const TEXT_PRIMARY: Color = Color::rgb(244, 246, 250);
const TEXT_SECONDARY: Color = Color::rgb(186, 196, 216);
const TEXT_MUTED: Color = Color::rgb(130, 142, 168);

const BTN_TOP: Color = Color::rgb(36, 42, 62);
const BTN_BOT: Color = Color::rgb(27, 32, 48);
const BTN_HOVER_TOP: Color = Color::rgb(50, 58, 84);
const BTN_HOVER_BOT: Color = Color::rgb(38, 44, 66);
const BTN_PRESSED: Color = Color::rgb(22, 26, 40);
const BTN_DIS_TOP: Color = Color::rgb(22, 26, 38);
const BTN_DIS_BOT: Color = Color::rgb(18, 21, 32);

#[derive(Clone, Copy)]
enum BtnStyle {
    Normal,
    PrimaryCrimson,
    ActiveSky,
    ActiveTeal,
    Danger,
    Disabled,
}

fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) + ell_w > max_w {
            out.pop();
            break;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push_str(ell);
    out
}

/// Append `...` to the end of a line, trimming characters if needed so the result fits in `max_w`.
fn fit_text_force_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 {
        return String::new();
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w > max_w {
        return String::new();
    }
    let mut out = String::from(text.trim_end());
    while !out.is_empty() && fonts::text_width(weight, px, &out) + ell_w > max_w {
        out.pop();
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push_str(ell);
    out
}

/// Keep the trailing suffix of a single-line input fitting within `max_w` (for focused caret visibility).
fn fit_text_tail(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0usize;
    while start < chars.len() {
        let s: String = chars[start..].iter().collect();
        if fonts::text_width(weight, px, &s) <= max_w {
            return s;
        }
        start += 1;
    }
    String::new()
}

/// Reconstruct continuous paragraphs from a linked frame's flow lines so screen-width
/// re-wrapping flows seamlessly from line to line with zero dropped mid-sentence words.
fn rejoin_flow_paragraphs(lines: &[String]) -> String {
    let mut out = String::new();
    let mut in_para = false;
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if in_para {
                out.push_str("\n\n");
                in_para = false;
            }
            continue;
        }
        if in_para {
            out.push(' ');
        }
        out.push_str(trimmed);
        in_para = true;
    }
    out
}

/// Word-wrap paragraph text to the ACTUAL rendered screen pixel width `max_w`.
/// Never truncates intermediate lines; only appends `...` on the very last visible line
/// when vertical overflow prevents the remaining text from fitting inside `max_lines`.
fn wrap_frame_pixels(
    weight: Weight,
    px: u16,
    text: &str,
    max_w: i32,
    max_lines: usize,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if max_w <= 12 || max_lines == 0 || text.is_empty() {
        return out;
    }

    let mut overflowed = false;
    for para in text.split('\n') {
        if para.trim().is_empty() {
            if out.len() < max_lines {
                if !out.is_empty() {
                    out.push(String::new());
                }
            } else {
                // Only mark overflow if subsequent non-empty text actually follows
            }
            continue;
        }
        if out.len() >= max_lines {
            overflowed = true;
            break;
        }
        let mut cur = String::new();
        for word in para.split_whitespace() {
            let cand = if cur.is_empty() {
                String::from(word)
            } else {
                format!("{cur} {word}")
            };
            if fonts::text_width(weight, px, &cand) <= max_w {
                cur = cand;
            } else if !cur.is_empty() {
                out.push(cur);
                if out.len() >= max_lines {
                    overflowed = true;
                    cur = String::new();
                    break;
                }
                if fonts::text_width(weight, px, word) <= max_w {
                    cur = String::from(word);
                } else {
                    // Hard-wrap an overlong single token across char boundaries
                    cur = String::new();
                    for ch in word.chars() {
                        cur.push(ch);
                        if fonts::text_width(weight, px, &cur) > max_w {
                            cur.pop();
                            if !cur.is_empty() {
                                out.push(cur);
                                if out.len() >= max_lines {
                                    overflowed = true;
                                    cur = String::new();
                                    break;
                                }
                                cur = String::new();
                                cur.push(ch);
                            }
                        }
                    }
                    if overflowed {
                        break;
                    }
                }
            } else {
                // Single word exceeds `max_w` on an empty line
                for ch in word.chars() {
                    cur.push(ch);
                    if fonts::text_width(weight, px, &cur) > max_w {
                        cur.pop();
                        if !cur.is_empty() {
                            out.push(cur);
                            if out.len() >= max_lines {
                                overflowed = true;
                                cur = String::new();
                                break;
                            }
                            cur = String::new();
                            cur.push(ch);
                        }
                    }
                }
                if overflowed {
                    break;
                }
            }
        }
        if overflowed {
            break;
        }
        if !cur.is_empty() {
            if out.len() < max_lines {
                out.push(cur);
            } else {
                overflowed = true;
                break;
            }
        }
    }

    // Remove trailing blank line if we overflowed right after a paragraph break
    if overflowed {
        while out.len() > 1 && out.last().is_some_and(|s| s.is_empty()) {
            out.pop();
        }
        if let Some(last) = out.last_mut() {
            *last = fit_text_force_ellipsis(weight, px, last, max_w);
        }
    }
    out
}

fn wrap_ui_lines(weight: Weight, px: u16, text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
    let mut out = Vec::new();
    if max_w <= 12 || max_lines == 0 {
        return out;
    }
    for para in text.split('\n') {
        if out.len() >= max_lines {
            break;
        }
        if para.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in para.split_whitespace() {
            let cand = if cur.is_empty() {
                String::from(word)
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && fonts::text_width(weight, px, &cand) > max_w {
                out.push(cur);
                if out.len() >= max_lines {
                    return out;
                }
                cur = String::from(word);
            } else {
                cur = cand;
            }
        }
        if !cur.is_empty() {
            out.push(fit_text(weight, px, &cur, max_w));
        }
    }
    out
}

fn draw_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    style: BtnStyle,
    hovered: bool,
    pressed: bool,
) {
    let r = 5;
    let (top, bot, border, fg) = match style {
        BtnStyle::Disabled => (BTN_DIS_TOP, BTN_DIS_BOT, Color::rgb(32, 37, 54), TEXT_MUTED),
        BtnStyle::PrimaryCrimson => (
            if hovered {
                Color::rgb(225, 29, 72)
            } else {
                Color::rgb(190, 18, 60)
            },
            Color::rgb(142, 16, 48),
            ACCENT_ROSE,
            Color::rgb(255, 248, 250),
        ),
        BtnStyle::ActiveSky => (
            if hovered {
                Color::rgb(38, 86, 138)
            } else {
                Color::rgb(26, 66, 112)
            },
            Color::rgb(18, 48, 84),
            ACCENT_SKY,
            TEXT_PRIMARY,
        ),
        BtnStyle::ActiveTeal => (
            if hovered {
                Color::rgb(20, 110, 102)
            } else {
                Color::rgb(15, 86, 80)
            },
            Color::rgb(12, 66, 62),
            ACCENT_TEAL,
            TEXT_PRIMARY,
        ),
        BtnStyle::Danger => (
            if hovered {
                Color::rgb(159, 18, 57)
            } else {
                Color::rgb(112, 22, 46)
            },
            Color::rgb(80, 16, 34),
            ACCENT_CRIMSON,
            Color::rgb(255, 228, 232),
        ),
        BtnStyle::Normal => {
            if pressed {
                (BTN_PRESSED, BTN_PRESSED, ACCENT_SKY, TEXT_PRIMARY)
            } else if hovered {
                (BTN_HOVER_TOP, BTN_HOVER_BOT, BORDER_BRIGHT, TEXT_PRIMARY)
            } else {
                (BTN_TOP, BTN_BOT, BORDER_SUBTLE, TEXT_PRIMARY)
            }
        }
    };

    surf.fill_rounded_vgrad(rect, r, top, bot);
    surf.draw_rounded_outline(rect, r, border);

    let weight = if matches!(
        style,
        BtnStyle::PrimaryCrimson | BtnStyle::ActiveSky | BtnStyle::ActiveTeal
    ) {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let fitted = fit_text(weight, 12, label, rect.width() - 6);
    let tw = fonts::text_width(weight, 12, &fitted);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 2, rect.top + 1, rect.right - 2, rect.bottom - 1);
    fonts::draw_text(surf, font, weight, 12, tx, ty, &fitted, fg, clip);
}

fn draw_checkbox_row(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    checked: bool,
    hovered: bool,
) {
    surf.fill_rounded_rect(rect, 5, if hovered { BG_ROW_HOVER } else { BG_ROW });
    surf.draw_rounded_outline(
        rect,
        5,
        if checked { ACCENT_SKY } else { BORDER_SUBTLE },
    );
    let box_r = Rect::from_xywh(rect.left + 7, rect.top + (rect.height() - 14) / 2, 14, 14);
    surf.fill_rounded_rect(box_r, 3, if checked { ACCENT_CRIMSON } else { BG_INSET });
    surf.draw_rounded_outline(box_r, 3, if checked { ACCENT_ROSE } else { BORDER_BRIGHT });
    if checked {
        surf.fill_rect(Rect::from_xywh(box_r.left + 3, box_r.top + 3, 8, 8), TEXT_PRIMARY);
    }
    let fitted = fit_text(Weight::Regular, 12, label, rect.width() - 32);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        rect.left + 27,
        rect.top + (rect.height() - FONT_H) / 2,
        &fitted,
        TEXT_PRIMARY,
        rect,
    );
}

fn draw_dashed_rect(surf: &mut SurfaceMut<'_>, rect: Rect, color: Color, clip: Rect) {
    let vis = rect.intersect(clip).intersect(surf.bounds());
    if vis.is_empty() {
        return;
    }
    let mut x = rect.left;
    while x < rect.right {
        let seg_end = (x + 4).min(rect.right);
        if ((x - rect.left) / 4) % 2 == 0 {
            if rect.top >= vis.top && rect.top < vis.bottom {
                surf.fill_rect(Rect::new(x, rect.top, seg_end, rect.top + 1).intersect(vis), color);
            }
            if rect.bottom - 1 >= vis.top && rect.bottom - 1 < vis.bottom {
                surf.fill_rect(
                    Rect::new(x, rect.bottom - 1, seg_end, rect.bottom).intersect(vis),
                    color,
                );
            }
        }
        x += 4;
    }
    let mut y = rect.top;
    while y < rect.bottom {
        let seg_end = (y + 4).min(rect.bottom);
        if ((y - rect.top) / 4) % 2 == 0 {
            if rect.left >= vis.left && rect.left < vis.right {
                surf.fill_rect(Rect::new(rect.left, y, rect.left + 1, seg_end).intersect(vis), color);
            }
            if rect.right - 1 >= vis.left && rect.right - 1 < vis.right {
                surf.fill_rect(
                    Rect::new(rect.right - 1, y, rect.right, seg_end).intersect(vis),
                    color,
                );
            }
        }
        y += 4;
    }
}

fn draw_diag_line_int(
    surf: &mut SurfaceMut<'_>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    clip: Rect,
) {
    let mut cx = x0;
    let mut cy = y0;
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..2048 {
        if clip.contains_point(cx, cy) {
            surf.put_rgb(cx, cy, color);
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

/// Render a publication `Page` into any screen rectangle (main stage or left thumbnail).
#[allow(clippy::too_many_arguments)]
fn paint_page_sheet(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    pub_doc: &Publication,
    page_idx: usize,
    flows: &[ResolvedFrameFlow],
    dst: Rect,
    selected_frame: Option<usize>,
    miniature: bool,
) {
    let clip = dst.intersect(surf.bounds());
    if clip.is_empty() {
        return;
    }
    let page: &Page = &pub_doc.pages[page_idx];
    let (pw, ph) = pub_doc.page_size_pt();
    let is_left = Publication::is_verso_page(page_idx);

    surf.fill_rect(clip, page.paper_color.to_gui());

    // Margin & Column Guides
    if !miniature && pub_doc.guides.show_guides {
        for (cx, cy, cw, ch) in pub_doc.guides.column_rects(pw, ph, is_left) {
            let gr = Layout::map_pt_rect(dst, pw, ph, cx, cy, cw, ch);
            draw_dashed_rect(surf, gr, Color::rgb(125, 211, 252), clip);
        }
    }

    // Master Page Header, Accent Rule, Footer & Auto Folio
    if pub_doc.master.enabled {
        let (mx, _, mw, _) = pub_doc.guides.margin_box(pw, ph, is_left);
        let hr = Layout::map_pt_rect(dst, pw, ph, mx, 36, mw, 2);
        let rule_y = if miniature {
            hr.top
        } else {
            hr.top.max(dst.top + FONT_H + 2)
        };
        surf.fill_rect(
            Rect::new(hr.left, rule_y, hr.right, rule_y + 1).intersect(clip),
            pub_doc.master.accent_color.to_gui(),
        );
        let fr = Layout::map_pt_rect(dst, pw, ph, mx, ph - 32, mw, 2);
        surf.fill_rect(
            Rect::new(fr.left, fr.top, fr.right, fr.top + 1).intersect(clip),
            Color::rgb(203, 213, 225),
        );
        if !miniature {
            let hdr_y = (rule_y - FONT_H - 1).max(dst.top + 1);
            let ftr_y = (fr.top + 2).min(dst.bottom - FONT_H);
            let folio = pub_doc.master.folio_label(page_idx);
            let tc = pub_doc.master.text_color.to_gui();
            let ac = pub_doc.master.accent_color.to_gui();

            let htxt = fit_text(Weight::Bold, 12, &pub_doc.master.header_text, hr.width() - 28);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                hr.left,
                hdr_y,
                &htxt,
                tc,
                clip,
            );
            if pub_doc.master.show_folio {
                let fw = fonts::text_width(Weight::Bold, 12, &folio);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    (hr.right - fw).max(hr.left),
                    hdr_y,
                    &folio,
                    ac,
                    clip,
                );
            }

            let ftxt = fit_text(Weight::Regular, 12, &pub_doc.master.footer_text, fr.width() - 44);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                fr.left,
                ftr_y,
                &ftxt,
                tc,
                clip,
            );
            if pub_doc.master.show_folio {
                let pf = format!("P.{}", folio);
                let fw = fonts::text_width(Weight::Bold, 12, &pf);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    (fr.right - fw).max(fr.left),
                    ftr_y,
                    &pf,
                    ac,
                    clip,
                );
            }
        }
    }

    // Frames in Z-order
    for (fi, frame) in page.frames.iter().enumerate() {
        let fr = Layout::map_pt_rect(dst, pw, ph, frame.x, frame.y, frame.w, frame.h);
        let fclip = fr.intersect(clip);
        if fclip.is_empty() {
            continue;
        }
        let flow = Publication::flow_for(flows, frame.id);
        paint_frame(surf, font, frame, flow, fr, fclip, dst.width(), pw, miniature);

        // Selection outline, 4 corner handles + prominent SE resize handle
        if !miniature && selected_frame == Some(fi) {
            surf.draw_rect_outline(fclip, ACCENT_CRIMSON, 2);
            let hs = 6;
            for &(hx, hy, is_se) in &[
                (fclip.left - 2, fclip.top - 2, false),
                (fclip.right - hs + 2, fclip.top - 2, false),
                (fclip.left - 2, fclip.bottom - hs + 2, false),
                (fclip.right - hs + 1, fclip.bottom - hs + 1, true),
            ] {
                let hr = Rect::from_xywh(hx, hy, if is_se { 8 } else { hs }, if is_se { 8 } else { hs })
                    .intersect(clip);
                surf.fill_rect(hr, if is_se { ACCENT_CRIMSON } else { Color::rgb(255, 255, 255) });
                surf.draw_rect_outline(hr, if is_se { TEXT_PRIMARY } else { ACCENT_CRIMSON }, 1);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_frame(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    frame: &Frame,
    flow: Option<&ResolvedFrameFlow>,
    fr: Rect,
    fclip: Rect,
    page_px_w: i32,
    page_pt_w: i32,
    miniature: bool,
) {
    match frame.kind {
        FrameKind::Rule => {
            let col = frame.stroke.unwrap_or(frame.text_color).to_gui();
            if fr.width() >= fr.height() {
                let mid = fr.top + fr.height() / 2;
                let t = if miniature { 1 } else { frame.stroke_width_pt.clamp(1, 3) };
                surf.fill_rect(Rect::from_xywh(fr.left, mid, fr.width(), t).intersect(fclip), col);
            } else {
                let mid = fr.left + fr.width() / 2;
                let t = if miniature { 1 } else { frame.stroke_width_pt.clamp(1, 3) };
                surf.fill_rect(Rect::from_xywh(mid, fr.top, t, fr.height()).intersect(fclip), col);
            }
        }
        FrameKind::Shape => {
            if let Some(fill) = frame.fill {
                surf.fill_rect(fclip, fill.to_gui());
            }
            if let Some(st) = frame.stroke {
                surf.draw_rect_outline(fclip, st.to_gui(), 1);
            }
            if !miniature {
                if let Some(fl) = flow {
                    paint_frame_lines(surf, font, frame, fl, fr, fclip, page_px_w, page_pt_w, true);
                }
            }
        }
        FrameKind::PullQuote => {
            if let Some(fill) = frame.fill {
                surf.fill_rect(fclip, fill.to_gui());
            }
            let acc = frame.stroke.unwrap_or(Rgb::new(190, 18, 60)).to_gui();
            let bar_w = if miniature { 2 } else { 4 };
            surf.fill_rect(Rect::from_xywh(fr.left, fr.top, bar_w, fr.height()).intersect(fclip), acc);
            if !miniature {
                if let Some(fl) = flow {
                    let inner = Rect::new(fr.left + 8, fr.top + 4, fr.right - 4, fr.bottom - 4);
                    paint_frame_lines(surf, font, frame, fl, inner, fclip, page_px_w, page_pt_w, false);
                }
            }
        }
        FrameKind::ImagePlaceholder => {
            if let Some(fill) = frame.fill {
                surf.fill_rect(fclip, fill.to_gui());
            }
            let cap_h = if miniature { 0 } else { 15 };
            let art = Rect::new(fr.left + 2, fr.top + 2, fr.right - 2, (fr.bottom - cap_h - 2).max(fr.top + 4))
                .intersect(fclip);
            match frame.motif {
                ImageMotif::EditorialHero => {
                    surf.fill_rect(art, Color::rgb(18, 28, 48));
                    let w = art.width();
                    let h = art.height();
                    surf.fill_rect(
                        Rect::from_xywh(art.left + w / 10, art.top + h / 8, (w * 42) / 100, (h * 58) / 100)
                            .intersect(art),
                        Color::rgb(30, 58, 95),
                    );
                    surf.fill_rect(
                        Rect::from_xywh(
                            art.left + (w * 36) / 100,
                            art.top + (h * 26) / 100,
                            (w * 44) / 100,
                            (h * 50) / 100,
                        )
                        .intersect(art),
                        Color::rgb(190, 18, 60),
                    );
                    surf.fill_rect(
                        Rect::from_xywh(
                            art.left + (w * 56) / 100,
                            art.top + h / 10,
                            (w * 28) / 100,
                            (h * 32) / 100,
                        )
                        .intersect(art),
                        Color::rgb(217, 119, 6),
                    );
                }
                ImageMotif::GridDiagram => {
                    surf.fill_rect(art, Color::rgb(248, 250, 252));
                    let hw = (art.width() - 16) / 2;
                    let sh = (art.height() - 12).max(8);
                    let sx = art.left + 8;
                    let sy = art.top + 6;
                    if hw > 6 {
                        let r1 = Rect::from_xywh(sx, sy, hw - 1, sh).intersect(art);
                        let r2 = Rect::from_xywh(sx + hw + 1, sy, hw - 1, sh).intersect(art);
                        surf.fill_rect(r1, Color::rgb(255, 255, 255));
                        surf.fill_rect(r2, Color::rgb(255, 255, 255));
                        surf.draw_rect_outline(r1, Color::rgb(30, 58, 95), 1);
                        surf.draw_rect_outline(r2, Color::rgb(30, 58, 95), 1);
                        surf.fill_rect(
                            Rect::from_xywh(sx + hw, sy, 2, sh).intersect(art),
                            Color::rgb(190, 18, 60),
                        );
                    }
                }
                ImageMotif::BarChart => {
                    surf.fill_rect(art, Color::rgb(248, 250, 252));
                    let slot = ((art.width() - 12) / 5).max(4);
                    let max_h = (art.height() - 12).max(6);
                    let cols = [
                        (88, Color::rgb(190, 18, 60)),
                        (82, Color::rgb(30, 58, 95)),
                        (74, Color::rgb(15, 118, 110)),
                        (94, Color::rgb(217, 119, 6)),
                        (96, Color::rgb(56, 189, 248)),
                    ];
                    for (i, &(pct, c)) in cols.iter().enumerate() {
                        let bx = art.left + 6 + (i as i32) * slot;
                        let bw = (slot - 4).max(3);
                        let bh = (max_h * pct) / 100;
                        surf.fill_rect(
                            Rect::from_xywh(bx, art.bottom - 4 - bh, bw, bh).intersect(art),
                            c,
                        );
                    }
                }
                ImageMotif::PlaceholderCross => {
                    draw_diag_line_int(surf, art.left, art.top, art.right - 1, art.bottom - 1, Color::rgb(148, 163, 184), art);
                    draw_diag_line_int(surf, art.right - 1, art.top, art.left, art.bottom - 1, Color::rgb(148, 163, 184), art);
                }
            }
            if let Some(st) = frame.stroke {
                surf.draw_rect_outline(fclip, st.to_gui(), 1);
            }
            if !miniature && !frame.text.is_empty() {
                let cap_r = Rect::new(fr.left + 1, fr.bottom - cap_h, fr.right - 1, fr.bottom - 1).intersect(fclip);
                surf.fill_rect(cap_r, Color::rgb(241, 245, 249));
                let cap = fit_text(Weight::Bold, 12, &frame.text, cap_r.width() - 6);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    cap_r.left + 3,
                    cap_r.top,
                    &cap,
                    frame.text_color.to_gui(),
                    cap_r,
                );
            }
        }
        FrameKind::Text => {
            if let Some(fill) = frame.fill {
                surf.fill_rect(fclip, fill.to_gui());
            }
            if let Some(st) = frame.stroke {
                surf.draw_rect_outline(fclip, st.to_gui(), 1);
            }
            if miniature {
                let bar_h = if frame.style == TextStyle::Display { 3 } else { 1 };
                let fg = frame.text_color.to_gui();
                for li in 0..3 {
                    let by = fr.top + 2 + li * (bar_h + 2);
                    if by + bar_h >= fr.bottom {
                        break;
                    }
                    surf.fill_rect(
                        Rect::from_xywh(fr.left + 2, by, (fr.width() - 4).max(3), bar_h).intersect(fclip),
                        fg,
                    );
                }
            } else {
                if let Some(fl) = flow {
                    paint_frame_lines(surf, font, frame, fl, fr, fclip, page_px_w, page_pt_w, false);
                    // Draw linked text flow port badges (teal incoming/outgoing, red [+] overset!)
                    if fl.linked_from.is_some() {
                        let in_r = Rect::from_xywh(fr.left + 1, fr.top + 1, 9, 9).intersect(fclip);
                        surf.fill_rect(in_r, ACCENT_TEAL);
                    }
                    if fl.linked_to.is_some() {
                        let out_r = Rect::from_xywh(fr.right - 10, fr.bottom - 10, 9, 9).intersect(fclip);
                        surf.fill_rect(out_r, ACCENT_TEAL);
                    } else if fl.overset {
                        let ov_r = Rect::from_xywh(fr.right - 12, fr.bottom - 12, 11, 11).intersect(fclip);
                        surf.fill_rect(ov_r, ACCENT_CRIMSON);
                        surf.draw_rect_outline(ov_r, Color::rgb(255, 255, 255), 1);
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_frame_lines(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    frame: &Frame,
    flow: &ResolvedFrameFlow,
    fr: Rect,
    fclip: Rect,
    page_px_w: i32,
    page_pt_w: i32,
    vcenter: bool,
) {
    let scaled_px = ((frame.style.font_size_pt() * page_px_w) / page_pt_w.max(1)).clamp(10, 20) as u16;
    let w = if frame.style.is_bold() {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let min_lh = match scaled_px {
        0..=12 => 13,
        13..=14 => 15,
        15..=16 => 17,
        _ => (scaled_px as i32) + 2,
    };
    let lh = ((frame.style.leading_pt() * page_px_w) / page_pt_w.max(1)).max(min_lh);
    let fg = frame.text_color.to_gui();
    let pad = 4;
    let avail_w = (fr.width() - pad * 2).max(12);
    let inner_clip = Rect::new(fr.left + pad, fr.top, fr.right - pad, fr.bottom).intersect(fclip);
    if inner_clip.is_empty() {
        return;
    }

    // Re-wrap frame text directly to the ACTUAL rendered screen pixel width (`avail_w`)
    // so paragraphs flow naturally from line to line with zero dropped mid-sentence words!
    let top_pad = if vcenter {
        0
    } else if scaled_px >= 16 {
        4
    } else {
        2
    };
    let avail_h = (fr.height() - top_pad - 2).max(lh);
    let max_lines = (avail_h / lh).max(1) as usize;

    let linked = flow.linked_from.is_some() || flow.linked_to.is_some();
    let wrapped = if linked {
        let joined = rejoin_flow_paragraphs(&flow.lines);
        wrap_frame_pixels(w, scaled_px, &joined, avail_w, max_lines)
    } else {
        wrap_frame_pixels(w, scaled_px, &frame.text, avail_w, max_lines)
    };

    if wrapped.is_empty() {
        return;
    }

    let n = wrapped.len() as i32;
    let block_h = if n <= 1 { FONT_H } else { (n - 1) * lh + FONT_H };
    let mut cy = if vcenter {
        fr.top + (fr.height() - block_h) / 2
    } else {
        fr.top + top_pad
    };

    for line in &wrapped {
        if cy + 8 > fr.bottom {
            break;
        }
        if !line.is_empty() {
            let tw = fonts::text_width(w, scaled_px, line);
            let tx = match frame.align {
                TextAlign::Left => fr.left + pad,
                TextAlign::Center => fr.left + pad + ((avail_w - tw) / 2).max(0),
                TextAlign::Right => fr.left + pad + (avail_w - tw).max(0),
            };
            fonts::draw_text(surf, font, w, scaled_px, tx, cy, line, fg, inner_clip);
        }
        cy += lh;
    }
}

fn paint_toolbar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &DesignEngine, lay: &Layout) {
    surf.fill_vgrad_rect(lay.toolbar, BG_TOOLBAR_TOP, BG_TOOLBAR_BOT);
    surf.fill_rect(
        Rect::new(0, lay.toolbar.bottom - 1, lay.toolbar.right, lay.toolbar.bottom),
        BORDER_SUBTLE,
    );
    for &dx in &[239, 387, 581, 717] {
        surf.fill_rect(Rect::new(dx, 39, dx + 1, 61), BORDER_SUBTLE);
    }

    let view_lbl = eng.view_mode.name();
    let preset_lbl = eng.pub_doc.preset.short_name();
    let cols_lbl = format!("{} Col", eng.pub_doc.guides.columns);

    let btns: [(Rect, &str, HitTarget, BtnStyle); 16] = [
        (lay.btn_new, "New", HitTarget::BtnNew, BtnStyle::Normal),
        (lay.btn_save, "Save", HitTarget::BtnSave, BtnStyle::Normal),
        (lay.btn_pdf, "PDF", HitTarget::BtnPdf, BtnStyle::PrimaryCrimson),
        (lay.btn_svg, "SVG", HitTarget::BtnSvg, BtnStyle::Normal),
        (lay.btn_png, "PNG", HitTarget::BtnPng, BtnStyle::Normal),
        (lay.btn_add_page, "+Pg", HitTarget::BtnAddPage, BtnStyle::Normal),
        (lay.btn_dup_page, "Dup", HitTarget::BtnDupPage, BtnStyle::Normal),
        (
            lay.btn_del_page,
            "Del",
            HitTarget::BtnDelPage,
            if eng.page_count() > 1 {
                BtnStyle::Normal
            } else {
                BtnStyle::Disabled
            },
        ),
        (
            lay.btn_view_mode,
            view_lbl,
            HitTarget::BtnViewMode,
            if eng.view_mode == ViewMode::Spread {
                BtnStyle::ActiveSky
            } else {
                BtnStyle::Normal
            },
        ),
        (
            lay.btn_guides,
            "Guides",
            HitTarget::BtnGuides,
            if eng.pub_doc.guides.show_guides {
                BtnStyle::ActiveSky
            } else {
                BtnStyle::Normal
            },
        ),
        (
            lay.btn_crop,
            "Crop",
            HitTarget::BtnCrop,
            if eng.pub_doc.guides.show_crop_marks {
                BtnStyle::ActiveTeal
            } else {
                BtnStyle::Normal
            },
        ),
        (lay.btn_preset, preset_lbl, HitTarget::BtnPreset, BtnStyle::Normal),
        (lay.btn_cols, &cols_lbl, HitTarget::BtnCols, BtnStyle::Normal),
        (
            lay.btn_undo,
            "Undo",
            HitTarget::BtnUndo,
            if eng.can_undo() {
                BtnStyle::Normal
            } else {
                BtnStyle::Disabled
            },
        ),
        (
            lay.btn_redo,
            "Redo",
            HitTarget::BtnRedo,
            if eng.can_redo() {
                BtnStyle::Normal
            } else {
                BtnStyle::Disabled
            },
        ),
        (
            lay.btn_master,
            "Master",
            HitTarget::BtnMaster,
            if eng.pub_doc.master.enabled {
                BtnStyle::ActiveTeal
            } else {
                BtnStyle::Normal
            },
        ),
    ];

    for (rect, label, hit, style) in btns {
        draw_btn(
            surf,
            font,
            rect,
            label,
            style,
            eng.hover == Some(hit),
            eng.pressed == Some(hit),
        );
    }
}

fn paint_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &DesignEngine,
    lay: &Layout,
    flows: &[ResolvedFrameFlow],
) {
    surf.fill_rect(lay.sidebar, BG_SIDEBAR);
    surf.fill_rect(
        Rect::new(lay.sidebar.right - 1, lay.sidebar.top, lay.sidebar.right, lay.sidebar.bottom),
        BORDER_SUBTLE,
    );

    let hdr = format!("PAGES ({})", eng.page_count());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.pages_hdr.left,
        lay.pages_hdr.top + 3,
        &hdr,
        TEXT_SECONDARY,
        lay.pages_hdr,
    );

    draw_btn(
        surf,
        font,
        lay.btn_page_up,
        "^",
        if eng.current_page > 0 {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnPageUp),
        eng.pressed == Some(HitTarget::BtnPageUp),
    );
    draw_btn(
        surf,
        font,
        lay.btn_page_down,
        "v",
        if eng.current_page + 1 < eng.page_count() {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnPageDown),
        eng.pressed == Some(HitTarget::BtnPageDown),
    );

    for vis in 0..PAGE_VISIBLE {
        let abs = eng.page_scroll + vis;
        let Some(page) = eng.pub_doc.pages.get(abs) else {
            break;
        };
        let card = lay.page_card(vis);
        let active = abs == eng.current_page;
        let hov = eng.hover == Some(HitTarget::PageCard(vis));
        surf.fill_rounded_rect(
            card,
            6,
            if active {
                BG_ROW_ACTIVE
            } else if hov {
                BG_ROW_HOVER
            } else {
                BG_ROW
            },
        );
        surf.draw_rounded_outline(
            card,
            6,
            if active {
                ACCENT_CRIMSON
            } else if hov {
                BORDER_BRIGHT
            } else {
                BORDER_SUBTLE
            },
        );

        // Miniature page sheet preview on left of card (46 x 60)
        let mini = Rect::from_xywh(card.left + 6, card.top + 6, 46, 60);
        paint_page_sheet(surf, font, &eng.pub_doc, abs, flows, mini, None, true);
        surf.draw_rect_outline(mini, BORDER_BRIGHT, 1);

        // Page number & title on right of card
        let num_s = format!("Page {:02}", abs + 1);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            card.left + 58,
            card.top + 8,
            &num_s,
            if active { ACCENT_ROSE } else { TEXT_PRIMARY },
            card,
        );
        let lbl = fit_text(Weight::Regular, 12, &page.label, 72);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            card.left + 58,
            card.top + 28,
            &lbl,
            TEXT_SECONDARY,
            card,
        );
        let meta = format!("{} fr", page.frames.len());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            card.left + 58,
            card.top + 48,
            &meta,
            TEXT_MUTED,
            card,
        );
    }

    draw_btn(
        surf,
        font,
        lay.btn_pages_prev,
        "Pg Up",
        if eng.page_scroll > 0 {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnPagesPrev),
        eng.pressed == Some(HitTarget::BtnPagesPrev),
    );
    draw_btn(
        surf,
        font,
        lay.btn_pages_next,
        "Pg Dn",
        if eng.page_scroll + PAGE_VISIBLE < eng.page_count() {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnPagesNext),
        eng.pressed == Some(HitTarget::BtnPagesNext),
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        10,
        441,
        "INSERT FRAME",
        TEXT_MUTED,
        Rect::from_xywh(8, 440, 136, 18),
    );
    for (r, lbl, hit) in [
        (lay.btn_add_text, "+Text", HitTarget::BtnAddText),
        (lay.btn_add_shape, "+Shape", HitTarget::BtnAddShape),
        (lay.btn_add_quote, "+Quote", HitTarget::BtnAddQuote),
        (lay.btn_add_image, "+Image", HitTarget::BtnAddImage),
        (lay.btn_add_rule, "+Divider Rule", HitTarget::BtnAddRule),
    ] {
        draw_btn(
            surf,
            font,
            r,
            lbl,
            BtnStyle::Normal,
            eng.hover == Some(hit),
            eng.pressed == Some(hit),
        );
    }
}

fn paint_stage(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &DesignEngine,
    lay: &Layout,
    flows: &[ResolvedFrameFlow],
) {
    surf.fill_rect(lay.stage, BG_STAGE);
    let (pw, ph) = eng.pub_doc.page_size_pt();
    let slots = lay.page_slots(&eng.pub_doc, eng.current_page, eng.view_mode);

    let spread_desc = if slots.len() == 2 {
        format!("Spread {}-{}", slots[0].0 + 1, slots[1].0 + 1)
    } else {
        format!("Page {}", eng.current_page + 1)
    };
    let banner = format!(
        "{} / {} · {} ({}x{}pt) · {} Cols · Master {}",
        spread_desc,
        eng.page_count(),
        eng.pub_doc.preset.name(),
        pw,
        ph,
        eng.pub_doc.guides.columns,
        if eng.pub_doc.master.enabled { "ON" } else { "OFF" }
    );
    let fitted = fit_text(Weight::Bold, 12, &banner, lay.stage_bar.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.stage_bar.left + 2,
        lay.stage_bar.top + 3,
        &fitted,
        TEXT_SECONDARY,
        lay.stage_bar,
    );

    // Subtle pasteboard frame
    surf.fill_rounded_rect(lay.canvas_viewport, 6, Color::rgb(17, 21, 33));
    surf.draw_rounded_outline(lay.canvas_viewport, 6, BORDER_SUBTLE);

    if let (Some(first), Some(last)) = (slots.first(), slots.last()) {
        let union = Rect::new(first.1.left, first.1.top, last.1.right, last.1.bottom);
        surf.draw_drop_shadow(union, 5, 10, lay.canvas_viewport);

        // Optional outer crop marks & bleed box
        if eng.pub_doc.guides.show_crop_marks {
            let bleed_r = Rect::new(union.left - 5, union.top - 5, union.right + 5, union.bottom + 5);
            surf.draw_rect_outline(bleed_r.intersect(lay.canvas_viewport), ACCENT_ROSE, 1);
            let mk = Color::rgb(226, 232, 240);
            let gap = 4;
            let len = 10;
            for &(x0, y0, x1, y1) in &[
                (union.left - gap - len, union.top, union.left - gap, union.top),
                (union.left, union.top - gap - len, union.left, union.top - gap),
                (union.right + gap, union.top, union.right + gap + len, union.top),
                (union.right, union.top - gap - len, union.right, union.top - gap),
                (union.left - gap - len, union.bottom, union.left - gap, union.bottom),
                (union.left, union.bottom + gap, union.left, union.bottom + gap + len),
                (union.right + gap, union.bottom, union.right + gap + len, union.bottom),
                (union.right, union.bottom + gap, union.right, union.bottom + gap + len),
            ] {
                let r = Rect::new(x0.min(x1), y0.min(y1), x0.max(x1) + 1, y0.max(y1) + 1)
                    .intersect(lay.canvas_viewport);
                surf.fill_rect(r, mk);
            }
        }
    }

    for &(pi, prect) in &slots {
        let sel = if pi == eng.current_page {
            eng.selected_frame
        } else {
            None
        };
        paint_page_sheet(surf, font, &eng.pub_doc, pi, flows, prect, sel, false);
        let border_col = if pi == eng.current_page {
            ACCENT_SKY
        } else {
            BORDER_BRIGHT
        };
        surf.draw_rect_outline(prect, border_col, 1);
    }

    // Center spine crease in 2-page facing spread
    if slots.len() == 2 {
        let sx = slots[0].1.right;
        let spine = Rect::new(sx - 1, slots[0].1.top, sx + 1, slots[0].1.bottom);
        surf.fill_rect(spine, Color::rgb(71, 85, 105));
    }
}

fn paint_input_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    hovered: bool,
) {
    let border = if focused {
        ACCENT_CRIMSON
    } else if hovered {
        BORDER_BRIGHT
    } else {
        BORDER_SUBTLE
    };
    surf.fill_rounded_rect(rect, 5, BG_INSET);
    surf.draw_rounded_outline(rect, 5, border);

    let clip = Rect::new(rect.left + 6, rect.top + 4, rect.right - 6, rect.bottom - 4);
    let max_lines = ((clip.height() / 15).max(1)) as usize;
    if text.is_empty() && !focused {
        let ty = if max_lines == 1 {
            rect.top + (rect.height() - FONT_H) / 2
        } else {
            clip.top
        };
        let ph = fit_text(Weight::Regular, 12, placeholder, clip.width());
        fonts::draw_text(surf, font, Weight::Regular, 12, clip.left, ty, &ph, TEXT_MUTED, clip);
        return;
    }

    if max_lines == 1 {
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        let line = if focused {
            let shown = format!("{text}|");
            fit_text_tail(Weight::Regular, 12, &shown, clip.width())
        } else {
            fit_text(Weight::Regular, 12, text, clip.width())
        };
        fonts::draw_text(surf, font, Weight::Regular, 12, clip.left, ty, &line, TEXT_PRIMARY, clip);
        return;
    }

    if !focused {
        let lines = wrap_frame_pixels(Weight::Regular, 12, text, clip.width(), max_lines);
        let mut y = clip.top;
        for line in &lines {
            if y + 10 > clip.bottom {
                break;
            }
            fonts::draw_text(surf, font, Weight::Regular, 12, clip.left, y, line, TEXT_PRIMARY, clip);
            y += 15;
        }
        return;
    }

    let mut shown = String::from(text);
    shown.push('|');
    let lines = wrap_ui_lines(Weight::Regular, 12, &shown, clip.width(), max_lines + 4);
    let skip = lines.len().saturating_sub(max_lines);
    let mut y = clip.top;
    for line in lines.iter().skip(skip) {
        if y + 10 > clip.bottom {
            break;
        }
        fonts::draw_text(surf, font, Weight::Regular, 12, clip.left, y, line, TEXT_PRIMARY, clip);
        y += 15;
    }
}

fn paint_inspector(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &DesignEngine, lay: &Layout) {
    surf.fill_rect(lay.inspector, BG_INSPECTOR);
    surf.fill_rect(
        Rect::new(lay.inspector.left, lay.inspector.top, lay.inspector.left + 1, lay.inspector.bottom),
        BORDER_SUBTLE,
    );

    for (r, lbl, tab, hit) in [
        (lay.tab_frame, "Frame", InspectorTab::Frame, HitTarget::TabFrame),
        (lay.tab_layout, "Layout", InspectorTab::Layout, HitTarget::TabLayout),
        (lay.tab_files, "Files", InspectorTab::Files, HitTarget::TabFiles),
    ] {
        draw_btn(
            surf,
            font,
            r,
            lbl,
            if eng.inspector_tab == tab {
                BtnStyle::ActiveSky
            } else {
                BtnStyle::Normal
            },
            eng.hover == Some(hit),
            eng.pressed == Some(hit),
        );
    }

    match eng.inspector_tab {
        InspectorTab::Frame => {
            let page = eng.active_page();
            for vis in 0..FRAME_VISIBLE {
                let row = lay.frame_row(vis);
                let abs = eng.frame_scroll + vis;
                if let Some(f) = page.frames.get(abs) {
                    let sel = eng.selected_frame == Some(abs);
                    let hov = eng.hover == Some(HitTarget::FrameRow(vis));
                    surf.fill_rounded_rect(
                        row,
                        4,
                        if sel {
                            BG_ROW_ACTIVE
                        } else if hov {
                            BG_ROW_HOVER
                        } else {
                            BG_ROW
                        },
                    );
                    surf.draw_rounded_outline(row, 4, if sel { ACCENT_CRIMSON } else { BORDER_SUBTLE });
                    let weight = if sel { Weight::Bold } else { Weight::Regular };
                    let rclip = Rect::new(row.left + 4, row.top + 1, row.right - 4, row.bottom - 1);
                    let lbl = fit_text(weight, 12, &f.short_label(), rclip.width() - 4);
                    fonts::draw_text(
                        surf,
                        font,
                        weight,
                        12,
                        row.left + 6,
                        row.top + 3,
                        &lbl,
                        if sel { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        rclip,
                    );
                }
            }

            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                lay.frame_text_hdr.left,
                lay.frame_text_hdr.top,
                "FRAME CONTENT",
                TEXT_MUTED,
                lay.frame_text_hdr,
            );
            let txt = eng.active_frame().map(|f| f.text.as_str()).unwrap_or("");
            paint_input_box(
                surf,
                font,
                lay.frame_text_input,
                txt,
                "Select a frame to edit copy...",
                eng.focus == FocusField::FrameText,
                eng.hover == Some(HitTarget::FrameTextInput),
            );

            let has_f = eng.active_frame().is_some();
            let dis = if has_f { BtnStyle::Normal } else { BtnStyle::Disabled };
            let style_lbl = eng
                .active_frame()
                .map(|f| {
                    if f.kind == FrameKind::ImagePlaceholder {
                        f.motif.name()
                    } else {
                        f.style.name()
                    }
                })
                .unwrap_or("Style");
            draw_btn(
                surf,
                font,
                lay.btn_style,
                style_lbl,
                dis,
                eng.hover == Some(HitTarget::BtnStyle),
                eng.pressed == Some(HitTarget::BtnStyle),
            );
            let cur_align = eng.active_frame().map(|f| f.align);
            for (r, lbl, al, hit) in [
                (lay.btn_align_l, "L", TextAlign::Left, HitTarget::BtnAlignL),
                (lay.btn_align_c, "C", TextAlign::Center, HitTarget::BtnAlignC),
                (lay.btn_align_r, "R", TextAlign::Right, HitTarget::BtnAlignR),
            ] {
                let st = if !has_f {
                    BtnStyle::Disabled
                } else if cur_align == Some(al) {
                    BtnStyle::ActiveSky
                } else {
                    BtnStyle::Normal
                };
                draw_btn(surf, font, r, lbl, st, eng.hover == Some(hit), eng.pressed == Some(hit));
            }

            let is_text = eng.active_frame().is_some_and(|f| f.kind == FrameKind::Text);
            let is_linked = eng.active_frame().is_some_and(|f| f.next_frame_id.is_some());
            draw_btn(
                surf,
                font,
                lay.btn_link_flow,
                if is_linked { "Unlk" } else { "Link" },
                if !is_text {
                    BtnStyle::Disabled
                } else if is_linked {
                    BtnStyle::ActiveTeal
                } else {
                    BtnStyle::Normal
                },
                eng.hover == Some(HitTarget::BtnLinkFlow),
                eng.pressed == Some(HitTarget::BtnLinkFlow),
            );

            let tgt = format!("Color: {}", eng.color_target.name());
            draw_btn(
                surf,
                font,
                lay.btn_color_target,
                &tgt,
                dis,
                eng.hover == Some(HitTarget::BtnColorTarget),
                eng.pressed == Some(HitTarget::BtnColorTarget),
            );
            draw_btn(
                surf,
                font,
                lay.btn_z_down,
                "Z-Bk",
                dis,
                eng.hover == Some(HitTarget::BtnZDown),
                eng.pressed == Some(HitTarget::BtnZDown),
            );
            draw_btn(
                surf,
                font,
                lay.btn_z_up,
                "Z-Fr",
                dis,
                eng.hover == Some(HitTarget::BtnZUp),
                eng.pressed == Some(HitTarget::BtnZUp),
            );

            for (i, &c) in EDITORIAL_SWATCHES.iter().enumerate() {
                let sr = lay.swatch(i);
                surf.fill_rounded_rect(sr, 4, c.to_gui());
                surf.draw_rounded_outline(
                    sr,
                    4,
                    if eng.hover == Some(HitTarget::Swatch(i)) {
                        Color::rgb(255, 255, 255)
                    } else {
                        BORDER_BRIGHT
                    },
                );
            }

            let geom = eng
                .active_frame()
                .map(|f| format!("GEOM ({},{}) {}x{}pt", f.x, f.y, f.w, f.h))
                .unwrap_or_else(|| String::from("FRAME GEOMETRY"));
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                672,
                391,
                &geom,
                TEXT_MUTED,
                Rect::from_xywh(672, 390, 220, 18),
            );

            for (r, lbl, hit) in [
                (lay.btn_move_l, "<", HitTarget::BtnMoveL),
                (lay.btn_move_u, "^", HitTarget::BtnMoveU),
                (lay.btn_move_d, "v", HitTarget::BtnMoveD),
                (lay.btn_move_r, ">", HitTarget::BtnMoveR),
                (lay.btn_w_dec, "W-", HitTarget::BtnWDec),
                (lay.btn_w_inc, "W+", HitTarget::BtnWInc),
                (lay.btn_h_dec, "H-", HitTarget::BtnHDec),
                (lay.btn_h_inc, "H+", HitTarget::BtnHInc),
                (lay.btn_snap_col, "Snap Col", HitTarget::BtnSnapCol),
                (lay.btn_dup_frame, "Dup Frame", HitTarget::BtnDupFrame),
            ] {
                draw_btn(surf, font, r, lbl, dis, eng.hover == Some(hit), eng.pressed == Some(hit));
            }

            // Linked flow / overset diagnostic banner
            let badge = format_flow_badge(eng);
            let badge_col = if badge.starts_with("OVERSET") {
                ACCENT_ROSE
            } else if badge.contains("Linked") || badge.contains("Flow") || badge.contains("Continued") {
                ACCENT_TEAL
            } else {
                TEXT_MUTED
            };
            let bfit = fit_text(Weight::Bold, 12, &badge, 220);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                672,
                505,
                &bfit,
                badge_col,
                Rect::from_xywh(672, 502, 220, 22),
            );

            draw_btn(
                surf,
                font,
                lay.btn_del_frame,
                "Delete Frame",
                if has_f { BtnStyle::Danger } else { BtnStyle::Disabled },
                eng.hover == Some(HitTarget::BtnDelFrame),
                eng.pressed == Some(HitTarget::BtnDelFrame),
            );
        }
        InspectorTab::Layout => {
            draw_checkbox_row(
                surf,
                font,
                lay.chk_master,
                "Enable Master Page",
                eng.pub_doc.master.enabled,
                eng.hover == Some(HitTarget::ChkMaster),
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                672,
                138,
                "MASTER RUNNING HEADER",
                TEXT_MUTED,
                Rect::from_xywh(672, 138, 220, 16),
            );
            paint_input_box(
                surf,
                font,
                lay.input_master_hdr,
                &eng.pub_doc.master.header_text,
                "Header text...",
                eng.focus == FocusField::MasterHeader,
                eng.hover == Some(HitTarget::InputMasterHdr),
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                672,
                190,
                "MASTER RUNNING FOOTER",
                TEXT_MUTED,
                Rect::from_xywh(672, 190, 220, 16),
            );
            paint_input_box(
                surf,
                font,
                lay.input_master_ftr,
                &eng.pub_doc.master.footer_text,
                "Footer text...",
                eng.focus == FocusField::MasterFooter,
                eng.hover == Some(HitTarget::InputMasterFtr),
            );
            draw_checkbox_row(
                surf,
                font,
                lay.chk_folio,
                "Auto Folio Page Numbers",
                eng.pub_doc.master.show_folio,
                eng.hover == Some(HitTarget::ChkFolio),
            );

            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                672,
                276,
                "PAGE PRESET",
                TEXT_MUTED,
                Rect::from_xywh(672, 276, 220, 18),
            );
            for (r, lbl, preset, hit) in [
                (lay.btn_preset_a4, "A4", crate::model::PagePreset::A4, HitTarget::BtnPresetA4),
                (lay.btn_preset_letter, "Letter", crate::model::PagePreset::Letter, HitTarget::BtnPresetLetter),
                (lay.btn_preset_mag, "Mag", crate::model::PagePreset::Magazine, HitTarget::BtnPresetMag),
            ] {
                draw_btn(
                    surf,
                    font,
                    r,
                    lbl,
                    if eng.pub_doc.preset == preset {
                        BtnStyle::ActiveSky
                    } else {
                        BtnStyle::Normal
                    },
                    eng.hover == Some(hit),
                    eng.pressed == Some(hit),
                );
            }

            let col_hdr = format!(
                "COLUMNS ({}) · MAR {} · GUT {}",
                eng.pub_doc.guides.columns,
                eng.pub_doc.guides.margin_top,
                eng.pub_doc.guides.gutter
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                672,
                330,
                &col_hdr,
                TEXT_MUTED,
                Rect::from_xywh(672, 330, 220, 18),
            );
            for (r, lbl, cols, hit) in [
                (lay.btn_col_1, "1 Col", 1u8, HitTarget::BtnCol1),
                (lay.btn_col_2, "2 Cols", 2u8, HitTarget::BtnCol2),
                (lay.btn_col_3, "3 Cols", 3u8, HitTarget::BtnCol3),
            ] {
                draw_btn(
                    surf,
                    font,
                    r,
                    lbl,
                    if eng.pub_doc.guides.columns == cols {
                        BtnStyle::ActiveTeal
                    } else {
                        BtnStyle::Normal
                    },
                    eng.hover == Some(hit),
                    eng.pressed == Some(hit),
                );
            }
            for (r, lbl, hit) in [
                (lay.btn_margin_dec, "M-", HitTarget::BtnMarginDec),
                (lay.btn_margin_inc, "M+", HitTarget::BtnMarginInc),
                (lay.btn_gutter_dec, "G-", HitTarget::BtnGutterDec),
                (lay.btn_gutter_inc, "G+", HitTarget::BtnGutterInc),
            ] {
                draw_btn(
                    surf,
                    font,
                    r,
                    lbl,
                    BtnStyle::Normal,
                    eng.hover == Some(hit),
                    eng.pressed == Some(hit),
                );
            }

            draw_checkbox_row(
                surf,
                font,
                lay.chk_guides,
                "Show Margin & Column Guides",
                eng.pub_doc.guides.show_guides,
                eng.hover == Some(HitTarget::ChkGuides),
            );
            draw_checkbox_row(
                surf,
                font,
                lay.chk_crop,
                "Bleed & Printer Crop Marks",
                eng.pub_doc.guides.show_crop_marks,
                eng.hover == Some(HitTarget::ChkCrop),
            );
            draw_checkbox_row(
                surf,
                font,
                lay.chk_spread,
                "Facing-Page Spread View",
                eng.view_mode == ViewMode::Spread,
                eng.hover == Some(HitTarget::ChkSpread),
            );
        }
        InspectorTab::Files => {
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                672,
                108,
                "PUBLICATION PATH (.dpub)",
                TEXT_MUTED,
                Rect::from_xywh(672, 108, 220, 16),
            );
            paint_input_box(
                surf,
                font,
                lay.input_file_path,
                &eng.file_path,
                "/home/magazine.dpub",
                eng.focus == FocusField::FilePath,
                eng.hover == Some(HitTarget::InputFilePath),
            );
            draw_btn(
                surf,
                font,
                lay.btn_files_save,
                "Save .dpub",
                BtnStyle::PrimaryCrimson,
                eng.hover == Some(HitTarget::BtnFilesSave),
                eng.pressed == Some(HitTarget::BtnFilesSave),
            );
            draw_btn(
                surf,
                font,
                lay.btn_files_pdf,
                "Export PDF",
                BtnStyle::Normal,
                eng.hover == Some(HitTarget::BtnFilesPdf),
                eng.pressed == Some(HitTarget::BtnFilesPdf),
            );
            draw_btn(
                surf,
                font,
                lay.btn_files_svg,
                "Export SVG",
                BtnStyle::Normal,
                eng.hover == Some(HitTarget::BtnFilesSvg),
                eng.pressed == Some(HitTarget::BtnFilesSvg),
            );
            draw_btn(
                surf,
                font,
                lay.btn_files_png,
                "Export PNG",
                BtnStyle::Normal,
                eng.hover == Some(HitTarget::BtnFilesPng),
                eng.pressed == Some(HitTarget::BtnFilesPng),
            );

            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                672,
                230,
                "/home/*.dpub FILES",
                TEXT_SECONDARY,
                Rect::from_xywh(672, 228, 140, 18),
            );
            draw_btn(
                surf,
                font,
                lay.btn_files_refresh,
                "Refresh",
                BtnStyle::Normal,
                eng.hover == Some(HitTarget::BtnFilesRefresh),
                eng.pressed == Some(HitTarget::BtnFilesRefresh),
            );

            if eng.home_files.is_empty() {
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    676,
                    268,
                    "No .dpub files yet in /home.",
                    TEXT_MUTED,
                    Rect::from_xywh(672, 260, 220, 30),
                );
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    676,
                    290,
                    "Click Save .dpub to store!",
                    TEXT_MUTED,
                    Rect::from_xywh(672, 286, 220, 30),
                );
            } else {
                for vis in 0..FILES_VISIBLE {
                    let Some(f) = eng.home_files.get(vis) else {
                        break;
                    };
                    let rr = lay.file_row(vis);
                    let active = eng.file_path == f.path;
                    let hov = eng.hover == Some(HitTarget::FileRow(vis));
                    surf.fill_rounded_rect(
                        rr,
                        5,
                        if active {
                            BG_ROW_ACTIVE
                        } else if hov {
                            BG_ROW_HOVER
                        } else {
                            BG_ROW
                        },
                    );
                    surf.draw_rounded_outline(rr, 5, if active { ACCENT_CRIMSON } else { BORDER_SUBTLE });
                    let lbl = fit_text(Weight::Bold, 12, &f.name, rr.width() - 56);
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        rr.left + 8,
                        rr.top + 7,
                        &lbl,
                        TEXT_PRIMARY,
                        rr,
                    );
                    let sz = format!("{}K", (f.size + 1023) / 1024);
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Regular,
                        12,
                        rr.right - 42,
                        rr.top + 7,
                        &sz,
                        TEXT_MUTED,
                        rr,
                    );
                }
            }
        }
    }
}

fn paint_status_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &DesignEngine, lay: &Layout) {
    surf.fill_rect(lay.status_bar, BG_STATUS);
    surf.fill_rect(
        Rect::new(0, lay.status_bar.top, lay.status_bar.right, lay.status_bar.top + 1),
        BORDER_SUBTLE,
    );
    let dot_c = match eng.status_kind {
        StatusKind::Success => ACCENT_EMERALD,
        StatusKind::Warning => ACCENT_AMBER,
        StatusKind::Info => ACCENT_SKY,
    };
    surf.fill_rounded_rect(Rect::from_xywh(10, lay.status_bar.top + 9, 8, 8), 4, dot_c);
    let msg_clip = Rect::new(24, lay.status_bar.top + 2, 620, lay.status_bar.bottom - 2);
    let msg = fit_text(Weight::Regular, 12, &eng.status_msg, msg_clip.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        24,
        lay.status_bar.top + 5,
        &msg,
        TEXT_SECONDARY,
        msg_clip,
    );

    let hint = "Ctrl+S .dpub · Ctrl+E PDF · Ctrl+M Spread · Ctrl+G Guides";
    let hw = fonts::text_width(Weight::Regular, 12, hint);
    let hx = (lay.status_bar.right - hw - 10).max(624);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        hx,
        lay.status_bar.top + 5,
        hint,
        TEXT_MUTED,
        Rect::new(622, lay.status_bar.top + 2, lay.status_bar.right - 6, lay.status_bar.bottom - 2),
    );
}

pub fn paint(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, active: bool, eng: &DesignEngine) {
    let title = if eng.dirty {
        format!("DesignStudio Pro — {} *", eng.pub_doc.title)
    } else {
        format!("DesignStudio Pro — {}", eng.pub_doc.title)
    };
    widgets::draw_window_frame(surf, font, &title, active, true);

    let lay = eng.layout();
    let flows = eng.pub_doc.resolve_all_flows();
    paint_toolbar(surf, font, eng, &lay);
    paint_sidebar(surf, font, eng, &lay, &flows);
    paint_stage(surf, font, eng, &lay, &flows);
    paint_inspector(surf, font, eng, &lay);
    paint_status_bar(surf, font, eng, &lay);
}
