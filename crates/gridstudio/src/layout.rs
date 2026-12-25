//! Pure geometry and hit-testing for GridStudio Pro (`900 x 600` window at `(62, 48)`).

use gui_core::Rect;

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const ROW_HDR_W: i32 = 38;
pub const COL_HDR_H: i32 = 24;
pub const ROW_H: i32 = 24;
pub const SCROLLBAR_W: i32 = 14;
pub const VISIBLE_ROWS: usize = 17;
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
    pub col_w: i32,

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
    pub file_rows: [Rect; MAX_VISIBLE_FILES],

    pub sheet_bar: Rect,
    pub sheet_tabs: [Rect; MAX_VISIBLE_SHEETS],
    pub btn_add_sheet: Rect,
    pub btn_del_sheet: Rect,

    pub status_bar: Rect,
}

impl Layout {
    pub fn compute(sidebar_open: bool) -> Self {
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
        let (grid_right, visible_cols, col_w) = if sidebar_open {
            (638, 6usize, 96i32)
        } else {
            (WIN_W - 8, 8usize, 104i32)
        };
        let grid_panel = Rect::new(8, body_top, grid_right, body_bot);
        let grid_cells = Rect::new(
            grid_panel.left + ROW_HDR_W,
            grid_panel.top + COL_HDR_H,
            grid_panel.left + ROW_HDR_W + (visible_cols as i32) * col_w,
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
            col_w,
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
            file_rows,
            sheet_bar,
            sheet_tabs,
            btn_add_sheet,
            btn_del_sheet,
            status_bar,
        }
    }

    pub fn cell_rect(&self, vis_col: usize, vis_row: usize) -> Rect {
        Rect::from_xywh(
            self.grid_cells.left + (vis_col as i32) * self.col_w,
            self.grid_cells.top + (vis_row as i32) * ROW_H,
            self.col_w,
            ROW_H,
        )
    }

    pub fn col_header_rect(&self, vis_col: usize) -> Rect {
        Rect::from_xywh(
            self.grid_cells.left + (vis_col as i32) * self.col_w,
            self.grid_panel.top,
            self.col_w,
            COL_HDR_H,
        )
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
            let vc = ((x - self.grid_cells.left) / self.col_w) as usize;
            let vr = ((y - self.grid_cells.top) / ROW_H) as usize;
            if vc < self.visible_cols && vr < VISIBLE_ROWS {
                return Some(Hit::GridCell {
                    vis_col: vc,
                    vis_row: vr,
                });
            }
        }
        None
    }
}
