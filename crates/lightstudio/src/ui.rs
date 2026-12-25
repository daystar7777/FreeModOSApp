//! Zero-float dark-glass `uitk` studio renderer for LightStudio Pro.
//!
//! Renders the studio toolbar, catalog filter/rating/flag/color-label bar, curated preset rail
//! with EXIF summary, live photo develop viewport with interactive Before/After split divider and
//! translucent RGB Histogram overlay, Basic / 3-Point Tone Curve & 6-Channel HSL / Files & XMP
//! inspector sidebar, bottom live-thumbnail filmstrip, and status bar.

#![cfg(target_os = "none")]

use alloc::format;
use alloc::string::String;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::RgbaImage;
use uitk::{fonts, fonts::Weight, theme, widgets, GuiClient, ShmWindow};

use crate::catalog::{CatalogFilter, Flag};
use crate::develop::build_tone_curve_lut;
use crate::engine::{
    format_basic_value, stars_ascii, AppState, Hit, InspectorTab, Layout, FILES_VISIBLE,
    FILMSTRIP_VISIBLE,
};
use crate::xmp::fmt_ev_hundredths;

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
    danger: Color,
    violet: Color,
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
        danger: theme::DANGER,
        violet: theme::VIOLET,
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

fn truncate_to_width(s: &str, weight: Weight, size: u16, max_w: i32) -> String {
    if fonts::text_width(weight, size, s) <= max_w {
        return String::from(s);
    }
    let ell_w = fonts::text_width(weight, size, "..");
    let limit = (max_w - ell_w).max(0);
    let mut out = String::new();
    for ch in s.chars() {
        out.push(ch);
        if fonts::text_width(weight, size, &out) > limit {
            out.pop();
            break;
        }
    }
    out.push_str("..");
    out
}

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

fn blit_image(surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst: Rect, clip: Rect) {
    let area = dst.intersect(clip).intersect(surf.bounds());
    if area.is_empty() || dst.width() <= 0 || dst.height() <= 0 || img.width == 0 || img.height == 0 {
        return;
    }
    let dw = dst.width() as usize;
    let dh = dst.height() as usize;
    let sw = img.width as usize;
    let sh = img.height as usize;

    for y in area.top..area.bottom {
        let sy = (((y - dst.top) as usize) * sh / dh).min(sh - 1);
        let srow = sy * sw;
        for x in area.left..area.right {
            let sx = (((x - dst.left) as usize) * sw / dw).min(sw - 1);
            let (r, g, b, _) = RgbaImage::unpack(img.pixels[srow + sx]);
            surf.put_rgb(x, y, Color::rgb(r, g, b));
        }
    }
}

fn draw_histogram_overlay(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    rect: Rect,
) {
    surf.fill_rounded_rect_alpha(rect, 5, Color::rgb(8, 12, 22), 215);
    surf.draw_rounded_outline(rect, 5, Color::rgb(64, 88, 124));

    let chart_h = 28;
    let base_y = rect.bottom - 5;
    let x0 = rect.left + 8;
    let max_b = state.histogram.max_bin.max(1) as i32;

    for i in 0..32 {
        let bx = x0 + (i as i32) * 3 + (i as i32) / 2;
        let hr = ((state.histogram.r_bins[i] as i32 * chart_h) / max_b).min(chart_h);
        let hg = ((state.histogram.g_bins[i] as i32 * chart_h) / max_b).min(chart_h);
        let hb = ((state.histogram.b_bins[i] as i32 * chart_h) / max_b).min(chart_h);
        let hl = ((state.histogram.l_bins[i] as i32 * chart_h) / max_b).min(chart_h);
        if hl > 0 {
            surf.fill_rect_alpha(
                Rect::new(bx, base_y - hl, bx + 3, base_y),
                Color::rgb(220, 232, 248),
                75,
            );
        }
        if hr > 0 {
            surf.fill_rect_alpha(
                Rect::new(bx, base_y - hr, bx + 2, base_y),
                Color::rgb(248, 113, 113),
                175,
            );
        }
        if hg > 0 {
            surf.fill_rect_alpha(
                Rect::new(bx, base_y - hg, bx + 2, base_y),
                Color::rgb(52, 211, 153),
                175,
            );
        }
        if hb > 0 {
            surf.fill_rect_alpha(
                Rect::new(bx, base_y - hb, bx + 2, base_y),
                Color::rgb(56, 189, 248),
                175,
            );
        }
    }

    let hdr = format!(
        "RGB {}/{}/{}",
        state.histogram.mean_r, state.histogram.mean_g, state.histogram.mean_b
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        10,
        rect.left + 6,
        rect.top + 1,
        &hdr,
        Color::rgb(184, 206, 234),
        rect,
    );
}

fn draw_slider_gauge(
    surf: &mut SurfaceMut<'_>,
    bar: Rect,
    val: i16,
    min_v: i16,
    max_v: i16,
    accent: Color,
    pal: &Palette,
) {
    surf.fill_rounded_rect(bar, 3, Color::rgb(14, 20, 34));
    surf.draw_rounded_outline(bar, 3, Color::rgb(46, 62, 88));
    let span = (max_v as i32 - min_v as i32).max(1);
    let zero_x = bar.left + (((0 - min_v as i32) * bar.width()) / span).clamp(0, bar.width());
    let val_x = bar.left + (((val as i32 - min_v as i32) * bar.width()) / span).clamp(0, bar.width());
    let f0 = zero_x.min(val_x);
    let f1 = zero_x.max(val_x);
    if f1 > f0 {
        surf.fill_rect(Rect::new(f0, bar.top + 2, f1, bar.bottom - 2), accent);
    }
    // Center tick & thumb pip
    surf.fill_rect(Rect::new(zero_x, bar.top + 1, (zero_x + 1).min(bar.right), bar.bottom - 1), pal.muted);
    let kx = val_x.clamp(bar.left + 2, bar.right - 3);
    surf.fill_rect(Rect::new(kx - 1, bar.top + 1, kx + 2, bar.bottom - 1), Color::rgb(245, 250, 255));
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
    let active = state.active();

    let mut surf = client.surface_mut(win);
    widgets::draw_window_frame(&mut surf, font, "LightStudio Pro", win.active, true);

    // ------------------------------------------------------------------------
    // Row 1: Main Toolbar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.toolbar, 6, pal.panel);
    surf.draw_rounded_outline(l.toolbar, 6, pal.line);

    draw_button(&mut surf, font, l.btn_open_home, "Import", false, hovered == Some(Hit::OpenHome), false, true, &pal);
    draw_button(&mut surf, font, l.btn_save_xmp, "Save XMP", false, hovered == Some(Hit::SaveXmp), true, true, &pal);
    draw_button(&mut surf, font, l.btn_load_xmp, "Load XMP", false, hovered == Some(Hit::LoadXmp), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_png, "PNG", false, hovered == Some(Hit::ExportPng), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_bmp, "BMP", false, hovered == Some(Hit::ExportBmp), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_ppm, "PPM", false, hovered == Some(Hit::ExportPpm), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_pdf, "PDF Sheet", false, hovered == Some(Hit::ExportPdf), false, true, &pal);
    draw_button(&mut surf, font, l.btn_undo, "Undo", false, hovered == Some(Hit::Undo), false, !active.undo_stack.is_empty(), &pal);
    draw_button(&mut surf, font, l.btn_redo, "Redo", false, hovered == Some(Hit::Redo), false, !active.redo_stack.is_empty(), &pal);
    draw_button(&mut surf, font, l.btn_copy_set, "Copy", false, hovered == Some(Hit::CopySettings), false, true, &pal);
    draw_button(&mut surf, font, l.btn_paste_set, "Paste", false, hovered == Some(Hit::PasteSettings), false, state.clipboard_settings.is_some(), &pal);
    draw_button(&mut surf, font, l.btn_split, if state.split_compare { "Split: ON" } else { "Split \\" }, state.split_compare, hovered == Some(Hit::ToggleSplit), false, true, &pal);

    surf.fill_rounded_rect(l.info_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.info_pill, 4, pal.line);
    let info_txt = format!("{}P | {}x{}", state.photos.len(), active.original.width, active.original.height);
    let iw = fonts::text_width(Weight::Bold, 11, &info_txt);
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Bold,
        11,
        l.info_pill.left + ((l.info_pill.width() - iw) / 2).max(4),
        l.info_pill.top + 4,
        &info_txt,
        pal.accent,
        l.info_pill,
    );

    // ------------------------------------------------------------------------
    // Row 2: Catalog Filter, Star Ratings, Pick/Reject, Color Label, Reset
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.filter_bar, 6, pal.panel);
    surf.draw_rounded_outline(l.filter_bar, 6, pal.line);

    let all_lbl = format!("All {}", state.photos.len());
    let pick_lbl = format!("Pick {}", state.count_picked());
    let r3_lbl = format!("3*+ {}", state.count_rated3());
    draw_button(&mut surf, font, l.btn_filter_all, &all_lbl, state.filter == CatalogFilter::All, hovered == Some(Hit::Filter(CatalogFilter::All)), false, true, &pal);
    draw_button(&mut surf, font, l.btn_filter_picked, &pick_lbl, state.filter == CatalogFilter::Picked, hovered == Some(Hit::Filter(CatalogFilter::Picked)), false, true, &pal);
    draw_button(&mut surf, font, l.btn_filter_rated, &r3_lbl, state.filter == CatalogFilter::Rated3Plus, hovered == Some(Hit::Filter(CatalogFilter::Rated3Plus)), false, true, &pal);

    for star in 0..=5u8 {
        let lbl = if star == 0 { String::from("0") } else { format!("{}*", star) };
        let is_lit = star > 0 && star <= active.rating;
        let is_cur = star == active.rating;
        let r = l.btn_stars[star as usize];
        draw_button(&mut surf, font, r, &lbl, is_cur, hovered == Some(Hit::Rate(star)), false, true, &pal);
        if is_lit {
            surf.fill_rect(Rect::new(r.left + 4, r.bottom - 3, r.right - 4, r.bottom - 1), pal.amber);
        }
    }

    draw_button(&mut surf, font, l.btn_flag_pick, "Pick", active.flag == Flag::Picked, hovered == Some(Hit::Flag(Flag::Picked)), false, true, &pal);
    draw_button(&mut surf, font, l.btn_flag_reject, "Rej", active.flag == Flag::Rejected, hovered == Some(Hit::Flag(Flag::Rejected)), false, true, &pal);
    draw_button(&mut surf, font, l.btn_flag_unflag, "Unfl", active.flag == Flag::Unflagged, hovered == Some(Hit::Flag(Flag::Unflagged)), false, true, &pal);

    let lbl_txt = format!("Lbl: {}", active.color_label.label());
    draw_button(&mut surf, font, l.btn_color_label, &lbl_txt, active.color_label.rgb().is_some(), hovered == Some(Hit::CycleColorLabel), false, true, &pal);
    if let Some((r, g, b)) = active.color_label.rgb() {
        surf.fill_rect(
            Rect::new(l.btn_color_label.left + 4, l.btn_color_label.bottom - 3, l.btn_color_label.right - 4, l.btn_color_label.bottom - 1),
            Color::rgb(r, g, b),
        );
    }

    draw_button(&mut surf, font, l.btn_reset_dev, "Reset", false, hovered == Some(Hit::ResetDevelop), false, !active.settings.is_identity(), &pal);

    surf.fill_rounded_rect(l.exif_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.exif_pill, 4, pal.line);
    let exif_s = truncate_chars(&active.exif.exposure_line, 30);
    let exif_w = fonts::text_width(Weight::Regular, 10, &exif_s);
    let exif_x = l.exif_pill.left + ((l.exif_pill.width() - exif_w) / 2).max(6);
    fonts::draw_text(&mut surf, font, Weight::Regular, 10, exif_x, l.exif_pill.top + 4, &exif_s, pal.muted, l.exif_pill);

    // ------------------------------------------------------------------------
    // Left Rail: Presets + EXIF Card
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.left_rail, 6, pal.panel);
    surf.draw_rounded_outline(l.left_rail, 6, pal.line);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 104, "PRESETS", pal.accent, l.left_rail);

    for &(preset, rect) in &l.preset_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            preset.short_label(),
            active.preset_label == preset.label(),
            hovered == Some(Hit::Preset(preset)),
            false,
            true,
            &pal,
        );
    }

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 291, "EXIF & META", pal.accent, l.left_rail);
    surf.fill_rounded_rect(l.exif_card, 5, pal.inset);
    surf.draw_rounded_outline(l.exif_card, 5, pal.line);

    let meta_lines = [
        (truncate_chars(&active.title, 14), pal.text),
        (truncate_chars(&active.exif.camera, 15), pal.accent),
        (truncate_chars(&active.exif.lens, 15), pal.muted),
        (format!("Stars: {}", stars_ascii(active.rating)), pal.amber),
        (format!("Flag: {}", active.flag.label()), match active.flag {
            Flag::Picked => pal.emerald,
            Flag::Rejected => pal.danger,
            Flag::Unflagged => pal.muted,
        }),
        (format!("Edits: {}", active.settings.active_edit_count()), pal.text),
        (if active.xmp_synced { String::from("XMP: Synced") } else { String::from("XMP: Local") }, if active.xmp_synced { pal.emerald } else { pal.muted }),
        (if state.clipboard_settings.is_some() { String::from("Clip: Ready") } else { String::from("Clip: Empty") }, if state.clipboard_settings.is_some() { pal.violet } else { pal.muted }),
    ];
    for (i, (txt, col)) in meta_lines.iter().enumerate() {
        fonts::draw_text(
            &mut surf,
            font,
            if i == 0 { Weight::Bold } else { Weight::Regular },
            10,
            l.exif_card.left + 6,
            l.exif_card.top + 6 + (i as i32) * 19,
            txt,
            *col,
            l.exif_card,
        );
    }

    // ------------------------------------------------------------------------
    // Center Photo Develop Viewport + Before/After Split + Live RGB Histogram
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.viewport, 6, Color::rgb(12, 16, 24));
    let img_rect = state.image_display_rect(l.viewport);
    if !img_rect.is_empty() {
        if state.split_compare {
            let split_x = img_rect.left + (img_rect.width() * state.split_pct) / 100;
            let left_clip = Rect::new(img_rect.left, img_rect.top, split_x, img_rect.bottom);
            let right_clip = Rect::new(split_x, img_rect.top, img_rect.right, img_rect.bottom);
            blit_image(&mut surf, &active.original, img_rect, left_clip);
            blit_image(&mut surf, &state.developed, img_rect, right_clip);

            // Glowing vertical divider + grab handle
            surf.fill_rect(Rect::new(split_x - 1, img_rect.top, split_x + 1, img_rect.bottom), pal.accent);
            let mid_y = (img_rect.top + img_rect.bottom) / 2;
            let knob = Rect::from_xywh(split_x - 11, mid_y - 10, 22, 20);
            surf.fill_rounded_rect(knob, 4, Color::rgb(14, 24, 42));
            surf.draw_rounded_outline(knob, 4, pal.accent);
            fonts::draw_text(&mut surf, font, Weight::Bold, 10, knob.left + 3, knob.top + 2, "<>", pal.text, knob);

            // BEFORE / AFTER badges
            let b_pill = Rect::from_xywh(img_rect.left + 8, img_rect.top + 8, 60, 18);
            surf.fill_rounded_rect_alpha(b_pill, 4, Color::rgb(10, 14, 24), 210);
            surf.draw_rounded_outline(b_pill, 4, pal.amber);
            fonts::draw_text(&mut surf, font, Weight::Bold, 10, b_pill.left + 7, b_pill.top + 1, "BEFORE", pal.amber, b_pill);

            let a_pill = Rect::from_xywh(img_rect.right - 64, img_rect.top + 8, 56, 18);
            surf.fill_rounded_rect_alpha(a_pill, 4, Color::rgb(10, 14, 24), 210);
            surf.draw_rounded_outline(a_pill, 4, pal.emerald);
            fonts::draw_text(&mut surf, font, Weight::Bold, 10, a_pill.left + 8, a_pill.top + 1, "AFTER", pal.emerald, a_pill);
        } else {
            blit_image(&mut surf, &state.developed, img_rect, l.viewport);
        }
        surf.draw_rect_outline(img_rect, Color::rgb(78, 100, 138), 1);
    }

    // Top-left active photo header inside viewport
    {
        let badge = format!(
            "#{} {}  [{}]  {}  ({})",
            state.active_idx + 1,
            truncate_chars(&active.title, 18),
            active.flag.badge(),
            stars_ascii(active.rating),
            truncate_chars(&active.preset_label, 14),
        );
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Bold,
            11,
            l.viewport.left + 10,
            l.viewport.top + 6,
            &badge,
            pal.text,
            l.viewport,
        );
    }

    // Bottom-left Live RGB Histogram overlay
    draw_histogram_overlay(&mut surf, font, state, l.hist_pill);

    // Bottom-right quick EV/WB pill
    {
        let readout = format!(
            "EV {} | {}K | L:{}",
            fmt_ev_hundredths(active.settings.exposure),
            active.settings.kelvin(),
            state.histogram.mean_luma
        );
        let tw = fonts::text_width(Weight::Bold, 10, &readout);
        let pill = Rect::from_xywh(l.viewport.right - tw - 22, l.viewport.bottom - 26, tw + 14, 20);
        surf.fill_rounded_rect_alpha(pill, 4, Color::rgb(8, 12, 22), 215);
        surf.draw_rounded_outline(pill, 4, Color::rgb(64, 88, 124));
        fonts::draw_text(&mut surf, font, Weight::Bold, 10, pill.left + 7, pill.top + 2, &readout, pal.accent, pill);
    }

    surf.draw_rounded_outline(l.viewport, 6, pal.accent);

    // ------------------------------------------------------------------------
    // Right Develop Inspector Sidebar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.sidebar, 6, pal.panel);
    surf.draw_rounded_outline(l.sidebar, 6, pal.line);

    draw_button(&mut surf, font, l.tab_basic, "Basic", state.inspector_tab == InspectorTab::Basic, hovered == Some(Hit::TabBasic), false, true, &pal);
    draw_button(&mut surf, font, l.tab_curve_hsl, "Curve/HSL", state.inspector_tab == InspectorTab::CurveHsl, hovered == Some(Hit::TabCurveHsl), false, true, &pal);
    draw_button(&mut surf, font, l.tab_files, "Files/XMP", state.inspector_tab == InspectorTab::FilesXmp, hovered == Some(Hit::TabFilesXmp), false, true, &pal);

    match state.inspector_tab {
        InspectorTab::Basic => draw_basic_tab(&mut surf, font, state, l, hovered, &pal),
        InspectorTab::CurveHsl => draw_curve_hsl_tab(&mut surf, font, state, l, hovered, &pal),
        InspectorTab::FilesXmp => draw_files_tab(&mut surf, font, state, l, hovered, &pal),
    }

    // ------------------------------------------------------------------------
    // Bottom Filmstrip (Live Developed Thumbnails)
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.filmstrip, 6, pal.panel);
    surf.draw_rounded_outline(l.filmstrip, 6, pal.line);

    let flen = state.filtered_indices().len();
    draw_button(&mut surf, font, l.btn_film_prev, "<", false, hovered == Some(Hit::FilmPrev), false, flen > 1, &pal);
    draw_button(&mut surf, font, l.btn_film_next, ">", false, hovered == Some(Hit::FilmNext), false, flen > 1, &pal);

    for slot in 0..FILMSTRIP_VISIBLE {
        let card = l.film_slots[slot];
        let Some(pidx) = state.filmstrip_photo_index(slot) else {
            surf.fill_rounded_rect(card, 4, Color::rgb(16, 22, 34));
            surf.draw_rounded_outline(card, 4, Color::rgb(34, 46, 66));
            continue;
        };
        let p = &state.photos[pidx];
        let is_sel = pidx == state.active_idx;
        let is_hov = hovered == Some(Hit::FilmSlot(slot));
        surf.fill_rounded_rect(card, 4, if is_sel { pal.selection } else if is_hov { Color::rgb(34, 48, 72) } else { pal.inset });
        surf.draw_rounded_outline(card, 4, if is_sel { pal.accent } else { Color::rgb(46, 62, 88) });

        let thumb_rect = Rect::from_xywh(card.left + 4, card.top + 4, card.width() - 8, 46);
        blit_image(&mut surf, &p.thumbnail, thumb_rect, thumb_rect);
        surf.draw_rect_outline(thumb_rect, Color::rgb(42, 56, 80), 1);

        // Flag badge in top-right of thumbnail
        if p.flag != Flag::Unflagged {
            let fbg = if p.flag == Flag::Picked { pal.emerald } else { pal.danger };
            let fbadge = Rect::from_xywh(thumb_rect.right - 16, thumb_rect.top + 2, 14, 14);
            surf.fill_rounded_rect(fbadge, 3, fbg);
            fonts::draw_text(&mut surf, font, Weight::Bold, 10, fbadge.left + 4, fbadge.top - 1, p.flag.badge(), Color::rgb(10, 14, 22), fbadge);
        }

        // Short title & stars underneath thumbnail (dynamic width fit for fuller titles)
        let st_s = stars_ascii(p.rating);
        let st_w = fonts::text_width(Weight::Bold, 10, &st_s);
        let st_x = card.right - st_w - 4;
        let title_weight = if is_sel { Weight::Bold } else { Weight::Regular };
        let title_clip = Rect::new(card.left + 4, card.top + 50, (st_x - 3).max(card.left + 20), card.bottom);
        let title_s = truncate_to_width(&p.title, title_weight, 10, title_clip.width());
        fonts::draw_text(&mut surf, font, title_weight, 10, card.left + 4, card.top + 52, &title_s, pal.text, title_clip);
        fonts::draw_text(&mut surf, font, Weight::Bold, 10, st_x, card.top + 52, &st_s, pal.amber, card);

        // Color label strip at bottom of card
        if let Some((r, g, b)) = p.color_label.rgb() {
            surf.fill_rect(Rect::new(card.left + 4, card.bottom - 4, card.right - 4, card.bottom - 1), Color::rgb(r, g, b));
        }
    }

    // ------------------------------------------------------------------------
    // Bottom Status Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
    surf.draw_rounded_outline(l.status_bar, 5, pal.line);
    let hints = "0-5:Rate  P/X/U:Flag  \\:Split  ^Z/^Y  ^C/^V:Set  ^S:XMP";
    let hw = fonts::text_width(Weight::Regular, 10, hints);
    let left_clip = Rect::new(
        l.status_bar.left + 8,
        l.status_bar.top,
        (l.status_bar.right - hw - 14).max(l.status_bar.left + 40),
        l.status_bar.bottom,
    );
    let st_line = format!("{}  (Undo:{})", state.status, active.undo_stack.len());
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.left + 8, l.status_bar.top + 4, &st_line, pal.text, left_clip);
    fonts::draw_text(&mut surf, font, Weight::Regular, 10, l.status_bar.right - hw - 8, l.status_bar.top + 4, hints, pal.muted, l.status_bar);

    drop(surf);
    let _ = client.commit_full(win);
}

fn draw_basic_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    let settings = &state.active().settings;
    for &(slider, row, bar, minus, plus) in &l.basic_rows {
        let v = settings.get_basic(slider);
        let (lo, hi) = slider.range();
        let accent = if v != 0 { pal.accent } else { pal.muted };
        surf.fill_rounded_rect(row, 4, pal.inset);
        surf.draw_rounded_outline(row, 4, if v != 0 { Color::rgb(52, 82, 122) } else { Color::rgb(38, 50, 72) });
        fonts::draw_text(surf, font, Weight::Bold, 10, row.left + 5, row.top + 4, slider.short_label(), if v != 0 { pal.text } else { pal.muted }, row);
        draw_slider_gauge(surf, bar, v, lo, hi, accent, pal);
        let vtxt = format_basic_value(slider, v);
        fonts::draw_text(surf, font, Weight::Bold, 10, bar.right + 4, row.top + 4, &vtxt, if v != 0 { pal.accent } else { pal.muted }, row);
        draw_button(surf, font, minus, "-", false, hovered == Some(Hit::BasicDec(slider)), false, v > lo, pal);
        draw_button(surf, font, plus, "+", false, hovered == Some(Hit::BasicInc(slider)), false, v < hi, pal);
    }
}

fn draw_curve_hsl_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    let s = &state.active().settings;
    let g = l.curve_graph;
    surf.fill_rounded_rect(g, 5, pal.inset);
    surf.draw_rounded_outline(g, 5, pal.line);

    // Subtle 4x4 grid inside tone curve graph
    let pad = 6;
    let gw = g.width() - pad * 2;
    let gh = g.height() - pad * 2;
    let gx0 = g.left + pad;
    let gy0 = g.top + pad;
    for q in 1..4 {
        let vx = gx0 + (gw * q) / 4;
        let hy = gy0 + (gh * q) / 4;
        surf.fill_rect(Rect::new(vx, gy0, vx + 1, gy0 + gh), Color::rgb(30, 42, 62));
        surf.fill_rect(Rect::new(gx0, hy, gx0 + gw, hy + 1), Color::rgb(30, 42, 62));
    }

    // Identity diagonal & actual 256-point LUT curve
    let lut = build_tone_curve_lut(s);
    for px in 0..gw {
        let idx = ((px * 255) / (gw - 1).max(1)).clamp(0, 255) as usize;
        let diag_y = gy0 + gh - 1 - ((idx as i32 * (gh - 1)) / 255);
        surf.put_rgb(gx0 + px, diag_y, Color::rgb(64, 80, 108));
        let cy = gy0 + gh - 1 - ((lut[idx] as i32 * (gh - 1)) / 255);
        surf.put_rgb(gx0 + px, cy, pal.accent);
        if cy + 1 < gy0 + gh {
            surf.put_rgb(gx0 + px, cy + 1, Color::rgb(34, 148, 212));
        }
    }
    // 3 anchor control point dots at x = 64, 128, 192
    for idx in [64usize, 128, 192] {
        let cx = gx0 + (idx as i32 * (gw - 1)) / 255;
        let cy = gy0 + gh - 1 - ((lut[idx] as i32 * (gh - 1)) / 255);
        surf.fill_circle(cx, cy, 3, pal.amber, g);
    }
    fonts::draw_text(surf, font, Weight::Bold, 10, g.left + 8, g.top + 3, "TONE CURVE", pal.muted, g);

    // 3 Curve sliders
    for &(pt, row, minus, plus) in &l.curve_rows {
        let v = s.get_curve(pt);
        surf.fill_rounded_rect(row, 4, pal.inset);
        surf.draw_rounded_outline(row, 4, Color::rgb(42, 54, 76));
        fonts::draw_text(surf, font, Weight::Bold, 10, row.left + 6, row.top + 4, pt.short_label(), pal.muted, row);
        let bar = Rect::from_xywh(row.left + 48, row.top + 6, 104, 13);
        draw_slider_gauge(surf, bar, v, -50, 50, pal.amber, pal);
        let vt = format!("{:+}", v);
        fonts::draw_text(surf, font, Weight::Bold, 10, bar.right + 6, row.top + 4, &vt, pal.text, row);
        draw_button(surf, font, minus, "-", false, hovered == Some(Hit::CurveDec(pt)), false, v > -50, pal);
        draw_button(surf, font, plus, "+", false, hovered == Some(Hit::CurveInc(pt)), false, v < 50, pal);
    }

    // 6-Channel HSL Mixer
    fonts::draw_text(surf, font, Weight::Bold, 11, 632, 309, "HSL 6-CHANNEL MIXER", pal.accent, l.sidebar);
    for &(band, rect) in &l.hsl_band_btns {
        let active = state.active_hsl_band == band;
        draw_button(surf, font, rect, band.short_label(), active, hovered == Some(Hit::HslBand(band)), false, true, pal);
        let (r, g_c, b) = band.swatch_rgb();
        surf.fill_rect(Rect::new(rect.left + 4, rect.bottom - 3, rect.right - 4, rect.bottom - 1), Color::rgb(r, g_c, b));
    }

    let bi = state.active_hsl_band.index();
    let (hrow, hmin, hpl) = l.hsl_hue_row;
    let hv = s.hsl_hue[bi];
    surf.fill_rounded_rect(hrow, 4, pal.inset);
    surf.draw_rounded_outline(hrow, 4, Color::rgb(42, 54, 76));
    fonts::draw_text(surf, font, Weight::Bold, 10, hrow.left + 6, hrow.top + 4, "Hue", pal.muted, hrow);
    let hbar = Rect::from_xywh(hrow.left + 48, hrow.top + 6, 104, 13);
    draw_slider_gauge(surf, hbar, hv, -60, 60, pal.violet, pal);
    fonts::draw_text(surf, font, Weight::Bold, 10, hbar.right + 6, hrow.top + 4, &format!("{:+}", hv), pal.text, hrow);
    draw_button(surf, font, hmin, "-", false, hovered == Some(Hit::HslHueDec), false, hv > -60, pal);
    draw_button(surf, font, hpl, "+", false, hovered == Some(Hit::HslHueInc), false, hv < 60, pal);

    let (srow, smin, spl) = l.hsl_sat_row;
    let sv = s.hsl_sat[bi];
    surf.fill_rounded_rect(srow, 4, pal.inset);
    surf.draw_rounded_outline(srow, 4, Color::rgb(42, 54, 76));
    fonts::draw_text(surf, font, Weight::Bold, 10, srow.left + 6, srow.top + 4, "Sat", pal.muted, srow);
    let sbar = Rect::from_xywh(srow.left + 48, srow.top + 6, 104, 13);
    draw_slider_gauge(surf, sbar, sv, -100, 100, pal.emerald, pal);
    fonts::draw_text(surf, font, Weight::Bold, 10, sbar.right + 6, srow.top + 4, &format!("{:+}", sv), pal.text, srow);
    draw_button(surf, font, smin, "-", false, hovered == Some(Hit::HslSatDec), false, sv > -100, pal);
    draw_button(surf, font, spl, "+", false, hovered == Some(Hit::HslSatInc), false, sv < 100, pal);

    draw_button(
        surf,
        font,
        l.btn_reset_curve_hsl,
        "Reset Curve & HSL",
        false,
        hovered == Some(Hit::ResetCurveHsl),
        false,
        s.has_curve() || s.has_hsl(),
        pal,
    );
}

fn draw_files_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    draw_button(surf, font, l.btn_scan_home, "Scan & Import", false, hovered == Some(Hit::ScanHome), false, true, pal);
    draw_button(surf, font, l.btn_save_all_xmp, "Save All XMP", false, hovered == Some(Hit::SaveAllXmp), false, true, pal);

    surf.fill_rounded_rect(l.file_list_rect, 5, pal.inset);
    surf.draw_rounded_outline(l.file_list_rect, 5, pal.line);

    if state.home_files.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            10,
            l.file_list_rect.left + 8,
            l.file_list_rect.top + 14,
            "No image or .xmp files found",
            pal.muted,
            l.file_list_rect,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            10,
            l.file_list_rect.left + 8,
            l.file_list_rect.top + 34,
            "Click 'Scan & Import' to load /home",
            pal.muted,
            l.file_list_rect,
        );
    } else {
        for slot in 0..FILES_VISIBLE {
            let idx = state.file_scroll + slot;
            let Some(entry) = state.home_files.get(idx) else {
                break;
            };
            let row = l.file_rows[slot];
            let is_hov = hovered == Some(Hit::FileRow(slot));
            surf.fill_rounded_rect(row, 4, if is_hov { pal.selection } else { Color::rgb(18, 24, 38) });
            surf.draw_rounded_outline(row, 4, if is_hov { pal.accent } else { Color::rgb(38, 50, 72) });
            let bcol = match entry.badge {
                "XMP" => pal.accent,
                "PNG" => pal.emerald,
                "JPG" => pal.amber,
                "BMP" => pal.violet,
                _ => pal.muted,
            };
            fonts::draw_text(surf, font, Weight::Bold, 10, row.left + 5, row.top + 5, entry.badge, bcol, row);
            let nm = truncate_chars(&entry.name, 22);
            fonts::draw_text(surf, font, Weight::Regular, 10, row.left + 38, row.top + 5, &nm, pal.text, row);
        }
    }

    // XMP Sidecar summary box
    let xb = l.xmp_preview_rect;
    surf.fill_rounded_rect(xb, 5, pal.inset);
    surf.draw_rounded_outline(xb, 5, pal.line);
    let a = state.active();
    let lines = [
        format!("Sidecar: {}.xmp", truncate_chars(&a.stem, 18)),
        format!("crs:Exposure2012 = {}", fmt_ev_hundredths(a.settings.exposure)),
        format!("crs:Temperature = {}K  Tint = {:+}", a.settings.kelvin(), a.settings.tint),
        format!("crs:Contrast = {:+}  Sat = {:+}", a.settings.contrast, a.settings.saturation),
        format!("xmp:Rating = {}  Flag = {}", a.rating, a.flag.label()),
    ];
    for (i, line) in lines.iter().enumerate() {
        fonts::draw_text(
            surf,
            font,
            if i == 0 { Weight::Bold } else { Weight::Regular },
            10,
            xb.left + 6,
            xb.top + 5 + (i as i32) * 16,
            line,
            if i == 0 { pal.accent } else { pal.muted },
            xb,
        );
    }
}
