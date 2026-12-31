//! Core application state, layout geometry, hit-testing, presets, persistence, and unit tests.
//! Compiles on both host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::SemanticLogger;
use gui_core::Rect;

use crate::crypto::{
    base64_decode, base64_encode, bytes_to_hex_spaced, describe_uuid,
    format_hex_dump, format_uuid, hex_decode, parse_url_query_params, sha256, url_decode,
    url_encode, HashBundle, Rng256,
};
use crate::json::{format_json, json_stats, parse_json, sort_json_keys, JsonStats};
use crate::regex_eng::{CompiledRegex, RegexFlags, RegexMatch};
use crate::time_jwt::{
    civil_to_unix, decode_jwt, format_iso8601, parse_timestamp_input, unix_to_civil,
    CivilDateTime, JwtDecoded, TimeReport,
};

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;
pub const TITLEBAR_H: i32 = 32;
pub const SIDEBAR_W: i32 = 172;
pub const STATUSBAR_H: i32 = 26;
pub const GUTTER_W: i32 = 34;
pub const GUTTER_TEXT_OFFSET: i32 = 4 + GUTTER_W + 4;
pub const REGEX_VISIBLE_MATCH_ROWS: usize = 7;
pub const MAX_INPUT_BYTES: usize = 16_384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Json = 0,
    Base64 = 1,
    UrlHex = 2,
    Hash = 3,
    Uuid = 4,
    Regex = 5,
    Jwt = 6,
    Time = 7,
}

impl Tool {
    pub const ALL: [Tool; 8] = [
        Tool::Json,
        Tool::Base64,
        Tool::UrlHex,
        Tool::Hash,
        Tool::Uuid,
        Tool::Regex,
        Tool::Jwt,
        Tool::Time,
    ];

    pub fn from_index(i: usize) -> Option<Self> {
        Self::ALL.get(i).copied()
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn badge(self) -> &'static str {
        match self {
            Tool::Json => "{}",
            Tool::Base64 => "64",
            Tool::UrlHex => "%X",
            Tool::Hash => "##",
            Tool::Uuid => "ID",
            Tool::Regex => ".*",
            Tool::Jwt => "JW",
            Tool::Time => "TS",
        }
    }

    pub fn nav_title(self) -> &'static str {
        match self {
            Tool::Json => "JSON Studio",
            Tool::Base64 => "Base64",
            Tool::UrlHex => "URL & Hex",
            Tool::Hash => "Hash & CRC",
            Tool::Uuid => "UUID v4",
            Tool::Regex => "Regex Lab",
            Tool::Jwt => "JWT Decode",
            Tool::Time => "Timestamp",
        }
    }

    pub fn nav_sub(self) -> &'static str {
        match self {
            Tool::Json => "Pretty / Validate",
            Tool::Base64 => "Encode / Decode",
            Tool::UrlHex => "Percent / Bytes",
            Tool::Hash => "SHA-256 / FNV",
            Tool::Uuid => "Random / Batch",
            Tool::Regex => "Match / Groups",
            Tool::Jwt => "Header / Claims",
            Tool::Time => "Epoch / ISO-8601",
        }
    }

    pub fn header_title(self) -> &'static str {
        match self {
            Tool::Json => "JSON Formatter & Validator",
            Tool::Base64 => "Base64 Encoder & Decoder",
            Tool::UrlHex => "URL & Hexadecimal Codec",
            Tool::Hash => "Cryptographic Hash & Checksum",
            Tool::Uuid => "UUID v4 Generator & Inspector",
            Tool::Regex => "Regular Expression Tester",
            Tool::Jwt => "JWT Header & Payload Inspector",
            Tool::Time => "Unix & ISO-8601 Timestamp Converter",
        }
    }

    pub fn header_sub(self) -> &'static str {
        match self {
            Tool::Json => "RFC 8259 parser, syntax coloring, key sort & diagnostics",
            Tool::Base64 => "RFC 4648 Standard (+/=) and URL-safe (-_) live codec",
            Tool::UrlHex => "Percent codec, query parser & 16-byte Hex/ASCII dump",
            Tool::Hash => "Live SHA-256, SHA-1, CRC32, FNV-1a & Adler-32 digests",
            Tool::Uuid => "RFC 4122 v4 random UUIDs backed by kernel entropy",
            Tool::Regex => "Live regex matcher with capture groups & ReDoS guard",
            Tool::Jwt => "Offline 3-segment JWS decoder with UTC claim dates",
            Tool::Time => "Unix sec/ms, ISO-8601, RFC 2822 & FILETIME converter",
        }
    }

    pub fn presets(self) -> [&'static str; 3] {
        match self {
            Tool::Json => ["API Data", "Compact", "Bad JSON"],
            Tool::Base64 => ["Auth JSON", "UTF-8 Text", "Decode Me"],
            Tool::UrlHex => ["Query URL", "Encoded", "Hex Bytes"],
            Tool::Hash => ["FreeModOS", "Quick Fox", "Empty \"\""],
            Tool::Uuid => ["Fresh 5", "Batch 10", "NIL UUID"],
            Tool::Regex => ["SemVer", "Emails", "IPv4 Logs"],
            Tool::Jwt => ["Dev Token", "API Scope", "Expired"],
            Tool::Time => ["Release", "Y2K", "Y2038 Max"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonMode {
    Pretty2,
    Pretty4,
    Minify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlHexMode {
    UrlEncode,
    UrlDecode,
    HexEncode,
    HexDecode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusField {
    PrimaryInput,
    SecondaryInput, // Hash verify box, or Regex test string box (Pattern is Primary)
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarAction {
    JsonPretty2,
    JsonPretty4,
    JsonMinify,
    JsonSortKeys,
    B64Encode,
    B64Decode,
    B64ToggleUrlSafe,
    UrlEnc,
    UrlDec,
    HexEnc,
    HexDec,
    HashToggleCase,
    HashCopySha256,
    HashCopyAll,
    UuidGen1,
    UuidGen5,
    UuidToggleHyphens,
    UuidToggleUpper,
    UuidToggleBraces,
    UuidCopySelected,
    UuidCopyAll,
    RegexToggleI,
    RegexToggleM,
    RegexToggleG,
    RegexCopyMatches,
    JwtCopyPayload,
    JwtCopyHeader,
    TimeNow,
    TimePlusHour,
    TimePlusDay,
    TimeEpochZero,
    TimeCopyIso,
    TimeCopyUnix,
    SwapIO,
    Paste,
    CopyOut,
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolbarButton {
    pub rect: Rect,
    pub label: &'static str,
    pub action: ToolbarAction,
    pub active: bool,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitTarget {
    Nav(Tool),
    Preset(usize),
    Toolbar(ToolbarAction),
    PrimaryBox,
    SecondaryBox,
    OutputPane,
    HashRow(usize),
    UuidRow(usize),
    TimeCard(usize),
    RegexMatchRow(usize),
}

// ---------------------------------------------------------------------------
// UTF-8 safe editable TextBox
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct TextBox {
    pub text: String,
    pub cursor: usize,
    pub scroll_y: usize,
    pub multiline: bool,
}

impl TextBox {
    pub fn new(initial: &str, multiline: bool) -> Self {
        let s = String::from(initial);
        let len = s.len();
        Self {
            text: s,
            cursor: len,
            scroll_y: 0,
            multiline,
        }
    }

    pub fn new_at_start(initial: &str, multiline: bool) -> Self {
        Self {
            text: String::from(initial),
            cursor: 0,
            scroll_y: 0,
            multiline,
        }
    }

    pub fn set_text(&mut self, s: &str) {
        self.text.clear();
        let mut count = 0;
        for ch in s.chars() {
            if !self.multiline && (ch == '\n' || ch == '\r') {
                continue;
            }
            if ch == '\r' {
                continue;
            }
            let len = ch.len_utf8();
            if count + len > MAX_INPUT_BYTES {
                break;
            }
            self.text.push(ch);
            count += len;
        }
        self.cursor = self.text.len();
        self.scroll_y = 0;
    }

    pub fn set_text_at_start(&mut self, s: &str) {
        self.set_text(s);
        self.cursor = 0;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.scroll_y = 0;
    }

    fn clamp_cursor(&mut self) {
        if self.cursor > self.text.len() {
            self.cursor = self.text.len();
        }
        while self.cursor > 0 && !self.text.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        if !self.multiline && (ch == '\n' || ch == '\r') {
            return false;
        }
        let ch = if ch == '\r' { '\n' } else { ch };
        let needed = ch.len_utf8();
        if self.text.len() + needed > MAX_INPUT_BYTES {
            return false;
        }
        self.clamp_cursor();
        self.text.insert(self.cursor, ch);
        self.cursor += needed;
        true
    }

    pub fn insert_str(&mut self, s: &str) -> bool {
        self.clamp_cursor();
        let mut changed = false;
        for ch in s.chars() {
            if ch == '\r' {
                continue;
            }
            if !self.multiline && ch == '\n' {
                continue;
            }
            if !self.insert_char(ch) {
                break;
            }
            changed = true;
        }
        changed
    }

    pub fn backspace(&mut self) -> bool {
        self.clamp_cursor();
        if self.cursor == 0 {
            return false;
        }
        let mut prev = self.cursor - 1;
        while prev > 0 && !self.text.is_char_boundary(prev) {
            prev -= 1;
        }
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
        true
    }

    pub fn delete(&mut self) -> bool {
        self.clamp_cursor();
        if self.cursor >= self.text.len() {
            return false;
        }
        let mut next = self.cursor + 1;
        while next < self.text.len() && !self.text.is_char_boundary(next) {
            next += 1;
        }
        self.text.drain(self.cursor..next);
        true
    }

    pub fn move_left(&mut self) {
        self.clamp_cursor();
        if self.cursor == 0 {
            return;
        }
        self.cursor -= 1;
        while self.cursor > 0 && !self.text.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }
    }

    pub fn move_right(&mut self) {
        self.clamp_cursor();
        if self.cursor >= self.text.len() {
            return;
        }
        self.cursor += 1;
        while self.cursor < self.text.len() && !self.text.is_char_boundary(self.cursor) {
            self.cursor += 1;
        }
    }

    pub fn move_home(&mut self) {
        self.clamp_cursor();
        if !self.multiline {
            self.cursor = 0;
            return;
        }
        let before = &self.text[..self.cursor];
        self.cursor = before.rfind('\n').map(|p| p + 1).unwrap_or(0);
    }

    pub fn move_end(&mut self) {
        self.clamp_cursor();
        if !self.multiline {
            self.cursor = self.text.len();
            return;
        }
        let after = &self.text[self.cursor..];
        if let Some(rel) = after.find('\n') {
            self.cursor += rel;
        } else {
            self.cursor = self.text.len();
        }
    }

    pub fn cursor_line_col(&self) -> (usize, usize) {
        let mut cur = self.cursor.min(self.text.len());
        while cur > 0 && !self.text.is_char_boundary(cur) {
            cur -= 1;
        }
        let prefix = &self.text[..cur];
        let line = prefix.bytes().filter(|&b| b == b'\n').count();
        let line_start = prefix.rfind('\n').map(|p| p + 1).unwrap_or(0);
        let col = prefix[line_start..].chars().count();
        (line, col)
    }

    pub fn line_count(&self) -> usize {
        self.text.bytes().filter(|&b| b == b'\n').count() + 1
    }

    pub fn move_vertical(&mut self, delta: i32) {
        if !self.multiline {
            return;
        }
        let (line, col) = self.cursor_line_col();
        let target_line = if delta < 0 {
            line.saturating_sub((-delta) as usize)
        } else {
            (line + delta as usize).min(self.line_count().saturating_sub(1))
        };
        self.set_cursor_line_col(target_line, col);
    }

    pub fn set_cursor_line_col(&mut self, target_line: usize, target_col: usize) {
        let mut cur_line = 0usize;
        let mut line_start = 0usize;
        for (idx, ch) in self.text.char_indices() {
            if cur_line == target_line {
                break;
            }
            if ch == '\n' {
                cur_line += 1;
                line_start = idx + 1;
            }
        }
        if cur_line < target_line {
            self.cursor = self.text.len();
            return;
        }
        let rest = &self.text[line_start..];
        let line_end = rest.find('\n').unwrap_or(rest.len());
        let line_slice = &rest[..line_end];
        let mut byte_in_line = line_slice.len();
        for (c_idx, (b_idx, _)) in line_slice.char_indices().enumerate() {
            if c_idx == target_col {
                byte_in_line = b_idx;
                break;
            }
        }
        self.cursor = line_start + byte_in_line;
    }

    pub fn ensure_cursor_visible(&mut self, visible_rows: usize) {
        if !self.multiline || visible_rows == 0 {
            self.scroll_y = 0;
            return;
        }
        let (line, _) = self.cursor_line_col();
        if line < self.scroll_y {
            self.scroll_y = line;
        } else if line >= self.scroll_y + visible_rows {
            self.scroll_y = line + 1 - visible_rows;
        }
    }

    pub fn scroll(&mut self, delta: i32, visible_rows: usize) {
        let max_scroll = self.line_count().saturating_sub(visible_rows.max(1));
        if delta < 0 {
            self.scroll_y = self.scroll_y.saturating_sub((-delta) as usize);
        } else {
            self.scroll_y = (self.scroll_y + delta as usize).min(max_scroll);
        }
    }
}

// ---------------------------------------------------------------------------
// Layout & Hit Testing (shared between UI renderer and event loop)
// ---------------------------------------------------------------------------

pub struct Layout;

impl Layout {
    /// Reserved non-overlapping Semantic Control v3 `NID_APP_CTL` rect inside titlebar.
    pub fn app_control_rect() -> Rect {
        Rect::from_xywh(8, 4, WIN_W as i32 - 88, 24)
    }

    pub fn sidebar_rect() -> Rect {
        Rect::new(1, TITLEBAR_H, SIDEBAR_W, WIN_H as i32 - STATUSBAR_H)
    }

    pub fn nav_rect(tool: Tool) -> Rect {
        let i = tool.index() as i32;
        Rect::from_xywh(10, 112 + i * 46, 152, 42)
    }

    pub fn header_rect() -> Rect {
        Rect::new(SIDEBAR_W, TITLEBAR_H, WIN_W as i32 - 1, 78)
    }

    pub fn preset_rect(idx: usize) -> Rect {
        // 3 right-aligned pills inside header: width 76, gap 6, right edge 807
        let right = 807 - ((2 - idx.min(2)) as i32) * 82;
        Rect::from_xywh(right - 76, 43, 76, 24)
    }

    pub fn statusbar_rect() -> Rect {
        Rect::new(1, WIN_H as i32 - STATUSBAR_H, WIN_W as i32 - 1, WIN_H as i32 - 1)
    }

    // Tool-specific content areas (x = 184..807, y = 122..526)
    pub fn json_input_rect() -> Rect { Rect::new(184, 122, 807, 282) }
    pub fn json_stats_rect() -> Rect { Rect::new(184, 288, 807, 312) }
    pub fn json_stats_left_rect() -> Rect { Rect::new(184, 288, 686, 312) }
    pub fn json_indent_slider_rect() -> Rect { Rect::new(690, 288, 807, 312) }
    pub fn json_output_rect() -> Rect { Rect::new(184, 318, 807, 526) }

    pub fn b64_input_rect() -> Rect { Rect::new(184, 122, 807, 294) }
    pub fn b64_stats_rect() -> Rect { Rect::new(184, 300, 807, 324) }
    pub fn b64_output_rect() -> Rect { Rect::new(184, 330, 807, 526) }

    pub fn url_input_rect() -> Rect { Rect::new(184, 122, 807, 258) }
    pub fn url_stats_rect() -> Rect { Rect::new(184, 264, 807, 288) }
    pub fn url_output_rect() -> Rect { Rect::new(184, 294, 807, 404) }
    pub fn url_inspector_rect() -> Rect { Rect::new(184, 410, 807, 526) }

    pub fn hash_input_rect() -> Rect { Rect::new(184, 122, 807, 234) }
    pub fn hash_verify_input_rect() -> Rect { Rect::new(244, 240, 678, 272) }
    pub fn hash_verify_badge_rect() -> Rect { Rect::new(684, 240, 807, 272) }
    pub fn hash_list_rect() -> Rect { Rect::new(184, 278, 807, 526) }
    pub fn hash_row_rect(i: usize) -> Rect {
        Rect::from_xywh(184, 280 + (i as i32) * 41, 623, 37)
    }

    pub fn uuid_spotlight_rect() -> Rect { Rect::new(184, 122, 807, 198) }
    pub fn uuid_list_rect() -> Rect { Rect::new(184, 206, 807, 526) }
    pub fn uuid_count_slider_rect() -> Rect { Rect::from_xywh(680, 208, 120, 20) }
    pub fn uuid_row_rect(i: usize) -> Rect {
        Rect::from_xywh(192, 232 + (i as i32) * 29, 607, 26)
    }

    pub fn regex_pattern_rect() -> Rect { Rect::new(184, 122, 807, 156) }
    pub fn regex_text_rect() -> Rect { Rect::new(184, 162, 807, 326) }
    pub fn regex_matches_rect() -> Rect { Rect::new(184, 332, 807, 526) }
    pub fn regex_match_row_rect(row: usize) -> Rect {
        Rect::new(188, 378 + (row as i32) * 19, 797, 396 + (row as i32) * 19)
    }

    pub fn jwt_input_rect() -> Rect { Rect::new(184, 122, 807, 214) }
    pub fn jwt_claims_rect() -> Rect { Rect::new(184, 220, 807, 274) }
    pub fn jwt_header_rect() -> Rect { Rect::new(184, 280, 408, 526) }
    pub fn jwt_payload_rect() -> Rect { Rect::new(416, 280, 807, 526) }

    pub fn time_input_rect() -> Rect { Rect::new(184, 122, 642, 160) }
    pub fn time_detected_rect() -> Rect { Rect::new(650, 122, 807, 160) }
    pub fn time_offset_slider_rect() -> Rect { Rect::new(184, 161, 807, 171) }
    pub fn time_list_rect() -> Rect { Rect::new(184, 172, 807, 526) }
    pub fn time_card_rect(i: usize) -> Rect {
        let row = (i / 2) as i32;
        let col = (i % 2) as i32;
        let x = if col == 0 { 184 } else { 500 };
        Rect::from_xywh(x, 172 + row * 90, 307, 80)
    }
}

// ---------------------------------------------------------------------------
// Realistic Preset Content Generators
// ---------------------------------------------------------------------------

fn make_sample_jwt(header: &str, payload: &str, secret_seed: &str) -> String {
    let h = base64_encode(header.as_bytes(), true, false);
    let p = base64_encode(payload.as_bytes(), true, false);
    let signing_input = format!("{h}.{p}.{secret_seed}");
    let sig = sha256(signing_input.as_bytes());
    let s = base64_encode(&sig, true, false);
    format!("{h}.{p}.{s}")
}

pub const JSON_PRESET_0: &str = "{\"app\":\"DevKit Toolbox\",\"platform\":\"FreeModOS\",\"version\":\"0.2.0\",\n\"offline\":true,\n\"tools\":[\"json\",\"base64\",\"url\",\"hex\",\"sha256\",\"uuid\",\"regex\",\"jwt\"],\n\"metrics\":{\"startup_ms\":12,\"memory_kb\":640,\"zero_float\":true}}";
pub const JSON_PRESET_1: &str = "{\"service\":\"pkgd\",\"tls\":true,\n\"endpoints\":[{\"host\":\"repo.freemodos.local\",\"port\":443},\n{\"host\":\"mirror.local\",\"port\":8080}],\n\"retry\":{\"max\":3,\"backoff_ms\":250},\"tag\":null}";
pub const JSON_PRESET_2: &str = "{\n  \"name\": \"broken-config\",\n  \"port\": 8080,\n  \"features\": [\"json\", \"jwt\",],\n  \"debug\": tru\n}";

pub const B64_PRESET_0: &str = r#"{"user":"dev@freemodos.org","scope":"apps:publish","offline":true}"#;
pub const B64_PRESET_1: &str = "FreeModOS DevKit Toolbox — Fast, offline, zero-float Rust utilities!";
pub const B64_PRESET_2: &str = "RnJlZU1vZE9TIERldktpdCBUb29sYm94OiBCYXNlNjQgZGVjb2RlZCBzdWNjZXNzZnVsbHkh";

pub const URL_PRESET_0: &str = "https://store.freemodos.com/v1/search?q=devkit+rust&category=development&sort=stars%20desc&limit=20";
pub const URL_PRESET_1: &str = "https%3A%2F%2Ffreemodos.com%2Fdocs%3Ftopic%3Duitk%20widgets%26lang%3Drust%2Bno_std";
pub const URL_PRESET_2: &str = "FreeModOS 0.1.0\nELF64 x86_64";

pub const HASH_PRESET_0: &str = "Hello, FreeModOS!";
pub const HASH_PRESET_1: &str = "The quick brown fox jumps over the lazy dog";
pub const HASH_PRESET_2: &str = "";

pub const REGEX_PAT_0: &str = r"v(\d+)\.(\d+)\.(\d+)(-[a-z0-9]+)?";
pub const REGEX_TXT_0: &str = "Releases:\n  devkit v0.1.0-rc1 ready\n  kernel v1.4.2 stable\n  uitk v2.10.0-beta3 ok\n  legacy 0.9 ignored";

pub const REGEX_PAT_1: &str = r"([a-zA-Z0-9._-]+)@([a-zA-Z0-9.-]+\.[a-zA-Z]{2,})";
pub const REGEX_TXT_1: &str = "Maintainers:\n  alice.dev@freemodos.com\n  bob_ops@kernel.local\n  invalid@@host\n  qa-bot@builds.org";

pub const REGEX_PAT_2: &str = r"\b(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})\b";
pub const REGEX_TXT_2: &str = "[INFO] listen 127.0.0.1:8080\n[WARN] peer 192.168.1.42 timeout\n[OK] gateway 10.0.2.2 up";

pub const DEFAULT_REF_EPOCH: i64 = 1_798_161_900; // 2026-12-25T01:25:00Z

// ---------------------------------------------------------------------------
// Main Application Engine State
// ---------------------------------------------------------------------------

pub struct DevKitState {
    pub tool: Tool,
    pub focus: FocusField,
    pub status_msg: String,
    pub status_is_error: bool,
    pub dirty_persist: bool,
    pub saved_once: bool,

    // JSON tool
    pub json_input: TextBox,
    pub json_mode: JsonMode,
    pub json_sort_keys: bool,
    pub json_output: String,
    pub json_error: Option<String>,
    pub json_stats: Option<JsonStats>,
    pub json_out_scroll: usize,

    // Base64 tool
    pub b64_input: TextBox,
    pub b64_encode_mode: bool,
    pub b64_url_safe: bool,
    pub b64_output: String,
    pub b64_error: Option<String>,
    pub b64_out_scroll: usize,

    // URL & Hex tool
    pub url_input: TextBox,
    pub url_mode: UrlHexMode,
    pub url_output: String,
    pub url_error: Option<String>,
    pub url_query_params: Vec<(String, String)>,
    pub hex_dump: String,
    pub url_out_scroll: usize,

    // Hash tool
    pub hash_input: TextBox,
    pub hash_verify: TextBox,
    pub hash_uppercase: bool,
    pub hashes: HashBundle,

    // UUID tool
    pub rng: Rng256,
    pub uuid_entropy_source: &'static str,
    pub uuids: Vec<[u8; 16]>,
    pub uuid_selected: usize,
    pub uuid_hyphens: bool,
    pub uuid_uppercase: bool,
    pub uuid_braces: bool,

    // Regex tool
    pub regex_pattern: TextBox,
    pub regex_text: TextBox,
    pub regex_flags: RegexFlags,
    pub regex_matches: Vec<RegexMatch>,
    pub regex_error: Option<String>,
    pub regex_out_scroll: usize,

    // JWT tool
    pub jwt_input: TextBox,
    pub jwt_decoded: Result<JwtDecoded, String>,
    pub jwt_out_scroll: usize,

    // Time tool
    pub time_input: TextBox,
    pub time_ref_epoch: i64,
    pub time_report: Result<TimeReport, String>,

    // Bounded Semantic Log v1
    pub sem_log: SemanticLogger,
    pub clock_ms: u64,
}

impl DevKitState {
    pub fn new(seed: [u8; 32], entropy_source: &'static str, rtc_epoch: Option<i64>) -> Self {
        let ref_epoch = rtc_epoch.unwrap_or(DEFAULT_REF_EPOCH);
        let mut rng = Rng256::from_seed(seed);
        let mut uuids = Vec::with_capacity(5);
        for _ in 0..5 {
            uuids.push(rng.next_uuid_v4_bytes());
        }

        let jwt0 = make_sample_jwt(
            r#"{"alg":"HS256","typ":"JWT","kid":"fmos-dev-2026"}"#,
            r#"{"sub":"usr_dev_01","name":"FreeModOS Dev","iss":"auth.freemodos.local","role":"maintainer","scopes":["apps:build","apps:sign"],"iat":1798158300,"exp":1829694300}"#,
            "freemodos-demo-secret",
        );

        let initial_time = format!("{ref_epoch}");
        let initial_hashes = HashBundle::compute(HASH_PRESET_0.as_bytes(), false);

        let mut st = Self {
            tool: Tool::Json,
            focus: FocusField::PrimaryInput,
            status_msg: String::from("Ready — DevKit Toolbox v0.2.1 (Alt+1..8 tools)"),
            status_is_error: false,
            dirty_persist: false,
            saved_once: false,

            json_input: TextBox::new(JSON_PRESET_0, true),
            json_mode: JsonMode::Pretty2,
            json_sort_keys: false,
            json_output: String::new(),
            json_error: None,
            json_stats: None,
            json_out_scroll: 0,

            b64_input: TextBox::new(B64_PRESET_0, true),
            b64_encode_mode: true,
            b64_url_safe: false,
            b64_output: String::new(),
            b64_error: None,
            b64_out_scroll: 0,

            url_input: TextBox::new_at_start(URL_PRESET_0, true),
            url_mode: UrlHexMode::UrlEncode,
            url_output: String::new(),
            url_error: None,
            url_query_params: Vec::new(),
            hex_dump: String::new(),
            url_out_scroll: 0,

            hash_input: TextBox::new(HASH_PRESET_0, true),
            hash_verify: TextBox::new("", false),
            hash_uppercase: false,
            hashes: initial_hashes,

            rng,
            uuid_entropy_source: entropy_source,
            uuids,
            uuid_selected: 0,
            uuid_hyphens: true,
            uuid_uppercase: false,
            uuid_braces: false,

            regex_pattern: TextBox::new(REGEX_PAT_0, false),
            regex_text: TextBox::new(REGEX_TXT_0, true),
            regex_flags: RegexFlags::default(),
            regex_matches: Vec::new(),
            regex_error: None,
            regex_out_scroll: 0,

            jwt_input: TextBox::new(&jwt0, true),
            jwt_decoded: Err(String::new()),
            jwt_out_scroll: 0,

            time_input: TextBox::new(&initial_time, false),
            time_ref_epoch: ref_epoch,
            time_report: Err(String::new()),

            sem_log: SemanticLogger::new("devkit"),
            clock_ms: 0,
        };
        st.recompute_all();
        st
    }

    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.clock_ms = ts_ms;
    }

    pub fn scroll_output(&mut self, delta_lines: i32) -> bool {
        let (scroll_ref, max_lines) = match self.tool {
            Tool::Json => (
                &mut self.json_out_scroll,
                self.json_output.lines().count().saturating_sub(8),
            ),
            Tool::Base64 => (
                &mut self.b64_out_scroll,
                (self.b64_output.len() / 68).saturating_sub(4),
            ),
            Tool::UrlHex => (
                &mut self.url_out_scroll,
                self.hex_dump.lines().count().saturating_sub(3),
            ),
            Tool::Regex => (
                &mut self.regex_out_scroll,
                self.regex_matches.len().saturating_sub(REGEX_VISIBLE_MATCH_ROWS),
            ),
            Tool::Jwt => (
                &mut self.jwt_out_scroll,
                self.jwt_decoded
                    .as_ref()
                    .map(|j| j.payload_pretty.lines().count().saturating_sub(10))
                    .unwrap_or(0),
            ),
            _ => return false,
        };
        if delta_lines < 0 {
            *scroll_ref = scroll_ref.saturating_sub((-delta_lines) as usize);
        } else {
            *scroll_ref = (*scroll_ref + delta_lines as usize).min(max_lines);
        }
        true
    }

    pub fn set_output_scroll(&mut self, pos: usize) -> bool {
        let (scroll_ref, max_lines) = match self.tool {
            Tool::Json => (
                &mut self.json_out_scroll,
                self.json_output.lines().count().saturating_sub(8),
            ),
            Tool::Base64 => (
                &mut self.b64_out_scroll,
                (self.b64_output.len() / 68).saturating_sub(4),
            ),
            Tool::UrlHex => (
                &mut self.url_out_scroll,
                self.hex_dump.lines().count().saturating_sub(3),
            ),
            Tool::Regex => (
                &mut self.regex_out_scroll,
                self.regex_matches.len().saturating_sub(REGEX_VISIBLE_MATCH_ROWS),
            ),
            Tool::Jwt => (
                &mut self.jwt_out_scroll,
                self.jwt_decoded
                    .as_ref()
                    .map(|j| j.payload_pretty.lines().count().saturating_sub(10))
                    .unwrap_or(0),
            ),
            _ => return false,
        };
        *scroll_ref = pos.min(max_lines);
        true
    }

    pub fn recompute_all(&mut self) {
        self.recompute_json();
        self.recompute_b64();
        self.recompute_url_hex();
        self.recompute_hash();
        self.recompute_regex();
        self.recompute_jwt();
        self.recompute_time();
    }

    pub fn recompute_active(&mut self) {
        match self.tool {
            Tool::Json => self.recompute_json(),
            Tool::Base64 => self.recompute_b64(),
            Tool::UrlHex => self.recompute_url_hex(),
            Tool::Hash => self.recompute_hash(),
            Tool::Uuid => {}
            Tool::Regex => self.recompute_regex(),
            Tool::Jwt => self.recompute_jwt(),
            Tool::Time => self.recompute_time(),
        }
    }

    pub fn recompute_json(&mut self) {
        if self.json_input.text.trim().is_empty() {
            self.json_output.clear();
            self.json_error = Some(String::from("Enter or paste JSON above"));
            self.json_stats = None;
            return;
        }
        match parse_json(&self.json_input.text) {
            Ok(mut val) => {
                if self.json_sort_keys {
                    sort_json_keys(&mut val);
                }
                let indent = match self.json_mode {
                    JsonMode::Pretty2 => Some(2),
                    JsonMode::Pretty4 => Some(4),
                    JsonMode::Minify => None,
                };
                self.json_stats = Some(json_stats(&val));
                self.json_output = format_json(&val, indent);
                self.json_error = None;
                self.json_out_scroll = 0;
            }
            Err(e) => {
                self.json_error = Some(format!("Line {}, Col {}: {}", e.line, e.col, e.message));
                self.json_stats = None;
                self.json_output.clear();
            }
        }
    }

    pub fn recompute_b64(&mut self) {
        if self.b64_encode_mode {
            let pad = !self.b64_url_safe;
            self.b64_output = base64_encode(self.b64_input.text.as_bytes(), self.b64_url_safe, pad);
            self.b64_error = None;
        } else {
            match base64_decode(&self.b64_input.text) {
                Ok(bytes) => {
                    match core::str::from_utf8(&bytes) {
                        Ok(s) => self.b64_output = String::from(s),
                        Err(_) => {
                            self.b64_output = format!(
                                "[Binary: {} bytes]\n{}",
                                bytes.len(),
                                format_hex_dump(&bytes, false)
                            );
                        }
                    }
                    self.b64_error = None;
                }
                Err(e) => {
                    self.b64_error = Some(e);
                    self.b64_output.clear();
                }
            }
        }
        self.b64_out_scroll = 0;
    }

    pub fn recompute_url_hex(&mut self) {
        match self.url_mode {
            UrlHexMode::UrlEncode => {
                self.url_output = url_encode(&self.url_input.text);
                self.url_error = None;
                self.url_query_params = parse_url_query_params(&self.url_input.text);
                self.hex_dump = format_hex_dump(self.url_input.text.as_bytes(), false);
            }
            UrlHexMode::UrlDecode => match url_decode(&self.url_input.text) {
                Ok(decoded) => {
                    self.url_query_params = parse_url_query_params(&decoded);
                    self.hex_dump = format_hex_dump(decoded.as_bytes(), false);
                    self.url_output = decoded;
                    self.url_error = None;
                }
                Err(e) => {
                    self.url_error = Some(e);
                    self.url_output.clear();
                    self.url_query_params.clear();
                }
            },
            UrlHexMode::HexEncode => {
                let raw = self.url_input.text.as_bytes();
                self.url_output = bytes_to_hex_spaced(raw, true);
                self.hex_dump = format_hex_dump(raw, true);
                self.url_error = None;
                self.url_query_params.clear();
            }
            UrlHexMode::HexDecode => match hex_decode(&self.url_input.text) {
                Ok(bytes) => {
                    self.hex_dump = format_hex_dump(&bytes, true);
                    self.url_output = String::from_utf8_lossy(&bytes).into_owned();
                    self.url_error = None;
                    self.url_query_params.clear();
                }
                Err(e) => {
                    self.url_error = Some(e);
                    self.url_output.clear();
                    self.hex_dump.clear();
                }
            },
        }
        self.url_out_scroll = 0;
    }

    pub fn recompute_hash(&mut self) {
        self.hashes = HashBundle::compute(self.hash_input.text.as_bytes(), self.hash_uppercase);
    }

    pub fn recompute_regex(&mut self) {
        if self.regex_pattern.text.is_empty() {
            self.regex_matches.clear();
            self.regex_error = Some(String::from("Enter a regex pattern"));
            return;
        }
        match CompiledRegex::compile(&self.regex_pattern.text, self.regex_flags) {
            Ok(re) => {
                self.regex_matches = re.find_all(&self.regex_text.text);
                self.regex_error = None;
                self.regex_out_scroll = 0;
            }
            Err(e) => {
                self.regex_matches.clear();
                self.regex_error = Some(e);
            }
        }
    }

    pub fn recompute_jwt(&mut self) {
        self.jwt_decoded = decode_jwt(&self.jwt_input.text);
        self.jwt_out_scroll = 0;
    }

    pub fn recompute_time(&mut self) {
        self.time_report = parse_timestamp_input(&self.time_input.text, self.time_ref_epoch);
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_msg = msg.into();
        self.status_is_error = is_error;
    }

    pub fn switch_tool(&mut self, tool: Tool) {
        if self.tool != tool {
            self.tool = tool;
            self.focus = match tool {
                Tool::Uuid => FocusField::None,
                _ => FocusField::PrimaryInput,
            };
            self.dirty_persist = true;
            self.set_status(format!("Switched to {}", tool.nav_title()), false);
        }
    }

    pub fn active_textbox_mut(&mut self) -> Option<&mut TextBox> {
        match (self.tool, self.focus) {
            (Tool::Json, FocusField::PrimaryInput) => Some(&mut self.json_input),
            (Tool::Base64, FocusField::PrimaryInput) => Some(&mut self.b64_input),
            (Tool::UrlHex, FocusField::PrimaryInput) => Some(&mut self.url_input),
            (Tool::Hash, FocusField::PrimaryInput) => Some(&mut self.hash_input),
            (Tool::Hash, FocusField::SecondaryInput) => Some(&mut self.hash_verify),
            (Tool::Regex, FocusField::PrimaryInput) => Some(&mut self.regex_pattern),
            (Tool::Regex, FocusField::SecondaryInput) => Some(&mut self.regex_text),
            (Tool::Jwt, FocusField::PrimaryInput) => Some(&mut self.jwt_input),
            (Tool::Time, FocusField::PrimaryInput) => Some(&mut self.time_input),
            _ => None,
        }
    }

    pub fn active_textbox(&self) -> Option<&TextBox> {
        match (self.tool, self.focus) {
            (Tool::Json, FocusField::PrimaryInput) => Some(&self.json_input),
            (Tool::Base64, FocusField::PrimaryInput) => Some(&self.b64_input),
            (Tool::UrlHex, FocusField::PrimaryInput) => Some(&self.url_input),
            (Tool::Hash, FocusField::PrimaryInput) => Some(&self.hash_input),
            (Tool::Hash, FocusField::SecondaryInput) => Some(&self.hash_verify),
            (Tool::Regex, FocusField::PrimaryInput) => Some(&self.regex_pattern),
            (Tool::Regex, FocusField::SecondaryInput) => Some(&self.regex_text),
            (Tool::Jwt, FocusField::PrimaryInput) => Some(&self.jwt_input),
            (Tool::Time, FocusField::PrimaryInput) => Some(&self.time_input),
            _ => None,
        }
    }

    pub fn primary_or_active_textbox_mut(&mut self) -> Option<&mut TextBox> {
        if self.focus == FocusField::None && self.tool != Tool::Uuid {
            self.focus = FocusField::PrimaryInput;
        }
        self.active_textbox_mut()
    }

    pub fn focus_search_or_primary(&mut self) -> bool {
        match self.tool {
            Tool::Hash => {
                self.focus = FocusField::SecondaryInput;
                self.set_status("Focused checksum verify box (Ctrl+F)", false);
                true
            }
            Tool::Regex => {
                self.focus = FocusField::PrimaryInput;
                self.set_status("Focused regex pattern (Ctrl+F)", false);
                true
            }
            Tool::Uuid => false,
            _ => {
                self.focus = FocusField::PrimaryInput;
                self.set_status(format!("Focused {} input (Ctrl+F)", self.tool.nav_title()), false);
                true
            }
        }
    }

    pub fn cycle_focus(&mut self) {
        self.focus = match (self.tool, self.focus) {
            (Tool::Hash, FocusField::PrimaryInput) => {
                self.set_status("Focused: Verify Expected Digest", false);
                FocusField::SecondaryInput
            }
            (Tool::Hash, _) => {
                self.set_status("Focused: Message to Hash", false);
                FocusField::PrimaryInput
            }
            (Tool::Regex, FocusField::PrimaryInput) => {
                self.set_status("Focused: Regex Test String", false);
                FocusField::SecondaryInput
            }
            (Tool::Regex, _) => {
                self.set_status("Focused: Regex Pattern", false);
                FocusField::PrimaryInput
            }
            (Tool::Uuid, _) => FocusField::None,
            _ => {
                self.set_status(format!("Focused: {} input", self.tool.nav_title()), false);
                FocusField::PrimaryInput
            }
        };
    }

    pub fn status_right_info(&self) -> String {
        let save_tag = if self.dirty_persist { "Modified" } else { "Saved" };
        if let Some(tb) = self.active_textbox() {
            let (ln, c) = tb.cursor_line_col();
            format!("Ln {}, Col {}  |  {} B  |  {save_tag}", ln + 1, c + 1, tb.text.len())
        } else {
            format!("{} items  |  {save_tag}", self.uuids.len())
        }
    }

    pub fn toolbar_buttons(&self) -> Vec<ToolbarButton> {
        let mut left: Vec<(&'static str, ToolbarAction, bool, bool)> = Vec::new();
        let mut right: Vec<(&'static str, ToolbarAction, bool, bool)> = Vec::new();

        match self.tool {
            Tool::Json => {
                left.push(("Pretty 2", ToolbarAction::JsonPretty2, self.json_mode == JsonMode::Pretty2, true));
                left.push(("Pretty 4", ToolbarAction::JsonPretty4, self.json_mode == JsonMode::Pretty4, false));
                left.push(("Minify", ToolbarAction::JsonMinify, self.json_mode == JsonMode::Minify, false));
                left.push((if self.json_sort_keys { "Sort:ON" } else { "Sort" }, ToolbarAction::JsonSortKeys, self.json_sort_keys, false));
                right.push(("Swap", ToolbarAction::SwapIO, false, false));
                right.push(("Paste", ToolbarAction::Paste, false, false));
                right.push(("Copy", ToolbarAction::CopyOut, false, true));
                right.push(("Clear", ToolbarAction::Clear, false, false));
            }
            Tool::Base64 => {
                left.push(("Encode", ToolbarAction::B64Encode, self.b64_encode_mode, true));
                left.push(("Decode", ToolbarAction::B64Decode, !self.b64_encode_mode, false));
                left.push((if self.b64_url_safe { "URL-Safe:ON" } else { "URL-Safe" }, ToolbarAction::B64ToggleUrlSafe, self.b64_url_safe, false));
                right.push(("Swap", ToolbarAction::SwapIO, false, false));
                right.push(("Paste", ToolbarAction::Paste, false, false));
                right.push(("Copy", ToolbarAction::CopyOut, false, true));
                right.push(("Clear", ToolbarAction::Clear, false, false));
            }
            Tool::UrlHex => {
                left.push(("URL Enc", ToolbarAction::UrlEnc, self.url_mode == UrlHexMode::UrlEncode, true));
                left.push(("URL Dec", ToolbarAction::UrlDec, self.url_mode == UrlHexMode::UrlDecode, false));
                left.push(("Hex Enc", ToolbarAction::HexEnc, self.url_mode == UrlHexMode::HexEncode, false));
                left.push(("Hex Dec", ToolbarAction::HexDec, self.url_mode == UrlHexMode::HexDecode, false));
                right.push(("Swap", ToolbarAction::SwapIO, false, false));
                right.push(("Paste", ToolbarAction::Paste, false, false));
                right.push(("Copy", ToolbarAction::CopyOut, false, true));
                right.push(("Clear", ToolbarAction::Clear, false, false));
            }
            Tool::Hash => {
                left.push((if self.hash_uppercase { "HEX:UPPER" } else { "hex:lower" }, ToolbarAction::HashToggleCase, self.hash_uppercase, false));
                left.push(("Copy SHA-256", ToolbarAction::HashCopySha256, false, true));
                left.push(("Copy All", ToolbarAction::HashCopyAll, false, false));
                right.push(("Paste", ToolbarAction::Paste, false, false));
                right.push(("Clear", ToolbarAction::Clear, false, false));
            }
            Tool::Uuid => {
                left.push(("Gen +1", ToolbarAction::UuidGen1, false, true));
                left.push(("Gen 5", ToolbarAction::UuidGen5, false, true));
                left.push((if self.uuid_hyphens { "Hyphen:ON" } else { "Hyphen" }, ToolbarAction::UuidToggleHyphens, self.uuid_hyphens, false));
                left.push((if self.uuid_uppercase { "UPPER" } else { "lower" }, ToolbarAction::UuidToggleUpper, self.uuid_uppercase, false));
                left.push((if self.uuid_braces { "{Braces}" } else { "Braces" }, ToolbarAction::UuidToggleBraces, self.uuid_braces, false));
                right.push(("Copy Sel", ToolbarAction::UuidCopySelected, false, false));
                right.push(("Copy All", ToolbarAction::UuidCopyAll, false, false));
            }
            Tool::Regex => {
                left.push((if self.regex_flags.ignore_case { "/i ON" } else { "/i" }, ToolbarAction::RegexToggleI, self.regex_flags.ignore_case, false));
                left.push((if self.regex_flags.multiline { "/m ON" } else { "/m" }, ToolbarAction::RegexToggleM, self.regex_flags.multiline, false));
                left.push((if self.regex_flags.global { "/g ON" } else { "/g" }, ToolbarAction::RegexToggleG, self.regex_flags.global, false));
                right.push(("Paste", ToolbarAction::Paste, false, false));
                right.push(("Copy Hits", ToolbarAction::RegexCopyMatches, false, true));
                right.push(("Clear", ToolbarAction::Clear, false, false));
            }
            Tool::Jwt => {
                left.push(("Copy Payload", ToolbarAction::JwtCopyPayload, false, true));
                left.push(("Copy Header", ToolbarAction::JwtCopyHeader, false, false));
                right.push(("Paste", ToolbarAction::Paste, false, false));
                right.push(("Clear", ToolbarAction::Clear, false, false));
            }
            Tool::Time => {
                left.push(("Now (RTC)", ToolbarAction::TimeNow, false, true));
                left.push(("+1 Hour", ToolbarAction::TimePlusHour, false, false));
                left.push(("+1 Day", ToolbarAction::TimePlusDay, false, false));
                left.push(("Epoch 0", ToolbarAction::TimeEpochZero, false, false));
                right.push(("Paste", ToolbarAction::Paste, false, false));
                right.push(("Copy ISO", ToolbarAction::TimeCopyIso, false, false));
                right.push(("Copy Unix", ToolbarAction::TimeCopyUnix, false, true));
            }
        }

        let btn_w = |lbl: &str| ((lbl.len() as i32) * 7 + 18).max(48);
        let mut out = Vec::with_capacity(left.len() + right.len());
        let mut lx = 184;
        for (label, action, active, primary) in left {
            let w = btn_w(label);
            out.push(ToolbarButton {
                rect: Rect::from_xywh(lx, 84, w, 30),
                label,
                action,
                active,
                primary,
            });
            lx += w + 6;
        }
        let mut rx = 807;
        for (label, action, active, primary) in right.into_iter().rev() {
            let w = btn_w(label);
            rx -= w;
            out.push(ToolbarButton {
                rect: Rect::from_xywh(rx, 84, w, 30),
                label,
                action,
                active,
                primary,
            });
            rx -= 6;
        }
        out
    }

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        for t in Tool::ALL {
            if Layout::nav_rect(t).contains_point(x, y) {
                return Some(HitTarget::Nav(t));
            }
        }
        for i in 0..3 {
            if Layout::preset_rect(i).contains_point(x, y) {
                return Some(HitTarget::Preset(i));
            }
        }
        for btn in self.toolbar_buttons() {
            if btn.rect.contains_point(x, y) {
                return Some(HitTarget::Toolbar(btn.action));
            }
        }
        match self.tool {
            Tool::Json => {
                if Layout::json_input_rect().contains_point(x, y) {
                    return Some(HitTarget::PrimaryBox);
                }
                if Layout::json_output_rect().contains_point(x, y) {
                    return Some(HitTarget::OutputPane);
                }
            }
            Tool::Base64 => {
                if Layout::b64_input_rect().contains_point(x, y) {
                    return Some(HitTarget::PrimaryBox);
                }
                if Layout::b64_output_rect().contains_point(x, y) {
                    return Some(HitTarget::OutputPane);
                }
            }
            Tool::UrlHex => {
                if Layout::url_input_rect().contains_point(x, y) {
                    return Some(HitTarget::PrimaryBox);
                }
                if Layout::url_output_rect().contains_point(x, y)
                    || Layout::url_inspector_rect().contains_point(x, y)
                {
                    return Some(HitTarget::OutputPane);
                }
            }
            Tool::Hash => {
                if Layout::hash_input_rect().contains_point(x, y) {
                    return Some(HitTarget::PrimaryBox);
                }
                if Layout::hash_verify_input_rect().contains_point(x, y) {
                    return Some(HitTarget::SecondaryBox);
                }
                for i in 0..6 {
                    if Layout::hash_row_rect(i).contains_point(x, y) {
                        return Some(HitTarget::HashRow(i));
                    }
                }
            }
            Tool::Uuid => {
                let count = self.uuids.len().min(10);
                for i in 0..count {
                    if Layout::uuid_row_rect(i).contains_point(x, y) {
                        return Some(HitTarget::UuidRow(i));
                    }
                }
            }
            Tool::Regex => {
                if Layout::regex_pattern_rect().contains_point(x, y) {
                    return Some(HitTarget::PrimaryBox);
                }
                if Layout::regex_text_rect().contains_point(x, y) {
                    return Some(HitTarget::SecondaryBox);
                }
                if self.regex_error.is_none() && !self.regex_matches.is_empty() {
                    let vis = self
                        .regex_matches
                        .len()
                        .saturating_sub(self.regex_out_scroll)
                        .min(REGEX_VISIBLE_MATCH_ROWS);
                    for row in 0..vis {
                        if Layout::regex_match_row_rect(row).contains_point(x, y) {
                            return Some(HitTarget::RegexMatchRow(row));
                        }
                    }
                }
                if Layout::regex_matches_rect().contains_point(x, y) {
                    return Some(HitTarget::OutputPane);
                }
            }
            Tool::Jwt => {
                if Layout::jwt_input_rect().contains_point(x, y) {
                    return Some(HitTarget::PrimaryBox);
                }
                if Layout::jwt_header_rect().contains_point(x, y)
                    || Layout::jwt_payload_rect().contains_point(x, y)
                {
                    return Some(HitTarget::OutputPane);
                }
            }
            Tool::Time => {
                if Layout::time_input_rect().contains_point(x, y) {
                    return Some(HitTarget::PrimaryBox);
                }
                for i in 0..8 {
                    if Layout::time_card_rect(i).contains_point(x, y) {
                        return Some(HitTarget::TimeCard(i));
                    }
                }
            }
        }
        None
    }

    pub fn apply_preset(&mut self, idx: usize) {
        let label = self.tool.presets().get(idx).copied().unwrap_or("Sample");
        match self.tool {
            Tool::Json => {
                let s = match idx {
                    0 => JSON_PRESET_0,
                    1 => JSON_PRESET_1,
                    _ => JSON_PRESET_2,
                };
                self.json_input.set_text(s);
                self.recompute_json();
            }
            Tool::Base64 => match idx {
                0 => {
                    self.b64_encode_mode = true;
                    self.b64_input.set_text(B64_PRESET_0);
                    self.recompute_b64();
                }
                1 => {
                    self.b64_encode_mode = true;
                    self.b64_input.set_text(B64_PRESET_1);
                    self.recompute_b64();
                }
                _ => {
                    self.b64_encode_mode = false;
                    self.b64_input.set_text(B64_PRESET_2);
                    self.recompute_b64();
                }
            },
            Tool::UrlHex => match idx {
                0 => {
                    self.url_mode = UrlHexMode::UrlEncode;
                    self.url_input.set_text_at_start(URL_PRESET_0);
                    self.recompute_url_hex();
                }
                1 => {
                    self.url_mode = UrlHexMode::UrlDecode;
                    self.url_input.set_text_at_start(URL_PRESET_1);
                    self.recompute_url_hex();
                }
                _ => {
                    self.url_mode = UrlHexMode::HexEncode;
                    self.url_input.set_text_at_start(URL_PRESET_2);
                    self.recompute_url_hex();
                }
            },
            Tool::Hash => {
                let s = match idx {
                    0 => HASH_PRESET_0,
                    1 => HASH_PRESET_1,
                    _ => HASH_PRESET_2,
                };
                self.hash_input.set_text(s);
                self.recompute_hash();
            }
            Tool::Uuid => match idx {
                0 => self.generate_uuids(5),
                1 => self.generate_uuids(10),
                _ => {
                    self.uuids = vec![[0u8; 16]];
                    self.uuid_selected = 0;
                }
            },
            Tool::Regex => {
                let (pat, txt) = match idx {
                    0 => (REGEX_PAT_0, REGEX_TXT_0),
                    1 => (REGEX_PAT_1, REGEX_TXT_1),
                    _ => (REGEX_PAT_2, REGEX_TXT_2),
                };
                self.regex_pattern.set_text(pat);
                self.regex_text.set_text(txt);
                self.recompute_regex();
            }
            Tool::Jwt => {
                let tok = match idx {
                    0 => make_sample_jwt(
                        r#"{"alg":"HS256","typ":"JWT","kid":"fmos-dev-2026"}"#,
                        r#"{"sub":"usr_dev_01","name":"FreeModOS Dev","iss":"auth.freemodos.local","role":"maintainer","scopes":["apps:build","apps:sign"],"iat":1798158300,"exp":1829694300}"#,
                        "freemodos-demo-secret",
                    ),
                    1 => make_sample_jwt(
                        r#"{"alg":"EdDSA","typ":"JWT","kid":"store-ed25519-01"}"#,
                        r#"{"sub":"pkg_devkit","iss":"store.freemodos.com","aud":"desktop-client","cap":["home-files"],"iat":1798161900,"exp":1800753900}"#,
                        "store-demo-key",
                    ),
                    _ => make_sample_jwt(
                        r#"{"alg":"RS256","typ":"JWT"}"#,
                        r#"{"sub":"legacy_session","iss":"ci.freemodos.local","env":"staging","iat":1577836800,"exp":1577923200}"#,
                        "expired-demo-key",
                    ),
                };
                self.jwt_input.set_text(&tok);
                self.recompute_jwt();
            }
            Tool::Time => {
                let s = match idx {
                    0 => "2026-12-25T01:25:00Z",
                    1 => "946684800",
                    _ => "2147483647",
                };
                self.time_input.set_text(s);
                self.recompute_time();
            }
        }
        self.dirty_persist = true;
        self.set_status(format!("Loaded preset: {label}"), false);
    }

    pub fn generate_uuids(&mut self, count: usize) {
        let n = count.clamp(1, 10);
        self.uuids.clear();
        for _ in 0..n {
            self.uuids.push(self.rng.next_uuid_v4_bytes());
        }
        self.uuid_selected = 0;
        self.set_status(format!("Generated {n} RFC 4122 UUID v4 value(s)"), false);
    }

    pub fn add_one_uuid(&mut self) {
        let u = self.rng.next_uuid_v4_bytes();
        self.uuids.insert(0, u);
        if self.uuids.len() > 10 {
            self.uuids.truncate(10);
        }
        self.uuid_selected = 0;
        self.set_status("Generated new UUID v4", false);
    }

    pub fn formatted_uuid(&self, idx: usize) -> Option<String> {
        self.uuids
            .get(idx)
            .map(|u| format_uuid(u, self.uuid_hyphens, self.uuid_uppercase, self.uuid_braces))
    }

    pub fn primary_copy_text(&self) -> Option<String> {
        match self.tool {
            Tool::Json => (!self.json_output.is_empty()).then(|| self.json_output.clone()),
            Tool::Base64 => (!self.b64_output.is_empty()).then(|| self.b64_output.clone()),
            Tool::UrlHex => (!self.url_output.is_empty()).then(|| self.url_output.clone()),
            Tool::Hash => Some(self.hashes.sha256.clone()),
            Tool::Uuid => self.formatted_uuid(self.uuid_selected),
            Tool::Regex => {
                if self.regex_matches.is_empty() {
                    None
                } else {
                    let lines: Vec<String> = self
                        .regex_matches
                        .iter()
                        .map(|m| m.text.clone())
                        .collect();
                    Some(lines.join("\n"))
                }
            }
            Tool::Jwt => self.jwt_decoded.as_ref().ok().map(|j| j.payload_pretty.clone()),
            Tool::Time => self.time_report.as_ref().ok().map(|t| t.iso8601.clone()),
        }
    }

    pub fn time_card_value(&self, idx: usize) -> Option<(&'static str, String)> {
        let r = self.time_report.as_ref().ok()?;
        let (label, val) = match idx {
            0 => ("ISO-8601 (UTC)", r.iso8601.clone()),
            1 => ("RFC 2822", r.rfc2822.clone()),
            2 => ("Unix Seconds", format!("{}", r.unix_secs)),
            3 => ("Unix Milliseconds", format!("{}", r.unix_ms)),
            4 => ("Unix Hex", r.unix_hex.clone()),
            5 => ("Windows FILETIME", r.filetime.clone()),
            6 => ("Calendar Detail", r.calendar_detail.clone()),
            7 => ("Relative & Epoch Day", r.relative_detail.clone()),
            _ => return None,
        };
        Some((label, val))
    }

    /// Execute a toolbar action. Returns `Some(text)` when the caller should copy `text` to clipboard,
    /// or executes internal mutations directly. `paste_text` / `rtc_now` are provided by caller.
    pub fn perform_action(
        &mut self,
        action: ToolbarAction,
        paste_text: Option<&str>,
        rtc_now: Option<i64>,
    ) -> Option<String> {
        match action {
            ToolbarAction::JsonPretty2 => {
                self.json_mode = JsonMode::Pretty2;
                self.recompute_json();
                self.dirty_persist = true;
                self.set_status("JSON formatted (2-space indent)", false);
            }
            ToolbarAction::JsonPretty4 => {
                self.json_mode = JsonMode::Pretty4;
                self.recompute_json();
                self.dirty_persist = true;
                self.set_status("JSON formatted (4-space indent)", false);
            }
            ToolbarAction::JsonMinify => {
                self.json_mode = JsonMode::Minify;
                self.recompute_json();
                self.dirty_persist = true;
                self.set_status("JSON minified", false);
            }
            ToolbarAction::JsonSortKeys => {
                self.json_sort_keys = !self.json_sort_keys;
                self.recompute_json();
                self.dirty_persist = true;
                self.set_status(
                    if self.json_sort_keys {
                        "JSON key sorting enabled"
                    } else {
                        "JSON key sorting disabled"
                    },
                    false,
                );
            }
            ToolbarAction::B64Encode => {
                self.b64_encode_mode = true;
                self.recompute_b64();
                self.dirty_persist = true;
                self.set_status("Base64 mode: Encode", false);
            }
            ToolbarAction::B64Decode => {
                self.b64_encode_mode = false;
                self.recompute_b64();
                self.dirty_persist = true;
                self.set_status("Base64 mode: Decode", false);
            }
            ToolbarAction::B64ToggleUrlSafe => {
                self.b64_url_safe = !self.b64_url_safe;
                self.recompute_b64();
                self.dirty_persist = true;
                self.set_status(
                    if self.b64_url_safe {
                        "Base64 URL-safe alphabet (-_, no padding)"
                    } else {
                        "Base64 Standard alphabet (+/, padded)"
                    },
                    false,
                );
            }
            ToolbarAction::UrlEnc => {
                self.url_mode = UrlHexMode::UrlEncode;
                self.recompute_url_hex();
                self.dirty_persist = true;
                self.set_status("Mode: URL Percent Encode", false);
            }
            ToolbarAction::UrlDec => {
                self.url_mode = UrlHexMode::UrlDecode;
                self.recompute_url_hex();
                self.dirty_persist = true;
                self.set_status("Mode: URL Percent Decode", false);
            }
            ToolbarAction::HexEnc => {
                self.url_mode = UrlHexMode::HexEncode;
                self.recompute_url_hex();
                self.dirty_persist = true;
                self.set_status("Mode: UTF-8 Bytes -> Hex", false);
            }
            ToolbarAction::HexDec => {
                self.url_mode = UrlHexMode::HexDecode;
                self.recompute_url_hex();
                self.dirty_persist = true;
                self.set_status("Mode: Hex -> Bytes / UTF-8", false);
            }
            ToolbarAction::HashToggleCase => {
                self.hash_uppercase = !self.hash_uppercase;
                self.recompute_hash();
                self.dirty_persist = true;
                self.set_status(
                    if self.hash_uppercase { "Hash output: UPPERCASE" } else { "Hash output: lowercase" },
                    false,
                );
            }
            ToolbarAction::HashCopySha256 => {
                let s = self.hashes.sha256.clone();
                self.set_status("Copied SHA-256 digest to clipboard", false);
                return Some(s);
            }
            ToolbarAction::HashCopyAll => {
                let mut all = String::new();
                for (name, _, val) in self.hashes.rows() {
                    all.push_str(&format!("{name}: {val}\n"));
                }
                self.set_status("Copied all 6 hash digests to clipboard", false);
                return Some(all);
            }
            ToolbarAction::UuidGen1 => self.add_one_uuid(),
            ToolbarAction::UuidGen5 => self.generate_uuids(5),
            ToolbarAction::UuidToggleHyphens => {
                self.uuid_hyphens = !self.uuid_hyphens;
                self.dirty_persist = true;
                self.set_status(
                    if self.uuid_hyphens { "UUID hyphens: ON" } else { "UUID hyphens: OFF" },
                    false,
                );
            }
            ToolbarAction::UuidToggleUpper => {
                self.uuid_uppercase = !self.uuid_uppercase;
                self.dirty_persist = true;
                self.set_status(
                    if self.uuid_uppercase { "UUID case: UPPERCASE" } else { "UUID case: lowercase" },
                    false,
                );
            }
            ToolbarAction::UuidToggleBraces => {
                self.uuid_braces = !self.uuid_braces;
                self.dirty_persist = true;
                self.set_status(
                    if self.uuid_braces { "UUID braces: {ON}" } else { "UUID braces: OFF" },
                    false,
                );
            }
            ToolbarAction::UuidCopySelected => {
                if let Some(u) = self.formatted_uuid(self.uuid_selected) {
                    self.set_status(format!("Copied UUID {u}"), false);
                    return Some(u);
                }
                self.set_status("No UUID selected to copy", true);
            }
            ToolbarAction::UuidCopyAll => {
                let lines: Vec<String> = (0..self.uuids.len())
                    .filter_map(|i| self.formatted_uuid(i))
                    .collect();
                if !lines.is_empty() {
                    self.set_status(format!("Copied {} UUIDs to clipboard", lines.len()), false);
                    return Some(lines.join("\n"));
                }
                self.set_status("No UUIDs available to copy", true);
            }
            ToolbarAction::RegexToggleI => {
                self.regex_flags.ignore_case = !self.regex_flags.ignore_case;
                self.recompute_regex();
                self.dirty_persist = true;
                self.set_status(
                    if self.regex_flags.ignore_case {
                        "Regex /i (ignore case): ON"
                    } else {
                        "Regex /i (ignore case): OFF"
                    },
                    false,
                );
            }
            ToolbarAction::RegexToggleM => {
                self.regex_flags.multiline = !self.regex_flags.multiline;
                self.recompute_regex();
                self.dirty_persist = true;
                self.set_status(
                    if self.regex_flags.multiline {
                        "Regex /m (multiline ^/$): ON"
                    } else {
                        "Regex /m (multiline ^/$): OFF"
                    },
                    false,
                );
            }
            ToolbarAction::RegexToggleG => {
                self.regex_flags.global = !self.regex_flags.global;
                self.recompute_regex();
                self.dirty_persist = true;
                self.set_status(
                    if self.regex_flags.global {
                        "Regex /g (all matches): ON"
                    } else {
                        "Regex /g (first match only): OFF"
                    },
                    false,
                );
            }
            ToolbarAction::RegexCopyMatches => {
                if let Some(text) = self.primary_copy_text() {
                    self.set_status(
                        format!("Copied {} regex match(es)", self.regex_matches.len()),
                        false,
                    );
                    return Some(text);
                }
                self.set_status("No regex matches to copy", true);
            }
            ToolbarAction::JwtCopyPayload => {
                if let Ok(ref j) = self.jwt_decoded {
                    let s = j.payload_pretty.clone();
                    self.set_status("Copied decoded JWT payload JSON", false);
                    return Some(s);
                }
                self.set_status("No valid JWT payload to copy", true);
            }
            ToolbarAction::JwtCopyHeader => {
                if let Ok(ref j) = self.jwt_decoded {
                    let s = j.header_pretty.clone();
                    self.set_status("Copied decoded JWT header JSON", false);
                    return Some(s);
                }
                self.set_status("No valid JWT header to copy", true);
            }
            ToolbarAction::TimeNow => {
                let now = rtc_now.unwrap_or(self.time_ref_epoch);
                self.time_ref_epoch = now;
                self.time_input.set_text(&format!("{now}"));
                self.recompute_time();
                self.set_status(
                    format!("Loaded current RTC time ({})", format_iso8601(unix_to_civil(now))),
                    false,
                );
            }
            ToolbarAction::TimePlusHour => {
                let cur = self
                    .time_report
                    .as_ref()
                    .map(|r| r.unix_secs)
                    .unwrap_or(self.time_ref_epoch);
                let next = cur.saturating_add(3600);
                self.time_input.set_text(&format!("{next}"));
                self.recompute_time();
                self.set_status("Added +1 hour (+3600s)", false);
            }
            ToolbarAction::TimePlusDay => {
                let cur = self
                    .time_report
                    .as_ref()
                    .map(|r| r.unix_secs)
                    .unwrap_or(self.time_ref_epoch);
                let next = cur.saturating_add(86400);
                self.time_input.set_text(&format!("{next}"));
                self.recompute_time();
                self.set_status("Added +1 day (+86400s)", false);
            }
            ToolbarAction::TimeEpochZero => {
                self.time_input.set_text("0");
                self.recompute_time();
                self.set_status("Set Unix Epoch 0 (1970-01-01T00:00:00Z)", false);
            }
            ToolbarAction::TimeCopyIso => {
                if let Ok(ref r) = self.time_report {
                    let s = r.iso8601.clone();
                    self.set_status(format!("Copied {s}"), false);
                    return Some(s);
                }
                self.set_status("No valid timestamp to copy", true);
            }
            ToolbarAction::TimeCopyUnix => {
                if let Ok(ref r) = self.time_report {
                    let s = format!("{}", r.unix_secs);
                    self.set_status(format!("Copied Unix epoch {s}"), false);
                    return Some(s);
                }
                self.set_status("No valid timestamp to copy", true);
            }
            ToolbarAction::SwapIO => match self.tool {
                Tool::Json if !self.json_output.is_empty() => {
                    let out = self.json_output.clone();
                    self.json_input.set_text(&out);
                    self.recompute_json();
                    self.set_status("Moved formatted JSON to input", false);
                }
                Tool::Base64 if !self.b64_output.is_empty() => {
                    let out = self.b64_output.clone();
                    self.b64_encode_mode = !self.b64_encode_mode;
                    self.b64_input.set_text(&out);
                    self.recompute_b64();
                    self.set_status("Swapped Base64 input/output and flipped mode", false);
                }
                Tool::UrlHex if !self.url_output.is_empty() => {
                    let out = self.url_output.clone();
                    self.url_mode = match self.url_mode {
                        UrlHexMode::UrlEncode => UrlHexMode::UrlDecode,
                        UrlHexMode::UrlDecode => UrlHexMode::UrlEncode,
                        UrlHexMode::HexEncode => UrlHexMode::HexDecode,
                        UrlHexMode::HexDecode => UrlHexMode::HexEncode,
                    };
                    self.url_input.set_text_at_start(&out);
                    self.recompute_url_hex();
                    self.set_status("Swapped output to input and inverted codec", false);
                }
                _ => self.set_status("Nothing to swap", true),
            },
            ToolbarAction::Paste => {
                if let Some(txt) = paste_text {
                    if let Some(tb) = self.primary_or_active_textbox_mut() {
                        tb.set_text(txt);
                        self.recompute_active();
                        self.dirty_persist = true;
                        self.set_status(format!("Pasted {} byte(s) from clipboard", txt.len()), false);
                    }
                } else {
                    self.set_status("Clipboard is empty", true);
                }
            }
            ToolbarAction::CopyOut => {
                if let Some(out) = self.primary_copy_text() {
                    self.set_status(format!("Copied {} byte(s) to clipboard", out.len()), false);
                    return Some(out);
                }
                self.set_status("No output available to copy", true);
            }
            ToolbarAction::Clear => {
                if let Some(tb) = self.primary_or_active_textbox_mut() {
                    tb.clear();
                    self.recompute_active();
                    self.dirty_persist = true;
                    self.set_status("Cleared input", false);
                }
            }
        }
        None
    }

    pub fn scroll_at(&mut self, x: i32, y: i32, delta_lines: i32) -> bool {
        match self.hit_test(x, y) {
            Some(HitTarget::PrimaryBox) => {
                let vis = match self.tool {
                    Tool::Json => 7,
                    Tool::Base64 => 8,
                    Tool::UrlHex => 6,
                    Tool::Hash => 5,
                    Tool::Jwt => 4,
                    _ => 1,
                };
                match self.tool {
                    Tool::Json => self.json_input.scroll(delta_lines, vis),
                    Tool::Base64 => self.b64_input.scroll(delta_lines, vis),
                    Tool::UrlHex => self.url_input.scroll(delta_lines, vis),
                    Tool::Hash => self.hash_input.scroll(delta_lines, vis),
                    Tool::Jwt => self.jwt_input.scroll(delta_lines, vis),
                    _ => return false,
                }
                true
            }
            Some(HitTarget::SecondaryBox) if self.tool == Tool::Regex => {
                self.regex_text.scroll(delta_lines, 7);
                true
            }
            Some(HitTarget::OutputPane | HitTarget::RegexMatchRow(_)) => {
                let scroll_ref = match self.tool {
                    Tool::Json => &mut self.json_out_scroll,
                    Tool::Base64 => &mut self.b64_out_scroll,
                    Tool::UrlHex => &mut self.url_out_scroll,
                    Tool::Regex => &mut self.regex_out_scroll,
                    Tool::Jwt => &mut self.jwt_out_scroll,
                    _ => return false,
                };
                let max_lines = match self.tool {
                    Tool::Json => self.json_output.lines().count().saturating_sub(8),
                    Tool::Base64 => (self.b64_output.len() / 68).saturating_sub(4),
                    Tool::UrlHex => self.hex_dump.lines().count().saturating_sub(3),
                    Tool::Regex => self.regex_matches.len().saturating_sub(7),
                    Tool::Jwt => self
                        .jwt_decoded
                        .as_ref()
                        .map(|j| j.payload_pretty.lines().count().saturating_sub(10))
                        .unwrap_or(0),
                    _ => 0,
                };
                if delta_lines < 0 {
                    *scroll_ref = scroll_ref.saturating_sub((-delta_lines) as usize);
                } else {
                    *scroll_ref = (*scroll_ref + delta_lines as usize).min(max_lines);
                }
                true
            }
            _ => false,
        }
    }

    pub fn uuid_inspector_summary(&self) -> String {
        let Some(bytes) = self.uuids.get(self.uuid_selected) else {
            return String::from("No UUID selected");
        };
        let (ver, var, seq) = describe_uuid(bytes);
        format!(
            "Version {ver} | Variant: {var} | ClockSeq: 0x{seq:04X} | Source: {}",
            self.uuid_entropy_source
        )
    }

    // -----------------------------------------------------------------------
    // Persistence Serialization (/home/.appdata/devkit/state.txt)
    // -----------------------------------------------------------------------

    pub fn serialize_state(&self) -> String {
        let mut out = String::new();
        out.push_str("version=1\n");
        out.push_str(&format!("tool={}\n", self.tool.index()));
        out.push_str(&format!(
            "json_mode={}\n",
            match self.json_mode {
                JsonMode::Pretty2 => 0,
                JsonMode::Pretty4 => 1,
                JsonMode::Minify => 2,
            }
        ));
        out.push_str(&format!("json_sort={}\n", self.json_sort_keys as u8));
        out.push_str(&format!("b64_enc={}\n", self.b64_encode_mode as u8));
        out.push_str(&format!("b64_url={}\n", self.b64_url_safe as u8));
        out.push_str(&format!(
            "url_mode={}\n",
            match self.url_mode {
                UrlHexMode::UrlEncode => 0,
                UrlHexMode::UrlDecode => 1,
                UrlHexMode::HexEncode => 2,
                UrlHexMode::HexDecode => 3,
            }
        ));
        out.push_str(&format!("hash_upper={}\n", self.hash_uppercase as u8));
        out.push_str(&format!("uuid_hyphens={}\n", self.uuid_hyphens as u8));
        out.push_str(&format!("uuid_upper={}\n", self.uuid_uppercase as u8));
        out.push_str(&format!("uuid_braces={}\n", self.uuid_braces as u8));
        out.push_str(&format!(
            "regex_flags={}{}{}\n",
            if self.regex_flags.ignore_case { "i" } else { "" },
            if self.regex_flags.multiline { "m" } else { "" },
            if self.regex_flags.global { "g" } else { "" },
        ));

        // Store bounded inputs as Base64 so newlines / arbitrary bytes survive cleanly.
        let encode_field = |s: &str| {
            let cap = s.len().min(4096);
            let mut end = cap;
            while end > 0 && !s.is_char_boundary(end) {
                end -= 1;
            }
            base64_encode(s[..end].as_bytes(), true, false)
        };
        out.push_str(&format!("json_in={}\n", encode_field(&self.json_input.text)));
        out.push_str(&format!("b64_in={}\n", encode_field(&self.b64_input.text)));
        out.push_str(&format!("url_in={}\n", encode_field(&self.url_input.text)));
        out.push_str(&format!("hash_in={}\n", encode_field(&self.hash_input.text)));
        out.push_str(&format!("regex_pat={}\n", encode_field(&self.regex_pattern.text)));
        out.push_str(&format!("regex_txt={}\n", encode_field(&self.regex_text.text)));
        out.push_str(&format!("jwt_in={}\n", encode_field(&self.jwt_input.text)));
        out.push_str(&format!("time_in={}\n", encode_field(&self.time_input.text)));
        out
    }

    pub fn deserialize_state(&mut self, data: &str) -> bool {
        let mut parsed_any = false;
        let decode_field = |val: &str| -> Option<String> {
            let bytes = base64_decode(val).ok()?;
            String::from_utf8(bytes).ok()
        };
        for line in data.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "tool" => {
                    if let Ok(i) = v.trim().parse::<usize>() {
                        if let Some(t) = Tool::from_index(i) {
                            self.tool = t;
                            parsed_any = true;
                        }
                    }
                }
                "json_mode" => {
                    self.json_mode = match v.trim() {
                        "1" => JsonMode::Pretty4,
                        "2" => JsonMode::Minify,
                        _ => JsonMode::Pretty2,
                    };
                }
                "json_sort" => self.json_sort_keys = v.trim() == "1",
                "b64_enc" => self.b64_encode_mode = v.trim() != "0",
                "b64_url" => self.b64_url_safe = v.trim() == "1",
                "url_mode" => {
                    self.url_mode = match v.trim() {
                        "1" => UrlHexMode::UrlDecode,
                        "2" => UrlHexMode::HexEncode,
                        "3" => UrlHexMode::HexDecode,
                        _ => UrlHexMode::UrlEncode,
                    };
                }
                "hash_upper" => self.hash_uppercase = v.trim() == "1",
                "uuid_hyphens" => self.uuid_hyphens = v.trim() != "0",
                "uuid_upper" => self.uuid_uppercase = v.trim() == "1",
                "uuid_braces" => self.uuid_braces = v.trim() == "1",
                "regex_flags" => {
                    self.regex_flags.ignore_case = v.contains('i');
                    self.regex_flags.multiline = v.contains('m');
                    self.regex_flags.global = v.contains('g');
                }
                "json_in" => {
                    if let Some(s) = decode_field(v.trim()) {
                        self.json_input.set_text(&s);
                        parsed_any = true;
                    }
                }
                "b64_in" => {
                    if let Some(s) = decode_field(v.trim()) {
                        self.b64_input.set_text(&s);
                    }
                }
                "url_in" => {
                    if let Some(s) = decode_field(v.trim()) {
                        self.url_input.set_text_at_start(&s);
                    }
                }
                "hash_in" => {
                    if let Some(s) = decode_field(v.trim()) {
                        self.hash_input.set_text(&s);
                    }
                }
                "regex_pat" => {
                    if let Some(s) = decode_field(v.trim()) {
                        self.regex_pattern.set_text(&s);
                    }
                }
                "regex_txt" => {
                    if let Some(s) = decode_field(v.trim()) {
                        self.regex_text.set_text(&s);
                    }
                }
                "jwt_in" => {
                    if let Some(s) = decode_field(v.trim()) {
                        self.jwt_input.set_text(&s);
                    }
                }
                "time_in" => {
                    if let Some(s) = decode_field(v.trim()) {
                        self.time_input.set_text(&s);
                    }
                }
                _ => {}
            }
        }
        if parsed_any {
            self.focus = if self.tool == Tool::Uuid {
                FocusField::None
            } else {
                FocusField::PrimaryInput
            };
            self.recompute_all();
            self.dirty_persist = false;
            self.saved_once = true;
        }
        parsed_any
    }
}

pub fn startup_self_check() -> bool {
    let sha_ok = crate::crypto::bytes_to_hex(&sha256(b"abc"), false)
        == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let crc_ok = crate::crypto::crc32(b"123456789") == 0xCBF4_3926;
    let b64_ok = base64_decode(&base64_encode(b"devkit", false, true))
        .map(|b| b == b"devkit")
        .unwrap_or(false);
    let json_ok = parse_json(JSON_PRESET_0).is_ok();
    sha_ok && crc_ok && b64_ok && json_ok
}

pub fn civil_to_epoch_opt(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Option<i64> {
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(civil_to_unix(CivilDateTime {
        year: year as i32,
        month,
        day,
        hour: hour.min(23),
        minute: minute.min(59),
        second: second.min(59),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{adler32, bytes_to_hex, crc32, fnv1a_32, fnv1a_64, sha1};
    use crate::json::tokenize_json_line;

    #[test]
    fn test_sha256_sha1_crc32_fnv_adler_nist_vectors() {
        // Official NIST FIPS 180-4 SHA-256 test vectors
        assert_eq!(
            bytes_to_hex(&sha256(b""), false),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            bytes_to_hex(&sha256(b"abc"), false),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            bytes_to_hex(
                &sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
                false
            ),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // SHA-1 NIST vector
        assert_eq!(
            bytes_to_hex(&sha1(b"abc"), false),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        // IEEE CRC32 standard check value ("123456789" -> 0xCBF43926)
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        // FNV-1a 32 & 64 known vectors
        assert_eq!(fnv1a_32(b"foobar"), 0xbf9c_f968);
        assert_eq!(fnv1a_64(b"foobar"), 0x8594_4171_f739_67e8);
        // Adler-32 ("Wikipedia" -> 0x11E60398)
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);

        let bundle = HashBundle::compute(b"abc", false);
        assert_eq!(
            bundle.match_expected("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"),
            Some("SHA-256")
        );
        assert_eq!(bundle.match_expected("deadbeef"), None);
    }

    #[test]
    fn test_base64_standard_and_url_safe() {
        assert_eq!(base64_encode(b"", false, true), "");
        assert_eq!(base64_encode(b"f", false, true), "Zg==");
        assert_eq!(base64_encode(b"fo", false, true), "Zm8=");
        assert_eq!(base64_encode(b"foo", false, true), "Zm9v");
        assert_eq!(base64_encode(b"foobar", false, true), "Zm9vYmFy");
        assert_eq!(base64_decode("Zm9vYmFy").unwrap(), b"foobar");
        // URL-safe bytes with 0xFB, 0xFF produce '-' and '_'
        let raw = [0xFB, 0xEF, 0xFF, 0x01];
        let u = base64_encode(&raw, true, false);
        assert!(!u.contains('+') && !u.contains('/') && !u.contains('='));
        assert_eq!(base64_decode(&u).unwrap(), raw);
        assert!(base64_decode("A").is_err());
        assert!(base64_decode("Zm==aa").is_err());
    }

    #[test]
    fn test_url_and_hex_codecs_and_query_parser() {
        let encoded = url_encode("hello world & key=val/100%");
        assert_eq!(encoded, "hello%20world%20%26%20key%3Dval%2F100%25");
        assert_eq!(url_decode(&encoded).unwrap(), "hello world & key=val/100%");
        assert_eq!(url_decode("a+b%20c").unwrap(), "a b c");
        assert!(url_decode("%2").is_err());

        let params = parse_url_query_params(URL_PRESET_0);
        assert_eq!(params.len(), 4);
        assert_eq!(params[0], (String::from("q"), String::from("devkit rust")));
        assert_eq!(params[2], (String::from("sort"), String::from("stars desc")));

        let hex_str = bytes_to_hex_spaced(b"Hi!", true);
        assert_eq!(hex_str, "48 69 21");
        assert_eq!(hex_decode("0x48 69:21").unwrap(), b"Hi!");
        assert!(hex_decode("486").is_err());
        let dump = format_hex_dump(b"FreeModOS", true);
        assert!(dump.contains("0000") && dump.contains("|FreeModOS|"));
    }

    #[test]
    fn test_json_parse_pretty_minify_sort_and_errors() {
        let val = parse_json(JSON_PRESET_0).unwrap();
        let stats = json_stats(&val);
        assert_eq!(stats.root_kind, "Object");
        assert!(stats.object_keys >= 8);
        assert!(stats.max_depth >= 3);

        let pretty = format_json(&val, Some(2));
        assert!(pretty.contains("\n  \"app\": \"DevKit Toolbox\""));
        let minified = format_json(&val, None);
        assert!(!minified.contains('\n'));
        assert_eq!(parse_json(&minified).unwrap(), val);

        let mut sortable = parse_json(r#"{"z":1,"a":{"d":4,"b":2}}"#).unwrap();
        sort_json_keys(&mut sortable);
        assert_eq!(format_json(&sortable, None), r#"{"a":{"b":2,"d":4},"z":1}"#);

        // Invalid JSON reports exact line/col error
        let err = parse_json(JSON_PRESET_2).unwrap_err();
        assert!(err.line >= 4);

        // Syntax tokenizer classifies keys and strings
        let spans = tokenize_json_line("  \"version\": \"0.1.0\",");
        assert!(spans.iter().any(|s| s.kind == crate::json::JsonTokKind::Key));
        assert!(spans.iter().any(|s| s.kind == crate::json::JsonTokKind::Str));
    }

    #[test]
    fn test_uuid_v4_rfc4122_compliance_and_formatting() {
        let mut rng = Rng256::from_seed([0x5A; 32]);
        let u1 = rng.next_uuid_v4_bytes();
        let u2 = rng.next_uuid_v4_bytes();
        assert_ne!(u1, u2);
        let (ver, variant, _) = describe_uuid(&u1);
        assert_eq!(ver, 4);
        assert_eq!(variant, "RFC 4122 (10xx)");

        let std_fmt = format_uuid(&u1, true, false, false);
        assert_eq!(std_fmt.len(), 36);
        assert_eq!(&std_fmt[14..15], "4");
        let no_hyphen_braced = format_uuid(&u1, false, true, true);
        assert_eq!(no_hyphen_braced.len(), 34);
        assert!(no_hyphen_braced.starts_with('{') && no_hyphen_braced.ends_with('}'));
    }

    #[test]
    fn test_regex_engine_groups_flags_and_redos_safety() {
        let re = CompiledRegex::compile(REGEX_PAT_0, RegexFlags::default()).unwrap();
        let hits = re.find_all(REGEX_TXT_0);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].text, "v0.1.0-rc1");
        assert_eq!(hits[0].groups[0].as_deref(), Some("0"));
        assert_eq!(hits[0].groups[1].as_deref(), Some("1"));
        assert_eq!(hits[0].groups[2].as_deref(), Some("0"));
        assert_eq!(hits[0].groups[3].as_deref(), Some("-rc1"));

        // Case-insensitive + alternation
        let re_ci = CompiledRegex::compile(
            "foo|bar",
            RegexFlags { ignore_case: true, multiline: true, global: true },
        )
        .unwrap();
        assert_eq!(re_ci.find_all("FOO and Bar").len(), 2);

        // Pathological ReDoS pattern terminates safely via step limit
        let evil = CompiledRegex::compile("(a+)+b", RegexFlags::default()).unwrap();
        let res = evil.find_all("aaaaaaaaaaaaaaaaaaaaaaaaaac");
        assert!(res.is_empty());

        // Invalid pattern returns clean Err
        assert!(CompiledRegex::compile("[unclosed", RegexFlags::default()).is_err());
    }

    #[test]
    fn test_jwt_decoder_and_timestamp_converter() {
        let tok = make_sample_jwt(
            r#"{"alg":"HS256","typ":"JWT"}"#,
            r#"{"sub":"alice","iss":"freemodos","iat":1700000000,"exp":1800000000}"#,
            "test",
        );
        let decoded = decode_jwt(&tok).unwrap();
        assert_eq!(decoded.alg, "HS256");
        assert_eq!(decoded.sub.as_deref(), Some("alice"));
        assert_eq!(decoded.iss.as_deref(), Some("freemodos"));
        assert_eq!(decoded.iat_human.as_deref(), Some("2023-11-14T22:13:20Z"));
        assert_eq!(decoded.sig_bytes, 32);
        assert!(decode_jwt("not.a.valid.jwt.token").is_err());

        // Timestamp round-trips including leap day and Unix epoch 0
        let rep0 = parse_timestamp_input("0", 0).unwrap();
        assert_eq!(rep0.iso8601, "1970-01-01T00:00:00Z");
        assert_eq!(rep0.rfc2822, "Thu, 01 Jan 1970 00:00:00 +0000");

        let leap = parse_timestamp_input("2024-02-29T12:34:56Z", 0).unwrap();
        assert_eq!(leap.unix_secs, 1_709_210_096);
        assert!(leap.calendar_detail.contains("Leap Year"));

        let ms = parse_timestamp_input("1798161900123", DEFAULT_REF_EPOCH).unwrap();
        assert_eq!(ms.detected_kind, "Unix Milliseconds");
        assert_eq!(ms.unix_secs, 1_798_161_900);
        assert_eq!(ms.unix_ms, 1_798_161_900_123);
    }

    #[test]
    fn test_textbox_utf8_editing_and_state_persistence() {
        let mut tb = TextBox::new("hello\nworld", true);
        assert_eq!(tb.cursor_line_col(), (1, 5));
        tb.move_vertical(-1);
        assert_eq!(tb.cursor_line_col(), (0, 5));
        tb.insert_char('!');
        assert_eq!(tb.text, "hello!\nworld");
        tb.backspace();
        assert_eq!(tb.text, "hello\nworld");

        let mut st = DevKitState::new([7u8; 32], "Test", Some(DEFAULT_REF_EPOCH));
        st.switch_tool(Tool::Hash);
        st.hash_uppercase = true;
        st.hash_input.set_text("persist-me");
        st.recompute_hash();
        let blob = st.serialize_state();

        let mut restored = DevKitState::new([9u8; 32], "Test", Some(DEFAULT_REF_EPOCH));
        assert!(restored.deserialize_state(&blob));
        assert_eq!(restored.tool, Tool::Hash);
        assert!(restored.hash_uppercase);
        assert_eq!(restored.hash_input.text, "persist-me");
        assert_eq!(restored.hashes.sha256, st.hashes.sha256);
    }

    #[test]
    fn test_layout_hit_testing_and_no_toolbar_overlap() {
        let mut st = DevKitState::new([1u8; 32], "Test", Some(DEFAULT_REF_EPOCH));
        // Sidebar nav hit-testing for all 8 tools
        for tool in Tool::ALL {
            let r = Layout::nav_rect(tool);
            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            assert_eq!(st.hit_test(cx, cy), Some(HitTarget::Nav(tool)));
        }
        // Verify toolbar buttons never overlap and stay within workspace bounds (184..=807)
        for tool in Tool::ALL {
            st.switch_tool(tool);
            let btns = st.toolbar_buttons();
            for (i, a) in btns.iter().enumerate() {
                assert!(a.rect.left >= 184 && a.rect.right <= 807, "Tool {:?} btn {} out of bounds", tool, a.label);
                for b in btns.iter().skip(i + 1) {
                    assert!(
                        a.rect.intersect(b.rect).is_empty(),
                        "Tool {:?} buttons '{}' and '{}' overlap",
                        tool,
                        a.label,
                        b.label
                    );
                }
            }
        }
    }

    #[test]
    fn test_all_presets_and_toolbar_actions_never_panic() {
        let mut st = DevKitState::new([42u8; 32], "CSPRNG", Some(DEFAULT_REF_EPOCH));
        for tool in Tool::ALL {
            st.switch_tool(tool);
            for preset_idx in 0..3 {
                st.apply_preset(preset_idx);
            }
            let actions: Vec<ToolbarAction> = st.toolbar_buttons().into_iter().map(|b| b.action).collect();
            for act in actions {
                let _ = st.perform_action(act, Some("{\"sample\":123}"), Some(DEFAULT_REF_EPOCH + 60));
            }
        }
        st.switch_tool(Tool::Uuid);
        assert!(!st.uuid_inspector_summary().is_empty());
        assert!(startup_self_check());
        assert_eq!(civil_to_epoch_opt(1970, 1, 1, 0, 0, 0), Some(0));
        assert_eq!(civil_to_epoch_opt(1969, 12, 31, 0, 0, 0), None);
    }

    #[test]
    fn test_utf8_textbox_operations_and_scrolling() {
        let mut tb = TextBox::new("한글abc", true);
        tb.move_home();
        assert_eq!(tb.cursor, 0);
        tb.move_right();
        tb.insert_str("🔥");
        assert_eq!(tb.text, "한🔥글abc");
        tb.delete();
        assert_eq!(tb.text, "한🔥abc");
        tb.move_end();
        assert_eq!(tb.cursor, tb.text.len());
        tb.clear();
        assert!(tb.text.is_empty());

        let mut st = DevKitState::new([3u8; 32], "Test", None);
        assert_eq!(st.url_input.cursor, 0, "url_input must open at col 0");
        st.switch_tool(Tool::UrlHex);
        for idx in 0..3 {
            st.apply_preset(idx);
            assert_eq!(st.url_input.cursor, 0, "url_input preset {idx} must start at col 0");
        }
        st.switch_tool(Tool::Regex);
        st.cycle_focus();
        assert_eq!(st.focus, FocusField::SecondaryInput);
        assert!(st.scroll_at(300, 200, 1));
    }
}
