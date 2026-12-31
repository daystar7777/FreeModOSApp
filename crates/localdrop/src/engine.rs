//! LocalDrop core engine: LocalSend v2 protocol codec, SHA-256 hashing,
//! persistence serialization, state machine, and deterministic layout/hit-testing.
//!
//! Compiles identically under `no_std + alloc` (FreeModOS x86_64-unknown-none)
//! and host `std` (`cargo test`), with zero floating-point arithmetic.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;
pub const TITLEBAR_H: i32 = 32;
pub const SIDEBAR_W: i32 = 192;
pub const STATUSBAR_H: i32 = 28;
pub const DEFAULT_PORT: u16 = 53317;
pub const PROTOCOL_VERSION: &str = "2.1";
pub const DATA_DIR: &str = "/home/.appdata/localdrop";
pub const INBOX_DIR: &str = "/home/.appdata/localdrop/inbox";
pub const SAMPLES_DIR: &str = "/home/.appdata/localdrop/samples";

#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

// ============================================================================
// Pure no_std SHA-256 (FIPS 180-4)
// ============================================================================

const SHA256_INIT: [u32; 8] = [
    0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a,
    0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
];

const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
    0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
    0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
    0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7, 0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
    0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
    0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
    0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
];

#[derive(Clone)]
pub struct Sha256Hasher {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_bytes: u64,
}

impl Sha256Hasher {
    pub const fn new() -> Self {
        Self {
            state: SHA256_INIT,
            block: [0u8; 64],
            block_len: 0,
            total_bytes: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);
        if self.block_len > 0 {
            let take = (64 - self.block_len).min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            data = &data[take..];
            if self.block_len == 64 {
                let blk = self.block;
                sha256_compress(&mut self.state, &blk);
                self.block_len = 0;
            }
        }
        let mut idx = 0;
        while idx + 64 <= data.len() {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[idx..idx + 64]);
            sha256_compress(&mut self.state, &blk);
            idx += 64;
        }
        let rem = &data[idx..];
        if !rem.is_empty() {
            self.block[..rem.len()].copy_from_slice(rem);
            self.block_len = rem.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let total_bits = self.total_bytes.wrapping_mul(8);
        self.block[self.block_len] = 0x80;
        self.block_len += 1;
        if self.block_len > 56 {
            for b in &mut self.block[self.block_len..64] {
                *b = 0;
            }
            let blk = self.block;
            sha256_compress(&mut self.state, &blk);
            self.block_len = 0;
        }
        for b in &mut self.block[self.block_len..56] {
            *b = 0;
        }
        self.block[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let blk = self.block;
        sha256_compress(&mut self.state, &blk);
        let mut out = [0u8; 32];
        for (i, &w) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    pub fn finalize_hex(self) -> String {
        bytes_to_hex(&self.finalize())
    }
}

fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        let off = i * 4;
        w[i] = u32::from_be_bytes([block[off], block[off + 1], block[off + 2], block[off + 3]]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256Hasher::new();
    h.update(data);
    h.finalize_hex()
}

pub fn short_hash(hex: &str) -> String {
    if hex.len() <= 16 {
        return hex.to_string();
    }
    format!("{}..{}", &hex[..8], &hex[hex.len() - 6..])
}

// ============================================================================
// Domain Models (LocalSend v2)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Http,
    Https,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::Https => "HTTPS",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Http => Self::Https,
            Self::Https => Self::Http,
        }
    }

    pub fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("https") {
            Self::Https
        } else {
            Self::Http
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceType {
    Desktop,
    Laptop,
    Mobile,
    Server,
    Headless,
}

impl DeviceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Laptop => "laptop",
            Self::Mobile => "mobile",
            Self::Server => "server",
            Self::Headless => "headless",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Desktop => "DESK",
            Self::Laptop => "LAP",
            Self::Mobile => "MOB",
            Self::Server => "SRV",
            Self::Headless => "CLI",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Desktop => Self::Laptop,
            Self::Laptop => Self::Mobile,
            Self::Mobile => Self::Server,
            Self::Server => Self::Headless,
            Self::Headless => Self::Desktop,
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "laptop" => Self::Laptop,
            "mobile" => Self::Mobile,
            "server" => Self::Server,
            "headless" => Self::Headless,
            _ => Self::Desktop,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub alias: String,
    pub device_model: String,
    pub device_type: DeviceType,
    pub port: u16,
    pub protocol: Protocol,
    pub fingerprint: String,
    pub default_pin: String,
}

impl DeviceIdentity {
    pub fn default_identity() -> Self {
        let alias = String::from("FreeModOS-Desk");
        let fp = sha256_hex(b"localdrop:freemodos:v2:initial-station-01");
        Self {
            alias,
            device_model: String::from("FreeModOS x86_64"),
            device_type: DeviceType::Desktop,
            port: DEFAULT_PORT,
            protocol: Protocol::Http,
            fingerprint: fp,
            default_pin: String::new(),
        }
    }

    pub fn regenerate_fingerprint(&mut self, entropy_seed: u64) {
        let seed = format!(
            "localdrop:{}:{}:{}:{}",
            self.alias, self.device_model, self.port, entropy_seed
        );
        self.fingerprint = sha256_hex(seed.as_bytes());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerStatus {
    Standby,
    Online,
    Offline,
    Registered,
}

impl PeerStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Standby => "Standby",
            Self::Online => "Online",
            Self::Offline => "Offline",
            Self::Registered => "Paired",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub alias: String,
    pub host: String,
    pub port: u16,
    pub protocol: Protocol,
    pub device_type: DeviceType,
    pub model: String,
    pub fingerprint: String,
    pub status: PeerStatus,
    pub last_note: String,
}

impl Peer {
    pub fn endpoint_url(&self) -> String {
        format!("{}://{}:{}", self.protocol.as_str(), self.host, self.port)
    }

    pub fn host_port(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserEntry {
    pub name: String,
    pub full_path: String,
    pub is_dir: bool,
    pub size: u64,
    pub is_builtin_sample: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueItemStatus {
    Pending,
    Hashed,
    Sent,
    Failed,
}

impl QueueItemStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Hashed => "Hashed",
            Self::Sent => "Sent",
            Self::Failed => "Error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedFile {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub mime: String,
    pub sha256: String,
    pub status: QueueItemStatus,
    /// Optional inline content for starter samples so offline hashing/sending works immediately.
    pub inline_data: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteFileOffer {
    pub id: String,
    pub file_name: String,
    pub size: u64,
    pub file_type: String,
    pub sha256: String,
    pub downloaded: bool,
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxEntry {
    pub name: String,
    pub full_path: String,
    pub size: u64,
    pub sha256: String,
    pub verified: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    Send,
    Receive,
    Probe,
}

impl TransferDirection {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Send => "SEND",
            Self::Receive => "RECV",
            Self::Probe => "PING",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "RECV" => Self::Receive,
            "PING" => Self::Probe,
            _ => Self::Send,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferRecord {
    pub seq: u32,
    pub direction: TransferDirection,
    pub file_name: String,
    pub peer_alias: String,
    pub endpoint: String,
    pub bytes: u64,
    pub sha256: String,
    pub ok: bool,
    pub status_label: String,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryFilter {
    All,
    Sent,
    Received,
    Probes,
}

impl HistoryFilter {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Sent,
            Self::Sent => Self::Received,
            Self::Received => Self::Probes,
            Self::Probes => Self::All,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::All => Self::Probes,
            Self::Sent => Self::All,
            Self::Received => Self::Sent,
            Self::Probes => Self::Received,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Sent => "Sent",
            Self::Received => "Received",
            Self::Probes => "Probes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Send,
    Peers,
    Receive,
    History,
    Settings,
}

impl Tab {
    pub const ALL: [Self; 5] = [
        Self::Send,
        Self::Peers,
        Self::Receive,
        Self::History,
        Self::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Send => "Send Files",
            Self::Peers => "LAN Peers",
            Self::Receive => "Receive / Pull",
            Self::History => "Transfer Log",
            Self::Settings => "Identity & Net",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Send => 0,
            Self::Peers => 1,
            Self::Receive => 2,
            Self::History => 3,
            Self::Settings => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputField {
    SendHost,
    SendPort,
    SendPin,
    PeerAlias,
    PeerHost,
    PeerPort,
    PeerModel,
    PullEndpoint,
    PullPin,
    CfgAlias,
    CfgModel,
    CfgPort,
    CfgPin,
}

impl InputField {
    pub const fn is_secret(self) -> bool {
        matches!(self, Self::SendPin | Self::PullPin | Self::CfgPin)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::SendHost => "Peer Host / IP",
            Self::SendPort => "Peer Port",
            Self::SendPin => "Send PIN",
            Self::PeerAlias => "Peer Alias",
            Self::PeerHost => "Peer Host / IPv4",
            Self::PeerPort => "Peer Port",
            Self::PeerModel => "Peer Model",
            Self::PullEndpoint => "Share Endpoint URL",
            Self::PullPin => "Download PIN",
            Self::CfgAlias => "Device Alias",
            Self::CfgModel => "Device Model",
            Self::CfgPort => "Default Port",
            Self::CfgPin => "Default PIN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Ok,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanAdapterInfo {
    pub probed: bool,
    pub online: bool,
    pub ip: String,
    pub mask: String,
    pub gateway: String,
    pub dns: String,
    pub mac: String,
    pub note: String,
}

impl LanAdapterInfo {
    pub fn unprobed() -> Self {
        Self {
            probed: false,
            online: false,
            ip: String::from("Not probed yet"),
            mask: String::from("--"),
            gateway: String::from("--"),
            dns: String::from("--"),
            mac: String::from("--"),
            note: String::from("Click 'Check LAN' to query netsrv (5s timeout)."),
        }
    }
}

// ============================================================================
// LocalSend v2 Protocol Wire Helpers (JSON, HTTP, URL, IPv4, MIME)
// ============================================================================

pub fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let v = c as u32;
                out.push_str(&format!("\\u{:04x}", v));
            }
            c => out.push(c),
        }
    }
    out
}

pub fn build_device_info_json(id: &DeviceIdentity) -> String {
    format!(
        "{{\"alias\":\"{}\",\"version\":\"{}\",\"deviceModel\":\"{}\",\"deviceType\":\"{}\",\"fingerprint\":\"{}\",\"port\":{},\"protocol\":\"{}\",\"download\":false}}",
        json_escape(&id.alias),
        PROTOCOL_VERSION,
        json_escape(&id.device_model),
        id.device_type.as_str(),
        json_escape(&id.fingerprint),
        id.port,
        id.protocol.as_str(),
    )
}

pub fn build_prepare_upload_json(id: &DeviceIdentity, files: &[QueuedFile]) -> String {
    let mut out = String::with_capacity(256 + files.len() * 140);
    out.push_str("{\"info\":");
    out.push_str(&build_device_info_json(id));
    out.push_str(",\"files\":{");
    for (idx, f) in files.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(&json_escape(&f.id));
        out.push_str("\":{\"id\":\"");
        out.push_str(&json_escape(&f.id));
        out.push_str("\",\"fileName\":\"");
        out.push_str(&json_escape(&f.name));
        out.push_str("\",\"size\":");
        out.push_str(&f.size.to_string());
        out.push_str(",\"fileType\":\"");
        out.push_str(&json_escape(&f.mime));
        out.push('"');
        if !f.sha256.is_empty() {
            out.push_str(",\"sha256\":\"");
            out.push_str(&json_escape(&f.sha256));
            out.push('"');
        }
        out.push('}');
    }
    out.push_str("}}");
    out
}

pub fn build_manifest_preview_lines(id: &DeviceIdentity, files: &[QueuedFile]) -> Vec<String> {
    let total: u64 = files.iter().map(|f| f.size).sum();
    let first_line = format!("POST /v2/prepare-upload ({} files)", files.len());
    let info_line = format!(
        "{{\"info\":{{\"alias\":\"{}\",\"v\":\"{}\"}}}}",
        truncate_end(&id.alias, 14),
        PROTOCOL_VERSION
    );
    let file_line = if let Some(first) = files.first() {
        let h = if first.sha256.is_empty() {
            String::from("pending")
        } else if first.sha256.len() > 10 {
            format!("{}..", &first.sha256[..10])
        } else {
            first.sha256.clone()
        };
        format!(
            "\"f1\":\"{}\" ({}) sha={}",
            truncate_end(&first.name, 14),
            format_bytes(first.size),
            h
        )
    } else {
        String::from("\"files\": {}  // click files on left to queue")
    };
    let tail_line = format!(
        "total={}  fp={}",
        format_bytes(total),
        short_hash(&id.fingerprint)
    );
    vec![first_line, info_line, file_line, tail_line]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerInfoResponse {
    pub alias: String,
    pub version: String,
    pub device_model: String,
    pub device_type: DeviceType,
    pub fingerprint: String,
    pub download: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepareUploadResponse {
    pub session_id: String,
    pub tokens: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepareDownloadResponse {
    pub peer_alias: String,
    pub session_id: String,
    pub files: Vec<RemoteFileOffer>,
}

fn skip_ws(bytes: &[u8], mut pos: usize) -> usize {
    while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t' | b'\r' | b'\n') {
        pos += 1;
    }
    pos
}

fn parse_json_string(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    if start >= bytes.len() || bytes[start] != b'"' {
        return None;
    }
    let mut i = start + 1;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Some((out, i + 1));
        }
        if b == b'\\' {
            i += 1;
            if i >= bytes.len() {
                return None;
            }
            match bytes[i] {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' if i + 4 < bytes.len() => {
                    let hex = core::str::from_utf8(&bytes[i + 1..i + 5]).ok()?;
                    let code = u32::from_str_radix(hex, 16).ok()?;
                    if let Some(ch) = char::from_u32(code) {
                        out.push(ch);
                    }
                    i += 4;
                }
                other => out.push(other as char),
            }
            i += 1;
        } else {
            // Decode UTF-8 char boundary safely
            let rest = core::str::from_utf8(&bytes[i..]).ok()?;
            let ch = rest.chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

fn skip_json_value(bytes: &[u8], start: usize) -> Option<usize> {
    let i = skip_ws(bytes, start);
    if i >= bytes.len() {
        return None;
    }
    match bytes[i] {
        b'"' => parse_json_string(bytes, i).map(|(_, next)| next),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut pos = i;
            let mut in_str = false;
            let mut esc = false;
            while pos < bytes.len() {
                let b = bytes[pos];
                if in_str {
                    if esc {
                        esc = false;
                    } else if b == b'\\' {
                        esc = true;
                    } else if b == b'"' {
                        in_str = false;
                    }
                } else {
                    match b {
                        b'"' => in_str = true,
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                return Some(pos + 1);
                            }
                        }
                        _ => {}
                    }
                }
                pos += 1;
            }
            None
        }
        _ => {
            let mut pos = i;
            while pos < bytes.len() && !matches!(bytes[pos], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') {
                pos += 1;
            }
            Some(pos)
        }
    }
}

fn parse_json_object_raw<'a>(json: &'a str) -> Option<Vec<(String, &'a str)>> {
    let bytes = json.as_bytes();
    let mut pos = skip_ws(bytes, 0);
    if pos >= bytes.len() || bytes[pos] != b'{' {
        return None;
    }
    pos += 1;
    let mut fields = Vec::new();
    loop {
        pos = skip_ws(bytes, pos);
        if pos >= bytes.len() {
            return None;
        }
        if bytes[pos] == b'}' {
            return Some(fields);
        }
        let (key, next) = parse_json_string(bytes, pos)?;
        pos = skip_ws(bytes, next);
        if pos >= bytes.len() || bytes[pos] != b':' {
            return None;
        }
        pos = skip_ws(bytes, pos + 1);
        let val_end = skip_json_value(bytes, pos)?;
        let val_slice = core::str::from_utf8(&bytes[pos..val_end]).ok()?.trim();
        fields.push((key, val_slice));
        pos = skip_ws(bytes, val_end);
        if pos < bytes.len() && bytes[pos] == b',' {
            pos += 1;
        } else if pos < bytes.len() && bytes[pos] == b'}' {
            return Some(fields);
        } else {
            return None;
        }
    }
}

fn unquote_json_val(raw: &str) -> Option<String> {
    parse_json_string(raw.as_bytes(), 0).map(|(s, _)| s)
}

pub fn parse_info_json(json: &str) -> Option<PeerInfoResponse> {
    let fields = parse_json_object_raw(json)?;
    let mut alias = String::new();
    let mut version = String::from("2.0");
    let mut device_model = String::new();
    let mut device_type = DeviceType::Desktop;
    let mut fingerprint = String::new();
    let mut download = false;
    for (k, v) in fields {
        match k.as_str() {
            "alias" => {
                if let Some(s) = unquote_json_val(v) {
                    alias = s;
                }
            }
            "version" => {
                if let Some(s) = unquote_json_val(v) {
                    version = s;
                }
            }
            "deviceModel" => {
                if let Some(s) = unquote_json_val(v) {
                    device_model = s;
                }
            }
            "deviceType" => {
                if let Some(s) = unquote_json_val(v) {
                    device_type = DeviceType::parse(&s);
                }
            }
            "fingerprint" => {
                if let Some(s) = unquote_json_val(v) {
                    fingerprint = s;
                }
            }
            "download" => download = v == "true",
            _ => {}
        }
    }
    if alias.is_empty() && fingerprint.is_empty() {
        return None;
    }
    if alias.is_empty() {
        alias = String::from("LocalSend-Peer");
    }
    Some(PeerInfoResponse {
        alias,
        version,
        device_model,
        device_type,
        fingerprint,
        download,
    })
}

pub fn parse_prepare_upload_response(json: &str) -> Option<PrepareUploadResponse> {
    let fields = parse_json_object_raw(json)?;
    let mut session_id = String::new();
    let mut tokens = Vec::new();
    for (k, v) in fields {
        match k.as_str() {
            "sessionId" => {
                if let Some(s) = unquote_json_val(v) {
                    session_id = s;
                }
            }
            "files" => {
                if let Some(map_fields) = parse_json_object_raw(v) {
                    for (fid, tok_raw) in map_fields {
                        if let Some(tok) = unquote_json_val(tok_raw) {
                            tokens.push((fid, tok));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if session_id.is_empty() {
        return None;
    }
    Some(PrepareUploadResponse { session_id, tokens })
}

pub fn parse_prepare_download_response(json: &str) -> Option<PrepareDownloadResponse> {
    let fields = parse_json_object_raw(json)?;
    let mut peer_alias = String::from("Remote Peer");
    let mut session_id = String::new();
    let mut files = Vec::new();
    for (k, v) in fields {
        match k.as_str() {
            "sessionId" => {
                if let Some(s) = unquote_json_val(v) {
                    session_id = s;
                }
            }
            "info" => {
                if let Some(info) = parse_info_json(v) {
                    peer_alias = info.alias;
                }
            }
            "files" => {
                if let Some(file_map) = parse_json_object_raw(v) {
                    for (fid, fobj_raw) in file_map {
                        if let Some(fobj) = parse_json_object_raw(fobj_raw) {
                            let mut id = fid;
                            let mut file_name = String::new();
                            let mut size = 0u64;
                            let mut file_type = String::from("application/octet-stream");
                            let mut sha256 = String::new();
                            for (fk, fv) in fobj {
                                match fk.as_str() {
                                    "id" => {
                                        if let Some(s) = unquote_json_val(fv) {
                                            id = s;
                                        }
                                    }
                                    "fileName" => {
                                        if let Some(s) = unquote_json_val(fv) {
                                            file_name = s;
                                        }
                                    }
                                    "size" => {
                                        if let Ok(n) = fv.parse::<u64>() {
                                            size = n;
                                        }
                                    }
                                    "fileType" => {
                                        if let Some(s) = unquote_json_val(fv) {
                                            file_type = s;
                                        }
                                    }
                                    "sha256" => {
                                        if let Some(s) = unquote_json_val(fv) {
                                            sha256 = s;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            if !file_name.is_empty() {
                                files.push(RemoteFileOffer {
                                    id,
                                    file_name,
                                    size,
                                    file_type,
                                    sha256,
                                    downloaded: false,
                                    verified: false,
                                });
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if session_id.is_empty() && files.is_empty() {
        return None;
    }
    Some(PrepareDownloadResponse {
        peer_alias,
        session_id,
        files,
    })
}

pub fn percent_encode_query(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

pub fn build_http_get(host_header: &str, path: &str) -> Vec<u8> {
    format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: LocalDrop/{}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
        path, host_header, PROTOCOL_VERSION
    )
    .into_bytes()
}

pub fn build_http_post_json(host_header: &str, path: &str, body: &str) -> Vec<u8> {
    format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: LocalDrop/{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        path,
        host_header,
        PROTOCOL_VERSION,
        body.len(),
        body
    )
    .into_bytes()
}

pub fn build_http_post_binary_header(host_header: &str, path: &str, content_len: u64) -> Vec<u8> {
    format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: LocalDrop/{}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        path, host_header, PROTOCOL_VERSION, content_len
    )
    .into_bytes()
}

pub fn parse_http_response(raw: &[u8]) -> Option<(u16, Vec<u8>)> {
    let sep = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = core::str::from_utf8(&raw[..sep]).ok()?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next()?;
    let mut parts = status_line.split_whitespace();
    let _http_ver = parts.next()?;
    let code: u16 = parts.next()?.parse().ok()?;
    let mut chunked = false;
    let mut content_len: Option<usize> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            } else if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse::<usize>().ok();
            }
        }
    }
    let body_raw = &raw[sep + 4..];
    let body = if chunked {
        decode_chunked_body(body_raw).unwrap_or_else(|| body_raw.to_vec())
    } else if let Some(cl) = content_len {
        let take = cl.min(body_raw.len());
        body_raw[..take].to_vec()
    } else {
        body_raw.to_vec()
    };
    Some((code, body))
}

pub fn decode_chunked_body(mut raw: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let crlf = raw.windows(2).position(|w| w == b"\r\n")?;
        let line = core::str::from_utf8(&raw[..crlf]).ok()?.trim();
        let hex = line.split(';').next()?.trim();
        let size = usize::from_str_radix(hex, 16).ok()?;
        raw = &raw[crlf + 2..];
        if size == 0 {
            return Some(out);
        }
        if raw.len() < size {
            return None;
        }
        out.extend_from_slice(&raw[..size]);
        raw = &raw[size..];
        if raw.starts_with(b"\r\n") {
            raw = &raw[2..];
        } else if raw.starts_with(b"\n") {
            raw = &raw[1..];
        } else {
            return None;
        }
    }
}

pub fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut count = 0usize;
    for part in s.trim().split('.') {
        if count >= 4 || part.is_empty() {
            return None;
        }
        out[count] = part.parse::<u8>().ok()?;
        count += 1;
    }
    if count == 4 {
        Some(out)
    } else {
        None
    }
}

pub fn parse_endpoint(input: &str, default_proto: Protocol) -> Option<(Protocol, String, u16)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (proto, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (Protocol::Https, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (Protocol::Http, r)
    } else {
        (default_proto, trimmed)
    };
    let authority = rest.split('/').next().unwrap_or("").trim();
    if authority.is_empty() {
        return None;
    }
    if let Some((host, port_str)) = authority.rsplit_once(':') {
        let port: u16 = port_str.parse().ok()?;
        if host.is_empty() || port == 0 {
            return None;
        }
        Some((proto, host.to_string(), port))
    } else {
        Some((proto, authority.to_string(), DEFAULT_PORT))
    }
}

pub fn guess_mime_type(file_name: &str) -> &'static str {
    let ext = file_name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "txt" | "log" | "cfg" | "ini" | "rs" | "toml" => "text/plain",
        "md" => "text/markdown",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" => "application/javascript",
        "csv" => "text/csv",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "bmp" => "image/bmp",
        "ppm" => "image/x-portable-pixmap",
        "pdf" => "application/pdf",
        "zip" | "fmp" => "application/zip",
        "tar" | "gz" => "application/gzip",
        _ => "application/octet-stream",
    }
}

pub fn file_type_tag(file_name: &str) -> &'static str {
    let ext = file_name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "md" | "txt" | "log" | "cfg" => "TXT",
        "json" | "toml" | "xml" => "JSON",
        "png" | "jpg" | "jpeg" | "bmp" | "ppm" => "IMG",
        "zip" | "fmp" | "gz" | "tar" => "PKG",
        "rs" | "c" | "py" | "sh" => "CODE",
        "pdf" => "PDF",
        "elf" | "exe" | "bin" => "BIN",
        _ => "FILE",
    }
}

pub fn sanitize_filename(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            out.push(ch);
        } else if ch == ' ' {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('.');
    if trimmed.is_empty() {
        String::from("received_file.bin")
    } else {
        trimmed.to_string()
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        let tenths = (bytes * 10) / 1024;
        format!("{}.{} KB", tenths / 10, tenths % 10)
    } else if bytes < 1024 * 1024 * 1024 {
        let tenths = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    } else {
        let tenths = (bytes * 10) / (1024 * 1024 * 1024);
        format!("{}.{} GB", tenths / 10, tenths % 10)
    }
}

pub fn truncate_end(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 3 {
        return s.chars().take(max_chars).collect();
    }
    let mut out: String = s.chars().take(max_chars - 2).collect();
    out.push_str("..");
    out
}

pub fn parent_dir(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/home" || trimmed == "/" {
        return String::from("/home");
    }
    match trimmed.rsplit_once('/') {
        Some(("", _)) => String::from("/home"),
        Some((parent, _)) => {
            if parent.starts_with("/home") {
                parent.to_string()
            } else {
                String::from("/home")
            }
        }
        None => String::from("/home"),
    }
}

pub fn join_path(dir: &str, name: &str) -> String {
    let base = dir.trim_end_matches('/');
    if base.is_empty() {
        format!("/{}", name)
    } else {
        format!("{}/{}", base, name)
    }
}

// ============================================================================
// Persistence Codecs (/home/.appdata/localdrop/*.cfg)
// ============================================================================

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '|' => out.push_str("%7C"),
            '\n' => out.push_str("%0A"),
            '\r' => {}
            '%' => out.push_str("%25"),
            c => out.push(c),
        }
    }
    out
}

fn unescape_field(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            match &bytes[i + 1..i + 3] {
                b"7C" => {
                    out.push('|');
                    i += 3;
                    continue;
                }
                b"0A" => {
                    out.push('\n');
                    i += 3;
                    continue;
                }
                b"25" => {
                    out.push('%');
                    i += 3;
                    continue;
                }
                _ => {}
            }
        }
        if let Ok(rest) = core::str::from_utf8(&bytes[i..]) {
            if let Some(ch) = rest.chars().next() {
                out.push(ch);
                i += ch.len_utf8();
                continue;
            }
        }
        i += 1;
    }
    out
}

pub fn serialize_config(id: &DeviceIdentity) -> String {
    format!(
        "alias={}\nmodel={}\ntype={}\nport={}\nproto={}\nfingerprint={}\npin={}\n",
        escape_field(&id.alias),
        escape_field(&id.device_model),
        id.device_type.as_str(),
        id.port,
        id.protocol.as_str(),
        escape_field(&id.fingerprint),
        escape_field(&id.default_pin),
    )
}

pub fn parse_config(text: &str) -> DeviceIdentity {
    let mut id = DeviceIdentity::default_identity();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "alias" if !v.trim().is_empty() => id.alias = unescape_field(v.trim()),
            "model" if !v.trim().is_empty() => id.device_model = unescape_field(v.trim()),
            "type" => id.device_type = DeviceType::parse(v.trim()),
            "port" => {
                if let Ok(p) = v.trim().parse::<u16>() {
                    if p > 0 {
                        id.port = p;
                    }
                }
            }
            "proto" => id.protocol = Protocol::parse(v.trim()),
            "fingerprint" if v.trim().len() >= 16 => id.fingerprint = unescape_field(v.trim()),
            "pin" => id.default_pin = unescape_field(v.trim()),
            _ => {}
        }
    }
    id
}

pub fn serialize_peers(peers: &[Peer]) -> String {
    let mut out = String::new();
    for p in peers {
        out.push_str(&format!(
            "{}|{}|{}|{}|{}|{}|{}\n",
            escape_field(&p.alias),
            escape_field(&p.host),
            p.port,
            p.protocol.as_str(),
            p.device_type.as_str(),
            escape_field(&p.model),
            escape_field(&p.fingerprint),
        ));
    }
    out
}

pub fn parse_peers(text: &str) -> Vec<Peer> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('|').collect();
        if cols.len() < 5 {
            continue;
        }
        let port = cols[2].parse::<u16>().unwrap_or(DEFAULT_PORT).max(1);
        out.push(Peer {
            alias: unescape_field(cols[0]),
            host: unescape_field(cols[1]),
            port,
            protocol: Protocol::parse(cols[3]),
            device_type: DeviceType::parse(cols[4]),
            model: cols.get(5).map(|s| unescape_field(s)).unwrap_or_default(),
            fingerprint: cols.get(6).map(|s| unescape_field(s)).unwrap_or_default(),
            status: PeerStatus::Standby,
            last_note: String::from("Saved peer"),
        });
    }
    out
}

pub fn serialize_history(records: &[TransferRecord]) -> String {
    let mut out = String::new();
    for r in records.iter().take(64) {
        out.push_str(&format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
            r.seq,
            r.direction.tag(),
            escape_field(&r.file_name),
            escape_field(&r.peer_alias),
            escape_field(&r.endpoint),
            r.bytes,
            escape_field(&r.sha256),
            if r.ok { "1" } else { "0" },
            escape_field(&r.status_label),
            escape_field(&r.detail),
        ));
    }
    out
}

pub fn parse_history(text: &str) -> Vec<TransferRecord> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('|').collect();
        if cols.len() < 10 {
            continue;
        }
        let seq = cols[0].parse::<u32>().unwrap_or(out.len() as u32 + 1);
        let bytes = cols[5].parse::<u64>().unwrap_or(0);
        out.push(TransferRecord {
            seq,
            direction: TransferDirection::parse(cols[1]),
            file_name: unescape_field(cols[2]),
            peer_alias: unescape_field(cols[3]),
            endpoint: unescape_field(cols[4]),
            bytes,
            sha256: unescape_field(cols[6]),
            ok: cols[7] == "1",
            status_label: unescape_field(cols[8]),
            detail: unescape_field(cols[9]),
        });
    }
    out
}

// ============================================================================
// Starter Presets & Rich Initial State
// ============================================================================

pub fn default_peers() -> Vec<Peer> {
    vec![
        Peer {
            alias: String::from("Studio-MacBook"),
            host: String::from("192.168.1.42"),
            port: DEFAULT_PORT,
            protocol: Protocol::Https,
            device_type: DeviceType::Laptop,
            model: String::from("macOS • LocalSend 1.15"),
            fingerprint: sha256_hex(b"peer:studio-macbook:53317"),
            status: PeerStatus::Standby,
            last_note: String::from("Ready for LocalSend v2 push"),
        },
        Peer {
            alias: String::from("QEMU-Host-Bridge"),
            host: String::from("10.0.2.2"),
            port: DEFAULT_PORT,
            protocol: Protocol::Http,
            device_type: DeviceType::Server,
            model: String::from("Host LAN Gateway"),
            fingerprint: sha256_hex(b"peer:qemu-host-bridge:53317"),
            status: PeerStatus::Standby,
            last_note: String::from("Local host LocalSend HTTP bridge"),
        },
        Peer {
            alias: String::from("Linux-Workstation"),
            host: String::from("192.168.1.108"),
            port: DEFAULT_PORT,
            protocol: Protocol::Http,
            device_type: DeviceType::Desktop,
            model: String::from("Debian • LocalSend v2"),
            fingerprint: sha256_hex(b"peer:linux-workstation:53317"),
            status: PeerStatus::Standby,
            last_note: String::from("Office Ethernet peer"),
        },
        Peer {
            alias: String::from("Pixel-Pocket"),
            host: String::from("192.168.1.77"),
            port: DEFAULT_PORT,
            protocol: Protocol::Https,
            device_type: DeviceType::Mobile,
            model: String::from("Android • LocalSend v2"),
            fingerprint: sha256_hex(b"peer:pixel-pocket:53317"),
            status: PeerStatus::Standby,
            last_note: String::from("Wi-Fi mobile receiver"),
        },
    ]
}

pub fn default_starter_samples() -> Vec<QueuedFile> {
    let s1 = b"# LocalDrop Release Notes (FreeModOS)\n\nProtocol: LocalSend v2.1 over HTTP/HTTPS\nIntegrity: Streaming SHA-256 verification per file.\nEndpoints: /info, /register, /prepare-upload, /upload, /prepare-download, /download.\n".to_vec();
    let s2 = b"{\n  \"network\": \"lan-local\",\n  \"protocol\": \"localsend-v2\",\n  \"defaultPort\": 53317,\n  \"verifySha256\": true,\n  \"chunkSize\": 16384\n}\n".to_vec();
    let s3 = b"P3\n4 2\n255\n16 185 129  52 211 153  34 197 94   6 95 70\n30 41 59    51 65 85    15 23 42   16 185 129\n".to_vec();

    let h1 = sha256_hex(&s1);
    let h2 = sha256_hex(&s2);
    let h3 = sha256_hex(&s3);

    vec![
        QueuedFile {
            id: String::from("f1"),
            name: String::from("release-notes.md"),
            path: format!("{}/release-notes.md", SAMPLES_DIR),
            size: s1.len() as u64,
            mime: String::from("text/markdown"),
            sha256: h1,
            status: QueueItemStatus::Hashed,
            inline_data: Some(s1),
        },
        QueuedFile {
            id: String::from("f2"),
            name: String::from("lan-profile.json"),
            path: format!("{}/lan-profile.json", SAMPLES_DIR),
            size: s2.len() as u64,
            mime: String::from("application/json"),
            sha256: h2,
            status: QueueItemStatus::Hashed,
            inline_data: Some(s2),
        },
        QueuedFile {
            id: String::from("f3"),
            name: String::from("palette-card.ppm"),
            path: format!("{}/palette-card.ppm", SAMPLES_DIR),
            size: s3.len() as u64,
            mime: String::from("image/x-portable-pixmap"),
            sha256: h3,
            status: QueueItemStatus::Hashed,
            inline_data: Some(s3),
        },
    ]
}

pub fn default_history() -> Vec<TransferRecord> {
    vec![
        TransferRecord {
            seq: 1,
            direction: TransferDirection::Send,
            file_name: String::from("architecture-spec.md"),
            peer_alias: String::from("Studio-MacBook"),
            endpoint: String::from("https://192.168.1.42:53317/api/localsend/v2/upload"),
            bytes: 18_420,
            sha256: sha256_hex(b"sample-history-1:architecture-spec.md"),
            ok: true,
            status_label: String::from("HTTP 200"),
            detail: String::from("Verified SHA-256 upload via LocalSend v2 session"),
        },
        TransferRecord {
            seq: 2,
            direction: TransferDirection::Receive,
            file_name: String::from("team-assets.zip"),
            peer_alias: String::from("Linux-Workstation"),
            endpoint: String::from("http://192.168.1.108:53317/api/localsend/v2/download"),
            bytes: 492_544,
            sha256: sha256_hex(b"sample-history-2:team-assets.zip"),
            ok: true,
            status_label: String::from("VERIFIED"),
            detail: String::from("Saved to /home/.appdata/localdrop/inbox and digest matched"),
        },
        TransferRecord {
            seq: 3,
            direction: TransferDirection::Probe,
            file_name: String::from("GET /info"),
            peer_alias: String::from("QEMU-Host-Bridge"),
            endpoint: String::from("http://10.0.2.2:53317/api/localsend/v2/info"),
            bytes: 214,
            sha256: sha256_hex(b"sample-history-3:info-probe"),
            ok: true,
            status_label: String::from("v2.1 OK"),
            detail: String::from("Discovered peer LocalSend v2.1 capability handshake"),
        },
        TransferRecord {
            seq: 4,
            direction: TransferDirection::Send,
            file_name: String::from("desktop-capture.bmp"),
            peer_alias: String::from("Pixel-Pocket"),
            endpoint: String::from("https://192.168.1.77:53317/api/localsend/v2/upload"),
            bytes: 1_248_768,
            sha256: sha256_hex(b"sample-history-4:desktop-capture.bmp"),
            ok: true,
            status_label: String::from("HTTP 200"),
            detail: String::from("Transferred over LAN TLS with SHA-256 manifest"),
        },
    ]
}

// ============================================================================
// Application State Machine
// ============================================================================

pub struct AppState {
    pub tab: Tab,
    pub identity: DeviceIdentity,
    pub peers: Vec<Peer>,
    pub selected_peer: usize,

    // File browser state
    pub current_dir: String,
    pub browser_entries: Vec<BrowserEntry>,
    pub browser_scroll: usize,
    pub selected_browser: usize,

    // Send queue state
    pub queue: Vec<QueuedFile>,
    pub queue_scroll: usize,
    pub next_file_id: u32,

    // Quick Send inline inputs
    pub send_host: String,
    pub send_port: String,
    pub send_proto: Protocol,
    pub send_pin: String,

    // Peer Editor inputs
    pub edit_peer_alias: String,
    pub edit_peer_host: String,
    pub edit_peer_port: String,
    pub edit_peer_proto: Protocol,
    pub edit_peer_type: DeviceType,
    pub edit_peer_model: String,
    pub peer_scroll: usize,

    // Receive / Pull state
    pub pull_endpoint: String,
    pub pull_pin: String,
    pub pull_session_id: String,
    pub pull_peer_alias: String,
    pub remote_offers: Vec<RemoteFileOffer>,
    pub inbox_entries: Vec<InboxEntry>,
    pub inbox_scroll: usize,

    // History state
    pub history: Vec<TransferRecord>,
    pub history_filter: HistoryFilter,
    pub history_scroll: usize,
    pub selected_history: usize,
    pub next_history_seq: u32,

    // Settings editor inputs
    pub cfg_alias: String,
    pub cfg_model: String,
    pub cfg_port: String,
    pub cfg_proto: Protocol,
    pub cfg_pin: String,
    pub cfg_type: DeviceType,
    pub lan_info: LanAdapterInfo,

    // Focus & feedback
    pub focused_input: Option<InputField>,
    pub hover: Option<Hit>,
    pub status_text: String,
    pub status_tone: StatusTone,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new() -> Self {
        let identity = DeviceIdentity::default_identity();
        let peers = default_peers();
        let queue = default_starter_samples();
        let history = default_history();
        let next_seq = history.iter().map(|r| r.seq).max().unwrap_or(0) + 1;
        let mut sem_log = SemanticLogger::new("localdrop");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "localdrop",
            &format!("{} peers, {} queued", peers.len(), queue.len()),
        );

        let mut s = Self {
            tab: Tab::Send,
            cfg_alias: identity.alias.clone(),
            cfg_model: identity.device_model.clone(),
            cfg_port: identity.port.to_string(),
            cfg_proto: identity.protocol,
            cfg_pin: identity.default_pin.clone(),
            cfg_type: identity.device_type,
            identity,
            send_host: peers[0].host.clone(),
            send_port: peers[0].port.to_string(),
            send_proto: peers[0].protocol,
            send_pin: String::new(),
            edit_peer_alias: peers[0].alias.clone(),
            edit_peer_host: peers[0].host.clone(),
            edit_peer_port: peers[0].port.to_string(),
            edit_peer_proto: peers[0].protocol,
            edit_peer_type: peers[0].device_type,
            edit_peer_model: peers[0].model.clone(),
            peers,
            selected_peer: 0,
            current_dir: String::from("/home"),
            browser_entries: Vec::new(),
            browser_scroll: 0,
            selected_browser: 0,
            queue,
            queue_scroll: 0,
            next_file_id: 4,
            peer_scroll: 0,
            pull_endpoint: String::from("http://10.0.2.2:53317"),
            pull_pin: String::new(),
            pull_session_id: String::new(),
            pull_peer_alias: String::from("No active offer"),
            remote_offers: Vec::new(),
            inbox_entries: Vec::new(),
            inbox_scroll: 0,
            history,
            history_filter: HistoryFilter::All,
            history_scroll: 0,
            selected_history: 0,
            next_history_seq: next_seq,
            lan_info: LanAdapterInfo::unprobed(),
            focused_input: None,
            hover: None,
            status_text: String::from(
                "Ready • 3 sample files hashed • Target: Studio-MacBook (192.168.1.42:53317)",
            ),
            status_tone: StatusTone::Ok,
            sem_log,
        };
        s.seed_fallback_browser_entries();
        s
    }

    pub fn seed_fallback_browser_entries(&mut self) {
        if !self.browser_entries.is_empty() {
            return;
        }
        for sample in default_starter_samples() {
            self.browser_entries.push(BrowserEntry {
                name: sample.name,
                full_path: sample.path,
                is_dir: false,
                size: sample.size,
                is_builtin_sample: true,
            });
        }
    }

    pub fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_text = msg.into();
    }

    pub fn active_peer(&self) -> Option<&Peer> {
        self.peers.get(self.selected_peer)
    }

    pub fn select_peer(&mut self, idx: usize) {
        if idx >= self.peers.len() {
            return;
        }
        self.selected_peer = idx;
        self.ensure_peer_visible();
        let p = &self.peers[idx];
        self.send_host = p.host.clone();
        self.send_port = p.port.to_string();
        self.send_proto = p.protocol;
        self.edit_peer_alias = p.alias.clone();
        self.edit_peer_host = p.host.clone();
        self.edit_peer_port = p.port.to_string();
        self.edit_peer_proto = p.protocol;
        self.edit_peer_type = p.device_type;
        self.edit_peer_model = p.model.clone();
        self.pull_endpoint = p.endpoint_url();
        self.set_status(
            StatusTone::Info,
            format!("Active peer: {} ({})", p.alias, p.endpoint_url()),
        );
    }

    pub fn ensure_peer_visible(&mut self) {
        if self.selected_peer < self.peer_scroll {
            self.peer_scroll = self.selected_peer;
        } else if self.selected_peer >= self.peer_scroll + PEER_ROWS {
            self.peer_scroll = self.selected_peer + 1 - PEER_ROWS;
        }
    }

    pub fn ensure_browser_visible(&mut self) {
        if self.selected_browser < self.browser_scroll {
            self.browser_scroll = self.selected_browser;
        } else if self.selected_browser >= self.browser_scroll + BROWSER_ROWS {
            self.browser_scroll = self.selected_browser + 1 - BROWSER_ROWS;
        }
    }

    pub fn ensure_history_visible(&mut self) {
        if self.selected_history < self.history_scroll {
            self.history_scroll = self.selected_history;
        } else if self.selected_history >= self.history_scroll + HISTORY_ROWS {
            self.history_scroll = self.selected_history + 1 - HISTORY_ROWS;
        }
    }

    pub fn active_send_target(&self) -> (Protocol, String, u16) {
        let host = self.send_host.trim();
        let host = if host.is_empty() { "10.0.2.2" } else { host };
        let port = self
            .send_port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .unwrap_or(DEFAULT_PORT);
        (self.send_proto, host.to_string(), port)
    }

    pub fn is_path_queued(&self, path: &str) -> bool {
        self.queue.iter().any(|q| q.path == path)
    }

    pub fn toggle_queue_browser_entry(&mut self, entry_idx: usize) -> Option<String> {
        let entry = self.browser_entries.get(entry_idx)?.clone();
        self.selected_browser = entry_idx;
        if entry.is_dir {
            return None;
        }
        if let Some(pos) = self.queue.iter().position(|q| q.path == entry.full_path) {
            let removed = self.queue.remove(pos);
            self.clamp_scrolls();
            self.set_status(
                StatusTone::Info,
                format!("Removed {} from transfer queue", removed.name),
            );
            return None;
        }
        let id = format!("f{}", self.next_file_id);
        self.next_file_id += 1;
        let mut inline_data = None;
        let mut sha = String::new();
        let mut status = QueueItemStatus::Pending;
        if entry.is_builtin_sample {
            if let Some(sample) = default_starter_samples()
                .into_iter()
                .find(|s| s.path == entry.full_path)
            {
                sha = sample.sha256;
                inline_data = sample.inline_data;
                status = QueueItemStatus::Hashed;
            }
        }
        self.queue.push(QueuedFile {
            id,
            name: entry.name.clone(),
            path: entry.full_path.clone(),
            size: entry.size,
            mime: guess_mime_type(&entry.name).to_string(),
            sha256: sha,
            status,
            inline_data,
        });
        self.set_status(
            StatusTone::Ok,
            format!(
                "Queued {} ({}) — {} files ready",
                entry.name,
                format_bytes(entry.size),
                self.queue.len()
            ),
        );
        Some(entry.full_path)
    }

    pub fn remove_queue_index(&mut self, idx: usize) {
        if idx < self.queue.len() {
            let name = self.queue.remove(idx).name;
            self.clamp_scrolls();
            self.set_status(StatusTone::Info, format!("Removed {} from queue", name));
        }
    }

    pub fn clear_queue(&mut self) {
        self.queue.clear();
        self.queue_scroll = 0;
        self.set_status(StatusTone::Info, "Transfer queue cleared");
    }

    pub fn queue_total_bytes(&self) -> u64 {
        self.queue.iter().map(|q| q.size).sum()
    }

    pub fn queue_hashed_count(&self) -> usize {
        self.queue.iter().filter(|q| !q.sha256.is_empty()).count()
    }

    pub fn add_new_peer_draft(&mut self) {
        let n = self.peers.len() + 1;
        let host = format!("192.168.1.{}", (100 + n).min(250));
        let alias = format!("LAN-Peer-{}", n);
        let fp = sha256_hex(format!("draft:{}:{}", alias, host).as_bytes());
        self.peers.push(Peer {
            alias,
            host,
            port: DEFAULT_PORT,
            protocol: Protocol::Http,
            device_type: DeviceType::Desktop,
            model: String::from("LocalSend v2 Peer"),
            fingerprint: fp,
            status: PeerStatus::Standby,
            last_note: String::from("New peer — edit host & save"),
        });
        let idx = self.peers.len() - 1;
        self.select_peer(idx);
        self.focused_input = Some(InputField::PeerAlias);
        self.set_status(StatusTone::Info, "Added new peer draft — edit fields and Save");
    }

    pub fn save_edited_peer(&mut self) -> bool {
        let alias = self.edit_peer_alias.trim();
        let host = self.edit_peer_host.trim();
        if alias.is_empty() || host.is_empty() {
            self.set_status(StatusTone::Warn, "Peer alias and host/IP cannot be empty");
            return false;
        }
        let port = self
            .edit_peer_port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .unwrap_or(DEFAULT_PORT);
        let model = if self.edit_peer_model.trim().is_empty() {
            String::from("LocalSend v2 Peer")
        } else {
            self.edit_peer_model.trim().to_string()
        };
        if let Some(peer) = self.peers.get_mut(self.selected_peer) {
            peer.alias = alias.to_string();
            peer.host = host.to_string();
            peer.port = port;
            peer.protocol = self.edit_peer_proto;
            peer.device_type = self.edit_peer_type;
            peer.model = model;
            peer.last_note = String::from("Configuration saved");
            let ep = peer.endpoint_url();
            let saved_alias = peer.alias.clone();
            let saved_host = peer.host.clone();
            let saved_port = peer.port.to_string();
            let saved_proto = peer.protocol;
            self.send_host = saved_host;
            self.send_port = saved_port;
            self.send_proto = saved_proto;
            self.pull_endpoint = ep.clone();
            self.set_status(StatusTone::Ok, format!("Saved peer {} ({})", saved_alias, ep));
            true
        } else {
            false
        }
    }

    pub fn delete_selected_peer(&mut self) -> bool {
        if self.peers.len() <= 1 {
            self.set_status(StatusTone::Warn, "Keep at least one LAN peer entry");
            return false;
        }
        if self.selected_peer < self.peers.len() {
            let removed = self.peers.remove(self.selected_peer);
            let next = self.selected_peer.min(self.peers.len() - 1);
            self.select_peer(next);
            self.set_status(StatusTone::Info, format!("Deleted peer {}", removed.alias));
            true
        } else {
            false
        }
    }

    pub fn save_settings_from_inputs(&mut self) -> bool {
        let alias = self.cfg_alias.trim();
        if alias.is_empty() {
            self.set_status(StatusTone::Warn, "Device alias cannot be empty");
            return false;
        }
        let port = self
            .cfg_port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .unwrap_or(DEFAULT_PORT);
        self.identity.alias = alias.to_string();
        self.identity.device_model = if self.cfg_model.trim().is_empty() {
            String::from("FreeModOS x86_64")
        } else {
            self.cfg_model.trim().to_string()
        };
        self.identity.port = port;
        self.identity.protocol = self.cfg_proto;
        self.identity.device_type = self.cfg_type;
        self.identity.default_pin = self.cfg_pin.trim().to_string();
        self.cfg_port = port.to_string();
        self.set_status(
            StatusTone::Ok,
            format!(
                "Saved identity '{}' ({}:{})",
                self.identity.alias,
                self.identity.protocol.label(),
                self.identity.port
            ),
        );
        true
    }

    pub fn push_history(
        &mut self,
        direction: TransferDirection,
        file_name: String,
        peer_alias: String,
        endpoint: String,
        bytes: u64,
        sha256: String,
        ok: bool,
        status_label: String,
        detail: String,
    ) {
        let seq = self.next_history_seq;
        self.next_history_seq += 1;
        self.history.insert(
            0,
            TransferRecord {
                seq,
                direction,
                file_name,
                peer_alias,
                endpoint,
                bytes,
                sha256,
                ok,
                status_label,
                detail,
            },
        );
        if self.history.len() > 64 {
            self.history.truncate(64);
        }
        self.selected_history = 0;
        self.history_scroll = 0;
    }

    pub fn filtered_history_indices(&self) -> Vec<usize> {
        self.history
            .iter()
            .enumerate()
            .filter(|(_, r)| match self.history_filter {
                HistoryFilter::All => true,
                HistoryFilter::Sent => r.direction == TransferDirection::Send,
                HistoryFilter::Received => r.direction == TransferDirection::Receive,
                HistoryFilter::Probes => r.direction == TransferDirection::Probe,
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn history_metrics(&self) -> (usize, u64, u32) {
        let total = self.history.len();
        let ok_count = self.history.iter().filter(|r| r.ok).count();
        let bytes: u64 = self
            .history
            .iter()
            .filter(|r| r.ok && r.direction != TransferDirection::Probe)
            .map(|r| r.bytes)
            .sum();
        let rate = if total == 0 {
            100
        } else {
            ((ok_count * 100) / total) as u32
        };
        (total, bytes, rate)
    }

    pub fn stage_demo_remote_offer(&mut self) {
        let sample = &default_starter_samples()[0];
        let sample2 = &default_starter_samples()[1];
        self.pull_session_id = String::from("demo-ls2-session");
        self.pull_peer_alias = self
            .active_peer()
            .map(|p| p.alias.clone())
            .unwrap_or_else(|| String::from("QEMU-Host-Bridge"));
        self.remote_offers = vec![
            RemoteFileOffer {
                id: String::from("offer1"),
                file_name: sample.name.clone(),
                size: sample.size,
                file_type: sample.mime.clone(),
                sha256: sample.sha256.clone(),
                downloaded: false,
                verified: false,
            },
            RemoteFileOffer {
                id: String::from("offer2"),
                file_name: sample2.name.clone(),
                size: sample2.size,
                file_type: sample2.mime.clone(),
                sha256: sample2.sha256.clone(),
                downloaded: false,
                verified: false,
            },
        ];
        self.set_status(
            StatusTone::Ok,
            "Staged 2 LocalSend v2 sample offer files (ready for Pull / SHA-256 verify)",
        );
    }

    pub fn text_field_mut(&mut self, f: InputField) -> (&mut String, usize, bool) {
        match f {
            InputField::SendHost => (&mut self.send_host, 48, false),
            InputField::SendPort => (&mut self.send_port, 5, true),
            InputField::SendPin => (&mut self.send_pin, 12, false),
            InputField::PeerAlias => (&mut self.edit_peer_alias, 32, false),
            InputField::PeerHost => (&mut self.edit_peer_host, 48, false),
            InputField::PeerPort => (&mut self.edit_peer_port, 5, true),
            InputField::PeerModel => (&mut self.edit_peer_model, 48, false),
            InputField::PullEndpoint => (&mut self.pull_endpoint, 64, false),
            InputField::PullPin => (&mut self.pull_pin, 12, false),
            InputField::CfgAlias => (&mut self.cfg_alias, 32, false),
            InputField::CfgModel => (&mut self.cfg_model, 40, false),
            InputField::CfgPort => (&mut self.cfg_port, 5, true),
            InputField::CfgPin => (&mut self.cfg_pin, 12, false),
        }
    }

    pub fn set_input_value(&mut self, f: InputField, value: &str) {
        let (buf, max_len, digits_only) = self.text_field_mut(f);
        buf.clear();
        for ch in value.chars() {
            if ch.is_control() {
                continue;
            }
            if digits_only && !ch.is_ascii_digit() {
                continue;
            }
            if buf.chars().count() >= max_len {
                break;
            }
            buf.push(ch);
        }
        self.focused_input = Some(f);
    }

    pub fn focused_text_mut(&mut self) -> Option<(&mut String, usize, bool)> {
        let f = self.focused_input?;
        Some(self.text_field_mut(f))
    }

    pub fn clear_focused_input(&mut self) -> bool {
        let Some((buf, _, _)) = self.focused_text_mut() else {
            return false;
        };
        if buf.is_empty() {
            return false;
        }
        buf.clear();
        true
    }

    pub fn type_char(&mut self, ch: char) -> bool {
        let Some((buf, max_len, digits_only)) = self.focused_text_mut() else {
            return false;
        };
        if digits_only && !ch.is_ascii_digit() {
            return false;
        }
        if ch.is_control() || buf.chars().count() >= max_len {
            return false;
        }
        buf.push(ch);
        true
    }

    pub fn backspace(&mut self) -> bool {
        let Some((buf, _, _)) = self.focused_text_mut() else {
            return false;
        };
        buf.pop().is_some()
    }

    fn tab_focus_fields(tab: Tab) -> &'static [InputField] {
        match tab {
            Tab::Send => &[InputField::SendHost, InputField::SendPort, InputField::SendPin],
            Tab::Peers => &[
                InputField::PeerAlias,
                InputField::PeerHost,
                InputField::PeerPort,
                InputField::PeerModel,
            ],
            Tab::Receive => &[InputField::PullEndpoint, InputField::PullPin],
            Tab::Settings => &[
                InputField::CfgAlias,
                InputField::CfgModel,
                InputField::CfgPort,
                InputField::CfgPin,
            ],
            Tab::History => &[],
        }
    }

    pub fn cycle_focus(&mut self) {
        let list = Self::tab_focus_fields(self.tab);
        if list.is_empty() {
            self.focused_input = None;
            return;
        }
        let next = match self.focused_input.and_then(|f| list.iter().position(|&x| x == f)) {
            Some(i) => list[(i + 1) % list.len()],
            None => list[0],
        };
        self.focused_input = Some(next);
    }

    pub fn cycle_focus_reverse(&mut self) {
        let list = Self::tab_focus_fields(self.tab);
        if list.is_empty() {
            self.focused_input = None;
            return;
        }
        let next = match self.focused_input.and_then(|f| list.iter().position(|&x| x == f)) {
            Some(i) => list[(i + list.len() - 1) % list.len()],
            None => list[list.len() - 1],
        };
        self.focused_input = Some(next);
    }

    pub fn clamp_scrolls(&mut self) {
        let max_b = self.browser_entries.len().saturating_sub(BROWSER_ROWS);
        if self.browser_scroll > max_b {
            self.browser_scroll = max_b;
        }
        if self.browser_entries.is_empty() {
            self.selected_browser = 0;
        } else if self.selected_browser >= self.browser_entries.len() {
            self.selected_browser = self.browser_entries.len() - 1;
        }
        let max_q = self.queue.len().saturating_sub(QUEUE_ROWS);
        if self.queue_scroll > max_q {
            self.queue_scroll = max_q;
        }
        let max_p = self.peers.len().saturating_sub(PEER_ROWS);
        if self.peer_scroll > max_p {
            self.peer_scroll = max_p;
        }
        if !self.peers.is_empty() && self.selected_peer >= self.peers.len() {
            self.selected_peer = self.peers.len() - 1;
        }
        let f_len = self.filtered_history_indices().len();
        let max_h = f_len.saturating_sub(HISTORY_ROWS);
        if self.history_scroll > max_h {
            self.history_scroll = max_h;
        }
        if f_len == 0 {
            self.selected_history = 0;
        } else if self.selected_history >= f_len {
            self.selected_history = f_len - 1;
        }
        let max_i = self.inbox_entries.len().saturating_sub(INBOX_ROWS);
        if self.inbox_scroll > max_i {
            self.inbox_scroll = max_i;
        }
    }
}

// ============================================================================
// Deterministic UI Layout & Hit-Testing (Shared by UI Painter & Event Handler)
// ============================================================================

pub const BROWSER_ROWS: usize = 9;
pub const QUEUE_ROWS: usize = 4;
pub const PEER_ROWS: usize = 6;
pub const OFFER_ROWS: usize = 3;
pub const INBOX_ROWS: usize = 4;
pub const HISTORY_ROWS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    NavTab(Tab),
    SidebarPing,
    SidebarCopyFp,

    // Send view
    SendHashAll,
    SendPushNow,
    BrowserUp,
    BrowserRefresh,
    BrowserNewSample,
    BrowserRow(usize),
    BrowserPrev,
    BrowserNext,
    QueueSaveManifest,
    QueueClear,
    QueueRemove(usize),
    QueuePrev,
    QueueNext,
    CopyManifestJson,
    QuickPeerChip(usize),
    SendProtoToggle,
    SendAnnounce,

    // Peers view
    PeersProbeSelected,
    PeersAddNew,
    PeersPrev,
    PeersNext,
    PeerRow(usize),
    PeerProtoToggle,
    PeerTypeToggle,
    PeerSave,
    PeerPing,
    PeerRegister,
    PeerUseInSend,
    PeerDelete,

    // Receive view
    ReceiveFetchOffer,
    ReceiveDownloadAll,
    ReceiveStageDemo,
    ReceivePullOffer(usize),
    InboxVerifyAll,
    InboxRefresh,
    InboxRow(usize),

    // History view
    HistoryExport,
    HistoryClear,
    HistoryFilter(HistoryFilter),
    HistoryPrev,
    HistoryNext,
    HistoryRow(usize),
    HistoryCopySha,

    // Settings view
    CfgSave,
    CfgCheckLan,
    CfgProtoToggle,
    CfgTypeToggle,
    CfgRegenFp,
    CfgCopyFp,

    // Inputs
    Input(InputField),
}

pub struct Layout;

impl Layout {
    pub fn app_control_rect() -> Rect {
        Rect::from_xywh(8, 4, WIN_W as i32 - 16, 24)
    }

    pub fn sidebar_rect() -> Rect {
        Rect::new(1, TITLEBAR_H, SIDEBAR_W, WIN_H as i32 - STATUSBAR_H)
    }

    pub fn main_rect() -> Rect {
        Rect::new(SIDEBAR_W + 1, TITLEBAR_H, WIN_W as i32 - 1, WIN_H as i32 - STATUSBAR_H)
    }

    pub fn statusbar_rect() -> Rect {
        Rect::new(1, WIN_H as i32 - STATUSBAR_H, WIN_W as i32 - 1, WIN_H as i32 - 1)
    }

    pub fn nav_tab_rect(tab: Tab) -> Rect {
        let y = 118 + (tab.index() as i32) * 40;
        Rect::from_xywh(10, y, 172, 34)
    }

    pub fn sidebar_target_card() -> Rect {
        Rect::from_xywh(10, 326, 172, 100)
    }

    pub fn sidebar_ping_btn() -> Rect {
        Rect::from_xywh(18, 394, 156, 24)
    }

    pub fn sidebar_identity_card() -> Rect {
        Rect::from_xywh(10, 434, 172, 90)
    }

    pub fn sidebar_copy_fp_btn() -> Rect {
        Rect::from_xywh(18, 494, 156, 22)
    }

    // ---- Send Files view ----
    pub fn send_hash_all_btn() -> Rect {
        Rect::from_xywh(618, 44, 88, 30)
    }

    pub fn send_push_btn() -> Rect {
        Rect::from_xywh(714, 44, 96, 30)
    }

    pub fn browser_card() -> Rect {
        Rect::from_xywh(200, 84, 298, 342)
    }

    pub fn browser_up_btn() -> Rect {
        Rect::from_xywh(370, 89, 34, 22)
    }

    pub fn browser_refresh_btn() -> Rect {
        Rect::from_xywh(408, 89, 38, 22)
    }

    pub fn browser_new_sample_btn() -> Rect {
        Rect::from_xywh(450, 89, 42, 22)
    }

    pub fn browser_row_rect(i: usize) -> Rect {
        Rect::from_xywh(206, 120 + (i as i32) * 30, 286, 28)
    }

    pub fn browser_prev_btn() -> Rect {
        Rect::from_xywh(432, 400, 28, 20)
    }

    pub fn browser_next_btn() -> Rect {
        Rect::from_xywh(464, 400, 28, 20)
    }

    pub fn queue_card() -> Rect {
        Rect::from_xywh(506, 84, 304, 342)
    }

    pub fn queue_save_btn() -> Rect {
        Rect::from_xywh(704, 89, 46, 22)
    }

    pub fn queue_clear_btn() -> Rect {
        Rect::from_xywh(754, 89, 48, 22)
    }

    pub fn queue_row_rect(i: usize) -> Rect {
        Rect::from_xywh(512, 120 + (i as i32) * 47, 292, 44)
    }

    pub fn queue_remove_btn(i: usize) -> Rect {
        let r = Self::queue_row_rect(i);
        Rect::from_xywh(r.right - 22, r.top + 4, 18, 18)
    }

    pub fn queue_prev_btn() -> Rect {
        Rect::from_xywh(748, 313, 24, 18)
    }

    pub fn queue_next_btn() -> Rect {
        Rect::from_xywh(776, 313, 24, 18)
    }

    pub fn manifest_box() -> Rect {
        Rect::from_xywh(512, 336, 292, 84)
    }

    pub fn copy_manifest_btn() -> Rect {
        Rect::from_xywh(726, 340, 74, 20)
    }

    pub fn target_strip_card() -> Rect {
        Rect::from_xywh(200, 434, 610, 90)
    }

    pub fn quick_peer_chip(i: usize) -> Rect {
        Rect::from_xywh(254 + (i as i32) * 138, 441, 134, 24)
    }

    pub fn send_host_input() -> Rect {
        Rect::from_xywh(208, 488, 210, 26)
    }

    pub fn send_port_input() -> Rect {
        Rect::from_xywh(426, 488, 72, 26)
    }

    pub fn send_proto_btn() -> Rect {
        Rect::from_xywh(506, 488, 70, 26)
    }

    pub fn send_pin_input() -> Rect {
        Rect::from_xywh(584, 488, 96, 26)
    }

    pub fn send_announce_btn() -> Rect {
        Rect::from_xywh(688, 488, 114, 26)
    }

    // ---- LAN Peers view ----
    pub fn peers_probe_btn() -> Rect {
        Rect::from_xywh(608, 44, 98, 30)
    }

    pub fn peers_add_btn() -> Rect {
        Rect::from_xywh(714, 44, 96, 30)
    }

    pub fn peers_list_card() -> Rect {
        Rect::from_xywh(200, 84, 610, 230)
    }

    pub fn peers_prev_btn() -> Rect {
        Rect::from_xywh(752, 87, 22, 18)
    }

    pub fn peers_next_btn() -> Rect {
        Rect::from_xywh(778, 87, 22, 18)
    }

    pub fn peer_row_rect(i: usize) -> Rect {
        Rect::from_xywh(208, 114 + (i as i32) * 32, 594, 29)
    }

    pub fn peer_editor_card() -> Rect {
        Rect::from_xywh(200, 322, 610, 202)
    }

    pub fn peer_alias_input() -> Rect {
        Rect::from_xywh(212, 368, 220, 26)
    }

    pub fn peer_host_input() -> Rect {
        Rect::from_xywh(444, 368, 200, 26)
    }

    pub fn peer_port_input() -> Rect {
        Rect::from_xywh(656, 368, 76, 26)
    }

    pub fn peer_proto_btn() -> Rect {
        Rect::from_xywh(740, 368, 58, 26)
    }

    pub fn peer_type_btn() -> Rect {
        Rect::from_xywh(212, 420, 140, 26)
    }

    pub fn peer_model_input() -> Rect {
        Rect::from_xywh(364, 420, 434, 26)
    }

    pub fn peer_save_btn() -> Rect {
        Rect::from_xywh(212, 472, 112, 30)
    }

    pub fn peer_ping_btn() -> Rect {
        Rect::from_xywh(334, 472, 112, 30)
    }

    pub fn peer_register_btn() -> Rect {
        Rect::from_xywh(456, 472, 112, 30)
    }

    pub fn peer_use_btn() -> Rect {
        Rect::from_xywh(578, 472, 118, 30)
    }

    pub fn peer_delete_btn() -> Rect {
        Rect::from_xywh(706, 472, 92, 30)
    }

    // ---- Receive / Pull view ----
    pub fn receive_fetch_btn() -> Rect {
        Rect::from_xywh(604, 44, 98, 30)
    }

    pub fn receive_download_all_btn() -> Rect {
        Rect::from_xywh(708, 44, 102, 30)
    }

    pub fn receive_pull_card() -> Rect {
        Rect::from_xywh(200, 84, 610, 76)
    }

    pub fn pull_endpoint_input() -> Rect {
        Rect::from_xywh(212, 118, 340, 28)
    }

    pub fn pull_pin_input() -> Rect {
        Rect::from_xywh(562, 118, 86, 28)
    }

    pub fn receive_stage_demo_btn() -> Rect {
        Rect::from_xywh(658, 118, 140, 28)
    }

    pub fn receive_offers_card() -> Rect {
        Rect::from_xywh(200, 168, 610, 150)
    }

    pub fn offer_row_rect(i: usize) -> Rect {
        Rect::from_xywh(208, 198 + (i as i32) * 38, 594, 34)
    }

    pub fn offer_pull_btn(i: usize) -> Rect {
        let r = Self::offer_row_rect(i);
        Rect::from_xywh(r.right - 72, r.top + 5, 66, 24)
    }

    pub fn inbox_card() -> Rect {
        Rect::from_xywh(200, 326, 610, 198)
    }

    pub fn inbox_verify_btn() -> Rect {
        Rect::from_xywh(636, 333, 82, 24)
    }

    pub fn inbox_refresh_btn() -> Rect {
        Rect::from_xywh(724, 333, 74, 24)
    }

    pub fn inbox_row_rect(i: usize) -> Rect {
        Rect::from_xywh(208, 366 + (i as i32) * 37, 594, 33)
    }

    // ---- History view ----
    pub fn history_export_btn() -> Rect {
        Rect::from_xywh(618, 44, 94, 30)
    }

    pub fn history_clear_btn() -> Rect {
        Rect::from_xywh(718, 44, 92, 30)
    }

    pub fn history_metric_card(i: usize) -> Rect {
        Rect::from_xywh(200 + (i as i32) * 206, 84, 198, 60)
    }

    pub fn history_filter_btn(f: HistoryFilter) -> Rect {
        match f {
            HistoryFilter::All => Rect::from_xywh(200, 152, 66, 26),
            HistoryFilter::Sent => Rect::from_xywh(272, 152, 70, 26),
            HistoryFilter::Received => Rect::from_xywh(348, 152, 86, 26),
            HistoryFilter::Probes => Rect::from_xywh(440, 152, 76, 26),
        }
    }

    pub fn history_prev_btn() -> Rect {
        Rect::from_xywh(748, 154, 28, 22)
    }

    pub fn history_next_btn() -> Rect {
        Rect::from_xywh(780, 154, 28, 22)
    }

    pub fn history_table_card() -> Rect {
        Rect::from_xywh(200, 186, 610, 220)
    }

    pub fn history_row_rect(i: usize) -> Rect {
        Rect::from_xywh(208, 210 + (i as i32) * 32, 594, 29)
    }

    pub fn history_inspector_card() -> Rect {
        Rect::from_xywh(200, 414, 610, 110)
    }

    pub fn history_copy_sha_btn() -> Rect {
        Rect::from_xywh(690, 422, 110, 24)
    }

    // ---- Settings view ----
    pub fn cfg_save_btn() -> Rect {
        Rect::from_xywh(604, 44, 100, 30)
    }

    pub fn cfg_check_lan_btn() -> Rect {
        Rect::from_xywh(710, 44, 100, 30)
    }

    pub fn cfg_identity_card() -> Rect {
        Rect::from_xywh(200, 84, 610, 230)
    }

    pub fn cfg_alias_input() -> Rect {
        Rect::from_xywh(216, 134, 272, 28)
    }

    pub fn cfg_model_input() -> Rect {
        Rect::from_xywh(506, 134, 288, 28)
    }

    pub fn cfg_port_input() -> Rect {
        Rect::from_xywh(216, 194, 100, 28)
    }

    pub fn cfg_proto_btn() -> Rect {
        Rect::from_xywh(328, 194, 100, 28)
    }

    pub fn cfg_pin_input() -> Rect {
        Rect::from_xywh(440, 194, 140, 28)
    }

    pub fn cfg_type_btn() -> Rect {
        Rect::from_xywh(592, 194, 202, 28)
    }

    pub fn cfg_regen_fp_btn() -> Rect {
        Rect::from_xywh(550, 272, 116, 26)
    }

    pub fn cfg_copy_fp_btn() -> Rect {
        Rect::from_xywh(672, 272, 114, 26)
    }

    pub fn cfg_network_card() -> Rect {
        Rect::from_xywh(200, 322, 610, 202)
    }

    pub fn hit_test(state: &AppState, x: i32, y: i32) -> Option<Hit> {
        // Sidebar
        for tab in Tab::ALL {
            if Self::nav_tab_rect(tab).contains_point(x, y) {
                return Some(Hit::NavTab(tab));
            }
        }
        if Self::sidebar_ping_btn().contains_point(x, y) {
            return Some(Hit::SidebarPing);
        }
        if Self::sidebar_copy_fp_btn().contains_point(x, y) {
            return Some(Hit::SidebarCopyFp);
        }

        match state.tab {
            Tab::Send => {
                if Self::send_hash_all_btn().contains_point(x, y) {
                    return Some(Hit::SendHashAll);
                }
                if Self::send_push_btn().contains_point(x, y) {
                    return Some(Hit::SendPushNow);
                }
                if Self::browser_up_btn().contains_point(x, y) {
                    return Some(Hit::BrowserUp);
                }
                if Self::browser_refresh_btn().contains_point(x, y) {
                    return Some(Hit::BrowserRefresh);
                }
                if Self::browser_new_sample_btn().contains_point(x, y) {
                    return Some(Hit::BrowserNewSample);
                }
                if Self::browser_prev_btn().contains_point(x, y) {
                    return Some(Hit::BrowserPrev);
                }
                if Self::browser_next_btn().contains_point(x, y) {
                    return Some(Hit::BrowserNext);
                }
                for i in 0..BROWSER_ROWS {
                    let idx = state.browser_scroll + i;
                    if idx < state.browser_entries.len()
                        && Self::browser_row_rect(i).contains_point(x, y)
                    {
                        return Some(Hit::BrowserRow(idx));
                    }
                }
                if Self::queue_save_btn().contains_point(x, y) {
                    return Some(Hit::QueueSaveManifest);
                }
                if Self::queue_clear_btn().contains_point(x, y) {
                    return Some(Hit::QueueClear);
                }
                if Self::queue_prev_btn().contains_point(x, y) {
                    return Some(Hit::QueuePrev);
                }
                if Self::queue_next_btn().contains_point(x, y) {
                    return Some(Hit::QueueNext);
                }
                for i in 0..QUEUE_ROWS {
                    let idx = state.queue_scroll + i;
                    if idx < state.queue.len() && Self::queue_remove_btn(i).contains_point(x, y) {
                        return Some(Hit::QueueRemove(idx));
                    }
                }
                if Self::copy_manifest_btn().contains_point(x, y) {
                    return Some(Hit::CopyManifestJson);
                }
                for i in 0..state.peers.len().min(4) {
                    if Self::quick_peer_chip(i).contains_point(x, y) {
                        return Some(Hit::QuickPeerChip(i));
                    }
                }
                if Self::send_host_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::SendHost));
                }
                if Self::send_port_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::SendPort));
                }
                if Self::send_proto_btn().contains_point(x, y) {
                    return Some(Hit::SendProtoToggle);
                }
                if Self::send_pin_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::SendPin));
                }
                if Self::send_announce_btn().contains_point(x, y) {
                    return Some(Hit::SendAnnounce);
                }
            }
            Tab::Peers => {
                if Self::peers_probe_btn().contains_point(x, y) {
                    return Some(Hit::PeersProbeSelected);
                }
                if Self::peers_add_btn().contains_point(x, y) {
                    return Some(Hit::PeersAddNew);
                }
                if Self::peers_prev_btn().contains_point(x, y) {
                    return Some(Hit::PeersPrev);
                }
                if Self::peers_next_btn().contains_point(x, y) {
                    return Some(Hit::PeersNext);
                }
                for i in 0..PEER_ROWS {
                    let idx = state.peer_scroll + i;
                    if idx < state.peers.len() && Self::peer_row_rect(i).contains_point(x, y) {
                        return Some(Hit::PeerRow(idx));
                    }
                }
                if Self::peer_alias_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::PeerAlias));
                }
                if Self::peer_host_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::PeerHost));
                }
                if Self::peer_port_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::PeerPort));
                }
                if Self::peer_proto_btn().contains_point(x, y) {
                    return Some(Hit::PeerProtoToggle);
                }
                if Self::peer_type_btn().contains_point(x, y) {
                    return Some(Hit::PeerTypeToggle);
                }
                if Self::peer_model_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::PeerModel));
                }
                if Self::peer_save_btn().contains_point(x, y) {
                    return Some(Hit::PeerSave);
                }
                if Self::peer_ping_btn().contains_point(x, y) {
                    return Some(Hit::PeerPing);
                }
                if Self::peer_register_btn().contains_point(x, y) {
                    return Some(Hit::PeerRegister);
                }
                if Self::peer_use_btn().contains_point(x, y) {
                    return Some(Hit::PeerUseInSend);
                }
                if Self::peer_delete_btn().contains_point(x, y) {
                    return Some(Hit::PeerDelete);
                }
            }
            Tab::Receive => {
                if Self::receive_fetch_btn().contains_point(x, y) {
                    return Some(Hit::ReceiveFetchOffer);
                }
                if Self::receive_download_all_btn().contains_point(x, y) {
                    return Some(Hit::ReceiveDownloadAll);
                }
                if Self::pull_endpoint_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::PullEndpoint));
                }
                if Self::pull_pin_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::PullPin));
                }
                if Self::receive_stage_demo_btn().contains_point(x, y) {
                    return Some(Hit::ReceiveStageDemo);
                }
                for i in 0..OFFER_ROWS.min(state.remote_offers.len()) {
                    if Self::offer_pull_btn(i).contains_point(x, y) {
                        return Some(Hit::ReceivePullOffer(i));
                    }
                }
                if Self::inbox_verify_btn().contains_point(x, y) {
                    return Some(Hit::InboxVerifyAll);
                }
                if Self::inbox_refresh_btn().contains_point(x, y) {
                    return Some(Hit::InboxRefresh);
                }
                for i in 0..INBOX_ROWS {
                    let idx = state.inbox_scroll + i;
                    if idx < state.inbox_entries.len()
                        && Self::inbox_row_rect(i).contains_point(x, y)
                    {
                        return Some(Hit::InboxRow(idx));
                    }
                }
            }
            Tab::History => {
                if Self::history_export_btn().contains_point(x, y) {
                    return Some(Hit::HistoryExport);
                }
                if Self::history_clear_btn().contains_point(x, y) {
                    return Some(Hit::HistoryClear);
                }
                for f in [
                    HistoryFilter::All,
                    HistoryFilter::Sent,
                    HistoryFilter::Received,
                    HistoryFilter::Probes,
                ] {
                    if Self::history_filter_btn(f).contains_point(x, y) {
                        return Some(Hit::HistoryFilter(f));
                    }
                }
                if Self::history_prev_btn().contains_point(x, y) {
                    return Some(Hit::HistoryPrev);
                }
                if Self::history_next_btn().contains_point(x, y) {
                    return Some(Hit::HistoryNext);
                }
                let filtered = state.filtered_history_indices();
                for i in 0..HISTORY_ROWS {
                    let idx = state.history_scroll + i;
                    if idx < filtered.len() && Self::history_row_rect(i).contains_point(x, y) {
                        return Some(Hit::HistoryRow(idx));
                    }
                }
                if Self::history_copy_sha_btn().contains_point(x, y) {
                    return Some(Hit::HistoryCopySha);
                }
            }
            Tab::Settings => {
                if Self::cfg_save_btn().contains_point(x, y) {
                    return Some(Hit::CfgSave);
                }
                if Self::cfg_check_lan_btn().contains_point(x, y) {
                    return Some(Hit::CfgCheckLan);
                }
                if Self::cfg_alias_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::CfgAlias));
                }
                if Self::cfg_model_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::CfgModel));
                }
                if Self::cfg_port_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::CfgPort));
                }
                if Self::cfg_proto_btn().contains_point(x, y) {
                    return Some(Hit::CfgProtoToggle);
                }
                if Self::cfg_pin_input().contains_point(x, y) {
                    return Some(Hit::Input(InputField::CfgPin));
                }
                if Self::cfg_type_btn().contains_point(x, y) {
                    return Some(Hit::CfgTypeToggle);
                }
                if Self::cfg_regen_fp_btn().contains_point(x, y) {
                    return Some(Hit::CfgRegenFp);
                }
                if Self::cfg_copy_fp_btn().contains_point(x, y) {
                    return Some(Hit::CfgCopyFp);
                }
            }
        }
        None
    }
}

// ============================================================================
// Thorough Host Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_nist_vectors_and_streaming() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let msg = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        let mut h = Sha256Hasher::new();
        for chunk in msg.chunks(7) {
            h.update(chunk);
        }
        assert_eq!(
            h.finalize_hex(),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn localsend_v2_prepare_upload_manifest_and_response_parsing() {
        let id = DeviceIdentity::default_identity();
        let files = default_starter_samples();
        let json = build_prepare_upload_json(&id, &files);
        assert!(json.contains("\"alias\":\"FreeModOS-Desk\""));
        assert!(json.contains("\"fileName\":\"release-notes.md\""));
        assert!(json.contains("\"sha256\":\""));
        assert!(json.contains("\"version\":\"2.1\""));

        let resp_json = r#"{"sessionId":"sess-9981","files":{"f1":"tok_alpha","f2":"tok_beta"}}"#;
        let parsed = parse_prepare_upload_response(resp_json).expect("valid response");
        assert_eq!(parsed.session_id, "sess-9981");
        assert_eq!(parsed.tokens.len(), 2);
        assert_eq!(parsed.tokens[0], ("f1".into(), "tok_alpha".into()));
        assert_eq!(parsed.tokens[1], ("f2".into(), "tok_beta".into()));
    }

    #[test]
    fn localsend_v2_info_and_prepare_download_parsing() {
        let info_json = r#"{
            "alias": "Studio \"Pro\"",
            "version": "2.1",
            "deviceModel": "MacBook Pro",
            "deviceType": "laptop",
            "fingerprint": "abcdef0123456789abcdef0123456789",
            "download": true
        }"#;
        let info = parse_info_json(info_json).expect("info parses");
        assert_eq!(info.alias, "Studio \"Pro\"");
        assert_eq!(info.device_type, DeviceType::Laptop);
        assert!(info.download);

        let dl_json = r#"{
            "info": {"alias": "Linux-Box", "version": "2.1", "fingerprint": "1122334455667788"},
            "sessionId": "dl-42",
            "files": {
                "a1": {"id": "a1", "fileName": "report.pdf", "size": 2048, "fileType": "application/pdf", "sha256": "deadbeef"}
            }
        }"#;
        let dl = parse_prepare_download_response(dl_json).expect("download parses");
        assert_eq!(dl.peer_alias, "Linux-Box");
        assert_eq!(dl.session_id, "dl-42");
        assert_eq!(dl.files.len(), 1);
        assert_eq!(dl.files[0].file_name, "report.pdf");
        assert_eq!(dl.files[0].size, 2048);
        assert_eq!(dl.files[0].sha256, "deadbeef");
    }

    #[test]
    fn http_request_and_chunked_response_codec() {
        let req = build_http_post_json("192.168.1.42:53317", "/api/localsend/v2/register", "{\"a\":1}");
        let req_str = core::str::from_utf8(&req).unwrap();
        assert!(req_str.starts_with("POST /api/localsend/v2/register HTTP/1.1\r\n"));
        assert!(req_str.contains("Content-Length: 7\r\n"));

        let resp = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n6\r\n{\"ok\":\r\n5\r\ntrue}\r\n0\r\n\r\n";
        let (code, body) = parse_http_response(resp).expect("chunked parse");
        assert_eq!(code, 200);
        assert_eq!(body, b"{\"ok\":true}");

        let resp_cl = b"HTTP/1.1 403 Forbidden\r\nContent-Length: 9\r\n\r\ninvalid!!EXTRA";
        let (code2, body2) = parse_http_response(resp_cl).expect("cl parse");
        assert_eq!(code2, 403);
        assert_eq!(body2, b"invalid!!");
    }

    #[test]
    fn endpoint_ipv4_mime_and_path_helpers() {
        assert_eq!(parse_ipv4("192.168.1.42"), Some([192, 168, 1, 42]));
        assert_eq!(parse_ipv4("10.0.2.2"), Some([10, 0, 2, 2]));
        assert_eq!(parse_ipv4("999.1.1.1"), None);
        assert_eq!(parse_ipv4("studio.local"), None);

        assert_eq!(
            parse_endpoint("https://192.168.1.42:53317/api", Protocol::Http),
            Some((Protocol::Https, "192.168.1.42".into(), 53317))
        );
        assert_eq!(
            parse_endpoint("10.0.2.2", Protocol::Http),
            Some((Protocol::Http, "10.0.2.2".into(), DEFAULT_PORT))
        );
        assert_eq!(guess_mime_type("notes.md"), "text/markdown");
        assert_eq!(guess_mime_type("photo.PNG"), "image/png");
        assert_eq!(sanitize_filename("../evil file?.txt"), "evil_file.txt");
        assert_eq!(parent_dir("/home/docs/work"), "/home/docs");
        assert_eq!(parent_dir("/home"), "/home");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(percent_encode_query("a b+c"), "a%20b%2Bc");
    }

    #[test]
    fn persistence_roundtrip_and_malformed_tolerance() {
        let mut id = DeviceIdentity::default_identity();
        id.alias = String::from("Lab|Station%1");
        id.port = 54000;
        id.protocol = Protocol::Https;
        id.default_pin = String::from("4242");
        let cfg = serialize_config(&id);
        let parsed = parse_config(&cfg);
        assert_eq!(parsed, id);

        let peers = default_peers();
        let peers_txt = serialize_peers(&peers);
        let parsed_peers = parse_peers(&peers_txt);
        assert_eq!(parsed_peers.len(), peers.len());
        assert_eq!(parsed_peers[0].alias, peers[0].alias);
        assert_eq!(parsed_peers[1].host, "10.0.2.2");

        // Malformed lines are silently skipped without panic
        assert!(parse_peers("broken_line\n||\n").is_empty());

        let hist = default_history();
        let hist_txt = serialize_history(&hist);
        let parsed_hist = parse_history(&hist_txt);
        assert_eq!(parsed_hist.len(), hist.len());
        assert_eq!(parsed_hist[0].sha256, hist[0].sha256);
    }

    #[test]
    fn state_machine_queue_peers_and_inputs() {
        let mut st = AppState::new();
        assert_eq!(st.queue.len(), 3);
        assert_eq!(st.peers.len(), 4);

        // Toggle off an already queued starter file, then queue it back
        let initial_path = st.browser_entries[0].full_path.clone();
        assert!(st.is_path_queued(&initial_path));
        st.toggle_queue_browser_entry(0);
        assert!(!st.is_path_queued(&initial_path));
        assert_eq!(st.queue.len(), 2);
        st.toggle_queue_browser_entry(0);
        assert!(st.is_path_queued(&initial_path));
        assert_eq!(st.queue.len(), 3);

        // Peer creation, editing, and deletion
        st.add_new_peer_draft();
        assert_eq!(st.peers.len(), 5);
        st.edit_peer_alias = String::from("Test-Node");
        st.edit_peer_host = String::from("192.168.1.222");
        st.edit_peer_port = String::from("53318");
        assert!(st.save_edited_peer());
        assert_eq!(st.active_peer().unwrap().alias, "Test-Node");
        assert_eq!(st.send_host, "192.168.1.222");
        assert_eq!(st.send_port, "53318");
        assert!(st.delete_selected_peer());
        assert_eq!(st.peers.len(), 4);

        // Digit-only port field rejects letters
        st.focused_input = Some(InputField::SendPort);
        let before = st.send_port.clone();
        assert!(!st.type_char('a'));
        assert_eq!(st.send_port, before);
        assert!(st.backspace());
        assert!(st.type_char('9'));

        // Direct set_input_value enforces digits_only and max_len, and reverse focus cycling works
        st.set_input_value(InputField::SendPort, "53x31999");
        assert_eq!(st.send_port, "53319");
        st.cycle_focus_reverse();
        assert_eq!(st.focused_input, Some(InputField::SendHost));
        assert!(st.clear_focused_input());
        assert!(st.send_host.is_empty());

        // Manifest preview must not produce quadruple dots ("....")
        let preview = build_manifest_preview_lines(&st.identity, &st.queue);
        assert_eq!(preview.len(), 4);
        assert!(!preview[2].contains("...."), "unexpected quadruple dots in {}", preview[2]);

        // History filter cycling wraps cleanly
        assert_eq!(HistoryFilter::All.next(), HistoryFilter::Sent);
        assert_eq!(HistoryFilter::All.prev(), HistoryFilter::Probes);
    }

    #[test]
    fn layout_bounds_and_hit_testing() {
        let mut st = AppState::new();
        let win_bounds = Rect::from_xywh(0, 0, WIN_W as i32, WIN_H as i32);

        // Every nav tab fits inside sidebar and resolves via hit_test
        for tab in Tab::ALL {
            let r = Layout::nav_tab_rect(tab);
            assert_eq!(r.intersect(Layout::sidebar_rect()), r);
            assert_eq!(
                Layout::hit_test(&st, (r.left + r.right) / 2, (r.top + r.bottom) / 2),
                Some(Hit::NavTab(tab))
            );
        }

        // Send tab key buttons fit in window and hit-test accurately
        let hash_r = Layout::send_hash_all_btn();
        let send_r = Layout::send_push_btn();
        assert_eq!(hash_r.intersect(win_bounds), hash_r);
        assert_eq!(send_r.intersect(win_bounds), send_r);
        assert_eq!(
            Layout::hit_test(&st, (hash_r.left + hash_r.right) / 2, (hash_r.top + hash_r.bottom) / 2),
            Some(Hit::SendHashAll)
        );
        assert_eq!(
            Layout::hit_test(&st, (send_r.left + send_r.right) / 2, (send_r.top + send_r.bottom) / 2),
            Some(Hit::SendPushNow)
        );

        // Switch to Peers tab and verify row & Save button hit-testing
        st.tab = Tab::Peers;
        let row0 = Layout::peer_row_rect(0);
        assert_eq!(
            Layout::hit_test(&st, row0.left + 20, row0.top + 10),
            Some(Hit::PeerRow(0))
        );
        let save_r = Layout::peer_save_btn();
        assert_eq!(
            Layout::hit_test(&st, save_r.left + 10, save_r.top + 10),
            Some(Hit::PeerSave)
        );

        // Switch to Receive tab and verify Demo Stage hit-testing
        st.tab = Tab::Receive;
        let demo_r = Layout::receive_stage_demo_btn();
        assert_eq!(
            Layout::hit_test(&st, demo_r.left + 10, demo_r.top + 10),
            Some(Hit::ReceiveStageDemo)
        );

        // Switch to History & Settings tabs
        st.tab = Tab::History;
        let f_sent = Layout::history_filter_btn(HistoryFilter::Sent);
        assert_eq!(
            Layout::hit_test(&st, f_sent.left + 10, f_sent.top + 10),
            Some(Hit::HistoryFilter(HistoryFilter::Sent))
        );

        st.tab = Tab::Settings;
        let lan_r = Layout::cfg_check_lan_btn();
        assert_eq!(
            Layout::hit_test(&st, lan_r.left + 10, lan_r.top + 10),
            Some(Hit::CfgCheckLan)
        );
    }
}
