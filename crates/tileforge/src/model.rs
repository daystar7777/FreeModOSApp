//! TileForge — Core data model for 2D tilemaps, 4 dedicated layers, 7 map tools,
//! 4-bit NESW auto-tiling, and game entities. Pure integer (`#![deny(clippy::float_arithmetic)]`).

use alloc::{string::String, vec, vec::Vec};

pub const TILE_SIZE: u32 = 16;
pub const TILE_COUNT: usize = 24;
pub const TILESET_PNG_COLS: u32 = 6;
pub const TILESET_PNG_ROWS: u32 = 4;

pub const MAX_MAP_W: u32 = 64;
pub const MAX_MAP_H: u32 = 64;
pub const MIN_MAP_W: u32 = 4;
pub const MIN_MAP_H: u32 = 4;

pub const MAP_PRESETS: [(u32, u32); 3] = [(16, 12), (24, 16), (32, 24)];

pub const LAYER_COUNT: usize = 4;
pub const LAYER_GROUND: usize = 0;
pub const LAYER_WALLS: usize = 1;
pub const LAYER_COLLISION: usize = 2;
pub const LAYER_ENTITIES: usize = 3;

// Canonical 1-based tile IDs (0 = empty/transparent)
pub const TILE_EMPTY: u8 = 0;
pub const TILE_GRASS: u8 = 1;
pub const TILE_FLOWERS: u8 = 2;
pub const TILE_DIRT: u8 = 3;
pub const TILE_COBBLE: u8 = 4;
pub const TILE_WATER: u8 = 5;
pub const TILE_BRIDGE: u8 = 6;
pub const TILE_WALL_TOP: u8 = 7;
pub const TILE_WALL_FRONT: u8 = 8;
pub const TILE_WALL_CORNER: u8 = 9;
pub const TILE_PINE: u8 = 10;
pub const TILE_BUSH: u8 = 11;
pub const TILE_WOOD_FLOOR: u8 = 12;
pub const TILE_DOOR: u8 = 13;
pub const TILE_CHEST: u8 = 14;
pub const TILE_TORCH: u8 = 15;
pub const TILE_STAIRS: u8 = 16;
pub const TILE_SPIKES: u8 = 17;
pub const TILE_LAVA: u8 = 18;
pub const TILE_CLIFF: u8 = 19;
pub const TILE_FENCE: u8 = 20;
pub const TILE_CRYSTAL: u8 = 21;
pub const TILE_CRATE: u8 = 22;
pub const TILE_ROOF_RED: u8 = 23;
pub const TILE_ROOF_BLUE: u8 = 24;

// 4-bit NESW cardinal neighbor bitmask bits
pub const MASK_N: u8 = 1 << 0;
pub const MASK_E: u8 = 1 << 1;
pub const MASK_S: u8 = 1 << 2;
pub const MASK_W: u8 = 1 << 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileInfo {
    pub id: u8,
    pub name: &'static str,
    pub category: &'static str,
    pub default_solid: bool,
    pub overlay_hint: bool,
}

pub const TILE_CATALOG: [TileInfo; TILE_COUNT] = [
    TileInfo { id: 1,  name: "Grass",       category: "Ground", default_solid: false, overlay_hint: false },
    TileInfo { id: 2,  name: "Flowers",     category: "Ground", default_solid: false, overlay_hint: false },
    TileInfo { id: 3,  name: "Dirt Path",   category: "Ground", default_solid: false, overlay_hint: false },
    TileInfo { id: 4,  name: "Stone Road",  category: "Ground", default_solid: false, overlay_hint: false },
    TileInfo { id: 5,  name: "River Water", category: "Water",  default_solid: true,  overlay_hint: false },
    TileInfo { id: 6,  name: "Wood Bridge", category: "Ground", default_solid: false, overlay_hint: false },
    TileInfo { id: 7,  name: "Wall Top",    category: "Wall",   default_solid: true,  overlay_hint: false },
    TileInfo { id: 8,  name: "Wall Front",  category: "Wall",   default_solid: true,  overlay_hint: false },
    TileInfo { id: 9,  name: "Wall Corner", category: "Wall",   default_solid: true,  overlay_hint: false },
    TileInfo { id: 10, name: "Pine Tree",   category: "Decor",  default_solid: true,  overlay_hint: true  },
    TileInfo { id: 11, name: "Oak Bush",    category: "Decor",  default_solid: true,  overlay_hint: true  },
    TileInfo { id: 12, name: "Wood Floor",  category: "Floor",  default_solid: false, overlay_hint: false },
    TileInfo { id: 13, name: "Dungeon Door",category: "Decor",  default_solid: false, overlay_hint: true  },
    TileInfo { id: 14, name: "Chest",       category: "Decor",  default_solid: true,  overlay_hint: true  },
    TileInfo { id: 15, name: "Glow Torch",  category: "Decor",  default_solid: false, overlay_hint: true  },
    TileInfo { id: 16, name: "Stone Stairs",category: "Floor",  default_solid: false, overlay_hint: false },
    TileInfo { id: 17, name: "Floor Spikes",category: "Hazard", default_solid: true,  overlay_hint: true  },
    TileInfo { id: 18, name: "Molten Lava", category: "Hazard", default_solid: true,  overlay_hint: false },
    TileInfo { id: 19, name: "Cliff Edge",  category: "Terrain",default_solid: true,  overlay_hint: false },
    TileInfo { id: 20, name: "Wood Fence",  category: "Decor",  default_solid: true,  overlay_hint: true  },
    TileInfo { id: 21, name: "Crystal",     category: "Decor",  default_solid: true,  overlay_hint: true  },
    TileInfo { id: 22, name: "Wood Crate",  category: "Decor",  default_solid: true,  overlay_hint: true  },
    TileInfo { id: 23, name: "Roof Red",    category: "Roof",   default_solid: true,  overlay_hint: false },
    TileInfo { id: 24, name: "Roof Blue",   category: "Roof",   default_solid: true,  overlay_hint: false },
];

pub fn tile_info(tile_id: u8) -> Option<&'static TileInfo> {
    if tile_id >= 1 && (tile_id as usize) <= TILE_COUNT {
        Some(&TILE_CATALOG[(tile_id - 1) as usize])
    } else {
        None
    }
}

pub fn is_wall_tile(tile_id: u8) -> bool {
    matches!(tile_id, TILE_WALL_TOP | TILE_WALL_FRONT | TILE_WALL_CORNER)
}

pub fn is_water_family(tile_id: u8) -> bool {
    matches!(tile_id, TILE_WATER | TILE_BRIDGE)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Brush,
    AutoTile,
    RectFill,
    FloodFill,
    Eraser,
    Eyedropper,
    EntityStamp,
}

impl Tool {
    pub const ALL: [Tool; 7] = [
        Tool::Brush,
        Tool::AutoTile,
        Tool::RectFill,
        Tool::FloodFill,
        Tool::Eraser,
        Tool::Eyedropper,
        Tool::EntityStamp,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Tool::Brush)
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Brush => "Brush",
            Tool::AutoTile => "Auto-Tile",
            Tool::RectFill => "Rect Fill",
            Tool::FloodFill => "Flood Fill",
            Tool::Eraser => "Eraser",
            Tool::Eyedropper => "Eyedropper",
            Tool::EntityStamp => "Entity Stamp",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Tool::Brush => "Brush B",
            Tool::AutoTile => "Auto A",
            Tool::RectFill => "Rect R",
            Tool::FloodFill => "Fill G",
            Tool::Eraser => "Erase E",
            Tool::Eyedropper => "Pick I",
            Tool::EntityStamp => "Entity Stamp (T)",
        }
    }

    pub fn shortcut(self) -> char {
        match self {
            Tool::Brush => 'B',
            Tool::AutoTile => 'A',
            Tool::RectFill => 'R',
            Tool::FloodFill => 'G',
            Tool::Eraser => 'E',
            Tool::Eyedropper => 'I',
            Tool::EntityStamp => 'T',
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoTileMode {
    Wall,
    Water,
}

impl AutoTileMode {
    pub fn label(self) -> &'static str {
        match self {
            AutoTileMode::Wall => "Auto: Wall",
            AutoTileMode::Water => "Auto: Water",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            AutoTileMode::Wall => AutoTileMode::Water,
            AutoTileMode::Water => AutoTileMode::Wall,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    PlayerSpawn,
    Enemy,
    Chest,
    Portal,
    Npc,
    Trigger,
}

impl EntityKind {
    pub const ALL: [EntityKind; 6] = [
        EntityKind::PlayerSpawn,
        EntityKind::Enemy,
        EntityKind::Chest,
        EntityKind::Portal,
        EntityKind::Npc,
        EntityKind::Trigger,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(EntityKind::PlayerSpawn)
    }

    pub fn index(self) -> usize {
        match self {
            EntityKind::PlayerSpawn => 0,
            EntityKind::Enemy => 1,
            EntityKind::Chest => 2,
            EntityKind::Portal => 3,
            EntityKind::Npc => 4,
            EntityKind::Trigger => 5,
        }
    }

    pub fn type_name(self) -> &'static str {
        match self {
            EntityKind::PlayerSpawn => "PlayerSpawn",
            EntityKind::Enemy => "Enemy",
            EntityKind::Chest => "Chest",
            EntityKind::Portal => "Portal",
            EntityKind::Npc => "NPC",
            EntityKind::Trigger => "Trigger",
        }
    }

    pub fn default_label(self) -> &'static str {
        match self {
            EntityKind::PlayerSpawn => "PlayerSpawn",
            EntityKind::Enemy => "Slime",
            EntityKind::Chest => "Chest",
            EntityKind::Portal => "Portal",
            EntityKind::Npc => "NPC",
            EntityKind::Trigger => "Trigger",
        }
    }

    pub fn short_btn(self) -> &'static str {
        match self {
            EntityKind::PlayerSpawn => "Player",
            EntityKind::Enemy => "Enemy",
            EntityKind::Chest => "Chest",
            EntityKind::Portal => "Portal",
            EntityKind::Npc => "NPC",
            EntityKind::Trigger => "Trigger",
        }
    }

    pub fn badge_char(self) -> &'static str {
        match self {
            EntityKind::PlayerSpawn => "P",
            EntityKind::Enemy => "S",
            EntityKind::Chest => "C",
            EntityKind::Portal => "O",
            EntityKind::Npc => "N",
            EntityKind::Trigger => "T",
        }
    }

    /// Accent color in `0xRRGGBB` format for entity markers & LDtk defs.
    pub fn color_rgb(self) -> u32 {
        match self {
            EntityKind::PlayerSpawn => 0x10B981, // emerald
            EntityKind::Enemy => 0xEF4444,       // crimson
            EntityKind::Chest => 0xF59E0B,       // gold
            EntityKind::Portal => 0xA855F7,      // violet
            EntityKind::Npc => 0x38BDF8,         // sky
            EntityKind::Trigger => 0xEAB308,     // amber-yellow
        }
    }

    pub fn parse_kind(s: &str) -> Self {
        let lower = s.trim();
        if lower.eq_ignore_ascii_case("playerspawn") || lower.eq_ignore_ascii_case("player") {
            EntityKind::PlayerSpawn
        } else if lower.eq_ignore_ascii_case("enemy") || lower.eq_ignore_ascii_case("slime") {
            EntityKind::Enemy
        } else if lower.eq_ignore_ascii_case("chest") || lower.eq_ignore_ascii_case("loot") {
            EntityKind::Chest
        } else if lower.eq_ignore_ascii_case("portal") || lower.eq_ignore_ascii_case("exit") {
            EntityKind::Portal
        } else if lower.eq_ignore_ascii_case("npc") || lower.eq_ignore_ascii_case("villager") {
            EntityKind::Npc
        } else if lower.eq_ignore_ascii_case("trigger") || lower.eq_ignore_ascii_case("event") {
            EntityKind::Trigger
        } else {
            EntityKind::Trigger
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entity {
    pub id: u32,
    pub kind: EntityKind,
    pub x: u32,
    pub y: u32,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FilePath,
}

pub const LAYER_NAMES: [&str; LAYER_COUNT] = [
    "Ground",
    "Walls/Decor",
    "Collision",
    "Entities",
];

pub const LAYER_COLORS: [u32; LAYER_COUNT] = [
    0x22C55E, // Ground: emerald
    0x60A5FA, // Walls/Decor: sky
    0xEF4444, // Collision: crimson
    0xC084FC, // Entities: violet
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapData {
    pub width: u32,
    pub height: u32,
    pub ground: Vec<u8>,
    pub walls: Vec<u8>,
    pub collision: Vec<u8>,
    pub entities: Vec<Entity>,
    pub next_entity_id: u32,
}

impl MapData {
    pub fn new(width: u32, height: u32, fill_ground: u8) -> Self {
        let w = width.clamp(MIN_MAP_W, MAX_MAP_W);
        let h = height.clamp(MIN_MAP_H, MAX_MAP_H);
        let len = (w as usize) * (h as usize);
        Self {
            width: w,
            height: h,
            ground: vec![fill_ground; len],
            walls: vec![TILE_EMPTY; len],
            collision: vec![0; len],
            entities: Vec::new(),
            next_entity_id: 1,
        }
    }

    #[inline]
    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height
    }

    #[inline]
    pub fn idx(&self, x: u32, y: u32) -> usize {
        (y as usize) * (self.width as usize) + (x as usize)
    }

    pub fn get_ground(&self, x: u32, y: u32) -> u8 {
        if x < self.width && y < self.height {
            self.ground[self.idx(x, y)]
        } else {
            TILE_EMPTY
        }
    }

    pub fn set_ground(&mut self, x: u32, y: u32, tile: u8) {
        if x < self.width && y < self.height {
            let i = self.idx(x, y);
            self.ground[i] = if (tile as usize) <= TILE_COUNT { tile } else { TILE_EMPTY };
        }
    }

    pub fn get_wall(&self, x: u32, y: u32) -> u8 {
        if x < self.width && y < self.height {
            self.walls[self.idx(x, y)]
        } else {
            TILE_EMPTY
        }
    }

    pub fn set_wall(&mut self, x: u32, y: u32, tile: u8) {
        if x < self.width && y < self.height {
            let i = self.idx(x, y);
            self.walls[i] = if (tile as usize) <= TILE_COUNT { tile } else { TILE_EMPTY };
        }
    }

    pub fn get_collision(&self, x: u32, y: u32) -> bool {
        if x < self.width && y < self.height {
            self.collision[self.idx(x, y)] != 0
        } else {
            false
        }
    }

    pub fn set_collision(&mut self, x: u32, y: u32, solid: bool) {
        if x < self.width && y < self.height {
            let i = self.idx(x, y);
            self.collision[i] = if solid { 1 } else { 0 };
        }
    }

    pub fn get_layer_cell(&self, layer: usize, x: u32, y: u32) -> u8 {
        match layer {
            LAYER_GROUND => self.get_ground(x, y),
            LAYER_WALLS => self.get_wall(x, y),
            LAYER_COLLISION => u8::from(self.get_collision(x, y)),
            _ => 0,
        }
    }

    pub fn set_layer_cell(&mut self, layer: usize, x: u32, y: u32, val: u8) {
        match layer {
            LAYER_GROUND => self.set_ground(x, y, val),
            LAYER_WALLS => self.set_wall(x, y, val),
            LAYER_COLLISION => self.set_collision(x, y, val != 0),
            _ => {}
        }
    }

    pub fn solid_count(&self) -> usize {
        self.collision.iter().filter(|&&v| v != 0).count()
    }

    pub fn non_empty_wall_count(&self) -> usize {
        self.walls.iter().filter(|&&v| v != 0).count()
    }

    pub fn entity_at(&self, x: u32, y: u32) -> Option<&Entity> {
        self.entities.iter().find(|e| e.x == x && e.y == y)
    }

    pub fn place_entity(&mut self, kind: EntityKind, x: u32, y: u32, name: String) -> u32 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        if let Some(existing) = self.entities.iter_mut().find(|e| e.x == x && e.y == y) {
            existing.kind = kind;
            existing.name = name;
            return existing.id;
        }
        let id = self.next_entity_id.max(1);
        self.next_entity_id = id.saturating_add(1);
        self.entities.push(Entity { id, kind, x, y, name });
        id
    }

    pub fn remove_entity_at(&mut self, x: u32, y: u32) -> bool {
        let before = self.entities.len();
        self.entities.retain(|e| !(e.x == x && e.y == y));
        self.entities.len() != before
    }

    /// Compute 4-bit NESW neighbor bitmask (`N=1, E=2, S=4, W=8`) for wall tiles at `(x, y)`.
    pub fn wall_nesw_mask(&self, x: u32, y: u32) -> u8 {
        let mut mask = 0u8;
        if y > 0 && is_wall_tile(self.get_wall(x, y - 1)) {
            mask |= MASK_N;
        }
        if x + 1 < self.width && is_wall_tile(self.get_wall(x + 1, y)) {
            mask |= MASK_E;
        }
        if y + 1 < self.height && is_wall_tile(self.get_wall(x, y + 1)) {
            mask |= MASK_S;
        }
        if x > 0 && is_wall_tile(self.get_wall(x - 1, y)) {
            mask |= MASK_W;
        }
        mask
    }

    /// Compute 4-bit NESW neighbor bitmask (`N=1, E=2, S=4, W=8`) for water/bridge tiles at `(x, y)`.
    pub fn water_nesw_mask(&self, x: u32, y: u32) -> u8 {
        let mut mask = 0u8;
        if y > 0 && is_water_family(self.get_ground(x, y - 1)) {
            mask |= MASK_N;
        }
        if x + 1 < self.width && is_water_family(self.get_ground(x + 1, y)) {
            mask |= MASK_E;
        }
        if y + 1 < self.height && is_water_family(self.get_ground(x, y + 1)) {
            mask |= MASK_S;
        }
        if x > 0 && is_water_family(self.get_ground(x - 1, y)) {
            mask |= MASK_W;
        }
        mask
    }

    /// Resize map while preserving existing cells in the overlapping region.
    pub fn resize_preserve(&mut self, new_w: u32, new_h: u32) {
        let nw = new_w.clamp(MIN_MAP_W, MAX_MAP_W);
        let nh = new_h.clamp(MIN_MAP_H, MAX_MAP_H);
        let mut next = MapData::new(nw, nh, TILE_GRASS);
        let copy_w = self.width.min(nw);
        let copy_h = self.height.min(nh);
        for y in 0..copy_h {
            for x in 0..copy_w {
                next.set_ground(x, y, self.get_ground(x, y));
                next.set_wall(x, y, self.get_wall(x, y));
                next.set_collision(x, y, self.get_collision(x, y));
            }
        }
        next.next_entity_id = self.next_entity_id;
        for ent in &self.entities {
            if ent.x < nw && ent.y < nh {
                next.entities.push(ent.clone());
            }
        }
        *self = next;
    }

    /// Recompute collision layer automatically from solid Ground + Walls/Decor tiles.
    pub fn sync_auto_collision(&mut self) {
        for y in 0..self.height {
            for x in 0..self.width {
                let g = self.get_ground(x, y);
                let w = self.get_wall(x, y);
                let g_solid = tile_info(g).map(|t| t.default_solid).unwrap_or(false);
                let w_solid = tile_info(w).map(|t| t.default_solid).unwrap_or(false);
                // Doors and bridges override to walkable
                let solid = if w == TILE_DOOR || g == TILE_BRIDGE {
                    false
                } else {
                    g_solid || w_solid
                };
                self.set_collision(x, y, solid);
            }
        }
    }
}

/// Pure 4-bit NESW bitmask mapping for castle wall tiles:
/// - Outer/bastion corners (`0`, `N+E`, `E+S`, `S+W`, `N+W`) -> `TILE_WALL_CORNER` (9)
/// - Wall cells with a southern wall continuation (`mask & MASK_S != 0`) -> `TILE_WALL_TOP` (7)
/// - Exposed south-facing walls (`mask & MASK_S == 0`) -> `TILE_WALL_FRONT` (8)
pub fn wall_tile_for_nesw_mask(mask: u8) -> u8 {
    let m = mask & 0x0F;
    let is_corner = matches!(
        m,
        0 | 3 /* N|E */ | 6 /* E|S */ | 12 /* S|W */ | 9 /* N|W */
    );
    if is_corner {
        TILE_WALL_CORNER
    } else if (m & MASK_S) != 0 {
        TILE_WALL_TOP
    } else {
        TILE_WALL_FRONT
    }
}
