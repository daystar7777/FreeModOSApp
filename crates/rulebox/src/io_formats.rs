//! Lossless `no_std + alloc` JSON ruleset serializer/parser (`rules.json`),
//! GFM Markdown audit report exporter (`audit.md`), and RFC 4180 CSV log exporter (`audit.csv`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::model::{ConflictPolicy, FolderRule, MatchMode, PlanEntry, RuleAction};

// ===========================================================================
// JSON Escaping & Ruleset Serialization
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

/// Serializes the full RuleBox ruleset into valid, indented UTF-8 JSON.
pub fn serialize_rules_json(rules: &[FolderRule]) -> String {
    let mut out = String::from("{\n");
    out.push_str("  \"app\": \"RuleBox\",\n");
    out.push_str("  \"schema_version\": 1,\n");
    out.push_str("  \"safety_scope\": \"/home\",\n");
    out.push_str("  \"rules\": [\n");
    for (idx, r) in rules.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", r.id));
        out.push_str("      \"name\": ");
        push_json_str(&mut out, &r.name);
        out.push_str(",\n");
        out.push_str(&format!(
            "      \"enabled\": {},\n",
            if r.enabled { "true" } else { "false" }
        ));
        out.push_str("      \"watch_folder\": ");
        push_json_str(&mut out, &r.watch_folder);
        out.push_str(",\n");
        out.push_str("      \"match_mode\": ");
        push_json_str(&mut out, r.match_mode.as_str());
        out.push_str(",\n");
        out.push_str("      \"match_pattern\": ");
        push_json_str(&mut out, &r.match_pattern);
        out.push_str(",\n");
        out.push_str(&format!("      \"min_size_kib\": {},\n", r.min_size_kib));
        out.push_str(&format!("      \"max_size_kib\": {},\n", r.max_size_kib));
        out.push_str("      \"action\": ");
        push_json_str(&mut out, r.action.as_str());
        out.push_str(",\n");
        out.push_str("      \"dest_dir\": ");
        push_json_str(&mut out, &r.dest_dir);
        out.push_str(",\n");
        out.push_str("      \"rename_pattern\": ");
        push_json_str(&mut out, &r.rename_pattern);
        out.push_str(",\n");
        out.push_str("      \"conflict_policy\": ");
        push_json_str(&mut out, r.conflict_policy.as_str());
        out.push_str(",\n");
        out.push_str("      \"tag\": ");
        push_json_str(&mut out, &r.tag);
        out.push('\n');
        if idx + 1 < rules.len() {
            out.push_str("    },\n");
        } else {
            out.push_str("    }\n");
        }
    }
    out.push_str("  ]\n}\n");
    out
}

// ===========================================================================
// Minimal Self-Contained JSON Parser (`no_std`)
// ===========================================================================

#[derive(Debug, Clone)]
enum JVal {
    Null,
    Bool(bool),
    Num(u64),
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

    fn field(&self, key: &str) -> Option<&JVal> {
        let pairs = self.as_obj()?;
        pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Num(n) => Some(*n),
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
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Result<JVal, String> {
        if depth > 16 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        let b = self
            .peek()
            .ok_or_else(|| String::from("Unexpected EOF in JSON"))?;
        match b {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => self.parse_str().map(JVal::Str),
            b't' => self.parse_lit(b"true", JVal::Bool(true)),
            b'f' => self.parse_lit(b"false", JVal::Bool(false)),
            b'n' => self.parse_lit(b"null", JVal::Null),
            b'0'..=b'9' | b'-' => self.parse_num(),
            _ => Err(format!("Unexpected JSON byte at {}", self.pos)),
        }
    }

    fn parse_lit(&mut self, lit: &[u8], val: JVal) -> Result<JVal, String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(format!("Invalid JSON literal at {}", self.pos))
        }
    }

    fn parse_num(&mut self) -> Result<JVal, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let mut n: u64 = 0;
        let mut saw_digit = false;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                saw_digit = true;
                n = n.saturating_mul(10).saturating_add((b - b'0') as u64);
                self.pos += 1;
            } else {
                break;
            }
        }
        if !saw_digit {
            return Err(format!("Invalid JSON number at {start}"));
        }
        // Skip optional fraction/exponent tokens without float arithmetic.
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        Ok(JVal::Num(n))
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err(String::from("Truncated \\uXXXX escape"));
        }
        let mut val: u16 = 0;
        for _ in 0..4 {
            let b = self.bytes[self.pos];
            self.pos += 1;
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(String::from("Invalid hex digit in \\uXXXX")),
            };
            val = (val << 4) | d;
        }
        Ok(val)
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("Expected '\"' at {}", self.pos));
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
                let esc = self
                    .peek()
                    .ok_or_else(|| String::from("Truncated escape in JSON string"))?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        }
                    }
                    _ => return Err(format!("Unsupported JSON escape at {}", self.pos)),
                }
            } else {
                // Decode full UTF-8 character cleanly.
                let rest = core::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                let ch = rest
                    .chars()
                    .next()
                    .ok_or_else(|| String::from("EOF in UTF-8 JSON string"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JVal::Arr(items));
                }
                _ => return Err(format!("Expected ',' or ']' at {}", self.pos)),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '{'
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let key = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_val(depth)?;
            pairs.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JVal::Obj(pairs));
                }
                _ => return Err(format!("Expected ',' or '}}' at {}", self.pos)),
            }
        }
    }
}

/// Parses a `rules.json` document back into a vector of `FolderRule` entries.
pub fn parse_rules_json(text: &str) -> Result<Vec<FolderRule>, String> {
    let mut parser = JsonParser::new(text);
    let root = parser.parse_val(0)?;
    let arr = root
        .field("rules")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| String::from("Missing 'rules' array in JSON"))?;
    let mut rules = Vec::new();
    for (idx, item) in arr.iter().enumerate() {
        let id = item
            .field("id")
            .and_then(|v| v.as_u64())
            .unwrap_or((idx + 1) as u64) as u32;
        let name = String::from(
            item.field("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Untitled Rule"),
        );
        let enabled = item
            .field("enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let watch_folder = String::from(
            item.field("watch_folder")
                .and_then(|v| v.as_str())
                .unwrap_or("/home"),
        );
        let match_mode = MatchMode::from_str_id(
            item.field("match_mode")
                .and_then(|v| v.as_str())
                .unwrap_or("extensions"),
        );
        let match_pattern = String::from(
            item.field("match_pattern")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        );
        let min_size_kib = item
            .field("min_size_kib")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let max_size_kib = item
            .field("max_size_kib")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let action = RuleAction::from_str_id(
            item.field("action")
                .and_then(|v| v.as_str())
                .unwrap_or("move"),
        );
        let dest_dir = String::from(
            item.field("dest_dir")
                .and_then(|v| v.as_str())
                .unwrap_or("/home"),
        );
        let rename_pattern = String::from(
            item.field("rename_pattern")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        );
        let conflict_policy = ConflictPolicy::from_str_id(
            item.field("conflict_policy")
                .and_then(|v| v.as_str())
                .unwrap_or("number_suffix"),
        );
        let tag = String::from(
            item.field("tag")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        );
        rules.push(FolderRule {
            id,
            name,
            enabled,
            watch_folder,
            match_mode,
            match_pattern,
            min_size_kib,
            max_size_kib,
            action,
            dest_dir,
            rename_pattern,
            conflict_policy,
            tag,
        });
    }
    Ok(rules)
}

// ===========================================================================
// Markdown Audit Report (`audit.md`)
// ===========================================================================

fn escape_md_cell(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '|' => out.push_str("\\|"),
            '\n' | '\r' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

pub fn export_audit_markdown(
    rules: &[FolderRule],
    entries: &[PlanEntry],
    mode_label: &str,
    rollback_count: usize,
) -> String {
    let mut out = String::new();
    out.push_str("# RuleBox Audit Report\n\n");
    out.push_str(&format!("- **Source Mode**: `{mode_label}`\n"));
    out.push_str(&format!(
        "- **Configured Rules**: {} ({} enabled)\n",
        rules.len(),
        rules.iter().filter(|r| r.enabled).count()
    ));
    out.push_str(&format!("- **Evaluated Entries**: {}\n", entries.len()));
    out.push_str(&format!(
        "- **Rollback Journal Entries**: {rollback_count}\n\n"
    ));

    out.push_str("## Active Ruleset\n\n");
    out.push_str("| # | Enabled | Rule | Watch | Match | Action | Destination | Conflict |\n");
    out.push_str("|---:|:---:|---|---|---|---|---|---|\n");
    for (i, r) in rules.iter().enumerate() {
        let cond = if r.min_size_kib > 0 && r.max_size_kib > 0 {
            format!(
                "{}: `{}` ({}..{} KiB)",
                r.match_mode.label(),
                escape_md_cell(&r.match_pattern),
                r.min_size_kib,
                r.max_size_kib
            )
        } else if r.min_size_kib > 0 {
            format!(
                "{}: `{}` (>{} KiB)",
                r.match_mode.label(),
                escape_md_cell(&r.match_pattern),
                r.min_size_kib
            )
        } else if r.max_size_kib > 0 {
            format!(
                "{}: `{}` (<={} KiB)",
                r.match_mode.label(),
                escape_md_cell(&r.match_pattern),
                r.max_size_kib
            )
        } else {
            format!(
                "{}: `{}`",
                r.match_mode.label(),
                escape_md_cell(&r.match_pattern)
            )
        };
        out.push_str(&format!(
            "| {} | {} | {} | `{}` | {} | {} | `{}` | {} |\n",
            i + 1,
            if r.enabled { "ON" } else { "OFF" },
            escape_md_cell(&r.name),
            escape_md_cell(&r.watch_folder),
            cond,
            r.action.label(),
            escape_md_cell(&r.dest_dir),
            r.conflict_policy.label()
        ));
    }

    out.push_str("\n## Before -> After Action Diff\n\n");
    out.push_str("| # | Status | Rule | Action | Conflict | Before (Source) | After (Target) | Bytes | Note |\n");
    out.push_str("|---:|---|---|---|---|---|---|---:|---|\n");
    for e in entries {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | `{}` | `{}` | {} | {} |\n",
            e.seq,
            e.status.as_str(),
            escape_md_cell(&e.rule_name),
            e.action.label(),
            e.conflict.badge(),
            escape_md_cell(&e.source_path),
            escape_md_cell(&e.target_path),
            e.size_bytes,
            escape_md_cell(&e.note)
        ));
    }
    out
}

// ===========================================================================
// RFC 4180 CSV Action Log (`audit.csv`)
// ===========================================================================

fn push_csv_field(out: &mut String, s: &str) {
    let needs_quote = s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r');
    if !needs_quote {
        out.push_str(s);
        return;
    }
    out.push('"');
    for ch in s.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
}

pub fn export_audit_csv(entries: &[PlanEntry]) -> String {
    let mut out = String::from(
        "index,status,rule,action,conflict,source_path,target_path,size_bytes,tag,note\n",
    );
    for e in entries {
        out.push_str(&format!("{},", e.seq));
        push_csv_field(&mut out, e.status.as_str());
        out.push(',');
        push_csv_field(&mut out, &e.rule_name);
        out.push(',');
        push_csv_field(&mut out, e.action.as_str());
        out.push(',');
        push_csv_field(&mut out, e.conflict.badge());
        out.push(',');
        push_csv_field(&mut out, &e.source_path);
        out.push(',');
        push_csv_field(&mut out, &e.target_path);
        out.push_str(&format!(",{},", e.size_bytes));
        push_csv_field(&mut out, &e.tag);
        out.push(',');
        push_csv_field(&mut out, &e.note);
        out.push('\n');
    }
    out
}
