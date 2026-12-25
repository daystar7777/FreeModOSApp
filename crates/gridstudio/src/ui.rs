//! Theme-aware native `uitk` renderer for GridStudio Pro (grid, toolbar, formula bar,
//! live Bar/Line/Pie chart panel, file sidebar, sheet tabs, and status bar).

use alloc::{format, string::String};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use libm::{atan2, fabs};
use uitk::{desktop_theme, fonts, fonts::Weight, widgets};

use crate::{
    engine::{CellTint, ChartType, TextAlign},
    formula::{col_to_letters, format_number_general, CellAddr, CellValue},
    layout::{
        FocusTarget, Hit, SideTab, COL_HDR_H, MAX_VISIBLE_FILES, MAX_VISIBLE_SHEETS, ROW_H,
        ROW_HDR_W, VISIBLE_ROWS,
    },
    state::{GridState, StatusTone},
};

pub struct RenderState<'a> {
    pub state: &'a GridState,
    pub title: &'a str,
    pub active: bool,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
}

struct Palette {
    bg: Color,
    panel: Color,
    raised: Color,
    inset: Color,
    line: Color,
    grid_line: Color,
    hdr_bg: Color,
    hdr_active: Color,
    zebra: Color,
    tint_header: Color,
    tint_accent: Color,
    tint_success: Color,
    tint_warn: Color,
    filter_match: Color,
    text: Color,
    muted: Color,
    brand: Color,
    brand_soft: Color,
    cyan: Color,
    amber: Color,
    danger: Color,
    hover_bg: Color,
    pressed_bg: Color,
}

impl Palette {
    fn from_desktop() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        let surf = Color::from_xrgb_u32(p.surface);
        let dark = (surf.r as u16 + surf.g as u16 + surf.b as u16) < 384;
        if dark {
            Self {
                bg: Color::from_xrgb_u32(p.bar),
                panel: Color::from_xrgb_u32(p.surface),
                raised: Color::from_xrgb_u32(p.raised),
                inset: Color::from_xrgb_u32(p.inset),
                line: Color::from_xrgb_u32(p.line),
                grid_line: Color::rgb(42, 56, 74),
                hdr_bg: Color::rgb(26, 38, 54),
                hdr_active: Color::rgb(22, 66, 52),
                zebra: Color::rgb(22, 32, 46),
                tint_header: Color::rgb(24, 54, 46),
                tint_accent: Color::rgb(26, 44, 68),
                tint_success: Color::rgb(20, 68, 48),
                tint_warn: Color::rgb(74, 48, 22),
                filter_match: Color::rgb(52, 56, 28),
                text: Color::from_xrgb_u32(p.text),
                muted: Color::from_xrgb_u32(p.muted),
                brand: Color::rgb(52, 211, 153),
                brand_soft: Color::rgb(20, 68, 52),
                cyan: Color::rgb(56, 189, 248),
                amber: Color::rgb(251, 191, 36),
                danger: Color::rgb(251, 113, 133),
                hover_bg: Color::rgb(46, 64, 88),
                pressed_bg: Color::rgb(30, 48, 70),
            }
        } else {
            Self {
                bg: Color::from_xrgb_u32(p.bar),
                panel: Color::from_xrgb_u32(p.surface),
                raised: Color::from_xrgb_u32(p.raised),
                inset: Color::from_xrgb_u32(p.inset),
                line: Color::from_xrgb_u32(p.line),
                grid_line: Color::rgb(208, 213, 221),
                hdr_bg: Color::rgb(236, 240, 244),
                hdr_active: Color::rgb(209, 244, 223),
                zebra: Color::rgb(248, 250, 252),
                tint_header: Color::rgb(228, 244, 234),
                tint_accent: Color::rgb(235, 242, 255),
                tint_success: Color::rgb(214, 246, 224),
                tint_warn: Color::rgb(254, 243, 199),
                filter_match: Color::rgb(254, 249, 195),
                text: Color::from_xrgb_u32(p.text),
                muted: Color::from_xrgb_u32(p.muted),
                brand: Color::rgb(21, 128, 61),
                brand_soft: Color::rgb(209, 244, 223),
                cyan: Color::rgb(2, 132, 199),
                amber: Color::rgb(180, 83, 9),
                danger: Color::rgb(190, 18, 60),
                hover_bg: Color::rgb(226, 232, 240),
                pressed_bg: Color::rgb(203, 213, 225),
            }
        }
    }
}

const CHART_COLORS: [Color; 8] = [
    Color::rgb(34, 197, 94),
    Color::rgb(56, 189, 248),
    Color::rgb(251, 191, 36),
    Color::rgb(168, 85, 247),
    Color::rgb(244, 63, 94),
    Color::rgb(20, 184, 166),
    Color::rgb(249, 115, 22),
    Color::rgb(99, 102, 241),
];

pub fn paint(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, rs: &RenderState<'_>) {
    let c = Palette::from_desktop();
    widgets::draw_window_frame_themed(surf, font, rs.title, rs.active, true, desktop_theme());
    let client = Rect::new(1, 32, (surf.width as i32) - 1, (surf.height as i32) - 1);
    surf.fill_rect(client, c.bg);

    draw_toolbar(surf, font, &c, rs);
    draw_formula_bar(surf, font, &c, rs);
    draw_grid(surf, font, &c, rs);
    if rs.state.layout.sidebar_open {
        draw_sidebar(surf, font, &c, rs);
    }
    draw_sheet_bar(surf, font, &c, rs);
    draw_status_bar(surf, font, &c, rs);
}

fn draw_toolbar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Palette, rs: &RenderState<'_>) {
    let st = rs.state;
    let lay = &st.layout;
    let sheet = st.workbook.active_sheet();
    let cur = sheet.cell_or_default(sheet.cursor_col, sheet.cursor_row);

    surf.fill_rect(lay.toolbar, c.panel);
    surf.fill_rect(
        Rect::new(lay.toolbar.left, lay.toolbar.bottom - 1, lay.toolbar.right, lay.toolbar.bottom),
        c.line,
    );

    let mut btn = |r: Rect, label: &str, hit: Hit, active: bool, enabled: bool| {
        draw_pill(
            surf,
            font,
            c,
            r,
            label,
            active,
            rs.hover == Some(hit),
            rs.pressed == Some(hit),
            enabled,
        );
    };

    btn(lay.btn_new, "New", Hit::BtnNew, false, true);
    btn(
        lay.btn_open,
        "Open",
        Hit::BtnOpen,
        st.side_tab == SideTab::Files && lay.sidebar_open,
        true,
    );
    btn(lay.btn_save, "Save XLSX", Hit::BtnSaveXlsx, st.workbook.dirty, true);
    btn(lay.btn_csv, "CSV", Hit::BtnExportCsv, false, true);
    btn(lay.btn_pdf, "PDF", Hit::BtnExportPdf, false, true);

    btn(lay.btn_autosum, "AutoSum", Hit::BtnAutoSum, false, true);
    btn(lay.btn_bold, "B", Hit::BtnBold, cur.bold, true);
    btn(lay.btn_fmt, cur.fmt.short_label(), Hit::BtnFormat, false, true);
    btn(lay.btn_align, cur.align.label(), Hit::BtnAlign, false, true);

    btn(
        lay.btn_sort_asc,
        "Sort A-Z",
        Hit::BtnSortAsc,
        sheet.sort_col == Some(sheet.cursor_col) && sheet.sort_asc,
        true,
    );
    btn(
        lay.btn_sort_desc,
        "Sort Z-A",
        Hit::BtnSortDesc,
        sheet.sort_col == Some(sheet.cursor_col) && !sheet.sort_asc,
        true,
    );
    btn(lay.btn_add_row, "+Row", Hit::BtnAddRow, false, true);
    btn(lay.btn_add_col, "+Col", Hit::BtnAddCol, false, true);

    btn(
        lay.btn_chart,
        st.chart_mode.toolbar_label(),
        Hit::BtnChartMode,
        st.chart_mode != ChartType::Off,
        true,
    );
    btn(lay.btn_undo, "Undo", Hit::BtnUndo, false, st.workbook.can_undo());
    btn(lay.btn_redo, "Redo", Hit::BtnRedo, false, st.workbook.can_redo());
}

fn draw_formula_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    rs: &RenderState<'_>,
) {
    let st = rs.state;
    let lay = &st.layout;
    let sheet = st.workbook.active_sheet();
    let addr = CellAddr {
        col: sheet.cursor_col,
        row: sheet.cursor_row,
    }
    .format_a1();

    surf.fill_rect(lay.formula_bar, c.panel);
    surf.fill_rect(
        Rect::new(
            lay.formula_bar.left,
            lay.formula_bar.bottom - 1,
            lay.formula_bar.right,
            lay.formula_bar.bottom,
        ),
        c.line,
    );

    // Cell address badge
    surf.fill_rounded_rect(lay.cell_badge, 4, c.brand_soft);
    surf.draw_rounded_outline(lay.cell_badge, 4, c.brand);
    draw_centered(surf, font, Weight::Bold, 12, lay.cell_badge, &addr, c.brand);

    // fx icon label
    let fx_rect = Rect::new(lay.cell_badge.right + 4, lay.cell_badge.top, lay.formula_input.left - 2, lay.cell_badge.bottom);
    draw_centered(surf, font, Weight::Bold, 12, fx_rect, "fx", c.cyan);

    draw_textbox(
        surf,
        font,
        c,
        lay.formula_input,
        &st.formula_buf,
        "Enter value or =FORMULA(...)",
        st.formula_caret,
        st.focus == FocusTarget::FormulaBar,
    );
    draw_textbox(
        surf,
        font,
        c,
        lay.filter_input,
        &st.filter_query,
        "Filter / Search...",
        st.filter_caret,
        st.focus == FocusTarget::FilterBar,
    );
    draw_textbox(
        surf,
        font,
        c,
        lay.path_input,
        &st.path_buf,
        "/home/workbook.xlsx",
        st.path_caret,
        st.focus == FocusTarget::FilePathBar,
    );
}

fn draw_grid(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Palette, rs: &RenderState<'_>) {
    let st = rs.state;
    let lay = &st.layout;
    let sheet = st.workbook.active_sheet();
    let filter_q = st.filter_query.trim().to_lowercase();

    surf.fill_rect(lay.grid_panel, c.inset);
    surf.draw_rect_outline(lay.grid_panel, c.line, 1);

    // Top-left corner cell
    let corner = Rect::from_xywh(lay.grid_panel.left, lay.grid_panel.top, ROW_HDR_W, COL_HDR_H);
    surf.fill_rect(corner, c.hdr_bg);
    surf.draw_rect_outline(corner, c.grid_line, 1);

    // Column headers (A..Z)
    for vc in 0..lay.visible_cols {
        let col = sheet.scroll_col + vc;
        if col >= sheet.cols {
            break;
        }
        let r = lay.col_header_rect(vc);
        let active_col = col == sheet.cursor_col;
        surf.fill_rect(r, if active_col { c.hdr_active } else { c.hdr_bg });
        surf.draw_rect_outline(r, c.grid_line, 1);
        let mut lbl = col_to_letters(col);
        if sheet.sort_col == Some(col) {
            lbl.push_str(if sheet.sort_asc { " ^" } else { " v" });
        }
        draw_centered(
            surf,
            font,
            if active_col { Weight::Bold } else { Weight::Regular },
            12,
            r,
            &lbl,
            if active_col { c.brand } else { c.muted },
        );
    }

    // Rows & cells
    for vr in 0..VISIBLE_ROWS {
        let row = sheet.scroll_row + vr;
        if row >= sheet.rows {
            break;
        }
        let y = lay.grid_cells.top + (vr as i32) * ROW_H;
        let row_hdr = Rect::from_xywh(lay.grid_panel.left, y, ROW_HDR_W, ROW_H);
        let active_row = row == sheet.cursor_row;
        let matched = !filter_q.is_empty() && sheet.row_matches_filter(row, &filter_q);

        surf.fill_rect(row_hdr, if active_row { c.hdr_active } else { c.hdr_bg });
        surf.draw_rect_outline(row_hdr, c.grid_line, 1);
        draw_centered(
            surf,
            font,
            if active_row { Weight::Bold } else { Weight::Regular },
            12,
            row_hdr,
            &format!("{}", row + 1),
            if active_row { c.brand } else { c.muted },
        );

        for vc in 0..lay.visible_cols {
            let col = sheet.scroll_col + vc;
            if col >= sheet.cols {
                break;
            }
            let rect = lay.cell_rect(vc, vr);
            let cell = sheet.cell(col, row);
            let is_cur = col == sheet.cursor_col && row == sheet.cursor_row;

            let bg = if matched {
                c.filter_match
            } else if let Some(ce) = cell {
                match ce.tint {
                    CellTint::Header => c.tint_header,
                    CellTint::Accent => c.tint_accent,
                    CellTint::Success => c.tint_success,
                    CellTint::Warn => c.tint_warn,
                    CellTint::None => {
                        if row % 2 == 1 {
                            c.zebra
                        } else {
                            c.inset
                        }
                    }
                }
            } else if row % 2 == 1 {
                c.zebra
            } else {
                c.inset
            };

            surf.fill_rect(rect, bg);
            surf.draw_rect_outline(rect, c.grid_line, 1);

            if let Some(ce) = cell {
                let txt = ce.display_text();
                if !txt.is_empty() {
                    let weight = if ce.bold { Weight::Bold } else { Weight::Regular };
                    let ink = match &ce.value {
                        CellValue::Err(_) => c.danger,
                        CellValue::Num(_) if ce.is_formula() => c.cyan,
                        CellValue::Text(s) if s == "Pass" || s == "Goal Met" || s == "Exceed" || s == "All Green" => c.brand,
                        CellValue::Text(s) if s == "Miss" || s == "Below" || s == "Review" => c.amber,
                        _ => c.text,
                    };
                    let pad = 5;
                    let clip = Rect::new(rect.left + pad, rect.top + 2, rect.right - pad, rect.bottom - 2);
                    let fitted = fit_ellipsis(weight, 12, &txt, clip.width());
                    let tw = fonts::text_width(weight, 12, &fitted);
                    let tx = match ce.effective_align() {
                        TextAlign::Right => (clip.right - tw).max(clip.left),
                        TextAlign::Center => clip.left + ((clip.width() - tw) / 2).max(0),
                        TextAlign::Left | TextAlign::Auto => clip.left,
                    };
                    let ty = rect.top + (rect.height() - FONT_H) / 2;
                    fonts::draw_text(surf, font, weight, 12, tx, ty, &fitted, ink, clip);
                }
            }

            if is_cur {
                surf.draw_rect_outline(rect, c.brand, 2);
            }
        }
    }

    // Vertical scrollbar
    surf.fill_rect(lay.vscroll_track, c.panel);
    let max_sr = sheet.rows.saturating_sub(VISIBLE_ROWS).max(1);
    let thumb_h = ((lay.vscroll_track.height() as usize * VISIBLE_ROWS) / sheet.rows.max(1)).max(24) as i32;
    let travel_y = (lay.vscroll_track.height() - thumb_h).max(0);
    let thumb_y = lay.vscroll_track.top + ((sheet.scroll_row.min(max_sr) * travel_y as usize) / max_sr) as i32;
    surf.fill_rounded_rect(
        Rect::from_xywh(lay.vscroll_track.left + 2, thumb_y, lay.vscroll_track.width() - 4, thumb_h),
        4,
        c.line,
    );

    // Horizontal scrollbar
    surf.fill_rect(lay.hscroll_track, c.panel);
    let max_sc = sheet.cols.saturating_sub(lay.visible_cols).max(1);
    let thumb_w = ((lay.hscroll_track.width() as usize * lay.visible_cols) / sheet.cols.max(1)).max(28) as i32;
    let travel_x = (lay.hscroll_track.width() - thumb_w).max(0);
    let thumb_x = lay.hscroll_track.left + ((sheet.scroll_col.min(max_sc) * travel_x as usize) / max_sc) as i32;
    surf.fill_rounded_rect(
        Rect::from_xywh(thumb_x, lay.hscroll_track.top + 2, thumb_w, lay.hscroll_track.height() - 4),
        4,
        c.line,
    );
}

fn draw_sidebar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Palette, rs: &RenderState<'_>) {
    let st = rs.state;
    let lay = &st.layout;
    surf.fill_rounded_rect(lay.sidebar, 6, c.panel);
    surf.draw_rounded_outline(lay.sidebar, 6, c.line);

    draw_pill(
        surf,
        font,
        c,
        lay.side_tab_chart,
        "Live Chart",
        st.side_tab == SideTab::Chart,
        rs.hover == Some(Hit::SideTabChart),
        rs.pressed == Some(Hit::SideTabChart),
        true,
    );
    draw_pill(
        surf,
        font,
        c,
        lay.side_tab_files,
        "Files /home",
        st.side_tab == SideTab::Files,
        rs.hover == Some(Hit::SideTabFiles),
        rs.pressed == Some(Hit::SideTabFiles),
        true,
    );

    match st.side_tab {
        SideTab::Chart => draw_chart_panel(surf, font, c, rs),
        SideTab::Files => draw_files_panel(surf, font, c, rs),
    }
}

fn draw_chart_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    rs: &RenderState<'_>,
) {
    let st = rs.state;
    let lay = &st.layout;

    draw_pill(
        surf,
        font,
        c,
        lay.chart_btn_bar,
        "Bar",
        st.chart_mode == ChartType::Bar,
        rs.hover == Some(Hit::ChartTypeBar),
        rs.pressed == Some(Hit::ChartTypeBar),
        true,
    );
    draw_pill(
        surf,
        font,
        c,
        lay.chart_btn_line,
        "Line",
        st.chart_mode == ChartType::Line,
        rs.hover == Some(Hit::ChartTypeLine),
        rs.pressed == Some(Hit::ChartTypeLine),
        true,
    );
    draw_pill(
        surf,
        font,
        c,
        lay.chart_btn_pie,
        "Pie",
        st.chart_mode == ChartType::Pie,
        rs.hover == Some(Hit::ChartTypePie),
        rs.pressed == Some(Hit::ChartTypePie),
        true,
    );

    let canvas = lay.chart_canvas;
    surf.fill_rounded_rect(canvas, 6, c.inset);
    surf.draw_rounded_outline(canvas, 6, c.grid_line);

    let (title, pts) = st.workbook.active_sheet().extract_chart_series();
    let title_rect = Rect::new(canvas.left + 8, canvas.top + 4, canvas.right - 8, canvas.top + 22);
    let fit_title = fit_ellipsis(Weight::Bold, 12, &title, title_rect.width());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        title_rect.left,
        title_rect.top,
        &fit_title,
        c.text,
        title_rect,
    );

    if pts.is_empty() {
        draw_centered(surf, font, Weight::Regular, 12, canvas, "Add numeric data", c.muted);
        return;
    }

    let plot = Rect::new(canvas.left + 12, canvas.top + 28, canvas.right - 12, canvas.bottom - 20);
    let max_val = pts
        .iter()
        .map(|(_, v)| fabs(*v))
        .fold(0.0_f64, |a, b| if b > a { b } else { a })
        .max(1.0);

    match st.chart_mode {
        ChartType::Bar | ChartType::Off => {
            // Gridlines
            for g in 0..=3 {
                let gy = plot.top + (plot.height() * g) / 3;
                surf.fill_rect(Rect::new(plot.left, gy, plot.right, gy + 1), c.grid_line);
            }
            let n = pts.len().min(8);
            let slot_w = (plot.width() / (n as i32).max(1)).max(12);
            let bar_w = (slot_w - 8).clamp(8, 34);
            for (i, (_, val)) in pts.iter().take(n).enumerate() {
                let frac = fabs(*val) / max_val;
                let bh = ((frac * (plot.height() - 12) as f64) as i32).max(4);
                let bx = plot.left + (i as i32) * slot_w + (slot_w - bar_w) / 2;
                let by = plot.bottom - bh;
                let col = CHART_COLORS[i % CHART_COLORS.len()];
                surf.fill_rounded_rect(Rect::from_xywh(bx, by, bar_w, bh), 3, col);
            }
        }
        ChartType::Line => {
            for g in 0..=3 {
                let gy = plot.top + (plot.height() * g) / 3;
                surf.fill_rect(Rect::new(plot.left, gy, plot.right, gy + 1), c.grid_line);
            }
            let n = pts.len().min(10);
            let mut coords: alloc::vec::Vec<(i32, i32)> = alloc::vec::Vec::with_capacity(n);
            for (i, (_, val)) in pts.iter().take(n).enumerate() {
                let px = if n <= 1 {
                    plot.left + plot.width() / 2
                } else {
                    plot.left + 8 + ((plot.width() - 16) * (i as i32)) / ((n as i32) - 1)
                };
                let frac = fabs(*val) / max_val;
                let py = plot.bottom - 6 - ((frac * (plot.height() - 18) as f64) as i32);
                coords.push((px, py));
            }
            for w in coords.windows(2) {
                draw_line_thick(surf, w[0].0, w[0].1, w[1].0, w[1].1, c.brand);
            }
            for (i, &(px, py)) in coords.iter().enumerate() {
                let col = CHART_COLORS[i % CHART_COLORS.len()];
                surf.fill_rounded_rect(Rect::from_xywh(px - 3, py - 3, 7, 7), 3, col);
            }
        }
        ChartType::Pie => {
            let total: f64 = pts.iter().map(|(_, v)| fabs(*v)).sum::<f64>().max(1e-9);
            let cx = plot.left + plot.width() / 2;
            let cy = plot.top + plot.height() / 2 + 4;
            let outer_r = (plot.width().min(plot.height()) / 2 - 6).max(24);
            let inner_r = outer_r / 3;
            let two_pi = 2.0 * core::f64::consts::PI;

            let mut cum_angles: alloc::vec::Vec<f64> = alloc::vec::Vec::with_capacity(pts.len());
            let mut acc = 0.0;
            for (_, v) in pts.iter().take(8) {
                acc += (fabs(*v) / total) * two_pi;
                cum_angles.push(acc);
            }

            let r2_out = outer_r * outer_r;
            let r2_in = inner_r * inner_r;
            for dy in -outer_r..=outer_r {
                for dx in -outer_r..=outer_r {
                    let d2 = dx * dx + dy * dy;
                    if d2 <= r2_out && d2 >= r2_in {
                        let mut ang = atan2(dy as f64, dx as f64);
                        if ang < 0.0 {
                            ang += two_pi;
                        }
                        let idx = cum_angles
                            .iter()
                            .position(|&a| ang <= a)
                            .unwrap_or(cum_angles.len().saturating_sub(1));
                        surf.put_rgb(cx + dx, cy + dy, CHART_COLORS[idx % CHART_COLORS.len()]);
                    }
                }
            }
        }
    }

    // Legend below chart
    let leg = lay.chart_legend;
    surf.fill_rounded_rect(leg, 6, c.inset);
    surf.draw_rounded_outline(leg, 6, c.grid_line);
    let total: f64 = pts.iter().map(|(_, v)| fabs(*v)).sum::<f64>().max(1e-9);
    for (i, (lbl, val)) in pts.iter().take(6).enumerate() {
        let ry = leg.top + 6 + (i as i32) * 19;
        if ry + 16 > leg.bottom {
            break;
        }
        let col = CHART_COLORS[i % CHART_COLORS.len()];
        surf.fill_rounded_rect(Rect::from_xywh(leg.left + 8, ry + 3, 10, 10), 2, col);
        let pct = (fabs(*val) / total) * 100.0;
        let line_txt = format!(
            "{}  {} ({:.0}%)",
            fit_ellipsis(Weight::Regular, 12, lbl, 96),
            format_number_general(*val),
            pct
        );
        let clip = Rect::new(leg.left + 24, ry, leg.right - 6, ry + 18);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            clip.left,
            ry,
            &fit_ellipsis(Weight::Regular, 12, &line_txt, clip.width()),
            c.text,
            clip,
        );
    }
}

fn draw_files_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    rs: &RenderState<'_>,
) {
    let st = rs.state;
    let lay = &st.layout;

    let hdr_clip = Rect::new(lay.sidebar.left + 10, lay.sidebar.top + 38, lay.file_refresh_btn.left - 4, lay.sidebar.top + 58);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        hdr_clip.left,
        hdr_clip.top,
        "/home Files",
        c.muted,
        hdr_clip,
    );
    draw_pill(
        surf,
        font,
        c,
        lay.file_refresh_btn,
        "Refresh",
        false,
        rs.hover == Some(Hit::FileRefresh),
        rs.pressed == Some(Hit::FileRefresh),
        true,
    );

    if st.files.is_empty() {
        let empty = Rect::new(lay.sidebar.left + 10, lay.sidebar.top + 90, lay.sidebar.right - 10, lay.sidebar.top + 140);
        draw_centered(surf, font, Weight::Regular, 12, empty, "Save XLSX to create files", c.muted);
        return;
    }

    for (i, f) in st.files.iter().take(MAX_VISIBLE_FILES).enumerate() {
        let r = lay.file_rows[i];
        let hit = Hit::FileRow(i);
        let active = st.path_buf == f.path;
        let bg = if active {
            c.brand_soft
        } else if rs.hover == Some(hit) {
            c.hover_bg
        } else {
            c.inset
        };
        surf.fill_rounded_rect(r, 5, bg);
        surf.draw_rounded_outline(r, 5, if active { c.brand } else { c.grid_line });
        let clip = Rect::new(r.left + 8, r.top + 2, r.right - 8, r.bottom - 2);
        let txt = format!("{} ({} B)", f.name, f.size);
        let ty = r.top + (r.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            font,
            if active { Weight::Bold } else { Weight::Regular },
            12,
            clip.left,
            ty,
            &fit_ellipsis(Weight::Regular, 12, &txt, clip.width()),
            if active { c.brand } else { c.text },
            clip,
        );
    }
}

fn draw_sheet_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, c: &Palette, rs: &RenderState<'_>) {
    let st = rs.state;
    let lay = &st.layout;
    surf.fill_rect(lay.sheet_bar, c.panel);
    surf.fill_rect(
        Rect::new(lay.sheet_bar.left, lay.sheet_bar.top, lay.sheet_bar.right, lay.sheet_bar.top + 1),
        c.line,
    );

    for (i, sh) in st.workbook.sheets.iter().take(MAX_VISIBLE_SHEETS).enumerate() {
        let r = lay.sheet_tabs[i];
        let active = i == st.workbook.active_sheet;
        let hit = Hit::SheetTab(i);
        draw_pill(
            surf,
            font,
            c,
            r,
            &fit_ellipsis(Weight::Bold, 12, &sh.name, r.width() - 10),
            active,
            rs.hover == Some(hit),
            rs.pressed == Some(hit),
            true,
        );
    }

    draw_pill(
        surf,
        font,
        c,
        lay.btn_add_sheet,
        "+ Sheet",
        false,
        rs.hover == Some(Hit::BtnAddSheet),
        rs.pressed == Some(Hit::BtnAddSheet),
        st.workbook.sheets.len() < crate::engine::MAX_SHEETS,
    );
    draw_pill(
        surf,
        font,
        c,
        lay.btn_del_sheet,
        "- Sheet",
        false,
        rs.hover == Some(Hit::BtnDelSheet),
        rs.pressed == Some(Hit::BtnDelSheet),
        st.workbook.sheets.len() > 1,
    );
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    rs: &RenderState<'_>,
) {
    let st = rs.state;
    let lay = &st.layout;
    surf.fill_rect(lay.status_bar, c.bg);
    surf.fill_rect(
        Rect::new(lay.status_bar.left, lay.status_bar.top, lay.status_bar.right, lay.status_bar.top + 1),
        c.line,
    );

    let dot = match st.status_tone {
        StatusTone::Ok => c.brand,
        StatusTone::Info => c.cyan,
        StatusTone::Warn => c.amber,
        StatusTone::Error => c.danger,
    };
    let ty = lay.status_bar.top + (lay.status_bar.height() - FONT_H) / 2;
    surf.fill_rounded_rect(Rect::from_xywh(10, lay.status_bar.top + 8, 8, 8), 4, dot);

    let left_clip = Rect::new(24, lay.status_bar.top + 2, 510, lay.status_bar.bottom - 2);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        left_clip.left,
        ty,
        &fit_ellipsis(Weight::Regular, 12, &st.status_msg, left_clip.width()),
        c.text,
        left_clip,
    );

    let right_txt = st.status_summary_right();
    let right_clip = Rect::new(516, lay.status_bar.top + 2, lay.status_bar.right - 8, lay.status_bar.bottom - 2);
    let tw = fonts::text_width(Weight::Regular, 12, &right_txt);
    let rx = (right_clip.right - tw).max(right_clip.left);
    fonts::draw_text(surf, font, Weight::Regular, 12, rx, ty, &right_txt, c.muted, right_clip);
}

#[allow(clippy::too_many_arguments)]
fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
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
    draw_centered(
        surf,
        font,
        if active { Weight::Bold } else { Weight::Regular },
        12,
        rect,
        label,
        ink,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_textbox(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    rect: Rect,
    text: &str,
    placeholder: &str,
    caret: usize,
    focused: bool,
) {
    surf.fill_rounded_rect(rect, 4, c.inset);
    surf.draw_rounded_outline(rect, 4, if focused { c.brand } else { c.line });
    let clip = Rect::new(rect.left + 6, rect.top + 2, rect.right - 6, rect.bottom - 2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;

    if text.is_empty() && !focused {
        fonts::draw_text(surf, font, Weight::Regular, 12, clip.left, ty, placeholder, c.muted, clip);
        return;
    }

    let safe_caret = clamp_boundary(text, caret);
    let prefix_w = fonts::text_width(Weight::Regular, 12, &text[..safe_caret]);
    let scroll_x = (prefix_w - (clip.width() - 8).max(8)).max(0);
    let draw_x = clip.left - scroll_x;
    fonts::draw_text(surf, font, Weight::Regular, 12, draw_x, ty, text, c.text, clip);
    if focused {
        let cx = (draw_x + prefix_w).clamp(clip.left, clip.right - 2);
        surf.fill_rect(Rect::from_xywh(cx, rect.top + 4, 2, (rect.height() - 8).max(10)), c.brand);
    }
}

fn draw_centered(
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

fn draw_line_thick(surf: &mut SurfaceMut<'_>, mut x0: i32, mut y0: i32, x1: i32, y1: i32, col: Color) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..512 {
        surf.fill_rect(Rect::from_xywh(x0, y0, 2, 2), col);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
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

fn clamp_boundary(s: &str, mut idx: usize) -> usize {
    if idx > s.len() {
        idx = s.len();
    }
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn fit_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "..";
    let ell_w = fonts::text_width(weight, px, ell);
    let mut out = String::new();
    for ch in text.chars() {
        let mut cand = out.clone();
        cand.push(ch);
        if fonts::text_width(weight, px, &cand) + ell_w > max_w {
            break;
        }
        out = cand;
    }
    out.push_str(ell);
    out
}
