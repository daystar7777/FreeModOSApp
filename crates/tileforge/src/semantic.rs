//! TileForge — OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//! Publishes 71 bounded nodes (70 labeled interactive controls, `<= 96` max nodes)
//! with unique non-zero IDs, strictly in-bounds `Rect`s, and direct map editing commands
//! on `NID_CANVAS` (`paint`, `autotile`, `rect`, `fill`, `erase`, `entity`, `solid`).

use alloc::{format, string::String, vec::Vec};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::TileDoc;
use crate::layout::{self, STATUS_RECT, VIEWPORT_RECT};
use crate::model::{
    EntityKind, FocusField, LAYER_COLLISION, LAYER_COUNT, LAYER_ENTITIES, LAYER_GROUND,
    LAYER_NAMES, LAYER_WALLS, MAP_PRESETS, TILE_CATALOG, TILE_COUNT, Tool,
};

// Stable unique non-zero semantic node IDs
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_TMX: u32 = 13;
pub const NID_IMPORT_TMX: u32 = 14;
pub const NID_EXPORT_LDTK: u32 = 15;
pub const NID_EXPORT_MAP_PNG: u32 = 16;
pub const NID_EXPORT_TILESET_PNG: u32 = 17;
pub const NID_IMPORT_TILESET_PNG: u32 = 18;
pub const NID_UNDO: u32 = 19;
pub const NID_REDO: u32 = 20;
pub const NID_GRID: u32 = 21;
pub const NID_COLLISION_OVERLAY: u32 = 22;
pub const NID_ENTITIES_OVERLAY: u32 = 23;
pub const NID_ZOOM_1X: u32 = 24;
pub const NID_ZOOM_2X: u32 = 25;
pub const NID_SHOWCASE: u32 = 26;

pub const NID_TOOL_BASE: u32 = 30; // 30..=36 (7 tools)
pub const NID_AUTO_MODE: u32 = 38;
pub const NID_TILE_BASE: u32 = 40; // 40..=63 (24 tiles)

pub const NID_LAYER_VIS_BASE: u32 = 70; // 70..=73 (4 layer visibility checkboxes)
pub const NID_LAYER_SEL_BASE: u32 = 75; // 75..=78 (4 layer selectors)
pub const NID_ENTITY_KIND_BASE: u32 = 80; // 80..=85 (6 entity stamp kinds)
pub const NID_PRESET_BASE: u32 = 88; // 88..=90 (3 map presets: 16x12, 24x16, 32x24)
pub const NID_CLEAR_LAYER: u32 = 91;
pub const NID_AUTO_COLL: u32 = 92;
pub const NID_PATH_INPUT: u32 = 93;

pub const NID_CANVAS: u32 = 100;
pub const NID_STATUS: u32 = 101;

/// Build the deterministic bounded semantic tree (`71` nodes, `70` interactive, `<= 96`).
pub fn build_semantic_tree(doc: &TileDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (17 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Map", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.tileforge.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.tileforge.json)", true, false);
    tree.button(NID_EXPORT_TMX, layout::export_tmx_rect(), "Export Tiled XML (.tmx)", true, false);
    tree.button(NID_IMPORT_TMX, layout::import_tmx_rect(), "Import Tiled XML (.tmx)", true, false);
    tree.button(NID_EXPORT_LDTK, layout::export_ldtk_rect(), "Export LDtk JSON (.ldtk)", true, false);
    tree.button(NID_EXPORT_MAP_PNG, layout::export_png_rect(), "Export Flattened Map PNG", true, false);
    tree.button(NID_EXPORT_TILESET_PNG, layout::export_tiles_rect(), "Export Tileset PNG", true, false);
    tree.button(NID_IMPORT_TILESET_PNG, layout::import_tiles_rect(), "Import Tileset PNG", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.checkbox(NID_GRID, layout::grid_rect(), "Grid Overlay (#)", doc.grid_visible, true);
    tree.checkbox(
        NID_COLLISION_OVERLAY,
        layout::coll_rect(),
        "Collision Overlay (C)",
        doc.collision_overlay,
        true,
    );
    tree.checkbox(
        NID_ENTITIES_OVERLAY,
        layout::ents_rect(),
        "Entities Overlay",
        doc.layer_visible[LAYER_ENTITIES],
        true,
    );
    tree.button(NID_ZOOM_1X, layout::zoom_1x_rect(), "Zoom 1x (16px)", true, doc.zoom == 1);
    tree.button(NID_ZOOM_2X, layout::zoom_2x_rect(), "Zoom 2x (32px)", true, doc.zoom == 2);
    tree.button(NID_SHOWCASE, layout::showcase_rect(), "Reload Dungeon-Village Showcase", true, false);

    // 2. Left Panel: Tools (7) + Auto-Tile Mode (1) + 24 Tileset Slots (24) = 32 interactive
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(NID_TOOL_BASE + i as u32, layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }
    tree.button(
        NID_AUTO_MODE,
        layout::auto_mode_rect(),
        &format!("Auto-Tile Mode: {}", doc.auto_mode.label()),
        true,
        doc.tool == Tool::AutoTile,
    );
    for (i, info) in TILE_CATALOG.iter().enumerate() {
        let lbl = format!("Tile {:02}: {} ({})", info.id, info.name, info.category);
        tree.button(
            NID_TILE_BASE + i as u32,
            layout::tile_slot_rect(i),
            &lbl,
            true,
            doc.selected_tile == info.id,
        );
    }

    // 3. Right Panel: 4 Layers (8) + 6 Entity Kinds (6) + 3 Map Presets (3) + 2 Actions (2) + Path (1) = 20 interactive
    for li in 0..LAYER_COUNT {
        let vis_lbl = format!("Toggle Visibility: {}", LAYER_NAMES[li]);
        tree.checkbox(
            NID_LAYER_VIS_BASE + li as u32,
            layout::layer_vis_rect(li),
            &vis_lbl,
            doc.layer_visible[li],
            true,
        );
        let detail = match li {
            LAYER_GROUND => format!("{} tiles", doc.map.ground.iter().filter(|&&v| v != 0).count()),
            LAYER_WALLS => format!("{} tiles", doc.map.non_empty_wall_count()),
            LAYER_COLLISION => format!("{} solid", doc.map.solid_count()),
            LAYER_ENTITIES => format!("{} placed", doc.map.entities.len()),
            _ => String::new(),
        };
        tree.list_item(
            NID_LAYER_SEL_BASE + li as u32,
            layout::layer_select_rect(li),
            LAYER_NAMES[li],
            &detail,
            doc.active_layer == li,
        );
    }

    for (i, kind) in EntityKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Entity Stamp: {}", kind.type_name());
        tree.button(
            NID_ENTITY_KIND_BASE + i as u32,
            layout::entity_kind_rect(i),
            &lbl,
            true,
            doc.selected_entity == kind && doc.tool == Tool::EntityStamp,
        );
    }

    for (i, &(w, h)) in MAP_PRESETS.iter().enumerate() {
        let lbl = format!("Map Size {w}x{h}");
        tree.button(
            NID_PRESET_BASE + i as u32,
            layout::map_preset_rect(i),
            &lbl,
            true,
            doc.map.width == w && doc.map.height == h,
        );
    }

    tree.button(NID_CLEAR_LAYER, layout::clear_layer_rect(), "Clear Active Layer", true, false);
    tree.button(NID_AUTO_COLL, layout::auto_coll_rect(), "Auto-Generate Collision Layer", true, false);
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Center Tilemap Canvas (1 interactive) & Status Bar (1 label)
    let canvas_val = format!(
        "{}x{} {}x | L:{} | T:{} | Tile:#{:02} | Solid:{} | Ents:{} | Grid:{} | Coll:{}",
        doc.map.width,
        doc.map.height,
        doc.zoom,
        LAYER_NAMES[doc.active_layer],
        doc.tool.name(),
        doc.selected_tile,
        doc.map.solid_count(),
        doc.map.entities.len(),
        if doc.grid_visible { "ON" } else { "OFF" },
        if doc.collision_overlay { "ON" } else { "OFF" },
    );
    tree.document(
        NID_CANVAS,
        VIEWPORT_RECT,
        "Tilemap Editor Canvas",
        &canvas_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn exec_canvas_command(doc: &mut TileDoc, cmd: &str) -> SemanticOutcome {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    let Some(&op) = parts.first() else {
        return SemanticOutcome::Unsupported;
    };
    let parse_i = |idx: usize| parts.get(idx).and_then(|s| s.parse::<i32>().ok());
    match op {
        "paint" | "brush" => {
            if let (Some(x), Some(y)) = (parse_i(1), parse_i(2)) {
                if let Some(tid) = parse_i(3) {
                    if tid >= 1 && tid <= TILE_COUNT as i32 {
                        doc.select_tile(tid as u8);
                    }
                }
                doc.tool = Tool::Brush;
                if doc.begin_canvas_press(x, y, false) {
                    doc.finish_canvas_drag();
                    return SemanticOutcome::Ok;
                }
            }
            SemanticOutcome::Unsupported
        }
        "autotile" => {
            if let (Some(x), Some(y)) = (parse_i(1), parse_i(2)) {
                doc.tool = Tool::AutoTile;
                if doc.begin_canvas_press(x, y, false) {
                    doc.finish_canvas_drag();
                    return SemanticOutcome::Ok;
                }
            }
            SemanticOutcome::Unsupported
        }
        "rect" => {
            if let (Some(x0), Some(y0), Some(x1), Some(y1)) =
                (parse_i(1), parse_i(2), parse_i(3), parse_i(4))
            {
                doc.push_undo();
                doc.apply_rect_fill(x0, y0, x1, y1, false);
                return SemanticOutcome::Ok;
            }
            SemanticOutcome::Unsupported
        }
        "fill" => {
            if let (Some(x), Some(y)) = (parse_i(1), parse_i(2)) {
                if doc.map.in_bounds(x, y) {
                    doc.push_undo();
                    doc.apply_flood_fill(x as u32, y as u32, false);
                    return SemanticOutcome::Ok;
                }
            }
            SemanticOutcome::Unsupported
        }
        "erase" => {
            if let (Some(x), Some(y)) = (parse_i(1), parse_i(2)) {
                doc.tool = Tool::Eraser;
                if doc.begin_canvas_press(x, y, false) {
                    doc.finish_canvas_drag();
                    return SemanticOutcome::Ok;
                }
            }
            SemanticOutcome::Unsupported
        }
        "entity" => {
            if let (Some(x), Some(y)) = (parse_i(1), parse_i(2)) {
                if doc.map.in_bounds(x, y) {
                    let kind = parts
                        .get(3)
                        .map(|s| EntityKind::parse_kind(s))
                        .unwrap_or(doc.selected_entity);
                    let name = parts
                        .get(4)
                        .map(|s| String::from(*s))
                        .unwrap_or_else(|| String::from(kind.default_label()));
                    doc.push_undo();
                    doc.map.place_entity(kind, x as u32, y as u32, name);
                    doc.status = format!("Stamped {} at ({x},{y})", kind.type_name());
                    return SemanticOutcome::Ok;
                }
            }
            SemanticOutcome::Unsupported
        }
        "solid" => {
            if let (Some(x), Some(y)) = (parse_i(1), parse_i(2)) {
                if doc.map.in_bounds(x, y) {
                    let solid = parse_i(3).unwrap_or(1) != 0;
                    doc.push_undo();
                    doc.map.set_collision(x as u32, y as u32, solid);
                    doc.status = format!("Collision ({x},{y}) = {solid}");
                    return SemanticOutcome::Ok;
                }
            }
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::Unsupported,
    }
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `TileDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut TileDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_NEW if is_click => {
            doc.new_blank_map();
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_TMX if is_click => {
            if let Err(e) = doc.export_tmx_to_fs(fs) {
                doc.status = format!("TMX export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_IMPORT_TMX if is_click => {
            if let Err(e) = doc.import_tmx_from_fs(fs) {
                doc.status = format!("TMX import failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_LDTK if is_click => {
            if let Err(e) = doc.export_ldtk_to_fs(fs) {
                doc.status = format!("LDtk export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_MAP_PNG if is_click => {
            if let Err(e) = doc.export_map_png_to_fs(fs) {
                doc.status = format!("Map PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_TILESET_PNG if is_click => {
            if let Err(e) = doc.export_tileset_png_to_fs(fs) {
                doc.status = format!("Tileset PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_IMPORT_TILESET_PNG if is_click => {
            if let Err(e) = doc.import_tileset_png_from_fs(fs) {
                doc.status = format!("Tileset import failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_GRID if is_toggle => {
            doc.toggle_grid();
            SemanticOutcome::Ok
        }
        NID_COLLISION_OVERLAY if is_toggle => {
            doc.toggle_collision_overlay();
            SemanticOutcome::Ok
        }
        NID_ENTITIES_OVERLAY if is_toggle => {
            doc.toggle_entities_overlay();
            SemanticOutcome::Ok
        }
        NID_ZOOM_1X if is_click => {
            doc.set_zoom(1);
            SemanticOutcome::Ok
        }
        NID_ZOOM_2X if is_click => {
            doc.set_zoom(2);
            SemanticOutcome::Ok
        }
        NID_SHOWCASE if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) && is_click => {
            doc.set_tool(Tool::from_index((id - NID_TOOL_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_AUTO_MODE if is_click || is_toggle => {
            doc.toggle_auto_mode();
            SemanticOutcome::Ok
        }
        id if (NID_TILE_BASE..NID_TILE_BASE + TILE_COUNT as u32).contains(&id) && is_click => {
            doc.select_tile((id - NID_TILE_BASE + 1) as u8);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + LAYER_COUNT as u32).contains(&id)
            && is_toggle =>
        {
            doc.toggle_layer_visibility((id - NID_LAYER_VIS_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_SEL_BASE..NID_LAYER_SEL_BASE + LAYER_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.select_layer((id - NID_LAYER_SEL_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_ENTITY_KIND_BASE..NID_ENTITY_KIND_BASE + EntityKind::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            doc.select_entity_kind(EntityKind::from_index((id - NID_ENTITY_KIND_BASE) as usize));
            SemanticOutcome::Ok
        }
        id if (NID_PRESET_BASE..NID_PRESET_BASE + MAP_PRESETS.len() as u32).contains(&id)
            && is_click =>
        {
            let (w, h) = MAP_PRESETS[(id - NID_PRESET_BASE) as usize];
            doc.resize_map(w, h);
            SemanticOutcome::Ok
        }
        NID_CLEAR_LAYER if is_click => {
            doc.clear_active_layer();
            SemanticOutcome::Ok
        }
        NID_AUTO_COLL if is_click => {
            doc.sync_auto_collision();
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.focus = FocusField::FilePath;
                doc.status = format!("Path: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::SetValue(cmd) => exec_canvas_command(doc, cmd),
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
