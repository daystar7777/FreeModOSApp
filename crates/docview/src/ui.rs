//! Crisp zero-float integer `uitk` renderer for DocView Reader.
//!
//! Renders high-contrast dark-glass chrome, left Outline/Files/Bookmarks sidebar,
//! toolbar with live Search & Paper Light / Dark reading theme toggle, and a crisp
//! paper/dark page canvas with typography and search-match highlighting.

#![cfg(target_os = "none")]
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{
    fonts::{self, Weight},
    widgets,
};

use crate::{
    doc_parse::BlockKind,
    engine::{
        find_ci_ranges, HitTarget, Layout, ReaderEngine, SidebarTab, StatusKind,
        SIDEBAR_VISIBLE_ROWS, ZOOM_LEVELS,
    },
};

// Dark-glass chrome palette
const BG_TOOLBAR_TOP: Color = Color::rgb(22, 30, 46);
const BG_TOOLBAR_BOT: Color = Color::rgb(17, 24, 38);
const BG_SIDEBAR: Color = Color::rgb(16, 22, 35);
const BG_STATUS: Color = Color::rgb(14, 19, 30);
const BG_INSET: Color = Color::rgb(10, 15, 24);
const BG_ROW: Color = Color::rgb(22, 31, 48);
const BG_ROW_HOVER: Color = Color::rgb(31, 44, 68);
const BG_ROW_ACTIVE: Color = Color::rgb(34, 58, 92);

const BORDER_SUBTLE: Color = Color::rgb(42, 56, 82);
const BORDER_BRIGHT: Color = Color::rgb(74, 98, 138);
const ACCENT_AMBER: Color = Color::rgb(245, 158, 11);
const ACCENT_AMBER_DARK: Color = Color::rgb(180, 83, 9);
const ACCENT_SKY: Color = Color::rgb(56, 189, 248);
const ACCENT_EMERALD: Color = Color::rgb(52, 211, 153);
const ACCENT_WARN: Color = Color::rgb(251, 191, 36);

const TEXT_PRIMARY: Color = Color::rgb(241, 245, 251);
const TEXT_SECONDARY: Color = Color::rgb(184, 199, 220);
const TEXT_MUTED: Color = Color::rgb(128, 148, 178);

const BTN_TOP: Color = Color::rgb(36, 49, 73);
const BTN_BOT: Color = Color::rgb(27, 37, 56);
const BTN_HOVER_TOP: Color = Color::rgb(48, 66, 96);
const BTN_HOVER_BOT: Color = Color::rgb(36, 51, 76);
const BTN_PRESSED: Color = Color::rgb(22, 32, 49);
const BTN_DISABLED_TOP: Color = Color::rgb(23, 30, 44);
const BTN_DISABLED_BOT: Color = Color::rgb(19, 26, 38);

// Paper Light reading palette
const DESK_LIGHT_MODE: Color = Color::rgb(20, 27, 42);
const PAPER_BG: Color = Color::rgb(252, 251, 247);
const PAPER_BORDER: Color = Color::rgb(196, 206, 220);
const PAPER_RULE: Color = Color::rgb(218, 225, 235);
const PAPER_INK_H1: Color = Color::rgb(15, 23, 42);
const PAPER_INK_H2: Color = Color::rgb(30, 58, 138);
const PAPER_INK_H3: Color = Color::rgb(51, 65, 85);
const PAPER_INK_BODY: Color = Color::rgb(30, 41, 59);
const PAPER_INK_MUTED: Color = Color::rgb(100, 116, 139);
const PAPER_CODE_BG: Color = Color::rgb(241, 245, 249);
const PAPER_CODE_FG: Color = Color::rgb(30, 41, 59);
const PAPER_HIT_BG: Color = Color::rgb(254, 240, 138);
const PAPER_HIT_ACTIVE: Color = Color::rgb(251, 191, 36);

// Dark Slate reading palette
const DESK_DARK_MODE: Color = Color::rgb(11, 15, 25);
const DARK_CARD_BG: Color = Color::rgb(23, 31, 47);
const DARK_CARD_BORDER: Color = Color::rgb(54, 72, 102);
const DARK_RULE: Color = Color::rgb(46, 62, 88);
const DARK_INK_H1: Color = Color::rgb(248, 250, 252);
const DARK_INK_H2: Color = Color::rgb(125, 211, 252);
const DARK_INK_H3: Color = Color::rgb(196, 181, 253);
const DARK_INK_BODY: Color = Color::rgb(226, 232, 240);
const DARK_INK_MUTED: Color = Color::rgb(148, 163, 184);
const DARK_CODE_BG: Color = Color::rgb(13, 19, 31);
const DARK_CODE_FG: Color = Color::rgb(167, 243, 208);
const DARK_HIT_BG: Color = Color::rgb(113, 63, 18);
const DARK_HIT_ACTIVE: Color = Color::rgb(217, 119, 6);

#[derive(Clone, Copy)]
enum BtnStyle {
    Normal,
    ActiveAmber,
    ActiveSky,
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
        BtnStyle::Disabled => (BTN_DISABLED_TOP, BTN_DISABLED_BOT, Color::rgb(33, 44, 65), TEXT_MUTED),
        BtnStyle::ActiveAmber => (
            if hovered { Color::rgb(140, 82, 16) } else { Color::rgb(116, 67, 14) },
            Color::rgb(88, 50, 12),
            ACCENT_AMBER,
            Color::rgb(254, 243, 199),
        ),
        BtnStyle::ActiveSky => (
            if hovered { Color::rgb(38, 82, 134) } else { Color::rgb(28, 64, 108) },
            Color::rgb(22, 50, 86),
            ACCENT_SKY,
            TEXT_PRIMARY,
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

    let weight = if matches!(style, BtnStyle::ActiveAmber | BtnStyle::ActiveSky) {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let fitted = fit_text(weight, 12, label, rect.width() - 8);
    let tw = fonts::text_width(weight, 12, &fitted);
    let tx = rect.left + ((rect.width() - tw) / 2).max(4);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 3, rect.top + 1, rect.right - 3, rect.bottom - 1);
    fonts::draw_text(surf, font, weight, 12, tx, ty, &fitted, fg, clip);
}

fn draw_theme_toggle(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    paper_theme: bool,
    hovered: bool,
) {
    let r = 5;
    let (top, bot, border, fg) = if paper_theme {
        (
            if hovered { Color::rgb(248, 246, 238) } else { Color::rgb(240, 237, 228) },
            Color::rgb(225, 221, 210),
            ACCENT_AMBER,
            Color::rgb(25, 33, 50),
        )
    } else {
        (
            if hovered { BTN_HOVER_TOP } else { BTN_TOP },
            if hovered { BTN_HOVER_BOT } else { BTN_BOT },
            if hovered { ACCENT_SKY } else { BORDER_SUBTLE },
            TEXT_PRIMARY,
        )
    };
    surf.fill_rounded_vgrad(rect, r, top, bot);
    surf.draw_rounded_outline(rect, r, border);

    // Small check/mode badge on left
    let box_r = Rect::from_xywh(rect.left + 7, rect.top + 8, 12, 12);
    if paper_theme {
        surf.fill_rounded_rect(box_r, 3, ACCENT_AMBER_DARK);
        surf.fill_rect(Rect::from_xywh(box_r.left + 3, box_r.top + 3, 6, 6), PAPER_BG);
    } else {
        surf.fill_rounded_rect(box_r, 3, BG_INSET);
        surf.draw_rounded_outline(box_r, 3, TEXT_MUTED);
    }

    let lbl = if paper_theme { "Paper" } else { "Dark" };
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 22, rect.top + 1, rect.right - 4, rect.bottom - 1);
    fonts::draw_text(surf, font, Weight::Bold, 12, rect.left + 24, ty, lbl, fg, clip);
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    fg: Color,
) {
    surf.fill_rounded_rect(rect, 5, BG_INSET);
    surf.draw_rounded_outline(rect, 5, BORDER_SUBTLE);
    let fitted = fit_text(Weight::Bold, 12, text, rect.width() - 6);
    let tw = fonts::text_width(Weight::Bold, 12, &fitted);
    let tx = rect.left + ((rect.width() - tw) / 2).max(3);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 2, rect.top + 1, rect.right - 2, rect.bottom - 1);
    fonts::draw_text(surf, font, Weight::Bold, 12, tx, ty, &fitted, fg, clip);
}

fn draw_search_box(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &ReaderEngine, rect: Rect) {
    let border = if eng.search_focused {
        ACCENT_SKY
    } else if eng.hover == Some(HitTarget::SearchInput) {
        BORDER_BRIGHT
    } else {
        BORDER_SUBTLE
    };
    surf.fill_rounded_rect(rect, 5, BG_INSET);
    surf.draw_rounded_outline(rect, 5, border);

    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let clip = Rect::new(rect.left + 8, rect.top + 2, rect.right - 8, rect.bottom - 2);
    if eng.search_query.is_empty() && !eng.search_focused {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            rect.left + 8,
            ty,
            "Search (/ or Ctrl+F)",
            TEXT_MUTED,
            clip,
        );
    } else {
        let mut display = eng.search_query.clone();
        if eng.search_focused {
            display.push('|');
        }
        // Keep trailing end visible if query is long
        let max_w = rect.width() - 16;
        let mut shown = display.as_str();
        while !shown.is_empty() && fonts::text_width(Weight::Regular, 12, shown) > max_w {
            if let Some((next_idx, _)) = shown.char_indices().nth(1) {
                shown = &shown[next_idx..];
            } else {
                break;
            }
        }
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            rect.left + 8,
            ty,
            shown,
            TEXT_PRIMARY,
            clip,
        );
    }
}

fn paint_toolbar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &ReaderEngine, lay: &Layout) {
    surf.fill_vgrad_rect(lay.toolbar, BG_TOOLBAR_TOP, BG_TOOLBAR_BOT);
    surf.fill_rect(
        Rect::new(lay.toolbar.left, lay.toolbar.bottom - 1, lay.toolbar.right, lay.toolbar.bottom),
        BORDER_SUBTLE,
    );

    // Subtle toolbar dividers
    for &dx in &[83, 256, 384, 554] {
        surf.fill_rect(Rect::new(dx, 41, dx + 1, 63), BORDER_SUBTLE);
    }

    draw_btn(
        surf,
        font,
        lay.btn_outline,
        "Outline",
        if eng.sidebar_open { BtnStyle::ActiveSky } else { BtnStyle::Normal },
        eng.hover == Some(HitTarget::BtnToggleOutline),
        eng.pressed == Some(HitTarget::BtnToggleOutline),
    );

    draw_btn(
        surf,
        font,
        lay.btn_prev,
        "Prev",
        if eng.current_page > 0 { BtnStyle::Normal } else { BtnStyle::Disabled },
        eng.hover == Some(HitTarget::BtnPrevPage),
        eng.pressed == Some(HitTarget::BtnPrevPage),
    );

    let page_txt = format!("{} / {}", eng.current_page + 1, eng.page_count());
    draw_pill(surf, font, lay.page_badge, &page_txt, TEXT_PRIMARY);

    draw_btn(
        surf,
        font,
        lay.btn_next,
        "Next",
        if eng.current_page + 1 < eng.page_count() {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnNextPage),
        eng.pressed == Some(HitTarget::BtnNextPage),
    );

    draw_btn(
        surf,
        font,
        lay.btn_zoom_out,
        "-",
        if eng.zoom_idx > 0 { BtnStyle::Normal } else { BtnStyle::Disabled },
        eng.hover == Some(HitTarget::BtnZoomOut),
        eng.pressed == Some(HitTarget::BtnZoomOut),
    );

    let zoom_txt = format!("{}%", eng.zoom_pct());
    draw_pill(surf, font, lay.zoom_badge, &zoom_txt, ACCENT_SKY);

    draw_btn(
        surf,
        font,
        lay.btn_zoom_in,
        "+",
        if eng.zoom_idx + 1 < ZOOM_LEVELS.len() {
            BtnStyle::Normal
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnZoomIn),
        eng.pressed == Some(HitTarget::BtnZoomIn),
    );

    let is_bm = eng.is_current_page_bookmarked();
    draw_btn(
        surf,
        font,
        lay.btn_bookmark,
        if is_bm { "Saved *" } else { "Bookmark" },
        if is_bm { BtnStyle::ActiveAmber } else { BtnStyle::Normal },
        eng.hover == Some(HitTarget::BtnBookmark),
        eng.pressed == Some(HitTarget::BtnBookmark),
    );

    draw_theme_toggle(
        surf,
        font,
        lay.btn_theme,
        eng.paper_theme,
        eng.hover == Some(HitTarget::BtnTheme),
    );

    draw_search_box(surf, font, eng, lay.search_input);

    let cnt = eng.search_counter_text();
    let cnt_color = if eng.search_query.trim().is_empty() {
        TEXT_MUTED
    } else if eng.search_hits.is_empty() {
        Color::rgb(248, 113, 113)
    } else {
        ACCENT_EMERALD
    };
    draw_pill(surf, font, lay.search_badge, &cnt, cnt_color);

    draw_btn(
        surf,
        font,
        lay.btn_next_hit,
        "Next Hit",
        if !eng.search_hits.is_empty() {
            BtnStyle::ActiveAmber
        } else {
            BtnStyle::Disabled
        },
        eng.hover == Some(HitTarget::BtnNextHit),
        eng.pressed == Some(HitTarget::BtnNextHit),
    );
}

fn paint_sidebar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &ReaderEngine, lay: &Layout) {
    surf.fill_rect(lay.sidebar, BG_SIDEBAR);
    surf.fill_rect(
        Rect::new(lay.sidebar.right - 1, lay.sidebar.top, lay.sidebar.right, lay.sidebar.bottom),
        BORDER_SUBTLE,
    );

    // Mode tabs
    let tabs = [
        (lay.tab_outline, "Outline", SidebarTab::Outline, HitTarget::TabOutline),
        (lay.tab_files, "Files", SidebarTab::Files, HitTarget::TabFiles),
        (lay.tab_bookmarks, "Bookmarks", SidebarTab::Bookmarks, HitTarget::TabBookmarks),
    ];
    for (rect, label, tab, hit) in tabs {
        let active = eng.sidebar_tab == tab;
        draw_btn(
            surf,
            font,
            rect,
            label,
            if active { BtnStyle::ActiveAmber } else { BtnStyle::Normal },
            eng.hover == Some(hit),
            eng.pressed == Some(hit),
        );
    }

    // Sub-header
    let total = eng.sidebar_item_count();
    let sub_text = match eng.sidebar_tab {
        SidebarTab::Outline => format!("OUTLINE ({})", total),
        SidebarTab::Files => format!("/HOME ({})", total),
        SidebarTab::Bookmarks => format!("BOOKMARKS ({})", total),
    };
    let sub_clip = Rect::new(
        lay.sidebar_subhdr.left + 2,
        lay.sidebar_subhdr.top,
        if eng.sidebar_tab == SidebarTab::Files {
            lay.btn_refresh_files.left - 4
        } else {
            lay.sidebar_subhdr.right - 2
        },
        lay.sidebar_subhdr.bottom,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.sidebar_subhdr.left + 2,
        lay.sidebar_subhdr.top + 3,
        &sub_text,
        TEXT_MUTED,
        sub_clip,
    );

    if eng.sidebar_tab == SidebarTab::Files {
        draw_btn(
            surf,
            font,
            lay.btn_refresh_files,
            "Refresh",
            BtnStyle::Normal,
            eng.hover == Some(HitTarget::BtnRefreshFiles),
            eng.pressed == Some(HitTarget::BtnRefreshFiles),
        );
    }

    // Items list
    if total == 0 {
        let empty_msg = match eng.sidebar_tab {
            SidebarTab::Outline => "No headings found",
            SidebarTab::Files => "No files in /home",
            SidebarTab::Bookmarks => "No bookmarks yet (press B)",
        };
        let clip = Rect::new(
            lay.sidebar_list.left + 4,
            lay.sidebar_list.top + 10,
            lay.sidebar_list.right - 4,
            lay.sidebar_list.top + 48,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            lay.sidebar_list.left + 8,
            lay.sidebar_list.top + 16,
            empty_msg,
            TEXT_MUTED,
            clip,
        );
    } else {
        for vis in 0..SIDEBAR_VISIBLE_ROWS {
            let abs = eng.sidebar_scroll + vis;
            if abs >= total {
                break;
            }
            let row = lay.sidebar_row(vis);
            let hovered = eng.hover == Some(HitTarget::SidebarRow(vis));
            match eng.sidebar_tab {
                SidebarTab::Outline => {
                    if let Some(item) = eng.doc.outline.get(abs) {
                        let selected = item.page_index == eng.current_page;
                        let bg = if selected {
                            BG_ROW_ACTIVE
                        } else if hovered {
                            BG_ROW_HOVER
                        } else {
                            BG_ROW
                        };
                        surf.fill_rounded_rect(row, 4, bg);
                        if selected {
                            surf.fill_rect(
                                Rect::new(row.left, row.top + 4, row.left + 3, row.bottom - 4),
                                ACCENT_AMBER,
                            );
                        }
                        let indent = match item.level {
                            1 => 8,
                            2 => 16,
                            _ => 24,
                        };
                        let pg_str = format!("p.{}", item.page_index + 1);
                        let pg_w = fonts::text_width(Weight::Regular, 12, &pg_str);
                        let title_max = (row.width() - indent - pg_w - 14).max(40);
                        let w = if item.level == 1 { Weight::Bold } else { Weight::Regular };
                        let title = fit_text(w, 12, &item.title, title_max);
                        let ty = row.top + (row.height() - FONT_H) / 2;
                        let clip_t = Rect::new(row.left + indent, row.top + 2, row.right - pg_w - 10, row.bottom - 2);
                        fonts::draw_text(
                            surf,
                            font,
                            w,
                            12,
                            row.left + indent,
                            ty,
                            &title,
                            if selected { TEXT_PRIMARY } else { TEXT_SECONDARY },
                            clip_t,
                        );
                        let clip_p = Rect::new(row.right - pg_w - 8, row.top + 2, row.right - 4, row.bottom - 2);
                        fonts::draw_text(
                            surf,
                            font,
                            Weight::Regular,
                            12,
                            row.right - pg_w - 6,
                            ty,
                            &pg_str,
                            if selected { ACCENT_AMBER } else { TEXT_MUTED },
                            clip_p,
                        );
                    }
                }
                SidebarTab::Files => {
                    if let Some(f) = eng.files.get(abs) {
                        let selected = f.path == eng.doc.meta.source_path;
                        let bg = if selected {
                            BG_ROW_ACTIVE
                        } else if hovered {
                            BG_ROW_HOVER
                        } else {
                            BG_ROW
                        };
                        surf.fill_rounded_rect(row, 4, bg);
                        if selected {
                            surf.fill_rect(
                                Rect::new(row.left, row.top + 4, row.left + 3, row.bottom - 4),
                                ACCENT_SKY,
                            );
                        }
                        // Format tag pill
                        let tag_rect = Rect::from_xywh(row.left + 6, row.top + 7, 32, 18);
                        let tag_bg = match f.format {
                            crate::doc_parse::DocFormat::Pdf => Color::rgb(153, 27, 27),
                            crate::doc_parse::DocFormat::Markdown => Color::rgb(30, 64, 175),
                            crate::doc_parse::DocFormat::PlainText => Color::rgb(55, 65, 81),
                        };
                        surf.fill_rounded_rect(tag_rect, 3, tag_bg);
                        let tag_lbl = f.format.short_label();
                        let tag_tw = fonts::text_width(Weight::Bold, 12, tag_lbl);
                        fonts::draw_text(
                            surf,
                            font,
                            Weight::Bold,
                            12,
                            tag_rect.left + ((tag_rect.width() - tag_tw) / 2).max(1),
                            tag_rect.top + 1,
                            tag_lbl,
                            TEXT_PRIMARY,
                            tag_rect,
                        );

                        let name_x = row.left + 44;
                        let name_max = (row.right - name_x - 6).max(40);
                        let shown = fit_text(
                            if selected { Weight::Bold } else { Weight::Regular },
                            12,
                            &f.name,
                            name_max,
                        );
                        let ty = row.top + (row.height() - FONT_H) / 2;
                        let clip = Rect::new(name_x, row.top + 2, row.right - 4, row.bottom - 2);
                        fonts::draw_text(
                            surf,
                            font,
                            if selected { Weight::Bold } else { Weight::Regular },
                            12,
                            name_x,
                            ty,
                            &shown,
                            if selected { TEXT_PRIMARY } else { TEXT_SECONDARY },
                            clip,
                        );
                    }
                }
                SidebarTab::Bookmarks => {
                    let bms = eng.current_doc_bookmarks();
                    if let Some(bm) = bms.get(abs) {
                        let selected = bm.page_index == eng.current_page;
                        let bg = if selected {
                            BG_ROW_ACTIVE
                        } else if hovered {
                            BG_ROW_HOVER
                        } else {
                            BG_ROW
                        };
                        surf.fill_rounded_rect(row, 4, bg);
                        surf.fill_rect(
                            Rect::new(row.left, row.top + 4, row.left + 3, row.bottom - 4),
                            ACCENT_AMBER,
                        );
                        let max_w = row.width() - 16;
                        let shown = fit_text(Weight::Regular, 12, &bm.label, max_w);
                        let ty = row.top + (row.height() - FONT_H) / 2;
                        let clip = Rect::new(row.left + 8, row.top + 2, row.right - 6, row.bottom - 2);
                        fonts::draw_text(
                            surf,
                            font,
                            if selected { Weight::Bold } else { Weight::Regular },
                            12,
                            row.left + 8,
                            ty,
                            &shown,
                            TEXT_PRIMARY,
                            clip,
                        );
                    }
                }
            }
        }
    }

    // Sidebar footer scroll controls
    let max_off = total.saturating_sub(SIDEBAR_VISIBLE_ROWS);
    draw_btn(
        surf,
        font,
        lay.btn_sb_up,
        "Up",
        if eng.sidebar_scroll > 0 { BtnStyle::Normal } else { BtnStyle::Disabled },
        eng.hover == Some(HitTarget::BtnSidebarUp),
        eng.pressed == Some(HitTarget::BtnSidebarUp),
    );
    let range_txt = if total == 0 {
        String::from("0 / 0")
    } else {
        let start = eng.sidebar_scroll + 1;
        let end = (eng.sidebar_scroll + SIDEBAR_VISIBLE_ROWS).min(total);
        format!("{}-{} / {}", start, end, total)
    };
    draw_pill(surf, font, lay.sb_scroll_badge, &range_txt, TEXT_MUTED);
    draw_btn(
        surf,
        font,
        lay.btn_sb_dn,
        "Down",
        if eng.sidebar_scroll < max_off { BtnStyle::Normal } else { BtnStyle::Disabled },
        eng.hover == Some(HitTarget::BtnSidebarDown),
        eng.pressed == Some(HitTarget::BtnSidebarDown),
    );
}

fn paint_document_canvas(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    eng: &ReaderEngine,
    lay: &Layout,
) {
    let desk_bg = if eng.paper_theme {
        DESK_LIGHT_MODE
    } else {
        DESK_DARK_MODE
    };
    surf.fill_rect(lay.viewport, desk_bg);

    let card = lay.page_card_rect(eng.zoom_pct());
    let body = lay.page_body_rect(eng.zoom_pct());

    let (card_bg, card_border, rule_col, h1_col, h2_col, h3_col, body_col, muted_col, code_bg, code_fg, hit_bg, hit_active_bg) =
        if eng.paper_theme {
            (
                PAPER_BG,
                PAPER_BORDER,
                PAPER_RULE,
                PAPER_INK_H1,
                PAPER_INK_H2,
                PAPER_INK_H3,
                PAPER_INK_BODY,
                PAPER_INK_MUTED,
                PAPER_CODE_BG,
                PAPER_CODE_FG,
                PAPER_HIT_BG,
                PAPER_HIT_ACTIVE,
            )
        } else {
            (
                DARK_CARD_BG,
                DARK_CARD_BORDER,
                DARK_RULE,
                DARK_INK_H1,
                DARK_INK_H2,
                DARK_INK_H3,
                DARK_INK_BODY,
                DARK_INK_MUTED,
                DARK_CODE_BG,
                DARK_CODE_FG,
                DARK_HIT_BG,
                DARK_HIT_ACTIVE,
            )
        };

    // Crisp page card with subtle drop shadow
    surf.draw_drop_shadow(card, 6, 7, lay.viewport);
    surf.fill_rounded_rect(card, 6, card_bg);
    surf.draw_rounded_outline(card, 6, card_border);

    // Page header inside card
    let hdr_y = card.top + 11;
    let pg_label = format!(
        "Page {} / {}  [{}]",
        eng.current_page + 1,
        eng.page_count(),
        eng.doc.meta.format.short_label()
    );
    let pg_w = fonts::text_width(Weight::Bold, 12, &pg_label);
    let hdr_title_max = (card.width() - pg_w - 64).max(60);
    let hdr_title = fit_text(Weight::Bold, 12, &eng.doc.meta.title, hdr_title_max);
    let hdr_clip_l = Rect::new(card.left + 22, card.top + 6, card.right - pg_w - 30, card.top + 32);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        card.left + 24,
        hdr_y,
        &hdr_title,
        muted_col,
        hdr_clip_l,
    );
    let hdr_clip_r = Rect::new(card.right - pg_w - 28, card.top + 6, card.right - 18, card.top + 32);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        card.right - pg_w - 24,
        hdr_y,
        &pg_label,
        if eng.paper_theme { ACCENT_AMBER_DARK } else { ACCENT_AMBER },
        hdr_clip_r,
    );
    surf.fill_rect(
        Rect::new(card.left + 22, card.top + 34, card.right - 22, card.top + 35),
        rule_col,
    );

    // Render page blocks clipped cleanly to `body`
    let page_layout = eng.active_page_layout();
    let active_hit = eng.search_hits.get(eng.active_hit).copied();
    let has_query = !eng.search_query.trim().is_empty();

    for line in &page_layout.lines {
        let draw_y = body.top + line.y_offset - eng.scroll_y;
        if draw_y + line.line_height < body.top || draw_y > body.bottom {
            continue;
        }
        let line_clip = Rect::new(
            body.left,
            body.top,
            body.right,
            body.bottom,
        );

        match line.kind {
            BlockKind::Rule => {
                let ry = draw_y + line.line_height / 2;
                if ry >= body.top && ry < body.bottom {
                    surf.fill_rect(Rect::new(body.left, ry, body.right, ry + 1), rule_col);
                }
            }
            BlockKind::CodeLine => {
                let box_rect = Rect::new(
                    body.left + 2,
                    draw_y.max(body.top),
                    body.right - 2,
                    (draw_y + line.line_height).min(body.bottom),
                );
                if box_rect.height() > 0 {
                    surf.fill_rect(box_rect, code_bg);
                    surf.fill_rect(
                        Rect::new(box_rect.left, box_rect.top, box_rect.left + 3, box_rect.bottom),
                        ACCENT_AMBER,
                    );
                }
                let tx = body.left + line.indent;
                let cell_top = draw_y + (line.line_height - FONT_H) / 2;
                if has_query {
                    draw_search_highlights(
                        surf,
                        Weight::Regular,
                        line.font_px,
                        tx,
                        draw_y,
                        line.line_height,
                        &line.text,
                        &eng.search_query,
                        active_hit.is_some_and(|h| {
                            h.page_index == eng.current_page && h.block_index == line.block_index
                        }),
                        hit_bg,
                        hit_active_bg,
                        line_clip,
                    );
                }
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    line.font_px,
                    tx,
                    cell_top,
                    &line.text,
                    code_fg,
                    line_clip,
                );
            }
            _ => {
                let tx = body.left + line.indent;
                let weight = if line.bold { Weight::Bold } else { Weight::Regular };
                let fg = match line.kind {
                    BlockKind::Heading1 => h1_col,
                    BlockKind::Heading2 => h2_col,
                    BlockKind::Heading3 => h3_col,
                    _ => body_col,
                };
                if line.kind == BlockKind::Bullet && line.is_first_of_block {
                    let cy = draw_y + line.line_height / 2;
                    surf.fill_circle(body.left + 7, cy, 3, ACCENT_AMBER, line_clip);
                }
                if has_query {
                    draw_search_highlights(
                        surf,
                        weight,
                        line.font_px,
                        tx,
                        draw_y,
                        line.line_height,
                        &line.text,
                        &eng.search_query,
                        active_hit.is_some_and(|h| {
                            h.page_index == eng.current_page && h.block_index == line.block_index
                        }),
                        hit_bg,
                        hit_active_bg,
                        line_clip,
                    );
                }
                let cell_top = draw_y + (line.line_height - FONT_H) / 2;
                fonts::draw_text(
                    surf,
                    font,
                    weight,
                    line.font_px,
                    tx,
                    cell_top,
                    &line.text,
                    fg,
                    line_clip,
                );
                if line.kind == BlockKind::Heading1 && line.is_first_of_block {
                    let uy = draw_y + line.line_height - 2;
                    if uy >= body.top && uy + 2 <= body.bottom {
                        surf.fill_rect(
                            Rect::new(body.left, uy, (body.left + 120).min(body.right), uy + 2),
                            ACCENT_AMBER,
                        );
                    }
                }
            }
        }
    }

    // Page footer inside card
    surf.fill_rect(
        Rect::new(card.left + 22, card.bottom - 26, card.right - 22, card.bottom - 25),
        rule_col,
    );
    let foot_l = if !eng.doc.meta.author.is_empty() {
        format!("Author: {}", eng.doc.meta.author)
    } else {
        eng.doc.meta.source_path.clone()
    };
    let foot_r = format!("{}%", eng.zoom_pct());
    let foot_rw = fonts::text_width(Weight::Regular, 12, &foot_r);
    let foot_l_fit = fit_text(Weight::Regular, 12, &foot_l, (card.width() - foot_rw - 60).max(60));
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        card.left + 24,
        card.bottom - 21,
        &foot_l_fit,
        muted_col,
        Rect::new(card.left + 22, card.bottom - 24, card.right - foot_rw - 30, card.bottom - 4),
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        card.right - foot_rw - 24,
        card.bottom - 21,
        &foot_r,
        muted_col,
        Rect::new(card.right - foot_rw - 28, card.bottom - 24, card.right - 18, card.bottom - 4),
    );

    // Vertical scrollbar on right of viewport
    let track = lay.scrollbar_track_rect();
    surf.fill_rounded_rect(track, 4, BG_INSET);
    let max_scroll = (page_layout.total_height - body.height()).max(0);
    let track_h = track.height().max(1);
    let thumb_h = if max_scroll == 0 {
        track_h
    } else {
        ((body.height() * track_h) / page_layout.total_height.max(1)).clamp(28, track_h)
    };
    let thumb_y = if max_scroll == 0 {
        track.top
    } else {
        track.top + ((eng.scroll_y * (track_h - thumb_h)) / max_scroll)
    };
    let thumb = Rect::new(track.left + 1, thumb_y, track.right - 1, thumb_y + thumb_h);
    surf.fill_rounded_rect(thumb, 3, BORDER_BRIGHT);
}

#[allow(clippy::too_many_arguments)]
fn draw_search_highlights(
    surf: &mut SurfaceMut<'_>,
    weight: Weight,
    px: u16,
    tx: i32,
    draw_y: i32,
    line_height: i32,
    text: &str,
    query: &str,
    is_active_block: bool,
    hit_bg: Color,
    hit_active_bg: Color,
    clip: Rect,
) {
    let ranges = find_ci_ranges(text, query);
    if ranges.is_empty() {
        return;
    }
    let bg = if is_active_block { hit_active_bg } else { hit_bg };
    for (start, end) in ranges {
        if start <= end && end <= text.len() {
            let prefix_w = fonts::text_width(weight, px, &text[..start]);
            let match_w = fonts::text_width(weight, px, &text[start..end]).max(6);
            let hl = Rect::new(
                tx + prefix_w - 1,
                draw_y + 1,
                tx + prefix_w + match_w + 1,
                draw_y + line_height - 1,
            )
            .intersect(clip);
            if hl.width() > 0 && hl.height() > 0 {
                surf.fill_rounded_rect(hl, 2, bg);
            }
        }
    }
}

fn paint_status_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, eng: &ReaderEngine, lay: &Layout) {
    surf.fill_rect(lay.status_bar, BG_STATUS);
    surf.fill_rect(
        Rect::new(lay.status_bar.left, lay.status_bar.top, lay.status_bar.right, lay.status_bar.top + 1),
        BORDER_SUBTLE,
    );

    let dot_col = match eng.status_kind {
        StatusKind::Info => ACCENT_SKY,
        StatusKind::Success => ACCENT_EMERALD,
        StatusKind::Warning => ACCENT_WARN,
    };
    let cy = lay.status_bar.top + lay.status_bar.height() / 2;
    surf.fill_circle(lay.status_bar.left + 12, cy, 4, dot_col, lay.status_bar);

    let right_info = format!(
        "{} | Pg {}/{} | {}% | {}",
        eng.doc.meta.format.short_label(),
        eng.current_page + 1,
        eng.page_count(),
        eng.zoom_pct(),
        if eng.paper_theme { "Paper Light" } else { "Dark Mode" }
    );
    let rw = fonts::text_width(Weight::Regular, 12, &right_info);
    let ty = lay.status_bar.top + (lay.status_bar.height() - FONT_H) / 2;

    let left_max = (lay.status_bar.width() - rw - 44).max(120);
    let left_txt = fit_text(Weight::Regular, 12, &eng.status_msg, left_max);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        lay.status_bar.left + 22,
        ty,
        &left_txt,
        TEXT_SECONDARY,
        Rect::new(lay.status_bar.left + 20, lay.status_bar.top + 2, lay.status_bar.right - rw - 20, lay.status_bar.bottom - 2),
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.status_bar.right - rw - 12,
        ty,
        &right_info,
        TEXT_MUTED,
        Rect::new(lay.status_bar.right - rw - 16, lay.status_bar.top + 2, lay.status_bar.right - 8, lay.status_bar.bottom - 2),
    );
}

pub fn paint(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, active: bool, eng: &ReaderEngine) {
    widgets::draw_window_frame(surf, font, "DocView Reader", active, true);
    let lay = eng.layout();
    paint_toolbar(surf, font, eng, &lay);
    if eng.sidebar_open {
        paint_sidebar(surf, font, eng, &lay);
    }
    paint_document_canvas(surf, font, eng, &lay);
    paint_status_bar(surf, font, eng, &lay);
}
