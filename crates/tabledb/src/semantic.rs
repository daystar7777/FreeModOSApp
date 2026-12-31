//! OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command dispatcher,
//! declarative JSON schema generator, and `OP_SEMANTIC_ACT` router for TableDB v1.0.0.
//!
//! Covers all 5 tabs (`Browse Data`, `SQL Console`, `Locks & TX`, `MySQL :3306`, `Schema/DB`)
//! plus the `/home` File Picker overlay with `NID_APP_CTL` (`id=1`), `Role::ScrollArea` /
//! `Role::List` containers with `parent_id` links, explicit `CAP_*` bits, and full
//! zero-coordinate command control (`<= 60` nodes per tab, safely under `MAX_NODES = 120`).

#![deny(clippy::float_arithmetic)]

use crate::{
    engine::{is_sensitive_sql, StatusTone, TableDbState, SQL_PRESETS},
    layout::{
        FocusTarget, Hit, ViewMode, BROWSE_VISIBLE_ROWS, SCHEMA_VISIBLE_COLS, SQL_VISIBLE_ROWS,
        VISIBLE_FILES, VISIBLE_LOCKS, VISIBLE_SESSIONS, VISIBLE_SIDE_COLS, VISIBLE_TABLES,
        VISIBLE_WIRE_LOGS,
    },
};
use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_INVOKE, CAP_TOGGLE, ST_ENABLED,
    ST_INTERACTIVE, ST_SECRET, ST_SELECTED, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

// 10..14 : Mode Tabs (5 tabs; NID_APP_CTL = 1 is reserved!)
pub const NODE_TAB_BROWSE: u32 = 10;
pub const NODE_TAB_SQL: u32 = 11;
pub const NODE_TAB_LOCKS: u32 = 12;
pub const NODE_TAB_MYSQL: u32 = 13;
pub const NODE_TAB_SCHEMA: u32 = 14;

// 20..29 : Toolbar & View Actions
pub const NODE_BTN_RUN_SQL: u32 = 20;
pub const NODE_BTN_ADD_ROW: u32 = 21;
pub const NODE_BTN_SAVE_DB: u32 = 22;
pub const NODE_BTN_EXPORT_CSV: u32 = 23;
pub const NODE_BTN_OPEN_DB: u32 = 24;
pub const NODE_BTN_CLEAR_SQL: u32 = 25;
pub const NODE_BTN_DELETE_ROW: u32 = 26;
pub const NODE_BTN_SCROLL_UP: u32 = 27;
pub const NODE_BTN_SCROLL_DOWN: u32 = 28;
pub const NODE_BTN_FILE_RESCAN: u32 = 29;
pub const NODE_BTN_FILE_CLOSE: u32 = 19;

// 30..35 : Sidebar Table List Container (35) & Items (30..34)
pub const NODE_TABLE_ITEM_BASE: u32 = 30;
pub const NODE_TABLES_LIST: u32 = 35;

// 40..44 : Sidebar Quick SQL Preset Buttons (5 presets)
pub const NODE_PRESET_BASE: u32 = 40;

// 50..58 : Sidebar Schema Column Labels (50..55) & Main Scroll/List Container (58)
pub const NODE_SIDE_COL_BASE: u32 = 50;
pub const NODE_MAIN_SCROLL: u32 = 58;

// 60..69 : SQL Editor, Readouts, and Tab-Specific Action Buttons
pub const NODE_INPUT_SQL: u32 = 60;
pub const NODE_WORKSPACE_BADGE: u32 = 61;
pub const NODE_GRID_SUMMARY: u32 = 62;
pub const NODE_SCHEMA_DDL: u32 = 63;
pub const NODE_SQLITE_INFO: u32 = 64;
pub const NODE_FILE_PICKER_HDR: u32 = 65;
pub const NODE_BTN_CHECKPOINT_WAL: u32 = 66;
pub const NODE_BTN_EXPORT_SQL: u32 = 67;
pub const NODE_BTN_TOGGLE_MYSQL: u32 = 68;
pub const NODE_BTN_MYSQL_SELFTEST: u32 = 69;

// 15..18, 36..38 : Sessions & Locks Tab Controls
pub const NODE_BTN_NEW_SESSION: u32 = 15;
pub const NODE_BTN_BEGIN_TX: u32 = 16;
pub const NODE_BTN_COMMIT_TX: u32 = 17;
pub const NODE_BTN_ROLLBACK_TX: u32 = 18;
pub const NODE_BTN_DEMO_LOCKS: u32 = 36;
pub const NODE_BTN_KILL_SESSION: u32 = 37;
pub const NODE_MYSQL_METRICS: u32 = 38;

// 70..89 : Dynamic Main Pane Lists (mutually exclusive per tab!)
pub const NODE_GRID_ROW_BASE: u32 = 70; // 70..=82 (up to 13 browse rows)
pub const NODE_SCHEMA_COL_BASE: u32 = 70; // 70..=76 (up to 7 schema cols)
pub const NODE_FILE_ITEM_BASE: u32 = 70; // 70..=78 (up to 9 files)
pub const NODE_SESSION_ROW_BASE: u32 = 70; // 70..=74 (up to 5 sessions)
pub const NODE_LOCK_ROW_BASE: u32 = 76; // 76..=81 (up to 6 locks)
pub const NODE_WIRE_LOG_BASE: u32 = 70; // 70..=77 (up to 8 wire log rows)

// 90..95 : Status & Execution Readouts
pub const NODE_EXEC_STATUS: u32 = 90;
pub const NODE_STATUS_BAR: u32 = 91;

/// Declarative Semantic Control v3 command catalog for `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<browse|sql|locks|mysql|schema>",
        summary: "Switch active TableDB studio tab",
    },
    CommandSpec {
        verb: "sql",
        args: "<SQL_STATEMENT...>",
        summary: "Execute MySQL/SQLite SQL in active session",
    },
    CommandSpec {
        verb: "sql.set",
        args: "<SQL_TEXT...>",
        summary: "Set SQL editor query without executing",
    },
    CommandSpec {
        verb: "sql.clear",
        args: "",
        summary: "Clear SQL editor text",
    },
    CommandSpec {
        verb: "preset",
        args: "<0..4>",
        summary: "Run quick sidebar SQL preset",
    },
    CommandSpec {
        verb: "table.select",
        args: "<idx|name>",
        summary: "Select table by 0-based index or name",
    },
    CommandSpec {
        verb: "row.select",
        args: "<1..N>",
        summary: "Select visible/absolute grid row (1-based)",
    },
    CommandSpec {
        verb: "row.add",
        args: "",
        summary: "Insert quick row into active table",
    },
    CommandSpec {
        verb: "row.delete",
        args: "",
        summary: "Delete selected row in Browse Data",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll active data grid viewport",
    },
    CommandSpec {
        verb: "session.new",
        args: "",
        summary: "Open new MVCC GUI connection",
    },
    CommandSpec {
        verb: "session.select",
        args: "<session_id>",
        summary: "Switch active MVCC session",
    },
    CommandSpec {
        verb: "session.kill",
        args: "",
        summary: "Rollback & kill/reset active session",
    },
    CommandSpec {
        verb: "tx.begin",
        args: "",
        summary: "Begin MVCC transaction on active session",
    },
    CommandSpec {
        verb: "tx.commit",
        args: "",
        summary: "Commit active transaction",
    },
    CommandSpec {
        verb: "tx.rollback",
        args: "",
        summary: "Rollback active transaction",
    },
    CommandSpec {
        verb: "locks.demo",
        args: "",
        summary: "Run multi-writer row-level locking demo",
    },
    CommandSpec {
        verb: "mysql.start",
        args: "[port]",
        summary: "Start TCP MySQL v10 server (:3306)",
    },
    CommandSpec {
        verb: "mysql.stop",
        args: "",
        summary: "Stop TCP MySQL v10 server",
    },
    CommandSpec {
        verb: "mysql.toggle",
        args: "",
        summary: "Toggle TCP MySQL :3306 server on/off",
    },
    CommandSpec {
        verb: "mysql.selftest",
        args: "",
        summary: "Run live MySQL v10 TCP loopback self-test",
    },
    CommandSpec {
        verb: "db.save",
        args: "",
        summary: "Save SQLite3 B-tree .db & checkpoint WAL",
    },
    CommandSpec {
        verb: "wal.checkpoint",
        args: "",
        summary: "Checkpoint CRC32C WAL into SQLite3 .db",
    },
    CommandSpec {
        verb: "export.csv",
        args: "",
        summary: "Export active result set to CSV",
    },
    CommandSpec {
        verb: "export.sql",
        args: "",
        summary: "Export database SQL dump (.sql)",
    },
    CommandSpec {
        verb: "files.open",
        args: "[idx]",
        summary: "Open /home picker or open discovered file",
    },
    CommandSpec {
        verb: "files.rescan",
        args: "",
        summary: "Rescan /home for SQLite3 & CSV/TSV files",
    },
    CommandSpec {
        verb: "files.close",
        args: "",
        summary: "Close /home file picker overlay",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show TableDB command summary",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 JSON schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Show live DB, session, WAL, MySQL & log status",
    },
];

fn push_toggle_button(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    enabled: bool,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if enabled {
        st |= ST_ENABLED;
    }
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, rect, label, "");
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for TableDB.
pub fn schema_json(state: &TableDbState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("tabledb", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the deterministic, strictly bounded OS-native Semantic Control v3 tree for TableDB v1.0.0.
pub fn build_semantic_tree(state: &TableDbState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = &state.layout;
    let db = state.visible_db();

    // ── 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`) ───────
    let ctl_summary = format!(
        "tab={} conn#{} tbls={} rows={} locks={} mysql={}",
        state.mode.slug(),
        state.active_session_id,
        db.tables.len(),
        state.result.rows.len(),
        state.server.locks.locks.len(),
        if state.mysql_running { "ON" } else { "OFF" }
    );
    tree.app_control(lay.app_ctl_rect, "TableDB Control", &ctl_summary);

    // ── 1. Mode Tabs (10..14) ────────────────────────────────────────────────
    tree.tab(
        NODE_TAB_BROWSE,
        lay.tab_browse,
        "1. Browse Data",
        !state.file_picker_open && state.mode == ViewMode::BrowseData,
        false,
    );
    tree.tab(
        NODE_TAB_SQL,
        lay.tab_sql,
        "2. SQL Console",
        !state.file_picker_open && state.mode == ViewMode::ExecuteSql,
        false,
    );
    tree.tab(
        NODE_TAB_LOCKS,
        lay.tab_locks,
        "3. Locks & TX",
        !state.file_picker_open && state.mode == ViewMode::SessionsLocks,
        false,
    );
    tree.tab(
        NODE_TAB_MYSQL,
        lay.tab_mysql,
        "4. MySQL :3306",
        !state.file_picker_open && state.mode == ViewMode::MysqlServer,
        false,
    );
    tree.tab(
        NODE_TAB_SCHEMA,
        lay.tab_schema,
        "5. Schema/DB",
        !state.file_picker_open && state.mode == ViewMode::TableSchema,
        false,
    );

    let sess_badge = state
        .active_session()
        .map(|s| format!("Conn #{} {}", s.id, s.status_badge()))
        .unwrap_or_else(|| String::from("Conn #1"));
    let ws_summary = format!(
        "{sess_badge} | {} tbl | {} locks | {}",
        db.tables.len(),
        state.server.locks.locks.len(),
        if state.mysql_running {
            ":3306 ON"
        } else {
            ":3306 OFF"
        }
    );
    tree.label_val(
        NODE_WORKSPACE_BADGE,
        lay.workspace_badge,
        "Session & Engine",
        &ws_summary,
    );

    // ── 2. Toolbar Buttons (20..25) & Execution Status (90) ──────────────────
    tree.button(NODE_BTN_RUN_SQL, lay.btn_run_sql, "Run SQL", true, false);
    tree.button(
        NODE_BTN_ADD_ROW,
        lay.btn_add_row,
        "Add Row",
        !db.tables.is_empty(),
        false,
    );
    tree.button(NODE_BTN_SAVE_DB, lay.btn_save_db, "Save .db", true, false);
    tree.button(
        NODE_BTN_EXPORT_CSV,
        lay.btn_export_csv,
        "Export CSV",
        true,
        false,
    );
    push_toggle_button(
        &mut tree,
        NODE_BTN_OPEN_DB,
        lay.btn_open_db,
        "Open /home DB",
        true,
        state.file_picker_open,
    );
    tree.button(
        NODE_BTN_CLEAR_SQL,
        lay.btn_clear_sql,
        "Clear SQL",
        true,
        false,
    );
    tree.label_val(
        NODE_EXEC_STATUS,
        lay.exec_badge,
        "Execution Status",
        &state.exec_status,
    );

    // ── 3. Left Sidebar: Tables ScrollArea (35) & Items (30..34) ─────────────
    let vis_tables = db
        .tables
        .len()
        .saturating_sub(state.table_scroll)
        .min(VISIBLE_TABLES);
    let tbl_scroll_val = format!("{} tables (sel #{})", db.tables.len(), state.selected_table);
    tree.scrollarea(
        NODE_TABLES_LIST,
        lay.sidebar_tables_area,
        "Database Tables",
        &tbl_scroll_val,
    );
    for i in 0..vis_tables {
        let abs = state.table_scroll + i;
        let tbl = &db.tables[abs];
        let val = format!("{} rows, {} cols", tbl.rows.len(), tbl.columns.len());
        tree.list_item_in(
            NODE_TABLE_ITEM_BASE + i as u32,
            NODE_TABLES_LIST,
            lay.table_rows[i],
            &tbl.name,
            &val,
            abs == state.selected_table,
        );
    }

    // ── 4. Left Sidebar: Selected Table Columns (50..55) ─────────────────────
    if let Some(tbl) = state.active_table() {
        for (i, col) in tbl.columns.iter().take(VISIBLE_SIDE_COLS).enumerate() {
            let meta = if col.primary_key {
                format!("{} PK", col.short_type())
            } else {
                String::from(col.short_type())
            };
            tree.label_val(
                NODE_SIDE_COL_BASE + i as u32,
                lay.side_col_rows[i],
                &col.name,
                &meta,
            );
        }
    }

    // ── 5. Left Sidebar: Quick SQL Presets (40..44) ──────────────────────────
    for (i, preset) in SQL_PRESETS.iter().enumerate() {
        tree.button(
            NODE_PRESET_BASE + i as u32,
            lay.preset_btns[i],
            preset.label,
            true,
            false,
        );
    }

    // ── 6. Main Pane (File Picker or Active Tab) ─────────────────────────────
    if state.file_picker_open {
        tree.heading(
            NODE_FILE_PICKER_HDR,
            lay.file_hdr,
            "Open /home Database or CSV",
        );
        tree.button(
            NODE_BTN_FILE_RESCAN,
            lay.btn_file_rescan,
            "Rescan /home",
            true,
            false,
        );
        tree.button(
            NODE_BTN_FILE_CLOSE,
            lay.btn_file_close,
            "Back to Data",
            true,
            false,
        );
        let fp_val = format!("{} files", state.discovered_files.len());
        tree.scrollarea(
            NODE_MAIN_SCROLL,
            lay.file_rows_area,
            "Discovered Files",
            &fp_val,
        );
        for (i, f) in state
            .discovered_files
            .iter()
            .take(VISIBLE_FILES)
            .enumerate()
        {
            let val = format!(
                "{} | {} | {}",
                f.kind.badge(),
                crate::sql::format_bytes(f.size),
                f.path
            );
            tree.list_item_in(
                NODE_FILE_ITEM_BASE + i as u32,
                NODE_MAIN_SCROLL,
                lay.file_rows[i],
                &f.name,
                &val,
                false,
            );
        }
    } else {
        match state.mode {
            ViewMode::BrowseData => {
                tree.textbox(
                    NODE_INPUT_SQL,
                    lay.browse_sql_input,
                    "SQL Query Editor",
                    &state.sql_query,
                    state.focus == FocusTarget::SqlEditor,
                );
                let summary = format!(
                    "{} | {} cols | {} rows | MVCC v{}",
                    state
                        .active_table()
                        .map(|t| t.name.as_str())
                        .unwrap_or("Result"),
                    state.result.columns.len(),
                    state.result.rows.len(),
                    state.server.commit_version
                );
                tree.label_val(
                    NODE_GRID_SUMMARY,
                    lay.browse_summary,
                    "Grid Summary",
                    &summary,
                );
                tree.button(
                    NODE_BTN_DELETE_ROW,
                    lay.btn_delete_row,
                    "Delete Row",
                    state.can_delete_selected_row(),
                    false,
                );
                tree.button(
                    NODE_BTN_SCROLL_UP,
                    lay.browse_scroll_up,
                    "Scroll Up",
                    state.scroll_row > 0,
                    false,
                );
                tree.button(
                    NODE_BTN_SCROLL_DOWN,
                    lay.browse_scroll_down,
                    "Scroll Down",
                    state.scroll_row + BROWSE_VISIBLE_ROWS < state.result.rows.len(),
                    false,
                );
                let vis = state.visible_grid_row_count().min(BROWSE_VISIBLE_ROWS);
                let grid_val = if state.result.rows.is_empty() {
                    String::from("0 rows")
                } else {
                    format!(
                        "rows {}-{} of {} (sel #{})",
                        state.scroll_row + 1,
                        state.scroll_row + vis,
                        state.result.rows.len(),
                        state.selected_row + 1
                    )
                };
                tree.scrollarea(
                    NODE_MAIN_SCROLL,
                    lay.browse_rows_area,
                    "Data Grid",
                    &grid_val,
                );
                for i in 0..vis {
                    let abs = state.scroll_row + i;
                    let row = &state.result.rows[abs];
                    let row_text = format_row_summary(&state.result.columns, row);
                    tree.list_item_in(
                        NODE_GRID_ROW_BASE + i as u32,
                        NODE_MAIN_SCROLL,
                        lay.browse_rows[i],
                        &format!("Row {}", abs + 1),
                        &row_text,
                        abs == state.selected_row,
                    );
                }
            }
            ViewMode::ExecuteSql => {
                tree.textbox(
                    NODE_INPUT_SQL,
                    lay.sql_editor_box,
                    "MySQL/SQLite SQL Editor",
                    &state.sql_query,
                    state.focus == FocusTarget::SqlEditor,
                );
                let summary = format!(
                    "Conn #{} | {} cols | {} rows | {}",
                    state.active_session_id,
                    state.result.columns.len(),
                    state.result.rows.len(),
                    state.exec_status
                );
                tree.label_val(NODE_GRID_SUMMARY, lay.sql_summary, "Query Output", &summary);
                tree.button(
                    NODE_BTN_SCROLL_UP,
                    lay.sql_scroll_up,
                    "Scroll Up",
                    state.scroll_row > 0,
                    false,
                );
                tree.button(
                    NODE_BTN_SCROLL_DOWN,
                    lay.sql_scroll_down,
                    "Scroll Down",
                    state.scroll_row + SQL_VISIBLE_ROWS < state.result.rows.len(),
                    false,
                );
                let vis = state.visible_grid_row_count().min(SQL_VISIBLE_ROWS);
                let grid_val = if state.result.rows.is_empty() {
                    String::from("0 rows")
                } else {
                    format!(
                        "rows {}-{} of {}",
                        state.scroll_row + 1,
                        state.scroll_row + vis,
                        state.result.rows.len()
                    )
                };
                tree.scrollarea(
                    NODE_MAIN_SCROLL,
                    lay.sql_rows_area,
                    "SQL Result Grid",
                    &grid_val,
                );
                for i in 0..vis {
                    let abs = state.scroll_row + i;
                    let row = &state.result.rows[abs];
                    let row_text = format_row_summary(&state.result.columns, row);
                    tree.list_item_in(
                        NODE_GRID_ROW_BASE + i as u32,
                        NODE_MAIN_SCROLL,
                        lay.sql_rows[i],
                        &format!("Row {}", abs + 1),
                        &row_text,
                        abs == state.selected_row,
                    );
                }
            }
            ViewMode::SessionsLocks => {
                let in_tx = state.active_session().map(|s| s.in_tx()).unwrap_or(false);
                tree.button(
                    NODE_BTN_NEW_SESSION,
                    lay.btn_new_session,
                    "+ New Conn",
                    true,
                    false,
                );
                tree.button(NODE_BTN_BEGIN_TX, lay.btn_begin_tx, "BEGIN", !in_tx, false);
                tree.button(
                    NODE_BTN_COMMIT_TX,
                    lay.btn_commit_tx,
                    "COMMIT",
                    in_tx,
                    false,
                );
                tree.button(
                    NODE_BTN_ROLLBACK_TX,
                    lay.btn_rollback_tx,
                    "ROLLBACK",
                    in_tx,
                    false,
                );
                tree.button(
                    NODE_BTN_DEMO_LOCKS,
                    lay.btn_demo_locks,
                    "Demo Multi-Writer",
                    true,
                    false,
                );
                tree.button(
                    NODE_BTN_KILL_SESSION,
                    lay.btn_kill_session,
                    "Kill/Reset",
                    true,
                    false,
                );

                let sess_val = format!("{} sessions", state.server.sessions.len());
                tree.list(
                    NODE_MAIN_SCROLL,
                    lay.sessions_area,
                    "MVCC Sessions",
                    &sess_val,
                );
                for (i, s) in state
                    .server
                    .sessions
                    .iter()
                    .take(VISIBLE_SESSIONS)
                    .enumerate()
                {
                    let lock_n = state.server.locks.lock_count_for_session(s.id);
                    let wait = state
                        .server
                        .locks
                        .waiting_on(s.id)
                        .map(|w| format!("WAIT #{}", w.holder))
                        .unwrap_or_else(|| String::from(s.status_badge()));
                    let val = format!(
                        "{} | {} | {} | {} locks | {} q",
                        s.user,
                        s.client_kind.label(),
                        wait,
                        lock_n,
                        s.queries_run
                    );
                    tree.list_item_in(
                        NODE_SESSION_ROW_BASE + i as u32,
                        NODE_MAIN_SCROLL,
                        lay.session_rows[i],
                        &format!("Conn #{} ({})", s.id, s.name),
                        &val,
                        s.id == state.active_session_id,
                    );
                }

                for (i, l) in state
                    .server
                    .locks
                    .locks
                    .iter()
                    .take(VISIBLE_LOCKS)
                    .enumerate()
                {
                    let val = format!(
                        "Conn #{} | {} `{}`#{} | {} GRANTED",
                        l.session_id,
                        l.scope.kind_label(),
                        l.scope.table_name(),
                        l.scope.row_key(),
                        l.mode.long_label()
                    );
                    tree.label_val(
                        NODE_LOCK_ROW_BASE + i as u32,
                        lay.lock_rows[i],
                        &format!("Lock #{}", l.lock_id),
                        &val,
                    );
                }
            }
            ViewMode::MysqlServer => {
                push_toggle_button(
                    &mut tree,
                    NODE_BTN_TOGGLE_MYSQL,
                    lay.btn_toggle_mysql,
                    if state.mysql_running {
                        "Stop MySQL :3306"
                    } else {
                        "Start MySQL :3306"
                    },
                    true,
                    state.mysql_running,
                );
                tree.button(
                    NODE_BTN_MYSQL_SELFTEST,
                    lay.btn_mysql_selftest,
                    "Run Wire Self-Test",
                    true,
                    false,
                );
                let metrics = format!(
                    "{} | bind {} | tcp={} | rx={} tx={} | queries={}",
                    if state.mysql_running {
                        "ONLINE"
                    } else {
                        "STOPPED"
                    },
                    state.mysql_bind_addr,
                    state.mysql_tcp_clients,
                    state.mysql_packets_rx,
                    state.mysql_packets_tx,
                    state.mysql_queries
                );
                tree.label_val(
                    NODE_MYSQL_METRICS,
                    lay.mysql_metrics_card,
                    "MySQL v10 Server Telemetry",
                    &metrics,
                );
                let skip = state.mysql_logs.len().saturating_sub(VISIBLE_WIRE_LOGS);
                for (i, log) in state.mysql_logs.iter().skip(skip).enumerate() {
                    tree.label_val(
                        NODE_WIRE_LOG_BASE + i as u32,
                        lay.mysql_log_rows[i],
                        &format!("#{} {}", log.session_id, log.peer),
                        &log.summary,
                    );
                }
            }
            ViewMode::TableSchema => {
                if let Some(tbl) = state.active_table() {
                    let sum = format!(
                        "Table `{}` | {} columns | {} rows | {} indexes",
                        tbl.name,
                        tbl.columns.len(),
                        tbl.rows.len(),
                        db.indexes.len()
                    );
                    tree.label_val(
                        NODE_GRID_SUMMARY,
                        lay.schema_summary,
                        "Schema Summary",
                        &sum,
                    );
                    let cols_val = format!("{} columns", tbl.columns.len());
                    tree.list(
                        NODE_MAIN_SCROLL,
                        lay.schema_cols_area,
                        "Table Schema Columns",
                        &cols_val,
                    );
                    for (i, col) in tbl.columns.iter().take(SCHEMA_VISIBLE_COLS).enumerate() {
                        let val = format!("{} | {}", col.mysql_type_str(), col.constraints_label());
                        tree.list_item_in(
                            NODE_SCHEMA_COL_BASE + i as u32,
                            NODE_MAIN_SCROLL,
                            lay.schema_col_rows[i],
                            &col.name,
                            &val,
                            i == state.selected_schema_col,
                        );
                    }
                    tree.document(
                        NODE_SCHEMA_DDL,
                        lay.schema_ddl_box,
                        "SHOW CREATE TABLE",
                        &tbl.create_sql(),
                        false,
                    );
                }
                let sq_val = format!(
                    "DB: {} | WAL: {} frames ({} B, {} ckpts) | {}",
                    state.active_db_path,
                    state.server.wal.frames_since_checkpoint,
                    state.server.wal.total_wal_bytes,
                    state.server.wal.checkpoints_completed,
                    db.sqlite_meta
                        .as_ref()
                        .map(|m| m.summary_line())
                        .unwrap_or_else(|| String::from("SQLite3 B-Tree Writer Ready"))
                );
                tree.label_val(
                    NODE_SQLITE_INFO,
                    lay.sqlite_info_box,
                    "SQLite3 & WAL Status",
                    &sq_val,
                );
                tree.button(
                    NODE_BTN_CHECKPOINT_WAL,
                    lay.btn_checkpoint_wal,
                    "Checkpoint WAL",
                    true,
                    false,
                );
                tree.button(
                    NODE_BTN_EXPORT_SQL,
                    lay.btn_export_sql,
                    "Export .sql Dump",
                    true,
                    false,
                );
            }
        }
    }

    // ── 7. Bottom Status Bar (91) ────────────────────────────────────────────
    tree.label_val(NODE_STATUS_BAR, lay.status_bar, "Status", &state.status_msg);

    tree
}

/// Build a dispatch tree snapshot that automatically flags `NID_APP_CTL` or `NODE_INPUT_SQL`
/// with `ST_SECRET` if the incoming payload contains credentials/passwords so
/// `dispatch_semantic_act_logged` redacts them automatically.
pub fn build_semantic_tree_for_dispatch(
    state: &TableDbState,
    node_id: u32,
    arg_str: &str,
) -> SemanticTree {
    let base = build_semantic_tree(state);
    if !((node_id == NID_APP_CTL || node_id == NODE_INPUT_SQL) && is_sensitive_sql(arg_str)) {
        return base;
    }
    let mut masked = SemanticTree::new();
    for n in base.nodes() {
        let mut st = n.states;
        let val = if n.id == node_id {
            st |= ST_SECRET;
            ""
        } else {
            &n.value
        };
        masked.push_child(n.id, n.parent_id, n.role, st, n.rect, &n.label, val);
    }
    masked
}

fn format_row_summary(columns: &[String], row: &[crate::sql::Value]) -> String {
    let mut s = String::new();
    for (i, v) in row.iter().take(5).enumerate() {
        if i > 0 {
            s.push_str(" | ");
        }
        if let Some(c) = columns.get(i) {
            s.push_str(c);
            s.push('=');
        }
        s.push_str(&v.display());
    }
    s
}

/// Execute a declarative command verb on `NID_APP_CTL`.
pub fn handle_app_command(state: &mut TableDbState, raw: &str) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    let ts = state.clock_ms();
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "tab") {
        let t = parse_kv_arg(args, "tab").unwrap_or(args).trim();
        let mode = if t.eq_ignore_ascii_case("browse") || t == "1" {
            ViewMode::BrowseData
        } else if t.eq_ignore_ascii_case("sql") || t == "2" {
            ViewMode::ExecuteSql
        } else if t.eq_ignore_ascii_case("locks") || t.eq_ignore_ascii_case("tx") || t == "3" {
            ViewMode::SessionsLocks
        } else if t.eq_ignore_ascii_case("mysql") || t == "3306" || t == "4" {
            ViewMode::MysqlServer
        } else if t.eq_ignore_ascii_case("schema") || t.eq_ignore_ascii_case("db") || t == "5" {
            ViewMode::TableSchema
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.set_mode(mode);
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "tab", mode.slug(), "switched");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sql") || verb_eq(verb, "exec") || verb_eq(verb, "query") {
        let q = args.trim();
        if q.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_sql_query(q);
        let _ = state.run_sql_with_actor(0, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sql.set") {
        let q = args.trim();
        state.set_sql_query(q);
        let sensitive = is_sensitive_sql(q);
        state.set_status(
            StatusTone::Info,
            if sensitive {
                String::from("SQL query updated ([REDACTED]).")
            } else {
                format!("SQL query updated ({} bytes).", state.sql_query.len())
            },
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "sql.set",
            "editor",
            if sensitive { "[REDACTED]" } else { "updated" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sql.clear") || verb_eq(verb, "clear") {
        state.clear_sql();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "sql.clear", "editor", "cleared");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "preset") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= SQL_PRESETS.len() {
            return SemanticOutcome::Unsupported;
        }
        state.apply_preset(idx);
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "preset", SQL_PRESETS[idx].label, "applied");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "table.select") || verb_eq(verb, "table") {
        let a = parse_kv_arg(args, "name").unwrap_or(args).trim();
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Ok(idx) = a.parse::<usize>() {
            if idx >= state.visible_db().tables.len() {
                return SemanticOutcome::Unsupported;
            }
            state.select_table(idx);
            state
                .sem_log
                .log_cmd(ts, LogActor::Agent, 0, "table.select", &format!("#{idx}"), "selected");
            return SemanticOutcome::Ok;
        }
        if state.select_table_by_name(a) {
            state
                .sem_log
                .log_cmd(ts, LogActor::Agent, 0, "table.select", a, "selected");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "row.select") {
        let Ok(one_based) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if one_based == 0 || one_based > state.result.rows.len() {
            return SemanticOutcome::Unsupported;
        }
        state.selected_row = one_based - 1;
        state.ensure_selected_visible();
        state.set_status(
            StatusTone::Info,
            format!("Selected row {} of {}", one_based, state.result.rows.len()),
        );
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "row.select", &format!("#{one_based}"), "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "row.add") {
        let _ = state.add_quick_row();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "row.add", "table", "inserted");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "row.delete") {
        let _ = state.delete_selected_row();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "row.delete", "table", "deleted");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        let dir = parse_kv_arg(args, "dir").unwrap_or(args);
        if state.scroll_grid_dir(dir) {
            state
                .sem_log
                .log_cmd(ts, LogActor::Agent, 0, "scroll", "grid", dir.trim());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "session.new") {
        state.create_new_session();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "session.new",
            &format!("conn#{}", state.active_session_id),
            "opened",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "session.select") {
        let Ok(sid) = args.trim().parse::<u32>() else {
            return SemanticOutcome::Unsupported;
        };
        if state.server.session(sid).is_none() {
            return SemanticOutcome::Unsupported;
        }
        state.switch_session(sid);
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "session.select", &format!("conn#{sid}"), "active");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "session.kill") {
        state.kill_active_session();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "session.kill", "session", "killed/reset");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tx.begin") {
        state.begin_active_tx();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "tx.begin",
            &format!("conn#{}", state.active_session_id),
            "begun",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tx.commit") {
        state.commit_active_tx();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "tx.commit",
            &format!("conn#{}", state.active_session_id),
            "committed",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tx.rollback") {
        state.rollback_active_tx();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "tx.rollback",
            &format!("conn#{}", state.active_session_id),
            "rolled back",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "locks.demo") {
        state.run_concurrent_lock_demo();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "locks.demo", "mvcc", "demo active");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mysql.start") {
        let port = if args.trim().is_empty() {
            None
        } else {
            let p_str = parse_kv_arg(args, "port").unwrap_or(args).trim();
            match p_str.parse::<u16>() {
                Ok(p) if p > 0 => Some(p),
                _ => return SemanticOutcome::Unsupported,
            }
        };
        state.start_mysql_server(port);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "mysql.start",
            &format!(":{}", state.mysql_port),
            "requested",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mysql.stop") {
        state.stop_mysql_server();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "mysql.stop", ":3306", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mysql.toggle") {
        state.toggle_mysql_server();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "mysql.toggle", ":3306", "toggled");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mysql.selftest") {
        state.request_mysql_selftest();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "mysql.selftest", ":3306", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "db.save") || verb_eq(verb, "save") {
        state.request_save_db();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "db.save", &state.active_db_path.clone(), "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "wal.checkpoint") || verb_eq(verb, "checkpoint") {
        state.request_checkpoint_wal();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "wal.checkpoint", "wal", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.csv") {
        state.request_export_csv();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export.csv", "csv", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.sql") {
        state.request_export_sql();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export.sql", "sql", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "files.open") {
        let a = args.trim();
        if a.is_empty() {
            if !state.file_picker_open {
                state.toggle_file_picker();
            }
            state
                .sem_log
                .log_cmd(ts, LogActor::Agent, 0, "files.open", "/home", "picker opened");
            return SemanticOutcome::Ok;
        }
        let Ok(idx) = a.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= state.discovered_files.len() {
            return SemanticOutcome::Unsupported;
        }
        state.request_open_file(idx);
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "files.open", &format!("#{idx}"), "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "files.rescan") {
        state.request_rescan_files();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "files.rescan", "/home", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "files.close") {
        state.file_picker_open = false;
        state.set_status(StatusTone::Info, "Closed file picker.");
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "files.close", "/home", "closed");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        state.set_status(
            StatusTone::Info,
            format!(
                "TableDB commands ({}): tab, sql, table.select, row.*, session.*, tx.*, locks.demo, mysql.*, db.save, wal.checkpoint, export.*, files.*, schema, status",
                COMMANDS.len()
            ),
        );
        state
            .sem_log
            .log_state(ts, "cmd.help", "tabledb", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        state.set_status(
            StatusTone::Info,
            format!(
                "Schema v3: tabledb v{} ({} cmds, {} bytes JSON)",
                env!("CARGO_PKG_VERSION"),
                COMMANDS.len(),
                json.len()
            ),
        );
        state
            .sem_log
            .log_state(ts, "cmd.schema", "tabledb", &format!("{}B", json.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let db = state.visible_db();
        let tail = state.sem_log.summary_text();
        let msg = format!(
            "TableDB: tab={} conn#{} | {} tbls ({} rows) | WAL {}f | locks={} | mysql={} | log: {}",
            state.mode.slug(),
            state.active_session_id,
            db.tables.len(),
            db.total_rows(),
            state.server.wal.frames_since_checkpoint,
            state.server.locks.locks.len(),
            if state.mysql_running { "ON" } else { "OFF" },
            if tail.is_empty() { "clean" } else { &tail }
        );
        state.set_status(StatusTone::Info, msg);
        state
            .sem_log
            .log_state(ts, "cmd.status", "tabledb", "reported status");
        return SemanticOutcome::Ok;
    }

    let safe_verb = if is_sensitive_sql(raw) {
        "[REDACTED]"
    } else {
        verb
    };
    state.set_status(
        StatusTone::Warn,
        format!("Unknown command '{safe_verb}' (try 'help')"),
    );
    state
        .sem_log
        .log_error(ts, NID_APP_CTL, "cmd.unknown", safe_verb, "unknown command");
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants) cleanly into `TableDbState`.
pub fn handle_semantic_act(
    state: &mut TableDbState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match action {
        SemanticAction::Command(cmd) => {
            if node_id == NID_APP_CTL {
                handle_app_command(state, cmd)
            } else {
                SemanticOutcome::Unsupported
            }
        }
        SemanticAction::Focus => {
            if node_id == NID_APP_CTL {
                return SemanticOutcome::Ok;
            }
            if node_id == NODE_INPUT_SQL {
                state.focus = FocusTarget::SqlEditor;
                return SemanticOutcome::Ok;
            }
            if node_id == NODE_MAIN_SCROLL || node_id == NODE_TABLES_LIST {
                state.focus = FocusTarget::Grid;
                return SemanticOutcome::Ok;
            }
            if matches!(
                node_id,
                NODE_TAB_BROWSE
                    | NODE_TAB_SQL
                    | NODE_TAB_LOCKS
                    | NODE_TAB_MYSQL
                    | NODE_TAB_SCHEMA
                    | NODE_BTN_RUN_SQL
                    | NODE_BTN_ADD_ROW
                    | NODE_BTN_SAVE_DB
                    | NODE_BTN_EXPORT_CSV
                    | NODE_BTN_OPEN_DB
                    | NODE_BTN_CLEAR_SQL
                    | NODE_BTN_DELETE_ROW
                    | NODE_BTN_TOGGLE_MYSQL
                    | NODE_BTN_DEMO_LOCKS
                    | NODE_BTN_CHECKPOINT_WAL
                    | NODE_BTN_EXPORT_SQL
            ) {
                return SemanticOutcome::Ok;
            }
            SemanticOutcome::NotFound
        }
        SemanticAction::SetValue(text) => {
            if node_id == NID_APP_CTL {
                return handle_app_command(state, text);
            }
            if node_id == NODE_INPUT_SQL {
                state.focus = FocusTarget::SqlEditor;
                state.set_sql_query(text);
                let msg = if is_sensitive_sql(text) {
                    String::from("SQL query updated ([REDACTED]).")
                } else {
                    format!("SQL query updated ({} bytes).", state.sql_query.len())
                };
                state.set_status(StatusTone::Info, msg);
                return SemanticOutcome::Ok;
            }
            SemanticOutcome::Unsupported
        }
        SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => match node_id {
            NID_APP_CTL | NODE_MAIN_SCROLL => {
                if state.scroll_grid_dir(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            NODE_TABLES_LIST => {
                if state.scroll_tables_dir(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            id if (NODE_TABLE_ITEM_BASE..NODE_TABLE_ITEM_BASE + VISIBLE_TABLES as u32)
                .contains(&id) =>
            {
                if state.scroll_tables_dir(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            id if !state.file_picker_open
                && matches!(state.mode, ViewMode::BrowseData | ViewMode::ExecuteSql)
                && (NODE_GRID_ROW_BASE..NODE_GRID_ROW_BASE + BROWSE_VISIBLE_ROWS as u32)
                    .contains(&id) =>
            {
                if state.scroll_grid_dir(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => match node_id {
            NID_APP_CTL => handle_app_command(state, "status"),
            NODE_TAB_BROWSE => {
                state.activate_hit(Hit::TabMode(ViewMode::BrowseData));
                SemanticOutcome::Ok
            }
            NODE_TAB_SQL => {
                state.activate_hit(Hit::TabMode(ViewMode::ExecuteSql));
                SemanticOutcome::Ok
            }
            NODE_TAB_LOCKS => {
                state.activate_hit(Hit::TabMode(ViewMode::SessionsLocks));
                SemanticOutcome::Ok
            }
            NODE_TAB_MYSQL => {
                state.activate_hit(Hit::TabMode(ViewMode::MysqlServer));
                SemanticOutcome::Ok
            }
            NODE_TAB_SCHEMA => {
                state.activate_hit(Hit::TabMode(ViewMode::TableSchema));
                SemanticOutcome::Ok
            }
            NODE_BTN_RUN_SQL => {
                state.activate_hit(Hit::BtnRunSql);
                SemanticOutcome::Ok
            }
            NODE_BTN_ADD_ROW => {
                state.activate_hit(Hit::BtnAddRow);
                SemanticOutcome::Ok
            }
            NODE_BTN_SAVE_DB => {
                state.activate_hit(Hit::BtnSaveDb);
                SemanticOutcome::Ok
            }
            NODE_BTN_EXPORT_CSV => {
                state.activate_hit(Hit::BtnExportCsv);
                SemanticOutcome::Ok
            }
            NODE_BTN_OPEN_DB => {
                state.activate_hit(Hit::BtnOpenDb);
                SemanticOutcome::Ok
            }
            NODE_BTN_CLEAR_SQL => {
                state.activate_hit(Hit::BtnClearSql);
                SemanticOutcome::Ok
            }
            NODE_BTN_DELETE_ROW => {
                state.activate_hit(Hit::BtnDeleteRow);
                SemanticOutcome::Ok
            }
            NODE_BTN_SCROLL_UP => {
                state.activate_hit(Hit::BtnScrollUp);
                SemanticOutcome::Ok
            }
            NODE_BTN_SCROLL_DOWN => {
                state.activate_hit(Hit::BtnScrollDown);
                SemanticOutcome::Ok
            }
            NODE_BTN_FILE_RESCAN => {
                state.activate_hit(Hit::BtnFileRescan);
                SemanticOutcome::Ok
            }
            NODE_BTN_FILE_CLOSE => {
                state.activate_hit(Hit::BtnFileClose);
                SemanticOutcome::Ok
            }
            NODE_BTN_NEW_SESSION => {
                state.activate_hit(Hit::BtnNewSession);
                SemanticOutcome::Ok
            }
            NODE_BTN_BEGIN_TX => {
                state.activate_hit(Hit::BtnBeginTx);
                SemanticOutcome::Ok
            }
            NODE_BTN_COMMIT_TX => {
                state.activate_hit(Hit::BtnCommitTx);
                SemanticOutcome::Ok
            }
            NODE_BTN_ROLLBACK_TX => {
                state.activate_hit(Hit::BtnRollbackTx);
                SemanticOutcome::Ok
            }
            NODE_BTN_DEMO_LOCKS => {
                state.activate_hit(Hit::BtnDemoLocks);
                SemanticOutcome::Ok
            }
            NODE_BTN_KILL_SESSION => {
                state.activate_hit(Hit::BtnKillSession);
                SemanticOutcome::Ok
            }
            NODE_BTN_TOGGLE_MYSQL => {
                state.activate_hit(Hit::BtnToggleMysql);
                SemanticOutcome::Ok
            }
            NODE_BTN_MYSQL_SELFTEST => {
                state.activate_hit(Hit::BtnMysqlSelfTest);
                SemanticOutcome::Ok
            }
            NODE_BTN_CHECKPOINT_WAL => {
                state.activate_hit(Hit::BtnCheckpointWal);
                SemanticOutcome::Ok
            }
            NODE_BTN_EXPORT_SQL => {
                state.activate_hit(Hit::BtnExportSql);
                SemanticOutcome::Ok
            }
            NODE_INPUT_SQL => {
                state.activate_hit(Hit::SqlInput);
                SemanticOutcome::Ok
            }
            NODE_TABLES_LIST | NODE_MAIN_SCROLL => SemanticOutcome::Ok,
            id if (NODE_TABLE_ITEM_BASE..NODE_TABLE_ITEM_BASE + VISIBLE_TABLES as u32)
                .contains(&id) =>
            {
                state.activate_hit(Hit::TableItem((id - NODE_TABLE_ITEM_BASE) as usize));
                SemanticOutcome::Ok
            }
            id if (NODE_PRESET_BASE..NODE_PRESET_BASE + SQL_PRESETS.len() as u32).contains(&id) => {
                state.activate_hit(Hit::PresetBtn((id - NODE_PRESET_BASE) as usize));
                SemanticOutcome::Ok
            }
            id if state.file_picker_open
                && (NODE_FILE_ITEM_BASE..NODE_FILE_ITEM_BASE + VISIBLE_FILES as u32)
                    .contains(&id) =>
            {
                state.activate_hit(Hit::FileItem((id - NODE_FILE_ITEM_BASE) as usize));
                SemanticOutcome::Ok
            }
            id if !state.file_picker_open
                && state.mode == ViewMode::SessionsLocks
                && (NODE_SESSION_ROW_BASE..NODE_SESSION_ROW_BASE + VISIBLE_SESSIONS as u32)
                    .contains(&id) =>
            {
                state.activate_hit(Hit::SessionRow((id - NODE_SESSION_ROW_BASE) as usize));
                SemanticOutcome::Ok
            }
            id if !state.file_picker_open
                && state.mode == ViewMode::TableSchema
                && (NODE_SCHEMA_COL_BASE..NODE_SCHEMA_COL_BASE + SCHEMA_VISIBLE_COLS as u32)
                    .contains(&id) =>
            {
                state.activate_hit(Hit::SchemaColRow((id - NODE_SCHEMA_COL_BASE) as usize));
                SemanticOutcome::Ok
            }
            id if !state.file_picker_open
                && matches!(state.mode, ViewMode::BrowseData | ViewMode::ExecuteSql)
                && (NODE_GRID_ROW_BASE..NODE_GRID_ROW_BASE + BROWSE_VISIBLE_ROWS as u32)
                    .contains(&id) =>
            {
                state.activate_hit(Hit::GridRow((id - NODE_GRID_ROW_BASE) as usize));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::NotFound,
        },
    }
}
