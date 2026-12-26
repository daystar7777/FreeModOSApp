//! TileForge — Real industry game level format codecs (100% `no_std + alloc`, zero floats):
//! - Tiled `.tmx` XML 1.10 Export & Import (verified round-trip via `studio_io::parse_xml`)
//! - LDtk 1.5.3 `.ldtk` JSON Export (`__header__`, `defs`, `levels`, `layerInstances`, `intGridCsv`, `gridTiles`, `entityInstances`)
//! - Native lossless `.tileforge.json` project Save & Load

use alloc::{format, string::String, vec, vec::Vec};
use studio_io::{parse_xml, XmlWriter};

use crate::model::{
    Entity, EntityKind, MapData, LAYER_COLLISION, LAYER_COUNT, LAYER_ENTITIES, LAYER_GROUND,
    LAYER_WALLS, MAX_MAP_H, MAX_MAP_W, MIN_MAP_H, MIN_MAP_W, TILE_COUNT, TILE_SIZE,
    TILESET_PNG_COLS, TILESET_PNG_ROWS,
};

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// Parse an unsigned integer from an XML/JSON numeric string, tolerating decimal suffix (e.g. `"48.0"`)
/// without using any floating-point arithmetic.
fn parse_u32_int_prefix(s: &str) -> Option<u32> {
    let t = s.trim();
    let head = match t.find('.') {
        Some(idx) => &t[..idx],
        None => t,
    };
    let head = head.strip_prefix('+').unwrap_or(head);
    if head.starts_with('-') {
        return Some(0);
    }
    head.parse::<u32>().ok()
}

// ============================================================================
// 1. Tiled `.tmx` XML Export & Import
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TmxImportResult {
    pub map: MapData,
    pub layer_visible: [bool; LAYER_COUNT],
}

fn format_csv_grid(w: u32, h: u32, cells: &[u8]) -> String {
    let mut out = String::with_capacity((w as usize) * (h as usize) * 3 + (h as usize) * 2);
    out.push('\n');
    for y in 0..h {
        for x in 0..w {
            let v = cells[(y as usize) * (w as usize) + (x as usize)];
            out.push_str(&format!("{v}"));
            let is_last = y + 1 == h && x + 1 == w;
            if !is_last {
                out.push(',');
            }
        }
        out.push('\n');
    }
    out
}

/// Export `MapData` as a 100% standards-compliant Tiled 1.10 `.tmx` XML document.
pub fn export_tmx(map: &MapData, layer_visible: [bool; LAYER_COUNT]) -> String {
    let w_s = format!("{}", map.width);
    let h_s = format!("{}", map.height);
    let ts_s = format!("{}", TILE_SIZE);
    let tcnt_s = format!("{}", TILE_COUNT);
    let cols_s = format!("{}", TILESET_PNG_COLS);
    let img_w_s = format!("{}", TILESET_PNG_COLS * TILE_SIZE);
    let img_h_s = format!("{}", TILESET_PNG_ROWS * TILE_SIZE);
    let next_obj_s = format!("{}", map.next_entity_id.max(1));

    let mut w = XmlWriter::with_decl();
    w.open(
        "map",
        &[
            ("version", "1.10"),
            ("tiledversion", "1.10.2"),
            ("orientation", "orthogonal"),
            ("renderorder", "right-down"),
            ("width", &w_s),
            ("height", &h_s),
            ("tilewidth", &ts_s),
            ("tileheight", &ts_s),
            ("infinite", "0"),
            ("nextlayerid", "5"),
            ("nextobjectid", &next_obj_s),
        ],
    );
    w.raw("\n ");
    w.open(
        "tileset",
        &[
            ("firstgid", "1"),
            ("name", "TileForge24"),
            ("tilewidth", &ts_s),
            ("tileheight", &ts_s),
            ("tilecount", &tcnt_s),
            ("columns", &cols_s),
        ],
    );
    w.raw("\n  ");
    w.empty(
        "image",
        &[
            ("source", "tileset.png"),
            ("width", &img_w_s),
            ("height", &img_h_s),
        ],
    );
    w.raw("\n ");
    w.close("tileset");

    let tile_layers: [(u32, &str, bool, &[u8]); 3] = [
        (1, "Ground", layer_visible[LAYER_GROUND], &map.ground),
        (2, "Walls/Decor", layer_visible[LAYER_WALLS], &map.walls),
        (3, "Collision", layer_visible[LAYER_COLLISION], &map.collision),
    ];
    for (lid, name, vis, data) in tile_layers {
        let id_s = format!("{lid}");
        let vis_s = if vis { "1" } else { "0" };
        w.raw("\n ");
        w.open(
            "layer",
            &[
                ("id", &id_s),
                ("name", name),
                ("width", &w_s),
                ("height", &h_s),
                ("visible", vis_s),
            ],
        );
        w.raw("\n  ");
        w.open("data", &[("encoding", "csv")]);
        w.text(&format_csv_grid(map.width, map.height, data));
        w.raw("  ");
        w.close("data");
        w.raw("\n ");
        w.close("layer");
    }

    let ent_vis = if layer_visible[LAYER_ENTITIES] { "1" } else { "0" };
    w.raw("\n ");
    w.open(
        "objectgroup",
        &[("id", "4"), ("name", "Entities"), ("visible", ent_vis)],
    );
    for ent in &map.entities {
        let oid = format!("{}", ent.id);
        let px = format!("{}", ent.x * TILE_SIZE);
        let py = format!("{}", ent.y * TILE_SIZE);
        w.raw("\n  ");
        w.empty(
            "object",
            &[
                ("id", &oid),
                ("name", &ent.name),
                ("type", ent.kind.type_name()),
                ("x", &px),
                ("y", &py),
                ("width", &ts_s),
                ("height", &ts_s),
            ],
        );
    }
    w.raw("\n ");
    w.close("objectgroup");
    w.raw("\n");
    w.close("map");
    w.raw("\n");
    w.finish()
}

/// Import a Tiled `.tmx` XML document using `studio_io::parse_xml`.
pub fn import_tmx(xml_str: &str) -> Result<TmxImportResult, String> {
    let root = parse_xml(xml_str)?;
    if root.local() != "map" {
        return Err(String::from("TMX root element is not <map>"));
    }
    let raw_w = root
        .attr("width")
        .and_then(parse_u32_int_prefix)
        .ok_or_else(|| String::from("TMX missing map width"))?;
    let raw_h = root
        .attr("height")
        .and_then(parse_u32_int_prefix)
        .ok_or_else(|| String::from("TMX missing map height"))?;
    if raw_w < MIN_MAP_W || raw_h < MIN_MAP_H || raw_w > MAX_MAP_W || raw_h > MAX_MAP_H {
        return Err(format!("TMX size {}x{} out of supported 4..64 range", raw_w, raw_h));
    }
    let tile_w = root
        .attr("tilewidth")
        .and_then(parse_u32_int_prefix)
        .unwrap_or(TILE_SIZE)
        .max(1);
    let tile_h = root
        .attr("tileheight")
        .and_then(parse_u32_int_prefix)
        .unwrap_or(TILE_SIZE)
        .max(1);
    let firstgid = root
        .child("tileset")
        .and_then(|ts| ts.attr("firstgid"))
        .and_then(parse_u32_int_prefix)
        .unwrap_or(1)
        .max(1);

    let mut map = MapData::new(raw_w, raw_h, 0);
    let mut layer_visible = [true, true, false, true];
    let mut unnamed_idx = 0usize;

    for layer_el in root.children_named("layer") {
        let name = layer_el.attr("name").unwrap_or("");
        let vis = layer_el.attr("visible").map(|v| v != "0").unwrap_or(true);
        let target_layer = if name.eq_ignore_ascii_case("ground")
            || name.eq_ignore_ascii_case("terrain")
            || name.eq_ignore_ascii_case("floor")
        {
            LAYER_GROUND
        } else if name.eq_ignore_ascii_case("walls/decor")
            || name.eq_ignore_ascii_case("walls")
            || name.eq_ignore_ascii_case("decor")
            || name.eq_ignore_ascii_case("objects")
        {
            LAYER_WALLS
        } else if name.eq_ignore_ascii_case("collision") || name.eq_ignore_ascii_case("solid") {
            LAYER_COLLISION
        } else {
            let pick = unnamed_idx.min(LAYER_COLLISION);
            unnamed_idx += 1;
            pick
        };
        layer_visible[target_layer] = vis;

        if let Some(data_el) = layer_el.child("data") {
            let enc = data_el.attr("encoding").unwrap_or("csv");
            if !enc.eq_ignore_ascii_case("csv") {
                return Err(format!("TMX unsupported data encoding '{enc}' (expected csv)"));
            }
            let csv = data_el.text_content();
            let total = (raw_w as usize) * (raw_h as usize);
            let mut idx = 0usize;
            for tok in csv.split(',') {
                if idx >= total {
                    break;
                }
                let trimmed = tok.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let raw_gid = trimmed.parse::<u32>().unwrap_or(0) & 0x1FFF_FFFF;
                let x = (idx as u32) % raw_w;
                let y = (idx as u32) / raw_w;
                if target_layer == LAYER_COLLISION {
                    map.set_collision(x, y, raw_gid > 0);
                } else if raw_gid == 0 {
                    map.set_layer_cell(target_layer, x, y, 0);
                } else {
                    let local_id = raw_gid.saturating_sub(firstgid) + 1;
                    let clamped = local_id.min(TILE_COUNT as u32) as u8;
                    map.set_layer_cell(target_layer, x, y, clamped);
                }
                idx += 1;
            }
        }
    }

    let mut max_id = 0u32;
    for og in root.children_named("objectgroup") {
        layer_visible[LAYER_ENTITIES] = og.attr("visible").map(|v| v != "0").unwrap_or(true);
        for obj in og.children_named("object") {
            let oid = obj
                .attr("id")
                .and_then(parse_u32_int_prefix)
                .unwrap_or_else(|| max_id + 1);
            max_id = max_id.max(oid);
            let name = obj.attr("name").unwrap_or("");
            let kind_str = obj
                .attr("type")
                .or_else(|| obj.attr("class"))
                .unwrap_or(name);
            let kind = EntityKind::parse_kind(kind_str);
            let px = obj.attr("x").and_then(parse_u32_int_prefix).unwrap_or(0);
            let py = obj.attr("y").and_then(parse_u32_int_prefix).unwrap_or(0);
            let tx = (px / tile_w).min(raw_w - 1);
            let ty = (py / tile_h).min(raw_h - 1);
            let final_name = if name.is_empty() {
                String::from(kind.default_label())
            } else {
                String::from(name)
            };
            map.entities.push(Entity {
                id: oid,
                kind,
                x: tx,
                y: ty,
                name: final_name,
            });
        }
    }
    map.next_entity_id = max_id.saturating_add(1).max(1);

    Ok(TmxImportResult { map, layer_visible })
}

// ============================================================================
// 2. LDtk-Compatible `.ldtk` JSON Export
// ============================================================================

/// Export `MapData` as an LDtk 1.5.3-compatible `.ldtk` JSON project with
/// `__header__`, `defs`, `levels`, `layerInstances`, `intGridCsv`, `gridTiles`, and `entityInstances`.
pub fn export_ldtk_json(map: &MapData, layer_visible: [bool; LAYER_COUNT]) -> String {
    let px_w = map.width * TILE_SIZE;
    let px_h = map.height * TILE_SIZE;
    let ts_w = TILESET_PNG_COLS * TILE_SIZE;
    let ts_h = TILESET_PNG_ROWS * TILE_SIZE;
    let mut out = String::with_capacity(4096 + (map.width * map.height) as usize * 32);

    out.push_str("{\n");
    out.push_str("  \"__header__\": {\n");
    out.push_str("    \"fileType\": \"LDtk Project JSON\",\n");
    out.push_str("    \"app\": \"TileForge\",\n");
    out.push_str("    \"doc\": \"https://ldtk.io/json\",\n");
    out.push_str("    \"schema\": \"https://ldtk.io/files/JSON_SCHEMA.json\",\n");
    out.push_str("    \"appAuthor\": \"FreeModOS Studio\",\n");
    out.push_str("    \"appVersion\": \"0.1.0\",\n");
    out.push_str("    \"url\": \"https://ldtk.io\"\n");
    out.push_str("  },\n");
    out.push_str("  \"jsonVersion\": \"1.5.3\",\n");
    out.push_str(&format!("  \"worldGridWidth\": {px_w},\n"));
    out.push_str(&format!("  \"worldGridHeight\": {px_h},\n"));
    out.push_str(&format!("  \"defaultGridSize\": {},\n", TILE_SIZE));
    out.push_str("  \"bgColor\": \"#12161F\",\n");

    // defs
    out.push_str("  \"defs\": {\n");
    out.push_str("    \"layers\": [\n");
    out.push_str(&format!(
        "      {{ \"__type\": \"Entities\", \"identifier\": \"Entities\", \"type\": \"Entities\", \"uid\": 4, \"gridSize\": {} }},\n",
        TILE_SIZE
    ));
    out.push_str(&format!(
        "      {{ \"__type\": \"IntGrid\", \"identifier\": \"Collision\", \"type\": \"IntGrid\", \"uid\": 3, \"gridSize\": {}, \"intGridValues\": [{{ \"value\": 1, \"identifier\": \"Solid\", \"color\": \"#EF4444\" }}] }},\n",
        TILE_SIZE
    ));
    out.push_str(&format!(
        "      {{ \"__type\": \"Tiles\", \"identifier\": \"Walls_Decor\", \"type\": \"Tiles\", \"uid\": 2, \"gridSize\": {}, \"tilesetDefUid\": 100 }},\n",
        TILE_SIZE
    ));
    out.push_str(&format!(
        "      {{ \"__type\": \"Tiles\", \"identifier\": \"Ground\", \"type\": \"Tiles\", \"uid\": 1, \"gridSize\": {}, \"tilesetDefUid\": 100 }}\n",
        TILE_SIZE
    ));
    out.push_str("    ],\n");

    out.push_str("    \"entities\": [\n");
    for (i, kind) in EntityKind::ALL.iter().copied().enumerate() {
        let comma = if i + 1 < EntityKind::ALL.len() { "," } else { "" };
        out.push_str(&format!(
            "      {{ \"identifier\": \"{}\", \"uid\": {}, \"width\": {}, \"height\": {}, \"color\": \"#{:06X}\" }}{comma}\n",
            kind.type_name(),
            200 + i,
            TILE_SIZE,
            TILE_SIZE,
            kind.color_rgb()
        ));
    }
    out.push_str("    ],\n");

    out.push_str("    \"tilesets\": [\n");
    out.push_str(&format!(
        "      {{ \"__cWid\": {}, \"__cHei\": {}, \"identifier\": \"TileForge24\", \"uid\": 100, \"relPath\": \"tileset.png\", \"pxWid\": {ts_w}, \"pxHei\": {ts_h}, \"tileGridSize\": {}, \"spacing\": 0, \"padding\": 0 }}\n",
        TILESET_PNG_COLS, TILESET_PNG_ROWS, TILE_SIZE
    ));
    out.push_str("    ]\n");
    out.push_str("  },\n");

    // levels
    out.push_str("  \"levels\": [\n");
    out.push_str("    {\n");
    out.push_str("      \"identifier\": \"Level_0\",\n");
    out.push_str("      \"iid\": \"tileforge-level-0\",\n");
    out.push_str("      \"uid\": 0,\n");
    out.push_str("      \"worldX\": 0,\n");
    out.push_str("      \"worldY\": 0,\n");
    out.push_str(&format!("      \"pxWid\": {px_w},\n"));
    out.push_str(&format!("      \"pxHei\": {px_h},\n"));
    out.push_str("      \"layerInstances\": [\n");

    // Layer 1: Entities
    out.push_str("        {\n");
    out.push_str("          \"__identifier\": \"Entities\",\n");
    out.push_str("          \"__type\": \"Entities\",\n");
    out.push_str(&format!("          \"__cWid\": {},\n", map.width));
    out.push_str(&format!("          \"__cHei\": {},\n", map.height));
    out.push_str(&format!("          \"__gridSize\": {},\n", TILE_SIZE));
    out.push_str(&format!("          \"visible\": {},\n", layer_visible[LAYER_ENTITIES]));
    out.push_str("          \"layerDefUid\": 4,\n");
    out.push_str("          \"entityInstances\": [\n");
    for (i, ent) in map.entities.iter().enumerate() {
        let comma = if i + 1 < map.entities.len() { "," } else { "" };
        out.push_str(&format!(
            "            {{ \"__identifier\": \"{}\", \"__grid\": [{}, {}], \"defUid\": {}, \"px\": [{}, {}], \"width\": {}, \"height\": {}, \"fieldInstances\": [{{ \"__identifier\": \"Label\", \"__type\": \"String\", \"__value\": \"{}\" }}] }}{comma}\n",
            ent.kind.type_name(),
            ent.x,
            ent.y,
            200 + ent.kind.index(),
            ent.x * TILE_SIZE,
            ent.y * TILE_SIZE,
            TILE_SIZE,
            TILE_SIZE,
            json_escape(&ent.name)
        ));
    }
    out.push_str("          ]\n");
    out.push_str("        },\n");

    // Layer 2: Collision IntGrid
    out.push_str("        {\n");
    out.push_str("          \"__identifier\": \"Collision\",\n");
    out.push_str("          \"__type\": \"IntGrid\",\n");
    out.push_str(&format!("          \"__cWid\": {},\n", map.width));
    out.push_str(&format!("          \"__cHei\": {},\n", map.height));
    out.push_str(&format!("          \"__gridSize\": {},\n", TILE_SIZE));
    out.push_str(&format!("          \"visible\": {},\n", layer_visible[LAYER_COLLISION]));
    out.push_str("          \"layerDefUid\": 3,\n");
    out.push_str("          \"intGridCsv\": [");
    for (i, &c) in map.collision.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push(if c != 0 { '1' } else { '0' });
    }
    out.push_str("]\n");
    out.push_str("        },\n");

    // Helper for tile layers
    let emit_tile_layer = |out: &mut String, name: &str, uid: u32, vis: bool, cells: &[u8], trailing_comma: bool| {
        out.push_str("        {\n");
        out.push_str(&format!("          \"__identifier\": \"{name}\",\n"));
        out.push_str("          \"__type\": \"Tiles\",\n");
        out.push_str(&format!("          \"__cWid\": {},\n", map.width));
        out.push_str(&format!("          \"__cHei\": {},\n", map.height));
        out.push_str(&format!("          \"__gridSize\": {},\n", TILE_SIZE));
        out.push_str("          \"__tilesetDefUid\": 100,\n");
        out.push_str("          \"__tilesetRelPath\": \"tileset.png\",\n");
        out.push_str(&format!("          \"visible\": {vis},\n"));
        out.push_str(&format!("          \"layerDefUid\": {uid},\n"));
        out.push_str("          \"gridTiles\": [");
        let mut first = true;
        for y in 0..map.height {
            for x in 0..map.width {
                let idx = (y as usize) * (map.width as usize) + (x as usize);
                let tid = cells[idx];
                if tid == 0 {
                    continue;
                }
                let t0 = (tid - 1) as u32;
                let src_x = (t0 % TILESET_PNG_COLS) * TILE_SIZE;
                let src_y = (t0 / TILESET_PNG_COLS) * TILE_SIZE;
                if !first {
                    out.push(',');
                }
                first = false;
                out.push_str(&format!(
                    "\n            {{ \"px\": [{}, {}], \"src\": [{src_x}, {src_y}], \"f\": 0, \"t\": {t0}, \"d\": [{idx}] }}",
                    x * TILE_SIZE,
                    y * TILE_SIZE
                ));
            }
        }
        if !first {
            out.push_str("\n          ");
        }
        out.push_str("]\n");
        if trailing_comma {
            out.push_str("        },\n");
        } else {
            out.push_str("        }\n");
        }
    };

    emit_tile_layer(&mut out, "Walls_Decor", 2, layer_visible[LAYER_WALLS], &map.walls, true);
    emit_tile_layer(&mut out, "Ground", 1, layer_visible[LAYER_GROUND], &map.ground, false);

    out.push_str("      ]\n");
    out.push_str("    }\n");
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

// ============================================================================
// 3. Native `.tileforge.json` Project Codec (Save & Load)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileForgeProject {
    pub map: MapData,
    pub layer_visible: [bool; LAYER_COUNT],
    pub grid_visible: bool,
    pub collision_overlay: bool,
    pub zoom: i32,
}

fn push_u8_array(out: &mut String, data: &[u8]) {
    out.push('[');
    for (i, &v) in data.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("{v}"));
    }
    out.push(']');
}

pub fn export_project_json(proj: &TileForgeProject) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n");
    out.push_str("  \"format\": \"tileforge-v1\",\n");
    out.push_str(&format!("  \"width\": {},\n", proj.map.width));
    out.push_str(&format!("  \"height\": {},\n", proj.map.height));
    out.push_str(&format!("  \"tileSize\": {},\n", TILE_SIZE));
    out.push_str(&format!(
        "  \"layerVisible\": [{},{},{},{}],\n",
        proj.layer_visible[0], proj.layer_visible[1], proj.layer_visible[2], proj.layer_visible[3]
    ));
    out.push_str(&format!("  \"gridVisible\": {},\n", proj.grid_visible));
    out.push_str(&format!("  \"collisionOverlay\": {},\n", proj.collision_overlay));
    out.push_str(&format!("  \"zoom\": {},\n", proj.zoom.clamp(1, 2)));
    out.push_str("  \"ground\": ");
    push_u8_array(&mut out, &proj.map.ground);
    out.push_str(",\n  \"walls\": ");
    push_u8_array(&mut out, &proj.map.walls);
    out.push_str(",\n  \"collision\": ");
    push_u8_array(&mut out, &proj.map.collision);
    out.push_str(",\n  \"entities\": [\n");
    for (i, e) in proj.map.entities.iter().enumerate() {
        let comma = if i + 1 < proj.map.entities.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"id\":{},\"kind\":\"{}\",\"x\":{},\"y\":{},\"name\":\"{}\"}}{comma}\n",
            e.id,
            e.kind.type_name(),
            e.x,
            e.y,
            json_escape(&e.name)
        ));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

// Minimal pure-integer no_std JSON parser (strict depth bound for 64 KiB stack safety)
#[derive(Debug, Clone)]
enum JVal {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
}

impl JVal {
    fn as_obj(&self) -> Option<&[(String, JVal)]> {
        match self {
            JVal::Obj(v) => Some(v),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&JVal> {
        self.as_obj()?.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn as_u32(&self) -> Option<u32> {
        match self {
            JVal::Int(n) if *n >= 0 => Some(*n as u32),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            JVal::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_arr(&self) -> Option<&[JVal]> {
        match self {
            JVal::Arr(a) => Some(a),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self { src: s.as_bytes(), pos: 0 }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.src.len()
            && matches!(self.src[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn parse_val(&mut self, depth: usize) -> Result<JVal, String> {
        if depth > 16 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        if self.pos >= self.src.len() {
            return Err(String::from("JSON unexpected EOF"));
        }
        match self.src[self.pos] {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => self.parse_str().map(JVal::Str),
            b't' => self.expect_lit(b"true").map(|_| JVal::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JVal::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JVal::Null),
            b'-' | b'0'..=b'9' => self.parse_int().map(JVal::Int),
            _ => Err(String::from("JSON unexpected token")),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.src[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(String::from("JSON invalid literal"))
        }
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.src[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let int_end = self.pos;
        // Skip optional decimal/exponent portion without float arithmetic
        if self.pos < self.src.len() && self.src[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let s = core::str::from_utf8(&self.src[start..int_end]).map_err(|_| String::from("UTF-8"))?;
        s.parse::<i64>().map_err(|_| String::from("JSON invalid integer"))
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.pos >= self.src.len() || self.src[self.pos] != b'"' {
            return Err(String::from("JSON expected string"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                if self.pos >= self.src.len() {
                    return Err(String::from("JSON unterminated escape"));
                }
                let esc = self.src[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    _ => out.push(esc as char),
                }
            } else {
                let s = core::str::from_utf8(&self.src[self.pos..])
                    .map_err(|_| String::from("JSON invalid UTF-8"))?;
                let ch = s.chars().next().ok_or_else(|| String::from("JSON EOF"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("JSON unterminated string"))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.pos < self.src.len() && self.src[self.pos] == b']' {
            self.pos += 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            self.skip_ws();
            if self.pos >= self.src.len() {
                return Err(String::from("JSON unterminated array"));
            }
            match self.src[self.pos] {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Ok(JVal::Arr(items));
                }
                _ => return Err(String::from("JSON expected ',' or ']'")),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '{'
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.pos < self.src.len() && self.src[self.pos] == b'}' {
            self.pos += 1;
            return Ok(JVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let key = self.parse_str()?;
            self.skip_ws();
            if self.pos >= self.src.len() || self.src[self.pos] != b':' {
                return Err(String::from("JSON expected ':'"));
            }
            self.pos += 1;
            let val = self.parse_val(depth)?;
            pairs.push((key, val));
            self.skip_ws();
            if self.pos >= self.src.len() {
                return Err(String::from("JSON unterminated object"));
            }
            match self.src[self.pos] {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Ok(JVal::Obj(pairs));
                }
                _ => return Err(String::from("JSON expected ',' or '}'")),
            }
        }
    }
}

/// Validate that a string is syntactically valid JSON (used for LDtk verification in tests).
#[cfg(test)]
pub fn validate_json_syntax(json_str: &str) -> Result<(), String> {
    let mut p = JsonParser::new(json_str);
    let _ = p.parse_val(0)?;
    p.skip_ws();
    if p.pos != p.src.len() {
        return Err(String::from("JSON trailing bytes"));
    }
    Ok(())
}

pub fn import_project_json(json_str: &str) -> Result<TileForgeProject, String> {
    let mut p = JsonParser::new(json_str);
    let root = p.parse_val(0)?;
    let w = root
        .get("width")
        .and_then(JVal::as_u32)
        .ok_or_else(|| String::from("Missing width"))?;
    let h = root
        .get("height")
        .and_then(JVal::as_u32)
        .ok_or_else(|| String::from("Missing height"))?;
    if w < MIN_MAP_W || h < MIN_MAP_H || w > MAX_MAP_W || h > MAX_MAP_H {
        return Err(format!("Unsupported map size {w}x{h}"));
    }

    let expected = (w as usize) * (h as usize);
    let mut map = MapData::new(w, h, 0);

    let read_grid = |key: &str, max_v: u8| -> Vec<u8> {
        let mut out = vec![0u8; expected];
        if let Some(arr) = root.get(key).and_then(JVal::as_arr) {
            for (i, item) in arr.iter().take(expected).enumerate() {
                let v = item.as_u32().unwrap_or(0).min(max_v as u32) as u8;
                out[i] = v;
            }
        }
        out
    };
    map.ground = read_grid("ground", TILE_COUNT as u8);
    map.walls = read_grid("walls", TILE_COUNT as u8);
    map.collision = read_grid("collision", 1);

    let mut max_id = 0u32;
    if let Some(ents) = root.get("entities").and_then(JVal::as_arr) {
        for item in ents {
            let id = item.get("id").and_then(JVal::as_u32).unwrap_or(max_id + 1);
            max_id = max_id.max(id);
            let kind_s = item.get("kind").and_then(JVal::as_str).unwrap_or("Trigger");
            let kind = EntityKind::parse_kind(kind_s);
            let x = item.get("x").and_then(JVal::as_u32).unwrap_or(0).min(w - 1);
            let y = item.get("y").and_then(JVal::as_u32).unwrap_or(0).min(h - 1);
            let name = item
                .get("name")
                .and_then(JVal::as_str)
                .map(String::from)
                .unwrap_or_else(|| String::from(kind.default_label()));
            map.entities.push(Entity { id, kind, x, y, name });
        }
    }
    map.next_entity_id = max_id.saturating_add(1).max(1);

    let mut layer_visible = [true, true, false, true];
    if let Some(lv) = root.get("layerVisible").and_then(JVal::as_arr) {
        for i in 0..LAYER_COUNT.min(lv.len()) {
            if let Some(b) = lv[i].as_bool() {
                layer_visible[i] = b;
            }
        }
    }
    let grid_visible = root
        .get("gridVisible")
        .and_then(JVal::as_bool)
        .unwrap_or(true);
    let collision_overlay = root
        .get("collisionOverlay")
        .and_then(JVal::as_bool)
        .unwrap_or(layer_visible[LAYER_COLLISION]);
    let zoom = root
        .get("zoom")
        .and_then(JVal::as_u32)
        .unwrap_or(1)
        .clamp(1, 2) as i32;

    Ok(TileForgeProject {
        map,
        layer_visible,
        grid_visible,
        collision_overlay,
        zoom,
    })
}
