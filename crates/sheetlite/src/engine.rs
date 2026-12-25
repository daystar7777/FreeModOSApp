//! Core spreadsheet engine: workbook, sheets, cell formatting, live formula evaluation,
//! sorting with row-reference rewriting, live filtering, undo stack, column statistics,
//! CSV/TSV import-export, and workbook persistence.

use crate::{
    csv_io::{
        detect_delimiter, escape_record, parse_delimited, serialize_delimited, slugify_name,
        unescape_record,
    },
    decimal::Dec,
    formula::{
        col_to_letters, evaluate_formula, rewrite_row_refs, CellValue, FormulaError, SheetResolver,
    },
};
use alloc::{format, string::String, vec, vec::Vec};

pub const COLS: usize = 12; // A..L
pub const ROWS: usize = 50; // 1..50
pub const MAX_SHEETS: usize = 6;
pub const MAX_UNDO: usize = 32;

pub const APPDATA_DIR: &str = "/home/.appdata/sheetlite";
pub const WORKBOOK_PATH: &str = "/home/.appdata/sheetlite/workbook.slw";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberFormat {
    #[default]
    Auto,
    Currency,
    Percent,
    Fixed2,
}

impl NumberFormat {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Currency, Self::Percent, Self::Fixed2];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Gen",
            Self::Currency => "$",
            Self::Percent => "%",
            Self::Fixed2 => ".00",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Auto => "General",
            Self::Currency => "Currency",
            Self::Percent => "Percent",
            Self::Fixed2 => "Fixed 0.00",
        }
    }

    pub const fn code(self) -> char {
        match self {
            Self::Auto => 'A',
            Self::Currency => 'C',
            Self::Percent => 'P',
            Self::Fixed2 => 'F',
        }
    }

    pub fn from_code(c: char) -> Self {
        match c {
            'C' => Self::Currency,
            'P' => Self::Percent,
            'F' => Self::Fixed2,
            _ => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickFormula {
    Sum,
    Avg,
    Min,
    Max,
    Count,
    If,
}

impl QuickFormula {
    pub const ALL: [Self; 6] = [
        Self::Sum,
        Self::Avg,
        Self::Min,
        Self::Max,
        Self::Count,
        Self::If,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sum => "=SUM",
            Self::Avg => "=AVG",
            Self::Min => "=MIN",
            Self::Max => "=MAX",
            Self::Count => "=CNT",
            Self::If => "=IF",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cell {
    pub raw: String,
    pub fmt: NumberFormat,
    pub bold: bool,
}

impl Cell {
    pub fn is_formula(&self) -> bool {
        self.raw.trim_start().starts_with('=')
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SparkBar {
    pub label: String,
    pub value: Dec,
    pub permille: i32, // 0..=1000
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnStats {
    pub col: usize,
    pub header: String,
    pub count: usize,
    pub sum: Dec,
    pub avg: Dec,
    pub min: Dec,
    pub max: Dec,
    pub currency_like: bool,
    pub percent_like: bool,
    pub bars: Vec<SparkBar>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedFileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct Sheet {
    pub name: String,
    pub slug: String,
    pub cells: Vec<Cell>,
    pub values: Vec<CellValue>,
    pub cursor_col: usize,
    pub cursor_row: usize,
    pub scroll_col: usize,
    pub scroll_row: usize,
    pub filter_query: String,
    pub sort_col: Option<usize>,
    pub sort_asc: bool,
    pub visible_rows: Vec<usize>,
    pub dirty: bool,
    undo_stack: Vec<Vec<Cell>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EvalMark {
    Unvisited,
    Visiting,
    Done,
}

struct SheetEvalCtx<'a> {
    cells: &'a [Cell],
    values: Vec<CellValue>,
    marks: Vec<EvalMark>,
}

impl<'a> SheetEvalCtx<'a> {
    fn new(cells: &'a [Cell]) -> Self {
        let n = COLS * ROWS;
        Self {
            cells,
            values: vec![CellValue::Empty; n],
            marks: vec![EvalMark::Unvisited; n],
        }
    }

    fn eval_index(&mut self, col: usize, row: usize) -> CellValue {
        if col >= COLS || row >= ROWS {
            return CellValue::Error(FormulaError::Ref);
        }
        let idx = row * COLS + col;
        match self.marks[idx] {
            EvalMark::Done => return self.values[idx].clone(),
            EvalMark::Visiting => return CellValue::Error(FormulaError::Cycle),
            EvalMark::Unvisited => {}
        }
        self.marks[idx] = EvalMark::Visiting;
        let raw = self.cells[idx].raw.trim();
        let val = if raw.is_empty() {
            CellValue::Empty
        } else if raw.starts_with('=') {
            evaluate_formula(raw, self)
        } else if raw.eq_ignore_ascii_case("TRUE") {
            CellValue::Bool(true)
        } else if raw.eq_ignore_ascii_case("FALSE") {
            CellValue::Bool(false)
        } else if let Some(parsed) = Dec::parse_rich(raw) {
            CellValue::Number(parsed.value)
        } else {
            CellValue::Text(String::from(self.cells[idx].raw.as_str()))
        };
        self.values[idx] = val.clone();
        self.marks[idx] = EvalMark::Done;
        val
    }
}

impl<'a> SheetResolver for SheetEvalCtx<'a> {
    fn cols(&self) -> usize {
        COLS
    }

    fn rows(&self) -> usize {
        ROWS
    }

    fn eval_cell(&mut self, col: usize, row: usize) -> CellValue {
        self.eval_index(col, row)
    }
}

impl Sheet {
    pub fn new(name: &str) -> Self {
        let n = COLS * ROWS;
        let mut sheet = Self {
            name: String::from(name),
            slug: slugify_name(name),
            cells: vec![Cell::default(); n],
            values: vec![CellValue::Empty; n],
            cursor_col: 0,
            cursor_row: 0,
            scroll_col: 0,
            scroll_row: 0,
            filter_query: String::new(),
            sort_col: None,
            sort_asc: true,
            visible_rows: (0..ROWS).collect(),
            dirty: false,
            undo_stack: Vec::new(),
        };
        sheet.recalc();
        sheet
    }

    #[inline]
    pub fn idx(col: usize, row: usize) -> usize {
        row * COLS + col
    }

    pub fn cell(&self, col: usize, row: usize) -> &Cell {
        &self.cells[Self::idx(col.min(COLS - 1), row.min(ROWS - 1))]
    }

    pub fn value(&self, col: usize, row: usize) -> &CellValue {
        &self.values[Self::idx(col.min(COLS - 1), row.min(ROWS - 1))]
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.cells.clone());
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.cells = prev;
            self.dirty = true;
            self.recalc();
            self.rebuild_visible_rows();
            true
        } else {
            false
        }
    }

    pub fn set_raw(&mut self, col: usize, row: usize, raw: impl Into<String>, record_undo: bool) {
        if col >= COLS || row >= ROWS {
            return;
        }
        let next = raw.into();
        let idx = Self::idx(col, row);
        if self.cells[idx].raw == next {
            return;
        }
        if record_undo {
            self.push_undo();
        }
        // Auto-detect currency or percent hint on manual entry if cell format is Auto.
        if !next.trim_start().starts_with('=') && self.cells[idx].fmt == NumberFormat::Auto {
            if let Some(p) = Dec::parse_rich(&next) {
                if p.hinted_currency {
                    self.cells[idx].fmt = NumberFormat::Currency;
                } else if p.hinted_percent {
                    self.cells[idx].fmt = NumberFormat::Percent;
                }
            }
        }
        self.cells[idx].raw = next;
        self.dirty = true;
        self.recalc();
        self.rebuild_visible_rows();
    }

    pub fn set_format(&mut self, col: usize, row: usize, fmt: NumberFormat, record_undo: bool) {
        if col >= COLS || row >= ROWS {
            return;
        }
        let idx = Self::idx(col, row);
        if self.cells[idx].fmt == fmt {
            return;
        }
        if record_undo {
            self.push_undo();
        }
        self.cells[idx].fmt = fmt;
        self.dirty = true;
    }

    pub fn toggle_bold(&mut self, col: usize, row: usize, record_undo: bool) {
        if col >= COLS || row >= ROWS {
            return;
        }
        if record_undo {
            self.push_undo();
        }
        let idx = Self::idx(col, row);
        self.cells[idx].bold = !self.cells[idx].bold;
        self.dirty = true;
    }

    pub fn clear_cell(&mut self, col: usize, row: usize) {
        if col >= COLS || row >= ROWS {
            return;
        }
        let idx = Self::idx(col, row);
        if self.cells[idx].raw.is_empty() {
            return;
        }
        self.push_undo();
        self.cells[idx].raw.clear();
        self.dirty = true;
        self.recalc();
        self.rebuild_visible_rows();
    }

    pub fn recalc(&mut self) {
        let mut ctx = SheetEvalCtx::new(&self.cells);
        for r in 0..ROWS {
            for c in 0..COLS {
                let _ = ctx.eval_index(c, r);
            }
        }
        self.values = ctx.values;
    }

    pub fn display_text(&self, col: usize, row: usize) -> String {
        let idx = Self::idx(col.min(COLS - 1), row.min(ROWS - 1));
        format_cell_value(&self.values[idx], self.cells[idx].fmt)
    }

    /// Rebuilds the list of visible row indices based on `self.filter_query`.
    pub fn rebuild_visible_rows(&mut self) {
        let q = self.filter_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            self.visible_rows = (0..ROWS).collect();
            return;
        }
        let mut vis = Vec::new();
        // Always keep header row 0 visible when filtering
        vis.push(0);
        for r in 1..ROWS {
            let mut matched = false;
            for c in 0..COLS {
                let idx = Self::idx(c, r);
                if self.cells[idx].raw.is_empty() {
                    continue;
                }
                if self.cells[idx].raw.to_ascii_lowercase().contains(&q)
                    || self.display_text(c, r).to_ascii_lowercase().contains(&q)
                {
                    matched = true;
                    break;
                }
            }
            if matched {
                vis.push(r);
            }
        }
        self.visible_rows = vis;
        if self.scroll_row >= self.visible_rows.len() {
            self.scroll_row = 0;
        }
        if !self.visible_rows.contains(&self.cursor_row) {
            if let Some(&first_data) = self.visible_rows.get(1).or_else(|| self.visible_rows.first()) {
                self.cursor_row = first_data;
            }
        }
    }

    pub fn set_filter(&mut self, query: impl Into<String>) {
        self.filter_query = query.into();
        self.scroll_row = 0;
        self.rebuild_visible_rows();
    }

    /// Detect the contiguous sortable data row range `[1, end)` (preserving header row 0 and summary rows).
    pub fn data_row_bounds(&self) -> (usize, usize) {
        let start = 1usize;
        let mut end = start;
        for r in start..ROWS {
            if self.is_row_empty(r) || self.is_summary_row(r) {
                break;
            }
            end = r + 1;
        }
        (start, end)
    }

    pub fn is_row_empty(&self, row: usize) -> bool {
        (0..COLS).all(|c| self.cells[Self::idx(c, row)].raw.is_empty())
    }

    pub fn is_summary_row(&self, row: usize) -> bool {
        if row == 0 {
            return false;
        }
        let first = self.cells[Self::idx(0, row)].raw.trim().to_ascii_lowercase();
        if first.starts_with("total")
            || first.starts_with("average")
            || first.starts_with("class avg")
            || first.starts_with("minimum")
            || first.starts_with("maximum")
            || first.starts_with("lowest")
            || first.starts_with("highest")
            || first.starts_with("peak")
            || first.starts_with("summary")
        {
            return true;
        }
        for c in 0..COLS {
            let u = self.cells[Self::idx(c, row)].raw.to_ascii_uppercase();
            if u.starts_with('=')
                && (u.contains("SUM(")
                    || u.contains("AVG(")
                    || u.contains("AVERAGE(")
                    || u.contains("MIN(")
                    || u.contains("MAX(")
                    || u.contains("COUNT(")
                    || u.contains("COUNTIF("))
            {
                return true;
            }
        }
        false
    }

    /// Sort contiguous data rows `[1..end)` by `col`, preserving header row 0 and summary rows,
    /// and rewriting relative same-row cell references so row formulas remain valid!
    pub fn sort_by_column(&mut self, col: usize, ascending: bool) -> usize {
        if col >= COLS {
            return 0;
        }
        let (start, end) = self.data_row_bounds();
        if end <= start + 1 {
            return 0;
        }
        self.push_undo();

        let mut order: Vec<usize> = (start..end).collect();
        order.sort_by(|&ra, &rb| {
            let va = self.value(col, ra);
            let vb = self.value(col, rb);
            let ord = sort_compare_cell_values(va, vb);
            if ascending {
                ord
            } else {
                ord.reverse()
            }
        });

        let mut new_rows: Vec<Vec<Cell>> = Vec::with_capacity(order.len());
        for (offset, &old_row) in order.iter().enumerate() {
            let new_row = start + offset;
            let mut row_cells = Vec::with_capacity(COLS);
            for c in 0..COLS {
                let mut cell = self.cells[Self::idx(c, old_row)].clone();
                if cell.is_formula() {
                    cell.raw = rewrite_row_refs(&cell.raw, old_row, new_row, COLS, ROWS);
                }
                row_cells.push(cell);
            }
            new_rows.push(row_cells);
        }

        for (offset, row_cells) in new_rows.into_iter().enumerate() {
            let r = start + offset;
            for (c, cell) in row_cells.into_iter().enumerate() {
                self.cells[Self::idx(c, r)] = cell;
            }
        }

        self.sort_col = Some(col);
        self.sort_asc = ascending;
        self.dirty = true;
        self.recalc();
        self.rebuild_visible_rows();
        end - start
    }

    /// Insert a new blank row right before the summary block (or after the last data row)
    /// and shift lower rows down cleanly, selecting the new row.
    pub fn insert_data_row(&mut self) -> Option<usize> {
        let (_, insert_at) = self.data_row_bounds();
        if insert_at >= ROWS - 1 {
            return None;
        }
        self.push_undo();
        if !self.filter_query.is_empty() {
            self.filter_query.clear();
            self.scroll_row = 0;
        }
        // Shift rows [insert_at..ROWS-1) down by 1
        for r in (insert_at + 1..ROWS).rev() {
            for c in 0..COLS {
                let mut cell = self.cells[Self::idx(c, r - 1)].clone();
                if cell.is_formula() {
                    cell.raw = rewrite_row_refs(&cell.raw, r - 1, r, COLS, ROWS);
                }
                self.cells[Self::idx(c, r)] = cell;
            }
        }
        // Clear inserted row, copying formats from the row above if available
        for c in 0..COLS {
            let inherited_fmt = if insert_at > 1 {
                self.cells[Self::idx(c, insert_at - 1)].fmt
            } else {
                NumberFormat::Auto
            };
            self.cells[Self::idx(c, insert_at)] = Cell {
                raw: String::new(),
                fmt: inherited_fmt,
                bold: false,
            };
        }
        self.cursor_row = insert_at;
        self.cursor_col = 0;
        self.dirty = true;
        self.recalc();
        self.rebuild_visible_rows();
        Some(insert_at)
    }

    /// Build a smart quick-formula template for the current cursor cell.
    pub fn build_quick_formula(&self, kind: QuickFormula) -> String {
        let col = self.cursor_col;
        let row = self.cursor_row;
        let col_ltr = col_to_letters(col);
        let (d_start, d_end) = self.data_row_bounds();
        let range_start = (d_start + 1).min(ROWS);
        let range_end = if row > d_start && row < d_end {
            row
        } else {
            d_end.max(d_start + 1)
        };
        let range = format!("{col_ltr}{range_start}:{col_ltr}{range_end}");

        match kind {
            QuickFormula::Sum => format!("=SUM({range})"),
            QuickFormula::Avg => format!("=AVG({range})"),
            QuickFormula::Min => format!("=MIN({range})"),
            QuickFormula::Max => format!("=MAX({range})"),
            QuickFormula::Count => format!("=COUNT({range})"),
            QuickFormula::If => {
                let left_col = col.saturating_sub(1);
                let left_ref = format!("{}{}", col_to_letters(left_col), row + 1);
                format!("=IF({left_ref}>0,\"Yes\",\"No\")")
            }
        }
    }

    /// Compute live summary statistics and top-5 sparkbars for `col` (falling back to best numeric column if `col` has no numbers).
    pub fn column_stats(&self, preferred_col: usize) -> ColumnStats {
        let mut target_col = preferred_col.min(COLS - 1);
        let mut stats = self.collect_col_stats(target_col);
        if stats.count == 0 {
            for c in 0..COLS {
                let cand = self.collect_col_stats(c);
                if cand.count > 0 {
                    target_col = c;
                    stats = cand;
                    break;
                }
            }
        }
        stats.col = target_col;
        stats
    }

    fn collect_col_stats(&self, col: usize) -> ColumnStats {
        let header_raw = self.display_text(col, 0);
        let header = if header_raw.is_empty() {
            format!("Column {}", col_to_letters(col))
        } else {
            header_raw
        };

        let mut items: Vec<(String, Dec)> = Vec::new();
        let mut currency_votes = 0usize;
        let mut percent_votes = 0usize;

        for &r in &self.visible_rows {
            if r == 0 || self.is_summary_row(r) {
                continue;
            }
            if let CellValue::Number(d) = self.value(col, r) {
                let cell = self.cell(col, r);
                if cell.fmt == NumberFormat::Currency {
                    currency_votes += 1;
                } else if cell.fmt == NumberFormat::Percent {
                    percent_votes += 1;
                }
                let lbl = {
                    let s = self.display_text(0, r);
                    if s.is_empty() {
                        format!("Row {}", r + 1)
                    } else {
                        s
                    }
                };
                items.push((lbl, *d));
            }
        }

        if items.is_empty() {
            return ColumnStats {
                col,
                header,
                ..ColumnStats::default()
            };
        }

        let count = items.len();
        let mut sum = Dec::ZERO;
        let mut min = items[0].1;
        let mut max = items[0].1;
        let mut max_abs = Dec::ZERO;
        for (_, v) in &items {
            sum = sum.checked_add(*v).unwrap_or(sum);
            if *v < min {
                min = *v;
            }
            if *v > max {
                max = *v;
            }
            let abs = v.checked_abs().unwrap_or(Dec::ZERO);
            if abs > max_abs {
                max_abs = abs;
            }
        }
        let avg = sum
            .checked_div(Dec::from_int(count as i64))
            .unwrap_or(Dec::ZERO);

        // Top 5 entries by absolute magnitude for the mini sparkbar chart
        let mut ranked = items;
        ranked.sort_by(|a, b| {
            let aa = a.1.checked_abs().unwrap_or(Dec::ZERO);
            let bb = b.1.checked_abs().unwrap_or(Dec::ZERO);
            bb.cmp(&aa)
        });
        ranked.truncate(5);

        let mut bars = Vec::with_capacity(ranked.len());
        for (label, value) in ranked {
            let abs = value.checked_abs().unwrap_or(Dec::ZERO);
            let permille = if max_abs.0 > 0 {
                ((abs.0 * 1000) / max_abs.0).clamp(40, 1000) as i32
            } else {
                0
            };
            bars.push(SparkBar {
                label,
                value,
                permille,
            });
        }

        ColumnStats {
            col,
            header,
            count,
            sum,
            avg,
            min,
            max,
            currency_like: currency_votes * 2 >= count,
            percent_like: percent_votes * 2 >= count,
            bars,
        }
    }

    pub fn format_stat_dec(&self, stats: &ColumnStats, d: Dec) -> String {
        if stats.currency_like {
            d.format_currency()
        } else if stats.percent_like {
            d.format_percent()
        } else {
            d.format_auto()
        }
    }

    pub fn format_kpi_dec(&self, stats: &ColumnStats, d: Dec) -> String {
        if stats.currency_like {
            d.format_currency_kpi()
        } else if stats.percent_like {
            d.format_percent()
        } else {
            d.round(2).format_auto()
        }
    }

    /// Export table as RFC 4180 CSV or TSV (`evaluated == true` exports formatted/computed values;
    /// `evaluated == false` exports raw formulas & inputs).
    pub fn export_delimited(&self, delimiter: char, evaluated: bool) -> String {
        let mut table: Vec<Vec<String>> = Vec::with_capacity(ROWS);
        for r in 0..ROWS {
            let mut row = Vec::with_capacity(COLS);
            for c in 0..COLS {
                let s = if evaluated {
                    let v = self.value(c, r);
                    match v {
                        CellValue::Number(d) => match self.cell(c, r).fmt {
                            NumberFormat::Currency => d.format_currency(),
                            NumberFormat::Percent => d.format_percent(),
                            NumberFormat::Fixed2 => d.format_fixed2(),
                            NumberFormat::Auto => d.format_general(),
                        },
                        _ => v.as_plain_string(),
                    }
                } else {
                    self.cell(c, r).raw.clone()
                };
                row.push(s);
            }
            table.push(row);
        }
        serialize_delimited(&table, delimiter)
    }

    /// Create a sheet from CSV or TSV text (auto-detecting delimiter and currency/percent columns).
    pub fn from_delimited_text(name: &str, text: &str) -> Self {
        let delim = detect_delimiter(text);
        let parsed = parse_delimited(text, delim);
        let mut sheet = Self::new(name);
        for (r, row) in parsed.iter().take(ROWS).enumerate() {
            for (c, val) in row.iter().take(COLS).enumerate() {
                let idx = Self::idx(c, r);
                let mut fmt = NumberFormat::Auto;
                if !val.trim_start().starts_with('=') {
                    if let Some(p) = Dec::parse_rich(val) {
                        if p.hinted_currency {
                            fmt = NumberFormat::Currency;
                        } else if p.hinted_percent {
                            fmt = NumberFormat::Percent;
                        }
                    }
                }
                sheet.cells[idx] = Cell {
                    raw: val.clone(),
                    fmt,
                    bold: r == 0,
                };
            }
        }
        sheet.recalc();
        sheet.rebuild_visible_rows();
        sheet.dirty = false;
        sheet
    }

    pub fn populated_row_count(&self) -> usize {
        let mut count = 0usize;
        for r in 0..ROWS {
            if !self.is_row_empty(r) {
                count += 1;
            }
        }
        count
    }

    pub fn last_populated_col(&self, row: usize) -> usize {
        let target_row = row.min(ROWS - 1);
        for c in (0..COLS).rev() {
            if !self.cells[Self::idx(c, target_row)].raw.is_empty() {
                return c;
            }
        }
        for c in (0..COLS).rev() {
            if !self.cells[Self::idx(c, 0)].raw.is_empty() {
                return c;
            }
        }
        5.min(COLS - 1)
    }

    pub fn ensure_cursor_visible(&mut self, vis_cols: usize, vis_rows: usize) {
        if self.cursor_col < self.scroll_col {
            self.scroll_col = self.cursor_col;
        } else if self.cursor_col >= self.scroll_col + vis_cols {
            self.scroll_col = self.cursor_col + 1 - vis_cols;
        }

        if let Some(pos) = self.visible_rows.iter().position(|&r| r == self.cursor_row) {
            if pos < self.scroll_row {
                self.scroll_row = pos;
            } else if pos >= self.scroll_row + vis_rows {
                self.scroll_row = pos + 1 - vis_rows;
            }
        }
    }

    pub fn move_cursor(&mut self, dc: isize, dr: isize, vis_cols: usize, vis_rows: usize) {
        let next_col = (self.cursor_col as isize + dc).clamp(0, (COLS - 1) as isize) as usize;
        self.cursor_col = next_col;

        if dr != 0 && !self.visible_rows.is_empty() {
            let cur_pos = self
                .visible_rows
                .iter()
                .position(|&r| r == self.cursor_row)
                .unwrap_or(0);
            let next_pos = (cur_pos as isize + dr)
                .clamp(0, (self.visible_rows.len() - 1) as isize)
                as usize;
            self.cursor_row = self.visible_rows[next_pos];
        }
        self.ensure_cursor_visible(vis_cols, vis_rows);
    }
}

pub fn format_cell_value(val: &CellValue, fmt: NumberFormat) -> String {
    match val {
        CellValue::Empty => String::new(),
        CellValue::Number(d) => match fmt {
            NumberFormat::Auto => d.format_auto(),
            NumberFormat::Currency => d.format_currency(),
            NumberFormat::Percent => d.format_percent(),
            NumberFormat::Fixed2 => d.format_fixed2(),
        },
        CellValue::Text(s) => s.clone(),
        CellValue::Bool(b) => String::from(if *b { "TRUE" } else { "FALSE" }),
        CellValue::Error(e) => String::from(e.as_str()),
    }
}

fn sort_compare_cell_values(a: &CellValue, b: &CellValue) -> core::cmp::Ordering {
    use core::cmp::Ordering;
    match (a, b) {
        (CellValue::Empty, CellValue::Empty) => Ordering::Equal,
        (CellValue::Empty, _) => Ordering::Greater,
        (_, CellValue::Empty) => Ordering::Less,
        (CellValue::Number(x), CellValue::Number(y)) => x.cmp(y),
        (CellValue::Number(_), _) => Ordering::Less,
        (_, CellValue::Number(_)) => Ordering::Greater,
        (CellValue::Text(x), CellValue::Text(y)) => {
            x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase())
        }
        _ => a
            .as_plain_string()
            .to_ascii_lowercase()
            .cmp(&b.as_plain_string().to_ascii_lowercase()),
    }
}

/// Complete SheetLite workbook holding multiple sheets.
#[derive(Debug, Clone)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
    pub active: usize,
}

impl Workbook {
    pub fn starter() -> Self {
        Self {
            sheets: vec![
                build_budget_sheet(),
                build_sales_sheet(),
                build_gradebook_sheet(),
            ],
            active: 0,
        }
    }

    pub fn active_sheet(&self) -> &Sheet {
        &self.sheets[self.active.min(self.sheets.len().saturating_sub(1))]
    }

    pub fn active_sheet_mut(&mut self) -> &mut Sheet {
        let idx = self.active.min(self.sheets.len().saturating_sub(1));
        &mut self.sheets[idx]
    }

    pub fn any_dirty(&self) -> bool {
        self.sheets.iter().any(|s| s.dirty)
    }

    pub fn select_sheet(&mut self, idx: usize) -> bool {
        if idx < self.sheets.len() && idx != self.active {
            self.active = idx;
            true
        } else {
            false
        }
    }

    pub fn add_blank_sheet(&mut self) -> Option<usize> {
        if self.sheets.len() >= MAX_SHEETS {
            return None;
        }
        let n = self.sheets.len() + 1;
        let mut s = Sheet::new(&format!("Sheet {n}"));
        s.set_raw(0, 0, "Item", false);
        s.set_raw(1, 0, "Category", false);
        s.set_raw(2, 0, "Value", false);
        s.set_raw(3, 0, "Notes", false);
        for c in 0..4 {
            s.cells[Sheet::idx(c, 0)].bold = true;
        }
        s.cursor_col = 0;
        s.cursor_row = 1;
        s.dirty = true;
        s.recalc();
        s.rebuild_visible_rows();
        self.sheets.push(s);
        self.active = self.sheets.len() - 1;
        Some(self.active)
    }

    /// Open a CSV/TSV file into an existing matching tab or add/replace a sheet tab cleanly.
    pub fn open_delimited(&mut self, filename: &str, text: &str) -> usize {
        let stem = filename
            .rsplit('/')
            .next()
            .unwrap_or(filename)
            .strip_suffix(".csv")
            .or_else(|| filename.rsplit('/').next().unwrap_or(filename).strip_suffix(".tsv"))
            .unwrap_or(filename);
        let display = prettify_stem(stem);
        let sheet = Sheet::from_delimited_text(&display, text);
        if let Some(pos) = self.sheets.iter().position(|s| s.slug == sheet.slug) {
            self.sheets[pos] = sheet;
            self.active = pos;
            pos
        } else if self.sheets.len() < MAX_SHEETS {
            self.sheets.push(sheet);
            self.active = self.sheets.len() - 1;
            self.active
        } else {
            let pos = self.sheets.len() - 1;
            self.sheets[pos] = sheet;
            self.active = pos;
            pos
        }
    }

    /// Serialize entire workbook (all sheets, formulas, formats, bold flags, cursors) into `.slw` text.
    pub fn serialize_slw(&self) -> String {
        let mut out = String::new();
        out.push_str("SLW1\n");
        out.push_str(&format!("ACTIVE\t{}\n", self.active));
        for sheet in &self.sheets {
            out.push_str(&format!(
                "SHEET\t{}\t{}\t{}\t{}\n",
                escape_record(&sheet.name),
                escape_record(&sheet.slug),
                sheet.cursor_col,
                sheet.cursor_row
            ));
            for r in 0..ROWS {
                for c in 0..COLS {
                    let cell = sheet.cell(c, r);
                    if !cell.raw.is_empty() || cell.fmt != NumberFormat::Auto || cell.bold {
                        out.push_str(&format!(
                            "C\t{c}\t{r}\t{}\t{}\t{}\n",
                            cell.fmt.code(),
                            if cell.bold { 1 } else { 0 },
                            escape_record(&cell.raw)
                        ));
                    }
                }
            }
        }
        out
    }

    /// Deserialize `.slw` workbook text safely (returns `None` if malformed or empty).
    pub fn deserialize_slw(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()?.trim() != "SLW1" {
            return None;
        }
        let mut active = 0usize;
        let mut sheets: Vec<Sheet> = Vec::new();
        for line in lines {
            if line.is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.split('\t').collect();
            match parts.first().copied() {
                Some("ACTIVE") if parts.len() >= 2 => {
                    active = parts[1].parse::<usize>().unwrap_or(0);
                }
                Some("SHEET") if parts.len() >= 5 && sheets.len() < MAX_SHEETS => {
                    let name = unescape_record(parts[1]);
                    let slug = unescape_record(parts[2]);
                    let mut s = Sheet::new(&name);
                    if !slug.is_empty() {
                        s.slug = slug;
                    }
                    s.cursor_col = parts[3].parse::<usize>().unwrap_or(0).min(COLS - 1);
                    s.cursor_row = parts[4].parse::<usize>().unwrap_or(0).min(ROWS - 1);
                    sheets.push(s);
                }
                Some("C") if parts.len() >= 6 => {
                    if let Some(sheet) = sheets.last_mut() {
                        let c = parts[1].parse::<usize>().ok()?;
                        let r = parts[2].parse::<usize>().ok()?;
                        if c < COLS && r < ROWS {
                            let fmt = parts[3]
                                .chars()
                                .next()
                                .map(NumberFormat::from_code)
                                .unwrap_or(NumberFormat::Auto);
                            let bold = parts[4] == "1";
                            let raw = unescape_record(parts[5]);
                            sheet.cells[Sheet::idx(c, r)] = Cell { raw, fmt, bold };
                        }
                    }
                }
                _ => {}
            }
        }
        if sheets.is_empty() {
            return None;
        }
        for s in &mut sheets {
            s.recalc();
            s.rebuild_visible_rows();
            s.dirty = false;
        }
        let active = active.min(sheets.len() - 1);
        Some(Self { sheets, active })
    }
}

fn prettify_stem(stem: &str) -> String {
    let mut out = String::new();
    let mut cap_next = true;
    for ch in stem.chars() {
        if ch == '_' || ch == '-' {
            out.push(' ');
            cap_next = true;
        } else if cap_next {
            out.push(ch.to_ascii_uppercase());
            cap_next = false;
        } else {
            out.push(ch);
        }
        if out.len() >= 18 {
            break;
        }
    }
    if out.is_empty() {
        String::from("Imported")
    } else {
        out
    }
}

fn set_seed_row(sheet: &mut Sheet, row: usize, cols: &[&str], bold: bool) {
    for (c, &text) in cols.iter().enumerate().take(COLS) {
        let idx = Sheet::idx(c, row);
        sheet.cells[idx].raw = String::from(text);
        sheet.cells[idx].bold = bold;
    }
}

pub fn build_budget_sheet() -> Sheet {
    let mut s = Sheet::new("Q4 Budget");
    set_seed_row(&mut s, 0, &["Item", "Dept", "Budget", "Actual", "Variance", "Status"], true);
    let rows: [&[&str]; 8] = [
        &["Cloud Hosting", "Infra", "14500", "15820", "=D2-C2", "=IF(D2>C2,\"Over\",\"OK\")"],
        &["CI Build Farm", "Infra", "6200", "5740", "=D3-C3", "=IF(D3>C3,\"Over\",\"OK\")"],
        &["Design Tools", "Product", "3800", "3650", "=D4-C4", "=IF(D4>C4,\"Over\",\"OK\")"],
        &["Security Audit", "SecOps", "9500", "9500", "=D5-C5", "=IF(D5>C5,\"Over\",\"OK\")"],
        &["Team Offsite", "Ops", "7400", "8150", "=D6-C6", "=IF(D6>C6,\"Over\",\"OK\")"],
        &["Dev Laptops", "Eng", "12000", "11250", "=D7-C7", "=IF(D7>C7,\"Over\",\"OK\")"],
        &["Docs & QA", "Eng", "4600", "4280", "=D8-C8", "=IF(D8>C8,\"Over\",\"OK\")"],
        &["Analytics API", "Data", "5200", "5890", "=D9-C9", "=IF(D9>C9,\"Over\",\"OK\")"],
    ];
    for (i, row) in rows.iter().enumerate() {
        set_seed_row(&mut s, i + 1, row, false);
    }
    set_seed_row(
        &mut s,
        9,
        &["Total", "=COUNT(C2:C9)", "=SUM(C2:C9)", "=SUM(D2:D9)", "=SUM(E2:E9)", "=IF(E10>0,\"Over\",\"OK\")"],
        true,
    );
    set_seed_row(
        &mut s,
        10,
        &["Average", "items", "=AVG(C2:C9)", "=AVG(D2:D9)", "=AVG(E2:E9)", "=COUNTIF(F2:F9,\"Over\")"],
        true,
    );
    set_seed_row(
        &mut s,
        11,
        &["Minimum", "low", "=MIN(C2:C9)", "=MIN(D2:D9)", "=MIN(E2:E9)", "min"],
        false,
    );
    set_seed_row(
        &mut s,
        12,
        &["Maximum", "high", "=MAX(C2:C9)", "=MAX(D2:D9)", "=MAX(E2:E9)", "max"],
        false,
    );

    for r in 1..=12 {
        for c in 2..=4 {
            s.cells[Sheet::idx(c, r)].fmt = NumberFormat::Currency;
        }
    }
    s.cursor_col = 3; // D10 (=SUM(D2:D9)) -> highlights Actual column + live formula!
    s.cursor_row = 9;
    s.recalc();
    s.rebuild_visible_rows();
    s.dirty = false;
    s
}

pub fn build_sales_sheet() -> Sheet {
    let mut s = Sheet::new("Sales Q4");
    set_seed_row(&mut s, 0, &["Product", "Region", "Units", "Price", "Revenue", "Tier"], true);
    let rows: [&[&str]; 7] = [
        &["Workstation X1", "North", "42", "1299", "=C2*D2", "=IF(E2>=25000,\"Gold\",\"Core\")"],
        &["Mini Node M4", "West", "85", "449", "=C3*D3", "=IF(E3>=25000,\"Gold\",\"Core\")"],
        &["Display 4K", "East", "56", "589", "=C4*D4", "=IF(E4>=25000,\"Gold\",\"Core\")"],
        &["Mech Key Pro", "South", "140", "149", "=C5*D5", "=IF(E5>=25000,\"Gold\",\"Core\")"],
        &["NVMe Dock 2T", "North", "95", "219", "=C6*D6", "=IF(E6>=25000,\"Gold\",\"Core\")"],
        &["USB-C Hub 10G", "West", "210", "79", "=C7*D7", "=IF(E7>=25000,\"Gold\",\"Core\")"],
        &["Mesh Router", "East", "64", "279", "=C8*D8", "=IF(E8>=25000,\"Gold\",\"Core\")"],
    ];
    for (i, row) in rows.iter().enumerate() {
        set_seed_row(&mut s, i + 1, row, false);
    }
    set_seed_row(
        &mut s,
        8,
        &["Total", "=COUNT(C2:C8)", "=SUM(C2:C8)", "=AVG(D2:D8)", "=SUM(E2:E8)", "=COUNTIF(F2:F8,\"Gold\")"],
        true,
    );
    set_seed_row(
        &mut s,
        9,
        &["Average", "SKUs", "=AVG(C2:C8)", "=MIN(D2:D8)", "=AVG(E2:E8)", "avg"],
        true,
    );
    set_seed_row(
        &mut s,
        10,
        &["Peak", "best", "=MAX(C2:C8)", "=MAX(D2:D8)", "=MAX(E2:E8)", "max"],
        false,
    );

    for r in 1..=10 {
        s.cells[Sheet::idx(3, r)].fmt = NumberFormat::Currency;
        s.cells[Sheet::idx(4, r)].fmt = NumberFormat::Currency;
    }
    s.cells[Sheet::idx(2, 9)].fmt = NumberFormat::Fixed2; // Average Units: 98.86
    s.cursor_col = 4; // E9 (=SUM(E2:E8))
    s.cursor_row = 8;
    s.recalc();
    s.rebuild_visible_rows();
    s.dirty = false;
    s
}

pub fn build_gradebook_sheet() -> Sheet {
    let mut s = Sheet::new("Gradebook");
    set_seed_row(&mut s, 0, &["Student", "Lab", "Quiz", "Exam", "Score", "Grade"], true);
    let rows: [&[&str]; 7] = [
        &["A. Kim", "94", "88", "91", "=ROUND(B2*0.3+C2*0.2+D2*0.5,1)", "=IF(E2>=90,\"A\",IF(E2>=80,\"B\",\"C\"))"],
        &["B. Chen", "86", "92", "84", "=ROUND(B3*0.3+C3*0.2+D3*0.5,1)", "=IF(E3>=90,\"A\",IF(E3>=80,\"B\",\"C\"))"],
        &["C. Patel", "78", "74", "68", "=ROUND(B4*0.3+C4*0.2+D4*0.5,1)", "=IF(E4>=90,\"A\",IF(E4>=80,\"B\",\"C\"))"],
        &["D. Rivera", "96", "95", "94", "=ROUND(B5*0.3+C5*0.2+D5*0.5,1)", "=IF(E5>=90,\"A\",IF(E5>=80,\"B\",\"C\"))"],
        &["E. Park", "82", "85", "88", "=ROUND(B6*0.3+C6*0.2+D6*0.5,1)", "=IF(E6>=90,\"A\",IF(E6>=80,\"B\",\"C\"))"],
        &["F. Okafor", "90", "84", "79", "=ROUND(B7*0.3+C7*0.2+D7*0.5,1)", "=IF(E7>=90,\"A\",IF(E7>=80,\"B\",\"C\"))"],
        &["G. Novak", "72", "66", "62", "=ROUND(B8*0.3+C8*0.2+D8*0.5,1)", "=IF(E8>=90,\"A\",IF(E8>=80,\"B\",\"C\"))"],
    ];
    for (i, row) in rows.iter().enumerate() {
        set_seed_row(&mut s, i + 1, row, false);
    }
    set_seed_row(
        &mut s,
        8,
        &["Class Avg", "=AVG(B2:B8)", "=AVG(C2:C8)", "=AVG(D2:D8)", "=AVG(E2:E8)", "=COUNTIF(F2:F8,\"A\")"],
        true,
    );
    set_seed_row(
        &mut s,
        9,
        &["Highest", "=MAX(B2:B8)", "=MAX(C2:C8)", "=MAX(D2:D8)", "=MAX(E2:E8)", "top"],
        false,
    );
    set_seed_row(
        &mut s,
        10,
        &["Lowest", "=MIN(B2:B8)", "=MIN(C2:C8)", "=MIN(D2:D8)", "=MIN(E2:E8)", "low"],
        false,
    );

    for r in 1..=10 {
        s.cells[Sheet::idx(4, r)].fmt = NumberFormat::Fixed2;
    }
    for c in 1..=3 {
        s.cells[Sheet::idx(c, 8)].fmt = NumberFormat::Fixed2;
    }
    s.cursor_col = 4; // E9 (=AVG(E2:E8))
    s.cursor_row = 8;
    s.recalc();
    s.rebuild_visible_rows();
    s.dirty = false;
    s
}

/// Starter CSV seeds written to `/home/.appdata/sheetlite/` on first run.
pub fn starter_csv_files() -> Vec<(&'static str, String)> {
    let wb = Workbook::starter();
    vec![
        ("q4_budget.csv", wb.sheets[0].export_delimited(',', false)),
        ("sales_q4.csv", wb.sheets[1].export_delimited(',', false)),
        ("gradebook.csv", wb.sheets[2].export_delimited(',', false)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::csv_io::{detect_delimiter, parse_delimited, serialize_delimited};
    use crate::decimal::Dec;
    use crate::formula::FormulaError;

    #[test]
    fn decimal_arithmetic_and_formatting_exact() {
        let a = Dec::parse("0.1").unwrap();
        let b = Dec::parse("0.2").unwrap();
        let sum = a.checked_add(b).unwrap();
        assert_eq!(sum.format_general(), "0.3");

        let price = Dec::parse("$1,299.50").unwrap();
        let qty = Dec::from_int(3);
        let total = price.checked_mul(qty).unwrap();
        assert_eq!(total.format_currency(), "$3,898.50");

        let pct = Dec::parse("18.5%").unwrap();
        assert_eq!(pct.format_percent(), "18.5%");

        let div = Dec::from_int(10).checked_div(Dec::from_int(3)).unwrap();
        assert_eq!(div.format_fixed2(), "3.33");
        assert!(Dec::from_int(5).checked_div(Dec::ZERO).is_none());
    }

    #[test]
    fn starter_budget_formulas_evaluate_accurately() {
        let wb = Workbook::starter();
        let budget = &wb.sheets[0];

        // Budget total = 14500+6200+3800+9500+7400+12000+4600+5200 = 63200
        assert_eq!(budget.value(2, 9), &CellValue::Number(Dec::from_int(63200)));
        assert_eq!(budget.display_text(2, 9), "$63,200.00");

        // Actual total = 15820+5740+3650+9500+8150+11250+4280+5890 = 64280
        assert_eq!(budget.value(3, 9), &CellValue::Number(Dec::from_int(64280)));
        assert_eq!(budget.display_text(3, 9), "$64,280.00");

        // Variance total = +1080
        assert_eq!(budget.value(4, 9), &CellValue::Number(Dec::from_int(1080)));
        assert_eq!(budget.display_text(5, 9), "Over");

        // Row-level IF checks
        assert_eq!(budget.display_text(5, 1), "Over"); // Cloud Hosting: 15820 > 14500
        assert_eq!(budget.display_text(5, 2), "OK");   // CI Build Farm: 5740 <= 6200

        // COUNT, AVG, MIN, MAX, COUNTIF
        assert_eq!(budget.value(1, 9), &CellValue::Number(Dec::from_int(8)));
        assert_eq!(budget.value(2, 10), &CellValue::Number(Dec::from_int(7900)));
        assert_eq!(budget.value(2, 11), &CellValue::Number(Dec::from_int(3800)));
        assert_eq!(budget.value(2, 12), &CellValue::Number(Dec::from_int(14500)));
        assert_eq!(budget.value(5, 10), &CellValue::Number(Dec::from_int(3))); // 3 Over items
    }

    #[test]
    fn nested_if_and_short_circuit_and_cycle_detection() {
        let mut s = Sheet::new("Test");
        s.set_raw(0, 0, "0", false);
        // Short-circuit IF prevents division by zero!
        s.set_raw(1, 0, "=IF(A1=0, 42, 100/A1)", false);
        assert_eq!(s.value(1, 0), &CellValue::Number(Dec::from_int(42)));

        // Direct div by zero reports #DIV/0!
        s.set_raw(2, 0, "=100/A1", false);
        assert_eq!(s.value(2, 0), &CellValue::Error(FormulaError::DivZero));

        // Nested IF from Gradebook
        let gb = build_gradebook_sheet();
        assert_eq!(gb.display_text(5, 1), "A"); // A. Kim: 94*0.3+88*0.2+91*0.5 = 91.3
        assert_eq!(gb.display_text(5, 2), "B"); // B. Chen: 86*0.3+92*0.2+84*0.5 = 86.2
        assert_eq!(gb.display_text(5, 3), "C"); // C. Patel: 78*0.3+74*0.2+68*0.5 = 72.2

        // Direct & indirect cycles report #CYCLE!
        s.set_raw(0, 2, "=B3+1", false);
        s.set_raw(1, 2, "=A3+1", false);
        assert_eq!(s.value(0, 2), &CellValue::Error(FormulaError::Cycle));
        assert_eq!(s.value(1, 2), &CellValue::Error(FormulaError::Cycle));
    }

    #[test]
    fn sort_preserves_header_summary_and_rewrites_row_formulas() {
        let mut s = build_budget_sheet();
        let moved = s.sort_by_column(3, true); // Sort by Actual ascending
        assert_eq!(moved, 8);
        // Header row untouched
        assert_eq!(s.display_text(0, 0), "Item");
        // Lowest Actual is Design Tools ($3,650.00) -> now row 1 (A2)
        assert_eq!(s.display_text(0, 1), "Design Tools");
        assert_eq!(s.cell(4, 1).raw, "=D2-C2");
        assert_eq!(s.value(4, 1), &CellValue::Number(Dec::from_int(-150)));
        assert_eq!(s.display_text(5, 1), "OK");
        // Highest Actual is Cloud Hosting ($15,820.00) -> now row 8 (A9)
        assert_eq!(s.display_text(0, 8), "Cloud Hosting");
        assert_eq!(s.cell(4, 8).raw, "=D9-C9");
        assert_eq!(s.value(4, 8), &CellValue::Number(Dec::from_int(1320)));
        assert_eq!(s.display_text(5, 8), "Over");
        // Summary Total row untouched and still sums to 64280!
        assert_eq!(s.display_text(0, 9), "Total");
        assert_eq!(s.value(3, 9), &CellValue::Number(Dec::from_int(64280)));
    }

    #[test]
    fn filter_and_undo_and_row_insert() {
        let mut s = build_budget_sheet();
        s.set_filter("Infra");
        // Header + Cloud Hosting + CI Build Farm = 3 visible rows
        assert_eq!(s.visible_rows, vec![0, 1, 2]);
        s.set_filter("");
        assert_eq!(s.visible_rows.len(), ROWS);

        // Edit + Undo restores original value
        s.set_raw(2, 1, "20000", true);
        assert_eq!(s.value(2, 9), &CellValue::Number(Dec::from_int(68700)));
        assert!(s.undo());
        assert_eq!(s.value(2, 9), &CellValue::Number(Dec::from_int(63200)));

        // Insert new data row before Total row
        let inserted = s.insert_data_row();
        assert_eq!(inserted, Some(9));
        assert_eq!(s.display_text(0, 10), "Total");
        assert!(s.undo());
        assert_eq!(s.display_text(0, 9), "Total");
    }

    #[test]
    fn csv_tsv_roundtrip_with_quotes_and_commas() {
        let rows = vec![
            vec![String::from("Name"), String::from("Note"), String::from("Amount")],
            vec![String::from("Alpha, Inc."), String::from("Said \"OK\""), String::from("1250.5")],
        ];
        let csv = serialize_delimited(&rows, ',');
        assert_eq!(detect_delimiter(&csv), ',');
        let parsed = parse_delimited(&csv, ',');
        assert_eq!(parsed, rows);

        let tsv = serialize_delimited(&rows, '\t');
        assert_eq!(detect_delimiter(&tsv), '\t');
        let parsed_tsv = parse_delimited(&tsv, '\t');
        assert_eq!(parsed_tsv, rows);
    }

    #[test]
    fn workbook_slw_persistence_roundtrip() {
        let mut wb = Workbook::starter();
        wb.select_sheet(1);
        wb.active_sheet_mut().set_raw(2, 1, "50", true);
        wb.active_sheet_mut().set_format(2, 1, NumberFormat::Fixed2, true);
        wb.active_sheet_mut().toggle_bold(2, 1, true);

        let text = wb.serialize_slw();
        let restored = Workbook::deserialize_slw(&text).expect("valid slw");
        assert_eq!(restored.active, 1);
        assert_eq!(restored.sheets.len(), 3);
        let sales = &restored.sheets[1];
        assert_eq!(sales.cell(2, 1).raw, "50");
        assert_eq!(sales.cell(2, 1).fmt, NumberFormat::Fixed2);
        assert!(sales.cell(2, 1).bold);
        // 50 * 1299 = 64950
        assert_eq!(sales.value(4, 1), &CellValue::Number(Dec::from_int(64950)));
    }

    #[test]
    fn column_stats_and_extra_functions() {
        let mut s = Sheet::new("Stats");
        s.set_raw(0, 0, "Item", false);
        s.set_raw(1, 0, "Score", false);
        s.set_raw(0, 1, "A", false);
        s.set_raw(1, 1, "10", false);
        s.set_raw(0, 2, "B", false);
        s.set_raw(1, 2, "30", false);
        s.set_raw(0, 3, "C", false);
        s.set_raw(1, 3, "20", false);
        s.set_raw(2, 1, "=MEDIAN(B2:B4)", false);
        s.set_raw(2, 2, "=SUMIF(B2:B4,\">=20\")", false);
        s.set_raw(2, 3, "=PRODUCT(B2:B4)", false);
        s.set_raw(2, 4, "=CONCAT(A2,\"-\",A3)", false);

        assert_eq!(s.value(2, 1), &CellValue::Number(Dec::from_int(20)));
        assert_eq!(s.value(2, 2), &CellValue::Number(Dec::from_int(50)));
        assert_eq!(s.value(2, 3), &CellValue::Number(Dec::from_int(6000)));
        assert_eq!(s.value(2, 4), &CellValue::Text(String::from("A-B")));

        let stats = s.column_stats(1);
        assert_eq!(stats.count, 3);
        assert_eq!(stats.sum, Dec::from_int(60));
        assert_eq!(stats.avg, Dec::from_int(20));
        assert_eq!(stats.min, Dec::from_int(10));
        assert_eq!(stats.max, Dec::from_int(30));
        assert_eq!(stats.bars.len(), 3);
        assert_eq!(stats.bars[0].label, "B");
        assert_eq!(stats.bars[0].permille, 1000);
    }
}
