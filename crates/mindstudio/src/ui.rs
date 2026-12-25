//! Zero-float FreeModOS `uitk` renderer for MindStudio Pro (`target_os = "none"`).
//!
//! Draws the window frame, dual-row studio ribbon, collapsible left outline panel,
//! interactive mindmap canvas across all 4 automatic layout engines and 5 visual themes,
//! right node inspector (label, note, priority, progress, branch color, theme, fold),
//! and bottom status bar.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use uitk::{
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    FocusTarget, HitTarget, MindStudioState, ProgressBtn, Ribbon1Btn, Ribbon2Btn, UiLayout,
    MAX_VIS_OUTLINE,
};
use crate::layout::{
    eval_cubic_bezier_i32, screen_fold_badge_rect, screen_node_rect, world_to_screen, EdgeKind,
};
use crate::model::{LayoutMode, Priority, ThemeId, ThemePalette};

#[derive(Debug, Clone, Copy, Default)]
pub struct PointerUi {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

pub fn render(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &MindStudioState,
    ptr: PointerUi,
) {
    let pal = state.map.theme.palette();
    widgets::draw_window_frame(surf, font, "MindStudio Pro", active, true);

    // Fill client body behind panels
    surf.fill_rect(Rect::from_xywh(1, 32, 898, 567), ThemePalette::col(pal.chrome_bg));

    draw_ribbon1(surf, font, state, ptr, &pal);
    draw_ribbon2(surf, font, state, ptr, &pal);
    draw_outline_panel(surf, font, state, ptr, &pal);
    draw_canvas(surf, font, state, ptr, &pal);
    draw_inspector(surf, font, state, ptr, &pal);
    draw_statusbar(surf, font, state, &pal);
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    selected: bool,
    hovered: bool,
    enabled: bool,
    bold: bool,
    pal: &ThemePalette,
) {
    let bg = if selected {
        ThemePalette::col(pal.btn_active)
    } else if hovered && enabled {
        ThemePalette::col(pal.btn_hover)
    } else {
        ThemePalette::col(pal.btn_bg)
    };
    let fg = if !enabled {
        ThemePalette::col(pal.muted)
    } else if selected {
        ThemePalette::col(pal.btn_active_fg)
    } else {
        ThemePalette::col(pal.text)
    };
    let border = if selected {
        ThemePalette::col(pal.btn_active)
    } else {
        ThemePalette::col(pal.border)
    };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, border);

    let weight = if bold || selected {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let tw = fonts::text_width(weight, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + ((rect.height() - 16) / 2).max(1);
    fonts::draw_text(surf, font, weight, 12, tx, ty, label, fg, rect);
}

fn truncate_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "…";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let mut end_byte = 0usize;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if fonts::text_width(weight, px, &text[..next]) + ell_w > max_w {
            break;
        }
        end_byte = next;
    }
    let mut out = String::from(text[..end_byte].trim_end());
    out.push_str(ell);
    out
}

/// Filename-focused middle ellipsis for path inputs when unfocused so the tail filename stays clear.
fn truncate_path_middle(weight: Weight, px: u16, path: &str, max_w: i32) -> String {
    if max_w <= 0 || path.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, path) <= max_w {
        return String::from(path);
    }
    let ell = "…";
    // Prefer preserving the `/filename` suffix plus as much leading directory prefix as fits.
    if let Some(slash_idx) = path.rfind('/') {
        let tail = &path[slash_idx..]; // includes leading '/'
        let min_cand = format!("{ell}{tail}");
        if fonts::text_width(weight, px, &min_cand) <= max_w {
            let head_src = &path[..slash_idx];
            let mut best_end = 0usize;
            for (idx, ch) in head_src.char_indices() {
                let next = idx + ch.len_utf8();
                let cand = format!("{}{ell}{tail}", &head_src[..next]);
                if fonts::text_width(weight, px, &cand) > max_w {
                    break;
                }
                best_end = next;
            }
            return format!("{}{ell}{tail}", &head_src[..best_end]);
        }
    }
    // Fallback balanced middle-ellipsis if filename itself is wider than the box.
    let chars: Vec<char> = path.chars().collect();
    let n = chars.len();
    let mut tail_len = (n / 2).max(1);
    while tail_len > 1 {
        let suffix: String = chars[n - tail_len..].iter().collect();
        let cand = format!("{ell}{suffix}");
        if fonts::text_width(weight, px, &cand) <= max_w {
            break;
        }
        tail_len -= 1;
    }
    let suffix: String = chars[n - tail_len..].iter().collect();
    let mut head_len = 0usize;
    while head_len + tail_len < n {
        let prefix: String = chars[..head_len + 1].iter().collect();
        let cand = format!("{prefix}{ell}{suffix}");
        if fonts::text_width(weight, px, &cand) > max_w {
            break;
        }
        head_len += 1;
    }
    let prefix: String = chars[..head_len].iter().collect();
    format!("{prefix}{ell}{suffix}")
}

fn draw_input(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
    pal: &ThemePalette,
) {
    surf.fill_rounded_rect(rect, 4, ThemePalette::col(pal.input_bg));
    surf.draw_rounded_outline(
        rect,
        4,
        ThemePalette::col(if focused { pal.accent } else { pal.border }),
    );
    let inner = Rect::new(rect.left + 6, rect.top + 2, rect.right - 6, rect.bottom - 2);
    let (raw_txt, col) = if value.is_empty() {
        (placeholder, ThemePalette::col(pal.muted))
    } else {
        (value, ThemePalette::col(pal.text))
    };
    let ty = rect.top + ((rect.height() - 16) / 2).max(1);
    if focused {
        // Keep trailing end visible while editing so the caret is never clipped.
        let mut display = raw_txt;
        let max_w = (inner.width() - 4).max(8);
        if !value.is_empty() {
            while !display.is_empty() && fonts::text_width(Weight::Regular, 12, display) > max_w {
                let mut it = display.chars();
                let _ = it.next();
                display = it.as_str();
            }
        }
        let pen_x = fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, ty, display, col, inner);
        let cx = if value.is_empty() {
            inner.left
        } else {
            pen_x.min(inner.right - 2)
        };
        surf.fill_rect(
            Rect::from_xywh(cx, rect.top + 4, 2, (rect.height() - 8).max(8)),
            ThemePalette::col(pal.accent),
        );
    } else {
        let fitted = if raw_txt.starts_with('/') {
            truncate_path_middle(Weight::Regular, 12, raw_txt, inner.width())
        } else {
            truncate_text_ellipsis(Weight::Regular, 12, raw_txt, inner.width())
        };
        fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, ty, &fitted, col, inner);
    }
}

fn draw_ribbon1(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MindStudioState,
    ptr: PointerUi,
    pal: &ThemePalette,
) {
    let bar = UiLayout::ribbon1_bar();
    surf.fill_rect(bar, ThemePalette::col(pal.chrome_bg));
    surf.fill_rect(
        Rect::from_xywh(bar.left, bar.bottom - 1, bar.width(), 1),
        ThemePalette::col(pal.border),
    );

    let items: [(Ribbon1Btn, &str, bool); 10] = [
        (Ribbon1Btn::Save, "Save", true),
        (Ribbon1Btn::Load, "Load", true),
        (Ribbon1Btn::ImportOpml, "Imp OPML", true),
        (Ribbon1Btn::ExportOpml, "OPML", true),
        (Ribbon1Btn::ExportMermaid, "MMD", true),
        (Ribbon1Btn::ExportSvg, "SVG", true),
        (Ribbon1Btn::ExportPng, "PNG", true),
        (Ribbon1Btn::ExportPdf, "PDF", true),
        (Ribbon1Btn::Undo, "Undo", state.can_undo()),
        (Ribbon1Btn::Redo, "Redo", state.can_redo()),
    ];
    for (btn, lbl, enabled) in items {
        let hovered = ptr.hover == Some(HitTarget::Ribbon1(btn));
        draw_pill(
            surf,
            font,
            UiLayout::ribbon1_rect(btn),
            lbl,
            false,
            hovered,
            enabled,
            false,
            pal,
        );
    }

    draw_input(
        surf,
        font,
        UiLayout::path_input_rect(),
        &state.path_input,
        "/home/.appdata/mindstudio/roadmap.mind.json",
        state.focus == FocusTarget::PathInput,
        pal,
    );

    let theme_lbl = format!("Theme: {}", state.map.theme.short_name());
    draw_pill(
        surf,
        font,
        UiLayout::ribbon1_rect(Ribbon1Btn::CycleTheme),
        &theme_lbl,
        false,
        ptr.hover == Some(HitTarget::Ribbon1(Ribbon1Btn::CycleTheme)),
        true,
        true,
        pal,
    );
}

fn draw_ribbon2(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MindStudioState,
    ptr: PointerUi,
    pal: &ThemePalette,
) {
    let bar = UiLayout::ribbon2_bar();
    surf.fill_rect(bar, ThemePalette::col(pal.ribbon2_bg));
    surf.fill_rect(
        Rect::from_xywh(bar.left, bar.bottom - 1, bar.width(), 1),
        ThemePalette::col(pal.border),
    );

    let layout_tabs: [(Ribbon2Btn, LayoutMode, &str); 4] = [
        (Ribbon2Btn::LayoutRadial, LayoutMode::Radial, "Radial"),
        (Ribbon2Btn::LayoutLogic, LayoutMode::LogicRight, "Logic"),
        (Ribbon2Btn::LayoutOrg, LayoutMode::OrgDown, "Org"),
        (Ribbon2Btn::LayoutFishbone, LayoutMode::Fishbone, "Fishbone"),
    ];
    for (btn, mode, lbl) in layout_tabs {
        draw_pill(
            surf,
            font,
            UiLayout::ribbon2_rect(btn),
            lbl,
            state.map.layout == mode,
            ptr.hover == Some(HitTarget::Ribbon2(btn)),
            true,
            true,
            pal,
        );
    }

    let sel_is_root = state.selected_id == state.map.root_id;
    let sel_has_kids = state
        .map
        .node(state.selected_id)
        .map(|n| !n.children.is_empty())
        .unwrap_or(false);
    let sel_folded = state
        .map
        .node(state.selected_id)
        .map(|n| n.collapsed)
        .unwrap_or(false);

    let edits: [(Ribbon2Btn, &str, bool, bool); 9] = [
        (Ribbon2Btn::AddChild, "+Child", false, true),
        (Ribbon2Btn::AddSibling, "+Sibling", false, true),
        (Ribbon2Btn::Fold, "Fold", sel_folded, sel_has_kids),
        (Ribbon2Btn::Delete, "Del", false, !sel_is_root),
        (Ribbon2Btn::MoveUp, "Up", false, !sel_is_root),
        (Ribbon2Btn::MoveDown, "Dn", false, !sel_is_root),
        (Ribbon2Btn::ZoomOut, "-", false, state.zoom_pct > 25),
        (Ribbon2Btn::Fit, "Fit", false, true),
        (Ribbon2Btn::ZoomIn, "+", false, state.zoom_pct < 200),
    ];
    for (btn, lbl, sel, enabled) in edits {
        draw_pill(
            surf,
            font,
            UiLayout::ribbon2_rect(btn),
            lbl,
            sel,
            ptr.hover == Some(HitTarget::Ribbon2(btn)),
            enabled,
            false,
            pal,
        );
    }

    draw_input(
        surf,
        font,
        UiLayout::search_input_rect(),
        &state.search_query,
        "Search topics...",
        state.focus == FocusTarget::SearchInput,
        pal,
    );

    draw_pill(
        surf,
        font,
        UiLayout::ribbon2_rect(Ribbon2Btn::SearchNext),
        "Next",
        false,
        ptr.hover == Some(HitTarget::Ribbon2(Ribbon2Btn::SearchNext)),
        !state.search_query.trim().is_empty(),
        false,
        pal,
    );
    draw_pill(
        surf,
        font,
        UiLayout::ribbon2_rect(Ribbon2Btn::SearchClear),
        "X",
        false,
        ptr.hover == Some(HitTarget::Ribbon2(Ribbon2Btn::SearchClear)),
        !state.search_query.is_empty(),
        false,
        pal,
    );
}

fn draw_outline_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MindStudioState,
    ptr: PointerUi,
    pal: &ThemePalette,
) {
    let panel = UiLayout::outline_panel();
    surf.fill_rounded_rect(panel, 6, ThemePalette::col(pal.panel_bg));
    surf.draw_rounded_outline(panel, 6, ThemePalette::col(pal.border));

    let hdr = UiLayout::outline_header();
    surf.fill_rect(
        Rect::new(hdr.left + 1, hdr.top + 1, hdr.right - 1, hdr.bottom),
        ThemePalette::col(pal.panel_hdr),
    );
    let title = format!("OUTLINE ({})", state.map.node_count());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        hdr.left + 8,
        hdr.top + 4,
        &title,
        ThemePalette::col(pal.text),
        hdr,
    );

    draw_pill(
        surf,
        font,
        UiLayout::outline_expand_btn(),
        "+",
        false,
        ptr.hover == Some(HitTarget::ExpandAll),
        true,
        true,
        pal,
    );
    draw_pill(
        surf,
        font,
        UiLayout::outline_collapse_btn(),
        "-",
        false,
        ptr.hover == Some(HitTarget::CollapseAll),
        true,
        true,
        pal,
    );

    let matches = state.search_matches();
    let rows = state.visible_outline();
    let end = (state.outline_scroll + MAX_VIS_OUTLINE).min(rows.len());
    for (vis, row) in rows[state.outline_scroll..end].iter().enumerate() {
        let Some(node) = state.map.node(row.id) else {
            continue;
        };
        let rr = UiLayout::outline_row_rect(vis);
        let is_sel = row.id == state.selected_id;
        let is_hov = ptr.hover == Some(HitTarget::OutlineRow(state.outline_scroll + vis));
        let is_match = matches.contains(&row.id);

        if is_sel {
            surf.fill_rounded_rect(rr, 4, ThemePalette::col(pal.btn_active));
        } else if is_hov {
            surf.fill_rounded_rect(rr, 4, ThemePalette::col(pal.btn_hover));
        } else if is_match {
            surf.draw_rounded_outline(rr, 4, ThemePalette::col(pal.search_ring));
        }

        let indent = ((row.depth as i32) * 10).min(30);
        let dot_col = ThemePalette::col(pal.branch_xrgb(row.color_idx));
        let fg = if is_sel {
            ThemePalette::col(pal.btn_active_fg)
        } else {
            ThemePalette::col(pal.text)
        };

        // Fold glyph
        if row.has_children {
            let glyph = if row.collapsed { ">" } else { "v" };
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                11,
                rr.left + 4 + indent,
                rr.top + 4,
                glyph,
                fg,
                rr,
            );
        }

        // Branch color dot
        surf.fill_circle(rr.left + 17 + indent, rr.top + rr.height() / 2, 3, dot_col, rr);

        let text_x = rr.left + 25 + indent;
        let clip_r = Rect::new(text_x, rr.top, rr.right - 26, rr.bottom);
        fonts::draw_text(
            surf,
            font,
            if row.depth <= 1 {
                Weight::Bold
            } else {
                Weight::Regular
            },
            11,
            text_x,
            rr.top + 4,
            &node.label,
            fg,
            clip_r,
        );

        // Right-aligned mini progress or priority indicator
        if node.progress == 100 {
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                10,
                rr.right - 22,
                rr.top + 4,
                "OK",
                if is_sel {
                    ThemePalette::col(pal.btn_active_fg)
                } else {
                    ThemePalette::col(pal.branches[2])
                },
                rr,
            );
        } else if node.priority != Priority::None {
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                10,
                rr.right - 20,
                rr.top + 4,
                node.priority.as_str(),
                if is_sel {
                    ThemePalette::col(pal.btn_active_fg)
                } else {
                    ThemePalette::col(node.priority.badge_xrgb())
                },
                rr,
            );
        }
    }

    // Bottom outline summary footer
    let foot = Rect::from_xywh(panel.left + 8, panel.bottom - 24, panel.width() - 16, 18);
    let avg = state.map.average_progress();
    let ftxt = format!("Avg Progress: {avg}%");
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        foot.left,
        foot.top,
        &ftxt,
        ThemePalette::col(pal.muted),
        foot,
    );
}

fn draw_thick_line(
    surf: &mut SurfaceMut<'_>,
    clip: Rect,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    radius: i32,
    col: Color,
) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let r = radius.max(0);
    for _ in 0..2048 {
        if r == 0 {
            if clip.contains_point(x0, y0) {
                surf.put_rgb(x0, y0, col);
            }
        } else {
            for oy in -r..=r {
                for ox in -r..=r {
                    if ox * ox + oy * oy <= r * r + r {
                        let px = x0 + ox;
                        let py = y0 + oy;
                        if clip.contains_point(px, py) {
                            surf.put_rgb(px, py, col);
                        }
                    }
                }
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn draw_canvas(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MindStudioState,
    ptr: PointerUi,
    pal: &ThemePalette,
) {
    let vp = UiLayout::canvas_rect();
    let clip = Rect::new(vp.left + 1, vp.top + 1, vp.right - 1, vp.bottom - 1);
    surf.fill_rounded_rect(vp, 6, ThemePalette::col(pal.canvas_bg));

    // Subtle dot grid that pans smoothly with world coordinates
    let dot_col = ThemePalette::col(pal.grid_dot);
    let step = 22i32;
    let off_x = ((state.pan_x * state.zoom_pct) / 100).rem_euclid(step);
    let off_y = ((state.pan_y * state.zoom_pct) / 100).rem_euclid(step);
    let mut gy = clip.top + off_y;
    while gy < clip.bottom {
        let mut gx = clip.left + off_x;
        while gx < clip.right {
            surf.put_rgb(gx, gy, dot_col);
            gx += step;
        }
        gy += step;
    }

    // 1. Draw Connectors (Bezier / Orthogonal / Fishbone lines)
    for edge in &state.cached_layout.edges {
        let ecol = ThemePalette::col(pal.branch_xrgb(edge.color_idx));
        match edge.kind {
            EdgeKind::CubicBezier {
                x0,
                y0,
                cx1,
                cy1,
                cx2,
                cy2,
                x3,
                y3,
            } => {
                let steps = 18;
                let mut prev = world_to_screen(x0, y0, vp, state.pan_x, state.pan_y, state.zoom_pct);
                for s in 1..=steps {
                    let (bx, by) =
                        eval_cubic_bezier_i32(x0, y0, cx1, cy1, cx2, cy2, x3, y3, s, steps);
                    let cur =
                        world_to_screen(bx, by, vp, state.pan_x, state.pan_y, state.zoom_pct);
                    draw_thick_line(surf, clip, prev.0, prev.1, cur.0, cur.1, 1, ecol);
                    prev = cur;
                }
            }
            EdgeKind::OrthoDown {
                x0,
                y0,
                mid_y,
                x1,
                y1,
            } => {
                let (ax, ay) = world_to_screen(x0, y0, vp, state.pan_x, state.pan_y, state.zoom_pct);
                let (_, my) =
                    world_to_screen(x0, mid_y, vp, state.pan_x, state.pan_y, state.zoom_pct);
                let (bx, by) = world_to_screen(x1, y1, vp, state.pan_x, state.pan_y, state.zoom_pct);
                draw_thick_line(surf, clip, ax, ay, ax, my, 1, ecol);
                draw_thick_line(surf, clip, ax, my, bx, my, 1, ecol);
                draw_thick_line(surf, clip, bx, my, bx, by, 1, ecol);
            }
            EdgeKind::Line {
                x0,
                y0,
                x1,
                y1,
                thick,
            } => {
                let (ax, ay) = world_to_screen(x0, y0, vp, state.pan_x, state.pan_y, state.zoom_pct);
                let (bx, by) = world_to_screen(x1, y1, vp, state.pan_x, state.pan_y, state.zoom_pct);
                let rad = if thick >= 3 { 1 } else { 0 };
                draw_thick_line(surf, clip, ax, ay, bx, by, rad, ecol);
            }
        }
    }

    // 2. Draw Nodes
    let matches = state.search_matches();
    for ng in &state.cached_layout.nodes {
        let Some(node) = state.map.node(ng.id) else {
            continue;
        };
        let sr = screen_node_rect(ng, vp, state.pan_x, state.pan_y, state.zoom_pct);
        let vis = sr.intersect(clip);
        if vis.is_empty() {
            continue;
        }

        let is_sel = ng.id == state.selected_id;
        let is_hov = ptr.hover == Some(HitTarget::CanvasNode(ng.id));
        let is_match = matches.contains(&ng.id);
        let bcol = ThemePalette::col(pal.branch_xrgb(ng.color_idx));
        let fill = if ng.depth == 0 {
            ThemePalette::col(pal.root_bg)
        } else if is_hov {
            ThemePalette::col(pal.btn_hover)
        } else {
            ThemePalette::col(pal.node_bg)
        };
        let text_col = if ng.depth == 0 && pal.is_light {
            Color::rgb(255, 255, 255)
        } else {
            ThemePalette::col(pal.text)
        };

        // Selection or search ring
        if is_sel {
            let halo = Rect::new(sr.left - 3, sr.top - 3, sr.right + 3, sr.bottom + 3).intersect(clip);
            surf.draw_rounded_outline(halo, 9, ThemePalette::col(pal.accent));
        } else if is_match {
            let halo = Rect::new(sr.left - 2, sr.top - 2, sr.right + 2, sr.bottom + 2).intersect(clip);
            surf.draw_rounded_outline(halo, 8, ThemePalette::col(pal.search_ring));
        }

        let rad = if ng.depth == 0 { 8 } else { 6 };
        surf.fill_rounded_rect(vis, rad, fill);
        surf.draw_rounded_outline(vis, rad, if is_sel { ThemePalette::col(pal.accent) } else { bcol });

        // Left branch color accent bar
        if vis.width() > 10 && vis.height() > 8 {
            surf.fill_rect(
                Rect::from_xywh(vis.left + 2, vis.top + 4, 2, (vis.height() - 8).max(2)),
                bcol,
            );
        }

        // Progress bar along bottom of node
        if node.progress > 0 && vis.width() > 16 && vis.height() > 16 {
            let track_w = (vis.width() - 12).max(4);
            let fill_w = (track_w * node.progress as i32) / 100;
            surf.fill_rect(
                Rect::from_xywh(vis.left + 6, vis.bottom - 4, track_w, 2),
                ThemePalette::col(pal.border),
            );
            if fill_w > 0 {
                surf.fill_rect(
                    Rect::from_xywh(vis.left + 6, vis.bottom - 4, fill_w, 2),
                    bcol,
                );
            }
        }

        // Priority pill (full badge on wider pills, compact colored dot on narrower pills)
        let mut text_x = sr.left + 7;
        if node.priority != Priority::None {
            let pcol = ThemePalette::col(node.priority.badge_xrgb());
            if sr.width() >= 76 {
                let pr = Rect::from_xywh(sr.left + 6, sr.top + (sr.height() - 14) / 2, 20, 14)
                    .intersect(clip);
                if !pr.is_empty() {
                    surf.fill_rounded_rect(pr, 3, pcol);
                    let pstr = node.priority.as_str();
                    let pw = fonts::text_width(Weight::Bold, 12, pstr);
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        pr.left + ((pr.width() - pw) / 2).max(1),
                        pr.top + (pr.height() - 16) / 2,
                        pstr,
                        Color::rgb(255, 255, 255),
                        pr,
                    );
                }
                text_x = sr.left + 29;
            } else if sr.width() >= 20 {
                let cy = (sr.top + sr.bottom) / 2;
                surf.fill_circle(sr.left + 9, cy, 3, pcol, vis);
                text_x = sr.left + 15;
            }
        }

        let max_label_w = (sr.right - 6) - text_x;
        let label_clip = Rect::new(text_x, vis.top + 1, (sr.right - 5).min(clip.right), vis.bottom - 1);
        if max_label_w > 4 && !label_clip.is_empty() {
            let weight = if ng.depth <= 1 {
                Weight::Bold
            } else {
                Weight::Regular
            };
            let px = if ng.depth == 0 && sr.height() >= 26 { 14 } else { 12 };
            let fitted = truncate_text_ellipsis(weight, px, &node.label, max_label_w);
            let prog_nudge = if node.progress > 0 && sr.height() <= 24 { 1 } else { 0 };
            let ty = sr.top + (sr.height() - 16) / 2 - prog_nudge;
            fonts::draw_text(surf, font, weight, px, text_x, ty, &fitted, text_col, label_clip);
        }

        // Fold pill badge cleanly offset outside the node pill (zero border overlap, exact count)
        if ng.has_children {
            let ftxt = if node.collapsed {
                format!("+{}", ng.hidden_count)
            } else {
                String::from("-")
            };
            let tw = fonts::text_width(Weight::Bold, 12, &ftxt);
            let bw = if node.collapsed { (tw + 8).max(20) } else { 15 };
            let bh = 15;
            let br = screen_fold_badge_rect(ng, sr, bw, bh);
            let bvis = br.intersect(clip);
            if bvis.width() >= bw - 2 && bvis.height() >= bh - 2 {
                let fcol = if node.collapsed {
                    bcol
                } else {
                    ThemePalette::col(pal.panel_hdr)
                };
                let ffg = if node.collapsed {
                    ThemePalette::col(pal.btn_active_fg)
                } else {
                    ThemePalette::col(pal.text)
                };
                surf.fill_rounded_rect(bvis, 7, fcol);
                surf.draw_rounded_outline(
                    bvis,
                    7,
                    if node.collapsed {
                        ThemePalette::col(pal.canvas_bg)
                    } else {
                        ThemePalette::col(pal.border)
                    },
                );
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    bvis.left + ((bvis.width() - tw) / 2).max(1),
                    bvis.top + (bvis.height() - 16) / 2,
                    &ftxt,
                    ffg,
                    bvis,
                );
            }
        }
    }

    // Top-left canvas HUD badge
    let hud = Rect::from_xywh(vp.left + 8, vp.top + 8, 250, 20);
    surf.fill_rounded_rect(hud, 4, ThemePalette::col(pal.panel_hdr));
    surf.draw_rounded_outline(hud, 4, ThemePalette::col(pal.border));
    let hud_txt = format!(
        "{} · {}% · {} nodes",
        state.map.layout.display_name(),
        state.zoom_pct,
        state.map.node_count()
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        hud.left + 7,
        hud.top + 2,
        &hud_txt,
        ThemePalette::col(pal.text),
        hud,
    );

    // Outer border around canvas
    surf.draw_rounded_outline(
        vp,
        6,
        ThemePalette::col(if state.focus == FocusTarget::Canvas {
            pal.accent
        } else {
            pal.border
        }),
    );
}

/// Whitespace word-boundary wrapper measured in actual rendered pixel width.
fn wrap_lines(text: &str, max_px: i32, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if max_lines == 0 || max_px <= 0 {
        return lines;
    }
    let measure = |s: &str| fonts::text_width(Weight::Regular, 12, s);
    for para in text.split('\n') {
        if lines.len() >= max_lines {
            break;
        }
        if para.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in para.split_whitespace() {
            if lines.len() >= max_lines {
                break;
            }
            if cur.is_empty() {
                if measure(word) <= max_px {
                    cur.push_str(word);
                } else {
                    // Single token wider than the full box: split cleanly at char boundaries.
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        let mut cand = chunk.clone();
                        cand.push(ch);
                        if !chunk.is_empty() && measure(&cand) > max_px {
                            lines.push(chunk);
                            if lines.len() >= max_lines {
                                return lines;
                            }
                            chunk = String::new();
                        }
                        chunk.push(ch);
                    }
                    cur = chunk;
                }
            } else {
                let mut cand = cur.clone();
                cand.push(' ');
                cand.push_str(word);
                if measure(&cand) <= max_px {
                    cur = cand;
                } else {
                    lines.push(cur);
                    if lines.len() >= max_lines {
                        return lines;
                    }
                    cur = String::new();
                    if measure(word) <= max_px {
                        cur.push_str(word);
                    } else {
                        let mut chunk = String::new();
                        for ch in word.chars() {
                            let mut c2 = chunk.clone();
                            c2.push(ch);
                            if !chunk.is_empty() && measure(&c2) > max_px {
                                lines.push(chunk);
                                if lines.len() >= max_lines {
                                    return lines;
                                }
                                chunk = String::new();
                            }
                            chunk.push(ch);
                        }
                        cur = chunk;
                    }
                }
            }
        }
        if !cur.is_empty() && lines.len() < max_lines {
            lines.push(cur);
        }
    }
    lines
}

fn draw_inspector(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MindStudioState,
    ptr: PointerUi,
    pal: &ThemePalette,
) {
    let panel = UiLayout::inspector_panel();
    surf.fill_rounded_rect(panel, 6, ThemePalette::col(pal.panel_bg));
    surf.draw_rounded_outline(panel, 6, ThemePalette::col(pal.border));

    let hdr = UiLayout::inspector_header();
    surf.fill_rect(
        Rect::new(hdr.left + 1, hdr.top + 1, hdr.right - 1, hdr.bottom),
        ThemePalette::col(pal.panel_hdr),
    );
    let depth = state.map.depth_of(state.selected_id);
    let htxt = format!("INSPECTOR  #{} · L{}", state.selected_id, depth);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        hdr.left + 8,
        hdr.top + 4,
        &htxt,
        ThemePalette::col(pal.text),
        hdr,
    );

    let sel = state.map.node(state.selected_id);
    let muted = ThemePalette::col(pal.muted);

    // Topic Label
    fonts::draw_text(surf, font, Weight::Bold, 11, 690, 128, "Topic Label", muted, panel);
    draw_input(
        surf,
        font,
        UiLayout::label_input_rect(),
        sel.map(|n| n.label.as_str()).unwrap_or(""),
        "Topic label...",
        state.focus == FocusTarget::LabelInput,
        pal,
    );

    // Notes multiline box
    fonts::draw_text(surf, font, Weight::Bold, 11, 690, 174, "Notes", muted, panel);
    let nr = UiLayout::note_input_rect();
    surf.fill_rounded_rect(nr, 4, ThemePalette::col(pal.input_bg));
    surf.draw_rounded_outline(
        nr,
        4,
        ThemePalette::col(if state.focus == FocusTarget::NoteInput {
            pal.accent
        } else {
            pal.border
        }),
    );
    let note_txt = sel.map(|n| n.note.as_str()).unwrap_or("");
    let inner_nr = Rect::new(nr.left + 6, nr.top + 4, nr.right - 6, nr.bottom - 4);
    if note_txt.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            inner_nr.left,
            inner_nr.top,
            "Add topic notes...",
            muted,
            inner_nr,
        );
    } else {
        for (li, line) in wrap_lines(note_txt, inner_nr.width(), 5).iter().enumerate() {
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                inner_nr.left,
                inner_nr.top + (li as i32) * 15,
                line,
                ThemePalette::col(pal.text),
                inner_nr,
            );
        }
    }

    // Priority buttons
    fonts::draw_text(surf, font, Weight::Bold, 11, 690, 282, "Priority Badge", muted, panel);
    let cur_prio = sel.map(|n| n.priority).unwrap_or(Priority::None);
    for p in Priority::ALL {
        draw_pill(
            surf,
            font,
            UiLayout::priority_btn_rect(p),
            p.label(),
            cur_prio == p,
            ptr.hover == Some(HitTarget::PriorityBtn(p)),
            true,
            p != Priority::None,
            pal,
        );
    }

    // Progress bar + buttons
    let cur_prog = sel.map(|n| n.progress).unwrap_or(0);
    let plbl = if cur_prog == 100 {
        String::from("Progress: Done (100%)")
    } else {
        format!("Progress: {cur_prog}%")
    };
    fonts::draw_text(surf, font, Weight::Bold, 11, 690, 327, &plbl, muted, panel);
    let pbar = UiLayout::progress_bar_rect();
    surf.fill_rounded_rect(pbar, 4, ThemePalette::col(pal.input_bg));
    let pfill = (pbar.width() * cur_prog as i32) / 100;
    if pfill > 0 {
        surf.fill_rounded_rect(
            Rect::from_xywh(pbar.left, pbar.top, pfill, pbar.height()),
            4,
            ThemePalette::col(pal.branches[2]),
        );
    }
    surf.draw_rounded_outline(pbar, 4, ThemePalette::col(pal.border));

    let pbtns: [(ProgressBtn, &str, bool); 4] = [
        (ProgressBtn::Dec25, "-25%", false),
        (ProgressBtn::Inc25, "+25%", false),
        (ProgressBtn::ToggleDone, "Done", cur_prog == 100),
        (ProgressBtn::Reset0, "0%", false),
    ];
    for (b, lbl, active_b) in pbtns {
        draw_pill(
            surf,
            font,
            UiLayout::progress_btn_rect(b),
            lbl,
            active_b,
            ptr.hover == Some(HitTarget::ProgressBtn(b)),
            true,
            false,
            pal,
        );
    }

    // Branch Color Palette (6 swatches)
    fonts::draw_text(surf, font, Weight::Bold, 11, 690, 392, "Branch Color", muted, panel);
    let cur_col = sel.map(|n| n.color_idx).unwrap_or(0);
    for ci in 0..6u8 {
        let cr = UiLayout::branch_color_rect(ci);
        let swatch = ThemePalette::col(pal.branch_xrgb(ci));
        surf.fill_rounded_rect(cr, 5, swatch);
        if cur_col == ci {
            surf.draw_rounded_outline(
                Rect::new(cr.left - 1, cr.top - 1, cr.right + 1, cr.bottom + 1),
                6,
                ThemePalette::col(pal.text),
            );
        }
    }

    // 5 Visual Themes quick-pick
    fonts::draw_text(surf, font, Weight::Bold, 11, 690, 440, "Visual Theme", muted, panel);
    for th in ThemeId::ALL {
        draw_pill(
            surf,
            font,
            UiLayout::theme_btn_rect(th),
            th.short_name(),
            state.map.theme == th,
            ptr.hover == Some(HitTarget::ThemeBtn(th)),
            true,
            false,
            pal,
        );
    }

    // Fold Subtree checkbox
    let fchk = UiLayout::inspector_fold_checkbox();
    let has_kids = sel.map(|n| !n.children.is_empty()).unwrap_or(false);
    let folded = sel.map(|n| n.collapsed).unwrap_or(false);
    draw_pill(
        surf,
        font,
        fchk,
        if folded {
            "[x] Subtree Folded (Space)"
        } else {
            "[ ] Fold Subtree (Space)"
        },
        folded,
        ptr.hover == Some(HitTarget::InspectorFoldCheck),
        has_kids,
        false,
        pal,
    );
}

fn draw_statusbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &MindStudioState,
    pal: &ThemePalette,
) {
    let bar = UiLayout::status_bar();
    surf.fill_rect(bar, ThemePalette::col(pal.chrome_bg));
    surf.fill_rect(
        Rect::from_xywh(bar.left, bar.top, bar.width(), 1),
        ThemePalette::col(pal.border),
    );
    let msg_col = if state.status_is_err {
        Color::rgb(248, 113, 113)
    } else {
        ThemePalette::col(pal.text)
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        10,
        bar.top + 5,
        &state.status_msg,
        msg_col,
        Rect::new(8, bar.top, 640, bar.bottom),
    );

    let right_txt = format!(
        "{} | {} | Undo:{}",
        state.map.layout.short_label(),
        state.map.theme.short_name(),
        state.undo_depth()
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        652,
        bar.top + 5,
        &right_txt,
        ThemePalette::col(pal.muted),
        Rect::new(648, bar.top, 892, bar.bottom),
    );
}
