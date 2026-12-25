//! Native `uitk` + `gui_core` renderer for ClipTray.
//! Pure integer drawing, theme-aware palette, vector icons, crisp visual hierarchy.

use alloc::format;
use alloc::string::String;
use gui_core::{appearance::Palette, Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{
    coast::Icon,
    desktop_theme,
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    format_bytes, plural_s, wrap_lines, ClipItem, ClipKind, ClipTrayEngine, FilterTab, StatusTone,
    TransformKind,
};
use crate::layout::{self, HitTarget};

#[derive(Default, Clone, Copy)]
pub struct PointerState {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

fn is_light_surface(p: &Palette) -> bool {
    let col = c(p.surface);
    (col.r as u32 + col.g as u32 + col.b as u32) > 384
}

fn teal_accent(light: bool) -> Color {
    if light {
        Color::rgb(13, 148, 136)
    } else {
        Color::rgb(45, 212, 191)
    }
}

fn emerald_ink(light: bool) -> Color {
    if light {
        Color::rgb(15, 118, 110)
    } else {
        Color::rgb(52, 211, 153)
    }
}

fn amber_ink(light: bool) -> Color {
    if light {
        Color::rgb(180, 83, 9)
    } else {
        Color::rgb(251, 191, 36)
    }
}

fn kind_color(kind: ClipKind, light: bool) -> Color {
    match (kind, light) {
        (ClipKind::Code, false) => Color::rgb(56, 189, 248),
        (ClipKind::Code, true) => Color::rgb(2, 132, 199),
        (ClipKind::Url, false) => Color::rgb(167, 139, 250),
        (ClipKind::Url, true) => Color::rgb(109, 40, 217),
        (ClipKind::Command, false) => Color::rgb(52, 211, 153),
        (ClipKind::Command, true) => Color::rgb(5, 150, 105),
        (ClipKind::Text, false) => Color::rgb(251, 191, 36),
        (ClipKind::Text, true) => Color::rgb(180, 83, 9),
    }
}

fn draw_search_glyph(s: &mut SurfaceMut<'_>, cx: i32, cy: i32, ink: Color, clip: Rect) {
    // Clean geometric magnifying glass (ring + handle).
    s.fill_circle(cx, cy, 5, ink, clip);
    s.fill_circle(cx, cy, 3, c(desktop_theme().palette().inset), clip);
    for d in 3..=7 {
        s.put_rgb(cx + d, cy + d, ink);
        s.put_rgb(cx + d + 1, cy + d, ink);
    }
}

fn draw_pin_glyph(s: &mut SurfaceMut<'_>, cx: i32, cy: i32, pinned: bool, ink: Color, bg: Color, clip: Rect) {
    // Geometric pushpin icon: head + collar + needle.
    let head = Rect::from_xywh(cx - 4, cy - 6, 9, 4);
    let body = Rect::from_xywh(cx - 2, cy - 2, 5, 4);
    let collar = Rect::from_xywh(cx - 5, cy + 2, 11, 2);
    let needle = Rect::from_xywh(cx, cy + 4, 1, 5);
    if pinned {
        s.fill_rect(head.intersect(clip), ink);
        s.fill_rect(body.intersect(clip), ink);
        s.fill_rect(collar.intersect(clip), ink);
        s.fill_rect(needle.intersect(clip), ink);
    } else {
        s.draw_rect_outline(head.intersect(clip), ink, 1);
        s.fill_rect(body.intersect(clip), bg);
        s.draw_rect_outline(body.intersect(clip), ink, 1);
        s.fill_rect(collar.intersect(clip), ink);
        s.fill_rect(needle.intersect(clip), ink);
    }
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

fn draw_pill_badge(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    text: &str,
    accent: Color,
    solid_text: Option<Color>,
    clip: Rect,
) -> i32 {
    let tw = fonts::text_width(Weight::Bold, 12, text);
    let w = tw + 12;
    let r = Rect::from_xywh(x, y, w, 18);
    if let Some(fg) = solid_text {
        s.fill_rounded_rect(r, 4, accent);
        fonts::draw_text(s, font, Weight::Bold, 12, r.left + 6, r.top + 1, text, fg, r.intersect(clip));
    } else {
        s.fill_rounded_rect_alpha(r, 4, accent, 38);
        s.draw_rounded_outline(r, 4, accent);
        fonts::draw_text(s, font, Weight::Bold, 12, r.left + 6, r.top + 1, text, accent, r.intersect(clip));
    }
    w
}

#[derive(Clone, Copy)]
enum BtnStyle {
    Default,
    Primary,
    Danger,
    ActiveAccent,
}

fn draw_btn(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    target: HitTarget,
    ptr: PointerState,
    style: BtnStyle,
    p: &Palette,
    light: bool,
) {
    let hover = ptr.hover == Some(target);
    let down = hover && ptr.pressed == Some(target);
    let (bg, border, fg) = match style {
        BtnStyle::Primary => {
            if down {
                (c(p.accent), c(p.text), c(p.on_selection))
            } else {
                (c(p.selection), c(p.accent), c(p.on_selection))
            }
        }
        BtnStyle::Danger => {
            if down {
                (c(p.danger), c(p.danger), c(p.on_selection))
            } else {
                (c(p.raised), c(p.danger), c(p.danger))
            }
        }
        BtnStyle::ActiveAccent => {
            let t = teal_accent(light);
            if down {
                (t, t, c(p.on_selection))
            } else {
                (c(p.raised), t, c(p.text))
            }
        }
        BtnStyle::Default => {
            if down {
                (c(p.selection), c(p.accent), c(p.on_selection))
            } else {
                (c(p.raised), c(if hover { p.accent } else { p.line }), c(p.text))
            }
        }
    };

    s.fill_rounded_rect(rect, 6, bg);
    if !down && matches!(style, BtnStyle::Danger) {
        s.fill_rounded_rect_alpha(rect, 6, c(p.danger), if hover { 46 } else { 24 });
    } else if !down && matches!(style, BtnStyle::ActiveAccent) {
        s.fill_rounded_rect_alpha(rect, 6, teal_accent(light), if hover { 42 } else { 24 });
    } else if hover && !down && matches!(style, BtnStyle::Default) {
        s.fill_rounded_rect_alpha(rect, 6, c(p.accent), 24);
    }
    s.draw_rounded_outline(rect, 6, border);

    let shift = if down { 1 } else { 0 };
    let tw = fonts::text_width(Weight::Regular, 14, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(4);
    let ty = rect.top + (rect.height() - FONT_H) / 2 + shift;
    fonts::draw_text(s, font, Weight::Regular, 14, tx, ty, label, fg, rect);
}

pub fn paint(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    eng: &ClipTrayEngine,
    ptr: PointerState,
) {
    let appearance = desktop_theme();
    let p = appearance.palette();
    let light = is_light_surface(p);

    widgets::draw_window_frame_with_icon(
        s,
        font,
        "ClipTray — Clipboard History Manager",
        active,
        true,
        Icon::Notepad,
    );

    paint_toolbar(s, font, eng, ptr, p, light);
    paint_filter_bar(s, font, eng, ptr, p, light);

    let filtered = eng.filtered_ids();
    paint_list_panel(s, font, eng, &filtered, ptr, p, light);

    if eng.compose.is_some() {
        paint_compose_panel(s, font, eng, ptr, p, light);
    } else {
        paint_inspector_panel(s, font, eng, ptr, p, light);
    }

    paint_status_bar(s, font, eng, p, light);
}

fn paint_toolbar(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &ClipTrayEngine,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    s.fill_rect(layout::TOOLBAR_RECT, c(p.bar));
    s.fill_rect(
        Rect::new(1, layout::TOOLBAR_RECT.bottom - 1, layout::TOOLBAR_RECT.right, layout::TOOLBAR_RECT.bottom),
        c(p.line),
    );

    // Search input box
    let sb = layout::SEARCH_BOX;
    let search_active = eng.search_focused && eng.compose.is_none();
    let search_hot = search_active || ptr.hover == Some(HitTarget::SearchBox);
    s.fill_rounded_rect(sb, 6, c(p.inset));
    s.draw_rounded_outline(sb, 6, c(if search_hot { p.accent } else { p.line }));
    if search_active {
        let inner_ring = Rect::new(sb.left + 1, sb.top + 1, sb.right - 1, sb.bottom - 1);
        s.draw_rounded_outline(inner_ring, 5, c(p.accent));
    }
    draw_search_glyph(s, sb.left + 15, (sb.top + sb.bottom) / 2 - 1, c(p.muted), sb);

    let text_right = if eng.query.is_empty() { sb.right - 10 } else { layout::SEARCH_CLEAR_BTN.left - 4 };
    let text_clip = Rect::new(sb.left + 30, sb.top + 2, text_right, sb.bottom - 2);
    let ty = sb.top + (sb.height() - FONT_H) / 2;
    if eng.query.is_empty() {
        let placeholder_x = if search_active { text_clip.left + 6 } else { text_clip.left };
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            14,
            placeholder_x,
            ty,
            "Search clipboard history... (type or Ctrl+F)",
            c(p.muted),
            text_clip,
        );
    } else {
        let end_x = fonts::draw_text(
            s,
            font,
            Weight::Regular,
            14,
            text_clip.left,
            ty,
            &eng.query,
            c(p.text),
            text_clip,
        );
        if search_active && end_x + 2 < text_clip.right {
            s.fill_rect(Rect::from_xywh(end_x + 1, sb.top + 7, 2, sb.height() - 14), c(p.accent));
        }
        // Clear 'x' button
        let cb = layout::SEARCH_CLEAR_BTN;
        let cb_hover = ptr.hover == Some(HitTarget::SearchClear);
        if cb_hover {
            s.fill_rounded_rect(cb, 4, c(p.raised));
        }
        let cx = (cb.left + cb.right) / 2;
        let cy = (cb.top + cb.bottom) / 2;
        let xink = c(if cb_hover { p.text } else { p.muted });
        for d in -3..=3 {
            s.put_rgb(cx + d, cy + d, xink);
            s.put_rgb(cx + d, cy - d, xink);
        }
    }
    if eng.query.is_empty() && search_active {
        s.fill_rect(Rect::from_xywh(text_clip.left, sb.top + 7, 2, sb.height() - 14), c(p.accent));
    }

    // Live polling pill button (explicit dot + label placement)
    let pb = layout::BTN_POLL;
    let poll_hover = ptr.hover == Some(HitTarget::TogglePoll);
    let poll_down = poll_hover && ptr.pressed == Some(HitTarget::TogglePoll);
    let poll_bg = if poll_down {
        c(p.selection)
    } else {
        c(p.raised)
    };
    let poll_border = if eng.poll_enabled {
        teal_accent(light)
    } else if poll_hover {
        c(p.accent)
    } else {
        c(p.line)
    };
    s.fill_rounded_rect(pb, 6, poll_bg);
    if !poll_down && eng.poll_enabled {
        s.fill_rounded_rect_alpha(pb, 6, teal_accent(light), if poll_hover { 42 } else { 22 });
    }
    s.draw_rounded_outline(pb, 6, poll_border);
    let dot_color = if eng.poll_enabled { emerald_ink(light) } else { amber_ink(light) };
    let shift = if poll_down { 1 } else { 0 };
    s.fill_circle(pb.left + 15, (pb.top + pb.bottom) / 2 + shift, 4, dot_color, pb);
    let poll_txt = if eng.poll_enabled { "Live Poll" } else { "Paused" };
    let poll_fg = if poll_down { c(p.on_selection) } else { c(p.text) };
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        14,
        pb.left + 26,
        pb.top + (pb.height() - FONT_H) / 2 + shift,
        poll_txt,
        poll_fg,
        pb,
    );

    draw_btn(
        s,
        font,
        layout::BTN_CAPTURE,
        "Capture",
        HitTarget::CaptureNow,
        ptr,
        BtnStyle::Default,
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_NEW,
        if eng.compose.is_some() { "Inspector" } else { "+ New Clip" },
        HitTarget::NewClip,
        ptr,
        if eng.compose.is_some() { BtnStyle::ActiveAccent } else { BtnStyle::Default },
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_CLEAR,
        if eng.confirm_clear { "Confirm?" } else { "Clear" },
        HitTarget::ClearHistory,
        ptr,
        if eng.confirm_clear { BtnStyle::Danger } else { BtnStyle::Default },
        p,
        light,
    );
}

fn paint_filter_bar(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &ClipTrayEngine,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    s.fill_rect(layout::FILTER_BAR, c(p.surface));
    s.fill_rect(
        Rect::new(1, layout::FILTER_BAR.bottom - 1, layout::FILTER_BAR.right, layout::FILTER_BAR.bottom),
        c(p.line),
    );

    for tab in FilterTab::ALL {
        let r = layout::tab_rect(tab);
        let active = eng.filter == tab;
        let hover = ptr.hover == Some(HitTarget::FilterTab(tab));
        let down = hover && ptr.pressed == Some(HitTarget::FilterTab(tab));
        let (bg, border, fg) = if active || down {
            (c(p.selection), c(p.accent), c(p.on_selection))
        } else if hover {
            (c(p.raised), c(p.accent), c(p.text))
        } else {
            (c(p.raised), c(p.line), c(p.muted))
        };
        s.fill_rounded_rect(r, 5, bg);
        s.draw_rounded_outline(r, 5, border);

        let count = eng.count_for_tab(tab);
        let label = match tab {
            FilterTab::All | FilterTab::Pinned => format!("{} ({count})", tab.label()),
            _ => String::from(tab.label()),
        };
        let weight = if active { Weight::Bold } else { Weight::Regular };
        let tw = fonts::text_width(weight, 12, &label);
        let tx = r.left + ((r.width() - tw) / 2).max(2);
        let ty = r.top + (r.height() - FONT_H) / 2;
        fonts::draw_text(s, font, weight, 12, tx, ty, &label, fg, r);
    }

    // Match counter right-aligned before Sort button
    let shown = eng.filtered_ids().len();
    let total = eng.items.len();
    let summary = format!("Showing {shown} of {total} clip{}", plural_s(total));
    let sw = fonts::text_width(Weight::Regular, 12, &summary);
    let cr = layout::COUNT_LABEL_RECT;
    let sx = (cr.right - sw).max(cr.left);
    let sy = cr.top + (cr.height() - FONT_H) / 2;
    fonts::draw_text(s, font, Weight::Regular, 12, sx, sy, &summary, c(p.muted), cr);

    // Sort cycle button
    let sr = layout::BTN_SORT;
    let shover = ptr.hover == Some(HitTarget::CycleSort);
    let sdown = shover && ptr.pressed == Some(HitTarget::CycleSort);
    s.fill_rounded_rect(sr, 5, c(if sdown { p.selection } else { p.raised }));
    s.draw_rounded_outline(sr, 5, c(if shover { p.accent } else { p.line }));
    let slabel = eng.sort.label();
    let slw = fonts::text_width(Weight::Regular, 12, slabel);
    let slx = sr.left + ((sr.width() - slw) / 2).max(4);
    let sly = sr.top + (sr.height() - FONT_H) / 2;
    let sfg = c(if sdown { p.on_selection } else { p.text });
    fonts::draw_text(s, font, Weight::Regular, 12, slx, sly, slabel, sfg, sr);
    let _ = light;
}

fn paint_list_panel(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &ClipTrayEngine,
    filtered: &[u64],
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    let panel = layout::LIST_PANEL;
    let list_focused = !eng.search_focused && eng.compose.is_none();
    s.fill_rounded_rect(panel, 6, c(p.inset));
    s.draw_rounded_outline(panel, 6, c(if list_focused { p.accent } else { p.line }));

    if filtered.is_empty() {
        let msg = if !eng.query.is_empty() {
            "No clips match your search"
        } else if eng.filter == FilterTab::Pinned {
            "No pinned clips yet — click a pin icon"
        } else {
            "Clipboard history is empty"
        };
        let mw = fonts::text_width(Weight::Regular, 14, msg);
        let mx = panel.left + ((panel.width() - mw) / 2).max(12);
        let my = (panel.top + panel.bottom) / 2 - 16;
        fonts::draw_text(s, font, Weight::Regular, 14, mx, my, msg, c(p.muted), panel);
        let sub = "Copy text anywhere or click '+ New Clip'";
        let sw = fonts::text_width(Weight::Regular, 12, sub);
        let sx = panel.left + ((panel.width() - sw) / 2).max(12);
        fonts::draw_text(s, font, Weight::Regular, 12, sx, my + 24, sub, c(p.muted), panel);
        return;
    }

    let start = eng.list_scroll.min(filtered.len().saturating_sub(1));
    let end = (start + layout::VISIBLE_ROWS).min(filtered.len());
    for (slot, &id) in filtered[start..end].iter().enumerate() {
        let Some(item) = eng.get(id) else { continue };
        paint_clip_row(s, font, slot, start + slot + 1, item, eng, ptr, p, light);
    }

    // Scrollbar track & thumb
    let sb = layout::LIST_SCROLLBAR;
    if filtered.len() > layout::VISIBLE_ROWS {
        s.fill_rounded_rect(sb, 3, c(p.surface));
        let track_h = sb.height().max(1);
        let thumb_h = ((layout::VISIBLE_ROWS as i32 * track_h) / filtered.len() as i32).max(26);
        let max_scroll = filtered.len().saturating_sub(layout::VISIBLE_ROWS).max(1);
        let thumb_y = sb.top + ((eng.list_scroll as i32 * (track_h - thumb_h)) / max_scroll as i32);
        let thumb = Rect::from_xywh(sb.left + 1, thumb_y, sb.width() - 2, thumb_h);
        let thumb_col = if ptr.hover == Some(HitTarget::ListScrollbar) { c(p.accent) } else { c(p.line) };
        s.fill_rounded_rect(thumb, 3, thumb_col);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_clip_row(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    slot: usize,
    display_idx: usize,
    item: &ClipItem,
    eng: &ClipTrayEngine,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    let r = layout::row_rect(slot);
    let selected = eng.selected_id == Some(item.id);
    let hover = ptr.hover == Some(HitTarget::Row(slot)) || ptr.hover == Some(HitTarget::RowPin(slot));
    let is_active_clip = eng.active_clip_hash == Some(item.hash);

    let (row_bg, row_border, title_fg, meta_fg) = if selected {
        (c(p.selection), c(p.accent), c(p.on_selection), c(p.on_selection))
    } else if hover {
        (c(p.raised), c(p.accent), c(p.text), c(p.muted))
    } else {
        (c(p.surface), c(p.line), c(p.text), c(p.muted))
    };

    s.fill_rounded_rect(r, 5, row_bg);
    s.draw_rounded_outline(r, 5, row_border);

    // Left vertical indicator stripe for pinned or selected items
    if selected {
        s.fill_rounded_rect(Rect::from_xywh(r.left + 3, r.top + 6, 3, r.height() - 12), 1, c(p.on_selection));
    } else if item.pinned {
        s.fill_rounded_rect(Rect::from_xywh(r.left + 3, r.top + 6, 3, r.height() - 12), 1, amber_ink(light));
    }

    // Index hotkey tag (#1..#N)
    let idx_label = format!("{display_idx}");
    let idx_rect = Rect::from_xywh(r.left + 10, r.top + 6, 22, 18);
    s.fill_rounded_rect(
        idx_rect,
        3,
        if selected { c(p.on_selection) } else { c(p.inset) },
    );
    let idx_fg = if selected { c(p.selection) } else { c(p.muted) };
    let iw = fonts::text_width(Weight::Bold, 12, &idx_label);
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        12,
        idx_rect.left + (idx_rect.width() - iw) / 2,
        idx_rect.top + 1,
        &idx_label,
        idx_fg,
        idx_rect,
    );

    // First-line preview text (pixel-width fitted with ellipsis)
    let pin_btn = layout::row_pin_rect(slot);
    let title_clip = Rect::new(idx_rect.right + 8, r.top + 4, pin_btn.left - 6, r.top + 25);
    let raw_preview = item.one_line_preview(128);
    let preview = fit_text(Weight::Bold, 14, &raw_preview, title_clip.width());
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        14,
        title_clip.left,
        r.top + 6,
        &preview,
        title_fg,
        title_clip,
    );

    // Second row: category badge + metadata + ACTIVE pill
    let mut mx = r.left + 10;
    let my = r.top + 28;
    let meta_clip = Rect::new(r.left + 10, my - 1, pin_btn.left - 6, r.bottom - 2);
    let kcol = kind_color(item.kind, light);
    let badge_w = if selected {
        draw_pill_badge(s, font, mx, my, item.kind.badge(), c(p.on_selection), Some(c(p.selection)), meta_clip)
    } else {
        draw_pill_badge(s, font, mx, my, item.kind.badge(), kcol, None, meta_clip)
    };
    mx += badge_w + 8;

    let lines = item.line_count();
    let meta_str = if item.use_count > 1 {
        format!(
            "{} · {}L · {}x",
            format_bytes(item.byte_len()),
            lines,
            item.use_count
        )
    } else {
        format!("{} · {}L", format_bytes(item.byte_len()), lines)
    };
    mx = fonts::draw_text(s, font, Weight::Regular, 12, mx, my + 1, &meta_str, meta_fg, meta_clip) + 8;

    if is_active_clip && mx + 52 < meta_clip.right {
        let act_col = if selected { c(p.on_selection) } else { emerald_ink(light) };
        let act_fg = if selected { c(p.selection) } else { c(p.inset) };
        draw_pill_badge(s, font, mx, my, "ACTIVE", act_col, Some(act_fg), meta_clip);
    }

    // Quick-pin button inside right edge of row
    let pin_hover = ptr.hover == Some(HitTarget::RowPin(slot));
    let pin_bg = if pin_hover {
        if selected { c(p.on_selection) } else { c(p.inset) }
    } else {
        row_bg
    };
    if pin_hover {
        s.fill_rounded_rect(pin_btn, 4, pin_bg);
    }
    let pin_ink = if item.pinned {
        if selected && !pin_hover { c(p.on_selection) } else { amber_ink(light) }
    } else if selected {
        if pin_hover { c(p.selection) } else { c(p.on_selection) }
    } else {
        c(if pin_hover { p.text } else { p.muted })
    };
    draw_pin_glyph(
        s,
        (pin_btn.left + pin_btn.right) / 2,
        (pin_btn.top + pin_btn.bottom) / 2,
        item.pinned,
        pin_ink,
        pin_bg,
        pin_btn,
    );
}

fn paint_inspector_panel(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &ClipTrayEngine,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    let panel = layout::DETAIL_PANEL;
    s.fill_rounded_rect(panel, 6, c(p.raised));
    s.draw_rounded_outline(panel, 6, c(p.line));

    let Some(item) = eng.selected_item() else {
        let msg = "Select a clip to inspect & copy";
        let mw = fonts::text_width(Weight::Regular, 14, msg);
        let mx = panel.left + ((panel.width() - mw) / 2).max(10);
        let my = (panel.top + panel.bottom) / 2 - 8;
        fonts::draw_text(s, font, Weight::Regular, 14, mx, my, msg, c(p.muted), panel);
        return;
    };

    // Header badge strip
    let hr = layout::INSPECTOR_BADGES;
    let id_tag = format!("#{}", item.id);
    let idw = fonts::text_width(Weight::Bold, 12, &id_tag);
    let badge_clip = Rect::new(hr.left, hr.top, (hr.right - idw - 6).max(hr.left), hr.bottom);
    let mut bx = hr.left;
    let kcol = kind_color(item.kind, light);
    bx += draw_pill_badge(s, font, bx, hr.top + 2, item.kind.label(), kcol, None, badge_clip) + 6;
    if item.pinned {
        bx += draw_pill_badge(s, font, bx, hr.top + 2, "PINNED", amber_ink(light), None, badge_clip) + 6;
    }
    if eng.active_clip_hash == Some(item.hash) {
        draw_pill_badge(s, font, bx, hr.top + 2, "IN CLIPBOARD", emerald_ink(light), None, badge_clip);
    }
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        12,
        hr.right - idw,
        hr.top + 3,
        &id_tag,
        c(p.muted),
        hr,
    );

    // Metadata stats strip
    let mr = layout::INSPECTOR_META;
    let lines = item.line_count();
    let words = item.word_count();
    let chars = item.char_count();
    let stats = format!(
        "{lines} line{} · {words} word{} · {chars} char{} · {} · Used {}x",
        plural_s(lines),
        plural_s(words),
        plural_s(chars),
        format_bytes(item.byte_len()),
        item.use_count,
    );
    fonts::draw_text(s, font, Weight::Regular, 12, mr.left, mr.top + 1, &stats, c(p.muted), mr);

    // Multi-line preview box with line numbers (keep rounded corners crisp)
    let pv = layout::PREVIEW_BOX;
    s.fill_rounded_rect(pv, 5, c(p.inset));

    let gutter_r = Rect::new(pv.left + 2, pv.top + 4, pv.left + 30, pv.bottom - 4);
    s.fill_rect(gutter_r, c(p.bar));
    s.fill_rect(Rect::new(gutter_r.right, pv.top + 1, gutter_r.right + 1, pv.bottom - 1), c(p.line));
    s.draw_rounded_outline(pv, 5, c(p.line));

    let wrapped = wrap_lines(&item.text, layout::PREVIEW_MAX_COLS);
    let scrollable = wrapped.len() > layout::PREVIEW_VISIBLE_LINES;
    let max_scroll = wrapped.len().saturating_sub(layout::PREVIEW_VISIBLE_LINES);
    let scroll = eng.preview_scroll.min(max_scroll);

    let text_right = if scrollable { layout::PREVIEW_UP_BTN.left - 4 } else { pv.right - 8 };
    let text_clip = Rect::new(gutter_r.right + 7, pv.top + 6, text_right, pv.bottom - 6);
    for (row_i, (line_no, line_txt)) in wrapped
        .iter()
        .skip(scroll)
        .take(layout::PREVIEW_VISIBLE_LINES)
        .enumerate()
    {
        let y = pv.top + 8 + (row_i as i32) * 18;
        if let Some(n) = line_no {
            let nstr = format!("{n}");
            let nw = fonts::text_width(Weight::Regular, 12, &nstr);
            fonts::draw_text(
                s,
                font,
                Weight::Regular,
                12,
                gutter_r.right - nw - 4,
                y,
                &nstr,
                c(p.muted),
                gutter_r,
            );
        }
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            14,
            text_clip.left,
            y,
            line_txt,
            c(p.text),
            text_clip,
        );
    }

    if scrollable {
        for (btn, target, sym) in [
            (layout::PREVIEW_UP_BTN, HitTarget::PreviewUp, "^"),
            (layout::PREVIEW_DN_BTN, HitTarget::PreviewDown, "v"),
        ] {
            let hov = ptr.hover == Some(target);
            s.fill_rounded_rect(btn, 3, c(if hov { p.selection } else { p.raised }));
            s.draw_rounded_outline(btn, 3, c(if hov { p.accent } else { p.line }));
            let sw = fonts::text_width(Weight::Bold, 12, sym);
            fonts::draw_text(
                s,
                font,
                Weight::Bold,
                12,
                btn.left + (btn.width() - sw) / 2,
                btn.top + 1,
                sym,
                c(if hov { p.on_selection } else { p.text }),
                btn,
            );
        }
    }

    // Transform & Edit row
    for kind in [
        TransformKind::Trim,
        TransformKind::Upper,
        TransformKind::Lower,
        TransformKind::SingleLine,
    ] {
        draw_btn(
            s,
            font,
            layout::transform_rect(kind),
            kind.label(),
            HitTarget::Transform(kind),
            ptr,
            BtnStyle::Default,
            p,
            light,
        );
    }
    draw_btn(
        s,
        font,
        layout::BTN_EDIT,
        "Edit",
        HitTarget::EditSelected,
        ptr,
        BtnStyle::Default,
        p,
        light,
    );

    // Primary Action Row
    draw_btn(
        s,
        font,
        layout::BTN_COPY,
        "Copy to Clipboard",
        HitTarget::CopySelected,
        ptr,
        BtnStyle::Primary,
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_PIN,
        if item.pinned { "Unpin" } else { "Pin" },
        HitTarget::PinSelected,
        ptr,
        if item.pinned { BtnStyle::ActiveAccent } else { BtnStyle::Default },
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_DELETE,
        "Delete",
        HitTarget::DeleteSelected,
        ptr,
        BtnStyle::Danger,
        p,
        light,
    );

    // Keyboard shortcut footer
    let sh = layout::SHORTCUT_STRIP;
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        sh.left,
        sh.top + 3,
        "Enter: Copy · Ctrl+P: Pin · Ctrl+N: New · Tab: Filter",
        c(p.muted),
        sh,
    );
}

fn paint_compose_panel(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &ClipTrayEngine,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    let panel = layout::DETAIL_PANEL;
    s.fill_rounded_rect(panel, 6, c(p.raised));
    s.draw_rounded_outline(panel, 6, teal_accent(light));

    let Some(comp) = eng.compose.as_ref() else { return };

    let title = match comp.editing_id {
        Some(id) => format!("Edit Clip #{id}"),
        None => String::from("New Clipboard Snippet"),
    };
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        16,
        layout::INSPECTOR_BADGES.left,
        layout::INSPECTOR_BADGES.top + 2,
        &title,
        c(p.text),
        layout::INSPECTOR_BADGES,
    );
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        layout::INSPECTOR_META.left,
        layout::INSPECTOR_META.top + 1,
        "Type snippet text · Enter adds newline · Ctrl+S saves",
        c(p.muted),
        layout::INSPECTOR_META,
    );

    // Text editor box
    let eb = layout::COMPOSE_BOX;
    s.fill_rounded_rect(eb, 5, c(p.inset));
    s.draw_rounded_outline(eb, 5, c(p.accent));
    let eb_inner = Rect::new(eb.left + 1, eb.top + 1, eb.right - 1, eb.bottom - 1);
    s.draw_rounded_outline(eb_inner, 4, c(p.accent));
    let inner = Rect::new(eb.left + 10, eb.top + 8, eb.right - 10, eb.bottom - 8);
    if comp.buffer.is_empty() {
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            14,
            inner.left + 6,
            inner.top,
            "Type or paste snippet text here...",
            c(p.muted),
            inner,
        );
        s.fill_rect(Rect::from_xywh(inner.left, inner.top, 2, 16), c(p.accent));
    } else {
        let wrapped = wrap_lines(&comp.buffer, 38);
        let skip = wrapped.len().saturating_sub(11);
        let visible = &wrapped[skip..];
        let mut last_x = inner.left;
        let mut last_y = inner.top;
        for (i, (_, line)) in visible.iter().enumerate() {
            let y = inner.top + (i as i32) * 18;
            last_x = fonts::draw_text(s, font, Weight::Regular, 14, inner.left, y, line, c(p.text), inner);
            last_y = y;
        }
        if last_x + 2 < inner.right {
            s.fill_rect(Rect::from_xywh(last_x + 1, last_y, 2, 16), c(p.accent));
        }
    }

    // Pin checkbox
    let ck = layout::COMPOSE_PIN_CHECK;
    if ptr.hover == Some(HitTarget::ComposePinToggle) {
        s.fill_rounded_rect_alpha(ck, 4, c(p.accent), 22);
    }
    let box_r = Rect::from_xywh(ck.left + 2, ck.top + 4, 18, 18);
    s.fill_rounded_rect(box_r, 4, if comp.pin_on_save { amber_ink(light) } else { c(p.inset) });
    s.draw_rounded_outline(box_r, 4, if comp.pin_on_save { amber_ink(light) } else { c(p.line) });
    if comp.pin_on_save {
        let check_ink = c(p.inset);
        for d in 0..4 {
            s.put_rgb(box_r.left + 4 + d, box_r.top + 9 + d, check_ink);
            s.put_rgb(box_r.left + 4 + d, box_r.top + 10 + d, check_ink);
        }
        for d in 0..7 {
            s.put_rgb(box_r.left + 7 + d, box_r.top + 12 - d, check_ink);
            s.put_rgb(box_r.left + 7 + d, box_r.top + 13 - d, check_ink);
        }
    }
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        14,
        box_r.right + 8,
        ck.top + 5,
        "Pin favorite snippet",
        c(p.text),
        ck,
    );

    draw_btn(
        s,
        font,
        layout::BTN_COMPOSE_SAVE_COPY,
        "Save & Copy",
        HitTarget::ComposeSaveCopy,
        ptr,
        BtnStyle::Primary,
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_COMPOSE_SAVE,
        "Save",
        HitTarget::ComposeSave,
        ptr,
        BtnStyle::Default,
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_COMPOSE_CANCEL,
        "Cancel",
        HitTarget::ComposeCancel,
        ptr,
        BtnStyle::Default,
        p,
        light,
    );

    let sh = layout::SHORTCUT_STRIP;
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        sh.left,
        sh.top + 3,
        "Ctrl+S: Save & Copy · Ctrl+P: Pin · Esc: Cancel",
        c(p.muted),
        sh,
    );
}

fn paint_status_bar(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &ClipTrayEngine,
    p: &Palette,
    light: bool,
) {
    let bar = layout::STATUS_BAR;
    s.fill_rect(bar, c(p.bar));
    s.fill_rect(Rect::new(bar.left, bar.top, bar.right, bar.top + 1), c(p.line));

    let dot = match eng.status_tone {
        StatusTone::Success => emerald_ink(light),
        StatusTone::Warning => amber_ink(light),
        StatusTone::Neutral => teal_accent(light),
    };
    let cy = (bar.top + bar.bottom) / 2;
    s.fill_circle(bar.left + 16, cy, 4, dot, bar);

    let left_clip = Rect::new(
        layout::STATUS_LEFT_RECT.left + 27,
        bar.top + 2,
        layout::STATUS_LEFT_RECT.right - 2,
        bar.bottom - 2,
    );
    let ty = bar.top + (bar.height() - FONT_H) / 2;
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        left_clip.left,
        ty,
        &eng.status_msg,
        c(p.text),
        left_clip,
    );

    let save_tag = if eng.saved_ok { "Saved" } else { "Memory" };
    let total = eng.items.len();
    let right_txt = format!(
        "{total} clip{} ({} pinned) · Seq #{} · {save_tag}",
        plural_s(total),
        eng.pinned_count(),
        eng.clipboard_seq
    );
    let rw = fonts::text_width(Weight::Regular, 12, &right_txt);
    let right_clip = Rect::new(
        layout::STATUS_RIGHT_RECT.left + 4,
        bar.top + 2,
        layout::STATUS_RIGHT_RECT.right - 12,
        bar.bottom - 2,
    );
    let rx = (right_clip.right - rw).max(right_clip.left);
    fonts::draw_text(s, font, Weight::Regular, 12, rx, ty, &right_txt, c(p.muted), right_clip);
}
