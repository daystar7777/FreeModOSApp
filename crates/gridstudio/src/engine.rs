//! Multi-sheet spreadsheet workbook engine, formatting, sorting, AutoSum,
//! chart series extraction, cross-sheet recalculation with cycle detection, and Undo/Redo.

use alloc::{
    collections::BTreeMap,
    format,
    string::String,
    vec,
    vec::Vec,
};
use libm::fabs;

use crate::formula::{
    clean_zero, eval_formula, format_excel_text, format_fixed_raw, format_number_general,
    parse_num_loose, CellAddr, CellValue, EvalContext, FormulaError,
};

pub const DEFAULT_COLS: usize = 26;
pub const DEFAULT_ROWS: usize = 100;
pub const MAX_COLS: usize = 52;
pub const MAX_ROWS: usize = 256;
pub const MAX_SHEETS: usize = 8;
pub const MAX_UNDO: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberFormat {
    #[default]
    Auto,
    Fixed,
    Currency,
    Percent,
    Integer,
}

impl NumberFormat {
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Fixed => "0.00",
            Self::Currency => "$ Cur",
            Self::Percent => "% Pct",
            Self::Integer => "#,##0",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Currency,
            Self::Currency => Self::Percent,
            Self::Percent => Self::Fixed,
            Self::Fixed => Self::Integer,
            Self::Integer => Self::Auto,
        }
    }

    pub fn format_value(self, val: &CellValue) -> String {
        match val {
            CellValue::Num(n) => match self {
                Self::Auto => format_number_general(*n),
                Self::Fixed => format_fixed_raw(*n, 2, false),
                Self::Currency => format_excel_text(*n, "$#,##0.00"),
                Self::Percent => format_excel_text(*n, "0.0%"),
                Self::Integer => format_fixed_raw(*n, 0, true),
            },
            _ => val.to_plain_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Auto,
    Left,
    Center,
    Right,
}

impl TextAlign {
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Left,
            Self::Left => Self::Center,
            Self::Center => Self::Right,
            Self::Right => Self::Auto,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Al:A",
            Self::Left => "Al:L",
            Self::Center => "Al:C",
            Self::Right => "Al:R",
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellTint {
    #[default]
    None,
    Header,
    Accent,
    Success,
    Warn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartType {
    #[default]
    Bar,
    Line,
    Pie,
    Off,
}

impl ChartType {
    pub const fn next(self) -> Self {
        match self {
            Self::Bar => Self::Line,
            Self::Line => Self::Pie,
            Self::Pie => Self::Off,
            Self::Off => Self::Bar,
        }
    }

    pub const fn toolbar_label(self) -> &'static str {
        match self {
            Self::Bar => "Chart:Bar",
            Self::Line => "Chart:Line",
            Self::Pie => "Chart:Pie",
            Self::Off => "Chart:Off",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub raw: String,
    pub value: CellValue,
    pub fmt: NumberFormat,
    pub bold: bool,
    pub align: TextAlign,
    pub tint: CellTint,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            raw: String::new(),
            value: CellValue::Empty,
            fmt: NumberFormat::Auto,
            bold: false,
            align: TextAlign::Auto,
            tint: CellTint::None,
        }
    }
}

impl Cell {
    pub fn is_formula(&self) -> bool {
        self.raw.trim_start().starts_with('=')
    }

    pub fn is_trivially_empty(&self) -> bool {
        self.raw.is_empty()
            && self.fmt == NumberFormat::Auto
            && !self.bold
            && self.align == TextAlign::Auto
            && self.tint == CellTint::None
    }

    pub fn display_text(&self) -> String {
        if self.raw.is_empty() && self.value.is_empty() {
            return String::new();
        }
        self.fmt.format_value(&self.value)
    }

    pub fn effective_align(&self) -> TextAlign {
        if self.align != TextAlign::Auto {
            return self.align;
        }
        match self.value {
            CellValue::Num(_) => TextAlign::Right,
            CellValue::Bool(_) | CellValue::Err(_) => TextAlign::Center,
            _ => TextAlign::Left,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Sheet {
    pub name: String,
    pub cols: usize,
    pub rows: usize,
    /// Sparse storage keyed by `(row, col)` for fast row-major iteration & low memory.
    pub cells: BTreeMap<(usize, usize), Cell>,
    pub cursor_col: usize,
    pub cursor_row: usize,
    pub scroll_col: usize,
    pub scroll_row: usize,
    pub sort_col: Option<usize>,
    pub sort_asc: bool,
}

impl Sheet {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            cols: DEFAULT_COLS,
            rows: DEFAULT_ROWS,
            cells: BTreeMap::new(),
            cursor_col: 0,
            cursor_row: 0,
            scroll_col: 0,
            scroll_row: 0,
            sort_col: None,
            sort_asc: true,
        }
    }

    pub fn cell(&self, col: usize, row: usize) -> Option<&Cell> {
        self.cells.get(&(row, col))
    }

    pub fn cell_or_default(&self, col: usize, row: usize) -> Cell {
        self.cells.get(&(row, col)).cloned().unwrap_or_default()
    }

    pub fn raw_at(&self, col: usize, row: usize) -> &str {
        self.cells
            .get(&(row, col))
            .map(|c| c.raw.as_str())
            .unwrap_or("")
    }

    pub fn value_at(&self, col: usize, row: usize) -> CellValue {
        self.cells
            .get(&(row, col))
            .map(|c| c.value.clone())
            .unwrap_or(CellValue::Empty)
    }

    pub fn display_at(&self, col: usize, row: usize) -> String {
        self.cells
            .get(&(row, col))
            .map(|c| c.display_text())
            .unwrap_or_default()
    }

    pub fn set_raw(&mut self, col: usize, row: usize, raw: impl Into<String>) {
        if col >= self.cols && col < MAX_COLS {
            self.cols = col + 1;
        }
        if row >= self.rows && row < MAX_ROWS {
            self.rows = row + 1;
        }
        let s = raw.into();
        let entry = self.cells.entry((row, col)).or_default();
        entry.raw = s;
        if !entry.is_formula() {
            entry.value = parse_literal_value(&entry.raw);
        }
        if entry.is_trivially_empty() {
            self.cells.remove(&(row, col));
        }
    }

    pub fn set_styled(
        &mut self,
        col: usize,
        row: usize,
        raw: impl Into<String>,
        fmt: NumberFormat,
        bold: bool,
        tint: CellTint,
    ) {
        self.set_raw(col, row, raw);
        let entry = self.cells.entry((row, col)).or_default();
        entry.fmt = fmt;
        entry.bold = bold;
        entry.tint = tint;
    }

    pub fn clear_cell(&mut self, col: usize, row: usize) {
        if let Some(c) = self.cells.get_mut(&(row, col)) {
            c.raw.clear();
            c.value = CellValue::Empty;
            if c.is_trivially_empty() {
                self.cells.remove(&(row, col));
            }
        }
    }

    pub fn used_bounds(&self) -> (usize, usize) {
        let mut max_r = 0usize;
        let mut max_c = 0usize;
        let mut any = false;
        for (&(r, c), cell) in &self.cells {
            if !cell.raw.is_empty() || !cell.value.is_empty() {
                any = true;
                max_r = max_r.max(r);
                max_c = max_c.max(c);
            }
        }
        if any {
            (max_r + 1, max_c + 1)
        } else {
            (0, 0)
        }
    }

    pub fn move_cursor(&mut self, dc: i32, dr: i32, vis_cols: usize, vis_rows: usize) {
        let nc = (self.cursor_col as i32 + dc).clamp(0, (self.cols as i32) - 1) as usize;
        let nr = (self.cursor_row as i32 + dr).clamp(0, (self.rows as i32) - 1) as usize;
        self.cursor_col = nc;
        self.cursor_row = nr;
        self.ensure_cursor_visible(vis_cols, vis_rows);
    }

    pub fn ensure_cursor_visible(&mut self, vis_cols: usize, vis_rows: usize) {
        let vc = vis_cols.max(1);
        let vr = vis_rows.max(1);
        if self.cursor_col < self.scroll_col {
            self.scroll_col = self.cursor_col;
        } else if self.cursor_col >= self.scroll_col + vc {
            self.scroll_col = self.cursor_col + 1 - vc;
        }
        if self.cursor_row < self.scroll_row {
            self.scroll_row = self.cursor_row;
        } else if self.cursor_row >= self.scroll_row + vr {
            self.scroll_row = self.cursor_row + 1 - vr;
        }
    }

    pub fn row_matches_filter(&self, row: usize, query_lower: &str) -> bool {
        if query_lower.is_empty() {
            return false;
        }
        for (&(r, _), cell) in self.cells.range((row, 0)..=(row, usize::MAX)) {
            if r != row {
                break;
            }
            if cell.display_text().to_lowercase().contains(query_lower)
                || cell.raw.to_lowercase().contains(query_lower)
            {
                return true;
            }
        }
        false
    }

    /// Compute numeric stats `(sum, avg, min, max, count)` for a given column.
    pub fn column_stats(&self, col: usize) -> ColumnStats {
        let mut sum = 0.0;
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        let mut count = 0usize;
        for (&(_, c), cell) in &self.cells {
            if c == col {
                if let CellValue::Num(n) = cell.value {
                    sum += n;
                    if n < min {
                        min = n;
                    }
                    if n > max {
                        max = n;
                    }
                    count += 1;
                }
            }
        }
        if count == 0 {
            ColumnStats::default()
        } else {
            ColumnStats {
                sum: clean_zero(sum),
                avg: clean_zero(sum / count as f64),
                min: clean_zero(min),
                max: clean_zero(max),
                count,
            }
        }
    }

    /// Extract chartable `(series_title, Vec<(label, value)>)` from the sheet.
    pub fn extract_chart_series(&self) -> (String, Vec<(String, f64)>) {
        let (used_r, used_c) = self.used_bounds();
        if used_r < 2 || used_c < 2 {
            return (String::from("No Data"), Vec::new());
        }
        // Choose label column (usually col 0) and best numeric value column:
        // Prefer cursor column if it has >=2 numeric entries in rows 1..used_r, else find best numeric col.
        let label_col = 0usize;
        let mut value_col = None;

        let count_nums_in = |col: usize| -> usize {
            (1..used_r)
                .filter(|&r| {
                    !is_summary_row(self, r) && matches!(self.value_at(col, r), CellValue::Num(_))
                })
                .count()
        };

        if self.cursor_col > 0 && count_nums_in(self.cursor_col) >= 2 {
            value_col = Some(self.cursor_col);
        } else {
            // Prefer a column titled Total/Actual/Value, else the first numeric column >= 1
            for c in 1..used_c {
                let hdr = self.display_at(c, 0).to_lowercase();
                if (hdr.contains("total") || hdr.contains("actual") || hdr.contains("value"))
                    && count_nums_in(c) >= 2
                {
                    value_col = Some(c);
                    break;
                }
            }
            if value_col.is_none() {
                for c in 1..used_c {
                    if count_nums_in(c) >= 2 {
                        value_col = Some(c);
                        break;
                    }
                }
            }
        }

        let Some(vc) = value_col else {
            return (self.name.clone(), Vec::new());
        };
        let col_title = self.display_at(vc, 0);
        let title = if col_title.is_empty() {
            format!("{} (Col {})", self.name, crate::formula::col_to_letters(vc))
        } else {
            format!("{} — {}", self.name, col_title)
        };

        let mut points = Vec::new();
        for r in 1..used_r {
            if is_summary_row(self, r) {
                continue;
            }
            if let CellValue::Num(v) = self.value_at(vc, r) {
                if v.is_finite() {
                    let mut lbl = self.display_at(label_col, r);
                    if lbl.is_empty() {
                        lbl = format!("R{}", r + 1);
                    }
                    points.push((lbl, v));
                    if points.len() >= 10 {
                        break;
                    }
                }
            }
        }
        (title, points)
    }
}

fn is_summary_row(sheet: &Sheet, row: usize) -> bool {
    let lbl = sheet.display_at(0, row).to_lowercase();
    if lbl.starts_with("total") || lbl.starts_with("grand") || lbl.starts_with("pass count") {
        return true;
    }
    false
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ColumnStats {
    pub sum: f64,
    pub avg: f64,
    pub min: f64,
    pub max: f64,
    pub count: usize,
}

/// Parse non-formula user input into a typed `CellValue`.
pub fn parse_literal_value(raw: &str) -> CellValue {
    let t = raw.trim();
    if t.is_empty() {
        return CellValue::Empty;
    }
    if t.eq_ignore_ascii_case("TRUE") {
        return CellValue::Bool(true);
    }
    if t.eq_ignore_ascii_case("FALSE") {
        return CellValue::Bool(false);
    }
    if let Some(err) = FormulaError::parse(t) {
        return CellValue::Err(err);
    }
    // Only parse plain numbers (optional sign, decimal, scientific, currency $, percent %)
    // Avoid misparsing strings like "Q1" or dates "2026-01"
    if looks_numeric(t) {
        if let Some(n) = parse_num_loose(t) {
            return CellValue::Num(n);
        }
    }
    CellValue::Text(String::from(raw))
}

fn looks_numeric(t: &str) -> bool {
    let mut s = t;
    if let Some(rest) = s.strip_prefix('-').or_else(|| s.strip_prefix('+')) {
        s = rest.trim();
    }
    if let Some(rest) = s.strip_prefix('$') {
        s = rest.trim();
    }
    if let Some(rest) = s.strip_suffix('%') {
        s = rest.trim();
    }
    if s.is_empty() {
        return false;
    }
    let mut digits = 0usize;
    for b in s.bytes() {
        if b.is_ascii_digit() {
            digits += 1;
        } else if !matches!(b, b'.' | b',' | b'e' | b'E' | b'+' | b'-') {
            return false;
        }
    }
    digits > 0
}

#[derive(Debug, Clone)]
struct WorkbookSnapshot {
    sheets: Vec<Sheet>,
    active_sheet: usize,
}

#[derive(Debug, Clone)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
    pub active_sheet: usize,
    pub dirty: bool,
    undo_stack: Vec<WorkbookSnapshot>,
    redo_stack: Vec<WorkbookSnapshot>,
}

impl Workbook {
    pub fn empty() -> Self {
        Self {
            sheets: vec![Sheet::new("Sheet1")],
            active_sheet: 0,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// Vibrant 3-sheet starter workbook: "Q1 Budget", "KPI Tracker", "Loan Calc".
    pub fn starter() -> Self {
        let mut wb = Self {
            sheets: Vec::with_capacity(3),
            active_sheet: 0,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };

        // ---- Sheet 1: Q1 Budget ----
        let mut s1 = Sheet::new("Q1 Budget");
        let headers1 = [
            "Category", "Jan", "Feb", "Mar", "Q1 Total", "Avg/Mo", "% Share", "Status",
        ];
        for (c, h) in headers1.iter().enumerate() {
            s1.set_styled(c, 0, *h, NumberFormat::Auto, true, CellTint::Header);
        }
        let rows1 = [
            ("Cloud SaaS", "18500", "21200", "24800", 50000),
            ("Enterprise", "14000", "15500", "17900", 50000),
            ("Consulting", "8200", "9400", "11600", 30000),
            ("Licensing", "5800", "6100", "7200", 20000),
        ];
        for (i, &(cat, jan, feb, mar, thresh)) in rows1.iter().enumerate() {
            let r = i + 1;
            let r1 = r + 1; // 1-based Excel row
            s1.set_styled(0, r, cat, NumberFormat::Auto, false, CellTint::None);
            s1.set_styled(1, r, jan, NumberFormat::Currency, false, CellTint::None);
            s1.set_styled(2, r, feb, NumberFormat::Currency, false, CellTint::None);
            s1.set_styled(3, r, mar, NumberFormat::Currency, false, CellTint::None);
            s1.set_styled(
                4,
                r,
                format!("=SUM(B{r1}:D{r1})"),
                NumberFormat::Currency,
                true,
                CellTint::Accent,
            );
            s1.set_styled(
                5,
                r,
                format!("=AVERAGE(B{r1}:D{r1})"),
                NumberFormat::Currency,
                false,
                CellTint::None,
            );
            s1.set_styled(
                6,
                r,
                format!("=E{r1}/$E$6"),
                NumberFormat::Percent,
                false,
                CellTint::None,
            );
            s1.set_styled(
                7,
                r,
                format!("=IF(E{r1}>={thresh},\"Exceed\",\"Track\")"),
                NumberFormat::Auto,
                false,
                CellTint::None,
            );
        }
        // Row 6 (index 5): Totals
        s1.set_styled(0, 5, "Total Rev", NumberFormat::Auto, true, CellTint::Header);
        s1.set_styled(1, 5, "=SUM(B2:B5)", NumberFormat::Currency, true, CellTint::Header);
        s1.set_styled(2, 5, "=SUM(C2:C5)", NumberFormat::Currency, true, CellTint::Header);
        s1.set_styled(3, 5, "=SUM(D2:D5)", NumberFormat::Currency, true, CellTint::Header);
        s1.set_styled(4, 5, "=SUM(E2:E5)", NumberFormat::Currency, true, CellTint::Header);
        s1.set_styled(5, 5, "=AVERAGE(B6:D6)", NumberFormat::Currency, true, CellTint::Header);
        s1.set_styled(6, 5, "=SUM(G2:G5)", NumberFormat::Percent, true, CellTint::Header);
        s1.set_styled(
            7,
            5,
            "=IF(E6>=150000,\"Goal Met\",\"Below\")",
            NumberFormat::Auto,
            true,
            CellTint::Success,
        );
        // Analytics block (rows 8..11 -> index 7..10)
        s1.set_styled(0, 7, "Summary Metric", NumberFormat::Auto, true, CellTint::Header);
        s1.set_styled(1, 7, "Value", NumberFormat::Auto, true, CellTint::Header);
        s1.set_styled(2, 7, "Leader / Note", NumberFormat::Auto, true, CellTint::Header);

        s1.set_raw(0, 8, "Top Line");
        s1.set_styled(1, 8, "=MAX(E2:E5)", NumberFormat::Currency, true, CellTint::None);
        s1.set_raw(2, 8, "=INDEX(A2:A5,MATCH(B9,E2:E5,0))");

        s1.set_raw(0, 9, "Smallest Line");
        s1.set_styled(1, 9, "=MIN(E2:E5)", NumberFormat::Currency, false, CellTint::None);
        s1.set_raw(2, 9, "=INDEX(A2:A5,MATCH(B10,E2:E5,0))");

        s1.set_raw(0, 10, "Lines >= 40k");
        s1.set_styled(
            1,
            10,
            "=COUNTIF(E2:E5,\">=40000\")",
            NumberFormat::Integer,
            false,
            CellTint::None,
        );
        s1.set_raw(2, 10, "=IF(B11>=2,\"Strong\",\"Watch\")");
        s1.cursor_col = 4;
        s1.cursor_row = 5;

        // ---- Sheet 2: KPI Tracker ----
        let mut s2 = Sheet::new("KPI Tracker");
        let headers2 = ["KPI Metric", "Actual", "Target", "Attain %", "Status", "Formula"];
        for (c, h) in headers2.iter().enumerate() {
            s2.set_styled(c, 0, *h, NumberFormat::Auto, true, CellTint::Header);
        }
        let kpis = [
            ("Q1 Total Revenue", "='Q1 Budget'!E6", "150000", NumberFormat::Currency, "Cross-sheet"),
            (
                "Cloud SaaS Rev",
                "=VLOOKUP(\"Cloud SaaS\",'Q1 Budget'!A2:E5,5,FALSE)",
                "60000",
                NumberFormat::Currency,
                "VLOOKUP",
            ),
            (
                "High-Rev (>40k)",
                "=SUMIF('Q1 Budget'!E2:E5,\">40000\")",
                "100000",
                NumberFormat::Currency,
                "SUMIF",
            ),
            (
                "Exceed Lines",
                "=COUNTIF('Q1 Budget'!H2:H5,\"Exceed\")",
                "1",
                NumberFormat::Integer,
                "COUNTIF",
            ),
            (
                "Avg Category Rev",
                "=AVERAGE('Q1 Budget'!E2:E5)",
                "38000",
                NumberFormat::Currency,
                "AVERAGE",
            ),
        ];
        for (i, &(label, actual, target, fmt, note)) in kpis.iter().enumerate() {
            let r = i + 1;
            let r1 = r + 1;
            s2.set_raw(0, r, label);
            s2.set_styled(1, r, actual, fmt, true, CellTint::Accent);
            s2.set_styled(2, r, target, fmt, false, CellTint::None);
            s2.set_styled(3, r, format!("=B{r1}/C{r1}"), NumberFormat::Percent, false, CellTint::None);
            s2.set_styled(
                4,
                r,
                format!("=IF(B{r1}>=C{r1},\"Pass\",\"Miss\")"),
                NumberFormat::Auto,
                true,
                CellTint::None,
            );
            s2.set_raw(5, r, note);
        }
        s2.set_styled(0, 6, "Pass Count", NumberFormat::Auto, true, CellTint::Header);
        s2.set_styled(1, 6, "=COUNTIF(E2:E6,\"Pass\")", NumberFormat::Integer, true, CellTint::Header);
        s2.set_styled(2, 6, "5", NumberFormat::Integer, true, CellTint::Header);
        s2.set_styled(3, 6, "=B7/C7", NumberFormat::Percent, true, CellTint::Header);
        s2.set_styled(
            4,
            6,
            "=IF(B7=5,\"All Green\",\"Review\")",
            NumberFormat::Auto,
            true,
            CellTint::Success,
        );
        s2.set_raw(5, 6, "Summary");
        s2.cursor_col = 1;
        s2.cursor_row = 1;

        // ---- Sheet 3: Loan Calc ----
        let mut s3 = Sheet::new("Loan Calc");
        s3.set_styled(0, 0, "Financial Model", NumberFormat::Auto, true, CellTint::Header);
        s3.set_styled(1, 0, "Value", NumberFormat::Auto, true, CellTint::Header);
        s3.set_styled(2, 0, "Notes", NumberFormat::Auto, true, CellTint::Header);

        s3.set_raw(0, 1, "Principal");
        s3.set_styled(1, 1, "250000", NumberFormat::Currency, false, CellTint::None);
        s3.set_raw(2, 1, "Studio Loan Principal");

        s3.set_raw(0, 2, "Annual APR");
        s3.set_styled(1, 2, "0.06", NumberFormat::Percent, false, CellTint::None);
        s3.set_raw(2, 2, "6.0% Fixed Rate");

        s3.set_raw(0, 3, "Term (Months)");
        s3.set_styled(1, 3, "360", NumberFormat::Integer, false, CellTint::None);
        s3.set_raw(2, 3, "30-Year Amortization");

        s3.set_styled(0, 4, "Monthly Payment", NumberFormat::Auto, true, CellTint::Accent);
        s3.set_styled(1, 4, "=PMT(B3/12,B4,B2)", NumberFormat::Currency, true, CellTint::Accent);
        s3.set_raw(2, 4, "PMT(rate, nper, pv)");

        s3.set_raw(0, 5, "Total Paid");
        s3.set_styled(1, 5, "=-B5*B4", NumberFormat::Currency, false, CellTint::None);
        s3.set_raw(2, 5, "Total over 360 mos");

        s3.set_raw(0, 6, "Total Interest");
        s3.set_styled(1, 6, "=B6-B2", NumberFormat::Currency, false, CellTint::None);
        s3.set_raw(2, 6, "Lifetime interest");

        s3.set_styled(0, 7, "10Y Savings FV", NumberFormat::Auto, true, CellTint::Accent);
        s3.set_styled(
            1,
            7,
            "=FV(B3/12,120,-500,-10000)",
            NumberFormat::Currency,
            true,
            CellTint::Accent,
        );
        s3.set_raw(2, 7, "$500/mo + $10k start");

        s3.set_raw(0, 8, "Project CF Yr1");
        s3.set_styled(1, 8, "45000", NumberFormat::Currency, false, CellTint::None);
        s3.set_raw(2, 8, "Year 1 Inflow");

        s3.set_raw(0, 9, "Project CF Yr2");
        s3.set_styled(1, 9, "55000", NumberFormat::Currency, false, CellTint::None);
        s3.set_raw(2, 9, "Year 2 Inflow");

        s3.set_raw(0, 10, "Project CF Yr3");
        s3.set_styled(1, 10, "68000", NumberFormat::Currency, false, CellTint::None);
        s3.set_raw(2, 10, "Year 3 Inflow");

        s3.set_styled(0, 11, "Project NPV (8%)", NumberFormat::Auto, true, CellTint::Success);
        s3.set_styled(
            1,
            11,
            "=NPV(0.08,B9:B11)-120000",
            NumberFormat::Currency,
            true,
            CellTint::Success,
        );
        s3.set_raw(2, 11, "8% discount, $120k capex");
        s3.cursor_col = 1;
        s3.cursor_row = 4;

        wb.sheets.push(s1);
        wb.sheets.push(s2);
        wb.sheets.push(s3);
        wb.recalc_all();
        wb.dirty = false;
        wb
    }

    pub fn active_sheet(&self) -> &Sheet {
        &self.sheets[self.active_sheet.min(self.sheets.len().saturating_sub(1))]
    }

    pub fn active_sheet_mut(&mut self) -> &mut Sheet {
        let idx = self.active_sheet.min(self.sheets.len().saturating_sub(1));
        &mut self.sheets[idx]
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(WorkbookSnapshot {
            sheets: self.sheets.clone(),
            active_sheet: self.active_sheet,
        });
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(WorkbookSnapshot {
            sheets: self.sheets.clone(),
            active_sheet: self.active_sheet,
        });
        self.sheets = prev.sheets;
        self.active_sheet = prev.active_sheet.min(self.sheets.len().saturating_sub(1));
        self.recalc_all();
        self.dirty = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(WorkbookSnapshot {
            sheets: self.sheets.clone(),
            active_sheet: self.active_sheet,
        });
        self.sheets = next.sheets;
        self.active_sheet = next.active_sheet.min(self.sheets.len().saturating_sub(1));
        self.recalc_all();
        self.dirty = true;
        true
    }

    pub fn set_cell_raw(&mut self, col: usize, row: usize, raw: impl Into<String>) {
        self.push_undo();
        self.active_sheet_mut().set_raw(col, row, raw);
        self.recalc_all();
        self.dirty = true;
    }

    pub fn clear_active_cell(&mut self) {
        let (c, r) = {
            let s = self.active_sheet();
            (s.cursor_col, s.cursor_row)
        };
        if self.active_sheet().raw_at(c, r).is_empty() {
            return;
        }
        self.push_undo();
        self.active_sheet_mut().clear_cell(c, r);
        self.recalc_all();
        self.dirty = true;
    }

    pub fn toggle_bold_active(&mut self) -> bool {
        self.push_undo();
        let s = self.active_sheet_mut();
        let (c, r) = (s.cursor_col, s.cursor_row);
        let cell = s.cells.entry((r, c)).or_default();
        cell.bold = !cell.bold;
        let now = cell.bold;
        self.dirty = true;
        now
    }

    pub fn set_bold_active(&mut self, bold: bool) -> bool {
        self.push_undo();
        let s = self.active_sheet_mut();
        let (c, r) = (s.cursor_col, s.cursor_row);
        let cell = s.cells.entry((r, c)).or_default();
        cell.bold = bold;
        self.dirty = true;
        bold
    }

    pub fn cycle_format_active(&mut self) -> NumberFormat {
        self.push_undo();
        let s = self.active_sheet_mut();
        let (c, r) = (s.cursor_col, s.cursor_row);
        let cell = s.cells.entry((r, c)).or_default();
        cell.fmt = cell.fmt.next();
        let now = cell.fmt;
        self.dirty = true;
        now
    }

    pub fn set_format_active(&mut self, fmt: NumberFormat) -> NumberFormat {
        self.push_undo();
        let s = self.active_sheet_mut();
        let (c, r) = (s.cursor_col, s.cursor_row);
        let cell = s.cells.entry((r, c)).or_default();
        cell.fmt = fmt;
        self.dirty = true;
        fmt
    }

    pub fn cycle_align_active(&mut self) -> TextAlign {
        self.push_undo();
        let s = self.active_sheet_mut();
        let (c, r) = (s.cursor_col, s.cursor_row);
        let cell = s.cells.entry((r, c)).or_default();
        cell.align = cell.align.next();
        let now = cell.align;
        self.dirty = true;
        now
    }

    pub fn set_align_active(&mut self, align: TextAlign) -> TextAlign {
        self.push_undo();
        let s = self.active_sheet_mut();
        let (c, r) = (s.cursor_col, s.cursor_row);
        let cell = s.cells.entry((r, c)).or_default();
        cell.align = align;
        self.dirty = true;
        align
    }

    /// Insert `=SUM(...)` automatically in active cell using contiguous numbers above or to the left.
    pub fn apply_autosum(&mut self) -> Option<String> {
        let (col, row) = {
            let s = self.active_sheet();
            (s.cursor_col, s.cursor_row)
        };
        let formula = {
            let s = self.active_sheet();
            // Look upward first
            let mut top = row;
            while top > 0 && matches!(s.value_at(col, top - 1), CellValue::Num(_)) {
                top -= 1;
            }
            if top < row {
                let a = CellAddr { col, row: top }.format_a1();
                let b = CellAddr { col, row: row - 1 }.format_a1();
                Some(format!("=SUM({a}:{b})"))
            } else {
                // Else look left
                let mut left = col;
                while left > 0 && matches!(s.value_at(left - 1, row), CellValue::Num(_)) {
                    left -= 1;
                }
                if left < col {
                    let a = CellAddr { col: left, row }.format_a1();
                    let b = CellAddr { col: col - 1, row }.format_a1();
                    Some(format!("=SUM({a}:{b})"))
                } else {
                    None
                }
            }
        }?;
        self.set_cell_raw(col, row, formula.clone());
        Some(formula)
    }

    /// Sort data rows (preserving header row 0 and any bottom summary/total rows) by active column.
    pub fn sort_active_column(&mut self, asc: bool) -> usize {
        let (col, used_r, used_c) = {
            let s = self.active_sheet();
            let (ur, uc) = s.used_bounds();
            (s.cursor_col, ur, uc)
        };
        if used_r < 3 {
            return 0;
        }
        // Determine contiguous sortable block starting at row 1, stopping before blank or Total/Summary row
        let mut end_r = 1usize;
        {
            let s = self.active_sheet();
            while end_r < used_r {
                let empty_row = (0..used_c).all(|c| s.raw_at(c, end_r).is_empty());
                if empty_row || is_summary_row(s, end_r) {
                    break;
                }
                end_r += 1;
            }
        }
        if end_r <= 2 {
            return 0;
        }
        self.push_undo();
        let mut row_bundles: Vec<(usize, CellValue, Vec<(usize, Cell)>)> =
            Vec::with_capacity(end_r - 1);
        {
            let s = self.active_sheet_mut();
            for r in 1..end_r {
                let key = s.value_at(col, r);
                let mut row_cells = Vec::new();
                for c in 0..used_c {
                    if let Some(cell) = s.cells.remove(&(r, c)) {
                        row_cells.push((c, cell));
                    }
                }
                row_bundles.push((r, key, row_cells));
            }
        }
        row_bundles.sort_by(|(_, ka, _), (_, kb, _)| {
            let ord = sort_key_cmp(ka, kb);
            if asc { ord } else { ord.reverse() }
        });
        let moved = row_bundles.len();
        {
            let s = self.active_sheet_mut();
            for (idx, (old_r, _, row_cells)) in row_bundles.into_iter().enumerate() {
                let new_r = 1 + idx;
                for (c, mut cell) in row_cells {
                    if old_r != new_r && cell.is_formula() {
                        cell.raw = shift_same_row_refs(&cell.raw, old_r + 1, new_r + 1);
                    }
                    s.cells.insert((new_r, c), cell);
                }
            }
            s.sort_col = Some(col);
            s.sort_asc = asc;
        }
        self.recalc_all();
        self.dirty = true;
        moved
    }

    pub fn add_sheet(&mut self) -> Option<usize> {
        if self.sheets.len() >= MAX_SHEETS {
            return None;
        }
        self.push_undo();
        let mut idx = self.sheets.len() + 1;
        let name = loop {
            let cand = format!("Sheet{idx}");
            if !self.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(&cand)) {
                break cand;
            }
            idx += 1;
        };
        self.sheets.push(Sheet::new(name));
        self.active_sheet = self.sheets.len() - 1;
        self.dirty = true;
        Some(self.active_sheet)
    }

    pub fn delete_active_sheet(&mut self) -> bool {
        if self.sheets.len() <= 1 {
            return false;
        }
        self.push_undo();
        self.sheets.remove(self.active_sheet);
        if self.active_sheet >= self.sheets.len() {
            self.active_sheet = self.sheets.len() - 1;
        }
        self.recalc_all();
        self.dirty = true;
        true
    }

    pub fn rename_active_sheet(&mut self, new_name: &str) -> bool {
        let trimmed = new_name.trim();
        if trimmed.is_empty() || trimmed.len() > 28 {
            return false;
        }
        if self
            .sheets
            .iter()
            .enumerate()
            .any(|(i, s)| i != self.active_sheet && s.name.eq_ignore_ascii_case(trimmed))
        {
            return false;
        }
        self.push_undo();
        self.active_sheet_mut().name = String::from(trimmed);
        self.recalc_all();
        self.dirty = true;
        true
    }

    pub fn add_row(&mut self) -> usize {
        let (rows, grew) = {
            let s = self.active_sheet_mut();
            if s.rows < MAX_ROWS {
                s.rows += 1;
                (s.rows, true)
            } else {
                (s.rows, false)
            }
        };
        if grew {
            self.dirty = true;
        }
        rows
    }

    pub fn add_col(&mut self) -> usize {
        let (cols, grew) = {
            let s = self.active_sheet_mut();
            if s.cols < MAX_COLS {
                s.cols += 1;
                (s.cols, true)
            } else {
                (s.cols, false)
            }
        };
        if grew {
            self.dirty = true;
        }
        cols
    }

    /// Evaluate every formula across all sheets with memoization and cycle detection (`#CIRC!`).
    pub fn recalc_all(&mut self) {
        // First refresh all non-formula literal values
        for sheet in &mut self.sheets {
            for cell in sheet.cells.values_mut() {
                if !cell.is_formula() {
                    cell.value = parse_literal_value(&cell.raw);
                }
            }
        }
        // Snapshot raw formulas and sheet names for clean read-only borrow during DFS evaluation
        let sheet_names: Vec<String> = self.sheets.iter().map(|s| s.name.clone()).collect();
        let mut raw_grid: Vec<BTreeMap<(usize, usize), String>> = Vec::with_capacity(self.sheets.len());
        let mut literals: Vec<BTreeMap<(usize, usize), CellValue>> = Vec::with_capacity(self.sheets.len());
        let mut formula_coords: Vec<(usize, usize, usize)> = Vec::new();

        for (si, sheet) in self.sheets.iter().enumerate() {
            let mut rmap = BTreeMap::new();
            let mut lmap = BTreeMap::new();
            for (&(r, c), cell) in &sheet.cells {
                if cell.is_formula() {
                    rmap.insert((r, c), cell.raw.clone());
                    formula_coords.push((si, c, r));
                } else {
                    lmap.insert((r, c), cell.value.clone());
                }
            }
            raw_grid.push(rmap);
            literals.push(lmap);
        }

        let mut evaluator = RecalcCtx {
            sheet_names,
            raw_grid,
            literals,
            cache: BTreeMap::new(),
            visiting: Vec::new(),
            cur_sheet: 0,
        };

        for (si, col, row) in formula_coords {
            let val = evaluator.eval_cell(si, col, row);
            if let Some(cell) = self.sheets[si].cells.get_mut(&(row, col)) {
                cell.value = val;
            }
        }
    }
}

struct RecalcCtx {
    sheet_names: Vec<String>,
    raw_grid: Vec<BTreeMap<(usize, usize), String>>,
    literals: Vec<BTreeMap<(usize, usize), CellValue>>,
    cache: BTreeMap<(usize, usize, usize), CellValue>,
    visiting: Vec<(usize, usize, usize)>,
    cur_sheet: usize,
}

impl EvalContext for RecalcCtx {
    fn current_sheet(&self) -> usize {
        self.cur_sheet
    }

    fn resolve_sheet(&self, name: &str) -> Option<usize> {
        self.sheet_names
            .iter()
            .position(|s| s.eq_ignore_ascii_case(name))
    }

    fn eval_cell(&mut self, sheet: usize, col: usize, row: usize) -> CellValue {
        if sheet >= self.raw_grid.len() {
            return CellValue::Err(FormulaError::Ref);
        }
        let key = (sheet, row, col);
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }
        if let Some(raw) = self.raw_grid[sheet].get(&(row, col)).cloned() {
            if self.visiting.contains(&key) {
                return CellValue::Err(FormulaError::Circ);
            }
            if self.visiting.len() >= crate::formula::MAX_DEPTH {
                return CellValue::Err(FormulaError::Circ);
            }
            let prev_sheet = self.cur_sheet;
            self.cur_sheet = sheet;
            self.visiting.push(key);
            let res = eval_formula(&raw, self);
            self.visiting.pop();
            self.cur_sheet = prev_sheet;
            self.cache.insert(key, res.clone());
            res
        } else {
            self.literals[sheet]
                .get(&(row, col))
                .cloned()
                .unwrap_or(CellValue::Empty)
        }
    }
}

fn sort_key_cmp(a: &CellValue, b: &CellValue) -> core::cmp::Ordering {
    use core::cmp::Ordering;
    match (a, b) {
        (CellValue::Empty, CellValue::Empty) => Ordering::Equal,
        (CellValue::Empty, _) => Ordering::Greater,
        (_, CellValue::Empty) => Ordering::Less,
        (CellValue::Num(x), CellValue::Num(y)) => {
            if fabs(*x - *y) < 1e-12 {
                Ordering::Equal
            } else if x < y {
                Ordering::Less
            } else {
                Ordering::Greater
            }
        }
        (CellValue::Num(_), _) => Ordering::Less,
        (_, CellValue::Num(_)) => Ordering::Greater,
        _ => a
            .to_plain_string()
            .to_lowercase()
            .cmp(&b.to_plain_string().to_lowercase()),
    }
}

/// Update relative row references pointing to `old_row` (1-based) to `new_row` (1-based)
/// while leaving string literals, quoted sheet names, and `$row` absolute references intact.
fn shift_same_row_refs(formula: &str, old_row: usize, new_row: usize) -> String {
    let bytes = formula.as_bytes();
    let mut out = String::with_capacity(formula.len() + 8);
    let mut i = 0usize;
    let mut in_str = false;
    let mut in_quote = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            let ch = formula[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            if b == b'"' {
                in_str = false;
            }
            i += ch.len_utf8();
            continue;
        }
        if in_quote {
            let ch = formula[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            if b == b'\'' {
                in_quote = false;
            }
            i += ch.len_utf8();
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b'\'' {
            in_quote = true;
            out.push('\'');
            i += 1;
            continue;
        }
        // Check for cell reference starting with optional '$' + 1..3 letters + digits (no '$' before digits)
        let prev_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if prev_ok && (b == b'$' || b.is_ascii_alphabetic()) {
            let start = i;
            let mut j = i;
            if bytes[j] == b'$' {
                j += 1;
            }
            let col_start = j;
            while j < bytes.len() && bytes[j].is_ascii_alphabetic() && j - col_start < 3 {
                j += 1;
            }
            if j > col_start && j < bytes.len() && bytes[j].is_ascii_digit() {
                let row_start = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                let next_ok = j >= bytes.len()
                    || !(bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'(' | b'_' | b'!'));
                if next_ok {
                    if let Ok(r_val) = formula[row_start..j].parse::<usize>() {
                        if r_val == old_row {
                            out.push_str(&formula[start..row_start]);
                            out.push_str(&format!("{new_row}"));
                            i = j;
                            continue;
                        }
                    }
                }
            }
        }
        let ch = formula[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}
