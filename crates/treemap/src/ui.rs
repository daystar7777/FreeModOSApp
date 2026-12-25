//! High-contrast dark-glass UI & 3D Cushion Treemap renderer for FreeModOS (`no_std + alloc`, zero float).

use crate::engine::{
    layout, AppState, Hit, ViewTab, TITLEBAR_H, VISIBLE_EXT_ROWS_FULL, VISIBLE_EXT_ROWS_SPLIT,
    VISIBLE_LARGEST_ROWS, VISIBLE_TREE_ROWS, WIN_H, WIN_W,
};
use crate::layout_tm::{apply_cushion_shade, cushion_shade_factor, norm_coord_128, TreemapTile};
use crate::scanner::{ext_color, format_bytes, format_pct, format_permille};
use crate::semantic::sem_id;
use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{fonts, fonts::Weight, widgets};

// Cohesive dark-glass teal/slate palette matching TreeMap's #0F766E / #2DD4BF identity.
const BG_APP: Color = Color::rgb(13, 19, 30);
const BG_HEADER: Color = Color::rgb(18, 27, 42);
const BG_SUBBAR: Color = Color::rgb(16, 24, 38);
const BG_CARD: Color = Color::rgb(20, 30, 46);
const BG_CARD_HDR: Color = Color::rgb(25, 37, 56);
const BG_ROW_ALT: Color = Color::rgb(23, 34, 52);
const BG_WELL: Color = Color::rgb(9, 14, 22);
const BG_STATUS: Color = Color::rgb(11, 16, 26);

const BORDER: Color = Color::rgb(42, 58, 84);
const BORDER_BRIGHT: Color = Color::rgb(74, 102, 142);
const DIVIDER: Color = Color::rgb(31, 44, 66);

const INK_PRI: Color = Color::rgb(241, 246, 252);
const INK_SEC: Color = Color::rgb(188, 206, 228);
const INK_MUTED: Color = Color::rgb(132, 152, 182);
const INK_DARK: Color = Color::rgb(10, 20, 28);

const TEAL_HI: Color = Color::rgb(45, 212, 191);
const TEAL_MID: Color = Color::rgb(20, 184, 166);
const TEAL_LO: Color = Color::rgb(15, 118, 110);
const TEAL_HOV: Color = Color::rgb(94, 234, 212);

const SEL_ROW_BG: Color = Color::rgb(21, 64, 82);
const SEL_ROW_BORDER: Color = Color::rgb(45, 212, 191);
const HOV_ROW_BG: Color = Color::rgb(30, 44, 68);

const BTN_TOP: Color = Color::rgb(32, 45, 68);
const BTN_BOT: Color = Color::rgb(24, 34, 52);
const BTN_HOV_TOP: Color = Color::rgb(44, 62, 92);
const BTN_HOV_BOT: Color = Color::rgb(34, 48, 72);

const FOCUS_RING: Color = Color::rgb(94, 234, 212);
const FOLDER_BAR_COL: Color = Color::rgb(20, 184, 166);
const FOLDER_ICON_COL: Color = Color::rgb(251, 191, 36);
const SELECT_GLOW: Color = Color::rgb(255, 255, 255);
const HOVER_OUTLINE: Color = Color::rgb(125, 211, 252);

#[inline]
fn text_cy(r: Rect) -> i32 {
    (r.top + r.bottom) / 2 - FONT_H / 2
}

fn draw_centered_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    ink: Color,
) {
    let w = fonts::text_width(weight, px, text);
    let x = rect.left + ((rect.width() - w) / 2).max(2);
    fonts::draw_text(surf, font, weight, px, x, text_cy(rect), text, ink, rect);
}

fn draw_right_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    pad_right: i32,
    text: &str,
    ink: Color,
) {
    let w = fonts::text_width(weight, px, text);
    let x = (rect.right - pad_right - w).max(rect.left + 2);
    fonts::draw_text(surf, font, weight, px, x, text_cy(rect), text, ink, rect);
}

fn draw_focus_ring(surf: &mut SurfaceMut<'_>, rect: Rect, radius: i32) {
    let outer = Rect::new(rect.left - 1, rect.top - 1, rect.right + 1, rect.bottom + 1);
    surf.draw_rounded_outline(outer, radius + 1, FOCUS_RING);
}

/// Truncate a string cleanly with `...` so it fits within `max_px` pixels.
fn fit_text(weight: Weight, px: u16, text: &str, max_px: i32) -> String {
    if max_px <= 12 {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_px {
        return String::from(text);
    }
    let ell_w = fonts::text_width(weight, px, "..");
    let budget = (max_px - ell_w).max(0);
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.pop();
            break;
        }
    }
    if !out.is_empty() {
        out.push_str("..");
    }
    out
}

pub fn paint(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState, active: bool) {
    widgets::draw_window_frame(surf, font, "TreeMap Disk Analyzer", active, true);

    let body = Rect::new(1, TITLEBAR_H, WIN_W as i32 - 1, WIN_H as i32 - 1);
    surf.fill_rect(body, BG_APP);

    draw_toolbar(surf, font, state);
    draw_breadcrumb(surf, font, state);

    match state.view {
        ViewTab::TreemapTree => {
            draw_tree_panel(surf, font, state);
            draw_ext_split_panel(surf, font, state);
            draw_treemap_panel(surf, font, state);
        }
        ViewTab::LargestFiles => {
            draw_largest_files_view(surf, font, state);
        }
        ViewTab::Extensions => {
            draw_extensions_full_view(surf, font, state);
        }
    }

    draw_status_bar(surf, font, state);
}

fn draw_button(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    primary: bool,
    enabled: bool,
    hovered: bool,
    focused: bool,
) {
    let (top, bot, border, ink) = if !enabled {
        (BG_CARD, BG_CARD, DIVIDER, INK_MUTED)
    } else if primary {
        if hovered {
            (TEAL_HOV, TEAL_MID, TEAL_HOV, INK_DARK)
        } else {
            (TEAL_HI, TEAL_LO, TEAL_HI, INK_DARK)
        }
    } else if hovered {
        (BTN_HOV_TOP, BTN_HOV_BOT, BORDER_BRIGHT, INK_PRI)
    } else {
        (BTN_TOP, BTN_BOT, BORDER, INK_PRI)
    };
    surf.fill_rounded_vgrad(rect, 5, top, bot);
    surf.draw_rounded_outline(rect, 5, border);
    if focused {
        draw_focus_ring(surf, rect, 5);
    }
    draw_centered_text(
        surf,
        font,
        if primary { Weight::Bold } else { Weight::Regular },
        12,
        rect,
        label,
        ink,
    );
}

fn draw_checkbox(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    checked: bool,
    hovered: bool,
    focused: bool,
) {
    if hovered {
        surf.fill_rounded_rect(rect, 4, HOV_ROW_BG);
    }
    if focused {
        draw_focus_ring(surf, rect, 4);
    }
    let box_sz = 14;
    let bx = rect.left + 4;
    let by = (rect.top + rect.bottom - box_sz) / 2;
    let box_rect = Rect::from_xywh(bx, by, box_sz, box_sz);

    if checked {
        surf.fill_rounded_vgrad(box_rect, 3, TEAL_HI, TEAL_LO);
        surf.draw_rounded_outline(box_rect, 3, TEAL_HOV);
        // Crisp pixel checkmark inside box
        let pts = [
            (bx + 3, by + 7),
            (bx + 4, by + 8),
            (bx + 5, by + 9),
            (bx + 6, by + 10),
            (bx + 7, by + 9),
            (bx + 8, by + 8),
            (bx + 9, by + 7),
            (bx + 10, by + 6),
            (bx + 11, by + 5),
        ];
        for (px, py) in pts {
            surf.put_rgb(px, py, INK_DARK);
            surf.put_rgb(px, py - 1, INK_DARK);
        }
    } else {
        surf.fill_rounded_rect(box_rect, 3, BG_WELL);
        surf.draw_rounded_outline(box_rect, 3, if hovered { BORDER_BRIGHT } else { BORDER });
    }

    let lbl_rect = Rect::new(bx + box_sz + 5, rect.top, rect.right - 2, rect.bottom);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        lbl_rect.left,
        text_cy(lbl_rect),
        label,
        if checked { INK_PRI } else { INK_SEC },
        lbl_rect,
    );
}

fn draw_toolbar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    surf.fill_rect(layout::TOOLBAR, BG_HEADER);
    surf.fill_rect(
        Rect::new(
            layout::TOOLBAR.left,
            layout::TOOLBAR.bottom - 1,
            layout::TOOLBAR.right,
            layout::TOOLBAR.bottom,
        ),
        BORDER,
    );

    draw_button(
        surf,
        font,
        layout::BTN_RESCAN,
        "Rescan /home",
        true,
        true,
        state.hover == Some(Hit::BtnRescan),
        state.focused_node == Some(sem_id::BTN_RESCAN),
    );
    draw_button(
        surf,
        font,
        layout::BTN_UP,
        "Up Folder",
        false,
        state.can_go_up(),
        state.hover == Some(Hit::BtnUp),
        state.focused_node == Some(sem_id::BTN_UP),
    );
    draw_button(
        surf,
        font,
        layout::BTN_RESET,
        "Reset Root",
        false,
        state.can_go_up(),
        state.hover == Some(Hit::BtnReset),
        state.focused_node == Some(sem_id::BTN_RESET),
    );

    // Segmented View Tabs
    surf.fill_rounded_rect(layout::TAB_BAR, 6, BG_WELL);
    surf.draw_rounded_outline(layout::TAB_BAR, 6, BORDER);
    for tab in ViewTab::ALL {
        let r = layout::tab_rect(tab);
        let active = state.view == tab;
        let hovered = state.hover == Some(Hit::Tab(tab));
        let tab_sem = match tab {
            ViewTab::TreemapTree => sem_id::TAB_TREEMAP,
            ViewTab::LargestFiles => sem_id::TAB_LARGEST,
            ViewTab::Extensions => sem_id::TAB_EXTENSIONS,
        };
        let focused = state.focused_node == Some(tab_sem);
        if active {
            surf.fill_rounded_vgrad(r, 4, TEAL_MID, TEAL_LO);
            surf.draw_rounded_outline(r, 4, TEAL_HI);
        } else if hovered {
            surf.fill_rounded_rect(r, 4, HOV_ROW_BG);
        }
        if focused {
            surf.draw_rounded_outline(r, 4, FOCUS_RING);
        }
        draw_centered_text(
            surf,
            font,
            if active { Weight::Bold } else { Weight::Regular },
            12,
            r,
            tab.label(),
            if active { INK_PRI } else { INK_SEC },
        );
    }

    // Checkboxes
    draw_checkbox(
        surf,
        font,
        layout::CHK_LABELS,
        "Show Labels",
        state.show_labels,
        state.hover == Some(Hit::ChkLabels),
        state.focused_node == Some(sem_id::CHK_LABELS),
    );
    draw_checkbox(
        surf,
        font,
        layout::CHK_CUSHION,
        "Cushion Shading",
        state.show_cushion,
        state.hover == Some(Hit::ChkCushion),
        state.focused_node == Some(sem_id::CHK_CUSHION),
    );
}

fn draw_breadcrumb(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    surf.fill_rect(layout::BREADCRUMB_BAR, BG_SUBBAR);
    surf.fill_rect(
        Rect::new(
            layout::BREADCRUMB_BAR.left,
            layout::BREADCRUMB_BAR.bottom - 1,
            layout::BREADCRUMB_BAR.right,
            layout::BREADCRUMB_BAR.bottom,
        ),
        DIVIDER,
    );

    let root_lbl = format!("Root: {}", state.root_summary());
    let fitted = fit_text(Weight::Bold, 12, &root_lbl, layout::BREADCRUMB_TEXT.width() - 8);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        layout::BREADCRUMB_TEXT.left,
        text_cy(layout::BREADCRUMB_TEXT),
        &fitted,
        TEAL_HI,
        layout::BREADCRUMB_TEXT,
    );

    draw_button(
        surf,
        font,
        layout::BTN_DRILL,
        "Drill Down",
        false,
        state.can_drill_down(),
        state.hover == Some(Hit::BtnDrill),
        state.focused_node == Some(sem_id::BTN_DRILL),
    );
}

fn draw_scrollbar(
    surf: &mut SurfaceMut<'_>,
    panel: Rect,
    top_y: i32,
    total_items: usize,
    visible_items: usize,
    scroll: usize,
) {
    if total_items <= visible_items || visible_items == 0 {
        return;
    }
    let track = Rect::new(panel.right - 6, top_y + 2, panel.right - 2, panel.bottom - 3);
    if track.height() <= 8 {
        return;
    }
    surf.fill_rounded_rect(track, 2, BG_WELL);
    let th = ((track.height() as usize * visible_items) / total_items)
        .max(14)
        .min(track.height() as usize) as i32;
    let max_scroll = total_items.saturating_sub(visible_items);
    let travel = (track.height() - th).max(0);
    let ty = track.top + if max_scroll > 0 { (travel * scroll as i32) / max_scroll as i32 } else { 0 };
    surf.fill_rounded_rect(Rect::new(track.left, ty, track.right, ty + th), 2, BORDER_BRIGHT);
}

fn draw_tree_panel(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let p = layout::TREE_PANEL;
    surf.fill_rounded_rect(p, 6, BG_CARD);
    surf.draw_rounded_outline(p, 6, BORDER);

    // Table header
    let hdr = layout::TREE_HEADER;
    surf.fill_rect(hdr, BG_CARD_HDR);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), BORDER);

    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 8, text_cy(hdr), "Directory / File Tree", INK_PRI, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 236, text_cy(hdr), "Usage", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 336, text_cy(hdr), "Share", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 394, text_cy(hdr), "Size", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 464, text_cy(hdr), "Items", INK_MUTED, hdr);

    let root_total = state.tree.get(state.root_id).map(|r| r.total_size).unwrap_or(0);

    for vis in 0..VISIBLE_TREE_ROWS {
        let idx = state.tree_scroll + vis;
        let Some(row) = state.tree_rows.get(idx) else {
            break;
        };
        let Some(node) = state.tree.get(row.node_id) else {
            continue;
        };
        let r = layout::tree_row_rect(vis);
        let selected = state.selected_id == row.node_id;
        let hovered = matches!(state.hover, Some(Hit::TreeRow(i)) | Some(Hit::TreeToggle(i)) if i == idx);

        if selected {
            surf.fill_rounded_rect(r, 4, SEL_ROW_BG);
            surf.draw_rounded_outline(r, 4, SEL_ROW_BORDER);
        } else if hovered {
            surf.fill_rounded_rect(r, 4, HOV_ROW_BG);
        } else if vis % 2 == 1 {
            surf.fill_rect(r, BG_ROW_ALT);
        }

        let indent = (row.rel_depth.min(5) as i32) * 14;
        let icon_x = r.left + 6 + indent;
        let mid_y = (r.top + r.bottom) / 2;

        if row.is_dir {
            // Expand/collapse indicator
            let glyph = if row.node_id == state.root_id {
                "-"
            } else if !row.has_children {
                "."
            } else if row.is_expanded {
                "v"
            } else {
                ">"
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                icon_x,
                text_cy(r),
                glyph,
                INK_MUTED,
                r,
            );
            // Crisp amber mini folder badge
            surf.fill_rounded_rect(Rect::from_xywh(icon_x + 12, mid_y - 4, 10, 8), 2, FOLDER_ICON_COL);
        } else {
            // Extension color dot
            let col = ext_color(&node.ext);
            surf.fill_rounded_rect(Rect::from_xywh(icon_x + 12, mid_y - 4, 8, 8), 2, col);
        }

        let name_x = icon_x + 26;
        let name_max_w = (p.left + 232 - name_x).max(24);
        let display_name = fit_text(
            if row.is_dir { Weight::Bold } else { Weight::Regular },
            12,
            &node.name,
            name_max_w,
        );
        let name_clip = Rect::new(name_x, r.top, p.left + 234, r.bottom);
        fonts::draw_text(
            surf,
            font,
            if row.is_dir { Weight::Bold } else { Weight::Regular },
            12,
            name_x,
            text_cy(r),
            &display_name,
            if selected { INK_PRI } else if row.is_dir { INK_PRI } else { INK_SEC },
            name_clip,
        );

        // Proportional size bar
        let bar_bg = Rect::new(p.left + 238, mid_y - 5, p.left + 328, mid_y + 5);
        surf.fill_rounded_rect(bar_bg, 3, BG_WELL);
        if root_total > 0 && node.total_size > 0 {
            let fill_w = (((bar_bg.width() as u128) * (node.total_size as u128))
                / (root_total as u128))
                .clamp(2, bar_bg.width() as u128) as i32;
            let bar_col = if row.is_dir {
                FOLDER_BAR_COL
            } else {
                ext_color(&node.ext)
            };
            surf.fill_rounded_rect(
                Rect::new(bar_bg.left, bar_bg.top, bar_bg.left + fill_w, bar_bg.bottom),
                3,
                bar_col,
            );
        }

        // Percentage
        let pct_str = format_pct(node.total_size, root_total);
        let pct_col = Rect::new(p.left + 330, r.top, p.left + 388, r.bottom);
        draw_right_text(surf, font, Weight::Regular, 12, pct_col, 4, &pct_str, INK_SEC);

        // Size
        let sz_str = format_bytes(node.total_size);
        let sz_col = Rect::new(p.left + 388, r.top, p.left + 462, r.bottom);
        draw_right_text(surf, font, Weight::Bold, 12, sz_col, 4, &sz_str, INK_PRI);

        // Items or Ext
        let meta = if row.is_dir {
            format!("{}f", node.file_count)
        } else {
            fit_text(Weight::Regular, 11, &node.ext, 48)
        };
        let meta_col = Rect::new(p.left + 464, r.top, r.right - 2, r.bottom);
        draw_right_text(surf, font, Weight::Regular, 11, meta_col, 4, &meta, INK_MUTED);
    }

    draw_scrollbar(
        surf,
        p,
        layout::TREE_ROW_TOP,
        state.tree_rows.len(),
        VISIBLE_TREE_ROWS,
        state.tree_scroll,
    );
}

fn draw_ext_split_panel(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let p = layout::EXT_PANEL;
    surf.fill_rounded_rect(p, 6, BG_CARD);
    surf.draw_rounded_outline(p, 6, BORDER);

    let hdr = layout::EXT_HEADER;
    surf.fill_rect(hdr, BG_CARD_HDR);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), BORDER);

    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 8, text_cy(hdr), "Ext", INK_PRI, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 96, text_cy(hdr), "Count", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 156, text_cy(hdr), "Size", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 234, text_cy(hdr), "%", INK_MUTED, hdr);

    for vis in 0..VISIBLE_EXT_ROWS_SPLIT {
        let idx = state.ext_scroll + vis;
        let Some(stat) = state.ext_stats.get(idx) else {
            break;
        };
        let r = layout::ext_split_row_rect(vis);
        let active = state.ext_filter.as_deref() == Some(stat.ext.as_str());
        let hovered = state.hover == Some(Hit::ExtRow(idx));

        if active {
            surf.fill_rounded_rect(r, 4, SEL_ROW_BG);
            surf.draw_rounded_outline(r, 4, stat.color);
        } else if hovered {
            surf.fill_rounded_rect(r, 4, HOV_ROW_BG);
        } else if vis % 2 == 1 {
            surf.fill_rect(r, BG_ROW_ALT);
        }

        // Color swatch with glossy highlight edge
        let mid_y = (r.top + r.bottom) / 2;
        let sw = Rect::from_xywh(r.left + 6, mid_y - 6, 12, 12);
        surf.fill_rounded_rect(sw, 3, stat.color);
        surf.draw_rounded_outline(sw, 3, apply_cushion_shade(stat.color, 310, false));

        let ext_lbl = fit_text(Weight::Bold, 12, &stat.ext, 70);
        let ext_col = Rect::new(r.left + 22, r.top, p.left + 96, r.bottom);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            ext_col.left,
            text_cy(r),
            &ext_lbl,
            if active { INK_PRI } else { INK_SEC },
            ext_col,
        );

        let cnt_str = format!("{}", stat.file_count);
        let cnt_col = Rect::new(p.left + 94, r.top, p.left + 138, r.bottom);
        draw_right_text(surf, font, Weight::Regular, 12, cnt_col, 4, &cnt_str, INK_MUTED);

        let sz_str = format_bytes(stat.total_size);
        let sz_col = Rect::new(p.left + 138, r.top, p.left + 222, r.bottom);
        draw_right_text(surf, font, Weight::Regular, 12, sz_col, 4, &sz_str, INK_PRI);

        let pct_str = format_permille(stat.permille, stat.total_size > 0);
        let pct_col = Rect::new(p.left + 222, r.top, r.right - 2, r.bottom);
        draw_right_text(surf, font, Weight::Bold, 12, pct_col, 4, &pct_str, TEAL_HI);
    }

    draw_scrollbar(
        surf,
        p,
        layout::EXT_ROW_TOP,
        state.ext_stats.len(),
        VISIBLE_EXT_ROWS_SPLIT,
        state.ext_scroll,
    );
}

fn draw_treemap_panel(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let p = layout::TREEMAP_PANEL;
    surf.fill_rounded_rect(p, 6, BG_CARD);
    surf.draw_rounded_outline(
        p,
        6,
        if state.focused_node == Some(sem_id::PANEL_TREEMAP) {
            FOCUS_RING
        } else {
            BORDER
        },
    );

    // Compact treemap header strip
    let hdr = layout::TREEMAP_HEADER;
    surf.fill_rect(hdr, BG_CARD_HDR);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), DIVIDER);

    let root_path = state
        .tree
        .get(state.root_id)
        .map(|n| n.path.as_str())
        .unwrap_or("/home");
    let title = format!(
        "{} Treemap  —  {}  ({} blocks)",
        if state.show_cushion { "3D Cushion" } else { "Flat" },
        root_path,
        state.treemap.tiles.len()
    );
    fonts::draw_text(surf, font, Weight::Bold, 11, hdr.left + 8, text_cy(hdr), &title, INK_PRI, hdr);

    let hint = if let Some(ref ext) = state.ext_filter {
        format!("Filtered: {}  (click Ext to clear)", ext)
    } else {
        String::from("Click tile to select  •  Double-click to drill down")
    };
    draw_right_text(
        surf,
        font,
        Weight::Regular,
        11,
        hdr,
        8,
        &hint,
        if state.ext_filter.is_some() { TEAL_HI } else { INK_MUTED },
    );

    // Canvas backdrop
    let canvas = layout::TREEMAP_CANVAS;
    surf.fill_rect(canvas, BG_WELL);

    if state.treemap.tiles.is_empty() {
        draw_centered_text(
            surf,
            font,
            Weight::Regular,
            14,
            canvas,
            "Empty directory — no files to visualize",
            INK_MUTED,
        );
        return;
    }

    // Draw all squarified tiles
    for tile in &state.treemap.tiles {
        let dimmed = if let Some(ref ext) = state.ext_filter {
            state
                .tree
                .get(tile.node_id)
                .map(|n| n.ext != *ext)
                .unwrap_or(true)
        } else {
            false
        };

        if state.show_cushion {
            draw_cushion_tile(surf, tile, dimmed);
        } else {
            draw_flat_tile(surf, tile, dimmed);
        }
    }

    // Draw crisp folder boundaries around nested directories
    for frame in &state.treemap.frames {
        let border_col = match frame.depth {
            1 => Color::rgb(12, 18, 28),
            2 => Color::rgb(20, 29, 44),
            _ => Color::rgb(28, 39, 58),
        };
        surf.draw_rect_outline(frame.rect, border_col, 1);
    }

    // Draw labels on top of tiles when enabled
    if state.show_labels {
        for tile in &state.treemap.tiles {
            if tile.rect.width() < 46 || tile.rect.height() < 18 {
                continue;
            }
            let Some(node) = state.tree.get(tile.node_id) else {
                continue;
            };
            let dimmed = state
                .ext_filter
                .as_deref()
                .map(|e| node.ext != e)
                .unwrap_or(false);
            if dimmed {
                continue;
            }

            let inner = Rect::new(
                tile.rect.left + 4,
                tile.rect.top + 2,
                tile.rect.right - 3,
                tile.rect.bottom - 2,
            );
            let name = fit_text(Weight::Bold, 11, &node.name, inner.width());
            if !name.is_empty() {
                // Crisp dark text shadow for effortless legibility over bright cushion highlights
                let shadow_clip = Rect::new(inner.left + 1, inner.top + 1, inner.right, inner.bottom);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    11,
                    inner.left + 1,
                    inner.top + 1,
                    &name,
                    Color::rgb(8, 12, 20),
                    shadow_clip,
                );
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    11,
                    inner.left,
                    inner.top,
                    &name,
                    Color::rgb(248, 250, 252),
                    inner,
                );
            }
            if tile.rect.width() >= 62 && tile.rect.height() >= 34 {
                let sz = fit_text(Weight::Regular, 11, &format_bytes(node.total_size), inner.width());
                if !sz.is_empty() {
                    let y2 = inner.top + 14;
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Regular,
                        11,
                        inner.left + 1,
                        y2 + 1,
                        &sz,
                        Color::rgb(8, 12, 20),
                        inner,
                    );
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Regular,
                        11,
                        inner.left,
                        y2,
                        &sz,
                        Color::rgb(226, 236, 248),
                        inner,
                    );
                }
            }
        }
    }

    // Hover outline
    if let Some(hid) = state.hovered_tile_id {
        if hid != state.selected_id {
            if let Some(hr) = state.treemap.rect_for_node(hid) {
                surf.draw_rect_outline(hr, HOVER_OUTLINE, 1);
            }
        }
    }

    // Bright selected file / folder highlight border
    if state.selected_id != state.root_id {
        if let Some(sr) = state.treemap.rect_for_node(state.selected_id) {
            surf.draw_rect_outline(sr, SELECT_GLOW, 2);
            if sr.width() >= 6 && sr.height() >= 6 {
                let inner = Rect::new(sr.left + 2, sr.top + 2, sr.right - 2, sr.bottom - 2);
                surf.draw_rect_outline(inner, Color::rgb(12, 18, 28), 1);
            }
        }
    }
}

/// High-speed zero-float, zero-heap-allocation 3D cushion tile renderer.
fn draw_cushion_tile(surf: &mut SurfaceMut<'_>, tile: &TreemapTile, dimmed: bool) {
    let r = tile.rect;
    let w = r.width();
    let h = r.height();
    if w <= 0 || h <= 0 {
        return;
    }
    if w <= 2 || h <= 2 {
        surf.fill_rect(r, apply_cushion_shade(tile.color, 210, dimmed));
        return;
    }

    // Precompute horizontal normalized tile + parent ridge coordinates on the stack.
    let clamped_w = (w as usize).min(832);
    let mut u_tile = [0i16; 832];
    let mut u_dir = [0i16; 832];
    let pw = tile.parent_rect.width().max(1);
    let ph = tile.parent_rect.height().max(1);
    let pl = tile.parent_rect.left;
    let pt = tile.parent_rect.top;

    for dx in 0..clamped_w {
        let px = r.left + dx as i32;
        u_tile[dx] = norm_coord_128(px, r.left, w) as i16;
        u_dir[dx] = norm_coord_128(px, pl, pw) as i16;
    }

    for dy in 0..h {
        let py = r.top + dy;
        let vt = norm_coord_128(py, r.top, h);
        let vd = norm_coord_128(py, pt, ph);
        let is_bottom_edge = dy + 1 == h;

        for dx in 0..clamped_w {
            let px = r.left + dx as i32;
            let is_right_edge = dx + 1 == clamped_w;
            let factor = if is_bottom_edge || is_right_edge {
                72
            } else {
                cushion_shade_factor(u_tile[dx] as i32, vt, u_dir[dx] as i32, vd)
            };
            let c = apply_cushion_shade(tile.color, factor, dimmed);
            surf.put_rgb(px, py, c);
        }
    }
}

/// Crisp flat tile with subtle top-left / bottom-right 1px bevel when cushion shading is disabled.
fn draw_flat_tile(surf: &mut SurfaceMut<'_>, tile: &TreemapTile, dimmed: bool) {
    let r = tile.rect;
    let base = apply_cushion_shade(tile.color, 232, dimmed);
    surf.fill_rect(r, base);
    if r.width() >= 4 && r.height() >= 4 {
        let hi = apply_cushion_shade(tile.color, 290, dimmed);
        let lo = apply_cushion_shade(tile.color, 110, dimmed);
        surf.fill_rect(Rect::new(r.left, r.top, r.right, r.top + 1), hi);
        surf.fill_rect(Rect::new(r.left, r.top, r.left + 1, r.bottom), hi);
        surf.fill_rect(Rect::new(r.left, r.bottom - 1, r.right, r.bottom), lo);
        surf.fill_rect(Rect::new(r.right - 1, r.top, r.right, r.bottom), lo);
    }
}

fn draw_largest_files_view(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let p = layout::LARGEST_PANEL;
    surf.fill_rounded_rect(p, 6, BG_CARD);
    surf.draw_rounded_outline(p, 6, BORDER);

    let root_total = state.tree.get(state.root_id).map(|r| r.total_size).unwrap_or(0);
    let top10_sum: u64 = state
        .largest_files
        .iter()
        .take(10)
        .filter_map(|&id| state.tree.get(id))
        .map(|n| n.own_size)
        .sum();

    let sum_rect = layout::LARGEST_SUMMARY;
    surf.fill_rect(sum_rect, BG_SUBBAR);
    let summary_txt = format!(
        "Top {} largest files  •  Top 10 account for {} ({}) of root",
        state.largest_files.len(),
        format_bytes(top10_sum),
        format_pct(top10_sum, root_total)
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        sum_rect.left + 10,
        text_cy(sum_rect),
        &summary_txt,
        TEAL_HI,
        sum_rect,
    );
    draw_right_text(
        surf,
        font,
        Weight::Regular,
        11,
        sum_rect,
        10,
        "Double-click any file to open its folder in Treemap",
        INK_MUTED,
    );

    let hdr = layout::LARGEST_HEADER;
    surf.fill_rect(hdr, BG_CARD_HDR);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), BORDER);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 10, text_cy(hdr), "#", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 44, text_cy(hdr), "File Name", INK_PRI, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 250, text_cy(hdr), "Location", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 530, text_cy(hdr), "Share", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 668, text_cy(hdr), "%", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 738, text_cy(hdr), "Size", INK_MUTED, hdr);

    for vis in 0..VISIBLE_LARGEST_ROWS {
        let idx = state.largest_scroll + vis;
        let Some(&nid) = state.largest_files.get(idx) else {
            break;
        };
        let Some(node) = state.tree.get(nid) else {
            continue;
        };
        let r = layout::largest_row_rect(vis);
        let selected = state.selected_id == nid;
        let hovered = state.hover == Some(Hit::LargestRow(idx));
        if selected {
            surf.fill_rounded_rect(r, 4, SEL_ROW_BG);
            surf.draw_rounded_outline(r, 4, SEL_ROW_BORDER);
        } else if hovered {
            surf.fill_rounded_rect(r, 4, HOV_ROW_BG);
        } else if vis % 2 == 1 {
            surf.fill_rect(r, BG_ROW_ALT);
        }

        let mid_y = (r.top + r.bottom) / 2;
        let rank_str = format!("{}", idx + 1);
        fonts::draw_text(surf, font, Weight::Bold, 12, r.left + 8, text_cy(r), &rank_str, INK_MUTED, r);

        let col = ext_color(&node.ext);
        surf.fill_rounded_rect(Rect::from_xywh(r.left + 40, mid_y - 5, 10, 10), 2, col);

        let name_fit = fit_text(Weight::Bold, 12, &node.name, 186);
        let name_col = Rect::new(r.left + 56, r.top, p.left + 246, r.bottom);
        fonts::draw_text(surf, font, Weight::Bold, 12, name_col.left, text_cy(r), &name_fit, INK_PRI, name_col);

        let dir_only = node
            .path
            .rsplit_once('/')
            .map(|(d, _)| if d.is_empty() { "/" } else { d })
            .unwrap_or("/home");
        let loc_fit = fit_text(Weight::Regular, 12, dir_only, 266);
        let loc_col = Rect::new(p.left + 250, r.top, p.left + 522, r.bottom);
        fonts::draw_text(surf, font, Weight::Regular, 12, loc_col.left, text_cy(r), &loc_fit, INK_MUTED, loc_col);

        let bar_bg = Rect::new(p.left + 530, mid_y - 5, p.left + 654, mid_y + 5);
        surf.fill_rounded_rect(bar_bg, 3, BG_WELL);
        if root_total > 0 && node.own_size > 0 {
            let fw = (((bar_bg.width() as u128) * (node.own_size as u128)) / (root_total as u128))
                .clamp(2, bar_bg.width() as u128) as i32;
            surf.fill_rounded_rect(Rect::new(bar_bg.left, bar_bg.top, bar_bg.left + fw, bar_bg.bottom), 3, col);
        }

        let pct_str = format_pct(node.own_size, root_total);
        let pct_col = Rect::new(p.left + 658, r.top, p.left + 722, r.bottom);
        draw_right_text(surf, font, Weight::Regular, 12, pct_col, 4, &pct_str, INK_SEC);

        let sz_str = format_bytes(node.own_size);
        let sz_col = Rect::new(p.left + 724, r.top, r.right - 4, r.bottom);
        draw_right_text(surf, font, Weight::Bold, 12, sz_col, 4, &sz_str, INK_PRI);
    }

    draw_scrollbar(
        surf,
        p,
        layout::LARGEST_ROW_TOP,
        state.largest_files.len(),
        VISIBLE_LARGEST_ROWS,
        state.largest_scroll,
    );
}

fn draw_extensions_full_view(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    // Top stacked distribution bar card
    let top_p = layout::EXT_DIST_PANEL;
    surf.fill_rounded_rect(top_p, 6, BG_CARD);
    surf.draw_rounded_outline(top_p, 6, BORDER);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        top_p.left + 12,
        top_p.top + 4,
        "Storage Share by File Extension",
        INK_PRI,
        top_p,
    );
    draw_right_text(
        surf,
        font,
        Weight::Regular,
        11,
        Rect::new(top_p.left, top_p.top + 2, top_p.right, top_p.top + 20),
        12,
        "Double-click an extension to filter Treemap",
        INK_MUTED,
    );

    let bar = layout::EXT_DIST_BAR;
    surf.fill_rounded_rect(bar, 5, BG_WELL);
    let root_total = state.tree.get(state.root_id).map(|r| r.total_size).unwrap_or(0);
    if root_total > 0 {
        let mut x = bar.left;
        let total_w = bar.width();
        for (i, stat) in state.ext_stats.iter().enumerate() {
            if x >= bar.right {
                break;
            }
            let seg_w = if i + 1 == state.ext_stats.len() {
                bar.right - x
            } else {
                (((total_w as u128) * (stat.total_size as u128)) / (root_total as u128)) as i32
            };
            if seg_w <= 0 {
                continue;
            }
            let seg = Rect::new(x, bar.top + 1, (x + seg_w).min(bar.right), bar.bottom - 1);
            let hi = apply_cushion_shade(stat.color, 275, false);
            let lo = apply_cushion_shade(stat.color, 185, false);
            surf.fill_vgrad_rect(seg, hi, lo);
            if seg.width() >= 36 {
                draw_centered_text(surf, font, Weight::Bold, 11, seg, &stat.ext, Color::rgb(10, 14, 22));
            }
            x = seg.right;
            if x < bar.right {
                surf.fill_rect(Rect::new(x, bar.top + 1, x + 1, bar.bottom - 1), BG_WELL);
                x += 1;
            }
        }
    }
    surf.draw_rounded_outline(bar, 5, BORDER);

    // Bottom full table
    let p = layout::EXT_FULL_PANEL;
    surf.fill_rounded_rect(p, 6, BG_CARD);
    surf.draw_rounded_outline(p, 6, BORDER);

    let hdr = layout::EXT_FULL_HEADER;
    surf.fill_rect(hdr, BG_CARD_HDR);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), BORDER);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 12, text_cy(hdr), "Extension", INK_PRI, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 120, text_cy(hdr), "Category", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 324, text_cy(hdr), "Files", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 394, text_cy(hdr), "Avg Size", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 492, text_cy(hdr), "Total Size", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 590, text_cy(hdr), "Distribution", INK_MUTED, hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, hdr.left + 754, text_cy(hdr), "Share", INK_MUTED, hdr);

    for vis in 0..VISIBLE_EXT_ROWS_FULL {
        let idx = state.ext_scroll + vis;
        let Some(stat) = state.ext_stats.get(idx) else {
            break;
        };
        let r = layout::ext_full_row_rect(vis);
        let active = state.ext_filter.as_deref() == Some(stat.ext.as_str());
        let hovered = state.hover == Some(Hit::ExtRow(idx));

        if active {
            surf.fill_rounded_rect(r, 4, SEL_ROW_BG);
            surf.draw_rounded_outline(r, 4, stat.color);
        } else if hovered {
            surf.fill_rounded_rect(r, 4, HOV_ROW_BG);
        } else if vis % 2 == 1 {
            surf.fill_rect(r, BG_ROW_ALT);
        }

        let mid_y = (r.top + r.bottom) / 2;
        let sw = Rect::from_xywh(r.left + 10, mid_y - 6, 12, 12);
        surf.fill_rounded_rect(sw, 3, stat.color);
        surf.draw_rounded_outline(sw, 3, apply_cushion_shade(stat.color, 310, false));

        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            r.left + 28,
            text_cy(r),
            &fit_text(Weight::Bold, 12, &stat.ext, 84),
            INK_PRI,
            r,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            p.left + 120,
            text_cy(r),
            stat.description,
            INK_MUTED,
            Rect::new(p.left + 120, r.top, p.left + 314, r.bottom),
        );

        let files_s = format!("{}", stat.file_count);
        draw_right_text(
            surf,
            font,
            Weight::Regular,
            12,
            Rect::new(p.left + 314, r.top, p.left + 372, r.bottom),
            4,
            &files_s,
            INK_SEC,
        );

        let avg = if stat.file_count > 0 {
            stat.total_size / stat.file_count as u64
        } else {
            0
        };
        draw_right_text(
            surf,
            font,
            Weight::Regular,
            12,
            Rect::new(p.left + 376, r.top, p.left + 474, r.bottom),
            4,
            &format_bytes(avg),
            INK_MUTED,
        );

        draw_right_text(
            surf,
            font,
            Weight::Bold,
            12,
            Rect::new(p.left + 476, r.top, p.left + 576, r.bottom),
            4,
            &format_bytes(stat.total_size),
            INK_PRI,
        );

        let bar_bg = Rect::new(p.left + 590, mid_y - 5, p.left + 736, mid_y + 5);
        surf.fill_rounded_rect(bar_bg, 3, BG_WELL);
        if stat.permille > 0 {
            let fw = ((bar_bg.width() * stat.permille as i32) / 1000).clamp(2, bar_bg.width());
            surf.fill_rounded_rect(
                Rect::new(bar_bg.left, bar_bg.top, bar_bg.left + fw, bar_bg.bottom),
                3,
                stat.color,
            );
        }

        let pct_str = format_permille(stat.permille, stat.total_size > 0);
        draw_right_text(
            surf,
            font,
            Weight::Bold,
            12,
            Rect::new(p.left + 740, r.top, r.right - 4, r.bottom),
            4,
            &pct_str,
            TEAL_HI,
        );
    }

    draw_scrollbar(
        surf,
        p,
        layout::EXT_FULL_ROW_TOP,
        state.ext_stats.len(),
        VISIBLE_EXT_ROWS_FULL,
        state.ext_scroll,
    );
}

fn draw_status_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &AppState) {
    let sb = layout::STATUS_BAR;
    surf.fill_rect(sb, BG_STATUS);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), BORDER);

    let badge = state.status_badge();
    let badge_w = fonts::text_width(Weight::Bold, 11, &badge) + 18;
    let left_clip = Rect::new(sb.left + 10, sb.top + 2, (sb.right - badge_w - 10).max(sb.left + 100), sb.bottom - 1);
    let primary = fit_text(Weight::Regular, 12, &state.status_primary(), left_clip.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        left_clip.left,
        text_cy(sb),
        &primary,
        if state.hovered_tile_id.is_some() { TEAL_HI } else { INK_SEC },
        left_clip,
    );

    let badge_rect = Rect::new(sb.right - badge_w - 6, sb.top + 4, sb.right - 6, sb.bottom - 3);
    surf.fill_rounded_rect(badge_rect, 4, BG_CARD_HDR);
    surf.draw_rounded_outline(badge_rect, 4, BORDER);
    draw_centered_text(
        surf,
        font,
        Weight::Bold,
        11,
        badge_rect,
        &badge,
        if state.ext_filter.is_some() { TEAL_HI } else { INK_MUTED },
    );
}
