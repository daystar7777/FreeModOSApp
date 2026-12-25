//! Lossless `.shot.json` serializer/parser and A4 Annotated PDF 1.4 generator
//! for ShotCraft (`no_std + alloc`, zero-float).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage, RgbaImage};

use crate::model::{
    generate_demo_capture, Annotation, Backdrop, MockupConfig, ShotDoc, Tool, ANNOTATION_COLORS,
    MAX_ANNOTATIONS, MAX_STROKE, MIN_STROKE,
};

// ============================================================================
// Lossless `.shot.json` Serializer
// ============================================================================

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
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn color_to_hex(px: u32) -> String {
    let (r, g, b, _) = RgbaImage::unpack(px);
    format!("#{:02X}{:02X}{:02X}", r, g, b)
}

fn parse_hex_color(s: &str) -> Option<u32> {
    let hex = s.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(RgbaImage::pack(r, g, b, 255))
}

/// Export the full ShotCraft project state losslessly to a standards-compliant `.shot.json`.
pub fn export_shot_json(doc: &ShotDoc) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n");
    out.push_str("  \"format\": \"shotcraft.project\",\n");
    out.push_str("  \"version\": 1,\n");
    out.push_str("  \"source\": {\n");
    out.push_str(&format!("    \"name\": {},\n", escape_json_str(&doc.source_name)));
    out.push_str(&format!("    \"path\": {},\n", escape_json_str(&doc.source_path)));
    out.push_str(&format!("    \"is_demo\": {},\n", doc.is_demo));
    out.push_str(&format!("    \"width\": {},\n", doc.capture.width));
    out.push_str(&format!("    \"height\": {}\n", doc.capture.height));
    out.push_str("  },\n");
    out.push_str("  \"mockup\": {\n");
    out.push_str(&format!(
        "    \"backdrop\": {},\n",
        escape_json_str(doc.mockup.backdrop.json_key())
    ));
    out.push_str(&format!("    \"padding\": {},\n", doc.mockup.padding));
    out.push_str(&format!("    \"corner_radius\": {},\n", doc.mockup.corner_radius));
    out.push_str(&format!("    \"window_chrome\": {},\n", doc.mockup.window_chrome));
    out.push_str(&format!("    \"soft_shadow\": {}\n", doc.mockup.soft_shadow));
    out.push_str("  },\n");
    out.push_str("  \"editor\": {\n");
    out.push_str(&format!(
        "    \"tool\": {},\n",
        escape_json_str(doc.active_tool.json_key())
    ));
    out.push_str(&format!("    \"color_index\": {},\n", doc.color_index));
    out.push_str(&format!("    \"stroke_width\": {},\n", doc.stroke_width));
    out.push_str(&format!(
        "    \"callout_text\": {},\n",
        escape_json_str(&doc.callout_text)
    ));
    out.push_str(&format!("    \"next_id\": {}\n", doc.next_id));
    out.push_str("  },\n");
    out.push_str("  \"annotations\": [\n");
    for (i, ann) in doc.annotations.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", ann.id));
        out.push_str(&format!("      \"kind\": {},\n", escape_json_str(ann.kind.json_key())));
        out.push_str(&format!("      \"x0\": {},\n", ann.x0));
        out.push_str(&format!("      \"y0\": {},\n", ann.y0));
        out.push_str(&format!("      \"x1\": {},\n", ann.x1));
        out.push_str(&format!("      \"y1\": {},\n", ann.y1));
        out.push_str(&format!(
            "      \"color\": {},\n",
            escape_json_str(&color_to_hex(ann.color))
        ));
        out.push_str(&format!("      \"stroke\": {},\n", ann.stroke));
        out.push_str(&format!("      \"number\": {},\n", ann.number));
        out.push_str(&format!("      \"text\": {}\n", escape_json_str(&ann.text)));
        if i + 1 < doc.annotations.len() {
            out.push_str("    },\n");
        } else {
            out.push_str("    }\n");
        }
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

// ============================================================================
// Pure-Rust `no_std + alloc` Zero-Float JSON Parser
// ============================================================================

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Array(Vec<JsonVal>),
    Object(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn as_obj(&self) -> Option<&[(String, JsonVal)]> {
        match self {
            JsonVal::Object(v) => Some(v),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&JsonVal> {
        self.as_obj()?.iter().find(|(k, _)| k == key).map(|(_, v)| v)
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

    fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Array(v) => Some(v),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > 24 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'"') => self.parse_string().map(JsonVal::Str),
            Some(b't') => self.expect_lit(b"true", JsonVal::Bool(true)),
            Some(b'f') => self.expect_lit(b"false", JsonVal::Bool(false)),
            Some(b'n') => self.expect_lit(b"null", JsonVal::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_int(),
            _ => Err(format!("Unexpected token at byte {}", self.pos)),
        }
    }

    fn expect_lit(&mut self, lit: &[u8], val: JsonVal) -> Result<JsonVal, String> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(format!("Invalid literal at byte {}", self.pos))
        }
    }

    fn parse_int(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digit_start = self.pos;
        while let Some(b'0'..=b'9') = self.peek() {
            self.pos += 1;
        }
        if self.pos == digit_start {
            return Err(format!("Expected digits at byte {}", self.pos));
        }
        let int_slice = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("Invalid UTF-8 in number"))?;
        let n = int_slice
            .parse::<i64>()
            .map_err(|_| format!("Integer overflow: {int_slice}"))?;
        // Skip optional fractional/exponent tail safely without floats
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
        }
        Ok(JsonVal::Int(n))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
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
                let esc = *self
                    .bytes
                    .get(self.pos)
                    .ok_or_else(|| String::from("Unterminated escape"))?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'u' => {
                        let hex = self
                            .bytes
                            .get(self.pos..self.pos + 4)
                            .ok_or_else(|| String::from("Truncated \\u escape"))?;
                        self.pos += 4;
                        let hs = core::str::from_utf8(hex)
                            .map_err(|_| String::from("Bad UTF-8 in \\u escape"))?;
                        let code = u32::from_str_radix(hs, 16)
                            .map_err(|_| String::from("Invalid hex in \\u escape"))?;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => return Err(format!("Unknown escape \\{}", esc as char)),
                }
            } else if b < 0x80 {
                out.push(b as char);
                self.pos += 1;
            } else {
                // Multi-byte UTF-8 sequence
                let rest = core::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 string"))?;
                let ch = rest
                    .chars()
                    .next()
                    .ok_or_else(|| String::from("Unexpected EOF in UTF-8"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Array(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Array(items));
                }
                _ => return Err(format!("Expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Object(pairs));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' at byte {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_val(depth)?;
            pairs.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Object(pairs));
                }
                _ => return Err(format!("Expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }
}

/// Parse a `.shot.json` project string and apply it cleanly to `doc`.
pub fn import_shot_json(json_text: &str, doc: &mut ShotDoc) -> Result<(), String> {
    let mut parser = JsonParser::new(json_text);
    let root = parser.parse_val(0)?;
    let fmt = root
        .get("format")
        .and_then(JsonVal::as_str)
        .unwrap_or("");
    if fmt != "shotcraft.project" {
        return Err(String::from("Not a shotcraft.project JSON file"));
    }

    let mut next_mockup = MockupConfig::default();
    if let Some(m) = root.get("mockup") {
        if let Some(bg) = m.get("backdrop").and_then(JsonVal::as_str).and_then(Backdrop::from_json_key) {
            next_mockup.backdrop = bg;
        }
        if let Some(p) = m.get("padding").and_then(JsonVal::as_i64) {
            next_mockup.padding = p.clamp(0, 64) as u16;
        }
        if let Some(r) = m.get("corner_radius").and_then(JsonVal::as_i64) {
            next_mockup.corner_radius = r.clamp(0, 32) as u16;
        }
        if let Some(c) = m.get("window_chrome").and_then(JsonVal::as_bool) {
            next_mockup.window_chrome = c;
        }
        if let Some(s) = m.get("soft_shadow").and_then(JsonVal::as_bool) {
            next_mockup.soft_shadow = s;
        }
    }

    let mut anns: Vec<Annotation> = Vec::new();
    let mut max_id = 0u32;
    if let Some(arr) = root.get("annotations").and_then(JsonVal::as_array) {
        for item in arr.iter().take(MAX_ANNOTATIONS) {
            let kind = item
                .get("kind")
                .and_then(JsonVal::as_str)
                .and_then(Tool::from_json_key)
                .ok_or_else(|| String::from("Invalid annotation kind in .shot.json"))?;
            let id = item
                .get("id")
                .and_then(JsonVal::as_i64)
                .unwrap_or((anns.len() + 1) as i64)
                .max(1) as u32;
            max_id = max_id.max(id);
            let x0 = item.get("x0").and_then(JsonVal::as_i64).unwrap_or(0) as i32;
            let y0 = item.get("y0").and_then(JsonVal::as_i64).unwrap_or(0) as i32;
            let x1 = item.get("x1").and_then(JsonVal::as_i64).unwrap_or(x0 as i64) as i32;
            let y1 = item.get("y1").and_then(JsonVal::as_i64).unwrap_or(y0 as i64) as i32;
            let color = item
                .get("color")
                .and_then(JsonVal::as_str)
                .and_then(parse_hex_color)
                .unwrap_or(ANNOTATION_COLORS[0]);
            let stroke = item
                .get("stroke")
                .and_then(JsonVal::as_i64)
                .unwrap_or(3)
                .clamp(MIN_STROKE as i64, MAX_STROKE as i64) as u8;
            let number = item
                .get("number")
                .and_then(JsonVal::as_i64)
                .unwrap_or(0)
                .clamp(0, 99) as u8;
            let text = item
                .get("text")
                .and_then(JsonVal::as_str)
                .map(String::from)
                .unwrap_or_default();
            anns.push(Annotation {
                id,
                kind,
                x0,
                y0,
                x1,
                y1,
                color,
                stroke,
                number,
                text,
            });
        }
    }

    doc.push_undo();
    if let Some(src) = root.get("source") {
        if let Some(name) = src.get("name").and_then(JsonVal::as_str) {
            doc.source_name = String::from(name);
        }
        if let Some(path) = src.get("path").and_then(JsonVal::as_str) {
            doc.source_path = String::from(path);
        }
        if let Some(is_demo) = src.get("is_demo").and_then(JsonVal::as_bool) {
            doc.is_demo = is_demo;
            if is_demo {
                doc.capture = generate_demo_capture();
            }
        }
    }
    if let Some(ed) = root.get("editor") {
        if let Some(t) = ed.get("tool").and_then(JsonVal::as_str).and_then(Tool::from_json_key) {
            doc.active_tool = t;
        }
        if let Some(ci) = ed.get("color_index").and_then(JsonVal::as_i64) {
            doc.color_index = (ci.max(0) as usize) % ANNOTATION_COLORS.len();
        }
        if let Some(sw) = ed.get("stroke_width").and_then(JsonVal::as_i64) {
            doc.stroke_width = sw.clamp(MIN_STROKE as i64, MAX_STROKE as i64) as u8;
        }
        if let Some(ct) = ed.get("callout_text").and_then(JsonVal::as_str) {
            doc.callout_text = String::from(ct);
        }
        if let Some(nid) = ed.get("next_id").and_then(JsonVal::as_i64) {
            doc.next_id = (nid.max(1) as u32).max(max_id + 1);
        } else {
            doc.next_id = max_id + 1;
        }
    } else {
        doc.next_id = max_id + 1;
    }

    doc.mockup = next_mockup;
    doc.annotations = anns;
    doc.selected_id = doc.annotations.first().map(|a| a.id);
    Ok(())
}

// ============================================================================
// A4 Annotated PDF 1.4 Generator via `studio_io::PdfDoc`
// ============================================================================

/// Export a polished A4 PDF 1.4 document embedding the composited presentation mockup
/// image plus an itemized annotation & privacy-redaction ledger.
pub fn export_annotated_pdf(doc: &ShotDoc, composite: &RgbaImage) -> Vec<u8> {
    let mut pdf = PdfDoc::new(&format!("ShotCraft - {}", doc.source_name));
    pdf.author = String::from("ShotCraft v0.1.0 (FreeModOS)");

    let mut page = PdfPage::a4(); // 595 x 842 pt
    let margin = 36;
    let content_w = page.width_pt - margin * 2; // 523 pt

    // Header banner
    page.fill_rect(margin, 32, content_w, 54, PdfColor::rgb(18, 28, 48));
    page.fill_rect(margin, 84, content_w, 2, PdfColor::rgb(6, 182, 212));
    page.draw_text(
        margin + 14,
        56,
        16,
        PdfFont::HelveticaBold,
        PdfColor::rgb(248, 250, 252),
        "ShotCraft - Annotated Capture Report",
    );
    let sub = format!(
        "Source: {} ({}x{})  |  Output: {}x{}  |  Backdrop: {}",
        doc.source_name,
        doc.capture.width,
        doc.capture.height,
        composite.width,
        composite.height,
        doc.mockup.backdrop.label()
    );
    page.draw_text(
        margin + 14,
        74,
        9,
        PdfFont::Helvetica,
        PdfColor::rgb(148, 197, 232),
        &sub,
    );

    // Mockup summary strip
    page.fill_rect(margin, 96, content_w, 22, PdfColor::rgb(241, 245, 249));
    page.stroke_rect(margin, 96, content_w, 22, PdfColor::rgb(203, 213, 225), 5);
    let meta_line = format!(
        "Padding: {}px   Radius: {}px   Chrome: {}   Shadow: {}   Annotations: {}   Redactions: {}",
        doc.mockup.padding,
        doc.mockup.corner_radius,
        if doc.mockup.window_chrome { "On" } else { "Off" },
        if doc.mockup.soft_shadow { "On" } else { "Off" },
        doc.annotations.len(),
        doc.redaction_count()
    );
    page.draw_text(
        margin + 10,
        111,
        9,
        PdfFont::Courier,
        PdfColor::rgb(30, 41, 59),
        &meta_line,
    );

    // Fit composited mockup image cleanly within 523 x 356 pt preserving exact aspect ratio
    let max_box_w = content_w;
    let max_box_h = 356;
    let iw = composite.width.max(1) as i32;
    let ih = composite.height.max(1) as i32;
    let (draw_w, draw_h) = if (iw as i64) * (max_box_h as i64) >= (ih as i64) * (max_box_w as i64) {
        let dw = max_box_w;
        let dh = ((ih as i64 * dw as i64) / iw as i64).max(1) as i32;
        (dw, dh)
    } else {
        let dh = max_box_h;
        let dw = ((iw as i64 * dh as i64) / ih as i64).max(1) as i32;
        (dw, dh)
    };
    let img_x = margin + (content_w - draw_w) / 2;
    let img_y = 132;
    page.draw_image(img_x, img_y, draw_w, draw_h, composite);
    page.stroke_rect(img_x - 1, img_y - 1, draw_w + 2, draw_h + 2, PdfColor::rgb(148, 163, 184), 6);

    // Annotation & Privacy Redaction Ledger
    let table_y = img_y + draw_h + 24;
    page.draw_text(
        margin,
        table_y,
        12,
        PdfFont::HelveticaBold,
        PdfColor::rgb(15, 23, 42),
        "Annotation & Privacy Redaction Log",
    );
    page.fill_rect(margin, table_y + 8, content_w, 18, PdfColor::rgb(30, 41, 59));
    page.draw_text(margin + 8, table_y + 20, 9, PdfFont::HelveticaBold, PdfColor::rgb(255, 255, 255), "#");
    page.draw_text(margin + 36, table_y + 20, 9, PdfFont::HelveticaBold, PdfColor::rgb(255, 255, 255), "Tool");
    page.draw_text(margin + 136, table_y + 20, 9, PdfFont::HelveticaBold, PdfColor::rgb(255, 255, 255), "Coordinates");
    page.draw_text(margin + 276, table_y + 20, 9, PdfFont::HelveticaBold, PdfColor::rgb(255, 255, 255), "Details");

    let mut row_y = table_y + 26;
    if doc.annotations.is_empty() {
        page.draw_text(
            margin + 8,
            row_y + 14,
            9,
            PdfFont::HelveticaOblique,
            PdfColor::rgb(100, 116, 139),
            "No annotations applied (clean presentation mockup).",
        );
    } else {
        for (idx, ann) in doc.annotations.iter().take(14).enumerate() {
            if row_y + 18 > page.height_pt - 48 {
                break;
            }
            if idx % 2 == 1 {
                page.fill_rect(margin, row_y, content_w, 17, PdfColor::rgb(248, 250, 252));
            }
            let (x0, y0, x1, y1) = ann.normalized_bounds();
            let coords = format!("({},{})..({},{})", x0, y0, x1, y1);
            let detail = match ann.kind {
                Tool::Step => format!("Callout badge #{}", ann.number),
                Tool::Text => format!("Label: {}", ann.text),
                Tool::Mosaic => String::from("8x8 pixel mosaic [PRIVACY REDACTED]"),
                Tool::Redact => String::from("Opaque blackout bar [SECRET REDACTED]"),
                Tool::Highlight => format!("Translucent marker ({}px)", ann.stroke),
                Tool::Arrow => format!("Vector arrow ({}px)", ann.stroke),
                Tool::Rect => format!("Focus rectangle ({}px)", ann.stroke),
            };
            page.draw_text(
                margin + 8,
                row_y + 12,
                9,
                PdfFont::Courier,
                PdfColor::rgb(51, 65, 85),
                &format!("{}", idx + 1),
            );
            page.draw_text(
                margin + 36,
                row_y + 12,
                9,
                PdfFont::HelveticaBold,
                PdfColor::rgb(15, 23, 42),
                ann.kind.label(),
            );
            page.draw_text(
                margin + 136,
                row_y + 12,
                8,
                PdfFont::Courier,
                PdfColor::rgb(71, 85, 105),
                &coords,
            );
            page.draw_text(
                margin + 276,
                row_y + 12,
                9,
                PdfFont::Helvetica,
                PdfColor::rgb(30, 41, 59),
                &detail,
            );
            row_y += 17;
        }
    }

    // Footer
    page.draw_line(margin, page.height_pt - 38, page.width_pt - margin, page.height_pt - 38, PdfColor::rgb(203, 213, 225), 5);
    page.draw_text(
        margin,
        page.height_pt - 24,
        8,
        PdfFont::HelveticaOblique,
        PdfColor::rgb(100, 116, 139),
        "Generated by ShotCraft v0.1.0 - Native FreeModOS Screenshot Annotator & Privacy Studio",
    );

    pdf.add_page(page);
    pdf.finish()
}
