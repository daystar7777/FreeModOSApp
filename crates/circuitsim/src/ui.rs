//! CircuitSim — Native FreeModOS `uitk` bare-metal dark-PCB electronic circuit
//! and digital logic simulator renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for
//! 64 KiB stack safety, zero text overflow via `uitk::fonts::text_width`.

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
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK,
    VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP, WS_VISIBLE,
};

use crate::engine::CircuitDocument;
use crate::layout::{
    self, UiTarget, CANVAS_RECT, INSPECTOR_RECT, PARTS_RAIL_RECT, SCOPE_RECT, SCOPE_WAVE_RECT,
    STATUS_RECT, TELEMETRY_RECT, TOOLBAR_RECT, TRUTH_TABLE_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    fmt_mv, fmt_ohm, fmt_ua, fmt_uw, hex_char, seven_seg_mask, CompKind, Component, FocusField,
    PresetKind, ToolMode, LOGIC_THRESH_MV, SCOPE_HISTORY_LEN,
};
use crate::semantic;

const CLOCK_TICK_NS: u64 = 350_000_000; // 350 ms per simulation clock tick when running

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Measure UTF-8 text with `uitk::fonts::text_width` and truncate cleanly on char
/// boundaries with `...` so text NEVER overflows or clips its container.
fn fit_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let budget = max_w - ell_w;
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_text_centered(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    pad_x: i32,
    text: &str,
    ink: Color,
) {
    let max_w = (rect.width() - pad_x * 2).max(0);
    let fitted = fit_text_ellipsis(weight, px, text, max_w);
    if fitted.is_empty() {
        return;
    }
    let tw = fonts::text_width(weight, px, &fitted);
    let tx = rect.left + ((rect.width() - tw) / 2).max(pad_x);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, px, tx, ty, &fitted, ink, rect);
}

#[allow(clippy::too_many_arguments)]
fn draw_text_left(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    pad_x: i32,
    y: i32,
    text: &str,
    ink: Color,
) {
    let max_w = (rect.width() - pad_x * 2).max(0);
    let fitted = fit_text_ellipsis(weight, px, text, max_w);
    if fitted.is_empty() {
        return;
    }
    fonts::draw_text(surf, font, weight, px, rect.left + pad_x, y, &fitted, ink, rect);
}

// ============================================================================
// Pure-Integer Vector Drawing Primitives on `SurfaceMut`
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn draw_line_thick(
    surf: &mut SurfaceMut<'_>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    thick: i32,
    color: Color,
    clip: Rect,
) {
    let mut cx = x0;
    let mut cy = y0;
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let half = thick / 2;
    let mut guard = 0;
    loop {
        let dot = Rect::from_xywh(cx - half, cy - half, thick, thick).intersect(clip);
        if !dot.is_empty() {
            surf.fill_rect(dot, color);
        }
        if cx == x1 && cy == y1 || guard > 2048 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            err += dx;
            cy += sy;
        }
        guard += 1;
    }
}

fn fill_circle_alpha(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    r: i32,
    color: Color,
    alpha: u8,
    clip: Rect,
) {
    let r2 = r * r;
    for dy in -r..=r {
        let py = cy + dy;
        if py < clip.top || py >= clip.bottom {
            continue;
        }
        for dx in -r..=r {
            let px = cx + dx;
            if px < clip.left || px >= clip.right {
                continue;
            }
            if dx * dx + dy * dy <= r2 {
                surf.blend_pixel(px, py, color, alpha);
            }
        }
    }
}

fn stroke_circle(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    r: i32,
    thick: i32,
    color: Color,
    clip: Rect,
) {
    let r_out2 = r * r;
    let r_in = (r - thick).max(0);
    let r_in2 = r_in * r_in;
    for dy in -r..=r {
        let py = cy + dy;
        if py < clip.top || py >= clip.bottom {
            continue;
        }
        for dx in -r..=r {
            let px = cx + dx;
            if px < clip.left || px >= clip.right {
                continue;
            }
            let d2 = dx * dx + dy * dy;
            if d2 <= r_out2 && d2 >= r_in2 {
                surf.put_rgb(px, py, color);
            }
        }
    }
}

fn fill_triangle(surf: &mut SurfaceMut<'_>, pts: [(i32, i32); 3], color: Color, clip: Rect) {
    let min_x = pts[0].0.min(pts[1].0).min(pts[2].0).max(clip.left);
    let max_x = pts[0].0.max(pts[1].0).max(pts[2].0).min(clip.right - 1);
    let min_y = pts[0].1.min(pts[1].1).min(pts[2].1).max(clip.top);
    let max_y = pts[0].1.max(pts[1].1).max(pts[2].1).min(clip.bottom - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let edge = |ax: i32, ay: i32, bx: i32, by: i32, cx: i32, cy: i32| -> i64 {
        (cx - ax) as i64 * (by - ay) as i64 - (cy - ay) as i64 * (bx - ax) as i64
    };
    let area = edge(pts[0].0, pts[0].1, pts[1].0, pts[1].1, pts[2].0, pts[2].1);
    if area == 0 {
        return;
    }
    let sign = if area > 0 { 1 } else { -1 };
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let w0 = edge(pts[1].0, pts[1].1, pts[2].0, pts[2].1, x, y) * sign;
            let w1 = edge(pts[2].0, pts[2].1, pts[0].0, pts[0].1, x, y) * sign;
            let w2 = edge(pts[0].0, pts[0].1, pts[1].0, pts[1].1, x, y) * sign;
            if w0 >= 0 && w1 >= 0 && w2 >= 0 {
                surf.put_rgb(x, y, color);
            }
        }
    }
}

// ============================================================================
// CircuitSim Application State (`Box::new(App::new())`)
// ============================================================================

pub struct App {
    doc: CircuitDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    next_tick_ns: u64,
    pulse_phase: i32,
    semantic_hash: u64,
}

impl App {
    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    pub fn new() -> Self {
        let now = syscall::clock_ns();
        let mut doc = CircuitDocument::new();
        doc.sem_log.record(
            now / 1_000_000,
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "circuitsim",
            &format!(
                "preset={} parts={} wires={}",
                doc.preset.code(),
                doc.components.len(),
                doc.wires.len()
            ),
        );
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            next_tick_ns: now.saturating_add(CLOCK_TICK_NS),
            pulse_phase: 0,
            semantic_hash: 0,
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            Self::now_ms(),
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "circuitsim",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn target_log_info(target: UiTarget) -> (u32, &'static str, &'static str) {
        match target {
            UiTarget::Preset(i) => (semantic::NID_PRESET_BASE + i as u32, "preset", "toolbar"),
            UiTarget::RunPause => (semantic::NID_RUN_PAUSE, "run_pause", "sim"),
            UiTarget::StepClock => (semantic::NID_STEP_CLOCK, "step_clock", "sim"),
            UiTarget::ResetPreset => (semantic::NID_RESET_PRESET, "reset", "preset"),
            UiTarget::WireMode => (semantic::NID_WIRE_MODE, "wire_mode", "tool"),
            UiTarget::RotateComp => (semantic::NID_ROTATE_COMP, "rotate", "comp"),
            UiTarget::DeleteComp => (semantic::NID_DELETE_COMP, "delete", "comp"),
            UiTarget::Undo => (semantic::NID_UNDO, "undo", "schematic"),
            UiTarget::Redo => (semantic::NID_REDO, "redo", "schematic"),
            UiTarget::ExportCir => (semantic::NID_EXPORT_CIR, "export", "cir"),
            UiTarget::ExportSvg => (semantic::NID_EXPORT_SVG, "export", "svg"),
            UiTarget::ExportPng => (semantic::NID_EXPORT_PNG, "export", "png"),
            UiTarget::ExportPdf => (semantic::NID_EXPORT_PDF, "export", "pdf"),
            UiTarget::SaveProj => (semantic::NID_SAVE_PROJ, "save", "project"),
            UiTarget::LoadProj => (semantic::NID_LOAD_PROJ, "load", "project"),
            UiTarget::Part(i) => (semantic::NID_PART_BASE + i as u32, "part", "palette"),
            UiTarget::SelectMode => (semantic::NID_SELECT_MODE, "tool", "select"),
            UiTarget::PlaceMode => (semantic::NID_PLACE_MODE, "tool", "place"),
            UiTarget::AddPartQuick => (semantic::NID_ADD_PART_QUICK, "place", "quick"),
            UiTarget::ToggleGrid => (semantic::NID_TOGGLE_GRID, "toggle", "grid"),
            UiTarget::ToggleProbes => (semantic::NID_TOGGLE_PROBES, "toggle", "probes"),
            UiTarget::QuickInput(i) => (semantic::NID_QUICK_INPUT_BASE + i as u32, "toggle", "input"),
            UiTarget::ScopeTick => (semantic::NID_SCOPE_TICK, "scope", "tick"),
            UiTarget::ScopeClear => (semantic::NID_SCOPE_CLEAR, "scope", "clear"),
            UiTarget::ScopeCycle => (semantic::NID_SCOPE_CYCLE, "scope", "cycle"),
            UiTarget::PrevComp => (semantic::NID_PREV_COMP, "select", "prev_comp"),
            UiTarget::NextComp => (semantic::NID_NEXT_COMP, "select", "next_comp"),
            UiTarget::ToggleCompState => (semantic::NID_TOGGLE_COMP, "toggle", "comp"),
            UiTarget::ParamDec => (semantic::NID_PARAM_DEC, "adjust", "param_dec"),
            UiTarget::ParamNominal => (semantic::NID_PARAM_NOMINAL, "adjust", "param_nominal"),
            UiTarget::ParamInc => (semantic::NID_PARAM_INC, "adjust", "param_inc"),
            UiTarget::NudgeLeft => (semantic::NID_NUDGE_LEFT, "move", "left"),
            UiTarget::NudgeRight => (semantic::NID_NUDGE_RIGHT, "move", "right"),
            UiTarget::NudgeUp => (semantic::NID_NUDGE_UP, "move", "up"),
            UiTarget::NudgeDown => (semantic::NID_NUDGE_DOWN, "move", "down"),
            UiTarget::WireNext => (semantic::NID_WIRE_NEXT, "wire", "next"),
            UiTarget::PrevWire => (semantic::NID_PREV_WIRE, "select", "prev_wire"),
            UiTarget::NextWire => (semantic::NID_NEXT_WIRE, "select", "next_wire"),
            UiTarget::DeleteWire => (semantic::NID_DEL_WIRE, "delete", "wire"),
            UiTarget::PathInput => (semantic::NID_PATH_INPUT, "focus", "path"),
            UiTarget::NewBlank => (semantic::NID_NEW_BLANK, "clear", "board"),
            UiTarget::ExportAll => (semantic::NID_EXPORT_ALL, "export", "all"),
            UiTarget::Canvas => (semantic::NID_CANVAS, "click", "canvas"),
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y) {
            Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(UiTarget::Canvas) => match self.doc.tool {
                ToolMode::Place | ToolMode::Wire => CURSOR_CROSS,
                ToolMode::Select => {
                    let (cx, cy) = layout::window_to_canvas(x, y);
                    if layout::hit_component(&self.doc.components, cx, cy).is_some() {
                        CURSOR_HAND
                    } else {
                        CURSOR_ARROW
                    }
                }
            },
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        if target != UiTarget::PathInput {
            self.doc.focus = FocusField::None;
        }
        match target {
            UiTarget::Preset(i) => self.doc.load_preset(PresetKind::from_index(i)),
            UiTarget::RunPause => {
                self.doc.toggle_running();
                self.next_tick_ns = syscall::clock_ns().saturating_add(CLOCK_TICK_NS);
            }
            UiTarget::StepClock | UiTarget::ScopeTick => {
                self.doc.step_clock();
                self.pulse_phase = (self.pulse_phase + 4) % 16;
            }
            UiTarget::ResetPreset => {
                let p = self.doc.preset;
                self.doc.load_preset(p);
            }
            UiTarget::WireMode => {
                self.doc.tool = if self.doc.tool == ToolMode::Wire {
                    ToolMode::Select
                } else {
                    ToolMode::Wire
                };
                self.doc.pending_wire = None;
                self.doc.status = if self.doc.tool == ToolMode::Wire {
                    String::from("Wire mode ON — click output pin then input pin")
                } else {
                    String::from("Select mode")
                };
            }
            UiTarget::RotateComp => self.doc.rotate_selected(),
            UiTarget::DeleteComp => self.doc.delete_selected_comp(),
            UiTarget::Undo => {
                self.doc.undo();
            }
            UiTarget::Redo => {
                self.doc.redo();
            }
            UiTarget::ExportCir => {
                if let Err(e) = self.doc.export_spice_to_fs(&mut self.fs) {
                    self.doc.status = format!("SPICE export failed: {e}");
                }
            }
            UiTarget::ExportSvg => {
                if let Err(e) = self.doc.export_svg_to_fs(&mut self.fs) {
                    self.doc.status = format!("SVG export failed: {e}");
                }
            }
            UiTarget::ExportPng => {
                if let Err(e) = self.doc.export_png_to_fs(&mut self.fs) {
                    self.doc.status = format!("PNG export failed: {e}");
                }
            }
            UiTarget::ExportPdf => {
                if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                    self.doc.status = format!("PDF export failed: {e}");
                }
            }
            UiTarget::SaveProj => {
                if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
            }
            UiTarget::LoadProj => {
                if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
            }
            UiTarget::Part(i) => {
                let kind = CompKind::from_index(i);
                self.doc.place_kind = kind;
                self.doc.tool = ToolMode::Place;
                self.doc.pending_wire = None;
                self.doc.status = format!("Place {} — click canvas or Add to Grid", kind.full_name());
            }
            UiTarget::SelectMode => {
                self.doc.tool = ToolMode::Select;
                self.doc.pending_wire = None;
                self.doc.status = String::from("Select mode");
            }
            UiTarget::PlaceMode => {
                self.doc.tool = ToolMode::Place;
                self.doc.pending_wire = None;
                self.doc.status = format!("Place mode ({})", self.doc.place_kind.full_name());
            }
            UiTarget::AddPartQuick => {
                self.doc.place_part_quick();
            }
            UiTarget::ToggleGrid => {
                self.doc.show_grid = !self.doc.show_grid;
                self.doc.status = format!("PCB Grid {}", if self.doc.show_grid { "ON" } else { "OFF" });
            }
            UiTarget::ToggleProbes => {
                self.doc.show_probes = !self.doc.show_probes;
                self.doc.status = format!("Probes {}", if self.doc.show_probes { "ON" } else { "OFF" });
            }
            UiTarget::QuickInput(i) => self.doc.toggle_quick_input(i),
            UiTarget::ScopeClear => self.doc.clear_scope(),
            UiTarget::ScopeCycle => self.doc.cycle_test_vector(),
            UiTarget::PrevComp => self.doc.select_prev_comp(),
            UiTarget::NextComp => self.doc.select_next_comp(),
            UiTarget::ToggleCompState => self.doc.toggle_selected_state(),
            UiTarget::ParamDec => self.doc.adjust_selected_param(-1),
            UiTarget::ParamNominal => self.doc.set_selected_nominal(),
            UiTarget::ParamInc => self.doc.adjust_selected_param(1),
            UiTarget::NudgeLeft => self.doc.nudge_selected(-16, 0),
            UiTarget::NudgeRight => self.doc.nudge_selected(16, 0),
            UiTarget::NudgeUp => self.doc.nudge_selected(0, -16),
            UiTarget::NudgeDown => self.doc.nudge_selected(0, 16),
            UiTarget::WireNext => {
                self.doc.wire_selected_to_next();
            }
            UiTarget::PrevWire => self.doc.select_prev_wire(),
            UiTarget::NextWire => self.doc.select_next_wire(),
            UiTarget::DeleteWire => self.doc.delete_selected_wire(),
            UiTarget::PathInput => {
                self.doc.focus = FocusField::PathInput;
            }
            UiTarget::NewBlank => self.doc.new_blank_circuit(),
            UiTarget::ExportAll => {
                if let Err(e) = self.doc.export_all_to_fs(&mut self.fs) {
                    self.doc.status = format!("Export all failed: {e}");
                }
            }
            UiTarget::Canvas => {}
        }
        let (nid, verb, tgt) = Self::target_log_info(target);
        self.doc
            .sem_log
            .log_human(Self::now_ms(), nid, verb, tgt, &self.doc.status);
    }

    fn handle_key(&mut self, vk: u16, modifiers: u32) -> bool {
        let ctrl = (modifiers & MOD_CTRL) != 0;

        if self.doc.focus == FocusField::PathInput {
            if vk == VK_ESCAPE || vk == VK_RETURN {
                self.doc.focus = FocusField::None;
                self.doc.sem_log.log_human(
                    Self::now_ms(),
                    semantic::NID_PATH_INPUT,
                    "edit_done",
                    "path",
                    &self.doc.file_path,
                );
                return true;
            }
            if vk == VK_BACK {
                self.doc.file_path.pop();
                self.doc.sem_log.log_human(
                    Self::now_ms(),
                    semantic::NID_PATH_INPUT,
                    "edit",
                    "path",
                    &self.doc.file_path,
                );
                return true;
            }
            if let Some(ch) = vk_to_ascii(vk, modifiers) {
                if ch.is_ascii_graphic() && self.doc.file_path.len() < 72 {
                    self.doc.file_path.push(ch as char);
                    self.doc.sem_log.log_human(
                        Self::now_ms(),
                        semantic::NID_PATH_INPUT,
                        "edit",
                        "path",
                        &self.doc.file_path,
                    );
                    return true;
                }
            }
            return false;
        }

        if ctrl {
            if let Some(ch) = vk_to_ascii(vk, 0) {
                match ch.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        self.doc.sem_log.log_human(
                            Self::now_ms(),
                            semantic::NID_UNDO,
                            "shortcut",
                            "ctrl+z",
                            &self.doc.status,
                        );
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        self.doc.sem_log.log_human(
                            Self::now_ms(),
                            semantic::NID_REDO,
                            "shortcut",
                            "ctrl+y",
                            &self.doc.status,
                        );
                        return ok;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        self.doc.sem_log.log_human(
                            Self::now_ms(),
                            semantic::NID_SAVE_PROJ,
                            "shortcut",
                            "ctrl+s",
                            &self.doc.status,
                        );
                        return true;
                    }
                    _ => {}
                }
            }
        }

        match vk {
            VK_SPACE => {
                self.doc.toggle_running();
                self.next_tick_ns = syscall::clock_ns().saturating_add(CLOCK_TICK_NS);
                self.doc.sem_log.log_human(
                    Self::now_ms(),
                    semantic::NID_RUN_PAUSE,
                    "shortcut",
                    "space",
                    &self.doc.status,
                );
                return true;
            }
            VK_DELETE | VK_BACK => {
                self.doc.delete_selected_comp();
                self.doc.sem_log.log_human(
                    Self::now_ms(),
                    semantic::NID_DELETE_COMP,
                    "shortcut",
                    "del",
                    &self.doc.status,
                );
                return true;
            }
            VK_ESCAPE => {
                self.doc.tool = ToolMode::Select;
                self.doc.pending_wire = None;
                self.doc.focus = FocusField::None;
                self.doc.status = String::from("Select mode");
                self.doc.sem_log.log_human(
                    Self::now_ms(),
                    semantic::NID_SELECT_MODE,
                    "shortcut",
                    "esc",
                    &self.doc.status,
                );
                return true;
            }
            VK_LEFT => {
                self.doc.nudge_selected(-16, 0);
                self.doc.sem_log.log_human(
                    Self::now_ms(),
                    semantic::NID_NUDGE_LEFT,
                    "key_move",
                    "left",
                    &self.doc.status,
                );
                return true;
            }
            VK_RIGHT => {
                self.doc.nudge_selected(16, 0);
                self.doc.sem_log.log_human(
                    Self::now_ms(),
                    semantic::NID_NUDGE_RIGHT,
                    "key_move",
                    "right",
                    &self.doc.status,
                );
                return true;
            }
            VK_UP => {
                self.doc.nudge_selected(0, -16);
                self.doc.sem_log.log_human(
                    Self::now_ms(),
                    semantic::NID_NUDGE_UP,
                    "key_move",
                    "up",
                    &self.doc.status,
                );
                return true;
            }
            VK_DOWN => {
                self.doc.nudge_selected(0, 16);
                self.doc.sem_log.log_human(
                    Self::now_ms(),
                    semantic::NID_NUDGE_DOWN,
                    "key_move",
                    "down",
                    &self.doc.status,
                );
                return true;
            }
            _ => {}
        }

        if let Some(ch) = vk_to_ascii(vk, modifiers) {
            let handled = match ch.to_ascii_lowercase() {
                b'1' => { self.doc.load_preset(PresetKind::HalfAdder); true }
                b'2' => { self.doc.load_preset(PresetKind::FullAdder); true }
                b'3' => { self.doc.load_preset(PresetKind::SrNandLatch); true }
                b'4' => { self.doc.load_preset(PresetKind::LedDivider); true }
                b't' => {
                    self.doc.step_clock();
                    self.pulse_phase = (self.pulse_phase + 4) % 16;
                    true
                }
                b'w' => {
                    self.doc.tool = if self.doc.tool == ToolMode::Wire {
                        ToolMode::Select
                    } else {
                        ToolMode::Wire
                    };
                    self.doc.pending_wire = None;
                    true
                }
                b'r' => { self.doc.rotate_selected(); true }
                b'g' => { self.doc.show_grid = !self.doc.show_grid; true }
                b'v' => { self.doc.show_probes = !self.doc.show_probes; true }
                b'a' => { self.doc.toggle_quick_input(0); true }
                b'b' => { self.doc.toggle_quick_input(1); true }
                b'c' => { self.doc.cycle_test_vector(); true }
                b'+' | b'=' => { self.doc.adjust_selected_param(1); true }
                b'-' | b'_' => { self.doc.adjust_selected_param(-1); true }
                _ => false,
            };
            if handled {
                let kstr = format!("{}", ch as char);
                self.doc.sem_log.log_human(
                    Self::now_ms(),
                    semantic::NID_APP_CTL,
                    "shortcut",
                    &kstr,
                    &self.doc.status,
                );
                return true;
            }
        }
        false
    }

    // ========================================================================
    // Full Dark-Glass PCB Studio Renderer
    // ========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_pill_btn(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
        accent_rgb: u32,
    ) {
        let dt = desktop_theme();
        let p = dt.palette();
        let (bg, border, ink) = if !enabled {
            (c(p.inset), c(p.line), c(p.muted))
        } else if active {
            (c(accent_rgb), Color::rgb(167, 243, 208), Color::rgb(9, 17, 28))
        } else if hovered {
            (c(p.raised), c(p.accent), c(p.text))
        } else {
            (c(p.surface), c(p.line), c(p.text))
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let weight = if active { Weight::Bold } else { Weight::Regular };
        draw_text_centered(surf, &self.font, weight, 12, rect, 3, label, ink);
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, republish_sem: bool) {
        let dt = desktop_theme();
        let p = dt.palette();
        let mut surf = client.surface_mut(win);
        let bounds = surf.bounds();

        // Outer window frame
        widgets::draw_window_frame(&mut surf, &self.font, "CircuitSim", win.active, true);

        // Panel surfaces
        surf.fill_rect(TOOLBAR_RECT, c(p.raised));
        surf.fill_rect(Rect::from_xywh(0, TOOLBAR_RECT.bottom - 1, WIN_W, 1), c(p.line));

        surf.fill_rect(PARTS_RAIL_RECT, c(p.surface));
        surf.fill_rect(Rect::from_xywh(PARTS_RAIL_RECT.right - 1, PARTS_RAIL_RECT.top, 1, PARTS_RAIL_RECT.height()), c(p.line));

        surf.fill_rect(INSPECTOR_RECT, c(p.surface));
        surf.fill_rect(Rect::from_xywh(INSPECTOR_RECT.left, INSPECTOR_RECT.top, 1, INSPECTOR_RECT.height()), c(p.line));

        surf.fill_rect(SCOPE_RECT, c(p.inset));
        surf.fill_rect(Rect::from_xywh(0, SCOPE_RECT.top, SCOPE_RECT.width(), 1), c(p.line));

        surf.fill_rect(STATUS_RECT, c(p.raised));
        surf.fill_rect(Rect::from_xywh(0, STATUS_RECT.top, WIN_W, 1), c(p.line));

        // 1. Top Toolbar
        self.draw_toolbar(&mut surf);

        // 2. Left Component Palette & Quick Inputs Rail
        self.draw_parts_rail(&mut surf);

        // 3. Center Dark-PCB Schematic Canvas
        self.draw_schematic_canvas(&mut surf);

        // 4. Bottom 4-Channel Logic Timing / Scope Trace
        self.draw_scope_strip(&mut surf);

        // 5. Right Inspector, 7-Segment Display & Truth Table
        self.draw_inspector(&mut surf);

        // 6. Status Bar
        self.draw_status_bar(&mut surf, bounds);

        drop(surf);
        let _ = client.commit_full(win);
        if republish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>) {
        let dt = desktop_theme();
        let p = dt.palette();
        let accent = 0x34_D3_99; // Emerald circuit accent
        let sky = p.accent;

        for (i, preset) in PresetKind::ALL.iter().copied().enumerate() {
            self.draw_pill_btn(
                surf,
                layout::preset_rect(i),
                preset.short_label(),
                self.doc.preset == preset,
                true,
                self.hover == Some(UiTarget::Preset(i)),
                sky,
            );
        }

        // Dividers
        for &dx in &[215, 387, 621] {
            surf.fill_rect(Rect::from_xywh(dx, 39, 1, 22), c(p.line));
        }

        let run_lbl = if self.doc.running { "Pause" } else { "Run" };
        self.draw_pill_btn(
            surf,
            layout::run_pause_rect(),
            run_lbl,
            self.doc.running,
            true,
            self.hover == Some(UiTarget::RunPause),
            accent,
        );
        self.draw_pill_btn(
            surf,
            layout::step_clock_rect(),
            "Step",
            false,
            true,
            self.hover == Some(UiTarget::StepClock),
            accent,
        );
        self.draw_pill_btn(
            surf,
            layout::reset_preset_rect(),
            "Reset",
            false,
            true,
            self.hover == Some(UiTarget::ResetPreset),
            sky,
        );

        self.draw_pill_btn(
            surf,
            layout::wire_mode_rect(),
            "Wire",
            self.doc.tool == ToolMode::Wire,
            true,
            self.hover == Some(UiTarget::WireMode),
            0xFB_BF_24,
        );
        self.draw_pill_btn(
            surf,
            layout::rotate_comp_rect(),
            "Rot",
            false,
            self.doc.selected_comp.is_some(),
            self.hover == Some(UiTarget::RotateComp),
            sky,
        );
        self.draw_pill_btn(
            surf,
            layout::delete_comp_rect(),
            "Del",
            false,
            self.doc.selected_comp.is_some(),
            self.hover == Some(UiTarget::DeleteComp),
            0xFB_71_85,
        );
        self.draw_pill_btn(
            surf,
            layout::undo_rect(),
            "Undo",
            false,
            self.doc.can_undo(),
            self.hover == Some(UiTarget::Undo),
            sky,
        );
        self.draw_pill_btn(
            surf,
            layout::redo_rect(),
            "Redo",
            false,
            self.doc.can_redo(),
            self.hover == Some(UiTarget::Redo),
            sky,
        );

        self.draw_pill_btn(surf, layout::export_cir_rect(), "CIR", false, true, self.hover == Some(UiTarget::ExportCir), accent);
        self.draw_pill_btn(surf, layout::export_svg_rect(), "SVG", false, true, self.hover == Some(UiTarget::ExportSvg), accent);
        self.draw_pill_btn(surf, layout::export_png_rect(), "PNG", false, true, self.hover == Some(UiTarget::ExportPng), accent);
        self.draw_pill_btn(surf, layout::export_pdf_rect(), "PDF", false, true, self.hover == Some(UiTarget::ExportPdf), accent);
        self.draw_pill_btn(surf, layout::save_proj_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), sky);
        self.draw_pill_btn(surf, layout::load_proj_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), sky);
    }

    fn draw_parts_rail(&self, surf: &mut SurfaceMut<'_>) {
        let dt = desktop_theme();
        let p = dt.palette();
        let hdr = Rect::from_xywh(6, 71, 96, 16);
        draw_text_left(surf, &self.font, Weight::Bold, 12, hdr, 2, 71, "PARTS (10)", c(p.muted));

        for (i, kind) in CompKind::ALL.iter().copied().enumerate() {
            let active = self.doc.place_kind == kind && self.doc.tool == ToolMode::Place;
            let sel_accent = if self.doc.place_kind == kind { 0x38_BD_F8 } else { p.accent };
            let is_hl = active || self.doc.place_kind == kind;
            self.draw_pill_btn(
                surf,
                layout::part_rect(i),
                kind.short_label(),
                is_hl,
                true,
                self.hover == Some(UiTarget::Part(i)),
                sel_accent,
            );
        }

        surf.fill_rect(Rect::from_xywh(6, 234, 96, 1), c(p.line));

        self.draw_pill_btn(
            surf,
            layout::select_mode_rect(),
            "Sel",
            self.doc.tool == ToolMode::Select,
            true,
            self.hover == Some(UiTarget::SelectMode),
            0x34_D3_99,
        );
        self.draw_pill_btn(
            surf,
            layout::place_mode_rect(),
            "Drop",
            self.doc.tool == ToolMode::Place,
            true,
            self.hover == Some(UiTarget::PlaceMode),
            0xFB_BF_24,
        );
        let add_lbl = format!("+ {}", self.doc.place_kind.short_label());
        self.draw_pill_btn(
            surf,
            layout::add_part_quick_rect(),
            &add_lbl,
            false,
            true,
            self.hover == Some(UiTarget::AddPartQuick),
            0x38_BD_F8,
        );
        self.draw_pill_btn(
            surf,
            layout::toggle_grid_rect(),
            "Grid",
            self.doc.show_grid,
            true,
            self.hover == Some(UiTarget::ToggleGrid),
            0x38_BD_F8,
        );
        self.draw_pill_btn(
            surf,
            layout::toggle_probes_rect(),
            "V/I",
            self.doc.show_probes,
            true,
            self.hover == Some(UiTarget::ToggleProbes),
            0x34_D3_99,
        );

        surf.fill_rect(Rect::from_xywh(6, 326, 96, 1), c(p.line));
        let ihdr = Rect::from_xywh(6, 329, 96, 15);
        draw_text_left(surf, &self.font, Weight::Bold, 12, ihdr, 2, 329, "SWITCHES", c(p.muted));

        let input_ids = self.doc.input_ids();
        for i in 0..3 {
            let r = layout::quick_input_rect(i);
            if let Some(&cid) = input_ids.get(i) {
                if let Some(comp) = self.doc.components.iter().find(|c| c.id == cid) {
                    let lbl = format!("{} = {}", comp.label, if comp.switch_on { "1" } else { "0" });
                    self.draw_pill_btn(
                        surf,
                        r,
                        &lbl,
                        comp.switch_on,
                        true,
                        self.hover == Some(UiTarget::QuickInput(i)),
                        0x34_D3_99,
                    );
                    continue;
                }
            }
            let lbl = if i == 2 { "Step Tick" } else { "Sample +1" };
            self.draw_pill_btn(
                surf,
                r,
                lbl,
                false,
                true,
                self.hover == Some(UiTarget::QuickInput(i)),
                0x38_BD_F8,
            );
        }
    }

    fn draw_schematic_canvas(&self, surf: &mut SurfaceMut<'_>) {
        let clip = CANVAS_RECT;
        // Deep dark emerald-tinted PCB substrate
        surf.fill_rect(clip, Color::rgb(10, 17, 30));

        // 16px PCB micro-dot grid
        if self.doc.show_grid {
            let minor = Color::rgb(24, 42, 64);
            let major = Color::rgb(36, 68, 92);
            let mut y = clip.top + 16;
            let mut row = 1;
            while y < clip.bottom {
                let mut x = clip.left + 16;
                let mut col = 1;
                while x < clip.right {
                    let dot_c = if row % 4 == 0 && col % 4 == 0 { major } else { minor };
                    surf.put_rgb(x, y, dot_c);
                    if row % 4 == 0 && col % 4 == 0 {
                        surf.put_rgb(x + 1, y, dot_c);
                    }
                    x += 16;
                    col += 1;
                }
                y += 16;
                row += 1;
            }
        }

        // Top translucent schematic HUD banner
        let hud = Rect::from_xywh(clip.left, clip.top, clip.width(), 24);
        surf.fill_rect_alpha(hud, Color::rgb(15, 26, 44), 220);
        surf.fill_rect(Rect::from_xywh(clip.left, hud.bottom - 1, clip.width(), 1), Color::rgb(30, 52, 78));
        let state_tag = if self.doc.running { "RUN" } else { "PAUSED" };
        let hud_text = format!(
            "{}  |  VCC={}  I={}  P={}  [{}]",
            self.doc.title,
            fmt_mv(self.doc.telemetry.vcc_mv),
            fmt_ua(self.doc.telemetry.total_current_ua),
            fmt_uw(self.doc.telemetry.total_power_uw),
            state_tag
        );
        draw_text_left(surf, &self.font, Weight::Bold, 12, hud, 8, hud.top + 4, &hud_text, Color::rgb(203, 224, 245));

        // 1. Orthogonal copper traces (wires)
        let ox = clip.left;
        let oy = clip.top;
        for wire in &self.doc.wires {
            let pts = layout::route_wire_points(wire, &self.doc.components);
            if pts.len() < 2 {
                continue;
            }
            let is_sel = self.doc.selected_wire == Some(wire.id);
            let high = wire.voltage_mv >= LOGIC_THRESH_MV;
            let mid = wire.voltage_mv >= 500 && !high;
            let base_col = if high {
                Color::rgb(34, 211, 153) // Bright emerald HIGH
            } else if mid {
                Color::rgb(56, 189, 248) // Cyan analog
            } else {
                Color::rgb(71, 85, 105) // Slate LOW
            };
            let glow_col = if high {
                Color::rgb(16, 185, 129)
            } else if mid {
                Color::rgb(14, 165, 233)
            } else {
                Color::rgb(51, 65, 85)
            };

            for seg in pts.windows(2) {
                let (x0, y0) = (ox + seg[0].0, oy + seg[0].1);
                let (x1, y1) = (ox + seg[1].0, oy + seg[1].1);
                if high || is_sel {
                    draw_line_thick(surf, x0, y0, x1, y1, 5, if is_sel { Color::rgb(251, 191, 36) } else { glow_col }, clip);
                }
                draw_line_thick(surf, x0, y0, x1, y1, 3, base_col, clip);
                // Crisp inner signal core / current pulse markers on energized traces
                if high || mid {
                    draw_line_thick(surf, x0, y0, x1, y1, 1, Color::rgb(209, 250, 229), clip);
                    let len = (x1 - x0).abs() + (y1 - y0).abs();
                    if len >= 24 {
                        let mut d = (self.pulse_phase % 16) + 8;
                        while d < len - 6 {
                            let px = x0 + ((x1 - x0) * d) / len;
                            let py = y0 + ((y1 - y0) * d) / len;
                            surf.fill_circle(px, py, 2, Color::rgb(236, 253, 245), clip);
                            d += 24;
                        }
                    }
                }
            }
            // Solder pads at terminals and bends
            for &(px, py) in &pts {
                surf.fill_circle(ox + px, oy + py, 3, base_col, clip);
            }
        }

        // 2. Electronic & Digital Logic Components
        for comp in &self.doc.components {
            self.draw_component(surf, comp, ox, oy, clip);
        }

        // 3. Pending Wire Indicator
        if let Some(pw) = self.doc.pending_wire {
            if let Some(fc) = self.doc.components.iter().find(|c| c.id == pw.from_comp) {
                if let Some((px, py)) = fc.pin_pos(pw.from_pin) {
                    stroke_circle(surf, ox + px, oy + py, 7, 2, Color::rgb(251, 191, 36), clip);
                }
            }
        }
    }

    fn draw_component(
        &self,
        surf: &mut SurfaceMut<'_>,
        comp: &Component,
        ox: i32,
        oy: i32,
        clip: Rect,
    ) {
        let is_sel = self.doc.selected_comp == Some(comp.id);
        let (bx0, by0, bw, bh) = comp.body_bounds();
        let rect = Rect::from_xywh(ox + bx0, oy + by0, bw, bh);
        let cx = ox + comp.x;
        let cy = oy + comp.y;

        // Selection highlight halo
        if is_sel {
            let hl = Rect::from_xywh(rect.left - 3, rect.top - 3, rect.width() + 6, rect.height() + 6);
            surf.draw_rounded_outline(hl, 7, Color::rgb(251, 191, 36));
        }

        match comp.kind {
            CompKind::Switch => {
                let (bg, bd, pill_bg) = if comp.switch_on {
                    (Color::rgb(12, 54, 42), Color::rgb(52, 211, 153), Color::rgb(16, 185, 129))
                } else {
                    (Color::rgb(24, 34, 52), Color::rgb(100, 116, 139), Color::rgb(51, 65, 85))
                };
                surf.fill_rounded_rect(rect, 6, bg);
                surf.draw_rounded_outline(rect, 6, bd);
                // Toggle indicator dot
                let knob_x = if comp.switch_on { rect.right - 12 } else { rect.left + 12 };
                surf.fill_circle(knob_x, cy, 5, pill_bg, clip);
                let lbl = format!("{}={}", comp.label, if comp.switch_on { "1" } else { "0" });
                let txt_r = if comp.switch_on {
                    Rect::from_xywh(rect.left + 3, rect.top, rect.width() - 18, rect.height())
                } else {
                    Rect::from_xywh(rect.left + 16, rect.top, rect.width() - 18, rect.height())
                };
                draw_text_centered(surf, &self.font, Weight::Bold, 12, txt_r, 1, &lbl, Color::rgb(248, 250, 252));
                if self.doc.show_probes {
                    self.draw_probe_pill(surf, cx, rect.bottom + 10, &fmt_mv(comp.output_mv()), comp.switch_on, clip);
                }
            }
            CompKind::Clock => {
                let bd = if comp.switch_on { Color::rgb(52, 211, 153) } else { Color::rgb(56, 189, 248) };
                surf.fill_rounded_rect(rect, 6, Color::rgb(18, 30, 52));
                surf.draw_rounded_outline(rect, 6, bd);
                // Mini square-wave glyph
                draw_line_thick(surf, rect.left + 6, cy + 5, rect.left + 11, cy + 5, 2, bd, clip);
                draw_line_thick(surf, rect.left + 11, cy + 5, rect.left + 11, cy - 5, 2, bd, clip);
                draw_line_thick(surf, rect.left + 11, cy - 5, rect.left + 17, cy - 5, 2, bd, clip);
                draw_line_thick(surf, rect.left + 17, cy - 5, rect.left + 17, cy + 5, 2, bd, clip);
                let txt_r = Rect::from_xywh(rect.left + 20, rect.top, rect.width() - 22, rect.height());
                let lbl = format!("{}", if comp.switch_on { "1" } else { "0" });
                draw_text_centered(surf, &self.font, Weight::Bold, 12, txt_r, 1, &lbl, Color::rgb(241, 245, 249));
                let top_r = Rect::from_xywh(cx - 26, rect.top - 16, 52, 14);
                draw_text_centered(surf, &self.font, Weight::Regular, 12, top_r, 1, &comp.label, Color::rgb(148, 163, 184));
            }
            CompKind::DcSource => {
                surf.fill_circle(cx, cy, 18, Color::rgb(19, 36, 72), clip);
                stroke_circle(surf, cx, cy, 18, 2, Color::rgb(56, 189, 248), clip);
                let r_lbl = Rect::from_xywh(cx - 20, cy - 8, 40, 16);
                draw_text_centered(surf, &self.font, Weight::Bold, 12, r_lbl, 0, "+DC", Color::rgb(224, 242, 254));
                let top_r = Rect::from_xywh(cx - 32, cy - 34, 64, 15);
                draw_text_centered(surf, &self.font, Weight::Bold, 12, top_r, 1, &comp.label, Color::rgb(148, 163, 184));
                if self.doc.show_probes {
                    self.draw_probe_pill(surf, cx, cy + 28, &fmt_mv(comp.voltage_mv), true, clip);
                }
            }
            CompKind::Resistor => {
                let energized = comp.current_ua > 0;
                let col = if energized { Color::rgb(251, 191, 36) } else { Color::rgb(148, 163, 184) };
                if comp.rot % 2 == 1 {
                    // Vertical zigzag
                    let pts = [
                        (cx, cy - 30), (cx, cy - 18), (cx - 7, cy - 12), (cx + 7, cy - 4),
                        (cx - 7, cy + 4), (cx + 7, cy + 12), (cx, cy + 18), (cx, cy + 30),
                    ];
                    for seg in pts.windows(2) {
                        draw_line_thick(surf, seg[0].0, seg[0].1, seg[1].0, seg[1].1, 2, col, clip);
                    }
                    if comp.to_gnd {
                        self.draw_gnd_symbol(surf, cx, cy + 30, clip);
                    }
                    let lr = Rect::from_xywh(cx + 12, cy - 16, 68, 16);
                    let lbl = format!("{} {}", comp.label, fmt_ohm(comp.resistance_ohm));
                    draw_text_left(surf, &self.font, Weight::Bold, 12, lr, 0, cy - 16, &lbl, Color::rgb(253, 230, 138));
                    if self.doc.show_probes && energized {
                        let pr = Rect::from_xywh(cx + 12, cy + 1, 76, 16);
                        let info = format!("{} {}", fmt_ua(comp.current_ua), fmt_uw(comp.power_uw));
                        draw_text_left(surf, &self.font, Weight::Regular, 12, pr, 0, cy + 1, &info, Color::rgb(56, 189, 248));
                    }
                } else {
                    // Horizontal zigzag
                    let pts = [
                        (cx - 30, cy), (cx - 18, cy), (cx - 12, cy - 7), (cx - 4, cy + 7),
                        (cx + 4, cy - 7), (cx + 12, cy + 7), (cx + 18, cy), (cx + 30, cy),
                    ];
                    for seg in pts.windows(2) {
                        draw_line_thick(surf, seg[0].0, seg[0].1, seg[1].0, seg[1].1, 2, col, clip);
                    }
                    if comp.to_gnd {
                        self.draw_gnd_symbol(surf, cx + 30, cy + 8, clip);
                    }
                    let top_r = Rect::from_xywh(cx - 38, cy - 26, 76, 16);
                    let lbl = format!("{} {}", comp.label, fmt_ohm(comp.resistance_ohm));
                    draw_text_centered(surf, &self.font, Weight::Bold, 12, top_r, 1, &lbl, Color::rgb(253, 230, 138));
                    if self.doc.show_probes && energized {
                        self.draw_probe_pill(surf, cx, cy + 18, &fmt_uw(comp.power_uw), true, clip);
                    }
                }
            }
            CompKind::Led => {
                let (lit_rgb, glow_rgb, dim_rgb, _) = comp.led_color.palette();
                let lit_c = c(lit_rgb);
                let glow_c = c(glow_rgb);
                let dim_c = c(dim_rgb);

                // Lead from anode pin into LED dome + cathode to GND
                draw_line_thick(surf, cx - 24, cy, cx - 12, cy, 2, if comp.led_lit { lit_c } else { Color::rgb(100, 116, 139) }, clip);
                draw_line_thick(surf, cx + 12, cy, cx + 22, cy, 2, Color::rgb(100, 116, 139), clip);
                draw_line_thick(surf, cx + 22, cy, cx + 22, cy + 12, 2, Color::rgb(100, 116, 139), clip);
                self.draw_gnd_symbol(surf, cx + 22, cy + 12, clip);

                // Glowing halo when forward-biased
                if comp.led_lit {
                    fill_circle_alpha(surf, cx, cy, 25, glow_c, 36, clip);
                    fill_circle_alpha(surf, cx, cy, 18, lit_c, 78, clip);
                    surf.fill_circle(cx, cy, 12, lit_c, clip);
                    surf.fill_circle(cx - 3, cy - 3, 4, Color::rgb(255, 255, 255), clip);
                } else {
                    surf.fill_circle(cx, cy, 12, dim_c, clip);
                }
                stroke_circle(surf, cx, cy, 12, 2, lit_c, clip);

                // Label above & live V/I badge below
                let top_r = Rect::from_xywh(cx - 34, cy - 32, 68, 16);
                let lbl_c = if comp.led_lit { lit_c } else { Color::rgb(203, 213, 225) };
                draw_text_centered(surf, &self.font, Weight::Bold, 12, top_r, 1, &comp.label, lbl_c);
                if self.doc.show_probes {
                    let info = if comp.led_lit {
                        format!("{} {}", fmt_mv(comp.drop_mv), fmt_ua(comp.current_ua))
                    } else {
                        String::from("0.0mA")
                    };
                    self.draw_probe_pill(surf, cx - 2, cy + 26, &info, comp.led_lit, clip);
                }
            }
            CompKind::And | CompKind::Or | CompKind::Xor | CompKind::Nand | CompKind::Not => {
                self.draw_logic_gate(surf, comp, rect, cx, cy, clip);
            }
        }

        // Draw pin terminal pads
        let wire_mode = self.doc.tool == ToolMode::Wire;
        for p in 0..comp.kind.pin_count() {
            if let Some((px, py)) = comp.pin_pos(p) {
                let high = comp.pin_mv[p] >= LOGIC_THRESH_MV;
                let pad_col = if wire_mode {
                    Color::rgb(251, 191, 36)
                } else if high {
                    Color::rgb(52, 211, 153)
                } else {
                    Color::rgb(148, 163, 184)
                };
                surf.fill_circle(ox + px, oy + py, if wire_mode { 4 } else { 3 }, pad_col, clip);
            }
        }
    }

    fn draw_logic_gate(
        &self,
        surf: &mut SurfaceMut<'_>,
        comp: &Component,
        rect: Rect,
        cx: i32,
        cy: i32,
        clip: Rect,
    ) {
        let fill = Color::rgb(20, 34, 58);
        let border = if comp.logic_out {
            Color::rgb(52, 211, 153)
        } else {
            Color::rgb(96, 165, 250)
        };

        if comp.kind == CompKind::Not {
            // Classic inverter triangle + output bubble
            let pts = [
                (rect.left + 6, rect.top + 2),
                (rect.left + 6, rect.bottom - 2),
                (rect.right - 10, cy),
            ];
            fill_triangle(surf, pts, fill, clip);
            draw_line_thick(surf, pts[0].0, pts[0].1, pts[1].0, pts[1].1, 2, border, clip);
            draw_line_thick(surf, pts[0].0, pts[0].1, pts[2].0, pts[2].1, 2, border, clip);
            draw_line_thick(surf, pts[1].0, pts[1].1, pts[2].0, pts[2].1, 2, border, clip);
            surf.fill_circle(rect.right - 5, cy, 4, Color::rgb(10, 17, 30), clip);
            stroke_circle(surf, rect.right - 5, cy, 4, 2, border, clip);
            let lr = Rect::from_xywh(cx - 24, rect.top - 16, 48, 15);
            draw_text_centered(surf, &self.font, Weight::Regular, 12, lr, 1, &comp.label, Color::rgb(148, 163, 184));
            return;
        }

        // Standard IEEE-styled body with rounded right front & XOR double-arc back
        let body = Rect::from_xywh(rect.left + 6, rect.top + 2, rect.width() - 14, rect.height() - 4);
        let radius = if matches!(comp.kind, CompKind::And | CompKind::Nand) { 14 } else { 10 };
        surf.fill_rounded_rect(body, radius, fill);
        surf.draw_rounded_outline(body, radius, border);

        if comp.kind == CompKind::Xor {
            // Secondary curved back line distinguishing XOR
            draw_line_thick(surf, rect.left + 2, rect.top + 6, rect.left + 2, rect.bottom - 6, 2, border, clip);
        }
        if comp.kind == CompKind::Nand {
            surf.fill_circle(body.right + 4, cy, 4, Color::rgb(10, 17, 30), clip);
            stroke_circle(surf, body.right + 4, cy, 4, 2, border, clip);
        }

        draw_text_centered(surf, &self.font, Weight::Bold, 12, body, 2, comp.kind.short_label(), Color::rgb(241, 245, 249));
        let top_r = Rect::from_xywh(cx - 32, rect.top - 16, 64, 15);
        draw_text_centered(surf, &self.font, Weight::Regular, 12, top_r, 1, &comp.label, Color::rgb(148, 163, 184));
        if self.doc.show_probes {
            self.draw_probe_pill(surf, cx, rect.bottom + 10, &fmt_mv(comp.output_mv()), comp.logic_out, clip);
        }
    }

    fn draw_gnd_symbol(&self, surf: &mut SurfaceMut<'_>, x: i32, y: i32, clip: Rect) {
        let col = Color::rgb(148, 163, 184);
        draw_line_thick(surf, x - 9, y, x + 9, y, 2, col, clip);
        draw_line_thick(surf, x - 6, y + 4, x + 6, y + 4, 2, col, clip);
        draw_line_thick(surf, x - 3, y + 8, x + 3, y + 8, 2, col, clip);
    }

    fn draw_probe_pill(&self, surf: &mut SurfaceMut<'_>, cx: i32, cy: i32, text: &str, active: bool, clip: Rect) {
        let tw = fonts::text_width(Weight::Regular, 12, text);
        let pw = (tw + 8).clamp(32, 98);
        let ph = 15;
        let x = (cx - pw / 2).clamp(clip.left + 2, clip.right - pw - 2);
        let y = (cy - ph / 2).clamp(clip.top + 26, clip.bottom - ph - 2);
        let r = Rect::from_xywh(x, y, pw, ph);
        surf.fill_rounded_rect_alpha(r, 3, Color::rgb(12, 22, 38), 215);
        let bd = if active { Color::rgb(34, 211, 153) } else { Color::rgb(71, 85, 105) };
        let ink = if active { Color::rgb(167, 243, 208) } else { Color::rgb(148, 163, 184) };
        surf.draw_rounded_outline(r, 3, bd);
        draw_text_centered(surf, &self.font, Weight::Regular, 12, r, 2, text, ink);
    }

    fn draw_scope_strip(&self, surf: &mut SurfaceMut<'_>) {
        let dt = desktop_theme();
        let p = dt.palette();
        let hdr = Rect::from_xywh(8, 427, 480, 18);
        let title = format!(
            "4-CH LOGIC ANALYZER / SCOPE  (32 Ticks | T={})",
            self.doc.tick_count
        );
        draw_text_left(surf, &self.font, Weight::Bold, 12, hdr, 0, 427, &title, Color::rgb(148, 197, 255));

        self.draw_pill_btn(surf, layout::scope_tick_rect(), "Tick", false, true, self.hover == Some(UiTarget::ScopeTick), 0x34_D3_99);
        self.draw_pill_btn(surf, layout::scope_clear_rect(), "Clr", false, true, self.hover == Some(UiTarget::ScopeClear), 0xFB_71_85);
        self.draw_pill_btn(surf, layout::scope_cycle_rect(), "Cyc", false, true, self.hover == Some(UiTarget::ScopeCycle), 0x38_BD_F8);

        // Dark scope screen
        surf.fill_rounded_rect(SCOPE_WAVE_RECT, 5, Color::rgb(7, 13, 23));
        surf.draw_rounded_outline(SCOPE_WAVE_RECT, 5, c(p.line));

        let wave_x0 = 84;
        let step_x = 17; // 32 * 17 = 544 px -> 84..628 inside SCOPE_WAVE_RECT (6..646)

        // Vertical tick gridlines every 4 ticks
        for t in (0..=SCOPE_HISTORY_LEN).step_by(4) {
            let gx = wave_x0 + (t as i32) * step_x;
            surf.fill_rect(
                Rect::from_xywh(gx, SCOPE_WAVE_RECT.top + 2, 1, SCOPE_WAVE_RECT.height() - 4),
                Color::rgb(20, 32, 50),
            );
        }

        for (ci, ch) in self.doc.scope.iter().take(4).enumerate() {
            let row_y = SCOPE_WAVE_RECT.top + 2 + (ci as i32) * 24;
            let row_h = 22;
            let ch_col = c(ch.color_rgb);

            // Channel label badge
            let badge = Rect::from_xywh(10, row_y + 2, 68, 18);
            surf.fill_rounded_rect(badge, 4, Color::rgb(15, 25, 42));
            surf.draw_rounded_outline(badge, 4, ch_col);
            let lbl = format!("{}={}", ch.name, if ch.latest_high() { "1" } else { "0" });
            draw_text_centered(surf, &self.font, Weight::Bold, 12, badge, 2, &lbl, ch_col);

            // Row baseline
            let y_low = row_y + row_h - 4;
            let y_high = row_y + 4;
            surf.fill_rect(Rect::from_xywh(wave_x0, y_low + 1, 32 * step_x, 1), Color::rgb(18, 28, 44));

            // Waveform trace
            let mut prev_y: Option<i32> = None;
            for (ti, &mv) in ch.samples_mv.iter().take(SCOPE_HISTORY_LEN).enumerate() {
                let x0 = wave_x0 + (ti as i32) * step_x;
                let x1 = x0 + step_x;
                let clamped = mv.clamp(0, 5_000);
                let y = y_low - ((clamped * (y_low - y_high) as i64) / 5_000) as i32;
                if clamped >= 500 {
                    surf.fill_rect_alpha(
                        Rect::from_xywh(x0, y, step_x, (y_low - y).max(1)),
                        ch_col,
                        32,
                    );
                }
                if let Some(py) = prev_y {
                    if py != y {
                        draw_line_thick(surf, x0, py, x0, y, 2, ch_col, SCOPE_WAVE_RECT);
                    }
                }
                draw_line_thick(surf, x0, y, x1, y, 2, ch_col, SCOPE_WAVE_RECT);
                prev_y = Some(y);
            }

            // Live right-edge indicator dot
            if let Some(ly) = prev_y {
                let end_x = wave_x0 + (ch.samples_mv.len().min(SCOPE_HISTORY_LEN) as i32) * step_x;
                surf.fill_circle(end_x.min(SCOPE_WAVE_RECT.right - 5), ly, 3, ch_col, SCOPE_WAVE_RECT);
            }
        }
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>) {
        let dt = desktop_theme();
        let p = dt.palette();
        let hdr = Rect::from_xywh(658, 70, 216, 16);
        draw_text_left(surf, &self.font, Weight::Bold, 12, hdr, 0, 70, "COMPONENT INSPECTOR", c(p.muted));

        let has_sel = self.doc.selected_comp.is_some();
        self.draw_pill_btn(surf, layout::prev_comp_rect(), "Prev", false, !self.doc.components.is_empty(), self.hover == Some(UiTarget::PrevComp), p.accent);
        self.draw_pill_btn(surf, layout::next_comp_rect(), "Next", false, !self.doc.components.is_empty(), self.hover == Some(UiTarget::NextComp), p.accent);
        let tog_lbl = match self.doc.selected_component() {
            Some(c) if matches!(c.kind, CompKind::Switch | CompKind::Clock) => {
                if c.switch_on { "Flip -> 0" } else { "Flip -> 1" }
            }
            Some(c) if c.kind == CompKind::Led => "LED Color",
            Some(c) if c.kind == CompKind::Resistor => "Toggle GND",
            _ => "Rotate 90",
        };
        self.draw_pill_btn(surf, layout::toggle_comp_state_rect(), tog_lbl, false, has_sel, self.hover == Some(UiTarget::ToggleCompState), 0x34_D3_99);

        // Selected component live summary card
        let card = layout::comp_summary_rect();
        surf.fill_rounded_rect(card, 5, c(p.inset));
        surf.draw_rounded_outline(card, 5, c(p.line));
        if let Some(comp) = self.doc.selected_component() {
            let l1 = format!("{}: {}", comp.label, comp.kind.full_name());
            let l2 = format!("V={}  I={}  P={}", fmt_mv(comp.output_mv()), fmt_ua(comp.current_ua), fmt_uw(comp.power_uw));
            let l3 = match comp.kind {
                CompKind::Resistor => format!("R={}  Drop={}  GND={}", fmt_ohm(comp.resistance_ohm), fmt_mv(comp.drop_mv), if comp.to_gnd { "Y" } else { "N" }),
                CompKind::DcSource => format!("Supply={}  Pos=({},{})", fmt_mv(comp.voltage_mv), comp.x, comp.y),
                CompKind::Led => format!("{} LED: {} (Vf=2.00V)", comp.led_color.name(), if comp.led_lit { "LIT" } else { "OFF" }),
                _ => format!("State={}  Rot={}deg", if comp.is_high() { "HIGH (1)" } else { "LOW (0)" }, (comp.rot as i32) * 90),
            };
            draw_text_left(surf, &self.font, Weight::Bold, 12, card, 6, card.top + 3, &l1, Color::rgb(241, 245, 249));
            draw_text_left(surf, &self.font, Weight::Regular, 12, card, 6, card.top + 19, &l2, Color::rgb(52, 211, 153));
            draw_text_left(surf, &self.font, Weight::Regular, 12, card, 6, card.top + 35, &l3, Color::rgb(148, 163, 184));
        } else {
            draw_text_centered(surf, &self.font, Weight::Regular, 12, card, 6, "Click any part to inspect", c(p.muted));
        }

        // Parameter stepper row
        let nom_lbl = match self.doc.selected_component() {
            Some(c) if c.kind == CompKind::Resistor => fmt_ohm(c.resistance_ohm),
            Some(c) if c.kind == CompKind::DcSource => fmt_mv(c.voltage_mv),
            Some(c) if c.kind == CompKind::Led => String::from(c.led_color.name()),
            Some(c) => format!("{}", c.label),
            None => String::from("Param"),
        };
        self.draw_pill_btn(surf, layout::param_dec_rect(), "-Val", false, has_sel, self.hover == Some(UiTarget::ParamDec), p.accent);
        self.draw_pill_btn(surf, layout::param_nominal_rect(), &nom_lbl, false, has_sel, self.hover == Some(UiTarget::ParamNominal), 0xFB_BF_24);
        self.draw_pill_btn(surf, layout::param_inc_rect(), "+Val", false, has_sel, self.hover == Some(UiTarget::ParamInc), p.accent);

        // Nudge & quick wire row
        self.draw_pill_btn(surf, layout::nudge_left_rect(), "<", false, has_sel, self.hover == Some(UiTarget::NudgeLeft), p.accent);
        self.draw_pill_btn(surf, layout::nudge_right_rect(), ">", false, has_sel, self.hover == Some(UiTarget::NudgeRight), p.accent);
        self.draw_pill_btn(surf, layout::nudge_up_rect(), "^", false, has_sel, self.hover == Some(UiTarget::NudgeUp), p.accent);
        self.draw_pill_btn(surf, layout::nudge_down_rect(), "v", false, has_sel, self.hover == Some(UiTarget::NudgeDown), p.accent);
        self.draw_pill_btn(surf, layout::wire_next_rect(), "WireNext", false, has_sel && self.doc.components.len() >= 2, self.hover == Some(UiTarget::WireNext), 0xFB_BF_24);

        // Wire nav & delete row
        self.draw_pill_btn(surf, layout::prev_wire_rect(), "PrevW", false, !self.doc.wires.is_empty(), self.hover == Some(UiTarget::PrevWire), p.accent);
        self.draw_pill_btn(surf, layout::next_wire_rect(), "NextW", false, !self.doc.wires.is_empty(), self.hover == Some(UiTarget::NextWire), p.accent);
        self.draw_pill_btn(surf, layout::del_wire_rect(), "DelWire", false, self.doc.selected_wire.is_some(), self.hover == Some(UiTarget::DeleteWire), 0xFB_71_85);

        // 7-Segment Hex Display + Global Telemetry Card
        self.draw_seven_seg_card(surf);

        // Live Truth Table OR Ohm's Law Analysis Card
        self.draw_truth_or_ohm_card(surf);

        // File Path Input + Bottom Actions
        let phdr = Rect::from_xywh(658, 493, 216, 14);
        draw_text_left(surf, &self.font, Weight::Bold, 12, phdr, 0, 493, "PROJECT PATH (.circuit.json)", c(p.muted));

        let pr = layout::path_input_rect();
        let p_bd = if self.doc.focus == FocusField::PathInput { c(p.accent) } else { c(p.line) };
        surf.fill_rounded_rect(pr, 4, c(p.inset));
        surf.draw_rounded_outline(pr, 4, p_bd);
        draw_text_left(surf, &self.font, Weight::Regular, 12, pr, 5, pr.top + 3, &self.doc.file_path, c(p.text));

        self.draw_pill_btn(surf, layout::new_blank_rect(), "New Blank", false, true, self.hover == Some(UiTarget::NewBlank), 0xFB_71_85);
        self.draw_pill_btn(surf, layout::export_all_rect(), "Export All", false, true, self.hover == Some(UiTarget::ExportAll), 0x34_D3_99);
    }

    fn draw_seven_seg_card(&self, surf: &mut SurfaceMut<'_>) {
        let dt = desktop_theme();
        let p = dt.palette();
        let r = TELEMETRY_RECT;
        surf.fill_rounded_rect(r, 6, Color::rgb(9, 16, 28));
        surf.draw_rounded_outline(r, 6, c(p.line));

        // Crisp 7-Segment LED Hex Display on left side of card
        let sx = r.left + 12;
        let sy = r.top + 12;
        let seg_box = Rect::from_xywh(sx - 4, sy - 4, 46, 68);
        surf.fill_rounded_rect(seg_box, 4, Color::rgb(5, 10, 18));
        surf.draw_rounded_outline(seg_box, 4, Color::rgb(30, 52, 74));

        let mask = seven_seg_mask(self.doc.telemetry.hex_value);
        let on_c = Color::rgb(52, 211, 153);
        let off_c = Color::rgb(22, 34, 52);
        let sc = |bit: u8| if (mask & (1 << bit)) != 0 { on_c } else { off_c };
        surf.fill_rect(Rect::from_xywh(sx + 6, sy, 26, 5), sc(0));       // a
        surf.fill_rect(Rect::from_xywh(sx + 32, sy + 5, 5, 22), sc(1));  // b
        surf.fill_rect(Rect::from_xywh(sx + 32, sy + 32, 5, 22), sc(2)); // c
        surf.fill_rect(Rect::from_xywh(sx + 6, sy + 54, 26, 5), sc(3));  // d
        surf.fill_rect(Rect::from_xywh(sx + 1, sy + 32, 5, 22), sc(4));  // e
        surf.fill_rect(Rect::from_xywh(sx + 1, sy + 5, 5, 22), sc(5));   // f
        surf.fill_rect(Rect::from_xywh(sx + 6, sy + 27, 26, 5), sc(6));  // g

        // Right-side telemetry readouts
        let tr = Rect::from_xywh(r.left + 62, r.top + 4, r.width() - 66, r.height() - 8);
        let l0 = format!("7-SEG HEX: {}", hex_char(self.doc.telemetry.hex_value));
        let l1 = self.doc.telemetry.hex_subtitle.clone();
        let l2 = format!("V={}  I={}", fmt_mv(self.doc.telemetry.vcc_mv), fmt_ua(self.doc.telemetry.total_current_ua));
        let l3 = format!("Power: {}", fmt_uw(self.doc.telemetry.total_power_uw));
        draw_text_left(surf, &self.font, Weight::Bold, 12, tr, 0, r.top + 6, &l0, Color::rgb(52, 211, 153));
        draw_text_left(surf, &self.font, Weight::Regular, 12, tr, 0, r.top + 25, &l1, Color::rgb(241, 245, 249));
        draw_text_left(surf, &self.font, Weight::Regular, 12, tr, 0, r.top + 45, &l2, Color::rgb(56, 189, 248));
        draw_text_left(surf, &self.font, Weight::Regular, 12, tr, 0, r.top + 65, &l3, Color::rgb(251, 191, 36));
    }

    fn draw_truth_or_ohm_card(&self, surf: &mut SurfaceMut<'_>) {
        let dt = desktop_theme();
        let p = dt.palette();
        let r = TRUTH_TABLE_RECT;
        surf.fill_rounded_rect(r, 6, Color::rgb(11, 19, 34));
        surf.draw_rounded_outline(r, 6, c(p.line));

        if let Some(div) = self.doc.telemetry.divider {
            draw_text_left(surf, &self.font, Weight::Bold, 12, r, 8, r.top + 6, "OHM'S LAW DIVIDER (i64)", Color::rgb(56, 189, 248));
            let rows = [
                format!("Vout = Vin*R2/(R1+R2)"),
                format!("Vin={}  Vout={}", fmt_mv(div.vin_mv), fmt_mv(div.vout_mv)),
                format!("R1={}  R2={}", fmt_ohm(div.r1_ohm), fmt_ohm(div.r2_ohm)),
                format!("I_div={}  I_led={}", fmt_ua(div.i_div_ua), fmt_ua(div.i_led_ua)),
                format!("P1={}  P2={}", fmt_uw(div.p_r1_uw), fmt_uw(div.p_r2_uw)),
                format!("P3={}  LED={}", fmt_uw(div.p_r3_uw), if div.led_lit { "ON" } else { "OFF" }),
            ];
            for (i, line) in rows.iter().enumerate() {
                let ink = if i == 1 || i == 3 { Color::rgb(52, 211, 153) } else { Color::rgb(226, 232, 240) };
                draw_text_left(surf, &self.font, Weight::Regular, 12, r, 8, r.top + 26 + (i as i32) * 19, line, ink);
            }
            return;
        }

        match self.doc.preset {
            PresetKind::HalfAdder => {
                draw_text_left(surf, &self.font, Weight::Bold, 12, r, 8, r.top + 6, "HALF ADDER TRUTH TABLE", Color::rgb(56, 189, 248));
                draw_text_left(surf, &self.font, Weight::Bold, 12, r, 8, r.top + 26, " A   B  | SUM  CARRY", Color::rgb(148, 163, 184));
                surf.fill_rect(Rect::from_xywh(r.left + 6, r.top + 43, r.width() - 12, 1), c(p.line));
                let a_cur = self.doc.components.iter().find(|c| c.id == 1).map(|c| c.switch_on).unwrap_or(false);
                let b_cur = self.doc.components.iter().find(|c| c.id == 2).map(|c| c.switch_on).unwrap_or(false);
                let rows = [(false, false, 0, 0), (false, true, 1, 0), (true, false, 1, 0), (true, true, 0, 1)];
                for (i, &(a, b, s, cy)) in rows.iter().enumerate() {
                    let ry = r.top + 48 + (i as i32) * 22;
                    let active = a == a_cur && b == b_cur;
                    if active {
                        surf.fill_rounded_rect(Rect::from_xywh(r.left + 6, ry - 1, r.width() - 12, 20), 4, Color::rgb(13, 62, 48));
                    }
                    let txt = format!(
                        " {}   {}  |  {}     {}   {}",
                        if a { 1 } else { 0 },
                        if b { 1 } else { 0 },
                        s,
                        cy,
                        if active { "<-" } else { "" }
                    );
                    let ink = if active { Color::rgb(167, 243, 208) } else { Color::rgb(203, 213, 225) };
                    draw_text_left(surf, &self.font, if active { Weight::Bold } else { Weight::Regular }, 12, r, 8, ry + 1, &txt, ink);
                }
            }
            PresetKind::FullAdder => {
                draw_text_left(surf, &self.font, Weight::Bold, 12, r, 8, r.top + 4, "FULL ADDER (A+B+Cin)", Color::rgb(56, 189, 248));
                let a_cur = self.doc.components.iter().find(|c| c.id == 1).map(|c| c.switch_on).unwrap_or(false);
                let b_cur = self.doc.components.iter().find(|c| c.id == 2).map(|c| c.switch_on).unwrap_or(false);
                let c_cur = self.doc.components.iter().find(|c| c.id == 3).map(|c| c.switch_on).unwrap_or(false);
                for idx in 0..8usize {
                    let a = (idx & 4) != 0;
                    let b = (idx & 2) != 0;
                    let ci = (idx & 1) != 0;
                    let sum = (a as u8) + (b as u8) + (ci as u8);
                    let s = sum & 1;
                    let co = (sum >> 1) & 1;
                    let ry = r.top + 20 + (idx as i32) * 15;
                    let active = a == a_cur && b == b_cur && ci == c_cur;
                    if active {
                        surf.fill_rect(Rect::from_xywh(r.left + 6, ry, r.width() - 12, 15), Color::rgb(13, 62, 48));
                    }
                    let txt = format!(
                        "{} {} {} | S={} Co={}{}",
                        a as u8, b as u8, ci as u8, s, co, if active { " *" } else { "" }
                    );
                    let ink = if active { Color::rgb(167, 243, 208) } else { Color::rgb(203, 213, 225) };
                    draw_text_left(surf, &self.font, if active { Weight::Bold } else { Weight::Regular }, 12, r, 10, ry, &txt, ink);
                }
            }
            PresetKind::SrNandLatch => {
                draw_text_left(surf, &self.font, Weight::Bold, 12, r, 8, r.top + 6, "SR LATCH STATE TABLE", Color::rgb(56, 189, 248));
                draw_text_left(surf, &self.font, Weight::Bold, 12, r, 8, r.top + 26, " S  R | Mode   Q  !Q", Color::rgb(148, 163, 184));
                surf.fill_rect(Rect::from_xywh(r.left + 6, r.top + 43, r.width() - 12, 1), c(p.line));
                let s_cur = self.doc.components.iter().find(|c| c.id == 1).map(|c| c.switch_on).unwrap_or(false);
                let r_cur = self.doc.components.iter().find(|c| c.id == 2).map(|c| c.switch_on).unwrap_or(false);
                let q_cur = self.doc.components.iter().find(|c| c.id == 7).map(|c| c.led_lit).unwrap_or(false);
                let rows = [
                    (false, false, "HOLD ", if q_cur { "1" } else { "0" }, if q_cur { "0" } else { "1" }),
                    (true, false, "SET  ", "1", "0"),
                    (false, true, "RESET", "0", "1"),
                    (true, true, "BOTH ", "1", "1"),
                ];
                for (i, &(sv, rv, mode, q, nq)) in rows.iter().enumerate() {
                    let ry = r.top + 48 + (i as i32) * 22;
                    let active = sv == s_cur && rv == r_cur;
                    if active {
                        surf.fill_rounded_rect(Rect::from_xywh(r.left + 6, ry - 1, r.width() - 12, 20), 4, Color::rgb(13, 62, 48));
                    }
                    let txt = format!(" {}  {} | {}  {}   {}", sv as u8, rv as u8, mode, q, nq);
                    let ink = if active { Color::rgb(167, 243, 208) } else { Color::rgb(203, 213, 225) };
                    draw_text_left(surf, &self.font, if active { Weight::Bold } else { Weight::Regular }, 12, r, 8, ry + 1, &txt, ink);
                }
            }
            PresetKind::LedDivider => {
                draw_text_left(surf, &self.font, Weight::Bold, 12, r, 8, r.top + 8, "DC CIRCUIT TELEMETRY", Color::rgb(56, 189, 248));
                let l1 = format!("Parts: {}  Wires: {}", self.doc.components.len(), self.doc.wires.len());
                let l2 = format!("Itot: {}  Ptot: {}", fmt_ua(self.doc.telemetry.total_current_ua), fmt_uw(self.doc.telemetry.total_power_uw));
                draw_text_left(surf, &self.font, Weight::Regular, 12, r, 8, r.top + 32, &l1, Color::rgb(226, 232, 240));
                draw_text_left(surf, &self.font, Weight::Regular, 12, r, 8, r.top + 54, &l2, Color::rgb(52, 211, 153));
            }
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, _bounds: Rect) {
        let dt = desktop_theme();
        let p = dt.palette();
        let left_r = Rect::from_xywh(8, STATUS_RECT.top + 4, 620, 18);
        draw_text_left(surf, &self.font, Weight::Regular, 12, left_r, 0, STATUS_RECT.top + 5, &self.doc.status, c(p.text));

        let right_text = format!(
            "{} parts | {} wires | T={} | {}",
            self.doc.components.len(),
            self.doc.wires.len(),
            self.doc.tick_count,
            if self.doc.running { "RUN" } else { "PAUSED" }
        );
        let right_r = Rect::from_xywh(636, STATUS_RECT.top + 4, 236, 18);
        draw_text_centered(surf, &self.font, Weight::Bold, 12, right_r, 2, &right_text, c(p.muted));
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
        "CircuitSim",
    ) else {
        return 2;
    };

    // Heap-boxed `App` ensures safe 64 KiB bare-metal user stack usage
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut user_interaction = false;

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
                        app.doc.drag = None;
                    }
                    redraw = true;
                    user_interaction = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers) {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("circuitsim"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        App::now_ms(),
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
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            match layout::hit_ui(p.x, p.y) {
                                Some(UiTarget::Canvas) => {
                                    let (cx, cy) = layout::window_to_canvas(p.x, p.y);
                                    app.doc.begin_canvas_press(cx, cy);
                                    app.doc.sem_log.log_human(
                                        App::now_ms(),
                                        semantic::NID_CANVAS,
                                        "canvas_press",
                                        "schematic",
                                        &app.doc.status,
                                    );
                                    redraw = true;
                                    user_interaction = true;
                                }
                                Some(target) => {
                                    app.handle_ui_click(target);
                                    redraw = true;
                                    user_interaction = true;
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
                            let (cx, cy) = layout::window_to_canvas(p.x, p.y);
                            if app.doc.update_canvas_drag(cx, cy) {
                                redraw = true;
                            }
                        } else {
                            let nh = layout::hit_ui(p.x, p.y);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.doc.drag.is_some() && app.doc.finish_canvas_drag() {
                            app.doc.sem_log.log_human(
                                App::now_ms(),
                                semantic::NID_CANVAS,
                                "canvas_release",
                                "schematic",
                                &app.doc.status,
                            );
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if app.doc.running {
            let now = syscall::clock_ns();
            if now >= app.next_tick_ns {
                app.doc.step_clock();
                app.pulse_phase = (app.pulse_phase + 4) % 16;
                app.next_tick_ns = now.saturating_add(CLOCK_TICK_NS);
                redraw = true;
                user_interaction = true;
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, user_interaction);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }
        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);

        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() {
            return 0;
        }

        let wait_res = if app.doc.running {
            let now = syscall::clock_ns();
            let remain = app.next_tick_ns.saturating_sub(now).max(4_000_000);
            client.wait_next(&[], remain).map(|_| ())
        } else {
            client.wait_forever()
        };
        if wait_res.is_err() {
            return 0;
        }
    }
}
