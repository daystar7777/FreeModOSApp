//! TileForge — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! 2D tilemap & game level editor (Tiled / LDtk style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod formats;
mod layout;
mod model;
mod semantic;
mod showcase;
mod tileset;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(test)]
mod tests {
    use alloc::{collections::BTreeSet, format, string::String};
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use studio_io::{decode_image, parse_xml, FsBackend, MemoryFs, RgbaImage};

    use crate::engine::{TileDoc, MAX_UNDO};
    use crate::formats::{export_ldtk_json, export_tmx, import_tmx, validate_json_syntax};
    use crate::layout::{screen_to_tile, WIN_H, WIN_W};
    use crate::model::{
        wall_tile_for_nesw_mask, AutoTileMode, EntityKind, Tool, LAYER_COLLISION, LAYER_ENTITIES,
        LAYER_GROUND, LAYER_WALLS, MASK_E, MASK_N, MASK_S, MASK_W, TILE_BRIDGE, TILE_CHEST,
        TILE_COBBLE, TILE_COUNT, TILE_DOOR, TILE_EMPTY, TILE_GRASS, TILE_PINE, TILE_SPIKES,
        TILE_STAIRS, TILE_TORCH, TILE_WALL_CORNER, TILE_WALL_FRONT, TILE_WALL_TOP, TILE_WATER,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_AUTO_COLL, NID_AUTO_MODE, NID_CANVAS,
        NID_CLEAR_LAYER, NID_COLLISION_OVERLAY, NID_ENTITY_KIND_BASE, NID_EXPORT_LDTK,
        NID_EXPORT_MAP_PNG, NID_EXPORT_TILESET_PNG, NID_EXPORT_TMX, NID_GRID, NID_IMPORT_TILESET_PNG,
        NID_IMPORT_TMX, NID_LAYER_SEL_BASE, NID_LAYER_VIS_BASE, NID_LOAD, NID_NEW, NID_PATH_INPUT,
        NID_PRESET_BASE, NID_REDO, NID_SAVE, NID_SHOWCASE, NID_TILE_BASE, NID_TOOL_BASE, NID_UNDO,
        NID_ZOOM_1X, NID_ZOOM_2X,
    };

    #[test]
    fn showcase_initializes_24x16_fantasy_dungeon_village_with_entities_and_collision() {
        let doc = TileDoc::new();
        assert_eq!((doc.map.width, doc.map.height), (24, 16));
        assert_eq!(doc.tileset.tiles.len(), TILE_COUNT);
        assert!(doc.grid_visible);
        assert_eq!(doc.zoom, 1);

        // Verify presence of all signature dungeon-village tiles across ground & walls
        let has_ground = |tid: u8| doc.map.ground.iter().any(|&v| v == tid);
        let has_wall = |tid: u8| doc.map.walls.iter().any(|&v| v == tid);
        assert!(has_ground(TILE_GRASS), "showcase missing grass");
        assert!(has_ground(TILE_COBBLE), "showcase missing stone road");
        assert!(has_ground(TILE_WATER), "showcase missing river water");
        assert!(has_ground(TILE_BRIDGE), "showcase missing wooden bridge");
        assert!(has_ground(TILE_STAIRS), "showcase missing stairs");
        assert!(has_wall(TILE_WALL_TOP), "showcase missing wall top");
        assert!(has_wall(TILE_WALL_FRONT), "showcase missing wall front");
        assert!(has_wall(TILE_WALL_CORNER), "showcase missing wall corner");
        assert!(has_wall(TILE_PINE), "showcase missing pine trees");
        assert!(has_wall(TILE_TORCH), "showcase missing glowing torches");
        assert!(has_wall(TILE_CHEST), "showcase missing treasure chest");
        assert!(has_wall(TILE_DOOR), "showcase missing dungeon door");
        assert!(has_wall(TILE_SPIKES), "showcase missing spikes");

        // Solid collision mask populated while road/bridge/door remain walkable
        assert!(doc.map.solid_count() >= 60, "collision mask should cover walls/river/trees");
        assert!(!doc.map.get_collision(10, 8), "wooden bridge must be walkable");
        assert!(!doc.map.get_collision(13, 8), "dungeon entrance door must be walkable");
        assert!(doc.map.get_collision(13, 1), "castle wall corner must be solid");

        // Showcase entities include PlayerSpawn, Chest, Slime (Enemy), and Portal
        assert!(doc.map.entities.iter().any(|e| e.kind == EntityKind::PlayerSpawn));
        assert!(doc.map.entities.iter().any(|e| e.kind == EntityKind::Chest));
        assert!(doc
            .map
            .entities
            .iter()
            .any(|e| e.kind == EntityKind::Enemy && e.name == "Slime"));
        assert!(doc.map.entities.iter().any(|e| e.kind == EntityKind::Portal));
    }

    #[test]
    fn procedural_24_tiles_render_distinct_non_empty_pixel_art_and_png_roundtrip() {
        let mut doc = TileDoc::new();
        assert_eq!(doc.tileset.tiles.len(), 24);
        let mut unique_tiles = BTreeSet::new();
        for tid in 1..=(TILE_COUNT as u8) {
            let buf = doc.tileset.get_tile(tid).expect("tile exists");
            let non_transparent = buf.iter().filter(|&&px| (px >> 24) > 0).count();
            assert!(
                non_transparent >= 40,
                "tile {tid} has too few visible pixels ({non_transparent})"
            );
            unique_tiles.insert(*buf);
        }
        assert_eq!(unique_tiles.len(), 24, "all 24 procedural tiles must be visually distinct");

        // Export Tileset PNG (`96x64`) & re-import via studio_io::decode_image
        let mut fs = MemoryFs::new();
        let path = doc.export_tileset_png_to_fs(&mut fs).unwrap();
        assert_eq!(path, "/home/tileset.png");
        let bytes = fs.read_file("/home/tileset.png", 1024 * 1024).unwrap();
        let img = decode_image(&bytes).unwrap();
        assert_eq!((img.width, img.height), (96, 64));

        // Modify pixel in PNG and import back into tileset
        let mut custom = img.clone();
        let marker = RgbaImage::pack(255, 0, 255, 255);
        custom.set(2, 2, marker);
        fs.write_file("/home/tileset.png", &studio_io::encode_png(&custom)).unwrap();
        let imported = doc.import_tileset_png_from_fs(&fs).unwrap();
        assert_eq!(imported, 24);
        assert_eq!(doc.tileset.pixel(1, 2, 2), marker);
    }

    #[test]
    fn brush_rect_flood_fill_eraser_eyedropper_and_entity_stamp_tools() {
        let mut doc = TileDoc::new();
        doc.new_blank_map();

        // 1. Brush on Ground
        doc.select_layer(LAYER_GROUND);
        doc.select_tile(TILE_COBBLE);
        doc.set_tool(Tool::Brush);
        doc.begin_canvas_press(2, 2, false);
        doc.update_canvas_drag(5, 2);
        doc.finish_canvas_drag();
        for x in 2..=5 {
            assert_eq!(doc.map.get_ground(x, 2), TILE_COBBLE);
        }

        // 2. Rect Fill on Walls/Decor
        doc.select_layer(LAYER_WALLS);
        doc.select_tile(TILE_PINE);
        doc.set_tool(Tool::RectFill);
        doc.begin_canvas_press(10, 4, false);
        doc.update_canvas_drag(12, 6);
        doc.finish_canvas_drag();
        for y in 4..=6 {
            for x in 10..=12 {
                assert_eq!(doc.map.get_wall(x, y), TILE_PINE);
            }
        }

        // 3. Flood Fill enclosed region on Ground
        doc.select_layer(LAYER_GROUND);
        doc.select_tile(TILE_WATER);
        doc.set_tool(Tool::FloodFill);
        // Box off (0..3, 0..3) with cobble border
        for x in 0..=4 {
            doc.map.set_ground(x, 4, TILE_COBBLE);
        }
        for y in 0..=4 {
            doc.map.set_ground(4, y, TILE_COBBLE);
        }
        doc.map.set_ground(1, 1, TILE_GRASS);
        let filled = doc.apply_flood_fill(0, 0, false);
        assert!(filled >= 10, "flood fill should fill bounded grass region");
        assert_eq!(doc.map.get_ground(0, 0), TILE_WATER);
        assert_eq!(doc.map.get_ground(20, 14), TILE_GRASS, "flood fill must not leak past border");

        // 4. Eyedropper samples tile under cursor
        doc.select_layer(LAYER_WALLS);
        doc.set_tool(Tool::Eyedropper);
        assert!(doc.begin_canvas_press(11, 5, false));
        assert_eq!(doc.selected_tile, TILE_PINE);

        // 5. Eraser clears cell
        doc.set_tool(Tool::Eraser);
        doc.begin_canvas_press(11, 5, false);
        doc.finish_canvas_drag();
        assert_eq!(doc.map.get_wall(11, 5), TILE_EMPTY);

        // 6. Entity Stamp places & right-click removes entities
        doc.select_entity_kind(EntityKind::Portal);
        assert_eq!(doc.tool, Tool::EntityStamp);
        assert_eq!(doc.active_layer, LAYER_ENTITIES);
        doc.begin_canvas_press(8, 9, false);
        let ent = doc.map.entity_at(8, 9).expect("portal stamped");
        assert_eq!(ent.kind, EntityKind::Portal);
        // 7. Collision layer painting & clearing
        doc.select_layer(LAYER_COLLISION);
        assert!(doc.collision_overlay, "selecting Collision layer turns overlay ON");
        doc.set_tool(Tool::Brush);
        doc.begin_canvas_press(6, 6, false);
        doc.finish_canvas_drag();
        assert!(doc.map.get_collision(6, 6));
        doc.begin_canvas_press(6, 6, true);
        doc.finish_canvas_drag();
        assert!(!doc.map.get_collision(6, 6));
    }

    #[test]
    fn four_bit_nesw_autotiling_for_walls_and_water_bridge_crossings() {
        // Pure bitmask verification
        assert_eq!(wall_tile_for_nesw_mask(0), TILE_WALL_CORNER);
        assert_eq!(wall_tile_for_nesw_mask(MASK_E | MASK_S), TILE_WALL_CORNER);
        assert_eq!(wall_tile_for_nesw_mask(MASK_S | MASK_W), TILE_WALL_CORNER);
        assert_eq!(wall_tile_for_nesw_mask(MASK_N | MASK_E), TILE_WALL_CORNER);
        assert_eq!(wall_tile_for_nesw_mask(MASK_N | MASK_W), TILE_WALL_CORNER);
        assert_eq!(wall_tile_for_nesw_mask(MASK_E | MASK_S | MASK_W), TILE_WALL_TOP);
        assert_eq!(wall_tile_for_nesw_mask(MASK_N | MASK_E | MASK_S | MASK_W), TILE_WALL_TOP);
        assert_eq!(wall_tile_for_nesw_mask(MASK_E | MASK_W), TILE_WALL_FRONT);
        assert_eq!(wall_tile_for_nesw_mask(MASK_N | MASK_E | MASK_W), TILE_WALL_FRONT);

        let mut doc = TileDoc::new();
        doc.new_blank_map();
        doc.auto_mode = AutoTileMode::Wall;
        doc.set_tool(Tool::AutoTile);

        // Build a 3x3 castle wall block via Auto-Tile tool
        for y in 4..=6 {
            for x in 4..=6 {
                doc.apply_autotile_cell(x, y, false);
            }
        }
        // All 4 corners must auto-resolve to Wall Corner
        assert_eq!(doc.map.get_wall(4, 4), TILE_WALL_CORNER);
        assert_eq!(doc.map.get_wall(6, 4), TILE_WALL_CORNER);
        assert_eq!(doc.map.get_wall(4, 6), TILE_WALL_CORNER);
        assert_eq!(doc.map.get_wall(6, 6), TILE_WALL_CORNER);
        // Top middle & interior have southern neighbor -> Wall Top
        assert_eq!(doc.map.get_wall(5, 4), TILE_WALL_TOP);
        assert_eq!(doc.map.get_wall(5, 5), TILE_WALL_TOP);
        // Exposed bottom middle has no southern neighbor -> Wall Front
        assert_eq!(doc.map.get_wall(5, 6), TILE_WALL_FRONT);

        // Water Auto-Tile across a stone road auto-bridges!
        doc.auto_mode = AutoTileMode::Water;
        doc.map.set_ground(10, 5, TILE_COBBLE);
        doc.apply_autotile_cell(10, 4, false);
        doc.apply_autotile_cell(10, 6, false);
        assert_eq!(doc.map.get_ground(10, 4), TILE_WATER);
        assert_eq!(doc.map.get_ground(10, 6), TILE_WATER);
        doc.apply_autotile_cell(10, 5, false);
        assert_eq!(
            doc.map.get_ground(10, 5),
            TILE_BRIDGE,
            "water auto-tile crossing a cobble road between N+S water must place a wooden bridge"
        );
    }

    #[test]
    fn undo_redo_24_levels_and_map_resize_presets() {
        let mut doc = TileDoc::new();
        doc.new_blank_map();
        doc.select_layer(LAYER_WALLS);
        doc.set_tool(Tool::Brush);
        doc.select_tile(TILE_TORCH);

        // Push 28 edits; undo stack must cap at MAX_UNDO (24)
        for i in 0..28u32 {
            let x = i % doc.map.width;
            let y = i / doc.map.width;
            doc.begin_canvas_press(x as i32, y as i32, false);
            doc.finish_canvas_drag();
        }
        assert_eq!(doc.undo_depth(), MAX_UNDO);
        assert!(doc.can_undo());
        assert!(!doc.can_redo());

        assert!(doc.undo());
        assert!(doc.can_redo());
        assert!(doc.redo());

        // Map resize presets: 16x12, 32x24, 24x16
        doc.resize_map(16, 12);
        assert_eq!((doc.map.width, doc.map.height), (16, 12));
        doc.resize_map(32, 24);
        assert_eq!((doc.map.width, doc.map.height), (32, 24));
        assert_eq!(doc.map.get_wall(0, 0), TILE_TORCH, "resize must preserve existing tiles");
    }

    #[test]
    fn tiled_tmx_xml_roundtrip_and_ldtk_json_and_png_and_native_json_exports() {
        let mut doc = TileDoc::new();
        let orig_map = doc.map.clone();
        let orig_vis = doc.layer_visible;
        let mut fs = MemoryFs::new();

        // 1. Tiled .tmx XML Export & standards compliance check
        let tmx_path = doc.export_tmx_to_fs(&mut fs).unwrap();
        assert_eq!(tmx_path, "/home/level.tmx");
        let tmx_bytes = fs.read_file("/home/level.tmx", 1024 * 1024).unwrap();
        let tmx_str = core::str::from_utf8(&tmx_bytes).unwrap();
        assert!(tmx_str.contains("version=\"1.10\""));
        assert!(tmx_str.contains("orientation=\"orthogonal\""));
        assert!(tmx_str.contains("renderorder=\"right-down\""));
        assert!(tmx_str.contains("encoding=\"csv\""));
        assert!(tmx_str.contains("<objectgroup"));

        // Verify with studio_io::parse_xml and full round-trip import
        let xml_root = parse_xml(tmx_str).unwrap();
        assert_eq!(xml_root.local(), "map");
        assert_eq!(xml_root.attr("width"), Some("24"));
        assert_eq!(xml_root.attr("height"), Some("16"));

        let parsed = import_tmx(tmx_str).unwrap();
        assert_eq!(parsed.map.width, orig_map.width);
        assert_eq!(parsed.map.height, orig_map.height);
        assert_eq!(parsed.map.ground, orig_map.ground);
        assert_eq!(parsed.map.walls, orig_map.walls);
        assert_eq!(parsed.map.collision, orig_map.collision);
        assert_eq!(parsed.map.entities, orig_map.entities);
        assert_eq!(parsed.layer_visible, orig_vis);

        // Mutate and re-import via FsBackend
        doc.new_blank_map();
        assert!(doc.map.entities.is_empty());
        doc.import_tmx_from_fs(&fs).unwrap();
        assert_eq!(doc.map.ground, orig_map.ground);
        assert_eq!(doc.map.walls, orig_map.walls);
        assert_eq!(doc.map.collision, orig_map.collision);
        assert_eq!(doc.map.entities.len(), orig_map.entities.len());

        // Direct export_tmx sanity check
        assert!(!export_tmx(&doc.map, doc.layer_visible).is_empty());

        // 2. LDtk .ldtk JSON Export
        let ldtk_path = doc.export_ldtk_to_fs(&mut fs).unwrap();
        assert_eq!(ldtk_path, "/home/level.ldtk");
        let ldtk_bytes = fs.read_file("/home/level.ldtk", 1024 * 1024).unwrap();
        let ldtk_str = core::str::from_utf8(&ldtk_bytes).unwrap();
        validate_json_syntax(ldtk_str).expect("LDtk export must be valid JSON");
        assert!(ldtk_str.contains("\"__header__\""));
        assert!(ldtk_str.contains("\"defs\""));
        assert!(ldtk_str.contains("\"levels\""));
        assert!(ldtk_str.contains("\"layerInstances\""));
        assert!(ldtk_str.contains("\"intGridCsv\""));
        assert!(ldtk_str.contains("\"gridTiles\""));
        assert!(ldtk_str.contains("\"entityInstances\""));
        assert!(!export_ldtk_json(&doc.map, doc.layer_visible).is_empty());

        // 3. Flattened Map PNG Export
        let png_path = doc.export_map_png_to_fs(&mut fs).unwrap();
        assert_eq!(png_path, "/home/level.png");
        let png_bytes = fs.read_file("/home/level.png", 4 * 1024 * 1024).unwrap();
        let decoded_map = decode_image(&png_bytes).unwrap();
        assert_eq!((decoded_map.width, decoded_map.height), (24 * 16, 16 * 16));

        // 4. Native .tileforge.json Save & Load round-trip
        doc.toggle_collision_overlay();
        doc.set_zoom(2);
        doc.save_project_to_fs(&mut fs).unwrap();
        let saved_map = doc.map.clone();
        doc.new_blank_map();
        doc.set_zoom(1);
        doc.load_project_from_fs(&fs).unwrap();
        assert_eq!(doc.map, saved_map);
        assert_eq!(doc.zoom, 2);
        assert!(doc.collision_overlay);
    }

    #[test]
    fn semantic_tree_invariants_and_full_action_routing() {
        let mut doc = TileDoc::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid(WIN_W, WIN_H);

        let total_nodes = tree.len();
        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(total_nodes <= 96, "total semantic nodes {total_nodes} exceeds 96");
        assert!(
            (35..=80).contains(&interactive_count),
            "interactive node count {interactive_count} must be in 35..=80"
        );

        // Exercise toolbar, tools, tiles, layers, entities, presets, exports, and direct canvas commands
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GRID, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.grid_visible);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_COLLISION_OVERLAY, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(doc.collision_overlay);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_2X, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom, 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_1X, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom, 1);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOOL_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tool, Tool::AutoTile);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_AUTO_MODE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.auto_mode, AutoTileMode::Water);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TILE_BASE + 14, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_tile, TILE_TORCH);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LAYER_SEL_BASE + LAYER_GROUND as u32, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_layer, LAYER_GROUND);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LAYER_VIS_BASE + LAYER_WALLS as u32, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.layer_visible[LAYER_WALLS]);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ENTITY_KIND_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_entity, EntityKind::Portal);

        // Direct semantic canvas mutations
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_CANVAS,
                SemanticAction::SetValue("entity 4 4 Portal Gate")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.map.entity_at(4, 4).unwrap().name, "Gate");

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_CANVAS,
                SemanticAction::SetValue("solid 4 4 1")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.map.get_collision(4, 4));

        // File I/O actions via semantic tree
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PATH_INPUT,
                SemanticAction::SetValue("/home/test.tileforge.json")
            ),
            SemanticOutcome::Ok
        );
        for &nid in &[
            NID_SAVE,
            NID_LOAD,
            NID_EXPORT_TMX,
            NID_IMPORT_TMX,
            NID_EXPORT_LDTK,
            NID_EXPORT_MAP_PNG,
            NID_EXPORT_TILESET_PNG,
            NID_IMPORT_TILESET_PNG,
            NID_AUTO_COLL,
            NID_PRESET_BASE,
            NID_CLEAR_LAYER,
            NID_UNDO,
            NID_REDO,
            NID_NEW,
            NID_SHOWCASE,
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, nid, SemanticAction::Invoke),
                SemanticOutcome::Ok,
                "semantic node {nid} failed"
            );
        }

        // Verify viewport screen_to_tile mapping at 1x
        let hit = screen_to_tile(176 + 260, 68 + 243, doc.map.width, doc.map.height, 1, 0, 0);
        assert!(hit.is_some(), "center of viewport must map to valid showcase tile");

        // Re-validate semantic tree after mutations
        let after = build_semantic_tree(&doc);
        after.assert_valid(WIN_W, WIN_H);
        assert_ne!(
            format!("{:?}", after.fingerprint()),
            String::from("0")
        );
    }

    #[test]
    fn layout_hit_testing_zoom_pan_and_non_overlapping_controls() {
        let doc = TileDoc::new();
        let tree = build_semantic_tree(&doc);
        // Every interactive node center must hit-test to a valid UiTarget
        let interactive: alloc::vec::Vec<_> = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .collect();
        for (i, n) in interactive.iter().enumerate() {
            let cx = (n.rect.left + n.rect.right) / 2;
            let cy = (n.rect.top + n.rect.bottom) / 2;
            assert!(
                crate::layout::hit_ui(cx, cy).is_some(),
                "semantic node {} ('{}') center ({cx},{cy}) missed hit_ui",
                n.id,
                n.label
            );
            // Verify zero overlapping interactive rectangles
            for other in interactive.iter().skip(i + 1) {
                let overlap = n.rect.left < other.rect.right
                    && n.rect.right > other.rect.left
                    && n.rect.top < other.rect.bottom
                    && n.rect.bottom > other.rect.top;
                assert!(
                    !overlap,
                    "semantic nodes {} ('{}') {:?} and {} ('{}') {:?} overlap!",
                    n.id, n.label, n.rect, other.id, other.label, other.rect
                );
            }
        }
        // Verify 2x zoom coordinate mapping & pan clamping
        let g2 = crate::layout::map_geometry(24, 16, 2, 9999, -9999);
        assert_eq!(g2.tile_px, 32);
        assert!(g2.pan_x < 9999 && g2.pan_y > -9999, "pan must clamp safely");
        assert!(screen_to_tile(176 + 260, 68 + 243, 24, 16, 2, 0, 0).is_some());
    }
}
