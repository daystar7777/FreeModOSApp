//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for TableDB SQL Studio.
//! Compiles and unit-tests on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use crate::{
    engine::{TableDbState, SQL_PRESETS},
    layout::{
        FocusTarget, Hit, ViewMode, BROWSE_VISIBLE_ROWS, SCHEMA_VISIBLE_COLS, SQL_VISIBLE_ROWS,
        VISIBLE_FILES, VISIBLE_SIDE_COLS, VISIBLE_TABLES,
    },
};
use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

// Stable Semantic Node IDs (strictly unique, <= MAX_NODES = 96):
// 10..19 : Mode Tabs
pub const NODE_TAB_BROWSE: u32 = 10;
pub const NODE_TAB_SQL: u32 = 11;
pub const NODE_TAB_SCHEMA: u32 = 12;

// 20..29 : Toolbar & View Actions
pub const NODE_BTN_RUN_SQL: u32 = 20;
pub const NODE_BTN_ADD_ROW: u32 = 21;
pub const NODE_BTN_EXPORT_CSV: u32 = 22;
pub const NODE_BTN_OPEN_DB: u32 = 23;
pub const NODE_BTN_CLEAR_SQL: u32 = 24;
pub const NODE_BTN_DELETE_ROW: u32 = 25;
pub const NODE_BTN_SCROLL_UP: u32 = 26;
pub const NODE_BTN_SCROLL_DOWN: u32 = 27;
pub const NODE_BTN_FILE_RESCAN: u32 = 28;
pub const NODE_BTN_FILE_CLOSE: u32 = 29;

// 30..39 : Sidebar Table List Items (up to VISIBLE_TABLES = 5)
pub const NODE_TABLE_ITEM_BASE: u32 = 30;

// 40..49 : Sidebar Quick SQL Preset Buttons (4 presets)
pub const NODE_PRESET_BASE: u32 = 40;

// 50..59 : Sidebar Schema Inspector Column Labels (up to VISIBLE_SIDE_COLS = 7)
pub const NODE_SIDE_COL_BASE: u32 = 50;

// 60..69 : SQL Editor Input & Main Summary Panels
pub const NODE_INPUT_SQL: u32 = 60;
pub const NODE_WORKSPACE_BADGE: u32 = 61;
pub const NODE_GRID_SUMMARY: u32 = 62;
pub const NODE_SCHEMA_DDL: u32 = 63;
pub const NODE_SQLITE_INFO: u32 = 64;
pub const NODE_FILE_PICKER_HDR: u32 = 65;

// 70..84 : Dynamic Main Pane Items (Grid Rows, Schema Columns, or Discovered Files)
pub const NODE_GRID_ROW_BASE: u32 = 70; // 70..=81 (up to 12 visible rows)
pub const NODE_SCHEMA_COL_BASE: u32 = 70; // 70..=76 (Table Schema mode only, up to 7 cols)
pub const NODE_FILE_ITEM_BASE: u32 = 70; // 70..=78 (File Picker overlay only)

// 90..95 : Status & Execution Readouts
pub const NODE_EXEC_STATUS: u32 = 90;
pub const NODE_STATUS_BAR: u32 = 91;

/// Build the deterministic, strictly bounded OS-native Semantic UI tree for TableDB.
pub fn build_semantic_tree(state: &TableDbState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = &state.layout;

    // ── 1. Mode Tabs (10..12) ────────────────────────────────────────────────
    tree.tab(
        NODE_TAB_BROWSE,
        lay.tab_browse,
        "Browse Data",
        !state.file_picker_open && state.mode == ViewMode::BrowseData,
        false,
    );
    tree.tab(
        NODE_TAB_SQL,
        lay.tab_sql,
        "Execute SQL",
        !state.file_picker_open && state.mode == ViewMode::ExecuteSql,
        false,
    );
    tree.tab(
        NODE_TAB_SCHEMA,
        lay.tab_schema,
        "Table Schema",
        !state.file_picker_open && state.mode == ViewMode::TableSchema,
        false,
    );

    let ws_summary = format!(
        "{} · {} tables · {} rows",
        state.db.source_label,
        state.db.tables.len(),
        state.db.total_rows()
    );
    tree.label_val(NODE_WORKSPACE_BADGE, lay.workspace_badge, "Workspace", &ws_summary);

    // ── 2. Toolbar Buttons (20..24) & Execution Status (90) ──────────────────
    tree.button(NODE_BTN_RUN_SQL, lay.btn_run_sql, "Run SQL", true, false);
    tree.button(
        NODE_BTN_ADD_ROW,
        lay.btn_add_row,
        "Add Row",
        !state.db.tables.is_empty(),
        false,
    );
    tree.button(NODE_BTN_EXPORT_CSV, lay.btn_export_csv, "Export CSV", true, false);
    tree.button(
        NODE_BTN_OPEN_DB,
        lay.btn_open_db,
        "Open /home DB",
        true,
        state.file_picker_open,
    );
    tree.button(NODE_BTN_CLEAR_SQL, lay.btn_clear_sql, "Clear Query", true, false);
    tree.label_val(
        NODE_EXEC_STATUS,
        lay.exec_badge,
        "Execution Status",
        &state.exec_status,
    );

    // ── 3. Left Sidebar: Tables (30..34) ─────────────────────────────────────
    let vis_tables = state
        .db
        .tables
        .len()
        .saturating_sub(state.table_scroll)
        .min(VISIBLE_TABLES);
    for i in 0..vis_tables {
        let abs = state.table_scroll + i;
        let tbl = &state.db.tables[abs];
        let val = format!("{} rows, {} cols", tbl.rows.len(), tbl.columns.len());
        tree.list_item(
            NODE_TABLE_ITEM_BASE + i as u32,
            lay.table_rows[i],
            &tbl.name,
            &val,
            abs == state.selected_table,
        );
    }

    // ── 4. Left Sidebar: Selected Table Column Schema (50..55) ───────────────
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

    // ── 5. Left Sidebar: Quick SQL Presets (40..43) ──────────────────────────
    for (i, preset) in SQL_PRESETS.iter().enumerate() {
        tree.button(
            NODE_PRESET_BASE + i as u32,
            lay.preset_btns[i],
            preset.label,
            true,
            false,
        );
    }

    // ── 6. Main Pane (File Picker, Browse Data, Execute SQL, or Schema) ──────
    if state.file_picker_open {
        tree.heading(NODE_FILE_PICKER_HDR, lay.file_hdr, "Open /home Database or CSV");
        tree.button(NODE_BTN_FILE_RESCAN, lay.btn_file_rescan, "Rescan /home", true, false);
        tree.button(NODE_BTN_FILE_CLOSE, lay.btn_file_close, "Back to Data", true, false);
        for (i, f) in state.discovered_files.iter().take(VISIBLE_FILES).enumerate() {
            let val = format!("{} | {} | {}", f.kind.badge(), crate::sql::format_bytes(f.size), f.path);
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
                    "{} · {} cols · {} rows",
                    state
                        .active_table()
                        .map(|t| t.name.as_str())
                        .unwrap_or("Result"),
                    state.result.columns.len(),
                    state.result.rows.len()
                );
                tree.panel(NODE_GRID_SUMMARY, lay.browse_summary, "Result Grid Summary", &summary);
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
                    let row_label = format!("Row {}", abs + 1);
                    let row_val = state.format_row_summary(abs);
                    tree.list_item(
                        NODE_GRID_ROW_BASE + i as u32,
                        lay.browse_rows[i],
                        &row_label,
                        &row_val,
                        abs == state.selected_row,
                    );
                }
            }
            ViewMode::ExecuteSql => {
                tree.textbox(
                    NODE_INPUT_SQL,
                    lay.sql_editor_box,
                    "SQL Query Editor",
                    &state.sql_query,
                    state.focus == FocusTarget::SqlEditor,
                );
                let summary = format!(
                    "{} cols · {} rows · {}",
                    state.result.columns.len(),
                    state.result.rows.len(),
                    state.exec_status
                );
                tree.panel(NODE_GRID_SUMMARY, lay.sql_summary, "Query Result Summary", &summary);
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
                    let row_label = format!("Row {}", abs + 1);
                    let row_val = state.format_row_summary(abs);
                    tree.list_item(
                        NODE_GRID_ROW_BASE + i as u32,
                        lay.sql_rows[i],
                        &row_label,
                        &row_val,
                        abs == state.selected_row,
                    );
                }
            }
            ViewMode::TableSchema => {
                if let Some(tbl) = state.active_table() {
                    let summary = format!(
                        "Table {} · {} columns · {} rows",
                        tbl.name,
                        tbl.columns.len(),
                        tbl.rows.len()
                    );
                    tree.panel(NODE_GRID_SUMMARY, lay.schema_summary, "Table Schema Summary", &summary);
                    for (i, col) in tbl.columns.iter().take(SCHEMA_VISIBLE_COLS).enumerate() {
                        let val = format!("{} | {}", col.col_type, col.constraints_label());
                        tree.list_item(
                            NODE_SCHEMA_COL_BASE + i as u32,
                            lay.schema_col_rows[i],
                            &col.name,
                            &val,
                            i == state.selected_schema_col,
                        );
                    }
                    tree.document(
                        NODE_SCHEMA_DDL,
                        lay.schema_ddl_box,
                        "CREATE TABLE DDL",
                        &tbl.create_sql(),
                        false,
                    );
                }
                let sqlite_val = match &state.db.sqlite_meta {
                    Some(meta) => meta.summary_line(),
                    None => String::from("In-memory workspace (use Open /home DB to inspect .db/.sqlite)"),
                };
                tree.panel(
                    NODE_SQLITE_INFO,
                    lay.sqlite_info_box,
                    "SQLite3 Header Inspector",
                    &sqlite_val,
                );
            }
        }
    }

    // ── 7. Bottom Status Bar (91) ────────────────────────────────────────────
    tree.label_val(NODE_STATUS_BAR, lay.status_left, "Status", &state.status_msg);

    tree
}

/// Handle a direct OS-native `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `SetValue`, `Focus`).
pub fn handle_semantic_act(
    state: &mut TableDbState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NODE_TAB_BROWSE => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.set_mode(ViewMode::BrowseData);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_SQL => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.set_mode(ViewMode::ExecuteSql);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_SCHEMA => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.set_mode(ViewMode::TableSchema);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_RUN_SQL => match action {
            SemanticAction::Invoke => {
                let _ = state.handle_hit(Hit::BtnRunSql, 0);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusTarget::SqlEditor;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_ADD_ROW => match action {
            SemanticAction::Invoke => {
                if state.handle_hit(Hit::BtnAddRow, 0) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_EXPORT_CSV => match action {
            SemanticAction::Invoke => {
                let _ = state.handle_hit(Hit::BtnExportCsv, 0);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_OPEN_DB => match action {
            SemanticAction::Invoke => {
                let _ = state.handle_hit(Hit::BtnOpenDb, 0);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_CLEAR_SQL => match action {
            SemanticAction::Invoke => {
                let _ = state.handle_hit(Hit::BtnClearSql, 0);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_DELETE_ROW => {
            if state.file_picker_open || state.mode != ViewMode::BrowseData {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    if state.delete_selected_row() {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_SCROLL_UP => {
            if state.file_picker_open || state.mode == ViewMode::TableSchema {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.scroll_grid(-3);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_SCROLL_DOWN => {
            if state.file_picker_open || state.mode == ViewMode::TableSchema {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.scroll_grid(3);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_FILE_RESCAN => {
            if !state.file_picker_open {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    let _ = state.handle_hit(Hit::BtnFileRescan, 0);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_FILE_CLOSE => {
            if !state.file_picker_open {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    let _ = state.handle_hit(Hit::BtnFileClose, 0);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_INPUT_SQL => {
            if state.file_picker_open || state.mode == ViewMode::TableSchema {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::SetValue(text) => {
                    state.set_sql_query(text);
                    state.focus = FocusTarget::SqlEditor;
                    state.set_status(
                        crate::engine::StatusTone::Info,
                        "Updated SQL query via semantic action.",
                    );
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusTarget::SqlEditor;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NODE_TABLE_ITEM_BASE..NODE_TABLE_ITEM_BASE + VISIBLE_TABLES as u32).contains(&id) => {
            let idx = (id - NODE_TABLE_ITEM_BASE) as usize;
            let abs = state.table_scroll + idx;
            if abs >= state.db.tables.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.select_table(abs);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => {
                    state.select_table(abs);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NODE_PRESET_BASE..NODE_PRESET_BASE + SQL_PRESETS.len() as u32).contains(&id) => {
            let idx = (id - NODE_PRESET_BASE) as usize;
            match action {
                SemanticAction::Invoke => {
                    let _ = state.apply_preset(idx, 0);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NODE_GRID_ROW_BASE..NODE_GRID_ROW_BASE + BROWSE_VISIBLE_ROWS as u32).contains(&id) => {
            let idx = (id - NODE_GRID_ROW_BASE) as usize;
            if state.file_picker_open {
                if idx >= state.discovered_files.len().min(VISIBLE_FILES) {
                    return SemanticOutcome::NotFound;
                }
                match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        let _ = state.handle_hit(Hit::FileItem(idx), 0);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Focus => SemanticOutcome::Ok,
                    _ => SemanticOutcome::Unsupported,
                }
            } else if state.mode == ViewMode::TableSchema {
                let col_count = state
                    .active_table()
                    .map(|t| t.columns.len().min(SCHEMA_VISIBLE_COLS))
                    .unwrap_or(0);
                if idx >= col_count {
                    return SemanticOutcome::NotFound;
                }
                match action {
                    SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                        let _ = state.handle_hit(Hit::SchemaColRow(idx), 0);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                }
            } else {
                let vis = state.visible_grid_row_count();
                if idx >= vis {
                    return SemanticOutcome::NotFound;
                }
                match action {
                    SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                        let _ = state.handle_hit(Hit::GridRow(idx), 0);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                }
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine::{AppEffect, DiscoveredFile, DiscoveredKind},
        layout::{WIN_H, WIN_W},
    };
    use app_semantic::{Role, ST_FOCUSED, ST_SECRET, ST_SELECTED};

    #[test]
    fn semantic_tree_valid_in_all_modes_and_file_picker() {
        let files = vec![
            DiscoveredFile {
                name: String::from("sample.db"),
                path: String::from("/home/.appdata/tabledb/sample.db"),
                size: 12288,
                kind: DiscoveredKind::Sqlite3,
            },
            DiscoveredFile {
                name: String::from("export.csv"),
                path: String::from("/home/.appdata/tabledb/export.csv"),
                size: 640,
                kind: DiscoveredKind::Csv,
            },
        ];
        let mut st = TableDbState::new(files);

        for mode in ViewMode::ALL {
            st.set_mode(mode);
            let tree = build_semantic_tree(&st);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            assert!(tree.len() >= 18);
            for n in tree.nodes() {
                assert_eq!(n.states & ST_SECRET, 0);
                assert_ne!(n.role, Role::Password);
            }
        }

        // File picker view also strictly valid
        st.open_file_picker();
        let fp_tree = build_semantic_tree(&st);
        fp_tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(fp_tree.find(NODE_FILE_ITEM_BASE).is_some());
        assert!(fp_tree.find(NODE_BTN_FILE_RESCAN).is_some());
    }

    #[test]
    fn semantic_set_value_and_run_sql_updates_grid_and_status() {
        let mut st = TableDbState::new(Vec::new());
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_SQL, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.mode, ViewMode::ExecuteSql);

        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_INPUT_SQL,
                SemanticAction::SetValue("SELECT name, rating FROM apps WHERE rating >= 4.8 ORDER BY rating DESC"),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_RUN_SQL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.result.rows.len(), 3);
        let tree = build_semantic_tree(&st);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        let input = tree.find(NODE_INPUT_SQL).unwrap();
        assert_ne!(input.states & ST_FOCUSED, 0);
        assert!(tree.find(NODE_EXEC_STATUS).unwrap().value.contains("3 rows"));
        assert!(tree.find(NODE_GRID_ROW_BASE).unwrap().value.contains("TableDB"));
    }

    #[test]
    fn semantic_table_selection_presets_and_effects() {
        let mut st = TableDbState::new(Vec::new());
        // Select 'tasks' (index 1)
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TABLE_ITEM_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_table, 1);
        let tree = build_semantic_tree(&st);
        assert_ne!(tree.find(NODE_TABLE_ITEM_BASE + 1).unwrap().states & ST_SELECTED, 0);

        // Invoke preset "Group Stats" (index 2)
        assert_eq!(
            handle_semantic_act(&mut st, NODE_PRESET_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.mode, ViewMode::ExecuteSql);
        assert!(st.result.columns.iter().any(|c| c == "avg_rating"));

        // Invoke Export CSV -> queues AppEffect::ExportCsv
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_EXPORT_CSV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.take_effect(), Some(AppEffect::ExportCsv));

        // Select row 2 in result grid
        assert_eq!(
            handle_semantic_act(&mut st, NODE_GRID_ROW_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_row, 1);
    }

    #[test]
    fn semantic_unknown_nodes_and_unsupported_actions_are_safe() {
        let mut st = TableDbState::new(Vec::new());
        assert_eq!(
            handle_semantic_act(&mut st, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_RUN_SQL, SemanticAction::SetValue("x")),
            SemanticOutcome::Unsupported
        );
        // Switching to TableSchema hides SQL input -> NotFound
        st.set_mode(ViewMode::TableSchema);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INPUT_SQL, SemanticAction::Focus),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn semantic_tree_fingerprint_changes_on_state_mutations() {
        let mut st = TableDbState::new(Vec::new());
        let h1 = build_semantic_tree(&st).fingerprint();
        let _ = handle_semantic_act(&mut st, NODE_BTN_ADD_ROW, SemanticAction::Invoke);
        let h2 = build_semantic_tree(&st).fingerprint();
        assert_ne!(h1, h2);
        let _ = handle_semantic_act(&mut st, NODE_TAB_SCHEMA, SemanticAction::Select);
        let h3 = build_semantic_tree(&st).fingerprint();
        assert_ne!(h2, h3);

        // Verify initial launch semantic tree exact node count (apps exposes all 7 columns)
        let fresh = TableDbState::new(Vec::new());
        let initial_tree = build_semantic_tree(&fresh);
        initial_tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(initial_tree.len(), 38);
    }
}
