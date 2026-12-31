//! Pure integer layout geometry and hit-testing for TableDB v1.0.0 (`960x620`, 5 tabs).
//! Compiles on both host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

#![deny(clippy::float_arithmetic)]

use gui_core::Rect;

pub const WIN_W: u32 = 960;
pub const WIN_H: u32 = 620;
pub const WIN_X: i32 = 32;
pub const WIN_Y: i32 = 28;

pub const VISIBLE_TABLES: usize = 5;
pub const VISIBLE_SIDE_COLS: usize = 6;
pub const PRESET_COUNT: usize = 5;
pub const BROWSE_VISIBLE_ROWS: usize = 13;
pub const SQL_VISIBLE_ROWS: usize = 10;
pub const SCHEMA_VISIBLE_COLS: usize = 7;
pub const VISIBLE_FILES: usize = 9;
pub const VISIBLE_SESSIONS: usize = 5;
pub const VISIBLE_LOCKS: usize = 6;
pub const VISIBLE_WIRE_LOGS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    BrowseData,
    ExecuteSql,
    SessionsLocks,
    MysqlServer,
    TableSchema,
}

impl ViewMode {
    pub const ALL: [Self; 5] = [
        Self::BrowseData,
        Self::ExecuteSql,
        Self::SessionsLocks,
        Self::MysqlServer,
        Self::TableSchema,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::BrowseData => "1. Browse",
            Self::ExecuteSql => "2. SQL Console",
            Self::SessionsLocks => "3. Locks & TX",
            Self::MysqlServer => "4. MySQL :3306",
            Self::TableSchema => "5. Schema/DB",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::BrowseData => "browse",
            Self::ExecuteSql => "sql",
            Self::SessionsLocks => "locks",
            Self::MysqlServer => "mysql",
            Self::TableSchema => "schema",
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
    BtnSaveDb,
    BtnExportCsv,
    BtnOpenDb,
    BtnClearSql,
    BtnDeleteRow,
    BtnScrollUp,
    BtnScrollDown,
    BtnFileRescan,
    BtnFileClose,
    // Session / TX / Lock actions
    BtnNewSession,
    BtnBeginTx,
    BtnCommitTx,
    BtnRollbackTx,
    BtnDemoLocks,
    BtnKillSession,
    SessionRow(usize),
    // MySQL :3306 server actions
    BtnToggleMysql,
    BtnMysqlSelfTest,
    // Schema / WAL actions
    BtnCheckpointWal,
    BtnExportSql,
    // Sidebar & Main items
    TableItem(usize),
    PresetBtn(usize),
    SqlInput,
    GridRow(usize),
    SchemaColRow(usize),
    FileItem(usize),
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub app_ctl_rect: Rect,

    pub mode_bar: Rect,
    pub tab_browse: Rect,
    pub tab_sql: Rect,
    pub tab_locks: Rect,
    pub tab_mysql: Rect,
    pub tab_schema: Rect,
    pub workspace_badge: Rect,

    pub toolbar: Rect,
    pub btn_run_sql: Rect,
    pub btn_add_row: Rect,
    pub btn_save_db: Rect,
    pub btn_export_csv: Rect,
    pub btn_open_db: Rect,
    pub btn_clear_sql: Rect,
    pub exec_badge: Rect,

    pub sidebar_tables_card: Rect,
    pub sidebar_tables_hdr: Rect,
    pub sidebar_tables_area: Rect,
    pub table_rows: [Rect; VISIBLE_TABLES],

    pub sidebar_schema_card: Rect,
    pub sidebar_schema_hdr: Rect,
    pub side_col_rows: [Rect; VISIBLE_SIDE_COLS],

    pub sidebar_presets_card: Rect,
    pub sidebar_presets_hdr: Rect,
    pub preset_btns: [Rect; PRESET_COUNT],

    pub main_pane: Rect,

    // Tab 1: Browse Data
    pub browse_sql_card: Rect,
    pub browse_sql_input: Rect,
    pub browse_grid_card: Rect,
    pub browse_summary: Rect,
    pub btn_delete_row: Rect,
    pub browse_scroll_up: Rect,
    pub browse_scroll_down: Rect,
    pub browse_col_hdr: Rect,
    pub browse_rows_area: Rect,
    pub browse_rows: [Rect; BROWSE_VISIBLE_ROWS],

    // Tab 2: Execute SQL Console
    pub sql_editor_card: Rect,
    pub sql_editor_box: Rect,
    pub sql_grid_card: Rect,
    pub sql_summary: Rect,
    pub sql_scroll_up: Rect,
    pub sql_scroll_down: Rect,
    pub sql_col_hdr: Rect,
    pub sql_rows_area: Rect,
    pub sql_rows: [Rect; SQL_VISIBLE_ROWS],

    // Tab 3: Sessions & Locks (MVCC Multi-Connection Cockpit)
    pub locks_ctrl_card: Rect,
    pub btn_new_session: Rect,
    pub btn_begin_tx: Rect,
    pub btn_commit_tx: Rect,
    pub btn_rollback_tx: Rect,
    pub btn_demo_locks: Rect,
    pub btn_kill_session: Rect,
    pub locks_sessions_card: Rect,
    pub sessions_area: Rect,
    pub session_rows: [Rect; VISIBLE_SESSIONS],
    pub locks_matrix_card: Rect,
    pub lock_rows: [Rect; VISIBLE_LOCKS],

    // Tab 4: MySQL :3306 Wire Protocol Server
    pub mysql_hero_card: Rect,
    pub btn_toggle_mysql: Rect,
    pub btn_mysql_selftest: Rect,
    pub mysql_metrics_card: Rect,
    pub mysql_log_card: Rect,
    pub mysql_log_rows: [Rect; VISIBLE_WIRE_LOGS],

    // Tab 5: Schema & SQLite3 / WAL Inspector
    pub schema_cols_card: Rect,
    pub schema_summary: Rect,
    pub schema_col_hdr: Rect,
    pub schema_cols_area: Rect,
    pub schema_col_rows: [Rect; SCHEMA_VISIBLE_COLS],
    pub schema_ddl_card: Rect,
    pub schema_ddl_box: Rect,
    pub sqlite_info_card: Rect,
    pub sqlite_info_box: Rect,
    pub btn_checkpoint_wal: Rect,
    pub btn_export_sql: Rect,

    // /home File Picker overlay (within main_pane)
    pub file_hdr: Rect,
    pub btn_file_rescan: Rect,
    pub btn_file_close: Rect,
    pub file_rows_area: Rect,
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
            *slot = Rect::from_xywh(12, 124 + (i as i32) * 23, 214, 22);
        }

        let mut side_col_rows = [Rect::default(); VISIBLE_SIDE_COLS];
        for (i, slot) in side_col_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(12, 268 + (i as i32) * 18, 214, 17);
        }

        let mut preset_btns = [Rect::default(); PRESET_COUNT];
        for (i, slot) in preset_btns.iter_mut().enumerate() {
            *slot = Rect::from_xywh(14, 418 + (i as i32) * 32, 210, 26);
        }

        let mut browse_rows = [Rect::default(); BROWSE_VISIBLE_ROWS];
        for (i, slot) in browse_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(240, 212 + (i as i32) * 28, 708, 27);
        }

        let mut sql_rows = [Rect::default(); SQL_VISIBLE_ROWS];
        for (i, slot) in sql_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(240, 294 + (i as i32) * 28, 708, 27);
        }

        let mut session_rows = [Rect::default(); VISIBLE_SESSIONS];
        for (i, slot) in session_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(246, 200 + (i as i32) * 27, 696, 25);
        }

        let mut lock_rows = [Rect::default(); VISIBLE_LOCKS];
        for (i, slot) in lock_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(246, 396 + (i as i32) * 28, 696, 26);
        }

        let mut mysql_log_rows = [Rect::default(); VISIBLE_WIRE_LOGS];
        for (i, slot) in mysql_log_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(246, 354 + (i as i32) * 26, 696, 24);
        }

        let mut schema_col_rows = [Rect::default(); SCHEMA_VISIBLE_COLS];
        for (i, slot) in schema_col_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(240, 156 + (i as i32) * 23, 708, 22);
        }

        let mut file_rows = [Rect::default(); VISIBLE_FILES];
        for (i, slot) in file_rows.iter_mut().enumerate() {
            *slot = Rect::from_xywh(246, 174 + (i as i32) * 44, 696, 38);
        }

        Self {
            app_ctl_rect: Rect::from_xywh(0, 0, WIN_W as i32, 32),

            mode_bar: Rect::from_xywh(1, 32, 958, 34),
            tab_browse: Rect::from_xywh(10, 37, 108, 24),
            tab_sql: Rect::from_xywh(124, 37, 134, 24),
            tab_locks: Rect::from_xywh(264, 37, 128, 24),
            tab_mysql: Rect::from_xywh(398, 37, 134, 24),
            tab_schema: Rect::from_xywh(538, 37, 128, 24),
            workspace_badge: Rect::from_xywh(674, 37, 276, 24),

            toolbar: Rect::from_xywh(1, 66, 958, 34),
            btn_run_sql: Rect::from_xywh(10, 71, 96, 24),
            btn_add_row: Rect::from_xywh(112, 71, 82, 24),
            btn_save_db: Rect::from_xywh(200, 71, 92, 24),
            btn_export_csv: Rect::from_xywh(298, 71, 94, 24),
            btn_open_db: Rect::from_xywh(398, 71, 114, 24),
            btn_clear_sql: Rect::from_xywh(518, 71, 84, 24),
            exec_badge: Rect::from_xywh(610, 71, 340, 24),

            sidebar_tables_card: Rect::from_xywh(8, 104, 222, 138),
            sidebar_tables_hdr: Rect::from_xywh(14, 108, 210, 16),
            sidebar_tables_area: Rect::from_xywh(12, 124, 214, (VISIBLE_TABLES as i32) * 23 - 1),
            table_rows,

            sidebar_schema_card: Rect::from_xywh(8, 248, 222, 142),
            sidebar_schema_hdr: Rect::from_xywh(14, 252, 210, 16),
            side_col_rows,

            sidebar_presets_card: Rect::from_xywh(8, 396, 222, 188),
            sidebar_presets_hdr: Rect::from_xywh(14, 400, 210, 16),
            preset_btns,

            main_pane: Rect::from_xywh(238, 104, 712, 480),

            // Tab 1: Browse Data
            browse_sql_card: Rect::from_xywh(238, 104, 712, 44),
            browse_sql_input: Rect::from_xywh(288, 111, 654, 30),
            browse_grid_card: Rect::from_xywh(238, 154, 712, 430),
            browse_summary: Rect::from_xywh(246, 159, 514, 20),
            btn_delete_row: Rect::from_xywh(770, 157, 84, 22),
            browse_scroll_up: Rect::from_xywh(862, 157, 36, 22),
            browse_scroll_down: Rect::from_xywh(904, 157, 36, 22),
            browse_col_hdr: Rect::from_xywh(239, 185, 710, 26),
            browse_rows_area: Rect::from_xywh(240, 212, 708, (BROWSE_VISIBLE_ROWS as i32) * 28 - 1),
            browse_rows,

            // Tab 2: Execute SQL Console
            sql_editor_card: Rect::from_xywh(238, 104, 712, 128),
            sql_editor_box: Rect::from_xywh(246, 132, 696, 92),
            sql_grid_card: Rect::from_xywh(238, 238, 712, 346),
            sql_summary: Rect::from_xywh(246, 242, 606, 20),
            sql_scroll_up: Rect::from_xywh(862, 241, 36, 22),
            sql_scroll_down: Rect::from_xywh(904, 241, 36, 22),
            sql_col_hdr: Rect::from_xywh(239, 267, 710, 26),
            sql_rows_area: Rect::from_xywh(240, 294, 708, (SQL_VISIBLE_ROWS as i32) * 28 - 1),
            sql_rows,

            // Tab 3: Sessions & Locks
            locks_ctrl_card: Rect::from_xywh(238, 104, 712, 48),
            btn_new_session: Rect::from_xywh(246, 115, 110, 26),
            btn_begin_tx: Rect::from_xywh(362, 115, 86, 26),
            btn_commit_tx: Rect::from_xywh(454, 115, 92, 26),
            btn_rollback_tx: Rect::from_xywh(552, 115, 98, 26),
            btn_demo_locks: Rect::from_xywh(656, 115, 174, 26),
            btn_kill_session: Rect::from_xywh(836, 115, 106, 26),
            locks_sessions_card: Rect::from_xywh(238, 158, 712, 188),
            sessions_area: Rect::from_xywh(246, 200, 696, (VISIBLE_SESSIONS as i32) * 27 - 2),
            session_rows,
            locks_matrix_card: Rect::from_xywh(238, 352, 712, 232),
            lock_rows,

            // Tab 4: MySQL :3306 Server
            mysql_hero_card: Rect::from_xywh(238, 104, 712, 118),
            btn_toggle_mysql: Rect::from_xywh(252, 176, 198, 32),
            btn_mysql_selftest: Rect::from_xywh(460, 176, 210, 32),
            mysql_metrics_card: Rect::from_xywh(238, 228, 712, 82),
            mysql_log_card: Rect::from_xywh(238, 316, 712, 268),
            mysql_log_rows,

            // Tab 5: Schema & SQLite3 / WAL
            schema_cols_card: Rect::from_xywh(238, 104, 712, 226),
            schema_summary: Rect::from_xywh(246, 108, 696, 22),
            schema_col_hdr: Rect::from_xywh(239, 132, 710, 23),
            schema_cols_area: Rect::from_xywh(240, 156, 708, (SCHEMA_VISIBLE_COLS as i32) * 23 - 1),
            schema_col_rows,
            schema_ddl_card: Rect::from_xywh(238, 336, 352, 248),
            schema_ddl_box: Rect::from_xywh(246, 360, 336, 216),
            sqlite_info_card: Rect::from_xywh(596, 336, 354, 248),
            sqlite_info_box: Rect::from_xywh(604, 360, 338, 180),
            btn_checkpoint_wal: Rect::from_xywh(604, 548, 164, 28),
            btn_export_sql: Rect::from_xywh(776, 548, 166, 28),

            // /home File Picker overlay
            file_hdr: Rect::from_xywh(246, 110, 444, 28),
            btn_file_rescan: Rect::from_xywh(702, 112, 114, 26),
            btn_file_close: Rect::from_xywh(824, 112, 118, 26),
            file_rows_area: Rect::from_xywh(246, 174, 696, (VISIBLE_FILES as i32) * 44 - 6),
            file_rows,

            status_bar: Rect::from_xywh(1, 590, 958, 29),
            status_left: Rect::from_xywh(10, 594, 620, 21),
            status_right: Rect::from_xywh(638, 594, 312, 21),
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
        visible_sessions: usize,
        can_delete_row: bool,
    ) -> Option<Hit> {
        // 5 Mode Tabs
        if self.tab_browse.contains_point(x, y) {
            return Some(Hit::TabMode(ViewMode::BrowseData));
        }
        if self.tab_sql.contains_point(x, y) {
            return Some(Hit::TabMode(ViewMode::ExecuteSql));
        }
        if self.tab_locks.contains_point(x, y) {
            return Some(Hit::TabMode(ViewMode::SessionsLocks));
        }
        if self.tab_mysql.contains_point(x, y) {
            return Some(Hit::TabMode(ViewMode::MysqlServer));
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
        if self.btn_save_db.contains_point(x, y) {
            return Some(Hit::BtnSaveDb);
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
            ViewMode::SessionsLocks => {
                if self.btn_new_session.contains_point(x, y) {
                    return Some(Hit::BtnNewSession);
                }
                if self.btn_begin_tx.contains_point(x, y) {
                    return Some(Hit::BtnBeginTx);
                }
                if self.btn_commit_tx.contains_point(x, y) {
                    return Some(Hit::BtnCommitTx);
                }
                if self.btn_rollback_tx.contains_point(x, y) {
                    return Some(Hit::BtnRollbackTx);
                }
                if self.btn_demo_locks.contains_point(x, y) {
                    return Some(Hit::BtnDemoLocks);
                }
                if self.btn_kill_session.contains_point(x, y) {
                    return Some(Hit::BtnKillSession);
                }
                for (i, r) in self
                    .session_rows
                    .iter()
                    .take(visible_sessions.min(VISIBLE_SESSIONS))
                    .enumerate()
                {
                    if r.contains_point(x, y) {
                        return Some(Hit::SessionRow(i));
                    }
                }
            }
            ViewMode::MysqlServer => {
                if self.btn_toggle_mysql.contains_point(x, y) {
                    return Some(Hit::BtnToggleMysql);
                }
                if self.btn_mysql_selftest.contains_point(x, y) {
                    return Some(Hit::BtnMysqlSelfTest);
                }
            }
            ViewMode::TableSchema => {
                if self.btn_checkpoint_wal.contains_point(x, y) {
                    return Some(Hit::BtnCheckpointWal);
                }
                if self.btn_export_sql.contains_point(x, y) {
                    return Some(Hit::BtnExportSql);
                }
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
