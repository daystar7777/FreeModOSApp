//! RogueCrypt — Pure `no_std + alloc` deterministic JSON persistence for active runs
//! (`/home/.appdata/roguecrypt/save.rogue.json`) and Top-5 Hall of Fame
//! (`/home/.appdata/roguecrypt/runs.json`) via `studio_io::FsBackend`.

use alloc::{format, string::String, vec, vec::Vec};
use studio_io::FsBackend;

use crate::game::GameDoc;
use crate::model::{
    Chest, Enemy, EnemyKind, GroundItem, HallEntry, Hero, Item, ItemKind, LogKind, RunOutcome,
    Tile, Xorshift32, HALL_PATH, MAP_LEN, MAX_DEPTH, MAX_HALL, SAVE_PATH,
};

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push(' '),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

pub fn serialize_save_json(doc: &GameDoc) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str(&format!("  \"version\": 1,\n"));
    out.push_str(&format!("  \"seed\": {},\n", doc.seed));
    out.push_str(&format!("  \"depth\": {},\n", doc.depth));
    out.push_str(&format!("  \"turn\": {},\n", doc.turn));
    out.push_str(&format!("  \"score\": {},\n", doc.score));
    out.push_str(&format!("  \"kills\": {},\n", doc.kills));
    out.push_str(&format!("  \"outcome\": {},\n", doc.outcome as u8));
    out.push_str(&format!("  \"rng\": {},\n", doc.rng.raw_state()));
    out.push_str(&format!("  \"next_enemy_id\": {},\n", doc.next_enemy_id));
    out.push_str(&format!(
        "  \"stairs\": [{}, {}],\n",
        doc.stairs_pos.0, doc.stairs_pos.1
    ));

    // Hero block
    let h = &doc.hero;
    out.push_str(&format!(
        "  \"hero\": {{\"x\":{},\"y\":{},\"fdx\":{},\"fdy\":{},\"hp\":{},\"mhp\":{},\"mp\":{},\"mmp\":{},\"xp\":{},\"xpn\":{},\"lv\":{},\"atk\":{},\"def\":{},\"gold\":{},\"shd\":{},\"pot\":{},\"scr\":{},\"wpn_n\":\"{}\",\"wpn_p\":{},\"arm_n\":\"{}\",\"arm_p\":{}}},\n",
        h.x, h.y, h.facing_dx, h.facing_dy, h.hp, h.max_hp, h.mp, h.max_mp, h.xp, h.xp_next,
        h.level, h.base_atk, h.base_def, h.gold, h.shield_turns, h.potions, h.scrolls,
        escape_json(&h.weapon.name), h.weapon.power, escape_json(&h.armor.name), h.armor.power
    ));

    // Bag
    out.push_str("  \"bag\": [");
    for (i, it) in h.bag.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"k\":{},\"n\":\"{}\",\"p\":{}}}",
            it.kind as u8,
            escape_json(&it.name),
            it.power
        ));
    }
    out.push_str("],\n");

    // Compact hex tiles (2 hex chars per tile = 1408 chars) & explored bitmap (1 hex char per 4 tiles = 176 chars)
    out.push_str("  \"tiles_hex\": \"");
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &t in &doc.tiles {
        let b = t as u8;
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xF) as usize] as char);
    }
    out.push_str("\",\n  \"exp_hex\": \"");
    let mut chunk_idx = 0;
    while chunk_idx < MAP_LEN {
        let mut nib = 0u8;
        for bit in 0..4 {
            if chunk_idx + bit < MAP_LEN && doc.explored[chunk_idx + bit] {
                nib |= 1 << bit;
            }
        }
        out.push(HEX[nib as usize] as char);
        chunk_idx += 4;
    }
    out.push_str("\",\n");

    // Enemies
    out.push_str("  \"enemies\": [");
    for (i, e) in doc.enemies.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"id\":{},\"k\":{},\"x\":{},\"y\":{},\"hp\":{},\"mhp\":{},\"atk\":{},\"def\":{},\"xp\":{},\"al\":{},\"lx\":{},\"ly\":{},\"bc\":{}}}",
            e.id, e.kind as u8, e.x, e.y, e.hp, e.max_hp, e.atk, e.def, e.xp_value,
            if e.alerted { 1 } else { 0 }, e.last_seen_x, e.last_seen_y, e.boss_charge
        ));
    }
    out.push_str("],\n");

    // Chests
    out.push_str("  \"chests\": [");
    for (i, c) in doc.chests.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"x\":{},\"y\":{},\"op\":{},\"g\":{},\"lk\":{},\"ln\":\"{}\",\"lp\":{}}}",
            c.x,
            c.y,
            if c.opened { 1 } else { 0 },
            c.gold,
            c.loot.kind as u8,
            escape_json(&c.loot.name),
            c.loot.power
        ));
    }
    out.push_str("],\n");

    // Ground items
    out.push_str("  \"items\": [");
    for (i, gi) in doc.items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"x\":{},\"y\":{},\"k\":{},\"n\":\"{}\",\"p\":{}}}",
            gi.x,
            gi.y,
            gi.item.kind as u8,
            escape_json(&gi.item.name),
            gi.item.power
        ));
    }
    out.push_str("]\n}\n");
    out
}

pub fn deserialize_save_json(doc: &mut GameDoc, json: &str) -> Result<(), String> {
    let seed = find_u32(json, "\"seed\"").ok_or_else(|| String::from("Missing seed"))?;
    let depth = find_u32(json, "\"depth\"").ok_or_else(|| String::from("Missing depth"))? as u8;
    let turn = find_u32(json, "\"turn\"").unwrap_or(0);
    let score = find_i32(json, "\"score\"").unwrap_or(0);
    let kills = find_u32(json, "\"kills\"").unwrap_or(0);
    let outcome = RunOutcome::from_u8(find_u32(json, "\"outcome\"").unwrap_or(0) as u8);
    let rng_state = find_u32(json, "\"rng\"").unwrap_or(seed.max(1));
    let next_enemy_id = find_u32(json, "\"next_enemy_id\"").unwrap_or(100);

    let stairs_arr = find_bracket_slice(json, "\"stairs\"", '[', ']')
        .ok_or_else(|| String::from("Missing stairs"))?;
    let stair_nums = parse_i32_list(stairs_arr);
    if stair_nums.len() < 2 {
        return Err(String::from("Invalid stairs"));
    }

    let hero_obj = find_bracket_slice(json, "\"hero\"", '{', '}')
        .ok_or_else(|| String::from("Missing hero"))?;
    let mut hero = Hero::new(
        find_i32(hero_obj, "\"x\"").unwrap_or(7),
        find_i32(hero_obj, "\"y\"").unwrap_or(10),
    );
    hero.facing_dx = find_i32(hero_obj, "\"fdx\"").unwrap_or(1);
    hero.facing_dy = find_i32(hero_obj, "\"fdy\"").unwrap_or(0);
    hero.hp = find_i32(hero_obj, "\"hp\"").unwrap_or(36);
    hero.max_hp = find_i32(hero_obj, "\"mhp\"").unwrap_or(36).max(1);
    hero.mp = find_i32(hero_obj, "\"mp\"").unwrap_or(16);
    hero.max_mp = find_i32(hero_obj, "\"mmp\"").unwrap_or(16).max(1);
    hero.xp = find_i32(hero_obj, "\"xp\"").unwrap_or(0);
    hero.xp_next = find_i32(hero_obj, "\"xpn\"").unwrap_or(25).max(1);
    hero.level = find_i32(hero_obj, "\"lv\"").unwrap_or(1).max(1);
    hero.base_atk = find_i32(hero_obj, "\"atk\"").unwrap_or(5);
    hero.base_def = find_i32(hero_obj, "\"def\"").unwrap_or(2);
    hero.gold = find_i32(hero_obj, "\"gold\"").unwrap_or(0);
    hero.shield_turns = find_i32(hero_obj, "\"shd\"").unwrap_or(0);
    hero.potions = find_i32(hero_obj, "\"pot\"").unwrap_or(0);
    hero.scrolls = find_i32(hero_obj, "\"scr\"").unwrap_or(0);
    hero.weapon = Item::weapon(
        &find_str(hero_obj, "\"wpn_n\"").unwrap_or_else(|| String::from("Iron Blade")),
        find_i32(hero_obj, "\"wpn_p\"").unwrap_or(2),
    );
    hero.armor = Item::armor(
        &find_str(hero_obj, "\"arm_n\"").unwrap_or_else(|| String::from("Chain Vest")),
        find_i32(hero_obj, "\"arm_p\"").unwrap_or(1),
    );

    if let Some(bag_arr) = find_bracket_slice(json, "\"bag\"", '[', ']') {
        for obj in split_json_objects(bag_arr) {
            let kind = ItemKind::from_u8(find_u32(obj, "\"k\"").unwrap_or(0) as u8);
            let name = find_str(obj, "\"n\"").unwrap_or_else(|| String::from("Item"));
            let power = find_i32(obj, "\"p\"").unwrap_or(1);
            hero.bag.push(Item { kind, name, power });
        }
    }

    let tiles_hex = find_str(json, "\"tiles_hex\"")
        .ok_or_else(|| String::from("Missing tiles_hex"))?;
    if tiles_hex.len() < MAP_LEN * 2 {
        return Err(String::from("Truncated tiles_hex"));
    }
    let mut tiles = vec![Tile::Void; MAP_LEN];
    let tb = tiles_hex.as_bytes();
    for i in 0..MAP_LEN {
        let hi = hex_val(tb[i * 2]).ok_or_else(|| String::from("Invalid tile hex"))?;
        let lo = hex_val(tb[i * 2 + 1]).ok_or_else(|| String::from("Invalid tile hex"))?;
        tiles[i] = Tile::from_u8((hi << 4) | lo);
    }

    let mut explored = vec![false; MAP_LEN];
    if let Some(exp_hex) = find_str(json, "\"exp_hex\"") {
        for (ci, &b) in exp_hex.as_bytes().iter().enumerate() {
            if let Some(nib) = hex_val(b) {
                for bit in 0..4 {
                    let idx = ci * 4 + bit;
                    if idx < MAP_LEN && (nib & (1 << bit)) != 0 {
                        explored[idx] = true;
                    }
                }
            }
        }
    }

    let mut enemies = Vec::new();
    if let Some(e_arr) = find_bracket_slice(json, "\"enemies\"", '[', ']') {
        for obj in split_json_objects(e_arr) {
            enemies.push(Enemy {
                id: find_u32(obj, "\"id\"").unwrap_or(1),
                kind: EnemyKind::from_u8(find_u32(obj, "\"k\"").unwrap_or(0) as u8),
                x: find_i32(obj, "\"x\"").unwrap_or(1),
                y: find_i32(obj, "\"y\"").unwrap_or(1),
                hp: find_i32(obj, "\"hp\"").unwrap_or(10),
                max_hp: find_i32(obj, "\"mhp\"").unwrap_or(10).max(1),
                atk: find_i32(obj, "\"atk\"").unwrap_or(5),
                def: find_i32(obj, "\"def\"").unwrap_or(1),
                xp_value: find_i32(obj, "\"xp\"").unwrap_or(10),
                alerted: find_u32(obj, "\"al\"").unwrap_or(0) != 0,
                last_seen_x: find_i32(obj, "\"lx\"").unwrap_or(1),
                last_seen_y: find_i32(obj, "\"ly\"").unwrap_or(1),
                boss_charge: find_u32(obj, "\"bc\"").unwrap_or(0) as u8,
            });
        }
    }

    let mut chests = Vec::new();
    if let Some(c_arr) = find_bracket_slice(json, "\"chests\"", '[', ']') {
        for obj in split_json_objects(c_arr) {
            chests.push(Chest {
                x: find_i32(obj, "\"x\"").unwrap_or(1),
                y: find_i32(obj, "\"y\"").unwrap_or(1),
                opened: find_u32(obj, "\"op\"").unwrap_or(0) != 0,
                gold: find_i32(obj, "\"g\"").unwrap_or(20),
                loot: Item {
                    kind: ItemKind::from_u8(find_u32(obj, "\"lk\"").unwrap_or(0) as u8),
                    name: find_str(obj, "\"ln\"").unwrap_or_else(|| String::from("Loot")),
                    power: find_i32(obj, "\"lp\"").unwrap_or(1),
                },
            });
        }
    }

    let mut items = Vec::new();
    if let Some(i_arr) = find_bracket_slice(json, "\"items\"", '[', ']') {
        for obj in split_json_objects(i_arr) {
            items.push(GroundItem {
                x: find_i32(obj, "\"x\"").unwrap_or(1),
                y: find_i32(obj, "\"y\"").unwrap_or(1),
                item: Item {
                    kind: ItemKind::from_u8(find_u32(obj, "\"k\"").unwrap_or(0) as u8),
                    name: find_str(obj, "\"n\"").unwrap_or_else(|| String::from("Item")),
                    power: find_i32(obj, "\"p\"").unwrap_or(1),
                },
            });
        }
    }

    doc.seed = seed.max(1);
    doc.seed_input = format!("{}", doc.seed);
    doc.depth = depth.clamp(1, MAX_DEPTH);
    doc.turn = turn;
    doc.score = score;
    doc.kills = kills;
    doc.outcome = outcome;
    doc.rng = Xorshift32::from_raw(rng_state);
    doc.next_enemy_id = next_enemy_id;
    doc.stairs_pos = (stair_nums[0], stair_nums[1]);
    doc.hero = hero;
    doc.tiles = tiles;
    doc.explored = explored;
    doc.enemies = enemies;
    doc.chests = chests;
    doc.items = items;
    doc.fx.clear();
    doc.hall_recorded = outcome != RunOutcome::Active;
    doc.recompute_fov();
    doc.refresh_selected_target();
    doc.push_log(
        LogKind::Info,
        &format!("Loaded saved run (Seed {}, Depth {}, Turn {}).", doc.seed, doc.depth, doc.turn),
    );
    doc.status = format!("Loaded Depth {} Turn {}", doc.depth, doc.turn);
    Ok(())
}

pub fn serialize_hall_json(hall: &[HallEntry]) -> String {
    let mut out = String::from("{\n  \"runs\": [\n");
    for (i, e) in hall.iter().take(MAX_HALL).enumerate() {
        let comma = if i + 1 < hall.len().min(MAX_HALL) { "," } else { "" };
        out.push_str(&format!(
            "    {{\"seed\":{},\"depth\":{},\"level\":{},\"turns\":{},\"gold\":{},\"score\":{},\"victory\":{}}}{}\n",
            e.seed,
            e.depth,
            e.level,
            e.turns,
            e.gold,
            e.score,
            if e.victory { 1 } else { 0 },
            comma
        ));
    }
    out.push_str("  ]\n}\n");
    out
}

pub fn deserialize_hall_json(json: &str) -> Vec<HallEntry> {
    let mut out = Vec::new();
    if let Some(arr) = find_bracket_slice(json, "\"runs\"", '[', ']') {
        for obj in split_json_objects(arr) {
            if let Some(seed) = find_u32(obj, "\"seed\"") {
                out.push(HallEntry {
                    seed,
                    depth: find_u32(obj, "\"depth\"").unwrap_or(1) as u8,
                    level: find_i32(obj, "\"level\"").unwrap_or(1),
                    turns: find_u32(obj, "\"turns\"").unwrap_or(0),
                    gold: find_i32(obj, "\"gold\"").unwrap_or(0),
                    score: find_i32(obj, "\"score\"").unwrap_or(0),
                    victory: find_u32(obj, "\"victory\"").unwrap_or(0) != 0,
                });
            }
        }
    }
    out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| b.depth.cmp(&a.depth)));
    out.truncate(MAX_HALL);
    out
}

pub fn save_game(doc: &mut GameDoc, fs: &mut dyn FsBackend) -> Result<(), String> {
    let payload = serialize_save_json(doc);
    fs.write_file(SAVE_PATH, payload.as_bytes())?;
    let _ = save_hall(&doc.hall, fs);
    let msg = format!("Saved run (Seed {}, Depth {}, Turn {})", doc.seed, doc.depth, doc.turn);
    doc.push_log(LogKind::Info, &msg);
    doc.status = msg;
    Ok(())
}

pub fn load_game(doc: &mut GameDoc, fs: &dyn FsBackend) -> Result<(), String> {
    let bytes = fs.read_file(SAVE_PATH, 128 * 1024)?;
    let text = core::str::from_utf8(&bytes).map_err(|_| String::from("Invalid UTF-8 in save"))?;
    deserialize_save_json(doc, text)
}

pub fn save_hall(hall: &[HallEntry], fs: &mut dyn FsBackend) -> Result<(), String> {
    let payload = serialize_hall_json(hall);
    fs.write_file(HALL_PATH, payload.as_bytes())
}

pub fn load_hall(doc: &mut GameDoc, fs: &dyn FsBackend) {
    if let Ok(bytes) = fs.read_file(HALL_PATH, 16 * 1024) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            doc.hall = deserialize_hall_json(text);
        }
    }
}

// ============================================================================
// Lightweight zero-panic JSON field extractors
// ============================================================================

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(10 + b - b'a'),
        b'A'..=b'F' => Some(10 + b - b'A'),
        _ => None,
    }
}

fn after_key<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let pos = s.find(key)?;
    let rest = &s[pos + key.len()..];
    let colon = rest.find(':')?;
    Some(rest[colon + 1..].trim_start())
}

fn find_i32(s: &str, key: &str) -> Option<i32> {
    let rest = after_key(s, key)?;
    let mut end = 0usize;
    for (i, b) in rest.bytes().enumerate() {
        if (i == 0 && b == b'-') || b.is_ascii_digit() {
            end = i + 1;
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    rest[..end].parse::<i32>().ok()
}

fn find_u32(s: &str, key: &str) -> Option<u32> {
    let rest = after_key(s, key)?;
    let mut end = 0usize;
    for (i, b) in rest.bytes().enumerate() {
        if b.is_ascii_digit() {
            end = i + 1;
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    rest[..end].parse::<u32>().ok()
}

fn find_str(s: &str, key: &str) -> Option<String> {
    let rest = after_key(s, key)?;
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => break,
            },
            c => out.push(c),
        }
    }
    None
}

fn find_bracket_slice<'a>(s: &'a str, key: &str, open: char, close: char) -> Option<&'a str> {
    let rest = after_key(s, key)?;
    if !rest.starts_with(open) {
        return None;
    }
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escaped = false;
    for (i, ch) in rest.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
        } else if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 {
                return Some(&rest[..=i]);
            }
        }
    }
    None
}

fn split_json_objects(arr: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = None;
    let mut in_str = false;
    let mut escaped = false;
    for (i, ch) in arr.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
        } else if ch == '{' {
            if depth == 0 {
                start = Some(i);
            }
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth == 0 {
                if let Some(st) = start.take() {
                    out.push(&arr[st..=i]);
                }
            }
        }
    }
    out
}

fn parse_i32_list(arr: &str) -> Vec<i32> {
    let inner = arr.trim_start_matches('[').trim_end_matches(']');
    inner
        .split(',')
        .filter_map(|p| p.trim().parse::<i32>().ok())
        .collect()
}
