//! Zero-float dark-glass `uitk` studio renderer for FontStudio Pro.
//!
//! Renders the top export/scan toolbar, left searchable font catalog with category pills and
//! favorites, and right 4-tab typography workbench (Waterfall, Compare, Glyph Inspector, Metadata).

#![cfg(target_os = "none")]

use alloc::format;
use alloc::string::String;
use alloc::vec;

use gui_core::{Color, Font8x16, PixelFormat, Rect, SurfaceMut, FONT_H};
use uitk::{fonts, fonts::Weight, theme, widgets, GuiClient, ShmWindow};

use crate::engine::{
    compute_scaled_dims, fit_ellipsis_with, sample_alpha_bilinear, waterfall_sizes, AppState,
    CategoryFilter, FocusArea, FontEntry, Hit, Layout, MainTab, PangramPreset, FONTS_VISIBLE,
    GLYPHS_PER_PAGE,
};
use crate::sfnt::{
    format_html_entity, format_utf8_bytes, FontCategory, UnicodeBlock,
};

struct Palette {
    panel: Color,
    raised: Color,
    inset: Color,
    line: Color,
    text: Color,
    muted: Color,
    accent: Color,
    accent_bg: Color,
    selection: Color,
    emerald: Color,
    amber: Color,
    violet: Color,
    danger: Color,
}

fn palette() -> Palette {
    Palette {
        panel: theme::WIN_SURFACE,
        raised: theme::BTN_BG,
        inset: theme::INPUT_BG,
        line: theme::BTN_BORDER,
        text: theme::TEXT_PRIMARY,
        muted: theme::TEXT_MUTED,
        accent: theme::ACCENT,
        accent_bg: Color::rgb(26, 78, 138),
        selection: theme::SELECTION_BG,
        emerald: theme::SUCCESS,
        amber: theme::AMBER,
        violet: theme::VIOLET,
        danger: theme::DANGER,
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars || max_chars < 3 {
        return String::from(s);
    }
    let mut out = String::new();
    for ch in s.chars().take(max_chars - 2) {
        out.push(ch);
    }
    out.push_str("..");
    out
}

fn cat_color(cat: FontCategory, pal: &Palette) -> Color {
    match cat {
        FontCategory::System => pal.accent,
        FontCategory::Mono => pal.emerald,
        FontCategory::Serif => pal.amber,
        FontCategory::Sans => Color::rgb(96, 165, 250),
        FontCategory::Display => pal.violet,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
    primary: bool,
    enabled: bool,
    pal: &Palette,
) {
    let (bg, border, fg) = if !enabled {
        (pal.inset, Color::rgb(40, 52, 70), Color::rgb(92, 108, 130))
    } else if primary {
        (
            if hovered { Color::rgb(38, 104, 178) } else { pal.accent_bg },
            pal.accent,
            Color::rgb(245, 250, 255),
        )
    } else if active {
        (pal.selection, pal.accent, pal.text)
    } else if hovered {
        (Color::rgb(44, 60, 86), pal.accent, pal.text)
    } else {
        (pal.raised, pal.line, pal.text)
    };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, border);
    let tw = fonts::text_width(Weight::Bold, 11, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 11, tx, ty, label, fg, rect);
}

/// Returns `(actual_strike_px, line_height, ascent)` for the physical font face loaded for `(weight, px)`.
fn physical_strike_metrics(weight: Weight, px: u16) -> (u16, i32, i32) {
    fonts::with_face(weight, px, |f| {
        let m = f.metrics();
        (m.pixel_size.max(8), m.line_height.max(12), m.ascent.max(8))
    })
    .unwrap_or((16, FONT_H, 13))
}

/// Visual line height when rendering at requested `px` (accounting for upscaling above available strikes).
fn scaled_line_height(weight: Weight, px: u16) -> i32 {
    let (actual_px, src_lh, _) = physical_strike_metrics(weight, px);
    if px <= actual_px {
        src_lh
    } else {
        compute_scaled_dims(1, src_lh, actual_px, px).1
    }
}

/// Unscaled tracked width in the physical strike loaded for `(weight, px)`.
fn raw_tracked_width(weight: Weight, px: u16, tracking: i8, text: &str) -> i32 {
    if text.is_empty() {
        return 0;
    }
    if tracking == 0 {
        return fonts::text_width(weight, px, text);
    }
    let mut x = 0i32;
    let mut buf = [0u8; 4];
    for ch in text.chars() {
        let s = ch.encode_utf8(&mut buf);
        let cw = fonts::text_width(weight, px, s);
        x = (x + cw + tracking as i32).max(x + 2);
    }
    x
}

/// Effective rendered pixel width at requested `px` (scales proportionally when `px > actual_px`).
fn scaled_tracked_width(weight: Weight, px: u16, tracking: i8, text: &str) -> i32 {
    let raw_w = raw_tracked_width(weight, px, tracking, text);
    let (actual_px, _, _) = physical_strike_metrics(weight, px);
    if px <= actual_px || raw_w <= 0 {
        raw_w
    } else {
        let ap = actual_px as i32;
        let tp = px as i32;
        // Ceiling division so ellipsized strings never overrun their target box.
        (raw_w * tp + ap - 1) / ap
    }
}

/// Pixel-width ellipsize (`..`) a string for `(weight, px, tracking)` within `max_w`.
fn fit_scaled_ellipsis(
    weight: Weight,
    px: u16,
    tracking: i8,
    text: &str,
    max_w: i32,
) -> String {
    fit_ellipsis_with(text, max_w, |s| scaled_tracked_width(weight, px, tracking, s))
}

/// Draws text directly at exact top `y` (without `FONT_H/2` centering jitter) using the physical strike.
#[allow(clippy::too_many_arguments)]
fn draw_top_aligned_tracked(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    mut x: i32,
    y: i32,
    tracking: i8,
    text: &str,
    ink: Color,
    clip: Rect,
) {
    let drawn = fonts::with_face(weight, px, |f| {
        if tracking == 0 {
            f.draw_text(surf, x, y, text, ink, clip);
        } else {
            let mut buf = [0u8; 4];
            for ch in text.chars() {
                if x >= clip.right {
                    break;
                }
                let s = ch.encode_utf8(&mut buf);
                let nx = f.draw_text(surf, x, y, s, ink, clip);
                x = (nx + tracking as i32).max(x + 2);
            }
        }
    });
    if drawn.is_none() {
        draw_tracked_text(surf, font, weight, px, x, y, tracking, text, ink, clip);
    }
}

/// Draws tracked text at true requested `px`. When `px` exceeds the largest installed strike
/// (e.g. 20px, 24px, 32px, 48px without `hidpi-fonts`), renders into a compact grayscale scratch
/// buffer at the available strike and integer-bilinear upscales cleanly onto `surf`.
#[allow(clippy::too_many_arguments)]
fn draw_scaled_tracked_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    x: i32,
    y: i32,
    tracking: i8,
    text: &str,
    ink: Color,
    clip: Rect,
) {
    let clip = clip.intersect(surf.bounds());
    if clip.is_empty() || text.is_empty() {
        return;
    }
    let (actual_px, src_lh, _) = physical_strike_metrics(weight, px);
    if px <= actual_px {
        draw_top_aligned_tracked(surf, font, weight, px, x, y, tracking, text, ink, clip);
        return;
    }

    let avail_dst_w = (clip.right - x).max(1);
    let max_src_w = (((avail_dst_w * actual_px as i32) / px as i32) + 8).clamp(16, 640);
    let src_w = (raw_tracked_width(weight, actual_px, tracking, text) + 2).clamp(1, max_src_w);
    let src_h = (src_lh + 2).clamp(16, 48);

    let mut scratch = vec![0u8; (src_w as usize) * (src_h as usize) * 4];
    {
        let Some(mut ss) = SurfaceMut::new(
            src_w as u32,
            src_h as u32,
            (src_w as usize) * 4,
            PixelFormat::Bgrx,
            &mut scratch,
        ) else {
            return;
        };
        let sbounds = ss.bounds();
        draw_top_aligned_tracked(
            &mut ss,
            font,
            weight,
            actual_px,
            0,
            0,
            tracking,
            text,
            Color::rgb(255, 255, 255),
            sbounds,
        );
    }

    let (dst_w, dst_h) = compute_scaled_dims(src_w, src_h, actual_px, px);
    let vis = Rect::from_xywh(x, y, dst_w, dst_h).intersect(clip);
    if vis.is_empty() {
        return;
    }
    let sharpen = px >= actual_px.saturating_mul(2);
    for py in vis.top..vis.bottom {
        let dy = py - y;
        for px_x in vis.left..vis.right {
            let dx = px_x - x;
            let a = sample_alpha_bilinear(&scratch, src_w, src_h, dx, dy, dst_w, dst_h, sharpen);
            if a > 0 {
                surf.blend_pixel(px_x, py, ink, a);
            }
        }
    }
}

/// Renders a single inspected glyph at crisp 3x–4x integer scale (~52–56px cap height),
/// anchored accurately so its baseline sits squarely on `base_y` and cap height aligns toward `asc_y`.
#[allow(clippy::too_many_arguments)]
fn draw_inspected_glyph(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    ch_s: &str,
    box_r: Rect,
    asc_y: i32,
    base_y: i32,
    ink: Color,
) {
    if ch_s.is_empty() {
        return;
    }
    // Render into a generous 64x64 grayscale scratch surface at 16px Bold
    let (actual_px, _, src_ascent) = physical_strike_metrics(Weight::Bold, 16);
    const SW: i32 = 64;
    const SH: i32 = 64;
    const PEN_X: i32 = 16;
    const PEN_Y: i32 = 12;

    let mut scratch = vec![0u8; (SW as usize) * (SH as usize) * 4];
    {
        let Some(mut ss) = SurfaceMut::new(
            SW as u32,
            SH as u32,
            (SW as usize) * 4,
            PixelFormat::Bgrx,
            &mut scratch,
        ) else {
            return;
        };
        let sbounds = ss.bounds();
        draw_top_aligned_tracked(
            &mut ss,
            font,
            Weight::Bold,
            actual_px,
            PEN_X,
            PEN_Y,
            0,
            ch_s,
            Color::rgb(255, 255, 255),
            sbounds,
        );
    }

    // Locate inked bounding box inside scratch
    let mut min_sx = SW;
    let mut max_sx = -1i32;
    let mut min_sy = SH;
    let mut max_sy = -1i32;
    for sy in 0..SH {
        for sx in 0..SW {
            let off = ((sy as usize) * (SW as usize) + (sx as usize)) * 4;
            if scratch[off].max(scratch[off + 1]).max(scratch[off + 2]) > 0 {
                if sx < min_sx { min_sx = sx; }
                if sx > max_sx { max_sx = sx; }
                if sy < min_sy { min_sy = sy; }
                if sy > max_sy { max_sy = sy; }
            }
        }
    }
    if max_sx < min_sx || max_sy < min_sy {
        return; // whitespace glyph (e.g. U+0020)
    }

    let crop_w = max_sx - min_sx + 1;
    let crop_h = max_sy - min_sy + 1;
    let mut crop = vec![0u8; (crop_w as usize) * (crop_h as usize) * 4];
    for cy in 0..crop_h {
        let src_off = (((min_sy + cy) as usize) * (SW as usize) + (min_sx as usize)) * 4;
        let dst_off = ((cy as usize) * (crop_w as usize)) * 4;
        crop[dst_off..dst_off + (crop_w as usize) * 4]
            .copy_from_slice(&scratch[src_off..src_off + (crop_w as usize) * 4]);
    }

    // Anchor baseline accurately: MDF draws baseline at PEN_Y + src_ascent.
    let src_baseline = PEN_Y + src_ascent;
    let above_base = (src_baseline - min_sy).max(1);
    let below_base = (max_sy + 1 - src_baseline).max(0);

    // Prefer 4x crisp integer scale on 16px strike (~52px cap height), stepping down only if tall
    // glyphs would clip outside box_r.
    let desired_scale = if actual_px <= 16 { 4 } else if actual_px <= 20 { 3 } else { 2 };
    let max_above = (base_y - (box_r.top + 4)).max(16);
    let max_below = ((box_r.bottom - 3) - base_y).max(8);
    let max_horiz = (box_r.width() - 56).max(32);

    let mut scale = desired_scale;
    while scale > 2 {
        let fits_top = above_base * scale <= max_above;
        let fits_bot = below_base * scale <= max_below;
        let fits_w = crop_w * scale <= max_horiz;
        if fits_top && fits_bot && fits_w {
            break;
        }
        scale -= 1;
    }

    // If a standard cap glyph like 'A' sits slightly below asc_y at integer scale 4, keep exact
    // baseline anchoring on base_y while ensuring asc_y alignment is clean and unclipped.
    let _ = asc_y;
    let dst_w = crop_w * scale;
    let dst_h = crop_h * scale;
    let dest_x = box_r.left + 14 + ((box_r.width() - 20 - dst_w) / 2).max(0);
    let dest_y = base_y + (min_sy - src_baseline) * scale;

    let clip = Rect::new(box_r.left + 4, box_r.top + 4, box_r.right - 4, box_r.bottom - 4)
        .intersect(surf.bounds());
    let vis = Rect::from_xywh(dest_x, dest_y, dst_w, dst_h).intersect(clip);
    if vis.is_empty() {
        return;
    }
    for py in vis.top..vis.bottom {
        let dy = py - dest_y;
        for px_x in vis.left..vis.right {
            let dx = px_x - dest_x;
            let a = sample_alpha_bilinear(&crop, crop_w, crop_h, dx, dy, dst_w, dst_h, true);
            if a > 0 {
                surf.blend_pixel(px_x, py, ink, a);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tracked_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    mut x: i32,
    y: i32,
    tracking: i8,
    text: &str,
    ink: Color,
    clip: Rect,
) {
    if tracking == 0 {
        fonts::draw_text(surf, font, weight, px, x, y, text, ink, clip);
        return;
    }
    let mut buf = [0u8; 4];
    for ch in text.chars() {
        if x >= clip.right {
            break;
        }
        let s = ch.encode_utf8(&mut buf);
        let nx = fonts::draw_text(surf, font, weight, px, x, y, s, ink, clip);
        x = (nx + tracking as i32).max(x + 2);
    }
}

pub fn draw_app(
    client: &mut GuiClient,
    win: &mut ShmWindow,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
) {
    let pal = palette();
    let sel = state.selected_font();

    let mut surf = client.surface_mut(win);
    widgets::draw_window_frame(&mut surf, font, "FontStudio Pro", win.active, true);

    // ------------------------------------------------------------------------
    // Row 1: Top Toolbar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.toolbar, 6, pal.panel);
    surf.draw_rounded_outline(l.toolbar, 6, pal.line);

    draw_button(&mut surf, font, l.btn_scan, "Scan /sys/fonts", false, hovered == Some(Hit::ScanFonts), true, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_pdf, "Exp PDF", false, hovered == Some(Hit::ExportPdf), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_svg, "Exp SVG", false, hovered == Some(Hit::ExportSvg), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_css, "Exp CSS", false, hovered == Some(Hit::ExportCss), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_png, "Exp PNG", false, hovered == Some(Hit::ExportPng), false, true, &pal);
    draw_button(
        &mut surf,
        font,
        l.btn_fav_toggle,
        if sel.favorite { "★ Starred" } else { "☆ Star" },
        sel.favorite,
        hovered == Some(Hit::FavToggle),
        false,
        true,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_theme,
        if state.settings.dark_preview { "Dark View" } else { "Light View" },
        !state.settings.dark_preview,
        hovered == Some(Hit::ThemeToggle),
        false,
        true,
        &pal,
    );

    // Export filename input
    surf.fill_rounded_rect(l.filename_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.filename_box,
        4,
        if state.focus == FocusArea::Filename { pal.accent } else { pal.line },
    );
    let fn_disp = if state.focus == FocusArea::Filename {
        format!("Out: {}|", truncate_chars(&state.export_stem, 14))
    } else {
        format!("Out: {}", truncate_chars(&state.export_stem, 16))
    };
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Regular,
        11,
        l.filename_box.left + 6,
        l.filename_box.top + 4,
        &fn_disp,
        pal.text,
        l.filename_box,
    );

    // Count pill
    surf.fill_rounded_rect(l.count_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.count_pill, 4, pal.line);
    let cnt_lbl = format!("{} Fonts | {} Disk", state.fonts.len(), state.disk_fonts_found);
    let cw = fonts::text_width(Weight::Bold, 11, &cnt_lbl);
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Bold,
        11,
        l.count_pill.left + ((l.count_pill.width() - cw) / 2).max(4),
        l.count_pill.top + 4,
        &cnt_lbl,
        pal.accent,
        l.count_pill,
    );

    // ------------------------------------------------------------------------
    // Left Sidebar: Search, Categories, Font Catalog
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.sidebar, 6, pal.panel);
    surf.draw_rounded_outline(l.sidebar, 6, pal.line);

    // Search box
    surf.fill_rounded_rect(l.search_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.search_box,
        4,
        if state.focus == FocusArea::Search { pal.accent } else { pal.line },
    );
    let srch_txt = if state.search_query.is_empty() && state.focus != FocusArea::Search {
        String::from("Search fonts...")
    } else if state.focus == FocusArea::Search {
        format!("{}|", truncate_chars(&state.search_query, 16))
    } else {
        truncate_chars(&state.search_query, 18)
    };
    let srch_col = if state.search_query.is_empty() && state.focus != FocusArea::Search {
        pal.muted
    } else {
        pal.text
    };
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.search_box.left + 6, l.search_box.top + 4, &srch_txt, srch_col, l.search_box);
    draw_button(&mut surf, font, l.btn_search_clear, "X", false, hovered == Some(Hit::SearchClear), false, !state.search_query.is_empty(), &pal);
    draw_button(&mut surf, font, l.btn_fav_filter, "★", state.favorites_only, hovered == Some(Hit::FavFilter), false, true, &pal);

    // Categories
    for (i, &cat) in CategoryFilter::ALL.iter().enumerate() {
        draw_button(
            &mut surf,
            font,
            l.cat_btns[i],
            cat.label(),
            state.category == cat,
            hovered == Some(Hit::Category(i)),
            false,
            true,
            &pal,
        );
    }

    // Font list
    surf.fill_rounded_rect(l.font_list_rect, 5, pal.inset);
    surf.draw_rounded_outline(l.font_list_rect, 5, pal.line);

    let filtered = state.filtered_indices();
    if filtered.is_empty() {
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Regular,
            11,
            l.font_list_rect.left + 12,
            l.font_list_rect.top + 18,
            "No fonts match filter",
            pal.muted,
            l.font_list_rect,
        );
    } else {
        for slot in 0..FONTS_VISIBLE {
            let Some(&idx) = filtered.get(state.font_scroll + slot) else {
                break;
            };
            let f = &state.fonts[idx];
            let row = l.font_rows[slot];
            let is_sel = f.id == state.selected_id;
            let is_cmp = state.active_tab == MainTab::Compare && f.id == state.compare_id;
            let is_hov = hovered == Some(Hit::FontRow(slot));
            let bg = if is_sel {
                pal.selection
            } else if is_cmp {
                Color::rgb(30, 56, 68)
            } else if is_hov {
                Color::rgb(32, 44, 66)
            } else {
                Color::rgb(18, 24, 38)
            };
            surf.fill_rounded_rect(row, 4, bg);
            surf.draw_rounded_outline(
                row,
                4,
                if is_sel { pal.accent } else if is_cmp { pal.emerald } else { Color::rgb(42, 54, 76) },
            );

            // Left category accent stripe
            surf.fill_rect(Rect::from_xywh(row.left + 2, row.top + 4, 3, row.height() - 8), cat_color(f.category, &pal));

            let fam = truncate_chars(&f.sfnt.family, 18);
            fonts::draw_text(
                &mut surf,
                font,
                if is_sel { Weight::Bold } else { Weight::Regular },
                12,
                row.left + 10,
                row.top + 4,
                &fam,
                pal.text,
                Rect::new(row.left + 8, row.top, row.right - 30, row.bottom),
            );
            let sub_meta = format!(
                "{} · W{} · {}g",
                f.sfnt.flavor.badge(),
                f.sfnt.weight_class,
                f.sfnt.num_glyphs
            );
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Regular,
                10,
                row.left + 10,
                row.top + 22,
                &sub_meta,
                pal.muted,
                Rect::new(row.left + 8, row.top, row.right - 30, row.bottom),
            );

            // Star button
            let star_r = l.font_stars[slot];
            let star_col = if f.favorite { pal.amber } else { pal.muted };
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                star_r.left + 5,
                star_r.top + 5,
                if f.favorite { "★" } else { "☆" },
                star_col,
                star_r,
            );
        }
    }

    draw_button(&mut surf, font, l.btn_font_prev, "▲ Prev", false, hovered == Some(Hit::FontPrev), false, state.font_scroll > 0, &pal);
    draw_button(
        &mut surf,
        font,
        l.btn_font_next,
        "▼ Next",
        false,
        hovered == Some(Hit::FontNext),
        false,
        state.font_scroll + FONTS_VISIBLE < filtered.len(),
        &pal,
    );

    // ------------------------------------------------------------------------
    // Right Main Panel
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.main_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.main_panel, 6, pal.line);

    draw_button(&mut surf, font, l.tab_waterfall, "Waterfall", state.active_tab == MainTab::Waterfall, hovered == Some(Hit::TabWaterfall), false, true, &pal);
    draw_button(&mut surf, font, l.tab_compare, "Compare", state.active_tab == MainTab::Compare, hovered == Some(Hit::TabCompare), false, true, &pal);
    draw_button(&mut surf, font, l.tab_glyphs, "Glyph Inspector", state.active_tab == MainTab::Glyphs, hovered == Some(Hit::TabGlyphs), false, true, &pal);
    draw_button(&mut surf, font, l.tab_metadata, "Metadata", state.active_tab == MainTab::Metadata, hovered == Some(Hit::TabMetadata), false, true, &pal);

    surf.fill_rounded_rect(l.hero_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.hero_pill, 4, cat_color(sel.category, &pal));
    let hero_tag = format!("{} | {} | W{}", sel.sfnt.flavor.badge(), sel.category.label(), sel.sfnt.weight_class);
    let htw = fonts::text_width(Weight::Bold, 11, &hero_tag);
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Bold,
        11,
        l.hero_pill.left + ((l.hero_pill.width() - htw) / 2).max(4),
        l.hero_pill.top + 5,
        &hero_tag,
        cat_color(sel.category, &pal),
        l.hero_pill,
    );

    // Selected Font Summary Banner
    surf.fill_rounded_rect(l.font_banner, 5, pal.inset);
    surf.draw_rounded_outline(l.font_banner, 5, pal.line);
    let banner_l = format!("{} {}", truncate_chars(&sel.sfnt.family, 24), truncate_chars(&sel.sfnt.subfamily, 14));
    fonts::draw_text(&mut surf, font, Weight::Bold, 14, l.font_banner.left + 10, l.font_banner.top + 9, &banner_l, pal.text, l.font_banner);
    let banner_r = format!(
        "UPM:{}  Asc:{:+}  Desc:{:+}  Glyphs:{}  {}",
        sel.sfnt.units_per_em,
        sel.sfnt.ascender,
        sel.sfnt.descender,
        sel.sfnt.num_glyphs,
        if sel.sfnt.is_monospace { "[MONO]" } else { "[PROP]" }
    );
    let brw = fonts::text_width(Weight::Regular, 11, &banner_r);
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Regular,
        11,
        (l.font_banner.right - brw - 10).max(l.font_banner.left + 230),
        l.font_banner.top + 10,
        &banner_r,
        pal.muted,
        l.font_banner,
    );

    // Active Tab Content
    match state.active_tab {
        MainTab::Waterfall => draw_waterfall_tab(&mut surf, font, state, sel, l, hovered, &pal),
        MainTab::Compare => draw_compare_tab(&mut surf, font, state, sel, l, hovered, &pal),
        MainTab::Glyphs => draw_glyphs_tab(&mut surf, font, state, sel, l, hovered, &pal),
        MainTab::Metadata => draw_metadata_tab(&mut surf, font, sel, l, hovered, &pal),
    }

    // ------------------------------------------------------------------------
    // Bottom Status Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
    surf.draw_rounded_outline(l.status_bar, 5, pal.line);
    let hints = "1-4:Tabs  /:Search  +/-:Size  F:Fav  T:Theme  ^P:PDF  ^S:SVG  ^E:PNG  Alt+F4";
    let hw = fonts::text_width(Weight::Regular, 10, hints);
    let left_clip = Rect::new(
        l.status_bar.left + 8,
        l.status_bar.top,
        (l.status_bar.right - hw - 14).max(l.status_bar.left + 60),
        l.status_bar.bottom,
    );
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.left + 8, l.status_bar.top + 3, &state.status, pal.text, left_clip);
    fonts::draw_text(&mut surf, font, Weight::Regular, 10, l.status_bar.right - hw - 8, l.status_bar.top + 4, hints, pal.muted, l.status_bar);

    drop(surf);
    let _ = client.commit_full(win);
}

fn draw_sample_and_presets(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    surf.fill_rounded_rect(l.sample_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.sample_box,
        4,
        if state.focus == FocusArea::SampleText { pal.accent } else { pal.line },
    );
    let txt = if state.focus == FocusArea::SampleText {
        format!("{}|", truncate_chars(&state.settings.sample_text, 44))
    } else {
        truncate_chars(&state.settings.sample_text, 46)
    };
    fonts::draw_text(surf, font, Weight::Regular, 12, l.sample_box.left + 8, l.sample_box.top + 5, &txt, pal.text, l.sample_box);

    for (i, &preset) in PangramPreset::ALL.iter().enumerate() {
        draw_button(
            surf,
            font,
            l.preset_btns[i],
            preset.short_label(),
            state.settings.sample_text == preset.text(),
            hovered == Some(Hit::Preset(i)),
            false,
            true,
            pal,
        );
    }
    draw_button(surf, font, l.btn_reset_typo, "Rst", false, hovered == Some(Hit::ResetTypo), false, true, pal);
}

fn draw_waterfall_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    sel: &FontEntry,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    draw_sample_and_presets(surf, font, state, l, hovered, pal);

    // Sliders / Steppers row
    draw_button(surf, font, l.btn_size_dec, "-", false, hovered == Some(Hit::SizeDec), false, state.settings.base_size_px > 12, pal);
    let sz_lbl = format!("Sz:{}px", state.settings.base_size_px);
    fonts::draw_text(surf, font, Weight::Bold, 11, 292, 192, &sz_lbl, pal.text, l.main_panel);
    draw_button(surf, font, l.btn_size_inc, "+", false, hovered == Some(Hit::SizeInc), false, state.settings.base_size_px < 48, pal);

    draw_button(surf, font, l.btn_track_dec, "-", false, hovered == Some(Hit::TrackDec), false, state.settings.tracking_px > -4, pal);
    let trk_lbl = format!("Trk:{:+}", state.settings.tracking_px);
    fonts::draw_text(surf, font, Weight::Bold, 11, 428, 192, &trk_lbl, pal.text, l.main_panel);
    draw_button(surf, font, l.btn_track_inc, "+", false, hovered == Some(Hit::TrackInc), false, state.settings.tracking_px < 12, pal);

    draw_button(surf, font, l.btn_lead_dec, "-", false, hovered == Some(Hit::LeadDec), false, state.settings.line_height_pct > 100, pal);
    let ld_lbl = format!("LH:{}%", state.settings.line_height_pct);
    fonts::draw_text(surf, font, Weight::Bold, 11, 566, 192, &ld_lbl, pal.text, l.main_panel);
    draw_button(surf, font, l.btn_lead_inc, "+", false, hovered == Some(Hit::LeadInc), false, state.settings.line_height_pct < 220, pal);

    draw_button(surf, font, l.btn_jump_compare, "Compare ->", false, hovered == Some(Hit::JumpCompare), false, true, pal);
    draw_button(surf, font, l.btn_jump_glyphs, "Glyphs ->", false, hovered == Some(Hit::JumpGlyphs), false, true, pal);

    // Waterfall Preview Canvas (Light or Dark mode!)
    let (bg, fg, muted, rule, tag_col) = if state.settings.dark_preview {
        (
            Color::rgb(11, 15, 25),
            Color::rgb(241, 246, 252),
            Color::rgb(122, 144, 174),
            Color::rgb(32, 44, 66),
            pal.accent,
        )
    } else {
        (
            Color::rgb(248, 250, 253),
            Color::rgb(18, 26, 40),
            Color::rgb(100, 116, 138),
            Color::rgb(218, 226, 238),
            Color::rgb(24, 100, 196),
        )
    };

    surf.fill_rounded_rect(l.waterfall_canvas, 6, bg);
    surf.draw_rounded_outline(l.waterfall_canvas, 6, pal.line);

    let wgt = if sel.sfnt.is_bold || sel.sfnt.weight_class >= 600 {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let text = if state.settings.sample_text.is_empty() {
        PangramPreset::English.text()
    } else {
        state.settings.sample_text.as_str()
    };

    // Render 6 strictly increasing specimen sizes anchored around base_size_px (12..48 range)
    let base = state.settings.base_size_px;
    let rows = waterfall_sizes(base);
    let text_clip = Rect::new(
        l.waterfall_canvas.left + 54,
        l.waterfall_canvas.top + 6,
        l.waterfall_canvas.right - 10,
        l.waterfall_canvas.bottom - 34,
    );

    let mut y = l.waterfall_canvas.top + 10;
    for &sz in &rows {
        let is_base = sz == base;
        let row_wgt = if sz >= 28 { Weight::Bold } else { wgt };
        let trk = state.settings.tracking_px;
        let rendered_h = scaled_line_height(row_wgt, sz);
        if y + rendered_h.min(20) > text_clip.bottom {
            break;
        }
        let step = ((sz as i32 * state.settings.line_height_pct as i32) / 100)
            .max(rendered_h + 6)
            .clamp(24, 72);
        let lbl = format!("{}px", sz);
        let lbl_y = y + ((rendered_h - 14) / 2).max(0);
        fonts::draw_text(
            surf,
            font,
            if is_base { Weight::Bold } else { Weight::Regular },
            11,
            l.waterfall_canvas.left + 10,
            lbl_y,
            &lbl,
            if is_base { tag_col } else { muted },
            l.waterfall_canvas,
        );
        let row_clip = Rect::new(
            text_clip.left,
            y.max(text_clip.top),
            text_clip.right,
            (y + step - 4).min(text_clip.bottom),
        );
        let row_text = fit_scaled_ellipsis(row_wgt, sz, trk, text, (row_clip.width() - 6).max(24));
        draw_scaled_tracked_text(
            surf,
            font,
            row_wgt,
            sz,
            l.waterfall_canvas.left + 58,
            y,
            trk,
            &row_text,
            fg,
            row_clip,
        );
        let line_y = y + step - 3;
        if line_y < text_clip.bottom {
            surf.fill_rect(Rect::new(l.waterfall_canvas.left + 10, line_y, l.waterfall_canvas.right - 10, line_y + 1), rule);
        }
        y += step;
    }

    // Bottom alphabet & script coverage footer strip inside waterfall canvas
    let foot_y = l.waterfall_canvas.bottom - 28;
    surf.fill_rect(Rect::new(l.waterfall_canvas.left + 8, foot_y - 4, l.waterfall_canvas.right - 8, foot_y - 3), rule);
    let cov_txt = format!(
        "Scripts: {}  |  cmap fmt {} ({} codepoints)",
        sel.sfnt.coverage.covered_scripts_summary(),
        sel.sfnt.cmap_format,
        sel.sfnt.mapped_codepoint_count
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        l.waterfall_canvas.left + 12,
        foot_y + 2,
        &cov_txt,
        muted,
        l.waterfall_canvas,
    );
}

fn draw_compare_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    sel: &FontEntry,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    draw_sample_and_presets(surf, font, state, l, hovered, pal);

    let cmp = state.compare_font();
    let hdr = format!("A: {} vs B: {}", truncate_chars(&sel.sfnt.family, 13), truncate_chars(&cmp.sfnt.family, 13));
    fonts::draw_text(surf, font, Weight::Bold, 11, 260, 192, &hdr, pal.accent, Rect::new(258, 188, 454, 212));

    draw_button(surf, font, l.btn_cmp_prev, "< Prev B", false, hovered == Some(Hit::CmpPrev), false, true, pal);
    draw_button(surf, font, l.btn_cmp_swap, "Swap A/B", false, hovered == Some(Hit::CmpSwap), false, true, pal);
    draw_button(surf, font, l.btn_cmp_next, "Next B >", false, hovered == Some(Hit::CmpNext), false, true, pal);
    draw_button(surf, font, l.btn_cmp_reset, "Reset B", false, hovered == Some(Hit::CmpReset), false, true, pal);
    draw_button(surf, font, l.btn_cmp_to_glyphs, "Glyphs ->", false, hovered == Some(Hit::CmpToGlyphs), false, true, pal);

    let (card_bg, fg, muted) = if state.settings.dark_preview {
        (Color::rgb(11, 15, 25), Color::rgb(241, 246, 252), Color::rgb(138, 160, 190))
    } else {
        (Color::rgb(248, 250, 253), Color::rgb(18, 26, 40), Color::rgb(96, 112, 134))
    };

    for (card_rect, entry, tag, accent_col) in [
        (l.cmp_card_a, sel, "FONT A", pal.accent),
        (l.cmp_card_b, cmp, "FONT B", pal.emerald),
    ] {
        surf.fill_rounded_rect(card_rect, 6, card_bg);
        surf.draw_rounded_outline(card_rect, 6, accent_col);
        let inner = Rect::new(
            card_rect.left + 10,
            card_rect.top + 4,
            card_rect.right - 10,
            card_rect.bottom - 4,
        );
        let max_w = inner.width();
        let title_raw = format!("{}: {} ({})", tag, entry.sfnt.family, entry.sfnt.subfamily);
        let title = fit_scaled_ellipsis(Weight::Bold, 11, 0, &title_raw, max_w);
        fonts::draw_text(surf, font, Weight::Bold, 11, inner.left, card_rect.top + 8, &title, accent_col, inner);
        let wgt = if entry.sfnt.weight_class >= 600 { Weight::Bold } else { Weight::Regular };
        let sample = if state.settings.sample_text.is_empty() {
            PangramPreset::English.text()
        } else {
            state.settings.sample_text.as_str()
        };
        let s20 = fit_scaled_ellipsis(wgt, 20, state.settings.tracking_px, sample, max_w);
        draw_scaled_tracked_text(
            surf,
            font,
            wgt,
            20,
            inner.left,
            card_rect.top + 28,
            state.settings.tracking_px,
            &s20,
            fg,
            inner,
        );
        let s14 = fit_scaled_ellipsis(wgt, 14, state.settings.tracking_px, sample, max_w);
        draw_scaled_tracked_text(
            surf,
            font,
            wgt,
            14,
            inner.left,
            card_rect.top + 60,
            state.settings.tracking_px,
            &s14,
            fg,
            inner,
        );
        let alpha = fit_scaled_ellipsis(
            Weight::Regular,
            11,
            0,
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789",
            max_w,
        );
        fonts::draw_text(surf, font, Weight::Regular, 11, inner.left, card_rect.top + 88, &alpha, muted, inner);
        let fmeta_raw = format!("W{} | UPM {} | {} glyphs", entry.sfnt.weight_class, entry.sfnt.units_per_em, entry.sfnt.num_glyphs);
        let fmeta = fit_scaled_ellipsis(Weight::Bold, 11, 0, &fmeta_raw, max_w);
        fonts::draw_text(surf, font, Weight::Bold, 11, inner.left, card_rect.top + 112, &fmeta, muted, inner);
    }

    // Metrics Diff Table
    surf.fill_rounded_rect(l.cmp_diff_box, 6, pal.inset);
    surf.draw_rounded_outline(l.cmp_diff_box, 6, pal.line);

    let x0 = l.cmp_diff_box.left + 12;
    let x1 = x0 + 140;
    let x2 = x0 + 300;
    let x3 = x0 + 460;
    let y0 = l.cmp_diff_box.top + 8;

    fonts::draw_text(surf, font, Weight::Bold, 11, x0, y0, "METRIC", pal.muted, l.cmp_diff_box);
    fonts::draw_text(surf, font, Weight::Bold, 11, x1, y0, &truncate_chars(&sel.sfnt.family, 16), pal.accent, l.cmp_diff_box);
    fonts::draw_text(surf, font, Weight::Bold, 11, x2, y0, &truncate_chars(&cmp.sfnt.family, 16), pal.emerald, l.cmp_diff_box);
    fonts::draw_text(surf, font, Weight::Bold, 11, x3, y0, "DIFF (B - A)", pal.amber, l.cmp_diff_box);

    let diff_rows = [
        (
            "Weight Class",
            format!("{}", sel.sfnt.weight_class),
            format!("{}", cmp.sfnt.weight_class),
            format!("{:+}", cmp.sfnt.weight_class as i32 - sel.sfnt.weight_class as i32),
        ),
        (
            "Units per EM",
            format!("{}", sel.sfnt.units_per_em),
            format!("{}", cmp.sfnt.units_per_em),
            format!("{:+}", cmp.sfnt.units_per_em as i32 - sel.sfnt.units_per_em as i32),
        ),
        (
            "Asc / Desc / Gap",
            format!("{}/{}/{}", sel.sfnt.ascender, sel.sfnt.descender, sel.sfnt.line_gap),
            format!("{}/{}/{}", cmp.sfnt.ascender, cmp.sfnt.descender, cmp.sfnt.line_gap),
            format!("Asc {:+}", cmp.sfnt.ascender as i32 - sel.sfnt.ascender as i32),
        ),
        (
            "Glyph Count",
            format!("{}", sel.sfnt.num_glyphs),
            format!("{}", cmp.sfnt.num_glyphs),
            format!("{:+}", cmp.sfnt.num_glyphs as i32 - sel.sfnt.num_glyphs as i32),
        ),
        (
            "Monospace",
            String::from(if sel.sfnt.is_monospace { "Fixed Pitch" } else { "Proportional" }),
            String::from(if cmp.sfnt.is_monospace { "Fixed Pitch" } else { "Proportional" }),
            String::from(if sel.sfnt.is_monospace == cmp.sfnt.is_monospace { "Same" } else { "Different" }),
        ),
        (
            "Latin / Hangul",
            format!("{}% / {}%", sel.sfnt.coverage.pct(UnicodeBlock::BasicLatin), sel.sfnt.coverage.pct(UnicodeBlock::Hangul)),
            format!("{}% / {}%", cmp.sfnt.coverage.pct(UnicodeBlock::BasicLatin), cmp.sfnt.coverage.pct(UnicodeBlock::Hangul)),
            format!("KR {:+}%", cmp.sfnt.coverage.pct(UnicodeBlock::Hangul) as i32 - sel.sfnt.coverage.pct(UnicodeBlock::Hangul) as i32),
        ),
        (
            "Math / Box / CJK",
            format!(
                "{}%/{}%/{}%",
                sel.sfnt.coverage.pct(UnicodeBlock::MathSymbols),
                sel.sfnt.coverage.pct(UnicodeBlock::BoxDrawing),
                sel.sfnt.coverage.pct(UnicodeBlock::Cjk)
            ),
            format!(
                "{}%/{}%/{}%",
                cmp.sfnt.coverage.pct(UnicodeBlock::MathSymbols),
                cmp.sfnt.coverage.pct(UnicodeBlock::BoxDrawing),
                cmp.sfnt.coverage.pct(UnicodeBlock::Cjk)
            ),
            format!("CJK {:+}%", cmp.sfnt.coverage.pct(UnicodeBlock::Cjk) as i32 - sel.sfnt.coverage.pct(UnicodeBlock::Cjk) as i32),
        ),
    ];

    for (i, (k, va, vb, vd)) in diff_rows.iter().enumerate() {
        let ry = y0 + 24 + (i as i32) * 23;
        if i % 2 == 0 {
            surf.fill_rect(Rect::from_xywh(l.cmp_diff_box.left + 6, ry - 2, l.cmp_diff_box.width() - 12, 20), Color::rgb(18, 25, 40));
        }
        fonts::draw_text(surf, font, Weight::Bold, 11, x0, ry, k, pal.muted, l.cmp_diff_box);
        fonts::draw_text(surf, font, Weight::Regular, 11, x1, ry, va, pal.text, l.cmp_diff_box);
        fonts::draw_text(surf, font, Weight::Regular, 11, x2, ry, vb, pal.text, l.cmp_diff_box);
        fonts::draw_text(surf, font, Weight::Bold, 11, x3, ry, vd, pal.amber, l.cmp_diff_box);
    }
}

fn draw_glyphs_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    sel: &FontEntry,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    for (i, &block) in UnicodeBlock::ALL.iter().enumerate() {
        draw_button(
            surf,
            font,
            l.block_btns[i],
            block.short_label(),
            state.glyph_block == block,
            hovered == Some(Hit::GlyphBlock(i)),
            false,
            true,
            pal,
        );
    }

    let cps = state.current_block_codepoints();
    let max_page = cps.len().saturating_sub(1) / GLYPHS_PER_PAGE;
    draw_button(surf, font, l.btn_glyph_prev, "< Prev Pg", false, hovered == Some(Hit::GlyphPrevPage), false, state.glyph_page > 0, pal);
    draw_button(surf, font, l.btn_glyph_next, "Next Pg >", false, hovered == Some(Hit::GlyphNextPage), false, state.glyph_page < max_page, pal);

    surf.fill_rounded_rect(l.glyph_page_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.glyph_page_pill, 4, pal.line);
    let pg_txt = format!(
        "{}: Pg {}/{} ({} cp)",
        state.glyph_block.short_label(),
        state.glyph_page + 1,
        max_page + 1,
        cps.len()
    );
    fonts::draw_text(surf, font, Weight::Bold, 11, l.glyph_page_pill.left + 8, l.glyph_page_pill.top + 4, &pg_txt, pal.text, l.glyph_page_pill);

    draw_button(surf, font, l.btn_glyph_to_wf, "<- Waterfall", false, hovered == Some(Hit::GlyphToWaterfall), false, true, pal);
    draw_button(surf, font, l.btn_glyph_to_meta, "Metadata ->", false, hovered == Some(Hit::GlyphToMetadata), false, true, pal);

    // 4x4 Glyph Grid
    surf.fill_rounded_rect(l.glyph_grid_rect, 6, pal.inset);
    surf.draw_rounded_outline(l.glyph_grid_rect, 6, pal.line);

    let start = state.glyph_page * GLYPHS_PER_PAGE;
    if cps.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            l.glyph_grid_rect.left + 20,
            l.glyph_grid_rect.top + 28,
            "No mapped codepoints in this Unicode block",
            pal.muted,
            l.glyph_grid_rect,
        );
    } else {
        for i in 0..GLYPHS_PER_PAGE {
            let Some(&cp) = cps.get(start + i) else {
                break;
            };
            let cell = l.glyph_cells[i];
            let is_sel = cp == state.selected_cp;
            let is_hov = hovered == Some(Hit::GlyphCell(i));
            let bg = if is_sel {
                pal.selection
            } else if is_hov {
                Color::rgb(34, 48, 72)
            } else {
                Color::rgb(18, 25, 40)
            };
            surf.fill_rounded_rect(cell, 5, bg);
            surf.draw_rounded_outline(cell, 5, if is_sel { pal.accent } else { Color::rgb(42, 56, 80) });

            let ch_s = char::from_u32(cp)
                .map(|c| format!("{}", c))
                .unwrap_or_else(|| String::from("?"));
            let gw = scaled_tracked_width(Weight::Bold, 24, 0, &ch_s);
            let gh = scaled_line_height(Weight::Bold, 24);
            let cell_glyph_clip = Rect::new(cell.left + 4, cell.top + 4, cell.right - 4, cell.bottom - 20);
            draw_scaled_tracked_text(
                surf,
                font,
                Weight::Bold,
                24,
                cell.left + ((cell.width() - gw) / 2).max(4),
                cell.top + ((cell.height() - 20 - gh) / 2).max(6),
                0,
                &ch_s,
                pal.text,
                cell_glyph_clip,
            );
            let code_lbl = format!("U+{:04X}", cp);
            let cw = fonts::text_width(Weight::Regular, 10, &code_lbl);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                10,
                cell.left + ((cell.width() - cw) / 2).max(2),
                cell.bottom - 18,
                &code_lbl,
                if is_sel { pal.accent } else { pal.muted },
                cell,
            );
        }
    }

    // Right Selected Glyph Inspector Panel
    surf.fill_rounded_rect(l.glyph_detail_rect, 6, pal.inset);
    surf.draw_rounded_outline(l.glyph_detail_rect, 6, pal.line);

    let d = sel.sfnt.glyph_detail(state.selected_cp);
    let box_r = Rect::from_xywh(l.glyph_detail_rect.left + 12, l.glyph_detail_rect.top + 10, 230, 106);
    surf.fill_rounded_rect(box_r, 5, Color::rgb(16, 22, 36));
    surf.draw_rounded_outline(box_r, 5, pal.accent);

    // Metric guide lines inside glyph preview box
    let asc_y = box_r.top + 20;
    let base_y = box_r.top + 76;
    let desc_y = box_r.top + 94;
    surf.fill_rect(Rect::new(box_r.left + 6, asc_y, box_r.right - 6, asc_y + 1), Color::rgb(42, 74, 110));
    surf.fill_rect(Rect::new(box_r.left + 6, base_y, box_r.right - 6, base_y + 1), pal.emerald);
    surf.fill_rect(Rect::new(box_r.left + 6, desc_y, box_r.right - 6, desc_y + 1), pal.danger);
    fonts::draw_text(surf, font, Weight::Regular, 10, box_r.left + 8, asc_y - 12, "Asc", pal.muted, box_r);
    fonts::draw_text(surf, font, Weight::Regular, 10, box_r.left + 8, base_y - 12, "Base", pal.emerald, box_r);

    let ch_s = char::from_u32(d.codepoint)
        .map(|c| format!("{}", c))
        .unwrap_or_else(|| String::from("?"));
    draw_inspected_glyph(surf, font, &ch_s, box_r, asc_y, base_y, pal.text);

    let rows = [
        ("Codepoint", format!("U+{:04X}", d.codepoint)),
        ("Block", truncate_chars(UnicodeBlock::from_codepoint(d.codepoint), 18)),
        ("UTF-8 Bytes", format_utf8_bytes(d.codepoint)),
        ("HTML Entity", truncate_chars(&format_html_entity(d.codepoint), 18)),
        ("SFNT GID", format!("#{}", d.glyph_id)),
        ("Advance / LSB", format!("{} / {:+} u", d.advance_width, d.lsb)),
        (
            "Contours",
            if d.is_composite {
                String::from("Composite")
            } else {
                format!("{} contour(s)", d.contours)
            },
        ),
        ("BBox Min", format!("({}, {})", d.x_min, d.y_min)),
        ("BBox Max", format!("({}, {})", d.x_max, d.y_max)),
    ];

    for (i, (k, v)) in rows.iter().enumerate() {
        let ry = box_r.bottom + 10 + (i as i32) * 23;
        fonts::draw_text(surf, font, Weight::Bold, 11, l.glyph_detail_rect.left + 12, ry, k, pal.muted, l.glyph_detail_rect);
        fonts::draw_text(surf, font, Weight::Regular, 11, l.glyph_detail_rect.left + 106, ry, v, pal.text, l.glyph_detail_rect);
    }
}

fn draw_metadata_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    sel: &FontEntry,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    // Left Identification & SFNT Metrics Card
    surf.fill_rounded_rect(l.meta_left_rect, 6, pal.inset);
    surf.draw_rounded_outline(l.meta_left_rect, 6, pal.line);
    fonts::draw_text(surf, font, Weight::Bold, 11, l.meta_left_rect.left + 10, l.meta_left_rect.top + 8, "SFNT IDENTITY & TYPOGRAPHY METRICS", pal.accent, l.meta_left_rect);

    let angle_str = format!("{}.{} deg", sel.sfnt.italic_angle_tenths / 10, (sel.sfnt.italic_angle_tenths % 10).abs());
    let rows = [
        ("Family", truncate_chars(&sel.sfnt.family, 24)),
        ("Subfamily", truncate_chars(&sel.sfnt.subfamily, 24)),
        ("Full Name", truncate_chars(&sel.sfnt.full_name, 24)),
        ("PostScript", truncate_chars(&sel.sfnt.postscript_name, 24)),
        ("Format", String::from(sel.sfnt.flavor.label())),
        ("Version", truncate_chars(&sel.sfnt.version, 24)),
        ("Designer", truncate_chars(&sel.sfnt.designer, 24)),
        ("License", truncate_chars(&sel.sfnt.license, 24)),
        ("Vendor ID", sel.sfnt.vendor_id.clone()),
        ("Source", truncate_chars(&sel.source_path, 24)),
        ("Units / EM", format!("{} units", sel.sfnt.units_per_em)),
        ("Asc / Desc", format!("{:+} / {:+} (Gap {})", sel.sfnt.ascender, sel.sfnt.descender, sel.sfnt.line_gap)),
        ("x-H / Cap-H", format!("{} / {}", sel.sfnt.x_height, sel.sfnt.cap_height)),
        ("Weight / Pitch", format!("{} / {}", sel.sfnt.weight_class, if sel.sfnt.is_monospace { "Monospace" } else { "Proportional" })),
        ("Italic Angle", angle_str),
        ("Glyphs / Cmap", format!("{}g / fmt {} ({} cp)", sel.sfnt.num_glyphs, sel.sfnt.cmap_format, sel.sfnt.mapped_codepoint_count)),
        ("glyf Contours", format!("{} ({} comp)", sel.sfnt.total_glyf_contours, sel.sfnt.glyf_composite_count)),
    ];

    for (i, (k, v)) in rows.iter().enumerate() {
        let ry = l.meta_left_rect.top + 30 + (i as i32) * 21;
        if ry + 16 > l.meta_left_rect.bottom {
            break;
        }
        fonts::draw_text(surf, font, Weight::Bold, 11, l.meta_left_rect.left + 10, ry, k, pal.muted, l.meta_left_rect);
        fonts::draw_text(surf, font, Weight::Regular, 11, l.meta_left_rect.left + 110, ry, v, pal.text, l.meta_left_rect);
    }

    // Top-Right: Interactive Unicode Script Coverage Panel
    surf.fill_rounded_rect(l.meta_cov_panel, 6, pal.inset);
    surf.draw_rounded_outline(l.meta_cov_panel, 6, pal.line);
    fonts::draw_text(surf, font, Weight::Bold, 11, l.meta_cov_panel.left + 10, l.meta_cov_panel.top + 8, "UNICODE COVERAGE (Click to Inspect)", pal.accent, l.meta_cov_panel);

    for (i, &block) in UnicodeBlock::ALL.iter().enumerate() {
        let row = l.meta_cov_rows[i];
        let is_hov = hovered == Some(Hit::MetaCovJump(i));
        let pct = sel.sfnt.coverage.pct(block) as i32;
        surf.fill_rounded_rect(row, 4, if is_hov { pal.selection } else { Color::rgb(18, 25, 40) });
        surf.draw_rounded_outline(row, 4, if is_hov { pal.accent } else { Color::rgb(38, 50, 72) });
        fonts::draw_text(surf, font, Weight::Bold, 10, row.left + 6, row.top + 4, block.label(), pal.text, row);
        let bar_bg = Rect::from_xywh(row.left + 106, row.top + 6, 116, 10);
        surf.fill_rounded_rect(bar_bg, 2, Color::rgb(10, 14, 24));
        let fw = (bar_bg.width() * pct) / 100;
        if fw > 0 {
            surf.fill_rounded_rect(
                Rect::from_xywh(bar_bg.left, bar_bg.top, fw, bar_bg.height()),
                2,
                if pct >= 80 { pal.emerald } else { pal.accent },
            );
        }
        let pl = format!("{:3}%", pct);
        fonts::draw_text(surf, font, Weight::Bold, 10, row.right - 38, row.top + 4, &pl, pal.text, row);
    }

    // Bottom-Right: SFNT Table Directory
    surf.fill_rounded_rect(l.meta_tables_rect, 6, pal.inset);
    surf.draw_rounded_outline(l.meta_tables_rect, 6, pal.line);
    let thdr = format!("SFNT TABLES ({} | {} B)", sel.sfnt.tables.len(), sel.sfnt.file_size);
    fonts::draw_text(surf, font, Weight::Bold, 11, l.meta_tables_rect.left + 10, l.meta_tables_rect.top + 8, &thdr, pal.accent, l.meta_tables_rect);

    for (i, rec) in sel.sfnt.tables.iter().take(12).enumerate() {
        let col = (i % 2) as i32;
        let row = (i / 2) as i32;
        let tx = l.meta_tables_rect.left + 10 + col * 136;
        let ty = l.meta_tables_rect.top + 32 + row * 23;
        let pill = Rect::from_xywh(tx, ty, 128, 19);
        surf.fill_rounded_rect(pill, 3, Color::rgb(18, 25, 40));
        surf.draw_rounded_outline(pill, 3, Color::rgb(42, 54, 76));
        let info = format!("{}  {}B", rec.tag_str(), rec.length);
        fonts::draw_text(surf, font, Weight::Regular, 10, pill.left + 6, pill.top + 3, &info, pal.text, pill);
    }
}
