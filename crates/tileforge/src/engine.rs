//! TileForge — Interactive tilemap editing engine:
//! Brush, 4-bit NESW Auto-Tile (Wall & Water), Rect Fill, iterative Flood Fill,
//! Eraser, Eyedropper, Entity Stamp, 24-level Undo/Redo, Map Presets, and FsBackend I/O.
//! 100% pure integer (`#![deny(clippy::float_arithmetic)]`), heap-backed.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::{decode_image, encode_png, parent_dir, FsBackend};

use crate::formats::{
    export_ldtk_json, export_project_json, export_tmx, import_project_json, import_tmx,
    TileForgeProject,
};
use crate::model::{
    is_wall_tile, tile_info, wall_tile_for_nesw_mask, AutoTileMode, EntityKind, FocusField,
    MapData, Tool, LAYER_COLLISION, LAYER_COUNT, LAYER_ENTITIES, LAYER_GROUND, LAYER_NAMES,
    LAYER_WALLS, MASK_E, MASK_N, MASK_S, MASK_W, TILE_BRIDGE, TILE_COBBLE, TILE_COUNT, TILE_DIRT,
    TILE_EMPTY, TILE_GRASS, TILE_WALL_TOP, TILE_WATER,
};
use crate::showcase::build_dungeon_village_showcase;
use crate::tileset::Tileset;

pub const MAX_UNDO: usize = 24;
pub const MIN_ZOOM: i32 = 1;
pub const MAX_ZOOM: i32 = 2;

pub const DEFAULT_PROJECT_PATH: &str = "/home/level.tileforge.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragState {
    pub start: (i32, i32),
    pub last: (i32, i32),
    pub secondary: bool,
    pub tool: Tool,
}

pub struct TileDoc {
    pub map: MapData,
    pub tileset: Tileset,
    pub active_layer: usize,
    pub layer_visible: [bool; LAYER_COUNT],
    pub tool: Tool,
    pub auto_mode: AutoTileMode,
    pub selected_tile: u8, // 1..=24
    pub selected_entity: EntityKind,
    pub grid_visible: bool,
    pub collision_overlay: bool,
    pub zoom: i32,
    pub pan_x: i32,
    pub pan_y: i32,
    pub cursor_tile: (i32, i32),
    pub drag: Option<DragState>,
    pub focus: FocusField,
    pub file_path: String,
    pub last_export: String,
    pub status: String,
    pub dirty: bool,
    pub sem_log: SemanticLogger,
    pub clock_ms: u64,
    undo_stack: Vec<MapData>,
    redo_stack: Vec<MapData>,
}

impl TileDoc {
    pub fn new() -> Self {
        let map = build_dungeon_village_showcase();
        let tileset = Tileset::build_default();
        Self {
            map,
            tileset,
            active_layer: LAYER_WALLS,
            layer_visible: [true, true, false, true],
            tool: Tool::Brush,
            auto_mode: AutoTileMode::Wall,
            selected_tile: TILE_WALL_TOP,
            selected_entity: EntityKind::PlayerSpawn,
            grid_visible: true,
            collision_overlay: false,
            zoom: 1,
            pan_x: 0,
            pan_y: 0,
            cursor_tile: (12, 8),
            drag: None,
            focus: FocusField::None,
            file_path: String::from(DEFAULT_PROJECT_PATH),
            last_export: String::from("Ready"),
            status: String::from("24x16 Fantasy Dungeon-Village Showcase ready"),
            dirty: false,
            sem_log: SemanticLogger::new("tileforge"),
            clock_ms: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    #[inline]
    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.clock_ms = ts_ms;
    }

    pub fn log_lifecycle(&mut self, ts_ms: u64, actor: LogActor, verb: &str, detail: &str) {
        self.clock_ms = ts_ms;
        self.sem_log.record(
            ts_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            actor,
            false,
            true,
            verb,
            "tileforge",
            detail,
        );
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    #[cfg(test)]
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.map.clone());
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            if self.redo_stack.len() >= MAX_UNDO {
                self.redo_stack.remove(0);
            }
            self.redo_stack.push(self.map.clone());
            self.map = prev;
            self.status = format!("Undo ({} left)", self.undo_stack.len());
            true
        } else {
            self.status = String::from("Nothing to undo");
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            if self.undo_stack.len() >= MAX_UNDO {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(self.map.clone());
            self.map = next;
            self.status = format!("Redo ({} left)", self.redo_stack.len());
            true
        } else {
            self.status = String::from("Nothing to redo");
            false
        }
    }

    pub fn new_blank_map(&mut self) {
        self.push_undo();
        self.map = MapData::new(self.map.width, self.map.height, TILE_GRASS);
        self.pan_x = 0;
        self.pan_y = 0;
        self.status = format!("New {}x{} grass map created", self.map.width, self.map.height);
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.map = build_dungeon_village_showcase();
        self.tileset = Tileset::build_default();
        self.layer_visible = [true, true, false, true];
        self.collision_overlay = false;
        self.zoom = 1;
        self.pan_x = 0;
        self.pan_y = 0;
        self.status = String::from("Reloaded 24x16 Fantasy Dungeon-Village Showcase");
    }

    pub fn resize_map(&mut self, w: u32, h: u32) {
        if self.map.width == w && self.map.height == h {
            self.status = format!("Map already {w}x{h}");
            return;
        }
        self.push_undo();
        self.map.resize_preserve(w, h);
        self.pan_x = 0;
        self.pan_y = 0;
        self.cursor_tile = (
            self.cursor_tile.0.min((self.map.width as i32) - 1),
            self.cursor_tile.1.min((self.map.height as i32) - 1),
        );
        self.status = format!("Resized map to {}x{}", self.map.width, self.map.height);
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.focus = FocusField::None;
        if tool == Tool::EntityStamp {
            self.active_layer = LAYER_ENTITIES;
            self.layer_visible[LAYER_ENTITIES] = true;
        }
        self.status = format!("Tool: {} ({})", tool.name(), tool.shortcut());
    }

    pub fn toggle_auto_mode(&mut self) {
        self.auto_mode = self.auto_mode.toggle();
        self.status = format!("Auto-Tile mode: {}", self.auto_mode.label());
    }

    pub fn select_tile(&mut self, tile_id: u8) {
        if tile_id >= 1 && (tile_id as usize) <= TILE_COUNT {
            self.selected_tile = tile_id;
            if is_wall_tile(tile_id) {
                self.auto_mode = AutoTileMode::Wall;
            } else if tile_id == TILE_WATER || tile_id == TILE_BRIDGE {
                self.auto_mode = AutoTileMode::Water;
            }
            if let Some(info) = tile_info(tile_id) {
                self.status = format!("Tile #{:02}: {} ({})", info.id, info.name, info.category);
            }
        }
    }

    pub fn select_entity_kind(&mut self, kind: EntityKind) {
        self.selected_entity = kind;
        self.tool = Tool::EntityStamp;
        self.active_layer = LAYER_ENTITIES;
        self.layer_visible[LAYER_ENTITIES] = true;
        self.status = format!("Entity Stamp: {} ({})", kind.type_name(), kind.default_label());
    }

    pub fn select_layer(&mut self, layer: usize) {
        if layer < LAYER_COUNT {
            self.active_layer = layer;
            self.focus = FocusField::None;
            if layer == LAYER_COLLISION && !self.collision_overlay {
                self.collision_overlay = true;
                self.layer_visible[LAYER_COLLISION] = true;
            }
            self.status = format!("Active Layer: {}", LAYER_NAMES[layer]);
        }
    }

    pub fn toggle_layer_visibility(&mut self, layer: usize) {
        if layer < LAYER_COUNT {
            self.layer_visible[layer] = !self.layer_visible[layer];
            if layer == LAYER_COLLISION {
                self.collision_overlay = self.layer_visible[LAYER_COLLISION];
            }
            self.status = format!(
                "Layer {}: {}",
                LAYER_NAMES[layer],
                if self.layer_visible[layer] { "Visible" } else { "Hidden" }
            );
        }
    }

    pub fn toggle_grid(&mut self) {
        self.grid_visible = !self.grid_visible;
        self.status = format!("Grid: {}", if self.grid_visible { "ON" } else { "OFF" });
    }

    pub fn toggle_collision_overlay(&mut self) {
        self.collision_overlay = !self.collision_overlay;
        self.layer_visible[LAYER_COLLISION] = self.collision_overlay;
        self.status = format!(
            "Collision Overlay: {} ({} solid)",
            if self.collision_overlay { "ON" } else { "OFF" },
            self.map.solid_count()
        );
    }

    pub fn toggle_entities_overlay(&mut self) {
        self.toggle_layer_visibility(LAYER_ENTITIES);
    }

    pub fn set_zoom(&mut self, z: i32) {
        self.zoom = z.clamp(MIN_ZOOM, MAX_ZOOM);
        if self.zoom == 1 {
            self.pan_x = 0;
            self.pan_y = 0;
        }
        self.status = format!("Zoom: {}x ({}px/tile)", self.zoom, 16 * self.zoom);
    }

    pub fn pan_by(&mut self, dx_tiles: i32, dy_tiles: i32) {
        let step = 16 * self.zoom;
        self.pan_x += dx_tiles * step;
        self.pan_y += dy_tiles * step;
    }

    pub fn reset_pan(&mut self) {
        self.pan_x = 0;
        self.pan_y = 0;
    }

    pub fn clear_active_layer(&mut self) {
        self.push_undo();
        match self.active_layer {
            LAYER_GROUND => {
                for v in &mut self.map.ground {
                    *v = TILE_EMPTY;
                }
            }
            LAYER_WALLS => {
                for v in &mut self.map.walls {
                    *v = TILE_EMPTY;
                }
            }
            LAYER_COLLISION => {
                for v in &mut self.map.collision {
                    *v = 0;
                }
            }
            LAYER_ENTITIES => {
                self.map.entities.clear();
            }
            _ => {}
        }
        self.status = format!("Cleared layer {}", LAYER_NAMES[self.active_layer]);
    }

    pub fn sync_auto_collision(&mut self) {
        self.push_undo();
        self.map.sync_auto_collision();
        self.collision_overlay = true;
        self.layer_visible[LAYER_COLLISION] = true;
        self.status = format!("Auto-synced {} solid collision tiles", self.map.solid_count());
    }

    // ========================================================================
    // Tool Operations (Pure Integer)
    // ========================================================================

    /// Apply 4-bit NESW Auto-Tile at `(tx, ty)`.
    /// - Wall mode places on `Walls/Decor`, then recomputes 4-bit NESW bitmask for `(tx, ty)`
    ///   and all 4 cardinal wall neighbors (`Wall Top`, `Wall Front`, `Wall Corner`).
    /// - Water mode places on `Ground` (auto-bridging across cobble/dirt road crossings where
    ///   water borders N+S or E+W), and triggers 4-bit NESW shoreline rendering.
    pub fn apply_autotile_cell(&mut self, tx: u32, ty: u32, erase: bool) {
        if tx >= self.map.width || ty >= self.map.height {
            return;
        }
        match self.auto_mode {
            AutoTileMode::Wall => {
                if erase {
                    self.map.set_wall(tx, ty, TILE_EMPTY);
                } else {
                    self.map.set_wall(tx, ty, TILE_WALL_TOP);
                }
                self.recompute_wall_neighborhood(tx, ty);
            }
            AutoTileMode::Water => {
                if erase {
                    self.map.set_ground(tx, ty, TILE_GRASS);
                } else {
                    let prev = self.map.get_ground(tx, ty);
                    let mask = self.map.water_nesw_mask(tx, ty);
                    let is_road = prev == TILE_COBBLE || prev == TILE_DIRT;
                    let bridge_cross = ((mask & (MASK_N | MASK_S)) == (MASK_N | MASK_S))
                        || ((mask & (MASK_E | MASK_W)) == (MASK_E | MASK_W));
                    if is_road && bridge_cross {
                        self.map.set_ground(tx, ty, TILE_BRIDGE);
                    } else {
                        self.map.set_ground(tx, ty, TILE_WATER);
                    }
                }
            }
        }
    }

    fn recompute_wall_neighborhood(&mut self, cx: u32, cy: u32) {
        let coords: [(i32, i32); 5] = [
            (cx as i32, cy as i32),
            (cx as i32, cy as i32 - 1),
            (cx as i32 + 1, cy as i32),
            (cx as i32, cy as i32 + 1),
            (cx as i32 - 1, cy as i32),
        ];
        // Snapshot masks first so all 5 cells evaluate consistently against the updated wall presence
        let mut updates: Vec<(u32, u32, u8)> = Vec::with_capacity(5);
        for (nx, ny) in coords {
            if self.map.in_bounds(nx, ny) {
                let ux = nx as u32;
                let uy = ny as u32;
                if is_wall_tile(self.map.get_wall(ux, uy)) {
                    let mask = self.map.wall_nesw_mask(ux, uy);
                    updates.push((ux, uy, wall_tile_for_nesw_mask(mask)));
                }
            }
        }
        for (ux, uy, tile_id) in updates {
            self.map.set_wall(ux, uy, tile_id);
        }
    }

    fn paint_single_cell(&mut self, tx: u32, ty: u32, tool: Tool, secondary: bool) {
        if tx >= self.map.width || ty >= self.map.height {
            return;
        }
        match tool {
            Tool::Brush => match self.active_layer {
                LAYER_GROUND => {
                    let v = if secondary { TILE_EMPTY } else { self.selected_tile };
                    self.map.set_ground(tx, ty, v);
                }
                LAYER_WALLS => {
                    let v = if secondary { TILE_EMPTY } else { self.selected_tile };
                    self.map.set_wall(tx, ty, v);
                }
                LAYER_COLLISION => {
                    self.map.set_collision(tx, ty, !secondary);
                }
                LAYER_ENTITIES => {
                    if secondary {
                        self.map.remove_entity_at(tx, ty);
                    } else {
                        self.map.place_entity(
                            self.selected_entity,
                            tx,
                            ty,
                            String::from(self.selected_entity.default_label()),
                        );
                    }
                }
                _ => {}
            },
            Tool::AutoTile => {
                self.apply_autotile_cell(tx, ty, secondary);
            }
            Tool::Eraser => match self.active_layer {
                LAYER_GROUND => self.map.set_ground(tx, ty, TILE_EMPTY),
                LAYER_WALLS => self.map.set_wall(tx, ty, TILE_EMPTY),
                LAYER_COLLISION => self.map.set_collision(tx, ty, false),
                LAYER_ENTITIES => {
                    self.map.remove_entity_at(tx, ty);
                }
                _ => {}
            },
            Tool::EntityStamp => {
                if secondary {
                    self.map.remove_entity_at(tx, ty);
                } else {
                    self.map.place_entity(
                        self.selected_entity,
                        tx,
                        ty,
                        String::from(self.selected_entity.default_label()),
                    );
                }
            }
            _ => {}
        }
    }

    fn paint_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, tool: Tool, secondary: bool) {
        let mut x = x0;
        let mut y = y0;
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            if self.map.in_bounds(x, y) {
                self.paint_single_cell(x as u32, y as u32, tool, secondary);
            }
            if x == x1 && y == y1 {
                break;
            }
            let e2 = err * 2;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    pub fn apply_rect_fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, secondary: bool) {
        let min_x = x0.min(x1).max(0) as u32;
        let max_x = x0.max(x1).min((self.map.width as i32) - 1) as u32;
        let min_y = y0.min(y1).max(0) as u32;
        let max_y = y0.max(y1).min((self.map.height as i32) - 1) as u32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                self.paint_single_cell(x, y, Tool::Brush, secondary);
            }
        }
        let cnt = (max_x - min_x + 1) * (max_y - min_y + 1);
        self.status = format!("Rect filled {cnt} tiles on {}", LAYER_NAMES[self.active_layer]);
    }

    /// Iterative heap-queue 4-connected Flood Fill (zero recursion for 64 KiB stack safety).
    pub fn apply_flood_fill(&mut self, sx: u32, sy: u32, secondary: bool) -> usize {
        if sx >= self.map.width || sy >= self.map.height || self.active_layer == LAYER_ENTITIES {
            return 0;
        }
        let layer = self.active_layer;
        let target = self.map.get_layer_cell(layer, sx, sy);
        let replacement = match layer {
            LAYER_COLLISION => u8::from(!secondary),
            _ => {
                if secondary {
                    TILE_EMPTY
                } else {
                    self.selected_tile
                }
            }
        };
        if target == replacement {
            return 0;
        }

        let w = self.map.width;
        let h = self.map.height;
        let mut visited = vec![false; (w as usize) * (h as usize)];
        let mut stack: Vec<(u32, u32)> = Vec::with_capacity(64);
        stack.push((sx, sy));
        visited[self.map.idx(sx, sy)] = true;
        let mut filled = 0usize;

        while let Some((cx, cy)) = stack.pop() {
            self.map.set_layer_cell(layer, cx, cy, replacement);
            filled += 1;

            let neighbors = [
                (cx.wrapping_sub(1), cy, cx > 0),
                (cx + 1, cy, cx + 1 < w),
                (cx, cy.wrapping_sub(1), cy > 0),
                (cx, cy + 1, cy + 1 < h),
            ];
            for (nx, ny, ok) in neighbors {
                if !ok {
                    continue;
                }
                let ni = self.map.idx(nx, ny);
                if !visited[ni] && self.map.get_layer_cell(layer, nx, ny) == target {
                    visited[ni] = true;
                    stack.push((nx, ny));
                }
            }
        }
        self.status = format!("Flood filled {filled} tiles on {}", LAYER_NAMES[layer]);
        filled
    }

    pub fn apply_eyedropper(&mut self, tx: u32, ty: u32) -> bool {
        if tx >= self.map.width || ty >= self.map.height {
            return false;
        }
        if self.active_layer == LAYER_ENTITIES {
            if let Some(ent) = self.map.entity_at(tx, ty) {
                let k = ent.kind;
                self.selected_entity = k;
                self.status = format!("Picked entity: {}", k.type_name());
                return true;
            }
        }
        let primary = match self.active_layer {
            LAYER_GROUND => self.map.get_ground(tx, ty),
            LAYER_WALLS => self.map.get_wall(tx, ty),
            _ => {
                let w = self.map.get_wall(tx, ty);
                if w != TILE_EMPTY { w } else { self.map.get_ground(tx, ty) }
            }
        };
        let picked = if primary != TILE_EMPTY {
            primary
        } else {
            let w = self.map.get_wall(tx, ty);
            if w != TILE_EMPTY { w } else { self.map.get_ground(tx, ty) }
        };
        if picked != TILE_EMPTY {
            self.select_tile(picked);
            true
        } else {
            self.status = String::from("Eyedropper: empty cell");
            false
        }
    }

    pub fn begin_canvas_press(&mut self, tx: i32, ty: i32, secondary: bool) -> bool {
        if !self.map.in_bounds(tx, ty) {
            return false;
        }
        self.focus = FocusField::None;
        self.cursor_tile = (tx, ty);
        let ux = tx as u32;
        let uy = ty as u32;

        match self.tool {
            Tool::Eyedropper => {
                self.apply_eyedropper(ux, uy);
                true
            }
            Tool::FloodFill => {
                self.push_undo();
                self.apply_flood_fill(ux, uy, secondary);
                true
            }
            Tool::RectFill => {
                self.drag = Some(DragState {
                    start: (tx, ty),
                    last: (tx, ty),
                    secondary,
                    tool: Tool::RectFill,
                });
                true
            }
            Tool::EntityStamp => {
                self.push_undo();
                self.paint_single_cell(ux, uy, Tool::EntityStamp, secondary);
                if secondary {
                    self.status = format!("Removed entity at ({tx},{ty})");
                } else {
                    self.status = format!(
                        "Stamped {} at ({tx},{ty})",
                        self.selected_entity.default_label()
                    );
                }
                true
            }
            t @ (Tool::Brush | Tool::AutoTile | Tool::Eraser) => {
                self.push_undo();
                self.paint_single_cell(ux, uy, t, secondary);
                self.drag = Some(DragState {
                    start: (tx, ty),
                    last: (tx, ty),
                    secondary,
                    tool: t,
                });
                true
            }
        }
    }

    pub fn update_canvas_drag(&mut self, tx: i32, ty: i32) -> bool {
        if !self.map.in_bounds(tx, ty) {
            return false;
        }
        self.cursor_tile = (tx, ty);
        let Some(d) = self.drag.clone() else {
            return false;
        };
        if d.last == (tx, ty) {
            return false;
        }
        match d.tool {
            Tool::RectFill => {
                if let Some(cur) = &mut self.drag {
                    cur.last = (tx, ty);
                }
                true
            }
            t @ (Tool::Brush | Tool::AutoTile | Tool::Eraser) => {
                self.paint_line(d.last.0, d.last.1, tx, ty, t, d.secondary);
                if let Some(cur) = &mut self.drag {
                    cur.last = (tx, ty);
                }
                true
            }
            _ => false,
        }
    }

    pub fn finish_canvas_drag(&mut self) -> bool {
        let Some(d) = self.drag.take() else {
            return false;
        };
        if d.tool == Tool::RectFill {
            self.push_undo();
            self.apply_rect_fill(d.start.0, d.start.1, d.last.0, d.last.1, d.secondary);
            return true;
        }
        true
    }

    // ========================================================================
    // File I/O & Industry Format Export / Import via `FsBackend`
    // ========================================================================

    fn export_dir(&self) -> String {
        parent_dir(&self.file_path).unwrap_or_else(|| String::from("/home"))
    }

    fn path_in_dir(&self, filename: &str) -> String {
        let dir = self.export_dir();
        if dir == "/" {
            format!("/{filename}")
        } else {
            format!("{dir}/{filename}")
        }
    }

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.clone()
        };
        let proj = TileForgeProject {
            map: self.map.clone(),
            layer_visible: self.layer_visible,
            grid_visible: self.grid_visible,
            collision_overlay: self.collision_overlay,
            zoom: self.zoom,
        };
        let json = export_project_json(&proj);
        if let Err(e) = fs.write_file(&path, json.as_bytes()) {
            self.sem_log.log_error(self.clock_ms, 0, "file.save", &path, &e);
            return Err(e);
        }
        self.dirty = false;
        self.last_export = format!("Saved {}", path);
        self.status = format!("Saved project to {path} ({}B)", json.len());
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "file.save",
            &path,
            &format!("{}B {}x{}", json.len(), self.map.width, self.map.height),
        );
        Ok(())
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.clone()
        };
        let bytes = match fs.read_file(&path, 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(self.clock_ms, 0, "file.load", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let e = String::from("Invalid UTF-8");
                self.sem_log.log_error(self.clock_ms, 0, "file.load", &path, &e);
                return Err(e);
            }
        };
        let proj = match import_project_json(text) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log.log_error(self.clock_ms, 0, "file.load", &path, &e);
                return Err(e);
            }
        };
        self.push_undo();
        self.map = proj.map;
        self.layer_visible = proj.layer_visible;
        self.grid_visible = proj.grid_visible;
        self.collision_overlay = proj.collision_overlay;
        self.zoom = proj.zoom;
        self.pan_x = 0;
        self.pan_y = 0;
        self.dirty = false;
        self.last_export = format!("Loaded {}", path);
        self.status = format!(
            "Loaded {}x{} project ({} entities)",
            self.map.width,
            self.map.height,
            self.map.entities.len()
        );
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "file.load",
            &path,
            &format!("{}x{} {} ents", self.map.width, self.map.height, self.map.entities.len()),
        );
        Ok(())
    }

    pub fn export_tmx_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.path_in_dir("level.tmx");
        let xml = export_tmx(&self.map, self.layer_visible);
        if let Err(e) = fs.write_file(&path, xml.as_bytes()) {
            self.sem_log.log_error(self.clock_ms, 0, "export.tmx", &path, &e);
            return Err(e);
        }
        self.last_export = format!("TMX ({}B)", xml.len());
        self.status = format!("Exported Tiled XML to {path} ({}B)", xml.len());
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "export.tmx",
            &path,
            &format!("{}B", xml.len()),
        );
        Ok(path)
    }

    pub fn import_tmx_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let path = if self.file_path.ends_with(".tmx") {
            self.file_path.clone()
        } else {
            self.path_in_dir("level.tmx")
        };
        let bytes = match fs.read_file(&path, 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(self.clock_ms, 0, "import.tmx", &path, &e);
                return Err(e);
            }
        };
        let xml = match core::str::from_utf8(&bytes) {
            Ok(x) => x,
            Err(_) => {
                let e = String::from("TMX invalid UTF-8");
                self.sem_log.log_error(self.clock_ms, 0, "import.tmx", &path, &e);
                return Err(e);
            }
        };
        let res = match import_tmx(xml) {
            Ok(r) => r,
            Err(e) => {
                self.sem_log.log_error(self.clock_ms, 0, "import.tmx", &path, &e);
                return Err(e);
            }
        };
        self.push_undo();
        self.map = res.map;
        self.layer_visible = res.layer_visible;
        self.collision_overlay = res.layer_visible[LAYER_COLLISION];
        self.pan_x = 0;
        self.pan_y = 0;
        self.last_export = format!("Imp TMX {}x{}", self.map.width, self.map.height);
        self.status = format!(
            "Imported TMX {path} ({}x{}, {} ents)",
            self.map.width,
            self.map.height,
            self.map.entities.len()
        );
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "import.tmx",
            &path,
            &format!("{}x{} {} ents", self.map.width, self.map.height, self.map.entities.len()),
        );
        Ok(())
    }

    pub fn export_ldtk_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.path_in_dir("level.ldtk");
        let json = export_ldtk_json(&self.map, self.layer_visible);
        if let Err(e) = fs.write_file(&path, json.as_bytes()) {
            self.sem_log.log_error(self.clock_ms, 0, "export.ldtk", &path, &e);
            return Err(e);
        }
        self.last_export = format!("LDtk ({}B)", json.len());
        self.status = format!("Exported LDtk JSON to {path} ({}B)", json.len());
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "export.ldtk",
            &path,
            &format!("{}B", json.len()),
        );
        Ok(path)
    }

    pub fn export_map_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.path_in_dir("level.png");
        let img = self.tileset.render_flattened_map(
            &self.map,
            self.layer_visible,
            self.collision_overlay,
        );
        let png = encode_png(&img);
        if let Err(e) = fs.write_file(&path, &png) {
            self.sem_log.log_error(self.clock_ms, 0, "export.png", &path, &e);
            return Err(e);
        }
        self.last_export = format!("Map PNG {}x{}", img.width, img.height);
        self.status = format!(
            "Exported flattened PNG {path} ({}x{}, {}B)",
            img.width,
            img.height,
            png.len()
        );
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "export.png",
            &path,
            &format!("{}x{} {}B", img.width, img.height, png.len()),
        );
        Ok(path)
    }

    pub fn export_tileset_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.path_in_dir("tileset.png");
        let png = self.tileset.encode_tileset_png();
        if let Err(e) = fs.write_file(&path, &png) {
            self.sem_log.log_error(self.clock_ms, 0, "export.tileset", &path, &e);
            return Err(e);
        }
        self.last_export = format!("Tileset PNG ({}B)", png.len());
        self.status = format!("Exported 24-tile PNG to {path} ({}B)", png.len());
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "export.tileset",
            &path,
            &format!("{}B", png.len()),
        );
        Ok(path)
    }

    pub fn import_tileset_png_from_fs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        let path = if self.file_path.ends_with(".png") {
            self.file_path.clone()
        } else {
            self.path_in_dir("tileset.png")
        };
        let bytes = match fs.read_file(&path, 4 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(self.clock_ms, 0, "import.tileset", &path, &e);
                return Err(e);
            }
        };
        let img = match decode_image(&bytes) {
            Ok(im) => im,
            Err(e) => {
                self.sem_log.log_error(self.clock_ms, 0, "import.tileset", &path, &e);
                return Err(e);
            }
        };
        let count = self.tileset.import_from_image(&img);
        if count == 0 {
            let e = String::from("Image smaller than 16x16");
            self.sem_log.log_error(self.clock_ms, 0, "import.tileset", &path, &e);
            return Err(e);
        }
        self.last_export = format!("Imp {count} tiles");
        self.status = format!(
            "Imported {count} tiles (16x16) from {path} ({}x{})",
            img.width, img.height
        );
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "import.tileset",
            &path,
            &format!("{count} tiles {}x{}", img.width, img.height),
        );
        Ok(count)
    }
}
