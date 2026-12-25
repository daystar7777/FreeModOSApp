//! Crisp dark-glass FreeModOS UI renderer for SnipBox (zero float, integer only).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H, FONT_W};
use uitk::{
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    extract_variables, parse_template, AppState, Category, ExpandedSegment, FilterCategory,
    FocusTarget, Snippet, StatusKind, TemplateSegment,
};
use crate::layout::{self, Hit, MAX_VISIBLE_VARS, SIDEBAR_ROWS, TITLEBAR_H};

// --- Cohesive Dark-Glass SnipBox Palette (Violet + Cyan + Emerald) ---
const BG_ROOT: Color = Color::rgb(13, 18, 32);
const BG_TOOLBAR: Color = Color::rgb(18, 25, 42);
const BG_CARD: Color = Color::rgb(21, 30, 49);
const BG_CARD_HEADER: Color = Color::rgb(26, 37, 60);
const BG_INSET: Color = Color::rgb(10, 15, 27);
const BG_CODE_WELL: Color = Color::rgb(8, 13, 24);
const BORDER_SUBTLE: Color = Color::rgb(42, 56, 84);
const BORDER_CARD: Color = Color::rgb(52, 70, 104);

const ROW_IDLE: Color = Color::rgb(17, 24, 40);
const ROW_HOVER: Color = Color::rgb(25, 36, 58);
const ROW_SELECTED: Color = Color::rgb(35, 30, 68);

const VIOLET_BG: Color = Color::rgb(46, 28, 92);
const VIOLET_BORDER: Color = Color::rgb(139, 92, 246);
const VIOLET_BRIGHT: Color = Color::rgb(196, 132, 252);
const VIOLET_LIGHT: Color = Color::rgb(233, 213, 255);
const VIOLET_CTA_TOP: Color = Color::rgb(124, 58, 237);
const VIOLET_CTA_BOT: Color = Color::rgb(91, 33, 182);
const VIOLET_CTA_HOV_TOP: Color = Color::rgb(139, 92, 246);
const VIOLET_CTA_HOV_BOT: Color = Color::rgb(109, 40, 217);

const EMERALD_BG: Color = Color::rgb(15, 48, 42);
const EMERALD_BORDER: Color = Color::rgb(16, 185, 129);
const EMERALD_TEXT: Color = Color::rgb(110, 231, 183);

const SKY_BG: Color = Color::rgb(14, 42, 68);
const SKY_BORDER: Color = Color::rgb(56, 189, 248);
const SKY_TEXT: Color = Color::rgb(125, 211, 252);

const AMBER_BG: Color = Color::rgb(58, 39, 14);
const AMBER_BORDER: Color = Color::rgb(245, 158, 11);
const AMBER_TEXT: Color = Color::rgb(252, 211, 77);

const ROSE_BG: Color = Color::rgb(64, 20, 36);
const ROSE_BORDER: Color = Color::rgb(244, 63, 94);
const ROSE_TEXT: Color = Color::rgb(253, 164, 175);

const BTN_TOP: Color = Color::rgb(35, 48, 74);
const BTN_BOT: Color = Color::rgb(26, 36, 56);
const BTN_HOV_TOP: Color = Color::rgb(46, 62, 94);
const BTN_HOV_BOT: Color = Color::rgb(34, 47, 72);

const TEXT_PRIMARY: Color = Color::rgb(241, 245, 252);
const TEXT_BODY: Color = Color::rgb(209, 219, 235);
const TEXT_MUTED: Color = Color::rgb(138, 158, 188);
const TEXT_DIM: Color = Color::rgb(96, 115, 144);
const SELECT_BG: Color = Color::rgb(52, 46, 118);

fn category_colors(cat: Category) -> (Color, Color, Color) {
    match cat {
        Category::Ai => (VIOLET_BG, VIOLET_BORDER, VIOLET_LIGHT),
        Category::Shell => (EMERALD_BG, EMERALD_BORDER, EMERALD_TEXT),
        Category::Email => (SKY_BG, SKY_BORDER, SKY_TEXT),
        Category::Code => (AMBER_BG, AMBER_BORDER, AMBER_TEXT),
    }
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    h: i32,
    text: &str,
    bg: Color,
    border: Color,
    fg: Color,
    px_size: u16,
) -> i32 {
    let tw = fonts::text_width(Weight::Bold, px_size, text);
    let w = tw + 12;
    let r = Rect::from_xywh(x, y, w, h);
    surf.fill_rounded_rect(r, 5, bg);
    surf.draw_rounded_outline(r, 5, border);
    let ty = y + (h - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, px_size, x + 6, ty, text, fg, r);
    x + w
}

fn draw_action_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    hovered: bool,
    primary: bool,
    danger: bool,
) {
    let (top, bot, border, fg) = if primary {
        if hovered {
            (VIOLET_CTA_HOV_TOP, VIOLET_CTA_HOV_BOT, VIOLET_LIGHT, TEXT_PRIMARY)
        } else {
            (VIOLET_CTA_TOP, VIOLET_CTA_BOT, VIOLET_BRIGHT, TEXT_PRIMARY)
        }
    } else if danger {
        if hovered {
            (Color::rgb(92, 26, 46), ROSE_BG, ROSE_BORDER, ROSE_TEXT)
        } else {
            (ROSE_BG, Color::rgb(46, 14, 26), Color::rgb(136, 44, 68), ROSE_TEXT)
        }
    } else if hovered {
        (BTN_HOV_TOP, BTN_HOV_BOT, SKY_BORDER, TEXT_PRIMARY)
    } else {
        (BTN_TOP, BTN_BOT, BORDER_CARD, TEXT_BODY)
    };
    surf.fill_rounded_vgrad(rect, 6, top, bot);
    surf.draw_rounded_outline(rect, 6, border);
    let weight = if primary { Weight::Bold } else { Weight::Regular };
    let tw = fonts::text_width(weight, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(4);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, 12, tx, ty, label, fg, rect);
}

fn draw_star_glyph(surf: &mut SurfaceMut<'_>, cx: i32, cy: i32, filled: bool, clip: Rect) {
    let col = if filled { AMBER_TEXT } else { TEXT_DIM };
    // Crisp geometric 9x9 diamond-star emblem (zero font glyph dependency).
    surf.fill_rect(Rect::from_xywh(cx, cy - 4, 1, 9).intersect(clip), col);
    surf.fill_rect(Rect::from_xywh(cx - 4, cy, 9, 1).intersect(clip), col);
    surf.fill_rect(Rect::from_xywh(cx - 2, cy - 2, 5, 5).intersect(clip), col);
    if !filled {
        surf.fill_rect(Rect::from_xywh(cx - 1, cy - 1, 3, 3).intersect(clip), ROW_IDLE);
    }
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    active: bool,
    hover: Option<Hit>,
    clipboard_hint: Option<&str>,
) {
    // 1. Standard FreeModOS window frame + custom deep slate client fill.
    widgets::draw_window_frame(surf, font, "SnipBox — Prompt & Snippet Manager", active, true);
    let bounds = surf.bounds();
    let client = Rect::new(1, TITLEBAR_H, bounds.right - 1, bounds.bottom - 1);
    surf.fill_rect(client, BG_ROOT);

    // Subtle top accent hairline below titlebar.
    surf.fill_rect(Rect::new(1, TITLEBAR_H, bounds.right - 1, TITLEBAR_H + 2), VIOLET_BG);

    // 2. Top Toolbar Strip (Search + Category Filter Pills + New/Edit buttons).
    let toolbar_bg = Rect::new(1, TITLEBAR_H + 2, bounds.right - 1, 75);
    surf.fill_rect(toolbar_bg, BG_TOOLBAR);
    surf.fill_rect(Rect::new(1, 75, bounds.right - 1, 76), BORDER_SUBTLE);

    draw_search_box(surf, font, state, hover);
    draw_filter_tabs(surf, font, state, hover);

    let is_editing = state.editor.is_some();
    draw_action_btn(
        surf,
        font,
        layout::btn_new_rect(),
        "+ New",
        hover == Some(Hit::BtnNew),
        false,
        false,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_edit_toggle_rect(),
        if is_editing { "Preview" } else { "Edit" },
        hover == Some(Hit::BtnEditToggle),
        is_editing,
        false,
    );

    // 3. Left Sidebar: Snippet List.
    draw_sidebar(surf, font, state, hover);

    // 4. Right Workspace: Editor Mode OR Expand & Copy Mode.
    if state.editor.is_some() {
        draw_editor_workspace(surf, font, state, hover);
    } else {
        draw_expand_workspace(surf, font, state, hover, clipboard_hint);
    }

    // 5. Bottom Status Bar.
    draw_status_bar(surf, font, state);
}

fn draw_search_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<Hit>,
) {
    let r = layout::search_rect();
    let focused = state.focus == FocusTarget::Search;
    let hovered = hover == Some(Hit::SearchBox);
    surf.fill_rounded_rect(r, 6, BG_INSET);
    surf.draw_rounded_outline(
        r,
        6,
        if focused {
            VIOLET_BRIGHT
        } else if hovered {
            SKY_BORDER
        } else {
            BORDER_CARD
        },
    );

    // Small magnifying lens glyph on left.
    let cx = r.left + 13;
    let cy = r.top + 14;
    let lens_col = if focused { VIOLET_BRIGHT } else { TEXT_MUTED };
    surf.fill_circle(cx, cy, 4, lens_col, r);
    surf.fill_circle(cx, cy, 2, BG_INSET, r);
    for d in 3..=6 {
        surf.put_rgb(cx + d - 1, cy + d - 1, lens_col);
    }

    let text_clip = Rect::new(r.left + 24, r.top + 2, r.right - 26, r.bottom - 2);
    let ty = r.top + (r.height() - FONT_H) / 2;
    if state.search.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            text_clip.left,
            ty,
            "Search :trigger, title, #tag...",
            TEXT_DIM,
            text_clip,
        );
    } else {
        let shown = layout::truncate_chars(&state.search, 24);
        surf.draw_text_8x16(font, text_clip.left, ty, &shown, TEXT_PRIMARY, None, text_clip);
        if focused {
            let caret_x = text_clip.left + (shown.chars().count() as i32) * FONT_W + 1;
            if caret_x < text_clip.right - 1 {
                surf.fill_rect(Rect::from_xywh(caret_x, r.top + 7, 2, 16), VIOLET_BRIGHT);
            }
        }
        // Clear `x` button
        let cr = layout::search_clear_rect();
        let chov = hover == Some(Hit::SearchClear);
        surf.fill_rounded_rect(cr, 4, if chov { ROSE_BG } else { BG_CARD_HEADER });
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            cr.left + 6,
            cr.top + (cr.height() - FONT_H) / 2,
            "x",
            if chov { ROSE_TEXT } else { TEXT_MUTED },
            cr,
        );
    }
    if state.search.is_empty() && focused {
        surf.fill_rect(Rect::from_xywh(text_clip.left, r.top + 7, 2, 16), VIOLET_BRIGHT);
    }
}

fn draw_filter_tabs(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<Hit>,
) {
    for (i, &tab) in FilterCategory::TABS.iter().enumerate() {
        let r = layout::filter_tab_rect(i);
        let active = state.filter == tab;
        let hovered = hover == Some(Hit::FilterTab(tab));
        let (bg, border, fg) = if active {
            match tab {
                FilterCategory::Shell => (EMERALD_BG, EMERALD_BORDER, EMERALD_TEXT),
                FilterCategory::Email => (SKY_BG, SKY_BORDER, SKY_TEXT),
                FilterCategory::Code => (AMBER_BG, AMBER_BORDER, AMBER_TEXT),
                FilterCategory::Favorites => (AMBER_BG, AMBER_BORDER, AMBER_TEXT),
                _ => (VIOLET_BG, VIOLET_BRIGHT, VIOLET_LIGHT),
            }
        } else if hovered {
            (ROW_HOVER, BORDER_CARD, TEXT_PRIMARY)
        } else {
            (BG_CARD, BORDER_SUBTLE, TEXT_MUTED)
        };
        surf.fill_rounded_rect(r, 6, bg);
        surf.draw_rounded_outline(r, 6, border);

        let count = state.count_for_filter(tab);
        let label = if tab == FilterCategory::All || tab == FilterCategory::Favorites {
            format!("{} {}", tab.label(), count)
        } else {
            String::from(tab.label())
        };
        let weight = if active { Weight::Bold } else { Weight::Regular };
        let tw = fonts::text_width(weight, 12, &label);
        let tx = r.left + ((r.width() - tw) / 2).max(3);
        let ty = r.top + (r.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, weight, 12, tx, ty, &label, fg, r);
    }
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<Hit>,
) {
    let panel = layout::sidebar_panel_rect();
    surf.fill_rounded_rect(panel, 8, BG_CARD);
    surf.draw_rounded_outline(panel, 8, BORDER_SUBTLE);

    // Header row inside sidebar.
    let ids = state.filtered_ids();
    let header_label = format!("SNIPPETS ({})", ids.len());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        panel.left + 10,
        panel.top + 8,
        &header_label,
        TEXT_MUTED,
        panel,
    );

    // Sort toggle pill.
    let sr = layout::sort_toggle_rect();
    let shov = hover == Some(Hit::SortToggle);
    surf.fill_rounded_rect(sr, 5, if shov { ROW_HOVER } else { BG_INSET });
    surf.draw_rounded_outline(sr, 5, if shov { SKY_BORDER } else { BORDER_SUBTLE });
    let sort_txt = state.sort.label();
    let stw = fonts::text_width(Weight::Regular, 12, sort_txt);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sr.left + ((sr.width() - stw) / 2).max(2),
        sr.top + (sr.height() - FONT_H) / 2,
        sort_txt,
        SKY_TEXT,
        sr,
    );

    // Snippet list rows.
    if ids.is_empty() {
        let empty_clip = Rect::from_xywh(panel.left + 14, panel.top + 56, panel.width() - 28, 60);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            14,
            empty_clip.left,
            empty_clip.top,
            "No matching snippets",
            TEXT_MUTED,
            empty_clip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            empty_clip.left,
            empty_clip.top + 22,
            "Clear search or click + New",
            TEXT_DIM,
            empty_clip,
        );
    } else {
        for slot in 0..SIDEBAR_ROWS {
            let idx = state.list_scroll + slot;
            let Some(&id) = ids.get(idx) else {
                break;
            };
            let Some(snip) = state.snippets.iter().find(|s| s.id == id) else {
                continue;
            };
            let r = layout::snippet_row_rect(slot);
            let selected = snip.id == state.selected_id;
            let hovered = hover == Some(Hit::SnippetRow(slot));
            draw_snippet_row(surf, font, snip, r, selected, hovered);
        }
    }

    // Bottom Pager Bar.
    let prev_r = layout::page_prev_rect();
    let next_r = layout::page_next_rect();
    let can_prev = state.list_scroll > 0;
    let can_next = state.list_scroll + SIDEBAR_ROWS < ids.len();

    draw_pager_btn(surf, font, prev_r, "< Prev", can_prev, hover == Some(Hit::PagePrev));
    draw_pager_btn(surf, font, next_r, "Next >", can_next, hover == Some(Hit::PageNext));

    let range_txt = if ids.is_empty() {
        String::from("0 / 0")
    } else {
        let start = state.list_scroll + 1;
        let end = (state.list_scroll + SIDEBAR_ROWS).min(ids.len());
        format!("{}-{} / {}", start, end, ids.len())
    };
    let rw = fonts::text_width(Weight::Regular, 12, &range_txt);
    let center_clip = Rect::new(prev_r.right + 4, prev_r.top, next_r.left - 4, prev_r.bottom);
    let rx = center_clip.left + ((center_clip.width() - rw) / 2).max(0);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        rx,
        prev_r.top + (prev_r.height() - FONT_H) / 2,
        &range_txt,
        TEXT_MUTED,
        center_clip,
    );
}

fn draw_pager_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    enabled: bool,
    hovered: bool,
) {
    let bg = if enabled && hovered {
        ROW_HOVER
    } else if enabled {
        BG_INSET
    } else {
        BG_CARD
    };
    let border = if enabled && hovered {
        SKY_BORDER
    } else {
        BORDER_SUBTLE
    };
    let fg = if enabled { TEXT_BODY } else { TEXT_DIM };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    let tw = fonts::text_width(Weight::Regular, 12, label);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        rect.left + ((rect.width() - tw) / 2).max(2),
        rect.top + (rect.height() - FONT_H) / 2,
        label,
        fg,
        rect,
    );
}

fn draw_snippet_row(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    snip: &Snippet,
    r: Rect,
    selected: bool,
    hovered: bool,
) {
    let bg = if selected {
        ROW_SELECTED
    } else if hovered {
        ROW_HOVER
    } else {
        ROW_IDLE
    };
    let border = if selected {
        VIOLET_BORDER
    } else if hovered {
        BORDER_CARD
    } else {
        Color::rgb(31, 42, 66)
    };
    surf.fill_rounded_rect(r, 7, bg);
    surf.draw_rounded_outline(r, 7, border);

    // Active vertical violet indicator stripe.
    if selected {
        surf.fill_rounded_rect(Rect::from_xywh(r.left + 2, r.top + 8, 3, r.height() - 16), 1, VIOLET_BRIGHT);
    }

    // Line 1: Snippet Title + Pin star glyph.
    let title_clip = Rect::new(r.left + 10, r.top + 6, r.right - 24, r.top + 26);
    let title = layout::truncate_chars(&snip.title, 25);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        title_clip.left,
        r.top + 8,
        &title,
        if selected { TEXT_PRIMARY } else { TEXT_BODY },
        title_clip,
    );
    if snip.favorite {
        draw_star_glyph(surf, r.right - 13, r.top + 16, true, r);
    }

    // Line 2: Trigger pill + category dot + var count + uses.
    let trig_x = draw_pill(
        surf,
        font,
        r.left + 10,
        r.top + 32,
        20,
        &snip.trigger,
        VIOLET_BG,
        if selected { VIOLET_BRIGHT } else { Color::rgb(96, 62, 168) },
        VIOLET_LIGHT,
        12,
    );

    let (_, cat_border, cat_fg) = category_colors(snip.category);
    surf.fill_circle(trig_x + 10, r.top + 42, 3, cat_border, r);
    let cat_clip = Rect::new(trig_x + 17, r.top + 32, r.right - 56, r.bottom - 4);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        cat_clip.left,
        r.top + 34,
        snip.category.label(),
        cat_fg,
        cat_clip,
    );

    let vcount = extract_variables(&snip.body).len();
    let meta = format!("{}v {}x", vcount, snip.use_count);
    let mw = fonts::text_width(Weight::Regular, 12, &meta);
    let meta_clip = Rect::new(r.right - mw - 10, r.top + 32, r.right - 6, r.bottom - 4);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        meta_clip.left,
        r.top + 34,
        &meta,
        TEXT_DIM,
        meta_clip,
    );
}

fn draw_expand_workspace(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<Hit>,
    clipboard_hint: Option<&str>,
) {
    let Some(snip) = state.selected_snippet() else {
        let ws = layout::workspace_rect();
        surf.fill_rounded_rect(ws, 8, BG_CARD);
        surf.draw_rounded_outline(ws, 8, BORDER_SUBTLE);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            16,
            ws.left + 24,
            ws.top + 28,
            "No snippet selected",
            TEXT_MUTED,
            ws,
        );
        return;
    };

    // --- 1. Header Card ---
    let hc = layout::header_card_rect();
    surf.fill_rounded_rect(hc, 8, BG_CARD);
    surf.draw_rounded_outline(hc, 8, BORDER_SUBTLE);

    let title_clip = Rect::new(hc.left + 14, hc.top + 8, layout::btn_pin_rect().left - 8, hc.top + 32);
    let title = layout::truncate_chars(&snip.title, 30);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        16,
        title_clip.left,
        hc.top + 10,
        &title,
        TEXT_PRIMARY,
        title_clip,
    );

    let mut x = draw_pill(
        surf,
        font,
        hc.left + 14,
        hc.top + 34,
        21,
        &snip.trigger,
        VIOLET_BG,
        VIOLET_BORDER,
        VIOLET_LIGHT,
        12,
    ) + 6;
    let (cbg, cbd, cfg) = category_colors(snip.category);
    x = draw_pill(surf, font, x, hc.top + 34, 21, snip.category.label(), cbg, cbd, cfg, 12) + 8;

    let tags_clip = Rect::new(x, hc.top + 34, layout::btn_pin_rect().left - 8, hc.bottom - 4);
    if !snip.tags.is_empty() {
        let mut tag_str = String::new();
        for (i, t) in snip.tags.iter().take(3).enumerate() {
            if i > 0 {
                tag_str.push(' ');
            }
            tag_str.push('#');
            tag_str.push_str(t);
        }
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            tags_clip.left,
            hc.top + 37,
            &tag_str,
            TEXT_MUTED,
            tags_clip,
        );
    }

    // Header Action Buttons: Pin, Dup, Del, Copy Result
    draw_action_btn(
        surf,
        font,
        layout::btn_pin_rect(),
        if snip.favorite { "Unpin" } else { "Pin" },
        hover == Some(Hit::BtnPin),
        false,
        false,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_dup_rect(),
        "Dup",
        hover == Some(Hit::BtnDuplicate),
        false,
        false,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_del_rect(),
        "Del",
        hover == Some(Hit::BtnDelete),
        false,
        true,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_copy_expanded_rect(),
        "Copy Result",
        hover == Some(Hit::BtnCopyExpanded),
        true,
        false,
    );

    let (_expanded, segs, stats) = state.expand_selected(clipboard_hint);

    // --- 2. Live Variables Card ---
    let vc = layout::vars_card_rect();
    surf.fill_rounded_rect(vc, 8, BG_CARD);
    surf.draw_rounded_outline(vc, 8, BORDER_SUBTLE);
    surf.fill_rect(Rect::new(vc.left + 1, vc.top + 26, vc.right - 1, vc.top + 27), BORDER_SUBTLE);

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        vc.left + 12,
        vc.top + 6,
        "LIVE {{VARIABLES}}",
        VIOLET_BRIGHT,
        vc,
    );
    let vbadge = if state.var_specs.len() > MAX_VISIBLE_VARS {
        format!(
            "{}/{} filled (+{} more)",
            stats.vars_filled,
            stats.vars_total,
            state.var_specs.len() - MAX_VISIBLE_VARS
        )
    } else {
        format!(
            "{}/{} filled · Tab to cycle",
            stats.vars_filled, stats.vars_total
        )
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        vc.left + 148,
        vc.top + 6,
        &vbadge,
        TEXT_MUTED,
        vc,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_paste_clip_rect(),
        "Paste Clip",
        hover == Some(Hit::BtnPasteClip),
        false,
        false,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_reset_vars_rect(),
        "Reset Vars",
        hover == Some(Hit::BtnResetVars),
        false,
        false,
    );

    if state.var_specs.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            14,
            vc.left + 16,
            vc.top + 58,
            "Static snippet — no {{variables}} to fill. Click Copy Result or press Enter.",
            TEXT_MUTED,
            vc,
        );
    } else {
        let count = state.var_specs.len().min(MAX_VISIBLE_VARS);
        for i in 0..count {
            let spec = &state.var_specs[i];
            let val = state.var_values.get(i).map(|s| s.as_str()).unwrap_or("");
            let pristine = state.var_pristine.get(i).copied().unwrap_or(false);
            let focused = state.focus == FocusTarget::VarInput(i);
            let hovered = hover == Some(Hit::VarField(i));

            let (lx, ly) = layout::var_label_pos(i);
            let lbl = format!("{{{{{}}}}}", spec.name);
            let lbl_clip = Rect::from_xywh(lx, ly, 248, 16);
            let end_x = fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                lx,
                ly,
                &lbl,
                if focused { VIOLET_LIGHT } else { SKY_TEXT },
                lbl_clip,
            );
            let hint = if !pristine {
                "edited"
            } else if !spec.default_val.is_empty() {
                "default"
            } else {
                "required"
            };
            let hint_col = if !pristine {
                EMERALD_TEXT
            } else if !spec.default_val.is_empty() {
                TEXT_DIM
            } else {
                AMBER_TEXT
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                end_x + 8,
                ly,
                hint,
                hint_col,
                lbl_clip,
            );

            let fr = layout::var_field_rect(i);
            surf.fill_rounded_rect(fr, 5, BG_INSET);
            surf.draw_rounded_outline(
                fr,
                5,
                if focused {
                    VIOLET_BRIGHT
                } else if hovered {
                    SKY_BORDER
                } else {
                    BORDER_CARD
                },
            );

            let inner = Rect::new(fr.left + 7, fr.top + 2, fr.right - 7, fr.bottom - 2);
            let ty = fr.top + (fr.height() - FONT_H) / 2;
            let shown = layout::truncate_chars(val, 29);
            if focused && pristine && !shown.is_empty() {
                // Visual replace-on-first-type selection highlight.
                let sel_w = ((shown.chars().count() as i32) * FONT_W + 4).min(inner.width());
                surf.fill_rounded_rect(
                    Rect::from_xywh(inner.left - 2, fr.top + 4, sel_w, fr.height() - 8),
                    3,
                    SELECT_BG,
                );
            }
            if shown.is_empty() {
                let ph = if spec.name == "clip" {
                    "<reads clipboard>"
                } else {
                    "Type value..."
                };
                fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, ty, ph, TEXT_DIM, inner);
            } else {
                surf.draw_text_8x16(font, inner.left, ty, &shown, TEXT_PRIMARY, None, inner);
            }
            if focused && (!pristine || shown.is_empty()) {
                let cx = inner.left + (shown.chars().count() as i32) * FONT_W + 1;
                if cx < inner.right - 1 {
                    surf.fill_rect(Rect::from_xywh(cx, fr.top + 5, 2, 14), VIOLET_BRIGHT);
                }
            }
        }
    }

    // --- 3. Template Source Card (syntax-highlighted `{{tokens}}`) ---
    let tc = layout::template_card_rect();
    surf.fill_rounded_rect(tc, 8, BG_CARD);
    surf.draw_rounded_outline(
        tc,
        8,
        if hover == Some(Hit::TemplateArea) {
            VIOLET_BORDER
        } else {
            BORDER_SUBTLE
        },
    );
    surf.fill_rect(Rect::new(tc.left + 1, tc.top + 25, tc.right - 1, tc.top + 26), BORDER_SUBTLE);

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        tc.left + 12,
        tc.top + 5,
        "TEMPLATE SOURCE",
        TEXT_MUTED,
        tc,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        tc.left + 140,
        tc.top + 5,
        "Click to edit · Highlighted {{tokens}}",
        TEXT_DIM,
        tc,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_copy_raw_rect(),
        "Copy Raw",
        hover == Some(Hit::BtnCopyRaw),
        false,
        false,
    );

    let tb = layout::template_body_rect();
    surf.fill_rounded_rect(tb, 5, BG_CODE_WELL);
    draw_highlighted_template(surf, font, &snip.body, tb);

    // --- 4. Live Expanded Output Card ---
    let pc = layout::preview_card_rect();
    surf.fill_rounded_rect(pc, 8, BG_CARD);
    surf.draw_rounded_outline(pc, 8, Color::rgb(38, 86, 78));
    surf.fill_rect(Rect::new(pc.left + 1, pc.top + 25, pc.right - 1, pc.top + 26), BORDER_SUBTLE);

    surf.fill_circle(pc.left + 14, pc.top + 13, 4, EMERALD_BORDER, pc);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        pc.left + 24,
        pc.top + 6,
        "LIVE EXPANDED OUTPUT",
        EMERALD_TEXT,
        pc,
    );

    let stats_str = format!(
        "{} chars · {} words · {} lines",
        stats.chars, stats.words, stats.lines
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        pc.left + 188,
        pc.top + 6,
        &stats_str,
        TEXT_MUTED,
        pc,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_export_txt_rect(),
        "Save .txt",
        hover == Some(Hit::BtnExportTxt),
        false,
        false,
    );

    let pb = layout::preview_body_rect();
    surf.fill_rounded_rect(pb, 5, BG_CODE_WELL);
    surf.draw_rounded_outline(pb, 5, Color::rgb(24, 62, 56));
    draw_expanded_preview(surf, font, &segs, pb);
}

fn draw_overflow_badge(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, area: Rect) {
    let badge = Rect::from_xywh(area.right - 34, area.bottom - 18, 30, 15);
    surf.fill_rounded_rect(badge, 4, BG_CARD_HEADER);
    surf.draw_rounded_outline(badge, 4, BORDER_CARD);
    surf.draw_text_8x16(font, badge.left + 3, badge.top - 1, "...", TEXT_MUTED, None, badge);
}

fn draw_highlighted_template(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    body: &str,
    area: Rect,
) {
    let segs = parse_template(body);
    let pad_x = area.left + 8;
    let max_x = area.right - 8;
    let line_w = (max_x - pad_x).max(FONT_W);
    let mut x = pad_x;
    let mut y = area.top + 4;
    let line_h = 18;
    let max_y = area.bottom - 16;
    let mut soft_wrapped = false;
    let mut overflowed = false;

    'outer: for seg in segs {
        match seg {
            TemplateSegment::Literal(lit) => {
                let chars: Vec<char> = lit.chars().collect();
                let mut i = 0usize;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == '\n' {
                        x = pad_x;
                        y += line_h;
                        soft_wrapped = false;
                        i += 1;
                        if y > max_y {
                            if i < chars.len() {
                                overflowed = true;
                            }
                            break 'outer;
                        }
                        continue;
                    }
                    if ch == ' ' || ch == '\t' {
                        i += 1;
                        if x == pad_x && soft_wrapped {
                            continue;
                        }
                        if x + FONT_W > max_x {
                            x = pad_x;
                            y += line_h;
                            soft_wrapped = true;
                            if y > max_y {
                                overflowed = true;
                                break 'outer;
                            }
                        } else {
                            x += FONT_W;
                        }
                        continue;
                    }
                    // Collect a contiguous non-whitespace word.
                    let start = i;
                    while i < chars.len()
                        && chars[i] != ' '
                        && chars[i] != '\t'
                        && chars[i] != '\n'
                    {
                        i += 1;
                    }
                    let word = &chars[start..i];
                    let word_w = (word.len() as i32) * FONT_W;
                    if x > pad_x && x + word_w > max_x && word_w <= line_w {
                        x = pad_x;
                        y += line_h;
                        if y > max_y {
                            overflowed = true;
                            break 'outer;
                        }
                    }
                    for &wc in word {
                        if x + FONT_W > max_x {
                            x = pad_x;
                            y += line_h;
                            if y > max_y {
                                overflowed = true;
                                break 'outer;
                            }
                        }
                        let mut buf = [0u8; 4];
                        let s = wc.encode_utf8(&mut buf);
                        surf.draw_text_8x16(font, x, y, s, TEXT_BODY, None, area);
                        x += FONT_W;
                        soft_wrapped = false;
                    }
                }
            }
            TemplateSegment::Variable { raw, .. } => {
                let w = (raw.chars().count() as i32) * FONT_W + 4;
                if x + w > max_x && x > pad_x {
                    x = pad_x;
                    y += line_h;
                    if y > max_y {
                        overflowed = true;
                        break 'outer;
                    }
                }
                if y > max_y {
                    overflowed = true;
                    break 'outer;
                }
                let pill = Rect::from_xywh(x, y, w.min(max_x - x), 16);
                surf.fill_rounded_rect(pill, 4, VIOLET_BG);
                surf.draw_rounded_outline(pill, 4, VIOLET_BORDER);
                surf.draw_text_8x16(font, x + 2, y, &raw, VIOLET_LIGHT, None, pill);
                x += w + 1;
                soft_wrapped = false;
            }
        }
    }
    if overflowed {
        draw_overflow_badge(surf, font, area);
    }
}

fn draw_expanded_preview(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    segs: &[ExpandedSegment],
    area: Rect,
) {
    // Flatten into (char, style) so word-aware wrapping keeps attached punctuation
    // and compound tokens (e.g. `compose.production.yml`, `cases.`) unbroken.
    // style: 0 = literal, 1 = substituted value, 2 = unfilled placeholder
    let mut styled: Vec<(char, u8)> = Vec::new();
    for seg in segs {
        match seg {
            ExpandedSegment::Literal(lit) => {
                for ch in lit.chars() {
                    styled.push((ch, 0));
                }
            }
            ExpandedSegment::Substituted {
                value,
                is_placeholder,
                ..
            } => {
                let st = if *is_placeholder { 2 } else { 1 };
                for ch in value.chars() {
                    styled.push((ch, st));
                }
            }
        }
    }

    let pad_x = area.left + 8;
    let max_x = area.right - 8;
    let line_w = (max_x - pad_x).max(FONT_W);
    let mut x = pad_x;
    let mut y = area.top + 5;
    let line_h = 18;
    let max_y = area.bottom - 16;
    let mut soft_wrapped = false;
    let mut overflowed = false;

    let mut i = 0usize;
    while i < styled.len() {
        let (ch, st) = styled[i];
        if ch == '\n' {
            x = pad_x;
            y += line_h;
            soft_wrapped = false;
            i += 1;
            if y > max_y {
                if i < styled.len() {
                    overflowed = true;
                }
                break;
            }
            continue;
        }
        if ch == ' ' || ch == '\t' {
            i += 1;
            if x == pad_x && soft_wrapped {
                continue;
            }
            if x + FONT_W > max_x {
                x = pad_x;
                y += line_h;
                soft_wrapped = true;
                if y > max_y {
                    overflowed = true;
                    break;
                }
            } else {
                if st != 0 {
                    let bg = if st == 2 { AMBER_BG } else { EMERALD_BG };
                    let cell = Rect::from_xywh(x, y, FONT_W, 16);
                    surf.fill_rect(cell.intersect(area), bg);
                }
                x += FONT_W;
            }
            continue;
        }
        let start = i;
        while i < styled.len()
            && styled[i].0 != ' '
            && styled[i].0 != '\t'
            && styled[i].0 != '\n'
        {
            i += 1;
        }
        let word = &styled[start..i];
        let word_w = (word.len() as i32) * FONT_W;
        if x > pad_x && x + word_w > max_x && word_w <= line_w {
            x = pad_x;
            y += line_h;
            if y > max_y {
                overflowed = true;
                break;
            }
        }
        for &(wc, wst) in word {
            if x + FONT_W > max_x {
                x = pad_x;
                y += line_h;
                if y > max_y {
                    overflowed = true;
                    break;
                }
            }
            let fg = match wst {
                1 => {
                    let cell = Rect::from_xywh(x, y, FONT_W, 16);
                    surf.fill_rect(cell.intersect(area), EMERALD_BG);
                    EMERALD_TEXT
                }
                2 => {
                    let cell = Rect::from_xywh(x, y, FONT_W, 16);
                    surf.fill_rect(cell.intersect(area), AMBER_BG);
                    AMBER_TEXT
                }
                _ => TEXT_PRIMARY,
            };
            let mut buf = [0u8; 4];
            let s = wc.encode_utf8(&mut buf);
            surf.draw_text_8x16(font, x, y, s, fg, None, area);
            x += FONT_W;
            soft_wrapped = false;
        }
        if overflowed {
            break;
        }
    }
    if overflowed {
        draw_overflow_badge(surf, font, area);
    }
}

fn draw_editor_workspace(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    hover: Option<Hit>,
) {
    let Some(ed) = state.editor.as_ref() else {
        return;
    };
    let ws = layout::workspace_rect();
    surf.fill_rounded_rect(ws, 8, BG_CARD);
    surf.draw_rounded_outline(ws, 8, VIOLET_BORDER);
    surf.fill_rect(Rect::new(ws.left + 1, ws.top + 44, ws.right - 1, ws.top + 45), BORDER_SUBTLE);

    let heading = if ed.editing_id.is_some() {
        "EDIT SNIPPET TEMPLATE"
    } else {
        "CREATE NEW SNIPPET"
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        16,
        ws.left + 14,
        ws.top + 14,
        heading,
        VIOLET_LIGHT,
        ws,
    );

    draw_action_btn(
        surf,
        font,
        layout::edit_cancel_rect(),
        "Cancel",
        hover == Some(Hit::EditCancel),
        false,
        false,
    );
    draw_action_btn(
        surf,
        font,
        layout::edit_save_rect(),
        "Save Ctrl+S",
        hover == Some(Hit::EditSave),
        true,
        false,
    );

    // Title & Trigger inputs
    fonts::draw_text(surf, font, Weight::Bold, 12, 282, 129, "Title", TEXT_MUTED, ws);
    draw_mono_field(
        surf,
        font,
        layout::edit_title_rect(),
        &ed.title,
        "e.g. Deploy Checklist",
        state.focus == FocusTarget::EditTitle,
        hover == Some(Hit::EditTitleField),
    );

    fonts::draw_text(surf, font, Weight::Bold, 12, 630, 129, "Trigger Keyword", TEXT_MUTED, ws);
    draw_mono_field(
        surf,
        font,
        layout::edit_trigger_rect(),
        &ed.trigger,
        ":deploy",
        state.focus == FocusTarget::EditTrigger,
        hover == Some(Hit::EditTriggerField),
    );

    // Category selector pills & Tags input
    fonts::draw_text(surf, font, Weight::Bold, 12, 282, 181, "Category", TEXT_MUTED, ws);
    for (i, &cat) in Category::ALL.iter().enumerate() {
        let cr = layout::edit_cat_rect(i);
        let active = ed.category == cat;
        let hovered = hover == Some(Hit::EditCat(cat));
        let (cbg, cbd, cfg) = category_colors(cat);
        surf.fill_rounded_rect(cr, 6, if active { cbg } else if hovered { ROW_HOVER } else { BG_INSET });
        surf.draw_rounded_outline(cr, 6, if active { cbd } else { BORDER_SUBTLE });
        let tw = fonts::text_width(Weight::Bold, 12, cat.label());
        fonts::draw_text(
            surf,
            font,
            if active { Weight::Bold } else { Weight::Regular },
            12,
            cr.left + ((cr.width() - tw) / 2).max(2),
            cr.top + (cr.height() - FONT_H) / 2,
            cat.label(),
            if active { cfg } else { TEXT_MUTED },
            cr,
        );
    }

    fonts::draw_text(surf, font, Weight::Bold, 12, 546, 181, "Tags (comma-separated)", TEXT_MUTED, ws);
    draw_mono_field(
        surf,
        font,
        layout::edit_tags_rect(),
        &ed.tags_text,
        "ai, shell, ops",
        state.focus == FocusTarget::EditTags,
        hover == Some(Hit::EditTagsField),
    );

    // Body editor + Insert {{var}} helper
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        282,
        236,
        "Template Body  (use {{name=default}} for dynamic placeholders)",
        SKY_TEXT,
        ws,
    );
    draw_action_btn(
        surf,
        font,
        layout::edit_insert_var_rect(),
        "+ {{var}}",
        hover == Some(Hit::EditInsertVar),
        false,
        false,
    );

    let br = layout::edit_body_rect();
    let bfocus = state.focus == FocusTarget::EditBody;
    surf.fill_rounded_rect(br, 6, BG_CODE_WELL);
    surf.draw_rounded_outline(br, 6, if bfocus { VIOLET_BRIGHT } else { BORDER_CARD });

    let all_lines = layout::wrap_mono_lines(&ed.body, 58, 0);
    let visible_start = all_lines.len().saturating_sub(11);
    let lines = &all_lines[visible_start..];
    let gutter_w = 26;
    surf.fill_rect(Rect::new(br.left + 1, br.top + 1, br.left + gutter_w, br.bottom - 1), BG_INSET);
    surf.fill_rect(Rect::new(br.left + gutter_w, br.top + 1, br.left + gutter_w + 1, br.bottom - 1), BORDER_SUBTLE);

    let text_clip = Rect::new(br.left + gutter_w + 6, br.top + 6, br.right - 6, br.bottom - 6);
    for (idx, line) in lines.iter().enumerate() {
        let ly = br.top + 7 + (idx as i32) * 17;
        let ln_str = format!("{:>2}", visible_start + idx + 1);
        surf.draw_text_8x16(font, br.left + 4, ly, &ln_str, TEXT_DIM, None, br);
        surf.draw_text_8x16(font, text_clip.left, ly, line, TEXT_PRIMARY, None, text_clip);
    }
    if bfocus {
        let last_idx = lines.len().saturating_sub(1);
        let last_cols = lines.last().map(|l| l.chars().count()).unwrap_or(0);
        let cx = text_clip.left + (last_cols as i32) * FONT_W + 1;
        let cy = br.top + 7 + (last_idx as i32) * 17;
        if cx < text_clip.right && cy + 15 < br.bottom {
            surf.fill_rect(Rect::from_xywh(cx, cy, 2, 15), VIOLET_BRIGHT);
        }
    }

    // Live detected variable chips bar at bottom of editor
    let detected = extract_variables(&ed.body);
    let bar_y = 472;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        282,
        bar_y,
        "Detected variables:",
        TEXT_MUTED,
        ws,
    );
    let mut cx = 282;
    let chip_y = bar_y + 18;
    if detected.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            cx,
            chip_y + 2,
            "None yet — type {{name=default}} or click + {{var}}",
            TEXT_DIM,
            ws,
        );
    } else {
        for v in detected.iter().take(6) {
            let txt = if v.default_val.is_empty() {
                format!("{{{{{}}}}}", v.name)
            } else {
                format!("{{{{{}={}}}}}", v.name, layout::truncate_chars(&v.default_val, 10))
            };
            let next_x = draw_pill(surf, font, cx, chip_y, 22, &txt, VIOLET_BG, VIOLET_BORDER, VIOLET_LIGHT, 12);
            cx = next_x + 6;
            if cx > ws.right - 80 {
                break;
            }
        }
    }
}

fn draw_mono_field(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    hovered: bool,
) {
    surf.fill_rounded_rect(r, 6, BG_INSET);
    surf.draw_rounded_outline(
        r,
        6,
        if focused {
            VIOLET_BRIGHT
        } else if hovered {
            SKY_BORDER
        } else {
            BORDER_CARD
        },
    );
    let inner = Rect::new(r.left + 8, r.top + 2, r.right - 8, r.bottom - 2);
    let ty = r.top + (r.height() - FONT_H) / 2;
    let max_chars = ((inner.width() / FONT_W).max(4) as usize).saturating_sub(1);
    if text.is_empty() {
        fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, ty, placeholder, TEXT_DIM, inner);
        if focused {
            surf.fill_rect(Rect::from_xywh(inner.left, r.top + 6, 2, 15), VIOLET_BRIGHT);
        }
    } else {
        let shown = layout::truncate_chars(text, max_chars);
        surf.draw_text_8x16(font, inner.left, ty, &shown, TEXT_PRIMARY, None, inner);
        if focused {
            let cx = inner.left + (shown.chars().count() as i32) * FONT_W + 1;
            if cx < inner.right {
                surf.fill_rect(Rect::from_xywh(cx, r.top + 6, 2, 15), VIOLET_BRIGHT);
            }
        }
    }
}

fn draw_status_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let sb = layout::status_bar_rect();
    surf.fill_rect(sb, BG_CARD_HEADER);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), BORDER_SUBTLE);

    let dot_col = match state.status_kind {
        StatusKind::Success => EMERALD_BORDER,
        StatusKind::Info => SKY_BORDER,
        StatusKind::Warning => AMBER_BORDER,
    };
    surf.fill_circle(sb.left + 14, sb.top + 14, 4, dot_col, sb);

    let hints = if state.editor.is_some() {
        "Tab:Field  Ctrl+S:Save  Ctrl+V:Paste  Esc:Cancel"
    } else {
        "Tab:Var  Ctrl+C:Copy  Ctrl+F:Find  Ctrl+N:New  Ctrl+E:Edit"
    };
    let hw = fonts::text_width(Weight::Regular, 12, hints);
    let hint_x = (sb.right - hw - 10).max(sb.left + 320);

    let status_clip = Rect::new(sb.left + 24, sb.top + 3, hint_x - 10, sb.bottom - 2);
    let ty = sb.top + (sb.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        status_clip.left,
        ty,
        &state.status,
        TEXT_BODY,
        status_clip,
    );

    let hint_clip = Rect::new(hint_x, sb.top + 3, sb.right - 8, sb.bottom - 2);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        hint_x,
        ty,
        hints,
        TEXT_DIM,
        hint_clip,
    );
}
