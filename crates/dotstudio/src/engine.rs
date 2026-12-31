//! DotStudio Pro — Core pixel-art & sprite-animation editing engine.
//! Pure-integer (`#![deny(clippy::float_arithmetic)]`), heap-allocated, 24-level Undo/Redo.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::{parent_dir, FsBackend, RgbaImage};

#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

use crate::export::{
    deserialize_project_json, render_animated_gif, render_atlas_json, render_spritesheet_png,
    serialize_project_json, ProjectSnapshot,
};
use crate::model::{
    composite_frame, composite_frame_with_onion, default_palette, export_palette_gpl,
    export_palette_hex, export_palette_jasc_pal, parse_hex_argb, parse_palette_auto,
    retro_sunset_palette, shade_pixel, DitherPattern, FocusField, LayerBuf, LayerMeta,
    PaletteColor, ShadeMode, SpriteFrame, Tool, DEFAULT_H, DEFAULT_W, LAYER_CHAR, LAYER_COUNT,
    MAX_CANVAS_DIM, TRANSPARENT,
};
use crate::showcase::build_knight_showcase;

pub const MAX_UNDO: usize = 24;
pub const MAX_FRAMES: usize = 32;
pub const MAX_TIMELINE_COLS: usize = 12;
pub const MIN_ZOOM: i32 = 4;
pub const MAX_ZOOM: i32 = 16;

#[derive(Debug, Clone)]
struct UndoSnapshot {
    width: u32,
    height: u32,
    frames: Vec<SpriteFrame>,
    layers: [LayerMeta; LAYER_COUNT],
    current_frame: usize,
    active_layer: usize,
}

#[derive(Debug, Clone)]
pub enum ActiveDrag {
    Pencil {
        base: LayerBuf,
        trail: Vec<(i32, i32)>,
        last_raw: (i32, i32),
        color: u32,
        pixel_perfect: bool,
    },
    Eraser {
        last: (i32, i32),
    },
    Dither {
        last: (i32, i32),
        color: u32,
        invert_mask: bool,
    },
    Shading {
        last: (i32, i32),
        mode: ShadeMode,
        visited: Vec<bool>,
    },
    Shape {
        tool: Tool,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
    },
}

pub struct DotDocument {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<SpriteFrame>,
    pub layers: [LayerMeta; LAYER_COUNT],
    pub current_frame: usize,
    pub active_layer: usize,
    pub timeline_scroll: usize,

    pub palette: Vec<PaletteColor>,
    pub palette_preset_idx: usize,
    pub fg_idx: usize,
    pub bg_idx: usize,
    pub fg_color: u32,
    pub bg_color: u32,

    pub tool: Tool,
    pub pixel_perfect: bool,
    pub fill_shapes: bool,
    pub dither_pattern: DitherPattern,
    pub shade_mode: ShadeMode,

    pub sym_x: bool,
    pub sym_y: bool,
    pub tile_preview: bool,
    pub onion_skin: bool,
    pub grid_visible: bool,
    pub zoom: i32,

    pub fps: u16,
    pub playing: bool,
    pub loop_playback: bool,

    pub drag: Option<ActiveDrag>,
    pub cursor_px: (i32, i32),
    pub focus: FocusField,
    pub file_path: String,
    pub status: String,
    pub dirty: bool,
    pub sem_log: SemanticLogger,

    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

impl DotDocument {
    pub fn new() -> Self {
        let palette = default_palette();
        let fg_idx = 11; // Cyan Blade
        let bg_idx = 0;  // Deep Ink
        let fg_color = palette[fg_idx].to_argb();
        let bg_color = palette[bg_idx].to_argb();
        let frames = build_knight_showcase();
        let mut sem_log = SemanticLogger::new("dotstudio");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "dotstudio",
            &format!("{}x{} {}f showcase", DEFAULT_W, DEFAULT_H, frames.len()),
        );
        Self {
            width: DEFAULT_W,
            height: DEFAULT_H,
            frames,
            layers: LayerMeta::default_layers(),
            // Opens paused on Frame 2/8 with Onion Skin ON so startup screenshots & semantic
            // ui-act respond in <5ms; user clicks Play or presses Space to animate.
            current_frame: 1,
            active_layer: LAYER_CHAR,
            timeline_scroll: 0,

            palette,
            palette_preset_idx: 0,
            fg_idx,
            bg_idx,
            fg_color,
            bg_color,

            tool: Tool::Pencil,
            pixel_perfect: true,
            fill_shapes: false,
            dither_pattern: DitherPattern::Checker50,
            shade_mode: ShadeMode::Lighten,

            sym_x: false,
            sym_y: false,
            tile_preview: false,
            onion_skin: true,
            grid_visible: true,
            zoom: 10,

            fps: 8,
            playing: false,
            loop_playback: true,

            drag: None,
            cursor_px: (16, 16),
            focus: FocusField::None,
            file_path: String::from("/home/project.dot.json"),
            status: String::from("Knight 8f showcase (F2/8, Onion ON) — Space: Play, B/E/G/D/S Tools"),
            dirty: false,
            sem_log,

            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    // ========================================================================
    // Undo / Redo (24-level history)
    // ========================================================================

    fn snapshot(&self) -> UndoSnapshot {
        UndoSnapshot {
            width: self.width,
            height: self.height,
            frames: self.frames.clone(),
            layers: self.layers.clone(),
            current_frame: self.current_frame,
            active_layer: self.active_layer,
        }
    }

    fn restore(&mut self, snap: UndoSnapshot) {
        self.width = snap.width;
        self.height = snap.height;
        self.frames = snap.frames;
        self.layers = snap.layers;
        self.current_frame = snap.current_frame.min(self.frames.len().saturating_sub(1));
        self.active_layer = snap.active_layer.min(LAYER_COUNT - 1);
        self.clamp_timeline_scroll();
        self.drag = None;
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.restore(prev);
        self.status = format!("Undo ({} steps remaining)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.restore(next);
        self.status = format!("Redo ({} steps remaining)", self.redo_stack.len());
        true
    }

    // ========================================================================
    // Project / Canvas / Palette Controls
    // ========================================================================

    pub fn new_blank_project(&mut self) {
        self.push_undo();
        self.frames = vec![SpriteFrame::new(self.width, self.height, self.frame_duration_ms())];
        self.layers = LayerMeta::default_layers();
        self.current_frame = 0;
        self.active_layer = LAYER_CHAR;
        self.timeline_scroll = 0;
        self.playing = false;
        self.drag = None;
        self.status = format!("New blank {}x{} sprite", self.width, self.height);
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.width = DEFAULT_W;
        self.height = DEFAULT_H;
        self.frames = build_knight_showcase();
        self.layers = LayerMeta::default_layers();
        self.palette = default_palette();
        self.palette_preset_idx = 0;
        self.current_frame = 1;
        self.active_layer = LAYER_CHAR;
        self.timeline_scroll = 0;
        self.onion_skin = true;
        self.playing = false;
        self.zoom = 10;
        self.fps = 8;
        self.drag = None;
        self.status = String::from("Reloaded 8-frame 32x32 Knight showcase (F2/8)");
    }

    pub fn resize_canvas(&mut self, new_w: u32, new_h: u32) {
        let nw = new_w.clamp(8, MAX_CANVAS_DIM);
        let nh = new_h.clamp(8, MAX_CANVAS_DIM);
        if nw == self.width && nh == self.height {
            return;
        }
        self.push_undo();
        let ow = self.width;
        let oh = self.height;
        self.frames = self
            .frames
            .iter()
            .map(|f| f.resize(ow, oh, nw, nh))
            .collect();
        self.width = nw;
        self.height = nh;
        // Adjust zoom so canvas stays comfortably visible inside viewport
        self.zoom = match nw.max(nh) {
            0..=16 => 16,
            17..=32 => 10,
            33..=48 => 7,
            _ => 5,
        };
        self.drag = None;
        self.status = format!("Canvas resized to {}x{} (zoom {}x)", nw, nh, self.zoom);
    }

    pub fn adjust_zoom(&mut self, delta: i32) {
        self.set_zoom(self.zoom + delta);
    }

    pub fn set_zoom(&mut self, z: i32) {
        self.zoom = z.clamp(MIN_ZOOM, MAX_ZOOM);
        self.status = format!("Zoom: {}x", self.zoom);
    }

    pub fn set_swatch(&mut self, idx: usize) {
        if let Some(col) = self.palette.get(idx) {
            self.fg_idx = idx;
            self.fg_color = col.to_argb();
            self.status = format!("Color #{}: {} (#{})", idx + 1, col.name, col.hex_string());
        }
    }

    pub fn set_bg_swatch(&mut self, idx: usize) {
        if let Some(col) = self.palette.get(idx) {
            self.bg_idx = idx;
            self.bg_color = col.to_argb();
            self.status = format!("Secondary #{}: {} (#{})", idx + 1, col.name, col.hex_string());
        }
    }

    pub fn swap_fg_bg(&mut self) {
        core::mem::swap(&mut self.fg_idx, &mut self.bg_idx);
        core::mem::swap(&mut self.fg_color, &mut self.bg_color);
        self.status = String::from("Swapped primary / secondary colors");
    }

    pub fn set_fg_argb(&mut self, argb: u32) {
        self.fg_color = argb;
        if let Some(pos) = self.palette.iter().position(|c| c.to_argb() == argb) {
            self.fg_idx = pos;
        }
    }

    pub fn import_palette_text(&mut self, text: &str) -> Result<usize, String> {
        let parsed = parse_palette_auto(text)?;
        let count = parsed.len();
        self.palette = parsed;
        self.fg_idx = self.fg_idx.min(count.saturating_sub(1));
        self.bg_idx = self.bg_idx.min(count.saturating_sub(1));
        self.fg_color = self.palette[self.fg_idx].to_argb();
        self.bg_color = self.palette[self.bg_idx].to_argb();
        self.status = format!("Imported palette ({count} colors)");
        Ok(count)
    }

    pub fn cycle_builtin_palette(&mut self) {
        self.palette_preset_idx = (self.palette_preset_idx + 1) % 2;
        if self.palette_preset_idx == 0 {
            self.palette = default_palette();
            self.status = String::from("Palette: DotStudio Pro 16 Ramp");
        } else {
            self.palette = retro_sunset_palette();
            self.status = String::from("Palette: Retro Sunset 16 Ramp");
        }
        self.fg_idx = self.fg_idx.min(self.palette.len() - 1);
        self.bg_idx = self.bg_idx.min(self.palette.len() - 1);
        self.fg_color = self.palette[self.fg_idx].to_argb();
        self.bg_color = self.palette[self.bg_idx].to_argb();
    }

    pub fn toggle_sym_x(&mut self) {
        self.sym_x = !self.sym_x;
        self.status = format!("Horizontal Symmetry X: {}", if self.sym_x { "ON" } else { "OFF" });
    }

    pub fn toggle_sym_y(&mut self) {
        self.sym_y = !self.sym_y;
        self.status = format!("Vertical Symmetry Y: {}", if self.sym_y { "ON" } else { "OFF" });
    }

    pub fn toggle_tile_preview(&mut self) {
        self.tile_preview = !self.tile_preview;
        self.status = format!(
            "3x3 Seamless Tilemap Preview: {}",
            if self.tile_preview { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_onion_skin(&mut self) {
        self.onion_skin = !self.onion_skin;
        self.status = format!("Onion Skin: {}", if self.onion_skin { "ON" } else { "OFF" });
    }

    pub fn toggle_grid(&mut self) {
        self.grid_visible = !self.grid_visible;
        self.status = format!("Pixel Grid: {}", if self.grid_visible { "ON" } else { "OFF" });
    }

    pub fn toggle_pixel_perfect(&mut self) {
        self.pixel_perfect = !self.pixel_perfect;
        self.status = format!(
            "Pixel-Perfect Pencil: {}",
            if self.pixel_perfect { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_fill_shapes(&mut self) {
        self.fill_shapes = !self.fill_shapes;
        self.status = format!(
            "Shape Fill: {}",
            if self.fill_shapes { "Filled" } else { "Outline" }
        );
    }

    pub fn cycle_tool_mode(&mut self) {
        if self.tool == Tool::Shading {
            self.shade_mode = self.shade_mode.toggle();
            self.status = format!("Shading Mode: {}", self.shade_mode.label());
        } else {
            self.dither_pattern = self.dither_pattern.next();
            self.status = format!("Dither Pattern: {}", self.dither_pattern.label());
        }
    }

    pub fn toggle_loop(&mut self) {
        self.loop_playback = !self.loop_playback;
        self.status = format!("Loop Playback: {}", if self.loop_playback { "ON" } else { "OFF" });
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.status = if self.playing {
            format!("Playing ({} FPS)", self.fps)
        } else {
            format!("Paused on Frame {}/{}", self.current_frame + 1, self.frames.len())
        };
    }

    pub fn set_fps(&mut self, fps: u16) {
        self.fps = fps.clamp(1, 24);
        let dur = self.frame_duration_ms();
        for f in &mut self.frames {
            f.duration_ms = dur;
        }
        self.status = format!("Playback FPS: {} ({}ms/frame)", self.fps, dur);
    }

    pub fn frame_duration_ms(&self) -> u16 {
        (1000u32 / (self.fps.max(1) as u32)).clamp(40, 1000) as u16
    }

    pub fn step_playback(&mut self) -> bool {
        if !self.playing || self.frames.len() <= 1 {
            return false;
        }
        if self.current_frame + 1 < self.frames.len() {
            self.current_frame += 1;
            self.ensure_current_frame_visible();
            true
        } else if self.loop_playback {
            self.current_frame = 0;
            self.ensure_current_frame_visible();
            true
        } else {
            self.playing = false;
            true
        }
    }

    // ========================================================================
    // Timeline & Layer Operations
    // ========================================================================

    pub fn clamp_timeline_scroll(&mut self) {
        let max_scroll = self.frames.len().saturating_sub(MAX_TIMELINE_COLS);
        if self.timeline_scroll > max_scroll {
            self.timeline_scroll = max_scroll;
        }
    }

    pub fn ensure_current_frame_visible(&mut self) {
        if self.current_frame < self.timeline_scroll {
            self.timeline_scroll = self.current_frame;
        } else if self.current_frame >= self.timeline_scroll + MAX_TIMELINE_COLS {
            self.timeline_scroll = self.current_frame + 1 - MAX_TIMELINE_COLS;
        }
        self.clamp_timeline_scroll();
    }

    pub fn select_frame(&mut self, idx: usize) {
        if idx < self.frames.len() {
            self.current_frame = idx;
            self.drag = None;
            self.ensure_current_frame_visible();
            self.status = format!(
                "Frame {}/{} ({}ms)",
                self.current_frame + 1,
                self.frames.len(),
                self.frames[self.current_frame].duration_ms
            );
        }
    }

    pub fn first_frame(&mut self) {
        self.select_frame(0);
    }

    pub fn last_frame(&mut self) {
        let last = self.frames.len().saturating_sub(1);
        self.select_frame(last);
    }

    pub fn prev_frame(&mut self) {
        if self.frames.is_empty() {
            return;
        }
        let target = if self.current_frame > 0 {
            self.current_frame - 1
        } else {
            self.frames.len() - 1
        };
        self.select_frame(target);
    }

    pub fn next_frame(&mut self) {
        if self.frames.is_empty() {
            return;
        }
        let target = (self.current_frame + 1) % self.frames.len();
        self.select_frame(target);
    }

    pub fn insert_blank_frame(&mut self) -> bool {
        if self.frames.len() >= MAX_FRAMES {
            self.status = format!("Max {MAX_FRAMES} frames reached");
            return false;
        }
        self.push_undo();
        let insert_at = (self.current_frame + 1).min(self.frames.len());
        self.frames
            .insert(insert_at, SpriteFrame::new(self.width, self.height, self.frame_duration_ms()));
        self.current_frame = insert_at;
        self.ensure_current_frame_visible();
        self.status = format!("Inserted blank Frame {}/{}", insert_at + 1, self.frames.len());
        true
    }

    pub fn duplicate_frame(&mut self) -> bool {
        if self.frames.len() >= MAX_FRAMES {
            self.status = format!("Max {MAX_FRAMES} frames reached");
            return false;
        }
        self.push_undo();
        let cloned = self.frames[self.current_frame].clone();
        let insert_at = self.current_frame + 1;
        self.frames.insert(insert_at, cloned);
        self.current_frame = insert_at;
        self.ensure_current_frame_visible();
        self.status = format!("Duplicated Frame {}/{}", insert_at + 1, self.frames.len());
        true
    }

    pub fn delete_frame(&mut self) -> bool {
        if self.frames.len() <= 1 {
            self.status = String::from("Cannot delete last frame (use Clear instead)");
            return false;
        }
        self.push_undo();
        self.frames.remove(self.current_frame);
        if self.current_frame >= self.frames.len() {
            self.current_frame = self.frames.len() - 1;
        }
        self.ensure_current_frame_visible();
        self.status = format!(
            "Deleted frame ({} frames left)",
            self.frames.len()
        );
        true
    }

    pub fn scroll_timeline(&mut self, delta: i32) {
        if delta < 0 {
            self.timeline_scroll = self.timeline_scroll.saturating_sub((-delta) as usize);
        } else {
            self.timeline_scroll = self.timeline_scroll.saturating_add(delta as usize);
        }
        self.clamp_timeline_scroll();
    }

    pub fn toggle_layer_visible(&mut self, li: usize) {
        if li < LAYER_COUNT {
            self.layers[li].visible = !self.layers[li].visible;
            self.status = format!(
                "Layer '{}': {}",
                self.layers[li].name,
                if self.layers[li].visible { "Visible" } else { "Hidden" }
            );
        }
    }

    pub fn toggle_layer_locked(&mut self, li: usize) {
        if li < LAYER_COUNT {
            self.layers[li].locked = !self.layers[li].locked;
            self.status = format!(
                "Layer '{}': {}",
                self.layers[li].name,
                if self.layers[li].locked { "Locked" } else { "Unlocked" }
            );
        }
    }

    pub fn select_layer(&mut self, li: usize) {
        if li < LAYER_COUNT {
            self.active_layer = li;
            self.status = format!("Active Layer: {}", self.layers[li].name);
        }
    }

    pub fn clear_active_layer(&mut self) {
        if self.layers[self.active_layer].locked {
            self.status = format!("Layer '{}' is locked", self.layers[self.active_layer].name);
            return;
        }
        self.push_undo();
        self.frames[self.current_frame].layers[self.active_layer].clear();
        self.status = format!(
            "Cleared {} on Frame {}",
            self.layers[self.active_layer].name,
            self.current_frame + 1
        );
    }

    pub fn flip_active_layer_h(&mut self) {
        if self.layers[self.active_layer].locked {
            self.status = format!("Layer '{}' is locked", self.layers[self.active_layer].name);
            return;
        }
        self.push_undo();
        self.frames[self.current_frame].layers[self.active_layer]
            .flip_horizontal(self.width, self.height);
        self.status = String::from("Flipped active layer horizontally");
    }

    pub fn flip_active_layer_v(&mut self) {
        if self.layers[self.active_layer].locked {
            self.status = format!("Layer '{}' is locked", self.layers[self.active_layer].name);
            return;
        }
        self.push_undo();
        self.frames[self.current_frame].layers[self.active_layer]
            .flip_vertical(self.width, self.height);
        self.status = String::from("Flipped active layer vertically");
    }

    // ========================================================================
    // Pixel-Art Drawing Primitives (Pure Integer + Symmetry + Tile Wrap)
    // ========================================================================

    #[inline]
    fn normalize_coord(&self, x: i32, y: i32) -> Option<(u32, u32)> {
        let wi = self.width as i32;
        let hi = self.height as i32;
        if self.tile_preview {
            Some((x.rem_euclid(wi) as u32, y.rem_euclid(hi) as u32))
        } else if x >= 0 && y >= 0 && x < wi && y < hi {
            Some((x as u32, y as u32))
        } else {
            None
        }
    }

    /// Expand a canvas coordinate into 1, 2, or 4 symmetry-mirrored points.
    pub fn symmetry_coords(&self, x: i32, y: i32) -> Vec<(u32, u32)> {
        let Some((ux, uy)) = self.normalize_coord(x, y) else {
            return Vec::new();
        };
        let mut pts = Vec::with_capacity(4);
        pts.push((ux, uy));
        let mx = self.width - 1 - ux;
        let my = self.height - 1 - uy;
        if self.sym_x && !pts.contains(&(mx, uy)) {
            pts.push((mx, uy));
        }
        if self.sym_y && !pts.contains(&(ux, my)) {
            pts.push((ux, my));
        }
        if self.sym_x && self.sym_y && !pts.contains(&(mx, my)) {
            pts.push((mx, my));
        }
        pts
    }

    fn plot_with_symmetry_into(
        buf: &mut LayerBuf,
        w: u32,
        h: u32,
        sym_x: bool,
        sym_y: bool,
        tile_wrap: bool,
        x: i32,
        y: i32,
        color: u32,
    ) {
        let wi = w as i32;
        let hi = h as i32;
        let (ux, uy) = if tile_wrap {
            (x.rem_euclid(wi) as u32, y.rem_euclid(hi) as u32)
        } else if x >= 0 && y >= 0 && x < wi && y < hi {
            (x as u32, y as u32)
        } else {
            return;
        };
        buf.set(w, h, ux, uy, color);
        let mx = w - 1 - ux;
        let my = h - 1 - uy;
        if sym_x {
            buf.set(w, h, mx, uy, color);
        }
        if sym_y {
            buf.set(w, h, ux, my, color);
        }
        if sym_x && sym_y {
            buf.set(w, h, mx, my, color);
        }
    }

    pub fn plot_pixel(&mut self, x: i32, y: i32, color: u32) {
        if self.layers[self.active_layer].locked {
            return;
        }
        let w = self.width;
        let h = self.height;
        let sx = self.sym_x;
        let sy = self.sym_y;
        let tw = self.tile_preview;
        let buf = &mut self.frames[self.current_frame].layers[self.active_layer];
        Self::plot_with_symmetry_into(buf, w, h, sx, sy, tw, x, y, color);
    }

    fn apply_dither_point(&mut self, x: i32, y: i32, color: u32, invert_mask: bool) {
        if self.layers[self.active_layer].locked {
            return;
        }
        let pts = self.symmetry_coords(x, y);
        let pat = self.dither_pattern;
        let w = self.width;
        let h = self.height;
        let buf = &mut self.frames[self.current_frame].layers[self.active_layer];
        for (px, py) in pts {
            let hit = pat.hits(px, py) ^ invert_mask;
            if hit {
                buf.set(w, h, px, py, color);
            }
        }
    }

    fn apply_shade_point(&mut self, x: i32, y: i32, mode: ShadeMode, visited: &mut [bool]) {
        if self.layers[self.active_layer].locked {
            return;
        }
        let pts = self.symmetry_coords(x, y);
        let w = self.width;
        let h = self.height;
        let buf = &mut self.frames[self.current_frame].layers[self.active_layer];
        for (px, py) in pts {
            let idx = (py as usize) * (w as usize) + (px as usize);
            if idx < visited.len() && !visited[idx] {
                let cur = buf.get(w, h, px, py);
                if (cur >> 24) != 0 {
                    buf.set(w, h, px, py, shade_pixel(cur, mode));
                    visited[idx] = true;
                }
            }
        }
    }

    /// Iterative heap-allocated 4-connected flood fill (zero stack recursion risk).
    pub fn flood_fill(&mut self, x: i32, y: i32, fill_color: u32) -> usize {
        if self.layers[self.active_layer].locked {
            self.status = format!("Layer '{}' is locked", self.layers[self.active_layer].name);
            return 0;
        }
        let seeds = self.symmetry_coords(x, y);
        if seeds.is_empty() {
            return 0;
        }
        self.push_undo();
        let w = self.width;
        let h = self.height;
        let buf = &mut self.frames[self.current_frame].layers[self.active_layer];
        let mut total_filled = 0usize;

        for (sx, sy) in seeds {
            let target = buf.get(w, h, sx, sy);
            if target == fill_color {
                continue;
            }
            let mut stack: Vec<(u32, u32)> = Vec::with_capacity(256);
            stack.push((sx, sy));
            while let Some((cx, cy)) = stack.pop() {
                if buf.get(w, h, cx, cy) != target {
                    continue;
                }
                buf.set(w, h, cx, cy, fill_color);
                total_filled += 1;
                if cx > 0 && buf.get(w, h, cx - 1, cy) == target {
                    stack.push((cx - 1, cy));
                }
                if cx + 1 < w && buf.get(w, h, cx + 1, cy) == target {
                    stack.push((cx + 1, cy));
                }
                if cy > 0 && buf.get(w, h, cx, cy - 1) == target {
                    stack.push((cx, cy - 1));
                }
                if cy + 1 < h && buf.get(w, h, cx, cy + 1) == target {
                    stack.push((cx, cy + 1));
                }
            }
        }
        self.status = format!("Flood fill: {total_filled} px");
        total_filled
    }

    pub fn eyedropper_at(&mut self, x: i32, y: i32, secondary: bool) -> bool {
        let Some((ux, uy)) = self.normalize_coord(x, y) else {
            return false;
        };
        let comp = composite_frame(
            self.width,
            self.height,
            &self.frames[self.current_frame],
            &self.layers,
            TRANSPARENT,
        );
        let px = comp.get(ux, uy);
        if (px >> 24) == 0 {
            self.status = format!("Picker ({ux},{uy}): transparent");
            return false;
        }
        let (r, g, b, _) = RgbaImage::unpack(px);
        let solid = RgbaImage::pack(r, g, b, 255);
        if secondary {
            self.bg_color = solid;
            if let Some(i) = self.palette.iter().position(|c| c.to_argb() == solid) {
                self.bg_idx = i;
            }
        } else {
            self.set_fg_argb(solid);
        }
        self.status = format!("Picked #{:02X}{:02X}{:02X} at ({ux},{uy})", r, g, b);
        true
    }

    // ========================================================================
    // Pointer Press / Drag / Release Lifecycle
    // ========================================================================

    pub fn begin_canvas_press(&mut self, x: i32, y: i32, secondary: bool) -> bool {
        self.focus = FocusField::None;
        self.cursor_px = (x, y);
        let active_col = if secondary { self.bg_color } else { self.fg_color };

        if self.tool == Tool::Eyedropper {
            return self.eyedropper_at(x, y, secondary);
        }
        if self.layers[self.active_layer].locked {
            self.status = format!("Layer '{}' is locked", self.layers[self.active_layer].name);
            return false;
        }

        match self.tool {
            Tool::Pencil => {
                self.push_undo();
                let base = self.frames[self.current_frame].layers[self.active_layer].clone();
                let trail = vec![(x, y)];
                self.plot_pixel(x, y, active_col);
                self.drag = Some(ActiveDrag::Pencil {
                    base,
                    trail,
                    last_raw: (x, y),
                    color: active_col,
                    pixel_perfect: self.pixel_perfect,
                });
                true
            }
            Tool::Eraser => {
                self.push_undo();
                self.plot_pixel(x, y, TRANSPARENT);
                self.drag = Some(ActiveDrag::Eraser { last: (x, y) });
                true
            }
            Tool::FloodFill => self.flood_fill(x, y, active_col) > 0,
            Tool::Dither => {
                self.push_undo();
                self.apply_dither_point(x, y, active_col, secondary);
                self.drag = Some(ActiveDrag::Dither {
                    last: (x, y),
                    color: active_col,
                    invert_mask: secondary,
                });
                true
            }
            Tool::Shading => {
                self.push_undo();
                let mode = if secondary {
                    self.shade_mode.toggle()
                } else {
                    self.shade_mode
                };
                let mut visited = vec![false; (self.width as usize) * (self.height as usize)];
                self.apply_shade_point(x, y, mode, &mut visited);
                self.drag = Some(ActiveDrag::Shading {
                    last: (x, y),
                    mode,
                    visited,
                });
                true
            }
            Tool::Line | Tool::Rect | Tool::Ellipse => {
                self.drag = Some(ActiveDrag::Shape {
                    tool: self.tool,
                    x0: x,
                    y0: y,
                    x1: x,
                    y1: y,
                    color: active_col,
                });
                true
            }
            Tool::Eyedropper => false,
        }
    }

    pub fn update_canvas_drag(&mut self, x: i32, y: i32) -> bool {
        self.cursor_px = (x, y);
        let Some(mut drag) = self.drag.take() else {
            return false;
        };
        let mut changed = false;

        match &mut drag {
            ActiveDrag::Pencil {
                base,
                trail,
                last_raw,
                color,
                pixel_perfect,
            } => {
                if *last_raw != (x, y) {
                    let seg = bresenham_points(last_raw.0, last_raw.1, x, y);
                    for pt in seg.into_iter().skip(1) {
                        if trail.last().copied() != Some(pt) {
                            trail.push(pt);
                            if *pixel_perfect {
                                prune_pixel_perfect_tail(trail);
                            }
                        }
                    }
                    *last_raw = (x, y);

                    // Re-render pruned trail cleanly onto pre-stroke snapshot
                    let mut buf = base.clone();
                    let w = self.width;
                    let h = self.height;
                    let sx = self.sym_x;
                    let sy = self.sym_y;
                    let tw = self.tile_preview;
                    for &(px, py) in trail.iter() {
                        Self::plot_with_symmetry_into(&mut buf, w, h, sx, sy, tw, px, py, *color);
                    }
                    self.frames[self.current_frame].layers[self.active_layer] = buf;
                    changed = true;
                }
            }
            ActiveDrag::Eraser { last } => {
                if *last != (x, y) {
                    let seg = bresenham_points(last.0, last.1, x, y);
                    for (px, py) in seg {
                        self.plot_pixel(px, py, TRANSPARENT);
                    }
                    *last = (x, y);
                    changed = true;
                }
            }
            ActiveDrag::Dither {
                last,
                color,
                invert_mask,
            } => {
                if *last != (x, y) {
                    let seg = bresenham_points(last.0, last.1, x, y);
                    let col = *color;
                    let inv = *invert_mask;
                    for (px, py) in seg {
                        self.apply_dither_point(px, py, col, inv);
                    }
                    *last = (x, y);
                    changed = true;
                }
            }
            ActiveDrag::Shading {
                last,
                mode,
                visited,
            } => {
                if *last != (x, y) {
                    let seg = bresenham_points(last.0, last.1, x, y);
                    let m = *mode;
                    for (px, py) in seg {
                        self.apply_shade_point(px, py, m, visited);
                    }
                    *last = (x, y);
                    changed = true;
                }
            }
            ActiveDrag::Shape { x1, y1, .. } => {
                if (*x1, *y1) != (x, y) {
                    *x1 = x;
                    *y1 = y;
                    changed = true;
                }
            }
        }

        self.drag = Some(drag);
        changed
    }

    pub fn finish_canvas_drag(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        match drag {
            ActiveDrag::Shape {
                tool,
                x0,
                y0,
                x1,
                y1,
                color,
            } => {
                self.push_undo();
                let pts = shape_points(tool, x0, y0, x1, y1, self.fill_shapes);
                for (px, py) in pts {
                    self.plot_pixel(px, py, color);
                }
                self.status = format!("Drew {} ({x0},{y0})->({x1},{y1})", tool.name());
                true
            }
            _ => true,
        }
    }

    /// Return the live preview points of an active shape drag (`Line`/`Rect`/`Ellipse`)
    /// expanded with symmetry for real-time viewport rendering.
    pub fn preview_overlay(&self) -> Option<(Vec<(u32, u32)>, u32)> {
        match &self.drag {
            Some(ActiveDrag::Shape {
                tool,
                x0,
                y0,
                x1,
                y1,
                color,
            }) => {
                let raw = shape_points(*tool, *x0, *y0, *x1, *y1, self.fill_shapes);
                let mut out = Vec::with_capacity(raw.len() * 2);
                for (px, py) in raw {
                    out.extend(self.symmetry_coords(px, py));
                }
                Some((out, *color))
            }
            _ => None,
        }
    }

    /// Composite the active frame for viewport display (including onion skin + live shape preview).
    pub fn render_viewport_image(&self) -> RgbaImage {
        let mut img = composite_frame_with_onion(
            self.width,
            self.height,
            &self.frames,
            self.current_frame,
            &self.layers,
            self.onion_skin,
            self.loop_playback,
        );
        if let Some((pts, col)) = self.preview_overlay() {
            for (x, y) in pts {
                img.set(x, y, col);
            }
        }
        img
    }

    /// Composite clean frame (no onion skin) for live mini-preview & exports.
    pub fn render_clean_current_frame(&self) -> RgbaImage {
        composite_frame(
            self.width,
            self.height,
            &self.frames[self.current_frame],
            &self.layers,
            TRANSPARENT,
        )
    }

    // ========================================================================
    // Direct Canvas Command Execution (for Semantic UI `ui-act set_value`)
    // ========================================================================

    /// Execute one or more semicolon-separated direct drawing commands on the active layer:
    /// `px X Y [#RRGGBB]`, `erase X Y`, `line X0 Y0 X1 Y1`, `rect X0 Y0 X1 Y1`,
    /// `ellipse X0 Y0 X1 Y1`, `fill X Y`, `dither X0 Y0 [X1 Y1]`, `shade X Y`,
    /// `lighten X Y`, `darken X Y`, `color #RRGGBB`, `swatch N`.
    pub fn exec_canvas_command(&mut self, script: &str) -> Result<usize, String> {
        let mut ops = 0usize;
        for raw_cmd in script.split(';') {
            let cmd = raw_cmd.trim();
            if cmd.is_empty() {
                continue;
            }
            let parts: Vec<&str> = cmd.split_whitespace().collect();
            let verb = parts[0].to_ascii_lowercase();
            match verb.as_str() {
                "px" | "pixel" | "dot" => {
                    if parts.len() < 3 {
                        return Err(String::from("Usage: px X Y [#RRGGBB]"));
                    }
                    let x: i32 = parts[1].parse().map_err(|_| String::from("Bad X"))?;
                    let y: i32 = parts[2].parse().map_err(|_| String::from("Bad Y"))?;
                    let col = if parts.len() >= 4 {
                        parse_hex_argb(parts[3]).ok_or_else(|| String::from("Bad hex color"))?
                    } else {
                        self.fg_color
                    };
                    self.push_undo();
                    self.plot_pixel(x, y, col);
                    self.cursor_px = (x, y);
                    ops += 1;
                }
                "erase" => {
                    if parts.len() < 3 {
                        return Err(String::from("Usage: erase X Y"));
                    }
                    let x: i32 = parts[1].parse().map_err(|_| String::from("Bad X"))?;
                    let y: i32 = parts[2].parse().map_err(|_| String::from("Bad Y"))?;
                    self.push_undo();
                    self.plot_pixel(x, y, TRANSPARENT);
                    ops += 1;
                }
                "line" | "rect" | "ellipse" | "oval" => {
                    if parts.len() < 5 {
                        return Err(format!("Usage: {verb} X0 Y0 X1 Y1"));
                    }
                    let x0: i32 = parts[1].parse().map_err(|_| String::from("Bad X0"))?;
                    let y0: i32 = parts[2].parse().map_err(|_| String::from("Bad Y0"))?;
                    let x1: i32 = parts[3].parse().map_err(|_| String::from("Bad X1"))?;
                    let y1: i32 = parts[4].parse().map_err(|_| String::from("Bad Y1"))?;
                    let tool = match verb.as_str() {
                        "line" => Tool::Line,
                        "rect" => Tool::Rect,
                        _ => Tool::Ellipse,
                    };
                    let col = if parts.len() >= 6 {
                        parse_hex_argb(parts[5]).ok_or_else(|| String::from("Bad hex color"))?
                    } else {
                        self.fg_color
                    };
                    self.push_undo();
                    for (px, py) in shape_points(tool, x0, y0, x1, y1, self.fill_shapes) {
                        self.plot_pixel(px, py, col);
                    }
                    ops += 1;
                }
                "fill" => {
                    if parts.len() < 3 {
                        return Err(String::from("Usage: fill X Y"));
                    }
                    let x: i32 = parts[1].parse().map_err(|_| String::from("Bad X"))?;
                    let y: i32 = parts[2].parse().map_err(|_| String::from("Bad Y"))?;
                    self.flood_fill(x, y, self.fg_color);
                    ops += 1;
                }
                "dither" => {
                    if parts.len() < 3 {
                        return Err(String::from("Usage: dither X0 Y0 [X1 Y1]"));
                    }
                    let x0: i32 = parts[1].parse().map_err(|_| String::from("Bad X0"))?;
                    let y0: i32 = parts[2].parse().map_err(|_| String::from("Bad Y0"))?;
                    let (x1, y1) = if parts.len() >= 5 {
                        (
                            parts[3].parse().map_err(|_| String::from("Bad X1"))?,
                            parts[4].parse().map_err(|_| String::from("Bad Y1"))?,
                        )
                    } else {
                        (x0, y0)
                    };
                    self.push_undo();
                    let col = self.fg_color;
                    let (ax, bx) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
                    let (ay, by) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
                    for py in ay..=by {
                        for px in ax..=bx {
                            self.apply_dither_point(px, py, col, false);
                        }
                    }
                    ops += 1;
                }
                "shade" | "lighten" | "darken" => {
                    if parts.len() < 3 {
                        return Err(format!("Usage: {verb} X Y"));
                    }
                    let x: i32 = parts[1].parse().map_err(|_| String::from("Bad X"))?;
                    let y: i32 = parts[2].parse().map_err(|_| String::from("Bad Y"))?;
                    let mode = match verb.as_str() {
                        "lighten" => ShadeMode::Lighten,
                        "darken" => ShadeMode::Darken,
                        _ => self.shade_mode,
                    };
                    self.push_undo();
                    let mut visited = vec![false; (self.width as usize) * (self.height as usize)];
                    self.apply_shade_point(x, y, mode, &mut visited);
                    ops += 1;
                }
                "color" => {
                    if parts.len() < 2 {
                        return Err(String::from("Usage: color #RRGGBB"));
                    }
                    let col = parse_hex_argb(parts[1]).ok_or_else(|| String::from("Bad hex color"))?;
                    self.set_fg_argb(col);
                    ops += 1;
                }
                "swatch" => {
                    if parts.len() < 2 {
                        return Err(String::from("Usage: swatch N"));
                    }
                    let idx: usize = parts[1].parse().map_err(|_| String::from("Bad swatch index"))?;
                    self.set_swatch(idx);
                    ops += 1;
                }
                _ => return Err(format!("Unknown canvas command '{verb}'")),
            }
        }
        if ops == 0 {
            return Err(String::from("Empty canvas command"));
        }
        self.status = format!("Executed {ops} canvas command(s)");
        Ok(ops)
    }

    // ========================================================================
    // Multi-Format Export & Lossless Project FS Operations
    // ========================================================================

    pub fn export_dir(&self) -> String {
        parent_dir(&self.file_path).unwrap_or_else(|| String::from("/home"))
    }

    fn export_path(&self, filename: &str) -> String {
        let dir = self.export_dir();
        if dir == "/" {
            format!("/{filename}")
        } else {
            format!("{dir}/{filename}")
        }
    }

    pub fn render_gif_bytes(&self) -> Vec<u8> {
        render_animated_gif(self.width, self.height, &self.frames, &self.layers, true)
    }

    pub fn render_spritesheet_bytes(&self) -> Option<(u32, u32, Vec<u8>)> {
        render_spritesheet_png(self.width, self.height, &self.frames, &self.layers)
    }

    pub fn render_atlas_string(&self) -> String {
        render_atlas_json(
            self.width,
            self.height,
            &self.frames,
            &self.layers,
            "spritesheet.png",
        )
    }

    pub fn render_gpl_string(&self) -> String {
        export_palette_gpl("DotStudio Pro Ramp", &self.palette)
    }

    pub fn render_jasc_pal_string(&self) -> String {
        export_palette_jasc_pal(&self.palette)
    }

    pub fn render_hex_string(&self) -> String {
        export_palette_hex(&self.palette)
    }

    pub fn serialize_project(&self) -> String {
        let snap = ProjectSnapshot {
            width: self.width,
            height: self.height,
            fps: self.fps,
            onion_skin: self.onion_skin,
            sym_x: self.sym_x,
            sym_y: self.sym_y,
            tile_preview: self.tile_preview,
            palette: self.palette.clone(),
            layers: self.layers.clone(),
            frames: self.frames.clone(),
        };
        serialize_project_json(&snap)
    }

    pub fn load_project_str(&mut self, json: &str) -> Result<(), String> {
        let snap = deserialize_project_json(json)?;
        self.push_undo();
        self.width = snap.width;
        self.height = snap.height;
        self.fps = snap.fps;
        self.onion_skin = snap.onion_skin;
        self.sym_x = snap.sym_x;
        self.sym_y = snap.sym_y;
        self.tile_preview = snap.tile_preview;
        self.palette = snap.palette;
        self.layers = snap.layers;
        self.frames = snap.frames;
        self.current_frame = self.current_frame.min(self.frames.len().saturating_sub(1));
        self.fg_idx = self.fg_idx.min(self.palette.len().saturating_sub(1));
        self.bg_idx = self.bg_idx.min(self.palette.len().saturating_sub(1));
        self.fg_color = self.palette[self.fg_idx].to_argb();
        self.bg_color = self.palette[self.bg_idx].to_argb();
        self.clamp_timeline_scroll();
        self.dirty = false;
        self.status = format!(
            "Loaded {}x{} ({} frames)",
            self.width,
            self.height,
            self.frames.len()
        );
        Ok(())
    }

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from("/home/project.dot.json")
        } else {
            self.file_path.clone()
        };
        let data = self.serialize_project();
        match fs.write_file(&path, data.as_bytes()) {
            Ok(()) => {
                self.dirty = false;
                self.status = format!("Saved {} ({} B)", path, data.len());
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "project.save",
                    &path,
                    &format!("{}B {}f", data.len(), self.frames.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 0, "project.save", &path, &e);
                Err(e)
            }
        }
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<String, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from("/home/project.dot.json")
        } else {
            self.file_path.clone()
        };
        let bytes = match fs.read_file(&path, 4 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 0, "project.load", &path, &e);
                return Err(e);
            }
        };
        let txt = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 project");
                self.sem_log
                    .log_error(now_ms(), 0, "project.load", &path, &err);
                return Err(err);
            }
        };
        if let Err(e) = self.load_project_str(txt) {
            self.sem_log
                .log_error(now_ms(), 0, "project.load", &path, &e);
            return Err(e);
        }
        self.status = format!("Loaded {path}");
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "project.load",
            &path,
            &format!("{}x{} {}f", self.width, self.height, self.frames.len()),
        );
        Ok(path)
    }

    pub fn export_gif_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.export_path("sprite.gif");
        let bytes = self.render_gif_bytes();
        if bytes.is_empty() {
            let err = String::from("Empty GIF output");
            self.sem_log
                .log_error(now_ms(), 0, "export.gif", &path, &err);
            return Err(err);
        }
        match fs.write_file(&path, &bytes) {
            Ok(()) => {
                self.status = format!("Exported GIF {path} ({} B)", bytes.len());
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.gif",
                    &path,
                    &format!("{}B {}f", bytes.len(), self.frames.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.gif", &path, &e);
                Err(e)
            }
        }
    }

    pub fn export_spritesheet_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.export_path("spritesheet.png");
        let (w, h, bytes) = match self.render_spritesheet_bytes() {
            Some(v) => v,
            None => {
                let err = String::from("Spritesheet render failed");
                self.sem_log
                    .log_error(now_ms(), 0, "export.sheet", &path, &err);
                return Err(err);
            }
        };
        match fs.write_file(&path, &bytes) {
            Ok(()) => {
                self.status = format!("Exported PNG {path} ({w}x{h}, {} B)", bytes.len());
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.sheet",
                    &path,
                    &format!("{w}x{h} {}B", bytes.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 0, "export.sheet", &path, &e);
                Err(e)
            }
        }
    }

    pub fn export_atlas_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.export_path("atlas.json");
        let json = self.render_atlas_string();
        match fs.write_file(&path, json.as_bytes()) {
            Ok(()) => {
                self.status = format!("Exported Atlas {path} ({} B)", json.len());
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.atlas",
                    &path,
                    &format!("{}B", json.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 0, "export.atlas", &path, &e);
                Err(e)
            }
        }
    }

    pub fn export_gpl_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.export_path("palette.gpl");
        let txt = self.render_gpl_string();
        match fs.write_file(&path, txt.as_bytes()) {
            Ok(()) => {
                self.status = format!("Exported GPL {path} ({} colors)", self.palette.len());
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.gpl",
                    &path,
                    &format!("{} colors", self.palette.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.gpl", &path, &e);
                Err(e)
            }
        }
    }

    pub fn export_hex_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.export_path("palette.hex");
        let txt = self.render_hex_string();
        match fs.write_file(&path, txt.as_bytes()) {
            Ok(()) => {
                self.status = format!("Exported HEX {path} ({} colors)", self.palette.len());
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.hex",
                    &path,
                    &format!("{} colors", self.palette.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.hex", &path, &e);
                Err(e)
            }
        }
    }

    pub fn export_jasc_pal_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.export_path("palette.pal");
        let txt = self.render_jasc_pal_string();
        match fs.write_file(&path, txt.as_bytes()) {
            Ok(()) => {
                self.status = format!("Exported PAL {path} ({} colors)", self.palette.len());
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.pal",
                    &path,
                    &format!("{} colors", self.palette.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.pal", &path, &e);
                Err(e)
            }
        }
    }

    /// Try importing `palette.gpl`, `palette.pal`, or `palette.hex` from the export directory;
    /// if none exist yet, cycles the built-in curated pixel art ramps.
    pub fn import_palette_from_fs_or_cycle(&mut self, fs: &dyn FsBackend) -> bool {
        for fname in ["palette.gpl", "palette.pal", "palette.hex"] {
            let p = self.export_path(fname);
            if let Ok(bytes) = fs.read_file(&p, 64 * 1024) {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    if let Ok(cnt) = self.import_palette_text(txt) {
                        self.status = format!("Imported {p} ({cnt} colors)");
                        self.sem_log.log_file(
                            now_ms(),
                            LogActor::App,
                            "palette.import",
                            &p,
                            &format!("{cnt} colors"),
                        );
                        return true;
                    }
                }
            }
        }
        self.cycle_builtin_palette();
        true
    }
}

// ============================================================================
// Pure-Integer Rasterization Helpers (Bresenham, Pixel-Perfect, Rect, Ellipse)
// ============================================================================

/// Standard integer Bresenham line algorithm.
pub fn bresenham_points(mut x0: i32, mut y0: i32, x1: i32, y1: i32) -> Vec<(i32, i32)> {
    let mut pts = Vec::new();
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        pts.push((x0, y0));
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
    pts
}

/// Remove redundant orthogonal L-corner pixels on the tail of a pixel-perfect pencil stroke.
/// If `a -> b -> c` forms a 1px stair-step where `a` and `c` are diagonally adjacent (`|dx|=1, |dy|=1`),
/// removing `b` produces a crisp 1-pixel pixel-art curve free of doubles.
pub fn prune_pixel_perfect_tail(trail: &mut Vec<(i32, i32)>) {
    while trail.len() >= 3 {
        let n = trail.len();
        let a = trail[n - 3];
        let b = trail[n - 2];
        let c = trail[n - 1];
        let ab_ortho = (b.0 - a.0).abs() + (b.1 - a.1).abs() == 1;
        let bc_ortho = (c.0 - b.0).abs() + (c.1 - b.1).abs() == 1;
        let ac_diag = (c.0 - a.0).abs() == 1 && (c.1 - a.1).abs() == 1;
        if ab_ortho && bc_ortho && ac_diag {
            trail.remove(n - 2);
        } else {
            break;
        }
    }
}

/// Generate pure-integer pixel coordinates for Line, Rect, or Ellipse tools.
pub fn shape_points(
    tool: Tool,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    filled: bool,
) -> Vec<(i32, i32)> {
    match tool {
        Tool::Line => bresenham_points(x0, y0, x1, y1),
        Tool::Rect => {
            let (ax, bx) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
            let (ay, by) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
            let mut pts = Vec::new();
            for y in ay..=by {
                for x in ax..=bx {
                    if filled || x == ax || x == bx || y == ay || y == by {
                        pts.push((x, y));
                    }
                }
            }
            pts
        }
        Tool::Ellipse => ellipse_points(x0, y0, x1, y1, filled),
        _ => vec![(x1, y1)],
    }
}

/// Exact symmetric pure-integer bounding-box ellipse rasterizer (0 floats, handles odd/even sizes).
pub fn ellipse_points(x0: i32, y0: i32, x1: i32, y1: i32, filled: bool) -> Vec<(i32, i32)> {
    let (ax, bx) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let (ay, by) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    if ax == bx || ay == by {
        return bresenham_points(ax, ay, bx, by);
    }

    let cx2 = (ax + bx) as i64;
    let cy2 = (ay + by) as i64;
    let rx2 = (bx - ax) as i64;
    let ry2 = (by - ay) as i64;
    let rx2_sq = rx2 * rx2;
    let ry2_sq = ry2 * ry2;
    let rhs = rx2_sq * ry2_sq;

    let inside = |px: i32, py: i32| -> bool {
        let dx2 = (px as i64) * 2 - cx2;
        let dy2 = (py as i64) * 2 - cy2;
        dx2 * dx2 * ry2_sq + dy2 * dy2 * rx2_sq <= rhs
    };

    let mut pts = Vec::new();
    for y in ay..=by {
        for x in ax..=bx {
            if !inside(x, y) {
                continue;
            }
            if filled
                || !inside(x - 1, y)
                || !inside(x + 1, y)
                || !inside(x, y - 1)
                || !inside(x, y + 1)
            {
                pts.push((x, y));
            }
        }
    }
    pts
}
