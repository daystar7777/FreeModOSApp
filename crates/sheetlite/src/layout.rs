//! Deterministic integer layout & hit-testing geometry for SheetLite (836x568 at 90, 55).
//! Shared between host unit tests and bare-metal FreeModOS `uitk` rendering.

use crate::engine::{NumberFormat, QuickFormula, MAX_SHEETS};
use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 836;
pub const WIN_H: u32 = 568;
pub const TITLEBAR_H: i32 = 32;

pub const VISIBLE_COLS: usize = 6;
pub const VISIBLE_ROWS: usize = 14;
pub const ROW_HDR_W: i32 = 34;
pub const COL_HDR_H: i32 = 25;
pub const ROW_H: i32 = 26;
pub const VISIBLE_FILES: usize = 9;
pub const FILE_ROW_H: i32 = 28;

/// Exact pixel widths of the 6 visible grid columns (sums to 577px).
pub const COL_SLOT_WIDTHS: [i32; VISIBLE_COLS] = [128, 76, 94, 94, 98, 87];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTab {
    Inspector,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Grid,
    FormulaBar,
    FilterBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    BtnSave,
    BtnCsv,
    BtnTsv,
    BtnFiles,
    BtnSortAsc,
    BtnSortDesc,
    BtnFormat(NumberFormat),
    BtnBold,
    BtnAddRow,
    BtnUndo,
    FilterInput,
    FilterClear,
    BtnFx,
    FormulaInput,
    BtnFormulaApply,
    BtnFormulaCancel,
    ColHeader(usize),
    RowHeader(usize),
    Cell(usize, usize),
    VScrollTrack,
    HScrollLeft,
    HScrollRight,
    HScrollTrack,
    SideTabInspector,
    SideTabFiles,
    QuickFormula(QuickFormula),
    BtnFileRefresh,
    BtnNewSheet,
    BtnFileReset,
    FileRow(usize),
    SheetTab(usize),
    SheetAdd,
}

pub struct Layout {
    // Band 1: Toolbar
    pub toolbar: Rect,
    pub btn_save: Rect,
    pub btn_csv: Rect,
    pub btn_tsv: Rect,
    pub btn_files: Rect,
    pub btn_sort_asc: Rect,
    pub btn_sort_desc: Rect,
    pub btn_fmt: [Rect; 4],
    pub btn_bold: Rect,
    pub btn_add_row: Rect,
    pub btn_undo: Rect,
    pub filter_box: Rect,
    pub filter_clear: Rect,

    // Band 2: Formula bar
    pub name_box: Rect,
    pub btn_fx: Rect,
    pub formula_input: Rect,
    pub formula_preview: Rect,
    pub btn_formula_apply: Rect,
    pub btn_formula_cancel: Rect,

    // Band 3a: Grid workspace
    pub grid_panel: Rect,
    pub corner_cell: Rect,
    pub col_headers: [Rect; VISIBLE_COLS],
    pub row_headers: [Rect; VISIBLE_ROWS],
    pub grid_cells_area: Rect,
    pub vscroll_track: Rect,
    pub hscroll_left: Rect,
    pub hscroll_track: Rect,
    pub hscroll_right: Rect,

    // Band 3b: Right sidebar (Inspector / Files)
    pub side_panel: Rect,
    pub side_tab_inspector: Rect,
    pub side_tab_files: Rect,
    pub card_cell: Rect,
    pub card_stats: Rect,
    pub card_formulas: Rect,
    pub quick_formula_btns: [Rect; 6],
    pub files_dir_bar: Rect,
    pub btn_file_refresh: Rect,
    pub btn_new_sheet: Rect,
    pub btn_file_reset: Rect,
    pub files_list_area: Rect,
    pub file_rows: [Rect; VISIBLE_FILES],

    // Band 4: Sheet tabs bar
    pub tabs_hint_area: Rect,

    // Band 5: Bottom status bar
    pub status_bar: Rect,
}

impl Layout {
    pub const fn compute() -> Self {
        let w = WIN_W as i32;

        // Band 1: Action toolbar (y = 35..65)
        let toolbar = Rect::new(1, TITLEBAR_H + 3, w - 1, 65);
        let ty = 37;
        let th = 26;
        let btn_save = Rect::from_xywh(8, ty, 52, th);
        let btn_csv = Rect::from_xywh(64, ty, 46, th);
        let btn_tsv = Rect::from_xywh(114, ty, 46, th);
        let btn_files = Rect::from_xywh(164, ty, 56, th);

        let btn_sort_asc = Rect::from_xywh(232, ty, 62, th);
        let btn_sort_desc = Rect::from_xywh(298, ty, 62, th);

        let btn_fmt = [
            Rect::from_xywh(372, ty, 40, th),
            Rect::from_xywh(414, ty, 30, th),
            Rect::from_xywh(446, ty, 30, th),
            Rect::from_xywh(478, ty, 38, th),
        ];
        let btn_bold = Rect::from_xywh(520, ty, 30, th);

        let btn_add_row = Rect::from_xywh(562, ty, 52, th);
        let btn_undo = Rect::from_xywh(618, ty, 52, th);

        let filter_box = Rect::from_xywh(678, ty, 150, th);
        let filter_clear = Rect::from_xywh(806, ty + 3, 20, th - 6);

        // Band 2: Formula bar (y = 68..96)
        let fy = 69;
        let fh = 26;
        let name_box = Rect::from_xywh(8, fy, 66, fh);
        let btn_fx = Rect::from_xywh(78, fy, 32, fh);
        let formula_input = Rect::from_xywh(114, fy, 550, fh);
        let formula_preview = Rect::from_xywh(668, fy, 160, fh);
        let btn_formula_apply = Rect::from_xywh(668, fy, 78, fh);
        let btn_formula_cancel = Rect::from_xywh(750, fy, 78, fh);

        // Band 3a: Grid card (x = 8..632, y = 100..502)
        let grid_panel = Rect::new(8, 100, 632, 502);
        let gx0 = 9;
        let gy0 = 101;
        let corner_cell = Rect::from_xywh(gx0, gy0, ROW_HDR_W, COL_HDR_H);

        let mut col_headers = [Rect::EMPTY; VISIBLE_COLS];
        let mut cx = gx0 + ROW_HDR_W;
        let mut ci = 0usize;
        while ci < VISIBLE_COLS {
            let cw = COL_SLOT_WIDTHS[ci];
            col_headers[ci] = Rect::from_xywh(cx, gy0, cw, COL_HDR_H);
            cx += cw;
            ci += 1;
        }
        // cx == 9 + 34 + 577 = 620
        let grid_rows_top = gy0 + COL_HDR_H; // 126
        let grid_rows_bot = grid_rows_top + (VISIBLE_ROWS as i32) * ROW_H; // 490

        let mut row_headers = [Rect::EMPTY; VISIBLE_ROWS];
        let mut ri = 0usize;
        while ri < VISIBLE_ROWS {
            let ry = grid_rows_top + (ri as i32) * ROW_H;
            row_headers[ri] = Rect::from_xywh(gx0, ry, ROW_HDR_W, ROW_H);
            ri += 1;
        }

        let grid_cells_area = Rect::new(gx0 + ROW_HDR_W, grid_rows_top, cx, grid_rows_bot);
        let vscroll_track = Rect::new(cx, grid_rows_top, 631, grid_rows_bot);

        let hscroll_left = Rect::new(gx0, grid_rows_bot, gx0 + 20, 501);
        let hscroll_track = Rect::new(gx0 + 21, grid_rows_bot, 610, 501);
        let hscroll_right = Rect::new(611, grid_rows_bot, 631, 501);

        // Band 3b: Right sidebar (x = 638..828, y = 100..502)
        let side_panel = Rect::new(638, 100, 828, 502);
        let side_tab_inspector = Rect::from_xywh(644, 105, 88, 25);
        let side_tab_files = Rect::from_xywh(736, 105, 86, 25);

        // Inspector cards
        let card_cell = Rect::new(644, 136, 822, 218);
        let card_stats = Rect::new(644, 224, 822, 404);
        let card_formulas = Rect::new(644, 410, 822, 496);
        let quick_formula_btns = [
            Rect::from_xywh(648, 434, 54, 25),
            Rect::from_xywh(706, 434, 54, 25),
            Rect::from_xywh(764, 434, 54, 25),
            Rect::from_xywh(648, 464, 54, 25),
            Rect::from_xywh(706, 464, 54, 25),
            Rect::from_xywh(764, 464, 54, 25),
        ];

        // Files drawer controls
        let files_dir_bar = Rect::new(644, 136, 822, 158);
        let btn_file_refresh = Rect::from_xywh(644, 162, 58, 24);
        let btn_new_sheet = Rect::from_xywh(706, 162, 54, 24);
        let btn_file_reset = Rect::from_xywh(764, 162, 58, 24);
        let files_list_area = Rect::new(644, 192, 822, 192 + (VISIBLE_FILES as i32) * FILE_ROW_H);
        let mut file_rows = [Rect::EMPTY; VISIBLE_FILES];
        let mut fi = 0usize;
        while fi < VISIBLE_FILES {
            file_rows[fi] = Rect::from_xywh(644, 192 + (fi as i32) * FILE_ROW_H, 178, FILE_ROW_H - 2);
            fi += 1;
        }

        // Band 4: Sheet tabs bar (y = 506..534)
        let tabs_hint_area = Rect::new(606, 508, 828, 532);

        // Band 5: Bottom status bar (y = 538..564)
        let status_bar = Rect::new(8, 538, 828, 564);

        Self {
            toolbar,
            btn_save,
            btn_csv,
            btn_tsv,
            btn_files,
            btn_sort_asc,
            btn_sort_desc,
            btn_fmt,
            btn_bold,
            btn_add_row,
            btn_undo,
            filter_box,
            filter_clear,
            name_box,
            btn_fx,
            formula_input,
            formula_preview,
            btn_formula_apply,
            btn_formula_cancel,
            grid_panel,
            corner_cell,
            col_headers,
            row_headers,
            grid_cells_area,
            vscroll_track,
            hscroll_left,
            hscroll_track,
            hscroll_right,
            side_panel,
            side_tab_inspector,
            side_tab_files,
            card_cell,
            card_stats,
            card_formulas,
            quick_formula_btns,
            files_dir_bar,
            btn_file_refresh,
            btn_new_sheet,
            btn_file_reset,
            files_list_area,
            file_rows,
            tabs_hint_area,
            status_bar,
        }
    }

    pub fn cell_rect(&self, vis_col: usize, vis_row: usize) -> Rect {
        let ch = self.col_headers[vis_col.min(VISIBLE_COLS - 1)];
        let rh = self.row_headers[vis_row.min(VISIBLE_ROWS - 1)];
        Rect::new(ch.left, rh.top, ch.right, rh.bottom)
    }

    pub fn sheet_tab_rect(&self, index: usize, total_sheets: usize) -> Rect {
        let count = total_sheets.clamp(1, MAX_SHEETS);
        let tab_w = if count <= 4 { 94 } else { 84 };
        let x = 8 + (index as i32) * (tab_w + 4);
        Rect::from_xywh(x, 507, tab_w, 26)
    }

    pub fn sheet_add_rect(&self, total_sheets: usize) -> Rect {
        let count = total_sheets.clamp(1, MAX_SHEETS);
        let tab_w = if count <= 4 { 94 } else { 84 };
        let x = 8 + (count as i32) * (tab_w + 4);
        Rect::from_xywh(x, 507, 28, 26)
    }

    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        side_tab: SideTab,
        editing_formula: bool,
        has_filter: bool,
        sheet_count: usize,
        file_count: usize,
    ) -> Option<Hit> {
        // Toolbar
        if self.btn_save.contains_point(x, y) {
            return Some(Hit::BtnSave);
        }
        if self.btn_csv.contains_point(x, y) {
            return Some(Hit::BtnCsv);
        }
        if self.btn_tsv.contains_point(x, y) {
            return Some(Hit::BtnTsv);
        }
        if self.btn_files.contains_point(x, y) {
            return Some(Hit::BtnFiles);
        }
        if self.btn_sort_asc.contains_point(x, y) {
            return Some(Hit::BtnSortAsc);
        }
        if self.btn_sort_desc.contains_point(x, y) {
            return Some(Hit::BtnSortDesc);
        }
        for (i, r) in self.btn_fmt.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::BtnFormat(NumberFormat::ALL[i]));
            }
        }
        if self.btn_bold.contains_point(x, y) {
            return Some(Hit::BtnBold);
        }
        if self.btn_add_row.contains_point(x, y) {
            return Some(Hit::BtnAddRow);
        }
        if self.btn_undo.contains_point(x, y) {
            return Some(Hit::BtnUndo);
        }
        if has_filter && self.filter_clear.contains_point(x, y) {
            return Some(Hit::FilterClear);
        }
        if self.filter_box.contains_point(x, y) {
            return Some(Hit::FilterInput);
        }

        // Formula bar
        if self.btn_fx.contains_point(x, y) {
            return Some(Hit::BtnFx);
        }
        if self.formula_input.contains_point(x, y) {
            return Some(Hit::FormulaInput);
        }
        if editing_formula {
            if self.btn_formula_apply.contains_point(x, y) {
                return Some(Hit::BtnFormulaApply);
            }
            if self.btn_formula_cancel.contains_point(x, y) {
                return Some(Hit::BtnFormulaCancel);
            }
        }

        // Grid headers & cells
        for (c, r) in self.col_headers.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::ColHeader(c));
            }
        }
        for (r_idx, r) in self.row_headers.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::RowHeader(r_idx));
            }
        }
        if self.grid_cells_area.contains_point(x, y) {
            let mut hit_c = None;
            for (c, cr) in self.col_headers.iter().enumerate() {
                if x >= cr.left && x < cr.right {
                    hit_c = Some(c);
                    break;
                }
            }
            let vis_r = ((y - self.grid_cells_area.top) / ROW_H) as usize;
            if let Some(c) = hit_c {
                if vis_r < VISIBLE_ROWS {
                    return Some(Hit::Cell(c, vis_r));
                }
            }
        }
        if self.vscroll_track.contains_point(x, y) {
            return Some(Hit::VScrollTrack);
        }
        if self.hscroll_left.contains_point(x, y) {
            return Some(Hit::HScrollLeft);
        }
        if self.hscroll_right.contains_point(x, y) {
            return Some(Hit::HScrollRight);
        }
        if self.hscroll_track.contains_point(x, y) {
            return Some(Hit::HScrollTrack);
        }

        // Right sidebar
        if self.side_tab_inspector.contains_point(x, y) {
            return Some(Hit::SideTabInspector);
        }
        if self.side_tab_files.contains_point(x, y) {
            return Some(Hit::SideTabFiles);
        }
        match side_tab {
            SideTab::Inspector => {
                for (i, r) in self.quick_formula_btns.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::QuickFormula(QuickFormula::ALL[i]));
                    }
                }
            }
            SideTab::Files => {
                if self.btn_file_refresh.contains_point(x, y) {
                    return Some(Hit::BtnFileRefresh);
                }
                if self.btn_new_sheet.contains_point(x, y) {
                    return Some(Hit::BtnNewSheet);
                }
                if self.btn_file_reset.contains_point(x, y) {
                    return Some(Hit::BtnFileReset);
                }
                for (i, r) in self.file_rows.iter().enumerate().take(file_count.min(VISIBLE_FILES)) {
                    if r.contains_point(x, y) {
                        return Some(Hit::FileRow(i));
                    }
                }
            }
        }

        // Sheet tabs
        for i in 0..sheet_count.min(MAX_SHEETS) {
            if self.sheet_tab_rect(i, sheet_count).contains_point(x, y) {
                return Some(Hit::SheetTab(i));
            }
        }
        if sheet_count < MAX_SHEETS && self.sheet_add_rect(sheet_count).contains_point(x, y) {
            return Some(Hit::SheetAdd);
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside_window(r: Rect) -> bool {
        !r.is_empty()
            && r.left >= 0
            && r.top >= TITLEBAR_H
            && r.right <= WIN_W as i32
            && r.bottom <= WIN_H as i32
    }

    #[test]
    fn layout_bounds_and_non_overlapping_toolbar_and_tabs() {
        let lay = Layout::compute();
        let toolbar_rects = [
            lay.btn_save,
            lay.btn_csv,
            lay.btn_tsv,
            lay.btn_files,
            lay.btn_sort_asc,
            lay.btn_sort_desc,
            lay.btn_fmt[0],
            lay.btn_fmt[1],
            lay.btn_fmt[2],
            lay.btn_fmt[3],
            lay.btn_bold,
            lay.btn_add_row,
            lay.btn_undo,
            lay.filter_box,
        ];
        for r in toolbar_rects {
            assert!(inside_window(r), "toolbar rect out of bounds: {:?}", r);
        }
        for i in 0..toolbar_rects.len() {
            for j in (i + 1)..toolbar_rects.len() {
                assert!(
                    toolbar_rects[i].intersect(toolbar_rects[j]).is_empty(),
                    "toolbar overlap between {i} and {j}"
                );
            }
        }
        assert!(inside_window(lay.grid_panel));
        assert!(inside_window(lay.side_panel));
        assert!(lay.grid_panel.intersect(lay.side_panel).is_empty());
        assert!(inside_window(lay.status_bar));
    }

    #[test]
    fn layout_hit_testing_cells_tabs_and_quick_formulas() {
        let lay = Layout::compute();

        // Sheet tab 1 ("Sales Q4") center hit
        let tab1 = lay.sheet_tab_rect(1, 3);
        let cx = (tab1.left + tab1.right) / 2;
        let cy = (tab1.top + tab1.bottom) / 2;
        assert_eq!(
            lay.hit_test(cx, cy, SideTab::Inspector, false, false, 3, 3),
            Some(Hit::SheetTab(1))
        );

        // Cell (2, 3) center hit
        let cell = lay.cell_rect(2, 3);
        assert_eq!(
            lay.hit_test(
                (cell.left + cell.right) / 2,
                (cell.top + cell.bottom) / 2,
                SideTab::Inspector,
                false,
                false,
                3,
                3
            ),
            Some(Hit::Cell(2, 3))
        );

        // Quick formula SUM button
        let sum_btn = lay.quick_formula_btns[0];
        assert_eq!(
            lay.hit_test(
                (sum_btn.left + sum_btn.right) / 2,
                (sum_btn.top + sum_btn.bottom) / 2,
                SideTab::Inspector,
                false,
                false,
                3,
                3
            ),
            Some(Hit::QuickFormula(QuickFormula::Sum))
        );
    }
}
