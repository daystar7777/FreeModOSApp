//! TileForge — OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command catalog,
//! declarative JSON schema generator, and `OP_SEMANTIC_ACT` router.
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String, vec::Vec};
#[cfg(test)]
use app_semantic::{dispatch_action_logged, SemanticLogger};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE,
    CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{TileDoc, MAX_ZOOM, MIN_ZOOM};
use crate::layout::{self, STATUS_RECT, VIEWPORT_RECT};
use crate::model::{
    tile_info, AutoTileMode, EntityKind, FocusField, Tool, LAYER_COLLISION, LAYER_COUNT,
    LAYER_ENTITIES, LAYER_GROUND, LAYER_NAMES, LAYER_WALLS, MAP_PRESETS, MAX_MAP_H, MAX_MAP_W,
    MIN_MAP_H, MIN_MAP_W, TILE_CATALOG, TILE_COUNT,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved)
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
pub const NID_TILE_SLIDER: u32 = 37;
pub const NID_AUTO_MODE: u32 = 38;
pub const NID_TILESET_LIST: u32 = 39;
pub const NID_TILE_BASE: u32 = 40; // 40..=63 (24 tiles, children of NID_TILESET_LIST)

pub const NID_LAYERS_LIST: u32 = 69;
pub const NID_LAYER_VIS_BASE: u32 = 70; // 70..=73 (4 layer visibility checkboxes)
pub const NID_LAYER_SEL_BASE: u32 = 75; // 75..=78 (4 layer selectors)
pub const NID_ENTITY_KIND_BASE: u32 = 80; // 80..=85 (6 entity stamp kinds)
pub const NID_PRESET_BASE: u32 = 88; // 88..=90 (3 map presets: 16x12, 24x16, 32x24)
pub const NID_CLEAR_LAYER: u32 = 91;
pub const NID_AUTO_COLL: u32 = 92;
pub const NID_PATH_INPUT: u32 = 93;
pub const NID_MAP_INFO: u32 = 94;

pub const NID_CANVAS: u32 = 100;
pub const NID_STATUS: u32 = 101;

/// Complete declarative Semantic Control v3 command catalog for TileForge (`NID_APP_CTL`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { verb: "tool", args: "<brush|autotile|rect|fill|erase|eyedropper|entity>", summary: "Select active editing tool" },
    CommandSpec { verb: "tile", args: "<1..24|name|+N|-N>", summary: "Select tileset tile by ID or name" },
    CommandSpec { verb: "layer", args: "<ground|walls|collision|entities|0..3>", summary: "Select active map layer" },
    CommandSpec { verb: "layer.vis", args: "<0..3|name> [on|off|toggle]", summary: "Toggle or set layer visibility" },
    CommandSpec { verb: "layer.clear", args: "[0..3|name]", summary: "Clear active or named layer" },
    CommandSpec { verb: "autotile.mode", args: "<wall|water|toggle>", summary: "Switch NESW auto-tile mode" },
    CommandSpec { verb: "paint", args: "<x> <y> [tile_id]", summary: "Paint single tile at cell" },
    CommandSpec { verb: "autotile", args: "<x> <y> [erase]", summary: "Apply 4-bit NESW auto-tile" },
    CommandSpec { verb: "rect", args: "<x0> <y0> <x1> <y1>", summary: "Fill rectangle on active layer" },
    CommandSpec { verb: "fill", args: "<x> <y>", summary: "Flood-fill bounded region" },
    CommandSpec { verb: "erase", args: "<x> <y>", summary: "Erase cell on active layer" },
    CommandSpec { verb: "solid", args: "<x> <y> [0|1]", summary: "Set collision flag at cell" },
    CommandSpec { verb: "entity", args: "<x> <y> [kind] [name]", summary: "Stamp entity on map" },
    CommandSpec { verb: "entity.remove", args: "<x> <y>", summary: "Remove entity at cell" },
    CommandSpec { verb: "entity.kind", args: "<player|enemy|chest|portal|npc|trigger>", summary: "Select entity stamp kind" },
    CommandSpec { verb: "collision.auto", args: "", summary: "Auto-generate collision layer" },
    CommandSpec { verb: "overlay", args: "<grid|collision|entities> [on|off|toggle]", summary: "Toggle viewport overlay" },
    CommandSpec { verb: "zoom", args: "<1|2|in|out|+1|-1>", summary: "Set or adjust viewport zoom" },
    CommandSpec { verb: "pan", args: "<up|down|left|right|reset|dx=N dy=N>", summary: "Pan or reset map viewport" },
    CommandSpec { verb: "map.new", args: "[w h]", summary: "Create blank grass map" },
    CommandSpec { verb: "map.resize", args: "<w> <h>", summary: "Resize map preserving tiles" },
    CommandSpec { verb: "map.showcase", args: "", summary: "Reload dungeon-village showcase" },
    CommandSpec { verb: "undo", args: "", summary: "Undo last map edit" },
    CommandSpec { verb: "redo", args: "", summary: "Redo undone map edit" },
    CommandSpec { verb: "path", args: "<file_path>", summary: "Set project file path" },
    CommandSpec { verb: "save", args: "[path]", summary: "Save .tileforge.json project" },
    CommandSpec { verb: "load", args: "[path]", summary: "Load .tileforge.json project" },
    CommandSpec { verb: "export", args: "<tmx|ldtk|png|tileset>", summary: "Export TMX/LDtk/PNG/tileset" },
    CommandSpec { verb: "import", args: "<tmx|tileset>", summary: "Import TMX or tileset PNG" },
    CommandSpec { verb: "help", args: "", summary: "List commands in status bar" },
    CommandSpec { verb: "schema", args: "", summary: "Report Semantic v3 schema stats" },
    CommandSpec { verb: "status", args: "", summary: "Refresh map and log summary" },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for TileForge.
pub fn schema_json(doc: &TileDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("tileforge", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

fn push_select_button(
    tree: &mut SemanticTree,
    id: u32,
    parent_id: u32,
    rect: gui_core::Rect,
    label: &str,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
    if selected {
        st |= ST_SELECTED;
    }
    tree.push_child(id, parent_id, Role::Button, st, rect, label, "");
}

/// Build the deterministic bounded Semantic Control v3 tree (`76` nodes, `<= 120`).
pub fn build_semantic_tree(doc: &TileDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, non-overlapping titlebar rect)
    let ctl_summary = format!(
        "{}x{} {}x | L:{} | T:{} | #{} | {} ents | {}",
        doc.map.width,
        doc.map.height,
        doc.zoom,
        LAYER_NAMES[doc.active_layer],
        doc.tool.name(),
        doc.selected_tile,
        doc.map.entities.len(),
        doc.status
    );
    tree.app_control(layout::app_control_rect(), "TileForge Control", &ctl_summary);

    // 1. Top Toolbar (17 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Map", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project", true, false);
    tree.button(NID_EXPORT_TMX, layout::export_tmx_rect(), "Export TMX", true, false);
    tree.button(NID_IMPORT_TMX, layout::import_tmx_rect(), "Import TMX", true, false);
    tree.button(NID_EXPORT_LDTK, layout::export_ldtk_rect(), "Export LDtk", true, false);
    tree.button(NID_EXPORT_MAP_PNG, layout::export_png_rect(), "Export Map PNG", true, false);
    tree.button(NID_EXPORT_TILESET_PNG, layout::export_tiles_rect(), "Export Tileset", true, false);
    tree.button(NID_IMPORT_TILESET_PNG, layout::import_tiles_rect(), "Import Tileset", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo", doc.can_redo(), false);
    tree.checkbox(NID_GRID, layout::grid_rect(), "Grid Overlay", doc.grid_visible, true);
    tree.checkbox(
        NID_COLLISION_OVERLAY,
        layout::coll_rect(),
        "Collision Overlay",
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
    push_select_button(&mut tree, NID_ZOOM_1X, 0, layout::zoom_1x_rect(), "Zoom 1x", doc.zoom == 1);
    push_select_button(&mut tree, NID_ZOOM_2X, 0, layout::zoom_2x_rect(), "Zoom 2x", doc.zoom == 2);
    tree.button(NID_SHOWCASE, layout::showcase_rect(), "Reload Showcase", true, false);

    // 2. Left Panel: Tools (7) + Tile Index Slider (1) + Tileset List (1) + 24 Tiles + Auto-Tile Mode (1)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {}", tool.name());
        push_select_button(
            &mut tree,
            NID_TOOL_BASE + i as u32,
            0,
            layout::tool_rect(i),
            &lbl,
            doc.tool == tool,
        );
    }

    let sel_info = tile_info(doc.selected_tile);
    let tile_slider_val = match sel_info {
        Some(info) => format!("#{:02} {} ({}/{})", info.id, info.name, info.id, TILE_COUNT),
        None => format!("#{:02}/{TILE_COUNT}", doc.selected_tile),
    };
    tree.slider(
        NID_TILE_SLIDER,
        layout::selected_tile_card_rect(),
        "Active Tile",
        &tile_slider_val,
        true,
        false,
    );

    tree.list(
        NID_TILESET_LIST,
        layout::tileset_panel_rect(),
        "Tileset Palette",
        &format!("{TILE_COUNT} tiles (active #{:02})", doc.selected_tile),
    );
    for (i, info) in TILE_CATALOG.iter().enumerate() {
        let lbl = format!("#{:02} {}", info.id, info.name);
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE;
        if doc.selected_tile == info.id {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_TILE_BASE + i as u32,
            NID_TILESET_LIST,
            Role::Button,
            st,
            layout::tile_slot_rect(i),
            &lbl,
            "",
        );
    }

    let mut auto_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if doc.tool == Tool::AutoTile {
        auto_st |= ST_SELECTED;
    }
    tree.push(
        NID_AUTO_MODE,
        Role::Button,
        auto_st,
        layout::auto_mode_rect(),
        doc.auto_mode.label(),
        "",
    );

    // 3. Right Panel: Layers List (1) + 4 Layers (8) + 6 Entity Kinds + 3 Map Presets + Actions + Path + Telemetry
    tree.list(
        NID_LAYERS_LIST,
        layout::layers_panel_rect(),
        "Map Layers",
        &format!("Active: {}", LAYER_NAMES[doc.active_layer]),
    );
    for li in 0..LAYER_COUNT {
        let vis_lbl = format!("Vis: {}", LAYER_NAMES[li]);
        let mut vst = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE;
        if doc.layer_visible[li] {
            vst |= ST_CHECKED;
        }
        tree.push_child(
            NID_LAYER_VIS_BASE + li as u32,
            NID_LAYERS_LIST,
            Role::Checkbox,
            vst,
            layout::layer_vis_rect(li),
            &vis_lbl,
            "",
        );
        let detail = match li {
            LAYER_GROUND => format!("{} tiles", doc.map.ground.iter().filter(|&&v| v != 0).count()),
            LAYER_WALLS => format!("{} tiles", doc.map.non_empty_wall_count()),
            LAYER_COLLISION => format!("{} solid", doc.map.solid_count()),
            LAYER_ENTITIES => format!("{} placed", doc.map.entities.len()),
            _ => String::new(),
        };
        tree.list_item_in(
            NID_LAYER_SEL_BASE + li as u32,
            NID_LAYERS_LIST,
            layout::layer_select_rect(li),
            LAYER_NAMES[li],
            &detail,
            doc.active_layer == li,
        );
    }

    for (i, kind) in EntityKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Entity: {}", kind.type_name());
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE;
        if doc.selected_entity == kind && doc.tool == Tool::EntityStamp {
            st |= ST_SELECTED;
        }
        tree.push(
            NID_ENTITY_KIND_BASE + i as u32,
            Role::Button,
            st,
            layout::entity_kind_rect(i),
            &lbl,
            "",
        );
    }

    for (i, &(w, h)) in MAP_PRESETS.iter().enumerate() {
        let lbl = format!("Size {w}x{h}");
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE;
        if doc.map.width == w && doc.map.height == h {
            st |= ST_SELECTED;
        }
        tree.push(
            NID_PRESET_BASE + i as u32,
            Role::Button,
            st,
            layout::map_preset_rect(i),
            &lbl,
            "",
        );
    }

    tree.button(NID_CLEAR_LAYER, layout::clear_layer_rect(), "Clear Layer", true, false);
    tree.button(NID_AUTO_COLL, layout::auto_coll_rect(), "Auto Collision", true, false);
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    let info_val = format!(
        "{}x{} | {} solid | {} ents | {}",
        doc.map.width,
        doc.map.height,
        doc.map.solid_count(),
        doc.map.entities.len(),
        doc.last_export
    );
    tree.panel(NID_MAP_INFO, layout::info_card_rect(), "Map Telemetry", &info_val);

    // 4. Center Tilemap Canvas (`Role::Canvas`, `CAP_COMMAND | CAP_SCROLL | CAP_ADJUST | CAP_SET_VALUE`)
    let canvas_val = format!(
        "{}x{} {}x | L:{} | T:{} | Tile:#{:02} | Solid:{} | Ents:{} | Pan:({},{})",
        doc.map.width,
        doc.map.height,
        doc.zoom,
        LAYER_NAMES[doc.active_layer],
        doc.tool.name(),
        doc.selected_tile,
        doc.map.solid_count(),
        doc.map.entities.len(),
        doc.pan_x,
        doc.pan_y,
    );
    let mut canvas_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_SET_VALUE;
    if doc.focus == FocusField::None {
        canvas_st |= ST_FOCUSED;
    }
    tree.push(
        NID_CANVAS,
        Role::Canvas,
        canvas_st,
        VIEWPORT_RECT,
        "Tilemap Editor Canvas",
        &canvas_val,
    );

    // 5. Status Bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn parse_tool_name(s: &str) -> Option<Tool> {
    let t = s.trim();
    if verb_eq(t, "brush") || verb_eq(t, "b") || t == "0" {
        Some(Tool::Brush)
    } else if verb_eq(t, "autotile") || verb_eq(t, "auto") || verb_eq(t, "a") || t == "1" {
        Some(Tool::AutoTile)
    } else if verb_eq(t, "rect") || verb_eq(t, "rectfill") || verb_eq(t, "r") || t == "2" {
        Some(Tool::RectFill)
    } else if verb_eq(t, "fill") || verb_eq(t, "flood") || verb_eq(t, "floodfill") || verb_eq(t, "g") || t == "3" {
        Some(Tool::FloodFill)
    } else if verb_eq(t, "erase") || verb_eq(t, "eraser") || verb_eq(t, "e") || t == "4" {
        Some(Tool::Eraser)
    } else if verb_eq(t, "eyedropper") || verb_eq(t, "pick") || verb_eq(t, "i") || t == "5" {
        Some(Tool::Eyedropper)
    } else if verb_eq(t, "entity") || verb_eq(t, "entitystamp") || verb_eq(t, "stamp") || verb_eq(t, "t") || t == "6" {
        Some(Tool::EntityStamp)
    } else {
        None
    }
}

fn parse_layer_idx(s: &str) -> Option<usize> {
    let t = s.trim();
    if let Ok(n) = t.parse::<usize>() {
        return (n < LAYER_COUNT).then_some(n);
    }
    if verb_eq(t, "ground") {
        Some(LAYER_GROUND)
    } else if verb_eq(t, "walls") || verb_eq(t, "wall") || verb_eq(t, "decor") || verb_eq(t, "walls/decor") {
        Some(LAYER_WALLS)
    } else if verb_eq(t, "collision") || verb_eq(t, "coll") || verb_eq(t, "solid") {
        Some(LAYER_COLLISION)
    } else if verb_eq(t, "entities") || verb_eq(t, "entity") || verb_eq(t, "ents") {
        Some(LAYER_ENTITIES)
    } else {
        None
    }
}

fn parse_tile_arg(current: u8, s: &str) -> Option<u8> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let clean = t.strip_prefix('#').unwrap_or(t).trim();
    if let Some(v) = parse_adjust_delta(clean, current as i32, 1, 1, TILE_COUNT as i32) {
        return Some(v as u8);
    }
    let low = t.to_ascii_lowercase();
    if low == "cobble" || low == "road" {
        return Some(4);
    }
    for info in &TILE_CATALOG {
        if info.name.to_ascii_lowercase() == low || info.name.to_ascii_lowercase().contains(&low) {
            return Some(info.id);
        }
    }
    None
}

fn parse_toggle_arg(cur: bool, arg: &str) -> Option<bool> {
    let t = arg.trim();
    if t.is_empty() || verb_eq(t, "toggle") {
        Some(!cur)
    } else if verb_eq(t, "on") || verb_eq(t, "true") || t == "1" || verb_eq(t, "show") {
        Some(true)
    } else if verb_eq(t, "off") || verb_eq(t, "false") || t == "0" || verb_eq(t, "hide") {
        Some(false)
    } else {
        None
    }
}

fn handle_canvas_scroll(doc: &mut TileDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "reset") || verb_eq(s, "center") || verb_eq(s, "home") {
        doc.reset_pan();
        doc.status = String::from("Viewport pan reset to (0,0)");
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "up") {
        doc.pan_by(0, -2);
        doc.status = format!("Pan ({},{})", doc.pan_x, doc.pan_y);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        doc.pan_by(0, 2);
        doc.status = format!("Pan ({},{})", doc.pan_x, doc.pan_y);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") {
        doc.pan_by(-2, 0);
        doc.status = format!("Pan ({},{})", doc.pan_x, doc.pan_y);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        doc.pan_by(2, 0);
        doc.status = format!("Pan ({},{})", doc.pan_x, doc.pan_y);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.pan_by(0, -6);
        doc.status = format!("Pan ({},{})", doc.pan_x, doc.pan_y);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.pan_by(0, 6);
        doc.status = format!("Pan ({},{})", doc.pan_x, doc.pan_y);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "in") || verb_eq(s, "zoom_in") {
        doc.set_zoom(MAX_ZOOM);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") || verb_eq(s, "zoom_out") {
        doc.set_zoom(MIN_ZOOM);
        return SemanticOutcome::Ok;
    }
    let dx_arg = parse_kv_arg(s, "dx");
    let dy_arg = parse_kv_arg(s, "dy");
    if dx_arg.is_some() || dy_arg.is_some() {
        let dx = match dx_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match dy_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        doc.pan_by(dx, dy);
        doc.status = format!("Pan ({},{})", doc.pan_x, doc.pan_y);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_zoom_arg(doc: &mut TileDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "in") || verb_eq(s, "2x") {
        doc.set_zoom(MAX_ZOOM);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") || verb_eq(s, "1x") || verb_eq(s, "reset") {
        doc.set_zoom(MIN_ZOOM);
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('x').or_else(|| s.strip_suffix('X')).unwrap_or(s);
    if let Some(next) = parse_adjust_delta(clean, doc.zoom, 1, MIN_ZOOM, MAX_ZOOM) {
        doc.set_zoom(next);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute any TileForge Semantic Control v3 command string (works on `NID_APP_CTL` and `NID_CANVAS`).
pub fn execute_command(
    doc: &mut TileDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let parts: Vec<&str> = args.split_whitespace().collect();
    let parse_i = |idx: usize| parts.get(idx).and_then(|s| s.parse::<i32>().ok());

    if verb_eq(verb, "tool") {
        let Some(t) = parse_tool_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_tool(t);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tile") {
        let Some(tid) = parse_tile_arg(doc.selected_tile, args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_tile(tid);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer") {
        let Some(li) = parse_layer_idx(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_layer(li);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.vis") {
        let (l_tok, state_tok) = parse_command_line(args);
        let Some(li) = parse_layer_idx(l_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(next) = parse_toggle_arg(doc.layer_visible[li], state_tok) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.layer_visible[li] != next {
            doc.toggle_layer_visibility(li);
        } else {
            doc.status = format!(
                "Layer {}: {}",
                LAYER_NAMES[li],
                if next { "Visible" } else { "Hidden" }
            );
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.clear") {
        if !args.is_empty() {
            let Some(li) = parse_layer_idx(args) else {
                return SemanticOutcome::Unsupported;
            };
            doc.select_layer(li);
        }
        doc.clear_active_layer();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "autotile.mode") {
        if args.is_empty() || verb_eq(args, "toggle") {
            doc.toggle_auto_mode();
            return SemanticOutcome::Ok;
        }
        if verb_eq(args, "wall") {
            doc.auto_mode = AutoTileMode::Wall;
            doc.status = format!("Auto-Tile mode: {}", doc.auto_mode.label());
            return SemanticOutcome::Ok;
        }
        if verb_eq(args, "water") {
            doc.auto_mode = AutoTileMode::Water;
            doc.status = format!("Auto-Tile mode: {}", doc.auto_mode.label());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "paint") || verb_eq(verb, "brush") {
        let x = parse_kv_arg(args, "x")
            .and_then(|v| v.parse::<i32>().ok())
            .or_else(|| parse_i(0));
        let y = parse_kv_arg(args, "y")
            .and_then(|v| v.parse::<i32>().ok())
            .or_else(|| parse_i(1));
        if let (Some(x), Some(y)) = (x, y) {
            if let Some(tid) = parse_kv_arg(args, "tile")
                .and_then(|v| v.parse::<i32>().ok())
                .or_else(|| parse_i(2))
            {
                if tid >= 1 && tid <= TILE_COUNT as i32 {
                    doc.select_tile(tid as u8);
                } else {
                    return SemanticOutcome::Unsupported;
                }
            }
            doc.tool = Tool::Brush;
            if doc.begin_canvas_press(x, y, false) {
                doc.finish_canvas_drag();
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "autotile") {
        let x = parse_kv_arg(args, "x")
            .and_then(|v| v.parse::<i32>().ok())
            .or_else(|| parse_i(0));
        let y = parse_kv_arg(args, "y")
            .and_then(|v| v.parse::<i32>().ok())
            .or_else(|| parse_i(1));
        if let (Some(x), Some(y)) = (x, y) {
            let erase = parts.get(2).is_some_and(|s| verb_eq(s, "erase") || *s == "1");
            doc.tool = Tool::AutoTile;
            if doc.begin_canvas_press(x, y, erase) {
                doc.finish_canvas_drag();
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "rect") {
        if let (Some(x0), Some(y0), Some(x1), Some(y1)) =
            (parse_i(0), parse_i(1), parse_i(2), parse_i(3))
        {
            doc.push_undo();
            doc.apply_rect_fill(x0, y0, x1, y1, false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "fill") {
        if let (Some(x), Some(y)) = (parse_i(0), parse_i(1)) {
            if doc.map.in_bounds(x, y) {
                doc.push_undo();
                doc.apply_flood_fill(x as u32, y as u32, false);
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "erase") {
        if let (Some(x), Some(y)) = (parse_i(0), parse_i(1)) {
            doc.tool = Tool::Eraser;
            if doc.begin_canvas_press(x, y, false) {
                doc.finish_canvas_drag();
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "solid") {
        if let (Some(x), Some(y)) = (parse_i(0), parse_i(1)) {
            if doc.map.in_bounds(x, y) {
                let solid = parse_i(2).unwrap_or(1) != 0;
                doc.push_undo();
                doc.map.set_collision(x as u32, y as u32, solid);
                doc.status = format!("Collision ({x},{y}) = {solid}");
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "entity") {
        if let (Some(x), Some(y)) = (parse_i(0), parse_i(1)) {
            if doc.map.in_bounds(x, y) {
                let kind = parts
                    .get(2)
                    .map(|s| EntityKind::parse_kind(s))
                    .unwrap_or(doc.selected_entity);
                let name = parts
                    .get(3)
                    .map(|s| String::from(*s))
                    .unwrap_or_else(|| String::from(kind.default_label()));
                doc.push_undo();
                doc.map.place_entity(kind, x as u32, y as u32, name);
                doc.status = format!("Stamped {} at ({x},{y})", kind.type_name());
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "entity.remove") {
        if let (Some(x), Some(y)) = (parse_i(0), parse_i(1)) {
            if doc.map.in_bounds(x, y) {
                doc.push_undo();
                let removed = doc.map.remove_entity_at(x as u32, y as u32);
                doc.status = if removed {
                    format!("Removed entity at ({x},{y})")
                } else {
                    format!("No entity at ({x},{y})")
                };
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "entity.kind") {
        let t = args.trim();
        if t.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let kind = if verb_eq(t, "playerspawn") || verb_eq(t, "player") {
            EntityKind::PlayerSpawn
        } else if verb_eq(t, "enemy") || verb_eq(t, "slime") {
            EntityKind::Enemy
        } else if verb_eq(t, "chest") || verb_eq(t, "loot") {
            EntityKind::Chest
        } else if verb_eq(t, "portal") || verb_eq(t, "exit") {
            EntityKind::Portal
        } else if verb_eq(t, "npc") || verb_eq(t, "villager") {
            EntityKind::Npc
        } else if verb_eq(t, "trigger") || verb_eq(t, "event") {
            EntityKind::Trigger
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_entity_kind(kind);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "collision.auto") {
        doc.sync_auto_collision();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "overlay") {
        let (which, state_tok) = parse_command_line(args);
        if verb_eq(which, "grid") {
            let Some(next) = parse_toggle_arg(doc.grid_visible, state_tok) else {
                return SemanticOutcome::Unsupported;
            };
            if doc.grid_visible != next {
                doc.toggle_grid();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(which, "collision") || verb_eq(which, "coll") {
            let Some(next) = parse_toggle_arg(doc.collision_overlay, state_tok) else {
                return SemanticOutcome::Unsupported;
            };
            if doc.collision_overlay != next {
                doc.toggle_collision_overlay();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(which, "entities") || verb_eq(which, "ents") {
            let Some(next) = parse_toggle_arg(doc.layer_visible[LAYER_ENTITIES], state_tok) else {
                return SemanticOutcome::Unsupported;
            };
            if doc.layer_visible[LAYER_ENTITIES] != next {
                doc.toggle_entities_overlay();
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "zoom") {
        return handle_zoom_arg(doc, args);
    }

    if verb_eq(verb, "pan") {
        return handle_canvas_scroll(doc, args);
    }

    if verb_eq(verb, "map.new") {
        if let (Some(w), Some(h)) = (parse_i(0), parse_i(1)) {
            if !(MIN_MAP_W as i32..=MAX_MAP_W as i32).contains(&w)
                || !(MIN_MAP_H as i32..=MAX_MAP_H as i32).contains(&h)
            {
                return SemanticOutcome::Unsupported;
            }
            doc.resize_map(w as u32, h as u32);
        }
        doc.new_blank_map();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "map.resize") {
        if let (Some(w), Some(h)) = (parse_i(0), parse_i(1)) {
            if (MIN_MAP_W as i32..=MAX_MAP_W as i32).contains(&w)
                && (MIN_MAP_H as i32..=MAX_MAP_H as i32).contains(&h)
            {
                doc.resize_map(w as u32, h as u32);
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "map.showcase") {
        doc.reload_showcase();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path: {}", doc.file_path);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let fmt = parse_kv_arg(args, "fmt").unwrap_or(args).trim();
        if verb_eq(fmt, "tmx") {
            if let Err(e) = doc.export_tmx_to_fs(fs) {
                doc.status = format!("TMX export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "ldtk") {
            if let Err(e) = doc.export_ldtk_to_fs(fs) {
                doc.status = format!("LDtk export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "png") || verb_eq(fmt, "map") {
            if let Err(e) = doc.export_map_png_to_fs(fs) {
                doc.status = format!("Map PNG export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "tileset") || verb_eq(fmt, "tiles") {
            if let Err(e) = doc.export_tileset_png_to_fs(fs) {
                doc.status = format!("Tileset PNG export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "import") {
        let fmt = parse_kv_arg(args, "fmt").unwrap_or(args).trim();
        if verb_eq(fmt, "tmx") {
            if let Err(e) = doc.import_tmx_from_fs(fs) {
                doc.status = format!("TMX import failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "tileset") || verb_eq(fmt, "tiles") || verb_eq(fmt, "png") {
            if let Err(e) = doc.import_tileset_png_from_fs(fs) {
                doc.status = format!("Tileset import failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", "));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let s = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} cmds, {} bytes JSON",
            COMMANDS.len(),
            s.len()
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let log_tail = doc.sem_log.summary_text();
        doc.status = format!(
            "{}x{} {}x | L:{} | T:{} | #{} | Solid:{} | Ents:{} | log: {}",
            doc.map.width,
            doc.map.height,
            doc.zoom,
            LAYER_NAMES[doc.active_layer],
            doc.tool.name(),
            doc.selected_tile,
            doc.map.solid_count(),
            doc.map.entities.len(),
            if log_tail.is_empty() { "idle" } else { log_tail.as_str() }
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` across all 8 `SemanticAction` variants.
pub fn handle_semantic_act(
    doc: &mut TileDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    if matches!(action, SemanticAction::Focus) {
        return match node_id {
            NID_APP_CTL => SemanticOutcome::Ok,
            NID_PATH_INPUT => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            NID_CANVAS => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            NID_NEW..=NID_SHOWCASE
            | NID_TOOL_BASE..=NID_AUTO_MODE
            | NID_TILE_BASE..=63
            | NID_LAYER_VIS_BASE..=73
            | NID_LAYER_SEL_BASE..=78
            | NID_ENTITY_KIND_BASE..=85
            | NID_PRESET_BASE..=90
            | NID_CLEAR_LAYER
            | NID_AUTO_COLL => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            NID_TILESET_LIST | NID_LAYERS_LIST | NID_MAP_INFO | NID_STATUS => {
                SemanticOutcome::Unsupported
            }
            _ => SemanticOutcome::NotFound,
        };
    }

    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Invoke => execute_command(doc, fs, "status"),
            SemanticAction::Scroll(dir) => handle_canvas_scroll(doc, dir),
            SemanticAction::Adjust(arg) => handle_zoom_arg(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_ZOOM_1X => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_zoom(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_zoom_arg(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_2X => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_zoom(2);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_zoom_arg(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHOWCASE if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) => {
            if is_click {
                doc.set_tool(Tool::from_index((id - NID_TOOL_BASE) as usize));
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_TILE_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                if let Some(tid) = parse_tile_arg(doc.selected_tile, arg) {
                    doc.select_tile(tid);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => {
                let next = if (doc.selected_tile as usize) < TILE_COUNT {
                    doc.selected_tile + 1
                } else {
                    1
                };
                doc.select_tile(next);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_AUTO_MODE => {
            if is_click || is_toggle {
                doc.toggle_auto_mode();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_TILE_BASE..NID_TILE_BASE + TILE_COUNT as u32).contains(&id) => {
            if is_click {
                doc.select_tile((id - NID_TILE_BASE + 1) as u8);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + LAYER_COUNT as u32).contains(&id) => {
            if is_toggle {
                doc.toggle_layer_visibility((id - NID_LAYER_VIS_BASE) as usize);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_LAYER_SEL_BASE..NID_LAYER_SEL_BASE + LAYER_COUNT as u32).contains(&id) => {
            if is_click {
                doc.select_layer((id - NID_LAYER_SEL_BASE) as usize);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_ENTITY_KIND_BASE..NID_ENTITY_KIND_BASE + EntityKind::ALL.len() as u32)
            .contains(&id) =>
        {
            if is_click {
                doc.select_entity_kind(EntityKind::from_index((id - NID_ENTITY_KIND_BASE) as usize));
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_PRESET_BASE..NID_PRESET_BASE + MAP_PRESETS.len() as u32).contains(&id) => {
            if is_click {
                let (w, h) = MAP_PRESETS[(id - NID_PRESET_BASE) as usize];
                doc.resize_map(w, h);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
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
            SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(dir) => handle_canvas_scroll(doc, dir),
            SemanticAction::Adjust(arg) => handle_zoom_arg(doc, arg),
            SemanticAction::Invoke => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEW..=NID_SHOWCASE
        | NID_CLEAR_LAYER
        | NID_AUTO_COLL
        | NID_TILESET_LIST
        | NID_LAYERS_LIST
        | NID_MAP_INFO
        | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

/// Host + target logged semantic dispatch wrapper preserving inner file/error logs alongside
/// `app_semantic::dispatch_action_logged`.
#[cfg(test)]
pub fn dispatch_logged(
    doc: &mut TileDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    act_id: u32,
    action: Option<SemanticAction<'_>>,
    ts_ms: u64,
) -> SemanticOutcome {
    doc.set_clock_ms(ts_ms);
    let snap = build_semantic_tree(doc);
    let mut log_for_dispatch = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("tileforge"));
    let outcome = dispatch_action_logged(
        node_id,
        act_id,
        action,
        &mut log_for_dispatch,
        ts_ms,
        Some(&snap),
        |nid, act| handle_semantic_act(doc, fs, nid, act),
    );
    let inner = core::mem::replace(&mut doc.sem_log, log_for_dispatch);
    for e in inner.entries() {
        doc.sem_log.record(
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
    outcome
}
