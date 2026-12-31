//! ChartCraft — Native FreeModOS `uitk` bare-metal dark-glass bidirectional diagram &
//! Mermaid studio renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! stack safety, zero text overflow/clipping via `uitk::fonts::text_width`.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, ChartDocument};
use crate::layout::{
    self, UiTarget, CANVAS_RECT, INSPECTOR_RECT, MERMAID_EDITOR_RECT, MERMAID_HEADER_RECT,
    MERMAID_PANEL_RECT, STATUS_RECT, TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    accent_spec, arrowhead_triangle, compute_edge_route, DiagramEdge, DiagramMode, DiagramNode,
    FocusField, LayoutDir, NodeShape, ACCENT_PALETTE, GRID_STEP,
};
use crate::semantic;

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Measure UTF-8 text with `uitk::fonts::text_width` and truncate cleanly with `...`
/// on valid char boundaries so text NEVER overflows or clips its container.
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

/// Measure and draw centered text inside `rect`, strictly clipped and ellipsis-fitted.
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

// ============================================================================
// Pure-Integer Vector Primitives on `SurfaceMut`
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn surf_draw_line_thick(
    surf: &mut SurfaceMut<'_>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    thick: i32,
    dashed: bool,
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
    let mut step = 0i32;

    loop {
        if !dashed || (step % 10) < 6 {
            let dot = Rect::from_xywh(cx - half, cy - half, thick, thick).intersect(clip);
            if !dot.is_empty() {
                surf.fill_rect(dot, color);
            }
        }
        if cx == x1 && cy == y1 {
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
        step += 1;
        if step > 2048 {
            break;
        }
    }
}

fn surf_fill_triangle(surf: &mut SurfaceMut<'_>, pts: [(i32, i32); 3], color: Color, clip: Rect) {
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

fn surf_fill_diamond(surf: &mut SurfaceMut<'_>, rect: Rect, color: Color, clip: Rect) {
    let cx = rect.left + rect.width() / 2;
    let cy = rect.top + rect.height() / 2;
    let hw = (rect.width() / 2).max(1) as i64;
    let hh = (rect.height() / 2).max(1) as i64;
    let y0 = rect.top.max(clip.top);
    let y1 = rect.bottom.min(clip.bottom);
    for y in y0..y1 {
        let dy = (y - cy).abs() as i64;
        if dy <= hh {
            let span = (((hh - dy) * hw) / hh) as i32;
            let row = Rect::new((cx - span).max(clip.left), y, (cx + span + 1).min(clip.right), y + 1);
            if !row.is_empty() {
                surf.fill_rect(row, color);
            }
        }
    }
}

fn surf_stroke_diamond(
    surf: &mut SurfaceMut<'_>,
    rect: Rect,
    thick: i32,
    color: Color,
    clip: Rect,
) {
    let cx = rect.left + rect.width() / 2;
    let cy = rect.top + rect.height() / 2;
    surf_draw_line_thick(surf, cx, rect.top, rect.right - 1, cy, thick, false, color, clip);
    surf_draw_line_thick(surf, rect.right - 1, cy, cx, rect.bottom - 1, thick, false, color, clip);
    surf_draw_line_thick(surf, cx, rect.bottom - 1, rect.left, cy, thick, false, color, clip);
    surf_draw_line_thick(surf, rect.left, cy, cx, rect.top, thick, false, color, clip);
}

fn surf_fill_ellipse(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    rx: i32,
    ry: i32,
    color: Color,
    clip: Rect,
) {
    let rx64 = rx.max(1) as i64;
    let ry64 = ry.max(1) as i64;
    let rx2 = rx64 * rx64;
    let ry2 = ry64 * ry64;
    for dy in -ry..=ry {
        let y = cy + dy;
        if y < clip.top || y >= clip.bottom {
            continue;
        }
        let d64 = dy as i64;
        let rem = (ry2 - d64 * d64).max(0);
        let dx = ((rem * rx2) / ry2).isqrt() as i32;
        let row = Rect::new((cx - dx).max(clip.left), y, (cx + dx + 1).min(clip.right), y + 1);
        if !row.is_empty() {
            surf.fill_rect(row, color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn surf_stroke_ellipse(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    rx: i32,
    ry: i32,
    thick: i32,
    bottom_only: bool,
    color: Color,
    clip: Rect,
) {
    let rx64 = rx.max(1) as i64;
    let ry64 = ry.max(1) as i64;
    let rx2 = rx64 * rx64;
    let ry2 = ry64 * ry64;
    let half = thick / 2;
    for dx in -rx..=rx {
        let d64 = dx as i64;
        let rem = (rx2 - d64 * d64).max(0);
        let dy = ((rem * ry2) / rx2).isqrt() as i32;
        if !bottom_only {
            let r_top = Rect::from_xywh(cx + dx - half, cy - dy - half, thick, thick).intersect(clip);
            if !r_top.is_empty() {
                surf.fill_rect(r_top, color);
            }
        }
        let r_bot = Rect::from_xywh(cx + dx - half, cy + dy - half, thick, thick).intersect(clip);
        if !r_bot.is_empty() {
            surf.fill_rect(r_bot, color);
        }
    }
    let y_start = if bottom_only { 0 } else { -ry };
    for dy in y_start..=ry {
        let d64 = dy as i64;
        let rem = (ry2 - d64 * d64).max(0);
        let dx = ((rem * rx2) / ry2).isqrt() as i32;
        let rl = Rect::from_xywh(cx - dx - half, cy + dy - half, thick, thick).intersect(clip);
        let rr = Rect::from_xywh(cx + dx - half, cy + dy - half, thick, thick).intersect(clip);
        if !rl.is_empty() {
            surf.fill_rect(rl, color);
        }
        if !rr.is_empty() {
            surf.fill_rect(rr, color);
        }
    }
}

// ============================================================================
// Application State (Heap-Boxed in `run_main` for 64 KiB Stack Safety)
// ============================================================================

pub struct App {
    doc: ChartDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: ChartDocument::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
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
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "chartcraft",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        if self.doc.connect_mode && CANVAS_RECT.contains_point(x, y) {
            return CURSOR_CROSS;
        }
        match layout::hit_ui(x, y) {
            Some(
                UiTarget::NodeLabelInput
                | UiTarget::EdgeLabelInput
                | UiTarget::PathInput
                | UiTarget::MermaidEditor,
            ) => CURSOR_IBEAM,
            Some(UiTarget::Canvas) => {
                let (cx, cy) = layout::window_to_canvas(x, y);
                if self.doc.hit_node_at(cx, cy).is_some() || self.doc.hit_edge_at(cx, cy).is_some()
                {
                    CURSOR_HAND
                } else {
                    CURSOR_ARROW
                }
            }
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        self.doc.focus = FocusField::None;
        match target {
            UiTarget::Preset(i) => {
                let m = DiagramMode::from_index(i);
                self.doc.load_preset(m);
                self.doc.sem_log.log_human(ts, semantic::NID_PRESET_BASE + i as u32, "preset", m.full_name(), "loaded");
            }
            UiTarget::LayoutLr => {
                self.doc.apply_auto_layout(LayoutDir::Lr);
                self.doc.sem_log.log_human(ts, semantic::NID_LAYOUT_LR, "layout", "LR", "applied");
            }
            UiTarget::LayoutTd => {
                self.doc.apply_auto_layout(LayoutDir::Td);
                self.doc.sem_log.log_human(ts, semantic::NID_LAYOUT_TD, "layout", "TD", "applied");
            }
            UiTarget::ToggleOrtho => {
                self.doc.toggle_orthogonal();
                self.doc.sem_log.log_human(ts, semantic::NID_ORTHO, "toggle", "Ortho", if self.doc.orthogonal { "on" } else { "off" });
            }
            UiTarget::ToggleSnap => {
                self.doc.toggle_snap();
                self.doc.sem_log.log_human(ts, semantic::NID_SNAP, "toggle", "Snap", if self.doc.snap_to_grid { "on" } else { "off" });
            }
            UiTarget::AddNode => {
                if let Some(id) = self.doc.add_node(None, None) {
                    self.doc.sem_log.log_human(ts, semantic::NID_ADD_NODE, "node.add", &format!("N{id}"), "added");
                }
            }
            UiTarget::ConnectMode => {
                self.doc.toggle_connect_mode();
                self.doc.sem_log.log_human(ts, semantic::NID_CONNECT_MODE, "toggle", "Connect", if self.doc.connect_mode { "on" } else { "off" });
            }
            UiTarget::Undo => {
                self.doc.undo();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "undo", "chartcraft", &detail);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_REDO, "redo", "chartcraft", &detail);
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
            UiTarget::ExportMmd => {
                if let Err(e) = self.doc.export_mmd_to_fs(&mut self.fs) {
                    self.doc.status = format!("Mermaid export failed: {e}");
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

            UiTarget::ApplyMmd => {
                match self.doc.apply_mermaid_text() {
                    Ok(()) => self.doc.sem_log.log_human(ts, semantic::NID_APPLY_MMD, "mermaid.apply", "mermaid", &format!("{}N {}E", self.doc.nodes.len(), self.doc.edges.len())),
                    Err(e) => self.doc.status = format!("Mermaid parse error: {e}"),
                }
            }
            UiTarget::SyncMmd => {
                self.doc.sync_mermaid_from_graph();
                self.doc.status = String::from("Synced Mermaid code from canvas");
                self.doc.sem_log.log_human(ts, semantic::NID_SYNC_MMD, "mermaid.sync", "mermaid", "synced");
            }
            UiTarget::DemoMmd => {
                self.doc.load_next_demo_mermaid();
                self.doc.sem_log.log_human(ts, semantic::NID_DEMO_MMD, "mermaid.demo", "mermaid", "loaded");
            }
            UiTarget::ReloadPreset => {
                self.doc.load_preset(self.doc.mode);
                self.doc.sem_log.log_human(ts, semantic::NID_RELOAD_PRESET, "preset.reload", self.doc.mode.full_name(), "reloaded");
            }
            UiTarget::MermaidEditor => {
                self.doc.focus = FocusField::MermaidCode;
                self.doc.status = String::from("Editing Mermaid (.mmd) — Ctrl+Enter to apply");
                self.doc.sem_log.log_human(ts, semantic::NID_MERMAID_CODE, "focus", "Mermaid Source", "editing");
            }

            UiTarget::PrevNode => {
                self.doc.select_prev_node();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_PREV_NODE, "node.prev", "node", &detail);
            }
            UiTarget::NextNode => {
                self.doc.select_next_node();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_NEXT_NODE, "node.next", "node", &detail);
            }
            UiTarget::DeleteNode => {
                self.doc.delete_selected_node();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_DEL_NODE, "node.del", "node", &detail);
            }
            UiTarget::NodeLabelInput => {
                self.doc.focus = FocusField::NodeLabel;
                self.doc.sem_log.log_human(ts, semantic::NID_NODE_LABEL, "focus", "Node Label", "editing");
            }
            UiTarget::Shape(i) => {
                let sh = NodeShape::from_index(i);
                self.doc.set_selected_node_shape(sh);
                self.doc.sem_log.log_human(ts, semantic::NID_SHAPE_BASE + i as u32, "node.shape", sh.full_name(), "set");
            }
            UiTarget::Color(i) => {
                self.doc.set_selected_node_color(i);
                self.doc.sem_log.log_human(ts, semantic::NID_COLOR_BASE + i as u32, "node.color", ACCENT_PALETTE[i % ACCENT_PALETTE.len()].name, "set");
            }
            UiTarget::NudgeLeft => {
                self.doc.nudge_selected_node(-1, 0);
                self.doc.sem_log.log_human(ts, semantic::NID_NUDGE_LEFT, "node.nudge", "node", "left");
            }
            UiTarget::NudgeRight => {
                self.doc.nudge_selected_node(1, 0);
                self.doc.sem_log.log_human(ts, semantic::NID_NUDGE_RIGHT, "node.nudge", "node", "right");
            }
            UiTarget::NudgeUp => {
                self.doc.nudge_selected_node(0, -1);
                self.doc.sem_log.log_human(ts, semantic::NID_NUDGE_UP, "node.nudge", "node", "up");
            }
            UiTarget::NudgeDown => {
                self.doc.nudge_selected_node(0, 1);
                self.doc.sem_log.log_human(ts, semantic::NID_NUDGE_DOWN, "node.nudge", "node", "down");
            }
            UiTarget::DuplicateNode => {
                if let Some(id) = self.doc.duplicate_selected_node() {
                    self.doc.sem_log.log_human(ts, semantic::NID_DUP_NODE, "node.dup", &format!("N{id}"), "duplicated");
                }
            }

            UiTarget::PrevEdge => {
                self.doc.select_prev_edge();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_PREV_EDGE, "edge.prev", "edge", &detail);
            }
            UiTarget::NextEdge => {
                self.doc.select_next_edge();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_NEXT_EDGE, "edge.next", "edge", &detail);
            }
            UiTarget::DeleteEdge => {
                self.doc.delete_selected_edge();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_DEL_EDGE, "edge.del", "edge", &detail);
            }
            UiTarget::EdgeLabelInput => {
                self.doc.focus = FocusField::EdgeLabel;
                self.doc.sem_log.log_human(ts, semantic::NID_EDGE_LABEL, "focus", "Edge Label", "editing");
            }
            UiTarget::CycleTarget => {
                self.doc.cycle_connect_target();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_CYCLE_TARGET, "edge.target", "target", &detail);
            }
            UiTarget::ConnectTarget => {
                let lbl = self
                    .doc
                    .selected_edge_ref()
                    .map(|e| e.label.clone())
                    .filter(|s| !s.trim().is_empty());
                if self.doc.connect_selected_to_target(lbl.as_deref()).is_some() {
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, semantic::NID_CONNECT_TARGET, "edge.connect", "edge", &detail);
                }
            }
            UiTarget::ReverseEdge => {
                self.doc.reverse_selected_edge();
                self.doc.sem_log.log_human(ts, semantic::NID_REVERSE_EDGE, "edge.reverse", "edge", "reversed");
            }
            UiTarget::ToggleDashed => {
                self.doc.toggle_selected_edge_dashed();
                self.doc.sem_log.log_human(ts, semantic::NID_DASHED_EDGE, "edge.dashed", "edge", "toggled");
            }
            UiTarget::ToggleGrid => {
                self.doc.toggle_grid();
                self.doc.sem_log.log_human(ts, semantic::NID_GRID_TOGGLE, "toggle", "Grid", if self.doc.show_grid { "on" } else { "off" });
            }

            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.sem_log.log_human(ts, semantic::NID_PATH_INPUT, "focus", "Project Path", "editing");
            }
            UiTarget::LoadMmd => {
                if let Err(e) = self.doc.load_mmd_from_fs(&self.fs) {
                    self.doc.status = format!("Load .mmd failed: {e}");
                }
            }
            UiTarget::NewDiagram => {
                self.doc.new_minimal_diagram();
                self.doc.sem_log.log_human(ts, semantic::NID_NEW_DIAGRAM, "diagram.new", "chartcraft", "2N 1E");
            }
            UiTarget::Canvas => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;

        if ctrl {
            if vk == VK_RETURN && self.doc.focus == FocusField::MermaidCode {
                if let Err(e) = self.doc.apply_mermaid_text() {
                    self.doc.status = format!("Mermaid parse error: {e}");
                }
                return true;
            }
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => return self.doc.undo(),
                    b'y' => return self.doc.redo(),
                    b's' => {
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // Focused text editing fields
        if self.doc.focus != FocusField::None {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    match self.doc.focus {
                        FocusField::MermaidCode => {
                            if self.doc.mermaid_text.len() < 4096 {
                                self.doc.mermaid_text.push('\n');
                                self.doc.mermaid_dirty = true;
                            }
                        }
                        FocusField::FilePath => {
                            if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                                self.doc.status = format!("Save failed: {e}");
                            }
                            self.doc.focus = FocusField::None;
                        }
                        _ => {
                            self.doc.focus = FocusField::None;
                        }
                    }
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::NodeLabel => {
                            if let Some(mut cur) = self.doc.selected_node_ref().map(|n| n.label.clone()) {
                                cur.pop();
                                self.doc.edit_selected_node_label_live(cur);
                            }
                        }
                        FocusField::EdgeLabel => {
                            if let Some(mut cur) = self.doc.selected_edge_ref().map(|e| e.label.clone()) {
                                cur.pop();
                                self.doc.edit_selected_edge_label_live(cur);
                            }
                        }
                        FocusField::FilePath => {
                            self.doc.file_path.pop();
                        }
                        FocusField::MermaidCode => {
                            self.doc.mermaid_text.pop();
                            self.doc.mermaid_dirty = true;
                        }
                        FocusField::None => {}
                    }
                    return true;
                }
                VK_UP if self.doc.focus == FocusField::MermaidCode => {
                    self.doc.mermaid_scroll = self.doc.mermaid_scroll.saturating_sub(1);
                    return true;
                }
                VK_DOWN if self.doc.focus == FocusField::MermaidCode => {
                    let lines = self.doc.mermaid_text.lines().count();
                    if self.doc.mermaid_scroll + 1 < lines {
                        self.doc.mermaid_scroll += 1;
                    }
                    return true;
                }
                _ => {
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..=0x7E).contains(&b) {
                                Some(b as char)
                            } else {
                                None
                            }
                        })
                    });
                    if let Some(ch) = ch {
                        match self.doc.focus {
                            FocusField::NodeLabel => {
                                if let Some(mut cur) = self.doc.selected_node_ref().map(|n| n.label.clone()) {
                                    if cur.chars().count() < 32 {
                                        cur.push(ch);
                                        self.doc.edit_selected_node_label_live(cur);
                                    }
                                }
                            }
                            FocusField::EdgeLabel => {
                                if let Some(mut cur) = self.doc.selected_edge_ref().map(|e| e.label.clone()) {
                                    if cur.chars().count() < 24 {
                                        cur.push(ch);
                                        self.doc.edit_selected_edge_label_live(cur);
                                    }
                                }
                            }
                            FocusField::FilePath => {
                                if self.doc.file_path.len() < 80 {
                                    self.doc.file_path.push(ch);
                                }
                            }
                            FocusField::MermaidCode => {
                                if self.doc.mermaid_text.len() < 4096 {
                                    self.doc.mermaid_text.push(ch);
                                    self.doc.mermaid_dirty = true;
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

        // Global shortcuts when not editing text
        let ts = now_ms();
        match vk {
            VK_ESCAPE => {
                self.doc.connect_mode = false;
                self.doc.drag = None;
                self.doc.sem_log.log_human(ts, semantic::NID_CANVAS, "key.esc", "canvas", "cancel");
                return true;
            }
            VK_DELETE | VK_BACK => {
                let ok = self.doc.delete_selected_node();
                if ok {
                    self.doc.sem_log.log_human(ts, semantic::NID_DEL_NODE, "key.del", "node", "deleted");
                }
                return ok;
            }
            VK_LEFT => {
                let ok = self.doc.nudge_selected_node(-1, 0);
                if ok {
                    self.doc.sem_log.log_human(ts, semantic::NID_NUDGE_LEFT, "key.left", "node", "nudge");
                }
                return ok;
            }
            VK_RIGHT => {
                let ok = self.doc.nudge_selected_node(1, 0);
                if ok {
                    self.doc.sem_log.log_human(ts, semantic::NID_NUDGE_RIGHT, "key.right", "node", "nudge");
                }
                return ok;
            }
            VK_UP => {
                let ok = self.doc.nudge_selected_node(0, -1);
                if ok {
                    self.doc.sem_log.log_human(ts, semantic::NID_NUDGE_UP, "key.up", "node", "nudge");
                }
                return ok;
            }
            VK_DOWN => {
                let ok = self.doc.nudge_selected_node(0, 1);
                if ok {
                    self.doc.sem_log.log_human(ts, semantic::NID_NUDGE_DOWN, "key.down", "node", "nudge");
                }
                return ok;
            }
            VK_TAB => {
                self.doc.select_next_node();
                self.doc.sem_log.log_human(ts, semantic::NID_NEXT_NODE, "key.tab", "node", "next");
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'g' => {
                    self.doc.toggle_snap();
                    return true;
                }
                b'o' => {
                    self.doc.toggle_orthogonal();
                    return true;
                }
                b'l' => {
                    self.doc.apply_auto_layout(LayoutDir::Lr);
                    return true;
                }
                b't' => {
                    self.doc.apply_auto_layout(LayoutDir::Td);
                    return true;
                }
                b'n' => {
                    let _ = self.doc.add_node(None, None);
                    return true;
                }
                b'c' => {
                    self.doc.toggle_connect_mode();
                    return true;
                }
                b'1' => {
                    self.doc.load_preset(DiagramMode::Flowchart);
                    return true;
                }
                b'2' => {
                    self.doc.load_preset(DiagramMode::Sequence);
                    return true;
                }
                b'3' => {
                    self.doc.load_preset(DiagramMode::Erd);
                    return true;
                }
                b'4' => {
                    self.doc.load_preset(DiagramMode::Architecture);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    // ========================================================================
    // Rendering
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        widgets::draw_window_frame_themed(
            &mut surf,
            &self.font,
            "ChartCraft - Bidirectional Diagram & Mermaid Studio",
            win.active,
            true,
            appearance,
        );

        self.draw_toolbar(&mut surf, p);
        self.draw_canvas(&mut surf, p);
        self.draw_mermaid_panel(&mut surf, p);
        self.draw_inspector(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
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
        draw_text_centered(
            surf,
            &self.font,
            if active { Weight::Bold } else { Weight::Regular },
            12,
            rect,
            3,
            label,
            ink,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_accent_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        fill_col: Color,
        border_col: Color,
        hovered: bool,
    ) {
        let bg = if hovered { theme::ACCENT } else { fill_col };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border_col);
        draw_text_centered(
            surf,
            &self.font,
            Weight::Bold,
            12,
            rect,
            3,
            label,
            Color::rgb(248, 250, 252),
        );
    }

    fn draw_textbox(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        text: &str,
        placeholder: &str,
        focused: bool,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 4, c(p.inset));
        surf.draw_rounded_outline(rect, 4, if focused { Color::rgb(34, 211, 238) } else { c(p.line) });
        let is_empty = text.is_empty();
        let shown = if is_empty { placeholder } else { text };
        let fitted = fit_text_ellipsis(Weight::Regular, 12, shown, rect.width() - 14);
        let ink = if is_empty { c(p.muted) } else { c(p.text) };
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        let end_x = fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            rect.left + 6,
            ty,
            &fitted,
            ink,
            rect,
        );
        if focused {
            let cx = if is_empty { rect.left + 6 } else { end_x + 1 }.min(rect.right - 4);
            surf.fill_rect(
                Rect::from_xywh(cx, rect.top + 4, 2, rect.height() - 8),
                Color::rgb(34, 211, 238),
            );
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        for (i, mode) in DiagramMode::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::preset_rect(i),
                mode.short_label(),
                self.doc.mode == mode,
                true,
                self.hover == Some(UiTarget::Preset(i)),
                p,
            );
        }

        // Subtle vertical dividers
        for div_x in [202, 388, 598] {
            surf.fill_rect(Rect::from_xywh(div_x, 40, 1, 20), c(p.line));
        }

        self.draw_pill(
            surf,
            layout::layout_lr_rect(),
            "LR",
            self.doc.layout_dir == LayoutDir::Lr,
            true,
            self.hover == Some(UiTarget::LayoutLr),
            p,
        );
        self.draw_pill(
            surf,
            layout::layout_td_rect(),
            "TD",
            self.doc.layout_dir == LayoutDir::Td,
            true,
            self.hover == Some(UiTarget::LayoutTd),
            p,
        );
        self.draw_pill(
            surf,
            layout::ortho_rect(),
            if self.doc.orthogonal { "Ortho" } else { "Direct" },
            self.doc.orthogonal,
            true,
            self.hover == Some(UiTarget::ToggleOrtho),
            p,
        );
        self.draw_pill(
            surf,
            layout::snap_rect(),
            "Snap",
            self.doc.snap_to_grid,
            true,
            self.hover == Some(UiTarget::ToggleSnap),
            p,
        );

        self.draw_accent_pill(
            surf,
            layout::add_node_rect(),
            "+Node",
            Color::rgb(14, 116, 144),
            Color::rgb(34, 211, 238),
            self.hover == Some(UiTarget::AddNode),
        );
        self.draw_pill(
            surf,
            layout::connect_mode_rect(),
            "Link",
            self.doc.connect_mode,
            self.doc.nodes.len() >= 2,
            self.hover == Some(UiTarget::ConnectMode),
            p,
        );
        self.draw_pill(
            surf,
            layout::undo_rect(),
            "Undo",
            false,
            self.doc.can_undo(),
            self.hover == Some(UiTarget::Undo),
            p,
        );
        self.draw_pill(
            surf,
            layout::redo_rect(),
            "Redo",
            false,
            self.doc.can_redo(),
            self.hover == Some(UiTarget::Redo),
            p,
        );

        self.draw_pill(
            surf,
            layout::export_svg_rect(),
            "SVG",
            false,
            true,
            self.hover == Some(UiTarget::ExportSvg),
            p,
        );
        self.draw_pill(
            surf,
            layout::export_png_rect(),
            "PNG",
            false,
            true,
            self.hover == Some(UiTarget::ExportPng),
            p,
        );
        self.draw_pill(
            surf,
            layout::export_pdf_rect(),
            "PDF",
            false,
            true,
            self.hover == Some(UiTarget::ExportPdf),
            p,
        );
        self.draw_pill(
            surf,
            layout::export_mmd_rect(),
            ".mmd",
            false,
            true,
            self.hover == Some(UiTarget::ExportMmd),
            p,
        );
        self.draw_pill(
            surf,
            layout::save_proj_rect(),
            "Save",
            false,
            true,
            self.hover == Some(UiTarget::SaveProj),
            p,
        );
        self.draw_pill(
            surf,
            layout::load_proj_rect(),
            "Load",
            false,
            true,
            self.hover == Some(UiTarget::LoadProj),
            p,
        );
    }

    fn draw_canvas(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let clip = CANVAS_RECT;
        // Crisp dark-glass technical canvas backdrop
        surf.fill_rect(clip, Color::rgb(13, 21, 34));

        // Subtle 16px dot-grid
        if self.doc.show_grid {
            let dot_col = Color::rgb(42, 60, 84);
            let mut gy = clip.top + GRID_STEP;
            while gy < clip.bottom {
                let mut gx = clip.left + GRID_STEP;
                while gx < clip.right {
                    surf.put_rgb(gx, gy, dot_col);
                    surf.put_rgb(gx + 1, gy, dot_col);
                    gx += GRID_STEP;
                }
                gy += GRID_STEP;
            }
        }

        // Sequence mode subtle vertical lifeline hints behind nodes
        if self.doc.mode == DiagramMode::Sequence {
            let life_col = Color::rgb(35, 52, 74);
            for n in &self.doc.nodes {
                let lx = clip.left + n.x + n.w / 2;
                let top_y = clip.top + n.y + n.h + 4;
                surf_draw_line_thick(surf, lx, top_y, lx, clip.bottom - 10, 1, true, life_col, clip);
            }
        }

        // Top subtle canvas title strip
        let strip = Rect::from_xywh(clip.left + 8, clip.top + 5, clip.width() - 16, 20);
        surf.fill_rounded_rect_alpha(strip, 4, Color::rgb(22, 34, 52), 210);
        let mode_badge = format!(
            "{}  |  {} {}  |  {} Nodes · {} Edges{}",
            self.doc.title,
            self.doc.mode.full_name(),
            self.doc.layout_dir.code(),
            self.doc.nodes.len(),
            self.doc.edges.len(),
            if self.doc.connect_mode {
                "  |  CLICK TARGET NODE TO CONNECT"
            } else {
                ""
            }
        );
        let fitted_hdr = fit_text_ellipsis(Weight::Bold, 12, &mode_badge, strip.width() - 14);
        let hdr_ink = if self.doc.connect_mode {
            Color::rgb(251, 191, 36)
        } else {
            Color::rgb(186, 214, 240)
        };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            strip.left + 8,
            strip.top + (strip.height() - FONT_H) / 2,
            &fitted_hdr,
            hdr_ink,
            strip,
        );

        // 1. Draw directed edges with arrowheads & label badges
        for e in &self.doc.edges {
            self.draw_edge(surf, e, clip);
        }

        // 2. Draw all diagram nodes across 5 shapes + 6 accent colors
        for n in &self.doc.nodes {
            self.draw_node(surf, n, clip);
        }

        // Canvas border lines separating right inspector & bottom Mermaid panel
        surf.fill_rect(
            Rect::new(clip.right - 1, clip.top, clip.right, clip.bottom),
            c(p.line),
        );
        surf.fill_rect(
            Rect::new(clip.left, clip.bottom - 1, clip.right, clip.bottom),
            c(p.line),
        );
    }

    fn draw_edge(&self, surf: &mut SurfaceMut<'_>, e: &DiagramEdge, clip: Rect) {
        let Some(from) = self.doc.node_by_id(e.from) else {
            return;
        };
        let Some(to) = self.doc.node_by_id(e.to) else {
            return;
        };
        let selected = self.doc.selected_edge == Some(e.id);
        let rev = self
            .doc
            .edges
            .iter()
            .any(|o| o.id != e.id && o.from == e.to && o.to == e.from);
        let sign = if !rev {
            0
        } else if e.from < e.to {
            -1
        } else {
            1
        };
        let route = compute_edge_route(from, to, self.doc.orthogonal, rev, sign);
        if route.points.len() < 2 {
            return;
        }

        let line_col = if selected {
            Color::rgb(56, 232, 248)
        } else {
            Color::rgb(148, 168, 194)
        };
        let thick = if selected { 2 } else { 2 };

        for seg in route.points.windows(2) {
            surf_draw_line_thick(
                surf,
                clip.left + seg[0].0,
                clip.top + seg[0].1,
                clip.left + seg[1].0,
                clip.top + seg[1].1,
                thick,
                e.dashed,
                line_col,
                clip,
            );
        }

        // Arrowhead
        let prev = route.points[route.points.len() - 2];
        let tip = route.points[route.points.len() - 1];
        let tri = arrowhead_triangle(
            clip.left + prev.0,
            clip.top + prev.1,
            clip.left + tip.0,
            clip.top + tip.1,
            9,
            5,
        );
        surf_fill_triangle(surf, tri, line_col, clip);

        // Edge Label Badge
        let lbl = e.label.trim();
        if !lbl.is_empty() {
            let fitted = fit_text_ellipsis(Weight::Regular, 12, lbl, 78);
            let tw = fonts::text_width(Weight::Regular, 12, &fitted);
            let pw = (tw + 10).clamp(24, 86);
            let ph = 16;
            let lx = (clip.left + route.label_pos.0 - pw / 2).clamp(clip.left + 4, clip.right - pw - 4);
            let ly = (clip.top + route.label_pos.1 - ph / 2).clamp(clip.top + 28, clip.bottom - ph - 4);
            let pill = Rect::from_xywh(lx, ly, pw, ph);
            surf.fill_rounded_rect(
                pill,
                4,
                if selected {
                    Color::rgb(20, 52, 74)
                } else {
                    Color::rgb(20, 31, 48)
                },
            );
            surf.draw_rounded_outline(
                pill,
                4,
                if selected {
                    Color::rgb(56, 232, 248)
                } else {
                    Color::rgb(64, 86, 114)
                },
            );
            draw_text_centered(
                surf,
                &self.font,
                Weight::Regular,
                12,
                pill,
                3,
                &fitted,
                if selected {
                    Color::rgb(240, 253, 255)
                } else {
                    Color::rgb(218, 230, 245)
                },
            );
        }
    }

    fn draw_node(&self, surf: &mut SurfaceMut<'_>, n: &DiagramNode, clip: Rect) {
        let rect = Rect::from_xywh(clip.left + n.x, clip.top + n.y, n.w, n.h);
        let acc = accent_spec(n.color_idx);
        let fill = c(acc.fill);
        let cap = c(acc.cap_fill);
        let stroke = c(acc.stroke);
        let selected = self.doc.selected_node == Some(n.id);
        let shadow_rect = rect.translate(2, 3);
        let shadow_col = Color::rgb(7, 11, 19);

        match n.shape {
            NodeShape::Rect => {
                surf.fill_rounded_rect(shadow_rect, 4, shadow_col);
                surf.fill_rounded_rect(rect, 4, fill);
                // Top accent bar inside rect
                surf.fill_rect(
                    Rect::from_xywh(rect.left + 2, rect.top + 1, rect.width() - 4, 3).intersect(clip),
                    stroke,
                );
                if self.doc.mode == DiagramMode::Erd {
                    surf.fill_rect(
                        Rect::from_xywh(rect.left + 4, rect.top + 16, rect.width() - 8, 1)
                            .intersect(clip),
                        Color::rgb(64, 84, 110),
                    );
                }
                surf.draw_rounded_outline(rect, 4, stroke);
                if selected {
                    let outer = Rect::new(rect.left - 2, rect.top - 2, rect.right + 2, rect.bottom + 2);
                    surf.draw_rounded_outline(outer, 6, Color::rgb(255, 255, 255));
                }
            }
            NodeShape::Rounded => {
                surf.fill_rounded_rect(shadow_rect, 11, shadow_col);
                surf.fill_rounded_rect(rect, 11, fill);
                surf.draw_rounded_outline(rect, 11, stroke);
                if selected {
                    let outer = Rect::new(rect.left - 2, rect.top - 2, rect.right + 2, rect.bottom + 2);
                    surf.draw_rounded_outline(outer, 13, Color::rgb(255, 255, 255));
                }
            }
            NodeShape::Stadium => {
                let r = rect.height() / 2;
                surf.fill_rounded_rect(shadow_rect, r, shadow_col);
                surf.fill_rounded_rect(rect, r, fill);
                surf.draw_rounded_outline(rect, r, stroke);
                if selected {
                    let outer = Rect::new(rect.left - 2, rect.top - 2, rect.right + 2, rect.bottom + 2);
                    surf.draw_rounded_outline(outer, r + 2, Color::rgb(255, 255, 255));
                }
            }
            NodeShape::Diamond => {
                surf_fill_diamond(surf, shadow_rect, shadow_col, clip);
                surf_fill_diamond(surf, rect, fill, clip);
                surf_stroke_diamond(surf, rect, if selected { 2 } else { 1 }, stroke, clip);
                if selected {
                    let outer = Rect::new(rect.left - 2, rect.top - 2, rect.right + 2, rect.bottom + 2);
                    surf_stroke_diamond(surf, outer, 1, Color::rgb(255, 255, 255), clip);
                }
            }
            NodeShape::Cylinder => {
                let rx = rect.width() / 2;
                let ry = 8;
                let cx = rect.left + rx;
                let top_cy = rect.top + ry;
                let bot_cy = rect.bottom - ry;
                // Shadow
                surf_fill_ellipse(surf, cx + 2, bot_cy + 3, rx, ry, shadow_col, clip);
                // Body
                surf_fill_ellipse(surf, cx, bot_cy, rx, ry, fill, clip);
                surf.fill_rect(
                    Rect::new(rect.left, top_cy, rect.right, bot_cy).intersect(clip),
                    fill,
                );
                surf_fill_ellipse(surf, cx, top_cy, rx, ry, cap, clip);
                let t = if selected { 2 } else { 1 };
                surf_draw_line_thick(surf, rect.left, top_cy, rect.left, bot_cy, t, false, stroke, clip);
                surf_draw_line_thick(
                    surf,
                    rect.right - 1,
                    top_cy,
                    rect.right - 1,
                    bot_cy,
                    t,
                    false,
                    stroke,
                    clip,
                );
                surf_stroke_ellipse(surf, cx, bot_cy, rx, ry, t, true, stroke, clip);
                surf_stroke_ellipse(surf, cx, top_cy, rx, ry, t, false, stroke, clip);
                if selected {
                    let outer = Rect::new(rect.left - 2, rect.top - 2, rect.right + 2, rect.bottom + 2);
                    surf.draw_rounded_outline(outer, 8, Color::rgb(255, 255, 255));
                }
            }
        }

        // Crisp centered node text with strict shape-aware horizontal padding
        let text_rect = match n.shape {
            NodeShape::Diamond => Rect::new(
                rect.left + rect.width() / 6,
                rect.top + 6,
                rect.right - rect.width() / 6,
                rect.bottom - 6,
            ),
            NodeShape::Cylinder => Rect::new(rect.left + 6, rect.top + 14, rect.right - 6, rect.bottom - 4),
            NodeShape::Stadium => Rect::new(rect.left + 10, rect.top + 2, rect.right - 10, rect.bottom - 2),
            _ => Rect::new(rect.left + 6, rect.top + 4, rect.right - 6, rect.bottom - 2),
        };
        draw_text_centered(
            surf,
            &self.font,
            Weight::Bold,
            12,
            text_rect,
            2,
            &n.label,
            Color::rgb(248, 250, 252),
        );
    }

    fn draw_mermaid_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(MERMAID_PANEL_RECT, c(p.surface));
        surf.fill_rect(MERMAID_HEADER_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(
                MERMAID_PANEL_RECT.right - 1,
                MERMAID_PANEL_RECT.top,
                MERMAID_PANEL_RECT.right,
                MERMAID_PANEL_RECT.bottom,
            ),
            c(p.line),
        );

        let hdr_lbl = if self.doc.mermaid_dirty {
            "LIVE MERMAID (.mmd)  [MODIFIED]"
        } else {
            "LIVE MERMAID (.mmd)  [SYNCED]"
        };
        let hdr_rect = Rect::from_xywh(10, 415, 314, 22);
        let fitted_hdr = fit_text_ellipsis(Weight::Bold, 12, hdr_lbl, hdr_rect.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            hdr_rect.left,
            hdr_rect.top + (hdr_rect.height() - FONT_H) / 2,
            &fitted_hdr,
            if self.doc.mermaid_dirty {
                Color::rgb(251, 191, 36)
            } else {
                Color::rgb(34, 211, 238)
            },
            hdr_rect,
        );

        self.draw_accent_pill(
            surf,
            layout::apply_mmd_rect(),
            "Apply .mmd",
            if self.doc.mermaid_dirty {
                Color::rgb(180, 83, 9)
            } else {
                Color::rgb(15, 118, 110)
            },
            if self.doc.mermaid_dirty {
                Color::rgb(251, 191, 36)
            } else {
                Color::rgb(52, 211, 153)
            },
            self.hover == Some(UiTarget::ApplyMmd),
        );
        self.draw_pill(
            surf,
            layout::sync_mmd_rect(),
            "Sync Code",
            false,
            true,
            self.hover == Some(UiTarget::SyncMmd),
            p,
        );
        self.draw_pill(
            surf,
            layout::demo_mmd_rect(),
            "Demo .mmd",
            false,
            true,
            self.hover == Some(UiTarget::DemoMmd),
            p,
        );
        self.draw_pill(
            surf,
            layout::reload_preset_rect(),
            "Reload",
            false,
            true,
            self.hover == Some(UiTarget::ReloadPreset),
            p,
        );

        // Code box
        let ed = MERMAID_EDITOR_RECT;
        let focused = self.doc.focus == FocusField::MermaidCode;
        surf.fill_rounded_rect(ed, 4, Color::rgb(12, 19, 30));
        surf.draw_rounded_outline(
            ed,
            4,
            if focused {
                Color::rgb(34, 211, 238)
            } else {
                c(p.line)
            },
        );
        // Line-number gutter
        surf.fill_rect(
            Rect::from_xywh(ed.left + 1, ed.top + 1, 28, ed.height() - 2),
            Color::rgb(18, 28, 43),
        );
        surf.fill_rect(
            Rect::from_xywh(ed.left + 29, ed.top + 1, 1, ed.height() - 2),
            Color::rgb(38, 54, 74),
        );

        let lines: Vec<&str> = self.doc.mermaid_text.lines().collect();
        let max_rows = 6usize;
        let scroll = self.doc.mermaid_scroll.min(lines.len().saturating_sub(1));
        for row in 0..max_rows {
            let lidx = scroll + row;
            if lidx >= lines.len() {
                break;
            }
            let ly = ed.top + 4 + (row as i32) * 16;
            let num_s = format!("{:02}", lidx + 1);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                ed.left + 6,
                ly,
                &num_s,
                Color::rgb(100, 124, 150),
                ed,
            );
            let raw = lines[lidx];
            let trim = raw.trim_start();
            let line_col = if trim.starts_with("flowchart")
                || trim.starts_with("graph")
                || trim.starts_with("sequenceDiagram")
                || trim.starts_with("erDiagram")
                || trim.starts_with("participant")
            {
                Color::rgb(56, 224, 248)
            } else if trim.starts_with("%%") {
                Color::rgb(120, 140, 165)
            } else if trim.contains("-->")
                || trim.contains("-.->")
                || trim.contains("->>")
                || trim.contains("-->>")
                || trim.contains("||--")
            {
                Color::rgb(226, 238, 250)
            } else {
                Color::rgb(203, 213, 225)
            };
            let code_clip = Rect::new(ed.left + 34, ly, ed.right - 8, (ly + 16).min(ed.bottom - 2));
            let fitted = fit_text_ellipsis(Weight::Regular, 12, raw, code_clip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                code_clip.left,
                ly,
                &fitted,
                line_col,
                code_clip,
            );
        }
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.surface));

        let x0 = 648;
        let w = 224;

        // ---- Section 1: NODE INSPECTOR ----
        let node_hdr = if let Some(n) = self.doc.selected_node_ref() {
            let idx = self
                .doc
                .nodes
                .iter()
                .position(|x| x.id == n.id)
                .map(|i| i + 1)
                .unwrap_or(1);
            format!("NODE INSPECTOR   {} ({}/{})", n.code_id, idx, self.doc.nodes.len())
        } else {
            String::from("NODE INSPECTOR")
        };
        let hdr1_rect = Rect::from_xywh(x0, 73, w, 17);
        let fitted_h1 = fit_text_ellipsis(Weight::Bold, 12, &node_hdr, w);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            x0,
            73,
            &fitted_h1,
            Color::rgb(34, 211, 238),
            hdr1_rect,
        );

        let has_nodes = !self.doc.nodes.is_empty();
        let sel_node = self.doc.selected_node_ref();
        self.draw_pill(
            surf,
            layout::prev_node_rect(),
            "< Prev",
            false,
            has_nodes,
            self.hover == Some(UiTarget::PrevNode),
            p,
        );
        self.draw_pill(
            surf,
            layout::next_node_rect(),
            "Next >",
            false,
            has_nodes,
            self.hover == Some(UiTarget::NextNode),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::del_node_rect(),
            "Del Node",
            Color::rgb(127, 29, 29),
            Color::rgb(248, 113, 113),
            self.hover == Some(UiTarget::DeleteNode),
        );

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            x0,
            120,
            "Node Label",
            c(p.muted),
            INSPECTOR_RECT,
        );
        self.draw_textbox(
            surf,
            layout::node_label_rect(),
            sel_node.map(|n| n.label.as_str()).unwrap_or(""),
            "Type node label...",
            self.doc.focus == FocusField::NodeLabel,
            p,
        );

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            x0,
            166,
            "Node Shape",
            c(p.muted),
            INSPECTOR_RECT,
        );
        for (i, sh) in NodeShape::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::shape_rect(i),
                sh.short_label(),
                sel_node.map(|n| n.shape) == Some(sh),
                sel_node.is_some(),
                self.hover == Some(UiTarget::Shape(i)),
                p,
            );
        }

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            x0,
            210,
            "Accent Color",
            c(p.muted),
            INSPECTOR_RECT,
        );
        for (i, acc) in ACCENT_PALETTE.iter().enumerate() {
            let sr = layout::color_rect(i);
            let active = sel_node.map(|n| n.color_idx) == Some(i);
            surf.fill_rounded_rect(sr, 4, c(acc.stroke));
            if active {
                surf.draw_rounded_outline(sr, 4, Color::rgb(255, 255, 255));
                let inner = Rect::new(sr.left + 2, sr.top + 2, sr.right - 2, sr.bottom - 2);
                surf.draw_rounded_outline(inner, 3, Color::rgb(15, 23, 36));
            } else if self.hover == Some(UiTarget::Color(i)) {
                surf.draw_rounded_outline(sr, 4, Color::rgb(226, 232, 240));
            } else {
                surf.draw_rounded_outline(sr, 4, c(p.line));
            }
        }

        self.draw_pill(
            surf,
            layout::nudge_left_rect(),
            "<",
            false,
            sel_node.is_some(),
            self.hover == Some(UiTarget::NudgeLeft),
            p,
        );
        self.draw_pill(
            surf,
            layout::nudge_right_rect(),
            ">",
            false,
            sel_node.is_some(),
            self.hover == Some(UiTarget::NudgeRight),
            p,
        );
        self.draw_pill(
            surf,
            layout::nudge_up_rect(),
            "^",
            false,
            sel_node.is_some(),
            self.hover == Some(UiTarget::NudgeUp),
            p,
        );
        self.draw_pill(
            surf,
            layout::nudge_down_rect(),
            "v",
            false,
            sel_node.is_some(),
            self.hover == Some(UiTarget::NudgeDown),
            p,
        );
        self.draw_pill(
            surf,
            layout::dup_node_rect(),
            "Dup Node",
            false,
            sel_node.is_some(),
            self.hover == Some(UiTarget::DuplicateNode),
            p,
        );

        surf.fill_rect(Rect::from_xywh(x0, 284, w, 1), c(p.line));

        // ---- Section 2: EDGE & CONNECTIONS ----
        let sel_edge = self.doc.selected_edge_ref();
        let edge_hdr = if let Some(e) = sel_edge {
            let fc = self
                .doc
                .node_by_id(e.from)
                .map(|n| n.code_id.as_str())
                .unwrap_or("?");
            let tc = self
                .doc
                .node_by_id(e.to)
                .map(|n| n.code_id.as_str())
                .unwrap_or("?");
            format!("EDGES   {fc}->{tc} ({}/{})", self.doc.edges.iter().position(|x| x.id == e.id).map(|i| i + 1).unwrap_or(1), self.doc.edges.len())
        } else {
            String::from("EDGES & CONNECTIONS")
        };
        let hdr2_rect = Rect::from_xywh(x0, 290, w, 17);
        let fitted_h2 = fit_text_ellipsis(Weight::Bold, 12, &edge_hdr, w);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            x0,
            290,
            &fitted_h2,
            Color::rgb(129, 140, 248),
            hdr2_rect,
        );

        let has_edges = !self.doc.edges.is_empty();
        self.draw_pill(
            surf,
            layout::prev_edge_rect(),
            "< Edge",
            false,
            has_edges,
            self.hover == Some(UiTarget::PrevEdge),
            p,
        );
        self.draw_pill(
            surf,
            layout::next_edge_rect(),
            "Edge >",
            false,
            has_edges,
            self.hover == Some(UiTarget::NextEdge),
            p,
        );
        self.draw_pill(
            surf,
            layout::del_edge_rect(),
            "Del Edge",
            false,
            sel_edge.is_some(),
            self.hover == Some(UiTarget::DeleteEdge),
            p,
        );

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            x0,
            336,
            "Edge Label",
            c(p.muted),
            INSPECTOR_RECT,
        );
        self.draw_textbox(
            surf,
            layout::edge_label_rect(),
            sel_edge.map(|e| e.label.as_str()).unwrap_or(""),
            "Edge label...",
            self.doc.focus == FocusField::EdgeLabel,
            p,
        );

        let tgt_label = self
            .doc
            .connect_target_node()
            .map(|n| format!("To: {}", n.code_id))
            .unwrap_or_else(|| String::from("To: -"));
        self.draw_pill(
            surf,
            layout::cycle_target_rect(),
            &tgt_label,
            false,
            self.doc.nodes.len() >= 2,
            self.hover == Some(UiTarget::CycleTarget),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::connect_target_rect(),
            "Connect ->",
            Color::rgb(49, 46, 129),
            Color::rgb(129, 140, 248),
            self.hover == Some(UiTarget::ConnectTarget),
        );

        self.draw_pill(
            surf,
            layout::reverse_edge_rect(),
            "Reverse",
            false,
            sel_edge.is_some(),
            self.hover == Some(UiTarget::ReverseEdge),
            p,
        );
        self.draw_pill(
            surf,
            layout::dashed_edge_rect(),
            "Dashed",
            sel_edge.map(|e| e.dashed).unwrap_or(false),
            sel_edge.is_some(),
            self.hover == Some(UiTarget::ToggleDashed),
            p,
        );
        self.draw_pill(
            surf,
            layout::grid_toggle_rect(),
            "Grid",
            self.doc.show_grid,
            true,
            self.hover == Some(UiTarget::ToggleGrid),
            p,
        );

        surf.fill_rect(Rect::from_xywh(x0, 441, w, 1), c(p.line));

        // ---- Section 3: PROJECT & MERMAID I/O ----
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            x0,
            446,
            "PROJECT PATH",
            Color::rgb(52, 211, 153),
            INSPECTOR_RECT,
        );
        self.draw_textbox(
            surf,
            layout::path_input_rect(),
            &self.doc.file_path,
            "/home/diagram.chart.json",
            self.doc.focus == FocusField::FilePath,
            p,
        );
        self.draw_pill(
            surf,
            layout::load_mmd_rect(),
            "Load .mmd",
            false,
            true,
            self.hover == Some(UiTarget::LoadMmd),
            p,
        );
        self.draw_pill(
            surf,
            layout::new_diagram_rect(),
            "New Blank",
            false,
            true,
            self.hover == Some(UiTarget::NewDiagram),
            p,
        );

        // Live Summary Badge
        let sum_rect = layout::summary_badge_rect();
        surf.fill_rounded_rect(sum_rect, 4, c(p.inset));
        surf.draw_rounded_outline(sum_rect, 4, c(p.line));
        let summary = format!(
            "{}N · {}E · {} · {} · Undo {}",
            self.doc.nodes.len(),
            self.doc.edges.len(),
            self.doc.layout_dir.code(),
            if self.doc.orthogonal { "Ortho" } else { "Direct" },
            self.doc.undo_stack.len()
        );
        draw_text_centered(
            surf,
            &self.font,
            Weight::Regular,
            12,
            sum_rect,
            4,
            &summary,
            c(p.muted),
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let sel_info = self
            .doc
            .selected_node_ref()
            .map(|n| format!("Sel: {} ({},{})", n.code_id, n.x, n.y))
            .unwrap_or_else(|| String::from("Sel: none"));
        let line = format!(
            "{} {}  |  {}  |  Snap:{}  |  {}",
            self.doc.mode.full_name(),
            self.doc.layout_dir.code(),
            sel_info,
            if self.doc.snap_to_grid { "16px" } else { "Off" },
            self.doc.status
        );
        let fitted = fit_text_ellipsis(Weight::Regular, 12, &line, STATUS_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + (STATUS_RECT.height() - FONT_H) / 2,
            &fitted,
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
        "ChartCraft",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees safe 64 KiB bare-metal user stack usage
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
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let act_id = act.act_id;
                    let ts = now_ms();
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("chartcraft"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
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
                    let inner_logs = core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    for e in inner_logs.entries() {
                        app.doc.sem_log.record(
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
                                    let ts = now_ms();
                                    let (cx, cy) = layout::window_to_canvas(p.x, p.y);
                                    if app.doc.begin_canvas_press(cx, cy) {
                                        let detail = app.doc.status.clone();
                                        app.doc.sem_log.log_human(
                                            ts,
                                            semantic::NID_CANVAS,
                                            "canvas.click",
                                            "Diagram Canvas",
                                            &detail,
                                        );
                                    }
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
                                    user_interaction = true;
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
                            let detail = app.doc.status.clone();
                            app.doc.sem_log.log_human(
                                now_ms(),
                                semantic::NID_CANVAS,
                                "node.drag",
                                "Diagram Canvas",
                                &detail,
                            );
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if MERMAID_PANEL_RECT.contains_point(p.x, p.y) {
                            let line_cnt = app.doc.mermaid_text.lines().count();
                            let ts = now_ms();
                            if p.wheel < 0 && app.doc.mermaid_scroll + 1 < line_cnt {
                                app.doc.mermaid_scroll += 1;
                                app.doc.sem_log.log_human(
                                    ts,
                                    semantic::NID_MERMAID_SCROLL,
                                    "wheel.scroll",
                                    "Mermaid Source",
                                    "down",
                                );
                                redraw = true;
                            } else if p.wheel > 0 && app.doc.mermaid_scroll > 0 {
                                app.doc.mermaid_scroll -= 1;
                                app.doc.sem_log.log_human(
                                    ts,
                                    semantic::NID_MERMAID_SCROLL,
                                    "wheel.scroll",
                                    "Mermaid Source",
                                    "up",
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
            app.draw(&mut client, &mut win, user_interaction);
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
