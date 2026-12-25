//! Core pixel-art & multi-frame sprite animation engine (`no_std + alloc`, zero float).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::layout::MAX_FRAMES;
use crate::presets::{self, opaque, PaletteKind, PresetKind, TRANSPARENT};

pub const MIN_FPS: u8 = 2;
pub const MAX_FPS: u8 = 16;
const MAX_UNDO: usize = 40;
const SPR_MAGIC: &[u8; 4] = b"SPR1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pencil,
    Eraser,
    Bucket,
    Eyedropper,
    Line,
    Rect,
}

impl Tool {
    pub const ALL: [Self; 6] = [
        Self::Pencil,
        Self::Eraser,
        Self::Bucket,
        Self::Eyedropper,
        Self::Line,
        Self::Rect,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Pencil => "Pencil",
            Self::Eraser => "Eraser",
            Self::Bucket => "Bucket",
            Self::Eyedropper => "Picker",
            Self::Line => "Line",
            Self::Rect => "Rect",
        }
    }

    pub const fn shortcut(self) -> &'static str {
        match self {
            Self::Pencil => "B",
            Self::Eraser => "E",
            Self::Bucket => "G",
            Self::Eyedropper => "I",
            Self::Line => "L",
            Self::Rect => "R",
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Eraser,
            2 => Self::Bucket,
            3 => Self::Eyedropper,
            4 => Self::Line,
            5 => Self::Rect,
            _ => Self::Pencil,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

impl Frame {
    pub fn blank(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![TRANSPARENT; width * height],
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> u32 {
        if x < self.width && y < self.height {
            self.pixels[y * self.width + x]
        } else {
            TRANSPARENT
        }
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, color: u32) -> bool {
        if x < self.width && y < self.height {
            let idx = y * self.width + x;
            if self.pixels[idx] != color {
                self.pixels[idx] = color;
                return true;
            }
        }
        false
    }

    pub fn clear(&mut self) {
        self.pixels.fill(TRANSPARENT);
    }

    pub fn flip_horizontal(&mut self) {
        for y in 0..self.height {
            let row = &mut self.pixels[y * self.width..(y + 1) * self.width];
            row.reverse();
        }
    }

    /// Resizes frame to `(new_w, new_h)`, centering existing pixels cleanly.
    pub fn resized(&self, new_w: usize, new_h: usize) -> Self {
        let mut out = Self::blank(new_w, new_h);
        let dx = (new_w as isize - self.width as isize) / 2;
        let dy = (new_h as isize - self.height as isize) / 2;
        for y in 0..self.height {
            let ny = y as isize + dy;
            if ny < 0 || ny >= new_h as isize {
                continue;
            }
            for x in 0..self.width {
                let nx = x as isize + dx;
                if nx < 0 || nx >= new_w as isize {
                    continue;
                }
                out.set(nx as usize, ny as usize, self.get(x, y));
            }
        }
        out
    }

    pub fn non_empty_count(&self) -> usize {
        self.pixels.iter().filter(|&&p| (p >> 24) != 0).count()
    }
}

#[derive(Debug, Clone)]
struct UndoEntry {
    frame_idx: usize,
    pixels: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapeDrag {
    pub start: (usize, usize),
    pub current: (usize, usize),
    pub color: u32,
}

pub struct SpriteEngine {
    pub project_name: String,
    pub active_preset: Option<PresetKind>,
    pub width: usize,
    pub height: usize,
    pub frames: Vec<Frame>,
    pub active_frame: usize,
    pub tool: Tool,
    pub palette_kind: PaletteKind,
    pub fg_color: u32,
    pub bg_color: u32,
    pub mirror_x: bool,
    pub onion_skin: bool,
    pub show_grid: bool,
    pub playing: bool,
    pub fps: u8,
    pub cell_px: i32,
    pub modified: bool,
    pub status: String,
    pub hover_cell: Option<(usize, usize)>,
    pub stroke_last: Option<(usize, usize)>,
    pub stroke_color: u32,
    pub stroke_active: bool,
    pub shape_drag: Option<ShapeDrag>,
    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,
}

impl SpriteEngine {
    pub fn new() -> Self {
        let mut engine = Self {
            project_name: String::from("Knight Walk"),
            active_preset: Some(PresetKind::Knight),
            width: 16,
            height: 16,
            frames: vec![Frame::blank(16, 16)],
            active_frame: 0,
            tool: Tool::Pencil,
            palette_kind: PaletteKind::Studio,
            fg_color: opaque(0xF472B6),
            bg_color: opaque(0x22D3EE),
            mirror_x: false,
            onion_skin: false,
            show_grid: true,
            playing: false,
            fps: 6,
            cell_px: 18,
            modified: false,
            status: String::from("Ready - Click canvas to paint, Space to animate"),
            hover_cell: None,
            stroke_last: None,
            stroke_color: opaque(0xF472B6),
            stroke_active: false,
            shape_drag: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        engine.load_preset(PresetKind::Knight);
        engine
    }

    pub fn load_preset(&mut self, kind: PresetKind) {
        let (w, h, raw_frames, fps, palette, fg, bg) = presets::build_preset(kind);
        self.width = w;
        self.height = h;
        self.frames = raw_frames
            .into_iter()
            .map(|pixels| Frame { width: w, height: h, pixels })
            .collect();
        self.active_frame = 0;
        self.active_preset = Some(kind);
        self.project_name = kind.title().to_string();
        self.fps = fps;
        self.palette_kind = palette;
        self.fg_color = fg;
        self.bg_color = bg;
        self.cell_px = default_cell_px(w);
        self.playing = false;
        self.modified = false;
        self.stroke_active = false;
        self.stroke_last = None;
        self.shape_drag = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.status = format!(
            "Loaded preset '{}' ({}x{}, {} frames)",
            kind.title(),
            w,
            h,
            self.frames.len()
        );
    }

    pub fn current_frame(&self) -> &Frame {
        &self.frames[self.active_frame.min(self.frames.len().saturating_sub(1))]
    }

    pub fn current_frame_mut(&mut self) -> &mut Frame {
        let idx = self.active_frame.min(self.frames.len().saturating_sub(1));
        &mut self.frames[idx]
    }

    pub fn prev_frame_ref(&self) -> Option<&Frame> {
        if self.frames.len() <= 1 {
            return None;
        }
        let prev = if self.active_frame == 0 {
            self.frames.len() - 1
        } else {
            self.active_frame - 1
        };
        Some(&self.frames[prev])
    }

    pub fn next_frame_ref(&self) -> Option<&Frame> {
        if self.frames.len() <= 1 {
            return None;
        }
        let next = (self.active_frame + 1) % self.frames.len();
        Some(&self.frames[next])
    }

    pub fn palette_colors(&self) -> [u32; 24] {
        self.palette_kind.colors()
    }

    pub fn set_palette(&mut self, kind: PaletteKind) {
        self.palette_kind = kind;
        self.status = format!("Palette switched to {}", kind.name());
    }

    pub fn cycle_palette(&mut self, delta: isize) {
        let len = PaletteKind::ALL.len() as isize;
        let next = (self.palette_kind.index() as isize + delta).rem_euclid(len) as usize;
        self.set_palette(PaletteKind::from_index(next));
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.shape_drag = None;
        self.stroke_active = false;
        self.status = format!("Tool: {} ({})", tool.name(), tool.shortcut());
    }

    pub fn step_tool(&mut self, delta: isize) {
        let cur = Tool::ALL
            .iter()
            .position(|&t| t == self.tool)
            .unwrap_or(0) as isize;
        let len = Tool::ALL.len() as isize;
        let next = (cur + delta).rem_euclid(len) as usize;
        self.set_tool(Tool::from_index(next));
    }

    pub fn fg_hex_string(&self) -> String {
        format!("#{:06X}", self.fg_color & 0x00FF_FFFF)
    }

    pub fn set_fg_hex(&mut self, input: &str) -> bool {
        if let Some(color) = parse_hex_color(input) {
            self.fg_color = color;
            self.status = format!("Set FG color #{:06X}", color & 0x00FF_FFFF);
            true
        } else {
            self.status = String::from("Invalid hex color (expected #RRGGBB or #RGB)");
            false
        }
    }

    pub fn swap_colors(&mut self) {
        core::mem::swap(&mut self.fg_color, &mut self.bg_color);
        self.status = format!("Swapped colors: FG #{:06X}", self.fg_color & 0x00FF_FFFF);
    }

    pub fn pick_fg(&mut self, color: u32) {
        self.fg_color = color;
        self.status = format!("Selected FG #{:06X}", color & 0x00FF_FFFF);
    }

    pub fn pick_bg(&mut self, color: u32) {
        self.bg_color = color;
        self.status = format!("Selected BG #{:06X}", color & 0x00FF_FFFF);
    }

    pub fn toggle_mirror(&mut self) {
        self.mirror_x = !self.mirror_x;
        self.status = if self.mirror_x {
            String::from("Mirror X symmetry ON")
        } else {
            String::from("Mirror X symmetry OFF")
        };
    }

    pub fn toggle_onion(&mut self) {
        self.onion_skin = !self.onion_skin;
        self.status = if self.onion_skin {
            String::from("Onion skinning ON (Prev=Rose, Next=Cyan)")
        } else {
            String::from("Onion skinning OFF")
        };
    }

    pub fn toggle_grid(&mut self) {
        self.show_grid = !self.show_grid;
        self.status = if self.show_grid {
            String::from("Pixel grid ON")
        } else {
            String::from("Pixel grid OFF")
        };
    }

    pub fn can_zoom_in(&self) -> bool {
        self.cell_px < max_cell_px(self.width)
    }

    pub fn can_zoom_out(&self) -> bool {
        self.cell_px > min_cell_px(self.width)
    }

    pub fn can_fps_up(&self) -> bool {
        self.fps < MAX_FPS
    }

    pub fn can_fps_down(&self) -> bool {
        self.fps > MIN_FPS
    }

    pub fn zoom_in(&mut self) {
        let max_px = max_cell_px(self.width);
        let step = if self.width <= 16 { 2 } else { 1 };
        if self.cell_px < max_px {
            self.cell_px = (self.cell_px + step).min(max_px);
            self.status = format!("Zoom: {}px/cell", self.cell_px);
        } else {
            self.status = format!("Zoom at max ({}px/cell)", self.cell_px);
        }
    }

    pub fn zoom_out(&mut self) {
        let min_px = min_cell_px(self.width);
        let step = if self.width <= 16 { 2 } else { 1 };
        if self.cell_px > min_px {
            self.cell_px = (self.cell_px - step).max(min_px);
            self.status = format!("Zoom: {}px/cell", self.cell_px);
        } else {
            self.status = format!("Zoom at min ({}px/cell)", self.cell_px);
        }
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.status = if self.playing {
            format!("Playing animation ({} FPS)", self.fps)
        } else {
            format!("Paused on frame {}/{}", self.active_frame + 1, self.frames.len())
        };
    }

    pub fn set_fps_delta(&mut self, delta: i32) {
        let next = (self.fps as i32 + delta).clamp(MIN_FPS as i32, MAX_FPS as i32) as u8;
        self.fps = next;
        self.status = format!("Animation speed: {} FPS", self.fps);
    }

    pub fn step_animation(&mut self) {
        if !self.frames.is_empty() {
            self.active_frame = (self.active_frame + 1) % self.frames.len();
        }
    }

    pub fn select_frame(&mut self, idx: usize) {
        if idx < self.frames.len() {
            self.active_frame = idx;
            self.shape_drag = None;
            self.stroke_active = false;
            self.status = format!("Frame {}/{}", self.active_frame + 1, self.frames.len());
        }
    }

    pub fn step_frame(&mut self, delta: isize) {
        if self.frames.is_empty() {
            return;
        }
        let len = self.frames.len() as isize;
        let next = (self.active_frame as isize + delta).rem_euclid(len) as usize;
        self.select_frame(next);
    }

    pub fn add_blank_frame(&mut self) -> bool {
        if self.frames.len() >= MAX_FRAMES {
            self.status = format!("Max {} frames reached", MAX_FRAMES);
            return false;
        }
        let insert_at = self.active_frame + 1;
        self.frames.insert(insert_at, Frame::blank(self.width, self.height));
        self.active_frame = insert_at;
        self.modified = true;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.status = format!("Added blank frame #{}/{}", self.active_frame + 1, self.frames.len());
        true
    }

    pub fn duplicate_frame(&mut self) -> bool {
        if self.frames.len() >= MAX_FRAMES {
            self.status = format!("Max {} frames reached", MAX_FRAMES);
            return false;
        }
        let copy = self.current_frame().clone();
        let insert_at = self.active_frame + 1;
        self.frames.insert(insert_at, copy);
        self.active_frame = insert_at;
        self.modified = true;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.status = format!("Duplicated frame -> #{}/{}", self.active_frame + 1, self.frames.len());
        true
    }

    pub fn delete_frame(&mut self) -> bool {
        if self.frames.len() <= 1 {
            self.status = String::from("Cannot delete the last frame");
            return false;
        }
        self.frames.remove(self.active_frame);
        if self.active_frame >= self.frames.len() {
            self.active_frame = self.frames.len() - 1;
        }
        self.modified = true;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.status = format!("Deleted frame (now {}/{})", self.active_frame + 1, self.frames.len());
        true
    }

    pub fn move_frame(&mut self, delta: isize) -> bool {
        let target = self.active_frame as isize + delta;
        if target < 0 || target >= self.frames.len() as isize {
            return false;
        }
        let target = target as usize;
        self.frames.swap(self.active_frame, target);
        self.active_frame = target;
        self.modified = true;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.status = format!("Moved frame to #{}", self.active_frame + 1);
        true
    }

    pub fn resize_canvas(&mut self, new_dim: usize) {
        if (new_dim != 16 && new_dim != 24) || (self.width == new_dim && self.height == new_dim) {
            return;
        }
        self.frames = self
            .frames
            .iter()
            .map(|f| f.resized(new_dim, new_dim))
            .collect();
        self.width = new_dim;
        self.height = new_dim;
        self.cell_px = default_cell_px(new_dim);
        self.active_preset = None;
        self.modified = true;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.status = format!("Resized canvas to {}x{}", new_dim, new_dim);
    }

    fn push_undo(&mut self) {
        let entry = UndoEntry {
            frame_idx: self.active_frame,
            pixels: self.current_frame().pixels.clone(),
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(entry);
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(entry) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        if entry.frame_idx >= self.frames.len()
            || entry.pixels.len() != self.width * self.height
        {
            return false;
        }
        let current = UndoEntry {
            frame_idx: entry.frame_idx,
            pixels: self.frames[entry.frame_idx].pixels.clone(),
        };
        self.redo_stack.push(current);
        self.frames[entry.frame_idx].pixels = entry.pixels;
        self.active_frame = entry.frame_idx;
        self.modified = true;
        self.status = format!("Undo ({} left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(entry) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        if entry.frame_idx >= self.frames.len()
            || entry.pixels.len() != self.width * self.height
        {
            return false;
        }
        let current = UndoEntry {
            frame_idx: entry.frame_idx,
            pixels: self.frames[entry.frame_idx].pixels.clone(),
        };
        self.undo_stack.push(current);
        self.frames[entry.frame_idx].pixels = entry.pixels;
        self.active_frame = entry.frame_idx;
        self.modified = true;
        self.status = format!("Redo ({} left)", self.redo_stack.len());
        true
    }

    pub fn flip_current_frame(&mut self) {
        self.push_undo();
        self.current_frame_mut().flip_horizontal();
        self.modified = true;
        self.status = format!("Flipped frame #{} horizontally", self.active_frame + 1);
    }

    pub fn clear_current_frame(&mut self) {
        self.push_undo();
        self.current_frame_mut().clear();
        self.modified = true;
        self.status = format!("Cleared frame #{}", self.active_frame + 1);
    }

    fn plot_with_mirror(&mut self, x: usize, y: usize, color: u32) -> bool {
        let mirror = self.mirror_x;
        let w = self.width;
        let frame = self.current_frame_mut();
        let mut changed = frame.set(x, y, color);
        if mirror && x < w {
            let mx = w - 1 - x;
            changed |= frame.set(mx, y, color);
        }
        changed
    }

    /// Starts a canvas interaction at pixel `(x, y)`. `secondary` is true for right-click.
    pub fn canvas_down(&mut self, x: usize, y: usize, secondary: bool) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let paint_color = if secondary { self.bg_color } else { self.fg_color };
        match self.tool {
            Tool::Pencil => {
                self.push_undo();
                self.stroke_active = true;
                self.stroke_color = paint_color;
                self.stroke_last = Some((x, y));
                if self.plot_with_mirror(x, y, paint_color) {
                    self.modified = true;
                }
                true
            }
            Tool::Eraser => {
                self.push_undo();
                self.stroke_active = true;
                self.stroke_color = TRANSPARENT;
                self.stroke_last = Some((x, y));
                if self.plot_with_mirror(x, y, TRANSPARENT) {
                    self.modified = true;
                }
                true
            }
            Tool::Eyedropper => {
                let sample = self.current_frame().get(x, y);
                if (sample >> 24) != 0 {
                    if secondary {
                        self.pick_bg(sample);
                    } else {
                        self.pick_fg(sample);
                    }
                    self.tool = Tool::Pencil;
                } else {
                    self.status = String::from("Picked transparent pixel (kept current color)");
                }
                true
            }
            Tool::Bucket => {
                let target = self.current_frame().get(x, y);
                if target == paint_color {
                    return false;
                }
                self.push_undo();
                let mut filled = self.flood_fill_at(x, y, paint_color);
                if self.mirror_x {
                    let mx = self.width - 1 - x;
                    filled += self.flood_fill_at(mx, y, paint_color);
                }
                if filled > 0 {
                    self.modified = true;
                    self.status = format!("Bucket filled {} px", filled);
                }
                true
            }
            Tool::Line | Tool::Rect => {
                self.shape_drag = Some(ShapeDrag {
                    start: (x, y),
                    current: (x, y),
                    color: paint_color,
                });
                true
            }
        }
    }

    /// Continues a drag on the canvas.
    pub fn canvas_move(&mut self, x: usize, y: usize) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        if self.stroke_active {
            let color = self.stroke_color;
            let from = self.stroke_last.unwrap_or((x, y));
            if from == (x, y) {
                return false;
            }
            let pts = bresenham_line(from.0, from.1, x, y);
            let mut changed = false;
            for (px, py) in pts {
                changed |= self.plot_with_mirror(px, py, color);
            }
            self.stroke_last = Some((x, y));
            if changed {
                self.modified = true;
            }
            return true;
        }
        if let Some(ref mut drag) = self.shape_drag {
            if drag.current != (x, y) {
                drag.current = (x, y);
                return true;
            }
        }
        false
    }

    /// Finishes any active stroke or commits Line/Rect shape preview.
    pub fn canvas_up(&mut self) -> bool {
        let mut changed = false;
        if self.stroke_active {
            self.stroke_active = false;
            self.stroke_last = None;
            changed = true;
        }
        if let Some(drag) = self.shape_drag.take() {
            let pts = self.preview_points_for(drag);
            if !pts.is_empty() {
                self.push_undo();
                for (px, py) in pts {
                    self.plot_with_mirror(px, py, drag.color);
                }
                self.modified = true;
                changed = true;
            }
        }
        changed
    }

    /// Returns preview pixel coordinates (including mirrored counterparts if Mirror X is on).
    pub fn active_preview_points(&self) -> Option<(Vec<(usize, usize)>, u32)> {
        let drag = self.shape_drag?;
        let base = self.preview_points_for(drag);
        let mut out = Vec::with_capacity(base.len() * if self.mirror_x { 2 } else { 1 });
        for (px, py) in base {
            out.push((px, py));
            if self.mirror_x && px < self.width {
                out.push((self.width - 1 - px, py));
            }
        }
        Some((out, drag.color))
    }

    fn preview_points_for(&self, drag: ShapeDrag) -> Vec<(usize, usize)> {
        match self.tool {
            Tool::Line => bresenham_line(drag.start.0, drag.start.1, drag.current.0, drag.current.1),
            Tool::Rect => rect_outline_points(drag.start.0, drag.start.1, drag.current.0, drag.current.1),
            _ => Vec::new(),
        }
    }

    fn flood_fill_at(&mut self, sx: usize, sy: usize, replacement: u32) -> usize {
        let w = self.width;
        let h = self.height;
        if sx >= w || sy >= h {
            return 0;
        }
        let target = self.current_frame().get(sx, sy);
        if target == replacement {
            return 0;
        }
        let mut stack = vec![(sx, sy)];
        let mut count = 0usize;
        let frame = self.current_frame_mut();
        while let Some((x, y)) = stack.pop() {
            if frame.get(x, y) != target {
                continue;
            }
            frame.set(x, y, replacement);
            count += 1;
            if x > 0 {
                stack.push((x - 1, y));
            }
            if x + 1 < w {
                stack.push((x + 1, y));
            }
            if y > 0 {
                stack.push((x, y - 1));
            }
            if y + 1 < h {
                stack.push((x, y + 1));
            }
        }
        count
    }

    /// Executes a textual pixel-art command (for semantic `SetValue` on the Sprite Canvas).
    /// Supported: `"x,y"`, `"plot x,y"`, `"erase x,y"`, `"fill x,y"`,
    /// `"line x0,y0 x1,y1"`, `"rect x0,y0 x1,y1"`, `"clear"`, `"flip"`.
    pub fn apply_canvas_command(&mut self, raw: &str) -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.status = String::from("Canvas cmd: plot x,y | line x0,y0 x1,y1 | rect | fill | clear");
            return false;
        }
        let mut parts = trimmed.split_whitespace();
        let first = parts.next().unwrap_or("");
        if first.eq_ignore_ascii_case("clear") {
            self.clear_current_frame();
            return true;
        }
        if first.eq_ignore_ascii_case("flip") {
            self.flip_current_frame();
            return true;
        }

        let rest: Vec<&str> = parts.collect();
        let parse_nums = |slice: &[&str]| -> Option<Vec<usize>> {
            let mut out = Vec::new();
            for &tok in slice {
                for sub in tok.split(',') {
                    let s = sub.trim();
                    if s.is_empty() {
                        continue;
                    }
                    let v = s.parse::<usize>().ok()?;
                    out.push(v);
                }
            }
            Some(out)
        };

        // Bare "x,y" shorthand
        if first.contains(',') && rest.is_empty() {
            let Some(nums) = parse_nums(&[first]) else {
                self.status = String::from("Invalid canvas coords (use x,y)");
                return false;
            };
            if nums.len() == 2 && nums[0] < self.width && nums[1] < self.height {
                self.push_undo();
                let color = self.fg_color;
                self.plot_with_mirror(nums[0], nums[1], color);
                self.modified = true;
                self.status = format!("Plotted ({},{}) #{:06X}", nums[0], nums[1], color & 0x00FF_FFFF);
                return true;
            }
            self.status = format!("Coords out of bounds (0..{}, 0..{})", self.width, self.height);
            return false;
        }

        let Some(nums) = parse_nums(&rest) else {
            self.status = String::from("Canvas cmd: plot x,y | erase x,y | fill x,y | line | rect");
            return false;
        };

        if first.eq_ignore_ascii_case("plot") || first.eq_ignore_ascii_case("pixel") {
            if nums.len() == 2 && nums[0] < self.width && nums[1] < self.height {
                self.push_undo();
                let color = self.fg_color;
                self.plot_with_mirror(nums[0], nums[1], color);
                self.modified = true;
                self.status = format!("Plotted ({},{}) #{:06X}", nums[0], nums[1], color & 0x00FF_FFFF);
                return true;
            }
            self.status = format!("Plot coords out of bounds (0..{}, 0..{})", self.width, self.height);
            return false;
        }
        if first.eq_ignore_ascii_case("erase") {
            if nums.len() == 2 && nums[0] < self.width && nums[1] < self.height {
                self.push_undo();
                self.plot_with_mirror(nums[0], nums[1], TRANSPARENT);
                self.modified = true;
                self.status = format!("Erased ({},{})", nums[0], nums[1]);
                return true;
            }
            self.status = format!("Erase coords out of bounds (0..{}, 0..{})", self.width, self.height);
            return false;
        }
        if first.eq_ignore_ascii_case("fill") || first.eq_ignore_ascii_case("bucket") {
            if nums.len() == 2 && nums[0] < self.width && nums[1] < self.height {
                let (x, y) = (nums[0], nums[1]);
                let color = self.fg_color;
                if self.current_frame().get(x, y) == color {
                    self.status = format!("Cell ({},{}) already #{:06X}", x, y, color & 0x00FF_FFFF);
                    return true;
                }
                self.push_undo();
                let mut filled = self.flood_fill_at(x, y, color);
                if self.mirror_x {
                    let mx = self.width - 1 - x;
                    filled += self.flood_fill_at(mx, y, color);
                }
                self.modified = true;
                self.status = format!("Bucket filled {} px", filled);
                return true;
            }
            self.status = format!("Fill coords out of bounds (0..{}, 0..{})", self.width, self.height);
            return false;
        }
        if first.eq_ignore_ascii_case("line") {
            if nums.len() == 4
                && nums[0] < self.width
                && nums[1] < self.height
                && nums[2] < self.width
                && nums[3] < self.height
            {
                let pts = bresenham_line(nums[0], nums[1], nums[2], nums[3]);
                self.push_undo();
                let color = self.fg_color;
                for (px, py) in pts {
                    self.plot_with_mirror(px, py, color);
                }
                self.modified = true;
                self.status = format!("Drew line ({},{})->({},{})", nums[0], nums[1], nums[2], nums[3]);
                return true;
            }
            self.status = String::from("Line syntax: line x0,y0 x1,y1 (in canvas bounds)");
            return false;
        }
        if first.eq_ignore_ascii_case("rect") {
            if nums.len() == 4
                && nums[0] < self.width
                && nums[1] < self.height
                && nums[2] < self.width
                && nums[3] < self.height
            {
                let pts = rect_outline_points(nums[0], nums[1], nums[2], nums[3]);
                self.push_undo();
                let color = self.fg_color;
                for (px, py) in pts {
                    self.plot_with_mirror(px, py, color);
                }
                self.modified = true;
                self.status = format!("Drew rect ({},{})-({},{})", nums[0], nums[1], nums[2], nums[3]);
                return true;
            }
            self.status = String::from("Rect syntax: rect x0,y0 x1,y1 (in canvas bounds)");
            return false;
        }

        self.status = String::from("Canvas cmd: plot x,y | erase | fill | line | rect | clear | flip");
        false
    }

    /// Composes all frames side-by-side into a flat `0x00RRGGBB` sprite sheet buffer.
    /// Transparent pixels are filled with `backdrop_rgb` (`0x00RRGGBB`).
    pub fn compose_spritesheet_rgb(&self, backdrop_rgb: u32) -> (u32, u32, Vec<u32>) {
        let sheet_w = self.width * self.frames.len();
        let sheet_h = self.height;
        let mut pixels = vec![backdrop_rgb & 0x00FF_FFFF; sheet_w * sheet_h];
        for (fi, frame) in self.frames.iter().enumerate() {
            let x_off = fi * self.width;
            for y in 0..self.height {
                for x in 0..self.width {
                    let px = frame.get(x, y);
                    if (px >> 24) != 0 {
                        pixels[y * sheet_w + x_off + x] = px & 0x00FF_FFFF;
                    }
                }
            }
        }
        (sheet_w as u32, sheet_h as u32, pixels)
    }

    /// Encodes all animation frames as a horizontal 24-bit Windows BMP sprite sheet.
    pub fn export_spritesheet_bmp(&self) -> Option<(u32, u32, Vec<u8>)> {
        let (w, h, pixels) = self.compose_spritesheet_rgb(0x0018_1E2B);
        let bytes = gui_core::bitmap::encode_bmp(w, h, &pixels)?;
        Some((w, h, bytes))
    }

    /// Encodes all animation frames as a horizontal binary P6 PPM sprite sheet.
    pub fn export_spritesheet_ppm(&self) -> (u32, u32, Vec<u8>) {
        let (w, h, pixels) = self.compose_spritesheet_rgb(0x0018_1E2B);
        let header = format!("P6\n{} {}\n255\n", w, h);
        let mut out = Vec::with_capacity(header.len() + pixels.len() * 3);
        out.extend_from_slice(header.as_bytes());
        for px in pixels {
            out.push(((px >> 16) & 0xFF) as u8);
            out.push(((px >> 8) & 0xFF) as u8);
            out.push((px & 0xFF) as u8);
        }
        (w, h, out)
    }

    /// Encodes the project into SpritePad's compact binary `.spr` format.
    pub fn encode_project(&self) -> Vec<u8> {
        let name_bytes = self.project_name.as_bytes();
        let name_len = name_bytes.len().min(48);
        let pixel_bytes = self.frames.len() * self.width * self.height * 4;
        let mut out = Vec::with_capacity(24 + name_len + pixel_bytes);
        out.extend_from_slice(SPR_MAGIC);
        out.push(self.width as u8);
        out.push(self.height as u8);
        out.push(self.frames.len() as u8);
        out.push(self.active_frame as u8);
        out.push(self.fps);
        out.push(self.palette_kind.index() as u8);
        let flags = (u8::from(self.mirror_x))
            | (u8::from(self.onion_skin) << 1)
            | (u8::from(self.show_grid) << 2);
        out.push(flags);
        out.push(name_len as u8);
        out.extend_from_slice(&self.fg_color.to_le_bytes());
        out.extend_from_slice(&self.bg_color.to_le_bytes());
        out.extend_from_slice(&name_bytes[..name_len]);
        for frame in &self.frames {
            for &px in &frame.pixels {
                out.extend_from_slice(&px.to_le_bytes());
            }
        }
        out
    }

    /// Decodes a `.spr` byte stream safely into the engine. Returns false if invalid.
    pub fn decode_project(&mut self, data: &[u8]) -> bool {
        if data.len() < 20 || &data[0..4] != SPR_MAGIC {
            return false;
        }
        let w = data[4] as usize;
        let h = data[5] as usize;
        let frame_count = data[6] as usize;
        let active_frame = data[7] as usize;
        let fps = data[8].clamp(MIN_FPS, MAX_FPS);
        let palette_idx = data[9] as usize;
        let flags = data[10];
        let name_len = data[11] as usize;

        if !((w == 16 && h == 16) || (w == 24 && h == 24)) {
            return false;
        }
        if frame_count == 0 || frame_count > MAX_FRAMES || name_len > 48 {
            return false;
        }
        let fg = u32::from_le_bytes([data[12], data[13], data[14], data[15]]);
        let bg = u32::from_le_bytes([data[16], data[17], data[18], data[19]]);
        let header_end = 20 + name_len;
        let expected_len = header_end + frame_count * w * h * 4;
        if data.len() != expected_len {
            return false;
        }
        let name = core::str::from_utf8(&data[20..header_end])
            .unwrap_or("Saved Sprite")
            .to_string();

        let mut frames = Vec::with_capacity(frame_count);
        let mut off = header_end;
        for _ in 0..frame_count {
            let mut pixels = Vec::with_capacity(w * h);
            for _ in 0..(w * h) {
                let px = u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
                pixels.push(px);
                off += 4;
            }
            frames.push(Frame { width: w, height: h, pixels });
        }

        self.width = w;
        self.height = h;
        self.frames = frames;
        self.active_frame = active_frame.min(frame_count - 1);
        self.fps = fps;
        self.palette_kind = PaletteKind::from_index(palette_idx);
        self.mirror_x = (flags & 1) != 0;
        self.onion_skin = (flags & 2) != 0;
        self.show_grid = (flags & 4) != 0;
        self.fg_color = fg;
        self.bg_color = bg;
        self.project_name = if name.is_empty() {
            String::from("Saved Sprite")
        } else {
            name
        };
        self.active_preset = None;
        self.cell_px = default_cell_px(w);
        self.playing = false;
        self.modified = false;
        self.stroke_active = false;
        self.shape_drag = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.status = format!(
            "Loaded '{}' ({}x{}, {} frames)",
            self.project_name, w, h, frame_count
        );
        true
    }
}

/// Parses `#RRGGBB`, `RRGGBB`, `#RGB`, `RGB`, or `0xRRGGBB` into an opaque `0xFFRRGGBB` pixel.
pub fn parse_hex_color(input: &str) -> Option<u32> {
    let trimmed = input.trim();
    let hex = trimmed
        .strip_prefix('#')
        .or_else(|| trimmed.strip_prefix("0x"))
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => u32::from_str_radix(hex, 16).ok().map(opaque),
        3 => {
            let v = u32::from_str_radix(hex, 16).ok()?;
            let r = ((v >> 8) & 0xF) * 17;
            let g = ((v >> 4) & 0xF) * 17;
            let b = (v & 0xF) * 17;
            Some(opaque((r << 16) | (g << 8) | b))
        }
        _ => None,
    }
}

pub const fn default_cell_px(canvas_w: usize) -> i32 {
    if canvas_w <= 16 { 18 } else { 13 }
}

pub const fn min_cell_px(canvas_w: usize) -> i32 {
    if canvas_w <= 16 { 10 } else { 8 }
}

pub const fn max_cell_px(canvas_w: usize) -> i32 {
    if canvas_w <= 16 { 20 } else { 13 }
}

/// Integer Bresenham line algorithm between two grid cells (inclusive).
pub fn bresenham_line(x0: usize, y0: usize, x1: usize, y1: usize) -> Vec<(usize, usize)> {
    let mut pts = Vec::new();
    let mut cx = x0 as isize;
    let mut cy = y0 as isize;
    let ex = x1 as isize;
    let ey = y1 as isize;
    let dx = (ex - cx).abs();
    let sx = if cx < ex { 1 } else { -1 };
    let dy = -(ey - cy).abs();
    let sy = if cy < ey { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        pts.push((cx as usize, cy as usize));
        if cx == ex && cy == ey {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            err += dx;
            cy += sy;
        }
    }
    pts
}

/// Perimeter points of an axis-aligned rectangle between two corners (inclusive).
pub fn rect_outline_points(x0: usize, y0: usize, x1: usize, y1: usize) -> Vec<(usize, usize)> {
    let min_x = x0.min(x1);
    let max_x = x0.max(x1);
    let min_y = y0.min(y1);
    let max_y = y0.max(y1);
    let mut pts = Vec::new();
    for x in min_x..=max_x {
        pts.push((x, min_y));
        if max_y != min_y {
            pts.push((x, max_y));
        }
    }
    for y in (min_y + 1)..max_y {
        pts.push((min_x, y));
        if max_x != min_x {
            pts.push((max_x, y));
        }
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{self, HitTarget};

    #[test]
    fn default_presets_have_rich_multi_frame_art() {
        let mut eng = SpriteEngine::new();
        assert_eq!(eng.width, 16);
        assert_eq!(eng.height, 16);
        assert_eq!(eng.frames.len(), 4);
        assert!(eng.frames.iter().all(|f| f.non_empty_count() > 40));

        eng.load_preset(PresetKind::Slime);
        assert_eq!((eng.width, eng.height, eng.frames.len()), (16, 16, 4));
        assert!(eng.frames.iter().all(|f| f.non_empty_count() > 40));

        eng.load_preset(PresetKind::Ship);
        assert_eq!((eng.width, eng.height, eng.frames.len()), (24, 24, 4));
        assert!(eng.frames.iter().all(|f| f.non_empty_count() > 80));
    }

    #[test]
    fn pencil_mirror_and_eraser_work_with_undo_redo() {
        let mut eng = SpriteEngine::new();
        eng.clear_current_frame();
        eng.mirror_x = true;
        eng.fg_color = opaque(0xFF00AA);
        eng.set_tool(Tool::Pencil);

        assert!(eng.canvas_down(2, 5, false));
        assert!(eng.canvas_up());
        assert_eq!(eng.current_frame().get(2, 5), opaque(0xFF00AA));
        assert_eq!(eng.current_frame().get(13, 5), opaque(0xFF00AA));

        // Eraser removes both mirrored pixels
        eng.set_tool(Tool::Eraser);
        assert!(eng.canvas_down(2, 5, false));
        assert!(eng.canvas_up());
        assert_eq!(eng.current_frame().get(2, 5), TRANSPARENT);
        assert_eq!(eng.current_frame().get(13, 5), TRANSPARENT);

        // Undo restores them, redo removes them again
        assert!(eng.undo());
        assert_eq!(eng.current_frame().get(2, 5), opaque(0xFF00AA));
        assert_eq!(eng.current_frame().get(13, 5), opaque(0xFF00AA));
        assert!(eng.redo());
        assert_eq!(eng.current_frame().get(2, 5), TRANSPARENT);
    }

    #[test]
    fn bucket_fill_respects_boundaries_and_ignores_same_color() {
        let mut eng = SpriteEngine::new();
        eng.clear_current_frame();
        let border = opaque(0xFFFFFF);
        let fill = opaque(0x22D3EE);
        // Draw a 5x5 hollow box at (3..=7, 3..=7)
        for (x, y) in rect_outline_points(3, 3, 7, 7) {
            eng.current_frame_mut().set(x, y, border);
        }
        eng.fg_color = fill;
        eng.set_tool(Tool::Bucket);
        assert!(eng.canvas_down(5, 5, false));

        // Interior 3x3 is filled, border intact, exterior untouched
        for y in 4..=6 {
            for x in 4..=6 {
                assert_eq!(eng.current_frame().get(x, y), fill);
            }
        }
        assert_eq!(eng.current_frame().get(3, 3), border);
        assert_eq!(eng.current_frame().get(0, 0), TRANSPARENT);

        // Clicking again with same color is a clean no-op
        assert!(!eng.canvas_down(5, 5, false));
    }

    #[test]
    fn line_and_rect_tools_preview_and_commit() {
        let mut eng = SpriteEngine::new();
        eng.clear_current_frame();
        eng.fg_color = opaque(0xFBBF24);
        eng.set_tool(Tool::Line);
        assert!(eng.canvas_down(1, 1, false));
        assert!(eng.canvas_move(6, 4));
        let (preview, color) = eng.active_preview_points().expect("preview active");
        assert_eq!(color, opaque(0xFBBF24));
        assert!(preview.contains(&(1, 1)) && preview.contains(&(6, 4)));
        // Not committed to frame yet
        assert_eq!(eng.current_frame().get(1, 1), TRANSPARENT);
        assert!(eng.canvas_up());
        assert_eq!(eng.current_frame().get(1, 1), opaque(0xFBBF24));
        assert_eq!(eng.current_frame().get(6, 4), opaque(0xFBBF24));

        // Rect tool
        eng.fg_color = opaque(0x4ADE80);
        eng.set_tool(Tool::Rect);
        assert!(eng.canvas_down(10, 10, false));
        assert!(eng.canvas_move(12, 13));
        assert!(eng.canvas_up());
        assert_eq!(eng.current_frame().get(10, 10), opaque(0x4ADE80));
        assert_eq!(eng.current_frame().get(12, 13), opaque(0x4ADE80));
        assert_eq!(eng.current_frame().get(11, 11), TRANSPARENT);
    }

    #[test]
    fn eyedropper_samples_fg_and_bg_and_returns_to_pencil() {
        let mut eng = SpriteEngine::new();
        let sample = opaque(0x12AB34);
        eng.current_frame_mut().set(4, 4, sample);
        eng.set_tool(Tool::Eyedropper);
        assert!(eng.canvas_down(4, 4, false));
        assert_eq!(eng.fg_color, sample);
        assert_eq!(eng.tool, Tool::Pencil);

        eng.set_tool(Tool::Eyedropper);
        assert!(eng.canvas_down(4, 4, true));
        assert_eq!(eng.bg_color, sample);
    }

    #[test]
    fn frame_lifecycle_animation_and_bounds() {
        let mut eng = SpriteEngine::new();
        assert_eq!(eng.frames.len(), 4);
        assert!(eng.duplicate_frame());
        assert_eq!(eng.frames.len(), 5);
        assert_eq!(eng.active_frame, 1);

        assert!(eng.add_blank_frame());
        assert_eq!(eng.frames.len(), 6);
        assert_eq!(eng.current_frame().non_empty_count(), 0);

        // Move frame left and delete it
        assert!(eng.move_frame(-1));
        assert_eq!(eng.active_frame, 1);
        assert!(eng.delete_frame());
        assert_eq!(eng.frames.len(), 5);

        // Step animation wraps around
        eng.select_frame(4);
        eng.step_animation();
        assert_eq!(eng.active_frame, 0);

        // Fill up to MAX_FRAMES and confirm cap
        while eng.frames.len() < MAX_FRAMES {
            assert!(eng.add_blank_frame());
        }
        assert!(!eng.add_blank_frame());
    }

    #[test]
    fn canvas_resize_centers_artwork_cleanly() {
        let mut eng = SpriteEngine::new();
        eng.clear_current_frame();
        eng.current_frame_mut().set(0, 0, opaque(0xFF5500));
        eng.resize_canvas(24);
        assert_eq!((eng.width, eng.height), (24, 24));
        // (0,0) in 16x16 shifts by (+4, +4) when centered in 24x24
        assert_eq!(eng.current_frame().get(4, 4), opaque(0xFF5500));
        assert_eq!(eng.current_frame().get(0, 0), TRANSPARENT);

        eng.resize_canvas(16);
        assert_eq!(eng.current_frame().get(0, 0), opaque(0xFF5500));
    }

    #[test]
    fn project_save_and_load_roundtrip_and_corruption_guard() {
        let mut eng = SpriteEngine::new();
        eng.mirror_x = true;
        eng.onion_skin = true;
        eng.fps = 12;
        eng.palette_kind = PaletteKind::Pico;
        eng.current_frame_mut().set(3, 7, opaque(0xABCDEF));
        let blob = eng.encode_project();

        let mut loaded = SpriteEngine::new();
        loaded.load_preset(PresetKind::Ship);
        assert!(loaded.decode_project(&blob));
        assert_eq!(loaded.width, 16);
        assert_eq!(loaded.frames.len(), 4);
        assert!(loaded.mirror_x);
        assert!(loaded.onion_skin);
        assert_eq!(loaded.fps, 12);
        assert_eq!(loaded.palette_kind, PaletteKind::Pico);
        assert_eq!(loaded.current_frame().get(3, 7), opaque(0xABCDEF));

        // Truncated or bad magic must fail safely without panic
        assert!(!loaded.decode_project(&[]));
        assert!(!loaded.decode_project(&blob[..10]));
        let mut bad = blob.clone();
        bad[0] = b'X';
        assert!(!loaded.decode_project(&bad));
    }

    #[test]
    fn bmp_and_ppm_spritesheet_exports_are_valid() {
        let eng = SpriteEngine::new();
        let (bw, bh, bmp) = eng.export_spritesheet_bmp().expect("valid bmp");
        assert_eq!((bw, bh), (64, 16));
        let (dw, dh, decoded) = gui_core::bitmap::decode_bmp(&bmp).expect("decode bmp");
        assert_eq!((dw, dh), (64, 16));
        assert_eq!(decoded.len(), 64 * 16);

        let (pw, ph, ppm) = eng.export_spritesheet_ppm();
        assert_eq!((pw, ph), (64, 16));
        assert!(ppm.starts_with(b"P6\n64 16\n255\n"));
        assert_eq!(ppm.len(), b"P6\n64 16\n255\n".len() + 64 * 16 * 3);
    }

    #[test]
    fn layout_hit_testing_has_no_overlapping_buttons() {
        let mut rects = vec![
            layout::BTN_PRESET_KNIGHT,
            layout::BTN_PRESET_SLIME,
            layout::BTN_PRESET_SHIP,
            layout::BTN_SIZE_16,
            layout::BTN_SIZE_24,
            layout::BTN_UNDO,
            layout::BTN_REDO,
            layout::BTN_FLIP,
            layout::BTN_CLEAR,
            layout::BTN_SAVE,
            layout::BTN_LOAD,
            layout::BTN_EXP_BMP,
            layout::BTN_EXP_PPM,
            layout::BTN_OPT_MIRROR,
            layout::BTN_OPT_ONION,
            layout::BTN_OPT_GRID,
            layout::BTN_ZOOM_OUT,
            layout::ZOOM_READOUT_RECT,
            layout::BTN_ZOOM_IN,
            layout::BTN_PLAY,
            layout::BTN_FPS_DOWN,
            layout::FPS_READOUT_RECT,
            layout::BTN_FPS_UP,
            layout::BTN_PREV_FRAME,
            layout::BTN_NEXT_FRAME,
            layout::SWATCH_FG_RECT,
            layout::SWATCH_BG_RECT,
            layout::BTN_SWAP_COLORS,
            layout::HEX_INPUT_RECT,
            layout::BTN_FRAME_ADD,
            layout::BTN_FRAME_DUP,
            layout::BTN_FRAME_DEL,
            layout::BTN_FRAME_LEFT,
            layout::BTN_FRAME_RIGHT,
        ];
        for i in 0..6 {
            rects.push(layout::tool_btn_rect(i));
        }
        for i in 0..24 {
            rects.push(layout::swatch_rect(i));
        }
        for i in 0..3 {
            rects.push(layout::palette_tab_rect(i));
        }
        for i in 0..MAX_FRAMES {
            rects.push(layout::frame_card_rect(i));
        }
        let win_bounds = gui_core::Rect::from_xywh(1, layout::TITLEBAR_H, layout::WIN_W as i32 - 2, layout::WIN_H as i32 - layout::TITLEBAR_H - 1);
        for (i, &a) in rects.iter().enumerate() {
            assert!(!a.is_empty(), "empty rect at {i}");
            assert_eq!(a.intersect(win_bounds), a, "rect {i} outside window: {a:?}");
            for (j, &b) in rects.iter().enumerate().skip(i + 1) {
                assert!(a.intersect(b).is_empty(), "overlap between rect {i} ({a:?}) and {j} ({b:?})");
            }
        }

        // Verify key hit targets
        let cx = (layout::BTN_PRESET_SLIME.left + layout::BTN_PRESET_SLIME.right) / 2;
        let cy = (layout::BTN_PRESET_SLIME.top + layout::BTN_PRESET_SLIME.bottom) / 2;
        assert_eq!(layout::hit_test(cx, cy, 16, 16, 18, 4), Some(HitTarget::Preset(1)));

        let cr = layout::canvas_rect(16, 16, 18);
        assert_eq!(
            layout::hit_test(cr.left + 1, cr.top + 1, 16, 16, 18, 4),
            Some(HitTarget::Canvas(0, 0))
        );
    }

    #[test]
    fn flip_zoom_fps_palette_and_onion_wrapping() {
        let mut eng = SpriteEngine::new();
        eng.clear_current_frame();
        eng.current_frame_mut().set(1, 2, opaque(0x33CCFF));
        eng.flip_current_frame();
        assert_eq!(eng.current_frame().get(14, 2), opaque(0x33CCFF));
        assert_eq!(eng.current_frame().get(1, 2), TRANSPARENT);
        assert!(eng.can_undo());
        assert!(eng.undo());
        assert_eq!(eng.current_frame().get(1, 2), opaque(0x33CCFF));

        // Zoom clamping
        for _ in 0..10 {
            eng.zoom_in();
        }
        assert_eq!(eng.cell_px, max_cell_px(16));
        for _ in 0..10 {
            eng.zoom_out();
        }
        assert_eq!(eng.cell_px, min_cell_px(16));

        // FPS clamping
        eng.set_fps_delta(100);
        assert_eq!(eng.fps, MAX_FPS);
        eng.set_fps_delta(-100);
        assert_eq!(eng.fps, MIN_FPS);

        // Color swap and palette switch
        let (fg, bg) = (eng.fg_color, eng.bg_color);
        eng.swap_colors();
        assert_eq!((eng.fg_color, eng.bg_color), (bg, fg));
        eng.set_palette(PaletteKind::Pastel);
        assert_eq!(eng.palette_colors().len(), 24);

        // Onion skin previous/next wrapping on frame 0
        eng.select_frame(0);
        assert_eq!(eng.prev_frame_ref(), Some(&eng.frames[3]));
        assert_eq!(eng.next_frame_ref(), Some(&eng.frames[1]));
    }
}
