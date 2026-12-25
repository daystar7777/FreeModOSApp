//! Pure cross-target application state & controller for TableDB SQL Studio.
//! Compiles and unit-tests on host (`cargo test`) and runs on bare-metal FreeModOS.

use crate::{
    layout::{
        FocusTarget, Hit, Layout, ViewMode, BROWSE_VISIBLE_ROWS, PRESET_COUNT, SQL_VISIBLE_ROWS,
    },
    sql::{export_result_csv, Database, QueryResult, Table, Value},
};
use alloc::{format, string::String, vec::Vec};

pub const APPDATA_DIR: &str = "/home/.appdata/tabledb";
pub const EXPORT_CSV_PATH: &str = "/home/.appdata/tabledb/export.csv";
pub const SAMPLE_DB_PATH: &str = "/home/.appdata/tabledb/sample.db";
pub const SQL_MAX_BYTES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Info,
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoveredKind {
    Sqlite3,
    Csv,
    Tsv,
}

impl DiscoveredKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Sqlite3 => "SQLITE3",
            Self::Csv => "CSV",
            Self::Tsv => "TSV",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredFile {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub kind: DiscoveredKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SqlPreset {
    pub label: &'static str,
    pub desc: &'static str,
    pub sql: &'static str,
}

pub const SQL_PRESETS: [SqlPreset; PRESET_COUNT] = [
    SqlPreset {
        label: "Top Apps",
        desc: "rating >= 4.6",
        sql: "SELECT name, category, rating, size_kb, status FROM apps WHERE rating >= 4.6 ORDER BY rating DESC",
    },
    SqlPreset {
        label: "Pending Tasks",
        desc: "open work items",
        sql: "SELECT id, title, owner, priority, status, hours FROM tasks WHERE status != 'done' ORDER BY hours DESC",
    },
    SqlPreset {
        label: "Group Stats",
        desc: "COUNT/AVG/SUM",
        sql: "SELECT category, COUNT(*) AS apps, AVG(rating) AS avg_rating, SUM(size_kb) AS total_kb FROM apps GROUP BY category ORDER BY apps DESC",
    },
    SqlPreset {
        label: "Insert Row",
        desc: "append new task",
        sql: "INSERT INTO tasks (id, title, owner, priority, status, hours) VALUES (8, 'Verify SQLite index', 'dev', 'high', 'pending', 3)",
    },
];

/// Side effects requested by pure state transitions, fulfilled by `fs_os` on FreeModOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEffect {
    ExportCsv,
    ScanHomeFiles,
    OpenDiscoveredFile(usize),
}

pub struct TableDbState {
    pub layout: Layout,
    pub db: Database,
    pub mode: ViewMode,
    pub focus: FocusTarget,
    pub selected_table: usize,
    pub selected_row: usize,
    pub selected_schema_col: usize,
    pub scroll_row: usize,
    pub table_scroll: usize,
    pub sql_query: String,
    pub sql_caret: usize,
    pub result: QueryResult,
    pub showing_custom_result: bool,
    pub exec_status: String,
    pub status_msg: String,
    pub status_tone: StatusTone,
    pub file_picker_open: bool,
    pub discovered_files: Vec<DiscoveredFile>,
    pub pending_effect: Option<AppEffect>,
    pub query_runs: u32,
}

impl TableDbState {
    pub fn new(discovered_files: Vec<DiscoveredFile>) -> Self {
        let mut db = Database::starter();
        let default_sql = String::from("SELECT * FROM apps ORDER BY id ASC");
        let result = db.execute_sql(&default_sql).unwrap_or_else(|_| QueryResult {
            columns: Vec::new(),
            rows: Vec::new(),
            affected_rows: 0,
            affected_table: Some(String::from("apps")),
            message: String::from("0 rows"),
            is_mutation: false,
            elapsed_us: 0,
        });
        let exec_status = result.format_timing();
        let caret = default_sql.len();
        let tables_n = db.tables.len();
        let total_rows = db.total_rows();
        Self {
            layout: Layout::compute(),
            db,
            mode: ViewMode::BrowseData,
            focus: FocusTarget::Grid,
            selected_table: 0,
            selected_row: 0,
            selected_schema_col: 0,
            scroll_row: 0,
            table_scroll: 0,
            sql_query: default_sql,
            sql_caret: caret,
            result,
            showing_custom_result: false,
            exec_status,
            status_msg: format!(
                "Ready · {tables_n} tables ({total_rows} rows) · Ctrl+Enter to run SQL"
            ),
            status_tone: StatusTone::Ok,
            file_picker_open: false,
            discovered_files,
            pending_effect: None,
            query_runs: 1,
        }
    }

    pub fn active_table(&self) -> Option<&Table> {
        self.db.tables.get(self.selected_table)
    }

    pub fn visible_grid_capacity(&self) -> usize {
        match self.mode {
            ViewMode::BrowseData => BROWSE_VISIBLE_ROWS,
            ViewMode::ExecuteSql => SQL_VISIBLE_ROWS,
            ViewMode::TableSchema => 0,
        }
    }

    pub fn visible_grid_row_count(&self) -> usize {
        let cap = self.visible_grid_capacity();
        self.result.rows.len().saturating_sub(self.scroll_row).min(cap)
    }

    pub fn can_delete_selected_row(&self) -> bool {
        !self.file_picker_open
            && self.mode == ViewMode::BrowseData
            && !self.showing_custom_result
            && self
                .active_table()
                .map(|t| self.selected_row < t.rows.len())
                .unwrap_or(false)
    }

    pub fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_msg = msg.into();
    }

    pub fn take_effect(&mut self) -> Option<AppEffect> {
        self.pending_effect.take()
    }

    pub fn set_mode(&mut self, mode: ViewMode) {
        self.file_picker_open = false;
        self.mode = mode;
        if mode == ViewMode::ExecuteSql {
            self.focus = FocusTarget::SqlEditor;
        } else {
            self.focus = FocusTarget::Grid;
        }
        self.clamp_scroll();
        self.set_status(StatusTone::Info, format!("Mode: {}", mode.label()));
    }

    pub fn select_table(&mut self, idx: usize) -> bool {
        if idx >= self.db.tables.len() {
            return false;
        }
        self.file_picker_open = false;
        self.selected_table = idx;
        self.selected_row = 0;
        self.selected_schema_col = 0;
        self.scroll_row = 0;
        self.showing_custom_result = false;
        let tname = self.db.tables[idx].name.clone();
        self.sql_query = format!("SELECT * FROM {tname}");
        self.sql_caret = self.sql_query.len();
        self.refresh_active_table_result(0);
        self.set_status(
            StatusTone::Info,
            format!(
                "Selected table '{}' ({} rows, {} cols)",
                tname,
                self.db.tables[idx].rows.len(),
                self.db.tables[idx].columns.len()
            ),
        );
        true
    }

    pub fn refresh_active_table_result(&mut self, elapsed_us: u64) {
        let Some(t) = self.db.tables.get(self.selected_table) else {
            self.result = QueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                affected_rows: 0,
                affected_table: None,
                message: String::from("0 rows"),
                is_mutation: false,
                elapsed_us,
            };
            self.exec_status = self.result.format_timing();
            return;
        };
        let n = t.rows.len();
        self.result = QueryResult {
            columns: t.columns.iter().map(|c| c.name.clone()).collect(),
            rows: t.rows.clone(),
            affected_rows: n,
            affected_table: Some(t.name.clone()),
            message: format!("{n} rows"),
            is_mutation: false,
            elapsed_us,
        };
        self.exec_status = self.result.format_timing();
        self.clamp_scroll();
    }

    pub fn set_sql_query(&mut self, query: &str) {
        let mut s = String::new();
        for ch in query.chars() {
            if ch == '\r' {
                continue;
            }
            if ch.is_control() && ch != '\n' && ch != '\t' {
                continue;
            }
            if s.len() + ch.len_utf8() > SQL_MAX_BYTES {
                break;
            }
            s.push(ch);
        }
        self.sql_query = s;
        self.sql_caret = self.sql_query.len();
    }

    pub fn clear_sql_query(&mut self) {
        self.sql_query.clear();
        self.sql_caret = 0;
        self.file_picker_open = false;
        if self.mode == ViewMode::TableSchema {
            self.mode = ViewMode::ExecuteSql;
        }
        self.focus = FocusTarget::SqlEditor;
        self.set_status(StatusTone::Info, "Cleared SQL query editor.");
    }

    /// Execute the current `sql_query` against `self.db`, updating result grid and status.
    pub fn run_sql_with_elapsed(&mut self, elapsed_us: u64) -> bool {
        self.file_picker_open = false;
        let query = self.sql_query.clone();
        match self.db.execute_sql(&query) {
            Ok(mut res) => {
                res.elapsed_us = elapsed_us;
                self.query_runs = self.query_runs.saturating_add(1);
                if let Some(ref tname) = res.affected_table {
                    if let Some(tidx) = self.db.find_table(tname) {
                        self.selected_table = tidx;
                    }
                } else if self.selected_table >= self.db.tables.len() && !self.db.tables.is_empty() {
                    self.selected_table = 0;
                }
                self.showing_custom_result = !res.is_mutation
                    && !query.trim().eq_ignore_ascii_case(
                        &self
                            .active_table()
                            .map(|t| format!("SELECT * FROM {}", t.name))
                            .unwrap_or_default(),
                    );
                self.exec_status = res.format_timing();
                let status_line = if res.is_mutation {
                    format!("SQL OK · {}", self.exec_status)
                } else {
                    format!("Query OK · {}", self.exec_status)
                };
                self.result = res;
                self.selected_row = 0;
                self.scroll_row = 0;
                if self.mode == ViewMode::TableSchema {
                    self.mode = ViewMode::ExecuteSql;
                }
                self.set_status(StatusTone::Ok, status_line);
                true
            }
            Err(err) => {
                self.exec_status = String::from("SQL Error");
                self.set_status(StatusTone::Error, format!("SQL error: {err}"));
                false
            }
        }
    }

    /// Run a named quick preset (0..PRESET_COUNT) immediately and show results.
    pub fn apply_preset(&mut self, idx: usize, elapsed_us: u64) -> bool {
        let Some(preset) = SQL_PRESETS.get(idx) else {
            return false;
        };
        self.file_picker_open = false;
        // For "Insert Row" preset, automatically bump the id so repeated clicks stay unique
        let sql = if idx == 3 {
            let next_id = self
                .db
                .find_table("tasks")
                .map(|ti| self.db.tables[ti].next_int_id())
                .unwrap_or(8);
            format!(
                "INSERT INTO tasks (id, title, owner, priority, status, hours) VALUES ({next_id}, 'Task #{next_id} SQLite audit', 'dev', 'high', 'pending', 3)"
            )
        } else {
            String::from(preset.sql)
        };
        self.sql_query = sql;
        self.sql_caret = self.sql_query.len();
        self.mode = ViewMode::ExecuteSql;
        self.focus = FocusTarget::SqlEditor;
        self.run_sql_with_elapsed(elapsed_us)
    }

    /// Quickly append a realistic new row to the currently selected table.
    pub fn add_sample_row(&mut self) -> bool {
        self.file_picker_open = false;
        let Some(table) = self.db.tables.get_mut(self.selected_table) else {
            self.set_status(StatusTone::Warn, "No active table to insert into.");
            return false;
        };
        let next_id = table.next_int_id();
        let mut row = Vec::with_capacity(table.columns.len());
        for col in &table.columns {
            let low = col.name.to_ascii_lowercase();
            let val = if col.primary_key || low == "id" {
                Value::Int(next_id)
            } else if low == "name" {
                Value::Text(format!("App_{next_id}"))
            } else if low == "title" {
                Value::Text(format!("Review task #{next_id}"))
            } else if low == "category" {
                Value::Text(String::from("utilities"))
            } else if low == "version" {
                Value::Text(String::from("0.1.0"))
            } else if low == "owner" {
                Value::Text(String::from("dev"))
            } else if low == "priority" {
                Value::Text(String::from("medium"))
            } else if low == "status" {
                Value::Text(String::from("pending"))
            } else if low == "service" {
                Value::Text(format!("svc_{next_id}"))
            } else if low == "healthy" {
                Value::Text(String::from("ok"))
            } else if col.short_type() == "INT" {
                Value::Int(next_id * 10)
            } else if col.short_type() == "REAL" {
                Value::dec_tenths(4, 5)
            } else {
                Value::Text(format!("val_{next_id}"))
            };
            row.push(val);
        }
        table.rows.push(row);
        let tname = table.name.clone();
        let new_idx = table.rows.len().saturating_sub(1);
        self.showing_custom_result = false;
        self.sql_query = format!("SELECT * FROM {tname}");
        self.sql_caret = self.sql_query.len();
        self.refresh_active_table_result(0);
        self.selected_row = new_idx;
        self.ensure_selected_row_visible();
        self.exec_status = format!("Inserted row #{next_id} in <1 ms");
        self.set_status(
            StatusTone::Ok,
            format!("Added row #{next_id} to '{tname}' ({} rows total).", self.result.rows.len()),
        );
        true
    }

    /// Delete the currently selected row from the active table (when browsing raw table rows).
    pub fn delete_selected_row(&mut self) -> bool {
        if !self.can_delete_selected_row() {
            return false;
        }
        let Some(table) = self.db.tables.get_mut(self.selected_table) else {
            return false;
        };
        if self.selected_row >= table.rows.len() {
            return false;
        }
        let removed_idx = self.selected_row;
        table.rows.remove(removed_idx);
        let tname = table.name.clone();
        self.refresh_active_table_result(0);
        if !self.result.rows.is_empty() && self.selected_row >= self.result.rows.len() {
            self.selected_row = self.result.rows.len() - 1;
        }
        self.ensure_selected_row_visible();
        self.exec_status = format!("Deleted row {} in <1 ms", removed_idx + 1);
        self.set_status(
            StatusTone::Ok,
            format!(
                "Deleted row {} from '{tname}' ({} rows remaining).",
                removed_idx + 1,
                self.result.rows.len()
            ),
        );
        true
    }

    pub fn build_export_csv_text(&self) -> String {
        if !self.result.columns.is_empty() {
            export_result_csv(&self.result.columns, &self.result.rows)
        } else if let Some(t) = self.active_table() {
            t.export_csv()
        } else {
            String::new()
        }
    }

    pub fn open_file_picker(&mut self) {
        self.file_picker_open = true;
        self.focus = FocusTarget::Grid;
        self.pending_effect = Some(AppEffect::ScanHomeFiles);
        self.set_status(
            StatusTone::Info,
            format!(
                "Scanning /home & {APPDATA_DIR} ({} files found)...",
                self.discovered_files.len()
            ),
        );
    }

    pub fn load_sqlite_file_bytes(&mut self, name: &str, bytes: &[u8]) -> bool {
        match self.db.load_sqlite3_bytes(name, bytes) {
            Ok(loaded) => {
                self.file_picker_open = false;
                if loaded > 0 {
                    // Select the first newly loaded table from the SQLite3 file
                    if let Some(first_name) = self
                        .db
                        .sqlite_meta
                        .as_ref()
                        .and_then(|m| {
                            m.master_entries
                                .iter()
                                .find(|e| e.obj_type.eq_ignore_ascii_case("table"))
                                .map(|e| e.name.clone())
                        })
                    {
                        if let Some(idx) = self.db.find_table(&first_name) {
                            self.selected_table = idx;
                        }
                    }
                }
                self.mode = ViewMode::TableSchema;
                self.selected_row = 0;
                self.scroll_row = 0;
                self.showing_custom_result = false;
                self.refresh_active_table_result(0);
                let meta_summary = self
                    .db
                    .sqlite_meta
                    .as_ref()
                    .map(|m| m.summary_line())
                    .unwrap_or_else(|| String::from(name));
                self.exec_status = format!("SQLite3: {loaded} table(s) loaded");
                self.set_status(StatusTone::Ok, format!("Loaded {meta_summary}"));
                true
            }
            Err(e) => {
                self.set_status(StatusTone::Error, e);
                false
            }
        }
    }

    pub fn load_delimited_file_text(&mut self, name: &str, text: &str) -> bool {
        match self.db.import_delimited(name, text) {
            Ok(rows) => {
                self.file_picker_open = false;
                let tname = crate::sql::sanitize_ident(name);
                if let Some(idx) = self.db.find_table(&tname) {
                    self.selected_table = idx;
                }
                self.mode = ViewMode::BrowseData;
                self.selected_row = 0;
                self.scroll_row = 0;
                self.showing_custom_result = false;
                self.sql_query = format!("SELECT * FROM {tname}");
                self.sql_caret = self.sql_query.len();
                self.refresh_active_table_result(0);
                self.exec_status = format!("Imported {rows} rows in <1 ms");
                self.set_status(
                    StatusTone::Ok,
                    format!("Imported '{name}' into table '{tname}' ({rows} rows)."),
                );
                true
            }
            Err(e) => {
                self.set_status(StatusTone::Error, format!("Import failed: {e}"));
                false
            }
        }
    }

    pub fn scroll_grid(&mut self, delta: i32) {
        let cap = self.visible_grid_capacity();
        if cap == 0 {
            return;
        }
        let max_scroll = self.result.rows.len().saturating_sub(cap);
        if delta > 0 {
            self.scroll_row = self.scroll_row.saturating_add(delta as usize).min(max_scroll);
        } else if delta < 0 {
            self.scroll_row = self.scroll_row.saturating_sub((-delta) as usize);
        }
    }

    pub fn move_selected_row(&mut self, delta: i32) {
        if self.result.rows.is_empty() {
            return;
        }
        let last = self.result.rows.len() - 1;
        if delta > 0 {
            self.selected_row = self.selected_row.saturating_add(delta as usize).min(last);
        } else if delta < 0 {
            self.selected_row = self.selected_row.saturating_sub((-delta) as usize);
        }
        self.ensure_selected_row_visible();
    }

    pub fn ensure_selected_row_visible(&mut self) {
        let cap = self.visible_grid_capacity();
        if cap == 0 {
            return;
        }
        if self.selected_row < self.scroll_row {
            self.scroll_row = self.selected_row;
        } else if self.selected_row >= self.scroll_row + cap {
            self.scroll_row = self.selected_row + 1 - cap;
        }
        self.clamp_scroll();
    }

    pub fn clamp_scroll(&mut self) {
        let cap = self.visible_grid_capacity();
        if cap == 0 {
            self.scroll_row = 0;
            return;
        }
        let max_scroll = self.result.rows.len().saturating_sub(cap);
        if self.scroll_row > max_scroll {
            self.scroll_row = max_scroll;
        }
        if !self.result.rows.is_empty() && self.selected_row >= self.result.rows.len() {
            self.selected_row = self.result.rows.len() - 1;
        }
    }

    pub fn handle_hit(&mut self, hit: Hit, elapsed_us: u64) -> bool {
        match hit {
            Hit::TabMode(m) => {
                self.set_mode(m);
                true
            }
            Hit::BtnRunSql => self.run_sql_with_elapsed(elapsed_us),
            Hit::BtnAddRow => self.add_sample_row(),
            Hit::BtnExportCsv => {
                self.pending_effect = Some(AppEffect::ExportCsv);
                self.set_status(StatusTone::Info, format!("Exporting CSV to {EXPORT_CSV_PATH}..."));
                true
            }
            Hit::BtnOpenDb => {
                if self.file_picker_open {
                    self.file_picker_open = false;
                    self.set_status(StatusTone::Info, "Closed /home file browser.");
                } else {
                    self.open_file_picker();
                }
                true
            }
            Hit::BtnClearSql => {
                self.clear_sql_query();
                true
            }
            Hit::BtnDeleteRow => self.delete_selected_row(),
            Hit::BtnScrollUp => {
                self.scroll_grid(-3);
                true
            }
            Hit::BtnScrollDown => {
                self.scroll_grid(3);
                true
            }
            Hit::BtnFileRescan => {
                self.pending_effect = Some(AppEffect::ScanHomeFiles);
                self.set_status(StatusTone::Info, "Rescanning /home for .db/.sqlite/.csv files...");
                true
            }
            Hit::BtnFileClose => {
                self.file_picker_open = false;
                self.set_status(StatusTone::Info, "Returned to workspace view.");
                true
            }
            Hit::TableItem(vis_idx) => {
                let abs = self.table_scroll + vis_idx;
                self.select_table(abs)
            }
            Hit::PresetBtn(idx) => self.apply_preset(idx, elapsed_us),
            Hit::SqlInput => {
                self.focus = FocusTarget::SqlEditor;
                self.sql_caret = self.sql_query.len();
                self.set_status(StatusTone::Info, "SQL Editor focused (Ctrl+Enter to execute).");
                true
            }
            Hit::GridRow(vis_idx) => {
                let abs = self.scroll_row + vis_idx;
                if abs < self.result.rows.len() {
                    self.selected_row = abs;
                    self.focus = FocusTarget::Grid;
                    self.set_status(
                        StatusTone::Info,
                        format!("Selected row {} of {}.", abs + 1, self.result.rows.len()),
                    );
                    true
                } else {
                    false
                }
            }
            Hit::SchemaColRow(idx) => {
                let col_info = self.active_table().and_then(|t| {
                    t.columns
                        .get(idx)
                        .map(|c| (c.name.clone(), c.col_type.clone()))
                });
                if let Some((cname, ctype)) = col_info {
                    self.selected_schema_col = idx;
                    self.set_status(StatusTone::Info, format!("Column {cname} ({ctype})."));
                    return true;
                }
                false
            }
            Hit::FileItem(idx) => {
                if idx < self.discovered_files.len() {
                    self.pending_effect = Some(AppEffect::OpenDiscoveredFile(idx));
                    let fname = self.discovered_files[idx].name.clone();
                    self.set_status(StatusTone::Info, format!("Opening {fname}..."));
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn format_row_summary(&self, row_idx: usize) -> String {
        let Some(row) = self.result.rows.get(row_idx) else {
            return String::new();
        };
        let mut out = String::new();
        for (i, v) in row.iter().take(5).enumerate() {
            if i > 0 {
                out.push_str(" | ");
            }
            out.push_str(&v.display());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlite_fmt;

    #[test]
    fn starter_database_has_three_tables_and_realistic_rows() {
        let db = Database::starter();
        assert_eq!(db.tables.len(), 3);
        assert_eq!(db.tables[0].name, "apps");
        assert_eq!(db.tables[1].name, "tasks");
        assert_eq!(db.tables[2].name, "metrics");
        assert!(db.tables[0].rows.len() >= 6);
        assert!(db.tables[1].rows.len() >= 6);
        assert!(db.tables[2].rows.len() >= 5);
    }

    #[test]
    fn sql_select_where_order_limit_works() {
        let mut db = Database::starter();
        let res = db
            .execute_sql(
                "SELECT name, rating FROM apps WHERE rating >= 4.7 ORDER BY rating DESC, name ASC LIMIT 3",
            )
            .expect("SELECT should succeed");
        assert_eq!(res.columns, vec!["name", "rating"]);
        assert_eq!(res.rows.len(), 3);
        assert_eq!(res.rows[0][0], Value::Text(String::from("TableDB")));
        assert_eq!(res.rows[0][1].display(), "4.9");
    }

    #[test]
    fn sql_aggregates_and_group_by_work() {
        let mut db = Database::starter();
        let res = db
            .execute_sql("SELECT COUNT(*), SUM(size_kb), AVG(rating) FROM apps")
            .expect("aggregate SELECT should succeed");
        assert_eq!(res.rows.len(), 1);
        assert_eq!(res.rows[0][0], Value::Int(8));
        assert_eq!(res.rows[0][1], Value::Int(1133));
        assert_eq!(res.rows[0][2].display(), "4.68");

        let grp = db
            .execute_sql(
                "SELECT category, COUNT(*) AS cnt, SUM(size_kb) AS kb FROM apps GROUP BY category ORDER BY cnt DESC",
            )
            .expect("GROUP BY should succeed");
        assert_eq!(grp.columns, vec!["category", "cnt", "kb"]);
        assert_eq!(grp.rows[0][0], Value::Text(String::from("development")));
        assert_eq!(grp.rows[0][1], Value::Int(3));
    }

    #[test]
    fn sql_create_insert_update_delete_lifecycle() {
        let mut db = Database::starter();
        db.execute_sql("CREATE TABLE notes (id INTEGER PRIMARY KEY, title TEXT, score INTEGER)")
            .expect("CREATE TABLE");
        assert!(db.find_table("notes").is_some());

        db.execute_sql("INSERT INTO notes (id, title, score) VALUES (1, 'Alpha', 10), (2, 'Beta', 25)")
            .expect("INSERT");
        db.execute_sql("UPDATE notes SET score = 99 WHERE title = 'Beta'")
            .expect("UPDATE");
        let after_upd = db
            .execute_sql("SELECT score FROM notes WHERE id = 2")
            .expect("SELECT after UPDATE");
        assert_eq!(after_upd.rows[0][0], Value::Int(99));

        let del = db
            .execute_sql("DELETE FROM notes WHERE id = 1")
            .expect("DELETE");
        assert_eq!(del.affected_rows, 1);
        let remain = db.execute_sql("SELECT COUNT(*) FROM notes").expect("COUNT");
        assert_eq!(remain.rows[0][0], Value::Int(1));
    }

    #[test]
    fn sql_show_tables_and_dot_schema_work() {
        let mut db = Database::starter();
        let st = db.execute_sql("SHOW TABLES").expect("SHOW TABLES");
        assert_eq!(st.rows.len(), 3);
        let sc = db.execute_sql(".schema apps").expect(".schema apps");
        assert_eq!(sc.rows.len(), 1);
        assert!(sc.rows[0][3].display().contains("CREATE TABLE apps"));
    }

    #[test]
    fn sqlite3_binary_parser_extracts_header_schema_and_rows() {
        let bin = sqlite_fmt::build_sample_sqlite_db();
        assert!(sqlite_fmt::is_sqlite3_bytes(&bin));
        let info = sqlite_fmt::inspect_sqlite3("sample.db", &bin).expect("inspect valid sqlite3");
        assert_eq!(info.header.page_size, 4096);
        assert_eq!(info.header.encoding, sqlite_fmt::TextEncoding::Utf8);
        assert_eq!(info.header.schema_format, 4);
        assert_eq!(info.header.sqlite_version_string(), "3.45.1");
        assert!(!info.used_fallback_scan);
        assert_eq!(info.master_entries.len(), 2);
        assert_eq!(info.master_entries[0].name, "packages");
        assert!(info.master_entries[0].sql.starts_with("CREATE TABLE packages"));

        let mut db = Database::starter();
        let loaded = db
            .load_sqlite3_bytes("sample.db", &bin)
            .expect("load sqlite3 tables");
        assert_eq!(loaded, 2);
        let q = db
            .execute_sql("SELECT id, name, size_kb FROM packages ORDER BY size_kb DESC LIMIT 2")
            .expect("query loaded sqlite3 table");
        assert_eq!(q.rows.len(), 2);
        assert_eq!(q.rows[0][1], Value::Text(String::from("gitdesk")));
        assert_eq!(q.rows[0][0], Value::Int(4)); // INTEGER PRIMARY KEY filled from rowid!
    }

    #[test]
    fn malformed_sqlite3_and_sql_never_panic() {
        assert!(sqlite_fmt::inspect_sqlite3("empty.db", &[]).is_err());
        assert!(sqlite_fmt::inspect_sqlite3("junk.db", b"NOT A SQLITE FILE").is_err());
        let mut bad = vec![0u8; 4096];
        bad[..16].copy_from_slice(sqlite_fmt::SQLITE_MAGIC);
        bad[16..18].copy_from_slice(&4096u16.to_be_bytes());
        bad[100] = 0x0D;
        bad[103..105].copy_from_slice(&9999u16.to_be_bytes()); // wild cell count
        let _ = sqlite_fmt::inspect_sqlite3("corrupt.db", &bad);

        let mut db = Database::starter();
        assert!(db.execute_sql("").is_err());
        assert!(db.execute_sql("SELECT 'unterminated").is_err());
        assert!(db.execute_sql("SELECT * FROM nonexistent").is_err());
        assert!(db.execute_sql("SELECT foo FROM apps").is_err());
    }

    #[test]
    fn csv_import_and_export_roundtrip() {
        let mut db = Database::starter();
        let csv_in = "id,city,temp_c\n1,\"Seoul, KR\",21.5\n2,Busan,23\n";
        let n = db.import_delimited("weather.csv", csv_in).expect("import CSV");
        assert_eq!(n, 2);
        let q = db
            .execute_sql("SELECT city, temp_c FROM weather WHERE temp_c > 22")
            .expect("query imported csv");
        assert_eq!(q.rows.len(), 1);
        assert_eq!(q.rows[0][0], Value::Text(String::from("Busan")));

        let table = &db.tables[db.find_table("weather").unwrap()];
        let exported = table.export_csv();
        assert!(exported.contains("\"Seoul, KR\""));
        assert!(exported.contains("21.5"));
    }

    #[test]
    fn state_presets_and_row_crud_work() {
        let mut st = TableDbState::new(Vec::new());
        assert_eq!(st.mode, ViewMode::BrowseData);
        assert!(st.apply_preset(2, 250)); // Group Stats
        assert_eq!(st.mode, ViewMode::ExecuteSql);
        assert!(st.result.rows.len() >= 3);
        assert!(st.exec_status.contains("<1 ms"));

        assert!(st.select_table(1)); // tasks
        let before = st.db.tables[1].rows.len();
        assert!(st.add_sample_row());
        assert_eq!(st.db.tables[1].rows.len(), before + 1);

        st.set_mode(ViewMode::BrowseData);
        assert!(st.delete_selected_row());
        assert_eq!(st.db.tables[1].rows.len(), before);
    }

    #[test]
    fn sql_where_like_compound_logic_and_is_null() {
        let mut db = Database::starter();
        let r1 = db
            .execute_sql(
                "SELECT name FROM apps WHERE (category = 'development' OR category = 'office') AND name LIKE '%e%' ORDER BY name ASC",
            )
            .expect("compound WHERE + LIKE");
        assert!(r1.rows.len() >= 4);
        assert!(r1.rows.iter().any(|r| r[0] == Value::Text(String::from("TableDB"))));

        db.execute_sql("CREATE TABLE items (id INTEGER PRIMARY KEY, note TEXT)")
            .expect("CREATE TABLE items");
        db.execute_sql("INSERT INTO items (id, note) VALUES (1, NULL), (2, 'ready')")
            .expect("INSERT items");
        let nulls = db
            .execute_sql("SELECT id FROM items WHERE note IS NULL")
            .expect("IS NULL");
        assert_eq!(nulls.rows.len(), 1);
        assert_eq!(nulls.rows[0][0], Value::Int(1));
        let non_nulls = db
            .execute_sql("SELECT id FROM items WHERE note IS NOT NULL")
            .expect("IS NOT NULL");
        assert_eq!(non_nulls.rows.len(), 1);
        assert_eq!(non_nulls.rows[0][0], Value::Int(2));
    }

    #[test]
    fn layout_hit_testing_and_sqlite_fallback_scan() {
        let lay = Layout::compute();
        assert_eq!(
            lay.hit_test(50, 48, ViewMode::BrowseData, false, 3, 8, 7, 0, true),
            Some(Hit::TabMode(ViewMode::BrowseData))
        );
        assert_eq!(
            lay.hit_test(60, 80, ViewMode::BrowseData, false, 3, 8, 7, 0, true),
            Some(Hit::BtnRunSql)
        );
        assert_eq!(
            lay.hit_test(100, 140, ViewMode::BrowseData, false, 3, 8, 7, 0, true),
            Some(Hit::TableItem(0))
        );
        assert_eq!(
            lay.hit_test(100, 440, ViewMode::BrowseData, false, 3, 8, 7, 0, true),
            Some(Hit::PresetBtn(0))
        );
        assert_eq!(
            lay.hit_test(400, 125, ViewMode::BrowseData, false, 3, 8, 7, 0, true),
            Some(Hit::SqlInput)
        );

        // Fallback scanner extracts CREATE TABLE from a valid header even if page-1 B-tree header is zeroed
        let mut raw = vec![0u8; 4096];
        raw[0..16].copy_from_slice(sqlite_fmt::SQLITE_MAGIC);
        raw[16..18].copy_from_slice(&4096u16.to_be_bytes());
        let ddl = b"CREATE TABLE telemetry (id INTEGER PRIMARY KEY, metric TEXT, val INTEGER)";
        raw[300..300 + ddl.len()].copy_from_slice(ddl);
        let info = sqlite_fmt::inspect_sqlite3("fallback.db", &raw).expect("fallback inspect");
        assert!(info.used_fallback_scan);
        assert_eq!(info.master_entries.len(), 1);
        assert_eq!(info.master_entries[0].name, "telemetry");
    }
}
