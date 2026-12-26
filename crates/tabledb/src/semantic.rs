//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for TableDB v1.0.0.
//! Covers all 5 tabs (Browse Data, SQL Console, Locks & TX, MySQL :3306, Schema/DB) plus the
//! `/home` File Picker overlay, staying strictly bounded (`<= 48` nodes, well below `MAX_NODES = 96`).

#![deny(clippy::float_arithmetic)]

use crate::{
    engine::{TableDbState, SQL_PRESETS},
    layout::{
        FocusTarget, Hit, ViewMode, BROWSE_VISIBLE_ROWS, SCHEMA_VISIBLE_COLS, SQL_VISIBLE_ROWS,
        VISIBLE_FILES, VISIBLE_LOCKS, VISIBLE_SESSIONS, VISIBLE_SIDE_COLS, VISIBLE_TABLES,
        VISIBLE_WIRE_LOGS,
    },
};
use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

// 10..14 : Mode Tabs (5 tabs)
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

// 30..34 : Sidebar Table List Items (up to 5)
pub const NODE_TABLE_ITEM_BASE: u32 = 30;

// 40..44 : Sidebar Quick SQL Preset Buttons (5 presets)
pub const NODE_PRESET_BASE: u32 = 40;

// 50..55 : Sidebar Schema Column Labels (up to 6)
pub const NODE_SIDE_COL_BASE: u32 = 50;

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

// 15..18, 36..39 : Sessions & Locks Tab Controls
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

/// Build the deterministic, strictly bounded OS-native Semantic UI tree for TableDB v1.0.0.
pub fn build_semantic_tree(state: &TableDbState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = &state.layout;
    let db = state.visible_db();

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
        if state.mysql_running { ":3306 ON" } else { ":3306 OFF" }
    );
    tree.label_val(NODE_WORKSPACE_BADGE, lay.workspace_badge, "Session & Engine", &ws_summary);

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
    tree.button(NODE_BTN_EXPORT_CSV, lay.btn_export_csv, "Export CSV", true, false);
    tree.button(
        NODE_BTN_OPEN_DB,
        lay.btn_open_db,
        "Open /home DB",
        true,
        state.file_picker_open,
    );
    tree.button(NODE_BTN_CLEAR_SQL, lay.btn_clear_sql, "Clear SQL", true, false);
    tree.label_val(
        NODE_EXEC_STATUS,
        lay.exec_badge,
        "Execution Status",
        &state.exec_status,
    );

    // ── 3. Left Sidebar: Tables (30..34) ─────────────────────────────────────
    let vis_tables = db
        .tables
        .len()
        .saturating_sub(state.table_scroll)
        .min(VISIBLE_TABLES);
    for i in 0..vis_tables {
        let abs = state.table_scroll + i;
        let tbl = &db.tables[abs];
        let val = format!("{} rows, {} cols", tbl.rows.len(), tbl.columns.len());
        tree.list_item(
            NODE_TABLE_ITEM_BASE + i as u32,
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
        tree.heading(NODE_FILE_PICKER_HDR, lay.file_hdr, "Open /home Database or CSV");
        tree.button(NODE_BTN_FILE_RESCAN, lay.btn_file_rescan, "Rescan /home", true, false);
        tree.button(NODE_BTN_FILE_CLOSE, lay.btn_file_close, "Back to Data", true, false);
        for (i, f) in state.discovered_files.iter().take(VISIBLE_FILES).enumerate() {
            let val = format!(
                "{} | {} | {}",
                f.kind.badge(),
                crate::sql::format_bytes(f.size),
                f.path
            );
            tree.list_item(
                NODE_FILE_ITEM_BASE + i as u32,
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
                tree.label_val(NODE_GRID_SUMMARY, lay.browse_summary, "Grid Summary", &summary);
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
                for i in 0..vis {
                    let abs = state.scroll_row + i;
                    let row = &state.result.rows[abs];
                    let row_text = format_row_summary(&state.result.columns, row);
                    tree.list_item(
                        NODE_GRID_ROW_BASE + i as u32,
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
                for i in 0..vis {
                    let abs = state.scroll_row + i;
                    let row = &state.result.rows[abs];
                    let row_text = format_row_summary(&state.result.columns, row);
                    tree.list_item(
                        NODE_GRID_ROW_BASE + i as u32,
                        lay.sql_rows[i],
                        &format!("Row {}", abs + 1),
                        &row_text,
                        abs == state.selected_row,
                    );
                }
            }
            ViewMode::SessionsLocks => {
                let in_tx = state.active_session().map(|s| s.in_tx()).unwrap_or(false);
                tree.button(NODE_BTN_NEW_SESSION, lay.btn_new_session, "+ New Conn", true, false);
                tree.button(NODE_BTN_BEGIN_TX, lay.btn_begin_tx, "BEGIN", !in_tx, false);
                tree.button(NODE_BTN_COMMIT_TX, lay.btn_commit_tx, "COMMIT", in_tx, false);
                tree.button(NODE_BTN_ROLLBACK_TX, lay.btn_rollback_tx, "ROLLBACK", in_tx, false);
                tree.button(
                    NODE_BTN_DEMO_LOCKS,
                    lay.btn_demo_locks,
                    "Demo Multi-Writer",
                    true,
                    false,
                );
                tree.button(NODE_BTN_KILL_SESSION, lay.btn_kill_session, "Kill/Reset", true, false);

                for (i, s) in state.server.sessions.iter().take(VISIBLE_SESSIONS).enumerate() {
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
                    tree.list_item(
                        NODE_SESSION_ROW_BASE + i as u32,
                        lay.session_rows[i],
                        &format!("Conn #{} ({})", s.id, s.name),
                        &val,
                        s.id == state.active_session_id,
                    );
                }

                for (i, l) in state.server.locks.locks.iter().take(VISIBLE_LOCKS).enumerate() {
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
                tree.button(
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
                    if state.mysql_running { "ONLINE" } else { "STOPPED" },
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
                    tree.label_val(NODE_GRID_SUMMARY, lay.schema_summary, "Schema Summary", &sum);
                    for (i, col) in tbl.columns.iter().take(SCHEMA_VISIBLE_COLS).enumerate() {
                        let val = format!("{} | {}", col.mysql_type_str(), col.constraints_label());
                        tree.list_item(
                            NODE_SCHEMA_COL_BASE + i as u32,
                            lay.schema_col_rows[i],
                            &col.name,
                            &val,
                            i == state.selected_schema_col,
                        );
                    }
                    tree.document(NODE_SCHEMA_DDL, lay.schema_ddl_box, "SHOW CREATE TABLE", &tbl.create_sql(), false);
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
                tree.label_val(NODE_SQLITE_INFO, lay.sqlite_info_box, "SQLite3 & WAL Status", &sq_val);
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

/// Dispatch an incoming `OP_SEMANTIC_ACT` command cleanly into `TableDbState`.
pub fn handle_semantic_act(
    state: &mut TableDbState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match action {
        SemanticAction::Focus => {
            if node_id == NODE_INPUT_SQL {
                state.focus = FocusTarget::SqlEditor;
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
            ) {
                return SemanticOutcome::Ok;
            }
            SemanticOutcome::NotFound
        }
        SemanticAction::SetValue(text) => {
            if node_id == NODE_INPUT_SQL {
                state.focus = FocusTarget::SqlEditor;
                state.set_sql_query(text);
                state.set_status(
                    crate::engine::StatusTone::Info,
                    format!("SQL query updated ({} bytes).", state.sql_query.len()),
                );
                return SemanticOutcome::Ok;
            }
            SemanticOutcome::Unsupported
        }
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => match node_id {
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
