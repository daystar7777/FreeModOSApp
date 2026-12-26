//! TileForge — Preloaded 24×16 Fantasy Dungeon-Village Showcase level.
//! Features grass, flowers, dirt path, stone cobble road, river water, wooden bridge,
//! auto-tiled castle walls, pine trees, oak bushes, glowing torches, treasure chests,
//! dungeon doors, floor spikes, lava pool, stairs, crystal, cottage roof, fence, crates,
//! accurate collision mask, and placed game entities (`PlayerSpawn`, `Chest`, `Slime`, `Portal`, `NPC`).

use alloc::string::String;

use crate::model::{
    wall_tile_for_nesw_mask, EntityKind, MapData, TILE_BRIDGE, TILE_BUSH, TILE_CHEST, TILE_CLIFF,
    TILE_COBBLE, TILE_CRATE, TILE_CRYSTAL, TILE_DIRT, TILE_DOOR, TILE_FENCE, TILE_FLOWERS,
    TILE_GRASS, TILE_LAVA, TILE_PINE, TILE_ROOF_BLUE, TILE_ROOF_RED, TILE_SPIKES, TILE_STAIRS,
    TILE_TORCH, TILE_WALL_TOP, TILE_WATER, TILE_WOOD_FLOOR,
};

pub const SHOWCASE_W: u32 = 24;
pub const SHOWCASE_H: u32 = 16;

pub fn build_dungeon_village_showcase() -> MapData {
    let mut map = MapData::new(SHOWCASE_W, SHOWCASE_H, TILE_GRASS);

    // 1. Meadow flowers in village glades
    for &(x, y) in &[
        (1, 5), (2, 10), (5, 11), (7, 2), (7, 13), (8, 5), (3, 12), (6, 9),
    ] {
        map.set_ground(x, y, TILE_FLOWERS);
    }

    // 2. Winding river across center (cols 9..11)
    for y in 0..SHOWCASE_H {
        let shift = if y < 5 { 0 } else if y < 11 { 1 } else { 0 };
        let rx = 9 + shift;
        map.set_ground(rx, y, TILE_WATER);
        map.set_ground(rx + 1, y, TILE_WATER);
    }

    // 3. Stone cobble road from West village across river into Dungeon entrance
    for x in 0..20 {
        map.set_ground(x, 8, TILE_COBBLE);
    }
    // Dirt path branch to village cottage door
    for y in 5..8 {
        map.set_ground(4, y, TILE_DIRT);
    }
    map.set_ground(5, 7, TILE_DIRT);

    // 4. Sturdy wooden bridge spanning the river at rows 7..9
    for x in 10..=11 {
        map.set_ground(x, 8, TILE_BRIDGE);
    }
    map.set_ground(10, 7, TILE_BRIDGE);
    map.set_ground(11, 7, TILE_BRIDGE);

    // 5. Dungeon keep interior floors (cols 14..22, rows 2..13)
    for y in 2..=13 {
        for x in 14..=22 {
            let floor = if y <= 5 && x >= 17 {
                TILE_WOOD_FLOOR
            } else {
                TILE_COBBLE
            };
            map.set_ground(x, y, floor);
        }
    }

    // 6. Molten lava pit & descending stairs inside dungeon
    map.set_ground(15, 12, TILE_LAVA);
    map.set_ground(16, 12, TILE_LAVA);
    map.set_ground(15, 13, TILE_LAVA);
    map.set_ground(20, 12, TILE_STAIRS);

    // 7. South-west rocky cliff escarpment
    for x in 1..=6 {
        map.set_ground(x, 14, TILE_CLIFF);
    }

    // 8. Dungeon fortress walls (placed as Wall Top first, then 4-bit NESW auto-tiled!)
    for x in 13..=23 {
        map.set_wall(x, 1, TILE_WALL_TOP);
        map.set_wall(x, 14, TILE_WALL_TOP);
    }
    for y in 1..=14 {
        map.set_wall(13, y, TILE_WALL_TOP);
        map.set_wall(23, y, TILE_WALL_TOP);
    }
    // Interior treasure vault dividing wall with entrance opening
    for x in 16..=22 {
        if x != 18 {
            map.set_wall(x, 6, TILE_WALL_TOP);
        }
    }
    for y in 2..=6 {
        map.set_wall(16, y, TILE_WALL_TOP);
    }
    // Carve main west dungeon gate at (13, 8)
    map.set_wall(13, 8, 0);

    // Apply 4-bit NESW auto-tiling across all fortress walls!
    let mut resolved_walls = map.walls.clone();
    for y in 0..SHOWCASE_H {
        for x in 0..SHOWCASE_W {
            if map.get_wall(x, y) == TILE_WALL_TOP {
                let mask = map.wall_nesw_mask(x, y);
                resolved_walls[map.idx(x, y)] = wall_tile_for_nesw_mask(mask);
            }
        }
    }
    map.walls = resolved_walls;

    // NE wizard tower blue roof capstone
    map.set_wall(21, 1, TILE_ROOF_BLUE);
    map.set_wall(22, 1, TILE_ROOF_BLUE);
    map.set_wall(23, 1, TILE_ROOF_BLUE);

    // 9. Village cottage (cols 2..6, rows 2..4)
    for x in 2..=6 {
        map.set_wall(x, 2, TILE_ROOF_RED);
        map.set_wall(x, 3, TILE_ROOF_RED);
        map.set_wall(x, 4, crate::model::TILE_WALL_FRONT);
    }
    map.set_wall(4, 4, TILE_DOOR);

    // 10. Dungeon entrance door, glowing torches, treasure chest, spikes, crates, crystal
    map.set_wall(13, 8, TILE_DOOR);
    for &(x, y) in &[(14, 7), (14, 9), (17, 2), (21, 2), (19, 11)] {
        map.set_wall(x, y, TILE_TORCH);
    }
    map.set_wall(19, 4, TILE_CHEST);
    map.set_wall(17, 4, TILE_CRATE);
    map.set_wall(17, 5, TILE_SPIKES);
    map.set_wall(19, 5, TILE_SPIKES);
    map.set_wall(14, 10, TILE_CRATE);
    map.set_wall(12, 3, TILE_CRYSTAL);

    // 11. Village fence, pine trees & oak bushes
    for x in 6..=8 {
        map.set_wall(x, 6, TILE_FENCE);
    }
    map.set_wall(7, 4, TILE_CRATE);
    for &(x, y) in &[
        (0, 0), (1, 0), (3, 0), (6, 0), (8, 0),
        (0, 2), (0, 4), (0, 6), (0, 10), (0, 12), (0, 15),
        (2, 15), (5, 15), (8, 15), (12, 14),
    ] {
        map.set_wall(x, y, TILE_PINE);
    }
    for &(x, y) in &[(1, 3), (7, 10), (8, 12), (12, 1)] {
        map.set_wall(x, y, TILE_BUSH);
    }

    // 12. Populate solid Collision layer automatically from terrain & walls
    map.sync_auto_collision();

    // 13. Place showcase game entities (`PlayerSpawn`, `Chest`, `Slime`, `Portal`, `NPC`)
    map.place_entity(EntityKind::PlayerSpawn, 3, 8, String::from("PlayerSpawn"));
    map.place_entity(EntityKind::Npc, 5, 6, String::from("Villager"));
    map.place_entity(EntityKind::Enemy, 15, 8, String::from("Slime"));
    map.place_entity(EntityKind::Enemy, 18, 10, String::from("Slime"));
    map.place_entity(EntityKind::Chest, 19, 4, String::from("Chest"));
    map.place_entity(EntityKind::Portal, 20, 12, String::from("Portal"));

    map
}
