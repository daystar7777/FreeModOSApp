//! High-contrast dark-glass renderer for PDFCraft (zero-float integer painting).

#![cfg(target_os = "none")]

use alloc::{format, string::String};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{
    fonts::{self, Weight},
    widgets,
};

use crate::{
    engine::{
        FocusField, HitTarget, LibrarySource, Page, StatusKind, Workbench, GRID_COLS,
        GRID_VISIBLE_SLOTS, LAYOUT,
    },
    pdf::{PageKind, PageSize, Rotation},
};

const BG_CANVAS: Color = Color::rgb(14, 20, 32);
const BG_PANEL: Color = Color::rgb(21, 29, 44);
const BG_HEADER: Color = Color::rgb(17, 24, 38);
const BG_INSET: Color = Color::rgb(11, 16, 26);
const BG_CARD: Color = Color::rgb(26, 36, 54);
const BG_CARD_HOVER: Color = Color::rgb(33, 46, 68);
const BG_CARD_SELECTED: Color = Color::rgb(25, 49, 80);

const BORDER_SUBTLE: Color = Color::rgb(42, 56, 82);
const BORDER_BRIGHT: Color = Color::rgb(68, 90, 126);
const ACCENT_SKY: Color = Color::rgb(56, 189, 248);
const ACCENT_CRIMSON_TOP: Color = Color::rgb(220, 38, 38);
const ACCENT_CRIMSON_BOT: Color = Color::rgb(180, 26, 34);
const ACCENT_CRIMSON_BORDER: Color = Color::rgb(252, 165, 165);
const ACCENT_AMBER: Color = Color::rgb(245, 158, 11);
const ACCENT_EMERALD: Color = Color::rgb(52, 211, 153);
const ACCENT_DANGER: Color = Color::rgb(248, 113, 113);

const TEXT_PRIMARY: Color = Color::rgb(241, 245, 251);
const TEXT_SECONDARY: Color = Color::rgb(176, 193, 216);
const TEXT_MUTED: Color = Color::rgb(124, 144, 174);
const TEXT_ON_LIGHT: Color = Color::rgb(15, 23, 42);

const PAPER_BG: Color = Color::rgb(248, 250, 252);
const PAPER_BORDER: Color = Color::rgb(188, 200, 216);
const PAPER_SHADOW: Color = Color::rgb(6, 10, 18);
const PAPER_LINE: Color = Color::rgb(148, 163, 184);
const PAPER_LINE_SOFT: Color = Color::rgb(203, 213, 225);

const BTN_TOP: Color = Color::rgb(37, 50, 74);
const BTN_BOT: Color = Color::rgb(28, 39, 58);
const BTN_HOVER_TOP: Color = Color::rgb(48, 66, 96);
const BTN_HOVER_BOT: Color = Color::rgb(36, 51, 76);
const BTN_ACTIVE_BG: Color = Color::rgb(30, 68, 114);

fn source_accent(idx: u8) -> (Color, Color) {
    match idx % 5 {
        0 => (Color::rgb(220, 53, 69), Color::rgb(252, 232, 234)), // Crimson
        1 => (Color::rgb(14, 165, 233), Color::rgb(224, 242, 254)), // Sky
        2 => (Color::rgb(16, 185, 129), Color::rgb(209, 250, 229)), // Emerald
        3 => (Color::rgb(217, 119, 6), Color::rgb(254, 243, 199)), // Amber
        _ => (Color::rgb(139, 92, 246), Color::rgb(237, 233, 254)), // Violet
    }
}

#[derive(Clone, Copy)]
enum BtnStyle {
    Normal,
    PrimaryExport,
    Active,
    Danger,
    Amber,
    Disabled,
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
        BtnStyle::PrimaryExport => {
            if pressed {
                (Color::rgb(165, 24, 28), Color::rgb(140, 20, 24), ACCENT_CRIMSON_BORDER, TEXT_PRIMARY)
            } else if hovered {
                (Color::rgb(236, 52, 52), Color::rgb(198, 30, 36), ACCENT_CRIMSON_BORDER, TEXT_PRIMARY)
            } else {
                (ACCENT_CRIMSON_TOP, ACCENT_CRIMSON_BOT, ACCENT_CRIMSON_BORDER, TEXT_PRIMARY)
            }
        }
        BtnStyle::Active => (
            if hovered { Color::rgb(42, 86, 140) } else { BTN_ACTIVE_BG },
            Color::rgb(24, 54, 94),
            ACCENT_SKY,
            TEXT_PRIMARY,
        ),
        BtnStyle::Amber => (
            Color::rgb(96, 62, 16),
            Color::rgb(72, 46, 12),
            ACCENT_AMBER,
            Color::rgb(254, 243, 199),
        ),
        BtnStyle::Danger => (
            if hovered { Color::rgb(98, 30, 44) } else { Color::rgb(64, 24, 34) },
            Color::rgb(48, 18, 26),
            if hovered { ACCENT_DANGER } else { Color::rgb(126, 48, 62) },
            Color::rgb(254, 202, 202),
        ),
        BtnStyle::Disabled => (
            Color::rgb(24, 32, 48),
            Color::rgb(20, 28, 42),
            Color::rgb(36, 48, 70),
            TEXT_MUTED,
        ),
        BtnStyle::Normal => {
            if pressed {
                (Color::rgb(24, 34, 52), Color::rgb(20, 28, 44), ACCENT_SKY, TEXT_PRIMARY)
            } else if hovered {
                (BTN_HOVER_TOP, BTN_HOVER_BOT, BORDER_BRIGHT, TEXT_PRIMARY)
            } else {
                (BTN_TOP, BTN_BOT, BORDER_SUBTLE, TEXT_PRIMARY)
            }
        }
    };

    surf.fill_rounded_vgrad(rect, r, top, bot);
    surf.draw_rounded_outline(rect, r, border);

    let weight = if matches!(style, BtnStyle::PrimaryExport | BtnStyle::Active) {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let tw = fonts::text_width(weight, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(4);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 3, rect.top + 1, rect.right - 3, rect.bottom - 1);
    fonts::draw_text(surf, font, weight, 12, tx, ty, label, fg, clip);
}

fn draw_section_label(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, x: i32, y: i32, max_x: i32, text: &str) {
    let clip = Rect::new(x, y, max_x, y + 18);
    fonts::draw_text(surf, font, Weight::Bold, 12, x, y, text, TEXT_MUTED, clip);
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
    let budget = max_w - ell_w;
    let mut best_end = 0usize;
    for (idx, ch) in text.char_indices() {
        let next_end = idx + ch.len_utf8();
        if fonts::text_width(weight, px, &text[..next_end]) <= budget {
            best_end = next_end;
        } else {
            break;
        }
    }
    let trimmed = text[..best_end].trim_end();
    let mut out = String::with_capacity(trimmed.len() + 3);
    out.push_str(trimmed);
    out.push_str(ell);
    out
}

fn fit_tail_text(weight: Weight, px: u16, text: &str, max_w: i32) -> &str {
    if max_w <= 0 || text.is_empty() {
        return "";
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return text;
    }
    for (idx, _) in text.char_indices() {
        let tail = &text[idx..];
        if fonts::text_width(weight, px, tail) <= max_w {
            return tail;
        }
    }
    ""
}

fn draw_input_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    suffix: &str,
    focused: bool,
) {
    let fill = if focused {
        Color::rgb(14, 24, 42)
    } else {
        BG_INSET
    };
    surf.fill_rounded_rect(rect, 5, fill);
    surf.draw_rounded_outline(rect, 5, if focused { ACCENT_SKY } else { BORDER_SUBTLE });
    if focused {
        let inner = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
        surf.draw_rounded_outline(inner, 4, ACCENT_SKY);
    }
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let suffix_w = if suffix.is_empty() {
        0
    } else {
        fonts::text_width(Weight::Regular, 12, suffix) + 6
    };
    let text_clip = Rect::new(rect.left + 8, rect.top + 2, rect.right - 6 - suffix_w, rect.bottom - 2);
    let max_w = (text_clip.width() - if focused { 4 } else { 0 }).max(8);
    let end_x = if focused {
        let shown = fit_tail_text(Weight::Regular, 12, text, max_w);
        fonts::draw_text(surf, font, Weight::Regular, 12, rect.left + 8, ty, shown, TEXT_PRIMARY, text_clip)
    } else {
        let shown = fit_text(Weight::Regular, 12, text, max_w);
        fonts::draw_text(surf, font, Weight::Regular, 12, rect.left + 8, ty, &shown, TEXT_PRIMARY, text_clip)
    };
    if focused {
        let caret_x = end_x.clamp(rect.left + 8, (text_clip.right - 2).max(rect.left + 8));
        surf.fill_rect(Rect::from_xywh(caret_x + 1, rect.top + 5, 2, rect.height() - 10), ACCENT_SKY);
    }
    if !suffix.is_empty() {
        let sclip = Rect::new(rect.right - suffix_w, rect.top + 2, rect.right - 4, rect.bottom - 2);
        fonts::draw_text(surf, font, Weight::Regular, 12, rect.right - suffix_w + 2, ty, suffix, TEXT_MUTED, sclip);
    }
}

/// Compute aspect-ratio-preserving miniature paper rect inside `stage`.
fn miniature_sheet_rect(stage: Rect, size: PageSize, rot: Rotation) -> Rect {
    let (raw_w, raw_h) = size.points();
    let (eff_w, eff_h) = if rot.swaps_axes() {
        (raw_h as i32, raw_w as i32)
    } else {
        (raw_w as i32, raw_h as i32)
    };
    let max_w = (stage.width() - 8).max(24);
    let max_h = (stage.height() - 8).max(24);
    // Fit (eff_w, eff_h) into (max_w, max_h) using exact integer cross-multiplication.
    let (pw, ph) = if eff_w * max_h >= eff_h * max_w {
        let w = max_w;
        let h = ((eff_h * max_w) / eff_w.max(1)).clamp(24, max_h);
        (w, h)
    } else {
        let h = max_h;
        let w = ((eff_w * max_h) / eff_h.max(1)).clamp(24, max_w);
        (w, h)
    };
    let x = stage.left + (stage.width() - pw) / 2;
    let y = stage.top + (stage.height() - ph) / 2;
    Rect::from_xywh(x, y, pw, ph)
}

fn draw_page_thumbnail(surf: &mut SurfaceMut<'_>, stage: Rect, page: &Page) {
    let sheet = miniature_sheet_rect(stage, page.spec.size, page.spec.rotation);

    // Subtle crisp drop shadow
    surf.fill_rect(
        Rect::from_xywh(sheet.left + 3, sheet.top + 3, sheet.width(), sheet.height()),
        PAPER_SHADOW,
    );
    surf.fill_rect(sheet, PAPER_BG);
    surf.draw_rect_outline(sheet, PAPER_BORDER, 1);

    let (accent, soft) = source_accent(page.spec.accent_idx);
    let pw = sheet.width();
    let ph = sheet.height();

    // Orientation-aware accent band so rotation 0/90/180/270 is visibly unmistakable!
    let band_thick = match page.spec.kind {
        PageKind::Cover => (ph.min(pw) / 4).clamp(14, 24),
        PageKind::Blank => 0,
        PageKind::Report | PageKind::Notes => 4,
        _ => (ph.min(pw) / 7).clamp(10, 16),
    };

    if band_thick > 0 {
        let band = match page.spec.rotation {
            Rotation::Deg0 => Rect::from_xywh(sheet.left + 2, sheet.top + 2, pw - 4, band_thick),
            Rotation::Deg90 => Rect::from_xywh(sheet.right - 2 - band_thick, sheet.top + 2, band_thick, ph - 4),
            Rotation::Deg180 => Rect::from_xywh(sheet.left + 2, sheet.bottom - 2 - band_thick, pw - 4, band_thick),
            Rotation::Deg270 => Rect::from_xywh(sheet.left + 2, sheet.top + 2, band_thick, ph - 4),
        };
        surf.fill_rect(band, accent);
    }

    // Inner content area inset away from the rotated header band.
    let inner = match page.spec.rotation {
        Rotation::Deg0 => Rect::new(sheet.left + 6, sheet.top + band_thick + 6, sheet.right - 6, sheet.bottom - 6),
        Rotation::Deg90 => Rect::new(sheet.left + 6, sheet.top + 6, sheet.right - band_thick - 6, sheet.bottom - 6),
        Rotation::Deg180 => Rect::new(sheet.left + 6, sheet.top + 6, sheet.right - 6, sheet.bottom - band_thick - 6),
        Rotation::Deg270 => Rect::new(sheet.left + band_thick + 6, sheet.top + 6, sheet.right - 6, sheet.bottom - 6),
    };

    if !inner.is_empty() && inner.width() >= 16 && inner.height() >= 16 {
        let iw = inner.width();
        let ih = inner.height();
        match page.spec.kind {
            PageKind::Blank => {
                surf.draw_rect_outline(inner, PAPER_LINE_SOFT, 1);
            }
            PageKind::Cover => {
                // Soft highlight strip + title skeleton + emblem dot
                surf.fill_rect(Rect::from_xywh(inner.left, inner.top + 2, iw, 5), soft);
                surf.fill_rect(Rect::from_xywh(inner.left, inner.top + 12, (iw * 4) / 5, 4), TEXT_ON_LIGHT);
                surf.fill_rect(Rect::from_xywh(inner.left, inner.top + 20, (iw * 3) / 5, 3), PAPER_LINE);
                if ih > 40 {
                    surf.fill_rect(Rect::from_xywh(inner.left, inner.bottom - 8, (iw * 2) / 5, 3), accent);
                }
            }
            PageKind::Chart => {
                // Miniature vector bar chart inside the paper!
                let box_h = ((ih * 3) / 5).clamp(18, 52);
                let chart_r = Rect::from_xywh(inner.left, inner.top + 2, iw, box_h);
                surf.fill_rect(chart_r, soft);
                surf.draw_rect_outline(chart_r, PAPER_LINE_SOFT, 1);
                let bars = [35, 65, 50, 82, 72];
                let step = (iw - 6) / 5;
                if step >= 4 {
                    for (bi, &pct) in bars.iter().enumerate() {
                        let bh = ((box_h - 6) * pct / 100).max(4);
                        let bx = chart_r.left + 3 + (bi as i32) * step;
                        let bw = (step - 3).max(2);
                        surf.fill_rect(
                            Rect::from_xywh(bx, chart_r.bottom - 2 - bh, bw, bh),
                            accent,
                        );
                    }
                }
                let mut ly = chart_r.bottom + 5;
                while ly + 3 < inner.bottom {
                    surf.fill_rect(Rect::from_xywh(inner.left, ly, (iw * 4) / 5, 2), PAPER_LINE);
                    ly += 6;
                }
            }
            PageKind::Table => {
                // Miniature striped table grid
                let mut ry = inner.top + 2;
                let mut row_i = 0;
                while ry + 7 < inner.bottom && row_i < 8 {
                    if row_i % 2 == 0 {
                        surf.fill_rect(Rect::from_xywh(inner.left, ry, iw, 7), soft);
                    }
                    surf.fill_rect(Rect::from_xywh(inner.left, ry + 7, iw, 1), PAPER_LINE_SOFT);
                    surf.fill_rect(Rect::from_xywh(inner.left + 2, ry + 2, (iw * 2) / 5, 2), PAPER_LINE);
                    surf.fill_rect(Rect::from_xywh(inner.left + (iw * 3) / 5, ry + 2, iw / 3, 2), PAPER_LINE);
                    ry += 9;
                    row_i += 1;
                }
                let col_x = inner.left + (iw * 55) / 100;
                surf.fill_rect(Rect::from_xywh(col_x, inner.top + 2, 1, (ry - inner.top - 2).max(4)), PAPER_LINE_SOFT);
            }
            PageKind::Invoice => {
                // Header rule + line items + bold total box
                surf.fill_rect(Rect::from_xywh(inner.left, inner.top + 2, iw / 2, 4), TEXT_ON_LIGHT);
                surf.fill_rect(Rect::from_xywh(inner.right - iw / 3, inner.top + 2, iw / 3, 4), accent);
                let mut ry = inner.top + 12;
                for _ in 0..4 {
                    if ry + 14 >= inner.bottom {
                        break;
                    }
                    surf.fill_rect(Rect::from_xywh(inner.left, ry, (iw * 3) / 5, 2), PAPER_LINE);
                    surf.fill_rect(Rect::from_xywh(inner.right - iw / 4, ry, iw / 4, 2), PAPER_LINE);
                    surf.fill_rect(Rect::from_xywh(inner.left, ry + 5, iw, 1), PAPER_LINE_SOFT);
                    ry += 9;
                }
                let tot = Rect::from_xywh(inner.right - (iw / 2), inner.bottom - 11, iw / 2, 9);
                surf.fill_rect(tot, soft);
                surf.draw_rect_outline(tot, accent, 1);
            }
            PageKind::Notes => {
                let mut ly = inner.top + 4;
                let mut idx = 0;
                while ly + 4 < inner.bottom && idx < 9 {
                    surf.fill_rect(Rect::from_xywh(inner.left, ly, 3, 3), accent);
                    let lw = if idx % 3 == 2 { (iw * 3) / 5 } else { iw - 8 };
                    surf.fill_rect(Rect::from_xywh(inner.left + 6, ly + 1, lw.max(8), 2), PAPER_LINE);
                    surf.fill_rect(Rect::from_xywh(inner.left, ly + 6, iw, 1), PAPER_LINE_SOFT);
                    ly += 9;
                    idx += 1;
                }
            }
            PageKind::Report | PageKind::Imported => {
                // Heading bar + clean paragraph skeleton + callout panel
                surf.fill_rect(Rect::from_xywh(inner.left, inner.top + 2, (iw * 3) / 4, 4), TEXT_ON_LIGHT);
                surf.fill_rect(Rect::from_xywh(inner.left, inner.top + 9, iw / 2, 2), PAPER_LINE);
                let mut ly = inner.top + 17;
                let mut idx = 0;
                while ly + 3 < inner.bottom - 14 && idx < 7 {
                    let lw = if idx % 3 == 2 { (iw * 2) / 3 } else { iw };
                    surf.fill_rect(Rect::from_xywh(inner.left, ly, lw, 2), PAPER_LINE);
                    ly += 6;
                    idx += 1;
                }
                if inner.bottom - ly >= 10 {
                    surf.fill_rect(Rect::from_xywh(inner.left, inner.bottom - 10, iw, 8), soft);
                }
            }
        }
    }

    // Visual crop guide inset when crop_pct > 0
    if page.spec.crop_pct > 0 {
        let inset_x = ((pw * page.spec.crop_pct as i32) / 100).max(4);
        let inset_y = ((ph * page.spec.crop_pct as i32) / 100).max(4);
        let crop_r = Rect::new(
            sheet.left + inset_x,
            sheet.top + inset_y,
            sheet.right - inset_x,
            sheet.bottom - inset_y,
        );
        if crop_r.width() > 8 && crop_r.height() > 8 {
            surf.draw_rect_outline(crop_r, ACCENT_SKY, 1);
        }
    }
}

fn draw_page_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    slot: usize,
    page_idx: usize,
    page: &Page,
    wb: &Workbench,
) {
    let card = LAYOUT.card_slots[slot];
    let is_focused = wb.focused_page == page_idx;
    let is_hovered = matches!(wb.hover, Some(HitTarget::PageCard(i)) | Some(HitTarget::PageCheck(i)) if i == page_idx);
    let is_drag_src = wb.drag_moved && wb.drag_page == Some(page_idx);
    let is_drag_dst = wb.drag_moved && wb.drag_over_page == Some(page_idx) && wb.drag_page != Some(page_idx);

    let bg = if page.selected {
        BG_CARD_SELECTED
    } else if is_hovered {
        BG_CARD_HOVER
    } else {
        BG_CARD
    };
    let border = if is_drag_dst {
        ACCENT_AMBER
    } else if is_focused {
        ACCENT_SKY
    } else if page.selected {
        Color::rgb(56, 132, 210)
    } else if is_hovered {
        BORDER_BRIGHT
    } else {
        BORDER_SUBTLE
    };

    surf.fill_rounded_rect(card, 7, bg);
    surf.draw_rounded_outline(card, 7, border);
    if is_focused || is_drag_dst {
        let inner_outline = Rect::new(card.left + 1, card.top + 1, card.right - 1, card.bottom - 1);
        surf.draw_rounded_outline(inner_outline, 6, border);
    }

    // Header strip: page number badge, source accent dot, rotation pill, multi-select checkbox
    let (accent, _) = source_accent(page.spec.accent_idx);
    let badge = Rect::from_xywh(card.left + 6, card.top + 5, 26, 18);
    surf.fill_rounded_rect(badge, 4, if page.selected { ACCENT_SKY } else { BG_INSET });
    let num_str = format!("#{}", page_idx + 1);
    let nw = fonts::text_width(Weight::Bold, 12, &num_str);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        badge.left + (badge.width() - nw) / 2,
        badge.top + (badge.height() - FONT_H) / 2,
        &num_str,
        if page.selected { TEXT_ON_LIGHT } else { TEXT_PRIMARY },
        badge,
    );

    // Source color dot
    surf.fill_circle(card.left + 40, card.top + 14, 4, accent, card);

    // Rotation badge if non-zero
    let deg = page.spec.rotation.degrees();
    if deg != 0 {
        let rot_r = Rect::from_xywh(card.left + 49, card.top + 5, 38, 18);
        surf.fill_rounded_rect(rot_r, 4, Color::rgb(92, 58, 14));
        surf.draw_rounded_outline(rot_r, 4, ACCENT_AMBER);
        let rtxt = format!("{}d", deg);
        let rw = fonts::text_width(Weight::Bold, 12, &rtxt);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            rot_r.left + (rot_r.width() - rw) / 2,
            rot_r.top + (rot_r.height() - FONT_H) / 2,
            &rtxt,
            Color::rgb(254, 243, 199),
            rot_r,
        );
    } else if page.spec.crop_pct > 0 {
        let cr_r = Rect::from_xywh(card.left + 49, card.top + 5, 42, 18);
        surf.fill_rounded_rect(cr_r, 4, Color::rgb(18, 56, 78));
        surf.draw_rounded_outline(cr_r, 4, ACCENT_SKY);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            cr_r.left + 4,
            cr_r.top + (cr_r.height() - FONT_H) / 2,
            "CROP",
            ACCENT_SKY,
            cr_r,
        );
    }

    // Multi-select checkbox corner
    let chk = LAYOUT.check_slots[slot];
    let chk_box = Rect::from_xywh(chk.left + 2, chk.top + 2, 16, 16);
    surf.fill_rounded_rect(chk_box, 3, if page.selected { ACCENT_SKY } else { BG_INSET });
    surf.draw_rounded_outline(chk_box, 3, if page.selected { ACCENT_SKY } else { BORDER_BRIGHT });
    if page.selected {
        // Crisp checkmark pixels inside box
        let cx = chk_box.left + 4;
        let cy = chk_box.top + 8;
        for i in 0..3 {
            surf.fill_rect(Rect::from_xywh(cx + i, cy + i, 2, 2), TEXT_ON_LIGHT);
        }
        for i in 0..5 {
            surf.fill_rect(Rect::from_xywh(cx + 2 + i, cy + 2 - i, 2, 2), TEXT_ON_LIGHT);
        }
    }

    // Miniature paper stage
    let stage = Rect::new(card.left + 6, card.top + 26, card.right - 6, card.bottom - 38);
    draw_page_thumbnail(surf, stage, page);

    if is_drag_src {
        surf.fill_rounded_rect_alpha(card, 7, BG_CANVAS, 110);
    }

    // Footer title + metadata caption (clean ellipsis prevents mid-glyph clipping)
    let title_clip = Rect::new(card.left + 6, card.bottom - 35, card.right - 5, card.bottom - 18);
    let fitted_title = fit_text(Weight::Bold, 12, &page.spec.title, title_clip.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        card.left + 6,
        card.bottom - 35,
        &fitted_title,
        TEXT_PRIMARY,
        title_clip,
    );

    let sub = if page.spec.crop_pct > 0 {
        format!(
            "{} | {}d | -{}%",
            page.spec.size.short_label(),
            deg,
            page.spec.crop_pct
        )
    } else {
        format!(
            "{} | {} | {}d",
            page.spec.size.short_label(),
            page.spec.kind.label(),
            deg
        )
    };
    let sub_clip = Rect::new(card.left + 6, card.bottom - 18, card.right - 5, card.bottom - 3);
    let fitted_sub = fit_text(Weight::Regular, 12, &sub, sub_clip.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        card.left + 6,
        card.bottom - 19,
        &fitted_sub,
        TEXT_MUTED,
        sub_clip,
    );

    // Split cut visual marker on right gap of card
    if page_idx + 1 < wb.pages.len() {
        let split_r = LAYOUT.split_slots[slot];
        let hovered_split = wb.hover == Some(HitTarget::PageSplitBar(page_idx));
        if page.split_after {
            let cx = split_r.left + split_r.width() / 2;
            let mut y = split_r.top;
            while y < split_r.bottom {
                surf.fill_rect(Rect::from_xywh(cx - 1, y, 3, 8), ACCENT_AMBER);
                y += 12;
            }
            let pill_w = split_r.width().min(10);
            let pill = Rect::from_xywh(
                split_r.left + (split_r.width() - pill_w) / 2,
                split_r.top + split_r.height() / 2 - 11,
                pill_w,
                22,
            );
            surf.fill_rounded_rect(pill, 3, ACCENT_AMBER);
            surf.fill_rect(Rect::from_xywh(pill.left + 2, pill.top + 6, (pill_w - 4).max(2), 2), TEXT_ON_LIGHT);
            surf.fill_rect(Rect::from_xywh(pill.left + 2, pill.top + 14, (pill_w - 4).max(2), 2), TEXT_ON_LIGHT);
        } else if hovered_split {
            let cx = split_r.left + split_r.width() / 2;
            surf.fill_rect(Rect::from_xywh(cx, split_r.top + 12, 2, split_r.height() - 24), BORDER_BRIGHT);
        }
    }
}

pub fn paint(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, active: bool, wb: &Workbench) {
    let title = if wb.dirty {
        format!("PDFCraft - {} * ({} pages)", wb.output_filename(), wb.pages.len())
    } else {
        format!("PDFCraft - {} ({} pages)", wb.output_filename(), wb.pages.len())
    };
    widgets::draw_window_frame(surf, font, &title, active, true);

    // Structural panel fills
    surf.fill_rect(LAYOUT.toolbar, BG_PANEL);
    surf.fill_rect(LAYOUT.left_panel, BG_PANEL);
    surf.fill_rect(LAYOUT.center_panel, BG_CANVAS);
    surf.fill_rect(LAYOUT.center_header, BG_HEADER);
    surf.fill_rect(LAYOUT.right_panel, BG_PANEL);
    surf.fill_rect(LAYOUT.status_bar, BG_HEADER);

    // Dividers
    surf.fill_rect(Rect::new(1, LAYOUT.toolbar.bottom - 1, LAYOUT.toolbar.right, LAYOUT.toolbar.bottom), BORDER_SUBTLE);
    surf.fill_rect(Rect::new(LAYOUT.left_panel.right - 1, LAYOUT.left_panel.top, LAYOUT.left_panel.right, LAYOUT.left_panel.bottom), BORDER_SUBTLE);
    surf.fill_rect(Rect::new(LAYOUT.center_header.left, LAYOUT.center_header.bottom - 1, LAYOUT.center_header.right, LAYOUT.center_header.bottom), BORDER_SUBTLE);
    surf.fill_rect(Rect::new(LAYOUT.right_panel.left, LAYOUT.right_panel.top, LAYOUT.right_panel.left + 1, LAYOUT.right_panel.bottom), BORDER_SUBTLE);
    surf.fill_rect(Rect::new(1, LAYOUT.status_bar.top, LAYOUT.status_bar.right, LAYOUT.status_bar.top + 1), BORDER_SUBTLE);

    // --- Top Toolbar ---
    let tb_btn = |surf: &mut SurfaceMut<'_>, r: Rect, lbl: &str, t: HitTarget, style: BtnStyle| {
        draw_btn(surf, font, r, lbl, style, wb.hover == Some(t), wb.pressed == Some(t));
    };
    tb_btn(surf, LAYOUT.btn_new_page, "+ Page", HitTarget::BtnNewPage, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_merge, "Merge", HitTarget::BtnMerge, BtnStyle::Normal);
    surf.fill_rect(Rect::from_xywh(138, 42, 1, 20), BORDER_SUBTLE);

    tb_btn(surf, LAYOUT.btn_rot_l, "Rot L", HitTarget::BtnRotL, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_rot_r, "Rot R", HitTarget::BtnRotR, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_move_l, "< Mv", HitTarget::BtnMoveLeft, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_move_r, "Mv >", HitTarget::BtnMoveRight, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_dup, "Dup", HitTarget::BtnDuplicate, BtnStyle::Normal);

    let focused_has_split = wb.pages.get(wb.focused_page).is_some_and(|p| p.split_after);
    tb_btn(
        surf,
        LAYOUT.btn_split,
        "Split",
        HitTarget::BtnSplitToggle,
        if focused_has_split { BtnStyle::Amber } else { BtnStyle::Normal },
    );
    tb_btn(
        surf,
        LAYOUT.btn_del,
        "Del",
        HitTarget::BtnDelete,
        if wb.pages.len() > 1 { BtnStyle::Danger } else { BtnStyle::Disabled },
    );

    surf.fill_rect(Rect::from_xywh(529, 42, 1, 20), BORDER_SUBTLE);
    tb_btn(
        surf,
        LAYOUT.btn_undo,
        "Undo",
        HitTarget::BtnUndo,
        if wb.can_undo() { BtnStyle::Normal } else { BtnStyle::Disabled },
    );
    tb_btn(surf, LAYOUT.btn_reverse, "Rev", HitTarget::BtnReverse, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_export, "Export PDF", HitTarget::BtnExport, BtnStyle::PrimaryExport);

    // --- Left Sidebar ---
    draw_section_label(surf, font, 10, 79, 180, "OUTPUT FILE");
    draw_input_box(
        surf,
        font,
        LAYOUT.input_doc_name,
        &wb.doc_name,
        ".pdf",
        wb.focus_field == FocusField::DocName,
    );

    draw_section_label(surf, font, 10, 134, 180, "SELECT & SPLIT");
    tb_btn(surf, LAYOUT.btn_sel_all, "All", HitTarget::BtnSelectAll, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_sel_odd, "Odd", HitTarget::BtnSelectOdd, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_sel_even, "Even", HitTarget::BtnSelectEven, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_sel_inv, "Invert", HitTarget::BtnSelectInvert, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_extract, "Extract", HitTarget::BtnExtractSelected, BtnStyle::Active);
    tb_btn(surf, LAYOUT.btn_split_export, "Split All", HitTarget::BtnSplitExport, BtnStyle::Amber);

    surf.fill_rect(Rect::new(10, 240, 178, 241), BORDER_SUBTLE);
    draw_section_label(surf, font, 10, 247, 90, "DOCUMENTS");
    tb_btn(
        surf,
        LAYOUT.btn_lib_up,
        "^",
        HitTarget::BtnLibUp,
        if wb.lib_scroll > 0 { BtnStyle::Normal } else { BtnStyle::Disabled },
    );
    tb_btn(
        surf,
        LAYOUT.btn_lib_dn,
        "v",
        HitTarget::BtnLibDown,
        if wb.lib_scroll < wb.max_lib_scroll() { BtnStyle::Normal } else { BtnStyle::Disabled },
    );
    tb_btn(surf, LAYOUT.btn_refresh_lib, "Sync", HitTarget::BtnRefreshLib, BtnStyle::Normal);

    for (slot, row_r) in LAYOUT.lib_rows.iter().enumerate() {
        let i = wb.lib_scroll + slot;
        let Some(entry) = wb.library.get(i) else {
            break;
        };
        let is_sel = wb.selected_lib == i;
        let is_hov = wb.hover == Some(HitTarget::LibRow(i));
        let bg = if is_sel {
            BG_CARD_SELECTED
        } else if is_hov {
            BG_CARD_HOVER
        } else {
            BG_INSET
        };
        let border = if is_sel { ACCENT_SKY } else { BORDER_SUBTLE };
        surf.fill_rounded_rect(*row_r, 5, bg);
        surf.draw_rounded_outline(*row_r, 5, border);

        let (tag_txt, tag_bg, tag_fg) = match entry.source {
            LibrarySource::DiskFile { .. } => ("PDF", Color::rgb(16, 78, 58), ACCENT_EMERALD),
            LibrarySource::BuiltinPack(_) => ("KIT", Color::rgb(26, 54, 92), ACCENT_SKY),
        };
        let tag_r = Rect::from_xywh(row_r.left + 5, row_r.top + 10, 28, 18);
        surf.fill_rounded_rect(tag_r, 3, tag_bg);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            tag_r.left + 3,
            tag_r.top + (tag_r.height() - FONT_H) / 2,
            tag_txt,
            tag_fg,
            tag_r,
        );

        let lbl_clip = Rect::new(row_r.left + 37, row_r.top + 2, row_r.right - 5, row_r.top + 20);
        let fitted_lbl = fit_text(Weight::Bold, 12, &entry.label, lbl_clip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            row_r.left + 37,
            row_r.top + 3,
            &fitted_lbl,
            TEXT_PRIMARY,
            lbl_clip,
        );
        let det_clip = Rect::new(row_r.left + 37, row_r.top + 19, row_r.right - 5, row_r.bottom - 2);
        let fitted_det = fit_text(Weight::Regular, 12, &entry.detail, det_clip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            row_r.left + 37,
            row_r.top + 20,
            &fitted_det,
            TEXT_MUTED,
            det_clip,
        );
    }

    tb_btn(surf, LAYOUT.btn_lib_load, "Open", HitTarget::BtnLibLoad, BtnStyle::Normal);
    tb_btn(surf, LAYOUT.btn_lib_merge, "+ Merge", HitTarget::BtnLibMerge, BtnStyle::Active);

    // --- Center Canvas Header & Page Grid ---
    let parts = wb.split_part_count();
    let hdr_txt = format!(
        "PAGES ({})   {} selected   {} part{}",
        wb.pages.len(),
        wb.selected_count(),
        parts,
        if parts == 1 { "" } else { "s" }
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        198,
        77,
        &hdr_txt,
        TEXT_SECONDARY,
        Rect::new(196, 74, 488, 96),
    );

    if wb.total_rows() > 2 {
        let pg_ind = format!("Row {}/{}", wb.scroll_row + 1, wb.max_scroll_row() + 1);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            492,
            77,
            &pg_ind,
            TEXT_MUTED,
            Rect::new(490, 74, 546, 96),
        );
    }
    tb_btn(
        surf,
        LAYOUT.btn_scroll_up,
        "Up",
        HitTarget::BtnScrollUp,
        if wb.scroll_row > 0 { BtnStyle::Normal } else { BtnStyle::Disabled },
    );
    tb_btn(
        surf,
        LAYOUT.btn_scroll_dn,
        "Dn",
        HitTarget::BtnScrollDown,
        if wb.scroll_row < wb.max_scroll_row() { BtnStyle::Normal } else { BtnStyle::Disabled },
    );

    let first_idx = wb.scroll_row * GRID_COLS;
    for slot in 0..GRID_VISIBLE_SLOTS {
        let page_idx = first_idx + slot;
        if let Some(page) = wb.pages.get(page_idx) {
            draw_page_card(surf, font, slot, page_idx, page, wb);
        }
    }

    // --- Right Page Inspector ---
    if let Some(page) = wb.pages.get(wb.focused_page) {
        let (accent, _) = source_accent(page.spec.accent_idx);
        surf.fill_circle(636, 86, 4, accent, LAYOUT.right_panel);
        let insp_hdr = format!("PAGE #{} OF {}", wb.focused_page + 1, wb.pages.len());
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            646,
            78,
            &insp_hdr,
            TEXT_PRIMARY,
            Rect::new(644, 74, 812, 98),
        );

        draw_section_label(surf, font, 630, 102, 808, "PAGE TITLE");
        draw_input_box(
            surf,
            font,
            LAYOUT.input_page_title,
            &page.spec.title,
            "",
            wb.focus_field == FocusField::PageTitle,
        );

        // Metadata box
        surf.fill_rounded_rect(LAYOUT.meta_box, 5, BG_INSET);
        surf.draw_rounded_outline(LAYOUT.meta_box, 5, BORDER_SUBTLE);
        let (w_pt, h_pt) = page.spec.size.points();
        let meta_lines = [
            format!("Src: {} (p.{})", page.spec.source_doc, page.spec.source_page),
            format!("Box: {} x {} pt ({})", w_pt, h_pt, page.spec.size.short_label()),
            format!(
                "Rot: {} deg  |  Crop: {}%",
                page.spec.rotation.degrees(),
                page.spec.crop_pct
            ),
        ];
        for (mi, line) in meta_lines.iter().enumerate() {
            let my = LAYOUT.meta_box.top + 5 + (mi as i32) * 19;
            let mclip = Rect::new(LAYOUT.meta_box.left + 7, my, LAYOUT.meta_box.right - 6, my + 18);
            let fitted = fit_text(Weight::Regular, 12, line, mclip.width());
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                LAYOUT.meta_box.left + 7,
                my,
                &fitted,
                if mi == 0 { TEXT_SECONDARY } else { TEXT_MUTED },
                mclip,
            );
        }

        // MediaBox quick buttons
        draw_section_label(surf, font, 630, 224, 808, "MEDIA BOX");
        tb_btn(
            surf,
            LAYOUT.btn_size_a4,
            "A4",
            HitTarget::BtnSizeA4,
            if page.spec.size == PageSize::A4 { BtnStyle::Active } else { BtnStyle::Normal },
        );
        tb_btn(
            surf,
            LAYOUT.btn_size_letter,
            "LTR",
            HitTarget::BtnSizeLetter,
            if page.spec.size == PageSize::Letter { BtnStyle::Active } else { BtnStyle::Normal },
        );
        tb_btn(
            surf,
            LAYOUT.btn_size_slide,
            "16:9",
            HitTarget::BtnSizeSlide,
            if page.spec.size == PageSize::Slide16x9 { BtnStyle::Active } else { BtnStyle::Normal },
        );

        // Transform & Split controls
        draw_section_label(surf, font, 630, 272, 808, "TRANSFORM & CUT");
        tb_btn(surf, LAYOUT.btn_insp_rot_l, "-90", HitTarget::BtnInspRotL, BtnStyle::Normal);
        tb_btn(surf, LAYOUT.btn_insp_rot_r, "+90", HitTarget::BtnInspRotR, BtnStyle::Normal);
        tb_btn(surf, LAYOUT.btn_insp_rot_180, "180", HitTarget::BtnInspRot180, BtnStyle::Normal);

        let crop_lbl = format!("Crop {}%", page.spec.crop_pct);
        tb_btn(
            surf,
            LAYOUT.btn_insp_crop,
            &crop_lbl,
            HitTarget::BtnInspCrop,
            if page.spec.crop_pct > 0 { BtnStyle::Active } else { BtnStyle::Normal },
        );
        let split_lbl = if page.split_after { "Cut: ON" } else { "Cut: OFF" };
        tb_btn(
            surf,
            LAYOUT.btn_insp_split,
            split_lbl,
            HitTarget::BtnInspSplit,
            if page.split_after { BtnStyle::Amber } else { BtnStyle::Normal },
        );

        // Page Layout Style cycler
        draw_section_label(surf, font, 630, 350, 808, "PAGE TEMPLATE");
        let lay_lbl = format!("Style: {}  >", page.spec.kind.label());
        tb_btn(surf, LAYOUT.btn_insp_layout, &lay_lbl, HitTarget::BtnInspLayout, BtnStyle::Normal);

        // PDF Content Stream Text Preview
        draw_section_label(surf, font, 630, 398, 808, "PDF STREAM TEXT");
        surf.fill_rounded_rect(LAYOUT.preview_box, 5, BG_INSET);
        surf.draw_rounded_outline(LAYOUT.preview_box, 5, BORDER_SUBTLE);
        let mut py = LAYOUT.preview_box.top + 4;
        let sub_clip = Rect::new(LAYOUT.preview_box.left + 7, py, LAYOUT.preview_box.right - 6, py + 17);
        let fitted_sub = fit_text(Weight::Bold, 12, &page.spec.subtitle, sub_clip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            LAYOUT.preview_box.left + 7,
            py,
            &fitted_sub,
            TEXT_SECONDARY,
            sub_clip,
        );
        py += 17;
        for line in page.spec.body_lines.iter().take(3) {
            let lclip = Rect::new(LAYOUT.preview_box.left + 7, py, LAYOUT.preview_box.right - 6, py + 17);
            let fitted_line = fit_text(Weight::Regular, 12, line, lclip.width());
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                LAYOUT.preview_box.left + 7,
                py,
                &fitted_line,
                TEXT_MUTED,
                lclip,
            );
            py += 16;
        }
        if page.spec.body_lines.is_empty() {
            let lclip = Rect::new(LAYOUT.preview_box.left + 7, py, LAYOUT.preview_box.right - 6, py + 17);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                LAYOUT.preview_box.left + 7,
                py,
                "(Blank vector sheet)",
                TEXT_MUTED,
                lclip,
            );
        }

        // Output summary footer in right sidebar
        let (est_objs, est_bytes) = wb.estimate_output();
        let sum1 = format!("PDF 1.4  |  {} objects", est_objs);
        let sum2 = format!(
            "Est. {}.{} KB  |  {} part{}",
            est_bytes / 1024,
            ((est_bytes % 1024) * 10) / 1024,
            parts,
            if parts == 1 { "" } else { "s" }
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            632,
            494,
            &sum1,
            ACCENT_SKY,
            Rect::new(630, 492, 812, 512),
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            632,
            511,
            &sum2,
            TEXT_MUTED,
            Rect::new(630, 509, 812, 530),
        );
    }

    // --- Bottom Status Bar ---
    let dot_color = match wb.status_kind {
        StatusKind::Info => ACCENT_SKY,
        StatusKind::Success => ACCENT_EMERALD,
        StatusKind::Warning => ACCENT_AMBER,
    };
    let sbar_cy = LAYOUT.status_bar.top + LAYOUT.status_bar.height() / 2;
    surf.fill_circle(14, sbar_cy, 4, dot_color, LAYOUT.status_bar);
    let st_y = LAYOUT.status_bar.top + (LAYOUT.status_bar.height() - FONT_H) / 2;
    let hint = "Tab:Focus  Arrows  R:Rot  S:Split  Ctrl+S:Export";
    let hw = fonts::text_width(Weight::Regular, 12, hint);
    let hint_left = (LAYOUT.status_bar.right - hw - 10).max(520);
    let status_clip = Rect::new(22, LAYOUT.status_bar.top + 2, hint_left - 8, LAYOUT.status_bar.bottom - 1);
    let fitted_status = fit_text(Weight::Regular, 12, &wb.status_text, status_clip.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        24,
        st_y,
        &fitted_status,
        TEXT_PRIMARY,
        status_clip,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        hint_left,
        st_y,
        hint,
        TEXT_MUTED,
        Rect::new(hint_left - 2, LAYOUT.status_bar.top + 2, LAYOUT.status_bar.right - 6, LAYOUT.status_bar.bottom - 1),
    );
}
