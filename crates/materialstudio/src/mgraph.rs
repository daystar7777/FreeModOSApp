//! Zero-dependency `no_std + alloc` RFC 8259 JSON serializer and strict recursive-descent parser
//! for MaterialStudio Pro `.mgraph.json` material graphs.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::graph::{GraphEdge, GraphNode, MaterialGraph, NodeKind, NodeParams, MAX_NODES_GRAPH};

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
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
    out.push('"');
    out
}

fn fmt_hex_rgb(c: u32) -> String {
    format!("#{:06X}", c & 0x00FF_FFFF)
}

fn parse_hex_rgb(s: &str) -> Option<u32> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

/// Serialize a `MaterialGraph` to pretty-printed RFC 8259 `.mgraph.json`.
pub fn serialize_mgraph_json(graph: &MaterialGraph) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n");
    out.push_str("  \"format\": \"materialstudio-graph\",\n");
    out.push_str("  \"version\": 1,\n");
    out.push_str(&format!("  \"name\": {},\n", escape_json_str(&graph.name)));
    out.push_str(&format!("  \"preset\": {},\n", escape_json_str(&graph.preset_label)));
    out.push_str(&format!("  \"map_size\": {},\n", graph.map_size));
    out.push_str(&format!("  \"next_node_id\": {},\n", graph.next_node_id));
    out.push_str(&format!("  \"selected_node\": {},\n", graph.selected_node));

    out.push_str("  \"nodes\": [\n");
    for (i, n) in graph.nodes.iter().enumerate() {
        let p = &n.params;
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", n.id));
        out.push_str(&format!("      \"kind\": {},\n", escape_json_str(n.kind.serialize_id())));
        out.push_str(&format!("      \"name\": {},\n", escape_json_str(&n.name)));
        out.push_str(&format!("      \"x\": {},\n", n.x));
        out.push_str(&format!("      \"y\": {},\n", n.y));
        out.push_str("      \"params\": {\n");
        out.push_str(&format!("        \"scale\": {},\n", p.scale));
        out.push_str(&format!("        \"octaves\": {},\n", p.octaves));
        out.push_str(&format!("        \"seed\": {},\n", p.seed));
        out.push_str(&format!("        \"contrast\": {},\n", p.contrast));
        out.push_str(&format!("        \"roughness\": {},\n", p.roughness));
        out.push_str(&format!("        \"metallic\": {},\n", p.metallic));
        out.push_str(&format!("        \"normal_strength\": {},\n", p.normal_strength));
        out.push_str(&format!("        \"mode\": {},\n", p.mode));
        out.push_str(&format!("        \"color_a\": {},\n", escape_json_str(&fmt_hex_rgb(p.color_a))));
        out.push_str(&format!("        \"color_b\": {},\n", escape_json_str(&fmt_hex_rgb(p.color_b))));
        out.push_str(&format!("        \"color_c\": {}\n", escape_json_str(&fmt_hex_rgb(p.color_c))));
        out.push_str("      }\n");
        if i + 1 < graph.nodes.len() {
            out.push_str("    },\n");
        } else {
            out.push_str("    }\n");
        }
    }
    out.push_str("  ],\n");

    out.push_str("  \"edges\": [\n");
    for (i, e) in graph.edges.iter().enumerate() {
        let comma = if i + 1 < graph.edges.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"from_node\": {}, \"from_pin\": {}, \"to_node\": {}, \"to_pin\": {}}}{}\n",
            e.from_node, e.from_pin, e.to_node, e.to_pin, comma
        ));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

// ============================================================================
// Heap-Safe Minimal JSON DOM Parser (`no_std + alloc`)
// ============================================================================

#[derive(Debug, Clone)]
enum JVal {
    Null,
    Bool,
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

    fn as_arr(&self) -> Option<&[JVal]> {
        match self {
            JVal::Arr(v) => Some(v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JVal::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            JVal::Int(n) => Some(*n),
            _ => None,
        }
    }

    fn field(&self, key: &str) -> Option<&JVal> {
        self.as_obj()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
            depth: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self) -> Result<JVal, String> {
        if self.depth > 24 {
            return Err(String::from("JSON nesting too deep"));
        }
        let Some(b) = self.peek() else {
            return Err(String::from("Unexpected EOF in JSON"));
        };
        match b {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => Ok(JVal::Str(self.parse_string()?)),
            b't' => self.expect_lit(b"true", JVal::Bool),
            b'f' => self.expect_lit(b"false", JVal::Bool),
            b'n' => self.expect_lit(b"null", JVal::Null),
            b'-' | b'0'..=b'9' => self.parse_int(),
            _ => Err(format!("Unexpected JSON byte 0x{:02X} at {}", b, self.pos)),
        }
    }

    fn expect_lit(&mut self, lit: &[u8], val: JVal) -> Result<JVal, String> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(String::from("Invalid JSON literal"))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(String::from("Expected '\"'"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err(String::from("Unterminated string escape"));
                }
                let esc = self.bytes[self.pos];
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
                // Safe UTF-8 pass-through for ASCII and multi-byte sequences
                let start = self.pos - 1;
                if b < 0x80 {
                    out.push(b as char);
                } else {
                    let mut end = self.pos;
                    while end < self.bytes.len() && (self.bytes[end] & 0xC0) == 0x80 {
                        end += 1;
                    }
                    let s = core::str::from_utf8(&self.bytes[start..end])
                        .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                    out.push_str(s);
                    self.pos = end;
                }
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_int(&mut self) -> Result<JVal, String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        // Skip optional fractional part if any
        if self.bytes.get(self.pos) == Some(&b'.') {
            let int_end = self.pos;
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            let s = core::str::from_utf8(&self.bytes[start..int_end])
                .map_err(|_| String::from("Invalid number"))?;
            let n = s.parse::<i64>().map_err(|_| String::from("Bad int"))?;
            return Ok(JVal::Int(n));
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("Invalid number"))?;
        let n = s.parse::<i64>().map_err(|_| String::from("Bad int"))?;
        Ok(JVal::Int(n))
    }

    fn parse_arr(&mut self) -> Result<JVal, String> {
        self.skip_ws();
        self.pos += 1; // '['
        self.depth += 1;
        let mut items = Vec::new();
        loop {
            match self.peek() {
                Some(b']') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JVal::Arr(items));
                }
                Some(_) => {
                    items.push(self.parse_val()?);
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            self.depth -= 1;
                            return Ok(JVal::Arr(items));
                        }
                        _ => return Err(String::from("Expected ',' or ']' in array")),
                    }
                }
                None => return Err(String::from("Unterminated JSON array")),
            }
        }
    }

    fn parse_obj(&mut self) -> Result<JVal, String> {
        self.skip_ws();
        self.pos += 1; // '{'
        self.depth += 1;
        let mut pairs = Vec::new();
        loop {
            match self.peek() {
                Some(b'}') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JVal::Obj(pairs));
                }
                Some(b'"') => {
                    let key = self.parse_string()?;
                    if self.peek() != Some(b':') {
                        return Err(String::from("Expected ':' in object"));
                    }
                    self.pos += 1;
                    let val = self.parse_val()?;
                    pairs.push((key, val));
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            self.depth -= 1;
                            return Ok(JVal::Obj(pairs));
                        }
                        _ => return Err(String::from("Expected ',' or '}' in object")),
                    }
                }
                _ => return Err(String::from("Expected key or '}' in object")),
            }
        }
    }
}

/// Deserialize a `.mgraph.json` string into a validated `MaterialGraph`.
pub fn parse_mgraph_json(src: &str) -> Result<MaterialGraph, String> {
    let mut parser = JsonParser::new(src);
    let root = parser.parse_val()?;

    let fmt = root
        .field("format")
        .and_then(JVal::as_str)
        .unwrap_or("");
    if fmt != "materialstudio-graph" {
        return Err(String::from("Not a MaterialStudio .mgraph.json file"));
    }

    let name = String::from(root.field("name").and_then(JVal::as_str).unwrap_or("material"));
    let preset_label = String::from(root.field("preset").and_then(JVal::as_str).unwrap_or("Custom"));
    let map_size = match root.field("map_size").and_then(JVal::as_i64).unwrap_or(128) {
        256 => 256,
        _ => 128,
    };

    let nodes_arr = root
        .field("nodes")
        .and_then(JVal::as_arr)
        .ok_or_else(|| String::from("Missing 'nodes' array"))?;

    let mut nodes = Vec::new();
    let mut max_id = 0u32;

    for item in nodes_arr.iter().take(MAX_NODES_GRAPH) {
        let id = item
            .field("id")
            .and_then(JVal::as_i64)
            .ok_or_else(|| String::from("Node missing id"))? as u32;
        let kind_str = item
            .field("kind")
            .and_then(JVal::as_str)
            .ok_or_else(|| String::from("Node missing kind"))?;
        let kind = NodeKind::from_serialize_id(kind_str)
            .ok_or_else(|| format!("Unknown node kind '{}'", kind_str))?;
        let n_name = String::from(
            item.field("name")
                .and_then(JVal::as_str)
                .unwrap_or(kind.short_label()),
        );
        let x = item.field("x").and_then(JVal::as_i64).unwrap_or(16) as i32;
        let y = item.field("y").and_then(JVal::as_i64).unwrap_or(16) as i32;

        let mut params = NodeParams::default_for(kind);
        if let Some(p) = item.field("params") {
            if let Some(v) = p.field("scale").and_then(JVal::as_i64) {
                params.scale = (v as i32).clamp(1, 32);
            }
            if let Some(v) = p.field("octaves").and_then(JVal::as_i64) {
                params.octaves = (v as i32).clamp(1, 6);
            }
            if let Some(v) = p.field("seed").and_then(JVal::as_i64) {
                params.seed = (v as i32).rem_euclid(1000);
            }
            if let Some(v) = p.field("contrast").and_then(JVal::as_i64) {
                params.contrast = (v as i32).clamp(0, 200);
            }
            if let Some(v) = p.field("roughness").and_then(JVal::as_i64) {
                params.roughness = (v as i32).clamp(0, 100);
            }
            if let Some(v) = p.field("metallic").and_then(JVal::as_i64) {
                params.metallic = (v as i32).clamp(0, 100);
            }
            if let Some(v) = p.field("normal_strength").and_then(JVal::as_i64) {
                params.normal_strength = (v as i32).clamp(5, 200);
            }
            if let Some(v) = p.field("mode").and_then(JVal::as_i64) {
                params.mode = (v as u8) % 8;
            }
            if let Some(s) = p.field("color_a").and_then(JVal::as_str).and_then(parse_hex_rgb) {
                params.color_a = s;
            }
            if let Some(s) = p.field("color_b").and_then(JVal::as_str).and_then(parse_hex_rgb) {
                params.color_b = s;
            }
            if let Some(s) = p.field("color_c").and_then(JVal::as_str).and_then(parse_hex_rgb) {
                params.color_c = s;
            }
        }
        max_id = max_id.max(id);
        nodes.push(GraphNode {
            id,
            kind,
            name: n_name,
            x,
            y,
            params,
        });
    }

    if nodes.is_empty() {
        return Err(String::from("Graph contains zero nodes"));
    }

    let next_node_id = (root
        .field("next_node_id")
        .and_then(JVal::as_i64)
        .unwrap_or((max_id + 1) as i64) as u32)
        .max(max_id + 1);
    let selected_node = root
        .field("selected_node")
        .and_then(JVal::as_i64)
        .map(|v| v as u32)
        .filter(|id| nodes.iter().any(|n| n.id == *id))
        .unwrap_or(nodes[0].id);

    let mut graph = MaterialGraph {
        name,
        preset_label,
        map_size,
        next_node_id,
        selected_node,
        nodes,
        edges: Vec::new(),
    };

    if let Some(edges_arr) = root.field("edges").and_then(JVal::as_arr) {
        for item in edges_arr {
            let Some(from_node) = item.field("from_node").and_then(JVal::as_i64) else {
                continue;
            };
            let Some(to_node) = item.field("to_node").and_then(JVal::as_i64) else {
                continue;
            };
            let to_pin = item.field("to_pin").and_then(JVal::as_i64).unwrap_or(0) as u8;
            let _ = graph.connect(from_node as u32, to_node as u32, to_pin);
        }
    }

    let _ = GraphEdge { from_node: 0, from_pin: 0, to_node: 0, to_pin: 0 };
    Ok(graph)
}
