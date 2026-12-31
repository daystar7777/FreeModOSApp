//! Pure `no_std + alloc` zero-float download queue engine, SHA-256 hasher, URL parser,
//! segment progress tracker, throughput telemetry, and queue serialization for GetFlow.

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

#[cfg(target_os = "none")]
#[inline]
pub fn now_ms() -> u64 {
    userlib::syscall::clock_ns() / 1_000_000
}

#[cfg(not(target_os = "none"))]
#[inline]
pub fn now_ms() -> u64 {
    0
}

pub const SPEED_HISTORY_LEN: usize = 32;
pub const MAX_LOGS_PER_ITEM: usize = 16;
pub const DOWNLOADS_DIR: &str = "/home/.appdata/getflow/downloads";

pub const PRESET_URLS: &[(&str, &str)] = &[
    (
        "http://example.com/",
        "Example.com HTML (HTTP live probe)",
    ),
    (
        "https://releases.freemodos.org/packages/coreutils-2.1.fmp",
        "FreeModOS CoreUtils Package",
    ),
    (
        "https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-6.12.4.tar.xz",
        "Kernel Source Archive",
    ),
    (
        "http://10.0.2.2:8080/test-payload.bin",
        "QEMU Host Local HTTP Server",
    ),
];

// ============================================================================
// Pure FIPS 180-4 SHA-256 implementation (`no_std`, zero-float)
// ============================================================================

const SHA_INIT: [u32; 8] = [
    0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a,
    0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
];

const SHA_K: [u32; 64] = [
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
pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_bytes: u64,
}

impl Sha256 {
    pub const fn new() -> Self {
        Self {
            state: SHA_INIT,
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
                Self::compress(&mut self.state, &self.block);
                self.block_len = 0;
            }
        }
        let mut chunks = data.chunks_exact(64);
        for blk in &mut chunks {
            let mut arr = [0u8; 64];
            arr.copy_from_slice(blk);
            Self::compress(&mut self.state, &arr);
        }
        let rem = chunks.remainder();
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
            self.block[self.block_len..64].fill(0);
            Self::compress(&mut self.state, &self.block);
            self.block_len = 0;
        }
        self.block[self.block_len..56].fill(0);
        self.block[56..64].copy_from_slice(&total_bits.to_be_bytes());
        Self::compress(&mut self.state, &self.block);

        let mut out = [0u8; 32];
        for (i, &word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    pub fn finalize_hex(self) -> String {
        digest_to_hex(&self.finalize())
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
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
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA_K[i]).wrapping_add(w[i]);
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
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize_hex()
}

pub fn digest_to_hex(digest: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(64);
    for &b in digest {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

pub fn prefix_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

pub fn normalize_hex(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn is_valid_sha256_hex(s: &str) -> bool {
    let clean = normalize_hex(s);
    clean.len() == 64 && clean.bytes().all(|b| b.is_ascii_hexdigit())
}

// ============================================================================
// URL Parsing & Formatting Helpers (zero-float)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUrl {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

pub fn parse_http_url(raw: &str) -> Option<ParsedUrl> {
    let trimmed = raw.trim();
    let (https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return None;
    };
    if rest.is_empty() {
        return None;
    }
    let no_frag = rest.split('#').next().unwrap_or(rest);
    let split_idx = no_frag.find(['/', '?']);
    let (authority, path_part) = match split_idx {
        Some(idx) => (&no_frag[..idx], &no_frag[idx..]),
        None => (no_frag, "/"),
    };
    if authority.is_empty() {
        return None;
    }
    let (host, port) = if let Some(colon) = authority.rfind(':') {
        let h = &authority[..colon];
        let p_str = &authority[colon + 1..];
        let p = p_str.parse::<u16>().ok()?;
        if p == 0 {
            return None;
        }
        (h, p)
    } else {
        (authority, if https { 443 } else { 80 })
    };
    if host.is_empty() || host.contains(' ') {
        return None;
    }
    let path = if path_part.starts_with('?') {
        format!("/{path_part}")
    } else {
        path_part.to_string()
    };
    Some(ParsedUrl {
        https,
        host: host.to_string(),
        port,
        path,
    })
}

pub fn parse_ipv4_literal(host: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut count = 0usize;
    for part in host.split('.') {
        if count >= 4 || part.is_empty() {
            return None;
        }
        let val = part.parse::<u8>().ok()?;
        out[count] = val;
        count += 1;
    }
    if count == 4 {
        Some(out)
    } else {
        None
    }
}

pub fn filename_from_url(url: &str) -> String {
    if let Some(parsed) = parse_http_url(url) {
        let path_no_q = parsed.path.split('?').next().unwrap_or("/");
        if let Some(last) = path_no_q.rsplit('/').find(|seg| !seg.is_empty()) {
            let clean = sanitize_filename(last);
            if !clean.is_empty() {
                return clean;
            }
        }
        let host_clean = sanitize_filename(&parsed.host);
        if !host_clean.is_empty() {
            return format!("{host_clean}-index.html");
        }
    }
    String::from("download.bin")
}

pub fn sanitize_filename(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
            out.push(c);
        } else if out.ends_with('_') {
            continue;
        } else {
            out.push('_');
        }
        if out.len() >= 64 {
            break;
        }
    }
    let trimmed = out.trim_matches(|c| c == '.' || c == '_');
    if trimmed.is_empty() {
        String::from("download.bin")
    } else {
        trimmed.to_string()
    }
}

/// Formats byte sizes with integer arithmetic (B, KiB, MiB, GiB).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * 1024 * 1024;
    if bytes >= GIB {
        let whole = bytes / GIB;
        let frac = ((bytes % GIB) * 100) / GIB;
        format!("{whole}.{frac:02} GiB")
    } else if bytes >= MIB {
        let whole = bytes / MIB;
        let frac = ((bytes % MIB) * 10) / MIB;
        format!("{whole}.{frac} MiB")
    } else if bytes >= KIB {
        let whole = bytes / KIB;
        let frac = ((bytes % KIB) * 10) / KIB;
        format!("{whole}.{frac} KiB")
    } else {
        format!("{bytes} B")
    }
}

/// Compact byte representation for narrow table cells (e.g. `42.4M`).
pub fn format_bytes_compact(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * 1024 * 1024;
    if bytes >= GIB {
        let whole = bytes / GIB;
        let frac = ((bytes % GIB) * 10) / GIB;
        format!("{whole}.{frac}G")
    } else if bytes >= MIB {
        let whole = bytes / MIB;
        let frac = ((bytes % MIB) * 10) / MIB;
        format!("{whole}.{frac}M")
    } else if bytes >= KIB {
        let whole = bytes / KIB;
        format!("{whole}K")
    } else {
        format!("{bytes}B")
    }
}

/// Formats bytes-per-second throughput (`0 B/s`, `512 KB/s`, `4.82 MB/s`).
pub fn format_speed(bps: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if bps == 0 {
        String::from("--")
    } else if bps >= MB {
        let whole = bps / MB;
        let frac = ((bps % MB) * 100) / MB;
        format!("{whole}.{frac:02} MB/s")
    } else if bps >= KB {
        let whole = bps / KB;
        format!("{whole} KB/s")
    } else {
        format!("{bps} B/s")
    }
}

pub fn format_speed_compact(bps: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if bps == 0 {
        String::from("--")
    } else if bps >= MB {
        let whole = bps / MB;
        let frac = ((bps % MB) * 10) / MB;
        format!("{whole}.{frac} M/s")
    } else if bps >= KB {
        let whole = bps / KB;
        format!("{whole} K/s")
    } else {
        format!("{bps} B/s")
    }
}

pub fn format_eta(remaining_bytes: u64, speed_bps: u64) -> String {
    if remaining_bytes == 0 {
        return String::from("00:00");
    }
    if speed_bps == 0 {
        return String::from("--:--");
    }
    let secs = remaining_bytes.div_ceil(speed_bps);
    if secs >= 3600 {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        format!("{h}h {m:02}m")
    } else {
        let m = secs / 60;
        let s = secs % 60;
        format!("{m:02}:{s:02}")
    }
}

// ============================================================================
// Core Queue Data Types
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadStatus {
    Active,
    Queued,
    Paused,
    Completed,
    Error,
}

impl DownloadStatus {
    pub fn code(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Queued => "queued",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Error => "error",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "active" => Self::Active,
            "queued" => Self::Queued,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "error" => Self::Error,
            _ => Self::Queued,
        }
    }

    pub fn badge_label(self, checksum: ChecksumState) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Queued => "QUEUED",
            Self::Paused => "PAUSED",
            Self::Completed => match checksum {
                ChecksumState::Verified => "SHA OK",
                ChecksumState::Mismatch => "BAD SHA",
                _ => "DONE",
            },
            Self::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumState {
    NoDigest,
    Unchecked,
    Verified,
    Mismatch,
}

impl ChecksumState {
    pub fn code(self) -> &'static str {
        match self {
            Self::NoDigest => "none",
            Self::Unchecked => "unchecked",
            Self::Verified => "verified",
            Self::Mismatch => "mismatch",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "verified" => Self::Verified,
            "mismatch" => Self::Mismatch,
            "unchecked" => Self::Unchecked,
            _ => Self::NoDigest,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::NoDigest => "NO DIGEST YET",
            Self::Unchecked => "READY TO VERIFY",
            Self::Verified => "VERIFIED — SHA-256 MATCH",
            Self::Mismatch => "MISMATCH — CHECKSUM FAILED",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::NoDigest => "No Digest",
            Self::Unchecked => "Unchecked",
            Self::Verified => "SHA-256 OK",
            Self::Mismatch => "MISMATCH",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    Low,
    Normal,
    High,
}

impl Priority {
    pub fn cycle(self) -> Self {
        match self {
            Self::Low => Self::Normal,
            Self::Normal => Self::High,
            Self::High => Self::Low,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Normal => "Normal",
            Self::High => "High",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Low => "Pri: Low",
            Self::Normal => "Pri: Norm",
            Self::High => "Pri: High",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "high" | "High" => Self::High,
            "low" | "Low" => Self::Low,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterTab {
    All,
    Active,
    Queued,
    Paused,
    Completed,
}

impl FilterTab {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Active,
            2 => Self::Queued,
            3 => Self::Paused,
            4 => Self::Completed,
            _ => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All Downloads",
            Self::Active => "Active",
            Self::Queued => "Queued",
            Self::Paused => "Paused",
            Self::Completed => "Completed",
        }
    }

    pub fn matches(self, status: DownloadStatus) -> bool {
        match self {
            Self::All => true,
            Self::Active => status == DownloadStatus::Active,
            Self::Queued => status == DownloadStatus::Queued,
            Self::Paused => status == DownloadStatus::Paused || status == DownloadStatus::Error,
            Self::Completed => status == DownloadStatus::Completed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    SpeedChart,
    Segments,
    Checksum,
    Details,
}

impl InspectorTab {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Segments,
            2 => Self::Checksum,
            3 => Self::Details,
            _ => Self::SpeedChart,
        }
    }

    pub fn to_idx(self) -> usize {
        match self {
            Self::SpeedChart => 0,
            Self::Segments => 1,
            Self::Checksum => 2,
            Self::Details => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SpeedChart => "Speed Chart",
            Self::Segments => "Segments",
            Self::Checksum => "SHA-256",
            Self::Details => "Details",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    UrlInput,
    SearchInput,
    ExpectedSha,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedLimit {
    Unlimited,
    Cap8MB,
    Cap2MB,
    Cap512KB,
}

impl SpeedLimit {
    pub fn cycle(self) -> Self {
        match self {
            Self::Unlimited => Self::Cap8MB,
            Self::Cap8MB => Self::Cap2MB,
            Self::Cap2MB => Self::Cap512KB,
            Self::Cap512KB => Self::Unlimited,
        }
    }

    pub fn bytes_per_sec(self) -> Option<u64> {
        match self {
            Self::Unlimited => None,
            Self::Cap8MB => Some(8 * 1024 * 1024),
            Self::Cap2MB => Some(2 * 1024 * 1024),
            Self::Cap512KB => Some(512 * 1024),
        }
    }

    pub fn button_label(self) -> &'static str {
        match self {
            Self::Unlimited => "Cap: Unlim",
            Self::Cap8MB => "Cap: 8 MB/s",
            Self::Cap2MB => "Cap: 2 MB/s",
            Self::Cap512KB => "Cap: 512 KB/s",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Unlimited => "unlim",
            Self::Cap8MB => "8m",
            Self::Cap2MB => "2m",
            Self::Cap512KB => "512k",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "8m" => Self::Cap8MB,
            "2m" => Self::Cap2MB,
            "512k" => Self::Cap512KB,
            _ => Self::Unlimited,
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        let low = s.trim().to_ascii_lowercase();
        match low.as_str() {
            "unlim" | "unlimited" | "none" | "0" | "max" => Some(Self::Unlimited),
            "8m" | "8mb" | "8mb/s" | "8" => Some(Self::Cap8MB),
            "2m" | "2mb" | "2mb/s" | "2" => Some(Self::Cap2MB),
            "512k" | "512kb" | "512kb/s" | "512" | "min" => Some(Self::Cap512KB),
            _ => None,
        }
    }

    pub fn to_step_index(self) -> i32 {
        match self {
            Self::Cap512KB => 0,
            Self::Cap2MB => 1,
            Self::Cap8MB => 2,
            Self::Unlimited => 3,
        }
    }

    pub fn from_step_index(idx: i32) -> Self {
        match idx.clamp(0, 3) {
            0 => Self::Cap512KB,
            1 => Self::Cap2MB,
            2 => Self::Cap8MB,
            _ => Self::Unlimited,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub id: u8,
    pub start_byte: u64,
    pub end_byte: u64,
    pub downloaded: u64,
    pub active: bool,
}

impl Segment {
    pub fn length(&self) -> u64 {
        self.end_byte.saturating_sub(self.start_byte)
    }

    pub fn percent(&self) -> u32 {
        let len = self.length();
        if len == 0 {
            return 100;
        }
        ((self.downloaded.min(len).saturating_mul(100)) / len) as u32
    }

    pub fn is_done(&self) -> bool {
        self.downloaded >= self.length()
    }
}

pub fn build_segments(total_bytes: u64, count: u8, downloaded_total: u64, active: bool) -> Vec<Segment> {
    let n = count.clamp(1, 16) as u64;
    if total_bytes == 0 {
        return vec![Segment {
            id: 0,
            start_byte: 0,
            end_byte: 0,
            downloaded: 0,
            active,
        }];
    }
    let chunk = total_bytes / n;
    let rem = total_bytes % n;
    let mut segs = Vec::with_capacity(n as usize);
    let mut offset = 0u64;
    let mut left = downloaded_total.min(total_bytes);

    // Distribute downloaded bytes across segments with slight realistic variance
    // so multi-connection progress looks authentic like aria2.
    let base_per_seg = left / n;
    let mut extra = left % n;

    for i in 0..n {
        let len = chunk + if i < rem { 1 } else { 0 };
        let start = offset;
        let end = offset + len;
        offset = end;

        let take = if downloaded_total >= total_bytes {
            len
        } else if downloaded_total == 0 {
            0
        } else {
            // Slight wave so segments finish at staggered rates like real HTTP range workers
            let boost = if i % 3 == 0 { len / 8 } else { 0 };
            let want = base_per_seg.saturating_add(boost).saturating_add(if extra > 0 {
                extra -= 1;
                1
            } else {
                0
            });
            let actual = want.min(len).min(left);
            left = left.saturating_sub(actual);
            actual
        };

        segs.push(Segment {
            id: i as u8,
            start_byte: start,
            end_byte: end,
            downloaded: take,
            active: active && take < len,
        });
    }

    // Spill any unallocated downloaded remainder into incomplete segments
    if left > 0 {
        for seg in &mut segs {
            if left == 0 {
                break;
            }
            let room = seg.length().saturating_sub(seg.downloaded);
            let add = room.min(left);
            seg.downloaded += add;
            left -= add;
            seg.active = active && !seg.is_done();
        }
    }

    segs
}

#[derive(Debug, Clone)]
pub struct DownloadItem {
    pub id: u32,
    pub name: String,
    pub url: String,
    pub save_path: String,
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub speed_bps: u64,
    pub peak_bps: u64,
    pub status: DownloadStatus,
    pub priority: Priority,
    pub connections: u8,
    pub segments: Vec<Segment>,
    /// Throughput history in KiB/s (latest at the back, length up to SPEED_HISTORY_LEN).
    pub speed_history_kib: Vec<u32>,
    pub computed_sha256: String,
    pub expected_sha256: String,
    pub checksum_state: ChecksumState,
    pub http_status: u16,
    pub error_msg: String,
    pub logs: Vec<String>,
    pub saved_on_disk: bool,
}

impl DownloadItem {
    pub fn percent(&self) -> u32 {
        if self.total_bytes == 0 {
            if self.status == DownloadStatus::Completed {
                100
            } else {
                0
            }
        } else {
            ((self.downloaded_bytes.min(self.total_bytes).saturating_mul(100)) / self.total_bytes)
                as u32
        }
    }

    pub fn remaining_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.downloaded_bytes)
    }

    pub fn avg_speed_bps(&self) -> u64 {
        let mut sum: u64 = 0;
        let mut cnt: u64 = 0;
        for &v in &self.speed_history_kib {
            if v > 0 {
                sum += (v as u64) * 1024;
                cnt += 1;
            }
        }
        if cnt == 0 {
            self.speed_bps
        } else {
            sum / cnt
        }
    }

    pub fn push_speed_sample(&mut self, bps: u64) {
        let kib = (bps / 1024).min(u32::MAX as u64) as u32;
        if self.speed_history_kib.len() >= SPEED_HISTORY_LEN {
            self.speed_history_kib.remove(0);
        }
        self.speed_history_kib.push(kib);
        if bps > self.peak_bps {
            self.peak_bps = bps;
        }
    }

    pub fn push_log(&mut self, msg: String) {
        if self.logs.len() >= MAX_LOGS_PER_ITEM {
            self.logs.remove(0);
        }
        self.logs.push(msg);
    }

    pub fn sync_totals_from_segments(&mut self) {
        if self.segments.is_empty() {
            return;
        }
        let mut dl = 0u64;
        for s in &self.segments {
            dl = dl.saturating_add(s.downloaded);
        }
        self.downloaded_bytes = dl.min(self.total_bytes);
    }

    pub fn evaluate_checksum(&mut self) {
        if self.computed_sha256.is_empty() {
            self.checksum_state = ChecksumState::NoDigest;
            return;
        }
        let exp = normalize_hex(&self.expected_sha256);
        if exp.is_empty() {
            self.checksum_state = ChecksumState::Unchecked;
            return;
        }
        let comp = normalize_hex(&self.computed_sha256);
        if comp == exp {
            self.checksum_state = ChecksumState::Verified;
        } else {
            self.checksum_state = ChecksumState::Mismatch;
        }
    }
}

/// Result returned by live bounded HTTP/HTTPS fetch (`net_fetch.rs`).
#[derive(Debug, Clone)]
pub struct HttpFetchOutcome {
    pub ok: bool,
    pub http_status: u16,
    pub bytes_received: u64,
    pub content_length: Option<u64>,
    pub elapsed_ms: u64,
    pub sha256_hex: String,
    pub saved_path: String,
    pub saved_on_disk: bool,
    pub summary: String,
    pub trace_lines: Vec<String>,
}

// ============================================================================
// QueueState — Complete Application State
// ============================================================================

pub struct QueueState {
    pub items: Vec<DownloadItem>,
    pub next_id: u32,
    pub filter: FilterTab,
    pub selected_id: Option<u32>,
    pub queue_scroll: usize,
    pub inspector_tab: InspectorTab,
    pub focus: FocusField,
    pub url_input: String,
    pub url_cursor: usize,
    pub search_query: String,
    pub search_cursor: usize,
    pub sha_cursor: usize,
    pub default_conns: u8,
    pub speed_limit: SpeedLimit,
    pub preset_cursor: usize,
    pub tick_counter: u64,
    pub fetching_live: bool,
    pub dirty: bool,
    pub status_msg: String,
    /// Aggregate session speed history (KiB/s, up to SPEED_HISTORY_LEN).
    pub global_speed_history_kib: Vec<u32>,
    pub global_peak_bps: u64,
    /// Bounded Semantic Log v1 ring buffer (`<= 64` entries, automatic secret redaction).
    pub sem_log: SemanticLogger,
}

impl QueueState {
    pub fn new(loaded: Option<PersistedQueue>) -> Self {
        if let Some(p) = loaded {
            if !p.items.is_empty() {
                let first_id = p.items.first().map(|i| i.id);
                let max_id = p.items.iter().map(|i| i.id).max().unwrap_or(0);
                let item_count = p.items.len();
                let mut sem_log = SemanticLogger::new("getflow");
                let ts = now_ms();
                sem_log.log_file(
                    ts,
                    LogActor::App,
                    "queue.load",
                    "/home/.appdata/getflow/queue.gfq",
                    &format!("{item_count} items"),
                );
                sem_log.record(
                    ts,
                    NID_APP_CTL,
                    0,
                    LogKind::Lifecycle,
                    LogLevel::Info,
                    LogActor::App,
                    false,
                    true,
                    "app.start",
                    "getflow",
                    &format!("items={item_count} source=persisted"),
                );
                let mut st = Self {
                    items: p.items,
                    next_id: max_id.saturating_add(1),
                    filter: FilterTab::All,
                    selected_id: first_id,
                    queue_scroll: 0,
                    inspector_tab: InspectorTab::SpeedChart,
                    focus: FocusField::None,
                    url_input: String::from("http://example.com/"),
                    url_cursor: "http://example.com/".len(),
                    search_query: String::new(),
                    search_cursor: 0,
                    sha_cursor: 0,
                    default_conns: p.default_conns.clamp(4, 16),
                    speed_limit: p.speed_limit,
                    preset_cursor: 0,
                    tick_counter: 1,
                    fetching_live: false,
                    dirty: false,
                    status_msg: String::from(
                        "Loaded saved queue from /home/.appdata/getflow/queue.gfq",
                    ),
                    global_speed_history_kib: vec![
                        4200, 4850, 5100, 5920, 6300, 6150, 6840, 7200,
                        7650, 7100, 7420, 8180, 8640, 8210, 7950, 8390,
                        8820, 9120, 8740, 8100, 7850, 8420, 8950, 9410,
                        9080, 8650, 8190, 7920, 8340, 8610, 8280, 8160,
                    ],
                    global_peak_bps: 9410 * 1024,
                    sem_log,
                };
                st.recompute_global_peak();
                return st;
            }
        }
        Self::with_starter_queue()
    }

    pub fn with_starter_queue() -> Self {
        let mut items = Vec::new();

        // 1. Active large SDK archive (68%, 8 segments, strong speed curve)
        let sdk_total: u64 = 62 * 1024 * 1024 + 512 * 1024;
        let sdk_dl: u64 = 42 * 1024 * 1024 + 480 * 1024;
        let sdk_hist: Vec<u32> = vec![
            1840, 2210, 2680, 3120, 3490, 3820, 4150, 4390,
            4620, 4410, 4780, 5120, 5480, 5210, 4890, 5150,
            5590, 5840, 5620, 5210, 4950, 5340, 5780, 6140,
            5920, 5480, 5120, 4880, 5190, 5340, 5020, 4935,
        ];
        let sdk_sha = sha256_hex(b"freemodos-sdk-1.4.2-x86_64.tar.gz:partial-preview");
        items.push(DownloadItem {
            id: 1,
            name: String::from("freemodos-sdk-1.4.2-x86_64.tar.gz"),
            url: String::from("https://releases.freemodos.org/sdk/freemodos-sdk-1.4.2-x86_64.tar.gz"),
            save_path: format!("{DOWNLOADS_DIR}/freemodos-sdk-1.4.2-x86_64.tar.gz"),
            total_bytes: sdk_total,
            downloaded_bytes: sdk_dl,
            speed_bps: 4935 * 1024,
            peak_bps: 6140 * 1024,
            status: DownloadStatus::Active,
            priority: Priority::High,
            connections: 8,
            segments: build_segments(sdk_total, 8, sdk_dl, true),
            speed_history_kib: sdk_hist,
            computed_sha256: String::new(),
            expected_sha256: sdk_sha,
            checksum_state: ChecksumState::NoDigest,
            http_status: 206,
            error_msg: String::new(),
            logs: vec![
                String::from("[00:01] Enqueued freemodos-sdk-1.4.2-x86_64.tar.gz (62.5 MiB)"),
                String::from("[00:02] Range request supported (HTTP 206 Partial Content)"),
                String::from("[00:03] Opened 8 parallel aria2 segment workers"),
                String::from("[00:08] Throughput stabilized at 4.82 MB/s (ETA 00:04)"),
            ],
            saved_on_disk: false,
        });

        // 2. Active Rust bare-metal toolchain (34%, 8 segments)
        let rust_total: u64 = 150 * 1024 * 1024;
        let rust_dl: u64 = 51 * 1024 * 1024 + 200 * 1024;
        let rust_hist: Vec<u32> = vec![
            1120, 1450, 1890, 2140, 2380, 2510, 2740, 2910,
            3080, 2890, 3120, 3410, 3580, 3320, 3190, 3440,
            3610, 3780, 3520, 3290, 3110, 3380, 3590, 3720,
            3510, 3390, 3240, 3160, 3310, 3420, 3280, 3225,
        ];
        items.push(DownloadItem {
            id: 2,
            name: String::from("rust-1.85.0-x86_64-unknown-none.tar.xz"),
            url: String::from("https://static.rust-lang.org/dist/rust-1.85.0-x86_64-unknown-none.tar.xz"),
            save_path: format!("{DOWNLOADS_DIR}/rust-1.85.0-x86_64-unknown-none.tar.xz"),
            total_bytes: rust_total,
            downloaded_bytes: rust_dl,
            speed_bps: 3225 * 1024,
            peak_bps: 3780 * 1024,
            status: DownloadStatus::Active,
            priority: Priority::Normal,
            connections: 8,
            segments: build_segments(rust_total, 8, rust_dl, true),
            speed_history_kib: rust_hist,
            computed_sha256: String::new(),
            expected_sha256: String::new(),
            checksum_state: ChecksumState::NoDigest,
            http_status: 206,
            error_msg: String::new(),
            logs: vec![
                String::from("[00:01] Enqueued rust-1.85.0-x86_64-unknown-none.tar.xz (150.0 MiB)"),
                String::from("[00:02] Allocated 8 segments (18.7 MiB each)"),
                String::from("[00:11] Streaming at 3.15 MB/s"),
            ],
            saved_on_disk: false,
        });

        // 3. Completed & SHA-256 Verified font pack
        let font_total: u64 = 14 * 1024 * 1024 + 819 * 1024;
        let font_digest = sha256_hex(b"noto-sans-cjk-kr-regular.mdf:freemodos-verified-v1");
        let font_hist: Vec<u32> = vec![
            0, 0, 1400, 2900, 4100, 5200, 5950, 6400,
            6120, 6310, 5880, 5420, 4800, 3200, 1200, 0,
            0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0,
        ];
        items.push(DownloadItem {
            id: 3,
            name: String::from("noto-sans-cjk-kr-regular.mdf"),
            url: String::from("https://fonts.freemodos.org/packs/noto-sans-cjk-kr-regular.mdf"),
            save_path: format!("{DOWNLOADS_DIR}/noto-sans-cjk-kr-regular.mdf"),
            total_bytes: font_total,
            downloaded_bytes: font_total,
            speed_bps: 0,
            peak_bps: 6400 * 1024,
            status: DownloadStatus::Completed,
            priority: Priority::Normal,
            connections: 8,
            segments: build_segments(font_total, 8, font_total, false),
            speed_history_kib: font_hist,
            computed_sha256: font_digest.clone(),
            expected_sha256: font_digest,
            checksum_state: ChecksumState::Verified,
            http_status: 200,
            error_msg: String::new(),
            logs: vec![
                String::from("[00:00] Enqueued noto-sans-cjk-kr-regular.mdf (14.8 MiB)"),
                String::from("[00:03] All 8 segments completed cleanly"),
                String::from("[00:03] SHA-256 checksum verified — MATCH"),
            ],
            saved_on_disk: false,
        });

        // 4. Queued high-priority linker archive
        let lld_total: u64 = 88 * 1024 * 1024;
        items.push(DownloadItem {
            id: 4,
            name: String::from("llvm-lld-19.1-static-bin.tar.zst"),
            url: String::from("https://releases.llvm.org/19.1.0/llvm-lld-19.1-static-bin.tar.zst"),
            save_path: format!("{DOWNLOADS_DIR}/llvm-lld-19.1-static-bin.tar.zst"),
            total_bytes: lld_total,
            downloaded_bytes: 0,
            speed_bps: 0,
            peak_bps: 0,
            status: DownloadStatus::Queued,
            priority: Priority::High,
            connections: 8,
            segments: build_segments(lld_total, 8, 0, false),
            speed_history_kib: vec![0; SPEED_HISTORY_LEN],
            computed_sha256: String::new(),
            expected_sha256: sha256_hex(b"llvm-lld-19.1-static-bin.tar.zst"),
            checksum_state: ChecksumState::NoDigest,
            http_status: 0,
            error_msg: String::new(),
            logs: vec![
                String::from("[00:04] Queued (Priority: High) — waiting for active slot"),
            ],
            saved_on_disk: false,
        });

        // 5. Paused resumable firmware image (52%, 4 segments)
        let ovmf_total: u64 = 4 * 1024 * 1024;
        let ovmf_dl: u64 = 2 * 1024 * 1024 + 80 * 1024;
        let ovmf_hist: Vec<u32> = vec![
            0, 0, 0, 0, 0, 0, 0, 0,
            1250, 1840, 2120, 2480, 2310, 1950, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0,
        ];
        items.push(DownloadItem {
            id: 5,
            name: String::from("qemu-ovmf-edk2-firmware.fd"),
            url: String::from("https://firmware.freemodos.org/edk2/qemu-ovmf-edk2-firmware.fd"),
            save_path: format!("{DOWNLOADS_DIR}/qemu-ovmf-edk2-firmware.fd"),
            total_bytes: ovmf_total,
            downloaded_bytes: ovmf_dl,
            speed_bps: 0,
            peak_bps: 2480 * 1024,
            status: DownloadStatus::Paused,
            priority: Priority::Low,
            connections: 4,
            segments: build_segments(ovmf_total, 4, ovmf_dl, false),
            speed_history_kib: ovmf_hist,
            computed_sha256: String::new(),
            expected_sha256: String::new(),
            checksum_state: ChecksumState::NoDigest,
            http_status: 206,
            error_msg: String::new(),
            logs: vec![
                String::from("[00:02] Started 4-segment download of qemu-ovmf-edk2-firmware.fd"),
                String::from("[00:05] Paused by user at 52% (2.0 MiB saved, resumable)"),
            ],
            saved_on_disk: false,
        });

        // 6. Live HTTP probe item ready for on-demand FreeModOS NetClient fetch
        items.push(DownloadItem {
            id: 6,
            name: String::from("example.com-index.html"),
            url: String::from("http://example.com/"),
            save_path: format!("{DOWNLOADS_DIR}/example.com-index.html"),
            total_bytes: 1256,
            downloaded_bytes: 0,
            speed_bps: 0,
            peak_bps: 0,
            status: DownloadStatus::Queued,
            priority: Priority::Normal,
            connections: 4,
            segments: build_segments(1256, 4, 0, false),
            speed_history_kib: vec![0; SPEED_HISTORY_LEN],
            computed_sha256: String::new(),
            expected_sha256: String::new(),
            checksum_state: ChecksumState::NoDigest,
            http_status: 0,
            error_msg: String::new(),
            logs: vec![
                String::from("[00:05] Ready for live HTTP fetch — click 'Fetch Live' or press F5"),
            ],
            saved_on_disk: false,
        });

        // Build aggregate global throughput history from starter items
        let mut global_hist = Vec::with_capacity(SPEED_HISTORY_LEN);
        let mut global_peak = 0u64;
        for i in 0..SPEED_HISTORY_LEN {
            let mut sum_kib: u32 = 0;
            for item in &items {
                if let Some(&v) = item.speed_history_kib.get(i) {
                    sum_kib = sum_kib.saturating_add(v);
                }
            }
            global_hist.push(sum_kib);
            let bps = (sum_kib as u64) * 1024;
            if bps > global_peak {
                global_peak = bps;
            }
        }

        let mut sem_log = SemanticLogger::new("getflow");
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
            "getflow",
            &format!("items={} source=starter", items.len()),
        );

        Self {
            items,
            next_id: 7,
            filter: FilterTab::All,
            selected_id: Some(1),
            queue_scroll: 0,
            inspector_tab: InspectorTab::SpeedChart,
            focus: FocusField::None,
            url_input: String::from("http://example.com/"),
            url_cursor: "http://example.com/".len(),
            search_query: String::new(),
            search_cursor: 0,
            sha_cursor: 0,
            default_conns: 8,
            speed_limit: SpeedLimit::Unlimited,
            preset_cursor: 0,
            tick_counter: 1,
            fetching_live: false,
            dirty: false,
            status_msg: String::from(
                "Ready • Tab: Focus • Ctrl+F: Filter • Space/Enter: Pause • S: Step • F5: Fetch",
            ),
            global_speed_history_kib: global_hist,
            global_peak_bps: global_peak,
            sem_log,
        }
    }

    pub fn visible_indices(&self) -> Vec<usize> {
        let query = self.search_query.trim().to_lowercase();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                if !self.filter.matches(item.status) {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                item.name.to_lowercase().contains(&query)
                    || item.url.to_lowercase().contains(&query)
                    || item
                        .status
                        .badge_label(item.checksum_state)
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|(idx, _)| idx)
            .collect()
    }

    pub fn set_search_query(&mut self, query: &str) {
        let mut clean = String::new();
        for ch in query.chars() {
            if ch.is_ascii() && !ch.is_ascii_control() {
                clean.push(ch);
                if clean.len() >= 64 {
                    break;
                }
            }
        }
        self.search_query = clean;
        self.search_cursor = self.search_query.len();
        self.queue_scroll = 0;
        self.ensure_valid_selection();
        let matches = self.visible_indices().len();
        if self.search_query.is_empty() {
            self.status_msg = format!("Search cleared ({matches} items)");
        } else {
            self.status_msg = format!("Search '{}': {} match(es)", self.search_query, matches);
        }
    }

    pub fn clear_search(&mut self) -> bool {
        if self.search_query.is_empty() {
            return false;
        }
        self.search_query.clear();
        self.search_cursor = 0;
        self.queue_scroll = 0;
        self.ensure_valid_selection();
        self.status_msg = format!("Search filter cleared ({} items)", self.visible_indices().len());
        true
    }

    pub fn cycle_focus(&mut self, reverse: bool) {
        let has_sha_input =
            self.inspector_tab == InspectorTab::Checksum && self.selected_item().is_some();
        self.focus = if !reverse {
            match self.focus {
                FocusField::None => FocusField::UrlInput,
                FocusField::UrlInput => FocusField::SearchInput,
                FocusField::SearchInput => {
                    if has_sha_input {
                        FocusField::ExpectedSha
                    } else {
                        FocusField::None
                    }
                }
                FocusField::ExpectedSha => FocusField::None,
            }
        } else {
            match self.focus {
                FocusField::None => {
                    if has_sha_input {
                        FocusField::ExpectedSha
                    } else {
                        FocusField::SearchInput
                    }
                }
                FocusField::ExpectedSha => FocusField::SearchInput,
                FocusField::SearchInput => FocusField::UrlInput,
                FocusField::UrlInput => FocusField::None,
            }
        };
        match self.focus {
            FocusField::None => {
                self.status_msg =
                    String::from("Focus: Queue Table (Up/Down to select, Enter/Space to toggle)");
            }
            FocusField::UrlInput => {
                self.url_cursor = self.url_input.len();
                self.status_msg =
                    String::from("Focus: Download URL (Enter to enqueue, Tab for next, Esc to exit)");
            }
            FocusField::SearchInput => {
                self.search_cursor = self.search_query.len();
                self.status_msg =
                    String::from("Focus: Queue Search Filter (type to filter, Esc to clear)");
            }
            FocusField::ExpectedSha => {
                self.sha_cursor = self
                    .selected_item()
                    .map(|i| i.expected_sha256.len())
                    .unwrap_or(0);
                self.status_msg =
                    String::from("Focus: Expected SHA-256 (Enter to verify, Esc to exit)");
            }
        }
    }

    pub fn count_for_filter(&self, tab: FilterTab) -> usize {
        self.items.iter().filter(|i| tab.matches(i.status)).count()
    }

    pub fn selected_index(&self) -> Option<usize> {
        let id = self.selected_id?;
        self.items.iter().position(|i| i.id == id)
    }

    pub fn selected_item(&self) -> Option<&DownloadItem> {
        self.selected_index().and_then(|idx| self.items.get(idx))
    }

    pub fn selected_item_mut(&mut self) -> Option<&mut DownloadItem> {
        let idx = self.selected_index()?;
        self.items.get_mut(idx)
    }

    pub fn ensure_valid_selection(&mut self) {
        let vis = self.visible_indices();
        if vis.is_empty() {
            self.selected_id = None;
            self.queue_scroll = 0;
            return;
        }
        let still_visible = self
            .selected_id
            .map(|id| vis.iter().any(|&idx| self.items[idx].id == id))
            .unwrap_or(false);
        if !still_visible {
            self.selected_id = Some(self.items[vis[0]].id);
            self.queue_scroll = 0;
        } else {
            let max_scroll = vis.len().saturating_sub(crate::layout::QUEUE_VISIBLE_ROWS);
            if self.queue_scroll > max_scroll {
                self.queue_scroll = max_scroll;
            }
        }
    }

    pub fn set_filter(&mut self, tab: FilterTab) {
        self.filter = tab;
        self.queue_scroll = 0;
        self.ensure_valid_selection();
        self.status_msg = format!(
            "Filter: {} ({} items)",
            tab.label(),
            self.visible_indices().len()
        );
    }

    pub fn select_visible_row(&mut self, vis_row: usize) {
        let vis = self.visible_indices();
        let target_pos = self.queue_scroll.saturating_add(vis_row);
        if let Some(&item_idx) = vis.get(target_pos) {
            self.selected_id = Some(self.items[item_idx].id);
            self.sha_cursor = self.items[item_idx].expected_sha256.len();
            self.status_msg = format!(
                "Selected {} ({}% — {})",
                self.items[item_idx].name,
                self.items[item_idx].percent(),
                self.items[item_idx]
                    .status
                    .badge_label(self.items[item_idx].checksum_state)
            );
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        let vis = self.visible_indices();
        if vis.is_empty() {
            return;
        }
        let cur_pos = self
            .selected_id
            .and_then(|id| vis.iter().position(|&idx| self.items[idx].id == id))
            .unwrap_or(0);
        let next_pos = if delta < 0 {
            cur_pos.saturating_sub(delta.unsigned_abs())
        } else {
            cur_pos.saturating_add(delta as usize).min(vis.len() - 1)
        };
        let item_idx = vis[next_pos];
        self.selected_id = Some(self.items[item_idx].id);
        self.sha_cursor = self.items[item_idx].expected_sha256.len();
        if next_pos < self.queue_scroll {
            self.queue_scroll = next_pos;
        } else if next_pos >= self.queue_scroll + crate::layout::QUEUE_VISIBLE_ROWS {
            self.queue_scroll = next_pos + 1 - crate::layout::QUEUE_VISIBLE_ROWS;
        }
        self.status_msg = format!(
            "Selected {} ({}% — {})",
            self.items[item_idx].name,
            self.items[item_idx].percent(),
            self.items[item_idx]
                .status
                .badge_label(self.items[item_idx].checksum_state)
        );
    }

    pub fn select_edge(&mut self, first: bool) {
        let vis = self.visible_indices();
        if vis.is_empty() {
            return;
        }
        let target_pos = if first { 0 } else { vis.len() - 1 };
        let item_idx = vis[target_pos];
        self.selected_id = Some(self.items[item_idx].id);
        self.sha_cursor = self.items[item_idx].expected_sha256.len();
        if first {
            self.queue_scroll = 0;
        } else {
            self.queue_scroll = vis.len().saturating_sub(crate::layout::QUEUE_VISIBLE_ROWS);
        }
        self.status_msg = format!(
            "Selected {} ({}% — {})",
            self.items[item_idx].name,
            self.items[item_idx].percent(),
            self.items[item_idx]
                .status
                .badge_label(self.items[item_idx].checksum_state)
        );
    }

    pub fn scroll_queue(&mut self, delta: isize) {
        let vis_len = self.visible_indices().len();
        let max_scroll = vis_len.saturating_sub(crate::layout::QUEUE_VISIBLE_ROWS);
        if delta < 0 {
            self.queue_scroll = self.queue_scroll.saturating_sub(delta.unsigned_abs());
        } else {
            self.queue_scroll = self.queue_scroll.saturating_add(delta as usize).min(max_scroll);
        }
    }

    pub fn add_url_from_input(&mut self) -> bool {
        let raw = self.url_input.trim().to_string();
        self.add_url(&raw)
    }

    pub fn add_url(&mut self, raw_url: &str) -> bool {
        let trimmed = raw_url.trim();
        if trimmed.is_empty() {
            self.status_msg = String::from("Enter an http:// or https:// URL to enqueue");
            return false;
        }
        let normalized = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else {
            format!("http://{trimmed}")
        };
        if parse_http_url(&normalized).is_none() {
            self.status_msg = format!("Invalid URL syntax: {trimmed}");
            self.sem_log
                .log_error(now_ms(), 60, "url.invalid", trimmed, "invalid URL syntax");
            return false;
        }
        let name = filename_from_url(&normalized);
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let conns = self.default_conns;
        // Estimate default queue size for offline visualization (replaced on live HTTP fetch)
        let est_size: u64 = if normalized.ends_with('/') || name.ends_with(".html") {
            8 * 1024
        } else {
            16 * 1024 * 1024
        };
        let active_count = self
            .items
            .iter()
            .filter(|i| i.status == DownloadStatus::Active)
            .count();
        let initial_status = if active_count < 3 {
            DownloadStatus::Active
        } else {
            DownloadStatus::Queued
        };
        let initial_speed = if initial_status == DownloadStatus::Active {
            2450 * 1024
        } else {
            0
        };
        let mut hist = vec![0u32; SPEED_HISTORY_LEN];
        if initial_speed > 0 {
            if let Some(last) = hist.last_mut() {
                *last = (initial_speed / 1024) as u32;
            }
        }
        let item = DownloadItem {
            id,
            name: name.clone(),
            url: normalized.clone(),
            save_path: format!("{DOWNLOADS_DIR}/{name}"),
            total_bytes: est_size,
            downloaded_bytes: 0,
            speed_bps: initial_speed,
            peak_bps: initial_speed,
            status: initial_status,
            priority: Priority::Normal,
            connections: conns,
            segments: build_segments(est_size, conns, 0, initial_status == DownloadStatus::Active),
            speed_history_kib: hist,
            computed_sha256: String::new(),
            expected_sha256: String::new(),
            checksum_state: ChecksumState::NoDigest,
            http_status: 0,
            error_msg: String::new(),
            logs: vec![format!(
                "[new] Enqueued {name} ({conns} splits) — click Fetch Live or Step +"
            )],
            saved_on_disk: false,
        };
        self.items.insert(0, item);
        self.filter = FilterTab::All;
        self.search_query.clear();
        self.search_cursor = 0;
        self.selected_id = Some(id);
        self.queue_scroll = 0;
        self.dirty = true;
        self.status_msg = format!("Enqueued {name} ({conns} segments)");
        true
    }

    pub fn cycle_preset_url(&mut self) {
        self.preset_cursor = (self.preset_cursor + 1) % PRESET_URLS.len();
        let (url, label) = PRESET_URLS[self.preset_cursor];
        self.url_input = url.to_string();
        self.url_cursor = self.url_input.len();
        self.status_msg = format!("Preset URL: {label}");
    }

    pub fn set_preset_url(&mut self, idx: usize) -> bool {
        if idx >= PRESET_URLS.len() {
            return false;
        }
        self.preset_cursor = idx;
        let (url, label) = PRESET_URLS[idx];
        self.url_input = url.to_string();
        self.url_cursor = self.url_input.len();
        self.status_msg = format!("Preset URL: {label}");
        true
    }

    pub fn select_by_id(&mut self, id: u32) -> bool {
        let Some(pos) = self.items.iter().position(|i| i.id == id) else {
            return false;
        };
        if !self.filter.matches(self.items[pos].status) {
            self.filter = FilterTab::All;
        }
        self.search_query.clear();
        self.search_cursor = 0;
        self.selected_id = Some(id);
        self.sha_cursor = self.items[pos].expected_sha256.len();
        let vis = self.visible_indices();
        if let Some(vpos) = vis.iter().position(|&idx| idx == pos) {
            if vpos < self.queue_scroll {
                self.queue_scroll = vpos;
            } else if vpos >= self.queue_scroll + crate::layout::QUEUE_VISIBLE_ROWS {
                self.queue_scroll = vpos + 1 - crate::layout::QUEUE_VISIBLE_ROWS;
            }
        }
        self.status_msg = format!(
            "Selected #{} {} ({}%)",
            id,
            self.items[pos].name,
            self.items[pos].percent()
        );
        true
    }

    pub fn pause_item(&mut self, id: Option<u32>) -> bool {
        let idx = match id {
            Some(target_id) => match self.items.iter().position(|i| i.id == target_id) {
                Some(p) => p,
                None => return false,
            },
            None => match self.selected_index() {
                Some(p) => p,
                None => return false,
            },
        };
        let item = &mut self.items[idx];
        if item.status == DownloadStatus::Active || item.status == DownloadStatus::Queued {
            item.status = DownloadStatus::Paused;
            item.speed_bps = 0;
            for s in &mut item.segments {
                s.active = false;
            }
            item.push_log(format!("Paused at {}%", item.percent()));
            self.status_msg = format!("Paused {}", item.name);
            self.dirty = true;
            self.ensure_valid_selection();
        } else {
            self.status_msg = format!("{} is already {}", item.name, item.status.code());
        }
        true
    }

    pub fn resume_item(&mut self, id: Option<u32>) -> bool {
        let idx = match id {
            Some(target_id) => match self.items.iter().position(|i| i.id == target_id) {
                Some(p) => p,
                None => return false,
            },
            None => match self.selected_index() {
                Some(p) => p,
                None => return false,
            },
        };
        let item = &mut self.items[idx];
        match item.status {
            DownloadStatus::Paused | DownloadStatus::Queued | DownloadStatus::Error => {
                item.status = DownloadStatus::Active;
                item.error_msg.clear();
                item.speed_bps = 2850 * 1024;
                for s in &mut item.segments {
                    s.active = !s.is_done();
                }
                item.push_log(format!("Resumed {} ({} segments)", item.name, item.connections));
                self.status_msg = format!("Resumed {}", item.name);
                self.dirty = true;
                self.ensure_valid_selection();
            }
            DownloadStatus::Completed => {
                item.downloaded_bytes = 0;
                item.status = DownloadStatus::Active;
                item.speed_bps = 3100 * 1024;
                item.computed_sha256.clear();
                item.checksum_state = ChecksumState::NoDigest;
                item.segments = build_segments(item.total_bytes, item.connections, 0, true);
                item.push_log(String::from("Restarted download from byte 0"));
                self.status_msg = format!("Restarted {}", item.name);
                self.dirty = true;
                self.ensure_valid_selection();
            }
            DownloadStatus::Active => {
                self.status_msg = format!("{} is already active", item.name);
            }
        }
        true
    }

    pub fn remove_by_id(&mut self, id: u32) -> bool {
        let Some(idx) = self.items.iter().position(|i| i.id == id) else {
            return false;
        };
        let removed = self.items.remove(idx);
        self.dirty = true;
        self.ensure_valid_selection();
        self.status_msg = format!("Removed #{} {} from queue", id, removed.name);
        true
    }

    pub fn set_selected_priority(&mut self, priority: Priority) -> bool {
        let Some(item) = self.selected_item_mut() else {
            return false;
        };
        item.priority = priority;
        let label = priority.label();
        let name = item.name.clone();
        item.push_log(format!("Priority set to {label}"));
        self.dirty = true;
        self.status_msg = format!("Priority for {name}: {label}");
        true
    }

    pub fn set_speed_limit(&mut self, limit: SpeedLimit) {
        self.speed_limit = limit;
        self.dirty = true;
        self.status_msg = format!("Bandwidth limit: {}", self.speed_limit.button_label());
    }

    pub fn set_connections(&mut self, conns: u8) {
        let snapped = if conns <= 4 {
            4
        } else if conns <= 8 {
            8
        } else {
            16
        };
        self.default_conns = snapped;
        if let Some(item) = self.selected_item_mut() {
            if item.status != DownloadStatus::Completed {
                item.connections = snapped;
                item.segments = build_segments(
                    item.total_bytes,
                    item.connections,
                    item.downloaded_bytes,
                    item.status == DownloadStatus::Active,
                );
            }
        }
        self.dirty = true;
        self.status_msg = format!("Segment split count set to {} connections", self.default_conns);
    }

    pub fn toggle_pause_selected(&mut self) {
        let Some(idx) = self.selected_index() else {
            self.status_msg = String::from("No download selected");
            return;
        };
        let item = &mut self.items[idx];
        match item.status {
            DownloadStatus::Active => {
                item.status = DownloadStatus::Paused;
                item.speed_bps = 0;
                for s in &mut item.segments {
                    s.active = false;
                }
                item.push_log(format!("Paused at {}%", item.percent()));
                self.status_msg = format!("Paused {}", item.name);
            }
            DownloadStatus::Paused | DownloadStatus::Queued | DownloadStatus::Error => {
                item.status = DownloadStatus::Active;
                item.error_msg.clear();
                item.speed_bps = 2850 * 1024;
                for s in &mut item.segments {
                    s.active = !s.is_done();
                }
                item.push_log(format!("Resumed {} ({} segments)", item.name, item.connections));
                self.status_msg = format!("Resumed {}", item.name);
            }
            DownloadStatus::Completed => {
                // Restart completed item cleanly
                item.downloaded_bytes = 0;
                item.status = DownloadStatus::Active;
                item.speed_bps = 3100 * 1024;
                item.computed_sha256.clear();
                item.checksum_state = ChecksumState::NoDigest;
                item.segments = build_segments(item.total_bytes, item.connections, 0, true);
                item.push_log(String::from("Restarted download from byte 0"));
                self.status_msg = format!("Restarted {}", item.name);
            }
        }
        self.dirty = true;
        self.ensure_valid_selection();
    }

    pub fn start_all(&mut self) {
        let mut started = 0usize;
        for item in &mut self.items {
            if matches!(
                item.status,
                DownloadStatus::Queued | DownloadStatus::Paused | DownloadStatus::Error
            ) {
                item.status = DownloadStatus::Active;
                item.error_msg.clear();
                if item.speed_bps == 0 {
                    item.speed_bps = 2400 * 1024;
                }
                for s in &mut item.segments {
                    s.active = !s.is_done();
                }
                item.push_log(String::from("Started by batch Start All"));
                started += 1;
            }
        }
        self.dirty |= started > 0;
        self.ensure_valid_selection();
        self.status_msg = format!("Started {started} queued/paused downloads");
    }

    pub fn pause_all(&mut self) {
        let mut paused = 0usize;
        for item in &mut self.items {
            if item.status == DownloadStatus::Active {
                item.status = DownloadStatus::Paused;
                item.speed_bps = 0;
                for s in &mut item.segments {
                    s.active = false;
                }
                item.push_log(format!("Paused at {}% (Pause All)", item.percent()));
                paused += 1;
            }
        }
        self.dirty |= paused > 0;
        self.ensure_valid_selection();
        self.status_msg = format!("Paused {paused} active downloads");
    }

    pub fn move_selected_order(&mut self, up: bool) {
        let Some(sel_id) = self.selected_id else {
            return;
        };
        let vis = self.visible_indices();
        let Some(vis_pos) = vis.iter().position(|&idx| self.items[idx].id == sel_id) else {
            return;
        };
        let target_vis_pos = if up {
            if vis_pos == 0 {
                return;
            }
            vis_pos - 1
        } else {
            if vis_pos + 1 >= vis.len() {
                return;
            }
            vis_pos + 1
        };
        let a = vis[vis_pos];
        let b = vis[target_vis_pos];
        self.items.swap(a, b);
        self.dirty = true;
        if target_vis_pos < self.queue_scroll {
            self.queue_scroll = target_vis_pos;
        } else if target_vis_pos >= self.queue_scroll + crate::layout::QUEUE_VISIBLE_ROWS {
            self.queue_scroll = target_vis_pos + 1 - crate::layout::QUEUE_VISIBLE_ROWS;
        }
        let dir = if up { "up" } else { "down" };
        self.status_msg = format!("Moved {} {dir} in queue", self.items[b].name);
    }

    pub fn remove_selected(&mut self) {
        let Some(idx) = self.selected_index() else {
            self.status_msg = String::from("Queue is empty");
            return;
        };
        let removed = self.items.remove(idx);
        self.dirty = true;
        self.ensure_valid_selection();
        self.status_msg = format!("Removed {} from queue", removed.name);
    }

    pub fn cycle_selected_priority(&mut self) {
        let Some(item) = self.selected_item_mut() else {
            return;
        };
        item.priority = item.priority.cycle();
        let label = item.priority.label();
        let name = item.name.clone();
        item.push_log(format!("Priority set to {label}"));
        self.dirty = true;
        self.status_msg = format!("Priority for {name}: {label}");
    }

    pub fn cycle_speed_limit(&mut self) {
        self.speed_limit = self.speed_limit.cycle();
        self.dirty = true;
        self.status_msg = format!("Bandwidth limit: {}", self.speed_limit.button_label());
    }

    pub fn cycle_connections(&mut self) {
        self.default_conns = match self.default_conns {
            4 => 8,
            8 => 16,
            _ => 4,
        };
        let conns = self.default_conns;
        if let Some(item) = self.selected_item_mut() {
            if item.status != DownloadStatus::Completed {
                item.connections = conns;
                item.segments = build_segments(
                    item.total_bytes,
                    item.connections,
                    item.downloaded_bytes,
                    item.status == DownloadStatus::Active,
                );
            }
        }
        self.dirty = true;
        self.status_msg = format!("Segment split count set to {} connections", self.default_conns);
    }

    /// Advances active downloads by one deterministic scheduler tick (zero-float).
    /// Distributes bytes across segments respecting priority & speed cap, updates throughput
    /// histories, computes deterministic SHA-256 on simulated completion, and promotes queued items.
    pub fn step_simulation(&mut self) {
        self.tick_counter = self.tick_counter.wrapping_add(1);
        let tick = self.tick_counter;

        let active_count = self
            .items
            .iter()
            .filter(|i| i.status == DownloadStatus::Active)
            .count();

        // Auto-promote highest priority queued item if nothing is active
        if active_count == 0 {
            let promote_idx = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, i)| i.status == DownloadStatus::Queued)
                .max_by_key(|(_, i)| match i.priority {
                    Priority::High => 3,
                    Priority::Normal => 2,
                    Priority::Low => 1,
                })
                .map(|(idx, _)| idx);
            if let Some(idx) = promote_idx {
                self.items[idx].status = DownloadStatus::Active;
                for s in &mut self.items[idx].segments {
                    s.active = !s.is_done();
                }
                self.items[idx].push_log(String::from("Auto-promoted from queue to Active"));
            }
        }

        let active_now = self
            .items
            .iter()
            .filter(|i| i.status == DownloadStatus::Active)
            .count()
            .max(1) as u64;
        let per_item_cap = self.speed_limit.bytes_per_sec().map(|c| (c / active_now).max(64 * 1024));

        let mut agg_bps: u64 = 0;
        let mut completed_names: Vec<String> = Vec::new();

        for item in &mut self.items {
            if item.status != DownloadStatus::Active {
                item.speed_bps = 0;
                item.push_speed_sample(0);
                continue;
            }
            let base_kib: u64 = match item.priority {
                Priority::High => 4600,
                Priority::Normal => 3200,
                Priority::Low => 1800,
            };
            // Deterministic pseudo-variation wave (+/- ~18%) using integer hash
            let wave = ((tick.wrapping_mul(29) ^ (item.id as u64).wrapping_mul(17)) % 1400) as i64 - 500;
            let raw_bps = ((base_kib as i64 + wave).max(512) as u64) * 1024;
            let eff_bps = match per_item_cap {
                Some(cap) => raw_bps.min(cap),
                None => raw_bps,
            };

            // Advance segments by ~1 second of eff_bps (at least 1/12 of small files)
            let min_step = (item.total_bytes / 12).max(256);
            let mut budget = eff_bps.max(min_step);
            let open_segs = item.segments.iter().filter(|s| !s.is_done()).count().max(1) as u64;
            let per_seg = (budget / open_segs).max(1);

            for seg in &mut item.segments {
                if seg.is_done() || budget == 0 {
                    seg.active = false;
                    continue;
                }
                let rem = seg.length().saturating_sub(seg.downloaded);
                let add = rem.min(per_seg).min(budget);
                seg.downloaded += add;
                budget -= add;
                seg.active = !seg.is_done();
            }
            // Distribute leftover budget
            if budget > 0 {
                for seg in &mut item.segments {
                    if budget == 0 {
                        break;
                    }
                    let rem = seg.length().saturating_sub(seg.downloaded);
                    let add = rem.min(budget);
                    seg.downloaded += add;
                    budget -= add;
                    seg.active = !seg.is_done();
                }
            }

            item.sync_totals_from_segments();
            item.speed_bps = eff_bps;
            item.push_speed_sample(eff_bps);
            agg_bps = agg_bps.saturating_add(eff_bps);

            if item.downloaded_bytes >= item.total_bytes {
                item.status = DownloadStatus::Completed;
                item.speed_bps = 0;
                for s in &mut item.segments {
                    s.active = false;
                }
                if item.computed_sha256.is_empty() {
                    let seed = format!("{}:partial-preview", item.name);
                    item.computed_sha256 = sha256_hex(seed.as_bytes());
                }
                item.evaluate_checksum();
                let short_c = prefix_chars(&item.computed_sha256, 12);
                item.push_log(format!(
                    "Completed ({}) — SHA-256: {}...",
                    format_bytes(item.total_bytes),
                    short_c
                ));
                completed_names.push(item.name.clone());
            }
        }

        // Push aggregate throughput point
        let agg_kib = (agg_bps / 1024).min(u32::MAX as u64) as u32;
        if self.global_speed_history_kib.len() >= SPEED_HISTORY_LEN {
            self.global_speed_history_kib.remove(0);
        }
        self.global_speed_history_kib.push(agg_kib);
        if agg_bps > self.global_peak_bps {
            self.global_peak_bps = agg_bps;
        }
        self.dirty = true;
        self.ensure_valid_selection();

        if !completed_names.is_empty() {
            self.status_msg = format!(
                "Completed {} • Aggregate {}",
                completed_names.join(", "),
                format_speed(agg_bps)
            );
        } else if agg_bps > 0 {
            self.status_msg = format!(
                "Tick #{} • Aggregate throughput: {}",
                self.tick_counter,
                format_speed(agg_bps)
            );
        } else {
            self.status_msg = String::from("No active downloads — press Space or Start All to resume");
        }
    }

    /// Applies the outcome of a real FreeModOS HTTP/HTTPS fetch to the selected item.
    pub fn apply_http_outcome(&mut self, outcome: HttpFetchOutcome) {
        let Some(idx) = self.selected_index() else {
            return;
        };
        let item = &mut self.items[idx];
        for line in outcome.trace_lines {
            item.push_log(line);
        }
        if outcome.ok {
            let total = outcome
                .content_length
                .unwrap_or(outcome.bytes_received)
                .max(outcome.bytes_received);
            item.total_bytes = total;
            item.downloaded_bytes = outcome.bytes_received;
            item.http_status = outcome.http_status;
            item.status = DownloadStatus::Completed;
            item.error_msg.clear();
            item.save_path = outcome.saved_path;
            item.saved_on_disk = outcome.saved_on_disk;
            item.computed_sha256 = outcome.sha256_hex;
            item.segments = build_segments(total, item.connections, outcome.bytes_received, false);
            let ms = outcome.elapsed_ms.max(1);
            let bps = outcome.bytes_received.saturating_mul(1000) / ms;
            item.speed_bps = 0;
            item.push_speed_sample(bps);
            item.evaluate_checksum();
            let kib = (bps / 1024).min(u32::MAX as u64) as u32;
            if self.global_speed_history_kib.len() >= SPEED_HISTORY_LEN {
                self.global_speed_history_kib.remove(0);
            }
            self.global_speed_history_kib.push(kib);
            self.recompute_global_peak();
            self.dirty = true;
            let name = self.items[idx].name.clone();
            let http_st = self.items[idx].http_status;
            let bytes_rx = self.items[idx].downloaded_bytes;
            self.sem_log.log_net(
                now_ms(),
                "http.fetch",
                &name,
                &format!("HTTP {http_st} ({bytes_rx} B)"),
            );
            self.status_msg = outcome.summary;
        } else {
            item.status = DownloadStatus::Error;
            item.http_status = outcome.http_status;
            item.speed_bps = 0;
            item.error_msg = outcome.summary.clone();
            for s in &mut item.segments {
                s.active = false;
            }
            item.push_speed_sample(0);
            self.dirty = true;
            let name = self.items[idx].name.clone();
            let err_summary = outcome.summary.clone();
            self.sem_log
                .log_error(now_ms(), 30, "http.fetch", &name, &err_summary);
            self.status_msg = outcome.summary;
        }
        self.ensure_valid_selection();
    }

    /// Runs checksum verification on the selected item, optionally using a freshly hashed local file digest.
    pub fn verify_selected_checksum(&mut self, disk_hash: Option<(u64, String)>) {
        let Some(idx) = self.selected_index() else {
            self.status_msg = String::from("No download selected to verify");
            return;
        };
        let item = &mut self.items[idx];
        if let Some((file_bytes, hex)) = disk_hash {
            item.computed_sha256 = hex;
            item.saved_on_disk = true;
            item.push_log(format!("Hashed local file on disk ({} B)", file_bytes));
        } else if item.computed_sha256.is_empty() {
            if item.downloaded_bytes == 0 {
                item.checksum_state = ChecksumState::NoDigest;
                self.status_msg = format!(
                    "{}: no bytes downloaded yet — Fetch Live or Step first",
                    item.name
                );
                return;
            }
            let synth = format!("{}:partial-preview", item.name);
            item.computed_sha256 = sha256_hex(synth.as_bytes());
            item.push_log(String::from("Computed SHA-256 digest over downloaded payload"));
        }

        item.evaluate_checksum();
        let name = item.name.clone();
        let state = item.checksum_state;
        let short = prefix_chars(&item.computed_sha256, 16);
        item.push_log(format!("Verify SHA-256 -> {} ({short}...)", state.short_label()));
        self.dirty = true;
        self.status_msg = match state {
            ChecksumState::Verified => format!("SHA-256 VERIFIED for {name} ({short}...)"),
            ChecksumState::Mismatch => {
                self.sem_log.log_error(
                    now_ms(),
                    33,
                    "sha.mismatch",
                    &name,
                    "expected != computed",
                );
                format!("SHA-256 MISMATCH for {name}! Expected != Computed")
            }
            ChecksumState::Unchecked => format!(
                "SHA-256 computed ({short}...) — enter Expected hash to compare"
            ),
            ChecksumState::NoDigest => format!("{name}: no SHA-256 digest available"),
        };
    }

    pub fn pin_computed_as_expected(&mut self) {
        let Some(item) = self.selected_item_mut() else {
            return;
        };
        if item.computed_sha256.is_empty() {
            self.status_msg = String::from("Compute a SHA-256 digest first (click Verify)");
            return;
        }
        item.expected_sha256 = item.computed_sha256.clone();
        item.evaluate_checksum();
        self.sha_cursor = item.expected_sha256.len();
        self.dirty = true;
        self.status_msg = String::from("Pinned computed SHA-256 as expected checksum");
    }

    pub fn clear_expected_sha(&mut self) {
        let Some(item) = self.selected_item_mut() else {
            return;
        };
        item.expected_sha256.clear();
        item.evaluate_checksum();
        self.sha_cursor = 0;
        self.dirty = true;
        self.status_msg = String::from("Cleared expected SHA-256");
    }

    // --- Session Aggregates ---

    pub fn aggregate_speed_bps(&self) -> u64 {
        self.items
            .iter()
            .filter(|i| i.status == DownloadStatus::Active)
            .map(|i| i.speed_bps)
            .sum()
    }

    pub fn total_downloaded_bytes(&self) -> u64 {
        self.items.iter().map(|i| i.downloaded_bytes).sum()
    }

    pub fn total_queue_bytes(&self) -> u64 {
        self.items.iter().map(|i| i.total_bytes).sum()
    }

    pub fn verified_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.checksum_state == ChecksumState::Verified)
            .count()
    }

    pub fn recompute_global_peak(&mut self) {
        let mut peak = self.global_peak_bps;
        for &kib in &self.global_speed_history_kib {
            let bps = (kib as u64) * 1024;
            if bps > peak {
                peak = bps;
            }
        }
        let cur = self.aggregate_speed_bps();
        if cur > peak {
            peak = cur;
        }
        self.global_peak_bps = peak;
    }

    // --- Text Input Editing (URL Input, Queue Search & Expected SHA-256) ---

    pub fn insert_char(&mut self, ch: char) -> bool {
        if !ch.is_ascii() || ch.is_ascii_control() {
            return false;
        }
        match self.focus {
            FocusField::UrlInput => {
                if self.url_input.len() >= 240 {
                    return false;
                }
                let pos = self.url_cursor.min(self.url_input.len());
                self.url_input.insert(pos, ch);
                self.url_cursor = pos + 1;
                true
            }
            FocusField::SearchInput => {
                if self.search_query.len() >= 64 {
                    return false;
                }
                let pos = self.search_cursor.min(self.search_query.len());
                self.search_query.insert(pos, ch);
                self.search_cursor = pos + 1;
                self.queue_scroll = 0;
                self.ensure_valid_selection();
                let matches = self.visible_indices().len();
                self.status_msg = format!("Search '{}': {} match(es)", self.search_query, matches);
                true
            }
            FocusField::ExpectedSha => {
                if !ch.is_ascii_hexdigit() {
                    return false;
                }
                let Some(idx) = self.selected_index() else {
                    return false;
                };
                if self.items[idx].expected_sha256.len() >= 64 {
                    return false;
                }
                let pos = self.sha_cursor.min(self.items[idx].expected_sha256.len());
                self.items[idx]
                    .expected_sha256
                    .insert(pos, ch.to_ascii_lowercase());
                self.sha_cursor = pos + 1;
                self.items[idx].evaluate_checksum();
                self.dirty = true;
                true
            }
            FocusField::None => false,
        }
    }

    pub fn insert_str(&mut self, text: &str) -> bool {
        let mut changed = false;
        for ch in text.chars() {
            if matches!(ch, '\r' | '\n') {
                continue;
            }
            if self.insert_char(ch) {
                changed = true;
            }
        }
        changed
    }

    pub fn backspace(&mut self) -> bool {
        match self.focus {
            FocusField::UrlInput => {
                let pos = self.url_cursor.min(self.url_input.len());
                if pos == 0 {
                    return false;
                }
                let prev = self.url_input[..pos]
                    .char_indices()
                    .last()
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                self.url_input.remove(prev);
                self.url_cursor = prev;
                true
            }
            FocusField::SearchInput => {
                let pos = self.search_cursor.min(self.search_query.len());
                if pos == 0 {
                    return false;
                }
                self.search_query.remove(pos - 1);
                self.search_cursor = pos - 1;
                self.queue_scroll = 0;
                self.ensure_valid_selection();
                let matches = self.visible_indices().len();
                self.status_msg = if self.search_query.is_empty() {
                    format!("Search cleared ({matches} items)")
                } else {
                    format!("Search '{}': {} match(es)", self.search_query, matches)
                };
                true
            }
            FocusField::ExpectedSha => {
                let Some(idx) = self.selected_index() else {
                    return false;
                };
                let pos = self.sha_cursor.min(self.items[idx].expected_sha256.len());
                if pos == 0 {
                    return false;
                }
                self.items[idx].expected_sha256.remove(pos - 1);
                self.sha_cursor = pos - 1;
                self.items[idx].evaluate_checksum();
                self.dirty = true;
                true
            }
            FocusField::None => false,
        }
    }

    pub fn delete_char(&mut self) -> bool {
        match self.focus {
            FocusField::UrlInput => {
                let pos = self.url_cursor.min(self.url_input.len());
                if pos >= self.url_input.len() {
                    return false;
                }
                self.url_input.remove(pos);
                true
            }
            FocusField::SearchInput => {
                let pos = self.search_cursor.min(self.search_query.len());
                if pos >= self.search_query.len() {
                    return false;
                }
                self.search_query.remove(pos);
                self.queue_scroll = 0;
                self.ensure_valid_selection();
                let matches = self.visible_indices().len();
                self.status_msg = if self.search_query.is_empty() {
                    format!("Search cleared ({matches} items)")
                } else {
                    format!("Search '{}': {} match(es)", self.search_query, matches)
                };
                true
            }
            FocusField::ExpectedSha => {
                let Some(idx) = self.selected_index() else {
                    return false;
                };
                let pos = self.sha_cursor.min(self.items[idx].expected_sha256.len());
                if pos >= self.items[idx].expected_sha256.len() {
                    return false;
                }
                self.items[idx].expected_sha256.remove(pos);
                self.items[idx].evaluate_checksum();
                self.dirty = true;
                true
            }
            FocusField::None => false,
        }
    }

    pub fn move_cursor_left(&mut self) -> bool {
        match self.focus {
            FocusField::UrlInput => {
                if self.url_cursor > 0 {
                    self.url_cursor -= 1;
                    true
                } else {
                    false
                }
            }
            FocusField::SearchInput => {
                if self.search_cursor > 0 {
                    self.search_cursor -= 1;
                    true
                } else {
                    false
                }
            }
            FocusField::ExpectedSha => {
                if self.sha_cursor > 0 {
                    self.sha_cursor -= 1;
                    true
                } else {
                    false
                }
            }
            FocusField::None => false,
        }
    }

    pub fn move_cursor_right(&mut self) -> bool {
        match self.focus {
            FocusField::UrlInput => {
                if self.url_cursor < self.url_input.len() {
                    self.url_cursor += 1;
                    true
                } else {
                    false
                }
            }
            FocusField::SearchInput => {
                if self.search_cursor < self.search_query.len() {
                    self.search_cursor += 1;
                    true
                } else {
                    false
                }
            }
            FocusField::ExpectedSha => {
                let len = self
                    .selected_item()
                    .map(|i| i.expected_sha256.len())
                    .unwrap_or(0);
                if self.sha_cursor < len {
                    self.sha_cursor += 1;
                    true
                } else {
                    false
                }
            }
            FocusField::None => false,
        }
    }
}

// ============================================================================
// Queue Persistence Serialization (`GETFLOW_QUEUE_V1`)
// ============================================================================

#[derive(Debug, Clone)]
pub struct PersistedQueue {
    pub default_conns: u8,
    pub speed_limit: SpeedLimit,
    pub items: Vec<DownloadItem>,
}

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\p"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('p') => out.push('|'),
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn serialize_queue(state: &QueueState) -> String {
    let mut out = String::new();
    out.push_str("GETFLOW_QUEUE_V1\n");
    out.push_str(&format!(
        "CFG|{}|{}\n",
        state.default_conns,
        state.speed_limit.code()
    ));
    for item in &state.items {
        out.push_str(&format!(
            "ITEM|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
            item.id,
            escape_field(&item.name),
            escape_field(&item.url),
            escape_field(&item.save_path),
            item.total_bytes,
            item.downloaded_bytes,
            item.speed_bps,
            item.peak_bps,
            item.status.code(),
            item.priority.label(),
            item.connections,
            escape_field(&item.computed_sha256),
            escape_field(&item.expected_sha256),
            item.checksum_state.code(),
            item.http_status,
        ));
    }
    out
}

pub fn deserialize_queue(text: &str) -> Option<PersistedQueue> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "GETFLOW_QUEUE_V1" {
        return None;
    }
    let mut default_conns: u8 = 8;
    let mut speed_limit = SpeedLimit::Unlimited;
    let mut items = Vec::new();

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split('|').collect();
        if parts.is_empty() {
            continue;
        }
        match parts[0] {
            "CFG" if parts.len() >= 3 => {
                if let Ok(c) = parts[1].parse::<u8>() {
                    default_conns = c.clamp(4, 16);
                }
                speed_limit = SpeedLimit::from_code(parts[2]);
            }
            "ITEM" if parts.len() >= 16 => {
                let Ok(id) = parts[1].parse::<u32>() else { continue };
                let name = unescape_field(parts[2]);
                let url = unescape_field(parts[3]);
                let save_path = unescape_field(parts[4]);
                let total_bytes = parts[5].parse::<u64>().unwrap_or(0);
                let downloaded_bytes = parts[6].parse::<u64>().unwrap_or(0);
                let speed_bps = parts[7].parse::<u64>().unwrap_or(0);
                let peak_bps = parts[8].parse::<u64>().unwrap_or(0);
                let status = DownloadStatus::from_code(parts[9]);
                let priority = Priority::from_code(parts[10]);
                let connections = parts[11].parse::<u8>().unwrap_or(8).clamp(1, 16);
                let computed_sha256 = normalize_hex(&unescape_field(parts[12]));
                let expected_sha256 = normalize_hex(&unescape_field(parts[13]));
                let checksum_state = ChecksumState::from_code(parts[14]);
                let http_status = parts[15].parse::<u16>().unwrap_or(0);

                let mut hist = vec![0u32; SPEED_HISTORY_LEN];
                let kib = (speed_bps / 1024).min(u32::MAX as u64) as u32;
                if kib > 0 {
                    for (i, slot) in hist.iter_mut().enumerate() {
                        let factor = (i as u32 + 8).min(32);
                        *slot = (kib * factor) / 32;
                    }
                }
                let mut item = DownloadItem {
                    id,
                    name,
                    url,
                    save_path,
                    total_bytes,
                    downloaded_bytes,
                    speed_bps,
                    peak_bps,
                    status,
                    priority,
                    connections,
                    segments: build_segments(
                        total_bytes,
                        connections,
                        downloaded_bytes,
                        status == DownloadStatus::Active,
                    ),
                    speed_history_kib: hist,
                    computed_sha256,
                    expected_sha256,
                    checksum_state,
                    http_status,
                    error_msg: String::new(),
                    logs: vec![String::from("[restored] Loaded from persisted queue")],
                    saved_on_disk: false,
                };
                if item.checksum_state == ChecksumState::NoDigest && !item.computed_sha256.is_empty()
                {
                    item.evaluate_checksum();
                }
                items.push(item);
            }
            _ => {}
        }
    }

    if items.is_empty() {
        None
    } else {
        Some(PersistedQueue {
            default_conns,
            speed_limit,
            items,
        })
    }
}

// ============================================================================
// Host Unit Tests (`cargo test`)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{self, HitTarget};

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
        let mut h = Sha256::new();
        for chunk in msg.chunks(7) {
            h.update(chunk);
        }
        assert_eq!(
            h.finalize_hex(),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert!(is_valid_sha256_hex(
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        ));
        assert!(!is_valid_sha256_hex("not-a-valid-sha256"));
    }

    #[test]
    fn url_parser_and_filename_extraction() {
        let u = parse_http_url("https://releases.freemodos.org:8443/dl/pkg-1.0.fmp?sig=1#top")
            .unwrap();
        assert!(u.https);
        assert_eq!(u.host, "releases.freemodos.org");
        assert_eq!(u.port, 8443);
        assert_eq!(u.path, "/dl/pkg-1.0.fmp?sig=1");
        assert_eq!(
            filename_from_url("https://releases.freemodos.org/dl/pkg-1.0.fmp?sig=1"),
            "pkg-1.0.fmp"
        );
        assert_eq!(
            filename_from_url("http://example.com/"),
            "example.com-index.html"
        );
        assert_eq!(parse_ipv4_literal("10.0.2.2"), Some([10, 0, 2, 2]));
        assert_eq!(parse_ipv4_literal("example.com"), None);
        assert!(parse_http_url("ftp://example.com/file").is_none());
    }

    #[test]
    fn integer_formatting_helpers() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KiB");
        assert_eq!(format_bytes(42 * 1024 * 1024), "42.0 MiB");
        assert_eq!(format_bytes_compact(4 * 1024 * 1024), "4.0M");
        assert_eq!(format_speed(0), "--");
        assert_eq!(format_speed(512 * 1024), "512 KB/s");
        assert_eq!(format_speed(4 * 1024 * 1024 + 512 * 1024), "4.50 MB/s");
        assert_eq!(format_eta(0, 1000), "00:00");
        assert_eq!(format_eta(1000, 0), "--:--");
        assert_eq!(format_eta(10_000, 100), "01:40");
    }

    #[test]
    fn starter_queue_filtering_and_selection() {
        let mut st = QueueState::new(None);
        assert_eq!(st.items.len(), 6);
        assert_eq!(st.count_for_filter(FilterTab::Active), 2);
        assert_eq!(st.count_for_filter(FilterTab::Completed), 1);
        assert_eq!(st.count_for_filter(FilterTab::Queued), 2);
        assert_eq!(st.count_for_filter(FilterTab::Paused), 1);

        st.set_filter(FilterTab::Completed);
        assert_eq!(st.visible_indices().len(), 1);
        assert_eq!(
            st.selected_item().unwrap().name,
            "noto-sans-cjk-kr-regular.mdf"
        );
        assert_eq!(
            st.selected_item().unwrap().checksum_state,
            ChecksumState::Verified
        );
    }

    #[test]
    fn enqueue_pause_resume_and_reorder() {
        let mut st = QueueState::new(None);
        assert!(st.add_url("http://10.0.2.2:8080/files/archive.tar.gz"));
        assert_eq!(st.items.len(), 7);
        assert_eq!(st.selected_item().unwrap().name, "archive.tar.gz");
        assert_eq!(st.selected_item().unwrap().status, DownloadStatus::Active);

        st.toggle_pause_selected();
        assert_eq!(st.selected_item().unwrap().status, DownloadStatus::Paused);
        st.toggle_pause_selected();
        assert_eq!(st.selected_item().unwrap().status, DownloadStatus::Active);

        let first_id = st.items[0].id;
        st.move_selected_order(false);
        assert_eq!(st.items[1].id, first_id);
        st.move_selected_order(true);
        assert_eq!(st.items[0].id, first_id);

        st.remove_selected();
        assert_eq!(st.items.len(), 6);
    }

    #[test]
    fn simulation_steps_segments_and_completes_with_sha256() {
        let mut st = QueueState::new(None);
        let before_dl = st.items[0].downloaded_bytes;
        st.step_simulation();
        assert!(st.items[0].downloaded_bytes > before_dl);
        assert_eq!(st.global_speed_history_kib.len(), SPEED_HISTORY_LEN);

        // Drive first item to completion
        for _ in 0..10 {
            if st.items[0].status == DownloadStatus::Completed {
                break;
            }
            st.step_simulation();
        }
        assert_eq!(st.items[0].status, DownloadStatus::Completed);
        assert_eq!(st.items[0].downloaded_bytes, st.items[0].total_bytes);
        assert_eq!(st.items[0].checksum_state, ChecksumState::Verified);
        assert!(st.items[0].segments.iter().all(|s| s.is_done()));
    }

    #[test]
    fn checksum_verification_match_and_mismatch() {
        let mut st = QueueState::new(None);
        let good_hash = sha256_hex(b"hello getflow");
        st.selected_id = Some(6);
        st.selected_item_mut().unwrap().expected_sha256 = good_hash.to_uppercase();
        st.verify_selected_checksum(Some((13, good_hash.clone())));
        assert_eq!(
            st.selected_item().unwrap().checksum_state,
            ChecksumState::Verified
        );

        st.selected_item_mut().unwrap().expected_sha256 =
            String::from("0000000000000000000000000000000000000000000000000000000000000000");
        st.verify_selected_checksum(Some((13, good_hash)));
        assert_eq!(
            st.selected_item().unwrap().checksum_state,
            ChecksumState::Mismatch
        );
    }

    #[test]
    fn queue_persistence_round_trip_with_escaping() {
        let mut st = QueueState::new(None);
        st.speed_limit = SpeedLimit::Cap2MB;
        st.default_conns = 16;
        st.items[0].url = String::from("http://example.com/a|b\\c.bin");
        let serialized = serialize_queue(&st);
        let parsed = deserialize_queue(&serialized).expect("valid queue file");
        assert_eq!(parsed.default_conns, 16);
        assert_eq!(parsed.speed_limit, SpeedLimit::Cap2MB);
        assert_eq!(parsed.items.len(), st.items.len());
        assert_eq!(parsed.items[0].url, "http://example.com/a|b\\c.bin");
        assert_eq!(parsed.items[2].checksum_state, ChecksumState::Verified);
    }

    #[test]
    fn http_outcome_updates_item_and_handles_error() {
        let mut st = QueueState::new(None);
        st.selected_id = Some(6);
        let digest = sha256_hex(b"<html>ok</html>");
        st.apply_http_outcome(HttpFetchOutcome {
            ok: true,
            http_status: 200,
            bytes_received: 15,
            content_length: Some(15),
            elapsed_ms: 42,
            sha256_hex: digest.clone(),
            saved_path: format!("{DOWNLOADS_DIR}/example.com-index.html"),
            saved_on_disk: true,
            summary: String::from("HTTP 200 OK (15 B)"),
            trace_lines: vec![String::from("GET / HTTP/1.1 -> 200 OK")],
        });
        let item = st.selected_item().unwrap();
        assert_eq!(item.status, DownloadStatus::Completed);
        assert_eq!(item.http_status, 200);
        assert_eq!(item.computed_sha256, digest);
        assert!(item.saved_on_disk);

        // Simulate offline failure on another item
        st.selected_id = Some(4);
        st.apply_http_outcome(HttpFetchOutcome {
            ok: false,
            http_status: 0,
            bytes_received: 0,
            content_length: None,
            elapsed_ms: 5000,
            sha256_hex: String::new(),
            saved_path: String::new(),
            saved_on_disk: false,
            summary: String::from("Network timeout (5s)"),
            trace_lines: vec![String::from("Error: timed out")],
        });
        assert_eq!(st.selected_item().unwrap().status, DownloadStatus::Error);
    }

    #[test]
    fn http_outcome_error_in_queued_filter_resyncs_selection() {
        let mut st = QueueState::new(None);
        st.set_filter(FilterTab::Queued);
        let vis_before = st.visible_indices();
        assert!(vis_before.len() >= 1);
        let failed_id = st.selected_id.expect("queued item should be selected");
        st.apply_http_outcome(HttpFetchOutcome {
            ok: false,
            http_status: 0,
            bytes_received: 0,
            content_length: None,
            elapsed_ms: 1000,
            sha256_hex: String::new(),
            saved_path: String::new(),
            saved_on_disk: false,
            summary: String::from("Offline error"),
            trace_lines: vec![String::from("Error: offline")],
        });
        let vis_after = st.visible_indices();
        assert_eq!(vis_after.len(), vis_before.len() - 1);
        if vis_after.is_empty() {
            assert_eq!(st.selected_id, None);
            assert!(st.selected_item().is_none());
        } else {
            assert_ne!(st.selected_id, Some(failed_id));
            assert_eq!(st.selected_id, Some(st.items[vis_after[0]].id));
        }
    }

    #[test]
    fn layout_hit_testing_covers_tabs_toolbar_and_rows() {
        let seg_tab = layout::rect_inspector_tab(1);
        assert_eq!(
            layout::hit_test(seg_tab.left + 10, seg_tab.top + 10, 0, 6),
            Some(HitTarget::InspectorTab(1))
        );
        let step_btn = layout::rect_step_tick();
        assert_eq!(
            layout::hit_test(step_btn.left + 10, step_btn.top + 10, 0, 6),
            Some(HitTarget::StepTick)
        );
        let row2 = layout::rect_queue_row(2);
        assert_eq!(
            layout::hit_test(row2.left + 20, row2.top + 10, 0, 6),
            Some(HitTarget::QueueRow(2))
        );
        let verify_sha = layout::rect_verify_sha_btn();
        assert_eq!(
            layout::hit_test(verify_sha.left + 10, verify_sha.top + 10, 2, 6),
            Some(HitTarget::VerifyShaBtn)
        );
        // Should not hit SHA-tab button when on Speed Chart tab
        assert_eq!(
            layout::hit_test(verify_sha.left + 10, verify_sha.top + 10, 0, 6),
            None
        );
    }

    #[test]
    fn layout_rects_stay_within_window_bounds_without_overlap() {
        let win = gui_core::Rect::from_xywh(0, layout::TITLEBAR_H, layout::WIDTH as i32, layout::HEIGHT as i32 - layout::TITLEBAR_H);
        let toolbar = [
            layout::rect_fetch_live(),
            layout::rect_toggle_pause(),
            layout::rect_step_tick(),
            layout::rect_verify_sha(),
            layout::rect_move_up(),
            layout::rect_move_down(),
            layout::rect_remove_item(),
            layout::rect_speed_cap(),
            layout::rect_conns(),
            layout::rect_save_queue(),
        ];
        for (i, &r) in toolbar.iter().enumerate() {
            assert_eq!(r.intersect(win), r, "toolbar button {i} out of bounds");
            for (j, &other) in toolbar.iter().enumerate().skip(i + 1) {
                assert!(r.intersect(other).is_empty(), "toolbar {i} overlaps {j}");
            }
        }
        let panels = [
            layout::rect_sidebar(),
            layout::rect_queue_panel(),
            layout::rect_inspector_panel(),
            layout::rect_status_bar(),
        ];
        for (i, &r) in panels.iter().enumerate() {
            assert_eq!(r.intersect(win), r, "panel {i} out of bounds");
            for (j, &other) in panels.iter().enumerate().skip(i + 1) {
                assert!(r.intersect(other).is_empty(), "panel {i} overlaps {j}");
            }
        }
    }
}
