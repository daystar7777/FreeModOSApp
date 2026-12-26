//! DataPlot table data model, real CSV/TSV/JSON parsers (zero floats),
//! and 4 curated built-in datasets.

use alloc::{format, string::String, vec, vec::Vec};

use crate::fixed::{fmt_q2_compact, parse_fixed_q2, SCALE};

pub const MAX_ROWS: usize = 512;
pub const MAX_COLS: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    Num(i64),
    Text(String),
    Empty,
}

impl Cell {
    pub fn as_num(&self) -> Option<i64> {
        match self {
            Self::Num(v) => Some(*v),
            _ => None,
        }
    }

    pub fn display_string(&self) -> String {
        match self {
            Self::Num(v) => fmt_q2_compact(*v),
            Self::Text(s) => s.clone(),
            Self::Empty => String::new(),
        }
    }

    pub fn parse_raw(raw: &str) -> Self {
        let t = raw.trim();
        if t.is_empty() {
            return Self::Empty;
        }
        if let Some(v) = parse_fixed_q2(t) {
            Self::Num(v)
        } else {
            Self::Text(String::from(t))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColKind {
    Numeric,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataTable {
    pub title: String,
    pub headers: Vec<String>,
    pub kinds: Vec<ColKind>,
    pub rows: Vec<Vec<Cell>>,
}

impl DataTable {
    pub fn new(title: &str, headers: Vec<String>, rows: Vec<Vec<Cell>>) -> Self {
        let col_count = headers.len().min(MAX_COLS);
        let headers: Vec<String> = headers.into_iter().take(col_count).collect();
        let mut norm_rows = Vec::with_capacity(rows.len().min(MAX_ROWS));
        for mut r in rows.into_iter().take(MAX_ROWS) {
            r.truncate(col_count);
            while r.len() < col_count {
                r.push(Cell::Empty);
            }
            norm_rows.push(r);
        }
        let mut tbl = Self {
            title: String::from(title),
            headers,
            kinds: vec![ColKind::Text; col_count],
            rows: norm_rows,
        };
        tbl.infer_column_kinds();
        tbl
    }

    pub fn col_count(&self) -> usize {
        self.headers.len()
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Re-infer Numeric vs Text per column: numeric if >= 50% of non-empty cells parse as numbers.
    pub fn infer_column_kinds(&mut self) {
        let cols = self.headers.len();
        self.kinds.resize(cols, ColKind::Text);
        for c in 0..cols {
            let mut non_empty = 0usize;
            let mut numeric = 0usize;
            for r in &self.rows {
                match r.get(c) {
                    Some(Cell::Num(_)) => {
                        non_empty += 1;
                        numeric += 1;
                    }
                    Some(Cell::Text(s)) if !s.trim().is_empty() => {
                        non_empty += 1;
                    }
                    _ => {}
                }
            }
            self.kinds[c] = if non_empty > 0 && numeric * 2 >= non_empty {
                ColKind::Numeric
            } else {
                ColKind::Text
            };
        }
    }

    pub fn numeric_columns(&self) -> Vec<usize> {
        self.kinds
            .iter()
            .enumerate()
            .filter_map(|(i, &k)| (k == ColKind::Numeric).then_some(i))
            .collect()
    }

    /// Extract all numeric Q2 values from column `col`.
    pub fn column_values(&self, col: usize) -> Vec<i64> {
        let mut out = Vec::with_capacity(self.rows.len());
        for r in &self.rows {
            if let Some(Cell::Num(v)) = r.get(col) {
                out.push(*v);
            }
        }
        out
    }

    /// Extract paired `(x_q2, y_q2)` series for `(x_col, y_col)`.
    /// If `x_col` is categorical/non-numeric for a row, uses 1-based row index `(row + 1) * SCALE`.
    pub fn paired_xy(&self, x_col: usize, y_col: usize) -> Vec<(i64, i64, usize)> {
        let mut out = Vec::with_capacity(self.rows.len());
        let x_is_num = self.kinds.get(x_col).copied() == Some(ColKind::Numeric);
        for (ri, r) in self.rows.iter().enumerate() {
            let Some(Cell::Num(yv)) = r.get(y_col) else {
                continue;
            };
            let xv = if x_is_num {
                match r.get(x_col) {
                    Some(Cell::Num(x)) => *x,
                    _ => continue,
                }
            } else {
                ((ri as i64) + 1) * SCALE
            };
            out.push((xv, *yv, ri));
        }
        out
    }

    /// Get display label for X column at row `ri`.
    pub fn x_label(&self, x_col: usize, ri: usize) -> String {
        self.rows
            .get(ri)
            .and_then(|r| r.get(x_col))
            .map(|c| {
                let s = c.display_string();
                if s.is_empty() {
                    format!("R{}", ri + 1)
                } else {
                    s
                }
            })
            .unwrap_or_else(|| format!("R{}", ri + 1))
    }

    /// Format a row as a clean comma-separated string for the inline row editor.
    pub fn format_row_csv_line(&self, ri: usize) -> String {
        let Some(row) = self.rows.get(ri) else {
            return String::new();
        };
        let parts: Vec<String> = row.iter().map(Cell::display_string).collect();
        parts.join(", ")
    }
}

// ============================================================================
// RFC 4180 CSV / TSV Auto-Detecting Parser (zero floats)
// ============================================================================

/// Detect the most likely delimiter (`,`, `\t`, or `;`) outside double-quoted fields.
pub fn detect_delimiter(text: &str) -> u8 {
    let mut commas = 0usize;
    let mut tabs = 0usize;
    let mut semis = 0usize;
    let mut in_quotes = false;
    let mut lines = 0usize;

    for &b in text.as_bytes() {
        match b {
            b'"' => in_quotes = !in_quotes,
            b'\n' if !in_quotes => {
                lines += 1;
                if lines >= 6 {
                    break;
                }
            }
            b',' if !in_quotes => commas += 1,
            b'\t' if !in_quotes => tabs += 1,
            b';' if !in_quotes => semis += 1,
            _ => {}
        }
    }
    if tabs > commas && tabs >= semis {
        b'\t'
    } else if semis > commas && semis > tabs {
        b';'
    } else {
        b','
    }
}

/// Parse RFC 4180 delimited text (CSV, TSV, or semicolon-CSV) with quoted field support.
pub fn parse_delimited_records(text: &str, delim: u8) -> Vec<Vec<String>> {
    let stripped = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;

    let chars: Vec<char> = stripped.chars().collect();
    let n = chars.len();
    let delim_ch = delim as char;
    let mut i = 0usize;

    while i < n {
        let ch = chars[i];
        if in_quotes {
            if ch == '"' {
                if i + 1 < n && chars[i + 1] == '"' {
                    field.push('"');
                    i += 2;
                    continue;
                } else {
                    in_quotes = false;
                    i += 1;
                    continue;
                }
            }
            field.push(ch);
            i += 1;
        } else if ch == '"' && field.trim().is_empty() {
            field.clear();
            in_quotes = true;
            i += 1;
        } else if ch == delim_ch {
            row.push(field.trim().into());
            field.clear();
            i += 1;
        } else if ch == '\r' || ch == '\n' {
            if ch == '\r' && i + 1 < n && chars[i + 1] == '\n' {
                i += 1;
            }
            row.push(field.trim().into());
            field.clear();
            if row.iter().any(|s| !s.is_empty()) {
                records.push(row);
            }
            row = Vec::new();
            i += 1;
            if records.len() > MAX_ROWS + 1 {
                break;
            }
        } else {
            field.push(ch);
            i += 1;
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field.trim().into());
        if row.iter().any(|s| !s.is_empty()) {
            records.push(row);
        }
    }
    records
}

/// Parse CSV/TSV text into a `DataTable` with automatic delimiter & header detection.
pub fn parse_csv_or_tsv(text: &str, title: &str) -> Result<DataTable, String> {
    let delim = detect_delimiter(text);
    let mut records = parse_delimited_records(text, delim);
    if records.is_empty() {
        return Err(String::from("Empty CSV/TSV input"));
    }
    let first = records.remove(0);
    let col_count = first
        .len()
        .max(records.iter().map(Vec::len).max().unwrap_or(0))
        .min(MAX_COLS);
    if col_count == 0 {
        return Err(String::from("No columns detected"));
    }

    // Check if the first row looks like pure data (all numeric) vs a header row
    let first_all_numeric = !first.is_empty()
        && first.iter().all(|s| !s.is_empty() && parse_fixed_q2(s).is_some());

    let (headers, data_recs) = if first_all_numeric && !records.is_empty() {
        let hdrs = (0..col_count).map(|i| format!("Col{}", i + 1)).collect();
        let mut all = Vec::with_capacity(records.len() + 1);
        all.push(first);
        all.extend(records);
        (hdrs, all)
    } else {
        let mut hdrs = Vec::with_capacity(col_count);
        for i in 0..col_count {
            let name = first
                .get(i)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("Col{}", i + 1));
            hdrs.push(name);
        }
        (hdrs, records)
    };

    if data_recs.is_empty() {
        return Err(String::from("CSV has headers but no data rows"));
    }

    let mut rows = Vec::with_capacity(data_recs.len().min(MAX_ROWS));
    for rec in data_recs.into_iter().take(MAX_ROWS) {
        let mut cells = Vec::with_capacity(col_count);
        for c in 0..col_count {
            let raw = rec.get(c).map(String::as_str).unwrap_or("");
            cells.push(Cell::parse_raw(raw));
        }
        rows.push(cells);
    }
    Ok(DataTable::new(title, headers, rows))
}

/// Parse a single editable CSV row line into `col_count` cells.
pub fn parse_single_row_line(line: &str, col_count: usize) -> Result<Vec<Cell>, String> {
    let delim = detect_delimiter(line);
    let mut recs = parse_delimited_records(line, delim);
    if recs.is_empty() {
        return Err(String::from("Row input is empty"));
    }
    let fields = recs.remove(0);
    let mut cells = Vec::with_capacity(col_count);
    for i in 0..col_count {
        let raw = fields.get(i).map(String::as_str).unwrap_or("");
        cells.push(Cell::parse_raw(raw));
    }
    Ok(cells)
}

// ============================================================================
// Pure-Integer Recursive-Descent JSON Parser (zero floats!)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonVal {
    Null,
    Bool(bool),
    NumRaw(String),
    Str(String),
    Array(Vec<JsonVal>),
    Object(Vec<(String, JsonVal)>),
}

impl JsonVal {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_i64_int(&self) -> Option<i64> {
        match self {
            Self::NumRaw(s) => s.trim().parse::<i64>().ok(),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Array(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonVal> {
        match self {
            Self::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn to_cell(&self) -> Cell {
        match self {
            Self::Null => Cell::Empty,
            Self::Bool(b) => Cell::Num(if *b { SCALE } else { 0 }),
            Self::NumRaw(s) => match parse_fixed_q2(s) {
                Some(v) => Cell::Num(v),
                None => Cell::Text(s.clone()),
            },
            Self::Str(s) => Cell::parse_raw(s),
            _ => Cell::Empty,
        }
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

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self) -> Result<JsonVal, String> {
        if self.depth > 32 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        let b = self.peek().ok_or_else(|| String::from("Unexpected EOF"))?;
        match b {
            b'"' => self.parse_string().map(JsonVal::Str),
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b't' => self.expect_lit(b"true").map(|_| JsonVal::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JsonVal::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_num_raw().map(JsonVal::NumRaw),
            _ => Err(format!("Unexpected JSON byte at {}", self.pos)),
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
                let esc = self.peek().ok_or_else(|| String::from("Unterminated escape"))?;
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
                            .ok_or_else(|| String::from("Invalid \\u escape"))?;
                        self.pos += 4;
                        let s = core::str::from_utf8(hex).map_err(|_| String::from("Bad UTF-8"))?;
                        let cp = u32::from_str_radix(s, 16)
                            .map_err(|_| String::from("Bad hex escape"))?;
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                    _ => out.push(esc as char),
                }
            } else if b < 0x80 {
                out.push(b as char);
                self.pos += 1;
            } else {
                // Multi-byte UTF-8 slice
                let rest = core::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                let ch = rest.chars().next().ok_or_else(|| String::from("EOF"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_num_raw(&mut self) -> Result<String, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let mut digits = 0usize;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                digits += 1;
                self.pos += 1;
            } else {
                break;
            }
        }
        if digits == 0 {
            return Err(String::from("Invalid JSON number"));
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("Bad UTF-8 number"))?;
        Ok(String::from(s))
    }

    fn parse_array(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        self.depth += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JsonVal::Array(items));
        }
        loop {
            items.push(self.parse_val()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonVal::Array(items));
                }
                _ => return Err(String::from("Expected ',' or ']' in JSON array")),
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        self.depth += 1;
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JsonVal::Object(pairs));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(String::from("Expected ':' in JSON object"));
            }
            self.pos += 1;
            let val = self.parse_val()?;
            pairs.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonVal::Object(pairs));
                }
                _ => return Err(String::from("Expected ',' or '}' in JSON object")),
            }
        }
    }
}

pub fn parse_json(src: &str) -> Result<JsonVal, String> {
    let stripped = src.strip_prefix('\u{FEFF}').unwrap_or(src);
    let mut p = JsonParser::new(stripped);
    p.parse_val()
}

/// Parse a generic JSON table:
/// - Array of objects: `[{"Build": "v1", "Boot": 120.5}, ...]`
/// - Column/row object: `{"title": "...", "headers": [...], "rows": [[...], ...]}`
pub fn parse_json_table(src: &str, default_title: &str) -> Result<DataTable, String> {
    let root = parse_json(src)?;
    table_from_json_val(&root, default_title)
}

pub fn table_from_json_val(root: &JsonVal, default_title: &str) -> Result<DataTable, String> {
    match root {
        JsonVal::Array(items) => {
            if items.is_empty() {
                return Err(String::from("Empty JSON array"));
            }
            let mut headers: Vec<String> = Vec::new();
            for item in items.iter().take(MAX_ROWS) {
                if let JsonVal::Object(pairs) = item {
                    for (k, _) in pairs {
                        if !headers.iter().any(|h| h == k) && headers.len() < MAX_COLS {
                            headers.push(k.clone());
                        }
                    }
                }
            }
            if headers.is_empty() {
                return Err(String::from("JSON array does not contain row objects"));
            }
            let mut rows = Vec::with_capacity(items.len().min(MAX_ROWS));
            for item in items.iter().take(MAX_ROWS) {
                if let JsonVal::Object(_) = item {
                    let mut row = Vec::with_capacity(headers.len());
                    for h in &headers {
                        let cell = item.get(h).map(JsonVal::to_cell).unwrap_or(Cell::Empty);
                        row.push(cell);
                    }
                    rows.push(row);
                }
            }
            if rows.is_empty() {
                return Err(String::from("No valid row objects in JSON"));
            }
            Ok(DataTable::new(default_title, headers, rows))
        }
        JsonVal::Object(_) => {
            let title = root
                .get("title")
                .and_then(JsonVal::as_str)
                .unwrap_or(default_title);
            let hdr_arr = root
                .get("headers")
                .or_else(|| root.get("columns"))
                .and_then(JsonVal::as_array)
                .ok_or_else(|| String::from("JSON object missing 'headers'/'columns'"))?;
            let row_arr = root
                .get("rows")
                .or_else(|| root.get("data"))
                .and_then(JsonVal::as_array)
                .ok_or_else(|| String::from("JSON object missing 'rows'/'data'"))?;
            let headers: Vec<String> = hdr_arr
                .iter()
                .take(MAX_COLS)
                .enumerate()
                .map(|(i, v)| {
                    v.as_str()
                        .map(String::from)
                        .unwrap_or_else(|| format!("Col{}", i + 1))
                })
                .collect();
            if headers.is_empty() {
                return Err(String::from("Empty headers in JSON"));
            }
            let mut rows = Vec::with_capacity(row_arr.len().min(MAX_ROWS));
            for rv in row_arr.iter().take(MAX_ROWS) {
                if let Some(arr) = rv.as_array() {
                    let mut cells = Vec::with_capacity(headers.len());
                    for c in 0..headers.len() {
                        cells.push(arr.get(c).map(JsonVal::to_cell).unwrap_or(Cell::Empty));
                    }
                    rows.push(cells);
                }
            }
            if rows.is_empty() {
                return Err(String::from("No data rows in JSON"));
            }
            Ok(DataTable::new(title, headers, rows))
        }
        _ => Err(String::from("Unsupported JSON root (expected array or object)")),
    }
}

// ============================================================================
// 4 Curated Built-in Datasets
// ============================================================================

pub const DATASET_COUNT: usize = 4;

pub const DATASET_NAMES: [&str; DATASET_COUNT] = [
    "OS Boot & RAM Benchmarks",
    "Monthly SaaS Revenue & MAU",
    "LLM Token Latency Scatter",
    "Hourly CPU/Mem Heatmap",
];

pub const DATASET_SHORT_NAMES: [&str; DATASET_COUNT] = [
    "OS Boot & RAM",
    "SaaS Rev & MAU",
    "LLM Latency",
    "CPU/Mem Heat",
];

#[derive(Debug, Clone)]
pub struct CuratedPreset {
    pub table: DataTable,
    pub x_col: usize,
    pub y_col: usize,
    pub y2_col: usize,
    pub show_y2: bool,
    pub default_chart_idx: usize,
}

fn num_row(label: &str, vals: &[i64]) -> Vec<Cell> {
    let mut r = Vec::with_capacity(1 + vals.len());
    r.push(Cell::Text(String::from(label)));
    for &v in vals {
        r.push(Cell::Num(v));
    }
    r
}

fn all_num_row(vals: &[i64]) -> Vec<Cell> {
    vals.iter().map(|&v| Cell::Num(v)).collect()
}

/// Build one of the 4 curated built-in datasets (0..4).
pub fn curated_dataset(index: usize) -> CuratedPreset {
    match index % DATASET_COUNT {
        0 => {
            // FreeModOS Benchmark & Throughput (opens on startup!)
            let headers = vec![
                String::from("Build"),
                String::from("Throughput"),
                String::from("IPC_Kops"),
                String::from("Boot_ms"),
                String::from("RAM_MB"),
            ];
            // Values in Q2 (hundredths)
            let rows = vec![
                num_row("v0.1", &[14520, 11200, 42000, 3840]),
                num_row("v0.2", &[18260, 14850, 38550, 3620]),
                num_row("v0.3", &[21840, 19500, 34200, 3480]),
                num_row("v0.4", &[26480, 24240, 29840, 3150]),
                num_row("v0.5", &[31250, 29880, 26500, 2940]),
                num_row("v0.6", &[36800, 35620, 23120, 2780]),
                num_row("v0.7", &[42560, 41800, 19850, 2610]),
                num_row("v0.8", &[48920, 47950, 17400, 2450]),
                num_row("v0.9", &[54840, 53400, 15280, 2320]),
                num_row("v1.0", &[61280, 59840, 12840, 2160]),
            ];
            CuratedPreset {
                table: DataTable::new("FreeModOS Benchmark & Throughput", headers, rows),
                x_col: 0,
                y_col: 1,
                y2_col: 2,
                show_y2: true,
                default_chart_idx: 0, // Bar (grouped multi-series + OLS trendline!)
            }
        }
        1 => {
            // Monthly SaaS Revenue & MAU
            let headers = vec![
                String::from("Month"),
                String::from("MRR_kUSD"),
                String::from("MAU_k"),
                String::from("ARPU_USD"),
                String::from("Churn_Pct"),
            ];
            let rows = vec![
                num_row("Jan", &[4250, 3120, 4850, 380]),
                num_row("Feb", &[4820, 3580, 4920, 360]),
                num_row("Mar", &[5540, 4120, 5050, 340]),
                num_row("Apr", &[6180, 4690, 5140, 310]),
                num_row("May", &[7050, 5340, 5280, 295]),
                num_row("Jun", &[7940, 6120, 5410, 280]),
                num_row("Jul", &[8620, 6780, 5520, 270]),
                num_row("Aug", &[9580, 7450, 5690, 255]),
                num_row("Sep", &[10740, 8290, 5840, 240]),
                num_row("Oct", &[11890, 9150, 5980, 225]),
                num_row("Nov", &[13120, 10240, 6150, 210]),
                num_row("Dec", &[14650, 11480, 6340, 195]),
            ];
            CuratedPreset {
                table: DataTable::new("Monthly SaaS Revenue & MAU", headers, rows),
                x_col: 0,
                y_col: 1,
                y2_col: 2,
                show_y2: true,
                default_chart_idx: 1, // Line multi-series
            }
        }
        2 => {
            // LLM Token Latency Scatter
            let headers = vec![
                String::from("Prompt_Tok"),
                String::from("Latency_ms"),
                String::from("Tok_Sec"),
                String::from("VRAM_GB"),
                String::from("Batch"),
            ];
            let rows = vec![
                all_num_row(&[12800, 4820, 14250, 640, 100]),
                all_num_row(&[25600, 6150, 13840, 665, 100]),
                all_num_row(&[38400, 7940, 13210, 690, 200]),
                all_num_row(&[51200, 9120, 12780, 725, 200]),
                all_num_row(&[64000, 11850, 12140, 760, 200]),
                all_num_row(&[76800, 13240, 11620, 795, 400]),
                all_num_row(&[102400, 16920, 10850, 865, 400]),
                all_num_row(&[128000, 21450, 10120, 940, 400]),
                all_num_row(&[153600, 24180, 9540, 1020, 800]),
                all_num_row(&[179200, 28940, 8920, 1110, 800]),
                all_num_row(&[204800, 32600, 8450, 1195, 800]),
                all_num_row(&[256000, 41250, 7680, 1360, 1600]),
                all_num_row(&[307200, 48400, 7020, 1540, 1600]),
                all_num_row(&[409600, 65820, 5940, 1890, 1600]),
            ];
            CuratedPreset {
                table: DataTable::new("LLM Token Latency Scatter", headers, rows),
                x_col: 0,
                y_col: 1,
                y2_col: 2,
                show_y2: false,
                default_chart_idx: 2, // Scatter + Regression
            }
        }
        _ => {
            // Hourly CPU/Mem Heatmap
            let headers = vec![
                String::from("Hour"),
                String::from("CPU_Pct"),
                String::from("Mem_Pct"),
                String::from("Disk_IO"),
                String::from("Net_Mbps"),
                String::from("Temp_C"),
            ];
            let rows = vec![
                num_row("00h", &[1840, 4210, 1420, 1250, 4450]),
                num_row("02h", &[1520, 4080, 1180, 980, 4280]),
                num_row("04h", &[2260, 4350, 3840, 1640, 4620]),
                num_row("06h", &[3180, 4820, 2950, 2840, 5040]),
                num_row("08h", &[5840, 6150, 5120, 6420, 6280]),
                num_row("10h", &[7620, 7240, 6840, 8250, 7140]),
                num_row("12h", &[8450, 7890, 7420, 9120, 7620]),
                num_row("14h", &[9120, 8340, 8150, 9680, 8050]),
                num_row("16h", &[8680, 8120, 7640, 8940, 7820]),
                num_row("18h", &[6840, 7150, 5920, 7280, 6850]),
                num_row("20h", &[4920, 6040, 4120, 5340, 5940]),
                num_row("22h", &[3140, 5120, 2480, 3120, 5120]),
            ];
            CuratedPreset {
                table: DataTable::new("Hourly CPU/Mem Heatmap", headers, rows),
                x_col: 0,
                y_col: 1,
                y2_col: 2,
                show_y2: false,
                default_chart_idx: 5, // Heatmap
            }
        }
    }
}
