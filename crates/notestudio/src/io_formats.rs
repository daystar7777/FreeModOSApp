//! Pure `no_std + alloc` open-format serializers & parsers for NoteStudio Pro:
//! - `.notestudio.json` lossless multi-notebook workspace persistence
//! - GFM Markdown (`.md`) export & `.md`/`.txt` import
//! - Standalone styled HTML5 (`.html`) export with inline SVG sketches
//! - Multi-page A4 PDF 1.4 (`.pdf`) export via `studio_io::PdfDoc`

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::model::{
    BlockKind, ChecklistItem, NoteBlock, NotePage, NoteSection, Notebook, NotebookColor,
    SketchStroke, StickyColor, Workspace, MAX_BLOCKS_PER_PAGE, MAX_CHECKLIST_ITEMS, MAX_NOTEBOOKS,
    MAX_PAGES, MAX_SECTIONS, MAX_SKETCH_POINTS, MAX_SKETCH_STROKES, MAX_TABLE_COLS, MAX_TABLE_ROWS,
};

// ===========================================================================
// 1. Lossless `.notestudio.json` Workspace Serializer & Parser (zero deps)
// ===========================================================================

fn push_json_str(out: &mut String, s: &str) {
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
}

fn push_indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

pub fn serialize_workspace_json(ws: &Workspace) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str("  \"format\": \"notestudio-workspace\",\n");
    out.push_str(&format!("  \"version\": {},\n", ws.version));
    out.push_str(&format!("  \"next_id\": {},\n", ws.next_id));
    out.push_str("  \"notebooks\": [\n");
    for (ni, nb) in ws.notebooks.iter().enumerate() {
        push_indent(&mut out, 2);
        out.push_str("{\n");
        push_indent(&mut out, 3);
        out.push_str(&format!("\"id\": {},\n", nb.id));
        push_indent(&mut out, 3);
        out.push_str("\"name\": ");
        push_json_str(&mut out, &nb.name);
        out.push_str(",\n");
        push_indent(&mut out, 3);
        out.push_str("\"color\": ");
        push_json_str(&mut out, nb.color.key());
        out.push_str(",\n");
        push_indent(&mut out, 3);
        out.push_str("\"sections\": [\n");
        for (si, sec) in nb.sections.iter().enumerate() {
            push_indent(&mut out, 4);
            out.push_str("{\n");
            push_indent(&mut out, 5);
            out.push_str(&format!("\"id\": {},\n", sec.id));
            push_indent(&mut out, 5);
            out.push_str("\"name\": ");
            push_json_str(&mut out, &sec.name);
            out.push_str(",\n");
            push_indent(&mut out, 5);
            out.push_str("\"color\": ");
            push_json_str(&mut out, sec.color.key());
            out.push_str(",\n");
            push_indent(&mut out, 5);
            out.push_str("\"pages\": [\n");
            for (pi, page) in sec.pages.iter().enumerate() {
                push_indent(&mut out, 6);
                out.push_str("{\n");
                push_indent(&mut out, 7);
                out.push_str(&format!("\"id\": {},\n", page.id));
                push_indent(&mut out, 7);
                out.push_str("\"title\": ");
                push_json_str(&mut out, &page.title);
                out.push_str(",\n");
                push_indent(&mut out, 7);
                out.push_str("\"created_at\": ");
                push_json_str(&mut out, &page.created_at);
                out.push_str(",\n");
                push_indent(&mut out, 7);
                out.push_str("\"updated_at\": ");
                push_json_str(&mut out, &page.updated_at);
                out.push_str(",\n");
                push_indent(&mut out, 7);
                out.push_str("\"tags\": [");
                for (ti, tag) in page.tags.iter().enumerate() {
                    if ti > 0 {
                        out.push_str(", ");
                    }
                    push_json_str(&mut out, tag);
                }
                out.push_str("],\n");
                push_indent(&mut out, 7);
                out.push_str("\"blocks\": [\n");
                for (bi, blk) in page.blocks.iter().enumerate() {
                    push_indent(&mut out, 8);
                    out.push_str("{\n");
                    push_indent(&mut out, 9);
                    out.push_str(&format!("\"id\": {},\n", blk.id));
                    push_indent(&mut out, 9);
                    out.push_str("\"title\": ");
                    push_json_str(&mut out, &blk.title);
                    out.push_str(",\n");
                    push_indent(&mut out, 9);
                    out.push_str(&format!(
                        "\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {},\n",
                        blk.x, blk.y, blk.w, blk.h
                    ));
                    push_indent(&mut out, 9);
                    out.push_str("\"kind\": ");
                    push_json_str(&mut out, blk.kind.kind_key());
                    out.push_str(",\n");
                    match &blk.kind {
                        BlockKind::Note { body } => {
                            push_indent(&mut out, 9);
                            out.push_str("\"body\": ");
                            push_json_str(&mut out, body);
                            out.push('\n');
                        }
                        BlockKind::Checklist { items } => {
                            push_indent(&mut out, 9);
                            out.push_str("\"items\": [");
                            for (ii, it) in items.iter().enumerate() {
                                if ii > 0 {
                                    out.push_str(", ");
                                }
                                out.push_str("{\"text\": ");
                                push_json_str(&mut out, &it.text);
                                out.push_str(&format!(
                                    ", \"checked\": {}}}",
                                    if it.checked { "true" } else { "false" }
                                ));
                            }
                            out.push_str("]\n");
                        }
                        BlockKind::Code { language, code } => {
                            push_indent(&mut out, 9);
                            out.push_str("\"language\": ");
                            push_json_str(&mut out, language);
                            out.push_str(",\n");
                            push_indent(&mut out, 9);
                            out.push_str("\"code\": ");
                            push_json_str(&mut out, code);
                            out.push('\n');
                        }
                        BlockKind::Sticky { color, body } => {
                            push_indent(&mut out, 9);
                            out.push_str("\"sticky_color\": ");
                            push_json_str(&mut out, color.key());
                            out.push_str(",\n");
                            push_indent(&mut out, 9);
                            out.push_str("\"body\": ");
                            push_json_str(&mut out, body);
                            out.push('\n');
                        }
                        BlockKind::Table { rows } => {
                            push_indent(&mut out, 9);
                            out.push_str("\"rows\": [");
                            for (ri, row) in rows.iter().enumerate() {
                                if ri > 0 {
                                    out.push_str(", ");
                                }
                                out.push('[');
                                for (ci, cell) in row.iter().enumerate() {
                                    if ci > 0 {
                                        out.push_str(", ");
                                    }
                                    push_json_str(&mut out, cell);
                                }
                                out.push(']');
                            }
                            out.push_str("]\n");
                        }
                        BlockKind::Sketch { strokes } => {
                            push_indent(&mut out, 9);
                            out.push_str("\"strokes\": [");
                            for (ki, st) in strokes.iter().enumerate() {
                                if ki > 0 {
                                    out.push_str(", ");
                                }
                                out.push_str(&format!(
                                    "{{\"color\": {}, \"points\": [",
                                    st.color_xrgb
                                ));
                                for (qi, &(px, py)) in st.points.iter().enumerate() {
                                    if qi > 0 {
                                        out.push_str(", ");
                                    }
                                    out.push_str(&format!("[{px},{py}]"));
                                }
                                out.push_str("]}");
                            }
                            out.push_str("]\n");
                        }
                    }
                    push_indent(&mut out, 8);
                    out.push('}');
                    if bi + 1 < page.blocks.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                push_indent(&mut out, 7);
                out.push_str("]\n");
                push_indent(&mut out, 6);
                out.push('}');
                if pi + 1 < sec.pages.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(&mut out, 5);
            out.push_str("]\n");
            push_indent(&mut out, 4);
            out.push('}');
            if si + 1 < nb.sections.len() {
                out.push(',');
            }
            out.push('\n');
        }
        push_indent(&mut out, 3);
        out.push_str("]\n");
        push_indent(&mut out, 2);
        out.push('}');
        if ni + 1 < ws.notebooks.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n}\n");
    out
}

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
            Self::Obj(v) => Some(v),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JVal]> {
        match self {
            Self::Arr(v) => Some(v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn get(&self, key: &str) -> Option<&JVal> {
        let obj = self.as_obj()?;
        obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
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

    fn parse_value(&mut self, depth: usize) -> Result<JVal, String> {
        if depth > 24 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        let b = self.peek().ok_or_else(|| String::from("Unexpected EOF"))?;
        match b {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(JVal::Str),
            b't' => {
                if self.bytes[self.pos..].starts_with(b"true") {
                    self.pos += 4;
                    Ok(JVal::Bool(true))
                } else {
                    Err(String::from("Invalid token"))
                }
            }
            b'f' => {
                if self.bytes[self.pos..].starts_with(b"false") {
                    self.pos += 5;
                    Ok(JVal::Bool(false))
                } else {
                    Err(String::from("Invalid token"))
                }
            }
            b'n' => {
                if self.bytes[self.pos..].starts_with(b"null") {
                    self.pos += 4;
                    Ok(JVal::Null)
                } else {
                    Err(String::from("Invalid token"))
                }
            }
            b'-' | b'0'..=b'9' => self.parse_int().map(JVal::Int),
            _ => Err(format!("Unexpected JSON byte 0x{b:02x} at {}", self.pos)),
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '{'
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let k = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(String::from("Expected ':' in JSON object"));
            }
            self.pos += 1;
            let v = self.parse_value(depth)?;
            pairs.push((k, v));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(String::from("Expected ',' or '}' in JSON object")),
            }
        }
        Ok(JVal::Obj(pairs))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            let v = self.parse_value(depth)?;
            items.push(v);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(String::from("Expected ',' or ']' in JSON array")),
            }
        }
        Ok(JVal::Arr(items))
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err(String::from("Truncated \\u escape"));
        }
        let mut val: u16 = 0;
        for _ in 0..4 {
            let b = self.bytes[self.pos];
            self.pos += 1;
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(String::from("Invalid hex digit in \\u escape")),
            };
            val = (val << 4) | d;
        }
        Ok(val)
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(String::from("Expected '\"'"));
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
                if self.pos >= self.bytes.len() {
                    return Err(String::from("Unterminated escape"));
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code)
                            && self.pos + 2 <= self.bytes.len()
                            && self.bytes[self.pos] == b'\\'
                            && self.bytes[self.pos + 1] == b'u'
                        {
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            let cp = 0x10000
                                + (((code as u32 - 0xD800) << 10)
                                    | (low as u32).saturating_sub(0xDC00));
                            if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                            }
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        }
                    }
                    _ => out.push(esc as char),
                }
            } else {
                // Copy UTF-8 character safely from slice
                let rest = core::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                let ch = rest
                    .chars()
                    .next()
                    .ok_or_else(|| String::from("Unexpected EOF in string"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let mut val: i64 = 0;
        let mut digits = 0usize;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                val = val.saturating_mul(10).saturating_add((b - b'0') as i64);
                self.pos += 1;
                digits += 1;
            } else {
                break;
            }
        }
        // Skip optional decimal/exponent tail gracefully
        if matches!(self.peek(), Some(b'.' | b'e' | b'E')) {
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-') {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }
        if digits == 0 {
            return Err(format!("Invalid number at {start}"));
        }
        if self.bytes[start] == b'-' {
            Ok(-val)
        } else {
            Ok(val)
        }
    }
}

pub fn parse_workspace_json(text: &str) -> Result<Workspace, String> {
    let mut parser = JsonParser::new(text);
    let root = parser.parse_value(0)?;
    let version = root.get("version").and_then(JVal::as_i64).unwrap_or(1) as u32;
    let mut max_id = root.get("next_id").and_then(JVal::as_i64).unwrap_or(1).max(1) as u32;
    let nb_arr = root
        .get("notebooks")
        .and_then(JVal::as_arr)
        .ok_or_else(|| String::from("Missing 'notebooks' array"))?;

    let mut notebooks = Vec::new();
    for (ni, nb_v) in nb_arr.iter().take(MAX_NOTEBOOKS).enumerate() {
        let nb_id = nb_v
            .get("id")
            .and_then(JVal::as_i64)
            .unwrap_or((ni + 1) as i64)
            .max(1) as u32;
        max_id = max_id.max(nb_id.saturating_add(1));
        let nb_name = String::from(
            nb_v.get("name")
                .and_then(JVal::as_str)
                .unwrap_or("Notebook"),
        );
        let nb_color = nb_v
            .get("color")
            .and_then(JVal::as_str)
            .map(NotebookColor::from_key)
            .unwrap_or_else(|| NotebookColor::by_index(ni));

        let mut sections = Vec::new();
        if let Some(sec_arr) = nb_v.get("sections").and_then(JVal::as_arr) {
            for (si, sec_v) in sec_arr.iter().take(MAX_SECTIONS).enumerate() {
                let sec_id = sec_v
                    .get("id")
                    .and_then(JVal::as_i64)
                    .unwrap_or(max_id as i64)
                    .max(1) as u32;
                max_id = max_id.max(sec_id.saturating_add(1));
                let sec_name = String::from(
                    sec_v
                        .get("name")
                        .and_then(JVal::as_str)
                        .unwrap_or("Section"),
                );
                let sec_color = sec_v
                    .get("color")
                    .and_then(JVal::as_str)
                    .map(NotebookColor::from_key)
                    .unwrap_or_else(|| NotebookColor::by_index(si));

                let mut pages = Vec::new();
                if let Some(page_arr) = sec_v.get("pages").and_then(JVal::as_arr) {
                    for p_v in page_arr.iter().take(MAX_PAGES) {
                        let p_id = p_v
                            .get("id")
                            .and_then(JVal::as_i64)
                            .unwrap_or(max_id as i64)
                            .max(1) as u32;
                        max_id = max_id.max(p_id.saturating_add(1));
                        let title = String::from(
                            p_v.get("title")
                                .and_then(JVal::as_str)
                                .unwrap_or("Untitled Page"),
                        );
                        let created_at = String::from(
                            p_v.get("created_at")
                                .and_then(JVal::as_str)
                                .unwrap_or("2026-12-25 09:00"),
                        );
                        let updated_at = String::from(
                            p_v.get("updated_at")
                                .and_then(JVal::as_str)
                                .unwrap_or(&created_at),
                        );
                        let mut tags = Vec::new();
                        if let Some(tag_arr) = p_v.get("tags").and_then(JVal::as_arr) {
                            for tv in tag_arr.iter().take(12) {
                                if let Some(ts) = tv.as_str() {
                                    if !ts.is_empty() {
                                        tags.push(String::from(ts));
                                    }
                                }
                            }
                        }
                        let mut blocks = Vec::new();
                        if let Some(blk_arr) = p_v.get("blocks").and_then(JVal::as_arr) {
                            for b_v in blk_arr.iter().take(MAX_BLOCKS_PER_PAGE) {
                                let b_id = b_v
                                    .get("id")
                                    .and_then(JVal::as_i64)
                                    .unwrap_or(max_id as i64)
                                    .max(1) as u32;
                                max_id = max_id.max(b_id.saturating_add(1));
                                let b_title = String::from(
                                    b_v.get("title")
                                        .and_then(JVal::as_str)
                                        .unwrap_or("Card"),
                                );
                                let x = b_v.get("x").and_then(JVal::as_i64).unwrap_or(16) as i32;
                                let y = b_v.get("y").and_then(JVal::as_i64).unwrap_or(16) as i32;
                                let w = b_v
                                    .get("w")
                                    .and_then(JVal::as_i64)
                                    .unwrap_or(280)
                                    .clamp(140, 620) as i32;
                                let h = b_v
                                    .get("h")
                                    .and_then(JVal::as_i64)
                                    .unwrap_or(120)
                                    .clamp(76, 480) as i32;
                                let kind_str =
                                    b_v.get("kind").and_then(JVal::as_str).unwrap_or("note");
                                let kind = match kind_str {
                                    "checklist" => {
                                        let mut items = Vec::new();
                                        if let Some(iarr) =
                                            b_v.get("items").and_then(JVal::as_arr)
                                        {
                                            for iv in iarr.iter().take(MAX_CHECKLIST_ITEMS) {
                                                let txt = iv
                                                    .get("text")
                                                    .and_then(JVal::as_str)
                                                    .unwrap_or("");
                                                let chk = iv
                                                    .get("checked")
                                                    .and_then(JVal::as_bool)
                                                    .unwrap_or(false);
                                                items.push(ChecklistItem::new(txt, chk));
                                            }
                                        }
                                        BlockKind::Checklist { items }
                                    }
                                    "code" => BlockKind::Code {
                                        language: String::from(
                                            b_v.get("language")
                                                .and_then(JVal::as_str)
                                                .unwrap_or("rust"),
                                        ),
                                        code: String::from(
                                            b_v.get("code")
                                                .and_then(JVal::as_str)
                                                .unwrap_or(""),
                                        ),
                                    },
                                    "sticky" => BlockKind::Sticky {
                                        color: b_v
                                            .get("sticky_color")
                                            .and_then(JVal::as_str)
                                            .map(StickyColor::from_key)
                                            .unwrap_or(StickyColor::Yellow),
                                        body: String::from(
                                            b_v.get("body")
                                                .and_then(JVal::as_str)
                                                .unwrap_or(""),
                                        ),
                                    },
                                    "table" => {
                                        let mut rows = Vec::new();
                                        if let Some(rarr) =
                                            b_v.get("rows").and_then(JVal::as_arr)
                                        {
                                            for rv in rarr.iter().take(MAX_TABLE_ROWS) {
                                                if let Some(carr) = rv.as_arr() {
                                                    let mut row = Vec::new();
                                                    for cv in carr.iter().take(MAX_TABLE_COLS) {
                                                        row.push(String::from(
                                                            cv.as_str().unwrap_or(""),
                                                        ));
                                                    }
                                                    if !row.is_empty() {
                                                        rows.push(row);
                                                    }
                                                }
                                            }
                                        }
                                        if rows.is_empty() {
                                            rows.push(vec![
                                                String::from("Col A"),
                                                String::from("Col B"),
                                            ]);
                                        }
                                        BlockKind::Table { rows }
                                    }
                                    "sketch" => {
                                        let mut strokes = Vec::new();
                                        if let Some(sarr) =
                                            b_v.get("strokes").and_then(JVal::as_arr)
                                        {
                                            for sv in sarr.iter().take(MAX_SKETCH_STROKES) {
                                                let col = sv
                                                    .get("color")
                                                    .and_then(JVal::as_i64)
                                                    .unwrap_or(0x0025_63EB)
                                                    as u32;
                                                let mut pts = Vec::new();
                                                if let Some(parr) =
                                                    sv.get("points").and_then(JVal::as_arr)
                                                {
                                                    for pv in parr.iter().take(MAX_SKETCH_POINTS) {
                                                        if let Some(pair) = pv.as_arr() {
                                                            if pair.len() >= 2 {
                                                                let px = pair[0]
                                                                    .as_i64()
                                                                    .unwrap_or(0)
                                                                    .clamp(-2000, 2000)
                                                                    as i16;
                                                                let py = pair[1]
                                                                    .as_i64()
                                                                    .unwrap_or(0)
                                                                    .clamp(-2000, 2000)
                                                                    as i16;
                                                                pts.push((px, py));
                                                            }
                                                        }
                                                    }
                                                }
                                                if !pts.is_empty() {
                                                    strokes.push(SketchStroke {
                                                        color_xrgb: col,
                                                        points: pts,
                                                    });
                                                }
                                            }
                                        }
                                        BlockKind::Sketch { strokes }
                                    }
                                    _ => BlockKind::Note {
                                        body: String::from(
                                            b_v.get("body")
                                                .and_then(JVal::as_str)
                                                .unwrap_or(""),
                                        ),
                                    },
                                };
                                blocks.push(NoteBlock {
                                    id: b_id,
                                    title: b_title,
                                    x,
                                    y,
                                    w,
                                    h,
                                    kind,
                                });
                            }
                        }
                        pages.push(NotePage {
                            id: p_id,
                            title,
                            created_at,
                            updated_at,
                            tags,
                            blocks,
                        });
                    }
                }
                sections.push(NoteSection {
                    id: sec_id,
                    name: sec_name,
                    color: sec_color,
                    pages,
                });
            }
        }
        notebooks.push(Notebook {
            id: nb_id,
            name: nb_name,
            color: nb_color,
            sections,
        });
    }

    if notebooks.is_empty() {
        return Err(String::from("Workspace JSON contains no notebooks"));
    }
    Ok(Workspace {
        version,
        next_id: max_id,
        notebooks,
    })
}

// ===========================================================================
// 2. GFM Markdown Export & Markdown/Text Import
// ===========================================================================

pub fn export_page_markdown(page: &NotePage, notebook_name: &str, section_name: &str) -> String {
    let mut out = String::with_capacity(1024);
    out.push_str(&format!("# {}\n\n", page.title));
    out.push_str(&format!(
        "_Notebook: {} / {} | Created: {}_",
        notebook_name, section_name, page.created_at
    ));
    if !page.tags.is_empty() {
        out.push_str(" | Tags: ");
        for (i, t) in page.tags.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            out.push_str(t);
        }
    }
    out.push_str("\n\n");

    for blk in &page.blocks {
        out.push_str(&format!("## {}\n\n", blk.title));
        match &blk.kind {
            BlockKind::Note { body } => {
                out.push_str(body.trim_end());
                out.push_str("\n\n");
            }
            BlockKind::Checklist { items } => {
                for it in items {
                    let mark = if it.checked { "x" } else { " " };
                    out.push_str(&format!("- [{}] {}\n", mark, it.text));
                }
                out.push('\n');
            }
            BlockKind::Code { language, code } => {
                out.push_str(&format!("```{}\n{}\n```\n\n", language, code.trim_end()));
            }
            BlockKind::Sticky { color, body } => {
                out.push_str(&format!("> **[Sticky: {}]**\n", color.label()));
                for line in body.lines() {
                    out.push_str(&format!("> {line}\n"));
                }
                out.push('\n');
            }
            BlockKind::Table { rows } => {
                if let Some(header) = rows.first() {
                    let cols = header.len().max(1);
                    out.push('|');
                    for cell in header {
                        out.push_str(&format!(" {} |", cell.replace('|', "\\|")));
                    }
                    out.push('\n');
                    out.push('|');
                    for _ in 0..cols {
                        out.push_str(" --- |");
                    }
                    out.push('\n');
                    for row in rows.iter().skip(1) {
                        out.push('|');
                        for c in 0..cols {
                            let val = row.get(c).map(|s| s.as_str()).unwrap_or("");
                            out.push_str(&format!(" {} |", val.replace('|', "\\|")));
                        }
                        out.push('\n');
                    }
                    out.push('\n');
                }
            }
            BlockKind::Sketch { strokes } => {
                let pts: usize = strokes.iter().map(|s| s.points.len()).sum();
                out.push_str(&format!(
                    "_Freehand Ink Sketch: {} vector stroke(s), {} point(s) (see HTML/PDF export for full vector rendering)._\n\n",
                    strokes.len(),
                    pts
                ));
            }
        }
    }
    out
}

#[cfg(not(target_os = "none"))]
pub fn export_section_markdown(notebook_name: &str, section: &NoteSection) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str(&format!(
        "<!-- NoteStudio Pro Section Export: {} / {} -->\n\n",
        notebook_name, section.name
    ));
    for (i, page) in section.pages.iter().enumerate() {
        if i > 0 {
            out.push_str("---\n\n");
        }
        out.push_str(&export_page_markdown(page, notebook_name, &section.name));
    }
    out
}

/// Import `.md` or `.txt` into a structured `NotePage` with auto-arranged canvas cards.
pub fn import_markdown_as_page(ws: &mut Workspace, fallback_title: &str, raw: &str) -> NotePage {
    let mut title = String::from(fallback_title);
    let mut tags: Vec<String> = Vec::new();
    let mut blocks: Vec<NoteBlock> = Vec::new();

    let mut cur_heading = String::from("Notes");
    let mut prose_lines: Vec<String> = Vec::new();
    let mut checklist_items: Vec<ChecklistItem> = Vec::new();
    let mut sticky_lines: Vec<String> = Vec::new();
    let mut sticky_color = StickyColor::Yellow;
    let mut table_rows: Vec<Vec<String>> = Vec::new();

    let lines: Vec<&str> = raw.lines().collect();
    let mut i = 0usize;
    let mut next_slot = 0usize;

    let mut push_card = |ws: &mut Workspace, card_title: String, kind: BlockKind| {
        if blocks.len() >= MAX_BLOCKS_PER_PAGE {
            return;
        }
        let col = (next_slot % 2) as i32;
        let row = (next_slot / 2) as i32;
        let x = 16 + col * 316;
        let y = 16 + row * 156;
        let h = match &kind {
            BlockKind::Checklist { items } => (58 + items.len() as i32 * 22).clamp(108, 220),
            BlockKind::Table { rows } => (54 + rows.len() as i32 * 22).clamp(108, 220),
            BlockKind::Sticky { .. } => 112,
            _ => 136,
        };
        blocks.push(NoteBlock {
            id: ws.alloc_id(),
            title: card_title,
            x,
            y,
            w: 300,
            h,
            kind,
        });
        next_slot += 1;
    };

    let flush_pending = |ws: &mut Workspace,
                         cur_heading: &str,
                         prose_lines: &mut Vec<String>,
                         checklist_items: &mut Vec<ChecklistItem>,
                         sticky_lines: &mut Vec<String>,
                         sticky_color: StickyColor,
                         table_rows: &mut Vec<Vec<String>>,
                         push_card: &mut dyn FnMut(&mut Workspace, String, BlockKind)| {
        if !prose_lines.is_empty() {
            let body = prose_lines.join("\n").trim().into();
            prose_lines.clear();
            if !String::is_empty(&body) {
                push_card(ws, String::from(cur_heading), BlockKind::Note { body });
            }
        }
        if !checklist_items.is_empty() {
            let items = core::mem::take(checklist_items);
            push_card(ws, String::from(cur_heading), BlockKind::Checklist { items });
        }
        if !sticky_lines.is_empty() {
            let body = sticky_lines.join("\n").trim().into();
            sticky_lines.clear();
            if !String::is_empty(&body) {
                push_card(
                    ws,
                    String::from(cur_heading),
                    BlockKind::Sticky {
                        color: sticky_color,
                        body,
                    },
                );
            }
        }
        if !table_rows.is_empty() {
            let rows = core::mem::take(table_rows);
            push_card(ws, String::from(cur_heading), BlockKind::Table { rows });
        }
    };

    let mut saw_h1 = false;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        // Extract #tags from metadata or inline tag tokens
        for word in trimmed.split_whitespace() {
            let clean = word.trim_matches(|c: char| matches!(c, '_' | ',' | '.' | ';'));
            if clean.starts_with('#')
                && clean.len() >= 2
                && clean[1..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                let low = crate::model::to_ascii_lower(clean);
                if !tags.iter().any(|t| t == &low) && tags.len() < 8 {
                    tags.push(low);
                }
            }
        }

        // Fenced code block ```lang
        if let Some(rest) = trimmed.strip_prefix("```") {
            flush_pending(
                ws,
                &cur_heading,
                &mut prose_lines,
                &mut checklist_items,
                &mut sticky_lines,
                sticky_color,
                &mut table_rows,
                &mut push_card,
            );
            let lang = rest.trim();
            let lang = if lang.is_empty() { "text" } else { lang };
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1; // consume closing ```
            }
            push_card(
                ws,
                cur_heading.clone(),
                BlockKind::Code {
                    language: String::from(lang),
                    code: code_lines.join("\n"),
                },
            );
            continue;
        }

        // H1 page title
        if !saw_h1 {
            if let Some(h1) = trimmed.strip_prefix("# ") {
                let h1 = h1.trim();
                if !h1.is_empty() {
                    title = String::from(h1);
                    saw_h1 = true;
                    i += 1;
                    continue;
                }
            }
        }

        // Skip our own metadata line `_Notebook: ..._`
        if trimmed.starts_with("_Notebook:") && trimmed.ends_with('_') {
            i += 1;
            continue;
        }

        // H2 / H3 starts a new card
        if let Some(h) = trimmed
            .strip_prefix("## ")
            .or_else(|| trimmed.strip_prefix("### "))
        {
            flush_pending(
                ws,
                &cur_heading,
                &mut prose_lines,
                &mut checklist_items,
                &mut sticky_lines,
                sticky_color,
                &mut table_rows,
                &mut push_card,
            );
            cur_heading = String::from(h.trim());
            sticky_color = StickyColor::Yellow;
            i += 1;
            continue;
        }

        // GFM Task List item: `- [x] ...`, `- [X] ...`, `- [ ] ...`, `* [x] ...`
        if let Some(rest) = trimmed
            .strip_prefix("- [")
            .or_else(|| trimmed.strip_prefix("* ["))
        {
            if rest.len() >= 3 && rest.as_bytes()[1] == b']' {
                let checked = matches!(rest.as_bytes()[0], b'x' | b'X');
                let txt = rest[2..].trim();
                if !prose_lines.is_empty() || !sticky_lines.is_empty() || !table_rows.is_empty() {
                    flush_pending(
                        ws,
                        &cur_heading,
                        &mut prose_lines,
                        &mut checklist_items,
                        &mut sticky_lines,
                        sticky_color,
                        &mut table_rows,
                        &mut push_card,
                    );
                }
                if checklist_items.len() < MAX_CHECKLIST_ITEMS {
                    checklist_items.push(ChecklistItem::new(txt, checked));
                }
                i += 1;
                continue;
            }
        }

        // Blockquote -> Sticky callout card
        if let Some(q) = trimmed.strip_prefix('>') {
            let qt = q.trim();
            if qt.starts_with("**[Sticky:") && qt.ends_with("]**") {
                let col_name = qt
                    .trim_start_matches("**[Sticky:")
                    .trim_end_matches("]**")
                    .trim();
                sticky_color = StickyColor::from_key(col_name);
            } else {
                if !prose_lines.is_empty()
                    || !checklist_items.is_empty()
                    || !table_rows.is_empty()
                {
                    flush_pending(
                        ws,
                        &cur_heading,
                        &mut prose_lines,
                        &mut checklist_items,
                        &mut sticky_lines,
                        sticky_color,
                        &mut table_rows,
                        &mut push_card,
                    );
                }
                sticky_lines.push(String::from(qt));
            }
            i += 1;
            continue;
        }

        // Markdown pipe table row
        if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.len() >= 3 {
            let inner = &trimmed[1..trimmed.len() - 1];
            let cells: Vec<String> = inner
                .split('|')
                .take(MAX_TABLE_COLS)
                .map(|c| String::from(c.trim()))
                .collect();
            let is_sep = cells
                .iter()
                .all(|c| !c.is_empty() && c.bytes().all(|b| matches!(b, b'-' | b':' | b' ')));
            if !is_sep && !cells.is_empty() {
                if !prose_lines.is_empty()
                    || !checklist_items.is_empty()
                    || !sticky_lines.is_empty()
                {
                    flush_pending(
                        ws,
                        &cur_heading,
                        &mut prose_lines,
                        &mut checklist_items,
                        &mut sticky_lines,
                        sticky_color,
                        &mut table_rows,
                        &mut push_card,
                    );
                }
                if table_rows.len() < MAX_TABLE_ROWS {
                    table_rows.push(cells);
                }
            }
            i += 1;
            continue;
        }

        if trimmed.is_empty() {
            if !checklist_items.is_empty() || !sticky_lines.is_empty() || !table_rows.is_empty() {
                flush_pending(
                    ws,
                    &cur_heading,
                    &mut prose_lines,
                    &mut checklist_items,
                    &mut sticky_lines,
                    sticky_color,
                    &mut table_rows,
                    &mut push_card,
                );
            } else if !prose_lines.is_empty() {
                prose_lines.push(String::new());
            }
            i += 1;
            continue;
        }

        prose_lines.push(String::from(line));
        i += 1;
    }

    flush_pending(
        ws,
        &cur_heading,
        &mut prose_lines,
        &mut checklist_items,
        &mut sticky_lines,
        sticky_color,
        &mut table_rows,
        &mut push_card,
    );

    if blocks.is_empty() {
        blocks.push(NoteBlock {
            id: ws.alloc_id(),
            title: String::from("Imported Note"),
            x: 16,
            y: 16,
            w: 360,
            h: 140,
            kind: BlockKind::Note {
                body: String::from(raw.trim()),
            },
        });
    }

    NotePage {
        id: ws.alloc_id(),
        title,
        created_at: String::from("2026-12-25 12:00"),
        updated_at: String::from("2026-12-25 12:00"),
        tags,
        blocks,
    }
}

// ===========================================================================
// 3. Standalone Styled HTML5 Export (with inline SVG for Sketch cards!)
// ===========================================================================

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn hex_color(xrgb: u32) -> String {
    format!("#{:06x}", xrgb & 0x00FF_FFFF)
}

fn render_block_html(out: &mut String, blk: &NoteBlock) {
    match &blk.kind {
        BlockKind::Note { body } => {
            out.push_str("<article class=\"card card-note\">");
            out.push_str(&format!("<h2>{}</h2>", escape_html(&blk.title)));
            out.push_str(&format!(
                "<p class=\"body\">{}</p></article>\n",
                escape_html(body).replace('\n', "<br>")
            ));
        }
        BlockKind::Checklist { items } => {
            let done = items.iter().filter(|it| it.checked).count();
            let pct = if items.is_empty() {
                0
            } else {
                (done * 100) / items.len()
            };
            out.push_str("<article class=\"card card-check\">");
            out.push_str(&format!(
                "<h2>{} <span class=\"badge\">{}/{} ({}%)</span></h2>",
                escape_html(&blk.title),
                done,
                items.len(),
                pct
            ));
            out.push_str(&format!(
                "<div class=\"bar\"><div class=\"bar-fill\" style=\"width:{}%\"></div></div>",
                pct
            ));
            out.push_str("<ul class=\"checklist\">");
            for it in items {
                let cls = if it.checked { "done" } else { "open" };
                let chk = if it.checked { "checked" } else { "" };
                out.push_str(&format!(
                    "<li class=\"{cls}\"><input type=\"checkbox\" disabled {chk}> <span>{}</span></li>",
                    escape_html(&it.text)
                ));
            }
            out.push_str("</ul></article>\n");
        }
        BlockKind::Code { language, code } => {
            out.push_str("<article class=\"card card-code\">");
            out.push_str(&format!(
                "<h2>{} <span class=\"lang\">{}</span></h2>",
                escape_html(&blk.title),
                escape_html(language)
            ));
            out.push_str(&format!(
                "<pre><code>{}</code></pre></article>\n",
                escape_html(code)
            ));
        }
        BlockKind::Sticky { color, body } => {
            let (bg, accent, _, _) = color.palette_xrgb();
            out.push_str(&format!(
                "<article class=\"card card-sticky\" style=\"background:{};border-left:5px solid {}\">",
                hex_color(bg),
                hex_color(accent)
            ));
            out.push_str(&format!("<h2>{}</h2>", escape_html(&blk.title)));
            out.push_str(&format!(
                "<p class=\"body\">{}</p></article>\n",
                escape_html(body).replace('\n', "<br>")
            ));
        }
        BlockKind::Table { rows } => {
            out.push_str("<article class=\"card card-table\">");
            out.push_str(&format!("<h2>{}</h2><table>", escape_html(&blk.title)));
            for (ri, row) in rows.iter().enumerate() {
                out.push_str("<tr>");
                let tag = if ri == 0 { "th" } else { "td" };
                for cell in row {
                    out.push_str(&format!("<{tag}>{}</{tag}>", escape_html(cell)));
                }
                out.push_str("</tr>");
            }
            out.push_str("</table></article>\n");
        }
        BlockKind::Sketch { strokes } => {
            out.push_str("<article class=\"card card-sketch\">");
            out.push_str(&format!("<h2>{}</h2>", escape_html(&blk.title)));
            out.push_str("<svg viewBox=\"0 0 296 116\" width=\"100%\" height=\"130\" xmlns=\"http://www.w3.org/2000/svg\" class=\"sketch-svg\">");
            out.push_str("<rect x=\"0\" y=\"0\" width=\"296\" height=\"116\" fill=\"#f8fafc\" rx=\"6\"/>");
            for st in strokes {
                if st.points.len() >= 2 {
                    let mut pts = String::new();
                    for (idx, &(px, py)) in st.points.iter().enumerate() {
                        if idx > 0 {
                            pts.push(' ');
                        }
                        pts.push_str(&format!("{px},{py}"));
                    }
                    out.push_str(&format!(
                        "<polyline fill=\"none\" stroke=\"{}\" stroke-width=\"2.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" points=\"{}\"/>",
                        hex_color(st.color_xrgb),
                        pts
                    ));
                }
            }
            out.push_str("</svg></article>\n");
        }
    }
}

pub fn export_page_html(
    page: &NotePage,
    notebook_name: &str,
    section_name: &str,
    accent_xrgb: u32,
) -> String {
    let mut out = String::with_capacity(3072);
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str(&format!(
        "<title>{} — NoteStudio Pro</title>\n",
        escape_html(&page.title)
    ));
    out.push_str("<style>\n");
    out.push_str("body{font-family:system-ui,-apple-system,sans-serif;background:#f1f5f9;color:#0f172a;margin:0;padding:24px;}\n");
    out.push_str(".wrap{max-width:920px;margin:0 auto;}\n");
    out.push_str(&format!(
        "header{{background:#fff;border-top:5px solid {};border-radius:10px;padding:18px 22px;margin-bottom:18px;box-shadow:0 2px 8px rgba(15,23,42,.08);}}\n",
        hex_color(accent_xrgb)
    ));
    out.push_str("header h1{margin:0 0 6px;font-size:24px;}\n");
    out.push_str(".meta{color:#475569;font-size:13px;}\n");
    out.push_str(".tag{display:inline-block;background:#e0f2fe;color:#0369a1;padding:2px 8px;border-radius:12px;margin-left:6px;font-size:12px;}\n");
    out.push_str(".grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(320px,1fr));gap:16px;}\n");
    out.push_str(".card{background:#fff;border:1px solid #cbd5e1;border-radius:10px;padding:14px 16px;box-shadow:0 2px 6px rgba(15,23,42,.06);}\n");
    out.push_str(".card h2{margin:0 0 10px;font-size:16px;display:flex;justify-content:space-between;align-items:center;}\n");
    out.push_str(".badge,.lang{font-size:11px;background:#e2e8f0;color:#334155;padding:2px 7px;border-radius:8px;}\n");
    out.push_str(".body{margin:0;line-height:1.5;font-size:14px;}\n");
    out.push_str(".bar{height:7px;background:#e2e8f0;border-radius:4px;overflow:hidden;margin-bottom:10px;}\n");
    out.push_str(".bar-fill{height:100%;background:#10b981;}\n");
    out.push_str(".checklist{list-style:none;padding:0;margin:0;}\n");
    out.push_str(".checklist li{padding:3px 0;font-size:14px;}\n");
    out.push_str(".checklist li.done span{text-decoration:line-through;color:#64748b;}\n");
    out.push_str("pre{background:#0f172a;color:#e2e8f0;padding:12px;border-radius:8px;overflow:auto;margin:0;font-size:13px;}\n");
    out.push_str("table{width:100%;border-collapse:collapse;font-size:13px;}\n");
    out.push_str("th,td{border:1px solid #cbd5e1;padding:6px 8px;text-align:left;}\n");
    out.push_str("th{background:#f1f5f9;font-weight:600;}\n");
    out.push_str(".sketch-svg{border:1px solid #e2e8f0;border-radius:6px;display:block;}\n");
    out.push_str("</style>\n</head>\n<body>\n<div class=\"wrap\">\n<header>");
    out.push_str(&format!("<h1>{}</h1>", escape_html(&page.title)));
    out.push_str(&format!(
        "<div class=\"meta\">{} / {} &bull; Created {}",
        escape_html(notebook_name),
        escape_html(section_name),
        escape_html(&page.created_at)
    ));
    for t in &page.tags {
        out.push_str(&format!("<span class=\"tag\">{}</span>", escape_html(t)));
    }
    out.push_str("</div></header>\n<main class=\"grid\">\n");
    for blk in &page.blocks {
        render_block_html(&mut out, blk);
    }
    out.push_str("</main>\n</div>\n</body>\n</html>\n");
    out
}

// ===========================================================================
// 4. Multi-Page A4 PDF 1.4 Export via `studio_io::PdfDoc`
// ===========================================================================

fn wrap_ascii_lines(text: &str, max_chars: usize) -> Vec<String> {
    let cap = max_chars.max(12);
    let mut out = Vec::new();
    for para in text.lines() {
        if para.trim().is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in para.split_whitespace() {
            if cur.is_empty() {
                if word.len() <= cap {
                    cur.push_str(word);
                } else {
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        if chunk.len() >= cap {
                            out.push(core::mem::take(&mut chunk));
                        }
                        chunk.push(ch);
                    }
                    cur = chunk;
                }
            } else if cur.len() + 1 + word.len() <= cap {
                cur.push(' ');
                cur.push_str(word);
            } else {
                out.push(core::mem::take(&mut cur));
                cur.push_str(word);
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn draw_page_header_pdf(
    pdf_page: &mut PdfPage,
    notebook_name: &str,
    section_name: &str,
    page: &NotePage,
    accent: PdfColor,
    page_num: usize,
) -> i32 {
    pdf_page.fill_rect(36, 32, 523, 46, accent);
    pdf_page.draw_text(
        48,
        54,
        15,
        PdfFont::HelveticaBold,
        PdfColor::rgb(255, 255, 255),
        &page.title,
    );
    let sub = format!(
        "{} / {}  |  {}  {}",
        notebook_name,
        section_name,
        page.created_at,
        page.tags.join(" ")
    );
    pdf_page.draw_text(
        48,
        70,
        9,
        PdfFont::Helvetica,
        PdfColor::rgb(226, 238, 255),
        &sub,
    );
    // Footer
    pdf_page.draw_line(36, 804, 559, 804, PdfColor::rgb(203, 213, 225), 6);
    pdf_page.draw_text(
        36,
        820,
        8,
        PdfFont::Helvetica,
        PdfColor::rgb(100, 116, 139),
        &format!("NoteStudio Pro — FreeModOS  |  Page {page_num}"),
    );
    96
}

fn estimate_block_pdf_height(blk: &NoteBlock) -> i32 {
    match &blk.kind {
        BlockKind::Note { body } | BlockKind::Sticky { body, .. } => {
            let lines = wrap_ascii_lines(body, 74).len() as i32;
            34 + lines * 14 + 12
        }
        BlockKind::Checklist { items } => 46 + (items.len() as i32).max(1) * 16 + 10,
        BlockKind::Code { code, .. } => {
            let lines = code.lines().count().max(1) as i32;
            36 + lines * 13 + 12
        }
        BlockKind::Table { rows } => 34 + (rows.len() as i32).max(1) * 18 + 12,
        BlockKind::Sketch { .. } => 156,
    }
}

fn render_note_page_into_pdf(
    doc: &mut PdfDoc,
    notebook_name: &str,
    section_name: &str,
    accent: PdfColor,
    page: &NotePage,
) {
    let mut cur_page = PdfPage::a4();
    let mut page_num = doc.pages.len() + 1;
    let mut y = draw_page_header_pdf(&mut cur_page, notebook_name, section_name, page, accent, page_num);

    for blk in &page.blocks {
        let est_h = estimate_block_pdf_height(blk);
        if y + est_h > 792 && y > 110 {
            doc.add_page(cur_page);
            cur_page = PdfPage::a4();
            page_num = doc.pages.len() + 1;
            y = draw_page_header_pdf(
                &mut cur_page,
                notebook_name,
                section_name,
                page,
                accent,
                page_num,
            );
        }

        let x = 36;
        let w = 523;
        match &blk.kind {
            BlockKind::Note { body } => {
                let lines = wrap_ascii_lines(body, 74);
                let h = 30 + (lines.len() as i32) * 14 + 10;
                cur_page.fill_rect(x, y, w, h, PdfColor::rgb(250, 251, 253));
                cur_page.stroke_rect(x, y, w, h, PdfColor::rgb(203, 213, 225), 8);
                cur_page.draw_text(
                    x + 12,
                    y + 20,
                    11,
                    PdfFont::HelveticaBold,
                    PdfColor::rgb(15, 23, 42),
                    &blk.title,
                );
                let mut ly = y + 36;
                for line in &lines {
                    cur_page.draw_text(
                        x + 12,
                        ly,
                        10,
                        PdfFont::Helvetica,
                        PdfColor::rgb(51, 65, 85),
                        line,
                    );
                    ly += 14;
                }
                y += h + 12;
            }
            BlockKind::Checklist { items } => {
                let done = items.iter().filter(|it| it.checked).count();
                let pct = if items.is_empty() {
                    0
                } else {
                    (done * 100) / items.len()
                };
                let h = 44 + (items.len() as i32).max(1) * 16 + 8;
                cur_page.fill_rect(x, y, w, h, PdfColor::rgb(248, 252, 250));
                cur_page.stroke_rect(x, y, w, h, PdfColor::rgb(167, 243, 208), 8);
                cur_page.draw_text(
                    x + 12,
                    y + 19,
                    11,
                    PdfFont::HelveticaBold,
                    PdfColor::rgb(15, 23, 42),
                    &format!("{}  ({}/{} - {}%)", blk.title, done, items.len(), pct),
                );
                // Progress bar
                cur_page.fill_rect(x + 12, y + 26, w - 24, 6, PdfColor::rgb(226, 232, 240));
                let fill_w = ((w - 24) * pct as i32) / 100;
                if fill_w > 0 {
                    cur_page.fill_rect(x + 12, y + 26, fill_w, 6, PdfColor::rgb(16, 185, 129));
                }
                let mut ly = y + 46;
                for it in items {
                    let bx = x + 14;
                    let by = ly - 8;
                    if it.checked {
                        cur_page.fill_rect(bx, by, 9, 9, PdfColor::rgb(16, 185, 129));
                        cur_page.draw_text(
                            bx + 1,
                            ly,
                            8,
                            PdfFont::HelveticaBold,
                            PdfColor::rgb(255, 255, 255),
                            "x",
                        );
                    } else {
                        cur_page.stroke_rect(bx, by, 9, 9, PdfColor::rgb(100, 116, 139), 8);
                    }
                    cur_page.draw_text(
                        x + 30,
                        ly,
                        10,
                        if it.checked {
                            PdfFont::HelveticaOblique
                        } else {
                            PdfFont::Helvetica
                        },
                        if it.checked {
                            PdfColor::rgb(100, 116, 139)
                        } else {
                            PdfColor::rgb(15, 23, 42)
                        },
                        &it.text,
                    );
                    ly += 16;
                }
                y += h + 12;
            }
            BlockKind::Code { language, code } => {
                let code_lines: Vec<&str> = code.lines().collect();
                let h = 32 + (code_lines.len().max(1) as i32) * 13 + 10;
                cur_page.fill_rect(x, y, w, h, PdfColor::rgb(15, 23, 42));
                cur_page.draw_text(
                    x + 12,
                    y + 19,
                    10,
                    PdfFont::HelveticaBold,
                    PdfColor::rgb(148, 163, 184),
                    &format!("{}  [{}]", blk.title, language),
                );
                let mut ly = y + 36;
                for line in &code_lines {
                    cur_page.draw_text(
                        x + 12,
                        ly,
                        9,
                        PdfFont::Courier,
                        PdfColor::rgb(226, 232, 240),
                        line,
                    );
                    ly += 13;
                }
                y += h + 12;
            }
            BlockKind::Sticky { color, body } => {
                let (bg_x, acc_x, _, _) = color.palette_xrgb();
                let lines = wrap_ascii_lines(body, 72);
                let h = 30 + (lines.len() as i32) * 14 + 10;
                cur_page.fill_rect(x, y, w, h, PdfColor::from_xrgb(bg_x));
                cur_page.fill_rect(x, y, 5, h, PdfColor::from_xrgb(acc_x));
                cur_page.draw_text(
                    x + 14,
                    y + 19,
                    11,
                    PdfFont::HelveticaBold,
                    PdfColor::rgb(30, 41, 59),
                    &format!("{} ({})", blk.title, color.label()),
                );
                let mut ly = y + 36;
                for line in &lines {
                    cur_page.draw_text(
                        x + 14,
                        ly,
                        10,
                        PdfFont::Helvetica,
                        PdfColor::rgb(51, 65, 85),
                        line,
                    );
                    ly += 14;
                }
                y += h + 12;
            }
            BlockKind::Table { rows } => {
                let row_h = 18;
                let h = 28 + (rows.len().max(1) as i32) * row_h + 6;
                cur_page.fill_rect(x, y, w, h, PdfColor::rgb(255, 255, 255));
                cur_page.stroke_rect(x, y, w, h, PdfColor::rgb(203, 213, 225), 8);
                cur_page.draw_text(
                    x + 10,
                    y + 18,
                    11,
                    PdfFont::HelveticaBold,
                    PdfColor::rgb(15, 23, 42),
                    &blk.title,
                );
                let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1) as i32;
                let col_w = (w - 20) / cols;
                let mut ry = y + 26;
                for (ri, row) in rows.iter().enumerate() {
                    if ri == 0 {
                        cur_page.fill_rect(x + 10, ry, col_w * cols, row_h, PdfColor::rgb(226, 232, 240));
                    }
                    cur_page.stroke_rect(x + 10, ry, col_w * cols, row_h, PdfColor::rgb(148, 163, 184), 5);
                    for (ci, cell) in row.iter().enumerate() {
                        let cx = x + 10 + (ci as i32) * col_w;
                        if ci > 0 {
                            cur_page.draw_line(
                                cx,
                                ry,
                                cx,
                                ry + row_h,
                                PdfColor::rgb(148, 163, 184),
                                5,
                            );
                        }
                        cur_page.draw_text(
                            cx + 5,
                            ry + 13,
                            9,
                            if ri == 0 {
                                PdfFont::HelveticaBold
                            } else {
                                PdfFont::Helvetica
                            },
                            PdfColor::rgb(15, 23, 42),
                            cell,
                        );
                    }
                    ry += row_h;
                }
                y += h + 12;
            }
            BlockKind::Sketch { strokes } => {
                let h = 148;
                cur_page.fill_rect(x, y, w, h, PdfColor::rgb(248, 250, 252));
                cur_page.stroke_rect(x, y, w, h, PdfColor::rgb(203, 213, 225), 8);
                cur_page.draw_text(
                    x + 12,
                    y + 19,
                    11,
                    PdfFont::HelveticaBold,
                    PdfColor::rgb(15, 23, 42),
                    &blk.title,
                );
                let ox = x + 16;
                let oy = y + 26;
                let pad_w = w - 32;
                let pad_h = h - 36;
                cur_page.fill_rect(ox, oy, pad_w, pad_h, PdfColor::rgb(255, 255, 255));
                cur_page.stroke_rect(ox, oy, pad_w, pad_h, PdfColor::rgb(226, 232, 240), 5);
                for st in strokes {
                    let col = PdfColor::from_xrgb(st.color_xrgb);
                    for pair in st.points.windows(2) {
                        let x1 = ox + ((pair[0].0 as i32) * pad_w) / 296;
                        let y1 = oy + ((pair[0].1 as i32) * pad_h) / 116;
                        let x2 = ox + ((pair[1].0 as i32) * pad_w) / 296;
                        let y2 = oy + ((pair[1].1 as i32) * pad_h) / 116;
                        cur_page.draw_line(
                            x1.clamp(ox, ox + pad_w),
                            y1.clamp(oy, oy + pad_h),
                            x2.clamp(ox, ox + pad_w),
                            y2.clamp(oy, oy + pad_h),
                            col,
                            18,
                        );
                    }
                }
                y += h + 12;
            }
        }
    }

    doc.add_page(cur_page);
}

#[cfg(not(target_os = "none"))]
pub fn export_page_pdf(
    page: &NotePage,
    notebook_name: &str,
    section_name: &str,
    accent_xrgb: u32,
) -> Vec<u8> {
    let mut doc = PdfDoc::new(&page.title);
    render_note_page_into_pdf(
        &mut doc,
        notebook_name,
        section_name,
        PdfColor::from_xrgb(accent_xrgb),
        page,
    );
    doc.finish()
}

/// Export an entire Notebook (all sections & pages) as a multi-page A4 PDF 1.4!
pub fn export_notebook_pdf(nb: &Notebook) -> Vec<u8> {
    let mut doc = PdfDoc::new(&nb.name);
    for sec in &nb.sections {
        let accent = PdfColor::from_xrgb(sec.color.xrgb());
        for page in &sec.pages {
            render_note_page_into_pdf(&mut doc, &nb.name, &sec.name, accent, page);
        }
    }
    doc.finish()
}
