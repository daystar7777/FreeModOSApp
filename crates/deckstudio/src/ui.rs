//! Crisp zero-float integer `uitk` renderer for DeckStudio Pro.
//!
//! Renders dark-glass studio chrome, left live-thumbnail filmstrip, 16:9 center stage
//! with shapes/text/tables and selection handles, speaker notes editor, right Element/Files
//! inspector, and fullscreen Presenter Mode.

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
        DeckEngine, FocusField, HitTarget, InspectorTab, Layout, StatusKind, ELEM_VISIBLE,
        FILES_VISIBLE, THUMB_VISIBLE,
    },
    model::{to_gui_color, ElementKind, ShapeKind, Slide, TextRole, SLIDE_W},
};

// Studio dark-glass chrome palette with warm DeckStudio orange/amber accents
const BG_TOOLBAR_TOP: Color = Color::rgb(24, 30, 44);
const BG_TOOLBAR_BOT: Color = Color::rgb(17, 22, 34);
const BG_SIDEBAR: Color = Color::rgb(15, 20, 32);
const BG_STAGE: Color = Color::rgb(11, 15, 24);
const BG_INSPECTOR: Color = Color::rgb(16, 22, 34);
const BG_STATUS: Color = Color::rgb(12, 16, 26);
const BG_INSET: Color = Color::rgb(9, 13, 22);
const BG_ROW: Color = Color::rgb(23, 31, 48);
const BG_ROW_HOVER: Color = Color::rgb(33, 44, 66);
const BG_ROW_ACTIVE: Color = Color::rgb(46, 56, 82);

const BORDER_SUBTLE: Color = Color::rgb(42, 54, 78);
const BORDER_BRIGHT: Color = Color::rgb(78, 98, 134);
const ACCENT_ORANGE: Color = Color::rgb(234, 88, 12);
const ACCENT_AMBER: Color = Color::rgb(245, 158, 11);
const ACCENT_SKY: Color = Color::rgb(56, 189, 248);
const ACCENT_EMERALD: Color = Color::rgb(52, 211, 153);
const ACCENT_DANGER: Color = Color::rgb(244, 63, 94);

const TEXT_PRIMARY: Color = Color::rgb(241, 245, 251);
const TEXT_SECONDARY: Color = Color::rgb(184, 199, 220);
const TEXT_MUTED: Color = Color::rgb(128, 146, 174);

const BTN_TOP: Color = Color::rgb(35, 46, 68);
const BTN_BOT: Color = Color::rgb(26, 35, 54);
const BTN_HOVER_TOP: Color = Color::rgb(48, 62, 90);
const BTN_HOVER_BOT: Color = Color::rgb(36, 48, 72);
const BTN_PRESSED: Color = Color::rgb(21, 29, 44);
const BTN_DIS_TOP: Color = Color::rgb(22, 29, 42);
const BTN_DIS_BOT: Color = Color::rgb(18, 24, 36);

#[derive(Clone, Copy)]
enum BtnStyle {
    Normal,
    PrimaryOrange,
    ActiveSky,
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
    out.push_str(ell);
    out
}

fn wrap_lines(weight: Weight, px: u16, text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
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
        BtnStyle::Disabled => (BTN_DIS_TOP, BTN_DIS_BOT, Color::rgb(32, 42, 60), TEXT_MUTED),
        BtnStyle::PrimaryOrange => (
            if hovered {
                Color::rgb(234, 88, 12)
            } else {
                Color::rgb(194, 65, 12)
            },
            Color::rgb(154, 52, 18),
            ACCENT_AMBER,
            Color::rgb(255, 250, 240),
        ),
        BtnStyle::ActiveSky => (
            if hovered {
                Color::rgb(38, 84, 136)
            } else {
                Color::rgb(28, 66, 110)
            },
            Color::rgb(20, 50, 86),
            ACCENT_SKY,
            TEXT_PRIMARY,
        ),
        BtnStyle::Danger => (
            if hovered {
                Color::rgb(159, 18, 57)
            } else {
                Color::rgb(112, 24, 48)
            },
            Color::rgb(82, 18, 36),
            ACCENT_DANGER,
            Color::rgb(255, 228, 230),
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

    let weight = if matches!(style, BtnStyle::PrimaryOrange | BtnStyle::ActiveSky) {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let fitted = fit_text(weight, 12, label, rect.width() - 6);
    let tw = fonts::text_width(weight, 12, &fitted);
    let tx = rect.left + ((rect.width() - tw) / 2).max(3);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 2, rect.top + 1, rect.right - 2, rect.bottom - 1);
    fonts::draw_text(surf, font, weight, 12, tx, ty, &fitted, fg, clip);
}

// --- Integer Vector Shape Rasterizers (Zero Float!) ---

fn fill_ellipse_int(surf: &mut SurfaceMut<'_>, rect: Rect, color: Color, clip: Rect) {
    let vis = rect.intersect(clip).intersect(surf.bounds());
    if vis.is_empty() {
        return;
    }
    let rx = (rect.width() / 2).max(1) as i64;
    let ry = (rect.height() / 2).max(1) as i64;
    let cx = rect.left + rect.width() / 2;
    let cy = rect.top + rect.height() / 2;
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    for y in vis.top..vis.bottom {
        let dy = (y - cy) as i64;
        let dy2 = dy * dy;
        if dy2 > ry2 {
            continue;
        }
        let num = rx2 * (ry2 - dy2);
        let dx = (num / ry2).isqrt() as i32;
        let x0 = (cx - dx).max(vis.left);
        let x1 = (cx + dx + 1).min(vis.right);
        if x0 < x1 {
            surf.fill_rect(Rect::new(x0, y, x1, y + 1), color);
        }
    }
}

fn outline_ellipse_int(surf: &mut SurfaceMut<'_>, rect: Rect, color: Color, clip: Rect) {
    let vis = rect.intersect(clip).intersect(surf.bounds());
    if vis.is_empty() {
        return;
    }
    let rx = (rect.width() / 2).max(1) as i64;
    let ry = (rect.height() / 2).max(1) as i64;
    let cx = rect.left + rect.width() / 2;
    let cy = rect.top + rect.height() / 2;
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    for y in vis.top..vis.bottom {
        let dy = (y - cy) as i64;
        let dy2 = dy * dy;
        if dy2 > ry2 {
            continue;
        }
        let dx = ((rx2 * (ry2 - dy2)) / ry2).isqrt() as i32;
        let lx = cx - dx;
        let rx_p = cx + dx;
        if lx >= vis.left && lx < vis.right {
            surf.put_rgb(lx, y, color);
        }
        if rx_p >= vis.left && rx_p < vis.right {
            surf.put_rgb(rx_p, y, color);
        }
        if dy.abs() >= ry - 1 {
            let x0 = lx.max(vis.left);
            let x1 = (rx_p + 1).min(vis.right);
            if x0 < x1 {
                surf.fill_rect(Rect::new(x0, y, x1, y + 1), color);
            }
        }
    }
}

fn fill_right_arrow_int(surf: &mut SurfaceMut<'_>, rect: Rect, color: Color, clip: Rect) {
    let vis = rect.intersect(clip).intersect(surf.bounds());
    if vis.is_empty() {
        return;
    }
    let head_w = (rect.width() * 38 / 100).max(6);
    let shaft_end = (rect.right - head_w).max(rect.left + 2);
    let shaft_pad = (rect.height() * 22 / 100).max(1);
    let shaft = Rect::new(
        rect.left,
        rect.top + shaft_pad,
        shaft_end,
        (rect.bottom - shaft_pad).max(rect.top + shaft_pad + 1),
    )
    .intersect(vis);
    surf.fill_rect(shaft, color);

    let mid_y = rect.top + rect.height() / 2;
    let half_h = (rect.height() / 2).max(1);
    for y in vis.top..vis.bottom {
        let dist = (y - mid_y).abs();
        if dist > half_h {
            continue;
        }
        let span = (head_w * (half_h - dist)) / half_h;
        let x0 = shaft_end.max(vis.left);
        let x1 = (shaft_end + span + 1).min(vis.right);
        if x0 < x1 {
            surf.fill_rect(Rect::new(x0, y, x1, y + 1), color);
        }
    }
}

/// Render a full `Slide` into any 16:9 destination rectangle (stage, presenter, or mini thumbnail).
fn paint_slide_surface(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    slide: &Slide,
    dst: Rect,
    selected_idx: Option<usize>,
    miniature: bool,
) {
    let clip = dst.intersect(surf.bounds());
    if clip.is_empty() {
        return;
    }
    surf.fill_rect(dst, to_gui_color(slide.bg_color));

    for (idx, el) in slide.elements.iter().enumerate() {
        let er = Layout::map_logical_rect(dst, el.x, el.y, el.w, el.h);
        let eclip = er.intersect(clip);
        if eclip.is_empty() {
            continue;
        }

        match &el.kind {
            ElementKind::Shape {
                shape,
                fill,
                stroke,
                label,
                label_color,
                font_size,
                bold,
            } => {
                let fc = to_gui_color(*fill);
                match shape {
                    ShapeKind::Rect => {
                        surf.fill_rect(eclip, fc);
                        if let Some(st) = stroke {
                            surf.draw_rect_outline(er.intersect(clip), to_gui_color(*st), 1);
                        }
                    }
                    ShapeKind::RoundRect => {
                        let rad = if miniature { 3 } else { 8 };
                        surf.fill_rounded_rect(er.intersect(clip), rad, fc);
                        if let Some(st) = stroke {
                            surf.draw_rounded_outline(er.intersect(clip), rad, to_gui_color(*st));
                        }
                    }
                    ShapeKind::Ellipse => {
                        fill_ellipse_int(surf, er, fc, clip);
                        if let Some(st) = stroke {
                            outline_ellipse_int(surf, er, to_gui_color(*st), clip);
                        }
                    }
                    ShapeKind::Arrow => {
                        fill_right_arrow_int(surf, er, fc, clip);
                    }
                }

                if !miniature && !label.trim().is_empty() {
                    let w = if *bold { Weight::Bold } else { Weight::Regular };
                    let mut scaled_px =
                        ((*font_size as i32 * dst.width()) / SLIDE_W).clamp(10, 24) as u16;
                    let max_w = (er.width() - 8).max(16);
                    let mut lines = wrap_lines(w, scaled_px, label, max_w, 5);
                    let mut lh = (scaled_px as i32 + 3).max(15);
                    while scaled_px > 10 && (lines.len() as i32) * lh > er.height() {
                        scaled_px = scaled_px.saturating_sub(2).max(10);
                        lines = wrap_lines(w, scaled_px, label, max_w, 5);
                        lh = (scaled_px as i32 + 3).max(15);
                    }
                    let mut y = if lines.len() <= 1 {
                        er.top + (er.height() - FONT_H) / 2
                    } else {
                        let block_h = (lines.len() as i32 - 1) * lh + FONT_H;
                        er.top + ((er.height() - block_h) / 2).max(1)
                    };
                    let fg = to_gui_color(*label_color);
                    for line in &lines {
                        if y + 6 > er.bottom {
                            break;
                        }
                        let tw = fonts::text_width(w, scaled_px, line);
                        let tx = er.left + ((er.width() - tw) / 2).max(4);
                        fonts::draw_text(surf, font, w, scaled_px, tx, y, line, fg, eclip);
                        y += lh;
                    }
                }
            }
            ElementKind::TextBox {
                text,
                role,
                font_size,
                bold,
                color,
                fill,
                border,
            } => {
                if let Some(f) = fill {
                    let rad = if miniature { 2 } else { 6 };
                    surf.fill_rounded_rect(er.intersect(clip), rad, to_gui_color(*f));
                }
                if let Some(b) = border {
                    let rad = if miniature { 2 } else { 6 };
                    surf.draw_rounded_outline(er.intersect(clip), rad, to_gui_color(*b));
                }
                if miniature {
                    // Miniature schematic bar for text blocks
                    let bar_h = if *role == TextRole::Title { 4 } else { 2 };
                    let fg = to_gui_color(*color);
                    let line_count = text.lines().count().clamp(1, 4);
                    for li in 0..line_count {
                        let by = er.top + 3 + (li as i32) * (bar_h + 3);
                        if by + bar_h >= er.bottom {
                            break;
                        }
                        let bw = ((er.width() - 6) * (100 - (li as i32) * 14) / 100).max(8);
                        surf.fill_rect(
                            Rect::from_xywh(er.left + 3, by, bw, bar_h).intersect(eclip),
                            fg,
                        );
                    }
                } else {
                    let scaled_px = if *role == TextRole::Title {
                        ((*font_size as i32 * dst.width() * 115) / (SLIDE_W * 100)).clamp(14, 32)
                            as u16
                    } else {
                        ((*font_size as i32 * dst.width()) / SLIDE_W).clamp(12, 24) as u16
                    };
                    let w = if *bold { Weight::Bold } else { Weight::Regular };
                    let pad = 6;
                    let lh = (scaled_px as i32 + 5).max(16);
                    let top_pad = if scaled_px > FONT_H as u16 {
                        ((scaled_px as i32 - FONT_H) / 2 + pad).max(pad)
                    } else {
                        pad
                    };
                    let mut y = er.top + top_pad;
                    let fg = to_gui_color(*color);
                    let max_w = (er.width() - pad * 2).max(20);
                    for raw_line in text.split('\n') {
                        if y + 10 > er.bottom {
                            break;
                        }
                        let decorated =
                            if *role == TextRole::Bullets && !raw_line.trim().is_empty() {
                                format!("• {raw_line}")
                            } else {
                                String::from(raw_line)
                            };
                        let wrapped = wrap_lines(w, scaled_px, &decorated, max_w, 4);
                        for line in &wrapped {
                            if y + 10 > er.bottom {
                                break;
                            }
                            fonts::draw_text(
                                surf,
                                font,
                                w,
                                scaled_px,
                                er.left + pad,
                                y,
                                line,
                                fg,
                                eclip,
                            );
                            y += lh;
                        }
                    }
                }
            }
            ElementKind::Table {
                rows,
                header_bg,
                header_fg,
                cell_bg,
                cell_alt_bg,
                cell_fg,
                border,
            } => {
                let nr = rows.len().max(1) as i32;
                let nc = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1) as i32;
                let bcol = to_gui_color(*border);
                for (ri, row) in rows.iter().enumerate() {
                    let ry0 = er.top + ((ri as i32) * er.height()) / nr;
                    let ry1 = er.top + (((ri as i32) + 1) * er.height()) / nr;
                    let is_hdr = ri == 0;
                    let bg = to_gui_color(if is_hdr {
                        *header_bg
                    } else if ri % 2 == 1 {
                        *cell_bg
                    } else {
                        *cell_alt_bg
                    });
                    let fg = to_gui_color(if is_hdr { *header_fg } else { *cell_fg });
                    for ci in 0..(nc as usize) {
                        let cx0 = er.left + ((ci as i32) * er.width()) / nc;
                        let cx1 = er.left + (((ci as i32) + 1) * er.width()) / nc;
                        let cell_r = Rect::new(cx0, ry0, cx1, ry1).intersect(clip);
                        surf.fill_rect(cell_r, bg);
                        surf.draw_rect_outline(cell_r, bcol, 1);
                        if !miniature {
                            if let Some(txt) = row.get(ci) {
                                let px: u16 = if dst.width() > 600 { 14 } else { 12 };
                                let w = if is_hdr { Weight::Bold } else { Weight::Regular };
                                let fitted = fit_text(w, px, txt, cell_r.width() - 6);
                                let ty = cell_r.top + (cell_r.height() - FONT_H) / 2;
                                fonts::draw_text(
                                    surf,
                                    font,
                                    w,
                                    px,
                                    cell_r.left + 4,
                                    ty,
                                    &fitted,
                                    fg,
                                    cell_r,
                                );
                            }
                        }
                    }
                }
            }
        }

        // Draw crisp selection box & 4 corner handles around selected element
        if !miniature && selected_idx == Some(idx) {
            let sel_r = er.intersect(clip);
            surf.draw_rect_outline(sel_r, ACCENT_AMBER, 2);
            let h = 6;
            for (hx, hy) in [
                (sel_r.left - 2, sel_r.top - 2),
                (sel_r.right - h + 2, sel_r.top - 2),
                (sel_r.left - 2, sel_r.bottom - h + 2),
                (sel_r.right - h + 2, sel_r.bottom - h + 2),
            ] {
                let hr = Rect::from_xywh(hx, hy, h, h).intersect(clip);
                surf.fill_rect(hr, Color::rgb(255, 255, 255));
                surf.draw_rect_outline(hr, ACCENT_ORANGE, 1);
            }
        }
    }
}

fn paint_toolbar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &DeckEngine, lay: &Layout) {
    surf.fill_vgrad_rect(lay.toolbar, BG_TOOLBAR_TOP, BG_TOOLBAR_BOT);
    surf.fill_rect(
        Rect::new(0, lay.toolbar.bottom - 1, lay.toolbar.right, lay.toolbar.bottom),
        BORDER_SUBTLE,
    );

    for &dx in &[285, 447, 579, 773] {
        surf.fill_rect(Rect::new(dx, 39, dx + 1, 61), BORDER_SUBTLE);
    }

    let btns: [(Rect, &str, HitTarget, BtnStyle); 15] = [
        (lay.btn_new, "New", HitTarget::BtnNew, BtnStyle::Normal),
        (
            lay.btn_open,
            "Open",
            HitTarget::BtnOpen,
            if eng.inspector_tab == InspectorTab::Files {
                BtnStyle::ActiveSky
            } else {
                BtnStyle::Normal
            },
        ),
        (lay.btn_save, "Save", HitTarget::BtnSave, BtnStyle::Normal),
        (lay.btn_pdf, "PDF", HitTarget::BtnPdf, BtnStyle::Normal),
        (
            lay.btn_present,
            "Present",
            HitTarget::BtnPresent,
            BtnStyle::PrimaryOrange,
        ),
        (lay.btn_add_slide, "+Slide", HitTarget::BtnAddSlide, BtnStyle::Normal),
        (lay.btn_dup_slide, "Dup", HitTarget::BtnDupSlide, BtnStyle::Normal),
        (
            lay.btn_del_slide,
            "Del",
            HitTarget::BtnDelSlide,
            if eng.slide_count() > 1 {
                BtnStyle::Normal
            } else {
                BtnStyle::Disabled
            },
        ),
        (lay.btn_theme, "Theme", HitTarget::BtnTheme, BtnStyle::Normal),
        (lay.btn_layout, "Layout", HitTarget::BtnLayout, BtnStyle::Normal),
        (lay.btn_add_text, "+Text", HitTarget::BtnAddText, BtnStyle::Normal),
        (lay.btn_add_shape, "+Shape", HitTarget::BtnAddShape, BtnStyle::Normal),
        (lay.btn_add_table, "+Table", HitTarget::BtnAddTable, BtnStyle::Normal),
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

fn paint_filmstrip(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &DeckEngine, lay: &Layout) {
    surf.fill_rect(lay.filmstrip, BG_SIDEBAR);
    surf.fill_rect(
        Rect::new(
            lay.filmstrip.right - 1,
            lay.filmstrip.top,
            lay.filmstrip.right,
            lay.filmstrip.bottom,
        ),
        BORDER_SUBTLE,
    );

    let hdr = format!("SLIDES ({})", eng.slide_count());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.filmstrip_hdr.left,
        lay.filmstrip_hdr.top + 3,
        &hdr,
        TEXT_SECONDARY,
        lay.filmstrip_hdr,
    );

    draw_btn(
        surf,
        font,
        lay.btn_slide_up,
        "^",
        if eng.current_slide > 0 {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnSlideUp),
        eng.pressed == Some(HitTarget::BtnSlideUp),
    );
    draw_btn(
        surf,
        font,
        lay.btn_slide_down,
        "v",
        if eng.current_slide + 1 < eng.slide_count() {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnSlideDown),
        eng.pressed == Some(HitTarget::BtnSlideDown),
    );

    for vis in 0..THUMB_VISIBLE {
        let abs = eng.film_scroll + vis;
        let Some(slide) = eng.deck.slides.get(abs) else {
            break;
        };
        let card = lay.thumb_rect(vis);
        let active = abs == eng.current_slide;
        let hovered = eng.hover == Some(HitTarget::Thumb(vis));
        let card_bg = if active {
            Color::rgb(42, 34, 28)
        } else if hovered {
            BG_ROW_HOVER
        } else {
            BG_ROW
        };
        let border = if active {
            ACCENT_AMBER
        } else if hovered {
            BORDER_BRIGHT
        } else {
            BORDER_SUBTLE
        };
        surf.fill_rounded_rect(card, 6, card_bg);
        surf.draw_rounded_outline(card, 6, border);

        // Live 16:9 miniature slide preview (`120 x 68` inside card)
        let mini = Rect::from_xywh(card.left + 4, card.top + 5, 120, 68);
        paint_slide_surface(surf, font, slide, mini, None, true);
        surf.draw_rect_outline(mini, BORDER_SUBTLE, 1);

        // Slide number badge pill in top-left of card
        let badge = Rect::from_xywh(card.left + 6, card.top + 7, 22, 16);
        surf.fill_rounded_rect(
            badge,
            3,
            if active { ACCENT_ORANGE } else { Color::rgb(15, 23, 42) },
        );
        let num_s = format!("{}", abs + 1);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            badge.left + 6,
            badge.top,
            &num_s,
            TEXT_PRIMARY,
            badge,
        );
    }

    draw_btn(
        surf,
        font,
        lay.btn_film_prev,
        "Up",
        if eng.film_scroll > 0 {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnFilmPrev),
        eng.pressed == Some(HitTarget::BtnFilmPrev),
    );
    draw_btn(
        surf,
        font,
        lay.btn_film_next,
        "Down",
        if eng.film_scroll + THUMB_VISIBLE < eng.slide_count() {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnFilmNext),
        eng.pressed == Some(HitTarget::BtnFilmNext),
    );
}

fn paint_multiline_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    hovered: bool,
) {
    let border = if focused {
        ACCENT_AMBER
    } else if hovered {
        BORDER_BRIGHT
    } else {
        BORDER_SUBTLE
    };
    surf.fill_rounded_rect(rect, 5, BG_INSET);
    surf.draw_rounded_outline(rect, 5, border);

    let clip = Rect::new(rect.left + 6, rect.top + 4, rect.right - 6, rect.bottom - 4);
    if text.is_empty() && !focused {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            clip.left,
            clip.top,
            placeholder,
            TEXT_MUTED,
            clip,
        );
        return;
    }

    let mut shown = String::from(text);
    if focused {
        shown.push('|');
    }
    let max_lines = ((clip.height() / 16).max(1)) as usize;
    let lines = wrap_lines(Weight::Regular, 12, &shown, clip.width(), max_lines + 4);
    let skip = lines.len().saturating_sub(max_lines);
    let mut y = clip.top;
    for line in lines.iter().skip(skip) {
        if y + 12 > clip.bottom {
            break;
        }
        fonts::draw_text(surf, font, Weight::Regular, 12, clip.left, y, line, TEXT_PRIMARY, clip);
        y += 16;
    }
}

fn paint_stage(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &DeckEngine, lay: &Layout) {
    surf.fill_rect(lay.stage, BG_STAGE);

    let slide = eng.active_slide();
    let banner = format!(
        "Slide {} / {}  ·  {}  ·  {}",
        eng.current_slide + 1,
        eng.slide_count(),
        eng.deck.theme.name(),
        slide.layout.name()
    );
    let fitted = fit_text(Weight::Bold, 12, &banner, lay.stage_bar.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.stage_bar.left + 4,
        lay.stage_bar.top + 4,
        &fitted,
        TEXT_SECONDARY,
        lay.stage_bar,
    );

    // Subtle elevation frame + 16:9 live slide canvas
    surf.draw_drop_shadow(lay.canvas, 4, 8, lay.stage);
    paint_slide_surface(surf, font, slide, lay.canvas, eng.selected_elem, false);
    surf.draw_rect_outline(lay.canvas, BORDER_BRIGHT, 1);

    // Speaker notes header + editable box
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.notes_hdr.left,
        lay.notes_hdr.top + 2,
        "SPEAKER NOTES (Saved to OOXML notesSlide XML)",
        TEXT_MUTED,
        lay.notes_hdr,
    );
    paint_multiline_box(
        surf,
        font,
        lay.notes_input,
        &slide.notes,
        "Click here to add speaker notes for this slide...",
        eng.focus == FocusField::SpeakerNotes,
        eng.hover == Some(HitTarget::NotesInput),
    );
}

fn paint_inspector(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &DeckEngine, lay: &Layout) {
    surf.fill_rect(lay.inspector, BG_INSPECTOR);
    surf.fill_rect(
        Rect::new(
            lay.inspector.left,
            lay.inspector.top,
            lay.inspector.left + 1,
            lay.inspector.bottom,
        ),
        BORDER_SUBTLE,
    );

    draw_btn(
        surf,
        font,
        lay.tab_element,
        "Element",
        if eng.inspector_tab == InspectorTab::Element {
            BtnStyle::ActiveSky
        } else {
            BtnStyle::Normal
        },
        eng.hover == Some(HitTarget::TabElement),
        eng.pressed == Some(HitTarget::TabElement),
    );
    draw_btn(
        surf,
        font,
        lay.tab_files,
        "Files",
        if eng.inspector_tab == InspectorTab::Files {
            BtnStyle::ActiveSky
        } else {
            BtnStyle::Normal
        },
        eng.hover == Some(HitTarget::TabFiles),
        eng.pressed == Some(HitTarget::TabFiles),
    );

    match eng.inspector_tab {
        InspectorTab::Element => {
            let slide = eng.active_slide();
            for vis in 0..ELEM_VISIBLE {
                let row = lay.elem_row(vis);
                let abs = eng.elem_scroll + vis;
                if let Some(el) = slide.elements.get(abs) {
                    let sel = eng.selected_elem == Some(abs);
                    let hov = eng.hover == Some(HitTarget::ElemRow(vis));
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
                    surf.draw_rounded_outline(
                        row,
                        4,
                        if sel { ACCENT_AMBER } else { BORDER_SUBTLE },
                    );
                    let lbl = fit_text(Weight::Regular, 12, &el.short_label(), row.width() - 10);
                    fonts::draw_text(
                        surf,
                        font,
                        if sel { Weight::Bold } else { Weight::Regular },
                        12,
                        row.left + 6,
                        row.top + 3,
                        &lbl,
                        if sel { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        row,
                    );
                }
            }

            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                lay.elem_text_hdr.left,
                lay.elem_text_hdr.top,
                "ELEMENT TEXT",
                TEXT_MUTED,
                lay.elem_text_hdr,
            );
            let el_val = eng
                .active_element()
                .map(|e| e.text_value())
                .unwrap_or_default();
            paint_multiline_box(
                surf,
                font,
                lay.elem_text_input,
                &el_val,
                "Select an element to edit text...",
                eng.focus == FocusField::ElementText,
                eng.hover == Some(HitTarget::ElemTextInput),
            );

            let has_el = eng.active_element().is_some();
            let dis = if has_el {
                BtnStyle::Normal
            } else {
                BtnStyle::Disabled
            };
            draw_btn(
                surf,
                font,
                lay.btn_font_dec,
                "A-",
                dis,
                eng.hover == Some(HitTarget::BtnFontDec),
                eng.pressed == Some(HitTarget::BtnFontDec),
            );
            surf.fill_rounded_rect(lay.font_badge, 5, BG_INSET);
            surf.draw_rounded_outline(lay.font_badge, 5, BORDER_SUBTLE);
            let pt_s = eng
                .active_element()
                .map(|e| format!("{}pt", e.font_size()))
                .unwrap_or_else(|| String::from("--"));
            let ptw = fonts::text_width(Weight::Bold, 12, &pt_s);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                lay.font_badge.left + ((lay.font_badge.width() - ptw) / 2).max(2),
                lay.font_badge.top + 5,
                &pt_s,
                ACCENT_SKY,
                lay.font_badge,
            );
            draw_btn(
                surf,
                font,
                lay.btn_font_inc,
                "A+",
                dis,
                eng.hover == Some(HitTarget::BtnFontInc),
                eng.pressed == Some(HitTarget::BtnFontInc),
            );
            let is_bold = eng.active_element().is_some_and(|e| e.is_bold());
            draw_btn(
                surf,
                font,
                lay.btn_bold,
                "B",
                if !has_el {
                    BtnStyle::Disabled
                } else if is_bold {
                    BtnStyle::ActiveSky
                } else {
                    BtnStyle::Normal
                },
                eng.hover == Some(HitTarget::BtnBold),
                eng.pressed == Some(HitTarget::BtnBold),
            );
            draw_btn(
                surf,
                font,
                lay.btn_cycle_style,
                "Style",
                dis,
                eng.hover == Some(HitTarget::BtnCycleStyle),
                eng.pressed == Some(HitTarget::BtnCycleStyle),
            );

            // Color swatches
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                676,
                358,
                "ACCENT & COLOR SWATCHES",
                TEXT_MUTED,
                Rect::from_xywh(676, 358, 216, 18),
            );
            let swatches = eng.deck.theme.palette().swatches();
            for (i, &c) in swatches.iter().enumerate() {
                let sr = lay.swatch(i);
                surf.fill_rounded_rect(sr, 4, to_gui_color(c));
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

            // Position & Size Nudges
            let geom_txt = eng
                .active_element()
                .map(|e| format!("GEOM ({},{}) {}x{}", e.x, e.y, e.w, e.h))
                .unwrap_or_else(|| String::from("POSITION & SIZE"));
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                676,
                412,
                &geom_txt,
                TEXT_MUTED,
                Rect::from_xywh(676, 412, 216, 18),
            );

            let nudges = [
                (lay.btn_move_l, "<", HitTarget::BtnMoveL),
                (lay.btn_move_u, "^", HitTarget::BtnMoveU),
                (lay.btn_move_d, "v", HitTarget::BtnMoveD),
                (lay.btn_move_r, ">", HitTarget::BtnMoveR),
                (lay.btn_w_dec, "W-", HitTarget::BtnWDec),
                (lay.btn_w_inc, "W+", HitTarget::BtnWInc),
                (lay.btn_h_dec, "H-", HitTarget::BtnHDec),
                (lay.btn_h_inc, "H+", HitTarget::BtnHInc),
            ];
            for (r, lbl, hit) in nudges {
                draw_btn(
                    surf,
                    font,
                    r,
                    lbl,
                    dis,
                    eng.hover == Some(hit),
                    eng.pressed == Some(hit),
                );
            }

            draw_btn(
                surf,
                font,
                lay.btn_remove_elem,
                "Remove Element",
                if has_el {
                    BtnStyle::Danger
                } else {
                    BtnStyle::Disabled
                },
                eng.hover == Some(HitTarget::BtnRemoveElem),
                eng.pressed == Some(HitTarget::BtnRemoveElem),
            );
        }
        InspectorTab::Files => {
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                676,
                108,
                "SAVE / EXPORT PATH",
                TEXT_MUTED,
                Rect::from_xywh(676, 108, 216, 18),
            );
            paint_multiline_box(
                surf,
                font,
                lay.file_path_input,
                &eng.file_path,
                "/home/presentation.pptx",
                eng.focus == FocusField::FilePath,
                eng.hover == Some(HitTarget::FilePathInput),
            );
            draw_btn(
                surf,
                font,
                lay.btn_files_save,
                "Save PPTX",
                BtnStyle::PrimaryOrange,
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

            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                676,
                204,
                "/home/*.pptx FILES",
                TEXT_SECONDARY,
                Rect::from_xywh(676, 204, 138, 18),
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
                    680,
                    246,
                    "No .pptx files yet in /home.",
                    TEXT_MUTED,
                    Rect::from_xywh(676, 240, 216, 40),
                );
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    680,
                    268,
                    "Click Save PPTX to create one!",
                    TEXT_MUTED,
                    Rect::from_xywh(676, 264, 216, 40),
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
                    surf.draw_rounded_outline(
                        rr,
                        5,
                        if active { ACCENT_AMBER } else { BORDER_SUBTLE },
                    );
                    let lbl = fit_text(Weight::Bold, 12, &f.name, rr.width() - 56);
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        rr.left + 8,
                        rr.top + 8,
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
                        rr.right - 44,
                        rr.top + 8,
                        &sz,
                        TEXT_MUTED,
                        rr,
                    );
                }
            }
        }
    }
}

fn paint_status_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &DeckEngine, lay: &Layout) {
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
    surf.fill_rounded_rect(
        Rect::from_xywh(10, lay.status_bar.top + 9, 8, 8),
        4,
        dot_c,
    );
    let msg_clip = Rect::new(24, lay.status_bar.top + 2, 660, lay.status_bar.bottom - 2);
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

    let hint = "F5 Present · Ctrl+S PPTX · Ctrl+E PDF";
    let hw = fonts::text_width(Weight::Regular, 12, hint);
    let hx = (lay.status_bar.right - hw - 10).max(664);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        hx,
        lay.status_bar.top + 5,
        hint,
        TEXT_MUTED,
        Rect::new(662, lay.status_bar.top + 2, lay.status_bar.right - 6, lay.status_bar.bottom - 2),
    );
}

fn paint_presenter(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &DeckEngine, lay: &Layout) {
    surf.fill_rect(Rect::from_xywh(0, 32, 900, 568), Color::rgb(6, 9, 18));
    let slide = eng.active_slide();
    paint_slide_surface(surf, font, slide, lay.pres_canvas, None, false);
    surf.draw_rect_outline(lay.pres_canvas, Color::rgb(46, 58, 80), 1);

    draw_btn(
        surf,
        font,
        lay.btn_pres_prev,
        "< Prev",
        if eng.current_slide > 0 {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::PresPrev),
        eng.pressed == Some(HitTarget::PresPrev),
    );

    surf.fill_rounded_rect(lay.pres_counter, 6, BG_INSET);
    surf.draw_rounded_outline(lay.pres_counter, 6, BORDER_SUBTLE);
    let cnt = format!("Slide {} / {}", eng.current_slide + 1, eng.slide_count());
    let tw = fonts::text_width(Weight::Bold, 14, &cnt);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        lay.pres_counter.left + ((lay.pres_counter.width() - tw) / 2).max(6),
        lay.pres_counter.top + 9,
        &cnt,
        TEXT_PRIMARY,
        lay.pres_counter,
    );

    draw_btn(
        surf,
        font,
        lay.btn_pres_next,
        "Next >",
        if eng.current_slide + 1 < eng.slide_count() {
            BtnStyle::PrimaryOrange
        } else {
            BtnStyle::Normal
        },
        eng.hover == Some(HitTarget::PresNext),
        eng.pressed == Some(HitTarget::PresNext),
    );

    draw_btn(
        surf,
        font,
        lay.btn_pres_exit,
        "Exit (Esc)",
        BtnStyle::Normal,
        eng.hover == Some(HitTarget::PresExit),
        eng.pressed == Some(HitTarget::PresExit),
    );
}

pub fn paint(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, active: bool, eng: &DeckEngine) {
    let title = if eng.dirty {
        format!("DeckStudio Pro — {} *", eng.deck.title)
    } else {
        format!("DeckStudio Pro — {}", eng.deck.title)
    };
    widgets::draw_window_frame(surf, font, &title, active, true);

    let lay = eng.layout();
    if eng.presenting {
        paint_presenter(surf, font, eng, &lay);
        return;
    }

    paint_toolbar(surf, font, eng, &lay);
    paint_filmstrip(surf, font, eng, &lay);
    paint_stage(surf, font, eng, &lay);
    paint_inspector(surf, font, eng, &lay);
    paint_status_bar(surf, font, eng, &lay);
}
