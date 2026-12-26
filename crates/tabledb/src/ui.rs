//! Zero-float, theme-aware native `uitk` renderer for TableDB v1.0.0 (`960x620`, 5 tabs).
//! Tabs: 1. Browse Data | 2. SQL Console | 3. Locks & TX | 4. MySQL :3306 | 5. Schema/DB.

#![cfg(target_os = "none")]
#![deny(clippy::float_arithmetic)]

use crate::{
    engine::{DiscoveredKind, StatusTone, TableDbState, APPDATA_DIR, SQL_PRESETS},
    layout::{
        FocusTarget, Hit, ViewMode, BROWSE_VISIBLE_ROWS, SCHEMA_VISIBLE_COLS, SQL_VISIBLE_ROWS,
        VISIBLE_FILES, VISIBLE_LOCKS, VISIBLE_SESSIONS, VISIBLE_SIDE_COLS, VISIBLE_TABLES,
        VISIBLE_WIRE_LOGS,
    },
    mvcc::LockMode,
    sql::{format_bytes, Value, SERVER_VERSION},
};
use alloc::{format, string::String, vec::Vec};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{desktop_theme, fonts, fonts::Weight, widgets};

pub struct RenderOverlay {
    pub window_active: bool,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
}

struct Palette {
    bg: Color,
    panel: Color,
    raised: Color,
    inset: Color,
    line: Color,
    grid_line: Color,
    hdr_bg: Color,
    zebra: Color,
    sel_bg: Color,
    hover_bg: Color,
    pressed_bg: Color,
    text: Color,
    muted: Color,
    accent: Color,
    accent_soft: Color,
    accent_text: Color,
    emerald: Color,
    emerald_soft: Color,
    amber: Color,
    amber_soft: Color,
    violet: Color,
    violet_soft: Color,
    danger: Color,
    danger_soft: Color,
}

impl Palette {
    fn from_desktop() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        let surf = Color::from_xrgb_u32(p.surface);
        let dark = (surf.r as u16 + surf.g as u16 + surf.b as u16) < 384;
        if dark {
            Self {
                bg: Color::from_xrgb_u32(p.bar),
                panel: Color::from_xrgb_u32(p.surface),
                raised: Color::from_xrgb_u32(p.raised),
                inset: Color::from_xrgb_u32(p.inset),
                line: Color::from_xrgb_u32(p.line),
                grid_line: Color::rgb(40, 54, 74),
                hdr_bg: Color::rgb(22, 34, 52),
                zebra: Color::rgb(20, 30, 45),
                sel_bg: Color::rgb(20, 56, 92),
                hover_bg: Color::rgb(36, 52, 76),
                pressed_bg: Color::rgb(26, 42, 64),
                text: Color::from_xrgb_u32(p.text),
                muted: Color::from_xrgb_u32(p.muted),
                accent: Color::rgb(56, 189, 248),
                accent_soft: Color::rgb(15, 52, 82),
                accent_text: Color::rgb(8, 22, 36),
                emerald: Color::rgb(52, 211, 153),
                emerald_soft: Color::rgb(16, 58, 46),
                amber: Color::rgb(251, 191, 36),
                amber_soft: Color::rgb(68, 50, 18),
                violet: Color::rgb(167, 139, 250),
                violet_soft: Color::rgb(46, 36, 78),
                danger: Color::rgb(251, 113, 133),
                danger_soft: Color::rgb(78, 24, 38),
            }
        } else {
            Self {
                bg: Color::from_xrgb_u32(p.bar),
                panel: Color::from_xrgb_u32(p.surface),
                raised: Color::from_xrgb_u32(p.raised),
                inset: Color::from_xrgb_u32(p.inset),
                line: Color::from_xrgb_u32(p.line),
                grid_line: Color::rgb(206, 202, 194),
                hdr_bg: Color::rgb(232, 236, 242),
                zebra: Color::rgb(246, 248, 250),
                sel_bg: Color::rgb(204, 232, 250),
                hover_bg: Color::rgb(224, 230, 238),
                pressed_bg: Color::rgb(208, 218, 230),
                text: Color::from_xrgb_u32(p.text),
                muted: Color::from_xrgb_u32(p.muted),
                accent: Color::rgb(3, 105, 161),
                accent_soft: Color::rgb(214, 236, 248),
                accent_text: Color::rgb(255, 255, 255),
                emerald: Color::rgb(21, 128, 61),
                emerald_soft: Color::rgb(214, 242, 224),
                amber: Color::rgb(180, 83, 9),
                amber_soft: Color::rgb(254, 240, 212),
                violet: Color::rgb(109, 40, 217),
                violet_soft: Color::rgb(234, 226, 252),
                danger: Color::rgb(190, 18, 60),
                danger_soft: Color::rgb(253, 224, 230),
            }
        }
    }
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let c = Palette::from_desktop();

    widgets::draw_window_frame_themed(
        surf,
        font,
        "TableDB v1.0.0 — SQLite3+ · MVCC Locks · MySQL :3306",
        ov.window_active,
        true,
        desktop_theme(),
    );

    let client = Rect::new(1, 32, (surf.width as i32) - 1, (surf.height as i32) - 1);
    surf.fill_rect(client, c.bg);

    draw_mode_bar(surf, font, &c, state, ov);
    draw_toolbar(surf, font, &c, state, ov);
    draw_sidebar(surf, font, &c, state, ov);

    if state.file_picker_open {
        draw_file_picker(surf, font, &c, state, ov);
    } else {
        match state.mode {
            ViewMode::BrowseData => draw_browse_mode(surf, font, &c, state, ov),
            ViewMode::ExecuteSql => draw_sql_mode(surf, font, &c, state, ov),
            ViewMode::SessionsLocks => draw_sessions_locks_mode(surf, font, &c, state, ov),
            ViewMode::MysqlServer => draw_mysql_server_mode(surf, font, &c, state, ov),
            ViewMode::TableSchema => draw_schema_mode(surf, font, &c, state, ov),
        }
    }

    draw_status_bar(surf, font, &c, state);
}

fn draw_mode_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;
    surf.fill_rect(lay.mode_bar, c.panel);
    surf.fill_rect(
        Rect::new(
            lay.mode_bar.left,
            lay.mode_bar.bottom - 1,
            lay.mode_bar.right,
            lay.mode_bar.bottom,
        ),
        c.line,
    );

    let tabs = [
        (ViewMode::BrowseData, lay.tab_browse),
        (ViewMode::ExecuteSql, lay.tab_sql),
        (ViewMode::SessionsLocks, lay.tab_locks),
        (ViewMode::MysqlServer, lay.tab_mysql),
        (ViewMode::TableSchema, lay.tab_schema),
    ];
    for (mode, rect) in tabs {
        let active = !state.file_picker_open && state.mode == mode;
        let hit = Hit::TabMode(mode);
        let fill = if active {
            c.accent_soft
        } else if ov.pressed == Some(hit) {
            c.pressed_bg
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else {
            c.raised
        };
        surf.fill_rounded_rect(rect, 5, fill);
        surf.draw_rounded_outline(rect, 5, if active { c.accent } else { c.line });
        if active {
            surf.fill_rect(
                Rect::new(rect.left + 6, rect.bottom - 2, rect.right - 6, rect.bottom),
                c.accent,
            );
        }
        let fg = if active {
            c.accent
        } else if mode == ViewMode::MysqlServer && state.mysql_running {
            c.emerald
        } else if mode == ViewMode::SessionsLocks && !state.server.locks.locks.is_empty() {
            c.amber
        } else {
            c.text
        };
        draw_centered_text(
            surf,
            font,
            rect,
            mode.label(),
            if active { Weight::Bold } else { Weight::Regular },
            11,
            fg,
        );
    }

    // Live session + lock + MySQL status badge on right
    let in_tx = state.active_session().map(|s| s.in_tx()).unwrap_or(false);
    let badge_bg = if state.mysql_running {
        c.emerald_soft
    } else if in_tx {
        c.amber_soft
    } else {
        c.inset
    };
    let badge_fg = if state.mysql_running {
        c.emerald
    } else if in_tx {
        c.amber
    } else {
        c.muted
    };
    surf.fill_rounded_rect(lay.workspace_badge, 5, badge_bg);
    surf.draw_rounded_outline(lay.workspace_badge, 5, c.line);
    let sess_tag = state
        .active_session()
        .map(|s| format!("Conn #{} {}", s.id, s.status_badge()))
        .unwrap_or_else(|| String::from("Conn #1"));
    let ws_txt = format!(
        "{sess_tag} | {} locks | :3306 {}",
        state.server.locks.locks.len(),
        if state.mysql_running { "ON" } else { "OFF" }
    );
    draw_left_text(surf, font, inset_rect(lay.workspace_badge, 8, 0), &ws_txt, Weight::Bold, 11, badge_fg);
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;
    surf.fill_rect(lay.toolbar, c.panel);
    surf.fill_rect(
        Rect::new(
            lay.toolbar.left,
            lay.toolbar.bottom - 1,
            lay.toolbar.right,
            lay.toolbar.bottom,
        ),
        c.line,
    );

    draw_action_btn(surf, font, c, lay.btn_run_sql, "Run SQL", Hit::BtnRunSql, ov, BtnTone::Primary, true);
    draw_action_btn(surf, font, c, lay.btn_add_row, "+ Row", Hit::BtnAddRow, ov, BtnTone::Success, !state.visible_db().tables.is_empty());
    draw_action_btn(surf, font, c, lay.btn_save_db, "Save .db", Hit::BtnSaveDb, ov, BtnTone::Violet, true);
    draw_action_btn(surf, font, c, lay.btn_export_csv, "Export CSV", Hit::BtnExportCsv, ov, BtnTone::Neutral, true);
    draw_action_btn(
        surf,
        font,
        c,
        lay.btn_open_db,
        if state.file_picker_open { "Close Picker" } else { "Open /home DB" },
        Hit::BtnOpenDb,
        ov,
        if state.file_picker_open { BtnTone::Warning } else { BtnTone::Neutral },
        true,
    );
    draw_action_btn(surf, font, c, lay.btn_clear_sql, "Clear", Hit::BtnClearSql, ov, BtnTone::Neutral, true);

    let (ebg, efg) = match state.status_tone {
        StatusTone::Error => (c.danger_soft, c.danger),
        StatusTone::Warn => (c.amber_soft, c.amber),
        StatusTone::Ok => (c.emerald_soft, c.emerald),
        StatusTone::Info => (c.inset, c.accent),
    };
    surf.fill_rounded_rect(lay.exec_badge, 5, ebg);
    surf.draw_rounded_outline(lay.exec_badge, 5, c.line);
    let badge_text = format!("MVCC v{} | {}", state.server.commit_version, state.exec_status);
    draw_left_text(surf, font, inset_rect(lay.exec_badge, 8, 0), &badge_text, Weight::Bold, 11, efg);
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;
    let db = state.visible_db();

    // 1. Tables Card
    draw_card(surf, lay.sidebar_tables_card, c);
    let tbl_hdr = format!("TABLES ({})  ·  IDX ({})", db.tables.len(), db.indexes.len());
    draw_left_text(surf, font, lay.sidebar_tables_hdr, &tbl_hdr, Weight::Bold, 11, c.accent);

    let vis_tables = db.tables.len().saturating_sub(state.table_scroll).min(VISIBLE_TABLES);
    for i in 0..vis_tables {
        let abs = state.table_scroll + i;
        let tbl = &db.tables[abs];
        let r = lay.table_rows[i];
        let hit = Hit::TableItem(i);
        let selected = abs == state.selected_table;
        let fill = if selected {
            c.sel_bg
        } else if ov.pressed == Some(hit) {
            c.pressed_bg
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else {
            c.panel
        };
        surf.fill_rounded_rect(r, 4, fill);
        if selected {
            surf.fill_rect(Rect::new(r.left, r.top + 3, r.left + 3, r.bottom - 3), c.accent);
        }
        draw_left_text(
            surf,
            font,
            Rect::new(r.left + 8, r.top, r.right - 52, r.bottom),
            &tbl.name,
            if selected { Weight::Bold } else { Weight::Regular },
            12,
            if selected { c.accent } else { c.text },
        );
        let cnt = format!("{}", tbl.rows.len());
        let pill = Rect::new(r.right - 44, r.top + 3, r.right - 5, r.bottom - 3);
        surf.fill_rounded_rect(pill, 4, if selected { c.accent_soft } else { c.inset });
        draw_centered_text(surf, font, pill, &cnt, Weight::Bold, 11, if selected { c.accent } else { c.muted });
    }

    // 2. Active Table Columns Card
    draw_card(surf, lay.sidebar_schema_card, c);
    let col_hdr = state
        .active_table()
        .map(|t| format!("COLUMNS: {}", t.name))
        .unwrap_or_else(|| String::from("COLUMNS"));
    draw_left_text(surf, font, lay.sidebar_schema_hdr, &col_hdr, Weight::Bold, 11, c.violet);

    if let Some(tbl) = state.active_table() {
        for (i, col) in tbl.columns.iter().take(VISIBLE_SIDE_COLS).enumerate() {
            let r = lay.side_col_rows[i];
            if i % 2 == 1 {
                surf.fill_rect(r, c.zebra);
            }
            let badge = if col.primary_key { "PK" } else { col.short_type() };
            let badge_col = if col.primary_key {
                c.amber
            } else if col.short_type() == "INT" || col.short_type() == "REAL" {
                c.emerald
            } else {
                c.accent
            };
            draw_left_text(surf, font, Rect::new(r.left + 4, r.top, r.right - 46, r.bottom), &col.name, Weight::Regular, 11, c.text);
            let tr = Rect::new(r.right - 44, r.top + 1, r.right - 4, r.bottom - 1);
            surf.fill_rounded_rect(tr, 3, c.inset);
            draw_centered_text(surf, font, tr, badge, Weight::Bold, 10, badge_col);
        }
    }

    // 3. Quick SQL Presets Card (5 presets)
    draw_card(surf, lay.sidebar_presets_card, c);
    draw_left_text(surf, font, lay.sidebar_presets_hdr, "MYSQL / MVCC PRESETS", Weight::Bold, 11, c.emerald);

    for (i, preset) in SQL_PRESETS.iter().enumerate() {
        let r = lay.preset_btns[i];
        let hit = Hit::PresetBtn(i);
        let fill = if ov.pressed == Some(hit) {
            c.pressed_bg
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else {
            c.raised
        };
        surf.fill_rounded_rect(r, 4, fill);
        surf.draw_rounded_outline(r, 4, if ov.hover == Some(hit) { c.accent } else { c.line });
        draw_left_text(surf, font, Rect::new(r.left + 7, r.top, r.left + 124, r.bottom), preset.label, Weight::Bold, 11, c.text);
        draw_left_text(surf, font, Rect::new(r.left + 124, r.top, r.right - 4, r.bottom), preset.desc, Weight::Regular, 10, c.muted);
    }
}

fn draw_browse_mode(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    // Top SQL quick filter strip
    draw_card(surf, lay.browse_sql_card, c);
    draw_left_text(
        surf,
        font,
        Rect::new(lay.browse_sql_card.left + 8, lay.browse_sql_card.top, lay.browse_sql_input.left - 4, lay.browse_sql_card.bottom),
        "SQL>",
        Weight::Bold,
        12,
        c.accent,
    );
    draw_sql_input_box(surf, font, c, lay.browse_sql_input, &state.sql_query, state.focus == FocusTarget::SqlEditor, false);

    // Data Grid Card
    draw_card(surf, lay.browse_grid_card, c);
    let summary = format!(
        "{} | {} cols | {} rows (Conn #{})",
        state.active_table().map(|t| t.name.as_str()).unwrap_or("Result"),
        state.result.columns.len(),
        state.result.rows.len(),
        state.active_session_id
    );
    draw_left_text(surf, font, lay.browse_summary, &summary, Weight::Bold, 12, c.text);

    draw_action_btn(surf, font, c, lay.btn_delete_row, "Del Row", Hit::BtnDeleteRow, ov, BtnTone::Danger, state.can_delete_selected_row());
    draw_action_btn(surf, font, c, lay.browse_scroll_up, "Up", Hit::BtnScrollUp, ov, BtnTone::Neutral, state.scroll_row > 0);
    draw_action_btn(
        surf,
        font,
        c,
        lay.browse_scroll_down,
        "Dn",
        Hit::BtnScrollDown,
        ov,
        BtnTone::Neutral,
        state.scroll_row + BROWSE_VISIBLE_ROWS < state.result.rows.len(),
    );

    draw_data_grid(surf, font, c, state, ov, lay.browse_col_hdr, &lay.browse_rows);
}

fn draw_sql_mode(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    draw_card(surf, lay.sql_editor_card, c);
    let hdr = Rect::from_xywh(lay.sql_editor_card.left + 8, lay.sql_editor_card.top + 5, 696, 18);
    draw_left_text(
        surf,
        font,
        hdr,
        "MYSQL & SQLITE3 SQL CONSOLE (JOIN, ON DUPLICATE KEY, FOR UPDATE, BEGIN/COMMIT, Ctrl+Enter)",
        Weight::Bold,
        11,
        c.accent,
    );
    draw_sql_input_box(surf, font, c, lay.sql_editor_box, &state.sql_query, state.focus == FocusTarget::SqlEditor, true);

    draw_card(surf, lay.sql_grid_card, c);
    let summary = format!(
        "Output (Conn #{}) | {} cols | {} rows | {}",
        state.active_session_id,
        state.result.columns.len(),
        state.result.rows.len(),
        state.exec_status
    );
    draw_left_text(surf, font, lay.sql_summary, &summary, Weight::Bold, 12, c.text);
    draw_action_btn(surf, font, c, lay.sql_scroll_up, "Up", Hit::BtnScrollUp, ov, BtnTone::Neutral, state.scroll_row > 0);
    draw_action_btn(
        surf,
        font,
        c,
        lay.sql_scroll_down,
        "Dn",
        Hit::BtnScrollDown,
        ov,
        BtnTone::Neutral,
        state.scroll_row + SQL_VISIBLE_ROWS < state.result.rows.len(),
    );

    draw_data_grid(surf, font, c, state, ov, lay.sql_col_hdr, &lay.sql_rows);
}

fn draw_sessions_locks_mode(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;
    let in_tx = state.active_session().map(|s| s.in_tx()).unwrap_or(false);

    // 1. Control strip
    draw_card(surf, lay.locks_ctrl_card, c);
    draw_action_btn(surf, font, c, lay.btn_new_session, "+ New Conn", Hit::BtnNewSession, ov, BtnTone::Primary, true);
    draw_action_btn(surf, font, c, lay.btn_begin_tx, "BEGIN", Hit::BtnBeginTx, ov, BtnTone::Violet, !in_tx);
    draw_action_btn(surf, font, c, lay.btn_commit_tx, "COMMIT", Hit::BtnCommitTx, ov, BtnTone::Success, in_tx);
    draw_action_btn(surf, font, c, lay.btn_rollback_tx, "ROLLBACK", Hit::BtnRollbackTx, ov, BtnTone::Warning, in_tx);
    draw_action_btn(surf, font, c, lay.btn_demo_locks, "Demo Multi-Writer", Hit::BtnDemoLocks, ov, BtnTone::Primary, true);
    draw_action_btn(surf, font, c, lay.btn_kill_session, "Kill/Reset", Hit::BtnKillSession, ov, BtnTone::Danger, true);

    // 2. Active MVCC Connections Card (SHOW PROCESSLIST)
    draw_card(surf, lay.locks_sessions_card, c);
    let shdr = format!(
        "ACTIVE MVCC SESSIONS ({}/16)  ·  Commits: {}  ·  Rollbacks: {}  ·  Click row to switch active Conn",
        state.server.sessions.len(),
        state.server.total_commits,
        state.server.total_rollbacks
    );
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.locks_sessions_card.left + 8, lay.locks_sessions_card.top + 6, 696, 18),
        &shdr,
        Weight::Bold,
        11,
        c.accent,
    );
    let col_hdr = Rect::from_xywh(lay.locks_sessions_card.left + 8, lay.locks_sessions_card.top + 24, 696, 16);
    surf.fill_rect(col_hdr, c.hdr_bg);
    draw_left_text(surf, font, Rect::from_xywh(col_hdr.left + 6, col_hdr.top, 80, 16), "CONN", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(col_hdr.left + 90, col_hdr.top, 90, 16), "CLIENT", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(col_hdr.left + 186, col_hdr.top, 110, 16), "USER/HOST", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(col_hdr.left + 306, col_hdr.top, 150, 16), "TX / MVCC STATE", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(col_hdr.left + 462, col_hdr.top, 70, 16), "LOCKS", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(col_hdr.left + 536, col_hdr.top, 156, 16), "LAST SQL", Weight::Bold, 10, c.muted);

    for (i, s) in state.server.sessions.iter().take(VISIBLE_SESSIONS).enumerate() {
        let r = lay.session_rows[i];
        let active = s.id == state.active_session_id;
        let hit = Hit::SessionRow(i);
        let fill = if active {
            c.sel_bg
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else if i % 2 == 1 {
            c.zebra
        } else {
            c.inset
        };
        surf.fill_rounded_rect(r, 4, fill);
        if active {
            surf.fill_rect(Rect::new(r.left, r.top + 2, r.left + 3, r.bottom - 2), c.accent);
        }
        let lock_n = state.server.locks.lock_count_for_session(s.id);
        let wait = state.server.locks.waiting_on(s.id);
        let (st_txt, st_col) = if let Some(w) = wait {
            (format!("WAIT #{} ({})", w.holder, w.scope.table_name()), c.danger)
        } else if let Some(ref tx) = s.tx {
            (format!("TX #{} (snap v{})", tx.tx_id, tx.snapshot_ver), c.amber)
        } else {
            (String::from("AUTOCOMMIT"), c.emerald)
        };
        draw_left_text(surf, font, Rect::from_xywh(r.left + 8, r.top, 80, r.height()), &format!("#{} {}", s.id, s.name), Weight::Bold, 11, if active { c.accent } else { c.text });
        draw_left_text(surf, font, Rect::from_xywh(r.left + 90, r.top, 90, r.height()), s.client_kind.label(), Weight::Regular, 11, c.violet);
        draw_left_text(surf, font, Rect::from_xywh(r.left + 186, r.top, 114, r.height()), &format!("{}@{}", s.user, s.host), Weight::Regular, 11, c.muted);
        draw_left_text(surf, font, Rect::from_xywh(r.left + 306, r.top, 150, r.height()), &st_txt, Weight::Bold, 11, st_col);
        draw_left_text(surf, font, Rect::from_xywh(r.left + 462, r.top, 68, r.height()), &format!("{lock_n} held"), Weight::Bold, 11, if lock_n > 0 { c.amber } else { c.muted });
        let last_short: String = if s.last_sql.is_empty() {
            String::from("(ready)")
        } else {
            s.last_sql.chars().take(24).collect()
        };
        draw_left_text(surf, font, Rect::from_xywh(r.left + 536, r.top, 156, r.height()), &last_short, Weight::Regular, 10, c.muted);
    }

    // 3. Live Row/Table MVCC Lock Matrix Card (SHOW ENGINE LOCKS)
    draw_card(surf, lay.locks_matrix_card, c);
    let lhdr = format!(
        "ROW-LEVEL MVCC LOCK MATRIX  ·  Active: {}  ·  Waits: {}  ·  Conflicts(1205): {}  ·  Deadlocks(1213): {}",
        state.server.locks.locks.len(),
        state.server.locks.wait_edges.len(),
        state.server.locks.total_conflicts,
        state.server.locks.deadlocks_detected
    );
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.locks_matrix_card.left + 8, lay.locks_matrix_card.top + 6, 696, 18),
        &lhdr,
        Weight::Bold,
        11,
        c.amber,
    );
    let lsub = Rect::from_xywh(lay.locks_matrix_card.left + 8, lay.locks_matrix_card.top + 25, 696, 16);
    surf.fill_rect(lsub, c.hdr_bg);
    draw_left_text(surf, font, Rect::from_xywh(lsub.left + 6, lsub.top, 70, 16), "LOCK ID", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(lsub.left + 80, lsub.top, 80, 16), "SESSION", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(lsub.left + 166, lsub.top, 70, 16), "SCOPE", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(lsub.left + 240, lsub.top, 180, 16), "TARGET (TABLE#ROW)", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(lsub.left + 430, lsub.top, 100, 16), "MODE", Weight::Bold, 10, c.muted);
    draw_left_text(surf, font, Rect::from_xywh(lsub.left + 540, lsub.top, 150, 16), "STATUS", Weight::Bold, 10, c.muted);

    let total_entries = state.server.locks.locks.len() + state.server.locks.wait_edges.len();
    if total_entries == 0 {
        draw_centered_text(
            surf,
            font,
            Rect::from_xywh(lay.locks_matrix_card.left + 12, lay.locks_matrix_card.top + 60, 688, 120),
            "No active locks — click 'Demo Multi-Writer' or run BEGIN + UPDATE / FOR UPDATE to inspect live row locks",
            Weight::Regular,
            12,
            c.muted,
        );
    } else {
        let mut row_slot = 0usize;
        for l in &state.server.locks.locks {
            if row_slot >= VISIBLE_LOCKS {
                break;
            }
            let r = lay.lock_rows[row_slot];
            surf.fill_rounded_rect(r, 4, if row_slot % 2 == 1 { c.zebra } else { c.inset });
            let mcol = if l.mode == LockMode::Exclusive { c.amber } else { c.accent };
            draw_left_text(surf, font, Rect::from_xywh(r.left + 6, r.top, 70, r.height()), &format!("#{}", l.lock_id), Weight::Bold, 11, c.muted);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 80, r.top, 80, r.height()), &format!("Conn #{}", l.session_id), Weight::Bold, 11, c.text);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 166, r.top, 70, r.height()), l.scope.kind_label(), Weight::Bold, 11, c.violet);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 240, r.top, 184, r.height()), &format!("`{}`#{}", l.scope.table_name(), l.scope.row_key()), Weight::Bold, 11, c.text);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 430, r.top, 100, r.height()), l.mode.long_label(), Weight::Bold, 11, mcol);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 540, r.top, 150, r.height()), "GRANTED", Weight::Bold, 11, c.emerald);
            row_slot += 1;
        }
        for w in &state.server.locks.wait_edges {
            if row_slot >= VISIBLE_LOCKS {
                break;
            }
            let r = lay.lock_rows[row_slot];
            surf.fill_rounded_rect(r, 4, c.danger_soft);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 6, r.top, 70, r.height()), "WAIT", Weight::Bold, 11, c.danger);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 80, r.top, 80, r.height()), &format!("Conn #{}", w.waiter), Weight::Bold, 11, c.text);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 166, r.top, 70, r.height()), w.scope.kind_label(), Weight::Bold, 11, c.danger);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 240, r.top, 184, r.height()), &format!("`{}`#{}", w.scope.table_name(), w.scope.row_key()), Weight::Bold, 11, c.text);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 430, r.top, 100, r.height()), w.requested.long_label(), Weight::Bold, 11, c.danger);
            draw_left_text(surf, font, Rect::from_xywh(r.left + 540, r.top, 150, r.height()), &format!("BLOCKED BY #{} (1205)", w.holder), Weight::Bold, 11, c.danger);
            row_slot += 1;
        }
    }
}

fn draw_mysql_server_mode(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    // 1. Hero Server Card
    draw_card(surf, lay.mysql_hero_card, c);
    let status_pill = Rect::from_xywh(lay.mysql_hero_card.left + 14, lay.mysql_hero_card.top + 12, 112, 22);
    surf.fill_rounded_rect(status_pill, 11, if state.mysql_running { c.emerald_soft } else { c.amber_soft });
    draw_centered_text(
        surf,
        font,
        status_pill,
        if state.mysql_running { "ONLINE :3306" } else { "STOPPED" },
        Weight::Bold,
        11,
        if state.mysql_running { c.emerald } else { c.amber },
    );
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.mysql_hero_card.left + 138, lay.mysql_hero_card.top + 12, 560, 22),
        &format!("MySQL Wire Protocol v10 Server ({SERVER_VERSION})"),
        Weight::Bold,
        13,
        c.text,
    );
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.mysql_hero_card.left + 14, lay.mysql_hero_card.top + 40, 684, 20),
        &format!("Endpoint: tcp://{}  |  Connect: mysql -h 127.0.0.1 -P {} -u root tabledb", state.mysql_bind_addr, state.mysql_port),
        Weight::Regular,
        11,
        c.accent,
    );

    draw_action_btn(
        surf,
        font,
        c,
        lay.btn_toggle_mysql,
        if state.mysql_running { "Stop MySQL :3306 Server" } else { "Start MySQL :3306 Server" },
        Hit::BtnToggleMysql,
        ov,
        if state.mysql_running { BtnTone::Danger } else { BtnTone::Success },
        true,
    );
    draw_action_btn(
        surf,
        font,
        c,
        lay.btn_mysql_selftest,
        "Run Live TCP Self-Test",
        Hit::BtnMysqlSelfTest,
        ov,
        BtnTone::Primary,
        true,
    );

    // 2. Telemetry Metric Tiles
    draw_card(surf, lay.mysql_metrics_card, c);
    let tiles = [
        ("ACTIVE TCP CLIENTS", format!("{} / 12", state.mysql_tcp_clients), c.emerald),
        ("TOTAL ACCEPTED", format!("{}", state.mysql_total_accepted), c.accent),
        ("WIRE PACKETS RX/TX", format!("{} / {}", state.mysql_packets_rx, state.mysql_packets_tx), c.violet),
        ("WIRE SQL QUERIES", format!("{}", state.mysql_queries), c.amber),
    ];
    let tile_w = (lay.mysql_metrics_card.width() - 36) / 4;
    for (i, (label, val, col)) in tiles.iter().enumerate() {
        let tr = Rect::from_xywh(
            lay.mysql_metrics_card.left + 10 + (i as i32) * (tile_w + 6),
            lay.mysql_metrics_card.top + 10,
            tile_w,
            62,
        );
        surf.fill_rounded_rect(tr, 5, c.inset);
        surf.draw_rounded_outline(tr, 5, c.line);
        draw_left_text(surf, font, Rect::from_xywh(tr.left + 10, tr.top + 8, tr.width() - 16, 16), label, Weight::Bold, 10, c.muted);
        draw_left_text(surf, font, Rect::from_xywh(tr.left + 10, tr.top + 28, tr.width() - 16, 26), val, Weight::Bold, 15, *col);
    }

    // 3. Wire Protocol Activity Log
    draw_card(surf, lay.mysql_log_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.mysql_log_card.left + 10, lay.mysql_log_card.top + 8, 692, 18),
        "MYSQL v10 WIRE PROTOCOL LOG (Handshake v10 · HandshakeResponse41 · COM_QUERY · COM_PING)",
        Weight::Bold,
        11,
        c.accent,
    );
    if state.mysql_logs.is_empty() {
        draw_centered_text(
            surf,
            font,
            Rect::from_xywh(lay.mysql_log_card.left + 16, lay.mysql_log_card.top + 60, 680, 140),
            "No wire traffic yet — click 'Start MySQL :3306 Server' or 'Run Live TCP Self-Test'",
            Weight::Regular,
            12,
            c.muted,
        );
    } else {
        let skip = state.mysql_logs.len().saturating_sub(VISIBLE_WIRE_LOGS);
        for (i, entry) in state.mysql_logs.iter().skip(skip).enumerate() {
            let r = lay.mysql_log_rows[i];
            surf.fill_rounded_rect(r, 4, if entry.is_error { c.danger_soft } else if i % 2 == 1 { c.zebra } else { c.inset });
            draw_left_text(
                surf,
                font,
                Rect::from_xywh(r.left + 8, r.top, 140, r.height()),
                &format!("#{} {}", entry.session_id, entry.peer),
                Weight::Bold,
                11,
                if entry.is_error { c.danger } else { c.emerald },
            );
            draw_left_text(
                surf,
                font,
                Rect::from_xywh(r.left + 154, r.top, r.width() - 162, r.height()),
                &entry.summary,
                Weight::Regular,
                11,
                if entry.is_error { c.danger } else { c.text },
            );
        }
    }
}

fn draw_schema_mode(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;
    let db = state.visible_db();

    // 1. Top Card: Column Definitions Table
    draw_card(surf, lay.schema_cols_card, c);
    if let Some(tbl) = state.active_table() {
        let idx_cnt = db
            .indexes
            .iter()
            .filter(|i| i.table.eq_ignore_ascii_case(&tbl.name))
            .count();
        let sum = format!(
            "Schema: `{}`  ·  {} columns  ·  {} rows  ·  {} secondary index(es)",
            tbl.name,
            tbl.columns.len(),
            tbl.rows.len(),
            idx_cnt
        );
        draw_left_text(surf, font, lay.schema_summary, &sum, Weight::Bold, 12, c.text);

        surf.fill_rect(lay.schema_col_hdr, c.hdr_bg);
        let cols_w = [40i32, 168, 164, 150, 186];
        let hdrs = ["#", "COLUMN", "MYSQL TYPE", "CONSTRAINTS", "DEFAULT / FK"];
        let mut x = lay.schema_col_hdr.left;
        for (h, &w) in hdrs.iter().zip(cols_w.iter()) {
            draw_left_text(surf, font, Rect::from_xywh(x + 6, lay.schema_col_hdr.top, w - 8, lay.schema_col_hdr.height()), h, Weight::Bold, 11, c.accent);
            x += w;
        }

        for (i, col) in tbl.columns.iter().take(SCHEMA_VISIBLE_COLS).enumerate() {
            let r = lay.schema_col_rows[i];
            let selected = i == state.selected_schema_col;
            let hit = Hit::SchemaColRow(i);
            let fill = if selected {
                c.sel_bg
            } else if ov.hover == Some(hit) {
                c.hover_bg
            } else if i % 2 == 1 {
                c.zebra
            } else {
                c.panel
            };
            surf.fill_rect(r, fill);
            let extra = if let Some((ref rt, ref rc)) = col.fk_ref {
                format!("FK -> {rt}({rc})")
            } else if let Some(ref dv) = col.default_val {
                format!("DEFAULT {}", dv.display())
            } else {
                String::from("-")
            };
            let vals = [
                format!("{}", i + 1),
                col.name.clone(),
                col.mysql_type_str(),
                col.constraints_label(),
                extra,
            ];
            let mut cx = r.left;
            for (ci, (v, &w)) in vals.iter().zip(cols_w.iter()).enumerate() {
                let col_fg = match ci {
                    0 => c.muted,
                    1 => if selected { c.accent } else { c.text },
                    2 => c.emerald,
                    3 => if col.primary_key { c.amber } else { c.violet },
                    _ => c.muted,
                };
                draw_left_text(surf, font, Rect::from_xywh(cx + 6, r.top, w - 8, r.height()), v, if ci == 1 { Weight::Bold } else { Weight::Regular }, 11, col_fg);
                cx += w;
            }
        }
    }

    // 2. Bottom Left: SHOW CREATE TABLE DDL
    draw_card(surf, lay.schema_ddl_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.schema_ddl_card.left + 8, lay.schema_ddl_card.top + 6, 336, 18),
        "SHOW CREATE TABLE (MYSQL / SQLITE3 DDL)",
        Weight::Bold,
        11,
        c.violet,
    );
    surf.fill_rounded_rect(lay.schema_ddl_box, 5, c.inset);
    surf.draw_rounded_outline(lay.schema_ddl_box, 5, c.line);
    if let Some(tbl) = state.active_table() {
        let ddl = tbl.create_sql();
        let clip = inset_rect(lay.schema_ddl_box, 8, 6);
        for (li, line) in ddl.lines().take(12).enumerate() {
            let lr = Rect::from_xywh(clip.left, clip.top + (li as i32) * 16, clip.width(), 16);
            draw_left_text(surf, font, lr, line, Weight::Regular, 11, c.text);
        }
    }

    // 3. Bottom Right: SQLite3 Binary Format & CRC32C WAL Inspector
    draw_card(surf, lay.sqlite_info_card, c);
    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.sqlite_info_card.left + 8, lay.sqlite_info_card.top + 6, 338, 18),
        "SQLITE3 B-TREE WRITER & CRC32C WAL INSPECTOR",
        Weight::Bold,
        11,
        c.emerald,
    );
    surf.fill_rounded_rect(lay.sqlite_info_box, 5, c.inset);
    surf.draw_rounded_outline(lay.sqlite_info_box, 5, c.line);
    let clip = inset_rect(lay.sqlite_info_box, 8, 6);
    let rows_info = [
        ("Active .db", state.active_db_path.clone(), c.accent),
        ("Format", String::from("SQLite format 3 (Multi-Page B-Tree)"), c.emerald),
        (
            "WAL Log",
            format!(
                "TDBWAL01 | {} frames | {}",
                state.server.wal.frames_since_checkpoint,
                format_bytes(state.server.wal.total_wal_bytes as u64)
            ),
            c.amber,
        ),
        (
            "Checkpoints",
            format!(
                "{} flushed | CRC32C intact",
                state.server.wal.checkpoints_completed
            ),
            c.emerald,
        ),
        (
            "SQLite Meta",
            db.sqlite_meta
                .as_ref()
                .map(|m| {
                    format!(
                        "{}B pg | {} pgs | v{}",
                        m.header.page_size,
                        m.header.database_pages,
                        m.header.sqlite_version_string()
                    )
                })
                .unwrap_or_else(|| String::from("4096B pages | Click 'Save .db' to flush")),
            c.violet,
        ),
        (
            "Indexes",
            format!(
                "{} index(es) serialized to 0x0A B-Tree",
                db.indexes.len()
            ),
            c.text,
        ),
    ];
    for (i, (k, v, col)) in rows_info.iter().enumerate() {
        let y = clip.top + (i as i32) * 26;
        draw_left_text(surf, font, Rect::from_xywh(clip.left, y, 86, 20), k, Weight::Bold, 11, c.muted);
        draw_left_text(surf, font, Rect::from_xywh(clip.left + 88, y, clip.width() - 90, 20), v, Weight::Regular, 11, *col);
    }

    draw_action_btn(surf, font, c, lay.btn_checkpoint_wal, "Checkpoint WAL", Hit::BtnCheckpointWal, ov, BtnTone::Success, true);
    draw_action_btn(surf, font, c, lay.btn_export_sql, "Export .sql Dump", Hit::BtnExportSql, ov, BtnTone::Violet, true);
}

fn draw_file_picker(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;
    draw_card(surf, lay.main_pane, c);
    draw_left_text(surf, font, lay.file_hdr, "Open /home SQLite3 (.db/.sqlite) or CSV/TSV", Weight::Bold, 13, c.accent);
    draw_action_btn(surf, font, c, lay.btn_file_rescan, "Rescan /home", Hit::BtnFileRescan, ov, BtnTone::Primary, true);
    draw_action_btn(surf, font, c, lay.btn_file_close, "Back to Data", Hit::BtnFileClose, ov, BtnTone::Neutral, true);

    draw_left_text(
        surf,
        font,
        Rect::from_xywh(lay.main_pane.left + 10, lay.main_pane.top + 38, 692, 18),
        &format!("Scanning /home, {APPDATA_DIR}, /home/Documents, /home/Downloads (up to 2 MiB)"),
        Weight::Regular,
        11,
        c.muted,
    );

    if state.discovered_files.is_empty() {
        draw_centered_text(
            surf,
            font,
            Rect::from_xywh(lay.main_pane.left + 20, lay.main_pane.top + 120, 672, 100),
            "No .db, .sqlite, .csv, or .tsv files found in /home yet. Click 'Save .db' to write workspace.db.",
            Weight::Regular,
            12,
            c.muted,
        );
        return;
    }

    for (i, f) in state.discovered_files.iter().take(VISIBLE_FILES).enumerate() {
        let r = lay.file_rows[i];
        let hit = Hit::FileItem(i);
        let fill = if ov.pressed == Some(hit) {
            c.pressed_bg
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else {
            c.raised
        };
        surf.fill_rounded_rect(r, 5, fill);
        surf.draw_rounded_outline(r, 5, if ov.hover == Some(hit) { c.accent } else { c.line });

        let (bbg, bfg) = match f.kind {
            DiscoveredKind::Sqlite3 => (c.emerald_soft, c.emerald),
            DiscoveredKind::Csv => (c.accent_soft, c.accent),
            DiscoveredKind::Tsv => (c.violet_soft, c.violet),
        };
        let badge = Rect::from_xywh(r.left + 8, r.top + 8, 68, 22);
        surf.fill_rounded_rect(badge, 4, bbg);
        draw_centered_text(surf, font, badge, f.kind.badge(), Weight::Bold, 10, bfg);
        draw_left_text(surf, font, Rect::from_xywh(r.left + 86, r.top + 3, 460, 17), &f.name, Weight::Bold, 12, c.text);
        draw_left_text(surf, font, Rect::from_xywh(r.left + 86, r.top + 20, 460, 15), &f.path, Weight::Regular, 10, c.muted);
        draw_centered_text(surf, font, Rect::from_xywh(r.right - 96, r.top + 8, 88, 22), &format_bytes(f.size), Weight::Bold, 11, c.amber);
    }
}

fn draw_data_grid(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
    hdr_rect: Rect,
    row_rects: &[Rect],
) {
    surf.fill_rect(hdr_rect, c.hdr_bg);
    surf.fill_rect(Rect::new(hdr_rect.left, hdr_rect.bottom - 1, hdr_rect.right, hdr_rect.bottom), c.grid_line);

    let cols = &state.result.columns;
    if cols.is_empty() {
        draw_centered_text(surf, font, hdr_rect, "No columns", Weight::Regular, 12, c.muted);
        return;
    }

    let max_cols = cols.len().min(7);
    let widths = compute_col_widths(hdr_rect.width(), cols, max_cols);

    let mut cx = hdr_rect.left;
    for (ci, &w) in widths.iter().enumerate() {
        let cell = Rect::from_xywh(cx + 6, hdr_rect.top, w - 10, hdr_rect.height());
        draw_left_text(surf, font, cell, &cols[ci], Weight::Bold, 11, c.accent);
        if ci + 1 < max_cols {
            surf.fill_rect(Rect::new(cx + w - 1, hdr_rect.top + 4, cx + w, hdr_rect.bottom - 4), c.grid_line);
        }
        cx += w;
    }

    let vis = state.visible_grid_row_count().min(row_rects.len());
    if vis == 0 {
        if let Some(first) = row_rects.first() {
            draw_centered_text(surf, font, *first, "(0 rows returned)", Weight::Regular, 12, c.muted);
        }
        return;
    }

    for i in 0..vis {
        let abs = state.scroll_row + i;
        let r = row_rects[i];
        let row = &state.result.rows[abs];
        let selected = abs == state.selected_row;
        let hit = Hit::GridRow(i);
        let fill = if selected {
            c.sel_bg
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else if i % 2 == 1 {
            c.zebra
        } else {
            c.panel
        };
        surf.fill_rect(r, fill);
        surf.fill_rect(Rect::new(r.left, r.bottom - 1, r.right, r.bottom), c.grid_line);
        if selected {
            surf.fill_rect(Rect::new(r.left, r.top, r.left + 3, r.bottom), c.accent);
        }

        let mut x = r.left;
        for (ci, &w) in widths.iter().enumerate() {
            let val = row.get(ci).unwrap_or(&Value::Null);
            let txt = val.display();
            let fg = match val {
                Value::Null => c.muted,
                Value::Int(_) | Value::Dec(_) => c.emerald,
                Value::Text(_) => if selected { c.accent } else { c.text },
            };
            draw_left_text(surf, font, Rect::from_xywh(x + 6, r.top, w - 10, r.height()), &txt, Weight::Regular, 11, fg);
            x += w;
        }
    }
}

fn compute_col_widths(total_w: i32, cols: &[String], n: usize) -> Vec<i32> {
    if n == 0 {
        return Vec::new();
    }
    let mut weights: Vec<i32> = Vec::with_capacity(n);
    for c in cols.iter().take(n) {
        let low = c.to_ascii_lowercase();
        let wt = if low == "id" || low == "pk" {
            42
        } else if low.contains("title") || low.contains("sql") || low.contains("info") || low.contains("message") {
            180
        } else if low.contains("name") || low.contains("table") || low.contains("state") {
            124
        } else {
            92
        };
        weights.push(wt);
    }
    let sum_w: i32 = weights.iter().sum::<i32>().max(1);
    let mut out = Vec::with_capacity(n);
    let mut used = 0i32;
    for (i, &wt) in weights.iter().enumerate() {
        let px = if i + 1 == n {
            (total_w - used).max(36)
        } else {
            ((total_w * wt) / sum_w).max(38)
        };
        out.push(px);
        used += px;
    }
    out
}

fn draw_sql_input_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    rect: Rect,
    sql: &str,
    focused: bool,
    multiline: bool,
) {
    surf.fill_rounded_rect(rect, 5, c.inset);
    surf.draw_rounded_outline(rect, 5, if focused { c.accent } else { c.line });
    let clip = inset_rect(rect, 8, 5);
    if sql.is_empty() {
        draw_left_text(surf, font, clip, "Type MySQL/SQLite SQL here (Ctrl+Enter to execute)...", Weight::Regular, 11, c.muted);
        return;
    }
    if multiline {
        let max_chars = ((clip.width() / 7).max(20)) as usize;
        let mut lines: Vec<String> = Vec::new();
        for raw_line in sql.split('\n') {
            let chars: Vec<char> = raw_line.chars().collect();
            if chars.is_empty() {
                lines.push(String::new());
            } else {
                for chunk in chars.chunks(max_chars) {
                    lines.push(chunk.iter().collect());
                }
            }
        }
        for (li, line) in lines.iter().take(5).enumerate() {
            let lr = Rect::from_xywh(clip.left, clip.top + (li as i32) * 16, clip.width(), 16);
            let show = if focused && li + 1 == lines.len().min(5) {
                format!("{line}|")
            } else {
                line.clone()
            };
            draw_left_text(surf, font, lr, &show, Weight::Regular, 11, c.text);
        }
    } else {
        let shown = if focused { format!("{sql}|") } else { String::from(sql) };
        draw_left_text(surf, font, clip, &shown, Weight::Regular, 12, c.text);
    }
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
) {
    let lay = &state.layout;
    surf.fill_rect(lay.status_bar, c.panel);
    surf.fill_rect(Rect::new(lay.status_bar.left, lay.status_bar.top, lay.status_bar.right, lay.status_bar.top + 1), c.line);
    let fg = match state.status_tone {
        StatusTone::Error => c.danger,
        StatusTone::Warn => c.amber,
        StatusTone::Ok => c.emerald,
        StatusTone::Info => c.text,
    };
    draw_left_text(surf, font, lay.status_left, &state.status_msg, Weight::Regular, 11, fg);
    draw_left_text(
        surf,
        font,
        lay.status_right,
        "Alt+1..5 Tabs | Ctrl+Enter Run | Ctrl+S Save .db",
        Weight::Regular,
        10,
        c.muted,
    );
}

#[derive(Clone, Copy)]
enum BtnTone {
    Primary,
    Success,
    Warning,
    Violet,
    Danger,
    Neutral,
}

#[allow(clippy::too_many_arguments)]
fn draw_action_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    rect: Rect,
    label: &str,
    hit: Hit,
    ov: &RenderOverlay,
    tone: BtnTone,
    enabled: bool,
) {
    let (bg, border, fg) = if !enabled {
        (c.inset, c.line, c.muted)
    } else {
        let hovered = ov.hover == Some(hit);
        let pressed = ov.pressed == Some(hit);
        match tone {
            BtnTone::Primary => (
                if pressed { c.accent_soft } else if hovered { c.accent } else { c.accent },
                c.accent,
                if pressed { c.accent } else { c.accent_text },
            ),
            BtnTone::Success => (
                if pressed { c.pressed_bg } else { c.emerald_soft },
                if hovered { c.emerald } else { c.line },
                c.emerald,
            ),
            BtnTone::Warning => (
                if pressed { c.pressed_bg } else { c.amber_soft },
                if hovered { c.amber } else { c.line },
                c.amber,
            ),
            BtnTone::Violet => (
                if pressed { c.pressed_bg } else { c.violet_soft },
                if hovered { c.violet } else { c.line },
                c.violet,
            ),
            BtnTone::Danger => (
                if pressed { c.pressed_bg } else { c.danger_soft },
                if hovered { c.danger } else { c.line },
                c.danger,
            ),
            BtnTone::Neutral => (
                if pressed { c.pressed_bg } else if hovered { c.hover_bg } else { c.raised },
                if hovered { c.accent } else { c.line },
                c.text,
            ),
        }
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    draw_centered_text(surf, font, rect, label, Weight::Bold, 11, fg);
}

fn draw_card(surf: &mut SurfaceMut<'_>, rect: Rect, c: &Palette) {
    surf.fill_rounded_rect(rect, 6, c.panel);
    surf.draw_rounded_outline(rect, 6, c.line);
}

fn inset_rect(r: Rect, dx: i32, dy: i32) -> Rect {
    Rect::new(r.left + dx, r.top + dy, (r.right - dx).max(r.left + dx), (r.bottom - dy).max(r.top + dy))
}

fn draw_left_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    weight: Weight,
    size_px: u16,
    color: Color,
) {
    let max_w = rect.width().max(0);
    if max_w < 8 {
        return;
    }
    let clipped = ellipsize_px(text, weight, size_px, max_w);
    let cell_top = rect.top + (rect.height() - FONT_H) / 2;
    let _ = fonts::draw_text(
        surf, font, weight, size_px, rect.left, cell_top, &clipped, color, rect,
    );
}

fn draw_centered_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    weight: Weight,
    size_px: u16,
    color: Color,
) {
    let max_w = rect.width().saturating_sub(6).max(0);
    if max_w < 6 {
        return;
    }
    let clipped = ellipsize_px(text, weight, size_px, max_w);
    let tw = fonts::text_width(weight, size_px, &clipped);
    let x = rect.left + (rect.width() - tw) / 2;
    let cell_top = rect.top + (rect.height() - FONT_H) / 2;
    let _ = fonts::draw_text(surf, font, weight, size_px, x, cell_top, &clipped, color, rect);
}

fn ellipsize_px(text: &str, weight: Weight, size_px: u16, max_w: i32) -> String {
    if fonts::text_width(weight, size_px, text) <= max_w {
        return String::from(text);
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        probe.push_str("..");
        if fonts::text_width(weight, size_px, &probe) > max_w {
            break;
        }
        out.push(ch);
    }
    if !out.is_empty() {
        out.push_str("..");
    }
    out
}
