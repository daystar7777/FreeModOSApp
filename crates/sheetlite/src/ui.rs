//! High-contrast, dark-glass & theme-aware native `uitk` renderer for SheetLite.

use crate::{
    csv_io::format_bytes,
    engine::{
        ColumnStats, NumberFormat, QuickFormula, SavedFileEntry, Sheet, Workbook, COLS,
    },
    formula::{col_to_letters, CellAddr, CellValue},
    layout::{
        FocusTarget, Hit, Layout, SideTab, VISIBLE_COLS, VISIBLE_FILES, VISIBLE_ROWS,
    },
    state::StatusTone,
};
use alloc::{format, string::String};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{desktop_theme, fonts, fonts::Weight, widgets};

pub struct UiSnapshot<'a> {
    pub layout: &'a Layout,
    pub workbook: &'a Workbook,
    pub active_title: &'a str,
    pub window_active: bool,
    pub side_tab: SideTab,
    pub focus: FocusTarget,
    pub formula_buf: &'a str,
    pub formula_caret: usize,
    pub filter_caret: usize,
    pub files: &'a [SavedFileEntry],
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub status_msg: &'a str,
    pub status_tone: StatusTone,
}

struct Colors {
    dark: bool,
    bg: Color,
    panel: Color,
    raised: Color,
    inset: Color,
    line: Color,
    grid_line: Color,
    header_bg: Color,
    header_active_bg: Color,
    zebra: Color,
    summary_bg: Color,
    text: Color,
    muted: Color,
    brand: Color,
    brand_soft: Color,
    cyan: Color,
    amber: Color,
    danger: Color,
    danger_soft: Color,
    hover_bg: Color,
    pressed_bg: Color,
}

impl Colors {
    fn from_desktop() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        let surface = Color::from_xrgb_u32(p.surface);
        let dark = (surface.r as u16 + surface.g as u16 + surface.b as u16) < 384;
        if dark {
            Self {
                dark: true,
                bg: Color::from_xrgb_u32(p.bar),
                panel: Color::from_xrgb_u32(p.surface),
                raised: Color::from_xrgb_u32(p.raised),
                inset: Color::from_xrgb_u32(p.inset),
                line: Color::from_xrgb_u32(p.line),
                grid_line: Color::rgb(42, 56, 76),
                header_bg: Color::rgb(26, 38, 54),
                header_active_bg: Color::rgb(26, 62, 56),
                zebra: Color::rgb(23, 34, 48),
                summary_bg: Color::rgb(25, 42, 58),
                text: Color::from_xrgb_u32(p.text),
                muted: Color::from_xrgb_u32(p.muted),
                brand: Color::rgb(52, 211, 153),
                brand_soft: Color::rgb(20, 66, 52),
                cyan: Color::rgb(56, 189, 248),
                amber: Color::rgb(251, 191, 36),
                danger: Color::rgb(251, 113, 133),
                danger_soft: Color::rgb(78, 28, 42),
                hover_bg: Color::rgb(46, 64, 88),
                pressed_bg: Color::rgb(30, 48, 70),
            }
        } else {
            Self {
                dark: false,
                bg: Color::from_xrgb_u32(p.bar),
                panel: Color::from_xrgb_u32(p.surface),
                raised: Color::from_xrgb_u32(p.raised),
                inset: Color::from_xrgb_u32(p.inset),
                line: Color::from_xrgb_u32(p.line),
                grid_line: Color::rgb(205, 199, 188),
                header_bg: Color::rgb(233, 229, 220),
                header_active_bg: Color::rgb(204, 236, 218),
                zebra: Color::rgb(249, 246, 239),
                summary_bg: Color::rgb(232, 240, 234),
                text: Color::from_xrgb_u32(p.text),
                muted: Color::from_xrgb_u32(p.muted),
                brand: Color::rgb(21, 128, 61),
                brand_soft: Color::rgb(210, 242, 220),
                cyan: Color::rgb(2, 132, 199),
                amber: Color::rgb(180, 83, 9),
                danger: Color::rgb(190, 18, 60),
                danger_soft: Color::rgb(253, 222, 228),
                hover_bg: Color::rgb(225, 219, 208),
                pressed_bg: Color::rgb(212, 206, 194),
            }
        }
    }
}

pub fn paint(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, ui: &UiSnapshot<'_>) {
    let c = Colors::from_desktop();
    let sheet = ui.workbook.active_sheet();
    let stats = sheet.column_stats(sheet.cursor_col);

    // Window frame & client backdrop
    widgets::draw_window_frame_themed(
        surf,
        font,
        ui.active_title,
        ui.window_active,
        true,
        desktop_theme(),
    );
    let client_area = Rect::new(1, 32, (surf.width as i32) - 1, (surf.height as i32) - 1);
    surf.fill_rect(client_area, c.bg);

    draw_toolbar(surf, font, &c, ui, sheet);
    draw_formula_bar(surf, font, &c, ui, sheet);
    draw_grid(surf, font, &c, ui, sheet);
    draw_sidebar(surf, font, &c, ui, sheet, &stats);
    draw_sheet_tabs(surf, font, &c, ui, sheet);
    draw_status_bar(surf, font, &c, ui, sheet, &stats);
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    ui: &UiSnapshot<'_>,
    sheet: &Sheet,
) {
    let lay = ui.layout;
    surf.fill_rect(lay.toolbar, c.panel);
    surf.fill_rect(
        Rect::new(lay.toolbar.left, lay.toolbar.bottom - 1, lay.toolbar.right, lay.toolbar.bottom),
        c.line,
    );

    // File actions
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_save,
        "Save",
        ui.workbook.any_dirty(),
        ui.hover == Some(Hit::BtnSave),
        ui.pressed == Some(Hit::BtnSave),
        true,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_csv,
        "CSV",
        false,
        ui.hover == Some(Hit::BtnCsv),
        ui.pressed == Some(Hit::BtnCsv),
        true,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_tsv,
        "TSV",
        false,
        ui.hover == Some(Hit::BtnTsv),
        ui.pressed == Some(Hit::BtnTsv),
        true,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_files,
        "Files",
        ui.side_tab == SideTab::Files,
        ui.hover == Some(Hit::BtnFiles),
        ui.pressed == Some(Hit::BtnFiles),
        true,
    );

    draw_vsep(surf, 226, 40, 60, c.line);

    // Sort buttons
    let sort_asc_on = sheet.sort_col == Some(sheet.cursor_col) && sheet.sort_asc;
    let sort_desc_on = sheet.sort_col == Some(sheet.cursor_col) && !sheet.sort_asc;
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_sort_asc,
        "Sort A-Z",
        sort_asc_on,
        ui.hover == Some(Hit::BtnSortAsc),
        ui.pressed == Some(Hit::BtnSortAsc),
        true,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_sort_desc,
        "Sort Z-A",
        sort_desc_on,
        ui.hover == Some(Hit::BtnSortDesc),
        ui.pressed == Some(Hit::BtnSortDesc),
        true,
    );

    draw_vsep(surf, 366, 40, 60, c.line);

    // Cell formatting buttons
    let cur_cell = sheet.cell(sheet.cursor_col, sheet.cursor_row);
    for (i, fmt) in NumberFormat::ALL.iter().enumerate() {
        let hit = Hit::BtnFormat(*fmt);
        draw_pill_btn(
            surf,
            font,
            c,
            lay.btn_fmt[i],
            fmt.label(),
            cur_cell.fmt == *fmt,
            ui.hover == Some(hit),
            ui.pressed == Some(hit),
            true,
        );
    }
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_bold,
        "B",
        cur_cell.bold,
        ui.hover == Some(Hit::BtnBold),
        ui.pressed == Some(Hit::BtnBold),
        true,
    );

    draw_vsep(surf, 556, 40, 60, c.line);

    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_add_row,
        "+Row",
        false,
        ui.hover == Some(Hit::BtnAddRow),
        ui.pressed == Some(Hit::BtnAddRow),
        true,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_undo,
        "Undo",
        false,
        ui.hover == Some(Hit::BtnUndo),
        ui.pressed == Some(Hit::BtnUndo),
        sheet.can_undo(),
    );

    // Live filter box
    let filter_focused = ui.focus == FocusTarget::FilterBox;
    surf.fill_rounded_rect(lay.filter_box, 5, c.inset);
    surf.draw_rounded_outline(
        lay.filter_box,
        5,
        if filter_focused {
            c.brand
        } else if !sheet.filter_query.is_empty() {
            c.cyan
        } else {
            c.line
        },
    );
    if filter_focused {
        surf.draw_rounded_outline(
            Rect::new(
                lay.filter_box.left + 1,
                lay.filter_box.top + 1,
                lay.filter_box.right - 1,
                lay.filter_box.bottom - 1,
            ),
            4,
            c.brand,
        );
    }
    let inner_right = if sheet.filter_query.is_empty() {
        lay.filter_box.right - 6
    } else {
        lay.filter_clear.left - 2
    };
    let text_clip = Rect::new(
        lay.filter_box.left + 8,
        lay.filter_box.top + 2,
        inner_right,
        lay.filter_box.bottom - 2,
    );
    let ty = lay.filter_box.top + (lay.filter_box.height() - FONT_H) / 2;
    if sheet.filter_query.is_empty() && !filter_focused {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            text_clip.left,
            ty,
            "Filter rows...",
            c.muted,
            text_clip,
        );
    } else {
        draw_editable_text(
            surf,
            font,
            text_clip,
            ty,
            &sheet.filter_query,
            ui.filter_caret,
            filter_focused,
            c.text,
            c.brand,
        );
    }
    if !sheet.filter_query.is_empty() {
        let clear_bg = if ui.hover == Some(Hit::FilterClear) {
            c.danger_soft
        } else {
            c.raised
        };
        surf.fill_rounded_rect(lay.filter_clear, 4, clear_bg);
        draw_centered_text(
            surf,
            font,
            Weight::Bold,
            12,
            lay.filter_clear,
            "x",
            c.text,
        );
    }
}

fn draw_formula_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    ui: &UiSnapshot<'_>,
    sheet: &Sheet,
) {
    let lay = ui.layout;

    // Name box (e.g. D10)
    surf.fill_rounded_rect(lay.name_box, 5, c.raised);
    surf.draw_rounded_outline(lay.name_box, 5, c.line);
    let addr = CellAddr {
        col: sheet.cursor_col,
        row: sheet.cursor_row,
    }
    .format_a1();
    draw_centered_text(surf, font, Weight::Bold, 14, lay.name_box, &addr, c.brand);

    // fx quick-formula toggle button
    let fx_active = sheet.cell(sheet.cursor_col, sheet.cursor_row).is_formula();
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_fx,
        "fx",
        fx_active,
        ui.hover == Some(Hit::BtnFx),
        ui.pressed == Some(Hit::BtnFx),
        true,
    );

    // Formula input field
    let editing = ui.focus == FocusTarget::FormulaBar;
    surf.fill_rounded_rect(lay.formula_input, 5, c.inset);
    surf.draw_rounded_outline(
        lay.formula_input,
        5,
        if editing { c.brand } else { c.line },
    );
    if editing {
        surf.draw_rounded_outline(
            Rect::new(
                lay.formula_input.left + 1,
                lay.formula_input.top + 1,
                lay.formula_input.right - 1,
                lay.formula_input.bottom - 1,
            ),
            4,
            c.brand,
        );
    }
    let inner = Rect::new(
        lay.formula_input.left + 8,
        lay.formula_input.top + 2,
        lay.formula_input.right - 8,
        lay.formula_input.bottom - 2,
    );
    let ty = lay.formula_input.top + (lay.formula_input.height() - FONT_H) / 2;
    let shown_text = if editing {
        ui.formula_buf
    } else {
        sheet.cell(sheet.cursor_col, sheet.cursor_row).raw.as_str()
    };
    if shown_text.is_empty() && !editing {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            inner.left,
            ty,
            "Type value or formula (=SUM, =AVG, =MIN, =MAX, =IF)...",
            c.muted,
            inner,
        );
    } else {
        let ink = if shown_text.trim_start().starts_with('=') {
            c.cyan
        } else {
            c.text
        };
        draw_editable_text(
            surf,
            font,
            inner,
            ty,
            shown_text,
            ui.formula_caret,
            editing,
            ink,
            c.brand,
        );
    }

    // Right side of formula bar: Apply/Cancel when editing, or Live Computed Value preview!
    if editing {
        draw_pill_btn(
            surf,
            font,
            c,
            lay.btn_formula_apply,
            "Apply",
            true,
            ui.hover == Some(Hit::BtnFormulaApply),
            ui.pressed == Some(Hit::BtnFormulaApply),
            true,
        );
        draw_pill_btn(
            surf,
            font,
            c,
            lay.btn_formula_cancel,
            "Cancel",
            false,
            ui.hover == Some(Hit::BtnFormulaCancel),
            ui.pressed == Some(Hit::BtnFormulaCancel),
            true,
        );
    } else {
        surf.fill_rounded_rect(lay.formula_preview, 5, c.raised);
        surf.draw_rounded_outline(lay.formula_preview, 5, c.line);
        let disp = sheet.display_text(sheet.cursor_col, sheet.cursor_row);
        let preview = if disp.is_empty() {
            String::from("Empty cell")
        } else {
            format!("= {disp}")
        };
        let p_clip = Rect::new(
            lay.formula_preview.left + 8,
            lay.formula_preview.top + 2,
            lay.formula_preview.right - 8,
            lay.formula_preview.bottom - 2,
        );
        let p_ink = match sheet.value(sheet.cursor_col, sheet.cursor_row) {
            CellValue::Error(_) => c.danger,
            CellValue::Number(_) => c.brand,
            _ => c.text,
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            p_clip.left,
            lay.formula_preview.top + (lay.formula_preview.height() - FONT_H) / 2,
            &preview,
            p_ink,
            p_clip,
        );
    }
}

fn draw_grid(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    ui: &UiSnapshot<'_>,
    sheet: &Sheet,
) {
    let lay = ui.layout;

    // Outer container card
    surf.fill_rect(lay.grid_panel, c.panel);

    // Corner cell
    surf.fill_rect(lay.corner_cell, c.header_bg);
    // Tiny brand square emblem in top-left corner cell
    surf.fill_rounded_rect(
        Rect::from_xywh(lay.corner_cell.left + 12, lay.corner_cell.top + 8, 10, 9),
        2,
        c.brand_soft,
    );
    surf.draw_rounded_outline(
        Rect::from_xywh(lay.corner_cell.left + 12, lay.corner_cell.top + 8, 10, 9),
        2,
        c.brand,
    );

    // Column headers (A..L scrolled)
    for vc in 0..VISIBLE_COLS {
        let col = sheet.scroll_col + vc;
        let rect = lay.col_headers[vc];
        let active_col = col == sheet.cursor_col;
        let hovered = ui.hover == Some(Hit::ColHeader(vc));
        let bg = if active_col {
            c.header_active_bg
        } else if hovered {
            c.hover_bg
        } else {
            c.header_bg
        };
        surf.fill_rect(rect, bg);
        if active_col {
            surf.fill_rect(
                Rect::new(rect.left, rect.bottom - 2, rect.right, rect.bottom),
                c.brand,
            );
        }
        let mut label = col_to_letters(col);
        if sheet.sort_col == Some(col) {
            label.push_str(if sheet.sort_asc { " ^" } else { " v" });
        }
        draw_centered_text(
            surf,
            font,
            Weight::Bold,
            12,
            rect,
            &label,
            if active_col { c.brand } else { c.muted },
        );
        // Right hairline
        surf.fill_rect(
            Rect::new(rect.right - 1, rect.top, rect.right, rect.bottom),
            c.grid_line,
        );
    }

    // Header bottom divider
    surf.fill_rect(
        Rect::new(
            lay.corner_cell.left,
            lay.corner_cell.bottom - 1,
            lay.vscroll_track.right,
            lay.corner_cell.bottom,
        ),
        c.line,
    );

    // Rows & cells
    for vr in 0..VISIBLE_ROWS {
        let rh_rect = lay.row_headers[vr];
        let vis_idx = sheet.scroll_row + vr;
        let row_opt = sheet.visible_rows.get(vis_idx).copied();

        let is_cur_row = row_opt == Some(sheet.cursor_row);
        let rh_bg = if is_cur_row {
            c.header_active_bg
        } else {
            c.header_bg
        };
        surf.fill_rect(rh_rect, rh_bg);
        if is_cur_row {
            surf.fill_rect(
                Rect::new(rh_rect.right - 2, rh_rect.top, rh_rect.right, rh_rect.bottom),
                c.brand,
            );
        }
        if let Some(row) = row_opt {
            let num_s = format!("{}", row + 1);
            draw_centered_text(
                surf,
                font,
                if is_cur_row { Weight::Bold } else { Weight::Regular },
                12,
                rh_rect,
                &num_s,
                if is_cur_row { c.brand } else { c.muted },
            );
        }
        surf.fill_rect(
            Rect::new(rh_rect.left, rh_rect.bottom - 1, rh_rect.right, rh_rect.bottom),
            c.grid_line,
        );
        surf.fill_rect(
            Rect::new(rh_rect.right - 1, rh_rect.top, rh_rect.right, rh_rect.bottom),
            c.line,
        );

        for vc in 0..VISIBLE_COLS {
            let cell_rect = lay.cell_rect(vc, vr);
            let col = sheet.scroll_col + vc;
            let Some(row) = row_opt else {
                surf.fill_rect(cell_rect, c.inset);
                continue;
            };

            let cell = sheet.cell(col, row);
            let val = sheet.value(col, row);
            let is_selected = col == sheet.cursor_col && row == sheet.cursor_row;
            let is_header_row = row == 0;
            let is_summary = sheet.is_summary_row(row);
            let is_hovered = ui.hover == Some(Hit::Cell(vc, vr));

            let bg = if is_selected {
                c.brand_soft
            } else if is_header_row {
                c.raised
            } else if is_summary {
                c.summary_bg
            } else if is_hovered {
                c.hover_bg
            } else if vr % 2 == 1 {
                c.zebra
            } else {
                c.panel
            };
            surf.fill_rect(cell_rect, bg);

            // Grid hairlines
            surf.fill_rect(
                Rect::new(cell_rect.right - 1, cell_rect.top, cell_rect.right, cell_rect.bottom),
                c.grid_line,
            );
            surf.fill_rect(
                Rect::new(cell_rect.left, cell_rect.bottom - 1, cell_rect.right, cell_rect.bottom),
                if is_header_row { c.line } else { c.grid_line },
            );
            // Crisp top divider line above the first summary row
            if is_summary && row > 1 && !sheet.is_summary_row(row - 1) {
                surf.fill_rect(
                    Rect::new(cell_rect.left, cell_rect.top, cell_rect.right, cell_rect.top + 1),
                    c.line,
                );
            }

            // Formula indicator corner dot (top-left cyan triangle)
            if cell.is_formula() {
                surf.fill_rect(Rect::from_xywh(cell_rect.left + 1, cell_rect.top + 1, 4, 1), c.cyan);
                surf.fill_rect(Rect::from_xywh(cell_rect.left + 1, cell_rect.top + 2, 3, 1), c.cyan);
                surf.fill_rect(Rect::from_xywh(cell_rect.left + 1, cell_rect.top + 3, 2, 1), c.cyan);
            }

            // Cell value painting
            let disp = sheet.display_text(col, row);
            if !disp.is_empty() {
                let inner = Rect::new(
                    cell_rect.left + 5,
                    cell_rect.top + 1,
                    cell_rect.right - 5,
                    cell_rect.bottom - 1,
                );
                let ty = cell_rect.top + (cell_rect.height() - FONT_H) / 2;
                let weight = if cell.bold || is_header_row || is_summary {
                    Weight::Bold
                } else {
                    Weight::Regular
                };

                // Semantic badge pill for concise status tags on non-header rows
                let badge_tone = if !is_header_row && matches!(val, CellValue::Text(_)) {
                    semantic_badge_tone(&disp)
                } else {
                    None
                };

                if let Some((pill_bg, pill_fg)) = badge_tone.map(|t| badge_colors(t, c)) {
                    let badge_rect = Rect::new(
                        cell_rect.left + 8,
                        cell_rect.top + 4,
                        cell_rect.right - 8,
                        cell_rect.bottom - 4,
                    );
                    surf.fill_rounded_rect(badge_rect, 4, pill_bg);
                    draw_centered_text(surf, font, Weight::Bold, 12, badge_rect, &disp, pill_fg);
                } else {
                    let ink = match val {
                        CellValue::Error(_) => c.danger,
                        CellValue::Number(d) if d.is_neg() && cell.fmt == NumberFormat::Currency => {
                            if c.dark {
                                Color::rgb(134, 239, 172)
                            } else {
                                c.brand
                            }
                        }
                        CellValue::Number(_) if is_summary => c.brand,
                        _ if is_header_row => c.text,
                        _ => c.text,
                    };

                    match val {
                        CellValue::Number(_) => {
                            let tw = fonts::text_width(weight, 12, &disp);
                            let x = (inner.right - tw).max(inner.left);
                            fonts::draw_text(surf, font, weight, 12, x, ty, &disp, ink, inner);
                        }
                        CellValue::Bool(_) | CellValue::Error(_) => {
                            draw_centered_text(surf, font, weight, 12, inner, &disp, ink);
                        }
                        _ => {
                            fonts::draw_text(surf, font, weight, 12, inner.left, ty, &disp, ink, inner);
                        }
                    }
                }
            }

            // Active cell focus outline + bottom-right fill handle
            if is_selected {
                if ui.focus == FocusTarget::Grid {
                    surf.draw_rect_outline(cell_rect, c.brand, 2);
                    surf.fill_rect(
                        Rect::from_xywh(cell_rect.right - 4, cell_rect.bottom - 4, 4, 4),
                        c.brand,
                    );
                } else {
                    surf.draw_rect_outline(cell_rect, c.cyan, 1);
                }
            }
        }
    }

    // Vertical scrollbar
    surf.fill_rect(lay.vscroll_track, c.inset);
    let total_vis = sheet.visible_rows.len().max(1);
    let track_h = lay.vscroll_track.height().max(1);
    let thumb_h = ((track_h * VISIBLE_ROWS as i32) / total_vis as i32).clamp(24, track_h);
    let max_scroll = total_vis.saturating_sub(VISIBLE_ROWS).max(1);
    let thumb_y = lay.vscroll_track.top
        + (((track_h - thumb_h) * sheet.scroll_row.min(max_scroll) as i32) / max_scroll as i32);
    surf.fill_rounded_rect(
        Rect::from_xywh(lay.vscroll_track.left + 2, thumb_y + 1, lay.vscroll_track.width() - 4, thumb_h - 2),
        3,
        c.line,
    );

    // Horizontal scrollbar strip
    surf.fill_rect(
        Rect::new(lay.grid_panel.left + 1, lay.hscroll_track.top, lay.grid_panel.right - 1, lay.grid_panel.bottom - 1),
        c.inset,
    );
    surf.fill_rect(
        Rect::new(lay.grid_panel.left + 1, lay.hscroll_track.top, lay.grid_panel.right - 1, lay.hscroll_track.top + 1),
        c.line,
    );
    let l_bg = if ui.hover == Some(Hit::HScrollLeft) { c.hover_bg } else { c.header_bg };
    let r_bg = if ui.hover == Some(Hit::HScrollRight) { c.hover_bg } else { c.header_bg };
    surf.fill_rect(lay.hscroll_left, l_bg);
    surf.fill_rect(lay.hscroll_right, r_bg);
    draw_centered_text(surf, font, Weight::Bold, 12, lay.hscroll_left, "<", c.muted);
    draw_centered_text(surf, font, Weight::Bold, 12, lay.hscroll_right, ">", c.muted);

    let max_cscroll = COLS.saturating_sub(VISIBLE_COLS).max(1);
    let htrack_w = lay.hscroll_track.width().max(1);
    let hthumb_w = ((htrack_w * VISIBLE_COLS as i32) / COLS as i32).clamp(48, htrack_w);
    let hthumb_x = lay.hscroll_track.left
        + (((htrack_w - hthumb_w) * sheet.scroll_col.min(max_cscroll) as i32) / max_cscroll as i32);
    surf.fill_rounded_rect(
        Rect::from_xywh(hthumb_x + 2, lay.hscroll_track.top + 3, hthumb_w - 4, lay.hscroll_track.height() - 5),
        3,
        c.line,
    );

    // Outer border of grid card
    surf.draw_rect_outline(lay.grid_panel, c.line, 1);
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    ui: &UiSnapshot<'_>,
    sheet: &Sheet,
    stats: &ColumnStats,
) {
    let lay = ui.layout;
    surf.fill_rounded_rect(lay.side_panel, 6, c.panel);
    surf.draw_rounded_outline(lay.side_panel, 6, c.line);

    // Top segmented tabs: Inspector | Files
    draw_pill_btn(
        surf,
        font,
        c,
        lay.side_tab_inspector,
        "Inspector",
        ui.side_tab == SideTab::Inspector,
        ui.hover == Some(Hit::SideTabInspector),
        ui.pressed == Some(Hit::SideTabInspector),
        true,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        lay.side_tab_files,
        "Files",
        ui.side_tab == SideTab::Files,
        ui.hover == Some(Hit::SideTabFiles),
        ui.pressed == Some(Hit::SideTabFiles),
        true,
    );

    match ui.side_tab {
        SideTab::Inspector => draw_inspector_cards(surf, font, c, ui, sheet, stats),
        SideTab::Files => draw_files_drawer(surf, font, c, ui),
    }
}

fn draw_inspector_cards(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    ui: &UiSnapshot<'_>,
    sheet: &Sheet,
    stats: &ColumnStats,
) {
    let lay = ui.layout;
    let cell = sheet.cell(sheet.cursor_col, sheet.cursor_row);
    let val = sheet.value(sheet.cursor_col, sheet.cursor_row);
    let addr = CellAddr {
        col: sheet.cursor_col,
        row: sheet.cursor_row,
    }
    .format_a1();

    // 1. Selected Cell Card
    surf.fill_rounded_rect(lay.card_cell, 5, c.inset);
    surf.draw_rounded_outline(lay.card_cell, 5, c.line);

    let title_clip = Rect::new(lay.card_cell.left + 8, lay.card_cell.top + 4, lay.card_cell.right - 78, lay.card_cell.top + 22);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        title_clip.left,
        lay.card_cell.top + 5,
        &format!("CELL {addr}"),
        c.muted,
        title_clip,
    );

    let kind_tag = if cell.is_formula() {
        "FORMULA"
    } else {
        match val {
            CellValue::Number(_) => "NUMBER",
            CellValue::Text(_) => "TEXT",
            CellValue::Bool(_) => "BOOL",
            CellValue::Error(_) => "ERROR",
            CellValue::Empty => "EMPTY",
        }
    };
    let tag_rect = Rect::new(lay.card_cell.right - 74, lay.card_cell.top + 5, lay.card_cell.right - 6, lay.card_cell.top + 21);
    surf.fill_rounded_rect(tag_rect, 3, if cell.is_formula() { c.brand_soft } else { c.raised });
    draw_centered_text(
        surf,
        font,
        Weight::Bold,
        12,
        tag_rect,
        kind_tag,
        if cell.is_formula() { c.brand } else { c.muted },
    );

    let disp = sheet.display_text(sheet.cursor_col, sheet.cursor_row);
    let val_clip = Rect::new(lay.card_cell.left + 8, lay.card_cell.top + 24, lay.card_cell.right - 8, lay.card_cell.top + 46);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        16,
        val_clip.left,
        lay.card_cell.top + 27,
        if disp.is_empty() { "—" } else { &disp },
        match val {
            CellValue::Error(_) => c.danger,
            CellValue::Number(_) => c.brand,
            _ => c.text,
        },
        val_clip,
    );

    let raw_clip = Rect::new(lay.card_cell.left + 8, lay.card_cell.top + 48, lay.card_cell.right - 8, lay.card_cell.top + 64);
    let raw_lbl = if cell.raw.is_empty() {
        String::from("No input")
    } else {
        cell.raw.clone()
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        raw_clip.left,
        lay.card_cell.top + 47,
        &raw_lbl,
        if cell.is_formula() { c.cyan } else { c.muted },
        raw_clip,
    );

    let fmt_clip = Rect::new(lay.card_cell.left + 8, lay.card_cell.top + 64, lay.card_cell.right - 8, lay.card_cell.bottom - 2);
    let fmt_str = format!(
        "Fmt: {}{}",
        cell.fmt.name(),
        if cell.bold { " · Bold" } else { "" }
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        fmt_clip.left,
        lay.card_cell.top + 63,
        &fmt_str,
        c.muted,
        fmt_clip,
    );

    // 2. Column Stats & Mini Sparkbar Chart Card
    surf.fill_rounded_rect(lay.card_stats, 5, c.inset);
    surf.draw_rounded_outline(lay.card_stats, 5, c.line);

    let st_hdr = Rect::new(lay.card_stats.left + 8, lay.card_stats.top + 4, lay.card_stats.right - 40, lay.card_stats.top + 22);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        st_hdr.left,
        lay.card_stats.top + 5,
        &format!("COL {} · {}", col_to_letters(stats.col), stats.header),
        c.text,
        st_hdr,
    );
    let cnt_rect = Rect::new(lay.card_stats.right - 44, lay.card_stats.top + 5, lay.card_stats.right - 8, lay.card_stats.top + 21);
    let cnt_str = format!("n={}", stats.count);
    let cnt_w = fonts::text_width(Weight::Bold, 12, &cnt_str);
    let cnt_x = (cnt_rect.right - cnt_w).max(cnt_rect.left);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        cnt_x,
        lay.card_stats.top + 5,
        &cnt_str,
        c.cyan,
        cnt_rect,
    );

    if stats.count == 0 {
        let empty_clip = Rect::new(lay.card_stats.left + 8, lay.card_stats.top + 36, lay.card_stats.right - 8, lay.card_stats.top + 70);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            empty_clip.left,
            lay.card_stats.top + 40,
            "No numeric values yet",
            c.muted,
            empty_clip,
        );
    } else {
        // 2x2 KPI metrics
        let kpis = [
            ("SUM", sheet.format_kpi_dec(stats, stats.sum), c.brand),
            ("AVG", sheet.format_kpi_dec(stats, stats.avg), c.cyan),
            ("MIN", sheet.format_kpi_dec(stats, stats.min), c.text),
            ("MAX", sheet.format_kpi_dec(stats, stats.max), c.amber),
        ];
        for (i, (k, v, col_ink)) in kpis.iter().enumerate() {
            let kx = lay.card_stats.left + 6 + ((i % 2) as i32) * 84;
            let ky = lay.card_stats.top + 24 + ((i / 2) as i32) * 33;
            let box_r = Rect::from_xywh(kx, ky, 80, 30);
            surf.fill_rounded_rect(box_r, 4, c.raised);
            let lbl_clip = Rect::new(box_r.left + 5, box_r.top, box_r.right - 4, box_r.top + 15);
            fonts::draw_text(surf, font, Weight::Bold, 12, lbl_clip.left, box_r.top - 1, k, c.muted, lbl_clip);
            let v_clip = Rect::new(box_r.left + 5, box_r.top + 13, box_r.right - 4, box_r.bottom);
            fonts::draw_text(surf, font, Weight::Bold, 12, v_clip.left, box_r.top + 14, v, *col_ink, v_clip);
        }

        // Top-5 horizontal sparkbars
        let bar_top = lay.card_stats.top + 94;
        for (i, bar) in stats.bars.iter().take(5).enumerate() {
            let by = bar_top + (i as i32) * 16;
            let lbl_r = Rect::new(lay.card_stats.left + 8, by, lay.card_stats.left + 78, by + 16);
            let short_lbl = fit_text_ellipsis(Weight::Regular, 12, &bar.label, lbl_r.width() - 2);
            fonts::draw_text(surf, font, Weight::Regular, 12, lbl_r.left, by, &short_lbl, c.muted, lbl_r);

            let track = Rect::from_xywh(lay.card_stats.left + 80, by + 5, 52, 7);
            surf.fill_rounded_rect(track, 3, c.raised);
            let fill_w = ((track.width() * bar.permille) / 1000).clamp(4, track.width());
            let bar_col = if bar.value.is_neg() { c.danger } else if i == 0 { c.brand } else { c.cyan };
            surf.fill_rounded_rect(Rect::from_xywh(track.left, track.top, fill_w, track.height()), 3, bar_col);

            let val_s = bar.value.format_compact(stats.currency_like);
            let val_r = Rect::new(lay.card_stats.left + 134, by, lay.card_stats.right - 6, by + 16);
            let tw = fonts::text_width(Weight::Regular, 12, &val_s);
            let vx = (val_r.right - tw).max(val_r.left);
            fonts::draw_text(surf, font, Weight::Regular, 12, vx, by, &val_s, c.text, val_r);
        }
    }

    // 3. Quick Formula Palette Card
    surf.fill_rounded_rect(lay.card_formulas, 5, c.inset);
    surf.draw_rounded_outline(lay.card_formulas, 5, c.line);
    let f_hdr = Rect::new(lay.card_formulas.left + 8, lay.card_formulas.top + 4, lay.card_formulas.right - 8, lay.card_formulas.top + 22);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        f_hdr.left,
        lay.card_formulas.top + 5,
        "QUICK FORMULAS",
        c.muted,
        f_hdr,
    );
    for (i, qf) in QuickFormula::ALL.iter().enumerate() {
        let hit = Hit::QuickFormula(*qf);
        draw_pill_btn(
            surf,
            font,
            c,
            lay.quick_formula_btns[i],
            qf.label(),
            false,
            ui.hover == Some(hit),
            ui.pressed == Some(hit),
            true,
        );
    }
}

fn draw_files_drawer(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    ui: &UiSnapshot<'_>,
) {
    let lay = ui.layout;
    surf.fill_rounded_rect(lay.files_dir_bar, 4, c.inset);
    surf.draw_rounded_outline(lay.files_dir_bar, 4, c.line);
    let dclip = Rect::new(lay.files_dir_bar.left + 6, lay.files_dir_bar.top + 2, lay.files_dir_bar.right - 6, lay.files_dir_bar.bottom - 2);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        dclip.left,
        lay.files_dir_bar.top + 3,
        "/home/.appdata/sheetlite",
        c.cyan,
        dclip,
    );

    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_file_refresh,
        "Refresh",
        false,
        ui.hover == Some(Hit::BtnFileRefresh),
        ui.pressed == Some(Hit::BtnFileRefresh),
        true,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_new_sheet,
        "New",
        false,
        ui.hover == Some(Hit::BtnNewSheet),
        ui.pressed == Some(Hit::BtnNewSheet),
        true,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        lay.btn_file_reset,
        "Reset",
        false,
        ui.hover == Some(Hit::BtnFileReset),
        ui.pressed == Some(Hit::BtnFileReset),
        true,
    );

    if ui.files.is_empty() {
        let empty = Rect::new(lay.files_list_area.left + 6, lay.files_list_area.top + 12, lay.files_list_area.right - 6, lay.files_list_area.top + 48);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            empty.left,
            empty.top,
            "No CSV/TSV files found.",
            c.muted,
            empty,
        );
    } else {
        for (i, entry) in ui.files.iter().take(VISIBLE_FILES).enumerate() {
            let r = lay.file_rows[i];
            let hovered = ui.hover == Some(Hit::FileRow(i));
            let bg = if hovered { c.hover_bg } else { c.inset };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, if hovered { c.brand } else { c.line });

            let ext_is_tsv = entry.name.to_ascii_lowercase().ends_with(".tsv");
            let badge = Rect::from_xywh(r.left + 5, r.top + 5, 28, 16);
            surf.fill_rounded_rect(badge, 3, if ext_is_tsv { c.raised } else { c.brand_soft });
            draw_centered_text(
                surf,
                font,
                Weight::Bold,
                12,
                badge,
                if ext_is_tsv { "TSV" } else { "CSV" },
                if ext_is_tsv { c.cyan } else { c.brand },
            );

            let name_clip = Rect::new(r.left + 37, r.top + 2, r.right - 42, r.bottom - 2);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                name_clip.left,
                r.top + 5,
                &entry.name,
                c.text,
                name_clip,
            );

            let sz = format_bytes(entry.size as usize);
            let sz_clip = Rect::new(r.right - 40, r.top + 2, r.right - 4, r.bottom - 2);
            let tw = fonts::text_width(Weight::Regular, 12, &sz);
            let sx = (sz_clip.right - tw).max(sz_clip.left);
            fonts::draw_text(surf, font, Weight::Regular, 12, sx, r.top + 5, &sz, c.muted, sz_clip);
        }
    }

    let foot = Rect::new(lay.side_panel.left + 8, lay.side_panel.bottom - 26, lay.side_panel.right - 8, lay.side_panel.bottom - 6);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        foot.left,
        foot.top + 2,
        "Click any CSV/TSV to open",
        c.muted,
        foot,
    );
}

fn draw_sheet_tabs(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    ui: &UiSnapshot<'_>,
    sheet: &Sheet,
) {
    let lay = ui.layout;
    let total = ui.workbook.sheets.len();

    for (i, s) in ui.workbook.sheets.iter().enumerate() {
        let r = lay.sheet_tab_rect(i, total);
        let active = i == ui.workbook.active;
        let hovered = ui.hover == Some(Hit::SheetTab(i));
        let bg = if active {
            c.brand_soft
        } else if hovered {
            c.hover_bg
        } else {
            c.panel
        };
        let border = if active { c.brand } else { c.line };
        surf.fill_rounded_rect(r, 5, bg);
        surf.draw_rounded_outline(r, 5, border);
        if active {
            surf.fill_rect(Rect::new(r.left + 6, r.bottom - 2, r.right - 6, r.bottom), c.brand);
        }
        let lbl = if s.dirty {
            format!("{}*", s.name)
        } else {
            s.name.clone()
        };
        draw_centered_text(
            surf,
            font,
            if active { Weight::Bold } else { Weight::Regular },
            12,
            r,
            &lbl,
            if active { c.brand } else { c.text },
        );
    }

    if total < crate::engine::MAX_SHEETS {
        let add_r = lay.sheet_add_rect(total);
        draw_pill_btn(
            surf,
            font,
            c,
            add_r,
            "+",
            false,
            ui.hover == Some(Hit::SheetAdd),
            ui.pressed == Some(Hit::SheetAdd),
            true,
        );
    }

    // Right hint pill
    let hint = if sheet.filter_query.is_empty() {
        String::from("F2 Edit · Ctrl+F · Ctrl+S")
    } else {
        format!(
            "Filter: \"{}\" ({} rows)",
            sheet.filter_query,
            sheet.visible_rows.len().saturating_sub(1)
        )
    };
    let h_ink = if sheet.filter_query.is_empty() {
        c.muted
    } else {
        c.cyan
    };
    let tw = fonts::text_width(Weight::Regular, 12, &hint);
    let hx = (lay.tabs_hint_area.right - tw).max(lay.tabs_hint_area.left);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        hx,
        lay.tabs_hint_area.top + (lay.tabs_hint_area.height() - FONT_H) / 2,
        &hint,
        h_ink,
        lay.tabs_hint_area,
    );
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    ui: &UiSnapshot<'_>,
    sheet: &Sheet,
    stats: &ColumnStats,
) {
    let lay = ui.layout;
    surf.fill_rounded_rect(lay.status_bar, 5, c.inset);
    surf.draw_rounded_outline(lay.status_bar, 5, c.line);

    let dot_col = match ui.status_tone {
        StatusTone::Ok => c.brand,
        StatusTone::Info => c.cyan,
        StatusTone::Warn => c.amber,
        StatusTone::Error => c.danger,
    };
    surf.fill_circle(
        lay.status_bar.left + 12,
        lay.status_bar.top + lay.status_bar.height() / 2,
        4,
        dot_col,
        lay.status_bar,
    );

    let ty = lay.status_bar.top + (lay.status_bar.height() - FONT_H) / 2;
    let msg_clip = Rect::new(lay.status_bar.left + 22, lay.status_bar.top + 2, 516, lay.status_bar.bottom - 2);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        msg_clip.left,
        ty,
        ui.status_msg,
        c.text,
        msg_clip,
    );

    let summary = if stats.count > 0 {
        format!(
            "Col {} Sum: {} | Avg: {} | {} rows",
            col_to_letters(stats.col),
            sheet.format_stat_dec(stats, stats.sum),
            sheet.format_stat_dec(stats, stats.avg),
            sheet.populated_row_count()
        )
    } else {
        format!(
            "{} populated rows | SheetLite {}",
            sheet.populated_row_count(),
            env!("CARGO_PKG_VERSION")
        )
    };
    let sum_clip = Rect::new(520, lay.status_bar.top + 2, lay.status_bar.right - 8, lay.status_bar.bottom - 2);
    let tw = fonts::text_width(Weight::Regular, 12, &summary);
    let sx = (sum_clip.right - tw).max(sum_clip.left);
    fonts::draw_text(surf, font, Weight::Regular, 12, sx, ty, &summary, c.muted, sum_clip);
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
    pressed: bool,
    enabled: bool,
) {
    let (bg, border, ink) = if !enabled {
        (c.inset, c.grid_line, c.muted)
    } else if active {
        (c.brand_soft, c.brand, c.brand)
    } else if pressed {
        (c.pressed_bg, c.brand, c.text)
    } else if hovered {
        (c.hover_bg, c.line, c.text)
    } else {
        (c.raised, c.line, c.text)
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    draw_centered_text(
        surf,
        font,
        if active { Weight::Bold } else { Weight::Regular },
        12,
        rect,
        label,
        ink,
    );
}

fn draw_vsep(surf: &mut SurfaceMut<'_>, x: i32, y0: i32, y1: i32, color: Color) {
    surf.fill_rect(Rect::new(x, y0, x + 1, y1), color);
}

fn draw_centered_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    color: Color,
) {
    let tw = fonts::text_width(weight, px, text);
    let x = rect.left + ((rect.width() - tw) / 2).max(2);
    let y = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, px, x, y, text, color, rect);
}

#[allow(clippy::too_many_arguments)]
fn draw_editable_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    clip: Rect,
    ty: i32,
    text: &str,
    caret_bytes: usize,
    focused: bool,
    ink: Color,
    caret_col: Color,
) {
    let safe_caret = clamp_char_boundary(text, caret_bytes);
    let prefix = &text[..safe_caret];
    let prefix_w = fonts::text_width(Weight::Regular, 12, prefix);
    let max_w = (clip.width() - 6).max(8);
    let scroll_x = if prefix_w > max_w {
        prefix_w - max_w
    } else {
        0
    };
    let draw_x = clip.left - scroll_x;
    fonts::draw_text(surf, font, Weight::Regular, 12, draw_x, ty, text, ink, clip);
    if focused {
        let cx = (draw_x + prefix_w).clamp(clip.left, clip.right - 2);
        surf.fill_rect(Rect::from_xywh(cx, clip.top + 3, 2, (clip.height() - 6).max(10)), caret_col);
    }
}

fn clamp_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx > s.len() {
        idx = s.len();
    }
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn fit_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "..";
    let ell_w = fonts::text_width(weight, px, ell);
    let mut best = String::new();
    for ch in text.chars() {
        let mut cand = best.clone();
        cand.push(ch);
        if fonts::text_width(weight, px, &cand) + ell_w > max_w {
            break;
        }
        best = cand;
    }
    best.push_str(ell);
    best
}

#[derive(Clone, Copy)]
enum BadgeTone {
    Good,
    Warn,
    Neutral,
}

fn semantic_badge_tone(text: &str) -> Option<BadgeTone> {
    match text {
        "OK" | "Under" | "Gold" | "Pass" | "A" => Some(BadgeTone::Good),
        "Over" | "Review" | "C" => Some(BadgeTone::Warn),
        "Core" | "B" => Some(BadgeTone::Neutral),
        _ => None,
    }
}

fn badge_colors(tone: BadgeTone, c: &Colors) -> (Color, Color) {
    match tone {
        BadgeTone::Good => (c.brand_soft, c.brand),
        BadgeTone::Warn => (c.danger_soft, c.danger),
        BadgeTone::Neutral => (c.raised, c.cyan),
    }
}
