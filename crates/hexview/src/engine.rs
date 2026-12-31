//! Core HexView state machine, live data inspector, pattern search engine, edit history,
//! deterministic pixel layout & hit-testing, and state persistence (`no_std + alloc`).

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;

use crate::formats::{analyze_buffer, crc32_ieee, FormatAnalysis, PresetKind, StructRegion};
use crate::ieee754::{format_f32_bits, format_f64_bits};

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 836;
pub const WIN_H: u32 = 568;

pub const COLS: usize = 16;
pub const VISIBLE_ROWS: usize = 21;
pub const ROW_H: i32 = 20;
pub const STRUCT_VISIBLE_ROWS: usize = 11;
pub const BOOKMARK_VISIBLE_ROWS: usize = 6;
pub const FILE_VISIBLE_ROWS: usize = 15;
pub const MAX_FILE_BYTES: usize = 256 * 1024;
pub const MAX_UNDO: usize = 256;

pub const APPDATA_PARENT: &str = "/home/.appdata";
pub const APPDATA_DIR: &str = "/home/.appdata/hexview";
pub const SAMPLES_DIR: &str = "/home/.appdata/hexview/samples";
pub const STATE_PATH: &str = "/home/.appdata/hexview/state.txt";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endian {
    Little,
    Big,
}

impl Endian {
    pub fn toggle(self) -> Self {
        match self {
            Self::Little => Self::Big,
            Self::Big => Self::Little,
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Little => "LE",
            Self::Big => "BE",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Little => "Little Endian",
            Self::Big => "Big Endian",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditPane {
    Hex,
    Ascii,
}

impl EditPane {
    pub fn toggle(self) -> Self {
        match self {
            Self::Hex => Self::Ascii,
            Self::Ascii => Self::Hex,
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Ascii => "ASC",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMode {
    Hex,
    Text,
    Goto,
}

impl SearchMode {
    pub fn next(self) -> Self {
        match self {
            Self::Hex => Self::Text,
            Self::Text => Self::Goto,
            Self::Goto => Self::Hex,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Text => "TXT",
            Self::Goto => "GOTO",
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            Self::Hex => "Hex e.g. 7F 45 ?? 46",
            Self::Text => "ASCII/UTF-8 text...",
            Self::Goto => "Offset e.g. 0xC0",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarTab {
    Inspect,
    Struct,
    Files,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    Info,
    Ok,
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub offset: usize,
    pub len: usize,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    pub start: usize,
    pub len: usize,
}

#[derive(Clone, Debug)]
pub enum EditOp {
    Patch {
        offset: usize,
        before: Vec<u8>,
        after: Vec<u8>,
    },
    Append {
        prev_len: usize,
        added: Vec<u8>,
    },
}

#[derive(Clone, Debug)]
pub struct DataInspection {
    pub offset: usize,
    pub byte: Option<u8>,
    pub u8_i8: String,
    pub u16_str: String,
    pub i16_str: String,
    pub u32_str: String,
    pub i32_str: String,
    pub u64_str: String,
    pub i64_str: String,
    pub f32_str: String,
    pub f64_str: String,
    pub utf8_str: String,
    pub utf8_len: usize,
    pub scope_label: String,
    pub crc32: u32,
    pub sum8: u8,
    pub xor8: u8,
    pub ascii_pct: u8,
    pub null_pct: u8,
}

impl DataInspection {
    pub fn row_entry(&self, idx: usize) -> (&'static str, &str, usize) {
        match idx {
            0 => ("u8 / i8", &self.u8_i8, 1),
            1 => ("u16", &self.u16_str, 2),
            2 => ("i16", &self.i16_str, 2),
            3 => ("u32", &self.u32_str, 4),
            4 => ("i32", &self.i32_str, 4),
            5 => ("u64", &self.u64_str, 8),
            6 => ("i64", &self.i64_str, 8),
            7 => ("f32", &self.f32_str, 4),
            8 => ("f64", &self.f64_str, 8),
            _ => ("UTF-8", &self.utf8_str, self.utf8_len.max(1)),
        }
    }
}

/// Decodes a single UTF-8 scalar value starting at `slice[0]` and returns `(display, byte_len)`.
pub fn decode_utf8_preview(slice: &[u8]) -> (String, usize) {
    if slice.is_empty() {
        return (String::from("--"), 0);
    }
    let max_len = slice.len().min(4);
    for len in 1..=max_len {
        if let Ok(s) = core::str::from_utf8(&slice[..len]) {
            if let Some(ch) = s.chars().next() {
                let code = ch as u32;
                let repr = if ch == '\n' {
                    String::from("'\\n' (U+000A)")
                } else if ch == '\r' {
                    String::from("'\\r' (U+000D)")
                } else if ch == '\t' {
                    String::from("'\\t' (U+0009)")
                } else if ch == '\0' {
                    String::from("'\\0' (U+0000)")
                } else if code < 0x20 || code == 0x7F {
                    format!("CTRL (U+{code:04X})")
                } else {
                    format!("'{ch}' (U+{code:04X})")
                };
                return (repr, len);
            }
        }
    }
    (format!("Invalid (0x{:02X})", slice[0]), 1)
}

/// Parses a hex pattern like `"7f 45 ?? 46"` or `"0x7F45"` into `Vec<Option<u8>>` (`None` = wildcard).
pub fn parse_hex_pattern(input: &str) -> Result<Vec<Option<u8>>, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    // Support both space-separated tokens ("7f 45 ?? 46") and contiguous hex ("7f454c46").
    let has_sep = trimmed.contains(' ') || trimmed.contains(',') || trimmed.contains(':');
    if has_sep {
        for raw in trimmed.split(|c: char| c.is_ascii_whitespace() || c == ',' || c == ':') {
            if raw.is_empty() {
                continue;
            }
            let tok = raw
                .strip_prefix("0x")
                .or_else(|| raw.strip_prefix("0X"))
                .unwrap_or(raw);
            if tok == "?" || tok == "??" {
                out.push(None);
                continue;
            }
            if tok.len() == 1 || tok.len() == 2 {
                let v = u8::from_str_radix(tok, 16)
                    .map_err(|_| format!("Invalid hex byte '{raw}'"))?;
                out.push(Some(v));
            } else if tok.len() % 2 == 0 {
                parse_contiguous_hex(tok, &mut out)?;
            } else {
                return Err(format!("Odd hex token '{raw}'"));
            }
        }
    } else {
        let tok = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"))
            .unwrap_or(trimmed);
        if tok == "?" || tok == "??" {
            out.push(None);
        } else if tok.len() == 1 {
            let v = u8::from_str_radix(tok, 16)
                .map_err(|_| format!("Invalid hex nibble '{tok}'"))?;
            out.push(Some(v));
        } else {
            parse_contiguous_hex(tok, &mut out)?;
        }
    }
    Ok(out)
}

fn parse_contiguous_hex(tok: &str, out: &mut Vec<Option<u8>>) -> Result<(), String> {
    let bytes = tok.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 >= bytes.len() {
            // Allow trailing single hex digit during live typing by matching high nibble or exact nibble.
            let s = core::str::from_utf8(&bytes[i..i + 1]).unwrap_or("");
            let v = u8::from_str_radix(s, 16)
                .map_err(|_| format!("Invalid hex char '{s}'"))?;
            out.push(Some(v));
            break;
        }
        let pair = core::str::from_utf8(&bytes[i..i + 2]).unwrap_or("");
        if pair == "??" {
            out.push(None);
        } else {
            let v = u8::from_str_radix(pair, 16)
                .map_err(|_| format!("Invalid hex pair '{pair}'"))?;
            out.push(Some(v));
        }
        i += 2;
    }
    Ok(())
}

/// Finds all occurrences of a wildcard-capable byte pattern (capped at 512 matches).
pub fn search_hex_pattern(haystack: &[u8], pat: &[Option<u8>]) -> Vec<SearchMatch> {
    let mut matches = Vec::new();
    if pat.is_empty() || pat.len() > haystack.len() {
        return matches;
    }
    let last = haystack.len() - pat.len();
    for start in 0..=last {
        let mut ok = true;
        for (j, want) in pat.iter().enumerate() {
            if let Some(b) = want {
                if haystack[start + j] != *b {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            matches.push(SearchMatch {
                start,
                len: pat.len(),
            });
            if matches.len() >= 512 {
                break;
            }
        }
    }
    matches
}

/// Case-insensitive ASCII/UTF-8 text search (capped at 512 matches).
pub fn search_text_pattern(haystack: &[u8], query: &str) -> Vec<SearchMatch> {
    let needle = query.as_bytes();
    let mut matches = Vec::new();
    if needle.is_empty() || needle.len() > haystack.len() {
        return matches;
    }
    let last = haystack.len() - needle.len();
    for start in 0..=last {
        let mut ok = true;
        for j in 0..needle.len() {
            if haystack[start + j].to_ascii_lowercase() != needle[j].to_ascii_lowercase() {
                ok = false;
                break;
            }
        }
        if ok {
            matches.push(SearchMatch {
                start,
                len: needle.len(),
            });
            if matches.len() >= 512 {
                break;
            }
        }
    }
    matches
}

/// Parses an offset string: supports `0x100`, `100h`, hex if contains `a-f`, or decimal.
pub fn parse_offset(input: &str) -> Result<usize, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err(String::from("Enter offset (e.g. 0xC0 or 192)"));
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return usize::from_str_radix(hex, 16).map_err(|_| format!("Invalid hex offset '{s}'"));
    }
    if let Some(hex) = s.strip_suffix('h').or_else(|| s.strip_suffix('H')) {
        return usize::from_str_radix(hex, 16).map_err(|_| format!("Invalid hex offset '{s}'"));
    }
    if s.bytes().any(|b| matches!(b, b'a'..=b'f' | b'A'..=b'F')) {
        return usize::from_str_radix(s, 16).map_err(|_| format!("Invalid hex offset '{s}'"));
    }
    s.parse::<usize>()
        .map_err(|_| format!("Invalid offset '{s}'"))
}

pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        let whole = bytes / 1024;
        let tenth = ((bytes % 1024) * 10) / 1024;
        format!("{whole}.{tenth} KiB")
    } else {
        let whole = bytes / (1024 * 1024);
        let tenth = ((bytes % (1024 * 1024)) * 10) / (1024 * 1024);
        format!("{whole}.{tenth} MiB")
    }
}

pub fn sanitize_home_dir(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return String::from("/home");
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            parts.pop();
        } else {
            parts.push(seg);
        }
    }
    if parts.is_empty() || parts[0] != "home" {
        return String::from("/home");
    }
    let mut out = String::new();
    for p in parts {
        out.push('/');
        out.push_str(p);
    }
    out
}

pub fn parent_home_dir(dir: &str) -> String {
    let clean = sanitize_home_dir(dir);
    if clean == "/home" {
        return clean;
    }
    match clean.rfind('/') {
        Some(0) | None => String::from("/home"),
        Some(idx) => sanitize_home_dir(&clean[..idx]),
    }
}

pub fn join_path(dir: &str, name: &str) -> String {
    let base = dir.trim_end_matches('/');
    if base.is_empty() {
        format!("/{name}")
    } else {
        format!("{base}/{name}")
    }
}

/// UTF-8 char-boundary-safe prefix truncation (at most `max_chars` Unicode scalar values).
pub fn truncate_prefix_chars(s: &str, max_chars: usize) -> &str {
    if max_chars == 0 {
        return "";
    }
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

/// UTF-8 char-boundary-safe suffix truncation (keeps the last `max_chars` Unicode scalar values).
pub fn truncate_suffix_chars(s: &str, max_chars: usize) -> &str {
    if max_chars == 0 {
        return "";
    }
    let count = s.chars().count();
    if count <= max_chars {
        return s;
    }
    let skip = count - max_chars;
    match s.char_indices().nth(skip) {
        Some((idx, _)) => &s[idx..],
        None => s,
    }
}

/// Complete HexView application state (pure logic, fully testable on host).
pub struct HexViewState {
    pub data: Vec<u8>,
    pub saved_snapshot: Vec<u8>,
    pub file_name: String,
    pub disk_path: Option<String>,
    pub active_preset: Option<PresetKind>,
    pub cursor: usize,
    pub sel_anchor: Option<usize>,
    pub low_nibble: bool,
    pub edit_pane: EditPane,
    pub endian: Endian,
    pub scroll_row: usize,
    pub sidebar_tab: SidebarTab,
    pub struct_scroll: usize,
    pub file_scroll: usize,
    pub browse_dir: String,
    pub file_entries: Vec<FileEntry>,
    pub search_mode: SearchMode,
    pub search_query: String,
    pub search_focused: bool,
    pub search_matches: Vec<SearchMatch>,
    pub active_match: Option<usize>,
    pub bookmarks: Vec<Bookmark>,
    pub selected_bookmark: Option<usize>,
    pub undo_stack: Vec<EditOp>,
    pub redo_stack: Vec<EditOp>,
    pub analysis: FormatAnalysis,
    pub status_msg: String,
    pub status_tone: StatusTone,
    pub dirty_state_persist: bool,
    pub sem_log: SemanticLogger,
    pub log_ts_ms: u64,
}

impl HexViewState {
    #[cfg_attr(target_os = "none", allow(dead_code))]
    pub fn new_default() -> Self {
        Self::new_default_at(0)
    }

    pub fn new_default_at(ts_ms: u64) -> Self {
        let preset = PresetKind::Elf64;
        let bytes = preset.bytes();
        let analysis = analyze_buffer(&bytes);
        let default_bookmarks = vec![
            Bookmark {
                offset: 0x00,
                len: 16,
                label: String::from("ELF64 Ident"),
            },
            Bookmark {
                offset: 0xC0,
                len: 40,
                label: String::from(".text Entry"),
            },
            Bookmark {
                offset: 0x100,
                len: 26,
                label: String::from(".rodata Banner"),
            },
        ];
        let mut sem_log = SemanticLogger::new("hexview");
        sem_log.record(
            ts_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "hexview",
            &format!("preset=elf64 len={}B", bytes.len()),
        );
        Self {
            saved_snapshot: bytes.clone(),
            data: bytes,
            file_name: String::from(preset.filename()),
            disk_path: None,
            active_preset: Some(preset),
            cursor: 0,
            sel_anchor: None,
            low_nibble: false,
            edit_pane: EditPane::Hex,
            endian: Endian::Little,
            scroll_row: 0,
            sidebar_tab: SidebarTab::Inspect,
            struct_scroll: 0,
            file_scroll: 0,
            browse_dir: String::from(SAMPLES_DIR),
            file_entries: Vec::new(),
            search_mode: SearchMode::Hex,
            search_query: String::new(),
            search_focused: false,
            search_matches: Vec::new(),
            active_match: None,
            bookmarks: default_bookmarks,
            selected_bookmark: Some(0),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            analysis,
            status_msg: String::from("Loaded ELF64 sample (384 B) — type hex/ASCII to edit, Ctrl+F search, Tab pane"),
            status_tone: StatusTone::Ok,
            dirty_state_persist: false,
            sem_log,
            log_ts_ms: ts_ms,
        }
    }

    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.log_ts_ms = ts_ms;
    }

    pub fn load_preset(&mut self, preset: PresetKind, disk_path: Option<String>) {
        let bytes = preset.bytes();
        self.load_buffer(
            String::from(preset.filename()),
            disk_path,
            Some(preset),
            bytes,
        );
        self.set_status(
            StatusTone::Ok,
            format!(
                "Loaded {} ({}, {})",
                self.file_name,
                format_size(self.data.len() as u64),
                self.analysis.badge
            ),
        );
    }

    pub fn load_buffer(
        &mut self,
        file_name: String,
        disk_path: Option<String>,
        preset: Option<PresetKind>,
        bytes: Vec<u8>,
    ) {
        self.saved_snapshot = bytes.clone();
        self.data = bytes;
        self.file_name = file_name;
        self.disk_path = disk_path;
        self.active_preset = preset;
        self.cursor = 0;
        self.sel_anchor = None;
        self.low_nibble = false;
        self.scroll_row = 0;
        self.struct_scroll = 0;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.search_matches.clear();
        self.active_match = None;
        self.reanalyze();
        if !self.search_query.is_empty() && self.search_mode != SearchMode::Goto {
            self.run_search(false);
        }
    }

    pub fn new_empty_buffer(&mut self, len: usize) {
        let bytes = vec![0u8; len.clamp(16, MAX_FILE_BYTES)];
        self.load_buffer(
            String::from("untitled.bin"),
            Some(format!("{APPDATA_DIR}/untitled.bin")),
            None,
            bytes,
        );
        self.set_status(
            StatusTone::Info,
            format!("Created new {} zeroed buffer", format_size(self.data.len() as u64)),
        );
    }

    pub fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_msg = msg.into();
    }

    pub fn is_dirty(&self) -> bool {
        self.data != self.saved_snapshot
    }

    pub fn is_byte_modified(&self, offset: usize) -> bool {
        match (self.data.get(offset), self.saved_snapshot.get(offset)) {
            (Some(a), Some(b)) => a != b,
            (Some(_), None) => true,
            _ => false,
        }
    }

    pub fn mark_saved(&mut self, path: Option<String>) {
        self.saved_snapshot = self.data.clone();
        if let Some(p) = path {
            if let Some(name) = p.rsplit('/').next() {
                if !name.is_empty() {
                    self.file_name = String::from(name);
                }
            }
            self.disk_path = Some(p);
        }
    }

    pub fn total_rows(&self) -> usize {
        if self.data.is_empty() {
            1
        } else {
            self.data.len().div_ceil(COLS)
        }
    }

    pub fn max_scroll_row(&self) -> usize {
        self.total_rows().saturating_sub(VISIBLE_ROWS)
    }

    pub fn clamp_scroll(&mut self) {
        self.scroll_row = self.scroll_row.min(self.max_scroll_row());
    }

    pub fn ensure_cursor_visible(&mut self) {
        let row = self.cursor / COLS;
        if row < self.scroll_row {
            self.scroll_row = row;
        } else if row >= self.scroll_row + VISIBLE_ROWS {
            self.scroll_row = row + 1 - VISIBLE_ROWS;
        }
        self.clamp_scroll();
    }

    pub fn selection_range(&self) -> (usize, usize) {
        if self.data.is_empty() {
            return (0, 0);
        }
        let cur = self.cursor.min(self.data.len() - 1);
        match self.sel_anchor {
            Some(a) => {
                let a = a.min(self.data.len() - 1);
                (cur.min(a), cur.max(a))
            }
            None => (cur, cur),
        }
    }

    /// Returns up to 2 high-value structure regions for Inspector quick-jump buttons.
    pub fn quick_jump_region(&self, slot: usize) -> Option<&StructRegion> {
        use crate::formats::RegionTone;
        let preferred: Vec<&StructRegion> = self
            .analysis
            .regions
            .iter()
            .filter(|r| {
                matches!(
                    r.tone,
                    RegionTone::Address | RegionTone::Code | RegionTone::StringLit
                )
            })
            .collect();
        if let Some(r) = preferred.get(slot) {
            return Some(*r);
        }
        self.analysis
            .regions
            .get(slot + 1)
            .or_else(|| self.analysis.regions.get(slot))
    }

    pub fn set_cursor(&mut self, pos: usize, extend_sel: bool) {
        if self.data.is_empty() {
            self.cursor = 0;
            self.sel_anchor = None;
            return;
        }
        let next = pos.min(self.data.len() - 1);
        if extend_sel {
            if self.sel_anchor.is_none() {
                self.sel_anchor = Some(self.cursor);
            }
        } else {
            self.sel_anchor = None;
        }
        self.cursor = next;
        self.low_nibble = false;
        self.ensure_cursor_visible();
    }

    pub fn select_span(&mut self, offset: usize, len: usize) {
        if self.data.is_empty() {
            return;
        }
        let start = offset.min(self.data.len() - 1);
        let end = if len <= 1 {
            start
        } else {
            start.saturating_add(len - 1).min(self.data.len() - 1)
        };
        self.cursor = start;
        self.sel_anchor = if end > start { Some(end) } else { None };
        self.low_nibble = false;
        self.ensure_cursor_visible();
    }

    pub fn select_all(&mut self) -> bool {
        if self.data.is_empty() {
            self.set_status(StatusTone::Info, "Buffer is empty.");
            return false;
        }
        let len = self.data.len();
        self.cursor = 0;
        self.sel_anchor = if len > 1 { Some(len - 1) } else { None };
        self.low_nibble = false;
        self.set_status(
            StatusTone::Info,
            format!("Selected all {} bytes (0x0..0x{:X})", len, len - 1),
        );
        true
    }

    /// Patches `bytes` starting at `self.cursor` (clamped to buffer end) as a single undoable edit.
    pub fn patch_bytes_at_cursor(&mut self, bytes: &[u8]) -> bool {
        if self.data.is_empty() || bytes.is_empty() || self.cursor >= self.data.len() {
            return false;
        }
        let off = self.cursor;
        let avail = self.data.len() - off;
        let len = bytes.len().min(avail);
        let before = self.data[off..off + len].to_vec();
        let after = bytes[..len].to_vec();
        if before != after {
            self.data[off..off + len].copy_from_slice(&after);
            self.push_edit(EditOp::Patch {
                offset: off,
                before,
                after,
            });
        }
        self.select_span(off, len);
        self.set_status(
            StatusTone::Ok,
            format!("Patched {len} byte(s) at 0x{off:04X}"),
        );
        true
    }

    pub fn move_cursor_delta(&mut self, delta: isize, extend_sel: bool) {
        if self.data.is_empty() {
            return;
        }
        let cur = self.cursor as isize;
        let max = (self.data.len() - 1) as isize;
        let next = (cur + delta).clamp(0, max) as usize;
        self.set_cursor(next, extend_sel);
    }

    pub fn scroll_by(&mut self, delta_rows: isize) {
        let next = (self.scroll_row as isize + delta_rows).clamp(0, self.max_scroll_row() as isize);
        self.scroll_row = next as usize;
    }

    pub fn reanalyze(&mut self) {
        self.analysis = analyze_buffer(&self.data);
        let max_s = self.analysis.regions.len().saturating_sub(STRUCT_VISIBLE_ROWS);
        self.struct_scroll = self.struct_scroll.min(max_s);
    }

    fn push_edit(&mut self, op: EditOp) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(op);
        self.redo_stack.clear();
        self.reanalyze();
        if !self.search_query.is_empty() && self.search_mode != SearchMode::Goto {
            self.run_search(false);
        }
    }

    /// Writes a single hex nibble (`0..=15`) at the current cursor byte, advancing on low nibble.
    pub fn input_hex_nibble(&mut self, nibble: u8) -> bool {
        if self.data.is_empty() || self.cursor >= self.data.len() {
            return false;
        }
        let off = self.cursor;
        let old = self.data[off];
        let new_val = if !self.low_nibble {
            ((nibble & 0x0F) << 4) | (old & 0x0F)
        } else {
            (old & 0xF0) | (nibble & 0x0F)
        };
        if new_val != old {
            self.data[off] = new_val;
            self.push_edit(EditOp::Patch {
                offset: off,
                before: vec![old],
                after: vec![new_val],
            });
        }
        if !self.low_nibble {
            self.low_nibble = true;
        } else {
            self.low_nibble = false;
            if self.cursor + 1 < self.data.len() {
                self.cursor += 1;
                self.sel_anchor = None;
                self.ensure_cursor_visible();
            }
        }
        self.set_status(
            StatusTone::Info,
            format!("Edited byte 0x{off:04X}: 0x{old:02X} -> 0x{new_val:02X}"),
        );
        true
    }

    /// Overwrites the current byte with a printable ASCII byte and advances cursor.
    pub fn input_ascii_byte(&mut self, byte: u8) -> bool {
        if self.data.is_empty() || self.cursor >= self.data.len() {
            return false;
        }
        let off = self.cursor;
        let old = self.data[off];
        if byte != old {
            self.data[off] = byte;
            self.push_edit(EditOp::Patch {
                offset: off,
                before: vec![old],
                after: vec![byte],
            });
        }
        if self.cursor + 1 < self.data.len() {
            self.cursor += 1;
        }
        self.sel_anchor = None;
        self.low_nibble = false;
        self.ensure_cursor_visible();
        self.set_status(
            StatusTone::Info,
            format!("ASCII write 0x{off:04X}: '{}' (0x{byte:02X})", byte as char),
        );
        true
    }

    /// Toggles bit `bit` (`0..=7`, where `7` is MSB) of the byte at `cursor`.
    pub fn toggle_bit(&mut self, bit: u8) -> bool {
        if bit > 7 || self.data.is_empty() || self.cursor >= self.data.len() {
            return false;
        }
        let off = self.cursor;
        let old = self.data[off];
        let new_val = old ^ (1u8 << bit);
        self.data[off] = new_val;
        self.push_edit(EditOp::Patch {
            offset: off,
            before: vec![old],
            after: vec![new_val],
        });
        self.set_status(
            StatusTone::Info,
            format!("Flipped bit b{bit} @ 0x{off:04X}: 0x{old:02X} -> 0x{new_val:02X}"),
        );
        true
    }

    /// Zero-fills the current selection (or current byte).
    pub fn zero_selection(&mut self) -> bool {
        if self.data.is_empty() {
            self.set_status(StatusTone::Info, "Buffer is empty.");
            return false;
        }
        let (s, e) = self.selection_range();
        let len = e - s + 1;
        let before = self.data[s..=e].to_vec();
        if before.iter().all(|&b| b == 0) {
            self.set_status(
                StatusTone::Info,
                format!("Selection at 0x{s:04X} ({len} B) is already zero."),
            );
            return false;
        }
        let after = vec![0u8; len];
        self.data[s..=e].fill(0);
        self.push_edit(EditOp::Patch {
            offset: s,
            before,
            after,
        });
        self.set_status(StatusTone::Info, format!("Zeroed {len} byte(s) at 0x{s:04X}"));
        true
    }

    /// Appends 16 zero bytes to the end of the buffer (up to `MAX_FILE_BYTES`).
    pub fn append_row(&mut self) -> bool {
        if self.data.len() + COLS > MAX_FILE_BYTES {
            self.set_status(StatusTone::Warn, "Buffer reached 256 KiB safety limit.");
            return false;
        }
        let prev_len = self.data.len();
        let added = vec![0u8; COLS];
        self.data.extend_from_slice(&added);
        self.push_edit(EditOp::Append { prev_len, added });
        self.set_cursor(prev_len, false);
        self.set_status(
            StatusTone::Ok,
            format!("Appended 16 bytes (total {})", format_size(self.data.len() as u64)),
        );
        true
    }

    pub fn undo(&mut self) -> bool {
        let Some(op) = self.undo_stack.pop() else {
            self.set_status(StatusTone::Info, "Nothing to undo.");
            return false;
        };
        match &op {
            EditOp::Patch { offset, before, .. } => {
                if *offset + before.len() <= self.data.len() {
                    self.data[*offset..*offset + before.len()].copy_from_slice(before);
                    self.set_cursor(*offset, false);
                }
            }
            EditOp::Append { prev_len, .. } => {
                self.data.truncate(*prev_len);
                if self.cursor >= self.data.len() && !self.data.is_empty() {
                    self.cursor = self.data.len() - 1;
                }
                self.clamp_scroll();
            }
        }
        self.redo_stack.push(op);
        self.reanalyze();
        self.set_status(
            StatusTone::Info,
            format!("Undo applied ({} remaining)", self.undo_stack.len()),
        );
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(op) = self.redo_stack.pop() else {
            self.set_status(StatusTone::Info, "Nothing to redo.");
            return false;
        };
        match &op {
            EditOp::Patch { offset, after, .. } => {
                if *offset + after.len() <= self.data.len() {
                    self.data[*offset..*offset + after.len()].copy_from_slice(after);
                    self.set_cursor(*offset, false);
                }
            }
            EditOp::Append { added, .. } => {
                let off = self.data.len();
                self.data.extend_from_slice(added);
                self.set_cursor(off, false);
            }
        }
        self.undo_stack.push(op);
        self.reanalyze();
        self.set_status(
            StatusTone::Info,
            format!("Redo applied ({} in redo stack)", self.redo_stack.len()),
        );
        true
    }

    /// Runs Search or Goto using `self.search_query` and `self.search_mode`.
    pub fn run_search(&mut self, jump_to_first: bool) {
        let q = self.search_query.clone();
        if q.trim().is_empty() {
            self.search_matches.clear();
            self.active_match = None;
            return;
        }
        match self.search_mode {
            SearchMode::Hex => match parse_hex_pattern(&q) {
                Ok(pat) => {
                    self.search_matches = search_hex_pattern(&self.data, &pat);
                    if self.search_matches.is_empty() {
                        self.active_match = None;
                        self.set_status(StatusTone::Warn, format!("No hex match for '{q}'"));
                    } else if jump_to_first {
                        self.jump_to_match(0);
                    } else {
                        self.active_match = Some(0);
                    }
                }
                Err(e) => {
                    self.search_matches.clear();
                    self.active_match = None;
                    self.set_status(StatusTone::Error, e);
                }
            },
            SearchMode::Text => {
                self.search_matches = search_text_pattern(&self.data, &q);
                if self.search_matches.is_empty() {
                    self.active_match = None;
                    self.set_status(StatusTone::Warn, format!("No text match for '{q}'"));
                } else if jump_to_first {
                    self.jump_to_match(0);
                } else {
                    self.active_match = Some(0);
                }
            }
            SearchMode::Goto => {
                self.search_matches.clear();
                self.active_match = None;
                if jump_to_first {
                    match parse_offset(&q) {
                        Ok(off) => {
                            if self.data.is_empty() {
                                return;
                            }
                            let clamped = off.min(self.data.len() - 1);
                            self.set_cursor(clamped, false);
                            self.set_status(
                                StatusTone::Ok,
                                format!("Jumped to offset 0x{clamped:08X} ({clamped})"),
                            );
                        }
                        Err(e) => self.set_status(StatusTone::Error, e),
                    }
                }
            }
        }
    }

    pub fn jump_to_match(&mut self, idx: usize) {
        if self.search_matches.is_empty() {
            return;
        }
        let i = idx % self.search_matches.len();
        let m = self.search_matches[i].clone();
        self.active_match = Some(i);
        self.select_span(m.start, m.len);
        self.set_status(
            StatusTone::Ok,
            format!(
                "Match {}/{} @ 0x{:08X} ({} B)",
                i + 1,
                self.search_matches.len(),
                m.start,
                m.len
            ),
        );
    }

    pub fn next_match(&mut self) {
        if self.search_mode == SearchMode::Goto {
            self.run_search(true);
            return;
        }
        if self.search_matches.is_empty() {
            self.run_search(true);
            return;
        }
        let next = self.active_match.map(|i| i + 1).unwrap_or(0);
        self.jump_to_match(next);
    }

    pub fn toggle_bookmark_at_cursor(&mut self) {
        let (s, e) = self.selection_range();
        if let Some(pos) = self.bookmarks.iter().position(|b| b.offset == s) {
            self.bookmarks.remove(pos);
            self.selected_bookmark = if self.bookmarks.is_empty() {
                None
            } else {
                Some(pos.min(self.bookmarks.len() - 1))
            };
            self.dirty_state_persist = true;
            self.set_status(StatusTone::Info, format!("Removed bookmark @ 0x{s:04X}"));
            return;
        }
        let len = (e - s + 1).max(1);
        let label = self
            .region_at(s)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| format!("Mark 0x{s:04X}"));
        if self.bookmarks.len() >= 16 {
            self.bookmarks.remove(0);
        }
        self.bookmarks.push(Bookmark {
            offset: s,
            len,
            label: label.clone(),
        });
        self.selected_bookmark = Some(self.bookmarks.len() - 1);
        self.dirty_state_persist = true;
        self.set_status(
            StatusTone::Ok,
            format!("Bookmarked '{label}' @ 0x{s:04X} ({len} B)"),
        );
    }

    pub fn add_bookmark_labeled(&mut self, custom_label: Option<&str>) {
        if self.data.is_empty() {
            return;
        }
        let (s, e) = self.selection_range();
        let len = (e - s + 1).max(1);
        let label = match custom_label.map(str::trim).filter(|t| !t.is_empty()) {
            Some(l) => String::from(l),
            None => self
                .region_at(s)
                .map(|r| r.name.clone())
                .unwrap_or_else(|| format!("Mark 0x{s:04X}")),
        };
        if let Some(pos) = self.bookmarks.iter().position(|b| b.offset == s) {
            self.bookmarks[pos].len = len;
            self.bookmarks[pos].label = label.clone();
            self.selected_bookmark = Some(pos);
        } else {
            if self.bookmarks.len() >= 16 {
                self.bookmarks.remove(0);
            }
            self.bookmarks.push(Bookmark {
                offset: s,
                len,
                label: label.clone(),
            });
            self.selected_bookmark = Some(self.bookmarks.len() - 1);
        }
        self.dirty_state_persist = true;
        self.set_status(
            StatusTone::Ok,
            format!("Bookmarked '{label}' @ 0x{s:04X} ({len} B)"),
        );
    }

    pub fn delete_selected_bookmark(&mut self) {
        let Some(idx) = self.selected_bookmark else {
            return;
        };
        if idx < self.bookmarks.len() {
            let removed = self.bookmarks.remove(idx);
            self.selected_bookmark = if self.bookmarks.is_empty() {
                None
            } else {
                Some(idx.min(self.bookmarks.len() - 1))
            };
            self.dirty_state_persist = true;
            self.set_status(
                StatusTone::Info,
                format!("Deleted bookmark '{}'", removed.label),
            );
        }
    }

    pub fn region_at(&self, offset: usize) -> Option<&StructRegion> {
        // Prefer the most specific (shortest) region containing `offset`.
        self.analysis
            .regions
            .iter()
            .filter(|r| offset >= r.offset && offset < r.offset.saturating_add(r.len))
            .min_by_key(|r| r.len)
    }

    pub fn is_offset_in_match(&self, offset: usize) -> Option<bool> {
        for (i, m) in self.search_matches.iter().enumerate() {
            if offset >= m.start && offset < m.start + m.len {
                return Some(self.active_match == Some(i));
            }
        }
        None
    }

    pub fn selected_hex_string(&self) -> String {
        if self.data.is_empty() {
            return String::new();
        }
        let (s, e) = self.selection_range();
        let mut out = String::new();
        for (idx, &b) in self.data[s..=e].iter().take(256).enumerate() {
            if idx > 0 {
                out.push(' ');
            }
            out.push_str(&format!("{b:02X}"));
        }
        out
    }

    /// Computes live Data Inspector values at the current cursor in active endianness.
    pub fn inspect_cursor(&self) -> DataInspection {
        let off = self.cursor.min(self.data.len());
        let tail = self.data.get(off..).unwrap_or(&[]);
        let avail = tail.len();
        let le = self.endian == Endian::Little;

        let byte = tail.first().copied();
        let u8_i8 = match byte {
            Some(b) => format!("{b} / {} (0x{b:02X})", b as i8),
            None => String::from("--"),
        };

        let (u16_str, i16_str) = if avail >= 2 {
            let arr = [tail[0], tail[1]];
            let u = if le {
                u16::from_le_bytes(arr)
            } else {
                u16::from_be_bytes(arr)
            };
            (format!("{u} (0x{u:04X})"), format!("{}", u as i16))
        } else {
            (String::from("--"), String::from("--"))
        };

        let (u32_str, i32_str, f32_str) = if avail >= 4 {
            let arr = [tail[0], tail[1], tail[2], tail[3]];
            let u = if le {
                u32::from_le_bytes(arr)
            } else {
                u32::from_be_bytes(arr)
            };
            (
                format!("{u}"),
                format!("{}", u as i32),
                format_f32_bits(u),
            )
        } else {
            (String::from("--"), String::from("--"), String::from("--"))
        };

        let (u64_str, i64_str, f64_str) = if avail >= 8 {
            let arr = [
                tail[0], tail[1], tail[2], tail[3], tail[4], tail[5], tail[6], tail[7],
            ];
            let u = if le {
                u64::from_le_bytes(arr)
            } else {
                u64::from_be_bytes(arr)
            };
            (
                format!("0x{u:016X}"),
                format!("{}", u as i64),
                format_f64_bits(u),
            )
        } else {
            (String::from("--"), String::from("--"), String::from("--"))
        };

        let (utf8_str, utf8_len) = decode_utf8_preview(tail);

        // Selection or whole-file checksum & byte stats.
        let (s, e) = self.selection_range();
        let (slice, scope_label) = if !self.data.is_empty() && e > s {
            let len = e - s + 1;
            (&self.data[s..=e], format!("Sel {len} B (0x{s:X}..0x{e:X})"))
        } else {
            (self.data.as_slice(), format!("File {} B", self.data.len()))
        };

        let crc32 = crc32_ieee(slice);
        let mut sum8 = 0u8;
        let mut xor8 = 0u8;
        let mut ascii_cnt = 0usize;
        let mut null_cnt = 0usize;
        for &b in slice {
            sum8 = sum8.wrapping_add(b);
            xor8 ^= b;
            if (0x20..=0x7E).contains(&b) {
                ascii_cnt += 1;
            }
            if b == 0 {
                null_cnt += 1;
            }
        }
        let denom = slice.len().max(1);
        let ascii_pct = ((ascii_cnt * 100) / denom) as u8;
        let null_pct = ((null_cnt * 100) / denom) as u8;

        DataInspection {
            offset: off,
            byte,
            u8_i8,
            u16_str,
            i16_str,
            u32_str,
            i32_str,
            u64_str,
            i64_str,
            f32_str,
            f64_str,
            utf8_str,
            utf8_len,
            scope_label,
            crc32,
            sum8,
            xor8,
            ascii_pct,
            null_pct,
        }
    }

    pub fn serialize_state(&self) -> String {
        let mut out = String::new();
        out.push_str("v1\n");
        out.push_str(&format!("endian={}\n", self.endian.short()));
        out.push_str(&format!("dir={}\n", self.browse_dir));
        let preset_tag = match self.active_preset {
            Some(PresetKind::Elf64) => "elf64",
            Some(PresetKind::Pe64) => "pe64",
            Some(PresetKind::Png) => "png",
            Some(PresetKind::Vectors) => "vectors",
            None => "none",
        };
        out.push_str(&format!("preset={preset_tag}\n"));
        for b in &self.bookmarks {
            let safe_label = b.label.replace(['\n', '\r', '|'], " ");
            out.push_str(&format!("bmk={}|{}|{}\n", b.offset, b.len, safe_label));
        }
        out
    }

    pub fn apply_serialized_state(&mut self, text: &str) {
        let mut loaded_bmks = Vec::new();
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("endian=") {
                self.endian = if v.trim() == "BE" {
                    Endian::Big
                } else {
                    Endian::Little
                };
            } else if let Some(v) = line.strip_prefix("dir=") {
                self.browse_dir = sanitize_home_dir(v);
            } else if let Some(v) = line.strip_prefix("bmk=") {
                let mut parts = v.splitn(3, '|');
                if let (Some(off_s), Some(len_s), Some(lbl)) =
                    (parts.next(), parts.next(), parts.next())
                {
                    if let (Ok(offset), Ok(len)) = (off_s.parse::<usize>(), len_s.parse::<usize>())
                    {
                        loaded_bmks.push(Bookmark {
                            offset,
                            len: len.max(1),
                            label: String::from(lbl),
                        });
                    }
                }
            }
        }
        if !loaded_bmks.is_empty() {
            self.bookmarks = loaded_bmks;
            self.selected_bookmark = Some(0);
        }
    }
}

/// Interactive hit targets across the entire HexView window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitTarget {
    Preset(PresetKind),
    SearchModeBtn,
    SearchInput,
    FindBtn,
    NextBtn,
    EndianBtn,
    UndoBtn,
    RedoBtn,
    SaveBtn,
    CopyBtn,
    BookmarkBtn,
    HexCell(usize),
    AsciiCell(usize),
    Scrollbar,
    SidebarTab(SidebarTab),
    InspectorEndianBadge,
    InspectorBit(u8),
    InspectorRow(usize),
    QuickJump(usize),
    AppendRowBtn,
    ZeroSelBtn,
    StructRow(usize),
    BookmarkAddBtn,
    BookmarkDelBtn,
    BookmarkRow(usize),
    FilesUpBtn,
    FilesHomeBtn,
    FilesSamplesBtn,
    FilesNewBtn,
    FileRow(usize),
    FilesSaveAsBtn,
    FilesRefreshBtn,
}

/// Exact deterministic pixel layout for `836 x 568` HexView window.
pub struct Layout;

impl Layout {
    pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W as i32, 32);
    pub const TOOLBAR: Rect = Rect::new(1, 32, 835, 68);
    pub const HEX_PANEL: Rect = Rect::new(8, 72, 580, 536);
    pub const HEX_HEADER: Rect = Rect::new(8, 72, 580, 94);
    pub const HEX_GRID: Rect = Rect::new(8, 96, 565, 516);
    pub const HEX_SCROLLBAR: Rect = Rect::new(566, 96, 577, 516);
    pub const HEX_FOOTER: Rect = Rect::new(8, 516, 580, 536);

    pub const SIDEBAR: Rect = Rect::new(588, 72, 828, 536);
    pub const STATUSBAR: Rect = Rect::new(1, 540, 835, 567);

    // Toolbar buttons (y = 38..62)
    pub fn preset_btn(kind: PresetKind) -> Rect {
        match kind {
            PresetKind::Elf64 => Rect::from_xywh(10, 38, 52, 24),
            PresetKind::Pe64 => Rect::from_xywh(66, 38, 52, 24),
            PresetKind::Png => Rect::from_xywh(122, 38, 40, 24),
            PresetKind::Vectors => Rect::from_xywh(166, 38, 44, 24),
        }
    }

    pub const SEARCH_MODE_BTN: Rect = Rect::from_xywh(220, 38, 48, 24);
    pub const SEARCH_INPUT: Rect = Rect::from_xywh(272, 38, 172, 24);
    pub const FIND_BTN: Rect = Rect::from_xywh(448, 38, 44, 24);
    pub const NEXT_BTN: Rect = Rect::from_xywh(496, 38, 44, 24);

    pub const ENDIAN_BTN: Rect = Rect::from_xywh(552, 38, 36, 24);
    pub const UNDO_BTN: Rect = Rect::from_xywh(592, 38, 46, 24);
    pub const REDO_BTN: Rect = Rect::from_xywh(642, 38, 46, 24);
    pub const SAVE_BTN: Rect = Rect::from_xywh(692, 38, 48, 24);
    pub const COPY_BTN: Rect = Rect::from_xywh(744, 38, 42, 24);
    pub const BMK_BTN: Rect = Rect::from_xywh(790, 38, 38, 24);

    // Hex / ASCII grid column coordinates
    pub const OFFSET_X: i32 = 14;
    pub const SEP1_X: i32 = 83;
    pub const SEP2_X: i32 = 420;
    pub const ASCII_X: i32 = 428;

    #[inline]
    pub const fn hex_col_x(col: usize) -> i32 {
        if col < 8 {
            90 + (col as i32) * 20
        } else {
            256 + ((col - 8) as i32) * 20
        }
    }

    #[inline]
    pub const fn ascii_col_x(col: usize) -> i32 {
        Self::ASCII_X + (col as i32) * 8
    }

    #[inline]
    pub const fn row_y(vis_row: usize) -> i32 {
        96 + (vis_row as i32) * ROW_H
    }

    // Sidebar tabs (y = 72..98)
    pub fn sidebar_tab(tab: SidebarTab) -> Rect {
        match tab {
            SidebarTab::Inspect => Rect::from_xywh(588, 72, 80, 26),
            SidebarTab::Struct => Rect::from_xywh(668, 72, 80, 26),
            SidebarTab::Files => Rect::from_xywh(748, 72, 80, 26),
        }
    }

    // Inspect tab rects
    pub const INSP_HEADER_CARD: Rect = Rect::from_xywh(594, 104, 228, 30);
    pub const INSP_ENDIAN_BADGE: Rect = Rect::from_xywh(744, 108, 74, 22);
    pub const INSP_BITS_CARD: Rect = Rect::from_xywh(594, 138, 228, 44);

    pub fn bit_box(idx: usize) -> Rect {
        Rect::from_xywh(599 + (idx as i32) * 27, 158, 24, 20)
    }

    pub const INSP_TABLE: Rect = Rect::from_xywh(594, 186, 228, 210);

    pub fn insp_row(idx: usize) -> Rect {
        Rect::from_xywh(595, 187 + (idx as i32) * 21, 226, 20)
    }

    pub const INSP_STATS_CARD: Rect = Rect::from_xywh(594, 400, 228, 74);
    pub const INSP_TOOLS_CARD: Rect = Rect::from_xywh(594, 478, 228, 54);

    pub fn quick_jump_btn(idx: usize) -> Rect {
        match idx {
            0 => Rect::from_xywh(598, 483, 108, 21),
            _ => Rect::from_xywh(710, 483, 108, 21),
        }
    }

    pub const APPEND_ROW_BTN: Rect = Rect::from_xywh(598, 507, 108, 21);
    pub const ZERO_SEL_BTN: Rect = Rect::from_xywh(710, 507, 108, 21);

    // Struct tab rects
    pub const STRUCT_LIST: Rect = Rect::from_xywh(594, 122, 228, 244);
    pub fn struct_row(vis: usize) -> Rect {
        Rect::from_xywh(595, 123 + (vis as i32) * 22, 226, 21)
    }
    pub const BMK_ADD_BTN: Rect = Rect::from_xywh(732, 372, 42, 20);
    pub const BMK_DEL_BTN: Rect = Rect::from_xywh(778, 372, 42, 20);
    pub const BMK_LIST: Rect = Rect::from_xywh(594, 396, 228, 134);
    pub fn bookmark_row(vis: usize) -> Rect {
        Rect::from_xywh(595, 397 + (vis as i32) * 22, 226, 21)
    }

    // Files tab rects
    pub const FILES_PATH_BOX: Rect = Rect::from_xywh(594, 104, 228, 22);
    pub const FILES_UP_BTN: Rect = Rect::from_xywh(594, 130, 44, 24);
    pub const FILES_HOME_BTN: Rect = Rect::from_xywh(642, 130, 52, 24);
    pub const FILES_SAMPLES_BTN: Rect = Rect::from_xywh(698, 130, 70, 24);
    pub const FILES_NEW_BTN: Rect = Rect::from_xywh(772, 130, 50, 24);
    pub const FILES_LIST: Rect = Rect::from_xywh(594, 158, 228, 330);
    pub fn file_row(vis: usize) -> Rect {
        Rect::from_xywh(595, 159 + (vis as i32) * 22, 226, 21)
    }
    pub const FILES_SAVEAS_BTN: Rect = Rect::from_xywh(594, 496, 124, 32);
    pub const FILES_REFRESH_BTN: Rect = Rect::from_xywh(724, 496, 98, 32);

    /// Maps window-local `(x, y)` to a semantic `HitTarget`.
    pub fn hit_test(state: &HexViewState, x: i32, y: i32) -> Option<HitTarget> {
        for kind in PresetKind::ALL {
            if Self::preset_btn(kind).contains_point(x, y) {
                return Some(HitTarget::Preset(kind));
            }
        }
        if Self::SEARCH_MODE_BTN.contains_point(x, y) {
            return Some(HitTarget::SearchModeBtn);
        }
        if Self::SEARCH_INPUT.contains_point(x, y) {
            return Some(HitTarget::SearchInput);
        }
        if Self::FIND_BTN.contains_point(x, y) {
            return Some(HitTarget::FindBtn);
        }
        if Self::NEXT_BTN.contains_point(x, y) {
            return Some(HitTarget::NextBtn);
        }
        if Self::ENDIAN_BTN.contains_point(x, y) {
            return Some(HitTarget::EndianBtn);
        }
        if Self::UNDO_BTN.contains_point(x, y) {
            return Some(HitTarget::UndoBtn);
        }
        if Self::REDO_BTN.contains_point(x, y) {
            return Some(HitTarget::RedoBtn);
        }
        if Self::SAVE_BTN.contains_point(x, y) {
            return Some(HitTarget::SaveBtn);
        }
        if Self::COPY_BTN.contains_point(x, y) {
            return Some(HitTarget::CopyBtn);
        }
        if Self::BMK_BTN.contains_point(x, y) {
            return Some(HitTarget::BookmarkBtn);
        }

        // Scrollbar
        if Self::HEX_SCROLLBAR.contains_point(x, y) {
            return Some(HitTarget::Scrollbar);
        }

        // Hex & ASCII cells
        if Self::HEX_GRID.contains_point(x, y) && !state.data.is_empty() {
            let vis_row = ((y - 96) / ROW_H).clamp(0, (VISIBLE_ROWS - 1) as i32) as usize;
            let abs_row = state.scroll_row + vis_row;
            if x >= 88 && x < Self::SEP2_X {
                for c in 0..COLS {
                    let cx = Self::hex_col_x(c);
                    if x >= cx - 2 && x < cx + 18 {
                        let off = abs_row * COLS + c;
                        if off < state.data.len() {
                            return Some(HitTarget::HexCell(off));
                        }
                    }
                }
            } else if x >= Self::ASCII_X && x < Self::ASCII_X + (COLS as i32) * 8 {
                let c = ((x - Self::ASCII_X) / 8) as usize;
                let off = abs_row * COLS + c;
                if off < state.data.len() {
                    return Some(HitTarget::AsciiCell(off));
                }
            }
        }

        // Sidebar tabs
        for tab in [SidebarTab::Inspect, SidebarTab::Struct, SidebarTab::Files] {
            if Self::sidebar_tab(tab).contains_point(x, y) {
                return Some(HitTarget::SidebarTab(tab));
            }
        }

        // Sidebar body per active tab
        match state.sidebar_tab {
            SidebarTab::Inspect => {
                if Self::INSP_ENDIAN_BADGE.contains_point(x, y) {
                    return Some(HitTarget::InspectorEndianBadge);
                }
                for i in 0..8usize {
                    if Self::bit_box(i).contains_point(x, y) {
                        return Some(HitTarget::InspectorBit((7 - i) as u8));
                    }
                }
                for r in 0..10usize {
                    if Self::insp_row(r).contains_point(x, y) {
                        return Some(HitTarget::InspectorRow(r));
                    }
                }
                for j in 0..2usize {
                    if Self::quick_jump_btn(j).contains_point(x, y) {
                        return Some(HitTarget::QuickJump(j));
                    }
                }
                if Self::APPEND_ROW_BTN.contains_point(x, y) {
                    return Some(HitTarget::AppendRowBtn);
                }
                if Self::ZERO_SEL_BTN.contains_point(x, y) {
                    return Some(HitTarget::ZeroSelBtn);
                }
            }
            SidebarTab::Struct => {
                for vis in 0..STRUCT_VISIBLE_ROWS {
                    if Self::struct_row(vis).contains_point(x, y) {
                        let idx = state.struct_scroll + vis;
                        if idx < state.analysis.regions.len() {
                            return Some(HitTarget::StructRow(idx));
                        }
                    }
                }
                if Self::BMK_ADD_BTN.contains_point(x, y) {
                    return Some(HitTarget::BookmarkAddBtn);
                }
                if Self::BMK_DEL_BTN.contains_point(x, y) {
                    return Some(HitTarget::BookmarkDelBtn);
                }
                for vis in 0..BOOKMARK_VISIBLE_ROWS {
                    if Self::bookmark_row(vis).contains_point(x, y) {
                        if vis < state.bookmarks.len() {
                            return Some(HitTarget::BookmarkRow(vis));
                        }
                    }
                }
            }
            SidebarTab::Files => {
                if Self::FILES_UP_BTN.contains_point(x, y) {
                    return Some(HitTarget::FilesUpBtn);
                }
                if Self::FILES_HOME_BTN.contains_point(x, y) {
                    return Some(HitTarget::FilesHomeBtn);
                }
                if Self::FILES_SAMPLES_BTN.contains_point(x, y) {
                    return Some(HitTarget::FilesSamplesBtn);
                }
                if Self::FILES_NEW_BTN.contains_point(x, y) {
                    return Some(HitTarget::FilesNewBtn);
                }
                for vis in 0..FILE_VISIBLE_ROWS {
                    if Self::file_row(vis).contains_point(x, y) {
                        let idx = state.file_scroll + vis;
                        if idx < state.file_entries.len() {
                            return Some(HitTarget::FileRow(idx));
                        }
                    }
                }
                if Self::FILES_SAVEAS_BTN.contains_point(x, y) {
                    return Some(HitTarget::FilesSaveAsBtn);
                }
                if Self::FILES_REFRESH_BTN.contains_point(x, y) {
                    return Some(HitTarget::FilesRefreshBtn);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{build_sample_elf64, build_sample_pe64, build_sample_png};

    #[test]
    fn ieee754_f32_and_f64_pure_integer_decoding() {
        assert_eq!(format_f32_bits(0x0000_0000), "0.0");
        assert_eq!(format_f32_bits(0x8000_0000), "-0.0");
        assert_eq!(format_f32_bits(0x7F80_0000), "+Inf");
        assert_eq!(format_f32_bits(0xFF80_0000), "-Inf");
        assert_eq!(format_f32_bits(0x7FC0_0001), "NaN");
        assert_eq!(format_f32_bits(0x3F80_0000), "1.0");
        assert_eq!(format_f32_bits(0xC22A_0000), "-42.5");
        assert_eq!(format_f32_bits(0x4049_0FDB), "3.141593");
        // Subnormal f32 (smallest positive: 2^-149 ≈ 1.401298e-45)
        let sub = format_f32_bits(1);
        assert!(sub.starts_with("1.401298e-45"), "got {sub}");

        // f64 checks
        assert_eq!(format_f64_bits(0x4009_21FB_5444_2D18), "3.141592654");
        assert_eq!(format_f64_bits(0xBFF0_0000_0000_0000), "-1.0");
        assert_eq!(format_f64_bits(0x7FF0_0000_0000_0000), "+Inf");
        assert_eq!(format_f64_bits(0x7FF8_0000_0000_0000), "NaN");
    }

    #[test]
    fn live_inspector_decodes_le_and_be_accurately() {
        let mut st = HexViewState::new_default();
        st.load_preset(PresetKind::Vectors, None);

        // At 0x04: 0x1234 LE -> bytes [0x34, 0x12]
        st.set_cursor(0x04, false);
        st.endian = Endian::Little;
        let le = st.inspect_cursor();
        assert_eq!(le.byte, Some(0x34));
        assert!(le.u16_str.starts_with("4660 (0x1234)"), "got {}", le.u16_str);

        st.endian = Endian::Big;
        let be = st.inspect_cursor();
        assert!(be.u16_str.starts_with("13330 (0x3412)"), "got {}", be.u16_str);

        // At 0x10: f32 pi LE = 0x40490FDB
        st.set_cursor(0x10, false);
        st.endian = Endian::Little;
        let fl = st.inspect_cursor();
        assert_eq!(fl.f32_str, "3.141593");

        // At 0x30: UTF-8 Hangul "한" (after "FreeModOS UTF-8: ")
        let hangul_off = st
            .data
            .windows(3)
            .position(|w| w == "한".as_bytes())
            .expect("hangul present");
        st.set_cursor(hangul_off, false);
        let u = st.inspect_cursor();
        assert_eq!(u.utf8_len, 3);
        assert!(u.utf8_str.contains("'한'") && u.utf8_str.contains("U+D55C"));
    }

    #[test]
    fn hex_wildcard_text_and_goto_search() {
        let mut st = HexViewState::new_default();
        // Wildcard search for ELF magic: 7F 45 ?? 46
        st.search_mode = SearchMode::Hex;
        st.search_query = String::from("7f 45 ?? 46");
        st.run_search(true);
        assert_eq!(st.search_matches.len(), 1);
        assert_eq!(st.search_matches[0].start, 0);
        assert_eq!(st.search_matches[0].len, 4);

        // Contiguous hex search for "Free" (46 72 65 65) in .rodata
        st.search_query = String::from("46 72 65 65");
        st.run_search(true);
        assert_eq!(st.search_matches.len(), 1);
        assert_eq!(st.cursor, 0x100);

        // Case-insensitive text search
        st.search_mode = SearchMode::Text;
        st.search_query = String::from("hexview");
        st.run_search(true);
        assert_eq!(st.search_matches.len(), 1);
        assert_eq!(st.cursor, 0x10A);

        // Goto offset parser
        assert_eq!(parse_offset("0xC0").unwrap(), 0xC0);
        assert_eq!(parse_offset("100h").unwrap(), 0x100);
        assert_eq!(parse_offset("256").unwrap(), 256);
        st.search_mode = SearchMode::Goto;
        st.search_query = String::from("0xC0");
        st.run_search(true);
        assert_eq!(st.cursor, 0xC0);
    }

    #[test]
    fn byte_nibble_ascii_bit_editing_with_undo_redo() {
        let mut st = HexViewState::new_default();
        assert!(!st.is_dirty());
        st.set_cursor(0xB0, false);
        let orig = st.data[0xB0];

        // Write high nibble 0xA, then low nibble 0x5 -> 0xA5 and advance cursor to 0xB1
        assert!(st.input_hex_nibble(0xA));
        assert!(st.low_nibble);
        assert_eq!(st.cursor, 0xB0);
        assert!(st.input_hex_nibble(0x5));
        assert!(!st.low_nibble);
        assert_eq!(st.data[0xB0], 0xA5);
        assert_eq!(st.cursor, 0xB1);
        assert!(st.is_dirty());
        assert!(st.is_byte_modified(0xB0));

        // Undo twice restores original byte and clears dirty state!
        assert!(st.undo());
        assert!(st.undo());
        assert_eq!(st.data[0xB0], orig);
        assert!(!st.is_dirty());

        // Redo restores 0xA5
        assert!(st.redo());
        assert!(st.redo());
        assert_eq!(st.data[0xB0], 0xA5);

        // Bit flip on b0 toggles 0xA5 -> 0xA4
        st.set_cursor(0xB0, false);
        assert!(st.toggle_bit(0));
        assert_eq!(st.data[0xB0], 0xA4);

        // ASCII edit writes 'Z' (0x5A) and advances
        assert!(st.input_ascii_byte(b'Z'));
        assert_eq!(st.data[0xB0], b'Z');
        assert_eq!(st.cursor, 0xB1);

        // Append 16 bytes + undo truncates cleanly
        let before_len = st.data.len();
        assert!(st.append_row());
        assert_eq!(st.data.len(), before_len + 16);
        assert!(st.undo());
        assert_eq!(st.data.len(), before_len);
    }

    #[test]
    fn binary_format_analyzers_detect_elf_pe_and_png() {
        let elf = analyze_buffer(&build_sample_elf64());
        assert!(elf.badge.contains("ELF64") && elf.badge.contains("x86_64"));
        assert!(elf.regions.iter().any(|r| r.name == "e_entry" && r.offset == 0x18));
        assert!(elf.regions.iter().any(|r| r.name.contains(".text")));

        let pe = analyze_buffer(&build_sample_pe64());
        assert!(pe.badge.contains("PE32+") && pe.badge.contains("AMD64"));
        assert!(pe.regions.iter().any(|r| r.name == "PE.Signature" && r.offset == 0x80));
        assert!(pe.regions.iter().any(|r| r.name.contains(".rdata")));

        let png = analyze_buffer(&build_sample_png());
        assert!(png.badge.contains("640x480"));
        assert!(png.regions.iter().any(|r| r.name == "chunk.IHDR"));
        assert!(png.regions.iter().any(|r| r.name == "chunk.IEND"));
    }

    #[test]
    fn crc32_standard_check_value() {
        // IEEE 802.3 CRC-32 of "123456789" is 0xCBF43926
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn layout_hit_testing_is_disjoint_and_accurate() {
        let mut st = HexViewState::new_default();
        // Toolbar presets & search box
        assert_eq!(Layout::hit_test(&st, 30, 50), Some(HitTarget::Preset(PresetKind::Elf64)));
        assert_eq!(Layout::hit_test(&st, 90, 50), Some(HitTarget::Preset(PresetKind::Pe64)));
        assert_eq!(Layout::hit_test(&st, 340, 50), Some(HitTarget::SearchInput));
        assert_eq!(Layout::hit_test(&st, 570, 50), Some(HitTarget::EndianBtn));
        assert_eq!(Layout::hit_test(&st, 715, 50), Some(HitTarget::SaveBtn));

        // Byte 0 in hex grid and ASCII grid
        assert_eq!(Layout::hit_test(&st, Layout::hex_col_x(0) + 4, 102), Some(HitTarget::HexCell(0)));
        assert_eq!(Layout::hit_test(&st, Layout::hex_col_x(15) + 4, 102), Some(HitTarget::HexCell(15)));
        assert_eq!(Layout::hit_test(&st, Layout::ascii_col_x(0) + 2, 102), Some(HitTarget::AsciiCell(0)));
        assert_eq!(Layout::hit_test(&st, Layout::ascii_col_x(15) + 2, 122), Some(HitTarget::AsciiCell(31)));

        // Sidebar tabs & inspector bit boxes
        assert_eq!(Layout::hit_test(&st, 620, 85), Some(HitTarget::SidebarTab(SidebarTab::Inspect)));
        assert_eq!(Layout::hit_test(&st, 708, 85), Some(HitTarget::SidebarTab(SidebarTab::Struct)));
        assert_eq!(Layout::hit_test(&st, 788, 85), Some(HitTarget::SidebarTab(SidebarTab::Files)));
        assert_eq!(Layout::hit_test(&st, 605, 165), Some(HitTarget::InspectorBit(7)));
        assert_eq!(Layout::hit_test(&st, 795, 165), Some(HitTarget::InspectorBit(0)));

        // Struct tab hit test
        st.sidebar_tab = SidebarTab::Struct;
        assert_eq!(Layout::hit_test(&st, 650, 130), Some(HitTarget::StructRow(0)));
        assert_eq!(Layout::hit_test(&st, 650, 405), Some(HitTarget::BookmarkRow(0)));
    }

    #[test]
    fn state_persistence_round_trip_and_path_sanitization() {
        let mut st = HexViewState::new_default();
        st.endian = Endian::Big;
        st.browse_dir = String::from("/home/.appdata/hexview/samples");
        st.set_cursor(0x40, false);
        st.toggle_bookmark_at_cursor();

        let dumped = st.serialize_state();
        let mut restored = HexViewState::new_default();
        restored.apply_serialized_state(&dumped);
        assert_eq!(restored.endian, Endian::Big);
        assert_eq!(restored.browse_dir, "/home/.appdata/hexview/samples");
        assert!(restored.bookmarks.iter().any(|b| b.offset == 0x40));

        assert_eq!(sanitize_home_dir("/home/../etc/passwd"), "/home");
        assert_eq!(parent_home_dir("/home/.appdata/hexview"), "/home/.appdata");
        assert_eq!(parent_home_dir("/home"), "/home");
    }

    #[test]
    fn incremental_live_hex_search_and_inspector_sync() {
        let mut st = HexViewState::new_default();
        // Verify clicking the Search box center hits SearchInput
        assert_eq!(Layout::hit_test(&st, 358, 50), Some(HitTarget::SearchInput));
        st.search_focused = true;
        for ch in "46 72 65 65".chars() {
            st.search_query.push(ch);
            st.run_search(true);
        }
        assert_eq!(st.search_matches.len(), 1);
        assert_eq!(st.cursor, 0x0100);
        assert_eq!(st.selection_range(), (0x0100, 0x0103));
        assert_eq!(st.selected_hex_string(), "46 72 65 65");
        let insp = st.inspect_cursor();
        assert_eq!(insp.byte, Some(b'F'));
        assert!(insp.utf8_str.contains("'F'") && insp.utf8_str.contains("U+0046"));
        assert!(insp.scope_label.contains("Sel 4 B"));
    }

    #[test]
    fn empty_buffer_and_bounds_never_panic() {
        let mut st = HexViewState::new_default();
        st.load_buffer(String::from("empty.bin"), None, None, Vec::new());
        assert_eq!(st.selection_range(), (0, 0));
        assert_eq!(st.selected_hex_string(), "");
        assert!(!st.input_hex_nibble(0xF));
        assert!(!st.input_ascii_byte(b'A'));
        assert!(!st.toggle_bit(3));
        assert!(!st.zero_selection());
        st.move_cursor_delta(16, true);
        let insp = st.inspect_cursor();
        assert_eq!(insp.byte, None);
        assert_eq!(insp.f32_str, "--");
        assert_eq!(insp.utf8_str, "--");
        assert!(st.append_row());
        assert_eq!(st.data.len(), 16);
    }
}
