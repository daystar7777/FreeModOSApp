//! DataPlot — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! stack safety, modern dark-glass data-analytics UI driven by `desktop_theme().palette()`,
//! and guaranteed zero text overflow/clipping via `uitk::fonts::text_width`.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MK_RBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP, WS_VISIBLE,
};

use crate::chart::{build_chart_scene, hit_chart_row, ChartBody};
use crate::data::{DATASET_COUNT, DATASET_SHORT_NAMES};
use crate::fixed::{fmt_milli, fmt_q2_compact, fmt_signed_milli};
use crate::layout::{
    self, UiTarget, CHART_CARD_RECT, LEFT_RAIL_RECT, MAX_VISIBLE_TABLE_ROWS, STATS_PANEL_RECT,
    STATUS_RECT, TABLE_PANEL_RECT, TOOLBAR_RECT, VIEWPORT_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    ChartKind, ColorPalette, DataPlotDoc, FocusField, EXPORT_CSV_PATH, EXPORT_PDF_PATH,
    EXPORT_PNG_PATH, EXPORT_SVG_PATH,
};
use crate::semantic::{
    self, NID_ADD_ROW, NID_APP_CTL, NID_APPLY_ROW, NID_CHART_BASE, NID_CHART_CANVAS,
    NID_COL_HDR_BASE, NID_COL_X, NID_COL_Y, NID_COL_Y2, NID_DATASET_BASE, NID_DEL_ROW,
    NID_EXPORT_CSV, NID_EXPORT_PDF, NID_EXPORT_PNG, NID_EXPORT_SVG, NID_GRID, NID_HIST_BINS,
    NID_LABELS, NID_LOAD, NID_NUDGE_DOWN, NID_NUDGE_UP, NID_PALETTE_BASE, NID_PATH_INPUT,
    NID_REDO, NID_RESET_PRESET, NID_ROW_BASE, NID_ROW_EDITOR, NID_SAVE, NID_SCROLL_DOWN,
    NID_SCROLL_UP, NID_SORT_Y, NID_SWAP_XY, NID_TABLE_SCROLL, NID_TRENDLINE, NID_UNDO,
    NID_Y2_TOGGLE,
};

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn rgb_col(rgb: (u8, u8, u8)) -> Color {
    Color::rgb(rgb.0, rgb.1, rgb.2)
}

/// Measure with `uitk::fonts::text_width` and truncate cleanly with `..` so text NEVER overflows `max_w`.
fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 6 {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "..";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) + ell_w > max_w {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

/// Pure-integer Bresenham line with thickness and optional dashing on `SurfaceMut`.
#[allow(clippy::too_many_arguments)]
fn draw_line_surf(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    thickness: i32,
    dashed: bool,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut step = 0i32;
    let rad = (thickness - 1).max(0);
    loop {
        if !dashed || (step % 10) < 6 {
            if rad == 0 {
                if clip.contains_point(x0, y0) {
                    surf.put_rgb(x0, y0, color);
                }
            } else {
                for oy in -rad..=rad {
                    for ox in -rad..=rad {
                        if ox * ox + oy * oy <= rad * rad + rad {
                            let px = x0 + ox;
                            let py = y0 + oy;
                            if clip.contains_point(px, py) {
                                surf.put_rgb(px, py, color);
                            }
                        }
                    }
                }
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
        step += 1;
        if step > 2048 {
            break;
        }
    }
}

pub struct App {
    doc: DataPlotDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = DataPlotDoc::new();
        let ts = now_ms();
        doc.sem_log.record(
            ts,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "dataplot",
            &format!(
                "chart={} rows={} cols={}",
                doc.chart_kind.slug(),
                doc.table.row_count(),
                doc.table.col_count()
            ),
        );
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "dataplot",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(
            x,
            y,
            semantic::visible_table_cols(&self.doc),
            semantic::visible_table_rows(&self.doc),
        ) {
            Some(UiTarget::PathInput | UiTarget::RowEditor) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn save_project_logged(&mut self, actor: LogActor) {
        let ts = now_ms();
        match self.doc.save_project_to_fs(&mut self.fs) {
            Ok(()) => {
                let p = self.doc.file_path.clone();
                self.doc.sem_log.log_file(ts, actor, "project.save", &p, "ok");
            }
            Err(e) => {
                self.doc.status = format!("Save failed: {e}");
                let p = self.doc.file_path.clone();
                self.doc
                    .sem_log
                    .log_error(ts, NID_SAVE, "project.save", &p, &e);
            }
        }
    }

    fn load_file_logged(&mut self, actor: LogActor) {
        let ts = now_ms();
        let p = self.doc.file_path.clone();
        match self.doc.load_from_fs(&self.fs) {
            Ok(()) => {
                self.doc.sem_log.log_file(
                    ts,
                    actor,
                    "file.load",
                    &p,
                    &format!("{}r x {}c", self.doc.table.row_count(), self.doc.table.col_count()),
                );
            }
            Err(e) => {
                self.doc.status = format!("Load failed: {e}");
                self.doc.sem_log.log_error(ts, NID_LOAD, "file.load", &p, &e);
            }
        }
    }

    fn handle_click(&mut self, target: UiTarget, secondary: bool, px: i32, py: i32) {
        let ts = now_ms();
        match target {
            UiTarget::SaveProj => self.save_project_logged(LogActor::Human),
            UiTarget::LoadFile => self.load_file_logged(LogActor::Human),
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.status = String::from("Editing file path — press Enter to Load");
                self.doc
                    .sem_log
                    .log_human(ts, NID_PATH_INPUT, "focus", "Data File Path", "editing");
            }
            UiTarget::ExportSvg => match self.doc.export_svg_to_fs(&mut self.fs) {
                Ok(()) => self
                    .doc
                    .sem_log
                    .log_file(ts, LogActor::Human, "export.svg", EXPORT_SVG_PATH, "ok"),
                Err(e) => {
                    self.doc.status = format!("SVG export failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_EXPORT_SVG, "export.svg", EXPORT_SVG_PATH, &e);
                }
            },
            UiTarget::ExportPng => match self.doc.export_png_to_fs(&mut self.fs) {
                Ok(()) => self
                    .doc
                    .sem_log
                    .log_file(ts, LogActor::Human, "export.png", EXPORT_PNG_PATH, "ok"),
                Err(e) => {
                    self.doc.status = format!("PNG export failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_EXPORT_PNG, "export.png", EXPORT_PNG_PATH, &e);
                }
            },
            UiTarget::ExportPdf => match self.doc.export_pdf_to_fs(&mut self.fs) {
                Ok(()) => self
                    .doc
                    .sem_log
                    .log_file(ts, LogActor::Human, "export.pdf", EXPORT_PDF_PATH, "ok"),
                Err(e) => {
                    self.doc.status = format!("PDF export failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_EXPORT_PDF, "export.pdf", EXPORT_PDF_PATH, &e);
                }
            },
            UiTarget::ExportCsv => match self.doc.export_csv_to_fs(&mut self.fs) {
                Ok(()) => self
                    .doc
                    .sem_log
                    .log_file(ts, LogActor::Human, "export.csv", EXPORT_CSV_PATH, "ok"),
                Err(e) => {
                    self.doc.status = format!("CSV export failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_EXPORT_CSV, "export.csv", EXPORT_CSV_PATH, &e);
                }
            },
            UiTarget::Undo => {
                if self.doc.undo() {
                    self.doc
                        .sem_log
                        .log_human(ts, NID_UNDO, "undo", "Table", &self.doc.status);
                }
            }
            UiTarget::Redo => {
                if self.doc.redo() {
                    self.doc
                        .sem_log
                        .log_human(ts, NID_REDO, "redo", "Table", &self.doc.status);
                }
            }
            UiTarget::GridToggle => {
                self.doc.toggle_grid();
                self.doc.sem_log.log_human(
                    ts,
                    NID_GRID,
                    "toggle",
                    "Grid",
                    if self.doc.show_grid { "on" } else { "off" },
                );
            }
            UiTarget::TrendToggle => {
                self.doc.toggle_trendline();
                self.doc.sem_log.log_human(
                    ts,
                    NID_TRENDLINE,
                    "toggle",
                    "Trendline",
                    if self.doc.show_trendline { "on" } else { "off" },
                );
            }
            UiTarget::LabelsToggle => {
                self.doc.toggle_labels();
                self.doc.sem_log.log_human(
                    ts,
                    NID_LABELS,
                    "toggle",
                    "Labels",
                    if self.doc.show_labels { "on" } else { "off" },
                );
            }
            UiTarget::Y2Toggle => {
                self.doc.toggle_y2();
                self.doc.sem_log.log_human(
                    ts,
                    NID_Y2_TOGGLE,
                    "toggle",
                    "Y2 Series",
                    if self.doc.show_y2 { "on" } else { "off" },
                );
            }
            UiTarget::ResetPreset => {
                self.doc.reset_active_preset();
                self.doc
                    .sem_log
                    .log_human(ts, NID_RESET_PRESET, "dataset.reset", &self.doc.table.title, "ok");
            }
            UiTarget::Dataset(i) => {
                self.doc.select_dataset(i);
                self.doc.sem_log.log_human(
                    ts,
                    NID_DATASET_BASE + i as u32,
                    "dataset",
                    &self.doc.table.title,
                    &format!("idx={i}"),
                );
            }
            UiTarget::ChartMode(i) => {
                let kind = ChartKind::from_index(i);
                self.doc.set_chart_kind(kind);
                self.doc.sem_log.log_human(
                    ts,
                    NID_CHART_BASE + i as u32,
                    "chart",
                    kind.name(),
                    kind.slug(),
                );
            }
            UiTarget::ColX => {
                self.doc.cycle_x_col(if secondary { -1 } else { 1 });
                let col = String::from(self.doc.col_name(self.doc.x_col));
                self.doc.sem_log.log_human(ts, NID_COL_X, "col.x", &col, "cycle");
            }
            UiTarget::ColY => {
                self.doc.cycle_y_col(if secondary { -1 } else { 1 });
                let col = String::from(self.doc.col_name(self.doc.y_col));
                self.doc.sem_log.log_human(ts, NID_COL_Y, "col.y", &col, "cycle");
            }
            UiTarget::ColY2 => {
                self.doc.cycle_y2_col(if secondary { -1 } else { 1 });
                let col = String::from(self.doc.col_name(self.doc.y2_col));
                self.doc.sem_log.log_human(ts, NID_COL_Y2, "col.y2", &col, "cycle");
            }
            UiTarget::Palette(i) => {
                let pal = ColorPalette::from_index(i);
                self.doc.set_palette(pal);
                self.doc.sem_log.log_human(
                    ts,
                    NID_PALETTE_BASE + i as u32,
                    "palette",
                    pal.name(),
                    pal.slug(),
                );
            }
            UiTarget::NudgeDown => {
                self.doc.nudge_selected_y(-10);
                self.doc
                    .sem_log
                    .log_human(ts, NID_NUDGE_DOWN, "row.nudge", "Y", "-10%");
            }
            UiTarget::NudgeUp => {
                self.doc.nudge_selected_y(10);
                self.doc
                    .sem_log
                    .log_human(ts, NID_NUDGE_UP, "row.nudge", "Y", "+10%");
            }
            UiTarget::SortY => {
                self.doc.sort_by_y();
                self.doc
                    .sem_log
                    .log_human(ts, NID_SORT_Y, "sort", "Table", &self.doc.status);
            }
            UiTarget::SwapXY => {
                self.doc.swap_xy();
                self.doc
                    .sem_log
                    .log_human(ts, NID_SWAP_XY, "swap_xy", "Columns", &self.doc.status);
            }
            UiTarget::HistBins => {
                self.doc.cycle_hist_bins();
                self.doc.sem_log.log_human(
                    ts,
                    NID_HIST_BINS,
                    "bins",
                    "Histogram Bins",
                    &format!("{}", self.doc.hist_bins),
                );
            }
            UiTarget::RowEditor => {
                self.doc.focus = FocusField::RowEditor;
                self.doc.status = String::from("Editing row CSV — press Enter or Apply");
                self.doc
                    .sem_log
                    .log_human(ts, NID_ROW_EDITOR, "focus", "Row Editor", "editing");
            }
            UiTarget::ApplyRow => {
                self.doc.focus = FocusField::None;
                match self.doc.apply_row_editor() {
                    Ok(()) => self.doc.sem_log.log_human(
                        ts,
                        NID_APPLY_ROW,
                        "row.edit",
                        "Table",
                        &format!("row={}", self.doc.selected_row + 1),
                    ),
                    Err(e) => {
                        self.doc.status = format!("Row error: {e}");
                        self.doc
                            .sem_log
                            .log_error(ts, NID_APPLY_ROW, "row.edit", "Table", &e);
                    }
                }
            }
            UiTarget::AddRow => {
                self.doc.focus = FocusField::None;
                self.doc.add_row();
                self.doc.sem_log.log_human(
                    ts,
                    NID_ADD_ROW,
                    "row.add",
                    "Table",
                    &format!("rows={}", self.doc.table.row_count()),
                );
            }
            UiTarget::DelRow => {
                self.doc.focus = FocusField::None;
                if self.doc.delete_selected_row() {
                    self.doc.sem_log.log_human(
                        ts,
                        NID_DEL_ROW,
                        "row.delete",
                        "Table",
                        &format!("rows={}", self.doc.table.row_count()),
                    );
                }
            }
            UiTarget::ScrollUp => {
                self.doc.scroll_table(-1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_SCROLL_UP,
                    "scroll",
                    "Data Table",
                    &format!("offset={}", self.doc.table_scroll),
                );
            }
            UiTarget::ScrollDown => {
                self.doc.scroll_table(1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_SCROLL_DOWN,
                    "scroll",
                    "Data Table",
                    &format!("offset={}", self.doc.table_scroll),
                );
            }
            UiTarget::TableColHeader(c) => {
                self.doc.set_y_col(c);
                let col = String::from(self.doc.col_name(c));
                self.doc.sem_log.log_human(
                    ts,
                    NID_COL_HDR_BASE + c as u32,
                    "col.select",
                    &col,
                    &format!("idx={c}"),
                );
            }
            UiTarget::TableRow(slot) => {
                self.doc.focus = FocusField::None;
                let ri = self.doc.table_scroll + slot;
                self.doc.select_row(ri);
                self.doc.sem_log.log_human(
                    ts,
                    NID_ROW_BASE + slot as u32,
                    "row.select",
                    "Data Table",
                    &format!("row={}", ri + 1),
                );
            }
            UiTarget::ChartCanvas => {
                self.doc.focus = FocusField::None;
                let scene = build_chart_scene(&self.doc, CHART_CARD_RECT);
                if let Some(ri) = hit_chart_row(&scene, px, py) {
                    self.doc.select_row(ri);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_CHART_CANVAS,
                        "canvas.select",
                        "Chart Canvas",
                        &format!("row={}", ri + 1),
                    );
                }
            }
        }
    }

    fn handle_key(&mut self, vk: u16, modifiers: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (modifiers & MOD_CTRL) != 0;

        // Text editing when FilePath or RowEditor is focused
        if self.doc.focus != FocusField::None {
            if vk == VK_ESCAPE {
                self.doc.focus = FocusField::None;
                return true;
            }
            if vk == VK_RETURN {
                match self.doc.focus {
                    FocusField::FilePath => {
                        self.doc.focus = FocusField::None;
                        self.load_file_logged(LogActor::Human);
                    }
                    FocusField::RowEditor => {
                        self.doc.focus = FocusField::None;
                        match self.doc.apply_row_editor() {
                            Ok(()) => self.doc.sem_log.log_human(
                                ts,
                                NID_ROW_EDITOR,
                                "key.row_commit",
                                "Row Editor",
                                &format!("row={}", self.doc.selected_row + 1),
                            ),
                            Err(e) => {
                                self.doc.status = format!("Row error: {e}");
                                self.doc.sem_log.log_error(
                                    ts,
                                    NID_ROW_EDITOR,
                                    "key.row_commit",
                                    "Row Editor",
                                    &e,
                                );
                            }
                        }
                    }
                    FocusField::None => {}
                }
                return true;
            }
            if vk == VK_BACK {
                let target = match self.doc.focus {
                    FocusField::FilePath => &mut self.doc.file_path,
                    FocusField::RowEditor => &mut self.doc.row_editor,
                    FocusField::None => return false,
                };
                target.pop();
                return true;
            }
            if !ctrl {
                let ch_opt = char::from_u32(input)
                    .filter(|c| !c.is_control())
                    .or_else(|| vk_to_ascii(vk, modifiers).map(|b| b as char));
                if let Some(ch) = ch_opt {
                    let (target, max_len) = match self.doc.focus {
                        FocusField::FilePath => (&mut self.doc.file_path, 96usize),
                        FocusField::RowEditor => (&mut self.doc.row_editor, 160usize),
                        FocusField::None => return false,
                    };
                    if target.len() + ch.len_utf8() <= max_len {
                        target.push(ch);
                        return true;
                    }
                }
            }
            return false;
        }

        // Global shortcuts
        let ascii = vk_to_ascii(vk, 0).map(|b| b.to_ascii_lowercase());
        if ctrl {
            match ascii {
                Some(b'z') => {
                    let ok = self.doc.undo();
                    if ok {
                        self.doc
                            .sem_log
                            .log_human(ts, NID_UNDO, "key.undo", "Table", &self.doc.status);
                    }
                    return ok;
                }
                Some(b'y') => {
                    let ok = self.doc.redo();
                    if ok {
                        self.doc
                            .sem_log
                            .log_human(ts, NID_REDO, "key.redo", "Table", &self.doc.status);
                    }
                    return ok;
                }
                Some(b's') => {
                    self.save_project_logged(LogActor::Human);
                    return true;
                }
                _ => return false,
            }
        }

        match vk {
            VK_UP => {
                if self.doc.selected_row > 0 {
                    self.doc.select_row(self.doc.selected_row - 1);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_TABLE_SCROLL,
                        "key.row",
                        "Data Table",
                        &format!("row={}", self.doc.selected_row + 1),
                    );
                    return true;
                }
                return false;
            }
            VK_DOWN => {
                if self.doc.selected_row + 1 < self.doc.table.row_count() {
                    self.doc.select_row(self.doc.selected_row + 1);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_TABLE_SCROLL,
                        "key.row",
                        "Data Table",
                        &format!("row={}", self.doc.selected_row + 1),
                    );
                    return true;
                }
                return false;
            }
            _ => {}
        }

        match ascii {
            Some(b'1') => {
                self.doc.set_chart_kind(ChartKind::Bar);
                self.doc.sem_log.log_human(ts, NID_CHART_BASE, "key.chart", "Bar", "1");
                true
            }
            Some(b'2') => {
                self.doc.set_chart_kind(ChartKind::Line);
                self.doc.sem_log.log_human(ts, NID_CHART_BASE + 1, "key.chart", "Line", "2");
                true
            }
            Some(b'3') => {
                self.doc.set_chart_kind(ChartKind::Scatter);
                self.doc.sem_log.log_human(ts, NID_CHART_BASE + 2, "key.chart", "Scatter", "3");
                true
            }
            Some(b'4') => {
                self.doc.set_chart_kind(ChartKind::Histogram);
                self.doc.sem_log.log_human(ts, NID_CHART_BASE + 3, "key.chart", "Histogram", "4");
                true
            }
            Some(b'5') => {
                self.doc.set_chart_kind(ChartKind::BoxPlot);
                self.doc.sem_log.log_human(ts, NID_CHART_BASE + 4, "key.chart", "BoxPlot", "5");
                true
            }
            Some(b'6') => {
                self.doc.set_chart_kind(ChartKind::Heatmap);
                self.doc.sem_log.log_human(ts, NID_CHART_BASE + 5, "key.chart", "Heatmap", "6");
                true
            }
            Some(b'g') => {
                self.doc.toggle_grid();
                self.doc.sem_log.log_human(ts, NID_GRID, "key.toggle", "Grid", "g");
                true
            }
            Some(b't') => {
                self.doc.toggle_trendline();
                self.doc.sem_log.log_human(ts, NID_TRENDLINE, "key.toggle", "Trendline", "t");
                true
            }
            Some(b'l') => {
                self.doc.toggle_labels();
                self.doc.sem_log.log_human(ts, NID_LABELS, "key.toggle", "Labels", "l");
                true
            }
            _ => false,
        }
    }

    // ========================================================================
    // Drawing Helpers (100% overflow-safe via `fit_text` + `fonts::text_width`)
    // ========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_text_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        max_w: i32,
        clip: Rect,
    ) {
        let s = fit_text(weight, px, text, max_w);
        if !s.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, x, y, &s, color, clip);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if active {
            c(p.selection)
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active || (hovered && enabled) {
            c(p.accent)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if active {
            c(p.on_selection)
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let weight = if active { Weight::Bold } else { Weight::Regular };
        let fitted = fit_text(weight, 12, label, rect.width() - 6);
        let tw = fonts::text_width(weight, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, weight, 12, tx, ty, &fitted, ink, rect);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_accent_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        bg_col: Color,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if hovered { c(p.accent) } else { bg_col };
        let ink = if hovered { c(p.on_selection) } else { Color::rgb(255, 255, 255) };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, c(p.accent));
        let fitted = fit_text(Weight::Bold, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Bold, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, ty, &fitted, ink, rect);
    }

    fn draw_input_box(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        text: &str,
        focused: bool,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 4, c(p.inset));
        surf.draw_rounded_outline(rect, 4, if focused { c(p.accent) } else { c(p.line) });
        let display = if focused { format!("{text}|") } else { String::from(text) };
        let max_w = rect.width() - 10;
        // Show tail of string if path/row overflows while editing
        let shown = if fonts::text_width(Weight::Regular, 12, &display) <= max_w {
            display
        } else if focused {
            let mut tail = String::new();
            for ch in display.chars().rev() {
                tail.insert(0, ch);
                if fonts::text_width(Weight::Regular, 12, &tail) > max_w {
                    tail.remove(0);
                    break;
                }
            }
            tail
        } else {
            fit_text(Weight::Regular, 12, &display, max_w)
        };
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            rect.left + 5,
            ty,
            &shown,
            c(p.text),
            rect,
        );
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let theme_val = desktop_theme();
        let p = theme_val.palette();
        let mut surf = client.surface_mut(win);
        widgets::draw_window_frame(&mut surf, &self.font, "DataPlot Studio", win.active, true);

        self.draw_toolbar(&mut surf, p);
        self.draw_left_rail(&mut surf, p);
        self.draw_chart_viewport(&mut surf, p);
        self.draw_stats_panel(&mut surf, p);
        self.draw_data_table(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadFile), p);
        self.draw_input_box(
            surf,
            layout::path_input_rect(),
            &self.doc.file_path,
            self.doc.focus == FocusField::FilePath,
            p,
        );

        surf.fill_rect(Rect::from_xywh(270, 39, 1, 22), c(p.line));
        self.draw_accent_pill(surf, layout::export_svg_rect(), "SVG", Color::rgb(14, 116, 144), self.hover == Some(UiTarget::ExportSvg), p);
        self.draw_accent_pill(surf, layout::export_png_rect(), "PNG", Color::rgb(79, 70, 229), self.hover == Some(UiTarget::ExportPng), p);
        self.draw_accent_pill(surf, layout::export_pdf_rect(), "PDF", Color::rgb(190, 24, 93), self.hover == Some(UiTarget::ExportPdf), p);
        self.draw_pill(surf, layout::export_csv_rect(), "CSV", false, true, self.hover == Some(UiTarget::ExportCsv), p);

        surf.fill_rect(Rect::from_xywh(462, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(566, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::grid_rect(), "Grid", self.doc.show_grid, true, self.hover == Some(UiTarget::GridToggle), p);
        self.draw_pill(surf, layout::trend_rect(), "Trend", self.doc.show_trendline, true, self.hover == Some(UiTarget::TrendToggle), p);
        self.draw_pill(surf, layout::labels_rect(), "Labels", self.doc.show_labels, true, self.hover == Some(UiTarget::LabelsToggle), p);

        surf.fill_rect(Rect::from_xywh(748, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::y2_toggle_rect(), "2nd Y", self.doc.show_y2, true, self.hover == Some(UiTarget::Y2Toggle), p);
        self.draw_pill(surf, layout::reset_btn_rect(), "Reset", false, true, self.hover == Some(UiTarget::ResetPreset), p);
    }

    fn draw_left_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LEFT_RAIL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(LEFT_RAIL_RECT.right - 1, LEFT_RAIL_RECT.top, LEFT_RAIL_RECT.right, LEFT_RAIL_RECT.bottom),
            c(p.line),
        );

        self.draw_text_fit(surf, Weight::Bold, 12, 10, 71, "DATASETS", c(p.muted), 156, LEFT_RAIL_RECT);
        for i in 0..DATASET_COUNT {
            self.draw_pill(
                surf,
                layout::dataset_rect(i),
                DATASET_SHORT_NAMES[i],
                self.doc.dataset_idx == Some(i),
                true,
                self.hover == Some(UiTarget::Dataset(i)),
                p,
            );
        }

        self.draw_text_fit(surf, Weight::Bold, 12, 10, 189, "CHART TYPE", c(p.muted), 156, LEFT_RAIL_RECT);
        for (i, &kind) in ChartKind::ALL.iter().enumerate() {
            self.draw_pill(
                surf,
                layout::chart_mode_rect(i),
                kind.short_label(),
                self.doc.chart_kind == kind,
                true,
                self.hover == Some(UiTarget::ChartMode(i)),
                p,
            );
        }

        self.draw_text_fit(surf, Weight::Bold, 12, 10, 285, "COLUMNS", c(p.muted), 156, LEFT_RAIL_RECT);
        self.draw_pill(
            surf,
            layout::col_x_rect(),
            &format!("X: {}", self.doc.col_name(self.doc.x_col)),
            false,
            self.doc.table.col_count() > 1,
            self.hover == Some(UiTarget::ColX),
            p,
        );
        self.draw_pill(
            surf,
            layout::col_y_rect(),
            &format!("Y: {}", self.doc.col_name(self.doc.y_col)),
            true,
            !self.doc.table.numeric_columns().is_empty(),
            self.hover == Some(UiTarget::ColY),
            p,
        );
        self.draw_pill(
            surf,
            layout::col_y2_rect(),
            &format!("Y2: {}", self.doc.col_name(self.doc.y2_col)),
            self.doc.show_y2,
            !self.doc.table.numeric_columns().is_empty(),
            self.hover == Some(UiTarget::ColY2),
            p,
        );

        self.draw_text_fit(surf, Weight::Bold, 12, 10, 375, "PALETTE", c(p.muted), 156, LEFT_RAIL_RECT);
        for (i, &pal) in ColorPalette::ALL.iter().enumerate() {
            let r = layout::palette_rect(i);
            let active = self.doc.palette == pal;
            self.draw_pill(
                surf,
                r,
                pal.short_label(),
                active,
                true,
                self.hover == Some(UiTarget::Palette(i)),
                p,
            );
            // Vibrant bottom color accent bar inside each palette chip
            surf.fill_rect(
                Rect::new(r.left + 4, r.bottom - 3, r.right - 4, r.bottom - 1),
                rgb_col(pal.series_rgb(0)),
            );
        }
    }

    fn draw_chart_viewport(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(VIEWPORT_RECT, c(p.inset));

        let card = CHART_CARD_RECT;
        let scene = build_chart_scene(&self.doc, card);
        let pr = scene.plot_rect;

        // Dark-glass elevated chart card
        surf.fill_rounded_rect(card, 8, c(p.surface));
        surf.draw_rounded_outline(card, 8, c(p.line));
        surf.fill_rounded_rect(pr, 4, c(p.inset));

        // Title & Subtitle (left half) + Legend (right half)
        let title_max_w = (card.width() * 55) / 100;
        self.draw_text_fit(
            surf,
            Weight::Bold,
            14,
            card.left + 12,
            card.top + 3,
            &scene.title,
            c(p.text),
            title_max_w,
            card,
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            card.left + 12,
            card.top + 19,
            &scene.subtitle,
            c(p.muted),
            card.width() - 24,
            card,
        );

        // Legend (top-right, measured dynamically to guarantee zero overlap with title)
        let min_legend_x = card.left + 16 + title_max_w;
        let mut lx = card.right - 10;
        for (lbl, rgb, dashed) in scene.legend.iter().rev() {
            let short = fit_text(Weight::Regular, 12, lbl, 96);
            let tw = fonts::text_width(Weight::Regular, 12, &short);
            let item_w = tw + 16;
            if lx - item_w < min_legend_x {
                break;
            }
            lx -= item_w;
            let ly = card.top + 10;
            if *dashed {
                draw_line_surf(surf, lx, ly + 1, lx + 11, ly + 1, rgb_col(*rgb), 2, true, card);
            } else {
                surf.fill_rounded_rect(Rect::from_xywh(lx, ly - 3, 9, 9), 2, rgb_col(*rgb));
            }
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                lx + 13,
                card.top + 3,
                &short,
                c(p.text),
                card,
            );
            lx -= 8;
        }

        // Gridlines & Y ticks
        for (py, lbl) in &scene.y_ticks {
            if scene.show_grid {
                surf.fill_rect_alpha(Rect::new(pr.left, *py, pr.right, *py + 1), c(p.line), 110);
            }
            let max_lw = (pr.left - card.left - 8).max(20);
            let fitted = fit_text(Weight::Regular, 12, lbl, max_lw);
            let tw = fonts::text_width(Weight::Regular, 12, &fitted);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                (pr.left - tw - 5).max(card.left + 3),
                *py - FONT_H / 2,
                &fitted,
                c(p.muted),
                card,
            );
        }

        // Axes frame
        surf.fill_rect(Rect::new(pr.left, pr.top, pr.left + 1, pr.bottom), c(p.line));
        surf.fill_rect(Rect::new(pr.left, pr.bottom, pr.right, pr.bottom + 1), c(p.line));

        // Chart body rendering
        match &scene.body {
            ChartBody::Bars { items, zero_y, trend } => {
                surf.fill_rect(Rect::new(pr.left, *zero_y, pr.right, *zero_y + 1), c(p.line));
                for b in items {
                    surf.fill_rounded_rect(b.rect, 2, rgb_col(b.color));
                    if b.row_idx == scene.selected_row {
                        surf.draw_rounded_outline(b.rect, 2, Color::rgb(255, 255, 255));
                    }
                    if scene.show_labels {
                        let s = fit_text(Weight::Regular, 12, &b.value_label, 42);
                        let tw = fonts::text_width(Weight::Regular, 12, &s);
                        let tx = ((b.rect.left + b.rect.right - tw) / 2)
                            .clamp(pr.left + 2, pr.right - tw - 2);
                        let ty = (b.rect.top - 15).max(pr.top + 1);
                        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &s, c(p.text), pr);
                    }
                }
                if let Some((x0, y0, x1, y1)) = trend {
                    draw_line_surf(surf, *x0, *y0, *x1, *y1, rgb_col(scene.trend_color), 2, true, pr);
                }
            }
            ChartBody::Lines { series, trend } => {
                for s in series {
                    let col = rgb_col(s.color);
                    for win in s.points.windows(2) {
                        draw_line_surf(surf, win[0].0, win[0].1, win[1].0, win[1].1, col, 2, false, pr);
                    }
                    for (px, py, lbl, ri) in &s.points {
                        let is_sel = *ri == scene.selected_row;
                        if is_sel {
                            surf.fill_circle(*px, *py, 6, Color::rgb(255, 255, 255), pr);
                        }
                        surf.fill_circle(*px, *py, if is_sel { 4 } else { 3 }, col, pr);
                        if scene.show_labels {
                            let txt = fit_text(Weight::Regular, 12, lbl, 42);
                            let tw = fonts::text_width(Weight::Regular, 12, &txt);
                            let tx = (*px - tw / 2).clamp(pr.left + 2, pr.right - tw - 2);
                            let ty = (*py - 17).max(pr.top + 1);
                            fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &txt, c(p.text), pr);
                        }
                    }
                }
                if let Some((x0, y0, x1, y1)) = trend {
                    draw_line_surf(surf, *x0, *y0, *x1, *y1, rgb_col(scene.trend_color), 2, true, pr);
                }
            }
            ChartBody::Scatter { points, trend } => {
                if let Some((x0, y0, x1, y1)) = trend {
                    draw_line_surf(surf, *x0, *y0, *x1, *y1, rgb_col(scene.trend_color), 2, true, pr);
                }
                for pt in points {
                    let is_sel = pt.row_idx == scene.selected_row;
                    if is_sel {
                        surf.fill_circle(pt.x, pt.y, 7, rgb_col(scene.trend_color), pr);
                    }
                    surf.fill_circle(pt.x, pt.y, 4, rgb_col(pt.color), pr);
                    if scene.show_labels {
                        let txt = fit_text(Weight::Regular, 12, &pt.label, 42);
                        let tx = (pt.x + 6).min(pr.right - 44);
                        let ty = (pt.y - 8).max(pr.top + 1);
                        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &txt, c(p.text), pr);
                    }
                }
            }
            ChartBody::Histogram { bars } => {
                for b in bars {
                    surf.fill_rounded_rect(b.rect, 2, rgb_col(b.color));
                    surf.draw_rounded_outline(b.rect, 2, c(p.inset));
                    if b.count > 0 {
                        let cs = format!("{}", b.count);
                        let tw = fonts::text_width(Weight::Bold, 12, &cs);
                        let tx = (b.rect.left + b.rect.right - tw) / 2;
                        let ty = (b.rect.top - 15).max(pr.top + 1);
                        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, ty, &cs, c(p.text), pr);
                    }
                }
            }
            ChartBody::BoxPlots { boxes } => {
                for b in boxes {
                    let col = rgb_col(b.color);
                    draw_line_surf(surf, b.cx, b.y_whi, b.cx, b.y_q3, col, 2, false, pr);
                    draw_line_surf(surf, b.cx, b.y_q1, b.cx, b.y_wlo, col, 2, false, pr);
                    draw_line_surf(surf, b.cx - b.half_w / 2, b.y_whi, b.cx + b.half_w / 2, b.y_whi, col, 2, false, pr);
                    draw_line_surf(surf, b.cx - b.half_w / 2, b.y_wlo, b.cx + b.half_w / 2, b.y_wlo, col, 2, false, pr);
                    let top = b.y_q3.min(b.y_q1);
                    let bot = b.y_q1.max(b.y_q3).max(top + 4);
                    let box_r = Rect::new(b.cx - b.half_w, top, b.cx + b.half_w, bot);
                    surf.fill_rounded_rect_alpha(box_r, 3, col, 115);
                    surf.draw_rounded_outline(
                        box_r,
                        3,
                        if b.is_active { Color::rgb(255, 255, 255) } else { col },
                    );
                    draw_line_surf(
                        surf,
                        b.cx - b.half_w,
                        b.y_med,
                        b.cx + b.half_w,
                        b.y_med,
                        rgb_col(scene.trend_color),
                        2,
                        false,
                        pr,
                    );
                    for &oy in &b.outliers_y {
                        surf.fill_circle(b.cx, oy, 3, rgb_col(scene.trend_color), pr);
                    }
                    if scene.show_labels {
                        let s = fit_text(Weight::Regular, 12, &b.med_label, 48);
                        let tw = fonts::text_width(Weight::Regular, 12, &s);
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Regular,
                            12,
                            (b.cx - tw / 2).clamp(pr.left + 2, pr.right - tw - 2),
                            (top - 15).max(pr.top + 1),
                            &s,
                            c(p.text),
                            pr,
                        );
                    }
                }
            }
            ChartBody::Heatmap {
                cells,
                row_labels,
                col_labels,
            } => {
                for cell in cells {
                    surf.fill_rounded_rect(cell.rect, 2, rgb_col(cell.bg));
                    if cell.row_idx == scene.selected_row {
                        surf.draw_rounded_outline(cell.rect, 2, Color::rgb(255, 255, 255));
                    }
                    if cell.rect.width() >= 28 && cell.rect.height() >= 15 {
                        let ink = if cell.dark_text {
                            Color::rgb(15, 23, 42)
                        } else {
                            Color::rgb(248, 250, 252)
                        };
                        let s = fit_text(Weight::Regular, 12, &cell.text, cell.rect.width() - 4);
                        let tw = fonts::text_width(Weight::Regular, 12, &s);
                        let tx = cell.rect.left + ((cell.rect.width() - tw) / 2).max(2);
                        let ty = cell.rect.top + (cell.rect.height() - FONT_H) / 2;
                        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &s, ink, cell.rect);
                    }
                }
                for (ry, lbl) in row_labels {
                    let max_w = (pr.left - card.left - 8).max(20);
                    let s = fit_text(Weight::Regular, 12, lbl, max_w);
                    let tw = fonts::text_width(Weight::Regular, 12, &s);
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        12,
                        (pr.left - tw - 5).max(card.left + 3),
                        *ry - FONT_H / 2,
                        &s,
                        c(p.muted),
                        card,
                    );
                }
                let col_max_w = if col_labels.is_empty() {
                    60
                } else {
                    (pr.width() / col_labels.len() as i32) - 4
                };
                for (cx, lbl) in col_labels {
                    let s = fit_text(Weight::Regular, 12, lbl, col_max_w);
                    let tw = fonts::text_width(Weight::Regular, 12, &s);
                    let tx = (*cx - tw / 2).clamp(card.left + 4, card.right - tw - 4);
                    fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, pr.bottom + 5, &s, c(p.muted), card);
                }
            }
        }

        // X ticks for non-heatmap charts
        if !matches!(scene.body, ChartBody::Heatmap { .. }) {
            let max_lw = if scene.x_ticks.len() > 1 {
                (pr.width() / scene.x_ticks.len() as i32).clamp(28, 72)
            } else {
                68
            };
            for (px, lbl) in &scene.x_ticks {
                surf.fill_rect(Rect::new(*px, pr.bottom, *px + 1, pr.bottom + 4), c(p.line));
                let s = fit_text(Weight::Regular, 12, lbl, max_lw);
                let tw = fonts::text_width(Weight::Regular, 12, &s);
                let tx = (*px - tw / 2).clamp(card.left + 4, card.right - tw - 4);
                fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, pr.bottom + 5, &s, c(p.muted), card);
            }
        }
    }

    fn draw_stats_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATS_PANEL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATS_PANEL_RECT.left, STATS_PANEL_RECT.top, STATS_PANEL_RECT.left + 1, STATS_PANEL_RECT.bottom),
            c(p.line),
        );

        let hdr = format!("STATS · {}", self.doc.col_name(self.doc.y_col));
        self.draw_text_fit(surf, Weight::Bold, 12, 700, 71, &hdr, c(p.accent), 172, STATS_PANEL_RECT);

        let stats = self.doc.active_y_stats();
        let kpis: [(&str, String); 8] = if let Some(ref st) = stats {
            [
                ("COUNT (N)", format!("{}", st.count)),
                ("SUM", fmt_q2_compact(st.sum)),
                ("MEAN", fmt_q2_compact(st.mean)),
                ("MEDIAN", fmt_q2_compact(st.median)),
                ("MIN", fmt_q2_compact(st.min)),
                ("MAX", fmt_q2_compact(st.max)),
                ("STDDEV", fmt_q2_compact(st.stddev)),
                ("IQR", fmt_q2_compact(st.iqr)),
            ]
        } else {
            [
                ("COUNT (N)", String::from("0")),
                ("SUM", String::from("-")),
                ("MEAN", String::from("-")),
                ("MEDIAN", String::from("-")),
                ("MIN", String::from("-")),
                ("MAX", String::from("-")),
                ("STDDEV", String::from("-")),
                ("IQR", String::from("-")),
            ]
        };

        for idx in 0..8 {
            let r = layout::stat_kpi_rect(idx / 2, idx % 2);
            surf.fill_rounded_rect(r, 4, c(p.surface));
            surf.draw_rounded_outline(r, 4, c(p.line));
            self.draw_text_fit(surf, Weight::Regular, 12, r.left + 5, r.top + 1, kpis[idx].0, c(p.muted), r.width() - 8, r);
            self.draw_text_fit(surf, Weight::Bold, 12, r.left + 5, r.top + 16, &kpis[idx].1, c(p.text), r.width() - 8, r);
        }

        // Quartiles & Correlation / OLS card
        let rc = layout::reg_card_rect();
        surf.fill_rounded_rect(rc, 5, c(p.surface));
        surf.draw_rounded_outline(rc, 5, c(p.line));
        self.draw_text_fit(surf, Weight::Bold, 12, rc.left + 7, rc.top + 4, "CORRELATION & OLS", c(p.muted), rc.width() - 12, rc);

        if let Some(ref st) = stats {
            let qline = format!(
                "Q1 {} · Q3 {}",
                fmt_q2_compact(st.q1),
                fmt_q2_compact(st.q3)
            );
            self.draw_text_fit(surf, Weight::Regular, 12, rc.left + 7, rc.top + 22, &qline, c(p.text), rc.width() - 12, rc);
        }

        if let Some(rg) = self.doc.active_regression() {
            let abs_r = rg.pearson_r_milli.abs();
            let r_col = if abs_r >= 700 {
                Color::rgb(52, 211, 153)
            } else if abs_r >= 350 {
                Color::rgb(251, 191, 36)
            } else {
                c(p.text)
            };
            let r_line = format!(
                "r={}  R2={}",
                fmt_signed_milli(rg.pearson_r_milli),
                fmt_milli(rg.r_squared_milli)
            );
            self.draw_text_fit(surf, Weight::Bold, 12, rc.left + 7, rc.top + 42, &r_line, r_col, rc.width() - 12, rc);
            let eq = rg.equation_string();
            self.draw_text_fit(surf, Weight::Regular, 12, rc.left + 7, rc.top + 62, &eq, c(p.accent), rc.width() - 12, rc);
        } else {
            self.draw_text_fit(surf, Weight::Regular, 12, rc.left + 7, rc.top + 46, "Need >=2 numeric points", c(p.muted), rc.width() - 12, rc);
        }

        // Quick Actions
        let act_hdr = format!("ROW #{} ACTIONS", self.doc.selected_row + 1);
        self.draw_text_fit(surf, Weight::Bold, 12, 700, 344, &act_hdr, c(p.muted), 172, STATS_PANEL_RECT);
        self.draw_pill(surf, layout::nudge_down_rect(), "-10%", false, self.doc.table.row_count() > 0, self.hover == Some(UiTarget::NudgeDown), p);
        self.draw_pill(surf, layout::nudge_up_rect(), "+10%", false, self.doc.table.row_count() > 0, self.hover == Some(UiTarget::NudgeUp), p);
        self.draw_pill(surf, layout::sort_y_rect(), "Sort Y", false, self.doc.table.row_count() > 1, self.hover == Some(UiTarget::SortY), p);
        self.draw_pill(surf, layout::swap_xy_rect(), "Swap X/Y", false, self.doc.table.col_count() > 1, self.hover == Some(UiTarget::SwapXY), p);
        self.draw_pill(
            surf,
            layout::hist_bins_rect(),
            &format!("Bins: {}", self.doc.hist_bins),
            false,
            true,
            self.hover == Some(UiTarget::HistBins),
            p,
        );
    }

    fn draw_data_table(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TABLE_PANEL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TABLE_PANEL_RECT.top, WIN_W, TABLE_PANEL_RECT.top + 1),
            c(p.line),
        );

        let tbl_hdr = format!(
            "DATA ({}r x {}c)",
            self.doc.table.row_count(),
            self.doc.table.col_count()
        );
        self.draw_text_fit(surf, Weight::Bold, 12, 10, 422, &tbl_hdr, c(p.accent), 152, TABLE_PANEL_RECT);

        self.draw_input_box(
            surf,
            layout::row_editor_rect(),
            &self.doc.row_editor,
            self.doc.focus == FocusField::RowEditor,
            p,
        );
        self.draw_accent_pill(surf, layout::apply_row_rect(), "Apply", Color::rgb(13, 148, 136), self.hover == Some(UiTarget::ApplyRow), p);
        self.draw_accent_pill(surf, layout::add_row_rect(), "+ Row", Color::rgb(37, 99, 235), self.hover == Some(UiTarget::AddRow), p);
        self.draw_pill(surf, layout::del_row_rect(), "Del Row", false, self.doc.table.row_count() > 2, self.hover == Some(UiTarget::DelRow), p);
        self.draw_pill(surf, layout::scroll_up_rect(), "Up", false, self.doc.table_scroll > 0, self.hover == Some(UiTarget::ScrollUp), p);
        self.draw_pill(
            surf,
            layout::scroll_down_rect(),
            "Down",
            false,
            self.doc.table_scroll + MAX_VISIBLE_TABLE_ROWS < self.doc.table.row_count(),
            self.hover == Some(UiTarget::ScrollDown),
            p,
        );

        // Column headers
        let idx_r = layout::table_idx_hdr_rect();
        surf.fill_rounded_rect(idx_r, 3, c(p.inset));
        self.draw_text_fit(surf, Weight::Bold, 12, idx_r.left + 12, idx_r.top + 1, "#", c(p.muted), 20, idx_r);

        let vc = semantic::visible_table_cols(&self.doc);
        for col in 0..vc {
            let cr = layout::table_col_hdr_rect(col, vc);
            let is_y = col == self.doc.y_col;
            let is_x = col == self.doc.x_col;
            let is_y2 = self.doc.has_distinct_y2() && col == self.doc.y2_col;
            let hovered = self.hover == Some(UiTarget::TableColHeader(col));
            let bg = if is_y {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            let ink = if is_y { c(p.on_selection) } else { c(p.text) };
            surf.fill_rounded_rect(cr, 3, bg);
            let tag = if is_y {
                "[Y] "
            } else if is_y2 {
                "[Y2] "
            } else if is_x {
                "[X] "
            } else {
                ""
            };
            let lbl = format!("{}{}", tag, self.doc.col_name(col));
            self.draw_text_fit(surf, Weight::Bold, 12, cr.left + 6, cr.top + 1, &lbl, ink, cr.width() - 10, cr);
        }

        // Visible rows
        let vr = semantic::visible_table_rows(&self.doc);
        for slot in 0..vr {
            let ri = self.doc.table_scroll + slot;
            let rr = layout::table_row_rect(slot);
            let is_sel = ri == self.doc.selected_row;
            let hovered = self.hover == Some(UiTarget::TableRow(slot));
            let bg = if is_sel {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else if slot % 2 == 1 {
                c(p.inset)
            } else {
                c(p.surface)
            };
            let ink = if is_sel { c(p.on_selection) } else { c(p.text) };
            let idx_ink = if is_sel { c(p.on_selection) } else { c(p.muted) };
            surf.fill_rounded_rect(rr, 3, bg);
            if is_sel {
                surf.draw_rounded_outline(rr, 3, c(p.accent));
            }
            let rnum = format!("{}", ri + 1);
            self.draw_text_fit(surf, Weight::Regular, 12, rr.left + 10, rr.top + 2, &rnum, idx_ink, 28, rr);

            if let Some(row) = self.doc.table.rows.get(ri) {
                for col in 0..vc {
                    let cr = layout::table_col_hdr_rect(col, vc);
                    let cell_txt = row.get(col).map(|c| c.display_string()).unwrap_or_default();
                    let cell_clip = Rect::new(cr.left, rr.top, cr.right, rr.bottom);
                    self.draw_text_fit(
                        surf,
                        if is_sel { Weight::Bold } else { Weight::Regular },
                        12,
                        cr.left + 6,
                        rr.top + 2,
                        &cell_txt,
                        ink,
                        cr.width() - 10,
                        cell_clip,
                    );
                }
            }
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1), c(p.line));
        let line = format!(
            "{}  |  {}  |  {}  |  {}",
            self.doc.chart_kind.short_label(),
            self.doc.palette.name(),
            format!("Row {}/{}", self.doc.selected_row + 1, self.doc.table.row_count()),
            self.doc.status
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            10,
            STATUS_RECT.top + 5,
            &line,
            c(p.text),
            WIN_W - 20,
            STATUS_RECT,
        );
    }
}

pub fn run_main(_args: &[u8]) -> i32 {
    let Ok(mut client) =
        GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
    else {
        return 1;
    };
    let Ok(mut win) = client.create_window(
        WIN_X,
        WIN_Y,
        WIN_W as u32,
        WIN_H as u32,
        WS_VISIBLE,
        0,
        "DataPlot Studio",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees 64 KiB bare-metal user stack safety
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut publish_sem = false;

        for ev in client.drain_events() {
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => return 0,
                UiEvent::CloseRequest(_) => {
                    app.log_exit(&mut client, win.wid, "close_request");
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                    }
                    redraw = true;
                    publish_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("dataplot"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        now_ms(),
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    app.doc.sem_log = log;
                    if mutated {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        let lbtn = (p.buttons & MK_LBUTTON) != 0;
                        let rbtn = (p.buttons & MK_RBUTTON) != 0;
                        if lbtn || rbtn {
                            if lbtn && win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if lbtn && win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let hit = layout::hit_ui(
                                p.x,
                                p.y,
                                semantic::visible_table_cols(&app.doc),
                                semantic::visible_table_rows(&app.doc),
                            );
                            match hit {
                                Some(target) => {
                                    app.handle_click(target, rbtn && !lbtn, p.x, p.y);
                                    redraw = true;
                                    publish_sem = true;
                                }
                                None => {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
                                    publish_sem = true;
                                }
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else {
                            let nh = layout::hit_ui(
                                p.x,
                                p.y,
                                semantic::visible_table_cols(&app.doc),
                                semantic::visible_table_rows(&app.doc),
                            );
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if TABLE_PANEL_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.scroll_table(-1);
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_TABLE_SCROLL,
                                    "wheel.scroll",
                                    "Data Table",
                                    &format!("offset={}", app.doc.table_scroll),
                                );
                                redraw = true;
                                publish_sem = true;
                            } else if p.wheel < 0 {
                                app.doc.scroll_table(1);
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_TABLE_SCROLL,
                                    "wheel.scroll",
                                    "Data Table",
                                    &format!("offset={}", app.doc.table_scroll),
                                );
                                redraw = true;
                                publish_sem = true;
                            }
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, publish_sem);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }

        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
