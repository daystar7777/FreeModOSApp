//! DotStudio Pro — Multi-format exporter & lossless `.dot.json` project codec:
//! - Animated GIF89a (`NETSCAPE2.0` looping) via `studio_io::encode_animated_gif`
//! - PNG Spritesheet (horizontal RGBA strip) via `studio_io::encode_png`
//! - Aseprite/Phaser-compatible JSON Sprite Atlas (`atlas.json`)
//! - Lossless RLE-compressed `.dot.json` project save/load (100% `no_std`, zero floats)

use alloc::{format, string::String, vec, vec::Vec};
use studio_io::{encode_animated_gif, encode_png, RgbaImage};

use crate::model::{
    composite_frame, parse_hex_argb, parse_hex_rgb, LayerBuf, LayerMeta, PaletteColor, SpriteFrame,
    GIF_BACKDROP_RGBA, LAYER_COUNT, MAX_CANVAS_DIM, TRANSPARENT,
};

/// Render all frames into a looping Animated GIF89a (`NETSCAPE2.0`).
pub fn render_animated_gif(
    width: u32,
    height: u32,
    frames: &[SpriteFrame],
    layers: &[LayerMeta; LAYER_COUNT],
    loop_forever: bool,
) -> Vec<u8> {
    if frames.is_empty() {
        return Vec::new();
    }
    let rendered: Vec<(RgbaImage, u16)> = frames
        .iter()
        .map(|f| {
            let img = composite_frame(width, height, f, layers, GIF_BACKDROP_RGBA);
            let delay_cs = ((f.duration_ms as u32 + 5) / 10).clamp(2, 500) as u16;
            (img, delay_cs)
        })
        .collect();
    let refs: Vec<(&RgbaImage, u16)> = rendered.iter().map(|(im, d)| (im, *d)).collect();
    encode_animated_gif(&refs, loop_forever)
}

/// Render all frames into a horizontal RGBA PNG spritesheet strip (`(width * N) x height`).
pub fn render_spritesheet_png(
    width: u32,
    height: u32,
    frames: &[SpriteFrame],
    layers: &[LayerMeta; LAYER_COUNT],
) -> Option<(u32, u32, Vec<u8>)> {
    if frames.is_empty() {
        return None;
    }
    let sheet_w = width.checked_mul(frames.len() as u32)?;
    let mut sheet = RgbaImage::new(sheet_w, height, TRANSPARENT)?;
    for (fi, frame) in frames.iter().enumerate() {
        let comp = composite_frame(width, height, frame, layers, TRANSPARENT);
        let x_off = (fi as u32) * width;
        for y in 0..height {
            for x in 0..width {
                sheet.set(x_off + x, y, comp.get(x, y));
            }
        }
    }
    Some((sheet_w, height, encode_png(&sheet)))
}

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

/// Generate an Aseprite / Phaser-compatible JSON Sprite Atlas (`atlas.json`).
pub fn render_atlas_json(
    width: u32,
    height: u32,
    frames: &[SpriteFrame],
    layers: &[LayerMeta; LAYER_COUNT],
    image_name: &str,
) -> String {
    let sheet_w = width.saturating_mul(frames.len() as u32);
    let mut out = String::with_capacity(1024 + frames.len() * 192);
    out.push_str("{\n  \"frames\": {\n");
    for (i, frame) in frames.iter().enumerate() {
        let x = (i as u32) * width;
        let comma = if i + 1 < frames.len() { "," } else { "" };
        out.push_str(&format!(
            "    \"sprite_{i}.png\": {{\n      \"frame\": {{ \"x\": {x}, \"y\": 0, \"w\": {width}, \"h\": {height} }},\n      \"rotated\": false,\n      \"trimmed\": false,\n      \"spriteSourceSize\": {{ \"x\": 0, \"y\": 0, \"w\": {width}, \"h\": {height} }},\n      \"sourceSize\": {{ \"w\": {width}, \"h\": {height} }},\n      \"duration\": {}\n    }}{comma}\n",
            frame.duration_ms
        ));
    }
    out.push_str("  },\n  \"meta\": {\n");
    out.push_str("    \"app\": \"DotStudio Pro\",\n");
    out.push_str("    \"version\": \"0.1.0\",\n");
    out.push_str(&format!("    \"image\": \"{}\",\n", json_escape(image_name)));
    out.push_str("    \"format\": \"RGBA8888\",\n");
    out.push_str(&format!("    \"size\": {{ \"w\": {sheet_w}, \"h\": {height} }},\n"));
    out.push_str("    \"scale\": \"1\",\n");
    // Frame tags (split cleanly into Idle/Walk when 8 frames, or full Loop)
    out.push_str("    \"frameTags\": [\n");
    if frames.len() == 8 {
        out.push_str("      { \"name\": \"idle\", \"from\": 0, \"to\": 3, \"direction\": \"forward\" },\n");
        out.push_str("      { \"name\": \"walk\", \"from\": 4, \"to\": 7, \"direction\": \"forward\" }\n");
    } else if !frames.is_empty() {
        out.push_str(&format!(
            "      {{ \"name\": \"loop\", \"from\": 0, \"to\": {}, \"direction\": \"forward\" }}\n",
            frames.len() - 1
        ));
    }
    out.push_str("    ],\n    \"layers\": [\n");
    for (li, lm) in layers.iter().enumerate() {
        let comma = if li + 1 < LAYER_COUNT { "," } else { "" };
        out.push_str(&format!(
            "      {{ \"name\": \"{}\", \"opacity\": {}, \"visible\": {}, \"blendMode\": \"normal\" }}{comma}\n",
            json_escape(&lm.name),
            lm.opacity,
            lm.visible
        ));
    }
    out.push_str("    ]\n  }\n}\n");
    out
}

// ============================================================================
// Lossless `.dot.json` Project Serialization & Deserialization
// ============================================================================

/// Encode a `u32` pixel slice as compact lossless RLE (`AARRGGBB*N` or `0*N` for transparent).
fn encode_pixels_rle(pixels: &[u32]) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    while i < pixels.len() {
        let val = pixels[i];
        let mut run = 1usize;
        while i + run < pixels.len() && pixels[i + run] == val {
            run += 1;
        }
        if !out.is_empty() {
            out.push(',');
        }
        if val == 0 {
            out.push('0');
        } else {
            out.push_str(&format!("{:08x}", val));
        }
        if run > 1 {
            out.push('*');
            out.push_str(&format!("{run}"));
        }
        i += run;
    }
    out
}

/// Decode lossless RLE string back into exactly `expected_len` pixels.
fn decode_pixels_rle(rle: &str, expected_len: usize) -> Result<Vec<u32>, String> {
    let mut pixels = Vec::with_capacity(expected_len);
    if rle.is_empty() {
        pixels.resize(expected_len, TRANSPARENT);
        return Ok(pixels);
    }
    for token in rle.split(',') {
        let t = token.trim();
        if t.is_empty() {
            continue;
        }
        let (hex_part, count) = match t.split_once('*') {
            Some((h, n)) => {
                let c: usize = n
                    .parse()
                    .map_err(|_| String::from("Invalid RLE repeat count"))?;
                (h, c)
            }
            None => (t, 1),
        };
        let px = if hex_part == "0" {
            TRANSPARENT
        } else {
            parse_hex_argb(hex_part).ok_or_else(|| String::from("Invalid RLE pixel hex"))?
        };
        if pixels.len().saturating_add(count) > expected_len {
            return Err(String::from("RLE pixel stream exceeds canvas dimensions"));
        }
        for _ in 0..count {
            pixels.push(px);
        }
    }
    if pixels.len() != expected_len {
        pixels.resize(expected_len, TRANSPARENT);
    }
    Ok(pixels)
}

#[derive(Debug, Clone)]
pub struct ProjectSnapshot {
    pub width: u32,
    pub height: u32,
    pub fps: u16,
    pub onion_skin: bool,
    pub sym_x: bool,
    pub sym_y: bool,
    pub tile_preview: bool,
    pub palette: Vec<PaletteColor>,
    pub layers: [LayerMeta; LAYER_COUNT],
    pub frames: Vec<SpriteFrame>,
}

/// Serialize complete multi-layer animated sprite project to lossless `.dot.json`.
pub fn serialize_project_json(proj: &ProjectSnapshot) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str("  \"format\": \"dotstudio-v1\",\n");
    out.push_str(&format!("  \"width\": {},\n", proj.width));
    out.push_str(&format!("  \"height\": {},\n", proj.height));
    out.push_str(&format!("  \"fps\": {},\n", proj.fps));
    out.push_str(&format!("  \"onion_skin\": {},\n", proj.onion_skin));
    out.push_str(&format!("  \"sym_x\": {},\n", proj.sym_x));
    out.push_str(&format!("  \"sym_y\": {},\n", proj.sym_y));
    out.push_str(&format!("  \"tile_preview\": {},\n", proj.tile_preview));

    out.push_str("  \"palette\": [\n");
    for (i, col) in proj.palette.iter().enumerate() {
        let comma = if i + 1 < proj.palette.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{ \"hex\": \"#{}\", \"name\": \"{}\" }}{comma}\n",
            col.hex_string(),
            json_escape(&col.name)
        ));
    }
    out.push_str("  ],\n  \"layers\": [\n");
    for (li, lm) in proj.layers.iter().enumerate() {
        let comma = if li + 1 < LAYER_COUNT { "," } else { "" };
        out.push_str(&format!(
            "    {{ \"name\": \"{}\", \"visible\": {}, \"locked\": {}, \"opacity\": {} }}{comma}\n",
            json_escape(&lm.name),
            lm.visible,
            lm.locked,
            lm.opacity
        ));
    }
    out.push_str("  ],\n  \"frames\": [\n");
    for (fi, fr) in proj.frames.iter().enumerate() {
        let fcomma = if fi + 1 < proj.frames.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\n      \"duration_ms\": {},\n      \"layers\": [\n",
            fr.duration_ms
        ));
        for li in 0..LAYER_COUNT {
            let lcomma = if li + 1 < LAYER_COUNT { "," } else { "" };
            let rle = encode_pixels_rle(&fr.layers[li].pixels);
            out.push_str(&format!("        \"{rle}\"{lcomma}\n"));
        }
        out.push_str(&format!("      ]\n    }}{fcomma}\n"));
    }
    out.push_str("  ]\n}\n");
    out
}

// ============================================================================
// Minimal Pure-Integer `no_std` JSON Parser for `.dot.json`
// ============================================================================

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn as_obj(&self) -> Option<&[(String, JsonVal)]> {
        match self {
            JsonVal::Obj(v) => Some(v),
            _ => None,
        }
    }

    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(v) => Some(v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            JsonVal::Int(n) => Some(*n),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&JsonVal> {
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
                b' ' | b'\n' | b'\r' | b'\t' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<JsonVal, String> {
        if self.depth > 32 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        let b = self.peek().ok_or_else(|| String::from("Unexpected EOF in JSON"))?;
        match b {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => self.parse_str().map(JsonVal::Str),
            b't' => self.expect_lit(b"true").map(|_| JsonVal::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JsonVal::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_int().map(JsonVal::Int),
            _ => Err(format!("Unexpected JSON byte 0x{b:02X}")),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(String::from("Invalid JSON literal"))
        }
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let dstart = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == dstart {
            return Err(String::from("Invalid integer in JSON"));
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("UTF-8 error in JSON int"))?;
        s.parse::<i64>().map_err(|_| String::from("JSON int overflow"))
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(String::from("Expected '\"'"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = self
                        .bytes
                        .get(self.pos)
                        .copied()
                        .ok_or_else(|| String::from("Truncated escape"))?;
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
                }
                _ => {
                    if b < 0x80 {
                        out.push(b as char);
                    } else {
                        // Decode multi-byte UTF-8 slice cleanly
                        let start = self.pos - 1;
                        let mut end = self.pos;
                        while end < self.bytes.len() && (self.bytes[end] & 0xC0) == 0x80 {
                            end += 1;
                        }
                        if let Ok(ch_s) = core::str::from_utf8(&self.bytes[start..end]) {
                            out.push_str(ch_s);
                        }
                        self.pos = end;
                    }
                }
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_arr(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        self.depth += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonVal::Arr(items));
                }
                _ => return Err(String::from("Expected ',' or ']' in JSON array")),
            }
        }
    }

    fn parse_obj(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        self.depth += 1;
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JsonVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(String::from("Expected ':' in JSON object"));
            }
            self.pos += 1;
            let v = self.parse_value()?;
            pairs.push((k, v));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonVal::Obj(pairs));
                }
                _ => return Err(String::from("Expected ',' or '}' in JSON object")),
            }
        }
    }
}

/// Deserialize a lossless `.dot.json` project string.
pub fn deserialize_project_json(src: &str) -> Result<ProjectSnapshot, String> {
    let mut parser = JsonParser::new(src);
    let root = parser.parse_value()?;
    let fmt = root
        .get("format")
        .and_then(JsonVal::as_str)
        .unwrap_or("");
    if fmt != "dotstudio-v1" {
        return Err(format!("Unsupported project format: '{fmt}'"));
    }
    let width = root
        .get("width")
        .and_then(JsonVal::as_i64)
        .unwrap_or(32)
        .clamp(8, MAX_CANVAS_DIM as i64) as u32;
    let height = root
        .get("height")
        .and_then(JsonVal::as_i64)
        .unwrap_or(32)
        .clamp(8, MAX_CANVAS_DIM as i64) as u32;
    let fps = root
        .get("fps")
        .and_then(JsonVal::as_i64)
        .unwrap_or(8)
        .clamp(1, 30) as u16;
    let onion_skin = root.get("onion_skin").and_then(JsonVal::as_bool).unwrap_or(true);
    let sym_x = root.get("sym_x").and_then(JsonVal::as_bool).unwrap_or(false);
    let sym_y = root.get("sym_y").and_then(JsonVal::as_bool).unwrap_or(false);
    let tile_preview = root
        .get("tile_preview")
        .and_then(JsonVal::as_bool)
        .unwrap_or(false);

    let mut palette = Vec::new();
    if let Some(arr) = root.get("palette").and_then(JsonVal::as_arr) {
        for item in arr {
            if let Some(hex) = item.get("hex").and_then(JsonVal::as_str) {
                if let Some((r, g, b)) = parse_hex_rgb(hex) {
                    let name = item
                        .get("name")
                        .and_then(JsonVal::as_str)
                        .unwrap_or("Color");
                    palette.push(PaletteColor::new(r, g, b, name));
                }
            }
        }
    }
    if palette.is_empty() {
        palette = crate::model::default_palette();
    }

    let mut layers = LayerMeta::default_layers();
    if let Some(arr) = root.get("layers").and_then(JsonVal::as_arr) {
        for (i, item) in arr.iter().take(LAYER_COUNT).enumerate() {
            if let Some(n) = item.get("name").and_then(JsonVal::as_str) {
                layers[i].name = String::from(n);
            }
            if let Some(v) = item.get("visible").and_then(JsonVal::as_bool) {
                layers[i].visible = v;
            }
            if let Some(l) = item.get("locked").and_then(JsonVal::as_bool) {
                layers[i].locked = l;
            }
            if let Some(op) = item.get("opacity").and_then(JsonVal::as_i64) {
                layers[i].opacity = op.clamp(0, 255) as u8;
            }
        }
    }

    let expected_px = (width as usize) * (height as usize);
    let mut frames = Vec::new();
    if let Some(farr) = root.get("frames").and_then(JsonVal::as_arr) {
        for fval in farr.iter().take(64) {
            let duration_ms = fval
                .get("duration_ms")
                .and_then(JsonVal::as_i64)
                .unwrap_or(125)
                .clamp(20, 5000) as u16;
            let mut lbufs = [
                LayerBuf::new(width, height),
                LayerBuf::new(width, height),
                LayerBuf::new(width, height),
            ];
            if let Some(larr) = fval.get("layers").and_then(JsonVal::as_arr) {
                for (li, lval) in larr.iter().take(LAYER_COUNT).enumerate() {
                    if let Some(rle) = lval.as_str() {
                        lbufs[li].pixels = decode_pixels_rle(rle, expected_px)?;
                    }
                }
            }
            frames.push(SpriteFrame {
                duration_ms,
                layers: lbufs,
            });
        }
    }
    if frames.is_empty() {
        frames = vec![SpriteFrame::new(width, height, 125)];
    }

    Ok(ProjectSnapshot {
        width,
        height,
        fps,
        onion_skin,
        sym_x,
        sym_y,
        tile_preview,
        palette,
        layers,
        frames,
    })
}
