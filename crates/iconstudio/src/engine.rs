//! Core editing state machine (`IconDocument`) for IconStudio Pro:
//! - Dual pixel/geometric tools (Brush 1/2/4px, Eraser, Flood Fill, Line, Rect, Ellipse)
//! - Symmetry X/Y mirroring & live drag shape preview
//! - 10-Emblem stamp library, 16-color palette, 5 platform masks, 4 backdrop presets
//! - 24-level Undo/Redo stack (heap-allocated)
//! - Filesystem I/O via `studio_io::FsBackend` for `.icon.json`, `.ico`, `.icns`, `.svg`, `.png`

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::emblems::{
    draw_ellipse_sym, draw_line_sym, draw_rect_sym, flood_fill_sym, plot_brush_sym,
    populate_showcase_canvas, stamp_emblem,
};
use crate::export::{
    derive_export_path, deserialize_project_json, encode_icns, encode_ico, encode_png_256,
    encode_png_pack, encode_svg, serialize_project_json, ProjectData,
};
use crate::model::{
    palette_name, palette_rgb, palette_rgba, BgPreset, Canvas64, EmblemKind, FocusField,
    IconSnapshot, MaskShape, Tool, BACKDROP_THEMES, CANVAS_SIZE, MAX_UNDO, PALETTE_COUNT,
};
use crate::render_icon::{MultiSizeCache, RenderStyle};

/// Active canvas pointer drag gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragGesture {
    pub tool: Tool,
    pub start_x: i32,
    pub start_y: i32,
    pub cur_x: i32,
    pub cur_y: i32,
    pub last_x: i32,
    pub last_y: i32,
}

/// Complete application document state (always heap-boxed inside `IconApp`).
pub struct IconDocument {
    pub canvas: Canvas64,
    pub mask: MaskShape,
    pub bg_preset: BgPreset,
    pub bg_primary: u32,
    pub bg_secondary: u32,
    pub theme_idx: usize,
    pub border_enabled: bool,
    pub shadow_enabled: bool,
    pub badge_enabled: bool,
    pub grid_enabled: bool,
    pub sym_x: bool,
    pub sym_y: bool,
    pub fill_shapes: bool,
    pub tool: Tool,
    pub brush_size: u32,
    pub swatch_idx: usize,
    pub last_emblem: Option<EmblemKind>,
    pub focus: FocusField,
    pub file_path: String,
    pub cursor_px: (i32, i32),
    pub drag: Option<DragGesture>,
    pub undo_stack: Vec<IconSnapshot>,
    pub redo_stack: Vec<IconSnapshot>,
    pub previews: MultiSizeCache,
    pub status: String,
    pub last_export: String,
    pub sem_log: SemanticLogger,
    pub log_ts_ms: u64,
    pub io_actor: LogActor,
}

impl IconDocument {
    #[cfg_attr(target_os = "none", allow(dead_code))]
    pub fn new() -> Self {
        Self::new_at(0)
    }

    pub fn new_at(ts_ms: u64) -> Self {
        let mut canvas = Canvas64::new_transparent();
        populate_showcase_canvas(&mut canvas);
        let (_, bg_primary, bg_secondary) = BACKDROP_THEMES[0];
        let style = RenderStyle {
            mask: MaskShape::FreeModOsSquircle,
            bg_preset: BgPreset::DiagonalGradient,
            bg_primary,
            bg_secondary,
            border_enabled: true,
            shadow_enabled: true,
            badge_enabled: true,
        };
        let previews = MultiSizeCache::new(&canvas, &style);
        let art_px = canvas.non_transparent_count();
        let mut sem_log = SemanticLogger::new("iconstudio");
        sem_log.record(
            ts_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "iconstudio",
            &format!("64x64 art_px={art_px} mask=freemodos"),
        );
        Self {
            canvas,
            mask: style.mask,
            bg_preset: style.bg_preset,
            bg_primary,
            bg_secondary,
            theme_idx: 0,
            border_enabled: true,
            shadow_enabled: true,
            badge_enabled: true,
            grid_enabled: true,
            sym_x: false,
            sym_y: false,
            fill_shapes: true,
            tool: Tool::Brush,
            brush_size: 2,
            swatch_idx: 0,
            last_emblem: Some(EmblemKind::Rocket),
            focus: FocusField::Canvas,
            file_path: String::from("/home/icon.icon.json"),
            cursor_px: (32, 32),
            drag: None,
            undo_stack: Vec::with_capacity(MAX_UNDO),
            redo_stack: Vec::with_capacity(MAX_UNDO),
            previews,
            status: String::from("64x64 Master Icon ready — 7 live sizes | Export ICO/ICNS/SVG/PNG"),
            last_export: String::from("None"),
            sem_log,
            log_ts_ms: ts_ms,
            io_actor: LogActor::App,
        }
    }

    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.log_ts_ms = ts_ms;
    }

    pub fn set_io_actor(&mut self, actor: LogActor) {
        self.io_actor = actor;
    }

    #[inline]
    pub fn style(&self) -> RenderStyle {
        RenderStyle {
            mask: self.mask,
            bg_preset: self.bg_preset,
            bg_primary: self.bg_primary,
            bg_secondary: self.bg_secondary,
            border_enabled: self.border_enabled,
            shadow_enabled: self.shadow_enabled,
            badge_enabled: self.badge_enabled,
        }
    }

    #[inline]
    pub fn mark_dirty(&mut self) {
        self.previews.dirty = true;
    }

    pub fn refresh_previews(&mut self) {
        let style = self.style();
        self.previews.refresh_if_dirty(&self.canvas, &style);
    }

    fn capture_snapshot(&self) -> IconSnapshot {
        IconSnapshot {
            pixels: self.canvas.pixels.clone(),
            mask: self.mask,
            bg_preset: self.bg_preset,
            bg_primary: self.bg_primary,
            bg_secondary: self.bg_secondary,
            border_enabled: self.border_enabled,
            shadow_enabled: self.shadow_enabled,
            badge_enabled: self.badge_enabled,
        }
    }

    fn apply_snapshot(&mut self, snap: IconSnapshot) {
        self.canvas.pixels = snap.pixels;
        self.mask = snap.mask;
        self.bg_preset = snap.bg_preset;
        self.bg_primary = snap.bg_primary;
        self.bg_secondary = snap.bg_secondary;
        self.border_enabled = snap.border_enabled;
        self.shadow_enabled = snap.shadow_enabled;
        self.badge_enabled = snap.badge_enabled;
        self.drag = None;
        self.mark_dirty();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        let snap = self.capture_snapshot();
        self.undo_stack.push(snap);
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            let cur = self.capture_snapshot();
            if self.redo_stack.len() >= MAX_UNDO {
                self.redo_stack.remove(0);
            }
            self.redo_stack.push(cur);
            self.apply_snapshot(prev);
            self.status = format!("Undo ({} left)", self.undo_stack.len());
            true
        } else {
            self.status = String::from("Nothing to undo");
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            let cur = self.capture_snapshot();
            if self.undo_stack.len() >= MAX_UNDO {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(cur);
            self.apply_snapshot(next);
            self.status = format!("Redo ({} left)", self.redo_stack.len());
            true
        } else {
            self.status = String::from("Nothing to redo");
            false
        }
    }

    pub fn new_blank_icon(&mut self) {
        self.push_undo();
        self.canvas.clear();
        self.badge_enabled = false;
        self.last_emblem = None;
        self.mark_dirty();
        self.status = String::from("New blank 64x64 icon canvas created");
    }

    pub fn reset_showcase_demo(&mut self) {
        self.push_undo();
        populate_showcase_canvas(&mut self.canvas);
        let (_, p, s) = BACKDROP_THEMES[0];
        self.theme_idx = 0;
        self.mask = MaskShape::FreeModOsSquircle;
        self.bg_preset = BgPreset::DiagonalGradient;
        self.bg_primary = p;
        self.bg_secondary = s;
        self.border_enabled = true;
        self.shadow_enabled = true;
        self.badge_enabled = true;
        self.last_emblem = Some(EmblemKind::Rocket);
        self.mark_dirty();
        self.status = String::from("Restored showcase Rocket app icon");
    }

    pub fn clear_canvas_layer(&mut self) {
        self.push_undo();
        self.canvas.clear();
        self.last_emblem = None;
        self.mark_dirty();
        self.status = String::from("Cleared 64x64 artwork layer");
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.focus = FocusField::Canvas;
        self.drag = None;
        self.status = format!("Tool: {} ({})", tool.name(), tool.shortcut());
    }

    pub fn set_brush_size(&mut self, px: u32) {
        self.brush_size = match px {
            1 => 1,
            4 => 4,
            _ => 2,
        };
        self.status = format!("Brush size: {}px", self.brush_size);
    }

    pub fn set_swatch(&mut self, idx: usize) {
        self.swatch_idx = idx % PALETTE_COUNT;
        self.status = format!(
            "Color: {} (#{:06X})",
            palette_name(self.swatch_idx),
            palette_rgb(self.swatch_idx)
        );
    }

    pub fn set_mask(&mut self, mask: MaskShape) {
        if self.mask != mask {
            self.push_undo();
            self.mask = mask;
            self.mark_dirty();
        }
        self.status = format!("Mask: {}", mask.full_name());
    }

    pub fn set_bg_preset(&mut self, preset: BgPreset) {
        if self.bg_preset != preset {
            self.push_undo();
            self.bg_preset = preset;
            self.mark_dirty();
        }
        self.status = format!("Backdrop: {}", preset.label());
    }

    pub fn toggle_border(&mut self) {
        self.push_undo();
        self.border_enabled = !self.border_enabled;
        self.mark_dirty();
        self.status = format!("Icon Border: {}", if self.border_enabled { "ON" } else { "OFF" });
    }

    pub fn toggle_shadow(&mut self) {
        self.push_undo();
        self.shadow_enabled = !self.shadow_enabled;
        self.mark_dirty();
        self.status = format!("Drop Shadow: {}", if self.shadow_enabled { "ON" } else { "OFF" });
    }

    pub fn toggle_badge(&mut self) {
        self.push_undo();
        self.badge_enabled = !self.badge_enabled;
        self.mark_dirty();
        self.status = format!("Accent Badge: {}", if self.badge_enabled { "ON" } else { "OFF" });
    }

    pub fn toggle_grid(&mut self) {
        self.grid_enabled = !self.grid_enabled;
        self.status = format!("Pixel Grid: {}", if self.grid_enabled { "ON" } else { "OFF" });
    }

    pub fn toggle_sym_x(&mut self) {
        self.sym_x = !self.sym_x;
        self.status = format!("Symmetry X: {}", if self.sym_x { "ON" } else { "OFF" });
    }

    pub fn toggle_sym_y(&mut self) {
        self.sym_y = !self.sym_y;
        self.status = format!("Symmetry Y: {}", if self.sym_y { "ON" } else { "OFF" });
    }

    pub fn toggle_fill_shapes(&mut self) {
        self.fill_shapes = !self.fill_shapes;
        self.status = format!("Shape Fill: {}", if self.fill_shapes { "Filled" } else { "Outline" });
    }

    pub fn cycle_backdrop_theme(&mut self) {
        let next = (self.theme_idx + 1) % BACKDROP_THEMES.len();
        self.set_backdrop_theme(next);
    }

    pub fn set_backdrop_theme(&mut self, idx: usize) {
        self.push_undo();
        self.theme_idx = idx % BACKDROP_THEMES.len();
        let (name, p, s) = BACKDROP_THEMES[self.theme_idx];
        self.bg_primary = p;
        self.bg_secondary = s;
        if self.bg_preset == BgPreset::Transparent {
            self.bg_preset = BgPreset::DiagonalGradient;
        }
        self.mark_dirty();
        self.status = format!("Backdrop Theme: {name}");
    }

    pub fn nudge_artwork(&mut self, dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        self.push_undo();
        let w = CANVAS_SIZE as i32;
        let mut next = Canvas64::new_transparent();
        for y in 0..w {
            for x in 0..w {
                let sx = x - dx;
                let sy = y - dy;
                if (0..w).contains(&sx) && (0..w).contains(&sy) {
                    next.set(x, y, self.canvas.get(sx, sy));
                }
            }
        }
        self.canvas = next;
        self.mark_dirty();
        self.status = format!("Nudged artwork by ({dx},{dy})px");
    }

    pub fn plot_pixel_at(&mut self, x: i32, y: i32, erase: bool) {
        let lim = (CANVAS_SIZE as i32) - 1;
        let cx = x.clamp(0, lim);
        let cy = y.clamp(0, lim);
        self.push_undo();
        self.cursor_px = (cx, cy);
        let rgba = if erase { 0 } else { palette_rgba(self.swatch_idx) };
        plot_brush_sym(
            &mut self.canvas,
            cx,
            cy,
            self.brush_size,
            rgba,
            self.sym_x,
            self.sym_y,
        );
        self.mark_dirty();
        self.status = if erase {
            format!("Erased pixel ({cx},{cy})")
        } else {
            format!("Plotted pixel ({cx},{cy}) {}", palette_name(self.swatch_idx))
        };
    }

    pub fn draw_shape_direct(&mut self, tool: Tool, x1: i32, y1: i32, x2: i32, y2: i32) {
        let lim = (CANVAS_SIZE as i32) - 1;
        let (sx, sy) = (x1.clamp(0, lim), y1.clamp(0, lim));
        let (ex, ey) = (x2.clamp(0, lim), y2.clamp(0, lim));
        self.push_undo();
        self.cursor_px = (ex, ey);
        let rgba = palette_rgba(self.swatch_idx);
        match tool {
            Tool::Line => draw_line_sym(
                &mut self.canvas,
                sx,
                sy,
                ex,
                ey,
                self.brush_size,
                rgba,
                self.sym_x,
                self.sym_y,
            ),
            Tool::Rect => draw_rect_sym(
                &mut self.canvas,
                sx,
                sy,
                ex,
                ey,
                self.brush_size,
                rgba,
                self.fill_shapes,
                self.sym_x,
                self.sym_y,
            ),
            Tool::Ellipse => draw_ellipse_sym(
                &mut self.canvas,
                sx,
                sy,
                ex,
                ey,
                self.brush_size,
                rgba,
                self.fill_shapes,
                self.sym_x,
                self.sym_y,
            ),
            _ => plot_brush_sym(
                &mut self.canvas,
                sx,
                sy,
                self.brush_size,
                rgba,
                self.sym_x,
                self.sym_y,
            ),
        }
        self.mark_dirty();
        self.status = format!("{} ({sx},{sy})->({ex},{ey})", tool.name());
    }

    pub fn flood_fill_at(&mut self, x: i32, y: i32) -> bool {
        let lim = (CANVAS_SIZE as i32) - 1;
        let cx = x.clamp(0, lim);
        let cy = y.clamp(0, lim);
        self.cursor_px = (cx, cy);
        self.push_undo();
        let rgba = palette_rgba(self.swatch_idx);
        if flood_fill_sym(&mut self.canvas, cx, cy, rgba, self.sym_x, self.sym_y) {
            self.mark_dirty();
            self.status = format!("Flood filled at ({cx},{cy})");
            true
        } else {
            self.undo_stack.pop();
            self.status = String::from("Flood fill: target already matches color");
            false
        }
    }

    pub fn apply_swatch_to_bg_primary(&mut self) {
        self.push_undo();
        self.bg_primary = palette_rgb(self.swatch_idx);
        if self.bg_preset == BgPreset::Transparent {
            self.bg_preset = BgPreset::Solid;
        }
        self.mark_dirty();
        self.status = format!("BG Primary -> {}", palette_name(self.swatch_idx));
    }

    pub fn apply_swatch_to_bg_secondary(&mut self) {
        self.push_undo();
        self.bg_secondary = palette_rgb(self.swatch_idx);
        if self.bg_preset == BgPreset::Solid || self.bg_preset == BgPreset::Transparent {
            self.bg_preset = BgPreset::DiagonalGradient;
        }
        self.mark_dirty();
        self.status = format!("BG Accent -> {}", palette_name(self.swatch_idx));
    }

    pub fn swap_backdrop_colors(&mut self) {
        self.push_undo();
        core::mem::swap(&mut self.bg_primary, &mut self.bg_secondary);
        self.mark_dirty();
        self.status = String::from("Swapped primary and accent backdrop colors");
    }

    pub fn stamp_emblem_kind(&mut self, kind: EmblemKind) {
        self.push_undo();
        self.canvas.clear();
        let col = palette_rgb(self.swatch_idx);
        stamp_emblem(&mut self.canvas, kind, col);
        self.last_emblem = Some(kind);
        self.mark_dirty();
        self.status = format!("Stamped {} emblem ({})", kind.full_name(), palette_name(self.swatch_idx));
    }

    pub fn flip_horizontal(&mut self) {
        self.push_undo();
        self.canvas.flip_horizontal();
        self.mark_dirty();
        self.status = String::from("Flipped artwork horizontally");
    }

    pub fn flip_vertical(&mut self) {
        self.push_undo();
        self.canvas.flip_vertical();
        self.mark_dirty();
        self.status = String::from("Flipped artwork vertically");
    }

    pub fn rotate_90_cw(&mut self) {
        self.push_undo();
        self.canvas.rotate_90_cw();
        self.mark_dirty();
        self.status = String::from("Rotated artwork 90° clockwise");
    }

    /// Active drawing RGBA (`0` when Eraser is selected, active palette color otherwise).
    #[inline]
    pub fn active_draw_rgba(&self) -> u32 {
        if self.tool == Tool::Eraser {
            0
        } else {
            palette_rgba(self.swatch_idx)
        }
    }

    // ========================================================================
    // Pointer Canvas Drawing Workflow
    // ========================================================================

    pub fn begin_canvas_press(&mut self, x: i32, y: i32) {
        let lim = (CANVAS_SIZE as i32) - 1;
        let cx = x.clamp(0, lim);
        let cy = y.clamp(0, lim);
        self.cursor_px = (cx, cy);
        self.focus = FocusField::Canvas;

        match self.tool {
            Tool::FloodFill => {
                self.push_undo();
                let rgba = palette_rgba(self.swatch_idx);
                if flood_fill_sym(&mut self.canvas, cx, cy, rgba, self.sym_x, self.sym_y) {
                    self.mark_dirty();
                    self.status = format!("Flood filled at ({cx},{cy})");
                } else {
                    self.undo_stack.pop();
                    self.status = String::from("Flood fill: target already matches color");
                }
            }
            Tool::Brush | Tool::Eraser => {
                self.push_undo();
                let rgba = self.active_draw_rgba();
                plot_brush_sym(
                    &mut self.canvas,
                    cx,
                    cy,
                    self.brush_size,
                    rgba,
                    self.sym_x,
                    self.sym_y,
                );
                self.drag = Some(DragGesture {
                    tool: self.tool,
                    start_x: cx,
                    start_y: cy,
                    cur_x: cx,
                    cur_y: cy,
                    last_x: cx,
                    last_y: cy,
                });
                self.mark_dirty();
            }
            Tool::Line | Tool::Rect | Tool::Ellipse => {
                self.drag = Some(DragGesture {
                    tool: self.tool,
                    start_x: cx,
                    start_y: cy,
                    cur_x: cx,
                    cur_y: cy,
                    last_x: cx,
                    last_y: cy,
                });
            }
        }
    }

    pub fn update_canvas_drag(&mut self, x: i32, y: i32) -> bool {
        let lim = (CANVAS_SIZE as i32) - 1;
        let cx = x.clamp(0, lim);
        let cy = y.clamp(0, lim);
        self.cursor_px = (cx, cy);

        let Some(mut g) = self.drag else {
            return false;
        };
        if g.cur_x == cx && g.cur_y == cy {
            return false;
        }
        match g.tool {
            Tool::Brush | Tool::Eraser => {
                let rgba = self.active_draw_rgba();
                draw_line_sym(
                    &mut self.canvas,
                    g.last_x,
                    g.last_y,
                    cx,
                    cy,
                    self.brush_size,
                    rgba,
                    self.sym_x,
                    self.sym_y,
                );
                g.last_x = cx;
                g.last_y = cy;
                g.cur_x = cx;
                g.cur_y = cy;
                self.drag = Some(g);
                self.mark_dirty();
                true
            }
            Tool::Line | Tool::Rect | Tool::Ellipse => {
                g.cur_x = cx;
                g.cur_y = cy;
                self.drag = Some(g);
                true
            }
            Tool::FloodFill => false,
        }
    }

    pub fn finish_canvas_drag(&mut self) -> bool {
        let Some(g) = self.drag.take() else {
            return false;
        };
        match g.tool {
            Tool::Line => {
                self.push_undo();
                let rgba = palette_rgba(self.swatch_idx);
                draw_line_sym(
                    &mut self.canvas,
                    g.start_x,
                    g.start_y,
                    g.cur_x,
                    g.cur_y,
                    self.brush_size,
                    rgba,
                    self.sym_x,
                    self.sym_y,
                );
                self.mark_dirty();
                self.status = format!("Line ({},{})->({},{})", g.start_x, g.start_y, g.cur_x, g.cur_y);
                true
            }
            Tool::Rect => {
                self.push_undo();
                let rgba = palette_rgba(self.swatch_idx);
                draw_rect_sym(
                    &mut self.canvas,
                    g.start_x,
                    g.start_y,
                    g.cur_x,
                    g.cur_y,
                    self.brush_size,
                    rgba,
                    self.fill_shapes,
                    self.sym_x,
                    self.sym_y,
                );
                self.mark_dirty();
                self.status = format!("Rect ({},{})->({},{})", g.start_x, g.start_y, g.cur_x, g.cur_y);
                true
            }
            Tool::Ellipse => {
                self.push_undo();
                let rgba = palette_rgba(self.swatch_idx);
                draw_ellipse_sym(
                    &mut self.canvas,
                    g.start_x,
                    g.start_y,
                    g.cur_x,
                    g.cur_y,
                    self.brush_size,
                    rgba,
                    self.fill_shapes,
                    self.sym_x,
                    self.sym_y,
                );
                self.mark_dirty();
                self.status = format!("Ellipse ({},{})->({},{})", g.start_x, g.start_y, g.cur_x, g.cur_y);
                true
            }
            Tool::Brush | Tool::Eraser => {
                self.status = format!("{} stroke applied", g.tool.name());
                true
            }
            Tool::FloodFill => false,
        }
    }

    /// Perform a representative direct semantic stroke/action on the canvas (for AI agents).
    pub fn apply_semantic_canvas_action(&mut self) {
        match self.tool {
            Tool::Brush | Tool::Eraser => {
                self.begin_canvas_press(20, 20);
                self.update_canvas_drag(44, 44);
                self.finish_canvas_drag();
            }
            Tool::FloodFill => {
                self.begin_canvas_press(32, 32);
            }
            Tool::Line => {
                self.begin_canvas_press(16, 48);
                self.update_canvas_drag(48, 16);
                self.finish_canvas_drag();
            }
            Tool::Rect => {
                self.begin_canvas_press(18, 18);
                self.update_canvas_drag(46, 46);
                self.finish_canvas_drag();
            }
            Tool::Ellipse => {
                self.begin_canvas_press(16, 16);
                self.update_canvas_drag(48, 48);
                self.finish_canvas_drag();
            }
        }
    }

    /// Build a temporary preview canvas when dragging Line/Rect/Ellipse.
    pub fn canvas_with_drag_preview(&self) -> Option<Canvas64> {
        let g = self.drag?;
        if !matches!(g.tool, Tool::Line | Tool::Rect | Tool::Ellipse) {
            return None;
        }
        let mut tmp = self.canvas.clone();
        let rgba = palette_rgba(self.swatch_idx);
        match g.tool {
            Tool::Line => draw_line_sym(
                &mut tmp,
                g.start_x,
                g.start_y,
                g.cur_x,
                g.cur_y,
                self.brush_size,
                rgba,
                self.sym_x,
                self.sym_y,
            ),
            Tool::Rect => draw_rect_sym(
                &mut tmp,
                g.start_x,
                g.start_y,
                g.cur_x,
                g.cur_y,
                self.brush_size,
                rgba,
                self.fill_shapes,
                self.sym_x,
                self.sym_y,
            ),
            Tool::Ellipse => draw_ellipse_sym(
                &mut tmp,
                g.start_x,
                g.start_y,
                g.cur_x,
                g.cur_y,
                self.brush_size,
                rgba,
                self.fill_shapes,
                self.sym_x,
                self.sym_y,
            ),
            _ => {}
        }
        Some(tmp)
    }

    // ========================================================================
    // Project Save / Load & Industry Multi-Format Exports
    // ========================================================================

    pub fn to_project_data(&self) -> ProjectData {
        ProjectData {
            canvas: self.canvas.clone(),
            style: self.style(),
            grid_enabled: self.grid_enabled,
            sym_x: self.sym_x,
            sym_y: self.sym_y,
            fill_shapes: self.fill_shapes,
            brush_size: self.brush_size,
            swatch_idx: self.swatch_idx,
            theme_idx: self.theme_idx,
        }
    }

    pub fn serialize_project_json(&self) -> String {
        serialize_project_json(&self.to_project_data())
    }

    pub fn load_project_json_str(&mut self, json: &str) -> Result<(), String> {
        let data = deserialize_project_json(json)?;
        self.push_undo();
        self.canvas = data.canvas;
        self.mask = data.style.mask;
        self.bg_preset = data.style.bg_preset;
        self.bg_primary = data.style.bg_primary;
        self.bg_secondary = data.style.bg_secondary;
        self.border_enabled = data.style.border_enabled;
        self.shadow_enabled = data.style.shadow_enabled;
        self.badge_enabled = data.style.badge_enabled;
        self.grid_enabled = data.grid_enabled;
        self.sym_x = data.sym_x;
        self.sym_y = data.sym_y;
        self.fill_shapes = data.fill_shapes;
        self.brush_size = data.brush_size;
        self.swatch_idx = data.swatch_idx;
        self.theme_idx = data.theme_idx;
        self.drag = None;
        self.mark_dirty();
        self.status = String::from("Loaded .icon.json project");
        Ok(())
    }

    pub fn save_project_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let ts = self.log_ts_ms;
        let actor = self.io_actor;
        let path = if self.file_path.trim().is_empty() {
            String::from("/home/icon.icon.json")
        } else {
            self.file_path.clone()
        };
        let json = self.serialize_project_json();
        match fs.write_file(&path, json.as_bytes()) {
            Ok(()) => {
                self.last_export = path.clone();
                self.status = format!("Saved {} ({} B)", path, json.len());
                self.sem_log
                    .log_file(ts, actor, "proj.save", &path, &format!("{}B", json.len()));
                Ok(())
            }
            Err(e) => {
                self.sem_log.log_error(ts, 12, "proj.save", &path, &e);
                Err(e)
            }
        }
    }

    pub fn load_project_from_fs<F: FsBackend>(&mut self, fs: &F) -> Result<(), String> {
        let ts = self.log_ts_ms;
        let actor = self.io_actor;
        let path = self.file_path.clone();
        let bytes = match fs.read_file(&path, 2 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(ts, 13, "proj.load", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8");
                self.sem_log.log_error(ts, 13, "proj.load", &path, &err);
                return Err(err);
            }
        };
        if let Err(e) = self.load_project_json_str(text) {
            self.sem_log.log_error(ts, 13, "proj.load", &path, &e);
            return Err(e);
        }
        self.status = format!("Loaded {}", path);
        self.sem_log
            .log_file(ts, actor, "proj.load", &path, &format!("{}B", bytes.len()));
        Ok(())
    }

    pub fn render_ico_bytes(&self) -> Vec<u8> {
        encode_ico(&self.canvas, &self.style())
    }

    pub fn render_icns_bytes(&self) -> Vec<u8> {
        encode_icns(&self.canvas, &self.style())
    }

    pub fn render_svg_string(&self) -> String {
        encode_svg(&self.canvas, &self.style())
    }

    pub fn render_png_256_bytes(&self) -> Vec<u8> {
        encode_png_256(&self.canvas, &self.style())
    }

    pub fn render_png_pack(&self) -> Vec<(u32, Vec<u8>)> {
        encode_png_pack(&self.canvas, &self.style())
    }

    pub fn export_ico_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let ts = self.log_ts_ms;
        let actor = self.io_actor;
        let out_path = derive_export_path(&self.file_path, "app.ico");
        let bytes = self.render_ico_bytes();
        match fs.write_file(&out_path, &bytes) {
            Ok(()) => {
                self.last_export = out_path.clone();
                self.status = format!("Exported 5-size ICO -> {} ({} B)", out_path, bytes.len());
                self.sem_log.log_file(
                    ts,
                    actor,
                    "export.ico",
                    &out_path,
                    &format!("{}B 5 sizes", bytes.len()),
                );
                Ok(out_path)
            }
            Err(e) => {
                self.sem_log.log_error(ts, 14, "export.ico", &out_path, &e);
                Err(e)
            }
        }
    }

    pub fn export_icns_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let ts = self.log_ts_ms;
        let actor = self.io_actor;
        let out_path = derive_export_path(&self.file_path, "app.icns");
        let bytes = self.render_icns_bytes();
        match fs.write_file(&out_path, &bytes) {
            Ok(()) => {
                self.last_export = out_path.clone();
                self.status = format!("Exported 5-chunk ICNS -> {} ({} B)", out_path, bytes.len());
                self.sem_log.log_file(
                    ts,
                    actor,
                    "export.icns",
                    &out_path,
                    &format!("{}B 5 chunks", bytes.len()),
                );
                Ok(out_path)
            }
            Err(e) => {
                self.sem_log.log_error(ts, 15, "export.icns", &out_path, &e);
                Err(e)
            }
        }
    }

    pub fn export_svg_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let ts = self.log_ts_ms;
        let actor = self.io_actor;
        let out_path = derive_export_path(&self.file_path, "icon.svg");
        let svg = self.render_svg_string();
        match fs.write_file(&out_path, svg.as_bytes()) {
            Ok(()) => {
                self.last_export = out_path.clone();
                self.status = format!("Exported SVG -> {} ({} B)", out_path, svg.len());
                self.sem_log
                    .log_file(ts, actor, "export.svg", &out_path, &format!("{}B", svg.len()));
                Ok(out_path)
            }
            Err(e) => {
                self.sem_log.log_error(ts, 16, "export.svg", &out_path, &e);
                Err(e)
            }
        }
    }

    pub fn export_png256_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let ts = self.log_ts_ms;
        let actor = self.io_actor;
        let out_path = derive_export_path(&self.file_path, "icon_256.png");
        let bytes = self.render_png_256_bytes();
        match fs.write_file(&out_path, &bytes) {
            Ok(()) => {
                self.last_export = out_path.clone();
                self.status = format!("Exported 256x256 PNG -> {} ({} B)", out_path, bytes.len());
                self.sem_log.log_file(
                    ts,
                    actor,
                    "export.png256",
                    &out_path,
                    &format!("{}B", bytes.len()),
                );
                Ok(out_path)
            }
            Err(e) => {
                self.sem_log.log_error(ts, 17, "export.png256", &out_path, &e);
                Err(e)
            }
        }
    }

    pub fn export_png_pack_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let ts = self.log_ts_ms;
        let actor = self.io_actor;
        let pack = self.render_png_pack();
        let mut total_bytes = 0usize;
        for (sz, bytes) in &pack {
            let fname = format!("icon_{sz}.png");
            let p = derive_export_path(&self.file_path, &fname);
            if let Err(e) = fs.write_file(&p, bytes) {
                self.sem_log.log_error(ts, 18, "export.pack", &p, &e);
                return Err(e);
            }
            total_bytes += bytes.len();
        }
        let sample = derive_export_path(&self.file_path, "icon_16..256.png");
        self.last_export = sample.clone();
        self.status = format!("Exported {} PNG sizes ({} B total)", pack.len(), total_bytes);
        self.sem_log.log_file(
            ts,
            actor,
            "export.pack",
            &sample,
            &format!("{} files {}B", pack.len(), total_bytes),
        );
        Ok(pack.len())
    }
}
