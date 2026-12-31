//! Pure cross-target application state & controller for TableDB v1.0.0.
//! Wraps `DbServer` (MVCC multi-connection sessions, row-level locking, MySQL SQL compat,
//! SQLite3 bidirectional B-tree persistence, CRC32C WAL, and TCP 3306 wire protocol telemetry).

#![deny(clippy::float_arithmetic)]

use crate::{
    layout::{
        FocusTarget, Hit, Layout, ViewMode, BROWSE_VISIBLE_ROWS, PRESET_COUNT, SQL_VISIBLE_ROWS,
    },
    mvcc::ClientKind,
    mysql_wire::WireLogEntry,
    session::{DbServer, DbSession},
    sql::{export_result_csv, Database, QueryResult, Table, Value},
};
use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    contains_secret_pattern, LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL,
};

pub fn is_sensitive_sql(sql: &str) -> bool {
    if contains_secret_pattern(sql) {
        return true;
    }
    let lower: String = sql.chars().map(|c| c.to_ascii_lowercase()).collect();
    lower.contains("identified by") || lower.contains("set password")
}

pub const APPDATA_DIR: &str = "/home/.appdata/tabledb";
pub const WORKSPACE_DB_PATH: &str = "/home/.appdata/tabledb/workspace.db";
pub const WORKSPACE_WAL_PATH: &str = "/home/.appdata/tabledb/workspace.tdbwal";
pub const EXPORT_CSV_PATH: &str = "/home/.appdata/tabledb/export.csv";
pub const EXPORT_SQL_PATH: &str = "/home/.appdata/tabledb/dump.sql";
pub const SAMPLE_DB_PATH: &str = "/home/.appdata/tabledb/sample.db";
pub const SQL_MAX_BYTES: usize = 1024;
pub const MAX_WIRE_LOG_KEEP: usize = 32;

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
        sql: "SELECT id, name, category, rating, status FROM apps WHERE rating >= 4.6 ORDER BY rating DESC",
    },
    SqlPreset {
        label: "Group + Having",
        desc: "COUNT/AVG",
        sql: "SELECT category, COUNT(*) AS apps, AVG(rating) AS avg_rating, SUM(size_kb) AS kb FROM apps GROUP BY category HAVING COUNT(*) >= 1 ORDER BY apps DESC",
    },
    SqlPreset {
        label: "MySQL Upsert",
        desc: "UPSERT",
        sql: "INSERT INTO apps (id, name, category, version, size_kb, rating, status) VALUES (1, 'TableDB', 'development', '1.0.0', 312, 5.0, 'active') ON DUPLICATE KEY UPDATE rating = VALUES(rating), version = VALUES(version)",
    },
    SqlPreset {
        label: "Row Lock TX",
        desc: "FOR UPDATE",
        sql: "BEGIN; SELECT id, name, rating FROM apps WHERE id = 1 FOR UPDATE",
    },
    SqlPreset {
        label: "Show Locks",
        desc: "MVCC matrix",
        sql: "SHOW ENGINE LOCKS",
    },
];

/// Side effects fulfilled by `fs_os` / `net_os` on bare-metal FreeModOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEffect {
    SaveSqliteDb,
    CheckpointWal,
    ExportCsv,
    ExportSqlDump,
    ScanHomeFiles,
    OpenDiscoveredFile(usize),
    StartMysqlServer(u16),
    StopMysqlServer,
    RunMysqlSelfTest,
}

pub struct TableDbState {
    pub layout: Layout,
    pub server: DbServer,
    pub active_session_id: u32,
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
    pub active_db_path: String,

    // TCP MySQL :3306 server live telemetry (reflected from net_os or host tests)
    pub mysql_running: bool,
    pub mysql_bind_addr: String,
    pub mysql_port: u16,
    pub mysql_tcp_clients: usize,
    pub mysql_total_accepted: u64,
    pub mysql_packets_rx: u64,
    pub mysql_packets_tx: u64,
    pub mysql_queries: u64,
    pub mysql_logs: Vec<WireLogEntry>,

    pub sem_log: SemanticLogger,
    clock_ms: u64,
}

impl TableDbState {
    pub fn new(discovered_files: Vec<DiscoveredFile>) -> Self {
        let mut server = DbServer::starter();
        let active_session_id = 1;
        let default_sql = String::from("SELECT * FROM apps ORDER BY id ASC");
        let result = server
            .execute_in_session(active_session_id, &default_sql)
            .unwrap_or_else(|_| QueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                affected_rows: 0,
                affected_table: Some(String::from("apps")),
                last_insert_id: 0,
                message: String::from("0 rows"),
                is_mutation: false,
                elapsed_us: 0,
            });
        let exec_status = result.format_timing();
        let caret = default_sql.len();
        let tables_n = server.db.tables.len();
        let total_rows = server.db.total_rows();
        let mut sem_log = SemanticLogger::new("tabledb");
        sem_log.record(
            0,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "tabledb",
            &format!("{tables_n} tables ({total_rows} rows), 2 sessions"),
        );
        Self {
            layout: Layout::compute(),
            server,
            active_session_id,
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
                "MVCC ready · {tables_n} tables ({total_rows} rows) · 2 sessions · Ctrl+Enter to run SQL"
            ),
            status_tone: StatusTone::Ok,
            file_picker_open: false,
            discovered_files,
            pending_effect: None,
            query_runs: 1,
            active_db_path: String::from(WORKSPACE_DB_PATH),
            mysql_running: false,
            mysql_bind_addr: String::from("127.0.0.1:3306"),
            mysql_port: 3306,
            mysql_tcp_clients: 0,
            mysql_total_accepted: 0,
            mysql_packets_rx: 0,
            mysql_packets_tx: 0,
            mysql_queries: 0,
            mysql_logs: Vec::new(),
            sem_log,
            clock_ms: 0,
        }
    }

    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.clock_ms = ts_ms;
    }

    pub fn clock_ms(&self) -> u64 {
        self.clock_ms
    }

    pub fn visible_db(&self) -> &Database {
        self.server.visible_db(self.active_session_id)
    }

    pub fn active_session(&self) -> Option<&DbSession> {
        self.server.session(self.active_session_id)
    }

    pub fn active_table(&self) -> Option<&Table> {
        self.visible_db().tables.get(self.selected_table)
    }

    pub fn take_effect(&mut self) -> Option<AppEffect> {
        self.pending_effect.take()
    }

    pub fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_msg = msg.into();
    }

    pub fn push_wire_logs(&mut self, mut entries: Vec<WireLogEntry>) {
        if entries.is_empty() {
            return;
        }
        self.mysql_logs.append(&mut entries);
        if self.mysql_logs.len() > MAX_WIRE_LOG_KEEP {
            let drain = self.mysql_logs.len() - MAX_WIRE_LOG_KEEP;
            self.mysql_logs.drain(..drain);
        }
    }

    pub fn visible_grid_capacity(&self) -> usize {
        match self.mode {
            ViewMode::BrowseData => BROWSE_VISIBLE_ROWS,
            ViewMode::ExecuteSql => SQL_VISIBLE_ROWS,
            _ => 0,
        }
    }

    pub fn visible_grid_row_count(&self) -> usize {
        self.result
            .rows
            .len()
            .saturating_sub(self.scroll_row)
            .min(self.visible_grid_capacity())
    }

    pub fn can_delete_selected_row(&self) -> bool {
        !self.showing_custom_result
            && self
                .active_table()
                .map(|t| !t.rows.is_empty() && self.selected_row < t.rows.len())
                .unwrap_or(false)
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
        self.set_status(StatusTone::Info, format!("Switched to {}", mode.label()));
    }

    pub fn select_table(&mut self, idx: usize) {
        let count = self.visible_db().tables.len();
        if idx >= count {
            return;
        }
        self.file_picker_open = false;
        self.selected_table = idx;
        self.selected_row = 0;
        self.selected_schema_col = 0;
        self.scroll_row = 0;
        let tname = self.visible_db().tables[idx].name.clone();
        self.sql_query = format!("SELECT * FROM `{tname}` ORDER BY id ASC");
        self.sql_caret = self.sql_query.len();
        self.refresh_active_table_view();
        let rows = self.visible_db().tables[idx].rows.len();
        let cols = self.visible_db().tables[idx].columns.len();
        self.set_status(
            StatusTone::Info,
            format!("Table `{tname}` ({rows} rows, {cols} columns) [Conn #{}]", self.active_session_id),
        );
    }

    pub fn refresh_active_table_view(&mut self) {
        let Some(tbl) = self.active_table().cloned() else {
            self.result = QueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                affected_rows: 0,
                affected_table: None,
                last_insert_id: 0,
                message: String::from("0 tables"),
                is_mutation: false,
                elapsed_us: 0,
            };
            self.showing_custom_result = false;
            return;
        };
        let n = tbl.rows.len();
        self.result = QueryResult {
            columns: tbl.columns.iter().map(|c| c.name.clone()).collect(),
            rows: tbl.rows.clone(),
            affected_rows: n,
            affected_table: Some(tbl.name.clone()),
            last_insert_id: 0,
            message: format!("{n} rows"),
            is_mutation: false,
            elapsed_us: 0,
        };
        self.showing_custom_result = false;
        if self.selected_row >= n && n > 0 {
            self.selected_row = n - 1;
        }
        self.clamp_scroll();
    }

    pub fn apply_preset(&mut self, idx: usize) {
        let Some(p) = SQL_PRESETS.get(idx) else {
            return;
        };
        self.file_picker_open = false;
        self.sql_query = String::from(p.sql);
        self.sql_caret = self.sql_query.len();
        let _ = self.run_sql_with_elapsed(0);
    }

    pub fn set_sql_query(&mut self, query: &str) {
        let mut s = String::new();
        for ch in query.chars() {
            if s.len() + ch.len_utf8() > SQL_MAX_BYTES {
                break;
            }
            if ch == '\n' || ch == '\r' || ch == '\t' || (ch as u32) >= 0x20 {
                s.push(if ch == '\r' { '\n' } else { ch });
            }
        }
        self.sql_caret = s.len();
        self.sql_query = s;
    }

    pub fn insert_sql_char(&mut self, ch: char) {
        if self.sql_query.len() + ch.len_utf8() > SQL_MAX_BYTES {
            return;
        }
        let pos = self.sql_caret.min(self.sql_query.len());
        self.sql_query.insert(pos, ch);
        self.sql_caret = pos + ch.len_utf8();
    }

    pub fn insert_sql_str(&mut self, text: &str) {
        for ch in text.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' || ch == '\t' || (ch as u32) >= 0x20 {
                self.insert_sql_char(ch);
            }
        }
    }

    pub fn backspace_sql(&mut self) {
        if self.sql_caret == 0 || self.sql_query.is_empty() {
            return;
        }
        let mut prev = self.sql_caret.saturating_sub(1);
        while prev > 0 && !self.sql_query.is_char_boundary(prev) {
            prev -= 1;
        }
        self.sql_query.remove(prev);
        self.sql_caret = prev;
    }

    pub fn delete_sql_forward(&mut self) {
        if self.sql_caret >= self.sql_query.len() {
            return;
        }
        self.sql_query.remove(self.sql_caret);
    }

    pub fn clear_sql(&mut self) {
        self.sql_query.clear();
        self.sql_caret = 0;
        self.focus = FocusTarget::SqlEditor;
        self.set_status(StatusTone::Info, "SQL editor cleared.");
    }

    pub fn run_sql_with_elapsed(&mut self, elapsed_us: u64) -> bool {
        self.run_sql_with_actor(elapsed_us, LogActor::App)
    }

    pub fn run_sql_with_actor(&mut self, elapsed_us: u64, actor: LogActor) -> bool {
        let query = self.sql_query.clone();
        let ts = self.clock_ms;
        let sensitive = is_sensitive_sql(&query);
        self.file_picker_open = false;
        match self.server.execute_in_session(self.active_session_id, &query) {
            Ok(mut res) => {
                res.elapsed_us = elapsed_us;
                self.query_runs = self.query_runs.saturating_add(1);
                if let Some(ref affected) = res.affected_table {
                    if let Some(idx) = self.visible_db().find_table(affected) {
                        self.selected_table = idx;
                    }
                } else if self.selected_table >= self.visible_db().tables.len()
                    && !self.visible_db().tables.is_empty()
                {
                    self.selected_table = 0;
                }
                self.showing_custom_result = !res.is_mutation;
                self.exec_status = res.format_timing();
                let msg = format!(
                    "[Conn #{}] {} ({})",
                    self.active_session_id, res.message, self.exec_status
                );
                let detail = if sensitive {
                    String::from("[REDACTED]")
                } else {
                    format!("{} ({} rows)", res.message, res.rows.len())
                };
                self.sem_log.record(
                    ts,
                    NID_APP_CTL,
                    0,
                    LogKind::Cmd,
                    LogLevel::Action,
                    actor,
                    sensitive,
                    false,
                    "sql.exec",
                    &format!("conn#{}", self.active_session_id),
                    &detail,
                );
                self.result = res;
                self.selected_row = 0;
                self.scroll_row = 0;
                self.clamp_scroll();
                self.set_status(StatusTone::Ok, msg);
                true
            }
            Err(err) => {
                self.exec_status = format!("ERR {}", err.code);
                let err_msg = format!(
                    "[Conn #{}] MySQL {} ({}): {}",
                    self.active_session_id, err.code, err.sql_state, err.message
                );
                self.sem_log.log_error(
                    ts,
                    NID_APP_CTL,
                    "sql.error",
                    &format!("ERR {}", err.code),
                    if sensitive { "[REDACTED]" } else { &err.message },
                );
                self.set_status(StatusTone::Error, err_msg);
                false
            }
        }
    }

    pub fn select_table_by_name(&mut self, name: &str) -> bool {
        let needle = name.trim();
        if let Some(idx) = self
            .visible_db()
            .tables
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(needle))
        {
            self.select_table(idx);
            true
        } else {
            false
        }
    }

    pub fn start_mysql_server(&mut self, port: Option<u16>) {
        if let Some(p) = port {
            self.mysql_port = p;
        }
        self.pending_effect = Some(AppEffect::StartMysqlServer(self.mysql_port));
        self.set_status(
            StatusTone::Info,
            format!("Starting TCP MySQL :{} server...", self.mysql_port),
        );
    }

    pub fn stop_mysql_server(&mut self) {
        self.pending_effect = Some(AppEffect::StopMysqlServer);
        self.set_status(StatusTone::Info, "Stopping TCP MySQL :3306 server...");
    }

    pub fn scroll_grid_dir(&mut self, dir: &str) -> bool {
        let d = dir.trim();
        if d.is_empty() {
            return false;
        }
        let cap = self.visible_grid_capacity().max(1);
        let max_scroll = self.result.rows.len().saturating_sub(cap);
        if d.eq_ignore_ascii_case("up") || d.eq_ignore_ascii_case("prev") {
            self.scroll_grid(-3);
            return true;
        }
        if d.eq_ignore_ascii_case("down") || d.eq_ignore_ascii_case("next") {
            self.scroll_grid(3);
            return true;
        }
        if d.eq_ignore_ascii_case("page_up") {
            self.scroll_grid(-(cap as i32));
            return true;
        }
        if d.eq_ignore_ascii_case("page_down") {
            self.scroll_grid(cap as i32);
            return true;
        }
        if d.eq_ignore_ascii_case("top") || d.eq_ignore_ascii_case("home") || d.eq_ignore_ascii_case("min") {
            self.scroll_row = 0;
            return true;
        }
        if d.eq_ignore_ascii_case("bottom") || d.eq_ignore_ascii_case("end") || d.eq_ignore_ascii_case("max") {
            self.scroll_row = max_scroll;
            return true;
        }
        let parsed = d.strip_prefix('+').unwrap_or(d).parse::<i32>().ok();
        if let Some(delta) = parsed {
            self.scroll_grid(delta);
            return true;
        }
        false
    }

    pub fn scroll_tables_dir(&mut self, dir: &str) -> bool {
        let d = dir.trim();
        let total = self.visible_db().tables.len();
        let max_scroll = total.saturating_sub(crate::layout::VISIBLE_TABLES);
        if d.eq_ignore_ascii_case("up") || d.eq_ignore_ascii_case("prev") {
            self.table_scroll = self.table_scroll.saturating_sub(1);
            return true;
        }
        if d.eq_ignore_ascii_case("down") || d.eq_ignore_ascii_case("next") {
            self.table_scroll = (self.table_scroll + 1).min(max_scroll);
            return true;
        }
        if d.eq_ignore_ascii_case("top") || d.eq_ignore_ascii_case("min") {
            self.table_scroll = 0;
            return true;
        }
        if d.eq_ignore_ascii_case("bottom") || d.eq_ignore_ascii_case("max") {
            self.table_scroll = max_scroll;
            return true;
        }
        if let Ok(delta) = d.strip_prefix('+').unwrap_or(d).parse::<i32>() {
            if delta < 0 {
                self.table_scroll = self.table_scroll.saturating_sub((-delta) as usize);
            } else {
                self.table_scroll = (self.table_scroll + delta as usize).min(max_scroll);
            }
            return true;
        }
        false
    }

    pub fn add_quick_row(&mut self) -> bool {
        let Some(tbl) = self.active_table().cloned() else {
            self.set_status(StatusTone::Warn, "No table selected.");
            return false;
        };
        let next_id = tbl.next_int_id();
        let mut vals = Vec::with_capacity(tbl.columns.len());
        for (i, col) in tbl.columns.iter().enumerate() {
            let v = if col.primary_key || (i == 0 && col.short_type() == "INT") {
                Value::Int(next_id)
            } else if !col.enum_values.is_empty() {
                Value::Text(col.enum_values[0].clone())
            } else if col.name.eq_ignore_ascii_case("status") {
                Value::Text(String::from("pending"))
            } else if col.name.eq_ignore_ascii_case("priority") {
                Value::Text(String::from("medium"))
            } else if col.name.eq_ignore_ascii_case("healthy") {
                Value::Text(String::from("ok"))
            } else if col.name.eq_ignore_ascii_case("version") {
                Value::Text(String::from("1.0.0"))
            } else {
                match col.short_type() {
                    "INT" => Value::Int(next_id * 10),
                    "REAL" => Value::dec_tenths(4, (next_id % 9) + 1),
                    _ => Value::Text(format!("{}_{}", col.name, next_id)),
                }
            };
            vals.push(v.sql_literal());
        }
        let sql = format!("INSERT INTO `{}` VALUES ({})", tbl.name, vals.join(", "));
        self.sql_query = sql;
        self.sql_caret = self.sql_query.len();
        let ok = self.run_sql_with_elapsed(0);
        if ok {
            self.refresh_active_table_view();
            let last = self.result.rows.len().saturating_sub(1);
            self.selected_row = last;
            self.ensure_selected_visible();
        }
        ok
    }

    pub fn delete_selected_row(&mut self) -> bool {
        if !self.can_delete_selected_row() {
            self.set_status(StatusTone::Warn, "Select a table row in Browse Data to delete.");
            return false;
        }
        let Some(tbl) = self.active_table().cloned() else {
            return false;
        };
        let Some(row) = tbl.rows.get(self.selected_row) else {
            return false;
        };
        let where_clause = if let Some(pk) = tbl.columns.iter().position(|c| c.primary_key) {
            format!("`{}` = {}", tbl.columns[pk].name, row[pk].sql_literal())
        } else {
            format!("`{}` = {}", tbl.columns[0].name, row[0].sql_literal())
        };
        let sql = format!("DELETE FROM `{}` WHERE {where_clause}", tbl.name);
        self.sql_query = sql;
        self.sql_caret = self.sql_query.len();
        let ok = self.run_sql_with_elapsed(0);
        if ok {
            self.refresh_active_table_view();
        }
        ok
    }

    // ── Multi-Connection Session & Lock Controls ─────────────────────────────

    pub fn switch_session(&mut self, sid: u32) {
        if self.server.session(sid).is_none() {
            return;
        }
        self.active_session_id = sid;
        if self.selected_table >= self.visible_db().tables.len()
            && !self.visible_db().tables.is_empty()
        {
            self.selected_table = 0;
        }
        self.refresh_active_table_view();
        let badge = self
            .active_session()
            .map(DbSession::status_badge)
            .unwrap_or("AUTO");
        self.set_status(
            StatusTone::Info,
            format!("Switched active session to Conn #{sid} ({badge})"),
        );
    }

    pub fn create_new_session(&mut self) {
        let next_n = self.server.next_session_id;
        let name = format!("conn-{next_n}");
        match self.server.open_session(&name, "dev", "local-gui", ClientKind::Gui) {
            Ok(sid) => {
                self.active_session_id = sid;
                self.set_status(
                    StatusTone::Ok,
                    format!("Opened new MVCC session Conn #{sid} ({} active)", self.server.sessions.len()),
                );
            }
            Err(e) => self.set_status(StatusTone::Error, e.message),
        }
    }

    pub fn begin_active_tx(&mut self) {
        match self.server.begin_tx(self.active_session_id) {
            Ok(res) => {
                self.exec_status = format!("TX #{}", self.active_session().map(DbSession::tx_id).unwrap_or(0));
                self.set_status(StatusTone::Ok, format!("[Conn #{}] {}", self.active_session_id, res.message));
            }
            Err(e) => self.set_status(StatusTone::Error, e.message),
        }
    }

    pub fn commit_active_tx(&mut self) {
        match self.server.commit_tx(self.active_session_id) {
            Ok(res) => {
                self.refresh_active_table_view();
                self.exec_status = String::from("COMMITTED");
                self.set_status(StatusTone::Ok, format!("[Conn #{}] {}", self.active_session_id, res.message));
            }
            Err(e) => self.set_status(StatusTone::Error, e.message),
        }
    }

    pub fn rollback_active_tx(&mut self) {
        match self.server.rollback_tx(self.active_session_id) {
            Ok(res) => {
                self.refresh_active_table_view();
                self.exec_status = String::from("ROLLED BACK");
                self.set_status(StatusTone::Warn, format!("[Conn #{}] {}", self.active_session_id, res.message));
            }
            Err(e) => self.set_status(StatusTone::Error, e.message),
        }
    }

    pub fn kill_active_session(&mut self) {
        let target = self.active_session_id;
        let _ = self.server.rollback_tx(target);
        self.server.locks.release_tx_locks(target, true);
        if target > 1 && self.server.sessions.len() > 1 {
            self.server.close_session(target);
            self.active_session_id = self.server.sessions[0].id;
            self.set_status(
                StatusTone::Warn,
                format!("Killed Conn #{target} & released all locks -> switched to Conn #{}", self.active_session_id),
            );
        } else {
            self.set_status(
                StatusTone::Warn,
                format!("Reset Conn #{target}: rolled back TX and released locks"),
            );
        }
        self.refresh_active_table_view();
    }

    /// 1-click live multi-writer row-level locking demo:
    /// - Conn #1 starts TX and locks `apps#1` (`UPDATE rating = 5.0`)
    /// - Conn #2 starts TX and concurrently locks `apps#2` (`UPDATE rating = 4.9`) -> ZERO blocking!
    /// - Conn #2 probes `apps#1` -> records live wait edge (`1205`) visible in the Lock Matrix!
    pub fn run_concurrent_lock_demo(&mut self) {
        if self.server.sessions.len() < 2 {
            let _ = self.server.open_session("conn-2", "analyst", "local-gui", ClientKind::Gui);
        }
        let s1 = self.server.sessions[0].id;
        let s2 = self.server.sessions[1].id;
        let _ = self.server.rollback_tx(s1);
        let _ = self.server.rollback_tx(s2);

        let _ = self.server.begin_tx(s1);
        let _ = self.server.execute_in_session(s1, "UPDATE apps SET rating = 5.0 WHERE id = 1");

        let _ = self.server.begin_tx(s2);
        let _ = self.server.execute_in_session(s2, "UPDATE apps SET rating = 4.9 WHERE id = 2");

        // Trigger row-level contention on row #1 while row #2 succeeded in parallel
        let conflict = self
            .server
            .execute_in_session(s2, "UPDATE apps SET rating = 3.0 WHERE id = 1");

        self.mode = ViewMode::SessionsLocks;
        self.exec_status = format!("{} locks active", self.server.locks.locks.len());
        match conflict {
            Err(e) => {
                self.set_status(
                    StatusTone::Ok,
                    format!(
                        "Multi-Writer Demo: Conn #{s1}(apps#1) & Conn #{s2}(apps#2) locked in parallel! Same-row probe -> ERR {}",
                        e.code
                    ),
                );
            }
            Ok(_) => {
                self.set_status(StatusTone::Ok, "Multi-Writer Demo active.");
            }
        }
    }

    // ── File / WAL / MySQL Effect Triggers ───────────────────────────────────

    pub fn request_save_db(&mut self) {
        self.pending_effect = Some(AppEffect::SaveSqliteDb);
        self.set_status(StatusTone::Info, format!("Saving SQLite3 DB to {}...", self.active_db_path));
    }

    pub fn request_checkpoint_wal(&mut self) {
        self.pending_effect = Some(AppEffect::CheckpointWal);
        self.set_status(StatusTone::Info, "Checkpointing CRC32C WAL into SQLite3 .db...");
    }

    pub fn request_export_csv(&mut self) {
        self.pending_effect = Some(AppEffect::ExportCsv);
        self.set_status(StatusTone::Info, "Exporting active result set to CSV...");
    }

    pub fn request_export_sql(&mut self) {
        self.pending_effect = Some(AppEffect::ExportSqlDump);
        self.set_status(StatusTone::Info, format!("Exporting SQL dump to {EXPORT_SQL_PATH}..."));
    }

    pub fn toggle_mysql_server(&mut self) {
        if self.mysql_running {
            self.pending_effect = Some(AppEffect::StopMysqlServer);
            self.set_status(StatusTone::Info, "Stopping TCP MySQL :3306 server...");
        } else {
            self.pending_effect = Some(AppEffect::StartMysqlServer(self.mysql_port));
            self.set_status(StatusTone::Info, format!("Starting TCP MySQL :{} server...", self.mysql_port));
        }
    }

    pub fn request_mysql_selftest(&mut self) {
        self.pending_effect = Some(AppEffect::RunMysqlSelfTest);
        self.set_status(StatusTone::Info, "Running MySQL v10 loopback protocol self-test...");
    }

    pub fn toggle_file_picker(&mut self) {
        self.file_picker_open = !self.file_picker_open;
        if self.file_picker_open {
            self.pending_effect = Some(AppEffect::ScanHomeFiles);
            self.set_status(StatusTone::Info, "Scanning /home for SQLite3 (.db/.sqlite) and CSV/TSV files...");
        } else {
            self.set_status(StatusTone::Info, "Closed file picker.");
        }
    }

    pub fn request_rescan_files(&mut self) {
        self.pending_effect = Some(AppEffect::ScanHomeFiles);
    }

    pub fn request_open_file(&mut self, idx: usize) {
        if idx < self.discovered_files.len() {
            self.pending_effect = Some(AppEffect::OpenDiscoveredFile(idx));
        }
    }

    pub fn load_sqlite_file_bytes(&mut self, name: &str, path: &str, bytes: &[u8]) -> bool {
        match self.server.db.load_sqlite3_bytes(name, bytes) {
            Ok(loaded) => {
                // Roll back any open sessions against the old DB view so they see the newly opened DB
                for sid in self.server.sessions.iter().map(|s| s.id).collect::<Vec<_>>() {
                    let _ = self.server.rollback_tx(sid);
                }
                self.file_picker_open = false;
                self.active_db_path = String::from(path);
                self.selected_table = self.server.db.tables.len().saturating_sub(loaded.max(1));
                self.selected_row = 0;
                self.scroll_row = 0;
                self.refresh_active_table_view();
                if let Some(tbl) = self.active_table() {
                    self.sql_query = format!("SELECT * FROM `{}` ORDER BY id ASC", tbl.name);
                    self.sql_caret = self.sql_query.len();
                }
                let summary = self
                    .server
                    .db
                    .sqlite_meta
                    .as_ref()
                    .map(|m| m.summary_line())
                    .unwrap_or_else(|| format!("Loaded {name}"));
                self.exec_status = format!("Loaded {loaded} tbl");
                self.set_status(StatusTone::Ok, summary);
                true
            }
            Err(e) => {
                self.set_status(StatusTone::Error, e);
                false
            }
        }
    }

    pub fn load_delimited_file_text(&mut self, name: &str, text: &str) -> bool {
        match self.server.db.import_delimited(name, text) {
            Ok(rows) => {
                self.file_picker_open = false;
                let tname = crate::sql::sanitize_ident(name);
                if let Some(pos) = self.server.db.find_table(&tname) {
                    self.selected_table = pos;
                }
                self.selected_row = 0;
                self.scroll_row = 0;
                self.refresh_active_table_view();
                self.sql_query = format!("SELECT * FROM `{tname}`");
                self.sql_caret = self.sql_query.len();
                self.exec_status = format!("Imported {rows} rows");
                self.set_status(
                    StatusTone::Ok,
                    format!("Imported '{name}' as table `{tname}` ({rows} rows)."),
                );
                true
            }
            Err(e) => {
                self.set_status(StatusTone::Error, e);
                false
            }
        }
    }

    pub fn build_export_csv_text(&self) -> String {
        export_result_csv(&self.result.columns, &self.result.rows)
    }

    pub fn scroll_grid(&mut self, delta: i32) {
        let cap = self.visible_grid_capacity();
        if cap == 0 {
            return;
        }
        let max_scroll = self.result.rows.len().saturating_sub(cap);
        if delta < 0 {
            self.scroll_row = self.scroll_row.saturating_sub((-delta) as usize);
        } else {
            self.scroll_row = (self.scroll_row + delta as usize).min(max_scroll);
        }
    }

    pub fn move_row_selection(&mut self, delta: i32) {
        let len = self.result.rows.len();
        if len == 0 {
            return;
        }
        let next = if delta < 0 {
            self.selected_row.saturating_sub((-delta) as usize)
        } else {
            (self.selected_row + delta as usize).min(len - 1)
        };
        self.selected_row = next;
        self.ensure_selected_visible();
    }

    pub fn ensure_selected_visible(&mut self) {
        let cap = self.visible_grid_capacity().max(1);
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
    }

    pub fn activate_hit(&mut self, hit: Hit) {
        match hit {
            Hit::TabMode(m) => self.set_mode(m),
            Hit::BtnRunSql => {
                let _ = self.run_sql_with_elapsed(0);
            }
            Hit::BtnAddRow => {
                let _ = self.add_quick_row();
            }
            Hit::BtnSaveDb => self.request_save_db(),
            Hit::BtnExportCsv => self.request_export_csv(),
            Hit::BtnOpenDb => self.toggle_file_picker(),
            Hit::BtnClearSql => self.clear_sql(),
            Hit::BtnDeleteRow => {
                let _ = self.delete_selected_row();
            }
            Hit::BtnScrollUp => self.scroll_grid(-3),
            Hit::BtnScrollDown => self.scroll_grid(3),
            Hit::BtnFileRescan => self.request_rescan_files(),
            Hit::BtnFileClose => {
                self.file_picker_open = false;
                self.set_status(StatusTone::Info, "Returned to data view.");
            }
            Hit::BtnNewSession => self.create_new_session(),
            Hit::BtnBeginTx => self.begin_active_tx(),
            Hit::BtnCommitTx => self.commit_active_tx(),
            Hit::BtnRollbackTx => self.rollback_active_tx(),
            Hit::BtnDemoLocks => self.run_concurrent_lock_demo(),
            Hit::BtnKillSession => self.kill_active_session(),
            Hit::SessionRow(vis_idx) => {
                if let Some(s) = self.server.sessions.get(vis_idx) {
                    let sid = s.id;
                    self.switch_session(sid);
                }
            }
            Hit::BtnToggleMysql => self.toggle_mysql_server(),
            Hit::BtnMysqlSelfTest => self.request_mysql_selftest(),
            Hit::BtnCheckpointWal => self.request_checkpoint_wal(),
            Hit::BtnExportSql => self.request_export_sql(),
            Hit::TableItem(vis_idx) => {
                let abs = self.table_scroll + vis_idx;
                self.select_table(abs);
            }
            Hit::PresetBtn(idx) => self.apply_preset(idx),
            Hit::SqlInput => {
                self.focus = FocusTarget::SqlEditor;
                self.set_status(
                    StatusTone::Info,
                    "SQL editor focused · type MySQL/SQLite SQL and press Ctrl+Enter.",
                );
            }
            Hit::GridRow(vis_idx) => {
                let abs = self.scroll_row + vis_idx;
                if abs < self.result.rows.len() {
                    self.selected_row = abs;
                    self.focus = FocusTarget::Grid;
                    self.set_status(
                        StatusTone::Info,
                        format!("Selected row {} of {}", abs + 1, self.result.rows.len()),
                    );
                }
            }
            Hit::SchemaColRow(idx) => {
                let msg = self
                    .active_table()
                    .and_then(|tbl| tbl.columns.get(idx))
                    .map(|col| {
                        format!(
                            "Column `{}` {} ({})",
                            col.name,
                            col.mysql_type_str(),
                            col.constraints_label()
                        )
                    });
                if let Some(m) = msg {
                    self.selected_schema_col = idx;
                    self.set_status(StatusTone::Info, m);
                }
            }
            Hit::FileItem(idx) => self.request_open_file(idx),
        }
    }
}
