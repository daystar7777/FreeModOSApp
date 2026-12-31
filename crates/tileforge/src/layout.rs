//! TileForge — Deterministic pure-integer `880 x 580` at `(68, 46)` game-dev studio layout
//! shared identically by `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::model::{EntityKind, LAYER_COUNT, MAP_PRESETS, TILE_COUNT, TILE_SIZE, Tool};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const LEFT_PANEL_RECT: Rect = Rect::from_xywh(0, 68, 176, 486);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(176, 68, 520, 486);
pub const RIGHT_PANEL_RECT: Rect = Rect::from_xywh(696, 68, WIN_W - 696, 486);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

/// Reserved non-overlapping titlebar rect for root `NID_APP_CTL` (`Role::Command`).
pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H)
}

/// Container rect enclosing all 24 tileset slot buttons in the left panel.
pub fn tileset_panel_rect() -> Rect {
    Rect::from_xywh(6, 266, 164, 236)
}

/// Container rect enclosing all 4 layer visibility & selector rows in the right panel.
pub fn layers_panel_rect() -> Rect {
    Rect::from_xywh(702, 88, 172, 114)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar (17)
    NewMap,
    SaveProj,
    LoadProj,
    ExportTmx,
    ImportTmx,
    ExportLdtk,
    ExportMapPng,
    ExportTilesetPng,
    ImportTilesetPng,
    Undo,
    Redo,
    ToggleGrid,
    ToggleCollision,
    ToggleEntities,
    Zoom1x,
    Zoom2x,
    ReloadShowcase,

    // Left Panel: Tools + Auto-Tile Mode + 24 Tiles
    Tool(usize),
    AutoModeToggle,
    Tile(u8), // 1..=24

    // Right Panel: 4 Layers + 6 Entity Kinds + 3 Map Presets + Actions + Path
    LayerVis(usize),
    LayerSelect(usize),
    EntityKindBtn(usize),
    MapPreset(usize),
    ClearLayer,
    AutoCollision,
    PathInput,

    // Center Map Canvas
    Canvas,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn new_btn_rect() -> Rect { Rect::from_xywh(6, 37, 38, 26) }
pub fn save_btn_rect() -> Rect { Rect::from_xywh(47, 37, 44, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(94, 37, 44, 26) }

pub fn export_tmx_rect() -> Rect { Rect::from_xywh(149, 37, 46, 26) }
pub fn import_tmx_rect() -> Rect { Rect::from_xywh(198, 37, 52, 26) }
pub fn export_ldtk_rect() -> Rect { Rect::from_xywh(253, 37, 48, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(304, 37, 46, 26) }
pub fn export_tiles_rect() -> Rect { Rect::from_xywh(353, 37, 48, 26) }
pub fn import_tiles_rect() -> Rect { Rect::from_xywh(404, 37, 52, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(467, 37, 44, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(514, 37, 44, 26) }

pub fn grid_rect() -> Rect { Rect::from_xywh(569, 37, 44, 26) }
pub fn coll_rect() -> Rect { Rect::from_xywh(616, 37, 44, 26) }
pub fn ents_rect() -> Rect { Rect::from_xywh(663, 37, 44, 26) }

pub fn zoom_1x_rect() -> Rect { Rect::from_xywh(718, 37, 32, 26) }
pub fn zoom_2x_rect() -> Rect { Rect::from_xywh(753, 37, 32, 26) }

pub fn showcase_rect() -> Rect { Rect::from_xywh(796, 37, 78, 26) }

// ============================================================================
// Left Panel: Tools & 24-Tile Palette (`x = 0..176`, `y = 68..554`)
// ============================================================================

pub fn tool_rect(idx: usize) -> Rect {
    if idx == 6 {
        // 7th tool (`Entity Stamp (T)`) spans both columns cleanly
        Rect::from_xywh(8, 171, 160, 24)
    } else {
        let col = (idx % 2) as i32;
        let row = (idx / 2) as i32;
        Rect::from_xywh(8 + col * 82, 90 + row * 27, 78, 24)
    }
}

pub fn selected_tile_card_rect() -> Rect {
    Rect::from_xywh(8, 218, 160, 42)
}

/// 24 tiles laid out in 4 cols × 6 rows, each `36x36` (renders 16×16 tile crisp at `2x = 32x32`).
pub fn tile_slot_rect(tile_idx_0: usize) -> Rect {
    let col = (tile_idx_0 % 4) as i32;
    let row = (tile_idx_0 / 4) as i32;
    Rect::from_xywh(8 + col * 41, 268 + row * 39, 36, 36)
}

pub fn auto_mode_rect() -> Rect {
    Rect::from_xywh(8, 506, 160, 24)
}

// ============================================================================
// Right Inspector: 4 Layers, 6 Entities, 3 Map Presets, Path (`x = 696..880`)
// ============================================================================

pub fn layer_vis_rect(layer: usize) -> Rect {
    Rect::from_xywh(704, 90 + (layer as i32) * 28, 26, 24)
}

pub fn layer_select_rect(layer: usize) -> Rect {
    Rect::from_xywh(734, 90 + (layer as i32) * 28, 138, 24)
}

pub fn entity_kind_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(704 + col * 86, 224 + row * 26, 82, 22)
}

pub fn map_preset_rect(idx: usize) -> Rect {
    Rect::from_xywh(704 + (idx as i32) * 57, 344, 54, 24)
}

pub fn clear_layer_rect() -> Rect {
    Rect::from_xywh(704, 374, 82, 24)
}

pub fn auto_coll_rect() -> Rect {
    Rect::from_xywh(790, 374, 82, 24)
}

pub fn path_input_rect() -> Rect {
    Rect::from_xywh(704, 420, 168, 26)
}

pub fn info_card_rect() -> Rect {
    Rect::from_xywh(704, 452, 168, 94)
}

// ============================================================================
// Center Map Viewport Geometry & Coordinate Mapping (Pure Integer)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapGeom {
    pub draw_rect: Rect,
    pub tile_px: i32,
    pub pan_x: i32,
    pub pan_y: i32,
}

/// Compute map origin rectangle inside `VIEWPORT_RECT` with integer pan clamping.
pub fn map_geometry(map_w: u32, map_h: u32, zoom: i32, pan_x: i32, pan_y: i32) -> MapGeom {
    let z = zoom.clamp(1, 2);
    let tile_px = (TILE_SIZE as i32) * z;
    let total_w = (map_w as i32) * tile_px;
    let total_h = (map_h as i32) * tile_px;

    let inner_w = VIEWPORT_RECT.width() - 24;
    let inner_h = VIEWPORT_RECT.height() - 24;

    let clamped_px = if total_w <= inner_w {
        0
    } else {
        let max_pan = (total_w - inner_w) / 2 + 16;
        pan_x.clamp(-max_pan, max_pan)
    };
    let clamped_py = if total_h <= inner_h {
        0
    } else {
        let max_pan = (total_h - inner_h) / 2 + 16;
        pan_y.clamp(-max_pan, max_pan)
    };

    let left = VIEWPORT_RECT.left + (VIEWPORT_RECT.width() - total_w) / 2 - clamped_px;
    let top = VIEWPORT_RECT.top + (VIEWPORT_RECT.height() - total_h) / 2 - clamped_py;

    MapGeom {
        draw_rect: Rect::from_xywh(left, top, total_w, total_h),
        tile_px,
        pan_x: clamped_px,
        pan_y: clamped_py,
    }
}

/// Map window pixel `(sx, sy)` inside `VIEWPORT_RECT` to tile coordinate `(tx, ty)`.
pub fn screen_to_tile(
    sx: i32,
    sy: i32,
    map_w: u32,
    map_h: u32,
    zoom: i32,
    pan_x: i32,
    pan_y: i32,
) -> Option<(i32, i32)> {
    if !VIEWPORT_RECT.contains_point(sx, sy) {
        return None;
    }
    let g = map_geometry(map_w, map_h, zoom, pan_x, pan_y);
    if !g.draw_rect.contains_point(sx, sy) {
        return None;
    }
    let tx = (sx - g.draw_rect.left) / g.tile_px;
    let ty = (sy - g.draw_rect.top) / g.tile_px;
    if tx >= 0 && ty >= 0 && (tx as u32) < map_w && (ty as u32) < map_h {
        Some((tx, ty))
    } else {
        None
    }
}

/// Deterministic hit-tester across all interactive UI regions.
pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    let toolbar: &[(Rect, UiTarget)] = &[
        (new_btn_rect(), UiTarget::NewMap),
        (save_btn_rect(), UiTarget::SaveProj),
        (load_btn_rect(), UiTarget::LoadProj),
        (export_tmx_rect(), UiTarget::ExportTmx),
        (import_tmx_rect(), UiTarget::ImportTmx),
        (export_ldtk_rect(), UiTarget::ExportLdtk),
        (export_png_rect(), UiTarget::ExportMapPng),
        (export_tiles_rect(), UiTarget::ExportTilesetPng),
        (import_tiles_rect(), UiTarget::ImportTilesetPng),
        (undo_rect(), UiTarget::Undo),
        (redo_rect(), UiTarget::Redo),
        (grid_rect(), UiTarget::ToggleGrid),
        (coll_rect(), UiTarget::ToggleCollision),
        (ents_rect(), UiTarget::ToggleEntities),
        (zoom_1x_rect(), UiTarget::Zoom1x),
        (zoom_2x_rect(), UiTarget::Zoom2x),
        (showcase_rect(), UiTarget::ReloadShowcase),
    ];
    for &(r, t) in toolbar {
        if r.contains_point(x, y) {
            return Some(t);
        }
    }

    for i in 0..Tool::ALL.len() {
        if tool_rect(i).contains_point(x, y) {
            return Some(UiTarget::Tool(i));
        }
    }
    if auto_mode_rect().contains_point(x, y) {
        return Some(UiTarget::AutoModeToggle);
    }
    for i in 0..TILE_COUNT {
        if tile_slot_rect(i).contains_point(x, y) {
            return Some(UiTarget::Tile((i + 1) as u8));
        }
    }

    for li in 0..LAYER_COUNT {
        if layer_vis_rect(li).contains_point(x, y) {
            return Some(UiTarget::LayerVis(li));
        }
        if layer_select_rect(li).contains_point(x, y) {
            return Some(UiTarget::LayerSelect(li));
        }
    }
    for ei in 0..EntityKind::ALL.len() {
        if entity_kind_rect(ei).contains_point(x, y) {
            return Some(UiTarget::EntityKindBtn(ei));
        }
    }
    for pi in 0..MAP_PRESETS.len() {
        if map_preset_rect(pi).contains_point(x, y) {
            return Some(UiTarget::MapPreset(pi));
        }
    }
    if clear_layer_rect().contains_point(x, y) {
        return Some(UiTarget::ClearLayer);
    }
    if auto_coll_rect().contains_point(x, y) {
        return Some(UiTarget::AutoCollision);
    }
    if path_input_rect().contains_point(x, y) {
        return Some(UiTarget::PathInput);
    }
    if VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::Canvas);
    }
    None
}
