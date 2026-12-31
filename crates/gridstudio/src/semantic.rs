//! OS-Native Semantic Control v3 tree builder (`<= 72` nodes), declarative command catalog,
//! `schema_json` generator, and `OP_SEMANTIC_ACT` router for GridStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST,
    CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED,
    ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;

use crate::{
    engine::{ChartType, NumberFormat, TextAlign},
    formula::{col_to_letters, CellAddr, SUPPORTED_FUNCTIONS},
    layout::{FocusTarget, Hit, SideTab, MAX_VISIBLE_FILES, MAX_VISIBLE_SHEETS, VISIBLE_ROWS},
    state::{AppEffect, GridState, StatusTone},
};

// Deterministic Semantic Node IDs (NID_APP_CTL = 1 is reserved by app_semantic)
pub const NID_BTN_NEW: u32 = 10;
pub const NID_BTN_OPEN: u32 = 11;
pub const NID_BTN_SAVE_XLSX: u32 = 12;
pub const NID_BTN_EXPORT_CSV: u32 = 13;
pub const NID_BTN_EXPORT_PDF: u32 = 14;
pub const NID_BTN_AUTOSUM: u32 = 15;
pub const NID_BTN_BOLD: u32 = 16;
pub const NID_BTN_FORMAT: u32 = 17;
pub const NID_BTN_ALIGN: u32 = 18;
pub const NID_BTN_SORT_ASC: u32 = 19;
pub const NID_BTN_SORT_DESC: u32 = 20;
pub const NID_BTN_ADD_ROW: u32 = 21;
pub const NID_BTN_ADD_COL: u32 = 22;
pub const NID_BTN_CHART_MODE: u32 = 23;
pub const NID_BTN_UNDO: u32 = 24;
pub const NID_BTN_REDO: u32 = 25;

pub const NID_FORMULA_INPUT: u32 = 30;
pub const NID_FILTER_INPUT: u32 = 31;
pub const NID_PATH_INPUT: u32 = 32;
pub const NID_CELL_BADGE: u32 = 33;

pub const NID_SHEET_TAB_BASE: u32 = 40; // 40..45
pub const NID_BTN_ADD_SHEET: u32 = 48;
pub const NID_BTN_DEL_SHEET: u32 = 49;

pub const NID_SIDE_TAB_CHART: u32 = 50;
pub const NID_SIDE_TAB_FILES: u32 = 51;
pub const NID_CHART_BAR: u32 = 52;
pub const NID_CHART_LINE: u32 = 53;
pub const NID_CHART_PIE: u32 = 54;
pub const NID_FILE_REFRESH: u32 = 55;
pub const NID_FILE_ROW_BASE: u32 = 56; // 56..63 (up to 8 visible file items)
pub const NID_CHART_CANVAS: u32 = 64;
pub const NID_FILES_LIST: u32 = 65;

pub const NID_DOCUMENT: u32 = 70;
pub const NID_VSCROLL: u32 = 71;
pub const NID_HSCROLL: u32 = 72;
pub const NID_STATUS: u32 = 90;

/// Up to 24 interactive visible grid cell items (4 cols x 6 rows around cursor/top-left).
pub const NID_GRID_CELL_BASE: u32 = 100; // 100..123
const SEM_CELL_COLS: usize = 4;
const SEM_CELL_ROWS: usize = 6;

/// Complete declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id = 1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "cell.select",
        args: "<A1>",
        summary: "Select cell by A1 address",
    },
    CommandSpec {
        verb: "cell.set",
        args: "<A1> <EXPR>",
        summary: "Set cell literal or Excel formula",
    },
    CommandSpec {
        verb: "cell.clear",
        args: "[A1]",
        summary: "Clear active or named cell",
    },
    CommandSpec {
        verb: "cell.bold",
        args: "[on|off|toggle]",
        summary: "Set or toggle active cell bold",
    },
    CommandSpec {
        verb: "cell.format",
        args: "<auto|currency|percent|fixed|integer|next>",
        summary: "Set or cycle cell number format",
    },
    CommandSpec {
        verb: "cell.align",
        args: "<auto|left|center|right|next>",
        summary: "Set or cycle cell alignment",
    },
    CommandSpec {
        verb: "formula",
        args: "<EXPR>",
        summary: "Write formula or value to active cell",
    },
    CommandSpec {
        verb: "autosum",
        args: "",
        summary: "Insert AutoSum formula at cursor",
    },
    CommandSpec {
        verb: "filter",
        args: "[QUERY]",
        summary: "Filter rows (empty clears filter)",
    },
    CommandSpec {
        verb: "sort",
        args: "<asc|desc> [col=<A|idx>]",
        summary: "Sort data rows by active or named column",
    },
    CommandSpec {
        verb: "row.add",
        args: "",
        summary: "Append row to active worksheet",
    },
    CommandSpec {
        verb: "col.add",
        args: "",
        summary: "Append column to active worksheet",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|left|right|top|bottom|page_up|page_down>",
        summary: "Scroll spreadsheet viewport",
    },
    CommandSpec {
        verb: "sheet.select",
        args: "<idx|name>",
        summary: "Switch active worksheet",
    },
    CommandSpec {
        verb: "sheet.add",
        args: "[NAME]",
        summary: "Add new worksheet",
    },
    CommandSpec {
        verb: "sheet.rename",
        args: "<NAME>",
        summary: "Rename active worksheet",
    },
    CommandSpec {
        verb: "sheet.delete",
        args: "",
        summary: "Delete active worksheet",
    },
    CommandSpec {
        verb: "chart",
        args: "<bar|line|pie|off|next>",
        summary: "Set or cycle live chart visualization",
    },
    CommandSpec {
        verb: "sidebar",
        args: "<chart|files>",
        summary: "Switch right sidebar panel",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last workbook edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "new",
        args: "",
        summary: "Reset to 3-sheet starter workbook",
    },
    CommandSpec {
        verb: "path",
        args: "<PATH>",
        summary: "Set active workbook file path",
    },
    CommandSpec {
        verb: "open",
        args: "[PATH]",
        summary: "Open .xlsx/.csv/.tsv from /home",
    },
    CommandSpec {
        verb: "save",
        args: "[PATH]",
        summary: "Save workbook as OOXML .xlsx",
    },
    CommandSpec {
        verb: "export.csv",
        args: "[PATH]",
        summary: "Export active sheet as CSV",
    },
    CommandSpec {
        verb: "export.pdf",
        args: "[PATH]",
        summary: "Export workbook as PDF",
    },
    CommandSpec {
        verb: "files.refresh",
        args: "",
        summary: "Refresh /home spreadsheet file list",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available GridStudio commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh workbook and active cell status",
    },
];

fn sem_cell_origin(state: &GridState) -> (usize, usize) {
    let s = state.workbook.active_sheet();
    let max_vc = state.layout.visible_cols.saturating_sub(SEM_CELL_COLS);
    let max_vr = VISIBLE_ROWS.saturating_sub(SEM_CELL_ROWS);
    let rel_c = s.cursor_col.saturating_sub(s.scroll_col);
    let rel_r = s.cursor_row.saturating_sub(s.scroll_row);
    let vc0 = rel_c.saturating_sub(1).min(max_vc);
    let vr0 = rel_r.saturating_sub(1).min(max_vr);
    (vc0, vr0)
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for GridStudio.
pub fn schema_json(state: &GridState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("gridstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst` (used when
/// bridging `dispatch_semantic_act_logged` / `dispatch_action_logged` with `GridState`).
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, fallback_act_id: u32) {
    for e in src.entries() {
        let aid = if e.act_id != 0 { e.act_id } else { fallback_act_id };
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                aid,
                e.kind,
                e.level,
                e.actor,
                e.sensitive,
                e.no_coalesce,
                &e.verb,
                &e.target,
                &e.detail,
            );
        }
    }
}

fn push_toggle_button(
    t: &mut SemanticTree,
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
    t.push(id, Role::Button, st, rect, label, "");
}

pub fn build_semantic_tree(state: &GridState) -> SemanticTree {
    let mut t = SemanticTree::new();
    let lay = &state.layout;
    let sheet = state.workbook.active_sheet();
    let cur = sheet.cell_or_default(sheet.cursor_col, sheet.cursor_row);
    let addr = CellAddr {
        col: sheet.cursor_col,
        row: sheet.cursor_row,
    }
    .format_a1();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command)
    let ctl_summary = format!(
        "sheet={} cell={}={} | {} sheets | {} | {}",
        sheet.name,
        addr,
        cur.display_text(),
        state.workbook.sheets.len(),
        state.chart_mode.toolbar_label(),
        if state.workbook.dirty { "MOD" } else { "SAVED" }
    );
    t.app_control(lay.app_control, "GridStudio Control", &ctl_summary);

    // 1. Toolbar buttons (16 nodes)
    t.button(NID_BTN_NEW, lay.btn_new, "New Workbook", true, false);
    t.button(
        NID_BTN_OPEN,
        lay.btn_open,
        "Open /home",
        true,
        state.side_tab == SideTab::Files && lay.sidebar_open,
    );
    t.button(
        NID_BTN_SAVE_XLSX,
        lay.btn_save,
        "Save XLSX",
        true,
        state.workbook.dirty,
    );
    t.button(NID_BTN_EXPORT_CSV, lay.btn_csv, "Export CSV", true, false);
    t.button(NID_BTN_EXPORT_PDF, lay.btn_pdf, "Export PDF", true, false);
    t.button(NID_BTN_AUTOSUM, lay.btn_autosum, "AutoSum", true, false);
    push_toggle_button(&mut t, NID_BTN_BOLD, lay.btn_bold, "Bold", true, cur.bold);
    t.button(
        NID_BTN_FORMAT,
        lay.btn_fmt,
        &format!("Format {}", cur.fmt.short_label()),
        true,
        false,
    );
    t.button(
        NID_BTN_ALIGN,
        lay.btn_align,
        &format!("Align {}", cur.align.label()),
        true,
        false,
    );
    t.button(
        NID_BTN_SORT_ASC,
        lay.btn_sort_asc,
        "Sort A-Z",
        true,
        sheet.sort_col == Some(sheet.cursor_col) && sheet.sort_asc,
    );
    t.button(
        NID_BTN_SORT_DESC,
        lay.btn_sort_desc,
        "Sort Z-A",
        true,
        sheet.sort_col == Some(sheet.cursor_col) && !sheet.sort_asc,
    );
    t.button(NID_BTN_ADD_ROW, lay.btn_add_row, "Add Row", true, false);
    t.button(NID_BTN_ADD_COL, lay.btn_add_col, "Add Column", true, false);
    push_toggle_button(
        &mut t,
        NID_BTN_CHART_MODE,
        lay.btn_chart,
        state.chart_mode.toolbar_label(),
        true,
        state.chart_mode != ChartType::Off,
    );
    t.button(
        NID_BTN_UNDO,
        lay.btn_undo,
        "Undo",
        state.workbook.can_undo(),
        false,
    );
    t.button(
        NID_BTN_REDO,
        lay.btn_redo,
        "Redo",
        state.workbook.can_redo(),
        false,
    );

    // 2. Formula Bar, Filter, Filename (4 nodes)
    t.label_val(NID_CELL_BADGE, lay.cell_badge, "Active Cell", &addr);
    t.textbox(
        NID_FORMULA_INPUT,
        lay.formula_input,
        "Formula",
        &state.formula_buf,
        state.focus == FocusTarget::FormulaBar,
    );
    t.textbox(
        NID_FILTER_INPUT,
        lay.filter_input,
        "Filter Search",
        &state.filter_query,
        state.focus == FocusTarget::FilterBar,
    );
    t.textbox(
        NID_PATH_INPUT,
        lay.path_input,
        "Filename",
        &state.path_buf,
        state.focus == FocusTarget::FilePathBar,
    );

    // 3. Active sheet Document container & Scrollbar Sliders (3 nodes)
    let (used_r, used_c) = sheet.used_bounds();
    let doc_val = format!(
        "{addr}={} ({}) | {}x{} used | scroll({},{}) | {}",
        cur.display_text(),
        if cur.raw.is_empty() {
            "empty"
        } else {
            cur.raw.as_str()
        },
        used_r,
        used_c,
        sheet.scroll_col,
        sheet.scroll_row,
        state.chart_mode.toolbar_label()
    );
    let mut doc_st =
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_SCROLL | CAP_COMMAND;
    if state.focus == FocusTarget::Grid {
        doc_st |= ST_FOCUSED;
    }
    t.push(
        NID_DOCUMENT,
        Role::Document,
        doc_st,
        lay.grid_panel,
        &format!("Sheet: {}", sheet.name),
        &doc_val,
    );

    let max_vscroll = sheet.rows.saturating_sub(VISIBLE_ROWS);
    let vscroll_val = format!("Row {}/{}", sheet.scroll_row + 1, max_vscroll + 1);
    t.slider(
        NID_VSCROLL,
        lay.vscroll_track,
        "Vertical Scroll",
        &vscroll_val,
        max_vscroll > 0,
        false,
    );

    let max_hscroll = sheet.cols.saturating_sub(lay.visible_cols);
    let hscroll_val = format!(
        "Col {}/{}",
        col_to_letters(sheet.scroll_col),
        col_to_letters(max_hscroll)
    );
    t.slider(
        NID_HSCROLL,
        lay.hscroll_track,
        "Horizontal Scroll",
        &hscroll_val,
        max_hscroll > 0,
        false,
    );

    // 4. Visible grid cells around cursor (up to 24 interactive ListItems parented to NID_DOCUMENT)
    let (vc0, vr0) = sem_cell_origin(state);
    for dr in 0..SEM_CELL_ROWS {
        let vr = vr0 + dr;
        if vr >= VISIBLE_ROWS {
            continue;
        }
        let row = sheet.scroll_row + vr;
        if row >= sheet.rows {
            continue;
        }
        for dc in 0..SEM_CELL_COLS {
            let vc = vc0 + dc;
            if vc >= lay.visible_cols {
                continue;
            }
            let col = sheet.scroll_col + vc;
            if col >= sheet.cols {
                continue;
            }
            let nid = NID_GRID_CELL_BASE + (dr * SEM_CELL_COLS + dc) as u32;
            let cell_addr = CellAddr { col, row }.format_a1();
            let disp = sheet.display_at(col, row);
            let selected = col == sheet.cursor_col && row == sheet.cursor_row;
            let mut st =
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE | CAP_SET_VALUE;
            if selected {
                st |= ST_SELECTED;
            }
            t.push_child(
                nid,
                NID_DOCUMENT,
                Role::ListItem,
                st,
                lay.cell_rect(vc, vr),
                &format!("Cell {cell_addr}"),
                &disp,
            );
        }
    }

    // 5. Right Sidebar (Chart Canvas or Files ScrollArea)
    if lay.sidebar_open {
        t.tab(
            NID_SIDE_TAB_CHART,
            lay.side_tab_chart,
            "Chart Panel",
            state.side_tab == SideTab::Chart,
            false,
        );
        t.tab(
            NID_SIDE_TAB_FILES,
            lay.side_tab_files,
            "Files Panel",
            state.side_tab == SideTab::Files,
            false,
        );
        match state.side_tab {
            SideTab::Chart => {
                t.button(
                    NID_CHART_BAR,
                    lay.chart_btn_bar,
                    "Bar Chart",
                    true,
                    state.chart_mode == ChartType::Bar,
                );
                t.button(
                    NID_CHART_LINE,
                    lay.chart_btn_line,
                    "Line Chart",
                    true,
                    state.chart_mode == ChartType::Line,
                );
                t.button(
                    NID_CHART_PIE,
                    lay.chart_btn_pie,
                    "Pie Chart",
                    true,
                    state.chart_mode == ChartType::Pie,
                );
                let (series_title, pts) = sheet.extract_chart_series();
                let chart_val = format!(
                    "{} | {} ({} pts)",
                    state.chart_mode.toolbar_label(),
                    series_title,
                    pts.len()
                );
                t.push(
                    NID_CHART_CANVAS,
                    Role::Canvas,
                    ST_VISIBLE
                        | ST_ENABLED
                        | ST_INTERACTIVE
                        | CAP_COMMAND
                        | CAP_SCROLL
                        | CAP_ADJUST
                        | CAP_INVOKE,
                    lay.chart_canvas,
                    "Live Chart Canvas",
                    &chart_val,
                );
            }
            SideTab::Files => {
                t.button(
                    NID_FILE_REFRESH,
                    lay.file_refresh_btn,
                    "Refresh Files",
                    true,
                    false,
                );
                let files_val = format!("{} spreadsheet file(s) in /home", state.files.len());
                t.scrollarea(NID_FILES_LIST, lay.file_list, "Home Files List", &files_val);
                for (i, f) in state
                    .files
                    .iter()
                    .take(MAX_VISIBLE_FILES.min(8))
                    .enumerate()
                {
                    t.list_item_in(
                        NID_FILE_ROW_BASE + i as u32,
                        NID_FILES_LIST,
                        lay.file_rows[i],
                        &f.name,
                        &format!("{} B", f.size),
                        state.path_buf == f.path,
                    );
                }
            }
        }
    }

    // 6. Bottom Sheet Tabs (advertise CAP_SELECT | CAP_SET_VALUE for rename)
    for (i, sh) in state
        .workbook
        .sheets
        .iter()
        .take(MAX_VISIBLE_SHEETS)
        .enumerate()
    {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_SET_VALUE;
        if i == state.workbook.active_sheet {
            st |= ST_SELECTED;
        }
        t.push(
            NID_SHEET_TAB_BASE + i as u32,
            Role::Tab,
            st,
            lay.sheet_tabs[i],
            &sh.name,
            "",
        );
    }
    t.button(NID_BTN_ADD_SHEET, lay.btn_add_sheet, "Add Sheet", true, false);
    t.button(
        NID_BTN_DEL_SHEET,
        lay.btn_del_sheet,
        "Delete Sheet",
        state.workbook.sheets.len() > 1,
        false,
    );

    // 7. Status Bar (1 node)
    let status_val = format!("{} | {}", state.status_summary_right(), state.status_msg);
    t.label_val(NID_STATUS, lay.status_bar, "Status", &status_val);

    t
}

fn parse_col_ref(raw: &str) -> Option<usize> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(idx) = s.parse::<usize>() {
        return Some(idx);
    }
    let mut col_val = 0usize;
    for b in s.bytes() {
        if !b.is_ascii_alphabetic() {
            return None;
        }
        col_val = col_val
            .checked_mul(26)?
            .checked_add((b.to_ascii_uppercase() - b'A') as usize + 1)?;
    }
    col_val.checked_sub(1)
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_chart_mode(raw: &str, cur: ChartType) -> Option<ChartType> {
    let s = raw.trim();
    if verb_eq(s, "bar") {
        Some(ChartType::Bar)
    } else if verb_eq(s, "line") {
        Some(ChartType::Line)
    } else if verb_eq(s, "pie") {
        Some(ChartType::Pie)
    } else if verb_eq(s, "off") || verb_eq(s, "none") || verb_eq(s, "hide") {
        Some(ChartType::Off)
    } else if verb_eq(s, "next") || verb_eq(s, "cycle") || verb_eq(s, "inc") || s == "+1" {
        Some(cur.next())
    } else if verb_eq(s, "prev") || verb_eq(s, "dec") || s == "-1" {
        Some(match cur {
            ChartType::Bar => ChartType::Off,
            ChartType::Line => ChartType::Bar,
            ChartType::Pie => ChartType::Line,
            ChartType::Off => ChartType::Pie,
        })
    } else {
        None
    }
}

fn scroll_grid(state: &mut GridState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let vc = state.layout.visible_cols;
    let sh = state.workbook.active_sheet_mut();
    let max_r = sh.rows.saturating_sub(VISIBLE_ROWS);
    let max_c = sh.cols.saturating_sub(vc);

    if verb_eq(s, "up") {
        sh.scroll_row = sh.scroll_row.saturating_sub(3);
    } else if verb_eq(s, "down") {
        sh.scroll_row = (sh.scroll_row + 3).min(max_r);
    } else if verb_eq(s, "left") {
        sh.scroll_col = sh.scroll_col.saturating_sub(1);
    } else if verb_eq(s, "right") {
        sh.scroll_col = (sh.scroll_col + 1).min(max_c);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        sh.scroll_row = sh.scroll_row.saturating_sub(VISIBLE_ROWS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        sh.scroll_row = (sh.scroll_row + VISIBLE_ROWS).min(max_r);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        sh.scroll_row = 0;
        sh.scroll_col = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        sh.scroll_row = max_r;
    } else {
        let dx_arg = parse_kv_arg(s, "dx");
        let dy_arg = parse_kv_arg(s, "dy");
        if dx_arg.is_some() || dy_arg.is_some() {
            let dx = match dx_arg {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            let dy = match dy_arg {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            sh.scroll_col = ((sh.scroll_col as i32) + dx).clamp(0, max_c as i32) as usize;
            sh.scroll_row = ((sh.scroll_row as i32) + dy).clamp(0, max_r as i32) as usize;
        } else if let Some(next_r) =
            parse_adjust_delta(s, sh.scroll_row as i32, 3, 0, max_r as i32)
        {
            sh.scroll_row = next_r.max(0) as usize;
        } else {
            return SemanticOutcome::Unsupported;
        }
    }
    let (sr, sc) = (sh.scroll_row, sh.scroll_col);
    state.set_status(
        StatusTone::Info,
        format!("Viewport scrolled to row {}, col {}.", sr + 1, col_to_letters(sc)),
    );
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against `GridState`.
pub fn execute_command(state: &mut GridState, raw: &str) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = state.log_ts_ms;

    if verb_eq(verb, "cell.select") || verb_eq(verb, "goto") || verb_eq(verb, "select") {
        let token = parse_kv_arg(args, "cell")
            .or_else(|| parse_kv_arg(args, "addr"))
            .unwrap_or_else(|| args.trim());
        let Some(addr) = CellAddr::parse_a1(token) else {
            return SemanticOutcome::Unsupported;
        };
        let vc = state.layout.visible_cols;
        {
            let s = state.workbook.active_sheet_mut();
            if addr.col >= s.cols || addr.row >= s.rows {
                return SemanticOutcome::Unsupported;
            }
            s.cursor_col = addr.col;
            s.cursor_row = addr.row;
            s.ensure_cursor_visible(vc, VISIBLE_ROWS);
        }
        state.focus = FocusTarget::Grid;
        state.sync_formula_from_cursor();
        let a1 = addr.format_a1();
        let disp = state.workbook.active_sheet().display_at(addr.col, addr.row);
        state.set_status(StatusTone::Info, format!("Selected {a1} ({disp})."));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cell.select", &a1, &disp);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cell.set") || verb_eq(verb, "set") {
        let (addr, val_str) = if let (Some(a), Some(v)) = (
            parse_kv_arg(args, "addr").or_else(|| parse_kv_arg(args, "cell")),
            parse_kv_arg(args, "value").or_else(|| parse_kv_arg(args, "expr")),
        ) {
            let Some(parsed) = CellAddr::parse_a1(a) else {
                return SemanticOutcome::Unsupported;
            };
            (parsed, v)
        } else {
            let (first, rest) = parse_command_line(args);
            let Some(parsed) = CellAddr::parse_a1(first) else {
                return SemanticOutcome::Unsupported;
            };
            (parsed, unquote_if_wrapped(rest))
        };
        if addr.col >= crate::engine::MAX_COLS || addr.row >= crate::engine::MAX_ROWS {
            return SemanticOutcome::Unsupported;
        }
        state.set_cell_direct(addr.col, addr.row, val_str);
        state.focus = FocusTarget::Grid;
        let a1 = addr.format_a1();
        let disp = state.workbook.active_sheet().display_at(addr.col, addr.row);
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cell.set", &a1, &format!("{val_str} => {disp}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cell.clear") || verb_eq(verb, "clear") {
        let token = parse_kv_arg(args, "cell")
            .or_else(|| parse_kv_arg(args, "addr"))
            .unwrap_or_else(|| args.trim());
        if !token.is_empty() {
            let Some(addr) = CellAddr::parse_a1(token) else {
                return SemanticOutcome::Unsupported;
            };
            let vc = state.layout.visible_cols;
            let s = state.workbook.active_sheet_mut();
            if addr.col >= s.cols || addr.row >= s.rows {
                return SemanticOutcome::Unsupported;
            }
            s.cursor_col = addr.col;
            s.cursor_row = addr.row;
            s.ensure_cursor_visible(vc, VISIBLE_ROWS);
        }
        let a1 = {
            let s = state.workbook.active_sheet();
            CellAddr {
                col: s.cursor_col,
                row: s.cursor_row,
            }
            .format_a1()
        };
        state.workbook.clear_active_cell();
        state.sync_formula_from_cursor();
        state.set_status(StatusTone::Info, format!("Cleared {a1}."));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cell.clear", &a1, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cell.bold") || verb_eq(verb, "bold") {
        let arg = args.trim();
        let on = if arg.is_empty() || verb_eq(arg, "toggle") {
            state.workbook.toggle_bold_active()
        } else if verb_eq(arg, "on") || verb_eq(arg, "true") || arg == "1" {
            state.workbook.set_bold_active(true)
        } else if verb_eq(arg, "off") || verb_eq(arg, "false") || arg == "0" {
            state.workbook.set_bold_active(false)
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.set_status(StatusTone::Info, if on { "Bold ON." } else { "Bold OFF." });
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cell.bold",
            "active",
            if on { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cell.format") || verb_eq(verb, "format") {
        let arg = args.trim();
        let fmt = if arg.is_empty() || verb_eq(arg, "next") || verb_eq(arg, "cycle") {
            state.workbook.cycle_format_active()
        } else if verb_eq(arg, "auto") || verb_eq(arg, "general") {
            state.workbook.set_format_active(NumberFormat::Auto)
        } else if verb_eq(arg, "currency") || verb_eq(arg, "cur") || arg == "$" {
            state.workbook.set_format_active(NumberFormat::Currency)
        } else if verb_eq(arg, "percent") || verb_eq(arg, "pct") || arg == "%" {
            state.workbook.set_format_active(NumberFormat::Percent)
        } else if verb_eq(arg, "fixed") || verb_eq(arg, "decimal") || arg == "0.00" {
            state.workbook.set_format_active(NumberFormat::Fixed)
        } else if verb_eq(arg, "integer") || verb_eq(arg, "int") {
            state.workbook.set_format_active(NumberFormat::Integer)
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.set_status(
            StatusTone::Info,
            format!("Number format: {}", fmt.short_label()),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cell.format",
            "active",
            fmt.short_label(),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cell.align") || verb_eq(verb, "align") {
        let arg = args.trim();
        let al = if arg.is_empty() || verb_eq(arg, "next") || verb_eq(arg, "cycle") {
            state.workbook.cycle_align_active()
        } else if verb_eq(arg, "auto") {
            state.workbook.set_align_active(TextAlign::Auto)
        } else if verb_eq(arg, "left") {
            state.workbook.set_align_active(TextAlign::Left)
        } else if verb_eq(arg, "center") {
            state.workbook.set_align_active(TextAlign::Center)
        } else if verb_eq(arg, "right") {
            state.workbook.set_align_active(TextAlign::Right)
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.set_status(StatusTone::Info, format!("Alignment: {}", al.label()));
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cell.align", "active", al.label());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "formula") {
        let expr = unquote_if_wrapped(args);
        let (c, r) = {
            let s = state.workbook.active_sheet();
            (s.cursor_col, s.cursor_row)
        };
        state.set_cell_direct(c, r, expr);
        state.focus = FocusTarget::Grid;
        let a1 = CellAddr { col: c, row: r }.format_a1();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "formula", &a1, expr);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "autosum") {
        state.handle_hit(Hit::BtnAutoSum);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "autosum", "active", &state.status_msg.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter") {
        let q = String::from(unquote_if_wrapped(args));
        state.set_filter(q.clone());
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "filter",
            "sheet",
            if q.is_empty() { "(cleared)" } else { &q },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sort") {
        if let Some(col_tok) = parse_kv_arg(args, "col") {
            let Some(c) = parse_col_ref(col_tok) else {
                return SemanticOutcome::Unsupported;
            };
            let s = state.workbook.active_sheet_mut();
            if c >= s.cols {
                return SemanticOutcome::Unsupported;
            }
            s.cursor_col = c;
        }
        let dir = parse_kv_arg(args, "dir").unwrap_or_else(|| {
            let (first, _) = parse_command_line(args);
            first
        });
        let asc = if dir.is_empty() || verb_eq(dir, "asc") || verb_eq(dir, "az") {
            true
        } else if verb_eq(dir, "desc") || verb_eq(dir, "za") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        let n = state.workbook.sort_active_column(asc);
        state.sync_formula_from_cursor();
        let label = if asc { "A-Z" } else { "Z-A" };
        state.set_status(StatusTone::Ok, format!("Sorted {n} rows {label}."));
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "sort", label, &format!("{n} rows"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "row.add") {
        state.handle_hit(Hit::BtnAddRow);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "row.add",
            "sheet",
            &format!("rows={}", state.workbook.active_sheet().rows),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "col.add") {
        state.handle_hit(Hit::BtnAddCol);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "col.add",
            "sheet",
            &format!("cols={}", state.workbook.active_sheet().cols),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        let out = scroll_grid(state, args);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "scroll", "grid", args);
        }
        return out;
    }

    if verb_eq(verb, "sheet.select") || verb_eq(verb, "sheet") {
        let target = unquote_if_wrapped(
            parse_kv_arg(args, "sheet")
                .or_else(|| parse_kv_arg(args, "name"))
                .unwrap_or(args),
        );
        if target.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let idx = if let Ok(n) = target.parse::<usize>() {
            (n < state.workbook.sheets.len()).then_some(n)
        } else {
            state
                .workbook
                .sheets
                .iter()
                .position(|s| s.name.eq_ignore_ascii_case(target))
        };
        let Some(i) = idx else {
            return SemanticOutcome::Unsupported;
        };
        state.select_sheet(i);
        let name = state.workbook.active_sheet().name.clone();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "sheet.select", &name, &format!("idx={i}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sheet.add") {
        let custom = unquote_if_wrapped(args);
        let Some(idx) = state.workbook.add_sheet() else {
            state.set_status(StatusTone::Warn, "Maximum 8 sheets reached.");
            return SemanticOutcome::Unsupported;
        };
        if !custom.is_empty() {
            let _ = state.workbook.rename_active_sheet(custom);
        }
        state.sync_formula_from_cursor();
        let name = state.workbook.sheets[idx].name.clone();
        state.set_status(StatusTone::Ok, format!("Added sheet '{name}'."));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "sheet.add", &name, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sheet.rename") {
        let name = unquote_if_wrapped(args);
        if !state.workbook.rename_active_sheet(name) {
            return SemanticOutcome::Unsupported;
        }
        let final_name = state.workbook.active_sheet().name.clone();
        state.set_status(StatusTone::Ok, format!("Renamed sheet to '{final_name}'."));
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "sheet.rename", &final_name, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sheet.delete") {
        if !state.workbook.delete_active_sheet() {
            state.set_status(StatusTone::Warn, "Cannot delete the last remaining sheet.");
            return SemanticOutcome::Unsupported;
        }
        state.sync_formula_from_cursor();
        let name = state.workbook.active_sheet().name.clone();
        state.set_status(StatusTone::Info, format!("Removed sheet; active '{name}'."));
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "sheet.delete", &name, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "chart") {
        let arg = args.trim();
        let next = if arg.is_empty() {
            state.chart_mode.next()
        } else {
            let Some(m) = parse_chart_mode(arg, state.chart_mode) else {
                return SemanticOutcome::Unsupported;
            };
            m
        };
        state.set_chart_mode(next);
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "chart", next.toolbar_label(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sidebar") {
        let arg = args.trim();
        if verb_eq(arg, "chart") || verb_eq(arg, "charts") {
            state.handle_hit(Hit::SideTabChart);
        } else if verb_eq(arg, "files") || verb_eq(arg, "file") {
            state.handle_hit(Hit::SideTabFiles);
        } else {
            return SemanticOutcome::Unsupported;
        }
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "sidebar", arg, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        if !state.workbook.undo() {
            state.set_status(StatusTone::Warn, "Nothing to undo.");
            return SemanticOutcome::Unsupported;
        }
        state.sync_formula_from_cursor();
        state.set_status(StatusTone::Info, "Undid last edit.");
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "workbook", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        if !state.workbook.redo() {
            state.set_status(StatusTone::Warn, "Nothing to redo.");
            return SemanticOutcome::Unsupported;
        }
        state.sync_formula_from_cursor();
        state.set_status(StatusTone::Info, "Redid edit.");
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "workbook", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "new") {
        state.handle_hit(Hit::BtnNew);
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "new", "workbook", "starter");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = unquote_if_wrapped(parse_kv_arg(args, "path").unwrap_or(args));
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.path_buf = String::from(p);
        state.path_caret = state.path_buf.len();
        state.set_status(StatusTone::Info, format!("File path set to {}", state.path_buf));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "path", p, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "open") {
        let p = unquote_if_wrapped(parse_kv_arg(args, "path").unwrap_or(args));
        let path = if p.is_empty() {
            state.path_buf.clone()
        } else {
            state.path_buf = String::from(p);
            state.path_caret = state.path_buf.len();
            String::from(p)
        };
        state.queue_effect_as(AppEffect::OpenPath(path.clone()), LogActor::Agent);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "open", &path, "queued");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let p = unquote_if_wrapped(parse_kv_arg(args, "path").unwrap_or(args));
        if !p.is_empty() {
            state.path_buf = String::from(p);
            state.path_caret = state.path_buf.len();
        }
        let target = state.path_buf.clone();
        state.queue_effect_as(AppEffect::SaveXlsx, LogActor::Agent);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "save", &target, "queued");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.csv") || verb_eq(verb, "export_csv") {
        let p = unquote_if_wrapped(parse_kv_arg(args, "path").unwrap_or(args));
        if !p.is_empty() {
            state.path_buf = String::from(p);
            state.path_caret = state.path_buf.len();
        }
        let target = state.path_buf.clone();
        state.queue_effect_as(AppEffect::ExportCsv, LogActor::Agent);
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export.csv", &target, "queued");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.pdf") || verb_eq(verb, "export_pdf") {
        let p = unquote_if_wrapped(parse_kv_arg(args, "path").unwrap_or(args));
        if !p.is_empty() {
            state.path_buf = String::from(p);
            state.path_caret = state.path_buf.len();
        }
        let target = state.path_buf.clone();
        state.queue_effect_as(AppEffect::ExportPdf, LogActor::Agent);
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export.pdf", &target, "queued");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "files.refresh") {
        state.queue_effect_as(AppEffect::RefreshFiles, LogActor::Agent);
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "files.refresh", "/home", "queued");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        state.set_status(
            StatusTone::Info,
            format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", ")),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "help",
            "commands",
            &format!("{} verbs", COMMANDS.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        state.set_status(
            StatusTone::Info,
            format!(
                "Schema v3: {} cmds, {} bytes (gridstudio v{})",
                COMMANDS.len(),
                json.len(),
                env!("CARGO_PKG_VERSION")
            ),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "schema",
            "gridstudio",
            &format!("{}B {} cmds", json.len(), COMMANDS.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let sh = state.workbook.active_sheet();
        let a1 = CellAddr {
            col: sh.cursor_col,
            row: sh.cursor_row,
        }
        .format_a1();
        let disp = sh.display_at(sh.cursor_col, sh.cursor_row);
        let msg = format!(
            "Sheet '{}' ({}/{}), {}={}, {} funcs, {} | log={}",
            sh.name,
            state.workbook.active_sheet + 1,
            state.workbook.sheets.len(),
            a1,
            disp,
            SUPPORTED_FUNCTIONS.len(),
            state.chart_mode.toolbar_label(),
            state.sem_log.len()
        );
        state.set_status(StatusTone::Info, msg.clone());
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", &a1, &msg);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act(
    state: &mut GridState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Scroll(dir) => scroll_grid(state, dir),
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                execute_command(state, "status")
            }
            _ => SemanticOutcome::Unsupported,
        },

        NID_BTN_NEW => invoke_hit(state, action, Hit::BtnNew),
        NID_BTN_OPEN => invoke_hit(state, action, Hit::BtnOpen),
        NID_BTN_SAVE_XLSX => invoke_hit_as_agent(state, action, Hit::BtnSaveXlsx),
        NID_BTN_EXPORT_CSV => invoke_hit_as_agent(state, action, Hit::BtnExportCsv),
        NID_BTN_EXPORT_PDF => invoke_hit_as_agent(state, action, Hit::BtnExportPdf),
        NID_BTN_AUTOSUM => invoke_hit(state, action, Hit::BtnAutoSum),
        NID_BTN_BOLD => invoke_or_toggle(state, action, Hit::BtnBold),
        NID_BTN_FORMAT => invoke_hit(state, action, Hit::BtnFormat),
        NID_BTN_ALIGN => invoke_hit(state, action, Hit::BtnAlign),
        NID_BTN_SORT_ASC => invoke_hit(state, action, Hit::BtnSortAsc),
        NID_BTN_SORT_DESC => invoke_hit(state, action, Hit::BtnSortDesc),
        NID_BTN_ADD_ROW => invoke_hit(state, action, Hit::BtnAddRow),
        NID_BTN_ADD_COL => invoke_hit(state, action, Hit::BtnAddCol),
        NID_BTN_CHART_MODE => invoke_or_toggle(state, action, Hit::BtnChartMode),
        NID_BTN_UNDO => invoke_hit(state, action, Hit::BtnUndo),
        NID_BTN_REDO => invoke_hit(state, action, Hit::BtnRedo),

        NID_FORMULA_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                state.begin_formula_edit(None);
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let (c, r) = {
                    let s = state.workbook.active_sheet();
                    (s.cursor_col, s.cursor_row)
                };
                state.set_cell_direct(c, r, val);
                state.focus = FocusTarget::Grid;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILTER_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                state.focus = FocusTarget::FilterBar;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                state.set_filter(String::from(val));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                state.focus = FocusTarget::FilePathBar;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                state.path_buf = String::from(val.trim());
                state.path_caret = state.path_buf.len();
                state.set_status(StatusTone::Info, format!("File path set to {}", state.path_buf));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        NID_SIDE_TAB_CHART => select_or_invoke(state, action, Hit::SideTabChart),
        NID_SIDE_TAB_FILES => select_or_invoke(state, action, Hit::SideTabFiles),
        NID_CHART_BAR => select_or_invoke(state, action, Hit::ChartTypeBar),
        NID_CHART_LINE => select_or_invoke(state, action, Hit::ChartTypeLine),
        NID_CHART_PIE => select_or_invoke(state, action, Hit::ChartTypePie),
        NID_CHART_CANVAS => {
            if !state.layout.sidebar_open || state.side_tab != SideTab::Chart {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    let next = state.chart_mode.next();
                    state.set_chart_mode(next);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(delta) | SemanticAction::Scroll(delta) => {
                    if let Some(m) = parse_chart_mode(delta, state.chart_mode) {
                        state.set_chart_mode(m);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::SetValue(val) => {
                    if let Some(m) = parse_chart_mode(val, state.chart_mode) {
                        state.set_chart_mode(m);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Command(cmd) => {
                    if let Some(m) = parse_chart_mode(cmd, state.chart_mode) {
                        state.set_chart_mode(m);
                        SemanticOutcome::Ok
                    } else {
                        execute_command(state, cmd)
                    }
                }
                SemanticAction::Focus | SemanticAction::Select => SemanticOutcome::Ok,
            }
        }
        NID_FILE_REFRESH => invoke_hit_as_agent(state, action, Hit::FileRefresh),
        NID_FILES_LIST => {
            if !state.layout.sidebar_open || state.side_tab != SideTab::Files {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Scroll(_) | SemanticAction::Focus | SemanticAction::Select => {
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        NID_BTN_ADD_SHEET => invoke_hit(state, action, Hit::BtnAddSheet),
        NID_BTN_DEL_SHEET => invoke_hit(state, action, Hit::BtnDelSheet),

        NID_DOCUMENT => match action {
            SemanticAction::Focus | SemanticAction::Select | SemanticAction::Invoke => {
                state.focus = FocusTarget::Grid;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) => scroll_grid(state, dir),
            SemanticAction::Adjust(delta) => {
                let sh = state.workbook.active_sheet_mut();
                let max_r = sh.rows.saturating_sub(VISIBLE_ROWS) as i32;
                let Some(next) = parse_adjust_delta(delta, sh.scroll_row as i32, 3, 0, max_r) else {
                    return SemanticOutcome::Unsupported;
                };
                sh.scroll_row = next.max(0) as usize;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let (c, r) = {
                    let s = state.workbook.active_sheet();
                    (s.cursor_col, s.cursor_row)
                };
                state.set_cell_direct(c, r, val);
                state.focus = FocusTarget::Grid;
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) => execute_command(state, cmd),
            _ => SemanticOutcome::Unsupported,
        },

        NID_VSCROLL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let sh = state.workbook.active_sheet_mut();
                let max_r = sh.rows.saturating_sub(VISIBLE_ROWS) as i32;
                let Some(next) = parse_adjust_delta(arg, sh.scroll_row as i32, 5, 0, max_r) else {
                    return SemanticOutcome::Unsupported;
                };
                sh.scroll_row = next.max(0) as usize;
                let row = sh.scroll_row + 1;
                state.set_status(StatusTone::Info, format!("Scrolled vertically to row {row}."));
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) => scroll_grid(state, dir),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        NID_HSCROLL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let vc = state.layout.visible_cols;
                let sh = state.workbook.active_sheet_mut();
                let max_c = sh.cols.saturating_sub(vc) as i32;
                let Some(next) = parse_adjust_delta(arg, sh.scroll_col as i32, 1, 0, max_c) else {
                    return SemanticOutcome::Unsupported;
                };
                sh.scroll_col = next.max(0) as usize;
                let col_lbl = col_to_letters(sh.scroll_col);
                state.set_status(StatusTone::Info, format!("Scrolled horizontally to col {col_lbl}."));
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) => scroll_grid(state, dir),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        NID_CELL_BADGE | NID_STATUS => SemanticOutcome::Unsupported,

        id if (NID_SHEET_TAB_BASE..NID_SHEET_TAB_BASE + MAX_VISIBLE_SHEETS as u32)
            .contains(&id) =>
        {
            let idx = (id - NID_SHEET_TAB_BASE) as usize;
            if idx >= state.workbook.sheets.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.select_sheet(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(name) => {
                    state.select_sheet(idx);
                    if state.workbook.rename_active_sheet(name) {
                        state.set_status(
                            StatusTone::Ok,
                            format!("Renamed sheet to '{}'.", state.workbook.active_sheet().name),
                        );
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        id if (NID_FILE_ROW_BASE..NID_FILE_ROW_BASE + 8).contains(&id) => {
            let idx = (id - NID_FILE_ROW_BASE) as usize;
            if idx >= state.files.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let path = state.files[idx].path.clone();
                    state.path_buf = path.clone();
                    state.path_caret = state.path_buf.len();
                    state.queue_effect_as(AppEffect::OpenPath(path), LogActor::Agent);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }

        id if (NID_GRID_CELL_BASE..NID_GRID_CELL_BASE + (SEM_CELL_COLS * SEM_CELL_ROWS) as u32)
            .contains(&id) =>
        {
            let offset = (id - NID_GRID_CELL_BASE) as usize;
            let dr = offset / SEM_CELL_COLS;
            let dc = offset % SEM_CELL_COLS;
            let (vc0, vr0) = sem_cell_origin(state);
            let s = state.workbook.active_sheet();
            let col = s.scroll_col + vc0 + dc;
            let row = s.scroll_row + vr0 + dr;
            if col >= s.cols || row >= s.rows {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    let sh = state.workbook.active_sheet_mut();
                    sh.cursor_col = col;
                    sh.cursor_row = row;
                    state.focus = FocusTarget::Grid;
                    state.sync_formula_from_cursor();
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(val) => {
                    state.set_cell_direct(col, row, val);
                    state.focus = FocusTarget::Grid;
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(dir) => scroll_grid(state, dir),
                _ => SemanticOutcome::Unsupported,
            }
        }

        _ => SemanticOutcome::NotFound,
    }
}

fn invoke_hit(state: &mut GridState, action: SemanticAction<'_>, hit: Hit) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Select => {
            state.handle_hit(hit);
            SemanticOutcome::Ok
        }
        SemanticAction::Focus => SemanticOutcome::Ok,
        _ => SemanticOutcome::Unsupported,
    }
}

fn invoke_hit_as_agent(
    state: &mut GridState,
    action: SemanticAction<'_>,
    hit: Hit,
) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Select => {
            state.handle_hit(hit);
            if let Some(eff) = state.take_effect() {
                state.queue_effect_as(eff, LogActor::Agent);
            }
            SemanticOutcome::Ok
        }
        SemanticAction::Focus => SemanticOutcome::Ok,
        _ => SemanticOutcome::Unsupported,
    }
}

fn invoke_or_toggle(
    state: &mut GridState,
    action: SemanticAction<'_>,
    hit: Hit,
) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
            state.handle_hit(hit);
            SemanticOutcome::Ok
        }
        SemanticAction::Focus => SemanticOutcome::Ok,
        _ => SemanticOutcome::Unsupported,
    }
}

fn select_or_invoke(
    state: &mut GridState,
    action: SemanticAction<'_>,
    hit: Hit,
) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
            state.handle_hit(hit);
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}
