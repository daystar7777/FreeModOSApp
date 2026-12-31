//! VoxelCraft — Core document state, voxel editing engine, 24-level undo/redo,
//! cached 3D framebuffer + picking buffer, symmetry, and industry format I/O.
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec::Vec};
use app_semantic::SemanticLogger;
use studio_io::{encode_png, parent_dir, FsBackend};

use crate::formats::{
    decode_project_json, decode_vox, encode_project_json, encode_vox, export_obj_mtl,
    VoxelProjectJson,
};
use crate::layout::{VIEWPORT_H, VIEWPORT_W};
use crate::model::{
    DEFAULT_PALETTE, FocusField, GRID_DIM, PALETTE_LEN, Pitch, Preset, Swatch, Tool, VoxelGrid,
    Zoom,
};
use crate::presets::build_preset;
use crate::renderer::{
    render_highres_png_image, render_scene, CameraProj, PickHit, RenderBuffers, RenderOptions,
};

pub const MAX_UNDO: usize = 24;
pub const DEFAULT_JSON_PATH: &str = "/home/model.voxel.json";
pub const DEFAULT_VOX_PATH: &str = "/home/model.vox";
pub const DEFAULT_OBJ_PATH: &str = "/home/model.obj";
pub const DEFAULT_MTL_PATH: &str = "/home/model.mtl";
pub const DEFAULT_PNG_PATH: &str = "/home/voxel_render.png";

pub struct VoxelDocument {
    pub grid: VoxelGrid,
    pub palette: [Swatch; PALETTE_LEN],
    pub active_swatch: usize, // 0..16 -> 1-based color (active_swatch + 1)
    pub active_preset: Preset,
    pub tool: Tool,

    // Camera & Viewport options
    pub yaw_idx: u8, // 0..8 (45 deg steps)
    pub pitch: Pitch,
    pub zoom: Zoom,
    pub y_slice: u8, // 0..15
    pub show_grid: bool,
    pub show_slice_guide: bool,
    pub ao_shading: bool,

    // Symmetry & interactive tool state
    pub sym_x: bool,
    pub sym_z: bool,
    pub box_anchor: Option<(i32, i32, i32)>,
    pub cursor_voxel: (i32, i32, i32),

    // Undo / Redo (heap-allocated 4 KiB snapshots, capped at 24 levels)
    undo_stack: Vec<Vec<u8>>,
    redo_stack: Vec<Vec<u8>>,

    // Cached 3D Render + Exact Picking Buffer (rerendered ONLY when `render_dirty`)
    pub buffers: RenderBuffers,
    pub last_proj: CameraProj,
    pub render_dirty: bool,
    pub cached_voxel_count: usize,
    pub cached_exposed_faces: usize,

    // Project / Export paths & UI feedback
    pub file_path: String,
    pub focus: FocusField,
    pub dirty: bool,
    pub status: String,
    pub last_io_summary: String,
    pub sem_log: SemanticLogger,
}

impl VoxelDocument {
    pub fn new() -> Self {
        let grid = build_preset(Preset::CastleTower);
        let vox_count = grid.voxel_count();
        let face_count = grid.exposed_face_count();
        let buffers = RenderBuffers::new(VIEWPORT_W, VIEWPORT_H);
        let proj = CameraProj::new(VIEWPORT_W as i32, VIEWPORT_H as i32, 1, Pitch::Iso, 16);
        let mut doc = Self {
            grid,
            palette: DEFAULT_PALETTE,
            active_swatch: 1, // Castle Stone
            active_preset: Preset::CastleTower,
            tool: Tool::Attach,
            yaw_idx: 1, // 45 deg classic isometric 3/4 view
            pitch: Pitch::Iso,
            zoom: Zoom::X1,
            y_slice: 4, // plateau height of Watchtower Island
            show_grid: true,
            show_slice_guide: true,
            ao_shading: true,
            sym_x: false,
            sym_z: false,
            box_anchor: None,
            cursor_voxel: (8, 4, 8),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            buffers,
            last_proj: proj,
            render_dirty: true,
            cached_voxel_count: vox_count,
            cached_exposed_faces: face_count,
            file_path: String::from(DEFAULT_JSON_PATH),
            focus: FocusField::None,
            dirty: false,
            status: format!(
                "Fantasy Watchtower Island ready ({vox_count} voxels) — Click 3D view to sculpt"
            ),
            last_io_summary: String::from("Ready: .vox / .obj+.mtl / PNG / JSON"),
            sem_log: SemanticLogger::new("voxelcraft"),
        };
        doc.ensure_rendered();
        doc
    }

    #[inline]
    pub fn active_color_u8(&self) -> u8 {
        (self.active_swatch.min(PALETTE_LEN - 1) + 1) as u8
    }

    #[inline]
    pub fn yaw_degrees(&self) -> u16 {
        ((self.yaw_idx & 7) as u16) * 45
    }

    pub fn render_options(&self) -> RenderOptions {
        RenderOptions {
            yaw_idx: self.yaw_idx,
            pitch: self.pitch,
            zoom: self.zoom,
            y_slice: self.y_slice,
            show_grid: self.show_grid,
            show_slice_guide: self.show_slice_guide,
            ao_shading: self.ao_shading,
            draw_gizmo: true,
            box_anchor: self.box_anchor,
        }
    }

    /// Re-render the cached `RgbaImage` + picking buffer ONLY if `render_dirty` is true.
    /// Keeps idle UI frames and semantic tree updates `< 5ms`.
    pub fn ensure_rendered(&mut self) -> bool {
        if !self.render_dirty {
            return false;
        }
        let opts = self.render_options();
        self.last_proj = render_scene(&self.grid, &self.palette, opts, &mut self.buffers);
        self.cached_voxel_count = self.grid.voxel_count();
        self.cached_exposed_faces = self.grid.exposed_face_count();
        self.render_dirty = false;
        true
    }

    pub fn mark_render_dirty(&mut self) {
        self.render_dirty = true;
    }

    // ========================================================================
    // Undo / Redo (24 levels)
    // ========================================================================

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.grid.cells.clone());
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(self.grid.cells.clone());
        self.grid.cells = prev;
        self.box_anchor = None;
        self.dirty = true;
        self.render_dirty = true;
        self.status = format!("Undo ({} steps left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.grid.cells.clone());
        self.grid.cells = next;
        self.box_anchor = None;
        self.dirty = true;
        self.render_dirty = true;
        self.status = format!("Redo ({} steps left)", self.redo_stack.len());
        true
    }

    // ========================================================================
    // Camera, Toggles, Palette, Presets & Model Ops
    // ========================================================================

    pub fn orbit_yaw(&mut self, delta: i8) {
        self.yaw_idx = ((self.yaw_idx as i8 + delta).rem_euclid(8)) as u8;
        self.render_dirty = true;
        self.status = format!("Orbit Yaw: {} deg", self.yaw_degrees());
    }

    pub fn set_yaw(&mut self, yaw_idx: u8) {
        self.yaw_idx = yaw_idx & 7;
        self.render_dirty = true;
        self.status = format!("Orbit Yaw: {} deg", self.yaw_degrees());
    }

    pub fn set_pitch(&mut self, pitch: Pitch) {
        self.pitch = pitch;
        self.render_dirty = true;
        self.status = format!("Pitch: {}", pitch.label());
    }

    pub fn set_zoom(&mut self, zoom: Zoom) {
        self.zoom = zoom;
        self.render_dirty = true;
        self.status = format!("Zoom: {}", zoom.label());
    }

    pub fn adjust_y_slice(&mut self, delta: i32) {
        let next = (self.y_slice as i32 + delta).clamp(0, (GRID_DIM - 1) as i32) as u8;
        if next != self.y_slice {
            self.y_slice = next;
            self.render_dirty = true;
        }
        self.status = format!("Active Y-Slice: {}", self.y_slice);
    }

    pub fn set_y_slice(&mut self, y: u8) {
        self.y_slice = y.min((GRID_DIM - 1) as u8);
        self.render_dirty = true;
        self.status = format!("Active Y-Slice: {}", self.y_slice);
    }

    pub fn toggle_sym_x(&mut self) {
        self.sym_x = !self.sym_x;
        self.status = format!("Mirror X: {}", if self.sym_x { "ON" } else { "OFF" });
    }

    pub fn toggle_sym_z(&mut self) {
        self.sym_z = !self.sym_z;
        self.status = format!("Mirror Z: {}", if self.sym_z { "ON" } else { "OFF" });
    }

    pub fn toggle_grid(&mut self) {
        self.show_grid = !self.show_grid;
        self.render_dirty = true;
        self.status = format!("Ground Grid: {}", if self.show_grid { "ON" } else { "OFF" });
    }

    pub fn toggle_slice_guide(&mut self) {
        self.show_slice_guide = !self.show_slice_guide;
        self.render_dirty = true;
        self.status = format!(
            "Y-Slice Guide: {}",
            if self.show_slice_guide { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_ao_shading(&mut self) {
        self.ao_shading = !self.ao_shading;
        self.render_dirty = true;
        self.status = format!(
            "Face AO & Sun Shading: {}",
            if self.ao_shading { "ON" } else { "Flat" }
        );
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.box_anchor = None;
        self.focus = FocusField::None;
        self.render_dirty = true;
        self.status = format!("Tool: {} ({})", tool.name(), tool.shortcut());
    }

    pub fn set_swatch(&mut self, idx: usize) {
        let clamped = idx.min(PALETTE_LEN - 1);
        self.active_swatch = clamped;
        let sw = self.palette[clamped];
        self.status = format!("Swatch #{}: {} (#{})", clamped + 1, sw.name, sw.hex_string());
    }

    pub fn load_preset(&mut self, preset: Preset) {
        self.push_undo();
        self.grid = build_preset(preset);
        self.palette = DEFAULT_PALETTE;
        self.active_preset = preset;
        self.box_anchor = None;
        self.y_slice = match preset {
            Preset::CastleTower => 4,
            Preset::CyberMech => 0,
            Preset::FloatingTree => 4,
            Preset::BlankGrid => 0,
        };
        if preset == Preset::BlankGrid {
            self.show_grid = true;
            self.show_slice_guide = true;
        }
        self.dirty = false;
        self.render_dirty = true;
        let n = self.grid.voxel_count();
        self.status = format!("Loaded preset: {} ({n} voxels)", preset.name());
    }

    pub fn rotate_model_y(&mut self) {
        self.push_undo();
        self.grid.rotate_y_90();
        self.box_anchor = None;
        self.dirty = true;
        self.render_dirty = true;
        self.status = String::from("Rotated model 90 deg around Y");
    }

    pub fn flip_model_x(&mut self) {
        self.push_undo();
        self.grid.flip_x();
        self.box_anchor = None;
        self.dirty = true;
        self.render_dirty = true;
        self.status = String::from("Flipped model across X axis");
    }

    pub fn flip_model_z(&mut self) {
        self.push_undo();
        self.grid.flip_z();
        self.box_anchor = None;
        self.dirty = true;
        self.render_dirty = true;
        self.status = String::from("Flipped model across Z axis");
    }

    pub fn clear_grid(&mut self) {
        self.push_undo();
        self.grid.clear();
        self.active_preset = Preset::BlankGrid;
        self.y_slice = 0;
        self.show_grid = true;
        self.show_slice_guide = true;
        self.box_anchor = None;
        self.dirty = true;
        self.render_dirty = true;
        self.status = String::from("Cleared voxel grid (Y-slice = 0)");
    }

    pub fn reset_camera(&mut self) {
        self.yaw_idx = 1;
        self.pitch = Pitch::Iso;
        self.zoom = Zoom::X1;
        self.render_dirty = true;
        self.status = String::from("Camera reset: 45 deg Iso 1x");
    }

    // ========================================================================
    // Symmetry-Aware Voxel Sculpting Operations
    // ========================================================================

    fn symmetric_coords(&self, x: i32, y: i32, z: i32) -> Vec<(i32, i32, i32)> {
        let mut pts = Vec::with_capacity(4);
        let mx = (GRID_DIM as i32 - 1) - x;
        let mz = (GRID_DIM as i32 - 1) - z;
        pts.push((x, y, z));
        if self.sym_x && mx != x {
            pts.push((mx, y, z));
        }
        if self.sym_z && mz != z {
            pts.push((x, y, mz));
        }
        if self.sym_x && self.sym_z && (mx != x || mz != z) {
            let p = (mx, y, mz);
            if !pts.contains(&p) {
                pts.push(p);
            }
        }
        pts
    }

    /// Apply a voxel color (or `0` to erase) at `(x, y, z)` honoring `sym_x` and `sym_z`.
    pub fn set_voxel_sym(&mut self, x: i32, y: i32, z: i32, color: u8) -> usize {
        let pts = self.symmetric_coords(x, y, z);
        let mut changed = 0usize;
        for (px, py, pz) in pts {
            if self.grid.set(px, py, pz, color) {
                changed += 1;
            }
        }
        if changed > 0 {
            self.dirty = true;
            self.render_dirty = true;
        }
        changed
    }

    /// Paint only existing solid voxels at `(x, y, z)` (and symmetric counterparts).
    pub fn paint_voxel_sym(&mut self, x: i32, y: i32, z: i32, color: u8) -> usize {
        let pts = self.symmetric_coords(x, y, z);
        let mut changed = 0usize;
        for (px, py, pz) in pts {
            if self.grid.is_solid(px, py, pz) && self.grid.set(px, py, pz, color) {
                changed += 1;
            }
        }
        if changed > 0 {
            self.dirty = true;
            self.render_dirty = true;
        }
        changed
    }

    /// Fill an axis-aligned 3D box `[x0..=x1, y0..=y1, z0..=z1]` honoring `sym_x` and `sym_z`.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_box_fill(
        &mut self,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        color: u8,
    ) -> usize {
        self.push_undo();
        let min_x = x0.min(x1).max(0);
        let max_x = x0.max(x1).min(GRID_DIM as i32 - 1);
        let min_y = y0.min(y1).max(0);
        let max_y = y0.max(y1).min(GRID_DIM as i32 - 1);
        let min_z = z0.min(z1).max(0);
        let max_z = z0.max(z1).min(GRID_DIM as i32 - 1);

        let mut changed = 0usize;
        for y in min_y..=max_y {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    changed += self.set_voxel_sym(x, y, z, color);
                }
            }
        }
        self.box_anchor = None;
        self.render_dirty = true;
        self.status = format!(
            "Box Fill ({min_x},{min_y},{min_z})..({max_x},{max_y},{max_z}): {changed} voxels"
        );
        changed
    }

    /// 2D horizontal BFS flood-fill on layer `y` replacing connected cells of `seed_color`
    /// with `fill_color` (honoring `sym_x` and `sym_z`).
    pub fn apply_layer_fill(&mut self, sx: i32, sy: i32, sz: i32, fill_color: u8) -> usize {
        if !VoxelGrid::in_bounds(sx, sy, sz) {
            return 0;
        }
        let target_col = self.grid.get(sx, sy, sz);
        if target_col == fill_color {
            self.status = String::from("Layer Fill: already active color");
            return 0;
        }
        self.push_undo();
        let mut visited = [false; GRID_DIM * GRID_DIM];
        let mut queue: Vec<(i32, i32)> = Vec::with_capacity(64);
        queue.push((sx, sz));
        visited[(sz as usize) * GRID_DIM + (sx as usize)] = true;

        let mut filled = Vec::new();
        while let Some((cx, cz)) = queue.pop() {
            filled.push((cx, cz));
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = cx + dx;
                let nz = cz + dz;
                if (0..GRID_DIM as i32).contains(&nx) && (0..GRID_DIM as i32).contains(&nz) {
                    let k = (nz as usize) * GRID_DIM + (nx as usize);
                    if !visited[k] && self.grid.get(nx, sy, nz) == target_col {
                        visited[k] = true;
                        queue.push((nx, nz));
                    }
                }
            }
        }

        let mut changed = 0usize;
        for (fx, fz) in filled {
            changed += self.set_voxel_sym(fx, sy, fz, fill_color);
        }
        self.status = format!("Layer Fill Y={sy}: {changed} voxels");
        changed
    }

    /// Pick the 3D hit at viewport-local pixel `(vx, vy)` using the exact picking buffer.
    pub fn pick_viewport(&mut self, vx: i32, vy: i32) -> Option<PickHit> {
        self.ensure_rendered();
        self.buffers.pick_at(vx, vy)
    }

    /// Handle a click in the 3D viewport at viewport-local coordinates `(vx, vy)`.
    /// If `secondary` (right-click) is true, quickly erases the clicked voxel.
    pub fn click_viewport(&mut self, vx: i32, vy: i32, secondary: bool) -> bool {
        let Some(hit) = self.pick_viewport(vx, vy) else {
            return false;
        };
        self.cursor_voxel = (hit.x, hit.y, hit.z);

        let effective_tool = if secondary { Tool::Erase } else { self.tool };
        let col = self.active_color_u8();

        match effective_tool {
            Tool::Attach => {
                let (tx, ty, tz) = hit.attach_target();
                if !VoxelGrid::in_bounds(tx, ty, tz) {
                    self.status = String::from("Attach out of 16x16x16 bounds");
                    return false;
                }
                self.push_undo();
                let n = self.set_voxel_sym(tx, ty, tz, col);
                self.cursor_voxel = (tx, ty, tz);
                self.status = format!("Attached ({tx},{ty},{tz}) #{col} (+{n} vox)");
                n > 0
            }
            Tool::Erase => {
                if !hit.is_voxel {
                    self.status = String::from("Erase: click a solid voxel");
                    return false;
                }
                self.push_undo();
                let n = self.set_voxel_sym(hit.x, hit.y, hit.z, 0);
                self.status = format!("Erased ({},{},{}) (-{n} vox)", hit.x, hit.y, hit.z);
                n > 0
            }
            Tool::Paint => {
                if !hit.is_voxel {
                    self.status = String::from("Paint: click a solid voxel");
                    return false;
                }
                self.push_undo();
                let n = self.paint_voxel_sym(hit.x, hit.y, hit.z, col);
                self.status = format!("Painted ({},{},{}) #{col} ({n} vox)", hit.x, hit.y, hit.z);
                n > 0
            }
            Tool::BoxFill => {
                let target = if hit.is_voxel {
                    hit.attach_target()
                } else {
                    (hit.x, hit.y, hit.z)
                };
                if !VoxelGrid::in_bounds(target.0, target.1, target.2) {
                    self.status = String::from("Box Fill corner out of 16x16x16 bounds");
                    return false;
                }
                if let Some((ax, ay, az)) = self.box_anchor {
                    let changed =
                        self.apply_box_fill(ax, ay, az, target.0, target.1, target.2, col);
                    changed > 0
                } else {
                    self.box_anchor = Some(target);
                    self.render_dirty = true;
                    self.status = format!(
                        "Box Start ({},{},{}) — click opposite corner",
                        target.0, target.1, target.2
                    );
                    true
                }
            }
            Tool::LayerFill => {
                let (lx, ly, lz) = (hit.x, hit.y, hit.z);
                self.apply_layer_fill(lx, ly, lz, col) > 0
            }
            Tool::Eyedropper => {
                if !hit.is_voxel {
                    self.status = String::from("Eyedropper: click a solid voxel");
                    return false;
                }
                let picked = self.grid.get(hit.x, hit.y, hit.z);
                if picked >= 1 && (picked as usize) <= PALETTE_LEN {
                    self.set_swatch((picked - 1) as usize);
                    true
                } else {
                    false
                }
            }
        }
    }

    // ========================================================================
    // Semantic Viewport Command Executor (Zero-Coordinate AI / Automated Sculpting)
    // ========================================================================

    /// Execute compact viewport commands via `NID_VIEWPORT` `SetValue`:
    /// - `"set x y z [color]"`
    /// - `"erase x y z"`
    /// - `"paint x y z [color]"`
    /// - `"box x0 y0 z0 x1 y1 z1 [color]"`
    /// - `"layer x y z [color]"`
    /// - `"click vx vy"`
    /// - `"yaw <0..7>"` | `"pitch low|iso|top"` | `"zoom 1|2"`
    /// - `"preset tower|mech|tree|blank"`
    pub fn exec_viewport_command(&mut self, cmd: &str) -> Result<(), String> {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        if parts.is_empty() {
            return Err(String::from("Empty command"));
        }
        let parse_i = |i: usize| -> Result<i32, String> {
            parts
                .get(i)
                .ok_or_else(|| String::from("Missing coordinate"))?
                .parse::<i32>()
                .map_err(|_| String::from("Invalid integer"))
        };
        let default_col = self.active_color_u8();
        let parse_col = |i: usize| -> u8 {
            parts
                .get(i)
                .and_then(|s| s.parse::<u8>().ok())
                .filter(|&c| c >= 1 && (c as usize) <= PALETTE_LEN)
                .unwrap_or(default_col)
        };

        match parts[0] {
            "set" | "attach" => {
                let (x, y, z) = (parse_i(1)?, parse_i(2)?, parse_i(3)?);
                if !VoxelGrid::in_bounds(x, y, z) {
                    return Err(String::from("Coordinates out of 0..15"));
                }
                let col = parse_col(4);
                self.push_undo();
                self.set_voxel_sym(x, y, z, col);
                self.cursor_voxel = (x, y, z);
                self.status = format!("Set voxel ({x},{y},{z}) = #{col}");
                Ok(())
            }
            "erase" => {
                let (x, y, z) = (parse_i(1)?, parse_i(2)?, parse_i(3)?);
                if !VoxelGrid::in_bounds(x, y, z) {
                    return Err(String::from("Coordinates out of 0..15"));
                }
                self.push_undo();
                self.set_voxel_sym(x, y, z, 0);
                self.status = format!("Erased voxel ({x},{y},{z})");
                Ok(())
            }
            "paint" => {
                let (x, y, z) = (parse_i(1)?, parse_i(2)?, parse_i(3)?);
                let col = parse_col(4);
                self.push_undo();
                self.paint_voxel_sym(x, y, z, col);
                self.status = format!("Painted voxel ({x},{y},{z}) = #{col}");
                Ok(())
            }
            "box" => {
                let (x0, y0, z0) = (parse_i(1)?, parse_i(2)?, parse_i(3)?);
                let (x1, y1, z1) = (parse_i(4)?, parse_i(5)?, parse_i(6)?);
                let col = parse_col(7);
                self.apply_box_fill(x0, y0, z0, x1, y1, z1, col);
                Ok(())
            }
            "layer" => {
                let (x, y, z) = (parse_i(1)?, parse_i(2)?, parse_i(3)?);
                let col = parse_col(4);
                self.apply_layer_fill(x, y, z, col);
                Ok(())
            }
            "click" => {
                let (vx, vy) = (parse_i(1)?, parse_i(2)?);
                let _ = self.click_viewport(vx, vy, false);
                Ok(())
            }
            "yaw" => {
                let yi = parse_i(1)?;
                self.set_yaw(yi.rem_euclid(8) as u8);
                Ok(())
            }
            "pitch" => {
                let p = match parts.get(1).copied().unwrap_or("") {
                    "low" | "0" => Pitch::Low,
                    "top" | "2" => Pitch::TopDown,
                    _ => Pitch::Iso,
                };
                self.set_pitch(p);
                Ok(())
            }
            "zoom" => {
                let z = if parts.get(1).copied() == Some("2") {
                    Zoom::X2
                } else {
                    Zoom::X1
                };
                self.set_zoom(z);
                Ok(())
            }
            "slice" => {
                let y = parse_i(1)?.clamp(0, (GRID_DIM - 1) as i32) as u8;
                self.set_y_slice(y);
                Ok(())
            }
            "preset" => {
                let p = match parts.get(1).copied().unwrap_or("") {
                    "mech" => Preset::CyberMech,
                    "tree" => Preset::FloatingTree,
                    "blank" => Preset::BlankGrid,
                    _ => Preset::CastleTower,
                };
                self.load_preset(p);
                Ok(())
            }
            _ => Err(format!("Unknown viewport command '{}'", parts[0])),
        }
    }

    // ========================================================================
    // Industry Format File I/O (`FsBackend` — `NativeFs` / `MemoryFs`)
    // ========================================================================

    fn ensure_parent(fs: &mut dyn FsBackend, path: &str) {
        if let Some(dir) = parent_dir(path) {
            let _ = fs.ensure_dir_tree(&dir);
        }
    }

    pub fn save_json_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_JSON_PATH)
        } else {
            self.file_path.clone()
        };
        Self::ensure_parent(fs, &path);
        let proj = VoxelProjectJson {
            grid: self.grid.clone(),
            palette: self.palette,
            yaw_idx: self.yaw_idx,
            pitch: self.pitch,
            zoom: self.zoom,
            y_slice: self.y_slice,
            sym_x: self.sym_x,
            sym_z: self.sym_z,
            show_grid: self.show_grid,
            show_slice_guide: self.show_slice_guide,
            ao_shading: self.ao_shading,
        };
        let text = encode_project_json(&proj);
        fs.write_file(&path, text.as_bytes())?;
        self.dirty = false;
        let len = text.len();
        self.last_io_summary = format!("JSON saved: {len} B");
        self.status = format!("Saved project -> {path} ({len} B)");
        Ok(len)
    }

    pub fn load_json_from_fs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_JSON_PATH)
        } else {
            self.file_path.clone()
        };
        let raw = fs.read_file(&path, 512 * 1024)?;
        let text = core::str::from_utf8(&raw).map_err(|_| String::from("Invalid UTF-8 JSON"))?;
        let parsed = decode_project_json(text)?;
        self.push_undo();
        self.grid = parsed.grid;
        self.palette = parsed.palette;
        self.yaw_idx = parsed.yaw_idx;
        self.pitch = parsed.pitch;
        self.zoom = parsed.zoom;
        self.y_slice = parsed.y_slice;
        self.sym_x = parsed.sym_x;
        self.sym_z = parsed.sym_z;
        self.show_grid = parsed.show_grid;
        self.show_slice_guide = parsed.show_slice_guide;
        self.ao_shading = parsed.ao_shading;
        self.box_anchor = None;
        self.dirty = false;
        self.render_dirty = true;
        let n = self.grid.voxel_count();
        self.last_io_summary = format!("JSON loaded: {n} vox");
        self.status = format!("Loaded {path} ({n} voxels)");
        Ok(n)
    }

    pub fn export_vox_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        Self::ensure_parent(fs, DEFAULT_VOX_PATH);
        let bytes = encode_vox(&self.grid, &self.palette);
        fs.write_file(DEFAULT_VOX_PATH, &bytes)?;
        let len = bytes.len();
        let n = self.grid.voxel_count();
        self.last_io_summary = format!(".vox: {len} B ({n} vox)");
        self.status = format!("Exported MagicaVoxel v150 -> {DEFAULT_VOX_PATH} ({len} B)");
        Ok(len)
    }

    pub fn import_vox_from_fs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        let raw = fs.read_file(DEFAULT_VOX_PATH, 2 * 1024 * 1024)?;
        let decoded = decode_vox(&raw)?;
        self.push_undo();
        self.grid = decoded.grid;
        self.palette = decoded.palette;
        self.box_anchor = None;
        self.dirty = false;
        self.render_dirty = true;
        let n = decoded.voxel_count;
        let (dx, dy, dz) = decoded.src_dims;
        self.last_io_summary = format!("Imported .vox: {n} vox");
        self.status = format!("Imported {DEFAULT_VOX_PATH} ({dx}x{dy}x{dz}, {n} voxels)");
        Ok(n)
    }

    pub fn export_obj_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(usize, usize), String> {
        Self::ensure_parent(fs, DEFAULT_OBJ_PATH);
        let out = export_obj_mtl(&self.grid, &self.palette, "model.mtl");
        fs.write_file(DEFAULT_OBJ_PATH, out.obj_text.as_bytes())?;
        fs.write_file(DEFAULT_MTL_PATH, out.mtl_text.as_bytes())?;
        self.last_io_summary = format!(".obj: {}v / {}q", out.vertex_count, out.quad_count);
        self.status = format!(
            "Exported {DEFAULT_OBJ_PATH} + .mtl ({} verts, {} quads)",
            out.vertex_count, out.quad_count
        );
        Ok((out.vertex_count, out.quad_count))
    }

    pub fn export_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        Self::ensure_parent(fs, DEFAULT_PNG_PATH);
        let hi_img = render_highres_png_image(
            &self.grid,
            &self.palette,
            self.yaw_idx,
            self.pitch,
            self.ao_shading,
            self.show_grid,
        );
        let png = encode_png(&hi_img);
        fs.write_file(DEFAULT_PNG_PATH, &png)?;
        let len = png.len();
        self.last_io_summary = format!("PNG: 400x350 ({len} B)");
        self.status = format!("Exported PNG -> {DEFAULT_PNG_PATH} ({len} B)");
        Ok(len)
    }
}
