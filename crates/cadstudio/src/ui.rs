//! CADStudio Pro — Native FreeModOS `uitk` precision 2D CAD workstation UI,
//! dark blueprint viewport, OSNAP marker HUD, rubber-band drafting, pan/zoom,
//! keyboard/pointer controller, and OS event loop.

use alloc::{boxed::Box, format, string::String};
use core::f64::consts::PI;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL,
    KEY_FLAG_DOWN, MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MOD_CTRL, POINTER_KIND_DOWN,
    POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP, WS_VISIBLE,
};

use crate::cad::{
    aci_to_rgb, compute_dimension_geom, is_layer_visible, norm_deg, rect_corners,
    resolve_entity_aci, resolve_entity_linetype, resolve_entity_lineweight, sample_arc_points,
    sample_circle_points, CadEntity, EntityKind, LineType, OsnapKind, Pt,
};
use crate::cadfont;
use crate::engine::{now_ms, CadDoc, CadTool, FocusField, InspectorTab};
use crate::layout::{
    self, UiTarget, INSPECTOR_RECT, MAX_VISIBLE_FILES, MAX_VISIBLE_LAYERS, STATUS_RECT,
    TOOLBAR_RECT, TOOL_RAIL_RECT, VIEWPORT_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::semantic::{self, NID_APP_CTL};

const VK_F3: u16 = 0x72;
const VK_F7: u16 = 0x76;
const VK_F8: u16 = 0x77;

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn draw_pixel_clipped(surf: &mut SurfaceMut<'_>, clip: Rect, x: i32, y: i32, col: Color) {
    if clip.contains_point(x, y) {
        surf.put_rgb(x, y, col);
    }
}

/// Fast integer Bresenham line renderer with viewport clipping, thickness, and CAD linetypes.
fn draw_cad_line(
    surf: &mut SurfaceMut<'_>,
    clip: Rect,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    col: Color,
    thick: bool,
    lt: LineType,
) {
    // Quick bounding reject before stepping
    let min_x = x0.min(x1);
    let max_x = x0.max(x1);
    let min_y = y0.min(y1);
    let max_y = y0.max(y1);
    if max_x < (clip.left - 2) as f64
        || min_x > (clip.right + 2) as f64
        || max_y < (clip.top - 2) as f64
        || min_y > (clip.bottom + 2) as f64
    {
        return;
    }

    // Clamp overly long off-screen lines smoothly against an expanded clip box
    let mut ax = x0;
    let mut ay = y0;
    let mut bx = x1;
    let mut by = y1;
    let pad = 40.0;
    let cl = (clip.left as f64) - pad;
    let cr = (clip.right as f64) + pad;
    let ct = (clip.top as f64) - pad;
    let cb = (clip.bottom as f64) + pad;
    if !clip_liang_barsky(&mut ax, &mut ay, &mut bx, &mut by, cl, ct, cr, cb) {
        return;
    }

    let mut ix0 = libm::round(ax) as i32;
    let mut iy0 = libm::round(ay) as i32;
    let ix1 = libm::round(bx) as i32;
    let iy1 = libm::round(by) as i32;

    let dx = (ix1 - ix0).abs();
    let sx = if ix0 < ix1 { 1 } else { -1 };
    let dy = -(iy1 - iy0).abs();
    let sy = if iy0 < iy1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut step: i32 = 0;

    loop {
        let on = match lt {
            LineType::Continuous => true,
            LineType::Dashed => (step % 12) < 7,
            LineType::Center => {
                let m = step % 22;
                m < 12 || (15..18).contains(&m)
            }
        };
        if on {
            draw_pixel_clipped(surf, clip, ix0, iy0, col);
            if thick {
                draw_pixel_clipped(surf, clip, ix0 + 1, iy0, col);
                draw_pixel_clipped(surf, clip, ix0, iy0 + 1, col);
            }
        }
        if ix0 == ix1 && iy0 == iy1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            if ix0 == ix1 { break; }
            err += dy;
            ix0 += sx;
        }
        if e2 <= dx {
            if iy0 == iy1 { break; }
            err += dx;
            iy0 += sy;
        }
        step += 1;
        if step > 4096 {
            break;
        }
    }
}

/// Liang-Barsky segment clipper so zoomed-in lines never overflow integer Bresenham steps.
fn clip_liang_barsky(
    x0: &mut f64,
    y0: &mut f64,
    x1: &mut f64,
    y1: &mut f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> bool {
    let dx = *x1 - *x0;
    let dy = *y1 - *y0;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;

    let checks = [
        (-dx, *x0 - min_x),
        (dx, max_x - *x0),
        (-dy, *y0 - min_y),
        (dy, max_y - *y0),
    ];
    for (p, q) in checks {
        if libm::fabs(p) < 1e-12 {
            if q < 0.0 {
                return false;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 { return false; }
                if r > t0 { t0 = r; }
            } else {
                if r < t0 { return false; }
                if r < t1 { t1 = r; }
            }
        }
    }
    let nx0 = *x0 + t0 * dx;
    let ny0 = *y0 + t0 * dy;
    let nx1 = *x0 + t1 * dx;
    let ny1 = *y0 + t1 * dy;
    *x0 = nx0;
    *y0 = ny0;
    *x1 = nx1;
    *y1 = ny1;
    true
}

pub struct App {
    doc: CadDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    pan_drag: Option<(i32, i32, f64, f64)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = CadDoc::new();
        let fs = NativeFs::new();
        doc.refresh_home_files(&fs);
        Self {
            doc,
            fs,
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            pan_drag: None,
            semantic_hash: 0,
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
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
            "cadstudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn w2s(&self, p: Pt) -> (f64, f64) {
        self.doc.camera.world_to_screen(
            VIEWPORT_RECT.left,
            VIEWPORT_RECT.top,
            VIEWPORT_RECT.width(),
            VIEWPORT_RECT.height(),
            p,
        )
    }

    fn s2w(&self, sx: i32, sy: i32) -> Pt {
        self.doc.camera.screen_to_world(
            VIEWPORT_RECT.left,
            VIEWPORT_RECT.top,
            VIEWPORT_RECT.width(),
            VIEWPORT_RECT.height(),
            sx as f64,
            sy as f64,
        )
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::NewDoc => {
                self.doc.new_blank_drawing();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_NEW, "doc.new", "sheet", "blank");
            }
            UiTarget::LoadDxf | UiTarget::FilesLoadDxf => {
                let path = self.doc.normalized_dxf_path();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_LOAD_DXF, "dxf.load", &path, "click");
                if let Err(e) = self.doc.load_dxf_from_fs(&self.fs, &path) {
                    self.doc.status = format!("Load DXF failed: {e}");
                }
            }
            UiTarget::SaveDxf | UiTarget::InspectorSaveDxf | UiTarget::FilesSaveDxf => {
                let path = self.doc.normalized_dxf_path();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_SAVE_DXF, "dxf.save", &path, "click");
                if let Err(e) = self.doc.save_dxf_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save DXF failed: {e}");
                }
            }
            UiTarget::ExportSvg | UiTarget::InspectorExportSvg | UiTarget::FilesExportSvg => {
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_EXPORT_SVG, "export.svg", "svg", "click");
                if let Err(e) = self.doc.export_svg_to_fs(&mut self.fs) {
                    self.doc.status = format!("Export SVG failed: {e}");
                }
            }
            UiTarget::ExportPdf | UiTarget::InspectorExportPdf | UiTarget::FilesExportPdf => {
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_EXPORT_PDF, "export.pdf", "pdf", "click");
                if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                    self.doc.status = format!("Export PDF failed: {e}");
                }
            }
            UiTarget::FilesRefresh => {
                self.doc.refresh_home_files(&self.fs);
                self.doc.status = format!("Refreshed /home ({} DXF)", self.doc.home_files.len());
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_FILES_REFRESH,
                    "files.refresh",
                    "/home",
                    &format!("{} files", self.doc.home_files.len()),
                );
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_UNDO,
                    "undo",
                    "history",
                    &self.doc.status.clone(),
                );
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_REDO,
                    "redo",
                    "history",
                    &self.doc.status.clone(),
                );
            }
            UiTarget::DelEntity => {
                self.doc.delete_selected();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_DEL,
                    "entity.delete",
                    "selected",
                    &self.doc.status.clone(),
                );
            }
            UiTarget::ZoomOut => {
                self.doc.zoom_out();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_ZOOM_OUT,
                    "zoom",
                    "camera",
                    &format!("{}%", self.doc.camera.zoom_percent()),
                );
            }
            UiTarget::ZoomIn => {
                self.doc.zoom_in();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_ZOOM_IN,
                    "zoom",
                    "camera",
                    &format!("{}%", self.doc.camera.zoom_percent()),
                );
            }
            UiTarget::ZoomFit => {
                self.doc.zoom_fit(VIEWPORT_RECT.width(), VIEWPORT_RECT.height());
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_ZOOM_FIT,
                    "zoom",
                    "fit",
                    &format!("{}%", self.doc.camera.zoom_percent()),
                );
            }
            UiTarget::OsnapToggle => {
                self.doc.osnap.enabled = !self.doc.osnap.enabled;
                self.doc.status = String::from(if self.doc.osnap.enabled { "OSNAP ON" } else { "OSNAP OFF" });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_OSNAP,
                    "osnap",
                    "toggle",
                    if self.doc.osnap.enabled { "on" } else { "off" },
                );
            }
            UiTarget::OrthoToggle => {
                self.doc.ortho = !self.doc.ortho;
                self.doc.status = String::from(if self.doc.ortho { "ORTHO 90-deg ON" } else { "ORTHO OFF" });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_ORTHO,
                    "ortho",
                    "toggle",
                    if self.doc.ortho { "on" } else { "off" },
                );
            }
            UiTarget::GridToggle => {
                self.doc.show_grid = !self.doc.show_grid;
                self.doc.status = String::from(if self.doc.show_grid { "Blueprint Grid ON" } else { "Blueprint Grid OFF" });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_GRID,
                    "grid",
                    "toggle",
                    if self.doc.show_grid { "on" } else { "off" },
                );
            }
            UiTarget::Tool(i) => {
                if self.doc.tool == CadTool::Polyline && self.doc.draft_pts.len() >= 2 {
                    self.doc.finish_polyline(false);
                } else {
                    self.doc.draft_pts.clear();
                }
                self.doc.tool = CadTool::from_index(i);
                self.doc.focus = FocusField::None;
                self.doc.status = format!("Tool: {}", self.doc.tool.name());
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TOOL_BASE + (i as u32),
                    "tool",
                    self.doc.tool.name(),
                    "click",
                );
            }
            UiTarget::OsnapEnd => {
                self.doc.osnap.endpoint = !self.doc.osnap.endpoint;
                self.doc.status = String::from(if self.doc.osnap.endpoint { "OSNAP Endpoint ON" } else { "OSNAP Endpoint OFF" });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_OSNAP_END,
                    "osnap.end",
                    "toggle",
                    if self.doc.osnap.endpoint { "on" } else { "off" },
                );
            }
            UiTarget::OsnapMid => {
                self.doc.osnap.midpoint = !self.doc.osnap.midpoint;
                self.doc.status = String::from(if self.doc.osnap.midpoint { "OSNAP Midpoint ON" } else { "OSNAP Midpoint OFF" });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_OSNAP_MID,
                    "osnap.mid",
                    "toggle",
                    if self.doc.osnap.midpoint { "on" } else { "off" },
                );
            }
            UiTarget::OsnapCenter => {
                self.doc.osnap.center = !self.doc.osnap.center;
                self.doc.status = String::from(if self.doc.osnap.center { "OSNAP Center ON" } else { "OSNAP Center OFF" });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_OSNAP_CEN,
                    "osnap.cen",
                    "toggle",
                    if self.doc.osnap.center { "on" } else { "off" },
                );
            }
            UiTarget::GridStepDown => {
                self.doc.step_grid_size(-1);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_GRID_STEP,
                    "grid.step",
                    "down",
                    &format!("{:.0}mm", self.doc.osnap.grid_step_mm),
                );
            }
            UiTarget::GridStepUp => {
                self.doc.step_grid_size(1);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_GRID_STEP,
                    "grid.step",
                    "up",
                    &format!("{:.0}mm", self.doc.osnap.grid_step_mm),
                );
            }
            UiTarget::FinishDraft => {
                if self.doc.draft_pts.len() >= 2 {
                    self.doc.finish_polyline(true);
                } else {
                    self.doc.draft_pts.clear();
                    self.doc.measure.clear();
                    self.doc.status = String::from("Cleared draft / measure");
                }
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_FINISH_DRAFT,
                    "draft.finish",
                    "draft",
                    &self.doc.status.clone(),
                );
            }
            UiTarget::LoadShowcase => {
                self.doc.load_showcase_drawing();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_LOAD_SHOWCASE,
                    "doc.showcase",
                    "sheet",
                    &format!("{} ents", self.doc.entities.len()),
                );
            }
            UiTarget::TabLayers => {
                self.doc.inspector_tab = InspectorTab::LayersCad;
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_TAB_LAYERS, "tab", "layers", "click");
            }
            UiTarget::TabFiles => {
                self.doc.inspector_tab = InspectorTab::Files;
                self.doc.refresh_home_files(&self.fs);
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_TAB_FILES, "tab", "files", "click");
            }
            UiTarget::AddLayer => {
                self.doc.add_layer();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_ADD_LAYER,
                    "layer.add",
                    &String::from(self.doc.active_layer_name()),
                    "click",
                );
            }
            UiTarget::LayerVis(row) => {
                let idx = self.doc.layer_scroll + row;
                self.doc.toggle_layer_visible(idx);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_LAYER_VIS_BASE + (row as u32),
                    "layer.vis",
                    &format!("row={idx}"),
                    &self.doc.status.clone(),
                );
            }
            UiTarget::LayerLock(row) => {
                let idx = self.doc.layer_scroll + row;
                self.doc.toggle_layer_locked(idx);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_LAYER_LOCK_BASE + (row as u32),
                    "layer.lock",
                    &format!("row={idx}"),
                    &self.doc.status.clone(),
                );
            }
            UiTarget::LayerRow(row) => {
                let idx = self.doc.layer_scroll + row;
                self.doc.select_layer(idx);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_LAYER_ROW_BASE + (row as u32),
                    "layer.select",
                    &String::from(self.doc.active_layer_name()),
                    &format!("idx={idx}"),
                );
            }
            UiTarget::ClearMeasureOrClose => {
                if self.doc.tool == CadTool::Measure {
                    self.doc.measure.clear();
                    self.doc.status = String::from("Cleared measure points");
                } else if self.doc.draft_pts.len() >= 2 {
                    self.doc.finish_polyline(true);
                } else {
                    self.doc.measure.clear();
                    self.doc.draft_pts.clear();
                }
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_CLEAR_MEAS_OR_CLOSE,
                    "measure.clear",
                    "draft",
                    &self.doc.status.clone(),
                );
            }
            UiTarget::AddQuickEntity => {
                self.doc.add_quick_entity_for_tool();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_ADD_QUICK_ENTITY,
                    "draw.quick",
                    self.doc.tool.name(),
                    &self.doc.status.clone(),
                );
            }
            UiTarget::TextInput => {
                self.doc.focus = FocusField::TextLabel;
                self.doc.status = String::from("Editing Text/Dim label — Enter to finish");
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TEXT_INPUT,
                    "focus",
                    "Text / Dimension Label",
                    "edit",
                );
            }
            UiTarget::FilenameInput => {
                self.doc.focus = FocusField::Filename;
                self.doc.status = String::from("Editing DXF file path — Enter to save");
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_FILENAME,
                    "focus",
                    "DXF File Path",
                    "edit",
                );
            }
            UiTarget::FileRow(row) => {
                let idx = self.doc.file_scroll + row;
                if let Some(path) = self.doc.home_files.get(idx).cloned() {
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_FILE_ROW_BASE + (row as u32),
                        "dxf.load",
                        &path,
                        "click",
                    );
                    if let Err(e) = self.doc.load_dxf_from_fs(&self.fs, &path) {
                        self.doc.status = format!("Open DXF failed: {e}");
                    }
                }
            }
            UiTarget::Viewport => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;

        // Textbox editing mode
        if self.doc.focus != FocusField::None && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    if self.doc.focus == FocusField::Filename {
                        if let Err(e) = self.doc.save_dxf_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save DXF failed: {e}");
                        }
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::Filename => { self.doc.file_path.pop(); }
                        FocusField::TextLabel => {
                            let mut cur = self.doc.text_input.clone();
                            cur.pop();
                            self.doc.set_text_input(&cur);
                        }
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
                            FocusField::Filename => {
                                if self.doc.file_path.len() < 80 {
                                    self.doc.file_path.push(ch);
                                }
                            }
                            FocusField::TextLabel => {
                                if self.doc.text_input.len() < 64 {
                                    let mut cur = self.doc.text_input.clone();
                                    cur.push(ch);
                                    self.doc.set_text_input(&cur);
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
        let ts = now_ms();
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        self.doc
                            .sem_log
                            .log_human(ts, semantic::NID_UNDO, "shortcut", "Ctrl+Z", "undo");
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        self.doc
                            .sem_log
                            .log_human(ts, semantic::NID_REDO, "shortcut", "Ctrl+Y", "redo");
                        return ok;
                    }
                    b's' => {
                        self.doc.sem_log.log_human(
                            ts,
                            semantic::NID_SAVE_DXF,
                            "shortcut",
                            "Ctrl+S",
                            "save dxf",
                        );
                        if let Err(e) = self.doc.save_dxf_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save DXF failed: {e}");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // Classic CAD Function Keys (F3 OSNAP, F7 Grid, F8 ORTHO)
        match vk {
            VK_F8 => {
                self.doc.ortho = !self.doc.ortho;
                self.doc.status = String::from(if self.doc.ortho { "ORTHO 90-deg ON (F8)" } else { "ORTHO OFF (F8)" });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_ORTHO,
                    "shortcut",
                    "F8",
                    if self.doc.ortho { "on" } else { "off" },
                );
                return true;
            }
            VK_F3 => {
                self.doc.osnap.enabled = !self.doc.osnap.enabled;
                self.doc.status = String::from(if self.doc.osnap.enabled { "OSNAP ON (F3)" } else { "OSNAP OFF (F3)" });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_OSNAP,
                    "shortcut",
                    "F3",
                    if self.doc.osnap.enabled { "on" } else { "off" },
                );
                return true;
            }
            VK_F7 => {
                self.doc.show_grid = !self.doc.show_grid;
                self.doc.status = String::from(if self.doc.show_grid { "Blueprint Grid ON (F7)" } else { "Blueprint Grid OFF (F7)" });
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_GRID,
                    "shortcut",
                    "F7",
                    if self.doc.show_grid { "on" } else { "off" },
                );
                return true;
            }
            VK_DELETE | VK_BACK => {
                let ok = self.doc.delete_selected();
                if ok {
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_DEL,
                        "shortcut",
                        "Delete",
                        &self.doc.status.clone(),
                    );
                }
                return ok;
            }
            VK_RETURN => {
                if self.doc.tool == CadTool::Polyline && self.doc.draft_pts.len() >= 2 {
                    return self.doc.finish_polyline(false);
                }
                return false;
            }
            VK_ESCAPE => {
                if !self.doc.draft_pts.is_empty() {
                    self.doc.draft_pts.clear();
                    self.doc.status = String::from("Cancelled active draft");
                    return true;
                }
                if !self.doc.measure.points.is_empty() {
                    self.doc.measure.clear();
                    self.doc.status = String::from("Cleared measure points");
                    return true;
                }
                self.doc.selected = None;
                return true;
            }
            VK_LEFT => {
                if self.doc.tool == CadTool::Select && self.doc.selected.is_some() {
                    return self.doc.nudge_selected(-self.doc.osnap.grid_step_mm, 0.0);
                }
                self.doc.pan_mm(-20.0 / self.doc.camera.px_per_mm.max(0.5), 0.0);
                return true;
            }
            VK_RIGHT => {
                if self.doc.tool == CadTool::Select && self.doc.selected.is_some() {
                    return self.doc.nudge_selected(self.doc.osnap.grid_step_mm, 0.0);
                }
                self.doc.pan_mm(20.0 / self.doc.camera.px_per_mm.max(0.5), 0.0);
                return true;
            }
            VK_UP => {
                if self.doc.tool == CadTool::Select && self.doc.selected.is_some() {
                    return self.doc.nudge_selected(0.0, self.doc.osnap.grid_step_mm);
                }
                self.doc.pan_mm(0.0, 20.0 / self.doc.camera.px_per_mm.max(0.5));
                return true;
            }
            VK_DOWN => {
                if self.doc.tool == CadTool::Select && self.doc.selected.is_some() {
                    return self.doc.nudge_selected(0.0, -self.doc.osnap.grid_step_mm);
                }
                self.doc.pan_mm(0.0, -20.0 / self.doc.camera.px_per_mm.max(0.5));
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, mods) {
            match b {
                b'+' | b'=' => {
                    self.doc.zoom_in();
                    return true;
                }
                b'-' | b'_' => {
                    self.doc.zoom_out();
                    return true;
                }
                b'0' | b'f' | b'F' => {
                    self.doc.zoom_fit(VIEWPORT_RECT.width(), VIEWPORT_RECT.height());
                    return true;
                }
                _ => {}
            }
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            let new_tool = match b.to_ascii_lowercase() {
                b's' => Some(CadTool::Select),
                b'l' => Some(CadTool::Line),
                b'p' => Some(CadTool::Polyline),
                b'c' => Some(CadTool::Circle),
                b'a' => Some(CadTool::Arc),
                b'r' => Some(CadTool::Rect),
                b'd' => Some(CadTool::Dimension),
                b't' => Some(CadTool::Text),
                b'm' => Some(CadTool::Measure),
                _ => None,
            };
            if let Some(t) = new_tool {
                if self.doc.tool == CadTool::Polyline && self.doc.draft_pts.len() >= 2 {
                    self.doc.finish_polyline(false);
                } else {
                    self.doc.draft_pts.clear();
                }
                self.doc.tool = t;
                self.doc.status = format!("Tool: {}", t.name());
                return true;
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        if self.pan_drag.is_some() {
            return CURSOR_SIZEALL;
        }
        let hit = layout::hit_ui(
            x,
            y,
            self.doc.inspector_tab,
            self.doc.layers.len().min(MAX_VISIBLE_LAYERS),
            self.doc.home_files.len().min(MAX_VISIBLE_FILES),
        );
        match hit {
            Some(UiTarget::TextInput | UiTarget::FilenameInput) => CURSOR_IBEAM,
            Some(UiTarget::Viewport) => match self.doc.tool {
                CadTool::Select => CURSOR_ARROW,
                _ => CURSOR_CROSS,
            },
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "CADStudio Pro - Precision 2D CAD Drafting (DXF/SVG/PDF) *"
        } else {
            "CADStudio Pro - Precision 2D CAD Drafting (DXF/SVG/PDF)"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_tool_rail(&mut surf, p);
        self.draw_viewport(&mut surf);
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
        let tw = fonts::text_width(Weight::Regular, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, label, ink, rect);
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );
        let has_sel = self.doc.selected.is_some();

        self.draw_pill(surf, layout::new_btn_rect(), "New", false, true, self.hover == Some(UiTarget::NewDoc), p);
        self.draw_pill(surf, layout::load_dxf_rect(), "Load DXF", false, true, self.hover == Some(UiTarget::LoadDxf), p);

        // Primary Save DXF accent button
        let sr = layout::save_dxf_rect();
        let sbg = if self.hover == Some(UiTarget::SaveDxf) { theme::ACCENT } else { c(p.selection) };
        surf.fill_rounded_rect(sr, 4, sbg);
        surf.draw_rounded_outline(sr, 4, c(p.accent));
        let slbl = "Save DXF";
        let stw = fonts::text_width(Weight::Bold, 12, slbl);
        fonts::draw_text(
            surf, &self.font, Weight::Bold, 12,
            sr.left + (sr.width() - stw) / 2,
            sr.top + (sr.height() - FONT_H) / 2,
            slbl, c(p.on_selection), sr,
        );

        self.draw_pill(surf, layout::export_svg_rect(), "SVG", false, true, self.hover == Some(UiTarget::ExportSvg), p);
        self.draw_pill(surf, layout::export_pdf_rect(), "PDF", false, true, self.hover == Some(UiTarget::ExportPdf), p);

        surf.fill_rect(Rect::from_xywh(254, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);
        self.draw_pill(surf, layout::del_rect(), "Del", false, has_sel, self.hover == Some(UiTarget::DelEntity), p);

        surf.fill_rect(Rect::from_xywh(389, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::zoom_out_rect(), "Z-", false, true, self.hover == Some(UiTarget::ZoomOut), p);
        self.draw_pill(surf, layout::zoom_in_rect(), "Z+", false, true, self.hover == Some(UiTarget::ZoomIn), p);
        self.draw_pill(surf, layout::zoom_fit_rect(), "Fit", false, true, self.hover == Some(UiTarget::ZoomFit), p);

        surf.fill_rect(Rect::from_xywh(500, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::osnap_rect(), "OSNAP", self.doc.osnap.enabled, true, self.hover == Some(UiTarget::OsnapToggle), p);
        self.draw_pill(surf, layout::ortho_rect(), "ORTHO", self.doc.ortho, true, self.hover == Some(UiTarget::OrthoToggle), p);
        self.draw_pill(surf, layout::grid_rect(), "Grid", self.doc.show_grid, true, self.hover == Some(UiTarget::GridToggle), p);

        // Live millimeter coordinate readout HUD badge
        let hr = layout::coord_hud_rect();
        surf.fill_rounded_rect(hr, 4, Color::rgb(11, 21, 36));
        surf.draw_rounded_outline(hr, 4, Color::rgb(30, 58, 95));
        let hud = format!(
            "X:{:6.1} Y:{:6.1}mm {:3}%",
            self.doc.cursor_world.x,
            self.doc.cursor_world.y,
            self.doc.camera.zoom_percent()
        );
        fonts::draw_text(
            surf, &self.font, Weight::Regular, 12,
            hr.left + 6, hr.top + (hr.height() - FONT_H) / 2,
            &hud, Color::rgb(56, 189, 248), hr,
        );
    }

    fn draw_tool_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOL_RAIL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOL_RAIL_RECT.right - 1, TOOL_RAIL_RECT.top, TOOL_RAIL_RECT.right, TOOL_RAIL_RECT.bottom),
            c(p.line),
        );

        for (i, tool) in CadTool::ALL.iter().copied().enumerate() {
            let r = layout::tool_rect(i);
            self.draw_pill(surf, r, tool.short_label(), self.doc.tool == tool, true, self.hover == Some(UiTarget::Tool(i)), p);
        }

        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 8, 357, "OSNAP", c(p.muted), TOOL_RAIL_RECT);
        self.draw_pill(surf, layout::osnap_end_rect(), "End", self.doc.osnap.endpoint, true, self.hover == Some(UiTarget::OsnapEnd), p);
        self.draw_pill(surf, layout::osnap_mid_rect(), "Mid", self.doc.osnap.midpoint, true, self.hover == Some(UiTarget::OsnapMid), p);
        self.draw_pill(surf, layout::osnap_cen_rect(), "Cen", self.doc.osnap.center, true, self.hover == Some(UiTarget::OsnapCenter), p);

        let glbl = format!("Grid:{:.0}mm", self.doc.osnap.grid_step_mm);
        let gw = fonts::text_width(Weight::Regular, 12, &glbl);
        let gx = TOOL_RAIL_RECT.left + ((TOOL_RAIL_RECT.width() - gw) / 2).max(2);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, gx, 460, &glbl, c(p.muted), TOOL_RAIL_RECT);
        self.draw_pill(surf, layout::grid_step_down_rect(), "-", false, self.doc.grid_step_idx > 0, self.hover == Some(UiTarget::GridStepDown), p);
        self.draw_pill(
            surf,
            layout::grid_step_up_rect(),
            "+",
            false,
            self.doc.grid_step_idx + 1 < crate::engine::GRID_STEPS_MM.len(),
            self.hover == Some(UiTarget::GridStepUp),
            p,
        );
        self.draw_pill(
            surf,
            layout::finish_draft_rect(),
            if !self.doc.draft_pts.is_empty() { "Close" } else { "Clear" },
            !self.doc.draft_pts.is_empty(),
            true,
            self.hover == Some(UiTarget::FinishDraft),
            p,
        );
        self.draw_pill(surf, layout::load_showcase_rect(), "Demo", false, true, self.hover == Some(UiTarget::LoadShowcase), p);
    }

    fn draw_viewport(&self, surf: &mut SurfaceMut<'_>) {
        let vp = VIEWPORT_RECT;
        // Dark precision CAD blueprint background
        surf.fill_rect(vp, Color::rgb(11, 21, 36));

        // 1. Millimeter Blueprint Grid (auto-scaled so lines are always >= 8 px apart)
        if self.doc.show_grid {
            let mut step = self.doc.osnap.grid_step_mm.max(1.0);
            while step * self.doc.camera.px_per_mm < 10.0 {
                step *= 2.0;
            }
            let major = step * 5.0;
            let tl = self.s2w(vp.left, vp.top);
            let br = self.s2w(vp.right, vp.bottom);
            let min_x = tl.x.min(br.x);
            let max_x = tl.x.max(br.x);
            let min_y = tl.y.min(br.y);
            let max_y = tl.y.max(br.y);

            let minor_col = Color::rgb(19, 36, 58);
            let major_col = Color::rgb(31, 56, 89);

            let mut gx = libm::floor(min_x / step) * step;
            let mut guard = 0;
            while gx <= max_x && guard < 200 {
                let (sx, _) = self.w2s(Pt::new(gx, 0.0));
                let ix = libm::round(sx) as i32;
                let is_maj = libm::fabs(gx - libm::round(gx / major) * major) < 1e-3;
                if ix >= vp.left && ix < vp.right {
                    surf.fill_rect(Rect::from_xywh(ix, vp.top, 1, vp.height()), if is_maj { major_col } else { minor_col });
                }
                gx += step;
                guard += 1;
            }

            let mut gy = libm::floor(min_y / step) * step;
            guard = 0;
            while gy <= max_y && guard < 200 {
                let (_, sy) = self.w2s(Pt::new(0.0, gy));
                let iy = libm::round(sy) as i32;
                let is_maj = libm::fabs(gy - libm::round(gy / major) * major) < 1e-3;
                if iy >= vp.top && iy < vp.bottom {
                    surf.fill_rect(Rect::from_xywh(vp.left, iy, vp.width(), 1), if is_maj { major_col } else { minor_col });
                }
                gy += step;
                guard += 1;
            }
        }

        // 2. World Origin (0,0) UCS Axes Indicator (+X red, +Y green)
        let (ox, oy) = self.w2s(Pt::ZERO);
        draw_cad_line(surf, vp, ox, oy, ox + 28.0, oy, Color::rgb(239, 68, 68), true, LineType::Continuous);
        draw_cad_line(surf, vp, ox, oy, ox, oy - 28.0, Color::rgb(34, 197, 94), true, LineType::Continuous);

        // 3. Draw All Visible CAD Entities
        for ent in &self.doc.entities {
            if !is_layer_visible(&self.doc.layers, &ent.layer) {
                continue;
            }
            let selected = self.doc.selected == Some(ent.id);
            let aci = resolve_entity_aci(ent, &self.doc.layers);
            let (r, g, b) = aci_to_rgb(aci);
            let col = if selected { Color::rgb(125, 211, 252) } else { Color::rgb(r, g, b) };
            let lt = resolve_entity_linetype(ent, &self.doc.layers);
            let thick = selected || resolve_entity_lineweight(ent, &self.doc.layers) >= 0.45;
            self.draw_entity(surf, vp, ent, col, thick, lt, selected);
        }

        // 4. Active Draft Rubber-Band Preview
        if !self.doc.draft_pts.is_empty() {
            let prev_col = Color::rgb(250, 204, 21);
            let cur = self.doc.cursor_world;
            match self.doc.tool {
                CadTool::Line => {
                    let (x0, y0) = self.w2s(self.doc.draft_pts[0]);
                    let (x1, y1) = self.w2s(cur);
                    draw_cad_line(surf, vp, x0, y0, x1, y1, prev_col, false, LineType::Dashed);
                }
                CadTool::Polyline => {
                    for w in self.doc.draft_pts.windows(2) {
                        let (x0, y0) = self.w2s(w[0]);
                        let (x1, y1) = self.w2s(w[1]);
                        draw_cad_line(surf, vp, x0, y0, x1, y1, prev_col, true, LineType::Continuous);
                    }
                    let last = *self.doc.draft_pts.last().unwrap();
                    let (x0, y0) = self.w2s(last);
                    let (x1, y1) = self.w2s(cur);
                    draw_cad_line(surf, vp, x0, y0, x1, y1, prev_col, false, LineType::Dashed);
                }
                CadTool::Circle => {
                    let c0 = self.doc.draft_pts[0];
                    let r = c0.dist(cur).max(1.0);
                    let pts = sample_circle_points(c0, r, 36);
                    for i in 0..pts.len() {
                        let (x0, y0) = self.w2s(pts[i]);
                        let (x1, y1) = self.w2s(pts[(i + 1) % pts.len()]);
                        draw_cad_line(surf, vp, x0, y0, x1, y1, prev_col, false, LineType::Dashed);
                    }
                }
                CadTool::Arc => {
                    let c0 = self.doc.draft_pts[0];
                    if self.doc.draft_pts.len() == 1 {
                        let (x0, y0) = self.w2s(c0);
                        let (x1, y1) = self.w2s(cur);
                        draw_cad_line(surf, vp, x0, y0, x1, y1, prev_col, false, LineType::Dashed);
                    } else {
                        let p_s = self.doc.draft_pts[1];
                        let r = c0.dist(p_s).max(1.0);
                        let sa = norm_deg(libm::atan2(p_s.y - c0.y, p_s.x - c0.x) * (180.0 / PI));
                        let ea = norm_deg(libm::atan2(cur.y - c0.y, cur.x - c0.x) * (180.0 / PI));
                        let pts = sample_arc_points(c0, r, sa, ea, 28);
                        for w in pts.windows(2) {
                            let (x0, y0) = self.w2s(w[0]);
                            let (x1, y1) = self.w2s(w[1]);
                            draw_cad_line(surf, vp, x0, y0, x1, y1, prev_col, false, LineType::Dashed);
                        }
                    }
                }
                CadTool::Rect => {
                    let a = self.doc.draft_pts[0];
                    let cs = rect_corners(a.x.min(cur.x), a.y.min(cur.y), libm::fabs(cur.x - a.x), libm::fabs(cur.y - a.y));
                    for i in 0..4 {
                        let (x0, y0) = self.w2s(cs[i]);
                        let (x1, y1) = self.w2s(cs[(i + 1) % 4]);
                        draw_cad_line(surf, vp, x0, y0, x1, y1, prev_col, false, LineType::Dashed);
                    }
                }
                CadTool::Dimension => {
                    let p1 = self.doc.draft_pts[0];
                    let dg = compute_dimension_geom(p1, cur, 14.0, None);
                    let (x0, y0) = self.w2s(dg.dim_a);
                    let (x1, y1) = self.w2s(dg.dim_b);
                    draw_cad_line(surf, vp, x0, y0, x1, y1, Color::rgb(74, 222, 128), false, LineType::Dashed);
                }
                _ => {}
            }
        }

        // 5. Measure Tool Overlay (Glowing Orange Path + Live Distance/Area Banner)
        if !self.doc.measure.points.is_empty() {
            let mcol = Color::rgb(251, 146, 60);
            for w in self.doc.measure.points.windows(2) {
                let (x0, y0) = self.w2s(w[0]);
                let (x1, y1) = self.w2s(w[1]);
                draw_cad_line(surf, vp, x0, y0, x1, y1, mcol, true, LineType::Continuous);
            }
            if self.doc.measure.points.len() >= 3 {
                let a = *self.doc.measure.points.last().unwrap();
                let b = self.doc.measure.points[0];
                let (x0, y0) = self.w2s(a);
                let (x1, y1) = self.w2s(b);
                draw_cad_line(surf, vp, x0, y0, x1, y1, mcol, false, LineType::Dashed);
            }
            for &pt in &self.doc.measure.points {
                let (sx, sy) = self.w2s(pt);
                let r = Rect::from_xywh(libm::round(sx) as i32 - 3, libm::round(sy) as i32 - 3, 7, 7);
                if vp.contains_point(r.left, r.top) {
                    surf.fill_rect(r, mcol);
                }
            }
            let banner = Rect::from_xywh(vp.left + 8, vp.top + 8, 340, 22);
            surf.fill_rounded_rect(banner, 4, Color::rgb(30, 41, 59));
            surf.draw_rounded_outline(banner, 4, mcol);
            let msg = format!(
                "MEAS: L={:.2}mm | Area={:.1}mm2 ({} pts)",
                self.doc.measure.total_length_mm,
                self.doc.measure.closed_area_mm2,
                self.doc.measure.points.len()
            );
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, banner.left + 6, banner.top + 3, &msg, mcol, banner);
        }

        // 6. Active OSNAP Snap Marker Indicator
        if let Some(hit) = self.doc.last_snap {
            let (sx, sy) = self.w2s(hit.point);
            let ix = libm::round(sx) as i32;
            let iy = libm::round(sy) as i32;
            if vp.contains_point(ix, iy) {
                match hit.kind {
                    OsnapKind::Endpoint => {
                        let r = Rect::from_xywh(ix - 5, iy - 5, 11, 11);
                        surf.draw_rect_outline(r, Color::rgb(250, 204, 21), 2);
                    }
                    OsnapKind::Midpoint => {
                        let col = Color::rgb(74, 222, 128);
                        draw_cad_line(surf, vp, (ix - 6) as f64, (iy + 5) as f64, (ix + 6) as f64, (iy + 5) as f64, col, true, LineType::Continuous);
                        draw_cad_line(surf, vp, (ix - 6) as f64, (iy + 5) as f64, ix as f64, (iy - 6) as f64, col, true, LineType::Continuous);
                        draw_cad_line(surf, vp, (ix + 6) as f64, (iy + 5) as f64, ix as f64, (iy - 6) as f64, col, true, LineType::Continuous);
                    }
                    OsnapKind::Center => {
                        let r = Rect::from_xywh(ix - 5, iy - 5, 11, 11);
                        surf.draw_rounded_outline(r, 5, Color::rgb(56, 189, 248));
                    }
                    OsnapKind::Grid => {
                        let col = Color::rgb(100, 116, 139);
                        draw_cad_line(surf, vp, (ix - 4) as f64, iy as f64, (ix + 4) as f64, iy as f64, col, false, LineType::Continuous);
                        draw_cad_line(surf, vp, ix as f64, (iy - 4) as f64, ix as f64, (iy + 4) as f64, col, false, LineType::Continuous);
                    }
                }
                if hit.kind != OsnapKind::Grid {
                    fonts::draw_text(
                        surf, &self.font, Weight::Bold, 12,
                        ix + 8, iy - 12,
                        hit.kind.short_label(),
                        Color::rgb(250, 204, 21),
                        vp,
                    );
                }
            }
        }

        surf.draw_rect_outline(vp, Color::rgb(30, 58, 95), 1);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_entity(
        &self,
        surf: &mut SurfaceMut<'_>,
        vp: Rect,
        ent: &CadEntity,
        col: Color,
        thick: bool,
        lt: LineType,
        selected: bool,
    ) {
        let grip = |surf: &mut SurfaceMut<'_>, sx: f64, sy: f64| {
            let ix = libm::round(sx) as i32;
            let iy = libm::round(sy) as i32;
            if vp.contains_point(ix, iy) {
                let kr = Rect::from_xywh(ix - 3, iy - 3, 7, 7);
                surf.fill_rect(kr, Color::rgb(56, 189, 248));
                surf.draw_rect_outline(kr, Color::rgb(255, 255, 255), 1);
            }
        };

        match &ent.kind {
            EntityKind::Line { p1, p2 } => {
                let (x0, y0) = self.w2s(*p1);
                let (x1, y1) = self.w2s(*p2);
                draw_cad_line(surf, vp, x0, y0, x1, y1, col, thick, lt);
                if selected {
                    grip(surf, x0, y0);
                    grip(surf, x1, y1);
                }
            }
            EntityKind::LwPolyline { points, closed } => {
                for w in points.windows(2) {
                    let (x0, y0) = self.w2s(w[0]);
                    let (x1, y1) = self.w2s(w[1]);
                    draw_cad_line(surf, vp, x0, y0, x1, y1, col, thick, lt);
                }
                if *closed && points.len() >= 3 {
                    let (x0, y0) = self.w2s(points[points.len() - 1]);
                    let (x1, y1) = self.w2s(points[0]);
                    draw_cad_line(surf, vp, x0, y0, x1, y1, col, thick, lt);
                }
                if selected {
                    for &pt in points {
                        let (sx, sy) = self.w2s(pt);
                        grip(surf, sx, sy);
                    }
                }
            }
            EntityKind::Rect { x, y, w, h } => {
                let cs = rect_corners(*x, *y, *w, *h);
                for i in 0..4 {
                    let (x0, y0) = self.w2s(cs[i]);
                    let (x1, y1) = self.w2s(cs[(i + 1) % 4]);
                    draw_cad_line(surf, vp, x0, y0, x1, y1, col, thick, lt);
                }
                if selected {
                    for c_pt in cs {
                        let (sx, sy) = self.w2s(c_pt);
                        grip(surf, sx, sy);
                    }
                }
            }
            EntityKind::Circle { center, radius } => {
                let pts = sample_circle_points(*center, *radius, 48);
                for i in 0..pts.len() {
                    let (x0, y0) = self.w2s(pts[i]);
                    let (x1, y1) = self.w2s(pts[(i + 1) % pts.len()]);
                    draw_cad_line(surf, vp, x0, y0, x1, y1, col, thick, lt);
                }
                if selected {
                    let (cx, cy) = self.w2s(*center);
                    grip(surf, cx, cy);
                }
            }
            EntityKind::Arc { center, radius, start_deg, end_deg } => {
                let pts = sample_arc_points(*center, *radius, *start_deg, *end_deg, 32);
                for w in pts.windows(2) {
                    let (x0, y0) = self.w2s(w[0]);
                    let (x1, y1) = self.w2s(w[1]);
                    draw_cad_line(surf, vp, x0, y0, x1, y1, col, thick, lt);
                }
                if selected {
                    let (cx, cy) = self.w2s(*center);
                    grip(surf, cx, cy);
                }
            }
            EntityKind::Dimension { p1, p2, offset, label_override } => {
                let dg = compute_dimension_geom(*p1, *p2, *offset, label_override.as_deref());
                for (a, b, is_main) in [
                    (dg.ext1_a, dg.ext1_b, false),
                    (dg.ext2_a, dg.ext2_b, false),
                    (dg.dim_a, dg.dim_b, true),
                ] {
                    let (x0, y0) = self.w2s(a);
                    let (x1, y1) = self.w2s(b);
                    draw_cad_line(surf, vp, x0, y0, x1, y1, col, selected || is_main, LineType::Continuous);
                }
                // Arrowhead ticks
                for (tip, dir_sign) in [(dg.dim_a, 1.0), (dg.dim_b, -1.0)] {
                    let base = Pt::new(
                        tip.x + dg.unit_dir.x * 2.8 * dir_sign,
                        tip.y + dg.unit_dir.y * 2.8 * dir_sign,
                    );
                    let pl = Pt::new(base.x + dg.unit_normal.x * 1.1, base.y + dg.unit_normal.y * 1.1);
                    let pr = Pt::new(base.x - dg.unit_normal.x * 1.1, base.y - dg.unit_normal.y * 1.1);
                    let (tx, ty) = self.w2s(tip);
                    let (lx, ly) = self.w2s(pl);
                    let (rx, ry) = self.w2s(pr);
                    draw_cad_line(surf, vp, tx, ty, lx, ly, col, true, LineType::Continuous);
                    draw_cad_line(surf, vp, tx, ty, rx, ry, col, true, LineType::Continuous);
                }
                let (mx, my) = self.w2s(dg.text_pos);
                let dim_px = cadfont::world_dim_px(self.doc.camera.px_per_mm);
                let (tw, th) = if dim_px < 12 {
                    cadfont::compact_metrics(&dg.label, dim_px)
                } else {
                    (fonts::text_width(Weight::Regular, dim_px, &dg.label), 11)
                };
                let tx = libm::round(mx) as i32 - tw / 2;
                let ty = libm::round(my) as i32 - th / 2;
                // Dark blueprint knockout rect so dimension lines break cleanly behind the label
                let ko = Rect::from_xywh(tx - 3, ty - 2, tw + 6, th + 4).intersect(vp);
                if !ko.is_empty() {
                    surf.fill_rect(ko, Color::rgb(11, 21, 36));
                }
                if dim_px < 12 {
                    cadfont::draw_compact_text(surf, dim_px, tx, ty, &dg.label, col, vp);
                } else {
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        dim_px,
                        tx,
                        libm::round(my) as i32 - FONT_H / 2,
                        &dg.label,
                        col,
                        vp,
                    );
                }
            }
            EntityKind::Text { pos, height, content, .. } => {
                let (sx, sy) = self.w2s(*pos);
                let px = cadfont::world_text_px(*height, self.doc.camera.px_per_mm);
                if px < 12 {
                    let (_, th) = cadfont::compact_metrics(content, px);
                    cadfont::draw_compact_text(
                        surf,
                        px,
                        libm::round(sx) as i32,
                        libm::round(sy) as i32 - th - 1,
                        content,
                        col,
                        vp,
                    );
                } else {
                    let weight = if *height >= 4.0 || px >= 14 {
                        Weight::Bold
                    } else {
                        Weight::Regular
                    };
                    fonts::draw_text(
                        surf,
                        &self.font,
                        weight,
                        px,
                        libm::round(sx) as i32,
                        libm::round(sy) as i32 - FONT_H,
                        content,
                        col,
                        vp,
                    );
                }
                if selected {
                    grip(surf, sx, sy);
                }
            }
        }
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(INSPECTOR_RECT.left, INSPECTOR_RECT.top, INSPECTOR_RECT.left + 1, INSPECTOR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(
            surf,
            layout::tab_layers_rect(),
            "Layers & CAD",
            self.doc.inspector_tab == InspectorTab::LayersCad,
            true,
            self.hover == Some(UiTarget::TabLayers),
            p,
        );
        self.draw_pill(
            surf,
            layout::tab_files_rect(),
            "Files",
            self.doc.inspector_tab == InspectorTab::Files,
            true,
            self.hover == Some(UiTarget::TabFiles),
            p,
        );

        match self.doc.inspector_tab {
            InspectorTab::LayersCad => self.draw_inspector_layers(surf, p),
            InspectorTab::Files => self.draw_inspector_files(surf, p),
        }
    }

    fn draw_inspector_layers(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let lh = format!("CAD Layers ({})", self.doc.layers.len());
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 674, 109, &lh, c(p.text), INSPECTOR_RECT);
        self.draw_pill(
            surf,
            layout::add_layer_rect(),
            "+ Layer",
            false,
            self.doc.layers.len() < 8,
            self.hover == Some(UiTarget::AddLayer),
            p,
        );

        let vis_layers = self.doc.layers.len().min(MAX_VISIBLE_LAYERS);
        for row in 0..vis_layers {
            let l = &self.doc.layers[row];
            self.draw_pill(
                surf,
                layout::layer_vis_rect(row),
                if l.visible { "V" } else { "-" },
                l.visible,
                true,
                self.hover == Some(UiTarget::LayerVis(row)),
                p,
            );
            self.draw_pill(
                surf,
                layout::layer_lock_rect(row),
                if l.locked { "L" } else { "U" },
                l.locked,
                true,
                self.hover == Some(UiTarget::LayerLock(row)),
                p,
            );
            let rr = layout::layer_row_rect(row);
            let cnt = self.doc.layer_entity_count(&l.name);
            let lbl = format!("   {} ({})", l.name, cnt);
            self.draw_pill(
                surf,
                rr,
                &lbl,
                self.doc.active_layer == row,
                true,
                self.hover == Some(UiTarget::LayerRow(row)),
                p,
            );
            let (r, g, b) = aci_to_rgb(l.aci_color);
            surf.fill_rounded_rect(Rect::from_xywh(rr.left + 5, rr.top + 6, 10, 12), 2, Color::rgb(r, g, b));
        }

        // Selected Entity / Measure Readout Box
        let ir = layout::selected_info_rect();
        surf.fill_rounded_rect(ir, 4, Color::rgb(15, 23, 42));
        surf.draw_rounded_outline(ir, 4, c(p.line));
        let (s1, s2) = self.doc.selected_summary();
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, ir.left + 6, ir.top + 6, &s1, Color::rgb(226, 232, 240), ir);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, ir.left + 6, ir.top + 25, &s2, Color::rgb(148, 163, 184), ir);
        let s3 = format!(
            "OSNAP:{}  ORTHO:{}  Grid:{:.0}mm",
            if self.doc.osnap.enabled { "ON" } else { "OFF" },
            if self.doc.ortho { "ON" } else { "OFF" },
            self.doc.osnap.grid_step_mm
        );
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, ir.left + 6, ir.top + 46, &s3, Color::rgb(56, 189, 248), ir);

        self.draw_pill(
            surf,
            layout::clear_measure_rect(),
            if self.doc.tool == CadTool::Measure { "Clear Meas" } else { "Close Poly" },
            false,
            true,
            self.hover == Some(UiTarget::ClearMeasureOrClose),
            p,
        );
        let add_lbl = format!("+ {}", self.doc.tool.name());
        self.draw_pill(
            surf,
            layout::add_quick_entity_rect(),
            &add_lbl,
            false,
            true,
            self.hover == Some(UiTarget::AddQuickEntity),
            p,
        );

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 674, 414, "Text / Dimension Label:", c(p.muted), INSPECTOR_RECT);
        self.draw_textbox(
            surf,
            layout::text_input_rect(),
            &self.doc.text_input,
            "Enter CAD text...",
            self.doc.focus == FocusField::TextLabel,
            p,
        );

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 674, 466, "DXF File Path:", c(p.muted), INSPECTOR_RECT);
        self.draw_textbox(
            surf,
            layout::filename_quick_rect(),
            &self.doc.file_path,
            "/home/drawing.dxf",
            self.doc.focus == FocusField::Filename,
            p,
        );

        self.draw_pill(surf, layout::inspector_save_dxf_rect(), "Save DXF", false, true, self.hover == Some(UiTarget::InspectorSaveDxf), p);
        self.draw_pill(surf, layout::inspector_export_svg_rect(), "SVG", false, true, self.hover == Some(UiTarget::InspectorExportSvg), p);
        self.draw_pill(surf, layout::inspector_export_pdf_rect(), "PDF", false, true, self.hover == Some(UiTarget::InspectorExportPdf), p);

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 674, 551, "F8:Ortho F3:Snap +/-:Zoom", c(p.muted), INSPECTOR_RECT);
    }

    fn draw_inspector_files(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 674, 108, "DXF Path (/home):", c(p.text), INSPECTOR_RECT);
        self.draw_textbox(
            surf,
            layout::files_path_input_rect(),
            &self.doc.file_path,
            "/home/drawing.dxf",
            self.doc.focus == FocusField::Filename,
            p,
        );
        self.draw_pill(surf, layout::files_save_dxf_rect(), "Save DXF", false, true, self.hover == Some(UiTarget::FilesSaveDxf), p);
        self.draw_pill(surf, layout::files_load_dxf_rect(), "Load DXF", false, true, self.hover == Some(UiTarget::FilesLoadDxf), p);
        self.draw_pill(surf, layout::files_refresh_rect(), "Refresh", false, true, self.hover == Some(UiTarget::FilesRefresh), p);
        self.draw_pill(surf, layout::files_export_svg_rect(), "Export SVG", false, true, self.hover == Some(UiTarget::FilesExportSvg), p);
        self.draw_pill(surf, layout::files_export_pdf_rect(), "Export PDF", false, true, self.hover == Some(UiTarget::FilesExportPdf), p);

        let hdr = format!("/home/*.dxf ({})", self.doc.home_files.len());
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 674, 224, &hdr, c(p.muted), INSPECTOR_RECT);
        let vis = self.doc.home_files.len().min(MAX_VISIBLE_FILES);
        for row in 0..vis {
            let path = &self.doc.home_files[row];
            let name = path.rsplit('/').next().unwrap_or(path.as_str());
            self.draw_pill(
                surf,
                layout::file_row_rect(row),
                name,
                self.doc.file_path == *path,
                true,
                self.hover == Some(UiTarget::FileRow(row)),
                p,
            );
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
        let (text, ink) = if value.is_empty() {
            (placeholder, c(p.muted))
        } else {
            (value, c(p.text))
        };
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
            "Layer:{} | {} Ents | ({:.1}, {:.1} mm) | OSNAP:{} ORTHO:{} | {}",
            self.doc.active_layer_name(),
            self.doc.entities.len(),
            self.doc.cursor_world.x,
            self.doc.cursor_world.y,
            if self.doc.osnap.enabled { "ON" } else { "OFF" },
            if self.doc.ortho { "ON" } else { "OFF" },
            self.doc.status
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
            &line,
            c(p.text),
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
        "CADStudio Pro",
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
                        app.pan_drag = None;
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
                        SemanticLogger::new("cadstudio"),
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
                            e.ts_ms,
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
                    let _ = app_ref.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        app.draw(&mut client, &mut win);
                        last_win_pos = (win.x, win.y);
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
                                app.doc.layers.len().min(MAX_VISIBLE_LAYERS),
                                app.doc.home_files.len().min(MAX_VISIBLE_FILES),
                            );
                            match hit {
                                Some(UiTarget::Viewport) => {
                                    let wpt = app.s2w(p.x, p.y);
                                    redraw |= app.doc.handle_canvas_click(wpt);
                                    let st = app.doc.status.clone();
                                    app.doc.sem_log.log_human(
                                        now_ms(),
                                        semantic::NID_VIEWPORT,
                                        "canvas.click",
                                        app.doc.tool.name(),
                                        &st,
                                    );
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
                        } else if (p.buttons & (MK_MBUTTON | MK_RBUTTON)) != 0
                            && VIEWPORT_RECT.contains_point(p.x, p.y)
                        {
                            app.pan_drag = Some((p.x, p.y, app.doc.camera.center_x, app.doc.camera.center_y));
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else if let Some((sx0, sy0, cx0, cy0)) = app.pan_drag {
                            let s = app.doc.camera.px_per_mm.max(0.05);
                            app.doc.camera.center_x = cx0 - ((p.x - sx0) as f64) / s;
                            app.doc.camera.center_y = cy0 + ((p.y - sy0) as f64) / s;
                            redraw = true;
                        } else {
                            if VIEWPORT_RECT.contains_point(p.x, p.y) {
                                let raw = app.s2w(p.x, p.y);
                                app.doc.snap_world_point(raw);
                                redraw = true;
                            }
                            let nh = layout::hit_ui(
                                p.x,
                                p.y,
                                app.doc.inspector_tab,
                                app.doc.layers.len().min(MAX_VISIBLE_LAYERS),
                                app.doc.home_files.len().min(MAX_VISIBLE_FILES),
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
                        app.pan_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if VIEWPORT_RECT.contains_point(p.x, p.y) && p.wheel != 0 {
                            let anchor = app.s2w(p.x, p.y);
                            let factor = if p.wheel > 0 { 1.18 } else { 0.85 };
                            app.doc.camera.zoom_at(factor, anchor);
                            app.doc.status = format!("Zoom {}%", app.doc.camera.zoom_percent());
                            app.doc.sem_log.log_human(
                                now_ms(),
                                semantic::NID_VIEWPORT,
                                "wheel.zoom",
                                "camera",
                                &format!("{}%", app.doc.camera.zoom_percent()),
                            );
                            redraw = true;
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
