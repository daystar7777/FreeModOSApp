//! Pure geometry and hit-testing for GridStudio Pro (`900 x 600` window at `(62, 48)`).

use gui_core::Rect;

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;
pub const TITLEBAR_H: i32 = 32;

pub const ROW_HDR_W: i32 = 38;
pub const COL_HDR_H: i32 = 24;
pub const ROW_H: i32 = 24;
pub const SCROLLBAR_W: i32 = 14;
pub const VISIBLE_ROWS: usize = 17;
pub const MAX_VISIBLE_COLS: usize = 8;
pub const MAX_VISIBLE_SHEETS: usize = 6;
pub const MAX_VISIBLE_FILES: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Grid,
    FormulaBar,
    FilterBar,
    FilePathBar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTab {
    Chart,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    BtnNew,
    BtnOpen,
    BtnSaveXlsx,
    BtnExportCsv,
    BtnExportPdf,
    BtnAutoSum,
    BtnBold,
    BtnFormat,
    BtnAlign,
    BtnSortAsc,
    BtnSortDesc,
    BtnAddRow,
    BtnAddCol,
    BtnChartMode,
    BtnUndo,
    BtnRedo,
    FormulaInput,
    FilterInput,
    PathInput,
    GridCell { vis_col: usize, vis_row: usize },
    ColHeader(usize),
    VScrollTrack,
    HScrollTrack,
    SideTabChart,
    SideTabFiles,
    ChartTypeBar,
    ChartTypeLine,
    ChartTypePie,
    FileRefresh,
    FileRow(usize),
    SheetTab(usize),
    BtnAddSheet,
    BtnDelSheet,
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub sidebar_open: bool,
    pub visible_cols: usize,
    pub col_widths: [i32; MAX_VISIBLE_COLS],

    pub app_control: Rect,
    pub toolbar: Rect,
    pub btn_new: Rect,
    pub btn_open: Rect,
    pub btn_save: Rect,
    pub btn_csv: Rect,
    pub btn_pdf: Rect,
    pub btn_autosum: Rect,
    pub btn_bold: Rect,
    pub btn_fmt: Rect,
    pub btn_align: Rect,
    pub btn_sort_asc: Rect,
    pub btn_sort_desc: Rect,
    pub btn_add_row: Rect,
    pub btn_add_col: Rect,
    pub btn_chart: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,

    pub formula_bar: Rect,
    pub cell_badge: Rect,
    pub formula_input: Rect,
    pub filter_input: Rect,
    pub path_input: Rect,

    pub grid_panel: Rect,
    pub grid_cells: Rect,
    pub vscroll_track: Rect,
    pub hscroll_track: Rect,

    pub sidebar: Rect,
    pub side_tab_chart: Rect,
    pub side_tab_files: Rect,
    pub chart_btn_bar: Rect,
    pub chart_btn_line: Rect,
    pub chart_btn_pie: Rect,
    pub chart_canvas: Rect,
    pub chart_legend: Rect,
    pub file_refresh_btn: Rect,
    pub file_list: Rect,
    pub file_rows: [Rect; MAX_VISIBLE_FILES],

    pub sheet_bar: Rect,
    pub sheet_tabs: [Rect; MAX_VISIBLE_SHEETS],
    pub btn_add_sheet: Rect,
    pub btn_del_sheet: Rect,

    pub status_bar: Rect,
}

impl Layout {
    pub fn compute(sidebar_open: bool) -> Self {
        let app_control = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
        let toolbar = Rect::new(1, 32, WIN_W - 1, 66);
        let y = 37;
        let h = 24;
        let mut x = 8;
        let next = |cur: &mut i32, w: i32| -> Rect {
            let r = Rect::from_xywh(*cur, y, w, h);
            *cur += w + 4;
            r
        };

        let btn_new = next(&mut x, 38);
        let btn_open = next(&mut x, 44);
        let btn_save = next(&mut x, 68);
        let btn_csv = next(&mut x, 36);
        let btn_pdf = next(&mut x, 36);
        x += 5;
        let btn_autosum = next(&mut x, 60);
        let btn_bold = next(&mut x, 24);
        let btn_fmt = next(&mut x, 52);
        let btn_align = next(&mut x, 40);
        x += 5;
        let btn_sort_asc = next(&mut x, 56);
        let btn_sort_desc = next(&mut x, 56);
        let btn_add_row = next(&mut x, 40);
        let btn_add_col = next(&mut x, 40);
        x += 5;
        let btn_chart = next(&mut x, 74);
        let btn_undo = next(&mut x, 44);
        let btn_redo = next(&mut x, 44);

        let formula_bar = Rect::new(1, 66, WIN_W - 1, 98);
        let cell_badge = Rect::from_xywh(8, 70, 50, 24);
        let formula_input = Rect::new(82, 70, 486, 94);
        let filter_input = Rect::new(494, 70, 656, 94);
        let path_input = Rect::new(664, 70, WIN_W - 8, 94);

        let body_top = 100;
        let body_bot = 546;
        let (grid_right, visible_cols, col_widths) = if sidebar_open {
            // Column A (125px) fits all starter metric labels, Column C (103px) fits
            // "Leader / Note" without truncation, and B/D/E/F fit all starter values
            // (125 + 84 + 103 + 88 + 88 + 88 = 576px, matching prior 6 * 96px).
            (638, 6usize, [125, 84, 103, 88, 88, 88, 0, 0])
        } else {
            // Column A widened to 132px; Columns B-H are 100px each (132 + 7 * 100 = 832px).
            (WIN_W - 8, 8usize, [132, 100, 100, 100, 100, 100, 100, 100])
        };
        let total_grid_w: i32 = col_widths[..visible_cols].iter().sum();
        let grid_panel = Rect::new(8, body_top, grid_right, body_bot);
        let grid_cells = Rect::new(
            grid_panel.left + ROW_HDR_W,
            grid_panel.top + COL_HDR_H,
            grid_panel.left + ROW_HDR_W + total_grid_w,
            grid_panel.top + COL_HDR_H + (VISIBLE_ROWS as i32) * ROW_H,
        );
        let vscroll_track = Rect::new(
            grid_panel.right - SCROLLBAR_W,
            grid_panel.top + COL_HDR_H,
            grid_panel.right,
            grid_panel.bottom - SCROLLBAR_W,
        );
        let hscroll_track = Rect::new(
            grid_panel.left + ROW_HDR_W,
            grid_panel.bottom - SCROLLBAR_W,
            grid_panel.right - SCROLLBAR_W,
            grid_panel.bottom,
        );

        let sidebar = Rect::new(644, body_top, WIN_W - 8, body_bot);
        let side_tab_chart = Rect::from_xywh(sidebar.left + 4, sidebar.top + 4, 118, 24);
        let side_tab_files = Rect::from_xywh(sidebar.left + 126, sidebar.top + 4, 118, 24);

        let chart_btn_bar = Rect::from_xywh(sidebar.left + 8, sidebar.top + 36, 72, 22);
        let chart_btn_line = Rect::from_xywh(sidebar.left + 86, sidebar.top + 36, 72, 22);
        let chart_btn_pie = Rect::from_xywh(sidebar.left + 164, sidebar.top + 36, 72, 22);
        let chart_canvas = Rect::new(sidebar.left + 8, sidebar.top + 66, sidebar.right - 8, sidebar.top + 308);
        let chart_legend = Rect::new(sidebar.left + 8, sidebar.top + 314, sidebar.right - 8, sidebar.bottom - 8);

        let file_refresh_btn = Rect::from_xywh(sidebar.right - 74, sidebar.top + 36, 66, 22);
        let file_list = Rect::new(
            sidebar.left + 8,
            sidebar.top + 64,
            sidebar.right - 8,
            sidebar.bottom - 6,
        );
        let mut file_rows = [Rect::EMPTY; MAX_VISIBLE_FILES];
        for (i, slot) in file_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(
                sidebar.left + 8,
                sidebar.top + 66 + (i as i32) * 34,
                sidebar.width() - 16,
                30,
            );
        }

        let sheet_bar = Rect::new(1, 548, WIN_W - 1, 574);
        let mut sheet_tabs = [Rect::EMPTY; MAX_VISIBLE_SHEETS];
        for (i, slot) in sheet_tabs.iter_mut().enumerate() {
            *slot = Rect::from_xywh(8 + (i as i32) * 112, 550, 108, 22);
        }
        let btn_add_sheet = Rect::from_xywh(WIN_W - 148, 550, 66, 22);
        let btn_del_sheet = Rect::from_xywh(WIN_W - 76, 550, 68, 22);

        let status_bar = Rect::new(1, 574, WIN_W - 1, WIN_H - 1);

        Self {
            sidebar_open,
            visible_cols,
            col_widths,
            app_control,
            toolbar,
            btn_new,
            btn_open,
            btn_save,
            btn_csv,
            btn_pdf,
            btn_autosum,
            btn_bold,
            btn_fmt,
            btn_align,
            btn_sort_asc,
            btn_sort_desc,
            btn_add_row,
            btn_add_col,
            btn_chart,
            btn_undo,
            btn_redo,
            formula_bar,
            cell_badge,
            formula_input,
            filter_input,
            path_input,
            grid_panel,
            grid_cells,
            vscroll_track,
            hscroll_track,
            sidebar,
            side_tab_chart,
            side_tab_files,
            chart_btn_bar,
            chart_btn_line,
            chart_btn_pie,
            chart_canvas,
            chart_legend,
            file_refresh_btn,
            file_list,
            file_rows,
            sheet_bar,
            sheet_tabs,
            btn_add_sheet,
            btn_del_sheet,
            status_bar,
        }
    }

    pub fn col_x_and_w(&self, vis_col: usize) -> (i32, i32) {
        let mut x = self.grid_cells.left;
        let clamped = vis_col.min(self.visible_cols);
        for c in 0..clamped {
            x += self.col_widths[c];
        }
        let w = if vis_col < self.visible_cols {
            self.col_widths[vis_col]
        } else {
            self.col_widths[self.visible_cols.saturating_sub(1)]
        };
        (x, w)
    }

    pub fn col_at_x(&self, x: i32) -> Option<usize> {
        if x < self.grid_cells.left || x >= self.grid_cells.right {
            return None;
        }
        let mut cur = self.grid_cells.left;
        for vc in 0..self.visible_cols {
            let next = cur + self.col_widths[vc];
            if x < next {
                return Some(vc);
            }
            cur = next;
        }
        None
    }

    pub fn cell_rect(&self, vis_col: usize, vis_row: usize) -> Rect {
        let (x, w) = self.col_x_and_w(vis_col);
        Rect::from_xywh(x, self.grid_cells.top + (vis_row as i32) * ROW_H, w, ROW_H)
    }

    pub fn col_header_rect(&self, vis_col: usize) -> Rect {
        let (x, w) = self.col_x_and_w(vis_col);
        Rect::from_xywh(x, self.grid_panel.top, w, COL_HDR_H)
    }

    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        side_tab: SideTab,
        sheet_count: usize,
        file_count: usize,
    ) -> Option<Hit> {
        let btns = [
            (self.btn_new, Hit::BtnNew),
            (self.btn_open, Hit::BtnOpen),
            (self.btn_save, Hit::BtnSaveXlsx),
            (self.btn_csv, Hit::BtnExportCsv),
            (self.btn_pdf, Hit::BtnExportPdf),
            (self.btn_autosum, Hit::BtnAutoSum),
            (self.btn_bold, Hit::BtnBold),
            (self.btn_fmt, Hit::BtnFormat),
            (self.btn_align, Hit::BtnAlign),
            (self.btn_sort_asc, Hit::BtnSortAsc),
            (self.btn_sort_desc, Hit::BtnSortDesc),
            (self.btn_add_row, Hit::BtnAddRow),
            (self.btn_add_col, Hit::BtnAddCol),
            (self.btn_chart, Hit::BtnChartMode),
            (self.btn_undo, Hit::BtnUndo),
            (self.btn_redo, Hit::BtnRedo),
            (self.formula_input, Hit::FormulaInput),
            (self.filter_input, Hit::FilterInput),
            (self.path_input, Hit::PathInput),
            (self.btn_add_sheet, Hit::BtnAddSheet),
            (self.btn_del_sheet, Hit::BtnDelSheet),
        ];
        for (r, h) in btns {
            if r.contains_point(x, y) {
                return Some(h);
            }
        }

        for i in 0..sheet_count.min(MAX_VISIBLE_SHEETS) {
            if self.sheet_tabs[i].contains_point(x, y) {
                return Some(Hit::SheetTab(i));
            }
        }

        if self.sidebar_open {
            if self.side_tab_chart.contains_point(x, y) {
                return Some(Hit::SideTabChart);
            }
            if self.side_tab_files.contains_point(x, y) {
                return Some(Hit::SideTabFiles);
            }
            match side_tab {
                SideTab::Chart => {
                    if self.chart_btn_bar.contains_point(x, y) {
                        return Some(Hit::ChartTypeBar);
                    }
                    if self.chart_btn_line.contains_point(x, y) {
                        return Some(Hit::ChartTypeLine);
                    }
                    if self.chart_btn_pie.contains_point(x, y) {
                        return Some(Hit::ChartTypePie);
                    }
                }
                SideTab::Files => {
                    if self.file_refresh_btn.contains_point(x, y) {
                        return Some(Hit::FileRefresh);
                    }
                    for i in 0..file_count.min(MAX_VISIBLE_FILES) {
                        if self.file_rows[i].contains_point(x, y) {
                            return Some(Hit::FileRow(i));
                        }
                    }
                }
            }
        }

        if self.vscroll_track.contains_point(x, y) {
            return Some(Hit::VScrollTrack);
        }
        if self.hscroll_track.contains_point(x, y) {
            return Some(Hit::HScrollTrack);
        }
        for vc in 0..self.visible_cols {
            if self.col_header_rect(vc).contains_point(x, y) {
                return Some(Hit::ColHeader(vc));
            }
        }
        if self.grid_cells.contains_point(x, y) {
            if let Some(vc) = self.col_at_x(x) {
                let vr = ((y - self.grid_cells.top) / ROW_H) as usize;
                if vr < VISIBLE_ROWS {
                    return Some(Hit::GridCell {
                        vis_col: vc,
                        vis_row: vr,
                    });
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_column_widths_preserve_total_width_and_hit_test_matches() {
        for sidebar_open in [true, false] {
            let lay = Layout::compute(sidebar_open);
            let expected_total = if sidebar_open { 576 } else { 832 };
            assert_eq!(lay.grid_cells.width(), expected_total);
            assert!(lay.col_header_rect(0).width() >= 125);
            assert!(lay.col_header_rect(2).width() >= 100);
            if sidebar_open {
                assert_eq!(&lay.col_widths[..6], &[125, 84, 103, 88, 88, 88]);
            }

            let mut expected_x = lay.grid_cells.left;
            for vc in 0..lay.visible_cols {
                let hdr = lay.col_header_rect(vc);
                let cell = lay.cell_rect(vc, 2);
                assert_eq!(hdr.left, expected_x);
                assert_eq!(cell.left, expected_x);
                assert_eq!(hdr.width(), cell.width());
                expected_x = hdr.right;

                assert_eq!(
                    lay.hit_test(hdr.left + 4, hdr.top + 4, SideTab::Chart, 2, 0),
                    Some(Hit::ColHeader(vc))
                );
                assert_eq!(
                    lay.hit_test(cell.left + 4, cell.top + 4, SideTab::Chart, 2, 0),
                    Some(Hit::GridCell { vis_col: vc, vis_row: 2 })
                );
                assert_eq!(
                    lay.hit_test(cell.right - 2, cell.top + 4, SideTab::Chart, 2, 0),
                    Some(Hit::GridCell { vis_col: vc, vis_row: 2 })
                );
            }
            assert_eq!(expected_x, lay.grid_cells.right);
        }
    }
}
