//! Dark-glass renderer for DualPane Commander using `gui_core` and `uitk`.

use alloc::{format, string::String};

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{
    fonts::{self, Weight},
    widgets,
};

use crate::{
    engine::{
        format_attrs, format_dos_datetime, format_size, pane_summary_text, plural, truncate_left,
        truncate_right, CommanderEngine, FileEntry, FileKind, ModalState, PaneState, PreviewMode,
        SortDir, StatusKind,
    },
    layout::{
        dialog_modal_layout, editor_modal_layout, viewer_modal_layout, AppLayout, FKeyAction,
        HitTarget, ModalHit, PaneLayout, PaneSide, PreviewAction, PreviewLayout, SortColumn,
        ToolbarAction, ROW_H,
    },
};

// Cohesive high-contrast dark-glass palette
const BG_CANVAS: Color = Color::rgb(14, 19, 30);
const BG_TOOLBAR: Color = Color::rgb(21, 28, 44);
const BG_PANE: Color = Color::rgb(17, 23, 36);
const BG_PANE_ALT: Color = Color::rgb(20, 27, 42);
const BG_INSET: Color = Color::rgb(11, 15, 25);
const BG_CARD_HDR: Color = Color::rgb(24, 33, 52);
const BG_BTN: Color = Color::rgb(30, 40, 60);
const BG_BTN_HOVER: Color = Color::rgb(40, 54, 82);
const BG_BTN_ACTIVE: Color = Color::rgb(26, 68, 118);

const HDR_ACT_TOP: Color = Color::rgb(24, 58, 102);
const HDR_ACT_BOT: Color = Color::rgb(18, 41, 74);
const HDR_INACT_TOP: Color = Color::rgb(25, 33, 49);
const HDR_INACT_BOT: Color = Color::rgb(21, 28, 42);

const BORDER_SUBTLE: Color = Color::rgb(42, 56, 82);
const BORDER_BRIGHT: Color = Color::rgb(68, 92, 130);
const ACCENT_CYAN: Color = Color::rgb(56, 189, 248);
const ACCENT_BLUE: Color = Color::rgb(37, 99, 235);
const ROW_SEL_ACTIVE: Color = Color::rgb(28, 76, 136);
const ROW_SEL_INACTIVE: Color = Color::rgb(27, 38, 58);
const ROW_HOVER: Color = Color::rgb(26, 36, 56);
const ROW_MARKED: Color = Color::rgb(49, 40, 23);
const ROW_MARKED_SEL: Color = Color::rgb(56, 78, 108);

const TXT_PRIMARY: Color = Color::rgb(241, 246, 252);
const TXT_SOFT: Color = Color::rgb(203, 216, 234);
const TXT_MUTED: Color = Color::rgb(138, 158, 188);
const TXT_DIM: Color = Color::rgb(96, 114, 144);
const COL_AMBER: Color = Color::rgb(251, 191, 36);
const COL_FOLDER: Color = Color::rgb(245, 179, 54);
const COL_SUCCESS: Color = Color::rgb(52, 211, 153);
const COL_DANGER: Color = Color::rgb(251, 113, 133);
const COL_DANGER_BG: Color = Color::rgb(124, 24, 52);
const COL_VIOLET: Color = Color::rgb(167, 139, 250);
const COL_ORANGE: Color = Color::rgb(251, 146, 60);

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &CommanderEngine,
    layout: &AppLayout,
    active_win: bool,
    hover: Option<HitTarget>,
    modal_hover: Option<ModalHit>,
) {
    widgets::draw_window_frame(surf, font, "DualPane Commander", active_win, true);
    let client = Rect::new(1, crate::layout::TITLEBAR_H, surf.width as i32 - 1, surf.height as i32 - 1);
    surf.fill_rect(client, BG_CANVAS);

    draw_toolbar(surf, font, engine, layout, hover);
    draw_pane(surf, font, engine, &engine.left, &layout.left, PaneSide::Left, hover);
    draw_pane(surf, font, engine, &engine.right, &layout.right, PaneSide::Right, hover);

    if let Some(prev_layout) = &layout.preview {
        draw_preview_panel(surf, font, engine, prev_layout, hover);
    }

    draw_fkey_bar(surf, font, layout, hover);
    draw_status_bar(surf, font, engine, layout);

    // Draw modal overlay on top if active
    match &engine.modal {
        ModalState::None => {}
        ModalState::Viewer { .. } => draw_viewer_modal(surf, font, engine, modal_hover),
        ModalState::Editor { .. } => draw_editor_modal(surf, font, engine, modal_hover),
        ModalState::Input { .. } => draw_input_modal(surf, font, engine, modal_hover),
        ModalState::ConfirmDelete { .. } => draw_delete_modal(surf, font, engine, modal_hover),
    }
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &CommanderEngine,
    layout: &AppLayout,
    hover: Option<HitTarget>,
) {
    surf.fill_rect(layout.toolbar_bg, BG_TOOLBAR);
    surf.fill_rect(
        Rect::new(
            layout.toolbar_bg.left,
            layout.toolbar_bg.bottom - 1,
            layout.toolbar_bg.right,
            layout.toolbar_bg.bottom,
        ),
        BORDER_SUBTLE,
    );

    let cwd = engine.active_pane().cwd.as_str();
    draw_pill(
        surf,
        font,
        layout.btn_home,
        "Home",
        cwd == crate::engine::HOME_DIR,
        hover == Some(HitTarget::Toolbar(ToolbarAction::GoHome)),
    );
    draw_pill(
        surf,
        font,
        layout.btn_work,
        "Work",
        cwd == crate::engine::WORKSPACE_DIR,
        hover == Some(HitTarget::Toolbar(ToolbarAction::GoWork)),
    );
    draw_pill(
        surf,
        font,
        layout.btn_docs,
        "Docs",
        cwd == crate::engine::WORKSPACE_DOCS_DIR,
        hover == Some(HitTarget::Toolbar(ToolbarAction::GoDocs)),
    );
    draw_pill(
        surf,
        font,
        layout.btn_apps,
        "Apps",
        cwd == crate::engine::APPS_DIR,
        hover == Some(HitTarget::Toolbar(ToolbarAction::GoApps)),
    );

    // Filter Box
    let filter = &engine.active_pane().filter;
    let fbox = layout.filter_box;
    surf.fill_rounded_rect(fbox, 5, BG_INSET);
    let fborder = if engine.filter_focused {
        ACCENT_CYAN
    } else if !filter.is_empty() {
        COL_AMBER
    } else if hover == Some(HitTarget::Toolbar(ToolbarAction::FocusFilter)) {
        BORDER_BRIGHT
    } else {
        BORDER_SUBTLE
    };
    surf.draw_rounded_outline(fbox, 5, fborder);
    let ty = fbox.top + (fbox.height() - FONT_H) / 2;
    let clip = Rect::new(fbox.left + 8, fbox.top + 2, fbox.right - 22, fbox.bottom - 2);
    if filter.is_empty() && !engine.filter_focused {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            fbox.left + 8,
            ty,
            "Filter active pane (/)",
            TXT_DIM,
            clip,
        );
    } else {
        let prefix = "Filter: ";
        let pen = fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            fbox.left + 8,
            ty,
            prefix,
            ACCENT_CYAN,
            clip,
        );
        let pen2 = fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            pen,
            ty,
            filter,
            TXT_PRIMARY,
            clip,
        );
        if engine.filter_focused {
            surf.fill_rect(Rect::from_xywh(pen2 + 1, fbox.top + 5, 2, fbox.height() - 10), ACCENT_CYAN);
        }
    }
    if !filter.is_empty() {
        let cb = layout.filter_clear;
        let chov = hover == Some(HitTarget::Toolbar(ToolbarAction::ClearFilter));
        surf.fill_rounded_rect(cb, 3, if chov { COL_DANGER_BG } else { BG_BTN });
        fonts::draw_text(surf, font, Weight::Bold, 12, cb.left + 6, cb.top + 2, "x", TXT_PRIMARY, cb);
    }

    // Right action pills
    draw_pill(
        surf,
        font,
        layout.btn_swap,
        "Swap",
        false,
        hover == Some(HitTarget::Toolbar(ToolbarAction::SwapPanes)),
    );
    draw_pill(
        surf,
        font,
        layout.btn_sync,
        "Sync=",
        false,
        hover == Some(HitTarget::Toolbar(ToolbarAction::SyncPanes)),
    );
    draw_pill(
        surf,
        font,
        layout.btn_hidden,
        if engine.show_hidden { ".* On" } else { ".* Off" },
        engine.show_hidden,
        hover == Some(HitTarget::Toolbar(ToolbarAction::ToggleHidden)),
    );
    draw_pill(
        surf,
        font,
        layout.btn_preview,
        if engine.preview_open { "Preview*" } else { "Preview" },
        engine.preview_open,
        hover == Some(HitTarget::Toolbar(ToolbarAction::TogglePreview)),
    );
    draw_pill(
        surf,
        font,
        layout.btn_refresh,
        "Refresh",
        false,
        hover == Some(HitTarget::Toolbar(ToolbarAction::Refresh)),
    );
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
) {
    let bg = if active {
        BG_BTN_ACTIVE
    } else if hovered {
        BG_BTN_HOVER
    } else {
        BG_BTN
    };
    let border = if active {
        ACCENT_CYAN
    } else if hovered {
        BORDER_BRIGHT
    } else {
        BORDER_SUBTLE
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    let w = fonts::text_width(Weight::Regular, 12, label);
    let tx = rect.left + ((rect.width() - w) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let ink = if active { TXT_PRIMARY } else { TXT_SOFT };
    fonts::draw_text(surf, font, Weight::Regular, 12, tx, ty, label, ink, rect);
}

fn draw_pane(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &CommanderEngine,
    pane: &PaneState,
    pl: &PaneLayout,
    side: PaneSide,
    hover: Option<HitTarget>,
) {
    let is_active = engine.active == side;
    surf.fill_rounded_rect(pl.frame, 6, BG_PANE);

    // Header gradient bar
    if is_active {
        surf.fill_vgrad_rect(
            Rect::new(pl.header.left + 1, pl.header.top + 1, pl.header.right - 1, pl.header.bottom),
            HDR_ACT_TOP,
            HDR_ACT_BOT,
        );
    } else {
        surf.fill_vgrad_rect(
            Rect::new(pl.header.left + 1, pl.header.top + 1, pl.header.right - 1, pl.header.bottom),
            HDR_INACT_TOP,
            HDR_INACT_BOT,
        );
    }

    // L / R pane badge
    surf.fill_rounded_rect(
        pl.badge,
        4,
        if is_active { ACCENT_CYAN } else { Color::rgb(48, 62, 88) },
    );
    let b_lbl = if side == PaneSide::Left { "L" } else { "R" };
    let b_ink = if is_active { Color::rgb(10, 18, 30) } else { TXT_SOFT };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        pl.badge.left + 6,
        pl.badge.top + 1,
        b_lbl,
        b_ink,
        pl.badge,
    );

    // Directory path string
    let path_disp = truncate_left(&pane.cwd, 38);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        pl.path_text.left,
        pl.header.top + (pl.header.height() - FONT_H) / 2,
        &path_disp,
        if is_active { TXT_PRIMARY } else { TXT_SOFT },
        pl.path_text,
    );

    // Up ".." and Sync "=" buttons
    draw_mini_header_btn(
        surf,
        font,
        pl.up_btn,
        "..",
        hover == Some(HitTarget::PaneUp(side)),
    );
    draw_mini_header_btn(
        surf,
        font,
        pl.eq_btn,
        "=",
        hover == Some(HitTarget::PaneEqual(side)),
    );

    // Column Header Bar
    surf.fill_rect(
        Rect::new(pl.col_bar.left + 1, pl.col_bar.top, pl.col_bar.right - 1, pl.col_bar.bottom),
        BG_CARD_HDR,
    );
    surf.fill_rect(
        Rect::new(pl.col_bar.left + 1, pl.col_bar.bottom - 1, pl.col_bar.right - 1, pl.col_bar.bottom),
        BORDER_SUBTLE,
    );
    draw_col_header(
        surf,
        font,
        pl.col_name,
        "Name",
        pane.sort_col == SortColumn::Name,
        pane.sort_dir,
        hover == Some(HitTarget::PaneSort(side, SortColumn::Name)),
        false,
    );
    draw_col_header(
        surf,
        font,
        pl.col_ext,
        "Ext",
        pane.sort_col == SortColumn::Ext,
        pane.sort_dir,
        hover == Some(HitTarget::PaneSort(side, SortColumn::Ext)),
        false,
    );
    draw_col_header(
        surf,
        font,
        pl.col_size,
        "Size",
        pane.sort_col == SortColumn::Size,
        pane.sort_dir,
        hover == Some(HitTarget::PaneSort(side, SortColumn::Size)),
        true,
    );
    // Subtle vertical column dividers
    surf.fill_rect(Rect::new(pl.col_ext.left, pl.col_bar.top + 3, pl.col_ext.left + 1, pl.col_bar.bottom - 3), BORDER_SUBTLE);
    surf.fill_rect(Rect::new(pl.col_size.left, pl.col_bar.top + 3, pl.col_size.left + 1, pl.col_bar.bottom - 3), BORDER_SUBTLE);

    // File rows
    for row_i in 0..pl.visible_rows {
        let entry_idx = pane.scroll + row_i;
        let row_rect = pl.row_rect(row_i);
        let row_y = row_rect.top;
        let Some(entry) = pane.entries.get(entry_idx) else {
            // Empty zebra backdrop
            let bg = if row_i % 2 == 1 { BG_PANE_ALT } else { BG_PANE };
            surf.fill_rect(row_rect, bg);
            continue;
        };

        let is_cursor = entry_idx == pane.cursor;
        let is_marked = !entry.is_parent && pane.is_marked(&entry.name);
        let is_hover = hover == Some(HitTarget::PaneRow(side, row_i));

        let row_bg = if is_cursor && is_active {
            if is_marked { ROW_MARKED_SEL } else { ROW_SEL_ACTIVE }
        } else if is_marked {
            ROW_MARKED
        } else if is_cursor {
            ROW_SEL_INACTIVE
        } else if is_hover {
            ROW_HOVER
        } else if row_i % 2 == 1 {
            BG_PANE_ALT
        } else {
            BG_PANE
        };
        surf.fill_rect(row_rect, row_bg);

        if is_cursor && is_active {
            surf.fill_rect(Rect::from_xywh(row_rect.left, row_y, 3, ROW_H), ACCENT_CYAN);
        } else if is_marked {
            surf.fill_rect(Rect::from_xywh(row_rect.left, row_y, 3, ROW_H), COL_AMBER);
        } else if is_cursor {
            surf.draw_rect_outline(row_rect, Color::rgb(62, 86, 122), 1);
        }

        // Crisp mini icon
        draw_entry_icon(surf, row_rect.left + 7, row_y + 4, entry);

        // Mark asterisk if multi-selected
        let name_x = row_rect.left + 24;
        let text_y = row_y + (ROW_H - FONT_H) / 2;
        let name_clip = Rect::new(name_x, row_y, pl.col_ext.left - 4, row_y + ROW_H);
        let name_color = if is_marked {
            COL_AMBER
        } else if is_cursor && is_active {
            TXT_PRIMARY
        } else if entry.is_dir {
            Color::rgb(252, 224, 152)
        } else {
            TXT_SOFT
        };
        let shown_name = if is_marked {
            format!("* {}", truncate_right(&entry.name, 26))
        } else {
            truncate_right(&entry.name, 28)
        };
        fonts::draw_text(
            surf,
            font,
            if entry.is_dir || (is_cursor && is_active) { Weight::Bold } else { Weight::Regular },
            12,
            name_x,
            text_y,
            &shown_name,
            name_color,
            name_clip,
        );

        // Extension column
        let ext_clip = Rect::new(pl.col_ext.left + 4, row_y, pl.col_size.left - 2, row_y + ROW_H);
        if entry.is_parent {
            fonts::draw_text(surf, font, Weight::Regular, 12, ext_clip.left, text_y, "UP", ACCENT_CYAN, ext_clip);
        } else if entry.is_dir {
            fonts::draw_text(surf, font, Weight::Regular, 12, ext_clip.left, text_y, "DIR", COL_FOLDER, ext_clip);
        } else if !entry.ext().is_empty() {
            let ext_up = entry.ext().to_ascii_uppercase();
            let ext_col = kind_color(entry.kind());
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                ext_clip.left,
                text_y,
                &truncate_right(&ext_up, 6),
                ext_col,
                ext_clip,
            );
        }

        // Size column (right-aligned)
        let size_str = if entry.is_parent {
            String::from("<UP>")
        } else if entry.is_dir {
            String::from("<DIR>")
        } else {
            format_size(entry.size)
        };
        let sw = fonts::text_width(Weight::Regular, 12, &size_str);
        let sx = (pl.col_size.right - sw - 4).max(pl.col_size.left + 2);
        let size_col = if entry.is_dir {
            TXT_MUTED
        } else if is_cursor && is_active {
            TXT_PRIMARY
        } else {
            TXT_MUTED
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            sx,
            text_y,
            &size_str,
            size_col,
            Rect::new(pl.col_size.left + 2, row_y, pl.col_size.right, row_y + ROW_H),
        );
    }

    // Scrollbar
    draw_scrollbar(surf, pl.scrollbar, pane.entries.len(), pl.visible_rows, pane.scroll, is_active);

    // Pane Footer
    surf.fill_rect(pl.footer, BG_CARD_HDR);
    surf.fill_rect(
        Rect::new(pl.footer.left, pl.footer.top, pl.footer.right, pl.footer.top + 1),
        BORDER_SUBTLE,
    );
    let (_, _, _, marked_n, _) = pane.summary_counts();
    let left_summary = pane_summary_text(pane);
    let fy = pl.footer.top + (pl.footer.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        pl.footer.left + 8,
        fy,
        &left_summary,
        if marked_n > 0 { COL_AMBER } else { TXT_MUTED },
        Rect::new(pl.footer.left + 6, pl.footer.top, pl.footer.right - 95, pl.footer.bottom),
    );
    if let Some(free) = pane.free_bytes {
        let free_txt = format!("Free {}", format_size(free));
        let fw = fonts::text_width(Weight::Regular, 12, &free_txt);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            (pl.footer.right - fw - 8).max(pl.footer.left + 6),
            fy,
            &free_txt,
            TXT_DIM,
            pl.footer,
        );
    }

    // Crisp outer frame border (cyan glow for active pane)
    surf.draw_rounded_outline(
        pl.frame,
        6,
        if is_active { ACCENT_CYAN } else { BORDER_SUBTLE },
    );
}

fn draw_mini_header_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    hovered: bool,
) {
    surf.fill_rounded_rect(rect, 4, if hovered { BG_BTN_HOVER } else { BG_BTN });
    surf.draw_rounded_outline(rect, 4, if hovered { ACCENT_CYAN } else { BORDER_SUBTLE });
    let w = fonts::text_width(Weight::Bold, 12, label);
    let x = rect.left + ((rect.width() - w) / 2).max(1);
    let y = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 12, x, y, label, TXT_PRIMARY, rect);
}

#[allow(clippy::too_many_arguments)]
fn draw_col_header(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    sorted: bool,
    dir: SortDir,
    hovered: bool,
    align_right: bool,
) {
    if hovered {
        surf.fill_rect(Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1), BG_BTN);
    }
    let text = if sorted {
        format!("{} {}", label, if dir == SortDir::Asc { "^" } else { "v" })
    } else {
        String::from(label)
    };
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let tx = if align_right {
        let w = fonts::text_width(Weight::Bold, 12, &text);
        (rect.right - w - 6).max(rect.left + 4)
    } else {
        rect.left + 6
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        tx,
        ty,
        &text,
        if sorted { ACCENT_CYAN } else { TXT_MUTED },
        rect,
    );
}

fn draw_scrollbar(
    surf: &mut SurfaceMut<'_>,
    track: Rect,
    total: usize,
    visible: usize,
    scroll: usize,
    active: bool,
) {
    surf.fill_rounded_rect(track, 3, BG_INSET);
    if total <= visible || track.height() < 12 {
        return;
    }
    let th = track.height();
    let thumb_h = ((th as i64 * visible as i64) / total as i64).clamp(18, th as i64) as i32;
    let max_scroll = total.saturating_sub(visible).max(1);
    let max_y = (th - thumb_h).max(0);
    let thumb_y = track.top + ((max_y as i64 * scroll as i64) / max_scroll as i64) as i32;
    let thumb = Rect::from_xywh(track.left + 1, thumb_y, track.width() - 2, thumb_h);
    surf.fill_rounded_rect(
        thumb,
        2,
        if active { Color::rgb(64, 134, 200) } else { Color::rgb(52, 68, 96) },
    );
}

fn draw_entry_icon(surf: &mut SurfaceMut<'_>, x: i32, y: i32, entry: &FileEntry) {
    if entry.is_parent {
        // Crisp up-directory arrow
        surf.fill_rect(Rect::from_xywh(x + 5, y + 2, 2, 8), ACCENT_CYAN);
        surf.fill_rect(Rect::from_xywh(x + 3, y + 4, 6, 2), ACCENT_CYAN);
        surf.fill_rect(Rect::from_xywh(x + 2, y + 5, 2, 2), ACCENT_CYAN);
        surf.fill_rect(Rect::from_xywh(x + 8, y + 5, 2, 2), ACCENT_CYAN);
        surf.fill_rect(Rect::from_xywh(x + 5, y + 9, 6, 2), ACCENT_CYAN);
        return;
    }
    if entry.is_dir {
        // Classic folder icon
        surf.fill_rect(Rect::from_xywh(x + 1, y + 2, 5, 2), Color::rgb(214, 146, 36));
        surf.fill_rounded_rect(Rect::from_xywh(x + 1, y + 4, 11, 8), 1, COL_FOLDER);
        surf.fill_rect(Rect::from_xywh(x + 2, y + 5, 9, 1), Color::rgb(254, 224, 138));
        return;
    }
    let accent = kind_color(entry.kind());
    // File page silhouette with colored header strip
    surf.fill_rect(Rect::from_xywh(x + 2, y + 1, 8, 11), Color::rgb(42, 56, 82));
    surf.fill_rect(Rect::from_xywh(x + 3, y + 2, 6, 9), Color::rgb(22, 30, 48));
    surf.fill_rect(Rect::from_xywh(x + 3, y + 2, 6, 2), accent);
    surf.fill_rect(Rect::from_xywh(x + 4, y + 6, 4, 1), TXT_MUTED);
    surf.fill_rect(Rect::from_xywh(x + 4, y + 8, 3, 1), TXT_DIM);
}

fn kind_color(kind: FileKind) -> Color {
    match kind {
        FileKind::Parent => ACCENT_CYAN,
        FileKind::Directory => COL_FOLDER,
        FileKind::Markdown => ACCENT_CYAN,
        FileKind::Code => COL_VIOLET,
        FileKind::Config => COL_SUCCESS,
        FileKind::Script => Color::rgb(74, 222, 128),
        FileKind::Data => COL_ORANGE,
        FileKind::Text => TXT_SOFT,
        FileKind::Binary => TXT_MUTED,
    }
}

fn draw_preview_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &CommanderEngine,
    pl: &PreviewLayout,
    hover: Option<HitTarget>,
) {
    let p = &engine.preview;

    // 1. Metadata Card (left)
    surf.fill_rounded_rect(pl.meta_card, 6, BG_PANE);
    surf.fill_rect(
        Rect::new(pl.meta_header.left + 1, pl.meta_header.top + 1, pl.meta_header.right - 1, pl.meta_header.bottom),
        BG_CARD_HDR,
    );
    surf.fill_rect(
        Rect::new(pl.meta_header.left + 1, pl.meta_header.bottom - 1, pl.meta_header.right - 1, pl.meta_header.bottom),
        BORDER_SUBTLE,
    );
    let kind_col = kind_color(p.kind);
    surf.fill_circle(pl.meta_header.left + 11, pl.meta_header.top + 11, 4, kind_col, pl.meta_header);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        pl.meta_header.left + 20,
        pl.meta_header.top + 3,
        &truncate_right(&p.name, 24),
        TXT_PRIMARY,
        Rect::new(pl.meta_header.left + 18, pl.meta_header.top, pl.meta_header.right - 6, pl.meta_header.bottom),
    );

    let kv_clip = Rect::new(pl.meta_card.left + 10, pl.meta_header.bottom + 2, pl.meta_card.right - 8, pl.inspect_btn.top - 2);
    let info_val = if p.is_dir {
        format!(
            "{} {}  [{}]",
            p.item_count,
            plural(p.item_count, "item", "items"),
            format_attrs(p.attr, true)
        )
    } else {
        format!(
            "{}  ({} ln)  [{}]",
            format_size(p.size),
            p.line_count,
            format_attrs(p.attr, false)
        )
    };
    let rows = [
        ("Type", String::from(p.kind.label())),
        ("Spec", info_val),
        ("Mod", format_dos_datetime(p.mod_date, p.mod_time)),
        ("Dest", truncate_left(&engine.other_pane().cwd, 24)),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let ry = pl.meta_header.bottom + 4 + (i as i32) * 16;
        fonts::draw_text(surf, font, Weight::Bold, 12, kv_clip.left, ry, k, TXT_DIM, kv_clip);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            kv_clip.left + 40,
            ry,
            v,
            if i == 0 { kind_col } else { TXT_SOFT },
            kv_clip,
        );
    }

    draw_pill(
        surf,
        font,
        pl.inspect_btn,
        "Inspect (F3)",
        false,
        hover == Some(HitTarget::Preview(PreviewAction::Inspect)),
    );
    draw_pill(
        surf,
        font,
        pl.copy_path_btn,
        "Copy Path",
        false,
        hover == Some(HitTarget::Preview(PreviewAction::CopyPath)),
    );
    surf.draw_rounded_outline(pl.meta_card, 6, BORDER_SUBTLE);

    // 2. Live Preview Card (right)
    surf.fill_rounded_rect(pl.content_card, 6, BG_INSET);
    surf.fill_rect(
        Rect::new(pl.content_header.left + 1, pl.content_header.top + 1, pl.content_header.right - 1, pl.content_header.bottom),
        BG_CARD_HDR,
    );
    surf.fill_rect(
        Rect::new(pl.content_header.left + 1, pl.content_header.bottom - 1, pl.content_header.right - 1, pl.content_header.bottom),
        BORDER_SUBTLE,
    );
    let hdr_txt = format!("QUICK PREVIEW — {}", truncate_left(&p.path, 48));
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        pl.content_header.left + 10,
        pl.content_header.top + 3,
        &hdr_txt,
        TXT_SOFT,
        Rect::new(pl.content_header.left + 8, pl.content_header.top, pl.mode_text_btn.left - 6, pl.content_header.bottom),
    );

    draw_pill(
        surf,
        font,
        pl.mode_text_btn,
        "Text",
        engine.preview_mode == PreviewMode::Text,
        hover == Some(HitTarget::Preview(PreviewAction::ModeText)),
    );
    draw_pill(
        surf,
        font,
        pl.mode_hex_btn,
        "Hex",
        engine.preview_mode == PreviewMode::Hex,
        hover == Some(HitTarget::Preview(PreviewAction::ModeHex)),
    );

    // Preview Body (5 crisp lines)
    let body = pl.content_body;
    match engine.preview_mode {
        PreviewMode::Text => {
            for (i, line) in p.text_lines.iter().take(5).enumerate() {
                let y = body.top + (i as i32) * 18;
                let ln = format!("{:02}", i + 1);
                surf.draw_text_8x16(font, body.left + 4, y, &ln, TXT_DIM, None, body);
                let line_col = preview_line_color(line, p.is_dir);
                let text_clip = Rect::new(body.left + 26, y, body.right - 4, y + 17);
                fonts::draw_text(surf, font, Weight::Regular, 12, body.left + 28, y, line, line_col, text_clip);
            }
        }
        PreviewMode::Hex => {
            for (i, line) in p.hex_lines.iter().take(5).enumerate() {
                let y = body.top + (i as i32) * 18;
                surf.draw_text_8x16(font, body.left + 4, y, line, COL_SUCCESS, None, body);
            }
        }
    }
    surf.draw_rounded_outline(pl.content_card, 6, BORDER_SUBTLE);
}

fn preview_line_color(line: &str, is_dir: bool) -> Color {
    let trimmed = line.trim_start();
    if is_dir {
        if trimmed.starts_with("[DIR]") {
            return COL_FOLDER;
        }
        return TXT_SOFT;
    }
    if trimmed.starts_with("# ") || trimmed.starts_with("## ") {
        ACCENT_CYAN
    } else if trimmed.starts_with('#') || trimmed.starts_with("//") {
        Color::rgb(112, 168, 164)
    } else if trimmed.starts_with('[') && trimmed.ends_with(']') {
        COL_AMBER
    } else if trimmed.starts_with("- ") || trimmed.starts_with("[x]") {
        COL_SUCCESS
    } else {
        TXT_SOFT
    }
}

fn draw_fkey_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    layout: &AppLayout,
    hover: Option<HitTarget>,
) {
    for &(act, rect) in &layout.fkeys {
        let hovered = hover == Some(HitTarget::FKey(act));
        let (key_lbl, name_lbl, danger) = match act {
            FKeyAction::View => ("F3", "View", false),
            FKeyAction::Edit => ("F4", "Edit", false),
            FKeyAction::Copy => ("F5", "Copy", false),
            FKeyAction::Move => ("F6", "Move", false),
            FKeyAction::Rename => ("Rn", "Rename", false),
            FKeyAction::MkDir => ("F7", "MkDir", false),
            FKeyAction::Delete => ("F8", "Delete", true),
        };
        let bg = if danger {
            if hovered { Color::rgb(108, 24, 48) } else { Color::rgb(52, 22, 34) }
        } else if hovered {
            BG_BTN_HOVER
        } else {
            BG_BTN
        };
        let border = if danger {
            if hovered { COL_DANGER } else { Color::rgb(138, 42, 68) }
        } else if hovered {
            ACCENT_CYAN
        } else {
            BORDER_SUBTLE
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);

        // Hotkey pill inside left edge
        let badge = Rect::from_xywh(rect.left + 5, rect.top + 5, 28, rect.height() - 10);
        surf.fill_rounded_rect(
            badge,
            3,
            if danger { COL_DANGER_BG } else { Color::rgb(20, 48, 84) },
        );
        let bw = fonts::text_width(Weight::Bold, 12, key_lbl);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            badge.left + ((badge.width() - bw) / 2).max(1),
            badge.top + (badge.height() - FONT_H) / 2,
            key_lbl,
            if danger { COL_DANGER } else { ACCENT_CYAN },
            badge,
        );

        let lx = badge.right + 8;
        let ly = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            lx,
            ly,
            name_lbl,
            if danger { Color::rgb(254, 205, 211) } else { TXT_PRIMARY },
            rect,
        );
    }
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &CommanderEngine,
    layout: &AppLayout,
) {
    let sb = layout.status_bar;
    surf.fill_rounded_rect(sb, 4, BG_TOOLBAR);
    surf.draw_rounded_outline(sb, 4, BORDER_SUBTLE);
    let dot_col = match engine.status_kind {
        StatusKind::Info => ACCENT_CYAN,
        StatusKind::Success => COL_SUCCESS,
        StatusKind::Error => COL_DANGER,
    };
    surf.fill_circle(sb.left + 11, sb.top + sb.height() / 2, 4, dot_col, sb);

    let hint = "Tab:Pane  Space:Mark  /:Filter  Ctrl+U:Swap";
    let hw = fonts::text_width(Weight::Regular, 12, hint);
    let hint_x = sb.right - hw - 10;
    let ty = sb.top + (sb.height() - FONT_H) / 2;

    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sb.left + 22,
        ty,
        &engine.status,
        if engine.status_kind == StatusKind::Error { COL_DANGER } else { TXT_SOFT },
        Rect::new(sb.left + 20, sb.top, (hint_x - 10).max(sb.left + 40), sb.bottom),
    );
    fonts::draw_text(surf, font, Weight::Regular, 12, hint_x, ty, hint, TXT_DIM, sb);
}

// ============================================================================
// Modal Overlays
// ============================================================================

fn draw_modal_backdrop(surf: &mut SurfaceMut<'_>, card: Rect) {
    let client = Rect::new(1, crate::layout::TITLEBAR_H, surf.width as i32 - 1, surf.height as i32 - 1);
    surf.fill_rect_alpha(client, Color::rgb(4, 7, 14), 165);
    surf.draw_drop_shadow(card, 8, 12, client);
}

fn draw_viewer_modal(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &CommanderEngine,
    modal_hover: Option<ModalHit>,
) {
    let ModalState::Viewer {
        path,
        title,
        text_lines,
        hex_lines,
        mode,
        scroll,
        size,
        ..
    } = &engine.modal
    else {
        return;
    };
    let vl = viewer_modal_layout();
    draw_modal_backdrop(surf, vl.card);
    surf.fill_rounded_rect(vl.card, 8, BG_PANE);
    surf.fill_vgrad_rect(
        Rect::new(vl.header.left + 1, vl.header.top + 1, vl.header.right - 1, vl.header.bottom),
        HDR_ACT_TOP,
        HDR_ACT_BOT,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        vl.header.left + 12,
        vl.header.top + (vl.header.height() - FONT_H) / 2,
        &format!("F3 Viewer — {}", truncate_right(title, 36)),
        TXT_PRIMARY,
        Rect::new(vl.header.left + 10, vl.header.top, vl.btn_text.left - 8, vl.header.bottom),
    );
    draw_pill(
        surf,
        font,
        vl.btn_text,
        "Text",
        *mode == PreviewMode::Text,
        modal_hover == Some(ModalHit::ViewerModeText),
    );
    draw_pill(
        surf,
        font,
        vl.btn_hex,
        "Hex",
        *mode == PreviewMode::Hex,
        modal_hover == Some(ModalHit::ViewerModeHex),
    );
    draw_pill(
        surf,
        font,
        vl.btn_copy,
        "Copy",
        false,
        modal_hover == Some(ModalHit::ViewerCopy),
    );
    draw_pill(
        surf,
        font,
        vl.btn_close,
        "Close",
        false,
        modal_hover == Some(ModalHit::ViewerClose),
    );

    surf.fill_rounded_rect(vl.body, 4, BG_INSET);
    surf.draw_rounded_outline(vl.body, 4, BORDER_SUBTLE);

    let lines = match mode {
        PreviewMode::Text => text_lines,
        PreviewMode::Hex => hex_lines,
    };
    for i in 0..vl.visible_lines {
        let idx = *scroll + i;
        let Some(line) = lines.get(idx) else { break };
        let y = vl.body.top + 4 + (i as i32) * 18;
        if *mode == PreviewMode::Text {
            let ln = format!("{:03}", idx + 1);
            surf.draw_text_8x16(font, vl.body.left + 6, y, &ln, TXT_DIM, None, vl.body);
            let col = preview_line_color(line, false);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                vl.body.left + 38,
                y,
                line,
                col,
                Rect::new(vl.body.left + 36, y, vl.body.right - 8, y + 18),
            );
        } else {
            surf.draw_text_8x16(font, vl.body.left + 8, y, line, COL_SUCCESS, None, vl.body);
        }
    }

    let foot_txt = format!(
        "{}  •  {}  •  Line {}/{}  •  Up/Dn/PgUp/PgDn Scroll • Esc Close",
        truncate_left(path, 38),
        format_size(*size),
        (*scroll + 1).min(lines.len().max(1)),
        lines.len().max(1)
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        vl.footer.left + 12,
        vl.footer.top + 4,
        &foot_txt,
        TXT_MUTED,
        vl.footer,
    );
    surf.draw_rounded_outline(vl.card, 8, ACCENT_CYAN);
}

fn draw_editor_modal(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &CommanderEngine,
    modal_hover: Option<ModalHit>,
) {
    let ModalState::Editor {
        title,
        lines,
        cursor_row,
        cursor_col,
        scroll,
        dirty,
        ..
    } = &engine.modal
    else {
        return;
    };
    let el = editor_modal_layout();
    draw_modal_backdrop(surf, el.card);
    surf.fill_rounded_rect(el.card, 8, BG_PANE);
    surf.fill_vgrad_rect(
        Rect::new(el.header.left + 1, el.header.top + 1, el.header.right - 1, el.header.bottom),
        HDR_ACT_TOP,
        HDR_ACT_BOT,
    );
    let mark = if *dirty { " *" } else { "" };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        el.header.left + 12,
        el.header.top + (el.header.height() - FONT_H) / 2,
        &format!("F4 Quick Editor — {}{mark}", truncate_right(title, 40)),
        TXT_PRIMARY,
        el.header,
    );

    surf.fill_rounded_rect(el.body, 4, BG_INSET);
    surf.draw_rounded_outline(el.body, 4, ACCENT_CYAN);

    for i in 0..el.visible_lines {
        let row = *scroll + i;
        let Some(line) = lines.get(row) else { break };
        let y = el.body.top + 6 + (i as i32) * 18;
        if row == *cursor_row {
            surf.fill_rect(
                Rect::new(el.body.left + 2, y - 1, el.body.right - 2, y + 17),
                Color::rgb(20, 34, 58),
            );
        }
        let ln = format!("{:03}", row + 1);
        surf.draw_text_8x16(font, el.body.left + 6, y, &ln, TXT_DIM, None, el.body);
        let text_x = el.body.left + 38;
        let clip = Rect::new(text_x, y, el.body.right - 6, y + 17);
        surf.draw_text_8x16(font, text_x, y, line, TXT_PRIMARY, None, clip);
        if row == *cursor_row {
            let cx = text_x + (*cursor_col as i32) * 8;
            if cx >= text_x && cx < el.body.right - 6 {
                surf.fill_rect(Rect::from_xywh(cx, y, 2, 16), ACCENT_CYAN);
            }
        }
    }

    let info = format!(
        "Ln {}, Col {}  •  {} lines  •  Ctrl+S Save  •  Esc Cancel",
        cursor_row + 1,
        cursor_col + 1,
        lines.len()
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        el.footer.left + 12,
        el.footer.top + 12,
        &info,
        TXT_MUTED,
        Rect::new(el.footer.left + 10, el.footer.top, el.btn_save.left - 8, el.footer.bottom),
    );
    draw_modal_btn(
        surf,
        font,
        el.btn_save,
        "Save",
        if modal_hover == Some(ModalHit::EditorSave) { Color::rgb(52, 118, 246) } else { ACCENT_BLUE },
        ACCENT_CYAN,
    );
    draw_modal_btn(
        surf,
        font,
        el.btn_cancel,
        "Cancel",
        if modal_hover == Some(ModalHit::EditorCancel) { BG_BTN_HOVER } else { BG_BTN },
        if modal_hover == Some(ModalHit::EditorCancel) { ACCENT_CYAN } else { BORDER_BRIGHT },
    );
    surf.draw_rounded_outline(el.card, 8, ACCENT_CYAN);
}

fn draw_input_modal(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &CommanderEngine,
    modal_hover: Option<ModalHit>,
) {
    let ModalState::Input {
        title,
        prompt,
        value,
        error,
        ..
    } = &engine.modal
    else {
        return;
    };
    let dl = dialog_modal_layout();
    draw_modal_backdrop(surf, dl.card);
    surf.fill_rounded_rect(dl.card, 8, BG_PANE);
    surf.fill_vgrad_rect(
        Rect::new(dl.header.left + 1, dl.header.top + 1, dl.header.right - 1, dl.header.bottom),
        HDR_ACT_TOP,
        HDR_ACT_BOT,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        dl.header.left + 14,
        dl.header.top + (dl.header.height() - FONT_H) / 2,
        title,
        TXT_PRIMARY,
        dl.header,
    );

    let prompt_shown = truncate_right(prompt, 56);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        14,
        dl.card.left + 18,
        dl.card.top + 52,
        &prompt_shown,
        TXT_SOFT,
        Rect::new(dl.card.left + 16, dl.card.top + 46, dl.card.right - 16, dl.input.top - 4),
    );

    // Input field with crisp caret
    surf.fill_rounded_rect(dl.input, 5, BG_INSET);
    surf.draw_rounded_outline(dl.input, 5, ACCENT_CYAN);
    let text_clip = Rect::new(dl.input.left + 8, dl.input.top + 2, dl.input.right - 8, dl.input.bottom - 2);
    let shown = truncate_left(value, 52);
    let ty = dl.input.top + (dl.input.height() - FONT_H) / 2;
    surf.draw_text_8x16(font, text_clip.left, ty, &shown, TXT_PRIMARY, None, text_clip);
    let caret_x = (text_clip.left + (shown.chars().count() as i32) * 8 + 1).min(text_clip.right - 3);
    surf.fill_rect(Rect::from_xywh(caret_x, dl.input.top + 6, 2, dl.input.height() - 12), ACCENT_CYAN);

    if !error.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            dl.card.left + 18,
            dl.input.bottom + 8,
            error,
            COL_DANGER,
            Rect::new(dl.card.left + 16, dl.input.bottom + 4, dl.card.right - 16, dl.btn_ok.top - 4),
        );
    }

    draw_modal_btn(
        surf,
        font,
        dl.btn_ok,
        "Confirm",
        if modal_hover == Some(ModalHit::ConfirmOk) { Color::rgb(52, 118, 246) } else { ACCENT_BLUE },
        ACCENT_CYAN,
    );
    draw_modal_btn(
        surf,
        font,
        dl.btn_cancel,
        "Cancel",
        if modal_hover == Some(ModalHit::ConfirmCancel) { BG_BTN_HOVER } else { BG_BTN },
        if modal_hover == Some(ModalHit::ConfirmCancel) { ACCENT_CYAN } else { BORDER_BRIGHT },
    );
    surf.draw_rounded_outline(dl.card, 8, ACCENT_CYAN);
}

fn draw_delete_modal(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    engine: &CommanderEngine,
    modal_hover: Option<ModalHit>,
) {
    let ModalState::ConfirmDelete { targets, summary } = &engine.modal else {
        return;
    };
    let dl = dialog_modal_layout();
    draw_modal_backdrop(surf, dl.card);
    surf.fill_rounded_rect(dl.card, 8, BG_PANE);
    surf.fill_vgrad_rect(
        Rect::new(dl.header.left + 1, dl.header.top + 1, dl.header.right - 1, dl.header.bottom),
        Color::rgb(130, 24, 52),
        Color::rgb(92, 18, 38),
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        dl.header.left + 14,
        dl.header.top + (dl.header.height() - FONT_H) / 2,
        "F8 Safe Delete Confirmation",
        TXT_PRIMARY,
        dl.header,
    );

    let clip = Rect::new(dl.card.left + 18, dl.header.bottom + 10, dl.card.right - 18, dl.btn_ok.top - 8);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        clip.left,
        clip.top + 4,
        &format!("Permanently delete {summary}?"),
        Color::rgb(254, 205, 211),
        clip,
    );
    if let Some(first) = targets.first() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            clip.left,
            clip.top + 32,
            &format!("Target: {}", truncate_left(first, 50)),
            TXT_SOFT,
            clip,
        );
    }
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        clip.left,
        clip.top + 56,
        "Protected OS directories (/home, /home/apps, .appdata) are blocked.",
        TXT_MUTED,
        clip,
    );

    draw_modal_btn(
        surf,
        font,
        dl.btn_ok,
        "Delete",
        if modal_hover == Some(ModalHit::ConfirmOk) { Color::rgb(156, 30, 64) } else { COL_DANGER_BG },
        COL_DANGER,
    );
    draw_modal_btn(
        surf,
        font,
        dl.btn_cancel,
        "Cancel",
        if modal_hover == Some(ModalHit::ConfirmCancel) { BG_BTN_HOVER } else { BG_BTN },
        if modal_hover == Some(ModalHit::ConfirmCancel) { ACCENT_CYAN } else { BORDER_BRIGHT },
    );
    surf.draw_rounded_outline(dl.card, 8, COL_DANGER);
}

fn draw_modal_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    bg: Color,
    border: Color,
) {
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    let w = fonts::text_width(Weight::Bold, 14, label);
    let x = rect.left + ((rect.width() - w) / 2).max(2);
    let y = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 14, x, y, label, TXT_PRIMARY, rect);
}
