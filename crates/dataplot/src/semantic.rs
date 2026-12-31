//! DataPlot — OS-Native Semantic Control v3 tree builder, declarative `COMMANDS` schema,
//! and `OP_SEMANTIC_ACT` router.
//! Exposes 55+ labeled interactive controls (`<= 96` max nodes) with unique non-zero IDs,
//! `NID_APP_CTL` (`id=1`), `Role::Canvas`, `Role::Slider`, `Role::ScrollArea` parent-child links,
//! and strictly in-bounds, pairwise non-overlapping `Rect`s.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, verb_eq, CommandSpec, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_INVOKE, CAP_SET_VALUE,
    ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::data::{ColKind, DATASET_COUNT, DATASET_NAMES};
use crate::fixed::{fmt_milli, fmt_q2_compact, fmt_signed_milli};
use crate::layout::{
    self, CHART_CARD_RECT, MAX_VISIBLE_TABLE_COLS, MAX_VISIBLE_TABLE_ROWS, STATUS_RECT,
};
use crate::model::{ChartKind, ColorPalette, DataPlotDoc, FocusField, HIST_BIN_OPTIONS};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` reserved by app_semantic)
pub const NID_SAVE: u32 = 10;
pub const NID_LOAD: u32 = 11;
pub const NID_PATH_INPUT: u32 = 12;
pub const NID_EXPORT_SVG: u32 = 13;
pub const NID_EXPORT_PNG: u32 = 14;
pub const NID_EXPORT_PDF: u32 = 15;
pub const NID_EXPORT_CSV: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_GRID: u32 = 19;
pub const NID_TRENDLINE: u32 = 20;
pub const NID_LABELS: u32 = 21;
pub const NID_Y2_TOGGLE: u32 = 22;
pub const NID_RESET_PRESET: u32 = 23;

pub const NID_DATASET_BASE: u32 = 30; // 30..=33 (4 datasets)
pub const NID_CHART_BASE: u32 = 36; // 36..=41 (6 chart modes)
pub const NID_COL_X: u32 = 42;
pub const NID_COL_Y: u32 = 43;
pub const NID_COL_Y2: u32 = 44;
pub const NID_PALETTE_BASE: u32 = 46; // 46..=49 (4 palettes)

pub const NID_STAT_CORE: u32 = 52;
pub const NID_STAT_SPREAD: u32 = 53;
pub const NID_STAT_REG: u32 = 54;
pub const NID_NUDGE_DOWN: u32 = 55;
pub const NID_NUDGE_UP: u32 = 56;
pub const NID_SORT_Y: u32 = 57;
pub const NID_SWAP_XY: u32 = 58;
pub const NID_HIST_BINS: u32 = 59; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE)

pub const NID_ROW_EDITOR: u32 = 60;
pub const NID_APPLY_ROW: u32 = 61;
pub const NID_ADD_ROW: u32 = 62;
pub const NID_DEL_ROW: u32 = 63;
pub const NID_SCROLL_UP: u32 = 64;
pub const NID_SCROLL_DOWN: u32 = 65;
pub const NID_TABLE_SCROLL: u32 = 66; // Role::ScrollArea parent of visible table rows

pub const NID_COL_HDR_BASE: u32 = 70; // 70..=75 (up to 6 visible column headers)
pub const NID_ROW_BASE: u32 = 80; // 80..=83 (up to 4 visible table rows)

pub const NID_CHART_CANVAS: u32 = 90; // Role::Canvas (CAP_COMMAND | CAP_SCROLL)
pub const NID_STATUS: u32 = 91;

/// Complete declarative Semantic Control v3 command surface for DataPlot.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "dataset",
        args: "<0..3|boot|saas|llm|cpu|reset>",
        summary: "Load or reset curated dataset preset",
    },
    CommandSpec {
        verb: "chart",
        args: "<bar|line|scatter|histogram|boxplot|heatmap>",
        summary: "Switch chart visualization mode",
    },
    CommandSpec {
        verb: "palette",
        args: "<ocean|sunset|emerald|mono|0..3>",
        summary: "Switch chart color palette",
    },
    CommandSpec {
        verb: "col.x",
        args: "<next|prev|idx|name>",
        summary: "Select or cycle X axis column",
    },
    CommandSpec {
        verb: "col.y",
        args: "<next|prev|idx|name>",
        summary: "Select or cycle primary Y column",
    },
    CommandSpec {
        verb: "col.y2",
        args: "<next|prev|idx|name>",
        summary: "Select or cycle secondary Y2 column",
    },
    CommandSpec {
        verb: "swap_xy",
        args: "",
        summary: "Swap X/Y (or Y/Y2) columns",
    },
    CommandSpec {
        verb: "grid",
        args: "<on|off|toggle>",
        summary: "Toggle chart gridlines",
    },
    CommandSpec {
        verb: "trendline",
        args: "<on|off|toggle>",
        summary: "Toggle OLS linear regression trendline",
    },
    CommandSpec {
        verb: "labels",
        args: "<on|off|toggle>",
        summary: "Toggle value labels on chart",
    },
    CommandSpec {
        verb: "y2",
        args: "<on|off|toggle>",
        summary: "Toggle secondary Y2 series overlay",
    },
    CommandSpec {
        verb: "bins",
        args: "<3..16|+N|-N|inc|dec|cycle>",
        summary: "Adjust or set histogram bin count",
    },
    CommandSpec {
        verb: "row.select",
        args: "<idx|up|down|first|last>",
        summary: "Select active row in data table",
    },
    CommandSpec {
        verb: "row.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll data table viewport",
    },
    CommandSpec {
        verb: "row.edit",
        args: "<CSV_VALUES>",
        summary: "Update selected row from CSV values",
    },
    CommandSpec {
        verb: "row.add",
        args: "[CSV_VALUES]",
        summary: "Append new row (or extrapolate)",
    },
    CommandSpec {
        verb: "row.delete",
        args: "",
        summary: "Delete selected data row",
    },
    CommandSpec {
        verb: "row.nudge",
        args: "<+N|-N|pct>",
        summary: "Adjust active row Y value by percent",
    },
    CommandSpec {
        verb: "sort",
        args: "[asc|desc|toggle]",
        summary: "Sort table rows by active Y column",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last table edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone table edit",
    },
    CommandSpec {
        verb: "stats",
        args: "",
        summary: "Refresh active Y summary & OLS stats",
    },
    CommandSpec {
        verb: "path",
        args: "<FILE_PATH>",
        summary: "Set active project or data file path",
    },
    CommandSpec {
        verb: "save",
        args: "[FILE_PATH]",
        summary: "Save .dataplot.json project file",
    },
    CommandSpec {
        verb: "load",
        args: "[FILE_PATH]",
        summary: "Load CSV, TSV, JSON, or project file",
    },
    CommandSpec {
        verb: "export",
        args: "<svg|png|pdf|csv>",
        summary: "Export SVG, PNG, A4 PDF, or CSV",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh dataset, chart & stats status",
    },
];

pub fn visible_table_cols(doc: &DataPlotDoc) -> usize {
    doc.table.col_count().min(MAX_VISIBLE_TABLE_COLS)
}

pub fn visible_table_rows(doc: &DataPlotDoc) -> usize {
    doc.table
        .row_count()
        .saturating_sub(doc.table_scroll)
        .min(MAX_VISIBLE_TABLE_ROWS)
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for DataPlot.
pub fn schema_json(doc: &DataPlotDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("dataplot", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`<= 96` nodes, strictly non-overlapping rects) OS-Native Semantic v3 Tree.
pub fn build_semantic_tree(doc: &DataPlotDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command, CAP_COMMAND | CAP_SET_VALUE)
    let ctl_summary = format!(
        "{} | {} | {} | X:{} Y:{} | {}r x {}c",
        doc.chart_kind.short_label(),
        doc.palette.name(),
        doc.table.title,
        doc.col_name(doc.x_col),
        doc.col_name(doc.y_col),
        doc.table.row_count(),
        doc.table.col_count(),
    );
    tree.app_control(layout::app_control_rect(), "DataPlot Control", &ctl_summary);

    // 1. Top Toolbar (14 interactive controls)
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.dataplot.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load CSV/TSV/JSON File", true, false);
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Data File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );
    tree.button(
        NID_EXPORT_SVG,
        layout::export_svg_rect(),
        "Export Vector SVG (/home/chart.svg)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PNG,
        layout::export_png_rect(),
        "Export High-Res PNG (/home/chart.png)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PDF,
        layout::export_pdf_rect(),
        "Export A4 PDF Report (/home/data_report.pdf)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_CSV,
        layout::export_csv_rect(),
        "Export Clean CSV (/home/data_export.csv)",
        true,
        false,
    );
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.checkbox(NID_GRID, layout::grid_rect(), "Toggle Gridlines (G)", doc.show_grid, true);
    tree.checkbox(
        NID_TRENDLINE,
        layout::trend_rect(),
        "Toggle OLS Trendline (T)",
        doc.show_trendline,
        true,
    );
    tree.checkbox(
        NID_LABELS,
        layout::labels_rect(),
        "Toggle Value Labels (L)",
        doc.show_labels,
        true,
    );
    tree.checkbox(
        NID_Y2_TOGGLE,
        layout::y2_toggle_rect(),
        "Toggle Secondary Y2 Series",
        doc.show_y2,
        true,
    );
    tree.button(
        NID_RESET_PRESET,
        layout::reset_btn_rect(),
        "Reset Curated Dataset",
        true,
        false,
    );

    // 2. Left Control Rail (17 interactive controls)
    for (i, &name) in DATASET_NAMES.iter().enumerate() {
        let lbl = format!("Dataset: {name}");
        tree.button(
            NID_DATASET_BASE + i as u32,
            layout::dataset_rect(i),
            &lbl,
            true,
            doc.dataset_idx == Some(i),
        );
    }
    for (i, &kind) in ChartKind::ALL.iter().enumerate() {
        let lbl = format!("Chart: {}", kind.name());
        tree.tab(
            NID_CHART_BASE + i as u32,
            layout::chart_mode_rect(i),
            &lbl,
            doc.chart_kind == kind,
            false,
        );
    }
    tree.button(
        NID_COL_X,
        layout::col_x_rect(),
        &format!("Cycle X Column (Current: {})", doc.col_name(doc.x_col)),
        doc.table.col_count() > 1,
        false,
    );
    tree.button(
        NID_COL_Y,
        layout::col_y_rect(),
        &format!("Cycle Y Column (Current: {})", doc.col_name(doc.y_col)),
        !doc.table.numeric_columns().is_empty(),
        false,
    );
    tree.button(
        NID_COL_Y2,
        layout::col_y2_rect(),
        &format!("Cycle Y2 Column (Current: {})", doc.col_name(doc.y2_col)),
        !doc.table.numeric_columns().is_empty(),
        doc.show_y2,
    );
    for (i, &pal) in ColorPalette::ALL.iter().enumerate() {
        let lbl = format!("Palette: {}", pal.name());
        tree.button(
            NID_PALETTE_BASE + i as u32,
            layout::palette_rect(i),
            &lbl,
            true,
            doc.palette == pal,
        );
    }

    // 3. Right Statistics Inspector (3 live readouts + 5 interactive controls incl. Slider)
    if let Some(st) = doc.active_y_stats() {
        tree.label_val(
            NID_STAT_CORE,
            layout::stat_core_sem_rect(),
            &format!("Stats ({})", doc.col_name(doc.y_col)),
            &format!(
                "N={} Sum={} Mean={} Med={}",
                st.count,
                fmt_q2_compact(st.sum),
                fmt_q2_compact(st.mean),
                fmt_q2_compact(st.median)
            ),
        );
        tree.label_val(
            NID_STAT_SPREAD,
            layout::stat_spread_sem_rect(),
            "Spread",
            &format!(
                "Min={} Max={} SD={} IQR={}",
                fmt_q2_compact(st.min),
                fmt_q2_compact(st.max),
                fmt_q2_compact(st.stddev),
                fmt_q2_compact(st.iqr)
            ),
        );
    } else {
        tree.label_val(
            NID_STAT_CORE,
            layout::stat_core_sem_rect(),
            "Stats",
            "No numeric values",
        );
        tree.label_val(NID_STAT_SPREAD, layout::stat_spread_sem_rect(), "Spread", "N/A");
    }

    let reg_val = if let Some(rg) = doc.active_regression() {
        format!(
            "r={} R2={} {}",
            fmt_signed_milli(rg.pearson_r_milli),
            fmt_milli(rg.r_squared_milli),
            rg.equation_string()
        )
    } else {
        String::from("r=N/A")
    };
    tree.label_val(NID_STAT_REG, layout::reg_card_rect(), "Correlation & OLS", &reg_val);

    tree.button(
        NID_NUDGE_DOWN,
        layout::nudge_down_rect(),
        "Decrease Active Row Y by 10%",
        doc.table.row_count() > 0,
        false,
    );
    tree.button(
        NID_NUDGE_UP,
        layout::nudge_up_rect(),
        "Increase Active Row Y by 10%",
        doc.table.row_count() > 0,
        false,
    );
    tree.button(
        NID_SORT_Y,
        layout::sort_y_rect(),
        "Sort Rows by Active Y Column",
        doc.table.row_count() > 1,
        false,
    );
    tree.button(
        NID_SWAP_XY,
        layout::swap_xy_rect(),
        "Swap X and Y Columns",
        doc.table.col_count() > 1,
        false,
    );
    let bins_val = format!("{} bins", doc.hist_bins);
    tree.push(
        NID_HIST_BINS,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE,
        layout::hist_bins_rect(),
        &format!("Histogram Bins (Current: {})", doc.hist_bins),
        &bins_val,
    );

    // 4. Bottom Compact Data Table, ScrollArea & Row Editor
    let total_rows = doc.table.row_count();
    let vr = visible_table_rows(doc);
    let scroll_val = if total_rows == 0 {
        String::from("0 rows")
    } else {
        format!(
            "rows {}-{}/{} ({} cols)",
            doc.table_scroll + 1,
            doc.table_scroll + vr,
            total_rows,
            doc.table.col_count()
        )
    };
    tree.scrollarea(
        NID_TABLE_SCROLL,
        layout::table_scroll_rect(),
        "Data Table",
        &scroll_val,
    );
    tree.textbox(
        NID_ROW_EDITOR,
        layout::row_editor_rect(),
        "Selected Row CSV Editor",
        &doc.row_editor,
        doc.focus == FocusField::RowEditor,
    );
    tree.button(
        NID_APPLY_ROW,
        layout::apply_row_rect(),
        "Apply Edited Row",
        total_rows > 0,
        false,
    );
    tree.button(NID_ADD_ROW, layout::add_row_rect(), "Add Data Row", true, false);
    tree.button(
        NID_DEL_ROW,
        layout::del_row_rect(),
        "Delete Selected Row",
        total_rows > 2,
        false,
    );
    tree.button(
        NID_SCROLL_UP,
        layout::scroll_up_rect(),
        "Scroll Table Up",
        doc.table_scroll > 0,
        false,
    );
    tree.button(
        NID_SCROLL_DOWN,
        layout::scroll_down_rect(),
        "Scroll Table Down",
        doc.table_scroll + MAX_VISIBLE_TABLE_ROWS < total_rows,
        false,
    );

    let vc = visible_table_cols(doc);
    for c in 0..vc {
        let cname = doc.col_name(c);
        let lbl = format!("Select Column: {cname}");
        tree.button(
            NID_COL_HDR_BASE + c as u32,
            layout::table_col_hdr_rect(c, vc),
            &lbl,
            true,
            c == doc.y_col,
        );
    }

    for slot in 0..vr {
        let ri = doc.table_scroll + slot;
        let lbl = format!("Row {}: {}", ri + 1, doc.table.x_label(doc.x_col, ri));
        let val = doc.table.format_row_csv_line(ri);
        tree.list_item_in(
            NID_ROW_BASE + slot as u32,
            NID_TABLE_SCROLL,
            layout::table_row_rect(slot),
            &lbl,
            &val,
            ri == doc.selected_row,
        );
    }

    // 5. Center Interactive Chart Canvas (`Role::Canvas`, CAP_COMMAND | CAP_SCROLL) & Status Bar
    let canvas_val = format!(
        "{} | {} | {} | X:{} Y:{} | N={} | Grid:{} Trend:{}",
        doc.table.title,
        doc.chart_kind.short_label(),
        doc.palette.name(),
        doc.col_name(doc.x_col),
        doc.col_name(doc.y_col),
        total_rows,
        if doc.show_grid { "ON" } else { "OFF" },
        if doc.show_trendline { "ON" } else { "OFF" },
    );
    tree.canvas(
        NID_CHART_CANVAS,
        CHART_CARD_RECT,
        "DataPlot Visualization Canvas",
        &canvas_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

// ---------------------------------------------------------------------------
// Argument Parsing & Action Helpers
// ---------------------------------------------------------------------------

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

fn parse_bool_toggle(arg: &str, cur: bool) -> Option<bool> {
    let a = arg.trim();
    if a.is_empty() || verb_eq(a, "toggle") {
        Some(!cur)
    } else if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
        Some(true)
    } else if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
        Some(false)
    } else {
        None
    }
}

fn handle_bins_adjust(doc: &mut DataPlotDoc, arg: &str) -> SemanticOutcome {
    let s = arg.trim().strip_suffix("bins").unwrap_or(arg.trim()).trim();
    if s.is_empty() || verb_eq(s, "cycle") {
        doc.cycle_hist_bins();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "inc") {
        if let Some(&next) = HIST_BIN_OPTIONS.iter().find(|&&b| b > doc.hist_bins) {
            doc.set_hist_bins(next);
        } else {
            doc.set_hist_bins(doc.hist_bins.saturating_add(1));
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "dec") {
        if let Some(&prev) = HIST_BIN_OPTIONS.iter().rev().find(|&&b| b < doc.hist_bins) {
            doc.set_hist_bins(prev);
        } else {
            doc.set_hist_bins(doc.hist_bins.saturating_sub(1));
        }
        return SemanticOutcome::Ok;
    }
    let Some(next) = parse_adjust_delta(s, doc.hist_bins as i32, 1, 3, 16) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_hist_bins(next as usize);
    SemanticOutcome::Ok
}

fn handle_table_scroll(doc: &mut DataPlotDoc, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = doc.table.row_count().saturating_sub(MAX_VISIBLE_TABLE_ROWS);
    if verb_eq(s, "up") {
        doc.scroll_table(-1);
    } else if verb_eq(s, "down") {
        doc.scroll_table(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_table(-(MAX_VISIBLE_TABLE_ROWS as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_table(MAX_VISIBLE_TABLE_ROWS as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.table_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.table_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, doc.table_scroll as i32, 1, 0, max_s as i32) {
        doc.table_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Table scroll {}/{}", doc.table_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_canvas_scroll(doc: &mut DataPlotDoc, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let rows = doc.table.row_count();
    if rows == 0 {
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "up") || verb_eq(s, "left") || verb_eq(s, "prev") {
        doc.select_row(doc.selected_row.saturating_sub(1));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") || verb_eq(s, "right") || verb_eq(s, "next") {
        doc.select_row((doc.selected_row + 1).min(rows - 1));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.select_row(0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.select_row(rows - 1);
        return SemanticOutcome::Ok;
    }
    if let Some(v) = parse_adjust_delta(s, doc.selected_row as i32, 1, 0, (rows - 1) as i32) {
        doc.select_row(v.max(0) as usize);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against `DataPlotDoc` & `FsBackend`.
pub fn execute_command(
    doc: &mut DataPlotDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "dataset") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "reset") {
            doc.reset_active_preset();
            return SemanticOutcome::Ok;
        }
        let idx = if let Ok(n) = a.parse::<usize>() {
            if n < DATASET_COUNT { Some(n) } else { None }
        } else if verb_eq(a, "boot") || verb_eq(a, "os") {
            Some(0)
        } else if verb_eq(a, "saas") || verb_eq(a, "revenue") {
            Some(1)
        } else if verb_eq(a, "llm") || verb_eq(a, "latency") {
            Some(2)
        } else if verb_eq(a, "cpu") || verb_eq(a, "heat") || verb_eq(a, "heatmap") {
            Some(3)
        } else {
            None
        };
        let Some(di) = idx else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_dataset(di);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "chart") {
        let a = args.trim().to_ascii_lowercase();
        let kind = if let Ok(idx) = a.parse::<usize>() {
            if idx < ChartKind::ALL.len() {
                Some(ChartKind::from_index(idx))
            } else {
                None
            }
        } else {
            ChartKind::from_slug(&a)
        };
        let Some(k) = kind else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_chart_kind(k);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "palette") {
        let a = args.trim().to_ascii_lowercase();
        let pal = if let Ok(idx) = a.parse::<usize>() {
            if idx < ColorPalette::ALL.len() {
                Some(ColorPalette::from_index(idx))
            } else {
                None
            }
        } else {
            ColorPalette::from_slug(&a)
        };
        let Some(p) = pal else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_palette(p);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "col.x") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            doc.cycle_x_col(1);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "prev") {
            doc.cycle_x_col(-1);
            return SemanticOutcome::Ok;
        }
        let Some(col) = doc.find_col_index(a) else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.set_x_col(col) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "col.y") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            doc.cycle_y_col(1);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "prev") {
            doc.cycle_y_col(-1);
            return SemanticOutcome::Ok;
        }
        let Some(col) = doc.find_col_index(a) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.table.kinds.get(col) != Some(&ColKind::Numeric) {
            return SemanticOutcome::Unsupported;
        }
        doc.set_y_col(col);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "col.y2") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            doc.cycle_y2_col(1);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "prev") {
            doc.cycle_y2_col(-1);
            return SemanticOutcome::Ok;
        }
        let Some(col) = doc.find_col_index(a) else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.set_y2_col(col) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "swap_xy") {
        doc.swap_xy();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let Some(next) = parse_bool_toggle(args, doc.show_grid) else {
            return SemanticOutcome::Unsupported;
        };
        doc.show_grid = next;
        doc.status = format!("Gridlines: {}", if next { "ON" } else { "OFF" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "trendline") || verb_eq(verb, "trend") {
        let Some(next) = parse_bool_toggle(args, doc.show_trendline) else {
            return SemanticOutcome::Unsupported;
        };
        doc.show_trendline = next;
        doc.status = format!("OLS Trendline: {}", if next { "ON" } else { "OFF" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "labels") {
        let Some(next) = parse_bool_toggle(args, doc.show_labels) else {
            return SemanticOutcome::Unsupported;
        };
        doc.show_labels = next;
        doc.status = format!("Value Labels: {}", if next { "ON" } else { "OFF" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "y2") {
        let Some(next) = parse_bool_toggle(args, doc.show_y2) else {
            return SemanticOutcome::Unsupported;
        };
        doc.show_y2 = next;
        doc.status = format!("Secondary Series (Y2): {}", if next { "ON" } else { "OFF" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bins") {
        return handle_bins_adjust(doc, args);
    }

    if verb_eq(verb, "row.select") {
        let a = args.trim();
        let rows = doc.table.row_count();
        if rows == 0 {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(a, "up") || verb_eq(a, "prev") {
            doc.select_row(doc.selected_row.saturating_sub(1));
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "down") || verb_eq(a, "next") {
            doc.select_row((doc.selected_row + 1).min(rows - 1));
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "first") || verb_eq(a, "top") {
            doc.select_row(0);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "last") || verb_eq(a, "bottom") {
            doc.select_row(rows - 1);
            return SemanticOutcome::Ok;
        }
        let Ok(idx) = a.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= rows {
            return SemanticOutcome::Unsupported;
        }
        doc.select_row(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "row.scroll") {
        return handle_table_scroll(doc, args);
    }

    if verb_eq(verb, "row.edit") {
        let line = unquote_if_wrapped(args);
        if line.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.row_editor = String::from(line);
        if let Err(e) = doc.apply_row_editor() {
            doc.status = format!("Row error: {e}");
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "row.add") {
        let line = unquote_if_wrapped(args);
        if !line.is_empty() {
            doc.row_editor = String::from(line);
        }
        doc.add_row();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "row.delete") {
        doc.delete_selected_row();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "row.nudge") {
        let a = args.trim().strip_suffix('%').unwrap_or(args.trim()).trim();
        let pct = if a.is_empty() || verb_eq(a, "up") || verb_eq(a, "inc") {
            10i64
        } else if verb_eq(a, "down") || verb_eq(a, "dec") {
            -10i64
        } else if let Ok(v) = a.parse::<i64>() {
            v.clamp(-90, 500)
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.nudge_selected_y(pct);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sort") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.sort_by_y();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "asc") {
            doc.sort_desc = true; // sort_by_y flips sort_desc before sorting
            doc.sort_by_y();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "desc") {
            doc.sort_desc = false;
            doc.sort_by_y();
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "stats") {
        if let Some(st) = doc.active_y_stats() {
            let reg = doc
                .active_regression()
                .map(|r| format!(" r={} R2={}", fmt_signed_milli(r.pearson_r_milli), fmt_milli(r.r_squared_milli)))
                .unwrap_or_default();
            doc.status = format!(
                "{}: N={} Mean={} Med={} SD={} IQR={}{}",
                doc.col_name(doc.y_col),
                st.count,
                fmt_q2_compact(st.mean),
                fmt_q2_compact(st.median),
                fmt_q2_compact(st.stddev),
                fmt_q2_compact(st.iqr),
                reg,
            );
        } else {
            doc.status = String::from("No numeric statistics available");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = unquote_if_wrapped(args);
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path set: {}", doc.file_path);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let p = unquote_if_wrapped(args);
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        let p = unquote_if_wrapped(args);
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.load_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let a = args.trim();
        let res = if verb_eq(a, "svg") {
            doc.export_svg_to_fs(fs)
        } else if verb_eq(a, "png") {
            doc.export_png_to_fs(fs)
        } else if verb_eq(a, "pdf") {
            doc.export_pdf_to_fs(fs)
        } else if verb_eq(a, "csv") {
            doc.export_csv_to_fs(fs)
        } else {
            return SemanticOutcome::Unsupported;
        };
        if let Err(e) = res {
            doc.status = format!("Export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: dataset chart palette col.x/y/y2 swap_xy grid trendline labels y2 bins row.* sort undo/redo stats save load export",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        doc.status = format!(
            "{} | {} | {} | X:{} Y:{} | {}r x {}c | row {}/{}",
            doc.chart_kind.short_label(),
            doc.palette.name(),
            doc.table.title,
            doc.col_name(doc.x_col),
            doc.col_name(doc.y_col),
            doc.table.row_count(),
            doc.table.col_count(),
            doc.selected_row + 1,
            doc.table.row_count(),
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `DataPlotDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut DataPlotDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`) — supports Command + SetValue fallback
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.focus = FocusField::FilePath;
                doc.status = format!("Path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_SVG if is_click => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_CSV if is_click => {
            if let Err(e) = doc.export_csv_to_fs(fs) {
                doc.status = format!("CSV export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_GRID if is_toggle => {
            doc.toggle_grid();
            SemanticOutcome::Ok
        }
        NID_TRENDLINE if is_toggle => {
            doc.toggle_trendline();
            SemanticOutcome::Ok
        }
        NID_LABELS if is_toggle => {
            doc.toggle_labels();
            SemanticOutcome::Ok
        }
        NID_Y2_TOGGLE if is_toggle => {
            doc.toggle_y2();
            SemanticOutcome::Ok
        }
        NID_RESET_PRESET if is_click => {
            doc.reset_active_preset();
            SemanticOutcome::Ok
        }
        id if (NID_DATASET_BASE..NID_DATASET_BASE + DATASET_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.select_dataset((id - NID_DATASET_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_CHART_BASE..NID_CHART_BASE + ChartKind::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_chart_kind(ChartKind::from_index((id - NID_CHART_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_COL_X => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.cycle_x_col(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let d = if verb_eq(arg.trim(), "dec") || arg.trim().starts_with('-') {
                    -1
                } else {
                    1
                };
                doc.cycle_x_col(d);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_COL_Y => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.cycle_y_col(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let d = if verb_eq(arg.trim(), "dec") || arg.trim().starts_with('-') {
                    -1
                } else {
                    1
                };
                doc.cycle_y_col(d);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_COL_Y2 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.cycle_y2_col(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let d = if verb_eq(arg.trim(), "dec") || arg.trim().starts_with('-') {
                    -1
                } else {
                    1
                };
                doc.cycle_y2_col(d);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PALETTE_BASE..NID_PALETTE_BASE + ColorPalette::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            doc.set_palette(ColorPalette::from_index((id - NID_PALETTE_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_NUDGE_DOWN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.nudge_selected_y(-10);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => execute_command(doc, fs, &format!("row.nudge {arg}")),
            _ => SemanticOutcome::Unsupported,
        },
        NID_NUDGE_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.nudge_selected_y(10);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => execute_command(doc, fs, &format!("row.nudge {arg}")),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SORT_Y if is_click => {
            doc.sort_by_y();
            SemanticOutcome::Ok
        }
        NID_SWAP_XY if is_click => {
            doc.swap_xy();
            SemanticOutcome::Ok
        }
        NID_HIST_BINS => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.cycle_hist_bins();
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_bins_adjust(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_TABLE_SCROLL => match action {
            SemanticAction::Scroll(arg) => handle_table_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ROW_EDITOR => match action {
            SemanticAction::SetValue(v) => {
                doc.row_editor = String::from(v);
                doc.focus = FocusField::RowEditor;
                doc.status = String::from("Row editor updated — click Apply or + Row");
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::RowEditor;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_APPLY_ROW if is_click => {
            if let Err(e) = doc.apply_row_editor() {
                doc.status = format!("Row error: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_ADD_ROW if is_click => {
            doc.add_row();
            SemanticOutcome::Ok
        }
        NID_DEL_ROW if is_click => {
            doc.delete_selected_row();
            SemanticOutcome::Ok
        }
        NID_SCROLL_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_table(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_table_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCROLL_DOWN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_table(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_table_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_COL_HDR_BASE..NID_COL_HDR_BASE + visible_table_cols(doc) as u32)
            .contains(&id)
            && is_click =>
        {
            doc.set_y_col((id - NID_COL_HDR_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_ROW_BASE..NID_ROW_BASE + visible_table_rows(doc) as u32).contains(&id) => {
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    let ri = doc.table_scroll + (id - NID_ROW_BASE) as usize;
                    doc.select_row(ri);
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) => handle_table_scroll(doc, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_CHART_CANVAS => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_canvas_scroll(doc, arg),
            SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
            SemanticAction::SetValue(v) => {
                if let Some(kind) = ChartKind::from_slug(v) {
                    doc.set_chart_kind(kind);
                    SemanticOutcome::Ok
                } else {
                    execute_command(doc, fs, v)
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STAT_CORE | NID_STAT_SPREAD | NID_STAT_REG | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
