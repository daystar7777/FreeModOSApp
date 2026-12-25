//! Zero-float dark-glass `uitk` renderer for PicView Image Viewer.
//!
//! Draws the top toolbar, checkerboard image canvas with nearest/bilinear + alpha
//! blitting, translucent Info/Histogram HUD overlay, bottom filmstrip bar, and status bar.

#![cfg(target_os = "none")]

use alloc::format;
use alloc::string::String;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{fonts, fonts::Weight, theme, widgets, GuiClient, ShmWindow};

use crate::decode::{sample_bilinear_fp8, Image, ImageFormat, ScaleFilter};
use crate::engine::{format_bytes, AppState, FocusArea, Hit, Layout, ZoomMode, FILMSTRIP_VISIBLE};

struct Palette {
    panel: Color,
    raised: Color,
    inset: Color,
    line: Color,
    text: Color,
    muted: Color,
    accent: Color,
    rose: Color,
    rose_bg: Color,
    selection: Color,
    emerald: Color,
    amber: Color,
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
        rose: Color::rgb(244, 114, 182),
        rose_bg: Color::rgb(142, 24, 78),
        selection: theme::SELECTION_BG,
        emerald: theme::SUCCESS,
        amber: theme::AMBER,
        violet: theme::VIOLET,
    }
}

fn format_badge_color(fmt: ImageFormat, pal: &Palette) -> Color {
    match fmt {
        ImageFormat::Png => pal.emerald,
        ImageFormat::Bmp => pal.amber,
        ImageFormat::Ppm => pal.violet,
        ImageFormat::Tga => pal.accent,
        ImageFormat::Generated => pal.rose,
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars || max_chars < 3 {
        return String::from(s);
    }
    let mut out = String::new();
    for ch in s.chars().take(max_chars - 2) {
        out.push(ch);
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
        (pal.inset, Color::rgb(42, 54, 72), Color::rgb(96, 112, 134))
    } else if primary {
        (
            if hovered { Color::rgb(176, 30, 96) } else { pal.rose_bg },
            pal.rose,
            Color::rgb(255, 245, 250),
        )
    } else if active {
        (pal.selection, pal.accent, pal.text)
    } else if hovered {
        (Color::rgb(46, 63, 88), pal.accent, pal.text)
    } else {
        (pal.raised, pal.line, pal.text)
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    let tw = fonts::text_width(Weight::Bold, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 12, tx, ty, label, fg, rect);
}

fn draw_checkbox(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    checked: bool,
    hovered: bool,
    pal: &Palette,
) {
    let bg = if checked {
        Color::rgb(34, 54, 84)
    } else if hovered {
        Color::rgb(42, 58, 82)
    } else {
        pal.inset
    };
    let border = if checked || hovered { pal.accent } else { pal.line };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);

    let box_r = Rect::from_xywh(rect.left + 7, rect.top + (rect.height() - 14) / 2, 14, 14);
    surf.fill_rounded_rect(box_r, 3, if checked { pal.rose_bg } else { Color::rgb(16, 22, 36) });
    surf.draw_rounded_outline(box_r, 3, if checked { pal.rose } else { pal.line });
    if checked {
        // Crisp integer checkmark inside 14x14 box
        let cx = box_r.left;
        let cy = box_r.top;
        for i in 0..3 {
            surf.put_rgb(cx + 3 + i, cy + 7 + i, Color::rgb(255, 255, 255));
            surf.put_rgb(cx + 3 + i, cy + 8 + i, Color::rgb(255, 255, 255));
        }
        for i in 0..6 {
            surf.put_rgb(cx + 5 + i, cy + 9 - i, Color::rgb(255, 255, 255));
            surf.put_rgb(cx + 5 + i, cy + 10 - i, Color::rgb(255, 255, 255));
        }
    }

    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        if checked { Weight::Bold } else { Weight::Regular },
        12,
        box_r.right + 6,
        ty,
        label,
        if checked { pal.text } else { pal.muted },
        rect,
    );
}

fn draw_checkerboard(surf: &mut SurfaceMut<'_>, rect: Rect) {
    let c0 = Color::rgb(15, 21, 33);
    let c1 = Color::rgb(23, 31, 47);
    let cell = 12;
    let mut y = rect.top;
    let mut row = 0;
    while y < rect.bottom {
        let mut x = rect.left;
        let mut col = 0;
        while x < rect.right {
            let r = Rect::new(x, y, (x + cell).min(rect.right), (y + cell).min(rect.bottom));
            surf.fill_rect(r, if (row + col) & 1 == 0 { c0 } else { c1 });
            x += cell;
            col += 1;
        }
        y += cell;
        row += 1;
    }
}

/// Blit an `Image` into `dst` clipped to `clip` using pure-integer Nearest or Bilinear
/// sampling with straight-alpha compositing over the checkerboard canvas.
fn blit_image_canvas(
    surf: &mut SurfaceMut<'_>,
    img: &Image,
    dst: Rect,
    clip: Rect,
    filter: ScaleFilter,
) {
    let area = dst.intersect(clip).intersect(surf.bounds());
    if area.is_empty()
        || dst.width() <= 0
        || dst.height() <= 0
        || img.width == 0
        || img.height == 0
    {
        return;
    }
    let dw = dst.width() as usize;
    let dh = dst.height() as usize;
    let sw = img.width as usize;
    let sh = img.height as usize;

    match filter {
        ScaleFilter::Nearest => {
            for y in area.top..area.bottom {
                let sy = (((y - dst.top) as usize) * sh / dh).min(sh - 1);
                let srow = sy * sw;
                for x in area.left..area.right {
                    let sx = (((x - dst.left) as usize) * sw / dw).min(sw - 1);
                    let px = img.pixels[srow + sx];
                    let (r, g, b, a) = Image::unpack_rgba(px);
                    if a == 255 {
                        surf.put_rgb(x, y, Color::rgb(r, g, b));
                    } else if a > 0 {
                        surf.blend_pixel(x, y, Color::rgb(r, g, b), a);
                    }
                }
            }
        }
        ScaleFilter::Bilinear => {
            let max_sx = ((sw.saturating_sub(1)) as u64) << 8;
            let max_sy = ((sh.saturating_sub(1)) as u64) << 8;
            let dw_denom = (dw.saturating_sub(1)).max(1) as u64;
            let dh_denom = (dh.saturating_sub(1)).max(1) as u64;
            for y in area.top..area.bottom {
                let sy_fp = if dh <= 1 {
                    0
                } else {
                    (((y - dst.top) as u64) * max_sy / dh_denom) as u32
                };
                for x in area.left..area.right {
                    let sx_fp = if dw <= 1 {
                        0
                    } else {
                        (((x - dst.left) as u64) * max_sx / dw_denom) as u32
                    };
                    let px = sample_bilinear_fp8(img, sx_fp, sy_fp);
                    let (r, g, b, a) = Image::unpack_rgba(px);
                    if a == 255 {
                        surf.put_rgb(x, y, Color::rgb(r, g, b));
                    } else if a > 0 {
                        surf.blend_pixel(x, y, Color::rgb(r, g, b), a);
                    }
                }
            }
        }
    }
}

fn draw_hud_overlay(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    pal: &Palette,
) {
    let r = l.hud_rect;
    surf.fill_rounded_rect_alpha(r, 7, Color::rgb(11, 16, 28), 218);
    surf.draw_rounded_outline(r, 7, Color::rgb(78, 108, 148));

    let item = state.active_item();
    let fmt = item.map(|i| i.format).unwrap_or(ImageFormat::Generated);
    let fmt_col = format_badge_color(fmt, pal);

    // Header + format badge
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        r.left + 10,
        r.top + 7,
        "INFO & HISTOGRAM",
        pal.accent,
        r,
    );
    let badge_r = Rect::from_xywh(r.right - 42, r.top + 6, 34, 16);
    surf.fill_rounded_rect(badge_r, 4, Color::rgb(24, 34, 52));
    surf.draw_rounded_outline(badge_r, 4, fmt_col);
    let fw = fonts::text_width(Weight::Bold, 12, fmt.label());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        badge_r.left + (badge_r.width() - fw) / 2,
        badge_r.top,
        fmt.label(),
        fmt_col,
        badge_r,
    );

    // Divider
    surf.fill_rect(Rect::new(r.left + 8, r.top + 26, r.right - 8, r.top + 27), Color::rgb(42, 58, 84));

    let zoom_pct = state.effective_zoom_pct(l.canvas);
    let zoom_mode_s = match state.zoom_mode {
        ZoomMode::Fit => "Fit",
        ZoomMode::Manual(_) => "Man",
    };
    let size_str = item
        .map(|i| format_bytes(i.file_bytes))
        .unwrap_or_else(|| String::from("0 B"));
    let name_str = item
        .map(|i| truncate_chars(&i.name, 26))
        .unwrap_or_else(|| String::from("(none)"));

    let lines = [
        name_str,
        format!("Dim: {}x{}  ({})", state.view_image.width, state.view_image.height, size_str),
        format!("Zoom: {}% ({}) | {}", zoom_pct, zoom_mode_s, state.filter.label()),
        format!(
            "Xform: R{}deg | H:{} V:{}",
            state.rotation_deg,
            if state.flip_h { "On" } else { "Off" },
            if state.flip_v { "On" } else { "Off" }
        ),
        format!(
            "Mean R:{} G:{} B:{} Y:{}",
            state.histogram.mean_r,
            state.histogram.mean_g,
            state.histogram.mean_b,
            state.histogram.mean_luma
        ),
    ];

    let mut y = r.top + 32;
    for (i, line) in lines.iter().enumerate() {
        let col = if i == 0 {
            pal.text
        } else if i == 4 {
            pal.rose
        } else {
            pal.muted
        };
        let weight = if i == 0 { Weight::Bold } else { Weight::Regular };
        fonts::draw_text(surf, font, weight, 12, r.left + 10, y, line, col, r);
        y += 18;
    }

    // RGB + Luma Histogram Box
    let bars = l.hud_hist_bars;
    surf.fill_rounded_rect(bars, 4, Color::rgb(8, 12, 22));
    surf.draw_rounded_outline(bars, 4, Color::rgb(40, 56, 80));

    // Subtle quarter-height horizontal guides
    for frac in [1, 2, 3] {
        let gy = bars.top + (bars.height() * frac) / 4;
        surf.fill_rect(Rect::new(bars.left + 1, gy, bars.right - 1, gy + 1), Color::rgb(22, 30, 46));
    }

    let hist = &state.histogram;
    let peak = hist.peak.max(1) as u64;
    let max_h = (bars.height() - 4).max(1) as u64;
    let x_start = bars.left + 3;
    let bot = bars.bottom - 1;

    for i in 0..64 {
        let bx = x_start + (i as i32) * 3;
        let hr = ((hist.r[i] as u64 * max_h) / peak) as i32;
        let hg = ((hist.g[i] as u64 * max_h) / peak) as i32;
        let hb = ((hist.b[i] as u64 * max_h) / peak) as i32;
        let hl = ((hist.luma[i] as u64 * max_h) / peak) as i32;

        if hr > 0 {
            surf.fill_rect_alpha(
                Rect::new(bx, bot - hr, bx + 2, bot),
                Color::rgb(248, 86, 108),
                140,
            );
        }
        if hg > 0 {
            surf.fill_rect_alpha(
                Rect::new(bx, bot - hg, bx + 2, bot),
                Color::rgb(52, 211, 153),
                140,
            );
        }
        if hb > 0 {
            surf.fill_rect_alpha(
                Rect::new(bx, bot - hb, bx + 2, bot),
                Color::rgb(56, 189, 248),
                140,
            );
        }
        if hl > 0 {
            surf.fill_rect(
                Rect::new(bx, bot - hl, bx + 2, (bot - hl + 2).min(bot)),
                Color::rgb(236, 244, 255),
            );
        }
    }
}

fn draw_filmstrip(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    surf.fill_rounded_rect(l.filmstrip, 7, pal.panel);
    surf.draw_rounded_outline(
        l.filmstrip,
        7,
        if state.focus == FocusArea::Filmstrip { pal.accent } else { pal.line },
    );

    draw_button(
        surf,
        font,
        l.strip_prev,
        "<",
        false,
        hovered == Some(Hit::StripPrev),
        false,
        state.strip_scroll > 0,
        pal,
    );
    draw_button(
        surf,
        font,
        l.strip_next,
        ">",
        false,
        hovered == Some(Hit::StripNext),
        false,
        state.strip_scroll + FILMSTRIP_VISIBLE < state.gallery.len(),
        pal,
    );

    for (slot, &card) in l.strip_cards.iter().enumerate() {
        let idx = state.strip_scroll + slot;
        let Some(item) = state.gallery.get(idx) else {
            surf.fill_rounded_rect(card, 6, Color::rgb(16, 22, 34));
            surf.draw_rounded_outline(card, 6, Color::rgb(34, 46, 66));
            continue;
        };

        let selected = idx == state.selected;
        let is_hov = hovered == Some(Hit::GalleryItem(idx));
        let bg = if selected {
            Color::rgb(42, 28, 56)
        } else if is_hov {
            Color::rgb(34, 46, 68)
        } else {
            pal.inset
        };
        let border = if selected {
            pal.rose
        } else if is_hov {
            pal.accent
        } else {
            pal.line
        };
        surf.fill_rounded_rect(card, 6, bg);
        surf.draw_rounded_outline(card, 6, border);

        // Thumbnail frame centered in top 42px of card
        let thumb_box = Rect::from_xywh(card.left + 6, card.top + 4, card.width() - 12, 38);
        surf.fill_rect(thumb_box, Color::rgb(12, 17, 27));
        let tw = item.thumb.width.min(thumb_box.width() as u32) as i32;
        let th = item.thumb.height.min(thumb_box.height() as u32) as i32;
        let tx = thumb_box.left + (thumb_box.width() - tw) / 2;
        let ty = thumb_box.top + (thumb_box.height() - th) / 2;
        blit_image_canvas(
            surf,
            &item.thumb,
            Rect::from_xywh(tx, ty, tw, th),
            thumb_box,
            ScaleFilter::Nearest,
        );

        // Format dot + truncated title at bottom of card
        let badge_col = format_badge_color(item.format, pal);
        surf.fill_circle(card.left + 10, card.bottom - 10, 3, badge_col, card);
        let short_name = truncate_chars(&item.name, 14);
        fonts::draw_text(
            surf,
            font,
            if selected { Weight::Bold } else { Weight::Regular },
            12,
            card.left + 17,
            card.bottom - 18,
            &short_name,
            if selected { pal.text } else { pal.muted },
            card,
        );
    }
}

/// Paint the complete PicView frame and commit to the compositor.
pub fn draw_app(
    client: &mut GuiClient,
    win: &mut ShmWindow,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
) {
    let pal = palette();
    let has_images = !state.gallery.is_empty();
    let zoom_pct = state.effective_zoom_pct(l.canvas);

    let mut surf = client.surface_mut(win);
    widgets::draw_window_frame(&mut surf, font, "PicView Image Viewer", win.active, true);

    // ------------------------------------------------------------------------
    // Top Toolbar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.toolbar, 7, pal.panel);
    surf.draw_rounded_outline(l.toolbar, 7, pal.line);

    draw_button(
        &mut surf,
        font,
        l.btn_prev,
        "Prev",
        false,
        hovered == Some(Hit::Prev),
        false,
        state.gallery.len() > 1,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_next,
        "Next",
        false,
        hovered == Some(Hit::Next),
        false,
        state.gallery.len() > 1,
        &pal,
    );

    // Subtle group separators
    for sx in [118, 332, 558, 630, 728] {
        surf.fill_rect(Rect::new(sx, 43, sx + 1, 65), Color::rgb(46, 62, 88));
    }

    draw_button(
        &mut surf,
        font,
        l.btn_zoom_out,
        "Zoom -",
        false,
        hovered == Some(Hit::ZoomOut),
        false,
        has_images && zoom_pct > 25,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_zoom_fit,
        "Fit",
        state.zoom_mode == ZoomMode::Fit,
        hovered == Some(Hit::ZoomFit),
        false,
        has_images,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_zoom_100,
        "100%",
        state.zoom_mode == ZoomMode::Manual(100),
        hovered == Some(Hit::Zoom100),
        false,
        has_images,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_zoom_in,
        "Zoom +",
        false,
        hovered == Some(Hit::ZoomIn),
        false,
        has_images && zoom_pct < 400,
        &pal,
    );

    draw_button(
        &mut surf,
        font,
        l.btn_rot_ccw,
        "Rot L",
        false,
        hovered == Some(Hit::RotateCcw),
        false,
        has_images,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_rot_cw,
        "Rotate",
        state.rotation_deg != 0,
        hovered == Some(Hit::RotateCw),
        false,
        has_images,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_flip_h,
        "Flip H",
        state.flip_h,
        hovered == Some(Hit::FlipH),
        false,
        has_images,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_flip_v,
        "Flip V",
        state.flip_v,
        hovered == Some(Hit::FlipV),
        false,
        has_images,
        &pal,
    );

    draw_button(
        &mut surf,
        font,
        l.btn_filter,
        state.filter.label(),
        state.filter == ScaleFilter::Bilinear,
        hovered == Some(Hit::FilterMode),
        false,
        has_images,
        &pal,
    );

    draw_checkbox(
        &mut surf,
        font,
        l.chk_hud,
        "Info HUD",
        state.show_hud,
        hovered == Some(Hit::InfoHud),
        &pal,
    );

    draw_button(
        &mut surf,
        font,
        l.btn_scan,
        "Scan /home",
        false,
        hovered == Some(Hit::ScanHome),
        true,
        true,
        &pal,
    );

    // ------------------------------------------------------------------------
    // Main Dark Checkerboard Image Canvas
    // ------------------------------------------------------------------------
    draw_checkerboard(&mut surf, l.canvas);
    if has_images {
        let img_rect = state.image_display_rect(l.canvas);
        blit_image_canvas(&mut surf, &state.view_image, img_rect, l.canvas, state.filter);
        let frame = img_rect.intersect(l.canvas);
        if !frame.is_empty() {
            surf.draw_rect_outline(frame, Color::rgb(72, 92, 126), 1);
        }

        // Subtle floating top-left title pill
        if let Some(item) = state.active_item() {
            let tag = format!(
                "{}/{}  {}  {}x{}",
                state.selected + 1,
                state.gallery.len(),
                truncate_chars(&item.name, 28),
                state.view_image.width,
                state.view_image.height
            );
            let tw = fonts::text_width(Weight::Bold, 12, &tag);
            let pill = Rect::from_xywh(l.canvas.left + 10, l.canvas.top + 10, (tw + 16).min(380), 22);
            surf.fill_rounded_rect_alpha(pill, 5, Color::rgb(11, 16, 28), 205);
            surf.draw_rounded_outline(pill, 5, Color::rgb(68, 96, 134));
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                pill.left + 8,
                pill.top + 3,
                &tag,
                pal.text,
                pill,
            );
        }
    } else {
        let msg = "No images loaded - click Scan /home";
        let tw = fonts::text_width(Weight::Regular, 14, msg);
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Regular,
            14,
            l.canvas.left + (l.canvas.width() - tw) / 2,
            l.canvas.top + l.canvas.height() / 2 - 8,
            msg,
            pal.muted,
            l.canvas,
        );
    }

    if state.show_hud {
        draw_hud_overlay(&mut surf, font, state, l, &pal);
    }

    surf.draw_rounded_outline(
        l.canvas,
        6,
        if state.focus == FocusArea::Canvas { pal.accent } else { pal.line },
    );

    // ------------------------------------------------------------------------
    // Bottom Filmstrip Bar
    // ------------------------------------------------------------------------
    draw_filmstrip(&mut surf, font, state, l, hovered, &pal);

    // ------------------------------------------------------------------------
    // Bottom Status Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
    surf.draw_rounded_outline(l.status_bar, 5, pal.line);
    let hints = "Arrows:Nav  +/-:Zoom  R/H/V:Xform  I:HUD  O:Scan";
    let hw = fonts::text_width(Weight::Regular, 12, hints);
    let left_clip = Rect::new(
        l.status_bar.left + 8,
        l.status_bar.top,
        (l.status_bar.right - hw - 14).max(l.status_bar.left + 40),
        l.status_bar.bottom,
    );
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Regular,
        12,
        l.status_bar.left + 8,
        l.status_bar.top + 3,
        &state.status,
        pal.text,
        left_clip,
    );
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Regular,
        12,
        l.status_bar.right - hw - 8,
        l.status_bar.top + 3,
        hints,
        pal.muted,
        l.status_bar,
    );

    drop(surf);
    let _ = client.commit_full(win);
}
