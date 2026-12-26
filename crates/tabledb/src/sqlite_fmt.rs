//! Pure `no_std + alloc` SQLite3 binary file format header, B-tree, and `sqlite_master` parser.
//!
//! 100% original MIT-licensed implementation following the public SQLite3 file format layout:
//! - Validates the 16-byte `"SQLite format 3\0"` magic header.
//! - Decodes page size, read/write format versions, change counter, page count,
//!   text encoding (UTF-8 / UTF-16le / UTF-16be), schema version, user version, and SQLite version.
//! - Walks Page 1 (`sqlite_master`) B-tree leaf/interior pages to extract `CREATE TABLE`,
//!   `CREATE INDEX`, `CREATE VIEW`, and `CREATE TRIGGER` statements and rootpage numbers.
//! - Extracts table rows from leaf/interior table B-tree pages with strict bounds and cycle limits
//!   so malformed or truncated `.db`/`.sqlite` files can never panic or hang.

use alloc::{format, string::String, vec, vec::Vec};

pub const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

const MAX_BTREE_DEPTH: usize = 12;
const MAX_VISITED_PAGES: usize = 1024;
const MAX_EXTRACTED_ROWS: usize = 4096;
const MAX_MASTER_ENTRIES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    Unknown(u32),
}

impl TextEncoding {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Utf8,
            2 => Self::Utf16Le,
            3 => Self::Utf16Be,
            other => Self::Unknown(other),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
            Self::Unknown(_) => "Unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqliteHeader {
    pub page_size: u32,
    pub write_version: u8,
    pub read_version: u8,
    pub reserved_space: u8,
    pub change_counter: u32,
    pub database_pages: u32,
    pub schema_cookie: u32,
    pub schema_format: u32,
    pub encoding: TextEncoding,
    pub user_version: u32,
    pub application_id: u32,
    pub sqlite_version_num: u32,
    pub file_bytes: usize,
}

impl SqliteHeader {
    pub fn sqlite_version_string(&self) -> String {
        if self.sqlite_version_num == 0 {
            return String::from("n/a");
        }
        let major = self.sqlite_version_num / 1_000_000;
        let minor = (self.sqlite_version_num / 1_000) % 1_000;
        let patch = self.sqlite_version_num % 1_000;
        format!("{major}.{minor}.{patch}")
    }

    pub fn journal_mode_label(&self) -> &'static str {
        if self.write_version == 2 || self.read_version == 2 {
            "WAL"
        } else {
            "Rollback"
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqliteMasterEntry {
    pub obj_type: String,
    pub name: String,
    pub tbl_name: String,
    pub rootpage: u32,
    pub sql: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawCellValue {
    Null,
    Int(i64),
    DecScaled(i64), // Fixed-point scaled by 10_000
    Text(String),
    Blob(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTableRow {
    pub rowid: i64,
    pub values: Vec<RawCellValue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqliteInspection {
    pub source_name: String,
    pub header: SqliteHeader,
    pub master_entries: Vec<SqliteMasterEntry>,
    pub used_fallback_scan: bool,
}

impl SqliteInspection {
    pub fn summary_line(&self) -> String {
        let tables = self
            .master_entries
            .iter()
            .filter(|e| e.obj_type.eq_ignore_ascii_case("table"))
            .count();
        format!(
            "{} | SQLite3 {} | page {}B | {} | schema v{} | {} tbl",
            self.source_name,
            self.header.sqlite_version_string(),
            self.header.page_size,
            self.header.encoding.label(),
            self.header.schema_format,
            tables,
        )
    }
}

#[inline]
fn read_be_u16(bytes: &[u8], off: usize) -> Option<u16> {
    let s = bytes.get(off..off.checked_add(2)?)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

#[inline]
fn read_be_u32(bytes: &[u8], off: usize) -> Option<u32> {
    let s = bytes.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

/// Returns `true` if `bytes` begins with the 16-byte SQLite3 magic string.
pub fn is_sqlite3_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 16 && &bytes[..16] == SQLITE_MAGIC
}

/// Parse the 100-byte SQLite3 file header. Never panics on truncated or corrupt buffers.
pub fn parse_header(bytes: &[u8]) -> Result<SqliteHeader, &'static str> {
    if bytes.len() < 100 {
        return Err("File smaller than 100-byte SQLite3 header");
    }
    if !is_sqlite3_bytes(bytes) {
        return Err("Missing 'SQLite format 3' header magic");
    }
    let raw_ps = read_be_u16(bytes, 16).ok_or("Truncated page size")?;
    let page_size: u32 = if raw_ps == 1 { 65_536 } else { raw_ps as u32 };
    if !(512..=65_536).contains(&page_size) || !page_size.is_power_of_two() {
        return Err("Invalid SQLite3 page size");
    }
    let write_version = bytes[18];
    let read_version = bytes[19];
    let reserved_space = bytes[20];
    let change_counter = read_be_u32(bytes, 24).unwrap_or(0);
    let database_pages = read_be_u32(bytes, 28).unwrap_or(0);
    let schema_cookie = read_be_u32(bytes, 40).unwrap_or(0);
    let schema_format = read_be_u32(bytes, 44).unwrap_or(0);
    let encoding = TextEncoding::from_u32(read_be_u32(bytes, 56).unwrap_or(1));
    let user_version = read_be_u32(bytes, 60).unwrap_or(0);
    let application_id = read_be_u32(bytes, 68).unwrap_or(0);
    let sqlite_version_num = read_be_u32(bytes, 96).unwrap_or(0);

    Ok(SqliteHeader {
        page_size,
        write_version,
        read_version,
        reserved_space,
        change_counter,
        database_pages,
        schema_cookie,
        schema_format,
        encoding,
        user_version,
        application_id,
        sqlite_version_num,
        file_bytes: bytes.len(),
    })
}

/// Decode a SQLite3 big-endian varint (1 to 9 bytes).
/// Returns `(value, bytes_consumed)`.
pub fn read_varint(buf: &[u8]) -> Option<(u64, usize)> {
    if buf.is_empty() {
        return None;
    }
    let mut val: u64 = 0;
    for (i, &b) in buf.iter().take(9).enumerate() {
        if i == 8 {
            val = (val << 8) | (b as u64);
            return Some((val, 9));
        }
        val = (val << 7) | ((b & 0x7F) as u64);
        if (b & 0x80) == 0 {
            return Some((val, i + 1));
        }
    }
    None
}

/// Encode a `u64` into SQLite3 big-endian varint format.
pub fn write_varint(mut v: u64, out: &mut Vec<u8>) {
    if v <= 0x7F {
        out.push(v as u8);
        return;
    }
    if v >= (1u64 << 56) {
        let mut buf = [0u8; 9];
        buf[8] = (v & 0xFF) as u8;
        v >>= 8;
        for i in (0..8).rev() {
            buf[i] = ((v & 0x7F) as u8) | 0x80;
            v >>= 7;
        }
        out.extend_from_slice(&buf);
        return;
    }
    let mut tmp = [0u8; 9];
    let mut n = 0usize;
    tmp[n] = (v & 0x7F) as u8;
    n += 1;
    v >>= 7;
    while v > 0 && n < 8 {
        tmp[n] = ((v & 0x7F) as u8) | 0x80;
        n += 1;
        v >>= 7;
    }
    for i in (0..n).rev() {
        out.push(tmp[i]);
    }
}

fn read_signed_be(bytes: &[u8]) -> i64 {
    if bytes.is_empty() {
        return 0;
    }
    let neg = (bytes[0] & 0x80) != 0;
    let mut acc: u64 = if neg { u64::MAX } else { 0 };
    for &b in bytes.iter().take(8) {
        acc = (acc << 8) | (b as u64);
    }
    acc as i64
}

/// Convert raw IEEE-754 f64 big-endian bits to scaled fixed-point (x10_000) using integer bit math.
fn ieee754_be_to_scaled_10000(bytes: &[u8]) -> Option<i64> {
    if bytes.len() < 8 {
        return None;
    }
    let bits = u64::from_be_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]);
    let sign = (bits >> 63) != 0;
    let exp_raw = ((bits >> 52) & 0x7FF) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    if exp_raw == 0x7FF {
        return None; // NaN or Inf
    }
    if exp_raw == 0 && frac == 0 {
        return Some(0);
    }
    let (mantissa, exp2): (u128, i32) = if exp_raw == 0 {
        (frac as u128, 1 - 1023 - 52)
    } else {
        (((1u64 << 52) | frac) as u128, exp_raw - 1023 - 52)
    };
    let scaled_num = mantissa.checked_mul(10_000u128)?;
    let mag: u128 = if exp2 >= 0 {
        if exp2 > 60 {
            return None;
        }
        scaled_num.checked_shl(exp2 as u32)?
    } else {
        let shift = (-exp2) as u32;
        if shift >= 120 {
            0
        } else {
            let half = 1u128 << (shift - 1);
            scaled_num.saturating_add(half) >> shift
        }
    };
    if mag > i64::MAX as u128 {
        return None;
    }
    let signed = if sign { -(mag as i64) } else { mag as i64 };
    Some(signed)
}

fn decode_sqlite_text(raw: &[u8], enc: TextEncoding) -> String {
    match enc {
        TextEncoding::Utf8 | TextEncoding::Unknown(_) => {
            String::from_utf8_lossy(raw).into_owned()
        }
        TextEncoding::Utf16Le => {
            let mut u16s = Vec::with_capacity(raw.len() / 2);
            let mut i = 0;
            while i + 1 < raw.len() {
                u16s.push(u16::from_le_bytes([raw[i], raw[i + 1]]));
                i += 2;
            }
            String::from_utf16_lossy(&u16s)
        }
        TextEncoding::Utf16Be => {
            let mut u16s = Vec::with_capacity(raw.len() / 2);
            let mut i = 0;
            while i + 1 < raw.len() {
                u16s.push(u16::from_be_bytes([raw[i], raw[i + 1]]));
                i += 2;
            }
            String::from_utf16_lossy(&u16s)
        }
    }
}

/// Decode a SQLite3 record payload into column values. Never panics on truncated records.
pub fn decode_record(payload: &[u8], enc: TextEncoding) -> Option<Vec<RawCellValue>> {
    let (hdr_len_u64, hdr_var_len) = read_varint(payload)?;
    let hdr_len = usize::try_from(hdr_len_u64).ok()?;
    if hdr_len < hdr_var_len || hdr_len > payload.len() {
        return None;
    }
    let mut serial_types = Vec::new();
    let mut pos = hdr_var_len;
    while pos < hdr_len && serial_types.len() < 64 {
        let (st, n) = read_varint(&payload[pos..hdr_len])?;
        if n == 0 {
            break;
        }
        serial_types.push(st);
        pos += n;
    }

    let mut body_pos = hdr_len;
    let mut values = Vec::with_capacity(serial_types.len());
    for st in serial_types {
        match st {
            0 => values.push(RawCellValue::Null),
            1 => {
                let s = payload.get(body_pos..body_pos + 1)?;
                body_pos += 1;
                values.push(RawCellValue::Int(read_signed_be(s)));
            }
            2 => {
                let s = payload.get(body_pos..body_pos + 2)?;
                body_pos += 2;
                values.push(RawCellValue::Int(read_signed_be(s)));
            }
            3 => {
                let s = payload.get(body_pos..body_pos + 3)?;
                body_pos += 3;
                values.push(RawCellValue::Int(read_signed_be(s)));
            }
            4 => {
                let s = payload.get(body_pos..body_pos + 4)?;
                body_pos += 4;
                values.push(RawCellValue::Int(read_signed_be(s)));
            }
            5 => {
                let s = payload.get(body_pos..body_pos + 6)?;
                body_pos += 6;
                values.push(RawCellValue::Int(read_signed_be(s)));
            }
            6 => {
                let s = payload.get(body_pos..body_pos + 8)?;
                body_pos += 8;
                values.push(RawCellValue::Int(read_signed_be(s)));
            }
            7 => {
                let s = payload.get(body_pos..body_pos + 8)?;
                body_pos += 8;
                match ieee754_be_to_scaled_10000(s) {
                    Some(scaled) => values.push(RawCellValue::DecScaled(scaled)),
                    None => values.push(RawCellValue::Null),
                }
            }
            8 => values.push(RawCellValue::Int(0)),
            9 => values.push(RawCellValue::Int(1)),
            10 | 11 => values.push(RawCellValue::Null),
            n if n >= 12 && (n % 2) == 0 => {
                let len = usize::try_from((n - 12) / 2).ok()?;
                let end = body_pos.checked_add(len)?;
                if end > payload.len() {
                    // Truncated local payload (e.g. overflow page); clamp safely
                    let avail = payload.len().saturating_sub(body_pos);
                    body_pos = payload.len();
                    values.push(RawCellValue::Blob(avail));
                } else {
                    body_pos = end;
                    values.push(RawCellValue::Blob(len));
                }
            }
            n => {
                let len = usize::try_from((n - 13) / 2).ok()?;
                let end = body_pos.checked_add(len)?;
                if end > payload.len() {
                    let s = &payload[body_pos..];
                    body_pos = payload.len();
                    values.push(RawCellValue::Text(decode_sqlite_text(s, enc)));
                } else {
                    let s = &payload[body_pos..end];
                    body_pos = end;
                    values.push(RawCellValue::Text(decode_sqlite_text(s, enc)));
                }
            }
        }
    }
    Some(values)
}

fn page_slice(file: &[u8], page_size: u32, page_no: u32) -> Option<&[u8]> {
    if page_no == 0 {
        return None;
    }
    let ps = page_size as usize;
    let start = (page_no as usize).checked_sub(1)?.checked_mul(ps)?;
    if start >= file.len() {
        return None;
    }
    let end = start.saturating_add(ps).min(file.len());
    Some(&file[start..end])
}

/// Walk a table B-tree rooted at `root_page` (1-based) and extract decoded rows safely.
pub fn read_table_btree_rows(
    file: &[u8],
    header: &SqliteHeader,
    root_page: u32,
    max_rows: usize,
) -> Vec<RawTableRow> {
    let mut rows = Vec::new();
    let mut visited = Vec::new();
    let cap = max_rows.min(MAX_EXTRACTED_ROWS);
    walk_table_page(file, header, root_page, 0, &mut visited, &mut rows, cap);
    rows
}

fn walk_table_page(
    file: &[u8],
    header: &SqliteHeader,
    page_no: u32,
    depth: usize,
    visited: &mut Vec<u32>,
    out: &mut Vec<RawTableRow>,
    max_rows: usize,
) {
    if depth >= MAX_BTREE_DEPTH || visited.len() >= MAX_VISITED_PAGES || out.len() >= max_rows {
        return;
    }
    if visited.contains(&page_no) {
        return;
    }
    visited.push(page_no);

    let Some(page) = page_slice(file, header.page_size, page_no) else {
        return;
    };
    let hdr_off = if page_no == 1 { 100usize } else { 0usize };
    if page.len() < hdr_off + 8 {
        return;
    }
    let page_type = page[hdr_off];
    let cell_count = read_be_u16(page, hdr_off + 3).unwrap_or(0) as usize;

    match page_type {
        // Table B-Tree Leaf Page
        0x0D => {
            let ptr_array_off = hdr_off + 8;
            let usable = header.page_size.saturating_sub(header.reserved_space as u32) as usize;
            let max_local = usable.saturating_sub(35);
            for i in 0..cell_count {
                if out.len() >= max_rows {
                    break;
                }
                let Some(ptr) = read_be_u16(page, ptr_array_off + i * 2) else {
                    break;
                };
                let cell_off = ptr as usize;
                if cell_off >= page.len() {
                    continue;
                }
                let cell = &page[cell_off..];
                let Some((payload_len_u64, n1)) = read_varint(cell) else {
                    continue;
                };
                let Some((rowid_u64, n2)) = read_varint(cell.get(n1..).unwrap_or(&[])) else {
                    continue;
                };
                let payload_start = n1 + n2;
                let payload_len = usize::try_from(payload_len_u64).unwrap_or(0);
                let local_len = if payload_len <= max_local {
                    payload_len
                } else {
                    let min_local = usable.saturating_sub(35).min(usable.saturating_sub(12) * 32 / 255);
                    let k = min_local + ((payload_len - min_local) % usable.saturating_sub(4).max(1));
                    if k <= max_local { k } else { min_local }
                };
                let avail_end = payload_start.saturating_add(local_len).min(cell.len());
                if avail_end <= payload_start {
                    continue;
                }
                if let Some(vals) = decode_record(&cell[payload_start..avail_end], header.encoding) {
                    out.push(RawTableRow {
                        rowid: rowid_u64 as i64,
                        values: vals,
                    });
                }
            }
        }
        // Table B-Tree Interior Page
        0x05 => {
            if page.len() < hdr_off + 12 {
                return;
            }
            let right_child = read_be_u32(page, hdr_off + 8).unwrap_or(0);
            let ptr_array_off = hdr_off + 12;
            for i in 0..cell_count {
                if out.len() >= max_rows {
                    break;
                }
                let Some(ptr) = read_be_u16(page, ptr_array_off + i * 2) else {
                    break;
                };
                let cell_off = ptr as usize;
                if let Some(child_page) = read_be_u32(page, cell_off) {
                    walk_table_page(file, header, child_page, depth + 1, visited, out, max_rows);
                }
            }
            if right_child != 0 && out.len() < max_rows {
                walk_table_page(file, header, right_child, depth + 1, visited, out, max_rows);
            }
        }
        _ => {}
    }
}

fn cell_as_string(v: Option<&RawCellValue>) -> String {
    match v {
        Some(RawCellValue::Text(s)) => s.clone(),
        Some(RawCellValue::Int(n)) => format!("{n}"),
        _ => String::new(),
    }
}

fn cell_as_u32(v: Option<&RawCellValue>) -> u32 {
    match v {
        Some(RawCellValue::Int(n)) if *n >= 0 => *n as u32,
        _ => 0,
    }
}

/// Fallback scanner for `CREATE TABLE` DDL statements in page 1 if B-tree cells are damaged.
fn scan_create_table_fallback(bytes: &[u8]) -> Vec<SqliteMasterEntry> {
    let limit = bytes.len().min(65_536);
    let hay = &bytes[..limit];
    let mut entries = Vec::new();
    let mut i = 0usize;
    while i + 12 < hay.len() && entries.len() < MAX_MASTER_ENTRIES {
        if hay[i..].len() >= 12 && hay[i..i + 12].eq_ignore_ascii_case(b"CREATE TABLE") {
            let mut end = i;
            let mut depth = 0i32;
            let mut saw_paren = false;
            while end < hay.len() && (end - i) < 1024 {
                let b = hay[end];
                if b < 0x20 && b != b'\n' && b != b'\r' && b != b'\t' {
                    break;
                }
                if b == b'(' {
                    depth += 1;
                    saw_paren = true;
                } else if b == b')' {
                    depth -= 1;
                    if saw_paren && depth <= 0 {
                        end += 1;
                        break;
                    }
                }
                end += 1;
            }
            if saw_paren {
                let sql = String::from(String::from_utf8_lossy(&hay[i..end]).trim());
                let name = extract_table_name_from_ddl(&sql);
                if !name.is_empty() && !entries.iter().any(|e: &SqliteMasterEntry| e.name == name) {
                    entries.push(SqliteMasterEntry {
                        obj_type: String::from("table"),
                        name: name.clone(),
                        tbl_name: name,
                        rootpage: 0,
                        sql,
                    });
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    entries
}

fn extract_table_name_from_ddl(sql: &str) -> String {
    let mut words = sql.split_whitespace();
    let _ = words.next(); // CREATE
    let _ = words.next(); // TABLE
    let mut next = words.next().unwrap_or("");
    if next.eq_ignore_ascii_case("IF") {
        let _ = words.next(); // NOT
        let _ = words.next(); // EXISTS
        next = words.next().unwrap_or("");
    }
    let trimmed = next
        .split('(')
        .next()
        .unwrap_or("")
        .trim_matches(|c| matches!(c, '"' | '\'' | '`' | '[' | ']'));
    String::from(trimmed)
}

/// Inspect a raw SQLite3 binary file buffer: validates header and extracts `sqlite_master` schema.
pub fn inspect_sqlite3(source_name: &str, bytes: &[u8]) -> Result<SqliteInspection, &'static str> {
    let header = parse_header(bytes)?;
    let raw_rows = read_table_btree_rows(bytes, &header, 1, MAX_MASTER_ENTRIES);
    let mut entries = Vec::new();
    for row in &raw_rows {
        if row.values.len() >= 5 {
            let obj_type = cell_as_string(row.values.first());
            let name = cell_as_string(row.values.get(1));
            let tbl_name = cell_as_string(row.values.get(2));
            let rootpage = cell_as_u32(row.values.get(3));
            let sql = cell_as_string(row.values.get(4));
            if !obj_type.is_empty() && !name.is_empty() {
                entries.push(SqliteMasterEntry {
                    obj_type,
                    name,
                    tbl_name,
                    rootpage,
                    sql,
                });
            }
        }
    }
    let used_fallback_scan = entries.is_empty();
    if used_fallback_scan {
        entries = scan_create_table_fallback(bytes);
    }

    Ok(SqliteInspection {
        source_name: String::from(source_name),
        header,
        master_entries: entries,
        used_fallback_scan,
    })
}

/// Convert scaled fixed-point (x10_000) to raw IEEE-754 f64 big-endian bits using pure integer math.
/// Zero floating-point instructions — safe under `#![deny(clippy::float_arithmetic)]` on bare metal.
pub fn scaled_10000_to_ieee754_be(scaled: i64) -> [u8; 8] {
    if scaled == 0 {
        return [0u8; 8];
    }
    let sign: u64 = if scaled < 0 { 1u64 << 63 } else { 0 };
    let n: u128 = scaled.unsigned_abs() as u128;
    let d: u128 = 10_000u128;

    // Find integer exp2 such that 2^exp2 <= n/d < 2^(exp2 + 1)
    let mut exp2: i32 = 0;
    if n >= d {
        while (d << ((exp2 + 1) as u32)) <= n {
            exp2 += 1;
        }
    } else {
        let mut s: u32 = 1;
        while (n << s) < d {
            s += 1;
        }
        exp2 = -(s as i32);
    }

    // Compute 53-bit significand m = round((n / d) * 2^(52 - exp2)) with round-to-nearest-even
    let shift = 52 - exp2;
    let mut q: u128;
    if shift >= 0 {
        let num = n << (shift as u32);
        q = num / d;
        let rem = num % d;
        let twice = rem << 1;
        if twice > d || (twice == d && (q & 1) == 1) {
            q += 1;
        }
    } else {
        let den = d << ((-shift) as u32);
        q = n / den;
        let rem = n % den;
        let twice = rem << 1;
        if twice > den || (twice == den && (q & 1) == 1) {
            q += 1;
        }
    }

    if q >= (1u128 << 53) {
        q >>= 1;
        exp2 += 1;
    }

    let biased_exp = ((exp2 + 1023) as u64) & 0x7FF;
    let frac = (q as u64) & ((1u64 << 52) - 1);
    (sign | (biased_exp << 52) | frac).to_be_bytes()
}

/// Encode a single SQLite3 record from typed values (spec-compliant serial types 0..9, 12+, 13+).
pub fn encode_record(values: &[RawCellValue]) -> Vec<u8> {
    let mut serials = Vec::new();
    let mut body = Vec::new();
    for v in values {
        match v {
            RawCellValue::Null => write_varint(0, &mut serials),
            RawCellValue::Int(0) => write_varint(8, &mut serials),
            RawCellValue::Int(1) => write_varint(9, &mut serials),
            RawCellValue::Int(n) if *n >= i8::MIN as i64 && *n <= i8::MAX as i64 => {
                write_varint(1, &mut serials);
                body.push(*n as i8 as u8);
            }
            RawCellValue::Int(n) if *n >= i16::MIN as i64 && *n <= i16::MAX as i64 => {
                write_varint(2, &mut serials);
                body.extend_from_slice(&(*n as i16).to_be_bytes());
            }
            RawCellValue::Int(n) if *n >= i32::MIN as i64 && *n <= i32::MAX as i64 => {
                write_varint(4, &mut serials);
                body.extend_from_slice(&(*n as i32).to_be_bytes());
            }
            RawCellValue::Int(n) => {
                write_varint(6, &mut serials);
                body.extend_from_slice(&n.to_be_bytes());
            }
            RawCellValue::DecScaled(scaled) => {
                // Native SQLite3 serial type 7 (IEEE-754 big-endian f64) via integer bit math
                write_varint(7, &mut serials);
                body.extend_from_slice(&scaled_10000_to_ieee754_be(*scaled));
            }
            RawCellValue::Text(s) => {
                let sb = s.as_bytes();
                write_varint((sb.len() as u64) * 2 + 13, &mut serials);
                body.extend_from_slice(sb);
            }
            RawCellValue::Blob(len) => {
                write_varint((*len as u64) * 2 + 12, &mut serials);
                body.resize(body.len() + *len, 0);
            }
        }
    }
    let mut hdr_len = serials.len() + 1;
    let mut hdr_len_var = Vec::new();
    write_varint(hdr_len as u64, &mut hdr_len_var);
    if hdr_len_var.len() > 1 {
        hdr_len = serials.len() + hdr_len_var.len();
        hdr_len_var.clear();
        write_varint(hdr_len as u64, &mut hdr_len_var);
    }
    let mut out = Vec::with_capacity(hdr_len + body.len());
    out.extend_from_slice(&hdr_len_var);
    out.extend_from_slice(&serials);
    out.extend_from_slice(&body);
    out
}

fn write_leaf_page(page: &mut [u8], hdr_off: usize, cells: &[(u64, Vec<u8>)]) {
    let page_len = page.len();
    let mut content_pos = page_len;
    let mut ptrs = Vec::with_capacity(cells.len());

    for (rowid, payload) in cells {
        let mut cell = Vec::new();
        write_varint(payload.len() as u64, &mut cell);
        write_varint(*rowid, &mut cell);
        cell.extend_from_slice(payload);
        if cell.len() > content_pos.saturating_sub(hdr_off + 8 + cells.len() * 2) {
            break;
        }
        content_pos -= cell.len();
        page[content_pos..content_pos + cell.len()].copy_from_slice(&cell);
        ptrs.push(content_pos as u16);
    }

    page[hdr_off] = 0x0D; // Table leaf B-tree page
    page[hdr_off + 1..hdr_off + 3].copy_from_slice(&0u16.to_be_bytes());
    page[hdr_off + 3..hdr_off + 5].copy_from_slice(&(ptrs.len() as u16).to_be_bytes());
    let content_u16 = if content_pos >= 65_536 { 0 } else { content_pos as u16 };
    page[hdr_off + 5..hdr_off + 7].copy_from_slice(&content_u16.to_be_bytes());
    page[hdr_off + 7] = 0;

    let ptr_off = hdr_off + 8;
    for (i, ptr) in ptrs.iter().enumerate() {
        let pos = ptr_off + i * 2;
        page[pos..pos + 2].copy_from_slice(&ptr.to_be_bytes());
    }
}

/// Build a real, spec-compliant 3-page SQLite3 database binary (`sample.db`) in memory.
/// Used both to seed `/home/.appdata/tabledb/sample.db` and for unit tests.
pub fn build_sample_sqlite_db() -> Vec<u8> {
    const PAGE_SIZE: usize = 4096;
    const NUM_PAGES: usize = 3;
    let mut buf = vec![0u8; PAGE_SIZE * NUM_PAGES];

    // 100-byte SQLite3 database header on Page 1
    buf[0..16].copy_from_slice(SQLITE_MAGIC);
    buf[16..18].copy_from_slice(&(PAGE_SIZE as u16).to_be_bytes());
    buf[18] = 1; // write version
    buf[19] = 1; // read version
    buf[20] = 0; // reserved space
    buf[21] = 64;
    buf[22] = 32;
    buf[23] = 32;
    buf[24..28].copy_from_slice(&3u32.to_be_bytes()); // file change counter
    buf[28..32].copy_from_slice(&(NUM_PAGES as u32).to_be_bytes());
    buf[40..44].copy_from_slice(&2u32.to_be_bytes()); // schema cookie
    buf[44..48].copy_from_slice(&4u32.to_be_bytes()); // schema format 4
    buf[56..60].copy_from_slice(&1u32.to_be_bytes()); // UTF-8 encoding
    buf[60..64].copy_from_slice(&1u32.to_be_bytes()); // user_version
    buf[92..96].copy_from_slice(&3u32.to_be_bytes()); // version-valid-for
    buf[96..100].copy_from_slice(&3_045_001u32.to_be_bytes()); // SQLite 3.45.1

    // Page 1: sqlite_master entries
    let master_cells = vec![
        (
            1u64,
            encode_record(&[
                RawCellValue::Text(String::from("table")),
                RawCellValue::Text(String::from("packages")),
                RawCellValue::Text(String::from("packages")),
                RawCellValue::Int(2),
                RawCellValue::Text(String::from(
                    "CREATE TABLE packages (id INTEGER PRIMARY KEY, name TEXT, version TEXT, license TEXT, size_kb INTEGER)",
                )),
            ]),
        ),
        (
            2u64,
            encode_record(&[
                RawCellValue::Text(String::from("table")),
                RawCellValue::Text(String::from("releases")),
                RawCellValue::Text(String::from("releases")),
                RawCellValue::Int(3),
                RawCellValue::Text(String::from(
                    "CREATE TABLE releases (id INTEGER PRIMARY KEY, channel TEXT, build INTEGER, status TEXT)",
                )),
            ]),
        ),
    ];
    write_leaf_page(&mut buf[0..PAGE_SIZE], 100, &master_cells);

    // Page 2: packages rows (INTEGER PRIMARY KEY id stored as rowid, NULL in record slot 0)
    let pkg_cells = vec![
        (
            1u64,
            encode_record(&[
                RawCellValue::Null,
                RawCellValue::Text(String::from("tabledb")),
                RawCellValue::Text(String::from("0.1.0")),
                RawCellValue::Text(String::from("MIT")),
                RawCellValue::Int(148),
            ]),
        ),
        (
            2u64,
            encode_record(&[
                RawCellValue::Null,
                RawCellValue::Text(String::from("sheetlite")),
                RawCellValue::Text(String::from("0.1.0")),
                RawCellValue::Text(String::from("MIT")),
                RawCellValue::Int(162),
            ]),
        ),
        (
            3u64,
            encode_record(&[
                RawCellValue::Null,
                RawCellValue::Text(String::from("hexview")),
                RawCellValue::Text(String::from("0.1.0")),
                RawCellValue::Text(String::from("MIT")),
                RawCellValue::Int(119),
            ]),
        ),
        (
            4u64,
            encode_record(&[
                RawCellValue::Null,
                RawCellValue::Text(String::from("gitdesk")),
                RawCellValue::Text(String::from("0.1.0")),
                RawCellValue::Text(String::from("MIT")),
                RawCellValue::Int(174),
            ]),
        ),
    ];
    write_leaf_page(&mut buf[PAGE_SIZE..PAGE_SIZE * 2], 0, &pkg_cells);

    // Page 3: releases rows
    let rel_cells = vec![
        (
            1u64,
            encode_record(&[
                RawCellValue::Null,
                RawCellValue::Text(String::from("stable")),
                RawCellValue::Int(104),
                RawCellValue::Text(String::from("verified")),
            ]),
        ),
        (
            2u64,
            encode_record(&[
                RawCellValue::Null,
                RawCellValue::Text(String::from("beta")),
                RawCellValue::Int(109),
                RawCellValue::Text(String::from("testing")),
            ]),
        ),
        (
            3u64,
            encode_record(&[
                RawCellValue::Null,
                RawCellValue::Text(String::from("nightly")),
                RawCellValue::Int(115),
                RawCellValue::Text(String::from("canary")),
            ]),
        ),
    ];
    write_leaf_page(&mut buf[PAGE_SIZE * 2..PAGE_SIZE * 3], 0, &rel_cells);

    buf
}

// ============================================================================
// Multi-Page Spec-Compliant SQLite3 B-Tree Writer (Table 0x0D/0x05 & Index 0x0A)
// ============================================================================

pub const WRITER_PAGE_SIZE: usize = 4096;
const MAX_LOCAL_CELL_BYTES: usize = 3900;

#[derive(Debug, Clone)]
pub struct SqliteTableExport {
    pub name: String,
    pub create_sql: String,
    pub rows: Vec<(u64, Vec<RawCellValue>)>,
}

#[derive(Debug, Clone)]
pub struct SqliteIndexExport {
    pub name: String,
    pub table_name: String,
    pub create_sql: String,
    /// Pre-sorted key records (each ending with rowid as final RawCellValue::Int).
    pub entries: Vec<Vec<RawCellValue>>,
}

#[derive(Debug, Clone, Copy)]
pub struct SqliteWriteOptions {
    pub change_counter: u32,
    pub schema_cookie: u32,
    pub user_version: u32,
    pub wal_header: bool,
}

impl Default for SqliteWriteOptions {
    fn default() -> Self {
        Self {
            change_counter: 1,
            schema_cookie: 1,
            user_version: 1,
            wal_header: false,
        }
    }
}

fn encode_table_leaf_cell(rowid: u64, payload: &[u8]) -> Vec<u8> {
    let mut cell = Vec::with_capacity(payload.len() + 18);
    write_varint(payload.len() as u64, &mut cell);
    write_varint(rowid, &mut cell);
    cell.extend_from_slice(payload);
    cell
}

fn encode_index_leaf_cell(payload: &[u8]) -> Vec<u8> {
    let mut cell = Vec::with_capacity(payload.len() + 10);
    write_varint(payload.len() as u64, &mut cell);
    cell.extend_from_slice(payload);
    cell
}

fn pack_table_leaf_groups(cells: &[(u64, Vec<u8>)], first_page_hdr_off: usize) -> Vec<Vec<(u64, Vec<u8>)>> {
    if cells.is_empty() {
        return vec![Vec::new()];
    }
    let mut groups: Vec<Vec<(u64, Vec<u8>)>> = Vec::new();
    let mut cur: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut cur_bytes = 0usize;
    let mut hdr_off = first_page_hdr_off;

    for (rowid, payload) in cells {
        let clamped_len = payload.len().min(MAX_LOCAL_CELL_BYTES);
        let cell_bytes = encode_table_leaf_cell(*rowid, &payload[..clamped_len]).len();
        let avail = WRITER_PAGE_SIZE.saturating_sub(hdr_off + 8);
        let needed = cur_bytes + cell_bytes + (cur.len() + 1) * 2;
        if !cur.is_empty() && needed > avail {
            groups.push(cur);
            cur = Vec::new();
            cur_bytes = 0;
            hdr_off = 0;
        }
        cur_bytes += cell_bytes;
        cur.push((*rowid, payload[..clamped_len].to_vec()));
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    groups
}

fn write_table_interior_page(
    page: &mut [u8],
    hdr_off: usize,
    children: &[(u32, u64)], // (left_child_page_no, max_rowid_in_left)
    right_child_page_no: u32,
) {
    let page_len = page.len();
    let mut content_pos = page_len;
    let mut ptrs = Vec::with_capacity(children.len());

    for &(child_page, key) in children {
        let mut cell = Vec::with_capacity(13);
        cell.extend_from_slice(&child_page.to_be_bytes());
        write_varint(key, &mut cell);
        if cell.len() > content_pos.saturating_sub(hdr_off + 12 + children.len() * 2) {
            break;
        }
        content_pos -= cell.len();
        page[content_pos..content_pos + cell.len()].copy_from_slice(&cell);
        ptrs.push(content_pos as u16);
    }

    page[hdr_off] = 0x05; // Table interior B-tree page
    page[hdr_off + 1..hdr_off + 3].copy_from_slice(&0u16.to_be_bytes());
    page[hdr_off + 3..hdr_off + 5].copy_from_slice(&(ptrs.len() as u16).to_be_bytes());
    let content_u16 = if content_pos >= 65_536 { 0 } else { content_pos as u16 };
    page[hdr_off + 5..hdr_off + 7].copy_from_slice(&content_u16.to_be_bytes());
    page[hdr_off + 7] = 0;
    page[hdr_off + 8..hdr_off + 12].copy_from_slice(&right_child_page_no.to_be_bytes());

    let ptr_off = hdr_off + 12;
    for (i, ptr) in ptrs.iter().enumerate() {
        let pos = ptr_off + i * 2;
        page[pos..pos + 2].copy_from_slice(&ptr.to_be_bytes());
    }
}

fn write_index_leaf_page(page: &mut [u8], payloads: &[Vec<u8>]) {
    let page_len = page.len();
    let mut content_pos = page_len;
    let mut ptrs = Vec::with_capacity(payloads.len());

    for payload in payloads {
        let cell = encode_index_leaf_cell(payload);
        if cell.len() > content_pos.saturating_sub(8 + payloads.len() * 2) {
            break;
        }
        content_pos -= cell.len();
        page[content_pos..content_pos + cell.len()].copy_from_slice(&cell);
        ptrs.push(content_pos as u16);
    }

    page[0] = 0x0A; // Index leaf B-tree page
    page[1..3].copy_from_slice(&0u16.to_be_bytes());
    page[3..5].copy_from_slice(&(ptrs.len() as u16).to_be_bytes());
    let content_u16 = if content_pos >= 65_536 { 0 } else { content_pos as u16 };
    page[5..7].copy_from_slice(&content_u16.to_be_bytes());
    page[7] = 0;

    for (i, ptr) in ptrs.iter().enumerate() {
        let pos = 8 + i * 2;
        page[pos..pos + 2].copy_from_slice(&ptr.to_be_bytes());
    }
}

fn pack_index_leaf_groups(payloads: &[Vec<u8>]) -> Vec<Vec<Vec<u8>>> {
    if payloads.is_empty() {
        return vec![Vec::new()];
    }
    let mut groups: Vec<Vec<Vec<u8>>> = Vec::new();
    let mut cur: Vec<Vec<u8>> = Vec::new();
    let mut cur_bytes = 0usize;
    let avail = WRITER_PAGE_SIZE.saturating_sub(16);

    for p in payloads {
        let clamped = &p[..p.len().min(MAX_LOCAL_CELL_BYTES)];
        let cell_bytes = encode_index_leaf_cell(clamped).len();
        let needed = cur_bytes + cell_bytes + (cur.len() + 1) * 2;
        if !cur.is_empty() && needed > avail {
            groups.push(cur);
            cur = Vec::new();
            cur_bytes = 0;
        }
        cur_bytes += cell_bytes;
        cur.push(clamped.to_vec());
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    groups
}

fn write_index_interior_page(
    page: &mut [u8],
    children: &[(u32, Vec<u8>)], // (left_child_page_no, separator_payload)
    right_child_page_no: u32,
) {
    let page_len = page.len();
    let mut content_pos = page_len;
    let mut ptrs = Vec::with_capacity(children.len());

    for (child_page, payload) in children {
        let mut cell = Vec::with_capacity(14 + payload.len());
        cell.extend_from_slice(&child_page.to_be_bytes());
        write_varint(payload.len() as u64, &mut cell);
        cell.extend_from_slice(payload);
        if cell.len() > content_pos.saturating_sub(12 + children.len() * 2) {
            break;
        }
        content_pos -= cell.len();
        page[content_pos..content_pos + cell.len()].copy_from_slice(&cell);
        ptrs.push(content_pos as u16);
    }

    page[0] = 0x02; // Index interior B-tree page
    page[1..3].copy_from_slice(&0u16.to_be_bytes());
    page[3..5].copy_from_slice(&(ptrs.len() as u16).to_be_bytes());
    let content_u16 = if content_pos >= 65_536 { 0 } else { content_pos as u16 };
    page[5..7].copy_from_slice(&content_u16.to_be_bytes());
    page[7] = 0;
    page[8..12].copy_from_slice(&right_child_page_no.to_be_bytes());

    for (i, ptr) in ptrs.iter().enumerate() {
        let pos = 12 + i * 2;
        page[pos..pos + 2].copy_from_slice(&ptr.to_be_bytes());
    }
}

/// Build a valid 1- or 2-level Index B-tree (`0x0A` leaves + `0x02` interior separator cells)
/// where interior separator keys are lifted out of leaves so every entry appears exactly once!
fn build_index_btree(pages: &mut Vec<Vec<u8>>, sorted_payloads: &[Vec<u8>]) -> u32 {
    let mut groups = pack_index_leaf_groups(sorted_payloads);
    if groups.len() == 1 {
        let mut leaf = vec![0u8; WRITER_PAGE_SIZE];
        write_index_leaf_page(&mut leaf, &groups[0]);
        pages.push(leaf);
        return pages.len() as u32;
    }

    // In SQLite Index B-trees (B-tree, not B+tree), the separator key lives ONLY in the interior
    // node (not duplicated in the left leaf)! Pop the last payload from each non-final leaf to serve
    // as its interior separator key.
    let mut separators: Vec<(u32, Vec<u8>)> = Vec::new();
    let last_idx = groups.len() - 1;
    let mut right_child_page = 0u32;

    for (gi, grp) in groups.iter_mut().enumerate() {
        if gi < last_idx {
            let sep = grp.pop().unwrap_or_default();
            let mut leaf = vec![0u8; WRITER_PAGE_SIZE];
            write_index_leaf_page(&mut leaf, grp);
            pages.push(leaf);
            let pno = pages.len() as u32;
            separators.push((pno, sep));
        } else {
            let mut leaf = vec![0u8; WRITER_PAGE_SIZE];
            write_index_leaf_page(&mut leaf, grp);
            pages.push(leaf);
            right_child_page = pages.len() as u32;
        }
    }

    let mut interior = vec![0u8; WRITER_PAGE_SIZE];
    write_index_interior_page(&mut interior, &separators, right_child_page);
    pages.push(interior);
    pages.len() as u32
}

/// Build a multi-level Table B-tree inside `pages` (1-indexed page numbers) and return its rootpage.
fn build_table_btree(pages: &mut Vec<Vec<u8>>, sorted_cells: &[(u64, Vec<u8>)]) -> u32 {
    let groups = pack_table_leaf_groups(sorted_cells, 0);
    if groups.len() == 1 {
        let mut leaf = vec![0u8; WRITER_PAGE_SIZE];
        write_leaf_page(&mut leaf, 0, &groups[0]);
        pages.push(leaf);
        return pages.len() as u32;
    }

    // Emit all leaf pages first and record (page_no, max_rowid)
    let mut level: Vec<(u32, u64)> = Vec::with_capacity(groups.len());
    for grp in &groups {
        let mut leaf = vec![0u8; WRITER_PAGE_SIZE];
        write_leaf_page(&mut leaf, 0, grp);
        pages.push(leaf);
        let pno = pages.len() as u32;
        let max_key = grp.last().map(|(k, _)| *k).unwrap_or(0);
        level.push((pno, max_key));
    }

    // Build interior levels until a single root page remains (up to ~300 children per interior page)
    const MAX_INTERIOR_CHILDREN: usize = 250;
    while level.len() > 1 {
        let mut next_level: Vec<(u32, u64)> = Vec::new();
        for chunk in level.chunks(MAX_INTERIOR_CHILDREN) {
            if chunk.len() == 1 {
                next_level.push(chunk[0]);
                continue;
            }
            let right = chunk[chunk.len() - 1];
            let lefts = &chunk[..chunk.len() - 1];
            let mut interior = vec![0u8; WRITER_PAGE_SIZE];
            write_table_interior_page(&mut interior, 0, lefts, right.0);
            pages.push(interior);
            next_level.push((pages.len() as u32, right.1));
        }
        level = next_level;
    }
    level[0].0
}

/// Write a complete, spec-compliant SQLite3 binary database (multi-page Table B-trees +
/// Index B-trees + `sqlite_master` on Page 1) verifiable with standard `sqlite3 PRAGMA integrity_check`.
pub fn write_sqlite3_database(
    tables: &[SqliteTableExport],
    indexes: &[SqliteIndexExport],
    opts: SqliteWriteOptions,
) -> Vec<u8> {
    // Reserve slot 0 for Page 1 (DB header + sqlite_master root)
    let mut pages: Vec<Vec<u8>> = vec![vec![0u8; WRITER_PAGE_SIZE]];
    let mut master_cells: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut master_rowid: u64 = 1;

    for tbl in tables {
        let mut sorted: Vec<(u64, Vec<u8>)> = tbl
            .rows
            .iter()
            .map(|(rid, vals)| (*rid, encode_record(vals)))
            .collect();
        sorted.sort_by_key(|(rid, _)| *rid);
        let rootpage = build_table_btree(&mut pages, &sorted);

        let rec = encode_record(&[
            RawCellValue::Text(String::from("table")),
            RawCellValue::Text(tbl.name.clone()),
            RawCellValue::Text(tbl.name.clone()),
            RawCellValue::Int(rootpage as i64),
            RawCellValue::Text(tbl.create_sql.clone()),
        ]);
        master_cells.push((master_rowid, rec));
        master_rowid += 1;
    }

    // Emit 1- or 2-level Index B-trees (`0x0A` leaves + `0x02` interior separator pages)
    for idx in indexes {
        let payloads: Vec<Vec<u8>> = idx.entries.iter().map(|e| encode_record(e)).collect();
        let rootpage = build_index_btree(&mut pages, &payloads);
        let rec = encode_record(&[
            RawCellValue::Text(String::from("index")),
            RawCellValue::Text(idx.name.clone()),
            RawCellValue::Text(idx.table_name.clone()),
            RawCellValue::Int(rootpage as i64),
            RawCellValue::Text(idx.create_sql.clone()),
        ]);
        master_cells.push((master_rowid, rec));
        master_rowid += 1;
    }

    // Write sqlite_master on Page 1 (leaf if it fits in 3988 B, else interior page at offset 100)
    let master_groups = pack_table_leaf_groups(&master_cells, 100);
    if master_groups.len() == 1 {
        write_leaf_page(&mut pages[0], 100, &master_groups[0]);
    } else {
        let mut children: Vec<(u32, u64)> = Vec::with_capacity(master_groups.len());
        for grp in &master_groups {
            let mut leaf = vec![0u8; WRITER_PAGE_SIZE];
            write_leaf_page(&mut leaf, 0, grp);
            pages.push(leaf);
            let pno = pages.len() as u32;
            let max_key = grp.last().map(|(k, _)| *k).unwrap_or(0);
            children.push((pno, max_key));
        }
        let right = children.pop().unwrap_or((2, 0));
        write_table_interior_page(&mut pages[0], 100, &children, right.0);
    }

    // Write 100-byte SQLite3 file header onto Page 1
    let total_pages = pages.len() as u32;
    let ver = if opts.wal_header { 2u8 } else { 1u8 };
    let hdr = &mut pages[0];
    hdr[0..16].copy_from_slice(SQLITE_MAGIC);
    hdr[16..18].copy_from_slice(&(WRITER_PAGE_SIZE as u16).to_be_bytes());
    hdr[18] = ver;
    hdr[19] = ver;
    hdr[20] = 0;
    hdr[21] = 64;
    hdr[22] = 32;
    hdr[23] = 32;
    hdr[24..28].copy_from_slice(&opts.change_counter.max(1).to_be_bytes());
    hdr[28..32].copy_from_slice(&total_pages.to_be_bytes());
    hdr[40..44].copy_from_slice(&opts.schema_cookie.max(1).to_be_bytes());
    hdr[44..48].copy_from_slice(&4u32.to_be_bytes());
    hdr[56..60].copy_from_slice(&1u32.to_be_bytes()); // UTF-8
    hdr[60..64].copy_from_slice(&opts.user_version.to_be_bytes());
    hdr[92..96].copy_from_slice(&opts.change_counter.max(1).to_be_bytes());
    hdr[96..100].copy_from_slice(&3_047_000u32.to_be_bytes());

    let mut out = Vec::with_capacity(pages.len() * WRITER_PAGE_SIZE);
    for p in pages {
        out.extend_from_slice(&p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ieee754_fixed_point_roundtrip_is_exact() {
        for &v in &[
            0i64,
            1,
            -1,
            10_000,
            -10_000,
            49_000,
            -123_456,
            31_415,
            999_999_999,
            -888_888_888,
        ] {
            let bits = scaled_10000_to_ieee754_be(v);
            assert_eq!(ieee754_be_to_scaled_10000(&bits), Some(v), "failed for {v}");
        }
    }

    #[test]
    fn multipage_sqlite3_writer_roundtrip() {
        let mut rows = Vec::new();
        for i in 1..=220u64 {
            rows.push((
                i,
                vec![
                    RawCellValue::Null,
                    RawCellValue::Text(format!("product_item_number_{i:04}_with_longer_label")),
                    RawCellValue::DecScaled((i as i64) * 12_500 + 500),
                ],
            ));
        }
        let tbl = SqliteTableExport {
            name: String::from("items"),
            create_sql: String::from(
                "CREATE TABLE items (id INTEGER PRIMARY KEY, label TEXT, price REAL)",
            ),
            rows,
        };
        let bytes = write_sqlite3_database(&[tbl], &[], SqliteWriteOptions::default());
        assert!(bytes.len() > WRITER_PAGE_SIZE * 3, "should span multiple pages");

        let info = inspect_sqlite3("multi.db", &bytes).expect("inspect multipage");
        assert_eq!(info.master_entries.len(), 1);
        let read_back = read_table_btree_rows(
            &bytes,
            &info.header,
            info.master_entries[0].rootpage,
            500,
        );
        assert_eq!(read_back.len(), 220);
        assert_eq!(read_back[0].rowid, 1);
        assert_eq!(read_back[219].rowid, 220);
        assert_eq!(read_back[0].values[2], RawCellValue::DecScaled(13_000));
    }
}
