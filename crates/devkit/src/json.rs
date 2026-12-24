//! Pure `no_std + alloc` RFC 8259 JSON parser, validator, formatter, minifier, and syntax tokenizer.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const MAX_JSON_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(String),
    Str(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    pub message: String,
    pub line: usize,
    pub col: usize,
    pub offset: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonStats {
    pub root_kind: &'static str,
    pub total_nodes: usize,
    pub object_keys: usize,
    pub array_items: usize,
    pub max_depth: usize,
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    col: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }

    fn err(&self, msg: impl Into<String>) -> JsonError {
        JsonError {
            message: msg.into(),
            line: self.line,
            col: self.col,
            offset: self.pos,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            match b {
                b' ' | b'\t' | b'\r' | b'\n' => {
                    self.bump();
                }
                _ => break,
            }
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        if depth > MAX_JSON_DEPTH {
            return Err(self.err("Maximum JSON nesting depth (64) exceeded"));
        }
        self.skip_ws();
        let Some(b) = self.peek() else {
            return Err(self.err("Unexpected end of input"));
        };
        match b {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(JsonValue::Str),
            b't' => self.expect_lit(b"true").map(|_| JsonValue::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JsonValue::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JsonValue::Null),
            b'-' | b'0'..=b'9' => self.parse_number().map(JsonValue::Number),
            _ => Err(self.err(format!(
                "Unexpected character '{}'",
                if b.is_ascii_graphic() { b as char } else { '?' }
            ))),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), JsonError> {
        for &expected in lit {
            match self.peek() {
                Some(b) if b == expected => {
                    self.bump();
                }
                _ => {
                    let s = core::str::from_utf8(lit).unwrap_or("literal");
                    return Err(self.err(format!("Expected '{s}'")));
                }
            }
        }
        Ok(())
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.bump(); // '{'
        self.skip_ws();
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.bump();
            return Ok(JsonValue::Object(entries));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.err("Expected string key in object"));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(self.err("Expected ':' after object key"));
            }
            self.bump();
            let val = self.parse_value(depth)?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.bump();
                }
                Some(b'}') => {
                    self.bump();
                    return Ok(JsonValue::Object(entries));
                }
                _ => return Err(self.err("Expected ',' or '}' in object")),
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.bump(); // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.bump();
            return Ok(JsonValue::Array(items));
        }
        loop {
            let val = self.parse_value(depth)?;
            items.push(val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.bump();
                }
                Some(b']') => {
                    self.bump();
                    return Ok(JsonValue::Array(items));
                }
                _ => return Err(self.err("Expected ',' or ']' in array")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        self.bump(); // opening '"'
        let mut out = String::new();
        while let Some(b) = self.peek() {
            match b {
                b'"' => {
                    self.bump();
                    return Ok(out);
                }
                b'\\' => {
                    self.bump();
                    let Some(esc) = self.bump() else {
                        return Err(self.err("Unterminated escape sequence"));
                    };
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
                            if (0xD800..=0xDBFF).contains(&code) {
                                // High surrogate: require low surrogate
                                if self.peek() == Some(b'\\') {
                                    self.bump();
                                    if self.bump() != Some(b'u') {
                                        return Err(self.err("Expected \\u low surrogate"));
                                    }
                                    let low = self.parse_hex4()?;
                                    if !(0xDC00..=0xDFFF).contains(&low) {
                                        return Err(self.err("Invalid UTF-16 low surrogate"));
                                    }
                                    let cp = 0x10000
                                        + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                    let ch = char::from_u32(cp)
                                        .ok_or_else(|| self.err("Invalid surrogate codepoint"))?;
                                    out.push(ch);
                                } else {
                                    return Err(self.err("Unpaired UTF-16 high surrogate"));
                                }
                            } else if let Some(ch) = char::from_u32(code as u32) {
                                out.push(ch);
                            } else {
                                return Err(self.err("Invalid \\uXXXX codepoint"));
                            }
                        }
                        _ => return Err(self.err("Invalid escape sequence in string")),
                    }
                }
                0x00..=0x1F => {
                    return Err(self.err("Unescaped control character in string"));
                }
                _ => {
                    // Decode UTF-8 char from remaining bytes safely
                    let rest = &self.bytes[self.pos..];
                    if let Ok(s) = core::str::from_utf8(rest) {
                        if let Some(ch) = s.chars().next() {
                            let len = ch.len_utf8();
                            for _ in 0..len {
                                self.bump();
                            }
                            out.push(ch);
                            continue;
                        }
                    }
                    self.bump();
                    out.push(char::REPLACEMENT_CHARACTER);
                }
            }
        }
        Err(self.err("Unterminated string literal"))
    }

    fn parse_hex4(&mut self) -> Result<u16, JsonError> {
        let mut val = 0u16;
        for _ in 0..4 {
            let Some(b) = self.bump() else {
                return Err(self.err("Truncated \\uXXXX escape"));
            };
            let digit = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(self.err("Invalid hex digit in \\uXXXX escape")),
            };
            val = (val << 4) | digit;
        }
        Ok(val)
    }

    fn parse_number(&mut self) -> Result<String, JsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.bump();
        }
        match self.peek() {
            Some(b'0') => {
                self.bump();
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.err("Leading zeros are not allowed in JSON numbers"));
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.bump();
                }
            }
            _ => return Err(self.err("Invalid JSON number")),
        }
        if self.peek() == Some(b'.') {
            self.bump();
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.err("Expected digit after decimal point"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.bump();
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.bump();
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.bump();
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.err("Expected digit in exponent"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.bump();
            }
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos]).unwrap_or("0");
        Ok(String::from(s))
    }
}

pub fn parse_json(input: &str) -> Result<JsonValue, JsonError> {
    let mut p = Parser::new(input);
    let val = p.parse_value(0)?;
    p.skip_ws();
    if p.peek().is_some() {
        return Err(p.err("Trailing tokens after JSON value"));
    }
    Ok(val)
}

pub fn sort_json_keys(val: &mut JsonValue) {
    match val {
        JsonValue::Object(entries) => {
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            for (_, v) in entries.iter_mut() {
                sort_json_keys(v);
            }
        }
        JsonValue::Array(items) => {
            for item in items.iter_mut() {
                sort_json_keys(item);
            }
        }
        _ => {}
    }
}

pub fn json_stats(val: &JsonValue) -> JsonStats {
    fn walk(v: &JsonValue, depth: usize, stats: &mut JsonStats) {
        stats.total_nodes += 1;
        if depth > stats.max_depth {
            stats.max_depth = depth;
        }
        match v {
            JsonValue::Object(entries) => {
                stats.object_keys += entries.len();
                for (_, child) in entries {
                    walk(child, depth + 1, stats);
                }
            }
            JsonValue::Array(items) => {
                stats.array_items += items.len();
                for child in items {
                    walk(child, depth + 1, stats);
                }
            }
            _ => {}
        }
    }

    let root_kind = match val {
        JsonValue::Object(_) => "Object",
        JsonValue::Array(_) => "Array",
        JsonValue::Str(_) => "String",
        JsonValue::Number(_) => "Number",
        JsonValue::Bool(_) => "Boolean",
        JsonValue::Null => "Null",
    };
    let mut stats = JsonStats {
        root_kind,
        total_nodes: 0,
        object_keys: 0,
        array_items: 0,
        max_depth: 1,
    };
    walk(val, 1, &mut stats);
    stats
}

fn write_escaped_string(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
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

pub fn format_json(val: &JsonValue, indent: Option<usize>) -> String {
    fn emit(v: &JsonValue, indent: Option<usize>, level: usize, out: &mut String) {
        match v {
            JsonValue::Null => out.push_str("null"),
            JsonValue::Bool(true) => out.push_str("true"),
            JsonValue::Bool(false) => out.push_str("false"),
            JsonValue::Number(n) => out.push_str(n),
            JsonValue::Str(s) => write_escaped_string(s, out),
            JsonValue::Array(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if let Some(step) = indent {
                        out.push('\n');
                        for _ in 0..((level + 1) * step) {
                            out.push(' ');
                        }
                    }
                    emit(item, indent, level + 1, out);
                }
                if let Some(step) = indent {
                    out.push('\n');
                    for _ in 0..(level * step) {
                        out.push(' ');
                    }
                }
                out.push(']');
            }
            JsonValue::Object(entries) => {
                if entries.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push('{');
                for (i, (k, child)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if let Some(step) = indent {
                        out.push('\n');
                        for _ in 0..((level + 1) * step) {
                            out.push(' ');
                        }
                    }
                    write_escaped_string(k, out);
                    out.push(':');
                    if indent.is_some() {
                        out.push(' ');
                    }
                    emit(child, indent, level + 1, out);
                }
                if let Some(step) = indent {
                    out.push('\n');
                    for _ in 0..(level * step) {
                        out.push(' ');
                    }
                }
                out.push('}');
            }
        }
    }

    let mut out = String::new();
    emit(val, indent, 0, &mut out);
    out
}

/// Token kind for lightweight JSON syntax highlighting on a single rendered line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonTokKind {
    Key,
    Str,
    Number,
    Keyword,
    Punct,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonSpan {
    pub start: usize,
    pub end: usize,
    pub kind: JsonTokKind,
}

pub fn tokenize_json_line(line: &str) -> Vec<JsonSpan> {
    let bytes = line.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b' ' || b == b'\t' {
            let start = i;
            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
            spans.push(JsonSpan { start, end: i, kind: JsonTokKind::Plain });
        } else if b == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            let mut look = i;
            while look < bytes.len() && bytes[look] == b' ' {
                look += 1;
            }
            let kind = if look < bytes.len() && bytes[look] == b':' {
                JsonTokKind::Key
            } else {
                JsonTokKind::Str
            };
            spans.push(JsonSpan { start, end: i, kind });
        } else if matches!(b, b'{' | b'}' | b'[' | b']' | b':' | b',') {
            spans.push(JsonSpan { start: i, end: i + 1, kind: JsonTokKind::Punct });
            i += 1;
        } else if b == b'-' || b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_digit()
                    || matches!(bytes[i], b'.' | b'e' | b'E' | b'+' | b'-'))
            {
                i += 1;
            }
            spans.push(JsonSpan { start, end: i, kind: JsonTokKind::Number });
        } else if b.is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if matches!(word, "true" | "false" | "null") {
                JsonTokKind::Keyword
            } else {
                JsonTokKind::Plain
            };
            spans.push(JsonSpan { start, end: i, kind });
        } else {
            let start = i;
            i += 1;
            while i < bytes.len() && !line.is_char_boundary(i) {
                i += 1;
            }
            spans.push(JsonSpan { start, end: i, kind: JsonTokKind::Plain });
        }
    }
    spans
}
