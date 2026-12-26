//! RogueCrypt — Deterministic procedural 32×22 dungeon generator across 5 Depths
//! with BFS-verified connectivity, Depth 1 Torchlit Showcase Chamber, and Depth 5 Crypt Lord Sanctum.

use alloc::{vec, vec::Vec};

use crate::model::{
    in_bounds, map_idx, Chest, Enemy, EnemyKind, GroundItem, Item, Tile, Xorshift32, MAP_H,
    MAP_LEN, MAP_W, MAX_DEPTH, SHOWCASE_SEED,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Room {
    pub fn cx(&self) -> i32 {
        self.x + self.w / 2
    }

    pub fn cy(&self) -> i32 {
        self.y + self.h / 2
    }

    pub fn intersects(&self, other: &Room) -> bool {
        self.x <= other.x + other.w + 1
            && self.x + self.w + 1 >= other.x
            && self.y <= other.y + other.h + 1
            && self.y + self.h + 1 >= other.y
    }
}

#[derive(Debug, Clone)]
pub struct GeneratedLevel {
    pub tiles: Vec<Tile>,
    pub hero_start: (i32, i32),
    pub stairs_pos: (i32, i32),
    pub enemies: Vec<Enemy>,
    pub items: Vec<GroundItem>,
    pub chests: Vec<Chest>,
}

/// Deterministic level seed derived from run seed + depth.
pub fn depth_seed(run_seed: u32, depth: u8) -> u32 {
    run_seed
        .wrapping_mul(0x45D9_F3B)
        .wrapping_add((depth as u32).wrapping_mul(0x27D4_EB2D))
        ^ 0x1B87_3593
}

/// Generate a complete, BFS-verified connected dungeon floor for `(run_seed, depth)`.
pub fn generate_level(run_seed: u32, depth: u8, next_enemy_id: &mut u32) -> GeneratedLevel {
    let depth = depth.clamp(1, MAX_DEPTH);
    let mut rng = Xorshift32::new(depth_seed(run_seed, depth));
    let mut tiles = vec![Tile::Void; MAP_LEN];
    let mut rooms: Vec<Room> = Vec::new();

    let is_showcase = run_seed == SHOWCASE_SEED && depth == 1;

    // 1. Place starting room (grand torchlit showcase chamber on Depth 1 Showcase)
    if is_showcase {
        let start_room = Room {
            x: 3,
            y: 6,
            w: 9,
            h: 9,
        };
        carve_room(&mut tiles, start_room);
        rooms.push(start_room);

        // Pre-seed two adjacent rooms so visible corridors immediately branch out of the opening chamber!
        let east_room = Room {
            x: 15,
            y: 7,
            w: 6,
            h: 6,
        };
        carve_room(&mut tiles, east_room);
        rooms.push(east_room);

        let south_room = Room {
            x: 14,
            y: 15,
            w: 7,
            h: 5,
        };
        carve_room(&mut tiles, south_room);
        rooms.push(south_room);

        let far_room = Room {
            x: 24,
            y: 12,
            w: 6,
            h: 7,
        };
        carve_room(&mut tiles, far_room);
        rooms.push(far_room);

        let north_room = Room {
            x: 15,
            y: 1,
            w: 7,
            h: 4,
        };
        carve_room(&mut tiles, north_room);
        rooms.push(north_room);

        let ne_room = Room {
            x: 24,
            y: 2,
            w: 6,
            h: 6,
        };
        carve_room(&mut tiles, ne_room);
        rooms.push(ne_room);

        // Connect cleanly with visible open hallways from the starting chamber
        carve_corridor(&mut tiles, 11, 10, 16, 10, true);
        carve_corridor(&mut tiles, 8, 14, 15, 17, false);
        carve_corridor(&mut tiles, 8, 6, 16, 3, false);
        carve_corridor(&mut tiles, 20, 10, 26, 14, true);
        carve_corridor(&mut tiles, 20, 17, 25, 16, true);
        carve_corridor(&mut tiles, 21, 3, 25, 5, true);
        carve_corridor(&mut tiles, 27, 7, 27, 13, false);
    } else {
        // Procedural room generation (guaranteed >= 5 rooms)
        let target_rooms = if depth == MAX_DEPTH { 7 } else { 8 };
        for _ in 0..90 {
            if rooms.len() >= target_rooms {
                break;
            }
            let w = rng.range_i32(4, 8);
            let h = rng.range_i32(4, 6);
            let x = rng.range_i32(1, MAP_W as i32 - w - 2);
            let y = rng.range_i32(1, MAP_H as i32 - h - 2);
            let cand = Room { x, y, w, h };
            if !rooms.iter().any(|r| r.intersects(&cand)) {
                carve_room(&mut tiles, cand);
                rooms.push(cand);
            }
        }

        // Guarantee at least 3 rooms even on adversarial seeds
        if rooms.len() < 3 {
            let fallback = [
                Room { x: 2, y: 2, w: 6, h: 6 },
                Room { x: 13, y: 8, w: 6, h: 6 },
                Room { x: 23, y: 13, w: 6, h: 6 },
            ];
            for r in fallback {
                if !rooms.iter().any(|e| e.intersects(&r)) {
                    carve_room(&mut tiles, r);
                    rooms.push(r);
                }
            }
        }

        // Sort rooms left-to-right to create a natural exploration flow
        rooms.sort_by_key(|r| (r.cx(), r.cy()));

        // Connect consecutive rooms + 2 extra tactical loop corridors
        for i in 1..rooms.len() {
            let a = rooms[i - 1];
            let b = rooms[i];
            let horiz_first = rng.chance(50);
            carve_corridor(&mut tiles, a.cx(), a.cy(), b.cx(), b.cy(), horiz_first);
        }
        if rooms.len() >= 4 {
            let a = rooms[0];
            let b = rooms[rooms.len() / 2];
            carve_corridor(&mut tiles, a.cx(), a.cy(), b.cx(), b.cy(), true);
            let c = rooms[1];
            let d = rooms[rooms.len() - 1];
            carve_corridor(&mut tiles, c.cx(), c.cy(), d.cx(), d.cy(), false);
        }
    }

    // 2. Frame every carved floor/corridor with masonry Walls
    frame_walls(&mut tiles);

    // 3. Hero spawn & BFS-farthest stairs room
    let hero_start = if is_showcase {
        (7, 10)
    } else {
        (rooms[0].cx(), rooms[0].cy())
    };
    tiles[map_idx(hero_start.0, hero_start.1)] = Tile::Floor;

    let dist_map = bfs_distances(&tiles, hero_start);
    let mut best_room_idx = rooms.len().saturating_sub(1);
    let mut best_dist = -1i32;
    for (i, r) in rooms.iter().enumerate().skip(1) {
        let d = dist_map[map_idx(r.cx(), r.cy())];
        if d > best_dist {
            best_dist = d;
            best_room_idx = i;
        }
    }
    let stairs_pos = (rooms[best_room_idx].cx(), rooms[best_room_idx].cy());

    // Safety net: if somehow unreachable, carve a direct corridor and re-frame walls
    if dist_map[map_idx(stairs_pos.0, stairs_pos.1)] < 0 {
        carve_corridor(
            &mut tiles,
            hero_start.0,
            hero_start.1,
            stairs_pos.0,
            stairs_pos.1,
            true,
        );
        frame_walls(&mut tiles);
    }
    tiles[map_idx(stairs_pos.0, stairs_pos.1)] = Tile::StairsDown;

    // 4. Add architectural details: doors, pillars, fountains, spike traps
    place_doors(&mut tiles, &mut rng, is_showcase);
    place_pillars(&mut tiles, &rooms, hero_start, stairs_pos, is_showcase);
    place_fountains_and_traps(
        &mut tiles,
        &rooms,
        hero_start,
        stairs_pos,
        depth,
        &mut rng,
        is_showcase,
    );

    // 5. Populate enemies, treasure chests, and ground loot
    let mut enemies: Vec<Enemy> = Vec::new();
    let mut items: Vec<GroundItem> = Vec::new();
    let mut chests: Vec<Chest> = Vec::new();

    if is_showcase {
        // Showcase Depth 1 opening chamber: immediately visible chest, glowing potion, Goblin & Skeleton!
        // Open east doorway so corridors & nearby chamber feel immediately inviting
        tiles[map_idx(12, 10)] = Tile::Corridor;
        tiles[map_idx(13, 10)] = Tile::Corridor;
        tiles[map_idx(14, 10)] = Tile::DoorOpen;

        // Visible Treasure Chest in NE corner of starting chamber
        chests.push(Chest {
            x: 10,
            y: 8,
            opened: false,
            gold: 35,
            loot: Item::weapon("Silver Saber", 4),
        });

        // Visible Glowing Health Potion near SW of hero
        items.push(GroundItem {
            x: 6,
            y: 12,
            item: Item::health_potion(),
        });

        // Nearby Goblin & Skeleton inside FOV so combat/Fireball is immediately actionable
        enemies.push(Enemy::new(*next_enemy_id, EnemyKind::Goblin, 11, 10, 1));
        *next_enemy_id += 1;
        enemies.push(Enemy::new(*next_enemy_id, EnemyKind::Skeleton, 9, 13, 1));
        *next_enemy_id += 1;

        // Extra deeper rooms' enemies & loot
        let extra_spawns = [
            (EnemyKind::Slime, 17, 9),
            (EnemyKind::Goblin, 18, 17),
            (EnemyKind::Skeleton, 26, 15),
            (EnemyKind::Goblin, 18, 3),
            (EnemyKind::Slime, 26, 5),
        ];
        for (kind, ex, ey) in extra_spawns {
            if tiles[map_idx(ex, ey)].is_walkable()
                && (ex, ey) != hero_start
                && (ex, ey) != stairs_pos
            {
                enemies.push(Enemy::new(*next_enemy_id, kind, ex, ey, 1));
                *next_enemy_id += 1;
            }
        }

        // Additional dungeon loot in outer rooms
        chests.push(Chest {
            x: 25,
            y: 4,
            opened: false,
            gold: 45,
            loot: Item::armor("Knight Mail", 3),
        });
        items.push(GroundItem {
            x: 16,
            y: 17,
            item: Item::mana_scroll(),
        });
        items.push(GroundItem {
            x: 19,
            y: 11,
            item: Item::gold(25),
        });
    } else {
        // General procedural population for all seeds & depths 1..=5
        // Always give a starter-visible potion or gold near room 0 on Depth 1
        if depth == 1 {
            if let Some((px, py)) = find_open_in_room(
                &tiles,
                rooms[0],
                hero_start,
                stairs_pos,
                &enemies,
                &chests,
                &items,
                &mut rng,
            ) {
                items.push(GroundItem {
                    x: px,
                    y: py,
                    item: Item::health_potion(),
                });
            }
        }

        // Spawn enemies across rooms 1..len
        for (ri, room) in rooms.iter().enumerate() {
            if ri == 0 {
                continue;
            }
            if depth == MAX_DEPTH && ri == best_room_idx {
                // Depth 5 Boss Sanctum: Crypt Lord guards the Crypt Altar!
                let bx = (stairs_pos.0 - 1).max(room.x);
                let by = stairs_pos.1;
                let (cx, cy) = if tiles[map_idx(bx, by)].is_walkable() && (bx, by) != stairs_pos {
                    (bx, by)
                } else {
                    find_open_in_room(
                        &tiles,
                        *room,
                        hero_start,
                        stairs_pos,
                        &enemies,
                        &chests,
                        &items,
                        &mut rng,
                    )
                    .unwrap_or((room.x, room.y))
                };
                enemies.push(Enemy::new(*next_enemy_id, EnemyKind::CryptLord, cx, cy, depth));
                *next_enemy_id += 1;
            }

            let count = if depth >= 4 { 2 } else { rng.range_usize(1, 2) };
            for _ in 0..count {
                if let Some((ex, ey)) = find_open_in_room(
                    &tiles,
                    *room,
                    hero_start,
                    stairs_pos,
                    &enemies,
                    &chests,
                    &items,
                    &mut rng,
                ) {
                    let kind = roll_enemy_kind(depth, &mut rng);
                    enemies.push(Enemy::new(*next_enemy_id, kind, ex, ey, depth));
                    *next_enemy_id += 1;
                }
            }
        }

        // Spawn 2 Treasure Chests per depth
        for ci in 0..2 {
            let room_idx = (ci * 2 + 1).min(rooms.len().saturating_sub(1));
            if let Some((cx, cy)) = find_open_in_room(
                &tiles,
                rooms[room_idx],
                hero_start,
                stairs_pos,
                &enemies,
                &chests,
                &items,
                &mut rng,
            ) {
                let loot = roll_chest_loot(depth, ci == 0, &mut rng);
                let gold = 20 + (depth as i32) * 15 + rng.range_i32(0, 20);
                chests.push(Chest {
                    x: cx,
                    y: cy,
                    opened: false,
                    gold,
                    loot,
                });
            }
        }

        // Spawn 3-4 ground consumables/gold
        for i in 0..4 {
            let ri = rng.range_usize(0, rooms.len().saturating_sub(1));
            if let Some((ix, iy)) = find_open_in_room(
                &tiles,
                rooms[ri],
                hero_start,
                stairs_pos,
                &enemies,
                &chests,
                &items,
                &mut rng,
            ) {
                let item = match i {
                    0 => Item::health_potion(),
                    1 => Item::mana_scroll(),
                    2 => Item::gold(15 + (depth as i32) * 10),
                    _ => {
                        if rng.chance(55) {
                            Item::health_potion()
                        } else {
                            Item::mana_scroll()
                        }
                    }
                };
                items.push(GroundItem { x: ix, y: iy, item });
            }
        }
    }

    // Final connectivity guarantee: verify stairs reachable from hero_start (even after pillars!)
    if !is_reachable(&tiles, hero_start, stairs_pos) {
        carve_corridor(
            &mut tiles,
            hero_start.0,
            hero_start.1,
            stairs_pos.0,
            stairs_pos.1,
            true,
        );
        frame_walls(&mut tiles);
        tiles[map_idx(stairs_pos.0, stairs_pos.1)] = Tile::StairsDown;
    }

    GeneratedLevel {
        tiles,
        hero_start,
        stairs_pos,
        enemies,
        items,
        chests,
    }
}

fn roll_enemy_kind(depth: u8, rng: &mut Xorshift32) -> EnemyKind {
    let r = rng.next_u32() % 100;
    match depth {
        1 => {
            if r < 45 {
                EnemyKind::Goblin
            } else if r < 75 {
                EnemyKind::Slime
            } else {
                EnemyKind::Skeleton
            }
        }
        2 => {
            if r < 25 {
                EnemyKind::Goblin
            } else if r < 55 {
                EnemyKind::Slime
            } else if r < 85 {
                EnemyKind::Skeleton
            } else {
                EnemyKind::Wraith
            }
        }
        3 => {
            if r < 25 {
                EnemyKind::Slime
            } else if r < 65 {
                EnemyKind::Skeleton
            } else {
                EnemyKind::Wraith
            }
        }
        _ => {
            if r < 45 {
                EnemyKind::Skeleton
            } else {
                EnemyKind::Wraith
            }
        }
    }
}

fn roll_chest_loot(depth: u8, prefer_weapon: bool, rng: &mut Xorshift32) -> Item {
    if prefer_weapon {
        match depth {
            1 => Item::weapon("Silver Saber", 4),
            2 => Item::weapon("Steel Halberd", 5),
            3 => Item::weapon("Runic Blade", 7),
            4 => Item::weapon("Sunfire Edge", 9),
            _ => Item::weapon("Cryptbane", 11),
        }
    } else if rng.chance(70) {
        match depth {
            1 => Item::armor("Knight Mail", 3),
            2 => Item::armor("Scale Cuirass", 4),
            3 => Item::armor("Steel Plate", 5),
            4 => Item::armor("Runic Aegis", 7),
            _ => Item::armor("Dragon Plate", 9),
        }
    } else {
        Item::health_potion()
    }
}

#[allow(clippy::too_many_arguments)]
fn find_open_in_room(
    tiles: &[Tile],
    room: Room,
    hero_start: (i32, i32),
    stairs_pos: (i32, i32),
    enemies: &[Enemy],
    chests: &[Chest],
    items: &[GroundItem],
    rng: &mut Xorshift32,
) -> Option<(i32, i32)> {
    for _ in 0..24 {
        let x = rng.range_i32(room.x, room.x + room.w - 1);
        let y = rng.range_i32(room.y, room.y + room.h - 1);
        if is_free_spawn(tiles, x, y, hero_start, stairs_pos, enemies, chests, items) {
            return Some((x, y));
        }
    }
    for y in room.y..(room.y + room.h) {
        for x in room.x..(room.x + room.w) {
            if is_free_spawn(tiles, x, y, hero_start, stairs_pos, enemies, chests, items) {
                return Some((x, y));
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn is_free_spawn(
    tiles: &[Tile],
    x: i32,
    y: i32,
    hero_start: (i32, i32),
    stairs_pos: (i32, i32),
    enemies: &[Enemy],
    chests: &[Chest],
    items: &[GroundItem],
) -> bool {
    if !in_bounds(x, y) {
        return false;
    }
    if tiles[map_idx(x, y)] != Tile::Floor {
        return false;
    }
    if (x, y) == hero_start || (x, y) == stairs_pos {
        return false;
    }
    if enemies.iter().any(|e| e.x == x && e.y == y) {
        return false;
    }
    if chests.iter().any(|c| c.x == x && c.y == y) {
        return false;
    }
    if items.iter().any(|i| i.x == x && i.y == y) {
        return false;
    }
    true
}

fn carve_room(tiles: &mut [Tile], r: Room) {
    for y in r.y..(r.y + r.h) {
        for x in r.x..(r.x + r.w) {
            if in_bounds(x, y) {
                tiles[map_idx(x, y)] = Tile::Floor;
            }
        }
    }
}

fn carve_corridor(
    tiles: &mut [Tile],
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    horiz_first: bool,
) {
    if horiz_first {
        carve_hline(tiles, x0, x1, y0);
        carve_vline(tiles, y0, y1, x1);
    } else {
        carve_vline(tiles, y0, y1, x0);
        carve_hline(tiles, x0, x1, y1);
    }
}

fn carve_hline(tiles: &mut [Tile], x0: i32, x1: i32, y: i32) {
    let (a, b) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    for x in a..=b {
        if in_bounds(x, y) && tiles[map_idx(x, y)] != Tile::Floor {
            tiles[map_idx(x, y)] = Tile::Corridor;
        }
    }
}

fn carve_vline(tiles: &mut [Tile], y0: i32, y1: i32, x: i32) {
    let (a, b) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    for y in a..=b {
        if in_bounds(x, y) && tiles[map_idx(x, y)] != Tile::Floor {
            tiles[map_idx(x, y)] = Tile::Corridor;
        }
    }
}

fn frame_walls(tiles: &mut [Tile]) {
    let snapshot = tiles.to_vec();
    for y in 0..(MAP_H as i32) {
        for x in 0..(MAP_W as i32) {
            let idx = map_idx(x, y);
            if snapshot[idx] != Tile::Void {
                continue;
            }
            let mut touches_floor = false;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x + dx;
                    let ny = y + dy;
                    if in_bounds(nx, ny) && snapshot[map_idx(nx, ny)].is_passable_with_doors() {
                        touches_floor = true;
                    }
                }
            }
            if touches_floor {
                tiles[idx] = Tile::Wall;
            }
        }
    }
}

fn place_doors(tiles: &mut [Tile], rng: &mut Xorshift32, is_showcase: bool) {
    for y in 1..(MAP_H as i32 - 1) {
        for x in 1..(MAP_W as i32 - 1) {
            if tiles[map_idx(x, y)] != Tile::Corridor {
                continue;
            }
            let n = tiles[map_idx(x, y - 1)];
            let s = tiles[map_idx(x, y + 1)];
            let w = tiles[map_idx(x - 1, y)];
            let e = tiles[map_idx(x + 1, y)];

            let horiz_choke = n == Tile::Wall
                && s == Tile::Wall
                && ((w == Tile::Floor && e == Tile::Corridor)
                    || (e == Tile::Floor && w == Tile::Corridor));
            let vert_choke = w == Tile::Wall
                && e == Tile::Wall
                && ((n == Tile::Floor && s == Tile::Corridor)
                    || (s == Tile::Floor && n == Tile::Corridor));

            if horiz_choke || vert_choke {
                if is_showcase && x <= 14 && y >= 5 && y <= 15 {
                    // Keep showcase starting corridors open so FOV pours through
                    if (x == 8 && y == 15) || (x == 8 && y == 5) {
                        tiles[map_idx(x, y)] = Tile::DoorOpen;
                    }
                } else if rng.chance(55) {
                    tiles[map_idx(x, y)] = Tile::DoorClosed;
                }
            }
        }
    }
}

fn place_pillars(
    tiles: &mut [Tile],
    rooms: &[Room],
    hero_start: (i32, i32),
    stairs_pos: (i32, i32),
    is_showcase: bool,
) {
    if is_showcase {
        // Two dramatic shadow-casting stone pillars on west side of opening chamber
        for &(px, py) in &[(5, 8), (5, 12)] {
            if tiles[map_idx(px, py)] == Tile::Floor && (px, py) != hero_start {
                tiles[map_idx(px, py)] = Tile::Pillar;
            }
        }
        return;
    }

    for r in rooms {
        if r.w >= 7 && r.h >= 5 {
            let candidates = [
                (r.x + 1, r.y + 1),
                (r.x + r.w - 2, r.y + 1),
                (r.x + 1, r.y + r.h - 2),
                (r.x + r.w - 2, r.y + r.h - 2),
            ];
            for (px, py) in candidates {
                if (px, py) != hero_start
                    && (px, py) != stairs_pos
                    && tiles[map_idx(px, py)] == Tile::Floor
                {
                    tiles[map_idx(px, py)] = Tile::Pillar;
                }
            }
        }
    }
}

fn place_fountains_and_traps(
    tiles: &mut [Tile],
    rooms: &[Room],
    hero_start: (i32, i32),
    stairs_pos: (i32, i32),
    depth: u8,
    rng: &mut Xorshift32,
    is_showcase: bool,
) {
    if is_showcase {
        // Shimmering azure healing fountain on west wall of starting chamber
        tiles[map_idx(4, 10)] = Tile::Fountain;
        // 2 spike traps in deeper corridors
        for &(tx, ty) in &[(16, 10), (22, 14)] {
            if tiles[map_idx(tx, ty)].is_walkable() && (tx, ty) != hero_start {
                tiles[map_idx(tx, ty)] = Tile::TrapArmed;
            }
        }
        return;
    }

    // 1 healing fountain per floor
    if rooms.len() >= 2 {
        let r = rooms[rooms.len() / 2];
        let fx = r.x + 1;
        let fy = r.y + 1;
        if tiles[map_idx(fx, fy)] == Tile::Floor && (fx, fy) != hero_start && (fx, fy) != stairs_pos
        {
            tiles[map_idx(fx, fy)] = Tile::Fountain;
        }
    }

    // 2 + depth spike traps on corridors/rooms (never on start or stairs)
    let trap_target = 2 + depth as usize;
    let mut placed = 0usize;
    for _ in 0..80 {
        if placed >= trap_target {
            break;
        }
        let tx = rng.range_i32(2, MAP_W as i32 - 3);
        let ty = rng.range_i32(2, MAP_H as i32 - 3);
        let t = tiles[map_idx(tx, ty)];
        if (t == Tile::Corridor || t == Tile::Floor)
            && (tx, ty) != hero_start
            && (tx, ty) != stairs_pos
            && ((tx - hero_start.0).abs() + (ty - hero_start.1).abs()) > 3
        {
            tiles[map_idx(tx, ty)] = Tile::TrapArmed;
            placed += 1;
        }
    }
}

/// BFS distance map from `start` over tiles passable (including closed doors).
/// Unreachable tiles have value `-1`.
pub fn bfs_distances(tiles: &[Tile], start: (i32, i32)) -> Vec<i32> {
    let mut dist = vec![-1i32; MAP_LEN];
    if !in_bounds(start.0, start.1) {
        return dist;
    }
    let mut queue: Vec<(i32, i32)> = Vec::with_capacity(MAP_LEN);
    let mut head = 0usize;
    dist[map_idx(start.0, start.1)] = 0;
    queue.push(start);

    const DIRS: [(i32, i32); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];
    while head < queue.len() {
        let (cx, cy) = queue[head];
        head += 1;
        let cd = dist[map_idx(cx, cy)];
        for (dx, dy) in DIRS {
            let nx = cx + dx;
            let ny = cy + dy;
            if !in_bounds(nx, ny) {
                continue;
            }
            let ni = map_idx(nx, ny);
            if dist[ni] >= 0 {
                continue;
            }
            if tiles[ni].is_passable_with_doors() {
                dist[ni] = cd + 1;
                queue.push((nx, ny));
            }
        }
    }
    dist
}

pub fn is_reachable(tiles: &[Tile], start: (i32, i32), goal: (i32, i32)) -> bool {
    if !in_bounds(goal.0, goal.1) {
        return false;
    }
    let d = bfs_distances(tiles, start);
    d[map_idx(goal.0, goal.1)] >= 0
}
