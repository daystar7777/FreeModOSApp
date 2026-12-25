//! Lossless `.ecomp` JSON project format serializer & parser (`no_std + alloc`, zero float).
//!
//! Produces standards-compliant, pretty-printed UTF-8 JSON parseable by any external JSON tool
//! (`python3 -m json.tool`, jq, browsers) and round-trips all composition settings, VFX parameters,
//! layers, per-layer VFX flags, and keyframe easing curves.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use studio_io::RgbaImage;

use crate::comp::{
    BlendMode, Composition, Easing, Keyframe, Layer, LayerKind, DEFAULT_COMP_H, DEFAULT_COMP_W,
    DEFAULT_FRAMES, MAX_LAYERS,
};
use crate::vfx::{LayerVfx, VfxKind, VfxSlot, VfxStack};

fn push_json_str(out: &mut String, s: &str) {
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
}

fn fmt_hex_rgb(px: u32) -> String {
    let (r, g, b, _) = RgbaImage::unpack(px);
    format!("#{:02X}{:02X}{:02X}", r, g, b)
}

fn parse_hex_rgb(s: &str) -> Option<u32> {
    let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(RgbaImage::pack(r, g, b, 255))
}

/// Serialize a `Composition` into a clean, standards-compliant `.ecomp` JSON document.
pub fn write_ecomp(comp: &Composition) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n");
    out.push_str("  \"format\": \"effectstudio.ecomp\",\n");
    out.push_str("  \"version\": 1,\n");
    out.push_str("  \"name\": ");
    push_json_str(&mut out, &comp.name);
    out.push_str(",\n");
    out.push_str(&format!("  \"width\": {},\n", comp.width));
    out.push_str(&format!("  \"height\": {},\n", comp.height));
    out.push_str(&format!("  \"frames\": {},\n", comp.frames));
    out.push_str(&format!("  \"fps\": {},\n", comp.fps));
    out.push_str(&format!("  \"playhead\": {},\n", comp.playhead));
    out.push_str(&format!("  \"active_layer\": {},\n", comp.active_layer));
    out.push_str("  \"default_easing\": ");
    push_json_str(&mut out, comp.default_easing.key_name());
    out.push_str(",\n");

    // Master VFX Stack
    out.push_str("  \"vfx\": {\n");
    for (i, &kind) in VfxKind::ALL.iter().enumerate() {
        let slot = comp.vfx.slot(kind);
        out.push_str(&format!(
            "    \"{}\": {{ \"enabled\": {}, \"intensity\": {} }}{}\n",
            kind.key_name(),
            if slot.enabled { "true" } else { "false" },
            slot.intensity,
            if i + 1 < VfxKind::ALL.len() { "," } else { "" }
        ));
    }
    out.push_str("  },\n");

    // Layers
    out.push_str("  \"layers\": [\n");
    for (li, layer) in comp.layers.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", layer.id));
        out.push_str("      \"name\": ");
        push_json_str(&mut out, &layer.name);
        out.push_str(",\n");
        out.push_str("      \"kind\": ");
        push_json_str(&mut out, layer.kind.key_name());
        out.push_str(",\n");
        out.push_str("      \"blend\": ");
        push_json_str(&mut out, layer.blend_mode.key_name());
        out.push_str(",\n");
        out.push_str(&format!("      \"muted\": {},\n", if layer.muted { "true" } else { "false" }));
        out.push_str(&format!("      \"solo\": {},\n", if layer.solo { "true" } else { "false" }));
        out.push_str(&format!("      \"color\": \"{}\",\n", fmt_hex_rgb(layer.color)));
        out.push_str(&format!("      \"accent\": \"{}\",\n", fmt_hex_rgb(layer.accent)));
        out.push_str("      \"text\": ");
        push_json_str(&mut out, &layer.text);
        out.push_str(",\n");
        out.push_str(&format!(
            "      \"layer_vfx\": {{ \"bloom\": {}, \"chromatic\": {}, \"blur\": {}, \"wave\": {} }},\n",
            layer.vfx.bloom, layer.vfx.chromatic, layer.vfx.blur, layer.vfx.wave
        ));
        out.push_str("      \"keyframes\": [\n");
        for (ki, kf) in layer.keyframes.iter().enumerate() {
            out.push_str(&format!(
                "        {{ \"frame\": {}, \"x\": {}, \"y\": {}, \"scale\": {}, \"rot\": {}, \"opacity\": {}, \"easing\": \"{}\" }}{}\n",
                kf.frame,
                kf.pos_x,
                kf.pos_y,
                kf.scale,
                kf.rotation,
                kf.opacity,
                kf.easing.key_name(),
                if ki + 1 < layer.keyframes.len() { "," } else { "" }
            ));
        }
        out.push_str("      ]\n");
        out.push_str(&format!(
            "    }}{}\n",
            if li + 1 < comp.layers.len() { "," } else { "" }
        ));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

// ============================================================================
// Compact Recursive-Descent JSON Parser (`no_std + alloc`, heap-allocated AST)
// ============================================================================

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
    fn as_str(&self) -> Option<&str> {
        match self {
            JVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_int(&self) -> Option<i64> {
        match self {
            JVal::Int(n) => Some(*n),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            JVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JVal]> {
        match self {
            JVal::Arr(v) => Some(v),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
            depth: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\n' | b'\r' | b'\t') {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self) -> Result<JVal, String> {
        if self.depth > 16 {
            return Err(String::from("JSON nesting too deep"));
        }
        let b = self.peek().ok_or_else(|| String::from("Unexpected EOF"))?;
        match b {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => self.parse_str().map(JVal::Str),
            b't' => self.expect_lit(b"true").map(|_| JVal::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JVal::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JVal::Null),
            b'-' | b'0'..=b'9' => self.parse_int().map(JVal::Int),
            _ => Err(format!("Unexpected token at byte {}", self.pos)),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        self.skip_ws();
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("Invalid literal at byte {}", self.pos))
        }
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return Err(format!("Expected integer at byte {}", start));
        }
        let slice = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("Invalid UTF-8 number"))?;
        let val = slice.parse::<i64>().map_err(|_| String::from("Integer overflow"))?;
        // Gracefully skip any fractional/exponent tail if edited externally
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        Ok(val)
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(format!("Expected '\"' at byte {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos).ok_or_else(|| String::from("Unterminated escape"))?;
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
                // Copy UTF-8 character safely
                let rest = core::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 in string"))?;
                let ch = rest.chars().next().ok_or_else(|| String::from("Unexpected EOF"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_arr(&mut self) -> Result<JVal, String> {
        self.pos += 1; // '['
        self.depth += 1;
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_val()?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JVal::Arr(items));
                }
                _ => return Err(format!("Expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_obj(&mut self) -> Result<JVal, String> {
        self.pos += 1; // '{'
        self.depth += 1;
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JVal::Obj(entries));
        }
        loop {
            let key = self.parse_str()?;
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' after key '{}' at byte {}", key, self.pos));
            }
            self.pos += 1;
            let val = self.parse_val()?;
            entries.push((key, val));
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JVal::Obj(entries));
                }
                _ => return Err(format!("Expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }
}

/// Parse an `.ecomp` JSON document back into a `Composition`.
pub fn read_ecomp(text: &str) -> Result<Composition, String> {
    let mut parser = JsonParser::new(text);
    let root = parser.parse_val()?;
    if root.as_obj().is_none() {
        return Err(String::from("Root of .ecomp must be a JSON object"));
    }
    if let Some(fmt) = root.get("format").and_then(JVal::as_str) {
        if fmt != "effectstudio.ecomp" {
            return Err(format!("Unsupported .ecomp format: {}", fmt));
        }
    }

    let mut comp = Composition::new_blank();
    if let Some(name) = root.get("name").and_then(JVal::as_str) {
        comp.name = String::from(name);
    }
    comp.width = root
        .get("width")
        .and_then(JVal::as_int)
        .unwrap_or(DEFAULT_COMP_W as i64)
        .clamp(64, 512) as u32;
    comp.height = root
        .get("height")
        .and_then(JVal::as_int)
        .unwrap_or(DEFAULT_COMP_H as i64)
        .clamp(64, 512) as u32;
    comp.frames = root
        .get("frames")
        .and_then(JVal::as_int)
        .unwrap_or(DEFAULT_FRAMES as i64)
        .clamp(4, 120) as u16;
    let fps = root.get("fps").and_then(JVal::as_int).unwrap_or(12);
    comp.fps = match fps {
        8 => 8,
        24 => 24,
        _ => 12,
    };
    comp.playhead = root
        .get("playhead")
        .and_then(JVal::as_int)
        .unwrap_or(0)
        .clamp(0, (comp.frames - 1) as i64) as u16;
    if let Some(es) = root.get("default_easing").and_then(JVal::as_str) {
        if let Some(e) = Easing::from_key_name(es) {
            comp.default_easing = e;
        }
    }

    // Parse VFX stack
    let mut vfx = VfxStack::all_off();
    if let Some(vobj) = root.get("vfx") {
        for &kind in &VfxKind::ALL {
            if let Some(sobj) = vobj.get(kind.key_name()) {
                let en = sobj.get("enabled").and_then(JVal::as_bool).unwrap_or(false);
                let inten = sobj
                    .get("intensity")
                    .and_then(JVal::as_int)
                    .unwrap_or(30)
                    .clamp(0, 100) as u8;
                *vfx.slot_mut(kind) = VfxSlot::new(en, inten);
            }
        }
    }
    comp.vfx = vfx;

    // Parse layers
    let layers_arr = root
        .get("layers")
        .and_then(JVal::as_arr)
        .ok_or_else(|| String::from("Missing 'layers' array in .ecomp"))?;
    let mut layers = Vec::new();
    for (idx, lval) in layers_arr.iter().take(MAX_LAYERS).enumerate() {
        let id = lval.get("id").and_then(JVal::as_int).unwrap_or((idx + 1) as i64).max(1) as u32;
        let name = lval
            .get("name")
            .and_then(JVal::as_str)
            .map(String::from)
            .unwrap_or_else(|| format!("Layer {}", idx + 1));
        let kind = lval
            .get("kind")
            .and_then(JVal::as_str)
            .and_then(LayerKind::from_key_name)
            .unwrap_or(LayerKind::Shape);
        let blend_mode = lval
            .get("blend")
            .and_then(JVal::as_str)
            .and_then(BlendMode::from_key_name)
            .unwrap_or(BlendMode::Normal);
        let muted = lval.get("muted").and_then(JVal::as_bool).unwrap_or(false);
        let solo = lval.get("solo").and_then(JVal::as_bool).unwrap_or(false);
        let color = lval
            .get("color")
            .and_then(JVal::as_str)
            .and_then(parse_hex_rgb)
            .unwrap_or_else(|| RgbaImage::pack(56, 189, 248, 255));
        let accent = lval
            .get("accent")
            .and_then(JVal::as_str)
            .and_then(parse_hex_rgb)
            .unwrap_or_else(|| RgbaImage::pack(167, 139, 250, 255));
        let text = lval
            .get("text")
            .and_then(JVal::as_str)
            .map(String::from)
            .unwrap_or_default();
        let lvfx = if let Some(lv) = lval.get("layer_vfx") {
            LayerVfx {
                bloom: lv.get("bloom").and_then(JVal::as_bool).unwrap_or(false),
                chromatic: lv.get("chromatic").and_then(JVal::as_bool).unwrap_or(false),
                blur: lv.get("blur").and_then(JVal::as_bool).unwrap_or(false),
                wave: lv.get("wave").and_then(JVal::as_bool).unwrap_or(false),
            }
        } else {
            LayerVfx::default()
        };

        let mut keyframes = Vec::new();
        if let Some(karr) = lval.get("keyframes").and_then(JVal::as_arr) {
            for kv in karr {
                let frame = kv
                    .get("frame")
                    .and_then(JVal::as_int)
                    .unwrap_or(0)
                    .clamp(0, (comp.frames - 1) as i64) as u16;
                let pos_x = kv.get("x").and_then(JVal::as_int).unwrap_or(0).clamp(-160, 160) as i16;
                let pos_y = kv.get("y").and_then(JVal::as_int).unwrap_or(0).clamp(-120, 120) as i16;
                let scale = kv.get("scale").and_then(JVal::as_int).unwrap_or(100).clamp(20, 250) as i16;
                let rotation = kv.get("rot").and_then(JVal::as_int).unwrap_or(0).clamp(-720, 720) as i16;
                let opacity = kv.get("opacity").and_then(JVal::as_int).unwrap_or(100).clamp(0, 100) as u8;
                let easing = kv
                    .get("easing")
                    .and_then(JVal::as_str)
                    .and_then(Easing::from_key_name)
                    .unwrap_or(Easing::Linear);
                keyframes.push(Keyframe::new(frame, pos_x, pos_y, scale, rotation, opacity, easing));
            }
        }
        if keyframes.is_empty() {
            keyframes.push(Keyframe::new(0, 0, 0, 100, 0, 100, Easing::Linear));
        } else {
            keyframes.sort_by_key(|k| k.frame);
        }

        layers.push(Layer {
            id,
            name,
            kind,
            blend_mode,
            muted,
            solo,
            color,
            accent,
            text,
            vfx: lvfx,
            keyframes,
        });
    }
    if layers.is_empty() {
        return Err(String::from("Composition contains zero layers"));
    }
    comp.layers = layers;
    comp.active_layer = root
        .get("active_layer")
        .and_then(JVal::as_int)
        .unwrap_or(0)
        .clamp(0, (comp.layers.len() - 1) as i64) as usize;
    comp.recompute_next_id();
    Ok(comp)
}
