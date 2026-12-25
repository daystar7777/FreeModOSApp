//! Native `uitk` + `gui_core` dark-glass theme-aware renderer for KeyVault Password Manager.
//! Pure integer geometry & drawing (ZERO floating-point math in paint loops).

use alloc::format;
use alloc::string::String;
use gui_core::{appearance::Palette, Color, Font8x16, Rect, SurfaceMut};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    widgets,
};

use crate::crypto::Strength;
use crate::engine::{
    wrap_lines, ActiveView, Category, EntryCategory, FocusField, StatusTone, VaultEntry, VaultState,
};
use crate::layout::{self, HitTarget, VISIBLE_ROWS, WIN_H, WIN_W};

#[derive(Default, Clone, Copy)]
pub struct PointerState {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

fn is_light_surface(p: &Palette) -> bool {
    let col = c(p.surface);
    (col.r as u32 + col.g as u32 + col.b as u32) > 384
}

fn vault_emerald(light: bool) -> Color {
    if light {
        Color::rgb(22, 138, 72)
    } else {
        Color::rgb(34, 197, 94)
    }
}

fn vault_emerald_deep(light: bool) -> Color {
    if light {
        Color::rgb(20, 108, 58)
    } else {
        Color::rgb(22, 101, 52)
    }
}

fn strength_color(st: Strength, light: bool) -> Color {
    match (st, light) {
        (Strength::Weak, false) => Color::rgb(248, 113, 113),
        (Strength::Weak, true) => Color::rgb(220, 38, 38),
        (Strength::Fair, false) => Color::rgb(251, 191, 36),
        (Strength::Fair, true) => Color::rgb(217, 119, 6),
        (Strength::Strong, false) => Color::rgb(56, 189, 248),
        (Strength::Strong, true) => Color::rgb(2, 132, 199),
        (Strength::VeryStrong, false) => Color::rgb(34, 197, 94),
        (Strength::VeryStrong, true) => Color::rgb(21, 128, 61),
    }
}

fn category_accent(cat: EntryCategory, light: bool) -> Color {
    match (cat, light) {
        (EntryCategory::Logins, false) => Color::rgb(52, 211, 153),
        (EntryCategory::Logins, true) => Color::rgb(5, 150, 105),
        (EntryCategory::Developer, false) => Color::rgb(56, 189, 248),
        (EntryCategory::Developer, true) => Color::rgb(2, 132, 199),
        (EntryCategory::Network, false) => Color::rgb(251, 191, 36),
        (EntryCategory::Network, true) => Color::rgb(180, 83, 9),
        (EntryCategory::Notes, false) => Color::rgb(192, 132, 252),
        (EntryCategory::Notes, true) => Color::rgb(126, 34, 206),
    }
}

fn tone_color(tone: StatusTone, p: &Palette, light: bool) -> Color {
    match tone {
        StatusTone::Neutral => c(p.muted),
        StatusTone::Success => vault_emerald(light),
        StatusTone::Warning => {
            if light {
                Color::rgb(180, 83, 9)
            } else {
                Color::rgb(251, 191, 36)
            }
        }
        StatusTone::Danger => c(p.danger),
    }
}

/// Draw crisp integer-geometry padlock emblem centered at `(cx, cy)`.
fn draw_lock_emblem(
    s: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    scale: i32,
    accent: Color,
    inner_bg: Color,
    clip: Rect,
) {
    let sc = scale.max(1);
    // Shackle ring
    s.fill_circle(cx, cy - 6 * sc, 7 * sc, accent, clip);
    s.fill_circle(cx, cy - 6 * sc, 4 * sc, inner_bg, clip);
    // Shackle legs
    let body_top = cy - 2 * sc;
    let body_w = 18 * sc;
    let body_h = 14 * sc;
    let body = Rect::from_xywh(cx - body_w / 2, body_top, body_w, body_h);
    s.fill_rounded_rect(body.intersect(clip), 3 * sc, accent);
    // Keyhole cutout
    s.fill_circle(cx, body_top + 6 * sc, 2 * sc, inner_bg, clip);
    let slot = Rect::from_xywh(cx - sc, body_top + 6 * sc, 2 * sc, 5 * sc);
    s.fill_rect(slot.intersect(clip), inner_bg);
}

fn draw_search_glyph(s: &mut SurfaceMut<'_>, cx: i32, cy: i32, ink: Color, bg: Color, clip: Rect) {
    s.fill_circle(cx, cy, 5, ink, clip);
    s.fill_circle(cx, cy, 3, bg, clip);
    for d in 3..=6 {
        s.put_rgb(cx + d, cy + d, ink);
        s.put_rgb(cx + d + 1, cy + d, ink);
    }
}

fn draw_masked_dots(
    s: &mut SurfaceMut<'_>,
    rect: Rect,
    char_count: usize,
    ink: Color,
    clip: Rect,
) {
    if char_count == 0 {
        return;
    }
    let cy = (rect.top + rect.bottom) / 2;
    let max_fit = ((rect.width() - 20) / 10).max(1) as usize;
    let dots = char_count.clamp(1, 24).min(max_fit);
    let start_x = rect.left + 12;
    for i in 0..dots {
        let cx = start_x + (i as i32) * 10;
        s.fill_circle(cx, cy, 3, ink, clip);
    }
}

fn fit_text(text: &str, weight: Weight, size: u16, max_w: i32) -> String {
    if max_w <= 12 || fonts::text_width(weight, size, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, size, ell);
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, size, &out) + ell_w > max_w {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

/// Tail-clip text for single-line text inputs so the latest typed chars stay visible.
fn tail_fit_text(text: &str, weight: Weight, size: u16, max_w: i32) -> String {
    if max_w <= 12 || fonts::text_width(weight, size, text) <= max_w {
        return String::from(text);
    }
    let chars: alloc::vec::Vec<char> = text.chars().collect();
    let mut start = chars.len();
    let mut acc = String::new();
    while start > 0 {
        start -= 1;
        let cand: String = chars[start..].iter().collect();
        if fonts::text_width(weight, size, &cand) > max_w {
            break;
        }
        acc = cand;
    }
    acc
}

#[derive(Clone, Copy)]
enum BtnStyle {
    Default,
    Primary,
    Emerald,
    Danger,
    Active,
}

fn draw_btn(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    target: HitTarget,
    ptr: PointerState,
    style: BtnStyle,
    enabled: bool,
    p: &Palette,
    light: bool,
) {
    let hover = enabled && ptr.hover == Some(target);
    let down = hover && ptr.pressed == Some(target);
    let emerald = vault_emerald(light);
    let emerald_deep = vault_emerald_deep(light);

    let (bg, border, fg) = if !enabled {
        (c(p.inset), c(p.line), c(p.muted))
    } else {
        match style {
            BtnStyle::Primary => {
                if down {
                    (c(p.accent), c(p.text), c(p.on_selection))
                } else {
                    (c(p.selection), c(p.accent), c(p.on_selection))
                }
            }
            BtnStyle::Emerald => {
                if down {
                    (emerald_deep, emerald, Color::rgb(255, 255, 255))
                } else if hover {
                    (emerald, emerald, Color::rgb(12, 24, 16))
                } else {
                    (emerald_deep, emerald, Color::rgb(240, 253, 244))
                }
            }
            BtnStyle::Danger => {
                if down {
                    (c(p.danger), c(p.danger), c(p.on_selection))
                } else if hover {
                    (c(p.raised), c(p.danger), c(p.danger))
                } else {
                    (c(p.raised), c(p.line), c(p.danger))
                }
            }
            BtnStyle::Active => {
                if down {
                    (emerald, emerald, Color::rgb(12, 24, 16))
                } else {
                    (c(p.raised), emerald, emerald)
                }
            }
            BtnStyle::Default => {
                if down {
                    (c(p.selection), c(p.accent), c(p.on_selection))
                } else {
                    (
                        c(p.raised),
                        c(if hover { p.accent } else { p.line }),
                        c(p.text),
                    )
                }
            }
        }
    };

    s.fill_rounded_rect(rect, 6, bg);
    if enabled && hover && matches!(style, BtnStyle::Danger) && !down {
        s.fill_rounded_rect_alpha(rect, 6, c(p.danger), 32);
    }
    s.draw_rounded_outline(rect, 6, border);

    let tw = fonts::text_width(Weight::Bold, 13, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(4);
    let ty = rect.top + (rect.height() - 16) / 2;
    fonts::draw_text(s, font, Weight::Bold, 13, tx, ty, label, fg, rect);
}

fn draw_input_box(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    hovered: bool,
    p: &Palette,
    light: bool,
) {
    let border = if focused {
        vault_emerald(light)
    } else if hovered {
        c(p.accent)
    } else {
        c(p.line)
    };
    s.fill_rounded_rect(rect, 6, c(p.inset));
    s.draw_rounded_outline(rect, 6, border);

    let inner = Rect::new(rect.left + 8, rect.top + 2, rect.right - 8, rect.bottom - 2);
    let ty = rect.top + (rect.height() - 16) / 2;
    if text.is_empty() && !focused {
        let ph = fit_text(placeholder, Weight::Regular, 13, inner.width());
        fonts::draw_text(s, font, Weight::Regular, 13, inner.left, ty, &ph, c(p.muted), inner);
    } else {
        let shown = tail_fit_text(text, Weight::Regular, 13, inner.width() - 6);
        fonts::draw_text(s, font, Weight::Regular, 13, inner.left, ty, &shown, c(p.text), inner);
        if focused {
            let cw = fonts::text_width(Weight::Regular, 13, &shown);
            let cx = (inner.left + cw + 1).min(inner.right - 2);
            s.fill_rect(Rect::from_xywh(cx, rect.top + 7, 2, rect.height() - 14), vault_emerald(light));
        }
    }
}

fn draw_password_box(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    secret_text: &str,
    revealed: bool,
    placeholder: &str,
    focused: bool,
    hovered: bool,
    p: &Palette,
    light: bool,
) {
    let border = if focused {
        vault_emerald(light)
    } else if hovered {
        c(p.accent)
    } else {
        c(p.line)
    };
    s.fill_rounded_rect(rect, 6, c(p.inset));
    s.draw_rounded_outline(rect, 6, border);

    let inner = Rect::new(rect.left + 8, rect.top + 2, rect.right - 8, rect.bottom - 2);
    let ty = rect.top + (rect.height() - 16) / 2;

    if secret_text.is_empty() && !focused {
        let ph = fit_text(placeholder, Weight::Regular, 13, inner.width());
        fonts::draw_text(s, font, Weight::Regular, 13, inner.left, ty, &ph, c(p.muted), inner);
    } else if revealed {
        let shown = tail_fit_text(secret_text, Weight::Regular, 13, inner.width() - 6);
        fonts::draw_text(s, font, Weight::Regular, 13, inner.left, ty, &shown, c(p.text), inner);
        if focused {
            let cw = fonts::text_width(Weight::Regular, 13, &shown);
            let cx = (inner.left + cw + 1).min(inner.right - 2);
            s.fill_rect(Rect::from_xywh(cx, rect.top + 7, 2, rect.height() - 14), vault_emerald(light));
        }
    } else {
        let len = secret_text.chars().count();
        draw_masked_dots(s, rect, len, c(p.text), inner);
        if focused {
            let max_fit = ((rect.width() - 20) / 10).max(1) as usize;
            let dots = len.min(24).min(max_fit);
            let cx = (rect.left + 12 + (dots as i32) * 10).min(inner.right - 2);
            s.fill_rect(Rect::from_xywh(cx, rect.top + 7, 2, rect.height() - 14), vault_emerald(light));
        }
    }
}

pub fn paint(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &VaultState,
    ptr: PointerState,
) {
    let theme = desktop_theme();
    let p = theme.palette();
    let light = is_light_surface(&p);
    let bounds = s.bounds();

    // Window chrome
    widgets::draw_window_frame(s, font, "KeyVault Password Manager", active, true);

    // Main workspace background
    let workspace = Rect::new(1, layout::TITLEBAR_H, WIN_W as i32 - 1, WIN_H as i32 - 1);
    s.fill_rect(workspace, c(p.surface));

    if state.locked {
        paint_lock_screen(s, font, state, ptr, &p, light);
    } else {
        paint_sidebar(s, font, state, ptr, &p, light);
        match state.view {
            ActiveView::Vault => {
                paint_list_pane(s, font, state, ptr, &p, light);
                paint_inspector_pane(s, font, state, ptr, &p, light);
            }
            ActiveView::Generator => {
                paint_generator_pane(s, font, state, ptr, &p, light);
            }
        }
    }

    paint_status_bar(s, font, state, &p, light, bounds);
}

fn paint_sidebar(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &VaultState,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    let emerald = vault_emerald(light);
    s.fill_rect(layout::SIDEBAR_PANEL, c(p.inset));
    s.fill_rect(
        Rect::new(layout::SIDEBAR_PANEL.right - 1, layout::TITLEBAR_H, layout::SIDEBAR_PANEL.right, 530),
        c(p.line),
    );

    // Brand header
    let brand = layout::SIDEBAR_BRAND;
    let badge = Rect::from_xywh(brand.left, brand.top + 2, 34, 34);
    s.fill_rounded_rect(badge, 8, vault_emerald_deep(light));
    s.draw_rounded_outline(badge, 8, emerald);
    draw_lock_emblem(s, badge.left + 17, badge.top + 18, 1, Color::rgb(240, 253, 244), vault_emerald_deep(light), badge);

    fonts::draw_text(s, font, Weight::Bold, 15, brand.left + 42, brand.top + 2, "KeyVault", c(p.text), brand);
    fonts::draw_text(s, font, Weight::Regular, 11, brand.left + 42, brand.top + 21, "Offline Vault", emerald, brand);

    // Section: VAULT
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        11,
        14,
        92,
        "CATEGORIES",
        c(p.muted),
        layout::SIDEBAR_PANEL,
    );

    for cat in Category::ALL {
        let r = layout::category_tab_rect(cat);
        let selected = state.view == ActiveView::Vault && state.category == cat;
        let hovered = ptr.hover == Some(HitTarget::CategoryTab(cat));
        if selected {
            s.fill_rounded_rect_alpha(r, 6, emerald, 44);
            s.draw_rounded_outline(r, 6, emerald);
            s.fill_rect(Rect::from_xywh(r.left + 2, r.top + 6, 3, r.height() - 12), emerald);
        } else if hovered {
            s.fill_rounded_rect(r, 6, c(p.raised));
        }

        let fg = if selected { c(p.text) } else { c(p.muted) };
        fonts::draw_text(s, font, Weight::Bold, 13, r.left + 12, r.top + 8, cat.label(), fg, r);

        let cnt = format!("{}", state.count_for_category(cat));
        let cw = fonts::text_width(Weight::Bold, 11, &cnt);
        let pill = Rect::from_xywh(r.right - cw - 16, r.top + 7, cw + 10, 18);
        s.fill_rounded_rect(pill, 9, if selected { emerald } else { c(p.raised) });
        let pfg = if selected { Color::rgb(12, 24, 16) } else { c(p.muted) };
        fonts::draw_text(s, font, Weight::Bold, 11, pill.left + 5, pill.top + 2, &cnt, pfg, pill);
    }

    // Divider + TOOLS
    s.fill_rect(Rect::from_xywh(12, 298, 150, 1), c(p.line));
    fonts::draw_text(s, font, Weight::Bold, 11, 14, 307, "TOOLS", c(p.muted), layout::SIDEBAR_PANEL);

    // Generator tab
    let gr = layout::SIDEBAR_GEN_TAB;
    let gen_sel = state.view == ActiveView::Generator;
    let gen_hov = ptr.hover == Some(HitTarget::GeneratorTab);
    if gen_sel {
        s.fill_rounded_rect_alpha(gr, 6, emerald, 44);
        s.draw_rounded_outline(gr, 6, emerald);
        s.fill_rect(Rect::from_xywh(gr.left + 2, gr.top + 6, 3, gr.height() - 12), emerald);
    } else if gen_hov {
        s.fill_rounded_rect(gr, 6, c(p.raised));
    }
    let gfg = if gen_sel { c(p.text) } else { c(p.muted) };
    fonts::draw_text(s, font, Weight::Bold, 13, gr.left + 12, gr.top + 9, "Generator", gfg, gr);

    // Vault status pill above Lock button
    let vb = layout::SIDEBAR_VAULT_BADGE;
    s.fill_rounded_rect(vb, 6, c(p.surface));
    s.draw_rounded_outline(vb, 6, c(p.line));
    s.fill_circle(vb.left + 13, vb.top + 16, 4, emerald, vb);
    fonts::draw_text(s, font, Weight::Bold, 12, vb.left + 24, vb.top + 8, "Vault Unlocked", c(p.text), vb);
    let sub = if state.dirty {
        "Unsaved changes"
    } else if state.saved_to_disk {
        "Synced · KVLT0001"
    } else {
        "Demo Vault active"
    };
    let sub_col = if state.dirty {
        tone_color(StatusTone::Warning, p, light)
    } else {
        c(p.muted)
    };
    fonts::draw_text(s, font, Weight::Regular, 11, vb.left + 10, vb.top + 29, sub, sub_col, vb);

    // Lock Vault button
    draw_btn(
        s,
        font,
        layout::SIDEBAR_LOCK_BTN,
        "Lock Vault",
        HitTarget::LockVaultBtn,
        ptr,
        BtnStyle::Danger,
        true,
        p,
        light,
    );
}

fn paint_list_pane(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &VaultState,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    // Column separator on right edge
    s.fill_rect(
        Rect::new(layout::LIST_COLUMN.right - 1, layout::TITLEBAR_H, layout::LIST_COLUMN.right, 530),
        c(p.line),
    );

    // Search box
    let sr = layout::SEARCH_BOX;
    let s_focused = state.focus == FocusField::Search;
    let s_hover = ptr.hover == Some(HitTarget::SearchBox);
    let s_border = if s_focused {
        vault_emerald(light)
    } else if s_hover {
        c(p.accent)
    } else {
        c(p.line)
    };
    s.fill_rounded_rect(sr, 6, c(p.inset));
    s.draw_rounded_outline(sr, 6, s_border);
    draw_search_glyph(s, sr.left + 14, sr.top + 15, c(p.muted), c(p.inset), sr);

    let text_right = if state.search_query.is_empty() {
        sr.right - 8
    } else {
        layout::SEARCH_CLEAR_BTN.left - 4
    };
    let text_clip = Rect::new(sr.left + 28, sr.top + 2, text_right, sr.bottom - 2);
    let ty = sr.top + (sr.height() - 16) / 2;
    if state.search_query.is_empty() && !s_focused {
        fonts::draw_text(s, font, Weight::Regular, 13, text_clip.left, ty, "Search vault...", c(p.muted), text_clip);
    } else {
        let shown = tail_fit_text(&state.search_query, Weight::Regular, 13, text_clip.width() - 4);
        fonts::draw_text(s, font, Weight::Regular, 13, text_clip.left, ty, &shown, c(p.text), text_clip);
        if s_focused {
            let cw = fonts::text_width(Weight::Regular, 13, &shown);
            let cx = (text_clip.left + cw + 1).min(text_clip.right - 2);
            s.fill_rect(Rect::from_xywh(cx, sr.top + 7, 2, sr.height() - 14), vault_emerald(light));
        }
    }

    if !state.search_query.is_empty() {
        let cr = layout::SEARCH_CLEAR_BTN;
        let hov = ptr.hover == Some(HitTarget::SearchClear);
        s.fill_rounded_rect(cr, 4, if hov { c(p.raised) } else { c(p.inset) });
        fonts::draw_text(s, font, Weight::Bold, 12, cr.left + 7, cr.top + 4, "x", c(p.muted), cr);
    }

    // List header
    let filtered = state.filtered_ids();
    let hdr = format!(
        "{} · {} ITEM{}",
        state.category.label().to_ascii_uppercase(),
        filtered.len(),
        if filtered.len() == 1 { "" } else { "S" }
    );
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        11,
        layout::LIST_HEADER_RECT.left + 2,
        layout::LIST_HEADER_RECT.top + 3,
        &hdr,
        c(p.muted),
        layout::LIST_HEADER_RECT,
    );

    // List container
    s.fill_rounded_rect(layout::LIST_PANEL, 8, c(p.inset));
    s.draw_rounded_outline(layout::LIST_PANEL, 8, c(p.line));

    if filtered.is_empty() {
        let msg = if !state.search_query.is_empty() {
            "No matching entries"
        } else {
            "No entries in category"
        };
        fonts::draw_text(
            s,
            font,
            Weight::Bold,
            13,
            layout::LIST_PANEL.left + 24,
            layout::LIST_PANEL.top + 140,
            msg,
            c(p.muted),
            layout::LIST_PANEL,
        );
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            12,
            layout::LIST_PANEL.left + 24,
            layout::LIST_PANEL.top + 164,
            "Click + New Entry to add",
            c(p.muted),
            layout::LIST_PANEL,
        );
        return;
    }

    let visible = filtered
        .len()
        .saturating_sub(state.list_scroll)
        .min(VISIBLE_ROWS);
    for slot in 0..visible {
        let id = filtered[state.list_scroll + slot];
        let Some(entry) = state.entry_by_id(id) else {
            continue;
        };
        paint_entry_row(s, font, entry, slot, state.selected_id == Some(id), ptr, p, light);
    }

    // Scrollbar thumb when scrollable
    if filtered.len() > VISIBLE_ROWS {
        let sb = layout::LIST_SCROLLBAR;
        s.fill_rounded_rect(sb, 3, c(p.surface));
        let track_h = sb.height();
        let thumb_h = ((VISIBLE_ROWS as i32 * track_h) / (filtered.len() as i32)).clamp(24, track_h);
        let max_scroll = filtered.len() - VISIBLE_ROWS;
        let thumb_y = sb.top + ((state.list_scroll as i32) * (track_h - thumb_h)) / (max_scroll as i32);
        s.fill_rounded_rect(Rect::from_xywh(sb.left, thumb_y, sb.width(), thumb_h), 3, vault_emerald(light));
    }
}

fn paint_entry_row(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    entry: &VaultEntry,
    slot: usize,
    selected: bool,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    let r = layout::list_row_rect(slot);
    let hovered = ptr.hover == Some(HitTarget::EntryRow(slot));
    let cat_col = category_accent(entry.category, light);
    let emerald = vault_emerald(light);

    let bg = if selected {
        c(p.raised)
    } else if hovered {
        c(p.surface)
    } else {
        c(p.inset)
    };
    s.fill_rounded_rect(r, 6, bg);
    if selected {
        s.fill_rounded_rect_alpha(r, 6, emerald, 28);
        s.draw_rounded_outline(r, 6, emerald);
    } else if hovered {
        s.draw_rounded_outline(r, 6, c(p.line));
    }

    // Left category accent stripe
    s.fill_rect(Rect::from_xywh(r.left + 3, r.top + 8, 3, r.height() - 16), cat_col);

    // Avatar monogram pill
    let av = Rect::from_xywh(r.left + 12, r.top + 11, 30, 30);
    s.fill_rounded_rect_alpha(av, 6, cat_col, 42);
    s.draw_rounded_outline(av, 6, cat_col);
    let initial = entry
        .title
        .chars()
        .next()
        .map(|ch| ch.to_ascii_uppercase())
        .unwrap_or('K');
    let mut init_buf = [0u8; 4];
    let init_str = initial.encode_utf8(&mut init_buf);
    let iw = fonts::text_width(Weight::Bold, 14, init_str);
    fonts::draw_text(s, font, Weight::Bold, 14, av.left + (30 - iw) / 2, av.top + 6, init_str, cat_col, av);

    // Title (line 1) & Username (line 2) — NEVER display any password in list!
    let text_x = r.left + 49;
    let max_w = r.right - text_x - 8;
    let title_src = if entry.title.is_empty() { "(Untitled)" } else { &entry.title };
    let title_fit = fit_text(title_src, Weight::Bold, 13, max_w - 42);
    fonts::draw_text(s, font, Weight::Bold, 13, text_x, r.top + 8, &title_fit, c(p.text), r);

    // Small category tag on top right
    let tag = entry.category.short_tag();
    let tw = fonts::text_width(Weight::Bold, 10, tag);
    let tag_r = Rect::from_xywh(r.right - tw - 14, r.top + 9, tw + 8, 15);
    s.fill_rounded_rect_alpha(tag_r, 4, cat_col, 34);
    fonts::draw_text(s, font, Weight::Bold, 10, tag_r.left + 4, tag_r.top + 1, tag, cat_col, tag_r);

    let user_src = if entry.username.is_empty() {
        "(no username)"
    } else {
        &entry.username
    };
    let user_fit = fit_text(user_src, Weight::Regular, 12, max_w);
    fonts::draw_text(s, font, Weight::Regular, 12, text_x, r.top + 28, &user_fit, c(p.muted), r);
}

fn paint_inspector_pane(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &VaultState,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    // Top action buttons
    draw_btn(
        s,
        font,
        layout::BTN_NEW_ENTRY,
        "+ New Entry",
        HitTarget::NewEntryBtn,
        ptr,
        BtnStyle::Default,
        true,
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_SAVE_VAULT,
        if state.dirty { "Save Vault *" } else { "Save Vault" },
        HitTarget::SaveVaultBtn,
        ptr,
        if state.dirty { BtnStyle::Emerald } else { BtnStyle::Primary },
        true,
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_DELETE_ENTRY,
        "Delete",
        HitTarget::DeleteEntryBtn,
        ptr,
        BtnStyle::Danger,
        state.selected_entry().is_some(),
        p,
        light,
    );

    // Main inspector card
    let card = layout::INSPECTOR_CARD;
    s.fill_rounded_rect(card, 8, c(p.raised));
    s.draw_rounded_outline(card, 8, c(p.line));

    let Some(entry) = state.selected_entry() else {
        fonts::draw_text(
            s,
            font,
            Weight::Bold,
            15,
            card.left + 84,
            card.top + 170,
            "No Credential Selected",
            c(p.muted),
            card,
        );
        fonts::draw_text(
            s,
            font,
            Weight::Regular,
            12,
            card.left + 64,
            card.top + 198,
            "Choose an item on the left or click + New Entry",
            c(p.muted),
            card,
        );
        return;
    };

    // Title + Category cycle pill
    fonts::draw_text(s, font, Weight::Bold, 11, 458, 95, "TITLE", c(p.muted), card);
    let cat_col = category_accent(entry.category, light);
    let cr = layout::BTN_ENTRY_CATEGORY;
    let cat_hov = ptr.hover == Some(HitTarget::EntryCategoryBtn);
    s.fill_rounded_rect_alpha(cr, 11, cat_col, if cat_hov { 64 } else { 38 });
    s.draw_rounded_outline(cr, 11, cat_col);
    let cat_lbl = format!("{} >", entry.category.label());
    let cw = fonts::text_width(Weight::Bold, 11, &cat_lbl);
    fonts::draw_text(s, font, Weight::Bold, 11, cr.left + (cr.width() - cw) / 2, cr.top + 4, &cat_lbl, cat_col, cr);

    draw_input_box(
        s,
        font,
        layout::INPUT_TITLE,
        &entry.title,
        "Entry title",
        state.focus == FocusField::Title,
        ptr.hover == Some(HitTarget::InputTitle),
        p,
        light,
    );

    // Username + Copy User
    fonts::draw_text(s, font, Weight::Bold, 11, 458, 155, "USERNAME", c(p.muted), card);
    draw_input_box(
        s,
        font,
        layout::INPUT_USERNAME,
        &entry.username,
        "user@example.com",
        state.focus == FocusField::Username,
        ptr.hover == Some(HitTarget::InputUsername),
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_COPY_USER,
        "Copy User",
        HitTarget::CopyUserBtn,
        ptr,
        BtnStyle::Default,
        !entry.username.is_empty(),
        p,
        light,
    );

    // Password + Strength Pill + Reveal + Copy Pass
    fonts::draw_text(s, font, Weight::Bold, 11, 458, 213, "PASSWORD", c(p.muted), card);
    let (bits, st) = entry.strength();
    let scol = strength_color(st, light);
    let s_txt = format!("{bits} bits · {}", st.label());
    let sw = fonts::text_width(Weight::Bold, 11, &s_txt);
    let sr = layout::STRENGTH_BADGE_RECT;
    fonts::draw_text(s, font, Weight::Bold, 11, sr.right - sw, sr.top + 1, &s_txt, scol, sr);

    draw_password_box(
        s,
        font,
        layout::INPUT_PASSWORD,
        &entry.password,
        state.reveal_password,
        "Enter password",
        state.focus == FocusField::Password,
        ptr.hover == Some(HitTarget::InputPassword),
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_REVEAL,
        if state.reveal_password { "Hide" } else { "Reveal" },
        HitTarget::RevealBtn,
        ptr,
        if state.reveal_password { BtnStyle::Active } else { BtnStyle::Default },
        true,
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::BTN_COPY_PASS,
        "Copy Pass",
        HitTarget::CopyPassBtn,
        ptr,
        BtnStyle::Emerald,
        !entry.password.is_empty(),
        p,
        light,
    );

    // URL
    fonts::draw_text(s, font, Weight::Bold, 11, 458, 271, "WEBSITE / URL", c(p.muted), card);
    draw_input_box(
        s,
        font,
        layout::INPUT_URL,
        &entry.url,
        "https://example.com",
        state.focus == FocusField::Url,
        ptr.hover == Some(HitTarget::InputUrl),
        p,
        light,
    );

    // Notes (multi-line wrapped box)
    fonts::draw_text(s, font, Weight::Bold, 11, 458, 329, "NOTES", c(p.muted), card);
    let nr = layout::INPUT_NOTES;
    let n_foc = state.focus == FocusField::Notes;
    let n_hov = ptr.hover == Some(HitTarget::InputNotes);
    let n_border = if n_foc {
        vault_emerald(light)
    } else if n_hov {
        c(p.accent)
    } else {
        c(p.line)
    };
    s.fill_rounded_rect(nr, 6, c(p.inset));
    s.draw_rounded_outline(nr, 6, n_border);
    let inner_n = Rect::new(nr.left + 8, nr.top + 6, nr.right - 8, nr.bottom - 6);
    if entry.notes.is_empty() && !n_foc {
        fonts::draw_text(s, font, Weight::Regular, 13, inner_n.left, inner_n.top, "Add secure notes...", c(p.muted), inner_n);
    } else {
        let lines = wrap_lines(&entry.notes, 42);
        let skip = lines.len().saturating_sub(5);
        for (idx, line) in lines.iter().skip(skip).take(5).enumerate() {
            let ly = inner_n.top + (idx as i32) * 19;
            fonts::draw_text(s, font, Weight::Regular, 13, inner_n.left, ly, line, c(p.text), inner_n);
            if n_foc && idx + skip + 1 == lines.len() {
                let lw = fonts::text_width(Weight::Regular, 13, line);
                let cx = (inner_n.left + lw + 1).min(inner_n.right - 2);
                s.fill_rect(Rect::from_xywh(cx, ly + 1, 2, 15), vault_emerald(light));
            }
        }
    }

    // Bottom helper strip inside card
    let hint = if entry.is_demo {
        "Demo entry · Ctrl+S Save"
    } else {
        "Tab Next · Ctrl+S Save"
    };
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        11,
        layout::INSPECTOR_HINT_RECT.left + 2,
        layout::INSPECTOR_HINT_RECT.top + 8,
        hint,
        c(p.muted),
        layout::INSPECTOR_HINT_RECT,
    );
    draw_btn(
        s,
        font,
        layout::BTN_FILL_STRONG,
        "Fill Strong Pass",
        HitTarget::FillStrongBtn,
        ptr,
        BtnStyle::Default,
        true,
        p,
        light,
    );
}

fn paint_generator_pane(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &VaultState,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    let emerald = vault_emerald(light);
    let hdr = layout::GEN_HEADER_RECT;
    fonts::draw_text(s, font, Weight::Bold, 18, hdr.left, hdr.top, "Password Generator", c(p.text), hdr);
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        hdr.left,
        hdr.top + 24,
        "Kernel CSPRNG (ChaCha20-expanded) · Rejection-sampled unbiased characters",
        c(p.muted),
        hdr,
    );

    // Preview card
    let pcard = layout::GEN_PREVIEW_CARD;
    s.fill_rounded_rect(pcard, 8, c(p.raised));
    s.draw_rounded_outline(pcard, 8, c(p.line));

    let pbox = layout::GEN_PREVIEW_BOX;
    s.fill_rounded_rect(pbox, 6, c(p.inset));
    s.draw_rounded_outline(pbox, 6, emerald);
    let inner = Rect::new(pbox.left + 12, pbox.top + 4, pbox.right - 12, pbox.bottom - 4);
    if state.gen_masked {
        draw_masked_dots(s, pbox, state.gen_password.chars().count(), c(p.text), inner);
    } else {
        let shown = fit_text(&state.gen_password, Weight::Bold, 16, inner.width());
        fonts::draw_text(s, font, Weight::Bold, 16, inner.left, pbox.top + 13, &shown, emerald, inner);
    }

    draw_btn(
        s,
        font,
        layout::GEN_BTN_MASK,
        if state.gen_masked { "Show" } else { "Mask" },
        HitTarget::GenMaskBtn,
        ptr,
        if state.gen_masked { BtnStyle::Active } else { BtnStyle::Default },
        true,
        p,
        light,
    );

    // Strength progress meter (pure integer arithmetic)
    let bits = state.gen_cfg.entropy_bits();
    let st = Strength::from_bits(bits);
    let scol = strength_color(st, light);
    let bar = layout::GEN_STRENGTH_BAR;
    s.fill_rounded_rect(bar, 4, c(p.inset));
    let pct = Strength::meter_percent(bits) as i32;
    let fill_w = ((bar.width() * pct) / 100).clamp(8, bar.width());
    s.fill_rounded_rect(Rect::from_xywh(bar.left, bar.top, fill_w, bar.height()), 4, scol);

    let slbl = format!(
        "Length: {} chars   ·   Entropy: {} bits   ·   Pool: {} chars   ·   {}",
        state.gen_cfg.length,
        bits,
        state.gen_cfg.pool_size(),
        st.label()
    );
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        12,
        layout::GEN_STRENGTH_LABEL.left,
        layout::GEN_STRENGTH_LABEL.top + 2,
        &slbl,
        scol,
        layout::GEN_STRENGTH_LABEL,
    );

    // Configuration card
    let ccard = layout::GEN_CONFIG_CARD;
    s.fill_rounded_rect(ccard, 8, c(p.raised));
    s.draw_rounded_outline(ccard, 8, c(p.line));

    fonts::draw_text(s, font, Weight::Bold, 14, 212, 232, "Password Length", c(p.text), ccard);
    fonts::draw_text(s, font, Weight::Regular, 12, 212, 252, "Range: 12 to 32 characters", c(p.muted), ccard);

    draw_btn(
        s,
        font,
        layout::GEN_BTN_LEN_DEC,
        "-",
        HitTarget::GenLenDec,
        ptr,
        BtnStyle::Default,
        state.gen_cfg.length > crate::crypto::MIN_GEN_LEN,
        p,
        light,
    );
    let lr = layout::GEN_LEN_READOUT;
    s.fill_rounded_rect(lr, 6, c(p.inset));
    s.draw_rounded_outline(lr, 6, c(p.line));
    let lstr = format!("{}", state.gen_cfg.length);
    let lw = fonts::text_width(Weight::Bold, 15, &lstr);
    fonts::draw_text(s, font, Weight::Bold, 15, lr.left + (lr.width() - lw) / 2, lr.top + 7, &lstr, c(p.text), lr);

    draw_btn(
        s,
        font,
        layout::GEN_BTN_LEN_INC,
        "+",
        HitTarget::GenLenInc,
        ptr,
        BtnStyle::Default,
        state.gen_cfg.length < crate::crypto::MAX_GEN_LEN,
        p,
        light,
    );

    s.fill_rect(Rect::from_xywh(212, 278, 570, 1), c(p.line));
    fonts::draw_text(s, font, Weight::Bold, 11, 212, 287, "CHARACTER SETS", c(p.muted), ccard);

    draw_charset_checkbox(
        s,
        font,
        layout::GEN_CHK_UPPER,
        "Uppercase (A-Z)",
        "26 letters",
        state.gen_cfg.uppercase,
        ptr.hover == Some(HitTarget::GenChkUpper),
        p,
        light,
    );
    draw_charset_checkbox(
        s,
        font,
        layout::GEN_CHK_LOWER,
        "Lowercase (a-z)",
        "26 letters",
        state.gen_cfg.lowercase,
        ptr.hover == Some(HitTarget::GenChkLower),
        p,
        light,
    );
    draw_charset_checkbox(
        s,
        font,
        layout::GEN_CHK_DIGITS,
        "Digits (0-9)",
        "10 numerals",
        state.gen_cfg.digits,
        ptr.hover == Some(HitTarget::GenChkDigits),
        p,
        light,
    );
    draw_charset_checkbox(
        s,
        font,
        layout::GEN_CHK_SYMBOLS,
        "Symbols (!@#)",
        "20 safe symbols",
        state.gen_cfg.symbols,
        ptr.hover == Some(HitTarget::GenChkSymbols),
        p,
        light,
    );

    // Bottom generator actions
    draw_btn(
        s,
        font,
        layout::GEN_BTN_REGENERATE,
        "Regenerate",
        HitTarget::GenRegenerate,
        ptr,
        BtnStyle::Primary,
        true,
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::GEN_BTN_COPY,
        "Copy",
        HitTarget::GenCopy,
        ptr,
        BtnStyle::Emerald,
        true,
        p,
        light,
    );
    draw_btn(
        s,
        font,
        layout::GEN_BTN_USE,
        "Use for Selected Entry",
        HitTarget::GenUseInEntry,
        ptr,
        BtnStyle::Default,
        state.selected_entry().is_some(),
        p,
        light,
    );
}

fn draw_charset_checkbox(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    title: &str,
    sub: &str,
    checked: bool,
    hovered: bool,
    p: &Palette,
    light: bool,
) {
    let emerald = vault_emerald(light);
    s.fill_rounded_rect(rect, 6, c(p.inset));
    if checked {
        s.fill_rounded_rect_alpha(rect, 6, emerald, 24);
    }
    let border = if checked {
        emerald
    } else if hovered {
        c(p.accent)
    } else {
        c(p.line)
    };
    s.draw_rounded_outline(rect, 6, border);

    let box_r = Rect::from_xywh(rect.left + 12, rect.top + 13, 20, 20);
    if checked {
        s.fill_rounded_rect(box_r, 4, emerald);
        // Clean integer checkmark
        let ink = Color::rgb(12, 24, 16);
        for d in 0..4 {
            s.put_rgb(box_r.left + 5 + d, box_r.top + 10 + d, ink);
            s.put_rgb(box_r.left + 5 + d, box_r.top + 11 + d, ink);
        }
        for d in 0..7 {
            s.put_rgb(box_r.left + 8 + d, box_r.top + 13 - d, ink);
            s.put_rgb(box_r.left + 8 + d, box_r.top + 14 - d, ink);
        }
    } else {
        s.fill_rounded_rect(box_r, 4, c(p.surface));
        s.draw_rounded_outline(box_r, 4, c(p.muted));
    }

    fonts::draw_text(s, font, Weight::Bold, 13, rect.left + 42, rect.top + 7, title, c(p.text), rect);
    fonts::draw_text(s, font, Weight::Regular, 11, rect.left + 42, rect.top + 25, sub, c(p.muted), rect);
}

fn paint_lock_screen(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &VaultState,
    ptr: PointerState,
    p: &Palette,
    light: bool,
) {
    let emerald = vault_emerald(light);
    let card = layout::LOCK_CARD;
    s.fill_rounded_rect(card, 12, c(p.raised));
    s.draw_rounded_outline(card, 12, c(p.line));

    // Centered lock icon badge
    let emblem = Rect::from_xywh(card.left + (card.width() - 60) / 2, card.top + 22, 60, 60);
    s.fill_rounded_rect(emblem, 14, vault_emerald_deep(light));
    s.draw_rounded_outline(emblem, 14, emerald);
    draw_lock_emblem(
        s,
        emblem.left + 30,
        emblem.top + 32,
        2,
        Color::rgb(240, 253, 244),
        vault_emerald_deep(light),
        emblem,
    );

    let title = "Vault Locked";
    let tw = fonts::text_width(Weight::Bold, 18, title);
    let lh = layout::LOCK_HEADING;
    fonts::draw_text(s, font, Weight::Bold, 18, lh.left + (lh.width() - tw) / 2, lh.top + 2, title, c(p.text), lh);

    let sub = "Enter master passphrase to decrypt KVLT0001 vault";
    let sw = fonts::text_width(Weight::Regular, 12, sub);
    let ls = layout::LOCK_SUBTITLE;
    fonts::draw_text(s, font, Weight::Regular, 12, ls.left + (ls.width() - sw) / 2, ls.top + 4, sub, c(p.muted), ls);

    fonts::draw_text(s, font, Weight::Bold, 11, 226, 254, "MASTER PASSPHRASE", c(p.muted), card);
    draw_password_box(
        s,
        font,
        layout::LOCK_INPUT_PASS,
        &state.unlock_input,
        false, // NEVER reveal master passphrase
        "Type master passphrase and press Enter...",
        state.focus == FocusField::UnlockPassphrase,
        ptr.hover == Some(HitTarget::LockPassInput),
        p,
        light,
    );

    draw_btn(
        s,
        font,
        layout::LOCK_BTN_UNLOCK,
        "Unlock Vault",
        HitTarget::LockUnlockBtn,
        ptr,
        BtnStyle::Emerald,
        true,
        p,
        light,
    );

    let info = layout::LOCK_INFO;
    if let Some(ref err) = state.unlock_error {
        s.fill_rounded_rect_alpha(info, 6, c(p.danger), 32);
        s.draw_rounded_outline(info, 6, c(p.danger));
        let fit = fit_text(err, Weight::Bold, 12, info.width() - 16);
        let ew = fonts::text_width(Weight::Bold, 12, &fit);
        fonts::draw_text(s, font, Weight::Bold, 12, info.left + (info.width() - ew) / 2, info.top + 14, &fit, c(p.danger), info);
    } else {
        s.fill_rounded_rect(info, 6, c(p.inset));
        s.draw_rounded_outline(info, 6, c(p.line));
        let line1 = "PBKDF2-HMAC-SHA256 · ChaCha20 · Encrypt-then-MAC";
        let w1 = fonts::text_width(Weight::Regular, 11, line1);
        fonts::draw_text(s, font, Weight::Regular, 11, info.left + (info.width() - w1) / 2, info.top + 8, line1, c(p.muted), info);
        let line2 = "All plaintext credentials wiped from active memory";
        let w2 = fonts::text_width(Weight::Regular, 11, line2);
        fonts::draw_text(s, font, Weight::Regular, 11, info.left + (info.width() - w2) / 2, info.top + 25, line2, emerald, info);
    }
}

fn paint_status_bar(
    s: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &VaultState,
    p: &Palette,
    light: bool,
    _bounds: Rect,
) {
    let sb = layout::STATUS_BAR;
    s.fill_rect(sb, c(p.inset));
    s.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), c(p.line));

    let msg_col = tone_color(state.status_tone, p, light);
    let left_fit = fit_text(&state.status_msg, Weight::Regular, 12, layout::STATUS_LEFT_RECT.width());
    fonts::draw_text(
        s,
        font,
        Weight::Regular,
        12,
        layout::STATUS_LEFT_RECT.left,
        layout::STATUS_LEFT_RECT.top + 3,
        &left_fit,
        msg_col,
        layout::STATUS_LEFT_RECT,
    );

    let right_txt = if state.locked {
        String::from("KVLT0001 · Locked · ChaCha20-HMAC")
    } else {
        let sync = if state.dirty {
            "Unsaved"
        } else if state.saved_to_disk {
            "Saved"
        } else {
            "Demo"
        };
        format!("KVLT0001 · {} items · {sync}", state.entries.len())
    };
    let rw = fonts::text_width(Weight::Bold, 11, &right_txt);
    let rr = layout::STATUS_RIGHT_RECT;
    fonts::draw_text(
        s,
        font,
        Weight::Bold,
        11,
        (rr.right - rw).max(rr.left),
        rr.top + 4,
        &right_txt,
        c(p.muted),
        rr,
    );
}
