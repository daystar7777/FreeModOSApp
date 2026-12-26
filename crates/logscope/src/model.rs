//! LogScope — Pure-integer data model, multi-format auto-detecting log parser
//! (JSONL + Syslog/Common Log + FreeModOS Kernel/COM2), wildcard/negation pattern
//! matcher, and JSON/CSV escaping helpers (`no_std + alloc`, zero floats).

use alloc::{format, string::String, vec::Vec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Severity {
    Fatal = 0,
    Error = 1,
    Warn = 2,
    Info = 3,
    Debug = 4,
}

impl Severity {
    pub const ALL: [Severity; 5] = [
        Severity::Fatal,
        Severity::Error,
        Severity::Warn,
        Severity::Info,
        Severity::Debug,
    ];
    pub const ALL_MASK: u8 = 0b0001_1111;

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Severity::Fatal => "FATAL",
            Severity::Error => "ERROR",
            Severity::Warn => "WARN",
            Severity::Info => "INFO",
            Severity::Debug => "DEBUG",
        }
    }

    #[inline]
    pub const fn short(self) -> &'static str {
        match self {
            Severity::Fatal => "FTL",
            Severity::Error => "ERR",
            Severity::Warn => "WRN",
            Severity::Info => "INF",
            Severity::Debug => "DBG",
        }
    }

    #[inline]
    pub const fn is_error_or_fatal(self) -> bool {
        matches!(self, Severity::Fatal | Severity::Error)
    }

    pub fn from_token(tok: &str) -> Option<Self> {
        let t = tok.trim().trim_matches(|c| c == '[' || c == ']' || c == ':' || c == '"');
        if t.eq_ignore_ascii_case("FATAL")
            || t.eq_ignore_ascii_case("FTL")
            || t.eq_ignore_ascii_case("CRIT")
            || t.eq_ignore_ascii_case("CRITICAL")
            || t.eq_ignore_ascii_case("EMERG")
            || t.eq_ignore_ascii_case("PANIC")
            || t.eq_ignore_ascii_case("ALERT")
        {
            Some(Severity::Fatal)
        } else if t.eq_ignore_ascii_case("ERROR")
            || t.eq_ignore_ascii_case("ERR")
            || t.eq_ignore_ascii_case("FAIL")
        {
            Some(Severity::Error)
        } else if t.eq_ignore_ascii_case("WARN")
            || t.eq_ignore_ascii_case("WARNING")
            || t.eq_ignore_ascii_case("WRN")
        {
            Some(Severity::Warn)
        } else if t.eq_ignore_ascii_case("INFO")
            || t.eq_ignore_ascii_case("INF")
            || t.eq_ignore_ascii_case("NOTICE")
        {
            Some(Severity::Info)
        } else if t.eq_ignore_ascii_case("DEBUG")
            || t.eq_ignore_ascii_case("DBG")
            || t.eq_ignore_ascii_case("TRACE")
        {
            Some(Severity::Debug)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Jsonl,
    Syslog,
    KernelCom2,
    Plain,
}

impl LogFormat {
    #[inline]
    pub const fn badge(self) -> &'static str {
        match self {
            LogFormat::Jsonl => "JSONL",
            LogFormat::Syslog => "SYSLOG",
            LogFormat::KernelCom2 => "COM2",
            LogFormat::Plain => "PLAIN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Search,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Fields,
    Raw,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogField {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub id: usize,
    pub raw: String,
    pub format: LogFormat,
    pub ts_display: String,
    pub ts_ms: u64,
    pub is_relative_ts: bool,
    pub level: Severity,
    pub service: String,
    pub message: String,
    pub latency_ms: Option<u32>,
    pub fields: Vec<LogField>,
    pub bookmarked: bool,
}

impl LogEntry {
    #[cfg(test)]
    pub fn field_value(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|f| f.key.eq_ignore_ascii_case(key))
            .map(|f| f.value.as_str())
    }
}

// ============================================================================
// Pure-Integer Timestamp Parsing & Formatting
// ============================================================================

fn parse_u32_digits(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut v: u32 = 0;
    for b in s.bytes() {
        v = v.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(v)
}

fn parse_u64_digits(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut v: u64 = 0;
    for b in s.bytes() {
        v = v.checked_mul(10)?.checked_add((b - b'0') as u64)?;
    }
    Some(v)
}

/// Howard Hinnant pure-integer civil-from-days -> days since 1970-01-01.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

fn parse_frac_ms(frac: &str) -> u32 {
    let mut digits = [0u32; 3];
    let mut n = 0usize;
    for b in frac.bytes() {
        if !b.is_ascii_digit() {
            break;
        }
        if n < 3 {
            digits[n] = (b - b'0') as u32;
            n += 1;
        }
    }
    digits[0] * 100 + digits[1] * 10 + digits[2]
}

/// Parse ISO-8601 (`2026-12-26T11:42:08.412Z`, `2026-12-26 11:42:08`) or `HH:MM:SS(.mmm)`.
/// Returns `(timestamp_ms, display_hms, consumed_byte_len)`.
pub fn parse_iso_timestamp_prefix(input: &str) -> Option<(u64, String, usize)> {
    let bytes = input.as_bytes();
    // Case 1: YYYY-MM-DD[T ]HH:MM:SS[.mmm][Z|+00:00]
    if bytes.len() >= 19
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && (bytes[10] == b'T' || bytes[10] == b't' || bytes[10] == b' ')
        && bytes[13] == b':'
        && bytes[16] == b':'
    {
        let year = parse_u32_digits(&input[0..4])? as i64;
        let month = parse_u32_digits(&input[5..7])?;
        let day = parse_u32_digits(&input[8..10])?;
        let hour = parse_u32_digits(&input[11..13])?;
        let min = parse_u32_digits(&input[14..16])?;
        let sec = parse_u32_digits(&input[17..19])?;
        if !(1..=12).contains(&month)
            || !(1..=31).contains(&day)
            || hour > 23
            || min > 59
            || sec > 60
        {
            return None;
        }
        let mut idx = 19usize;
        let mut ms = 0u32;
        let mut has_ms = false;
        if idx < bytes.len() && (bytes[idx] == b'.' || bytes[idx] == b',') {
            idx += 1;
            let start = idx;
            while idx < bytes.len() && bytes[idx].is_ascii_digit() {
                idx += 1;
            }
            if idx > start {
                ms = parse_frac_ms(&input[start..idx]);
                has_ms = true;
            }
        }
        // Optional timezone suffix: Z or ±HH:MM
        if idx < bytes.len() && (bytes[idx] == b'Z' || bytes[idx] == b'z') {
            idx += 1;
        } else if idx + 6 <= bytes.len()
            && (bytes[idx] == b'+' || bytes[idx] == b'-')
            && bytes[idx + 3] == b':'
            && bytes[idx + 1].is_ascii_digit()
            && bytes[idx + 2].is_ascii_digit()
            && bytes[idx + 4].is_ascii_digit()
            && bytes[idx + 5].is_ascii_digit()
        {
            idx += 6;
        }
        let days = days_from_civil(year, month, day).max(0) as u64;
        let sec_of_day = (hour as u64) * 3600 + (min as u64) * 60 + (sec as u64);
        let total_ms = (days * 86_400 + sec_of_day) * 1000 + ms as u64;
        let disp = if has_ms {
            format!("{hour:02}:{min:02}:{sec:02}.{ms:03}")
        } else {
            format!("{hour:02}:{min:02}:{sec:02}")
        };
        return Some((total_ms, disp, idx));
    }

    // Case 2: HH:MM:SS[.mmm]
    if bytes.len() >= 8 && bytes[2] == b':' && bytes[5] == b':' {
        let hour = parse_u32_digits(&input[0..2])?;
        let min = parse_u32_digits(&input[3..5])?;
        let sec = parse_u32_digits(&input[6..8])?;
        if hour > 23 || min > 59 || sec > 60 {
            return None;
        }
        let mut idx = 8usize;
        let mut ms = 0u32;
        let mut has_ms = false;
        if idx < bytes.len() && (bytes[idx] == b'.' || bytes[idx] == b',') {
            idx += 1;
            let start = idx;
            while idx < bytes.len() && bytes[idx].is_ascii_digit() {
                idx += 1;
            }
            if idx > start {
                ms = parse_frac_ms(&input[start..idx]);
                has_ms = true;
            }
        }
        let total_ms = ((hour as u64) * 3600 + (min as u64) * 60 + (sec as u64)) * 1000 + ms as u64;
        let disp = if has_ms {
            format!("{hour:02}:{min:02}:{sec:02}.{ms:03}")
        } else {
            format!("{hour:02}:{min:02}:{sec:02}")
        };
        return Some((total_ms, disp, idx));
    }

    None
}

fn month_abbrev(m: &str) -> Option<u32> {
    if m.eq_ignore_ascii_case("Jan") { Some(1) }
    else if m.eq_ignore_ascii_case("Feb") { Some(2) }
    else if m.eq_ignore_ascii_case("Mar") { Some(3) }
    else if m.eq_ignore_ascii_case("Apr") { Some(4) }
    else if m.eq_ignore_ascii_case("May") { Some(5) }
    else if m.eq_ignore_ascii_case("Jun") { Some(6) }
    else if m.eq_ignore_ascii_case("Jul") { Some(7) }
    else if m.eq_ignore_ascii_case("Aug") { Some(8) }
    else if m.eq_ignore_ascii_case("Sep") { Some(9) }
    else if m.eq_ignore_ascii_case("Oct") { Some(10) }
    else if m.eq_ignore_ascii_case("Nov") { Some(11) }
    else if m.eq_ignore_ascii_case("Dec") { Some(12) }
    else { None }
}

/// Parse RFC3164 Syslog prefix: `Dec 26 11:42:08 ...`
fn parse_rfc3164_prefix(input: &str) -> Option<(u64, String, usize)> {
    if input.len() < 15 {
        return None;
    }
    let mon = month_abbrev(input.get(0..3)?)?;
    if !input.as_bytes().get(3)?.is_ascii_whitespace() {
        return None;
    }
    let rest = &input[4..];
    let rest_trim = rest.trim_start();
    let skip_ws = rest.len() - rest_trim.len();
    let sp = rest_trim.find(' ')?;
    let day = parse_u32_digits(&rest_trim[..sp])?;
    if !(1..=31).contains(&day) {
        return None;
    }
    let time_start = 4 + skip_ws + sp + 1;
    let time_slice = input.get(time_start..)?;
    let (hms_ms, disp, used) = parse_iso_timestamp_prefix(time_slice)?;
    let days = days_from_civil(2026, mon, day).max(0) as u64;
    let total_ms = days * 86_400_000 + (hms_ms % 86_400_000);
    Some((total_ms, disp, time_start + used))
}

/// Parse FreeModOS Kernel / COM2 uptime prefix: `[12.408] ...` or `[  12.408] ...`
pub fn parse_com2_prefix(input: &str) -> Option<(u64, String, usize)> {
    if !input.starts_with('[') {
        return None;
    }
    let close = input.find(']')?;
    if close < 4 || close > 20 {
        return None;
    }
    let inner = input[1..close].trim();
    let dot = inner.find('.')?;
    let secs = parse_u64_digits(&inner[..dot])?;
    let frac = &inner[dot + 1..];
    if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ms = parse_frac_ms(frac) as u64;
    let total_ms = secs.saturating_mul(1000).saturating_add(ms);
    let disp = format!("+{secs}.{ms:03}s");
    Some((total_ms, disp, close + 1))
}

/// Format an epoch or relative millisecond timestamp cleanly as `HH:MM:SS` for timeline axes.
pub fn format_axis_time(ts_ms: u64, is_relative: bool) -> String {
    if is_relative {
        let secs = ts_ms / 1000;
        let ms = ts_ms % 1000;
        return format!("+{secs}.{:02}s", ms / 10);
    }
    let day_secs = (ts_ms / 1000) % 86_400;
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    let s = day_secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

/// Format tenths of a percent (`292` -> `"29.2%"`) without floating point.
pub fn format_rate_tenths(tenths: u32) -> String {
    format!("{}.{}%", tenths / 10, tenths % 10)
}

// ============================================================================
// Pure-Integer Minimal JSON Object Parser & Escapers
// ============================================================================

pub fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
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
    out
}

pub fn escape_csv_cell(s: &str) -> String {
    let needs_quote = s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r');
    if !needs_quote {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len() + 4);
    out.push('"');
    for ch in s.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else if ch == '\n' || ch == '\r' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

struct JsonCursor<'a> {
    bytes: &'a [u8],
    src: &'a str,
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            src,
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_string(&mut self) -> Option<String> {
        self.skip_ws();
        if self.peek()? != b'"' {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0C'),
                    b'u' => {
                        let hex = self.src.get(self.pos..self.pos + 4)?;
                        self.pos += 4;
                        if let Ok(code) = u32::from_str_radix(hex, 16) {
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                    }
                    other => out.push(other as char),
                }
            } else {
                let ch = self.src[self.pos..].chars().next()?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        None
    }

    fn parse_value_as_string(&mut self) -> Option<String> {
        self.skip_ws();
        let b = self.peek()?;
        if b == b'"' {
            return self.parse_string();
        }
        if b == b'{' || b == b'[' {
            let start = self.pos;
            let mut depth = 0i32;
            let mut in_str = false;
            let mut escaped = false;
            while self.pos < self.bytes.len() {
                let cur = self.bytes[self.pos];
                self.pos += 1;
                if in_str {
                    if escaped {
                        escaped = false;
                    } else if cur == b'\\' {
                        escaped = true;
                    } else if cur == b'"' {
                        in_str = false;
                    }
                } else {
                    match cur {
                        b'"' => in_str = true,
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth -= 1;
                            if depth == 0 {
                                return Some(String::from(&self.src[start..self.pos]));
                            }
                        }
                        _ => {}
                    }
                }
            }
            return None;
        }
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let cur = self.bytes[self.pos];
            if cur == b',' || cur == b'}' || cur == b']' || cur.is_ascii_whitespace() {
                break;
            }
            self.pos += 1;
        }
        if self.pos == start {
            return None;
        }
        Some(String::from(&self.src[start..self.pos]))
    }
}

/// Parse a top-level JSON object `{ "k": v, ... }` into ordered `(key, value)` pairs.
pub fn parse_json_object(src: &str) -> Option<Vec<(String, String)>> {
    let mut cur = JsonCursor::new(src);
    cur.skip_ws();
    if cur.peek()? != b'{' {
        return None;
    }
    cur.pos += 1;
    let mut pairs = Vec::new();
    loop {
        cur.skip_ws();
        if cur.peek() == Some(b'}') {
            cur.pos += 1;
            cur.skip_ws();
            if cur.pos == cur.bytes.len() {
                return Some(pairs);
            }
            return None;
        }
        let key = cur.parse_string()?;
        cur.skip_ws();
        if cur.peek()? != b':' {
            return None;
        }
        cur.pos += 1;
        let val = cur.parse_value_as_string()?;
        pairs.push((key, val));
        cur.skip_ws();
        match cur.peek()? {
            b',' => {
                cur.pos += 1;
            }
            b'}' => {
                cur.pos += 1;
                cur.skip_ws();
                if cur.pos == cur.bytes.len() {
                    return Some(pairs);
                }
                return None;
            }
            _ => return None,
        }
    }
}

/// Parse a JSON array of strings `["a", "b"]` (used by `.logscope.json` session loader).
pub fn parse_json_string_array(src: &str) -> Option<Vec<String>> {
    let mut cur = JsonCursor::new(src);
    cur.skip_ws();
    if cur.peek()? != b'[' {
        return None;
    }
    cur.pos += 1;
    let mut items = Vec::new();
    loop {
        cur.skip_ws();
        if cur.peek() == Some(b']') {
            return Some(items);
        }
        let s = cur.parse_string()?;
        items.push(s);
        cur.skip_ws();
        match cur.peek()? {
            b',' => cur.pos += 1,
            b']' => return Some(items),
            _ => return None,
        }
    }
}

/// Parse a JSON array of unsigned integers `[1, 2, 3]`.
pub fn parse_json_usize_array(src: &str) -> Option<Vec<usize>> {
    let mut cur = JsonCursor::new(src);
    cur.skip_ws();
    if cur.peek()? != b'[' {
        return None;
    }
    cur.pos += 1;
    let mut items = Vec::new();
    loop {
        cur.skip_ws();
        if cur.peek() == Some(b']') {
            return Some(items);
        }
        let s = cur.parse_value_as_string()?;
        let n = parse_u64_digits(s.trim())? as usize;
        items.push(n);
        cur.skip_ws();
        match cur.peek()? {
            b',' => cur.pos += 1,
            b']' => return Some(items),
            _ => return None,
        }
    }
}

// ============================================================================
// Multi-Format Line-by-Line Auto-Detecting Log Parser
// ============================================================================

fn parse_latency_value(raw: &str) -> Option<u32> {
    let trimmed = raw.trim().trim_matches('"');
    let without_unit = trimmed
        .strip_suffix("ms")
        .or_else(|| trimmed.strip_suffix("MS"))
        .unwrap_or(trimmed);
    let int_part = without_unit.split('.').next().unwrap_or(without_unit);
    parse_u32_digits(int_part)
}

fn is_latency_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("latency_ms")
        || key.eq_ignore_ascii_case("dur_ms")
        || key.eq_ignore_ascii_case("duration_ms")
        || key.eq_ignore_ascii_case("elapsed_ms")
        || key.eq_ignore_ascii_case("rtt_ms")
        || key.eq_ignore_ascii_case("took_ms")
        || key.eq_ignore_ascii_case("lat_ms")
}

fn infer_severity_from_text(text: &str) -> Severity {
    if contains_ci(text, "fatal")
        || contains_ci(text, "panic")
        || contains_ci(text, "kernel oops")
        || contains_ci(text, "circuit breaker tripped")
        || contains_ci(text, "oom kill")
    {
        Severity::Fatal
    } else if contains_ci(text, "error")
        || contains_ci(text, "failed")
        || contains_ci(text, "timeout")
        || contains_ci(text, "refused")
        || contains_ci(text, "denied")
        || contains_ci(text, "corrupt")
        || contains_ci(text, "unreachable")
        || contains_ci(text, "503")
        || contains_ci(text, "502")
    {
        Severity::Error
    } else if contains_ci(text, "warn")
        || contains_ci(text, "retry")
        || contains_ci(text, "slow")
        || contains_ci(text, "degraded")
        || contains_ci(text, "exhausted")
        || contains_ci(text, "backpressure")
        || contains_ci(text, "miss")
    {
        Severity::Warn
    } else if contains_ci(text, "debug") || contains_ci(text, "trace") {
        Severity::Debug
    } else {
        Severity::Info
    }
}

fn is_valid_kv_key(k: &str) -> bool {
    let bytes = k.as_bytes();
    if bytes.is_empty() || bytes.len() > 32 {
        return false;
    }
    if !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-' || *b == b'.')
}

/// Extract `key=value` / `key="quoted value"` tokens from a Syslog or COM2 body.
/// Returns `(clean_message, fields, extracted_latency)`.
fn extract_kv_and_message(body: &str) -> (String, Vec<LogField>, Option<u32>) {
    let bytes = body.as_bytes();
    let mut fields = Vec::new();
    let mut msg_parts: Vec<&str> = Vec::new();
    let mut latency: Option<u32> = None;

    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        let mut eq_pos = None;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            if bytes[i] == b'=' && eq_pos.is_none() {
                eq_pos = Some(i);
                // If quoted value follows `=`, advance past closing quote
                if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                    i += 2;
                    while i < bytes.len() && bytes[i] != b'"' {
                        if bytes[i] == b'\\' && i + 1 < bytes.len() {
                            i += 2;
                        } else {
                            i += 1;
                        }
                    }
                    if i < bytes.len() && bytes[i] == b'"' {
                        i += 1;
                    }
                    break;
                }
            }
            i += 1;
        }
        let tok = &body[start..i];
        if let Some(eq) = eq_pos {
            let key = &body[start..eq];
            let raw_val = &body[eq + 1..i];
            if is_valid_kv_key(key) && !raw_val.is_empty() {
                let val = raw_val
                    .trim_matches('"')
                    .trim_end_matches(|c| c == ',' || c == ';');
                if latency.is_none() && (is_latency_key(key) || key.eq_ignore_ascii_case("dur") || key.eq_ignore_ascii_case("rtt")) {
                    latency = parse_latency_value(val);
                }
                fields.push(LogField {
                    key: String::from(key),
                    value: String::from(val),
                });
                continue;
            }
        }
        // Check inline `<digits>ms` token for latency fallback
        if latency.is_none() && tok.len() >= 3 {
            let clean = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if let Some(num) = clean.strip_suffix("ms") {
                if let Some(v) = parse_u32_digits(num) {
                    latency = Some(v);
                }
            }
        }
        msg_parts.push(tok);
    }

    let message = if msg_parts.is_empty() {
        String::from(body.trim())
    } else {
        msg_parts.join(" ")
    };
    (message, fields, latency)
}

fn clean_service_name(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_end_matches(':')
        .split('[')
        .next()
        .unwrap_or(raw)
        .trim();
    if trimmed.is_empty() {
        String::from("system")
    } else {
        String::from(trimmed)
    }
}

/// Auto-detect format (`JSONL`, `KernelCom2`, `Syslog`, or `Plain`) and parse a single line.
pub fn parse_log_line(line_no: usize, raw_line: &str, fallback_ts_ms: u64) -> LogEntry {
    let trimmed = raw_line.trim();

    // 1. JSONL: starts with `{` and ends with `}`
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        if let Some(pairs) = parse_json_object(trimmed) {
            let mut ts_ms = fallback_ts_ms;
            let mut ts_display = format_axis_time(fallback_ts_ms, false);
            let mut level = None;
            let mut service = String::new();
            let mut message = String::new();
            let mut latency_ms = None;
            let mut fields = Vec::new();

            for (k, v) in pairs {
                if k.eq_ignore_ascii_case("ts")
                    || k.eq_ignore_ascii_case("timestamp")
                    || k.eq_ignore_ascii_case("time")
                    || k.eq_ignore_ascii_case("@timestamp")
                {
                    if let Some((ms, disp, _)) = parse_iso_timestamp_prefix(&v) {
                        ts_ms = ms;
                        ts_display = disp;
                    } else if let Some(epoch_ms) = parse_u64_digits(&v) {
                        ts_ms = epoch_ms;
                        ts_display = format_axis_time(epoch_ms, false);
                    }
                    fields.push(LogField { key: k, value: v });
                } else if k.eq_ignore_ascii_case("level")
                    || k.eq_ignore_ascii_case("severity")
                    || k.eq_ignore_ascii_case("lvl")
                {
                    level = Severity::from_token(&v);
                    fields.push(LogField { key: k, value: v });
                } else if k.eq_ignore_ascii_case("service")
                    || k.eq_ignore_ascii_case("svc")
                    || k.eq_ignore_ascii_case("component")
                    || k.eq_ignore_ascii_case("app")
                    || k.eq_ignore_ascii_case("logger")
                {
                    service = clean_service_name(&v);
                    fields.push(LogField { key: k, value: v });
                } else if k.eq_ignore_ascii_case("msg")
                    || k.eq_ignore_ascii_case("message")
                    || k.eq_ignore_ascii_case("event")
                {
                    if message.is_empty() {
                        message = v.clone();
                    }
                    fields.push(LogField { key: k, value: v });
                } else {
                    if latency_ms.is_none() && is_latency_key(&k) {
                        latency_ms = parse_latency_value(&v);
                    }
                    fields.push(LogField { key: k, value: v });
                }
            }

            if service.is_empty() {
                service = String::from("app");
            }
            if message.is_empty() {
                message = String::from(trimmed);
            }
            let level = level.unwrap_or_else(|| infer_severity_from_text(&message));

            return LogEntry {
                id: line_no,
                raw: String::from(raw_line),
                format: LogFormat::Jsonl,
                ts_display,
                ts_ms,
                is_relative_ts: false,
                level,
                service,
                message,
                latency_ms,
                fields,
                bookmarked: false,
            };
        }
    }

    // 2. FreeModOS Kernel / COM2: `[12.408] peldr: loaded ...`
    if let Some((uptime_ms, disp, used)) = parse_com2_prefix(trimmed) {
        let mut rest = trimmed[used..].trim_start();
        let mut level: Option<Severity> = None;

        // Optional explicit `[ERROR]` / `[WARN]` token right after uptime
        if rest.starts_with('[') {
            if let Some(end_b) = rest.find(']') {
                if let Some(sev) = Severity::from_token(&rest[1..end_b]) {
                    level = Some(sev);
                    rest = rest[end_b + 1..].trim_start();
                }
            }
        }

        let (service, body) = extract_service_prefix(rest, "kernel");
        let (message, mut fields, latency_ms) = extract_kv_and_message(body);
        fields.insert(
            0,
            LogField {
                key: String::from("uptime_ms"),
                value: format!("{uptime_ms}"),
            },
        );
        let level = level.unwrap_or_else(|| infer_severity_from_text(body));

        return LogEntry {
            id: line_no,
            raw: String::from(raw_line),
            format: LogFormat::KernelCom2,
            ts_display: disp,
            ts_ms: uptime_ms,
            is_relative_ts: true,
            level,
            service,
            message,
            latency_ms,
            fields,
            bookmarked: false,
        };
    }

    // 3. Syslog / Common Log: ISO-8601 or RFC3164 timestamp prefix
    let ts_match = parse_iso_timestamp_prefix(trimmed).or_else(|| parse_rfc3164_prefix(trimmed));
    if let Some((ts_ms, disp, used)) = ts_match {
        let mut rest = trimmed[used..].trim_start();
        let mut level: Option<Severity> = None;

        // Optional `[LEVEL]` or bare `LEVEL` token
        if let Some((first, after)) = split_first_token(rest) {
            if let Some(sev) = Severity::from_token(first) {
                level = Some(sev);
                rest = after.trim_start();
            } else {
                // RFC3164 may include hostname before service[pid]:
                if !first.ends_with(':') {
                    if let Some((second, after2)) = split_first_token(after.trim_start()) {
                        if let Some(sev) = Severity::from_token(second) {
                            level = Some(sev);
                            rest = after2.trim_start();
                        } else if second.ends_with(':') {
                            rest = after.trim_start();
                        }
                    }
                }
            }
        }

        let (service, body) = extract_service_prefix(rest, "syslog");
        let (message, fields, latency_ms) = extract_kv_and_message(body);
        let level = level.unwrap_or_else(|| infer_severity_from_text(body));

        return LogEntry {
            id: line_no,
            raw: String::from(raw_line),
            format: LogFormat::Syslog,
            ts_display: disp,
            ts_ms,
            is_relative_ts: false,
            level,
            service,
            message,
            latency_ms,
            fields,
            bookmarked: false,
        };
    }

    // 4. Plain fallback
    let (message, fields, latency_ms) = extract_kv_and_message(trimmed);
    let level = infer_severity_from_text(trimmed);
    LogEntry {
        id: line_no,
        raw: String::from(raw_line),
        format: LogFormat::Plain,
        ts_display: format_axis_time(fallback_ts_ms, false),
        ts_ms: fallback_ts_ms,
        is_relative_ts: false,
        level,
        service: String::from("system"),
        message,
        latency_ms,
        fields,
        bookmarked: false,
    }
}

fn split_first_token(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    match s.find(|c: char| c.is_ascii_whitespace()) {
        Some(idx) => Some((&s[..idx], &s[idx..])),
        None => Some((s, "")),
    }
}

fn extract_service_prefix<'a>(rest: &'a str, default_svc: &str) -> (String, &'a str) {
    if let Some((tok, after)) = split_first_token(rest) {
        if tok.ends_with(':') && tok.len() >= 2 && tok.len() <= 36 {
            let svc = clean_service_name(tok);
            return (svc, after.trim_start());
        }
    }
    (String::from(default_svc), rest)
}

/// Parse a multi-line mixed-format log text and align any relative COM2 timestamps
/// onto the document's wall-clock incident timeline so the 16-bucket histogram is cohesive.
pub fn parse_log_text(text: &str) -> Vec<LogEntry> {
    let mut entries = Vec::new();
    let mut fallback_ts = 1_798_285_320_000u64; // 2026-12-26T11:42:00Z default baseline
    let mut line_no = 0usize;

    for raw in text.lines() {
        if raw.trim().is_empty() {
            continue;
        }
        line_no += 1;
        let entry = parse_log_line(line_no, raw, fallback_ts);
        if !entry.is_relative_ts {
            fallback_ts = entry.ts_ms.saturating_add(1000);
        } else {
            fallback_ts = fallback_ts.saturating_add(1000);
        }
        entries.push(entry);
    }

    // Align relative COM2 timestamps onto wall-clock span if both exist in the file
    let min_wall = entries
        .iter()
        .filter(|e| !e.is_relative_ts)
        .map(|e| e.ts_ms)
        .min();
    let min_rel = entries
        .iter()
        .filter(|e| e.is_relative_ts)
        .map(|e| e.ts_ms)
        .min();

    if let (Some(base_wall), Some(base_rel)) = (min_wall, min_rel) {
        for e in &mut entries {
            if e.is_relative_ts {
                e.ts_ms = base_wall.saturating_add(e.ts_ms.saturating_sub(base_rel));
            }
        }
    }

    entries
}

// ============================================================================
// Case-Insensitive Substring + Wildcard `*` + Negation `!term` Pattern Matcher
// ============================================================================

#[inline]
pub fn contains_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.len() > h.len() {
        return false;
    }
    'outer: for i in 0..=(h.len() - n.len()) {
        for j in 0..n.len() {
            if !h[i + j].eq_ignore_ascii_case(&n[j]) {
                continue 'outer;
            }
        }
        return true;
    }
    false
}

/// Iterative two-pointer case-insensitive wildcard glob matcher (`*` matches 0+ bytes).
/// Pure integer, O(N*M) worst-case with zero recursion or exponential blowup.
pub fn glob_match_ci(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti: usize = 0;

    while ti < t.len() {
        if pi < p.len() && p[pi] == b'*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if pi < p.len() && p[pi].eq_ignore_ascii_case(&t[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

fn entry_matches_positive_term(entry: &LogEntry, term: &str) -> bool {
    if term.is_empty() {
        return true;
    }
    if term.contains('*') {
        let mut wrapped = String::with_capacity(term.len() + 2);
        if !term.starts_with('*') {
            wrapped.push('*');
        }
        wrapped.push_str(term);
        if !term.ends_with('*') {
            wrapped.push('*');
        }
        if glob_match_ci(&wrapped, &entry.raw)
            || glob_match_ci(&wrapped, &entry.message)
            || glob_match_ci(&wrapped, &entry.service)
            || glob_match_ci(&wrapped, entry.level.label())
            || glob_match_ci(&wrapped, entry.format.badge())
        {
            return true;
        }
        for f in &entry.fields {
            let kv = format!("{}={}", f.key, f.value);
            if glob_match_ci(&wrapped, &kv) {
                return true;
            }
        }
        false
    } else {
        if contains_ci(&entry.raw, term)
            || contains_ci(&entry.message, term)
            || contains_ci(&entry.service, term)
            || contains_ci(entry.level.label(), term)
            || contains_ci(entry.format.badge(), term)
            || contains_ci(&entry.ts_display, term)
        {
            return true;
        }
        for f in &entry.fields {
            if contains_ci(&f.key, term) || contains_ci(&f.value, term) {
                return true;
            }
        }
        false
    }
}

/// Evaluate a whitespace-separated search query supporting:
/// - case-insensitive substring matching (`timeout`, `store-api`)
/// - wildcard `*` matching (`tls*retry`, `50*`, `*sig*`)
/// - negation `!term` (`!health`, `!debug`, `!*cache*`)
pub fn matches_query(entry: &LogEntry, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    for tok in q.split_whitespace() {
        if let Some(neg) = tok.strip_prefix('!') {
            if !neg.is_empty() && entry_matches_positive_term(entry, neg) {
                return false;
            }
        } else if !entry_matches_positive_term(entry, tok) {
            return false;
        }
    }
    true
}
