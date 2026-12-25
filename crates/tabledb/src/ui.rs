//! Zero-float, theme-aware native `uitk` renderer for TableDB SQL Studio (`840x580`).
#![deny(clippy::float_arithmetic)]

use crate::{
    engine::{DiscoveredKind, StatusTone, TableDbState, APPDATA_DIR, SQL_PRESETS},
    layout::{
        FocusTarget, Hit, ViewMode, BROWSE_VISIBLE_ROWS, SCHEMA_VISIBLE_COLS, SQL_VISIBLE_ROWS,
        VISIBLE_FILES, VISIBLE_SIDE_COLS, VISIBLE_TABLES,
    },
    sql::{format_bytes, Value},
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
                hdr_bg: Color::rgb(23, 35, 52),
                zebra: Color::rgb(21, 31, 46),
                sel_bg: Color::rgb(22, 58, 92),
                hover_bg: Color::rgb(38, 54, 78),
                pressed_bg: Color::rgb(28, 44, 66),
                text: Color::from_xrgb_u32(p.text),
                muted: Color::from_xrgb_u32(p.muted),
                accent: Color::rgb(56, 189, 248),
                accent_soft: Color::rgb(16, 54, 82),
                accent_text: Color::rgb(8, 22, 36),
                emerald: Color::rgb(52, 211, 153),
                emerald_soft: Color::rgb(18, 60, 48),
                amber: Color::rgb(251, 191, 36),
                amber_soft: Color::rgb(68, 52, 20),
                violet: Color::rgb(167, 139, 250),
                violet_soft: Color::rgb(46, 36, 78),
                danger: Color::rgb(251, 113, 133),
                danger_soft: Color::rgb(78, 26, 40),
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
        "TableDB SQL Studio",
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
        Rect::new(lay.mode_bar.left, lay.mode_bar.bottom - 1, lay.mode_bar.right, lay.mode_bar.bottom),
        c.line,
    );

    let tabs = [
        (ViewMode::BrowseData, lay.tab_browse),
        (ViewMode::ExecuteSql, lay.tab_sql),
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
        draw_centered_text(
            surf,
            font,
            rect,
            mode.label(),
            if active { Weight::Bold } else { Weight::Regular },
            12,
            if active { c.accent } else { c.text },
        );
    }

    // Workspace badge on right
    let ws_text = format!(
        "{}  |  {} tables  |  {} rows",
        state.db.source_label,
        state.db.tables.len(),
        state.db.total_rows()
    );
    surf.fill_rounded_rect(lay.workspace_badge, 5, c.inset);
    surf.draw_rounded_outline(lay.workspace_badge, 5, c.line);
    let badge_clip = inset_rect(lay.workspace_badge, 8, 2);
    let ty = lay.workspace_badge.top + (lay.workspace_badge.height() - FONT_H) / 2;
    let badge_fg = if state.db.sqlite_meta.is_some() {
        c.emerald
    } else {
        c.muted
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        badge_clip.left,
        ty,
        &ws_text,
        badge_fg,
        badge_clip,
    );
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
        Rect::new(lay.toolbar.left, lay.toolbar.bottom - 1, lay.toolbar.right, lay.toolbar.bottom),
        c.line,
    );

    // Primary Run SQL button
    draw_button(
        surf,
        font,
        c,
        lay.btn_run_sql,
        "Run SQL",
        true,
        false,
        ov.hover == Some(Hit::BtnRunSql),
        ov.pressed == Some(Hit::BtnRunSql),
        true,
    );
    draw_button(
        surf,
        font,
        c,
        lay.btn_add_row,
        "Add Row",
        false,
        false,
        ov.hover == Some(Hit::BtnAddRow),
        ov.pressed == Some(Hit::BtnAddRow),
        !state.db.tables.is_empty(),
    );
    draw_button(
        surf,
        font,
        c,
        lay.btn_export_csv,
        "Export CSV",
        false,
        false,
        ov.hover == Some(Hit::BtnExportCsv),
        ov.pressed == Some(Hit::BtnExportCsv),
        true,
    );
    draw_button(
        surf,
        font,
        c,
        lay.btn_open_db,
        "Open /home DB",
        false,
        state.file_picker_open,
        ov.hover == Some(Hit::BtnOpenDb),
        ov.pressed == Some(Hit::BtnOpenDb),
        true,
    );
    draw_button(
        surf,
        font,
        c,
        lay.btn_clear_sql,
        "Clear Query",
        false,
        false,
        ov.hover == Some(Hit::BtnClearSql),
        ov.pressed == Some(Hit::BtnClearSql),
        true,
    );

    // Right-aligned execution timing pill
    let (pill_bg, pill_border, pill_fg) = match state.status_tone {
        StatusTone::Error => (c.danger_soft, c.danger, c.danger),
        StatusTone::Warn => (c.amber_soft, c.amber, c.amber),
        _ => (c.emerald_soft, c.emerald, c.emerald),
    };
    surf.fill_rounded_rect(lay.exec_badge, 5, pill_bg);
    surf.draw_rounded_outline(lay.exec_badge, 5, pill_border);
    let clip = inset_rect(lay.exec_badge, 8, 2);
    let ty = lay.exec_badge.top + (lay.exec_badge.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        clip.left,
        ty,
        &state.exec_status,
        pill_fg,
        clip,
    );
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    // 1. Tables card
    draw_card(surf, lay.sidebar_tables_card, c);
    let tables_hdr = format!("TABLES ({})", state.db.tables.len());
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.sidebar_tables_hdr.left,
        lay.sidebar_tables_hdr.top,
        &tables_hdr,
        c.accent,
        lay.sidebar_tables_hdr,
    );
    let vis_tables = state
        .db
        .tables
        .len()
        .saturating_sub(state.table_scroll)
        .min(VISIBLE_TABLES);
    for i in 0..vis_tables {
        let abs = state.table_scroll + i;
        let tbl = &state.db.tables[abs];
        let r = lay.table_rows[i];
        let sel = abs == state.selected_table;
        let hit = Hit::TableItem(i);
        let bg = if sel {
            c.sel_bg
        } else if ov.hover == Some(hit) {
            c.hover_bg
        } else {
            c.panel
        };
        surf.fill_rounded_rect(r, 4, bg);
        if sel {
            surf.fill_rect(Rect::new(r.left, r.top + 3, r.left + 3, r.bottom - 3), c.accent);
        }
        let ty = r.top + (r.height() - FONT_H) / 2;
        let name_clip = Rect::new(r.left + 10, r.top, r.right - 44, r.bottom);
        fonts::draw_text(
            surf,
            font,
            if sel { Weight::Bold } else { Weight::Regular },
            12,
            name_clip.left,
            ty,
            &tbl.name,
            c.text,
            name_clip,
        );
        // Row count chip
        let chip = Rect::new(r.right - 38, r.top + 3, r.right - 4, r.bottom - 3);
        surf.fill_rounded_rect(chip, 3, if sel { c.accent_soft } else { c.inset });
        let count_s = format!("{}", tbl.rows.len());
        draw_centered_text(
            surf,
            font,
            chip,
            &count_s,
            Weight::Bold,
            12,
            if sel { c.accent } else { c.muted },
        );
    }

    // 2. Column Schema Inspector card
    draw_card(surf, lay.sidebar_schema_card, c);
    let active_name = state
        .active_table()
        .map(|t| t.name.as_str())
        .unwrap_or("none");
    let schema_hdr = format!("COLUMNS · {active_name}");
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.sidebar_schema_hdr.left,
        lay.sidebar_schema_hdr.top,
        &schema_hdr,
        c.emerald,
        lay.sidebar_schema_hdr,
    );
    if let Some(tbl) = state.active_table() {
        for (i, col) in tbl.columns.iter().take(VISIBLE_SIDE_COLS).enumerate() {
            let r = lay.side_col_rows[i];
            if i % 2 == 1 {
                surf.fill_rect(r, c.zebra);
            }
            let ty = r.top + (r.height() - FONT_H) / 2;
            let name_clip = Rect::new(r.left + 6, r.top, r.right - 64, r.bottom);
            fonts::draw_text(
                surf,
                font,
                if col.primary_key { Weight::Bold } else { Weight::Regular },
                12,
                name_clip.left,
                ty,
                &col.name,
                c.text,
                name_clip,
            );
            let badge_txt = if col.primary_key {
                "PK INT"
            } else {
                col.short_type()
            };
            let (b_bg, b_fg) = type_badge_colors(col.short_type(), col.primary_key, c);
            let chip = Rect::new(r.right - 56, r.top + 1, r.right - 4, r.bottom - 1);
            surf.fill_rounded_rect(chip, 3, b_bg);
            draw_centered_text(surf, font, chip, badge_txt, Weight::Bold, 12, b_fg);
        }
        if tbl.columns.len() > VISIBLE_SIDE_COLS {
            let extra = tbl.columns.len() - VISIBLE_SIDE_COLS;
            let foot_txt = format!("+{extra} more");
            let foot = Rect::new(
                lay.sidebar_schema_card.left + 8,
                385,
                lay.sidebar_schema_card.right - 8,
                lay.sidebar_schema_card.bottom - 1,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                11,
                foot.left,
                foot.top + (foot.height() - FONT_H) / 2,
                &foot_txt,
                c.muted,
                foot,
            );
        }
    }

    // 3. Quick SQL Presets card
    draw_card(surf, lay.sidebar_presets_card, c);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.sidebar_presets_hdr.left,
        lay.sidebar_presets_hdr.top,
        "QUICK SQL PRESETS",
        c.amber,
        lay.sidebar_presets_hdr,
    );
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
        surf.draw_rounded_outline(
            r,
            4,
            if ov.hover == Some(hit) { c.accent } else { c.line },
        );
        let ty = r.top + (r.height() - FONT_H) / 2;
        let left_clip = Rect::new(r.left + 6, r.top, r.left + 96, r.bottom);
        let lbl_fit = truncate_px(Weight::Bold, 12, preset.label, left_clip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            left_clip.left,
            ty,
            &lbl_fit,
            c.text,
            left_clip,
        );
        let lbl_end = (left_clip.left + fonts::text_width(Weight::Bold, 12, &lbl_fit) + 6)
            .min(r.left + 98);
        let right_clip = Rect::new(lbl_end, r.top, r.right - 6, r.bottom);
        let desc_fit = truncate_px(Weight::Regular, 10, preset.desc, right_clip.width());
        let desc_w = fonts::text_width(Weight::Regular, 10, &desc_fit);
        let desc_x = (right_clip.right - desc_w).max(right_clip.left);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            10,
            desc_x,
            ty,
            &desc_fit,
            c.muted,
            right_clip,
        );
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

    // Compact SQL query bar
    draw_card(surf, lay.browse_sql_card, c);
    let badge = Rect::from_xywh(242, 115, 34, 22);
    surf.fill_rounded_rect(badge, 4, c.accent_soft);
    draw_centered_text(surf, font, badge, "SQL", Weight::Bold, 12, c.accent);

    draw_sql_input_box(
        surf,
        font,
        c,
        lay.browse_sql_input,
        &state.sql_query,
        state.sql_caret,
        state.focus == FocusTarget::SqlEditor,
        false,
    );

    // Data grid card
    draw_card(surf, lay.browse_grid_card, c);
    let tbl_title = state
        .active_table()
        .map(|t| t.name.as_str())
        .unwrap_or("Result");
    let hdr_summary = if state.showing_custom_result {
        format!(
            "Query Result  ·  {} cols  ·  {} rows",
            state.result.columns.len(),
            state.result.rows.len()
        )
    } else {
        format!(
            "Table: {tbl_title}  ·  {} cols  ·  {} rows",
            state.result.columns.len(),
            state.result.rows.len()
        )
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.browse_summary.left,
        lay.browse_summary.top + 2,
        &hdr_summary,
        c.text,
        lay.browse_summary,
    );

    draw_button(
        surf,
        font,
        c,
        lay.btn_delete_row,
        "Del Row",
        false,
        false,
        ov.hover == Some(Hit::BtnDeleteRow),
        ov.pressed == Some(Hit::BtnDeleteRow),
        state.can_delete_selected_row(),
    );
    draw_button(
        surf,
        font,
        c,
        lay.browse_scroll_up,
        "^",
        false,
        false,
        ov.hover == Some(Hit::BtnScrollUp),
        ov.pressed == Some(Hit::BtnScrollUp),
        state.scroll_row > 0,
    );
    draw_button(
        surf,
        font,
        c,
        lay.browse_scroll_down,
        "v",
        false,
        false,
        ov.hover == Some(Hit::BtnScrollDown),
        ov.pressed == Some(Hit::BtnScrollDown),
        state.scroll_row + BROWSE_VISIBLE_ROWS < state.result.rows.len(),
    );

    draw_data_grid(
        surf,
        font,
        c,
        state,
        ov,
        lay.browse_col_hdr,
        &lay.browse_rows,
    );
}

fn draw_sql_mode(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    // Multi-line SQL Editor Card
    draw_card(surf, lay.sql_editor_card, c);
    let hdr_rect = Rect::from_xywh(242, 108, 420, 18);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        hdr_rect.left,
        hdr_rect.top,
        "SQL QUERY EDITOR",
        c.accent,
        hdr_rect,
    );
    let hint_rect = Rect::from_xywh(650, 108, 174, 18);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        hint_rect.left,
        hint_rect.top,
        "Ctrl+Enter to execute",
        c.muted,
        hint_rect,
    );

    draw_sql_input_box(
        surf,
        font,
        c,
        lay.sql_editor_box,
        &state.sql_query,
        state.sql_caret,
        state.focus == FocusTarget::SqlEditor,
        true,
    );

    // Result Grid Card
    draw_card(surf, lay.sql_grid_card, c);
    let res_hdr = format!(
        "QUERY RESULTS  ·  {} cols  ·  {} rows  ·  {}",
        state.result.columns.len(),
        state.result.rows.len(),
        state.exec_status
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.sql_summary.left,
        lay.sql_summary.top + 2,
        &res_hdr,
        c.text,
        lay.sql_summary,
    );
    draw_button(
        surf,
        font,
        c,
        lay.sql_scroll_up,
        "^",
        false,
        false,
        ov.hover == Some(Hit::BtnScrollUp),
        ov.pressed == Some(Hit::BtnScrollUp),
        state.scroll_row > 0,
    );
    draw_button(
        surf,
        font,
        c,
        lay.sql_scroll_down,
        "v",
        false,
        false,
        ov.hover == Some(Hit::BtnScrollDown),
        ov.pressed == Some(Hit::BtnScrollDown),
        state.scroll_row + SQL_VISIBLE_ROWS < state.result.rows.len(),
    );

    draw_data_grid(surf, font, c, state, ov, lay.sql_col_hdr, &lay.sql_rows);
}

fn draw_schema_mode(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
    ov: &RenderOverlay,
) {
    let lay = &state.layout;

    // 1. Top Schema Columns Table
    draw_card(surf, lay.schema_cols_card, c);
    if let Some(tbl) = state.active_table() {
        let hdr = format!(
            "TABLE SCHEMA: {}  ·  {} columns  ·  {} rows  ·  {}",
            tbl.name,
            tbl.columns.len(),
            tbl.rows.len(),
            tbl.source_note
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            lay.schema_summary.left,
            lay.schema_summary.top + 3,
            &hdr,
            c.text,
            lay.schema_summary,
        );

        // Column headers
        surf.fill_rect(lay.schema_col_hdr, c.hdr_bg);
        surf.fill_rect(
            Rect::new(
                lay.schema_col_hdr.left,
                lay.schema_col_hdr.bottom - 1,
                lay.schema_col_hdr.right,
                lay.schema_col_hdr.bottom,
            ),
            c.grid_line,
        );
        let splits = [236, 390, 488, 636, 830];
        let titles = ["Column Name", "Type", "Constraints", "Sample Value"];
        for (idx, title) in titles.iter().enumerate() {
            let cell = Rect::new(
                splits[idx] + 8,
                lay.schema_col_hdr.top + 4,
                splits[idx + 1] - 6,
                lay.schema_col_hdr.bottom - 2,
            );
            fonts::draw_text(surf, font, Weight::Bold, 12, cell.left, cell.top, title, c.accent, cell);
        }

        for (i, col) in tbl.columns.iter().take(SCHEMA_VISIBLE_COLS).enumerate() {
            let r = lay.schema_col_rows[i];
            let sel = i == state.selected_schema_col;
            let bg = if sel {
                c.sel_bg
            } else if ov.hover == Some(Hit::SchemaColRow(i)) {
                c.hover_bg
            } else if i % 2 == 1 {
                c.zebra
            } else {
                c.panel
            };
            surf.fill_rect(r, bg);
            surf.fill_rect(Rect::new(r.left, r.bottom - 1, r.right, r.bottom), c.grid_line);
            let ty = r.top + (r.height() - FONT_H) / 2;

            // Col name
            let c0 = Rect::new(splits[0] + 8, r.top, splits[1] - 6, r.bottom);
            fonts::draw_text(surf, font, Weight::Bold, 12, c0.left, ty, &col.name, c.text, c0);

            // Type pill
            let (tb, tf) = type_badge_colors(col.short_type(), col.primary_key, c);
            let pill = Rect::new(splits[1] + 6, r.top + 3, splits[2] - 12, r.bottom - 3);
            surf.fill_rounded_rect(pill, 4, tb);
            draw_centered_text(surf, font, pill, &col.col_type, Weight::Bold, 12, tf);

            // Constraints
            let c2 = Rect::new(splits[2] + 8, r.top, splits[3] - 6, r.bottom);
            let cons = col.constraints_label();
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                c2.left,
                ty,
                &cons,
                if col.primary_key { c.violet } else { c.muted },
                c2,
            );

            // Sample value from row 0
            let sample = tbl
                .rows
                .first()
                .and_then(|row| row.get(i))
                .map(|v| v.display())
                .unwrap_or_else(|| String::from("-"));
            let c3 = Rect::new(splits[3] + 8, r.top, splits[4] - 6, r.bottom);
            fonts::draw_text(surf, font, Weight::Regular, 12, c3.left, ty, &sample, c.emerald, c3);
        }
        if tbl.columns.len() > SCHEMA_VISIBLE_COLS {
            let extra = tbl.columns.len() - SCHEMA_VISIBLE_COLS;
            let more_txt = format!("+{extra} more column(s)");
            let foot = Rect::new(
                lay.schema_cols_card.left + 10,
                310,
                lay.schema_cols_card.right - 10,
                lay.schema_cols_card.bottom - 1,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                11,
                foot.left,
                foot.top + (foot.height() - FONT_H) / 2,
                &more_txt,
                c.muted,
                foot,
            );
        }

        // 2. Bottom Left: CREATE TABLE DDL card
        draw_card(surf, lay.schema_ddl_card, c);
        let ddl_hdr = Rect::from_xywh(242, lay.schema_ddl_card.top + 5, 280, 18);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            ddl_hdr.left,
            ddl_hdr.top,
            "CREATE TABLE DDL",
            c.accent,
            ddl_hdr,
        );
        surf.fill_rounded_rect(lay.schema_ddl_box, 5, c.inset);
        surf.draw_rounded_outline(lay.schema_ddl_box, 5, c.line);
        let ddl = tbl.create_sql();
        let mut y = lay.schema_ddl_box.top + 8;
        let clip = inset_rect(lay.schema_ddl_box, 8, 6);
        for line in ddl.lines() {
            if y + FONT_H > clip.bottom {
                break;
            }
            let fg = if line.starts_with("CREATE") || line.starts_with(");") {
                c.accent
            } else {
                c.text
            };
            fonts::draw_text(surf, font, Weight::Regular, 12, clip.left, y, line, fg, clip);
            y += 18;
        }
    }

    // 3. Bottom Right: SQLite3 Binary Format Inspector card
    draw_card(surf, lay.sqlite_info_card, c);
    let sq_hdr = Rect::from_xywh(544, lay.sqlite_info_card.top + 5, 280, 18);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        sq_hdr.left,
        sq_hdr.top,
        "SQLITE3 FORMAT INSPECTOR",
        c.emerald,
        sq_hdr,
    );
    surf.fill_rounded_rect(lay.sqlite_info_box, 5, c.inset);
    surf.draw_rounded_outline(lay.sqlite_info_box, 5, c.line);
    let clip = inset_rect(lay.sqlite_info_box, 8, 6);
    let mut y = clip.top + 2;

    if let Some(meta) = &state.db.sqlite_meta {
        let lines = [
            (String::from("File"), meta.source_name.clone(), c.text),
            (String::from("Magic"), String::from("SQLite format 3"), c.emerald),
            (
                String::from("Page Size"),
                format!("{} B ({} pages)", meta.header.page_size, meta.header.database_pages),
                c.accent,
            ),
            (
                String::from("Encoding"),
                format!(
                    "{} · {}",
                    meta.header.encoding.label(),
                    meta.header.journal_mode_label()
                ),
                c.text,
            ),
            (
                String::from("Schema"),
                format!(
                    "v{} · cookie {} · SQLite {}",
                    meta.header.schema_format,
                    meta.header.schema_cookie,
                    meta.header.sqlite_version_string()
                ),
                c.amber,
            ),
            (
                String::from("Size"),
                format_bytes(meta.header.file_bytes as u64),
                c.muted,
            ),
        ];
        for (k, v, fg) in &lines {
            if y + FONT_H > clip.bottom {
                break;
            }
            let k_clip = Rect::new(clip.left, y, clip.left + 74, y + FONT_H);
            let v_clip = Rect::new(clip.left + 76, y, clip.right, y + FONT_H);
            fonts::draw_text(surf, font, Weight::Bold, 12, k_clip.left, y, k, c.muted, k_clip);
            fonts::draw_text(surf, font, Weight::Regular, 12, v_clip.left, y, v, *fg, v_clip);
            y += 18;
        }
        y += 4;
        if y + FONT_H <= clip.bottom {
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                clip.left,
                y,
                "sqlite_master objects:",
                c.accent,
                clip,
            );
            y += 18;
            for entry in meta.master_entries.iter().take(3) {
                if y + FONT_H > clip.bottom {
                    break;
                }
                let line = format!("[{}] {} (pg {})", entry.obj_type, entry.name, entry.rootpage);
                fonts::draw_text(surf, font, Weight::Regular, 12, clip.left, y, &line, c.text, clip);
                y += 18;
            }
        }
    } else {
        let hints = [
            ("Status:", "Built-in workspace active", c.text),
            ("Engine:", "Pure no_std SQL + SQLite3", c.accent),
            ("Inspect:", "Click 'Open /home DB'", c.emerald),
            ("Formats:", ".db, .sqlite, .csv, .tsv", c.amber),
            ("Sample:", "sample.db seeded in", c.muted),
            ("Dir:", APPDATA_DIR, c.muted),
        ];
        for (k, v, fg) in hints {
            if y + FONT_H > clip.bottom {
                break;
            }
            let k_clip = Rect::new(clip.left, y, clip.left + 64, y + FONT_H);
            let v_clip = Rect::new(clip.left + 66, y, clip.right, y + FONT_H);
            fonts::draw_text(surf, font, Weight::Bold, 12, k_clip.left, y, k, c.muted, k_clip);
            fonts::draw_text(surf, font, Weight::Regular, 12, v_clip.left, y, v, fg, v_clip);
            y += 22;
        }
    }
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

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        lay.file_hdr.left,
        lay.file_hdr.top + 4,
        "Open /home SQLite3 Database or CSV/TSV",
        c.accent,
        lay.file_hdr,
    );
    draw_button(
        surf,
        font,
        c,
        lay.btn_file_rescan,
        "Rescan",
        false,
        false,
        ov.hover == Some(Hit::BtnFileRescan),
        ov.pressed == Some(Hit::BtnFileRescan),
        true,
    );
    draw_button(
        surf,
        font,
        c,
        lay.btn_file_close,
        "Back to Data",
        true,
        false,
        ov.hover == Some(Hit::BtnFileClose),
        ov.pressed == Some(Hit::BtnFileClose),
        true,
    );

    let sub = Rect::from_xywh(242, 146, 582, 22);
    let sub_txt = format!(
        "Scanned /home & {APPDATA_DIR}  ·  {} file(s) found  ·  Click any file to load",
        state.discovered_files.len()
    );
    fonts::draw_text(surf, font, Weight::Regular, 12, sub.left, sub.top + 2, &sub_txt, c.muted, sub);

    if state.discovered_files.is_empty() {
        let empty = Rect::from_xywh(242, 200, 582, 48);
        surf.fill_rounded_rect(empty, 6, c.inset);
        surf.draw_rounded_outline(empty, 6, c.line);
        draw_centered_text(
            surf,
            font,
            empty,
            "No .db, .sqlite, .csv, or .tsv files found in /home yet. Export CSV or place a .db file in /home.",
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

        let (b_bg, b_fg) = match f.kind {
            DiscoveredKind::Sqlite3 => (c.emerald_soft, c.emerald),
            DiscoveredKind::Csv => (c.accent_soft, c.accent),
            DiscoveredKind::Tsv => (c.violet_soft, c.violet),
        };
        let badge = Rect::new(r.left + 8, r.top + 6, r.left + 74, r.bottom - 6);
        surf.fill_rounded_rect(badge, 4, b_bg);
        draw_centered_text(surf, font, badge, f.kind.badge(), Weight::Bold, 12, b_fg);

        let name_rect = Rect::new(r.left + 84, r.top + 3, r.right - 90, r.top + 19);
        let path_rect = Rect::new(r.left + 84, r.top + 17, r.right - 90, r.bottom - 2);
        let size_rect = Rect::new(r.right - 84, r.top + 8, r.right - 8, r.bottom - 8);

        fonts::draw_text(surf, font, Weight::Bold, 12, name_rect.left, name_rect.top, &f.name, c.text, name_rect);
        fonts::draw_text(surf, font, Weight::Regular, 12, path_rect.left, path_rect.top, &f.path, c.muted, path_rect);
        let sz = format_bytes(f.size);
        draw_centered_text(surf, font, size_rect, &sz, Weight::Regular, 12, c.muted);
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
    let cols = &state.result.columns;
    surf.fill_rect(hdr_rect, c.hdr_bg);
    surf.fill_rect(
        Rect::new(hdr_rect.left, hdr_rect.bottom - 1, hdr_rect.right, hdr_rect.bottom),
        c.grid_line,
    );

    if cols.is_empty() {
        let empty = Rect::new(
            hdr_rect.left + 12,
            hdr_rect.bottom + 24,
            hdr_rect.right - 12,
            hdr_rect.bottom + 64,
        );
        draw_centered_text(surf, font, empty, "No columns to display.", Weight::Regular, 12, c.muted);
        return;
    }

    let col_widths = compute_col_widths(cols, &state.result.rows, hdr_rect.width());
    let mut x = hdr_rect.left;
    let h_ty = hdr_rect.top + (hdr_rect.height() - FONT_H) / 2;
    for (ci, cname) in cols.iter().enumerate() {
        let w = col_widths[ci];
        let pad_l = if ci == 0 { 12 } else { 6 };
        let cell = Rect::new(x + pad_l, hdr_rect.top, (x + w - 4).min(hdr_rect.right), hdr_rect.bottom);
        fonts::draw_text(surf, font, Weight::Bold, 12, cell.left, h_ty, cname, c.accent, cell);
        x += w;
        if ci + 1 < cols.len() && x < hdr_rect.right {
            surf.fill_rect(Rect::new(x, hdr_rect.top + 3, x + 1, hdr_rect.bottom - 3), c.grid_line);
        }
    }

    if state.result.rows.is_empty() {
        let empty = Rect::new(
            hdr_rect.left + 12,
            hdr_rect.bottom + 24,
            hdr_rect.right - 12,
            hdr_rect.bottom + 64,
        );
        draw_centered_text(
            surf,
            font,
            empty,
            "Query returned 0 rows.",
            Weight::Regular,
            12,
            c.muted,
        );
        return;
    }

    for (vis_i, r) in row_rects.iter().enumerate() {
        let abs_row = state.scroll_row + vis_i;
        let Some(row) = state.result.rows.get(abs_row) else {
            break;
        };
        let sel = abs_row == state.selected_row;
        let hovered = ov.hover == Some(Hit::GridRow(vis_i));
        let bg = if sel {
            c.sel_bg
        } else if hovered {
            c.hover_bg
        } else if abs_row % 2 == 1 {
            c.zebra
        } else {
            c.panel
        };
        surf.fill_rect(*r, bg);
        if sel {
            surf.fill_rect(Rect::new(r.left, r.top, r.left + 3, r.bottom), c.accent);
        }
        surf.fill_rect(Rect::new(r.left, r.bottom - 1, r.right, r.bottom), c.grid_line);

        let ty = r.top + (r.height() - FONT_H) / 2;
        let mut cx = hdr_rect.left;
        for (ci, w) in col_widths.iter().enumerate() {
            let val = row.get(ci).unwrap_or(&Value::Null);
            let txt = val.display();
            let fg = cell_value_color(val, &txt, c);
            // Extra 6px left inset on col 0 keeps row 1's cyan selection bar well clear of text.
            let pad_l = if ci == 0 { 12 } else { 6 };
            let cell = Rect::new(cx + pad_l, r.top, (cx + *w - 4).min(r.right), r.bottom);
            fonts::draw_text(surf, font, Weight::Regular, 12, cell.left, ty, &txt, fg, cell);
            cx += *w;
            if ci + 1 < col_widths.len() && cx < r.right {
                surf.fill_rect(Rect::new(cx, r.top + 3, cx + 1, r.bottom - 3), c.grid_line);
            }
        }
    }
}

fn compute_col_widths(cols: &[String], rows: &[Vec<Value>], total_w: i32) -> Vec<i32> {
    let n = cols.len().max(1);
    let mut weights: Vec<i32> = Vec::with_capacity(n);
    let mut weight_sum: i32 = 0;

    for (ci, col) in cols.iter().enumerate() {
        let low = col.to_ascii_lowercase();
        let mut w = (col.len() as i32).clamp(4, 18);
        if low == "id" {
            w = 4;
        } else if low == "title" || low == "sql" || low == "source" {
            w = 24;
        } else {
            for r in rows.iter().take(8) {
                if let Some(v) = r.get(ci) {
                    w = w.max((v.display().len() as i32).min(20));
                }
            }
        }
        weights.push(w);
        weight_sum += w;
    }

    let mut out = Vec::with_capacity(n);
    let mut used = 0i32;
    let min_col_w = 42i32.min(total_w / (n as i32).max(1));
    for (i, &w) in weights.iter().enumerate() {
        let px = if i + 1 == n {
            (total_w - used).max(min_col_w)
        } else {
            let share = (total_w * w) / weight_sum.max(1);
            share.max(min_col_w)
        };
        out.push(px);
        used += px;
    }
    out
}

fn cell_value_color(val: &Value, txt: &str, c: &Palette) -> Color {
    match val {
        Value::Null => c.muted,
        Value::Int(_) => c.accent,
        Value::Dec(_) => c.amber,
        Value::Text(_) => {
            let low = txt.to_ascii_lowercase();
            if low == "active" || low == "done" || low == "ok" || low == "verified" {
                c.emerald
            } else if low == "pending" || low == "beta" || low == "warn" || low == "medium" {
                c.amber
            } else if low == "high" || low == "error" || low == "blocked" {
                c.danger
            } else if low == "in_progress" || low == "development" {
                c.accent
            } else {
                c.text
            }
        }
    }
}

fn draw_sql_input_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    rect: Rect,
    text: &str,
    caret: usize,
    focused: bool,
    multiline: bool,
) {
    surf.fill_rounded_rect(rect, 5, c.inset);
    surf.draw_rounded_outline(rect, 5, if focused { c.accent } else { c.line });
    if focused {
        surf.draw_rounded_outline(inset_rect(rect, 1, 1), 4, c.accent);
    }

    let clip = inset_rect(rect, 8, 4);
    if text.is_empty() && !focused {
        let ty = if multiline {
            clip.top + 4
        } else {
            rect.top + (rect.height() - FONT_H) / 2
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            clip.left,
            ty,
            "Enter SQL query (SELECT, INSERT, UPDATE, DELETE, CREATE TABLE, SHOW TABLES)...",
            c.muted,
            clip,
        );
        return;
    }

    if !multiline {
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        let flat = text.replace('\n', " ");
        let safe_caret = caret.min(flat.len());
        let caret_prefix = if flat.is_char_boundary(safe_caret) {
            &flat[..safe_caret]
        } else {
            &flat
        };
        let caret_px = fonts::text_width(Weight::Regular, 12, caret_prefix);
        let max_w = clip.width().saturating_sub(6);
        let scroll_x = if caret_px > max_w { caret_px - max_w } else { 0 };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            clip.left - scroll_x,
            ty,
            &flat,
            c.text,
            clip,
        );
        if focused {
            let cx = (clip.left + caret_px - scroll_x).clamp(clip.left, clip.right - 2);
            surf.fill_rect(Rect::new(cx, ty + 1, cx + 2, ty + FONT_H - 1), c.accent);
        }
        return;
    }

    // Multi-line wrapped SQL editor with line numbers
    let gutter_w = 24i32;
    surf.fill_rect(
        Rect::new(rect.left + 2, rect.top + 2, rect.left + gutter_w, rect.bottom - 2),
        c.hdr_bg,
    );
    let text_clip = Rect::new(rect.left + gutter_w + 6, rect.top + 5, rect.right - 6, rect.bottom - 5);
    let lines = wrap_sql_lines(text, 70);
    let mut y = text_clip.top;
    let mut byte_cursor = 0usize;
    let mut drew_caret = false;
    for (line_idx, (line_str, start_byte, end_byte)) in lines.iter().take(4).enumerate() {
        let ln_s = format!("{}", line_idx + 1);
        let ln_clip = Rect::new(rect.left + 4, y, rect.left + gutter_w - 2, y + FONT_H);
        fonts::draw_text(surf, font, Weight::Regular, 12, ln_clip.left, y, &ln_s, c.muted, ln_clip);

        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            text_clip.left,
            y,
            line_str,
            c.text,
            text_clip,
        );

        if focused && !drew_caret && caret >= *start_byte && caret <= *end_byte {
            let rel = caret.saturating_sub(*start_byte).min(line_str.len());
            let prefix = if line_str.is_char_boundary(rel) {
                &line_str[..rel]
            } else {
                line_str.as_str()
            };
            let cx = (text_clip.left + fonts::text_width(Weight::Regular, 12, prefix))
                .clamp(text_clip.left, text_clip.right - 2);
            surf.fill_rect(Rect::new(cx, y + 1, cx + 2, y + FONT_H - 1), c.accent);
            drew_caret = true;
        }
        byte_cursor = *end_byte;
        y += 19;
    }
    if focused && !drew_caret && byte_cursor <= text.len() {
        let cy = (y - 19).max(text_clip.top);
        surf.fill_rect(
            Rect::new(text_clip.left, cy + 1, text_clip.left + 2, cy + FONT_H - 1),
            c.accent,
        );
    }
}

fn wrap_sql_lines(text: &str, max_chars: usize) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let bytes = text.as_bytes();
    while start < text.len() {
        let rest = &text[start..];
        if let Some(nl) = rest.find('\n') {
            let seg = &rest[..nl];
            if seg.chars().count() <= max_chars {
                out.push((String::from(seg), start, start + nl));
                start += nl + 1;
                continue;
            }
        }
        let mut end = start;
        let mut count = 0usize;
        let mut last_space = None;
        for (off, ch) in rest.char_indices() {
            if ch == '\n' {
                end = start + off;
                break;
            }
            if ch == ' ' {
                last_space = Some(start + off);
            }
            count += 1;
            end = start + off + ch.len_utf8();
            if count >= max_chars {
                if let Some(sp) = last_space {
                    if sp > start + max_chars / 2 {
                        end = sp + 1;
                    }
                }
                break;
            }
        }
        out.push((String::from(text[start..end].trim_end_matches('\n')), start, end));
        start = end;
        if start < bytes.len() && bytes[start] == b'\n' {
            start += 1;
        }
    }
    if out.is_empty() {
        out.push((String::new(), 0, 0));
    }
    out
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    state: &TableDbState,
) {
    let lay = &state.layout;
    surf.fill_rect(lay.status_bar, c.panel);
    surf.fill_rect(
        Rect::new(lay.status_bar.left, lay.status_bar.top, lay.status_bar.right, lay.status_bar.top + 1),
        c.line,
    );

    let dot_color = match state.status_tone {
        StatusTone::Ok => c.emerald,
        StatusTone::Info => c.accent,
        StatusTone::Warn => c.amber,
        StatusTone::Error => c.danger,
    };
    let dot_cy = lay.status_bar.top + lay.status_bar.height() / 2;
    surf.fill_circle(lay.status_left.left + 5, dot_cy, 4, dot_color, lay.status_bar);

    let msg_clip = Rect::new(
        lay.status_left.left + 16,
        lay.status_left.top,
        lay.status_left.right,
        lay.status_left.bottom,
    );
    let ty = lay.status_bar.top + (lay.status_bar.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        msg_clip.left,
        ty,
        &state.status_msg,
        c.text,
        msg_clip,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        lay.status_right.left,
        ty,
        "Ctrl+Enter Run  ·  F2 SQL  ·  Alt+1-3 Tabs",
        c.muted,
        lay.status_right,
    );
}

fn truncate_px(weight: Weight, px: u16, s: &str, max_w: i32) -> String {
    if max_w <= 0 || s.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, s) <= max_w {
        return String::from(s);
    }
    let ell = "…";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let mut end = 0usize;
    for (idx, ch) in s.char_indices() {
        let next = idx + ch.len_utf8();
        if fonts::text_width(weight, px, &s[..next]) + ell_w > max_w {
            break;
        }
        end = next;
    }
    let mut out = String::from(s[..end].trim_end());
    out.push_str(ell);
    out
}

fn draw_card(surf: &mut SurfaceMut<'_>, rect: Rect, c: &Palette) {
    surf.fill_rounded_rect(rect, 6, c.panel);
    surf.draw_rounded_outline(rect, 6, c.line);
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Palette,
    rect: Rect,
    label: &str,
    primary: bool,
    active: bool,
    hovered: bool,
    pressed: bool,
    enabled: bool,
) {
    let (bg, border, fg) = if !enabled {
        (c.inset, c.line, c.muted)
    } else if primary {
        if pressed {
            (c.accent_soft, c.accent, c.accent)
        } else {
            (c.accent, c.accent, c.accent_text)
        }
    } else if active {
        (c.accent_soft, c.accent, c.accent)
    } else if pressed {
        (c.pressed_bg, c.accent, c.text)
    } else if hovered {
        (c.hover_bg, c.accent, c.text)
    } else {
        (c.raised, c.line, c.text)
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    draw_centered_text(
        surf,
        font,
        rect,
        label,
        if primary || active {
            Weight::Bold
        } else {
            Weight::Regular
        },
        12,
        fg,
    );
}

fn type_badge_colors(short_type: &str, pk: bool, c: &Palette) -> (Color, Color) {
    if pk {
        (c.violet_soft, c.violet)
    } else {
        match short_type {
            "INT" => (c.accent_soft, c.accent),
            "REAL" => (c.amber_soft, c.amber),
            _ => (c.emerald_soft, c.emerald),
        }
    }
}

fn draw_centered_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    weight: Weight,
    px: u16,
    fg: Color,
) {
    let w = fonts::text_width(weight, px, text);
    let x = rect.left + ((rect.width() - w) / 2).max(4);
    let y = rect.top + (rect.height() - FONT_H) / 2;
    let clip = inset_rect(rect, 3, 1);
    fonts::draw_text(surf, font, weight, px, x, y, text, fg, clip);
}

fn inset_rect(r: Rect, dx: i32, dy: i32) -> Rect {
    Rect::new(r.left + dx, r.top + dy, r.right - dx, r.bottom - dy)
}
