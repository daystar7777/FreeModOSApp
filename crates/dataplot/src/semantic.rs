//! DataPlot — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Exposes 50+ labeled interactive controls (`<= 96` max nodes) with unique non-zero IDs
//! and strictly in-bounds, pairwise non-overlapping `Rect`s.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::data::{DATASET_COUNT, DATASET_NAMES};
use crate::fixed::{fmt_milli, fmt_q2_compact, fmt_signed_milli};
use crate::layout::{
    self, CHART_CARD_RECT, MAX_VISIBLE_TABLE_COLS, MAX_VISIBLE_TABLE_ROWS, STATUS_RECT,
};
use crate::model::{ChartKind, ColorPalette, DataPlotDoc, FocusField};

// Stable unique non-zero semantic node IDs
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
pub const NID_HIST_BINS: u32 = 59;

pub const NID_ROW_EDITOR: u32 = 60;
pub const NID_APPLY_ROW: u32 = 61;
pub const NID_ADD_ROW: u32 = 62;
pub const NID_DEL_ROW: u32 = 63;
pub const NID_SCROLL_UP: u32 = 64;
pub const NID_SCROLL_DOWN: u32 = 65;

pub const NID_COL_HDR_BASE: u32 = 70; // 70..=75 (up to 6 visible column headers)
pub const NID_ROW_BASE: u32 = 80; // 80..=83 (up to 4 visible table rows)

pub const NID_CHART_CANVAS: u32 = 90;
pub const NID_STATUS: u32 = 91;

pub fn visible_table_cols(doc: &DataPlotDoc) -> usize {
    doc.table.col_count().min(MAX_VISIBLE_TABLE_COLS)
}

pub fn visible_table_rows(doc: &DataPlotDoc) -> usize {
    doc.table
        .row_count()
        .saturating_sub(doc.table_scroll)
        .min(MAX_VISIBLE_TABLE_ROWS)
}

/// Build the bounded (`<= 96` nodes, strictly non-overlapping rects) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &DataPlotDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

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
    tree.button(NID_EXPORT_SVG, layout::export_svg_rect(), "Export Vector SVG (/home/chart.svg)", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export High-Res PNG (/home/chart.png)", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 PDF Report (/home/data_report.pdf)", true, false);
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export Clean CSV (/home/data_export.csv)", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.checkbox(NID_GRID, layout::grid_rect(), "Toggle Gridlines (G)", doc.show_grid, true);
    tree.checkbox(NID_TRENDLINE, layout::trend_rect(), "Toggle OLS Trendline (T)", doc.show_trendline, true);
    tree.checkbox(NID_LABELS, layout::labels_rect(), "Toggle Value Labels (L)", doc.show_labels, true);
    tree.checkbox(NID_Y2_TOGGLE, layout::y2_toggle_rect(), "Toggle Secondary Y2 Series", doc.show_y2, true);
    tree.button(NID_RESET_PRESET, layout::reset_btn_rect(), "Reset Curated Dataset", true, false);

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

    // 3. Right Statistics Inspector (3 live readouts + 5 interactive controls)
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
        tree.label_val(NID_STAT_CORE, layout::stat_core_sem_rect(), "Stats", "No numeric values");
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

    tree.button(NID_NUDGE_DOWN, layout::nudge_down_rect(), "Decrease Active Row Y by 10%", doc.table.row_count() > 0, false);
    tree.button(NID_NUDGE_UP, layout::nudge_up_rect(), "Increase Active Row Y by 10%", doc.table.row_count() > 0, false);
    tree.button(NID_SORT_Y, layout::sort_y_rect(), "Sort Rows by Active Y Column", doc.table.row_count() > 1, false);
    tree.button(NID_SWAP_XY, layout::swap_xy_rect(), "Swap X and Y Columns", doc.table.col_count() > 1, false);
    tree.button(
        NID_HIST_BINS,
        layout::hist_bins_rect(),
        &format!("Cycle Histogram Bins (Current: {})", doc.hist_bins),
        true,
        false,
    );

    // 4. Bottom Compact Data Table & Row Editor (6 + <=6 + <=4 = <=16 interactive controls)
    tree.textbox(
        NID_ROW_EDITOR,
        layout::row_editor_rect(),
        "Selected Row CSV Editor",
        &doc.row_editor,
        doc.focus == FocusField::RowEditor,
    );
    tree.button(NID_APPLY_ROW, layout::apply_row_rect(), "Apply Edited Row", doc.table.row_count() > 0, false);
    tree.button(NID_ADD_ROW, layout::add_row_rect(), "Add Data Row", true, false);
    tree.button(NID_DEL_ROW, layout::del_row_rect(), "Delete Selected Row", doc.table.row_count() > 2, false);
    tree.button(NID_SCROLL_UP, layout::scroll_up_rect(), "Scroll Table Up", doc.table_scroll > 0, false);
    tree.button(
        NID_SCROLL_DOWN,
        layout::scroll_down_rect(),
        "Scroll Table Down",
        doc.table_scroll + MAX_VISIBLE_TABLE_ROWS < doc.table.row_count(),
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

    let vr = visible_table_rows(doc);
    for slot in 0..vr {
        let ri = doc.table_scroll + slot;
        let lbl = format!("Row {}: {}", ri + 1, doc.table.x_label(doc.x_col, ri));
        let val = doc.table.format_row_csv_line(ri);
        tree.list_item(
            NID_ROW_BASE + slot as u32,
            layout::table_row_rect(slot),
            &lbl,
            &val,
            ri == doc.selected_row,
        );
    }

    // 5. Center Chart Canvas Document & Bottom Status Bar
    let canvas_val = format!(
        "{} | {} | {} | X:{} Y:{} | N={} | Grid:{} Trend:{}",
        doc.table.title,
        doc.chart_kind.short_label(),
        doc.palette.name(),
        doc.col_name(doc.x_col),
        doc.col_name(doc.y_col),
        doc.table.row_count(),
        if doc.show_grid { "ON" } else { "OFF" },
        if doc.show_trendline { "ON" } else { "OFF" },
    );
    tree.document(
        NID_CHART_CANVAS,
        CHART_CARD_RECT,
        "DataPlot Visualization Canvas",
        &canvas_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `DataPlotDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut DataPlotDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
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
        NID_COL_X if is_click => {
            doc.cycle_x_col(1);
            SemanticOutcome::Ok
        }
        NID_COL_Y if is_click => {
            doc.cycle_y_col(1);
            SemanticOutcome::Ok
        }
        NID_COL_Y2 if is_click => {
            doc.cycle_y2_col(1);
            SemanticOutcome::Ok
        }
        id if (NID_PALETTE_BASE..NID_PALETTE_BASE + ColorPalette::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            doc.set_palette(ColorPalette::from_index((id - NID_PALETTE_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_NUDGE_DOWN if is_click => {
            doc.nudge_selected_y(-10);
            SemanticOutcome::Ok
        }
        NID_NUDGE_UP if is_click => {
            doc.nudge_selected_y(10);
            SemanticOutcome::Ok
        }
        NID_SORT_Y if is_click => {
            doc.sort_by_y();
            SemanticOutcome::Ok
        }
        NID_SWAP_XY if is_click => {
            doc.swap_xy();
            SemanticOutcome::Ok
        }
        NID_HIST_BINS if is_click => {
            doc.cycle_hist_bins();
            SemanticOutcome::Ok
        }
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
        NID_SCROLL_UP if is_click => {
            doc.scroll_table(-1);
            SemanticOutcome::Ok
        }
        NID_SCROLL_DOWN if is_click => {
            doc.scroll_table(1);
            SemanticOutcome::Ok
        }
        id if (NID_COL_HDR_BASE..NID_COL_HDR_BASE + visible_table_cols(doc) as u32)
            .contains(&id)
            && is_click =>
        {
            doc.set_y_col((id - NID_COL_HDR_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_ROW_BASE..NID_ROW_BASE + visible_table_rows(doc) as u32).contains(&id)
            && is_click =>
        {
            let ri = doc.table_scroll + (id - NID_ROW_BASE) as usize;
            doc.select_row(ri);
            SemanticOutcome::Ok
        }
        NID_CHART_CANVAS => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                // Allow direct chart switching via semantic command, e.g. "scatter" or "heatmap"
                if let Some(kind) = ChartKind::from_slug(v) {
                    doc.set_chart_kind(kind);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STAT_CORE | NID_STAT_SPREAD | NID_STAT_REG | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
