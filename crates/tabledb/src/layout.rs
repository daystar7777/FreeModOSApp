//! Pure integer layout geometry and hit-testing for TableDB SQL Studio (`840x580`).
//! Compiles on both host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use gui_core::Rect;

pub const WIN_W: u32 = 840;
pub const WIN_H: u32 = 580;
pub const WIN_X: i32 = 92;
pub const WIN_Y: i32 = 48;

pub const VISIBLE_TABLES: usize = 5;
pub const VISIBLE_SIDE_COLS: usize = 6;
pub const PRESET_COUNT: usize = 4;
pub const BROWSE_VISIBLE_ROWS: usize = 12;
pub const SQL_VISIBLE_ROWS: usize = 9;
pub const SCHEMA_VISIBLE_COLS: usize = 6;
pub const VISIBLE_FILES: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    BrowseData,
    ExecuteSql,
    TableSchema,
}

impl ViewMode {
    pub const ALL: [Self; 3] = [Self::BrowseData, Self::ExecuteSql, Self::TableSchema];

    pub fn label(self) -> &'static str {
        match self {
            Self::BrowseData => "Browse Data",
            Self::ExecuteSql => "Execute SQL",
            Self::TableSchema => "Table Schema",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Grid,
    SqlEditor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    TabMode(ViewMode),
    BtnRunSql,
    BtnAddRow,
    BtnExportCsv,
    BtnOpenDb,
    BtnClearSql,
    BtnDeleteRow,
    BtnScrollUp,
    BtnScrollDown,
    BtnFileRescan,
    BtnFileClose,
    TableItem(usize),
    PresetBtn(usize),
    SqlInput,
    GridRow(usize),
    SchemaColRow(usize),
    FileItem(usize),
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub mode_bar: Rect,
    pub tab_browse: Rect,
    pub tab_sql: Rect,
    pub tab_schema: Rect,
    pub workspace_badge: Rect,

    pub toolbar: Rect,
    pub btn_run_sql: Rect,
    pub btn_add_row: Rect,
    pub btn_export_csv: Rect,
    pub btn_open_db: Rect,
    pub btn_clear_sql: Rect,
    pub exec_badge: Rect,

    pub sidebar_tables_card: Rect,
    pub sidebar_tables_hdr: Rect,
    pub table_rows: [Rect; VISIBLE_TABLES],

    pub sidebar_schema_card: Rect,
    pub sidebar_schema_hdr: Rect,
    pub side_col_rows: [Rect; VISIBLE_SIDE_COLS],

    pub sidebar_presets_card: Rect,
    pub sidebar_presets_hdr: Rect,
    pub preset_btns: [Rect; PRESET_COUNT],

    pub main_pane: Rect,

    // Browse Data mode rects
    pub browse_sql_card: Rect,
    pub browse_sql_input: Rect,
    pub browse_grid_card: Rect,
    pub browse_summary: Rect,
    pub btn_delete_row: Rect,
    pub browse_scroll_up: Rect,
    pub browse_scroll_down: Rect,
    pub browse_col_hdr: Rect,
    pub browse_rows: [Rect; BROWSE_VISIBLE_ROWS],

    // Execute SQL mode rects
    pub sql_editor_card: Rect,
    pub sql_editor_box: Rect,
    pub sql_grid_card: Rect,
    pub sql_summary: Rect,
    pub sql_scroll_up: Rect,
    pub sql_scroll_down: Rect,
    pub sql_col_hdr: Rect,
    pub sql_rows: [Rect; SQL_VISIBLE_ROWS],

    // Table Schema mode rects
    pub schema_cols_card: Rect,
    pub schema_summary: Rect,
    pub schema_col_hdr: Rect,
    pub schema_col_rows: [Rect; SCHEMA_VISIBLE_COLS],
    pub schema_ddl_card: Rect,
    pub schema_ddl_box: Rect,
    pub sqlite_info_card: Rect,
    pub sqlite_info_box: Rect,

    // /home File Picker overlay rects (within main_pane)
    pub file_hdr: Rect,
    pub btn_file_rescan: Rect,
    pub btn_file_close: Rect,
    pub file_rows: [Rect; VISIBLE_FILES],

    // Status bar
    pub status_bar: Rect,
    pub status_left: Rect,
    pub status_right: Rect,
}

impl Layout {
    pub fn compute() -> Self {
        let mut table_rows = [Rect::default(); VISIBLE_TABLES];
        for (i, slot) in table_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(12, 128 + (i as i32) * 23, 210, 22);
        }

        let mut side_col_rows = [Rect::default(); VISIBLE_SIDE_COLS];
        for (i, slot) in side_col_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(12, 278 + (i as i32) * 19, 210, 19);
        }

        let mut preset_btns = [Rect::default(); PRESET_COUNT];
        for (i, slot) in preset_btns.iter_mut().enumerate() {
            *slot = Rect::from_xywh(14, 428 + (i as i32) * 29, 206, 24);
        }

        let mut browse_rows = [Rect::default(); BROWSE_VISIBLE_ROWS];
        for (i, slot) in browse_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(236, 212 + (i as i32) * 27, 594, 27);
        }

        let mut sql_rows = [Rect::default(); SQL_VISIBLE_ROWS];
        for (i, slot) in sql_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(236, 287 + (i as i32) * 28, 594, 28);
        }

        let mut schema_col_rows = [Rect::default(); SCHEMA_VISIBLE_COLS];
        for (i, slot) in schema_col_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(236, 157 + (i as i32) * 25, 594, 25);
        }

        let mut file_rows = [Rect::default(); VISIBLE_FILES];
        for (i, slot) in file_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(242, 176 + (i as i32) * 38, 582, 34);
        }

        Self {
            mode_bar: Rect::from_xywh(1, 32, 838, 32),
            tab_browse: Rect::from_xywh(10, 36, 114, 24),
            tab_sql: Rect::from_xywh(130, 36, 114, 24),
            tab_schema: Rect::from_xywh(250, 36, 120, 24),
            workspace_badge: Rect::from_xywh(384, 36, 446, 24),

            toolbar: Rect::from_xywh(1, 64, 838, 34),
            btn_run_sql: Rect::from_xywh(10, 69, 108, 24),
            btn_add_row: Rect::from_xywh(124, 69, 82, 24),
            btn_export_csv: Rect::from_xywh(212, 69, 98, 24),
            btn_open_db: Rect::from_xywh(316, 69, 124, 24),
            btn_clear_sql: Rect::from_xywh(446, 69, 98, 24),
            exec_badge: Rect::from_xywh(554, 69, 276, 24),

            sidebar_tables_card: Rect::from_xywh(8, 104, 218, 144),
            sidebar_tables_hdr: Rect::from_xywh(14, 108, 204, 18),
            table_rows,

            sidebar_schema_card: Rect::from_xywh(8, 254, 218, 144),
            sidebar_schema_hdr: Rect::from_xywh(14, 258, 204, 18),
            side_col_rows,

            sidebar_presets_card: Rect::from_xywh(8, 404, 218, 142),
            sidebar_presets_hdr: Rect::from_xywh(14, 408, 204, 18),
            preset_btns,

            main_pane: Rect::from_xywh(234, 104, 598, 442),

            browse_sql_card: Rect::from_xywh(234, 104, 598, 44),
            browse_sql_input: Rect::from_xywh(282, 111, 542, 30),
            browse_grid_card: Rect::from_xywh(234, 154, 598, 392),
            browse_summary: Rect::from_xywh(242, 159, 430, 20),
            btn_delete_row: Rect::from_xywh(680, 157, 74, 22),
            browse_scroll_up: Rect::from_xywh(760, 157, 30, 22),
            browse_scroll_down: Rect::from_xywh(794, 157, 30, 22),
            browse_col_hdr: Rect::from_xywh(235, 185, 596, 26),
            browse_rows,

            sql_editor_card: Rect::from_xywh(234, 104, 598, 122),
            sql_editor_box: Rect::from_xywh(242, 130, 582, 88),
            sql_grid_card: Rect::from_xywh(234, 232, 598, 314),
            sql_summary: Rect::from_xywh(242, 236, 506, 20),
            sql_scroll_up: Rect::from_xywh(760, 235, 30, 22),
            sql_scroll_down: Rect::from_xywh(794, 235, 30, 22),
            sql_col_hdr: Rect::from_xywh(235, 261, 596, 25),
            sql_rows,

            schema_cols_card: Rect::from_xywh(234, 104, 598, 208),
            schema_summary: Rect::from_xywh(242, 108, 582, 22),
            schema_col_hdr: Rect::from_xywh(235, 132, 596, 24),
            schema_col_rows,
            schema_ddl_card: Rect::from_xywh(234, 318, 296, 228),
            schema_ddl_box: Rect::from_xywh(242, 344, 280, 194),
            sqlite_info_card: Rect::from_xywh(536, 318, 296, 228),
            sqlite_info_box: Rect::from_xywh(544, 344, 280, 194),

            file_hdr: Rect::from_xywh(242, 110, 368, 28),
            btn_file_rescan: Rect::from_xywh(618, 112, 92, 24),
            btn_file_close: Rect::from_xywh(716, 112, 108, 24),
            file_rows,

            status_bar: Rect::from_xywh(1, 552, 838, 27),
            status_left: Rect::from_xywh(10, 555, 530, 21),
            status_right: Rect::from_xywh(548, 555, 282, 21),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        mode: ViewMode,
        file_picker_open: bool,
        table_count: usize,
        visible_grid_count: usize,
        visible_schema_cols: usize,
        visible_files: usize,
        can_delete_row: bool,
    ) -> Option<Hit> {
        // Mode tabs
        if self.tab_browse.contains_point(x, y) {
            return Some(Hit::TabMode(ViewMode::BrowseData));
        }
        if self.tab_sql.contains_point(x, y) {
            return Some(Hit::TabMode(ViewMode::ExecuteSql));
        }
        if self.tab_schema.contains_point(x, y) {
            return Some(Hit::TabMode(ViewMode::TableSchema));
        }

        // Toolbar buttons
        if self.btn_run_sql.contains_point(x, y) {
            return Some(Hit::BtnRunSql);
        }
        if self.btn_add_row.contains_point(x, y) {
            return Some(Hit::BtnAddRow);
        }
        if self.btn_export_csv.contains_point(x, y) {
            return Some(Hit::BtnExportCsv);
        }
        if self.btn_open_db.contains_point(x, y) {
            return Some(Hit::BtnOpenDb);
        }
        if self.btn_clear_sql.contains_point(x, y) {
            return Some(Hit::BtnClearSql);
        }

        // Left sidebar: tables
        for (i, r) in self
            .table_rows
            .iter()
            .take(table_count.min(VISIBLE_TABLES))
            .enumerate()
        {
            if r.contains_point(x, y) {
                return Some(Hit::TableItem(i));
            }
        }

        // Left sidebar: SQL presets
        for (i, r) in self.preset_btns.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::PresetBtn(i));
            }
        }

        // Right main pane
        if file_picker_open {
            if self.btn_file_rescan.contains_point(x, y) {
                return Some(Hit::BtnFileRescan);
            }
            if self.btn_file_close.contains_point(x, y) {
                return Some(Hit::BtnFileClose);
            }
            for (i, r) in self
                .file_rows
                .iter()
                .take(visible_files.min(VISIBLE_FILES))
                .enumerate()
            {
                if r.contains_point(x, y) {
                    return Some(Hit::FileItem(i));
                }
            }
            return None;
        }

        match mode {
            ViewMode::BrowseData => {
                if self.browse_sql_input.contains_point(x, y) {
                    return Some(Hit::SqlInput);
                }
                if can_delete_row && self.btn_delete_row.contains_point(x, y) {
                    return Some(Hit::BtnDeleteRow);
                }
                if self.browse_scroll_up.contains_point(x, y) {
                    return Some(Hit::BtnScrollUp);
                }
                if self.browse_scroll_down.contains_point(x, y) {
                    return Some(Hit::BtnScrollDown);
                }
                for (i, r) in self
                    .browse_rows
                    .iter()
                    .take(visible_grid_count.min(BROWSE_VISIBLE_ROWS))
                    .enumerate()
                {
                    if r.contains_point(x, y) {
                        return Some(Hit::GridRow(i));
                    }
                }
            }
            ViewMode::ExecuteSql => {
                if self.sql_editor_box.contains_point(x, y) {
                    return Some(Hit::SqlInput);
                }
                if self.sql_scroll_up.contains_point(x, y) {
                    return Some(Hit::BtnScrollUp);
                }
                if self.sql_scroll_down.contains_point(x, y) {
                    return Some(Hit::BtnScrollDown);
                }
                for (i, r) in self
                    .sql_rows
                    .iter()
                    .take(visible_grid_count.min(SQL_VISIBLE_ROWS))
                    .enumerate()
                {
                    if r.contains_point(x, y) {
                        return Some(Hit::GridRow(i));
                    }
                }
            }
            ViewMode::TableSchema => {
                for (i, r) in self
                    .schema_col_rows
                    .iter()
                    .take(visible_schema_cols.min(SCHEMA_VISIBLE_COLS))
                    .enumerate()
                {
                    if r.contains_point(x, y) {
                        return Some(Hit::SchemaColRow(i));
                    }
                }
            }
        }

        None
    }
}
