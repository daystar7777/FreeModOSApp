//! StencilStudio Pro — Native FreeModOS `uitk` Cutting Mat & Stencil Preparation UI,
//! live island/bridge warning overlay, keyboard/pointer controller, and OS event loop.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, PixelFormat, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL,
    KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_UP, WS_VISIBLE,
};

use crate::engine::{FocusField, InspectorTab, OpLayer, StencilDoc, Tool, UnitMode};
use crate::geom::{Pt, MM_PER_INCH};
use crate::layout::{
    self, MatView, UiTarget, INSPECTOR_RECT, MAX_VISIBLE_FILES, STATUS_RECT,
    TOOLBAR_RECT, TOOL_RAIL_RECT, VIEWPORT_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::raster::{
    ceil_f32_i32, draw_aa_segment, draw_polyline, fill_polygon_alpha, floor_f32_i32, round_f32_i32,
};
use crate::semantic::{
    self, NID_APP_CTL, NID_AUTO_BRIDGE_ALL, NID_BRIDGE_W_DOWN, NID_BRIDGE_W_UP, NID_CLEAR_BRIDGES,
    NID_CUTTING_MAT, NID_DEL, NID_DUP, NID_EXPORT_DXF, NID_EXPORT_FILE_ROW_BASE, NID_EXPORT_GCODE,
    NID_EXPORT_PDF, NID_EXPORT_SVG, NID_EXPORT_TAB_ALL, NID_EXPORT_TAB_REFRESH,
    NID_IMAGE_FILE_ROW_BASE, NID_IMAGE_PATH, NID_LAYER_VIS_BASE, NID_LOAD_DEMO, NID_MAT_200,
    NID_MAT_300, NID_MIRROR_VINYL, NID_NEW_MAT, NID_OBJECTS_LIST, NID_OBJECT_ROW_BASE,
    NID_OBJ_SCROLL_DOWN, NID_OBJ_SCROLL_UP, NID_OPEN_IMAGE, NID_OP_LAYER_BASE, NID_OUTPUT_PATH,
    NID_QUICK_ADD, NID_REDO, NID_REG_MARKS, NID_ROT15, NID_RUN_ISLAND_CHECK, NID_SCALE_DOWN,
    NID_SCALE_UP, NID_SNAP_GRID, NID_TAB_EXPORT, NID_TAB_STENCIL, NID_TAB_TRACE, NID_TEXT_INPUT,
    NID_TOOL_BASE, NID_TRACE_DEMO, NID_TRACE_INVERT, NID_TRACE_LOAD, NID_TRACE_THR_DOWN,
    NID_TRACE_THR_UP, NID_UNDO, NID_UNITS_TOGGLE, NID_WEEDING_BOX,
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
fn op_color(layer: OpLayer) -> Color {
    let (r, g, b) = layer.rgb_tuple();
    Color::rgb(r, g, b)
}

/// Word-wrap `text` onto at most two pixel-fitted lines at `12px Regular`, truncating
/// the second line with `..` only if it still exceeds `max_w`.
fn wrap_two_lines(text: &str, max_w: i32) -> (String, String) {
    if fonts::text_width(Weight::Regular, 12, text) <= max_w {
        return (String::from(text), String::new());
    }
    let mut line1 = String::new();
    let mut line2 = String::new();
    let mut on_second = false;
    for word in text.split_whitespace() {
        if !on_second {
            let cand = if line1.is_empty() {
                String::from(word)
            } else {
                format!("{line1} {word}")
            };
            if fonts::text_width(Weight::Regular, 12, &cand) <= max_w || line1.is_empty() {
                line1 = cand;
            } else {
                on_second = true;
                line2.push_str(word);
            }
        } else {
            line2.push(' ');
            line2.push_str(word);
        }
    }
    if fonts::text_width(Weight::Regular, 12, &line2) > max_w {
        let mut trunc = String::new();
        for ch in line2.chars() {
            let mut probe = trunc.clone();
            probe.push(ch);
            probe.push_str("..");
            if fonts::text_width(Weight::Regular, 12, &probe) > max_w {
                break;
            }
            trunc.push(ch);
        }
        trunc.push_str("..");
        line2 = trunc;
    }
    (line1, line2)
}

// ============================================================================
// Main Application Controller & Cutting Mat Bitmap Cache
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
struct MatCacheKey {
    mat_rev: u64,
    mat_w_bits: u32,
    mat_h_bits: u32,
    units: UnitMode,
    mirrored_htv: bool,
    registration_marks: bool,
    weeding_box: bool,
    snap_grid: bool,
    layer_visible: [bool; 4],
    fmt: PixelFormat,
}

pub struct App {
    doc: StencilDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
    // Cached rendered cutting-mat viewport bitmap (`VIEWPORT_RECT` in window `PixelFormat`).
    // Invalidated ONLY when doc/mirror/view/grid/layer state changes — never on inspector
    // tab switches, button hover, selection changes, or object-list scrolling!
    mat_cache: Vec<u8>,
    mat_cache_key: Option<MatCacheKey>,
}

impl App {
    pub fn new() -> Self {
        let ts = now_ms();
        let mut doc = StencilDoc::new();
        let fs = NativeFs::new();
        doc.refresh_home_files(&fs);
        let detail = format!(
            "{} objs {} islands",
            doc.items.len(),
            doc.report.floating_islands.len()
        );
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
            "stencilstudio",
            &detail,
        );
        Self {
            doc,
            fs,
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
            mat_cache: Vec::new(),
            mat_cache_key: None,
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
            "stencilstudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::NewMat => {
                self.doc.new_blank_mat();
                self.doc.sem_log.log_human(ts, NID_NEW_MAT, "new", "Cutting Mat", "blank");
            }
            UiTarget::LoadDemo => {
                self.doc.load_botanical_starter();
                self.doc.sem_log.log_human(ts, NID_LOAD_DEMO, "demo", "Botanical Badge", "loaded");
            }
            UiTarget::OpenImage => {
                self.doc.inspector_tab = InspectorTab::Trace;
                self.doc.refresh_home_files(&self.fs);
                self.doc.status = format!("Trace tab: {} image(s) in /home", self.doc.home_images.len());
                self.doc.sem_log.log_human(ts, NID_OPEN_IMAGE, "tab", "Image Trace", "open");
            }
            UiTarget::ExportSvg | UiTarget::ExportTabSvg => {
                match self.doc.export_svg_to_fs(&mut self.fs) {
                    Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.svg", &p, "ok"),
                    Err(e) => {
                        self.doc.status = format!("Export SVG failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_SVG, "export.svg", &self.doc.base_path(), &e);
                    }
                }
            }
            UiTarget::ExportDxf | UiTarget::ExportTabDxf => {
                match self.doc.export_dxf_to_fs(&mut self.fs) {
                    Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.dxf", &p, "ok"),
                    Err(e) => {
                        self.doc.status = format!("Export DXF failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_DXF, "export.dxf", &self.doc.base_path(), &e);
                    }
                }
            }
            UiTarget::ExportGcode | UiTarget::ExportTabGcode => {
                match self.doc.export_gcode_to_fs(&mut self.fs) {
                    Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.gcode", &p, "ok"),
                    Err(e) => {
                        self.doc.status = format!("Export G-Code failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_GCODE, "export.gcode", &self.doc.base_path(), &e);
                    }
                }
            }
            UiTarget::ExportPdf | UiTarget::ExportTabPdf => {
                match self.doc.export_pdf_to_fs(&mut self.fs) {
                    Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.pdf", &p, "ok"),
                    Err(e) => {
                        self.doc.status = format!("Export PDF failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_PDF, "export.pdf", &self.doc.base_path(), &e);
                    }
                }
            }
            UiTarget::ExportTabAll => {
                let base = self.doc.base_path();
                match self.doc.export_all_to_fs(&mut self.fs) {
                    Ok(()) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.all", &base, "4 formats"),
                    Err(e) => {
                        self.doc.status = format!("Export All failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_TAB_ALL, "export.all", &base, &e);
                    }
                }
            }
            UiTarget::ExportTabRefresh | UiTarget::TraceRefresh => {
                self.doc.refresh_home_files(&self.fs);
                self.doc.status = format!(
                    "Refreshed /home ({} images, {} exports)",
                    self.doc.home_images.len(),
                    self.doc.home_exports.len()
                );
                self.doc.sem_log.log_human(ts, NID_EXPORT_TAB_REFRESH, "refresh", "/home", "files");
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "Mat", &self.doc.status.clone());
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "Mat", &self.doc.status.clone());
            }
            UiTarget::Dup => {
                self.doc.duplicate_selected();
                self.doc.sem_log.log_human(ts, NID_DUP, "dup", "Item", &self.doc.status.clone());
            }
            UiTarget::Del => {
                self.doc.delete_selected();
                self.doc.sem_log.log_human(ts, NID_DEL, "delete", "Item", &self.doc.status.clone());
            }
            UiTarget::RunIslandCheck | UiTarget::InspCheckIslands => {
                let n = self.doc.run_island_check();
                self.doc.sem_log.log_human(ts, NID_RUN_ISLAND_CHECK, "islands", "Checker", &format!("{} floating", n));
            }
            UiTarget::AutoBridgeAll | UiTarget::InspAutoBridge => {
                let n = self.doc.auto_bridge_all();
                self.doc.sem_log.log_human(ts, NID_AUTO_BRIDGE_ALL, "auto_bridge", "Bridges", &format!("+{} bars", n));
            }
            UiTarget::MirrorVinyl => {
                self.doc.mirror_horizontal();
                self.doc.sem_log.log_human(ts, NID_MIRROR_VINYL, "mirror", "HTV", if self.doc.mirrored_htv { "on" } else { "off" });
            }
            UiTarget::RegMarks => {
                self.doc.registration_marks = !self.doc.registration_marks;
                self.doc.status = String::from(if self.doc.registration_marks {
                    "Registration Marks ON"
                } else {
                    "Registration Marks OFF"
                });
                self.doc.sem_log.log_human(ts, NID_REG_MARKS, "reg_marks", "Mat", if self.doc.registration_marks { "on" } else { "off" });
            }
            UiTarget::WeedingBox => {
                self.doc.weeding_box = !self.doc.weeding_box;
                self.doc.recompute_analysis();
                self.doc.status = String::from(if self.doc.weeding_box {
                    "Weeding Box ON"
                } else {
                    "Weeding Box OFF"
                });
                self.doc.sem_log.log_human(ts, NID_WEEDING_BOX, "weeding_box", "Mat", if self.doc.weeding_box { "on" } else { "off" });
            }
            UiTarget::SnapGrid => {
                self.doc.snap_grid = !self.doc.snap_grid;
                self.doc.status = String::from(if self.doc.snap_grid {
                    "Grid Snap ON"
                } else {
                    "Grid Snap OFF"
                });
                self.doc.sem_log.log_human(ts, NID_SNAP_GRID, "snap", "Mat", if self.doc.snap_grid { "on" } else { "off" });
            }
            UiTarget::UnitsToggle => {
                self.doc.units = match self.doc.units {
                    UnitMode::Mm => UnitMode::Inch,
                    UnitMode::Inch => UnitMode::Mm,
                };
                self.doc.status = format!("Units: {}", self.doc.units.suffix());
                self.doc.sem_log.log_human(ts, NID_UNITS_TOGGLE, "units", "Mat", self.doc.units.suffix());
            }
            UiTarget::Rot15 => {
                self.doc.rotate_selected(15.0);
                self.doc.sem_log.log_human(ts, NID_ROT15, "rotate", "Item", "+15deg");
            }
            UiTarget::Tool(i) => {
                self.doc.tool = Tool::from_index(i);
                self.doc.focus = FocusField::None;
                self.doc.status = format!("Tool: {}", self.doc.tool.name());
                self.doc.sem_log.log_human(ts, NID_TOOL_BASE + (i as u32), "tool", self.doc.tool.name(), "select");
            }
            UiTarget::QuickAdd => {
                let t = self.doc.tool;
                let id = self.doc.add_quick_item(t);
                self.doc.sem_log.log_human(ts, NID_QUICK_ADD, "add", t.short_label(), &format!("id={}", id));
            }
            UiTarget::ScaleDown => {
                self.doc.scale_selected(0.85);
                self.doc.sem_log.log_human(ts, NID_SCALE_DOWN, "scale", "Item", "0.85x");
            }
            UiTarget::ScaleUp => {
                self.doc.scale_selected(1.15);
                self.doc.sem_log.log_human(ts, NID_SCALE_UP, "scale", "Item", "1.15x");
            }
            UiTarget::OpLayerSelect(i) => {
                let layer = OpLayer::from_index(i);
                self.doc.set_active_layer(layer);
                self.doc.sem_log.log_human(ts, NID_OP_LAYER_BASE + (i as u32), "layer", layer.name(), "select");
            }
            UiTarget::BridgeWDown => {
                self.doc.adjust_bridge_width(-1.0);
                self.doc.sem_log.log_human(ts, NID_BRIDGE_W_DOWN, "bridge.width", "Bridges", &format!("{:.0}mm", self.doc.bridge_width_mm));
            }
            UiTarget::BridgeWUp => {
                self.doc.adjust_bridge_width(1.0);
                self.doc.sem_log.log_human(ts, NID_BRIDGE_W_UP, "bridge.width", "Bridges", &format!("{:.0}mm", self.doc.bridge_width_mm));
            }
            UiTarget::Mat300 => {
                self.doc.set_mat_size(300.0);
                self.doc.sem_log.log_human(ts, NID_MAT_300, "mat", "Size", "300mm");
            }
            UiTarget::Mat200 => {
                self.doc.set_mat_size(200.0);
                self.doc.sem_log.log_human(ts, NID_MAT_200, "mat", "Size", "200mm");
            }
            UiTarget::ClearBridges => {
                let n = self.doc.clear_all_bridges();
                self.doc.sem_log.log_human(ts, NID_CLEAR_BRIDGES, "bridge.clear", "Bridges", &format!("removed {}", n));
            }
            UiTarget::TabStencil => {
                self.doc.inspector_tab = InspectorTab::Stencil;
                self.doc.sem_log.log_human(ts, NID_TAB_STENCIL, "tab", "Stencil", "select");
            }
            UiTarget::TabTrace => {
                self.doc.inspector_tab = InspectorTab::Trace;
                self.doc.refresh_home_files(&self.fs);
                self.doc.sem_log.log_human(ts, NID_TAB_TRACE, "tab", "Trace", "select");
            }
            UiTarget::TabExport => {
                self.doc.inspector_tab = InspectorTab::Export;
                self.doc.refresh_home_files(&self.fs);
                self.doc.sem_log.log_human(ts, NID_TAB_EXPORT, "tab", "Export", "select");
            }
            UiTarget::LayerVis(i) => {
                let layer = OpLayer::from_index(i);
                self.doc.toggle_layer_visible(layer);
                let v = if self.doc.layer_visible[i] { "on" } else { "off" };
                self.doc.sem_log.log_human(ts, NID_LAYER_VIS_BASE + (i as u32), "layer.vis", layer.name(), v);
            }
            UiTarget::ObjScrollUp => {
                self.doc.scroll_objects(-3);
                self.doc.sem_log.log_human(ts, NID_OBJ_SCROLL_UP, "scroll", "Objects List", &format!("offset={}", self.doc.obj_scroll));
            }
            UiTarget::ObjScrollDown => {
                self.doc.scroll_objects(3);
                self.doc.sem_log.log_human(ts, NID_OBJ_SCROLL_DOWN, "scroll", "Objects List", &format!("offset={}", self.doc.obj_scroll));
            }
            UiTarget::ObjectRow(row) => {
                if let Some(id) = semantic::item_id_for_row(&self.doc, row) {
                    self.doc.selected = Some(id);
                    if let Some(it) = self.doc.selected_item() {
                        let name = it.name.clone();
                        self.doc.status = format!("Selected {} [{}]", name, it.layer.short());
                        self.doc.sem_log.log_human(ts, NID_OBJECT_ROW_BASE + (row as u32), "select", &name, &format!("id={}", id));
                    }
                }
            }
            UiTarget::TextInput => {
                self.doc.focus = FocusField::TextInput;
                self.doc.status = String::from("Type Stencil Letter or Engrave Text, Enter to apply");
                self.doc.sem_log.log_human(ts, NID_TEXT_INPUT, "focus", "Text Input", "edit");
            }
            UiTarget::OutputPathInput => {
                self.doc.focus = FocusField::OutputPath;
                self.doc.status = String::from("Edit export base path — press Enter to save SVG");
                self.doc.sem_log.log_human(ts, NID_OUTPUT_PATH, "focus", "Output Path", "edit");
            }
            UiTarget::ImagePathInput => {
                self.doc.focus = FocusField::ImagePath;
                self.doc.status = String::from("Edit image path (.png/.bmp/.ppm) — Enter to trace");
                self.doc.sem_log.log_human(ts, NID_IMAGE_PATH, "focus", "Image Path", "edit");
            }
            UiTarget::TraceLoad => {
                let p = self.doc.image_path.clone();
                match self.doc.load_and_trace_image(&self.fs, &p) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "trace.load", &p, &format!("{} contours", n)),
                    Err(e) => {
                        self.doc.status = format!("Trace failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_TRACE_LOAD, "trace.load", &p, &e);
                    }
                }
            }
            UiTarget::TraceDemo => {
                let n = self.doc.run_demo_trace();
                self.doc.sem_log.log_human(ts, NID_TRACE_DEMO, "trace.demo", "Demo Trace", &format!("{} contours", n));
            }
            UiTarget::TraceThrDown => {
                self.doc.trace_threshold = self.doc.trace_threshold.saturating_sub(16).max(16);
                self.doc.status = format!("Trace threshold: {}", self.doc.trace_threshold);
                self.doc.sem_log.log_human(ts, NID_TRACE_THR_DOWN, "trace.thr", "Threshold", &format!("{}", self.doc.trace_threshold));
            }
            UiTarget::TraceThrUp => {
                self.doc.trace_threshold = self.doc.trace_threshold.saturating_add(16).min(240);
                self.doc.status = format!("Trace threshold: {}", self.doc.trace_threshold);
                self.doc.sem_log.log_human(ts, NID_TRACE_THR_UP, "trace.thr", "Threshold", &format!("{}", self.doc.trace_threshold));
            }
            UiTarget::TraceInvert => {
                self.doc.trace_invert = !self.doc.trace_invert;
                self.doc.status = String::from(if self.doc.trace_invert {
                    "Trace Mask: Inverted"
                } else {
                    "Trace Mask: Normal"
                });
                self.doc.sem_log.log_human(ts, NID_TRACE_INVERT, "trace.invert", "Mask", if self.doc.trace_invert { "on" } else { "off" });
            }
            UiTarget::ImageFileRow(row) => {
                if let Some(path) = self.doc.home_images.get(row).cloned() {
                    match self.doc.load_and_trace_image(&self.fs, &path) {
                        Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "trace.load", &path, &format!("{} contours", n)),
                        Err(e) => {
                            self.doc.status = format!("Trace failed: {e}");
                            self.doc.sem_log.log_error(ts, NID_IMAGE_FILE_ROW_BASE + (row as u32), "trace.load", &path, &e);
                        }
                    }
                }
            }
            UiTarget::ExportFileRow(row) => {
                if let Some(path) = self.doc.home_exports.get(row).cloned() {
                    self.doc.output_base_path = path.clone();
                    self.doc.status = format!("Base path set from {path}");
                    self.doc.sem_log.log_human(ts, NID_EXPORT_FILE_ROW_BASE + (row as u32), "select", "Export File", &path);
                }
            }
            UiTarget::Viewport => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;

        // Textbox editing mode
        if self.doc.focus != FocusField::None && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    match self.doc.focus {
                        FocusField::OutputPath => {
                            match self.doc.export_svg_to_fs(&mut self.fs) {
                                Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.svg", &p, "ok"),
                                Err(e) => {
                                    self.doc.status = format!("Save SVG failed: {e}");
                                    self.doc.sem_log.log_error(ts, NID_OUTPUT_PATH, "export.svg", &self.doc.base_path(), &e);
                                }
                            }
                        }
                        FocusField::ImagePath => {
                            let p = self.doc.image_path.clone();
                            match self.doc.load_and_trace_image(&self.fs, &p) {
                                Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "trace.load", &p, &format!("{} contours", n)),
                                Err(e) => {
                                    self.doc.status = format!("Trace failed: {e}");
                                    self.doc.sem_log.log_error(ts, NID_IMAGE_PATH, "trace.load", &p, &e);
                                }
                            }
                        }
                        FocusField::TextInput => {
                            let txt = String::from(self.doc.selected_text_or_draft());
                            self.doc.sem_log.log_human(ts, NID_TEXT_INPUT, "text.commit", "Stencil Text", &txt);
                        }
                        FocusField::None => {}
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::TextInput => {
                            let mut cur = String::from(self.doc.selected_text_or_draft());
                            cur.pop();
                            self.doc.set_text_or_letter(&cur);
                        }
                        FocusField::OutputPath => { self.doc.output_base_path.pop(); }
                        FocusField::ImagePath => { self.doc.image_path.pop(); }
                        FocusField::None => {}
                    }
                    return true;
                }
                _ => {
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..=0x7E).contains(&b) { Some(b as char) } else { None }
                        })
                    });
                    if let Some(ch) = ch {
                        match self.doc.focus {
                            FocusField::TextInput => {
                                let mut cur = String::from(self.doc.selected_text_or_draft());
                                if cur.len() < 48 {
                                    cur.push(ch);
                                    self.doc.set_text_or_letter(&cur);
                                }
                            }
                            FocusField::OutputPath => {
                                if self.doc.output_base_path.len() < 72 {
                                    self.doc.output_base_path.push(ch);
                                }
                            }
                            FocusField::ImagePath => {
                                if self.doc.image_path.len() < 72 {
                                    self.doc.image_path.push(ch);
                                }
                            }
                            FocusField::None => {}
                        }
                        return true;
                    }
                    return false;
                }
            }
        }

        // Ctrl shortcuts
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_UNDO, "key.undo", "Mat", &self.doc.status.clone());
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_REDO, "key.redo", "Mat", &self.doc.status.clone());
                        }
                        return ok;
                    }
                    b'd' => {
                        let ok = self.doc.duplicate_selected();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_DUP, "key.dup", "Item", &self.doc.status.clone());
                        }
                        return ok;
                    }
                    b's' => {
                        match self.doc.export_svg_to_fs(&mut self.fs) {
                            Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.svg", &p, "ctrl+s"),
                            Err(e) => {
                                self.doc.status = format!("Save SVG failed: {e}");
                                self.doc.sem_log.log_error(ts, NID_EXPORT_SVG, "export.svg", &self.doc.base_path(), &e);
                            }
                        }
                        return true;
                    }
                    b'e' => {
                        let base = self.doc.base_path();
                        match self.doc.export_all_to_fs(&mut self.fs) {
                            Ok(()) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.all", &base, "ctrl+e"),
                            Err(e) => {
                                self.doc.status = format!("Export All failed: {e}");
                                self.doc.sem_log.log_error(ts, NID_EXPORT_TAB_ALL, "export.all", &base, &e);
                            }
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // Canvas & Stencil shortcuts
        let step = if self.doc.snap_grid { self.doc.units.grid_step_mm() } else { 2.0 };
        match vk {
            VK_DELETE | VK_BACK => {
                let ok = self.doc.delete_selected();
                if ok {
                    self.doc.sem_log.log_human(ts, NID_DEL, "key.delete", "Item", &self.doc.status.clone());
                }
                return ok;
            }
            VK_ESCAPE => {
                self.doc.selected = None;
                self.doc.drag = None;
                self.doc.sem_log.log_human(ts, NID_CUTTING_MAT, "key.escape", "Mat", "deselect");
                return true;
            }
            VK_LEFT => {
                let ok = self.doc.nudge_selected(-step, 0.0);
                if ok { self.doc.sem_log.log_human(ts, NID_CUTTING_MAT, "key.nudge", "Item", "left"); }
                return ok;
            }
            VK_RIGHT => {
                let ok = self.doc.nudge_selected(step, 0.0);
                if ok { self.doc.sem_log.log_human(ts, NID_CUTTING_MAT, "key.nudge", "Item", "right"); }
                return ok;
            }
            VK_UP => {
                let ok = self.doc.nudge_selected(0.0, -step);
                if ok { self.doc.sem_log.log_human(ts, NID_CUTTING_MAT, "key.nudge", "Item", "up"); }
                return ok;
            }
            VK_DOWN => {
                let ok = self.doc.nudge_selected(0.0, step);
                if ok { self.doc.sem_log.log_human(ts, NID_CUTTING_MAT, "key.nudge", "Item", "down"); }
                return ok;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'v' => { self.doc.tool = Tool::Select; self.doc.status = String::from("Tool: Select / Move"); self.doc.sem_log.log_human(ts, NID_TOOL_BASE, "key.tool", "Select", "v"); return true; }
                b'b' => { self.doc.tool = Tool::Bridge; self.doc.status = String::from("Tool: Add Bridge (drag across island gap)"); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 1, "key.tool", "Bridge", "b"); return true; }
                b'r' => { self.doc.tool = Tool::Rect; self.doc.status = String::from("Tool: Add Rect"); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 2, "key.tool", "Rect", "r"); return true; }
                b'c' => { self.doc.tool = Tool::Circle; self.doc.status = String::from("Tool: Add Circle"); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 3, "key.tool", "Circle", "c"); return true; }
                b's' => { self.doc.tool = Tool::Star; self.doc.status = String::from("Tool: Add Star"); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 4, "key.tool", "Star", "s"); return true; }
                b'h' => { self.doc.tool = Tool::Hex; self.doc.status = String::from("Tool: Add Hex"); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 5, "key.tool", "Hex", "h"); return true; }
                b'o' => { self.doc.tool = Tool::Ring; self.doc.status = String::from("Tool: Add Ring"); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 6, "key.tool", "Ring", "o"); return true; }
                b't' => { self.doc.tool = Tool::StencilLetter; self.doc.status = String::from("Tool: Add Stencil-Letter"); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 7, "key.tool", "Letter", "t"); return true; }
                b'l' => { self.doc.tool = Tool::ScoreLine; self.doc.status = String::from("Tool: Add Fold Line"); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 8, "key.tool", "Line", "l"); return true; }
                b'e' => { self.doc.tool = Tool::EngraveText; self.doc.status = String::from("Tool: Add Engrave Text"); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 9, "key.tool", "Text", "e"); return true; }
                b'm' => { self.doc.mirror_horizontal(); self.doc.sem_log.log_human(ts, NID_MIRROR_VINYL, "key.mirror", "HTV", if self.doc.mirrored_htv { "on" } else { "off" }); return true; }
                b'i' => { let n = self.doc.run_island_check(); self.doc.sem_log.log_human(ts, NID_RUN_ISLAND_CHECK, "key.islands", "Checker", &format!("{} floating", n)); return true; }
                b'a' => { let n = self.doc.auto_bridge_all(); self.doc.sem_log.log_human(ts, NID_AUTO_BRIDGE_ALL, "key.auto_bridge", "Bridges", &format!("+{} bars", n)); return true; }
                b'g' => {
                    self.doc.snap_grid = !self.doc.snap_grid;
                    self.doc.status = String::from(if self.doc.snap_grid { "Grid Snap ON" } else { "Grid Snap OFF" });
                    self.doc.sem_log.log_human(ts, NID_SNAP_GRID, "key.snap", "Mat", if self.doc.snap_grid { "on" } else { "off" });
                    return true;
                }
                b'u' => {
                    self.doc.units = match self.doc.units { UnitMode::Mm => UnitMode::Inch, UnitMode::Inch => UnitMode::Mm };
                    self.doc.status = format!("Units: {}", self.doc.units.suffix());
                    self.doc.sem_log.log_human(ts, NID_UNITS_TOGGLE, "key.units", "Mat", self.doc.units.suffix());
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let hit = layout::hit_ui(
            x,
            y,
            self.doc.inspector_tab,
            semantic::visible_object_count(&self.doc),
            self.doc.home_images.len().min(MAX_VISIBLE_FILES),
            self.doc.home_exports.len().min(MAX_VISIBLE_FILES),
        );
        match hit {
            Some(UiTarget::TextInput | UiTarget::OutputPathInput | UiTarget::ImagePathInput) => CURSOR_IBEAM,
            Some(UiTarget::Viewport) => match self.doc.tool {
                Tool::Select => if self.doc.drag.is_some() { CURSOR_SIZEALL } else { CURSOR_ARROW },
                _ => CURSOR_CROSS,
            },
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Drawing
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "StencilStudio Pro - Stencil & Plotter Prep *"
        } else {
            "StencilStudio Pro - Stencil & Plotter Prep"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_tool_rail(&mut surf, p);
        self.draw_cutting_mat(&mut surf);
        self.draw_inspector(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        self.publish_semantic(client, win);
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
        let border = if active || (hovered && enabled) { c(p.accent) } else { c(p.line) };
        let ink = if !enabled {
            c(p.muted)
        } else if active {
            c(p.on_selection)
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let tw = fonts::text_width(Weight::Regular, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, label, ink, rect);
    }

    fn draw_accent_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        bg: Color,
        border: Color,
        ink: Color,
    ) {
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let tw = fonts::text_width(Weight::Bold, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, ty, label, ink, rect);
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );
        let has_sel = self.doc.selected.is_some();
        let has_islands = !self.doc.report.floating_islands.is_empty();

        self.draw_pill(surf, layout::tb_new_rect(), "New", false, true, self.hover == Some(UiTarget::NewMat), p);
        self.draw_pill(surf, layout::tb_demo_rect(), "Demo", false, true, self.hover == Some(UiTarget::LoadDemo), p);
        self.draw_pill(surf, layout::tb_open_img_rect(), "Img", self.doc.inspector_tab == InspectorTab::Trace, true, self.hover == Some(UiTarget::OpenImage), p);
        self.draw_pill(surf, layout::tb_svg_rect(), "SVG", false, true, self.hover == Some(UiTarget::ExportSvg), p);
        self.draw_pill(surf, layout::tb_dxf_rect(), "DXF", false, true, self.hover == Some(UiTarget::ExportDxf), p);
        self.draw_pill(surf, layout::tb_gcode_rect(), "GCode", false, true, self.hover == Some(UiTarget::ExportGcode), p);
        self.draw_pill(surf, layout::tb_pdf_rect(), "PDF", false, true, self.hover == Some(UiTarget::ExportPdf), p);

        surf.fill_rect(Rect::from_xywh(319, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::tb_undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::tb_redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);
        self.draw_pill(surf, layout::tb_dup_rect(), "Dup", false, has_sel, self.hover == Some(UiTarget::Dup), p);
        self.draw_pill(surf, layout::tb_del_rect(), "Del", false, has_sel, self.hover == Some(UiTarget::Del), p);

        surf.fill_rect(Rect::from_xywh(490, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::tb_check_rect(), "Check", false, true, self.hover == Some(UiTarget::RunIslandCheck), p);
        if has_islands {
            self.draw_accent_pill(
                surf,
                layout::tb_auto_bridge_rect(),
                "AutoBr",
                Color::rgb(234, 88, 12),
                Color::rgb(251, 146, 60),
                Color::rgb(255, 255, 255),
            );
        } else {
            self.draw_accent_pill(
                surf,
                layout::tb_auto_bridge_rect(),
                "AutoBr",
                Color::rgb(16, 185, 129),
                Color::rgb(52, 211, 153),
                Color::rgb(15, 23, 42),
            );
        }

        surf.fill_rect(Rect::from_xywh(609, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::tb_mirror_rect(), "MirH", self.doc.mirrored_htv, true, self.hover == Some(UiTarget::MirrorVinyl), p);
        self.draw_pill(surf, layout::tb_reg_rect(), "Reg", self.doc.registration_marks, true, self.hover == Some(UiTarget::RegMarks), p);
        self.draw_pill(surf, layout::tb_weed_rect(), "Weed", self.doc.weeding_box, true, self.hover == Some(UiTarget::WeedingBox), p);
        self.draw_pill(surf, layout::tb_snap_rect(), "Snap", self.doc.snap_grid, true, self.hover == Some(UiTarget::SnapGrid), p);
        self.draw_pill(
            surf,
            layout::tb_units_rect(),
            if self.doc.units == UnitMode::Mm { "mm" } else { "in" },
            self.doc.units == UnitMode::Inch,
            true,
            self.hover == Some(UiTarget::UnitsToggle),
            p,
        );
        self.draw_pill(surf, layout::tb_rot15_rect(), "R+15", false, has_sel, self.hover == Some(UiTarget::Rot15), p);
    }

    fn draw_tool_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOL_RAIL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOL_RAIL_RECT.right - 1, TOOL_RAIL_RECT.top, TOOL_RAIL_RECT.right, TOOL_RAIL_RECT.bottom),
            c(p.line),
        );

        for (i, tool) in Tool::ALL.iter().copied().enumerate() {
            let r = layout::tool_rect(i);
            self.draw_pill(surf, r, tool.short_label(), self.doc.tool == tool, true, self.hover == Some(UiTarget::Tool(i)), p);
        }

        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 8, 239, "Quick Add", c(p.muted), TOOL_RAIL_RECT);
        self.draw_pill(surf, layout::quick_add_rect(), "+ Add", false, true, self.hover == Some(UiTarget::QuickAdd), p);
        let has_sel = self.doc.selected.is_some();
        self.draw_pill(surf, layout::scale_down_rect(), "S-", false, has_sel, self.hover == Some(UiTarget::ScaleDown), p);
        self.draw_pill(surf, layout::scale_up_rect(), "S+", false, has_sel, self.hover == Some(UiTarget::ScaleUp), p);

        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 8, 313, "Op Layer", c(p.muted), TOOL_RAIL_RECT);
        for (i, layer) in OpLayer::ALL.iter().copied().enumerate() {
            let r = layout::op_layer_rect(i);
            let active = self.doc.active_layer == layer;
            let hovered = self.hover == Some(UiTarget::OpLayerSelect(i));
            self.draw_pill(surf, r, layer.name(), active, true, hovered, p);
            // Color dot indicator on left of layer button
            let dot = Rect::from_xywh(r.left + 5, r.top + 7, 8, 10);
            surf.fill_rounded_rect(dot, 2, op_color(layer));
        }

        let bwl = format!("BrW:{:.0}mm", self.doc.bridge_width_mm);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 8, 447, &bwl, c(p.muted), TOOL_RAIL_RECT);
        self.draw_pill(surf, layout::bridge_w_down_rect(), "-", false, self.doc.bridge_width_mm > 2.0, self.hover == Some(UiTarget::BridgeWDown), p);
        self.draw_pill(surf, layout::bridge_w_up_rect(), "+", false, self.doc.bridge_width_mm < 16.0, self.hover == Some(UiTarget::BridgeWUp), p);

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 8, 493, "Mat mm", c(p.muted), TOOL_RAIL_RECT);
        self.draw_pill(surf, layout::mat_300_rect(), "300", libm::fabsf(self.doc.mat_w_mm - 300.0) < 1.0, true, self.hover == Some(UiTarget::Mat300), p);
        self.draw_pill(surf, layout::mat_200_rect(), "200", libm::fabsf(self.doc.mat_w_mm - 200.0) < 1.0, true, self.hover == Some(UiTarget::Mat200), p);
        self.draw_pill(surf, layout::clear_bridges_rect(), "Clr Brdg", false, true, self.hover == Some(UiTarget::ClearBridges), p);
    }

    fn ensure_mat_cache(&mut self, mat_rect: Rect, view: MatView, fmt: PixelFormat) {
        let vw = VIEWPORT_RECT.width().max(1) as u32;
        let vh = VIEWPORT_RECT.height().max(1) as u32;
        let need = (vw as usize) * (vh as usize) * 4;
        let key = MatCacheKey {
            mat_rev: self.doc.mat_rev,
            mat_w_bits: self.doc.mat_w_mm.to_bits(),
            mat_h_bits: self.doc.mat_h_mm.to_bits(),
            units: self.doc.units,
            mirrored_htv: self.doc.mirrored_htv,
            registration_marks: self.doc.registration_marks,
            weeding_box: self.doc.weeding_box,
            snap_grid: self.doc.snap_grid,
            layer_visible: self.doc.layer_visible,
            fmt,
        };
        if self.mat_cache_key == Some(key) && self.mat_cache.len() == need {
            return;
        }
        if self.mat_cache.len() != need {
            self.mat_cache.resize(need, 0);
        }

        let off_x = VIEWPORT_RECT.left;
        let off_y = VIEWPORT_RECT.top;
        let local_vp = Rect::from_xywh(0, 0, vw as i32, vh as i32);
        let local_mat = Rect::new(
            mat_rect.left - off_x,
            mat_rect.top - off_y,
            mat_rect.right - off_x,
            mat_rect.bottom - off_y,
        );
        let local_view = MatView {
            ox: view.ox - (off_x as f32),
            oy: view.oy - (off_y as f32),
            px_per_mm: view.px_per_mm,
        };

        if let Some(mut cache_surf) =
            SurfaceMut::new(vw, vh, (vw as usize) * 4, fmt, &mut self.mat_cache)
        {
            // Dark workbench surround + cutting-mat drop shadow
            cache_surf.fill_rect(local_vp, Color::rgb(13, 20, 31));
            cache_surf.draw_drop_shadow(local_mat, 2, 8, local_vp);

            // Self-healing teal-slate cutting mat surface
            cache_surf.fill_rect(local_mat, Color::rgb(16, 40, 52));
            cache_surf.draw_rect_outline(local_mat, Color::rgb(45, 118, 128), 1);

            // Pure-integer Q16 cutting mat grid (minor + major lines, zero per-line float div/roundf)
            let (minor_mm, major_every, step_label) = match self.doc.units {
                UnitMode::Mm => (10.0f32, 5usize, 50.0f32),
                UnitMode::Inch => (MM_PER_INCH * 0.5, 2usize, MM_PER_INCH * 2.0),
            };
            let minor_col = Color::rgb(24, 58, 72);
            let major_col = Color::rgb(35, 84, 98);
            let ruler_ink = Color::rgb(148, 184, 198);

            let step_px_q16 = round_f32_i32(minor_mm * local_view.px_per_mm * 65536.0) as i64;
            let nx_steps = floor_f32_i32((self.doc.mat_w_mm - 0.5) / minor_mm).max(0) as usize;
            for idx in 1..=nx_steps {
                let sx = local_mat.left + (((idx as i64 * step_px_q16 + 32768) >> 16) as i32);
                if sx > local_mat.left && sx < local_mat.right {
                    let is_major = idx % major_every == 0;
                    cache_surf.fill_rect(
                        Rect::new(sx, local_mat.top + 1, sx + 1, local_mat.bottom - 1),
                        if is_major { major_col } else { minor_col },
                    );
                }
            }
            let ny_steps = floor_f32_i32((self.doc.mat_h_mm - 0.5) / minor_mm).max(0) as usize;
            for idx in 1..=ny_steps {
                let sy = local_mat.top + (((idx as i64 * step_px_q16 + 32768) >> 16) as i32);
                if sy > local_mat.top && sy < local_mat.bottom {
                    let is_major = idx % major_every == 0;
                    cache_surf.fill_rect(
                        Rect::new(local_mat.left + 1, sy, local_mat.right - 1, sy + 1),
                        if is_major { major_col } else { minor_col },
                    );
                }
            }

            // Top & Left Ruler Ticks
            let mut rx = 0.0f32;
            while rx <= self.doc.mat_w_mm + 0.5 {
                let sx = round_f32_i32(local_view.ox + rx * local_view.px_per_mm);
                let lbl = match self.doc.units {
                    UnitMode::Mm => format!("{}", round_f32_i32(rx)),
                    UnitMode::Inch => format!("{}\"", round_f32_i32(rx / MM_PER_INCH)),
                };
                fonts::draw_text(
                    &mut cache_surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    sx - 6,
                    local_mat.top - 16,
                    &lbl,
                    ruler_ink,
                    local_vp,
                );
                rx += step_label;
            }
            let mut ry = 0.0f32;
            while ry <= self.doc.mat_h_mm + 0.5 {
                let sy = round_f32_i32(local_view.oy + ry * local_view.px_per_mm);
                let lbl = match self.doc.units {
                    UnitMode::Mm => format!("{}", round_f32_i32(ry)),
                    UnitMode::Inch => format!("{}\"", round_f32_i32(ry / MM_PER_INCH)),
                };
                fonts::draw_text(
                    &mut cache_surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    local_mat.left - 26,
                    sy - 6,
                    &lbl,
                    ruler_ink,
                    local_vp,
                );
                ry += step_label;
            }

            // HTV Mirror badge if active — top-center of cutting mat, clear of all corner registration marks
            if self.doc.mirrored_htv {
                let bw = 92;
                let badge = Rect::from_xywh(
                    local_mat.left + (local_mat.width() - bw) / 2,
                    local_mat.top + 4,
                    bw,
                    18,
                );
                cache_surf.fill_rounded_rect(badge, 3, Color::rgb(124, 58, 237));
                let lbl = "HTV MIRROR";
                let tw = fonts::text_width(Weight::Bold, 12, lbl);
                fonts::draw_text(
                    &mut cache_surf,
                    &self.font,
                    Weight::Bold,
                    12,
                    badge.left + ((badge.width() - tw) / 2).max(2),
                    badge.top + 1,
                    lbl,
                    Color::rgb(255, 255, 255),
                    badge,
                );
            }

            // 1. Corner Registration Marks
            for (a, b) in self.doc.registration_mark_segments() {
                draw_aa_segment(
                    &mut cache_surf,
                    local_mat,
                    local_view.to_screen(a),
                    local_view.to_screen(b),
                    1.6,
                    Color::rgb(226, 232, 240),
                    215,
                );
            }

            // 2. Weeding Box Border (dashed rose-red around artwork)
            if let Some(wb) = self.doc.cached_weeding_box() {
                let wpts = [
                    Pt::new(wb.min_x, wb.min_y),
                    Pt::new(wb.max_x, wb.min_y),
                    Pt::new(wb.max_x, wb.max_y),
                    Pt::new(wb.min_x, wb.max_y),
                ];
                draw_polyline(
                    &mut cache_surf,
                    local_mat,
                    local_view,
                    &wpts,
                    true,
                    1.4,
                    Color::rgb(248, 113, 113),
                    180,
                    true,
                );
            }

            // 3. Draw Engrave (amber), Score (blue dashed), Cut (red, live bridge-notched!)
            // Uses precomputed toolpaths from `recompute_analysis()` (zero geometry regeneration!)
            for (layer, width, dashed) in [
                (OpLayer::Engrave, 1.6, false),
                (OpLayer::Score, 1.6, true),
                (OpLayer::Cut, 2.0, false),
            ] {
                let col = op_color(layer);
                for (pts, closed) in self.doc.cached_layer_toolpaths(layer) {
                    draw_polyline(
                        &mut cache_surf,
                        local_mat,
                        local_view,
                        pts,
                        *closed,
                        width,
                        col,
                        245,
                        dashed,
                    );
                }
            }

            // 4. Draw Bridge bars (emerald translucent fill + crisp emerald border!)
            let br_col = op_color(OpLayer::Bridge);
            for br in self.doc.active_bridges() {
                let corners = br.corners();
                fill_polygon_alpha(&mut cache_surf, local_mat, local_view, &corners, br_col, 115);
                draw_polyline(
                    &mut cache_surf,
                    local_mat,
                    local_view,
                    &corners,
                    true,
                    1.8,
                    Color::rgb(52, 211, 153),
                    245,
                    false,
                );
            }

            // 5. WARNING ORANGE Floating Island Highlight + Halo!
            let warn_col = Color::rgb(249, 115, 22);
            let warn_glow = Color::rgb(251, 146, 60);
            for isl in &self.doc.report.floating_islands {
                fill_polygon_alpha(
                    &mut cache_surf,
                    local_mat,
                    local_view,
                    &isl.island_pts,
                    warn_col,
                    55,
                );
                draw_polyline(
                    &mut cache_surf,
                    local_mat,
                    local_view,
                    &isl.island_pts,
                    true,
                    3.4,
                    warn_glow,
                    245,
                    false,
                );
                let sc = local_view.to_screen(isl.center);
                let tag = Rect::from_xywh(
                    round_f32_i32(sc.x) - 34,
                    round_f32_i32(sc.y) - 9,
                    68,
                    18,
                );
                cache_surf.fill_rounded_rect(tag, 3, Color::rgb(194, 65, 12));
                cache_surf.draw_rounded_outline(tag, 3, warn_glow);
                fonts::draw_text(
                    &mut cache_surf,
                    &self.font,
                    Weight::Bold,
                    12,
                    tag.left + 8,
                    tag.top + 1,
                    "ISLAND!",
                    Color::rgb(255, 255, 255),
                    tag,
                );
            }
        }
        self.mat_cache_key = Some(key);
    }

    fn draw_cutting_mat(&mut self, surf: &mut SurfaceMut<'_>) {
        let (mat_rect, view) = layout::mat_viewport(self.doc.mat_w_mm, self.doc.mat_h_mm);
        self.ensure_mat_cache(mat_rect, view, surf.format);

        // Fast row-by-row blit of cached cutting-mat viewport bitmap
        let clip = VIEWPORT_RECT.intersect(surf.bounds());
        if !clip.is_empty() {
            let dst_stride = surf.stride;
            let src_stride = (VIEWPORT_RECT.width() as usize) * 4;
            let x_off = (clip.left - VIEWPORT_RECT.left) as usize;
            let copy_bytes = (clip.width() as usize) * 4;
            for y in clip.top..clip.bottom {
                let sy = (y - VIEWPORT_RECT.top) as usize;
                let src_start = sy * src_stride + x_off * 4;
                let dst_start = (y as usize) * dst_stride + (clip.left as usize) * 4;
                surf.data[dst_start..dst_start + copy_bytes]
                    .copy_from_slice(&self.mat_cache[src_start..src_start + copy_bytes]);
            }
        }

        // Lightweight Overlay 1: Live Drag Creation Preview
        if let Some(prev) = self.doc.preview_drag_item() {
            let col = op_color(prev.layer);
            for (pts, closed) in prev.polylines() {
                draw_polyline(surf, mat_rect, view, &pts, closed, 2.0, col, 200, true);
            }
        }

        // Lightweight Overlay 2: Cyan Selection Bounding Box
        if let Some(it) = self.doc.selected_item() {
            let bb = it.bbox();
            let p0 = view.to_screen(Pt::new(bb.min_x, bb.min_y));
            let p1 = view.to_screen(Pt::new(bb.max_x, bb.max_y));
            let sr = Rect::new(
                (floor_f32_i32(p0.x) - 3).max(VIEWPORT_RECT.left),
                (floor_f32_i32(p0.y) - 3).max(VIEWPORT_RECT.top),
                (ceil_f32_i32(p1.x) + 3).min(VIEWPORT_RECT.right),
                (ceil_f32_i32(p1.y) + 3).min(VIEWPORT_RECT.bottom),
            );
            let cyan = Color::rgb(56, 189, 248);
            surf.draw_rect_outline(sr, cyan, 1);
            for (kx, ky) in [(sr.left, sr.top), (sr.right, sr.top), (sr.left, sr.bottom), (sr.right, sr.bottom)] {
                let knob = Rect::from_xywh(kx - 3, ky - 3, 6, 6);
                surf.fill_rect(knob, Color::rgb(255, 255, 255));
                surf.draw_rect_outline(knob, cyan, 1);
            }
        }
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(INSPECTOR_RECT.left, INSPECTOR_RECT.top, INSPECTOR_RECT.left + 1, INSPECTOR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(surf, layout::tab_stencil_rect(), "Stencil", self.doc.inspector_tab == InspectorTab::Stencil, true, self.hover == Some(UiTarget::TabStencil), p);
        self.draw_pill(surf, layout::tab_trace_rect(), "Trace", self.doc.inspector_tab == InspectorTab::Trace, true, self.hover == Some(UiTarget::TabTrace), p);
        self.draw_pill(surf, layout::tab_export_rect(), "Export", self.doc.inspector_tab == InspectorTab::Export, true, self.hover == Some(UiTarget::TabExport), p);

        match self.doc.inspector_tab {
            InspectorTab::Stencil => self.draw_tab_stencil(surf, p),
            InspectorTab::Trace => self.draw_tab_trace(surf, p),
            InspectorTab::Export => self.draw_tab_export(surf, p),
        }
    }

    fn draw_tab_stencil(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let ic = layout::island_card_rect();
        let n_isl = self.doc.report.floating_islands.len();
        if n_isl > 0 {
            surf.fill_rounded_rect(ic, 5, Color::rgb(67, 20, 7));
            surf.draw_rounded_outline(ic, 5, Color::rgb(249, 115, 22));
            let h1 = format!("! {} FLOATING ISLAND(S)", n_isl);
            let h2 = format!("Nested: {} | Bridged: {}", self.doc.report.nested_loops, self.doc.report.bridged_islands);
            let h3 = "Click Auto-Bridge to fix all";
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, ic.left + 8, ic.top + 3, &h1, Color::rgb(253, 186, 116), ic);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, ic.left + 8, ic.top + 19, &h2, Color::rgb(254, 215, 170), ic);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, ic.left + 8, ic.top + 35, h3, Color::rgb(251, 146, 60), ic);
        } else {
            surf.fill_rounded_rect(ic, 5, Color::rgb(6, 46, 36));
            surf.draw_rounded_outline(ic, 5, Color::rgb(16, 185, 129));
            let h1 = "OK: 0 FLOATING ISLANDS";
            let h2 = format!("Cut Loops: {} | Bridged: {}", self.doc.report.total_cut_loops, self.doc.report.bridged_islands);
            let h3 = "Stencil ready for laser/blade";
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, ic.left + 8, ic.top + 3, h1, Color::rgb(110, 231, 183), ic);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, ic.left + 8, ic.top + 19, &h2, Color::rgb(167, 243, 208), ic);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, ic.left + 8, ic.top + 35, h3, Color::rgb(52, 211, 153), ic);
        }

        self.draw_pill(surf, layout::insp_check_rect(), "Island Check", false, true, self.hover == Some(UiTarget::InspCheckIslands), p);
        self.draw_pill(surf, layout::insp_auto_bridge_rect(), "Auto-Bridge", n_isl > 0, true, self.hover == Some(UiTarget::InspAutoBridge), p);

        for (i, layer) in OpLayer::ALL.iter().copied().enumerate() {
            let lbl = format!("{}:{}", layer.short(), if self.doc.layer_visible[i] { "V" } else { "-" });
            self.draw_pill(surf, layout::layer_vis_rect(i), &lbl, self.doc.layer_visible[i], true, self.hover == Some(UiTarget::LayerVis(i)), p);
        }

        let start = semantic::obj_scroll_start(&self.doc);
        let vis = semantic::visible_object_count(&self.doc);
        let total = self.doc.items.len();
        let obj_hdr = if total > crate::layout::MAX_VISIBLE_OBJECTS {
            format!("Objects ({}) {}-{}", total, start + 1, start + vis)
        } else {
            format!("Objects ({})", total)
        };
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 658, 222, &obj_hdr, c(p.muted), INSPECTOR_RECT);
        self.draw_pill(
            surf,
            layout::obj_scroll_up_rect(),
            "^",
            false,
            start > 0,
            self.hover == Some(UiTarget::ObjScrollUp),
            p,
        );
        self.draw_pill(
            surf,
            layout::obj_scroll_down_rect(),
            "v",
            false,
            start + vis < total,
            self.hover == Some(UiTarget::ObjScrollDown),
            p,
        );
        for row in 0..vis {
            let rev = total - 1 - (start + row);
            let it = &self.doc.items[rev];
            let is_isl = self.doc.report.floating_islands.iter().any(|f| f.shape_id == it.id);
            let lbl = if is_isl {
                format!("[!] {} ({})", it.name, it.layer.short())
            } else {
                format!("[{}] {}", it.layer.short(), it.name)
            };
            self.draw_pill(
                surf,
                layout::object_row_rect(row),
                &lbl,
                self.doc.selected == Some(it.id),
                true,
                self.hover == Some(UiTarget::ObjectRow(row)),
                p,
            );
        }

        let sr = layout::selection_info_rect();
        surf.fill_rounded_rect(sr, 4, c(p.surface));
        surf.draw_rounded_outline(sr, 4, c(p.line));
        if let Some(it) = self.doc.selected_item() {
            let bb = it.bbox();
            let l1 = format!("{} [{}] Rot:{:.0}d", it.name, it.layer.name(), it.rotation_deg);
            let l2 = format!("W:{}  H:{}", self.doc.units.format_len(bb.width()), self.doc.units.format_len(bb.height()));
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, sr.left + 6, sr.top + 2, &l1, c(p.text), sr);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, sr.left + 6, sr.top + 17, &l2, c(p.muted), sr);
        } else {
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, sr.left + 6, sr.top + 9, "Click any shape on the mat", c(p.muted), sr);
        }

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 658, 425, "Letter / Engrave Text:", c(p.muted), INSPECTOR_RECT);
        self.draw_textbox(surf, layout::text_input_rect(), self.doc.selected_text_or_draft(), "O or FLORA", self.doc.focus == FocusField::TextInput, p);

        let tr = layout::telemetry_card_rect();
        surf.fill_rounded_rect(tr, 4, c(p.surface));
        surf.draw_rounded_outline(tr, 4, c(p.line));
        let t1 = format!(
            "Cut:{}  Scr:{}",
            self.doc.units.format_len(self.doc.report.cut_length_mm),
            self.doc.units.format_len(self.doc.report.score_length_mm)
        );
        let t2 = format!(
            "Eng:{}  Est: {}",
            self.doc.units.format_len(self.doc.report.engrave_length_mm),
            self.doc.report.format_time()
        );
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tr.left + 6, tr.top + 4, &t1, c(p.text), tr);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tr.left + 6, tr.top + 21, &t2, Color::rgb(52, 211, 153), tr);

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 658, 519, "Output Base Path:", c(p.muted), INSPECTOR_RECT);
        self.draw_textbox(surf, layout::output_path_quick_rect(), &self.doc.output_base_path, "/home/stencil", self.doc.focus == FocusField::OutputPath, p);
    }

    fn draw_tab_trace(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 658, 107, "Image (.png/.bmp/.ppm):", c(p.text), INSPECTOR_RECT);
        self.draw_textbox(surf, layout::image_path_input_rect(), &self.doc.image_path, "/home/logo.png", self.doc.focus == FocusField::ImagePath, p);
        self.draw_pill(surf, layout::trace_load_rect(), "Load & Trace", false, true, self.hover == Some(UiTarget::TraceLoad), p);
        self.draw_pill(surf, layout::trace_demo_rect(), "Demo Trace", false, true, self.hover == Some(UiTarget::TraceDemo), p);

        self.draw_pill(surf, layout::trace_thr_down_rect(), "Thr-", false, self.doc.trace_threshold > 16, self.hover == Some(UiTarget::TraceThrDown), p);
        let tlbl = format!("Threshold: {}", self.doc.trace_threshold);
        let tw = fonts::text_width(Weight::Bold, 12, &tlbl);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 776 - tw / 2, 192, &tlbl, c(p.text), INSPECTOR_RECT);
        self.draw_pill(surf, layout::trace_thr_up_rect(), "Thr+", false, self.doc.trace_threshold < 240, self.hover == Some(UiTarget::TraceThrUp), p);

        self.draw_pill(surf, layout::trace_invert_rect(), "Invert Mask", self.doc.trace_invert, true, self.hover == Some(UiTarget::TraceInvert), p);
        self.draw_pill(surf, layout::trace_refresh_rect(), "Refresh", false, true, self.hover == Some(UiTarget::TraceRefresh), p);

        let ts = layout::trace_summary_rect();
        surf.fill_rounded_rect(ts, 4, c(p.surface));
        surf.draw_rounded_outline(ts, 4, c(p.line));
        let (l1, l2) = wrap_two_lines(&self.doc.last_trace_summary, ts.width() - 12);
        if l2.is_empty() {
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, ts.left + 6, ts.top + 10, &l1, c(p.text), ts);
        } else {
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, ts.left + 6, ts.top + 2, &l1, c(p.text), ts);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, ts.left + 6, ts.top + 18, &l2, c(p.text), ts);
        }

        let hdr = format!("/home Images ({})", self.doc.home_images.len());
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 658, 288, &hdr, c(p.muted), INSPECTOR_RECT);
        let vis = self.doc.home_images.len().min(MAX_VISIBLE_FILES);
        for row in 0..vis {
            let path = &self.doc.home_images[row];
            let name = path.rsplit('/').next().unwrap_or(path.as_str());
            self.draw_pill(surf, layout::image_file_row_rect(row), name, self.doc.image_path == *path, true, self.hover == Some(UiTarget::ImageFileRow(row)), p);
        }
    }

    fn draw_tab_export(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 658, 107, "Export Base Path (/home):", c(p.text), INSPECTOR_RECT);
        self.draw_textbox(surf, layout::export_path_input_rect(), &self.doc.output_base_path, "/home/stencil", self.doc.focus == FocusField::OutputPath, p);

        self.draw_pill(surf, layout::export_tab_svg_rect(), "Export SVG", false, true, self.hover == Some(UiTarget::ExportTabSvg), p);
        self.draw_pill(surf, layout::export_tab_dxf_rect(), "Export DXF", false, true, self.hover == Some(UiTarget::ExportTabDxf), p);
        self.draw_pill(surf, layout::export_tab_gcode_rect(), "Export G-Code", false, true, self.hover == Some(UiTarget::ExportTabGcode), p);
        self.draw_pill(surf, layout::export_tab_pdf_rect(), "Export 1:1 PDF", false, true, self.hover == Some(UiTarget::ExportTabPdf), p);
        self.draw_pill(surf, layout::export_tab_all_rect(), "Export All 4 Formats", true, true, self.hover == Some(UiTarget::ExportTabAll), p);
        self.draw_pill(surf, layout::export_tab_refresh_rect(), "Refresh", false, true, self.hover == Some(UiTarget::ExportTabRefresh), p);

        let sp = layout::export_spec_rect();
        surf.fill_rounded_rect(sp, 4, c(p.surface));
        surf.draw_rounded_outline(sp, 4, c(p.line));
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, sp.left + 6, sp.top + 4, "Cut:900 S1000 | Scr:1500 S550", c(p.text), sp);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, sp.left + 6, sp.top + 21, "Eng:2400 S350 | G21 G90 mm", c(p.muted), sp);

        let hdr = format!("/home Exports ({})", self.doc.home_exports.len());
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 658, 298, &hdr, c(p.muted), INSPECTOR_RECT);
        let vis = self.doc.home_exports.len().min(MAX_VISIBLE_FILES);
        for row in 0..vis {
            let path = &self.doc.home_exports[row];
            let name = path.rsplit('/').next().unwrap_or(path.as_str());
            self.draw_pill(surf, layout::export_file_row_rect(row), name, false, true, self.hover == Some(UiTarget::ExportFileRow(row)), p);
        }
    }

    fn draw_textbox(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        value: &str,
        placeholder: &str,
        focused: bool,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 4, theme::INPUT_BG);
        surf.draw_rounded_outline(rect, 4, if focused { theme::ACCENT } else { c(p.line) });
        let (text, ink) = if value.is_empty() { (placeholder, c(p.muted)) } else { (value, c(p.text)) };
        let disp = if focused { format!("{text}|") } else { String::from(text) };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            rect.left + 6,
            rect.top + (rect.height() - FONT_H) / 2,
            &disp,
            ink,
            rect,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let line = format!(
            "Islands:{} | Cut:{} | Est:{} | ({:.0},{:.0}mm) | {}",
            self.doc.report.floating_islands.len(),
            self.doc.units.format_len(self.doc.report.cut_length_mm),
            self.doc.report.format_time(),
            self.doc.cursor_mm.x,
            self.doc.cursor_mm.y,
            self.doc.status
        );
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 8, STATUS_RECT.top + 5, &line, c(p.text), STATUS_RECT);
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
        "StencilStudio Pro",
    ) else {
        return 2;
    };

    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        for ev in client.drain_events() {
            let (prev_active, prev_focused) = (win.active, win.focused);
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
                UiEvent::ThemeChanged(_) => {
                    redraw = true;
                }
                UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                        app.doc.drag = None;
                    }
                    if (win.active, win.focused) != (prev_active, prev_focused) {
                        redraw = true;
                    }
                }
                UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    redraw |= app.handle_key(k.vk, k.modifiers, k.input);
                }
                UiEvent::SemanticAct(act) => {
                    let ts = now_ms();
                    let act_id = act.act_id;
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let app_ref = &mut *app;
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app_ref.doc.sem_log,
                        SemanticLogger::new("stencilstudio"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
                        Some(&pre_tree),
                        |nid, action| {
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let inner_logs =
                        core::mem::replace(&mut app_ref.doc.sem_log, log_for_dispatch);
                    for e in inner_logs.entries() {
                        app_ref.doc.sem_log.record(
                            if e.ts_ms != 0 { e.ts_ms } else { ts },
                            e.node_id,
                            if e.act_id != 0 { e.act_id } else { act_id },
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
                    if mutated {
                        app.draw(&mut client, &mut win);
                        last_win_pos = (win.x, win.y);
                        redraw = false;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if p.buttons & MK_LBUTTON != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let hit = layout::hit_ui(
                                p.x,
                                p.y,
                                app.doc.inspector_tab,
                                semantic::visible_object_count(&app.doc),
                                app.doc.home_images.len().min(MAX_VISIBLE_FILES),
                                app.doc.home_exports.len().min(MAX_VISIBLE_FILES),
                            );
                            match hit {
                                Some(UiTarget::Viewport) => {
                                    let (_, view) = layout::mat_viewport(app.doc.mat_w_mm, app.doc.mat_h_mm);
                                    let mm_pt = view.to_mm(p.x as f32, p.y as f32);
                                    app.doc.begin_mat_press(mm_pt);
                                    redraw = true;
                                }
                                Some(target) => {
                                    app.handle_ui_click(target);
                                    redraw = true;
                                }
                                None => {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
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
                        } else if app.doc.drag.is_some() {
                            let (_, view) = layout::mat_viewport(app.doc.mat_w_mm, app.doc.mat_h_mm);
                            let mm_pt = view.to_mm(p.x as f32, p.y as f32);
                            redraw |= app.doc.update_mat_drag(mm_pt);
                        } else {
                            if VIEWPORT_RECT.contains_point(p.x, p.y) {
                                let (_, view) = layout::mat_viewport(app.doc.mat_w_mm, app.doc.mat_h_mm);
                                app.doc.cursor_mm = view.to_mm(p.x as f32, p.y as f32);
                            }
                            let nh = layout::hit_ui(
                                p.x,
                                p.y,
                                app.doc.inspector_tab,
                                semantic::visible_object_count(&app.doc),
                                app.doc.home_images.len().min(MAX_VISIBLE_FILES),
                                app.doc.home_exports.len().min(MAX_VISIBLE_FILES),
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
                        if app.doc.drag.is_some() {
                            if app.doc.finish_mat_drag() {
                                let status = app.doc.status.clone();
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_CUTTING_MAT,
                                    "mat.commit",
                                    "Cutting Mat",
                                    &status,
                                );
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if app.doc.inspector_tab == InspectorTab::Stencil
                            && layout::object_list_rect().contains_point(p.x, p.y)
                            && p.wheel != 0
                        {
                            if app.doc.scroll_objects(if p.wheel > 0 { -1 } else { 1 }) {
                                let off = format!("offset={}", app.doc.obj_scroll);
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_OBJECTS_LIST,
                                    "wheel.scroll",
                                    "Objects List",
                                    &off,
                                );
                                redraw = true;
                            }
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        if redraw {
            app.draw(&mut client, &mut win);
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
