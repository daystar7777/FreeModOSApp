//! DataPlot application document model, chart modes, color palettes,
//! 16-level Undo/Redo history, row editing, and FsBackend I/O actions.

use alloc::{format, string::String, vec::Vec};
use app_semantic::SemanticLogger;
use studio_io::FsBackend;

use crate::data::{
    curated_dataset, parse_csv_or_tsv, parse_json_table, parse_single_row_line, Cell, ColKind,
    DataTable, DATASET_COUNT, DATASET_NAMES,
};
use crate::export::{
    export_csv, export_pdf, export_png, export_project_json, export_svg, import_project_json,
};
use crate::fixed::{round_div_i64, SCALE};
use crate::stats::{ColumnStats, RegressionStats};

pub const MAX_UNDO: usize = 16;
pub const HIST_BIN_OPTIONS: [usize; 4] = [5, 6, 8, 10];
pub const DEFAULT_PROJECT_PATH: &str = "/home/workspace.dataplot.json";
pub const EXPORT_SVG_PATH: &str = "/home/chart.svg";
pub const EXPORT_PNG_PATH: &str = "/home/chart.png";
pub const EXPORT_PDF_PATH: &str = "/home/data_report.pdf";
pub const EXPORT_CSV_PATH: &str = "/home/data_export.csv";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Scatter,
    Histogram,
    BoxPlot,
    Heatmap,
}

impl ChartKind {
    pub const ALL: [Self; 6] = [
        Self::Bar,
        Self::Line,
        Self::Scatter,
        Self::Histogram,
        Self::BoxPlot,
        Self::Heatmap,
    ];

    pub const fn from_index(i: usize) -> Self {
        Self::ALL[i % 6]
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Bar => "Bar Chart",
            Self::Line => "Line Chart",
            Self::Scatter => "Scatter + Regression",
            Self::Histogram => "Histogram",
            Self::BoxPlot => "Box Plot",
            Self::Heatmap => "Heatmap",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Bar => "Bar",
            Self::Line => "Line",
            Self::Scatter => "Scatter",
            Self::Histogram => "Hist",
            Self::BoxPlot => "Box Plot",
            Self::Heatmap => "Heatmap",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Line => "line",
            Self::Scatter => "scatter",
            Self::Histogram => "histogram",
            Self::BoxPlot => "boxplot",
            Self::Heatmap => "heatmap",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim() {
            "bar" => Some(Self::Bar),
            "line" => Some(Self::Line),
            "scatter" => Some(Self::Scatter),
            "histogram" | "hist" => Some(Self::Histogram),
            "boxplot" | "box" => Some(Self::BoxPlot),
            "heatmap" | "heat" => Some(Self::Heatmap),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPalette {
    Ocean,
    Sunset,
    Emerald,
    Mono,
}

impl ColorPalette {
    pub const ALL: [Self; 4] = [Self::Ocean, Self::Sunset, Self::Emerald, Self::Mono];

    pub const fn from_index(i: usize) -> Self {
        Self::ALL[i % 4]
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Ocean => "Ocean",
            Self::Sunset => "Sunset",
            Self::Emerald => "Emerald",
            Self::Mono => "Mono",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Ocean => "Ocn",
            Self::Sunset => "Sun",
            Self::Emerald => "Emr",
            Self::Mono => "Mno",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Ocean => "ocean",
            Self::Sunset => "sunset",
            Self::Emerald => "emerald",
            Self::Mono => "mono",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim() {
            "ocean" => Some(Self::Ocean),
            "sunset" => Some(Self::Sunset),
            "emerald" => Some(Self::Emerald),
            "mono" => Some(Self::Mono),
            _ => None,
        }
    }

    pub const fn series_rgb(self, idx: usize) -> (u8, u8, u8) {
        const OCEAN: [(u8, u8, u8); 5] = [
            (56, 189, 248),  // Sky Cyan
            (129, 140, 248), // Indigo
            (45, 212, 191),  // Teal
            (96, 165, 250),  // Azure
            (167, 139, 250), // Violet
        ];
        const SUNSET: [(u8, u8, u8); 5] = [
            (251, 113, 133), // Coral Rose
            (245, 158, 11),  // Amber
            (251, 146, 60),  // Tangerine
            (232, 121, 249), // Fuchsia
            (250, 204, 21),  // Gold
        ];
        const EMERALD: [(u8, u8, u8); 5] = [
            (52, 211, 153),  // Emerald
            (34, 211, 238),  // Cyan
            (163, 230, 53),  // Lime
            (20, 184, 166),  // Teal
            (110, 231, 183), // Mint
        ];
        const MONO: [(u8, u8, u8); 5] = [
            (226, 232, 240), // Frost
            (148, 163, 184), // Slate
            (203, 213, 225), // Silver
            (100, 116, 139), // Steel
            (241, 245, 249), // Ice
        ];
        let arr = match self {
            Self::Ocean => &OCEAN,
            Self::Sunset => &SUNSET,
            Self::Emerald => &EMERALD,
            Self::Mono => &MONO,
        };
        arr[idx % arr.len()]
    }

    pub const fn trend_rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Ocean => (251, 191, 36),  // Warm Amber
            Self::Sunset => (56, 189, 248), // Crisp Cyan
            Self::Emerald => (251, 113, 133), // Bright Coral
            Self::Mono => (56, 189, 248),   // Sky Blue
        }
    }

    /// Pure-integer 4-stop heatmap gradient for normalized `t_milli` in `0..=1000`.
    pub fn heatmap_rgb(self, t_milli: i32) -> (u8, u8, u8) {
        let stops: [(u8, u8, u8); 4] = match self {
            Self::Ocean => [
                (17, 34, 64),
                (14, 116, 144),
                (56, 189, 248),
                (224, 242, 254),
            ],
            Self::Sunset => [
                (45, 20, 54),
                (159, 18, 57),
                (245, 158, 11),
                (254, 240, 138),
            ],
            Self::Emerald => [
                (15, 41, 38),
                (13, 148, 136),
                (52, 211, 153),
                (217, 249, 157),
            ],
            Self::Mono => [
                (30, 41, 59),
                (71, 85, 105),
                (148, 163, 184),
                (241, 245, 249),
            ],
        };
        let t = t_milli.clamp(0, 1000);
        // Map 0..=1000 across 3 segments of ~333 each
        let seg = ((t * 3) / 1000).min(2) as usize;
        let seg_lo = (seg as i32 * 1000) / 3;
        let seg_hi = ((seg as i32 + 1) * 1000) / 3;
        let span = (seg_hi - seg_lo).max(1);
        let local = (t - seg_lo).clamp(0, span);
        let (r0, g0, b0) = stops[seg];
        let (r1, g1, b1) = stops[seg + 1];
        let lerp = |a: u8, b: u8| -> u8 {
            let v = (a as i32) + (((b as i32) - (a as i32)) * local + span / 2) / span;
            v.clamp(0, 255) as u8
        };
        (lerp(r0, r1), lerp(g0, g1), lerp(b0, b1))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FilePath,
    RowEditor,
}

#[derive(Debug, Clone)]
struct Snapshot {
    table: DataTable,
    x_col: usize,
    y_col: usize,
    y2_col: usize,
    selected_row: usize,
}

pub struct DataPlotDoc {
    pub table: DataTable,
    pub dataset_idx: Option<usize>,
    pub chart_kind: ChartKind,
    pub palette: ColorPalette,
    pub x_col: usize,
    pub y_col: usize,
    pub y2_col: usize,
    pub show_y2: bool,
    pub show_grid: bool,
    pub show_trendline: bool,
    pub show_labels: bool,
    pub hist_bins: usize,
    pub selected_row: usize,
    pub table_scroll: usize,
    pub sort_desc: bool,
    pub file_path: String,
    pub row_editor: String,
    pub focus: FocusField,
    pub status: String,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl DataPlotDoc {
    pub fn new() -> Self {
        let preset = curated_dataset(0);
        let row_editor = preset.table.format_row_csv_line(0);
        Self {
            table: preset.table,
            dataset_idx: Some(0),
            chart_kind: ChartKind::from_index(preset.default_chart_idx),
            palette: ColorPalette::Ocean,
            x_col: preset.x_col,
            y_col: preset.y_col,
            y2_col: preset.y2_col,
            show_y2: preset.show_y2,
            show_grid: true,
            show_trendline: true,
            show_labels: false,
            hist_bins: 6,
            selected_row: 0,
            table_scroll: 0,
            sort_desc: false,
            file_path: String::from(DEFAULT_PROJECT_PATH),
            row_editor,
            focus: FocusField::None,
            status: String::from("Ready — FreeModOS Benchmark & Throughput (10 rows, 5 cols)"),
            sem_log: SemanticLogger::new("dataplot"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    fn make_snapshot(&self) -> Snapshot {
        Snapshot {
            table: self.table.clone(),
            x_col: self.x_col,
            y_col: self.y_col,
            y2_col: self.y2_col,
            selected_row: self.selected_row,
        }
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.make_snapshot());
        self.redo_stack.clear();
    }

    fn apply_snapshot(&mut self, snap: Snapshot) {
        self.table = snap.table;
        self.x_col = snap.x_col;
        self.y_col = snap.y_col;
        self.y2_col = snap.y2_col;
        self.selected_row = snap.selected_row;
        self.sanitize_indices();
        self.sync_row_editor();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let cur = self.make_snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.apply_snapshot(prev);
        self.status = format!("Undo ({} steps left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let cur = self.make_snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.apply_snapshot(next);
        self.status = format!("Redo ({} steps left)", self.redo_stack.len());
        true
    }

    pub fn sanitize_indices(&mut self) {
        let cols = self.table.col_count();
        if cols == 0 {
            self.x_col = 0;
            self.y_col = 0;
            self.y2_col = 0;
        } else {
            if self.x_col >= cols {
                self.x_col = 0;
            }
            let num_cols = self.table.numeric_columns();
            if self.y_col >= cols || self.table.kinds.get(self.y_col) != Some(&ColKind::Numeric) {
                self.y_col = num_cols.first().copied().unwrap_or(0);
            }
            if self.y2_col >= cols || self.table.kinds.get(self.y2_col) != Some(&ColKind::Numeric)
            {
                self.y2_col = num_cols
                    .iter()
                    .copied()
                    .find(|&c| c != self.y_col)
                    .unwrap_or(self.y_col);
            }
        }
        let rows = self.table.row_count();
        if rows == 0 {
            self.selected_row = 0;
            self.table_scroll = 0;
        } else {
            if self.selected_row >= rows {
                self.selected_row = rows - 1;
            }
            let max_scroll = rows.saturating_sub(4);
            if self.table_scroll > max_scroll {
                self.table_scroll = max_scroll;
            }
        }
    }

    pub fn sync_row_editor(&mut self) {
        self.row_editor = self.table.format_row_csv_line(self.selected_row);
    }

    pub fn select_dataset(&mut self, idx: usize) {
        let di = idx % DATASET_COUNT;
        self.push_undo();
        let preset = curated_dataset(di);
        self.table = preset.table;
        self.dataset_idx = Some(di);
        self.x_col = preset.x_col;
        self.y_col = preset.y_col;
        self.y2_col = preset.y2_col;
        self.show_y2 = preset.show_y2;
        self.chart_kind = ChartKind::from_index(preset.default_chart_idx);
        self.selected_row = 0;
        self.table_scroll = 0;
        self.focus = FocusField::None;
        self.sync_row_editor();
        self.status = format!(
            "Loaded preset: {} ({} rows, {} cols)",
            DATASET_NAMES[di],
            self.table.row_count(),
            self.table.col_count()
        );
    }

    pub fn reset_active_preset(&mut self) {
        let di = self.dataset_idx.unwrap_or(0);
        self.select_dataset(di);
    }

    pub fn set_chart_kind(&mut self, kind: ChartKind) {
        self.chart_kind = kind;
        self.status = format!("Chart mode: {}", kind.name());
    }

    pub fn set_palette(&mut self, pal: ColorPalette) {
        self.palette = pal;
        self.status = format!("Color palette: {}", pal.name());
    }

    pub fn toggle_grid(&mut self) {
        self.show_grid = !self.show_grid;
        self.status = format!("Gridlines: {}", if self.show_grid { "ON" } else { "OFF" });
    }

    pub fn toggle_trendline(&mut self) {
        self.show_trendline = !self.show_trendline;
        self.status = format!(
            "OLS Trendline: {}",
            if self.show_trendline { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_labels(&mut self) {
        self.show_labels = !self.show_labels;
        self.status = format!(
            "Value Labels: {}",
            if self.show_labels { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_y2(&mut self) {
        self.show_y2 = !self.show_y2;
        self.status = format!(
            "Secondary Series (Y2): {}",
            if self.show_y2 { "ON" } else { "OFF" }
        );
    }

    pub fn cycle_x_col(&mut self, delta: i32) {
        let cols = self.table.col_count();
        if cols <= 1 {
            return;
        }
        let next = ((self.x_col as i32 + delta).rem_euclid(cols as i32)) as usize;
        self.x_col = next;
        let name = self.table.headers.get(next).map(String::as_str).unwrap_or("X");
        self.status = format!("X column: {name}");
    }

    pub fn cycle_y_col(&mut self, delta: i32) {
        let nums = self.table.numeric_columns();
        if nums.is_empty() {
            return;
        }
        let pos = nums.iter().position(|&c| c == self.y_col).unwrap_or(0);
        let next = nums[((pos as i32 + delta).rem_euclid(nums.len() as i32)) as usize];
        self.y_col = next;
        let name = self.table.headers.get(next).map(String::as_str).unwrap_or("Y");
        self.status = format!("Y column: {name}");
    }

    pub fn cycle_y2_col(&mut self, delta: i32) {
        let nums = self.table.numeric_columns();
        if nums.is_empty() {
            return;
        }
        let pos = nums.iter().position(|&c| c == self.y2_col).unwrap_or(0);
        let next = nums[((pos as i32 + delta).rem_euclid(nums.len() as i32)) as usize];
        self.y2_col = next;
        self.show_y2 = true;
        let name = self.table.headers.get(next).map(String::as_str).unwrap_or("Y2");
        self.status = format!("Y2 column: {name}");
    }

    pub fn set_y_col(&mut self, col: usize) {
        if col >= self.table.col_count() {
            return;
        }
        if self.table.kinds.get(col) == Some(&ColKind::Numeric) {
            self.y_col = col;
            let name = self.table.headers.get(col).map(String::as_str).unwrap_or("Y");
            self.status = format!("Selected Y column: {name}");
        } else {
            self.x_col = col;
            let name = self.table.headers.get(col).map(String::as_str).unwrap_or("X");
            self.status = format!("Selected X column: {name}");
        }
    }

    pub fn swap_xy(&mut self) {
        let cols = self.table.col_count();
        if cols < 2 {
            return;
        }
        if self.table.kinds.get(self.x_col) == Some(&ColKind::Numeric) {
            core::mem::swap(&mut self.x_col, &mut self.y_col);
            self.status = format!(
                "Swapped X={} <-> Y={}",
                self.col_name(self.x_col),
                self.col_name(self.y_col)
            );
        } else if self.y2_col != self.y_col
            && self.table.kinds.get(self.y2_col) == Some(&ColKind::Numeric)
        {
            core::mem::swap(&mut self.y_col, &mut self.y2_col);
            self.status = format!(
                "Swapped Y={} <-> Y2={}",
                self.col_name(self.y_col),
                self.col_name(self.y2_col)
            );
        }
    }

    pub fn cycle_hist_bins(&mut self) {
        let pos = HIST_BIN_OPTIONS
            .iter()
            .position(|&b| b == self.hist_bins)
            .unwrap_or(1);
        self.hist_bins = HIST_BIN_OPTIONS[(pos + 1) % HIST_BIN_OPTIONS.len()];
        self.status = format!("Histogram bins: {}", self.hist_bins);
    }

    pub fn set_hist_bins(&mut self, bins: usize) {
        self.hist_bins = bins.clamp(3, 16);
        self.status = format!("Histogram bins: {}", self.hist_bins);
    }

    pub fn find_col_index(&self, token: &str) -> Option<usize> {
        let t = token.trim();
        if let Ok(idx) = t.parse::<usize>() {
            return (idx < self.table.col_count()).then_some(idx);
        }
        self.table
            .headers
            .iter()
            .position(|h| h.eq_ignore_ascii_case(t))
    }

    pub fn set_x_col(&mut self, col: usize) -> bool {
        if col >= self.table.col_count() {
            return false;
        }
        self.x_col = col;
        let name = self.table.headers.get(col).map(String::as_str).unwrap_or("X");
        self.status = format!("X column: {name}");
        true
    }

    pub fn set_y2_col(&mut self, col: usize) -> bool {
        if col >= self.table.col_count() || self.table.kinds.get(col) != Some(&ColKind::Numeric) {
            return false;
        }
        self.y2_col = col;
        self.show_y2 = true;
        let name = self.table.headers.get(col).map(String::as_str).unwrap_or("Y2");
        self.status = format!("Y2 column: {name}");
        true
    }

    pub fn col_name(&self, col: usize) -> &str {
        self.table
            .headers
            .get(col)
            .map(String::as_str)
            .unwrap_or("-")
    }

    pub fn has_distinct_y2(&self) -> bool {
        self.show_y2
            && self.y2_col != self.y_col
            && self.table.kinds.get(self.y2_col) == Some(&ColKind::Numeric)
    }

    pub fn active_y_stats(&self) -> Option<ColumnStats> {
        let vals = self.table.column_values(self.y_col);
        ColumnStats::compute(&vals)
    }

    pub fn active_regression(&self) -> Option<RegressionStats> {
        let pairs = self.table.paired_xy(self.x_col, self.y_col);
        let xs: Vec<i64> = pairs.iter().map(|p| p.0).collect();
        let ys: Vec<i64> = pairs.iter().map(|p| p.1).collect();
        RegressionStats::compute(&xs, &ys)
    }

    pub fn select_row(&mut self, ri: usize) {
        let n = self.table.row_count();
        if n == 0 {
            return;
        }
        self.selected_row = ri.min(n - 1);
        if self.selected_row < self.table_scroll {
            self.table_scroll = self.selected_row;
        } else if self.selected_row >= self.table_scroll + 4 {
            self.table_scroll = self.selected_row.saturating_sub(3);
        }
        self.sync_row_editor();
        self.status = format!(
            "Selected row #{}: {}",
            self.selected_row + 1,
            self.table.x_label(self.x_col, self.selected_row)
        );
    }

    pub fn scroll_table(&mut self, delta: i32) {
        let max_s = self.table.row_count().saturating_sub(4);
        let next = (self.table_scroll as i32 + delta).clamp(0, max_s as i32) as usize;
        self.table_scroll = next;
    }

    pub fn apply_row_editor(&mut self) -> Result<(), String> {
        if self.table.row_count() == 0 {
            return Err(String::from("No row selected"));
        }
        let cells = parse_single_row_line(&self.row_editor, self.table.col_count())?;
        self.push_undo();
        self.table.rows[self.selected_row] = cells;
        self.table.infer_column_kinds();
        self.sanitize_indices();
        self.sync_row_editor();
        self.status = format!("Updated row #{}", self.selected_row + 1);
        Ok(())
    }

    pub fn add_row(&mut self) {
        let cols = self.table.col_count();
        if cols == 0 || self.table.row_count() >= crate::data::MAX_ROWS {
            return;
        }
        let cur_line = self.table.format_row_csv_line(self.selected_row);
        let new_cells = if !self.row_editor.trim().is_empty() && self.row_editor.trim() != cur_line
        {
            match parse_single_row_line(&self.row_editor, cols) {
                Ok(c) => c,
                Err(_) => self.extrapolate_next_row(),
            }
        } else {
            self.extrapolate_next_row()
        };

        self.push_undo();
        self.table.rows.push(new_cells);
        self.table.infer_column_kinds();
        let new_idx = self.table.row_count() - 1;
        self.selected_row = new_idx;
        self.table_scroll = new_idx.saturating_sub(3);
        self.sanitize_indices();
        self.sync_row_editor();
        self.status = format!("Added row #{} ({} total)", new_idx + 1, self.table.row_count());
    }

    fn extrapolate_next_row(&self) -> Vec<Cell> {
        let cols = self.table.col_count();
        let n = self.table.row_count();
        let mut cells = Vec::with_capacity(cols);
        for c in 0..cols {
            let last = n.checked_sub(1).and_then(|i| self.table.rows[i].get(c));
            let prev = n.checked_sub(2).and_then(|i| self.table.rows[i].get(c));
            let cell = match (prev, last) {
                (Some(Cell::Num(a)), Some(Cell::Num(b))) => {
                    let step = b.saturating_sub(*a);
                    Cell::Num(b.saturating_add(step))
                }
                (_, Some(Cell::Num(b))) => Cell::Num(b.saturating_add(SCALE)),
                (_, Some(Cell::Text(_))) => Cell::Text(format!("R{}", n + 1)),
                _ => Cell::Text(format!("R{}", n + 1)),
            };
            cells.push(cell);
        }
        cells
    }

    pub fn delete_selected_row(&mut self) -> bool {
        if self.table.row_count() <= 2 {
            self.status = String::from("Need at least 2 rows for statistics");
            return false;
        }
        self.push_undo();
        self.table.rows.remove(self.selected_row);
        self.table.infer_column_kinds();
        self.sanitize_indices();
        self.sync_row_editor();
        self.status = format!("Deleted row ({} rows left)", self.table.row_count());
        true
    }

    pub fn nudge_selected_y(&mut self, pct: i64) {
        let Some(row) = self.table.rows.get(self.selected_row) else {
            return;
        };
        let Some(cur) = row.get(self.y_col).and_then(Cell::as_num) else {
            return;
        };
        self.push_undo();
        let delta = round_div_i64(cur.saturating_mul(pct), 100);
        let next = if delta == 0 {
            cur.saturating_add(if pct >= 0 { SCALE } else { -SCALE })
        } else {
            cur.saturating_add(delta)
        };
        self.table.rows[self.selected_row][self.y_col] = Cell::Num(next);
        self.sync_row_editor();
        let sign = if pct >= 0 { "+" } else { "" };
        self.status = format!(
            "Row #{} {} adjusted {}{}%",
            self.selected_row + 1,
            self.col_name(self.y_col),
            sign,
            pct
        );
    }

    pub fn sort_by_y(&mut self) {
        if self.table.row_count() < 2 {
            return;
        }
        self.push_undo();
        self.sort_desc = !self.sort_desc;
        let yc = self.y_col;
        let desc = self.sort_desc;
        self.table.rows.sort_by(|a, b| {
            let va = a.get(yc).and_then(Cell::as_num).unwrap_or(i64::MIN);
            let vb = b.get(yc).and_then(Cell::as_num).unwrap_or(i64::MIN);
            if desc { vb.cmp(&va) } else { va.cmp(&vb) }
        });
        self.selected_row = 0;
        self.table_scroll = 0;
        self.sync_row_editor();
        self.status = format!(
            "Sorted by {} ({})",
            self.col_name(yc),
            if desc { "desc" } else { "asc" }
        );
    }

    // ========================================================================
    // Filesystem Save / Load / Export Operations
    // ========================================================================

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.trim().into()
        };
        if let Some(dir) = studio_io::parent_dir(&path) {
            let _ = fs.ensure_dir_tree(&dir);
        }
        let json = export_project_json(self);
        fs.write_file(&path, json.as_bytes())?;
        self.file_path = path.clone();
        self.status = format!("Saved project ({} B) -> {}", json.len(), path);
        Ok(())
    }

    pub fn load_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.trim().into()
        };
        let bytes = fs.read_file(&path, 512 * 1024)?;
        let text = core::str::from_utf8(&bytes)
            .map_err(|_| String::from("File is not valid UTF-8 text"))?;
        self.load_text_auto(text, &path)
    }

    /// Auto-detect `.dataplot.json`, generic `.json`, `.tsv`, or `.csv` text and load it.
    pub fn load_text_auto(&mut self, text: &str, source_label: &str) -> Result<(), String> {
        let trimmed = text.trim_start_matches('\u{FEFF}').trim();
        if trimmed.is_empty() {
            return Err(String::from("Input file is empty"));
        }
        let title_fallback = source_label
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("Imported Dataset");

        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            if let Ok(proj) = import_project_json(trimmed) {
                self.push_undo();
                self.table = proj.table;
                self.dataset_idx = None;
                self.chart_kind = proj.chart_kind;
                self.palette = proj.palette;
                self.x_col = proj.x_col;
                self.y_col = proj.y_col;
                self.y2_col = proj.y2_col;
                self.show_y2 = proj.show_y2;
                self.show_grid = proj.show_grid;
                self.show_trendline = proj.show_trendline;
                self.show_labels = proj.show_labels;
                self.hist_bins = proj.hist_bins;
                self.selected_row = 0;
                self.table_scroll = 0;
                self.sanitize_indices();
                self.sync_row_editor();
                self.status = format!(
                    "Loaded .dataplot.json ({} rows) <- {}",
                    self.table.row_count(),
                    source_label
                );
                return Ok(());
            }
            let tbl = parse_json_table(trimmed, title_fallback)?;
            self.install_imported_table(tbl, "JSON", source_label);
            return Ok(());
        }

        let tbl = parse_csv_or_tsv(trimmed, title_fallback)?;
        let fmt = if crate::data::detect_delimiter(trimmed) == b'\t' {
            "TSV"
        } else {
            "CSV"
        };
        self.install_imported_table(tbl, fmt, source_label);
        Ok(())
    }

    fn install_imported_table(&mut self, tbl: DataTable, fmt: &str, source_label: &str) {
        self.push_undo();
        self.table = tbl;
        self.dataset_idx = None;
        self.x_col = 0;
        let nums = self.table.numeric_columns();
        self.y_col = nums.first().copied().unwrap_or(0);
        self.y2_col = nums.get(1).copied().unwrap_or(self.y_col);
        self.show_y2 = nums.len() >= 2;
        self.selected_row = 0;
        self.table_scroll = 0;
        self.sanitize_indices();
        self.sync_row_editor();
        self.status = format!(
            "Loaded {} ({} rows, {} cols) <- {}",
            fmt,
            self.table.row_count(),
            self.table.col_count(),
            source_label
        );
    }

    pub fn export_svg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        if let Some(dir) = studio_io::parent_dir(EXPORT_SVG_PATH) {
            let _ = fs.ensure_dir_tree(&dir);
        }
        let svg = export_svg(self, 880, 520);
        fs.write_file(EXPORT_SVG_PATH, svg.as_bytes())?;
        self.status = format!("Exported SVG ({} B) -> {}", svg.len(), EXPORT_SVG_PATH);
        Ok(())
    }

    pub fn export_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        if let Some(dir) = studio_io::parent_dir(EXPORT_PNG_PATH) {
            let _ = fs.ensure_dir_tree(&dir);
        }
        let png = export_png(self, 880, 520);
        fs.write_file(EXPORT_PNG_PATH, &png)?;
        self.status = format!("Exported PNG ({} B) -> {}", png.len(), EXPORT_PNG_PATH);
        Ok(())
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        if let Some(dir) = studio_io::parent_dir(EXPORT_PDF_PATH) {
            let _ = fs.ensure_dir_tree(&dir);
        }
        let pdf = export_pdf(self);
        fs.write_file(EXPORT_PDF_PATH, &pdf)?;
        self.status = format!("Exported PDF ({} B) -> {}", pdf.len(), EXPORT_PDF_PATH);
        Ok(())
    }

    pub fn export_csv_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        if let Some(dir) = studio_io::parent_dir(EXPORT_CSV_PATH) {
            let _ = fs.ensure_dir_tree(&dir);
        }
        let csv = export_csv(&self.table);
        fs.write_file(EXPORT_CSV_PATH, csv.as_bytes())?;
        self.status = format!("Exported CSV ({} B) -> {}", csv.len(), EXPORT_CSV_PATH);
        Ok(())
    }
}
