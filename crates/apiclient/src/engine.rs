//! Core REST API Client engine: request collections, HTTP/1.1 wire formatting & parsing,
//! JSON validator/pretty-printer/minifier/highlighter, Base64, cURL builder, mock responder,
//! Bruno-inspired `.bru` persistence, and editing logic. (`no_std + alloc`, zero-float).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
}

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PAT",
            Self::Delete => "DEL",
            Self::Head => "HEAD",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Get => Self::Post,
            Self::Post => Self::Put,
            Self::Put => Self::Patch,
            Self::Patch => Self::Delete,
            Self::Delete => Self::Head,
            Self::Head => Self::Get,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Get => Self::Head,
            Self::Post => Self::Get,
            Self::Put => Self::Post,
            Self::Patch => Self::Put,
            Self::Delete => Self::Patch,
            Self::Head => Self::Delete,
        }
    }

    pub fn from_str_exact(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("GET") {
            Some(Self::Get)
        } else if t.eq_ignore_ascii_case("POST") {
            Some(Self::Post)
        } else if t.eq_ignore_ascii_case("PUT") {
            Some(Self::Put)
        } else if t.eq_ignore_ascii_case("PATCH") || t.eq_ignore_ascii_case("PAT") {
            Some(Self::Patch)
        } else if t.eq_ignore_ascii_case("DELETE") || t.eq_ignore_ascii_case("DEL") {
            Some(Self::Delete)
        } else if t.eq_ignore_ascii_case("HEAD") {
            Some(Self::Head)
        } else {
            None
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim() {
            "POST" | "post" => Self::Post,
            "PUT" | "put" => Self::Put,
            "PATCH" | "patch" => Self::Patch,
            "DELETE" | "delete" | "DEL" => Self::Delete,
            "HEAD" | "head" => Self::Head,
            _ => Self::Get,
        }
    }

    pub fn has_body_typically(self) -> bool {
        matches!(self, Self::Post | Self::Put | Self::Patch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KvRow {
    pub enabled: bool,
    pub key: String,
    pub value: String,
}

impl KvRow {
    pub fn new(key: &str, value: &str) -> Self {
        Self {
            enabled: true,
            key: key.to_string(),
            value: value.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthKind {
    None,
    Bearer,
    Basic,
    ApiKey,
}

impl AuthKind {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Bearer,
            2 => Self::Basic,
            3 => Self::ApiKey,
            _ => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Bearer => "Bearer",
            Self::Basic => "Basic",
            Self::ApiKey => "API Key",
        }
    }

    pub fn from_tag(s: &str) -> Self {
        match s.trim() {
            "bearer" => Self::Bearer,
            "basic" => Self::Basic,
            "apikey" => Self::ApiKey,
            _ => Self::None,
        }
    }

    pub fn to_tag(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Bearer => "bearer",
            Self::Basic => "basic",
            Self::ApiKey => "apikey",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthConfig {
    pub kind: AuthKind,
    /// Bearer token, Basic username, or API Key value
    pub primary: String,
    /// Basic password or API Key header name (default `X-API-Key`)
    pub secondary: String,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            kind: AuthKind::None,
            primary: String::new(),
            secondary: String::from("X-API-Key"),
        }
    }
}

impl AuthConfig {
    pub fn header_pair(&self) -> Option<(String, String)> {
        match self.kind {
            AuthKind::None => None,
            AuthKind::Bearer => {
                if self.primary.trim().is_empty() {
                    None
                } else {
                    Some((
                        String::from("Authorization"),
                        format!("Bearer {}", self.primary.trim()),
                    ))
                }
            }
            AuthKind::Basic => {
                if self.primary.is_empty() && self.secondary.is_empty() {
                    None
                } else {
                    let raw = format!("{}:{}", self.primary, self.secondary);
                    let enc = base64_encode(raw.as_bytes());
                    Some((String::from("Authorization"), format!("Basic {enc}")))
                }
            }
            AuthKind::ApiKey => {
                let hdr = if self.secondary.trim().is_empty() {
                    "X-API-Key"
                } else {
                    self.secondary.trim()
                };
                if self.primary.trim().is_empty() {
                    None
                } else {
                    Some((hdr.to_string(), self.primary.trim().to_string()))
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Live,
    Local,
    Mock,
}

impl Environment {
    pub fn label(self) -> &'static str {
        match self {
            Self::Live => "Env: Live",
            Self::Local => "Env: Local",
            Self::Mock => "Env: Mock",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Live => Self::Local,
            Self::Local => Self::Mock,
            Self::Mock => Self::Live,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Live => Self::Mock,
            Self::Local => Self::Live,
            Self::Mock => Self::Local,
        }
    }

    pub fn base_url(self) -> &'static str {
        match self {
            Self::Live => "https://api.freemodos.com",
            Self::Local => "http://10.0.2.2:8080",
            Self::Mock => "mock://sandbox.local",
        }
    }

    pub fn token(self) -> &'static str {
        match self {
            Self::Live => "fmos_live_demo_token_94a2c",
            Self::Local => "fmos_local_dev_token",
            Self::Mock => "fmos_mock_sandbox_token",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Local => "local",
            Self::Mock => "mock",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarFilter {
    All,
    Saved,
    History,
}

impl SidebarFilter {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Saved,
            2 => Self::History,
            _ => Self::All,
        }
    }

    pub fn to_idx(self) -> usize {
        match self {
            Self::All => 0,
            Self::Saved => 1,
            Self::History => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestTab {
    Params,
    Headers,
    Body,
    Auth,
    Curl,
}

impl RequestTab {
    pub fn from_idx(i: usize) -> Self {
        match i {
            0 => Self::Params,
            1 => Self::Headers,
            2 => Self::Body,
            3 => Self::Auth,
            4 => Self::Curl,
            _ => Self::Headers,
        }
    }

    pub fn to_idx(self) -> usize {
        match self {
            Self::Params => 0,
            Self::Headers => 1,
            Self::Body => 2,
            Self::Auth => 3,
            Self::Curl => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseTab {
    Pretty,
    Raw,
    Headers,
    Wire,
}

impl ResponseTab {
    pub fn from_idx(i: usize) -> Self {
        match i {
            0 => Self::Pretty,
            1 => Self::Raw,
            2 => Self::Headers,
            3 => Self::Wire,
            _ => Self::Pretty,
        }
    }

    pub fn to_idx(self) -> usize {
        match self {
            Self::Pretty => 0,
            Self::Raw => 1,
            Self::Headers => 2,
            Self::Wire => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Url,
    Body,
    KvKey(usize),
    KvValue(usize),
    AuthPrimary,
    AuthSecondary,
    Response,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiResponse {
    pub status: u16,
    pub reason: String,
    pub elapsed_ms: u64,
    pub byte_len: usize,
    pub source_tag: String,
    pub headers: Vec<(String, String)>,
    pub raw_body: String,
    pub pretty_body: String,
    pub wire_trace: String,
    pub is_json: bool,
}

impl ApiResponse {
    pub fn ready_placeholder() -> Self {
        let body = "{\n  \"message\": \"Click Send (or Ctrl+Enter) to execute this request.\",\n  \"tip\": \"Switch Env to Mock for instant offline simulation.\"\n}";
        Self {
            status: 0,
            reason: String::from("Ready"),
            elapsed_ms: 0,
            byte_len: body.len(),
            source_tag: String::from("Idle"),
            headers: vec![],
            raw_body: body.to_string(),
            pretty_body: body.to_string(),
            wire_trace: String::from("# No request sent yet. Click Send (Ctrl+Enter) to inspect wire HTTP."),
            is_json: true,
        }
    }

    pub fn from_parts(
        status: u16,
        reason: String,
        elapsed_ms: u64,
        source_tag: &str,
        headers: Vec<(String, String)>,
        raw_body: String,
        wire_trace: String,
    ) -> Self {
        let byte_len = raw_body.len();
        let (pretty_body, is_json) = match pretty_print_json(&raw_body) {
            Ok(p) => (p, true),
            Err(_) => (raw_body.clone(), false),
        };
        Self {
            status,
            reason,
            elapsed_ms,
            byte_len,
            source_tag: source_tag.to_string(),
            headers,
            raw_body,
            pretty_body,
            wire_trace,
            is_json,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiRequest {
    pub name: String,
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<KvRow>,
    pub body: String,
    pub auth: AuthConfig,
    pub saved: bool,
    pub last_response: ApiResponse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub name: String,
    pub method: HttpMethod,
    pub resolved_url: String,
    pub status: u16,
    pub elapsed_ms: u64,
    pub response: ApiResponse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedHttpUrl {
    pub scheme: UrlScheme,
    pub host: String,
    pub port: u16,
    pub path_and_query: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlScheme {
    Http,
    Https,
    Mock,
}

impl UrlScheme {
    pub fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
            Self::Mock => 80,
        }
    }

    pub fn as_tag(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::Https => "HTTPS",
            Self::Mock => "Mock",
        }
    }
}

pub fn parse_http_url(raw: &str) -> Option<ParsedHttpUrl> {
    let trimmed = raw.trim();
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (UrlScheme::Https, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (UrlScheme::Http, r)
    } else if let Some(r) = trimmed.strip_prefix("mock://") {
        (UrlScheme::Mock, r)
    } else {
        return None;
    };
    if rest.is_empty() {
        return None;
    }
    let rest = rest.split('#').next().unwrap_or(rest);
    let split_idx = rest.find(|c| c == '/' || c == '?');
    let (authority, path_part) = match split_idx {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return None;
    }
    let (host, port) = if let Some(colon) = authority.rfind(':') {
        let h = &authority[..colon];
        let p_str = &authority[colon + 1..];
        let p: u16 = p_str.parse().ok()?;
        if h.is_empty() || p == 0 {
            return None;
        }
        (h, p)
    } else {
        (authority, scheme.default_port())
    };
    let path_and_query = if path_part.starts_with('?') {
        format!("/{path_part}")
    } else if path_part.is_empty() {
        String::from("/")
    } else {
        path_part.to_string()
    };
    Some(ParsedHttpUrl {
        scheme,
        host: host.to_string(),
        port,
        path_and_query,
    })
}

pub fn parse_ipv4_literal(host: &str) -> Option<[u8; 4]> {
    let mut parts = host.split('.');
    let mut out = [0u8; 4];
    for slot in &mut out {
        let seg = parts.next()?;
        if seg.is_empty() || seg.len() > 3 || !seg.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = seg.parse::<u8>().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(out)
}

pub fn resolve_template(input: &str, env: Environment) -> String {
    input
        .replace("{{base_url}}", env.base_url())
        .replace("{{token}}", env.token())
        .replace("{{env}}", env.name())
}

pub fn parse_query_params(url: &str) -> Vec<KvRow> {
    let no_frag = url.split('#').next().unwrap_or(url);
    let Some(q_idx) = no_frag.find('?') else {
        return Vec::new();
    };
    let query = &no_frag[q_idx + 1..];
    if query.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some(eq) = pair.find('=') {
            out.push(KvRow::new(&pair[..eq], &pair[eq + 1..]));
        } else {
            out.push(KvRow::new(pair, ""));
        }
    }
    out
}

pub fn rebuild_url_with_params(url: &str, params: &[KvRow]) -> String {
    let base = url.split('?').next().unwrap_or(url);
    let mut active = Vec::new();
    for p in params {
        if !p.enabled || p.key.is_empty() {
            continue;
        }
        if p.value.is_empty() {
            active.push(p.key.clone());
        } else {
            active.push(format!("{}={}", p.key, p.value));
        }
    }
    if active.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", active.join("&"))
    }
}

pub fn short_url_subtitle(url: &str) -> String {
    let trimmed = url.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .or_else(|| trimmed.strip_prefix("mock://"))
        .unwrap_or(trimmed);
    let raw = if let Some(slash) = without_scheme.find('/') {
        &without_scheme[slash..]
    } else {
        without_scheme
    };
    if raw.chars().count() > 26 {
        let prefix: String = raw.chars().take(23).collect();
        format!("{prefix}...")
    } else {
        raw.to_string()
    }
}

/// Pure-Rust zero-dependency Base64 encoder (RFC 4648) for HTTP Basic Auth.
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i] as u32;
        let b1 = if i + 1 < input.len() { input[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < input.len() {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

pub fn collect_effective_headers(req: &ApiRequest, env: Environment) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut has_auth = false;
    let mut has_content_type = false;
    let mut has_user_agent = false;
    let mut has_accept = false;

    for h in &req.headers {
        if !h.enabled {
            continue;
        }
        let k = h.key.trim();
        if k.is_empty() {
            continue;
        }
        let v = resolve_template(h.value.trim(), env);
        if k.eq_ignore_ascii_case("authorization") {
            has_auth = true;
        } else if k.eq_ignore_ascii_case("content-type") {
            has_content_type = true;
        } else if k.eq_ignore_ascii_case("user-agent") {
            has_user_agent = true;
        } else if k.eq_ignore_ascii_case("accept") {
            has_accept = true;
        }
        out.push((k.to_string(), v));
    }

    if let Some((ak, av)) = req.auth.header_pair() {
        let av = resolve_template(&av, env);
        if !(ak.eq_ignore_ascii_case("authorization") && has_auth) {
            out.push((ak, av));
        }
    }
    if !has_user_agent {
        out.push((String::from("User-Agent"), String::from("FreeModOS-APIClient/0.2")));
    }
    if !has_accept {
        out.push((String::from("Accept"), String::from("*/*")));
    }
    if !has_content_type && !req.body.trim().is_empty() && req.method != HttpMethod::Get && req.method != HttpMethod::Head {
        out.push((String::from("Content-Type"), String::from("application/json")));
    }
    out
}

/// Build HTTP/1.1 wire bytes and a human-readable outgoing wire trace.
pub fn build_http_request_wire(
    req: &ApiRequest,
    parsed: &ParsedHttpUrl,
    env: Environment,
) -> (Vec<u8>, String) {
    let body_bytes = if matches!(req.method, HttpMethod::Get | HttpMethod::Head) {
        &[][..]
    } else {
        req.body.as_bytes()
    };
    let host_hdr = if parsed.port != parsed.scheme.default_port() {
        format!("{}:{}", parsed.host, parsed.port)
    } else {
        parsed.host.clone()
    };

    let mut head = String::new();
    head.push_str(req.method.as_str());
    head.push(' ');
    head.push_str(&parsed.path_and_query);
    head.push_str(" HTTP/1.1\r\n");
    head.push_str("Host: ");
    head.push_str(&host_hdr);
    head.push_str("\r\n");

    let headers = collect_effective_headers(req, env);
    let mut has_conn = false;
    let mut has_enc = false;
    for (k, v) in &headers {
        if k.eq_ignore_ascii_case("host") || k.eq_ignore_ascii_case("content-length") {
            continue;
        }
        if k.eq_ignore_ascii_case("connection") {
            has_conn = true;
        }
        if k.eq_ignore_ascii_case("accept-encoding") {
            has_enc = true;
        }
        let clean_k = sanitize_header_token(k);
        let clean_v = sanitize_header_value(v);
        head.push_str(&clean_k);
        head.push_str(": ");
        head.push_str(&clean_v);
        head.push_str("\r\n");
    }
    if !has_enc {
        head.push_str("Accept-Encoding: identity\r\n");
    }
    if !has_conn {
        head.push_str("Connection: close\r\n");
    }
    if !body_bytes.is_empty() {
        head.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    }
    head.push_str("\r\n");

    let mut wire = Vec::with_capacity(head.len() + body_bytes.len());
    wire.extend_from_slice(head.as_bytes());
    wire.extend_from_slice(body_bytes);

    let mut trace = String::from(">>> REQUEST\n");
    for line in head.lines() {
        if !line.is_empty() {
            trace.push_str("> ");
            trace.push_str(line);
            trace.push('\n');
        }
    }
    if !body_bytes.is_empty() {
        trace.push_str(">\n");
        let preview = if req.body.len() > 1024 {
            &req.body[..char_boundary_floor(&req.body, 1024)]
        } else {
            &req.body
        };
        trace.push_str(preview);
        trace.push('\n');
    }
    (wire, trace)
}

fn sanitize_header_token(s: &str) -> String {
    s.chars()
        .filter(|&c| c.is_ascii_graphic() && c != ':')
        .collect()
}

fn sanitize_header_value(s: &str) -> String {
    s.chars().filter(|&c| c != '\r' && c != '\n').collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedResponseHead {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub content_length: Option<u64>,
    pub chunked: bool,
    pub location: Option<String>,
    pub header_end: usize,
    pub raw_head_text: String,
}

/// Parses full HTTP/1.x status line and all response headers once `\r\n\r\n` has arrived.
pub fn parse_full_response_head(buf: &[u8]) -> Option<ParsedResponseHead> {
    let end_pos = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head_str = String::from_utf8_lossy(&buf[..end_pos]).into_owned();
    let mut lines = head_str.lines();
    let status_line = lines.next()?.trim();
    let sp1 = status_line.find(' ')?;
    let after_ver = status_line[sp1 + 1..].trim();
    let (code_str, reason_str) = match after_ver.find(' ') {
        Some(idx) => (&after_ver[..idx], after_ver[idx + 1..].trim()),
        None => (after_ver, default_status_reason(after_ver.parse().unwrap_or(0))),
    };
    let status: u16 = code_str.parse().ok()?;
    let reason = if reason_str.is_empty() {
        default_status_reason(status).to_string()
    } else {
        reason_str.to_string()
    };

    let mut headers = Vec::new();
    let mut content_length = None;
    let mut chunked = false;
    let mut location = None;

    for raw_line in lines {
        let line = raw_line.trim();
        let Some(colon) = line.find(':') else {
            continue;
        };
        let k = line[..colon].trim();
        let v = line[colon + 1..].trim();
        if k.is_empty() {
            continue;
        }
        if k.eq_ignore_ascii_case("content-length") {
            content_length = v.parse::<u64>().ok();
        } else if k.eq_ignore_ascii_case("transfer-encoding") {
            if v.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
        } else if k.eq_ignore_ascii_case("location") {
            location = Some(v.to_string());
        }
        headers.push((k.to_string(), v.to_string()));
    }

    Some(ParsedResponseHead {
        status,
        reason,
        headers,
        content_length,
        chunked,
        location,
        header_end: end_pos + 4,
        raw_head_text: head_str,
    })
}

pub fn default_status_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Response",
    }
}

/// Generates a clean, shell-escaped `curl` command representing the request.
pub fn build_curl_command(req: &ApiRequest, env: Environment) -> String {
    let resolved_url = resolve_template(req.url.trim(), env);
    let mut out = format!("curl -X {} '{}'", req.method.as_str(), escape_single_quotes(&resolved_url));
    for (k, v) in collect_effective_headers(req, env) {
        out.push_str(&format!(
            " \\\n  -H '{}: {}'",
            escape_single_quotes(&k),
            escape_single_quotes(&v)
        ));
    }
    if !req.body.trim().is_empty() && !matches!(req.method, HttpMethod::Get | HttpMethod::Head) {
        let compact = minify_json(&req.body).unwrap_or_else(|_| req.body.trim().to_string());
        out.push_str(&format!(" \\\n  -d '{}'", escape_single_quotes(&compact)));
    }
    out
}

fn escape_single_quotes(s: &str) -> String {
    s.replace('\'', "'\\''")
}

/// Returns true if an HTTP header key typically carries credentials, tokens, or secrets.
pub fn is_sensitive_header_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    lower.contains("auth")
        || lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password")
        || lower.contains("passwd")
        || lower.contains("cookie")
        || lower.contains("api-key")
        || lower.contains("apikey")
        || lower.contains("access-key")
        || lower.contains("private-key")
        || lower.ends_with("-key")
        || lower == "key"
}

/// Redacts sensitive header values (Authorization, API keys, Cookies, Tokens) from
/// multi-line previews such as cURL commands, response headers, and wire traces so
/// credentials never leak into semantic UI node values.
pub fn redact_sensitive_text(text: &str) -> String {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        // Handle `-H 'Key: Value'` lines in generated cURL
        if let Some(rest) = trimmed.strip_prefix("-H '") {
            if let Some(colon) = rest.find(':') {
                let key = &rest[..colon];
                if is_sensitive_header_key(key) {
                    let suffix = if trimmed.ends_with('\\') { " \\" } else { "" };
                    out.push(format!("  -H '{}: [REDACTED]'{suffix}", key.trim()));
                    continue;
                }
            }
        }
        // Handle `> Header: Value`, `< Header: Value`, or `Header: Value`
        let (prefix, body) = if let Some(b) = line.strip_prefix("> ") {
            ("> ", b)
        } else if let Some(b) = line.strip_prefix("< ") {
            ("< ", b)
        } else {
            ("", line)
        };
        if let Some(colon) = body.find(':') {
            let key = &body[..colon];
            if !key.contains(' ') && is_sensitive_header_key(key) {
                out.push(format!("{prefix}{}: [REDACTED]", key.trim()));
                continue;
            }
        }
        out.push(line.to_string());
    }
    out.join("\n")
}

/// Format byte sizes cleanly using integer arithmetic only (zero float!).
pub fn format_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        let tenths = (bytes * 10) / 1024;
        format!("{}.{} KB", tenths / 10, tenths % 10)
    } else {
        let tenths = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    }
}

// ============================================================================
// RFC-8259 JSON Validator, Pretty-Printer, Minifier & Syntax Highlighter
// ============================================================================

struct JsonScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonScanner<'a> {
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

    fn parse_value(&mut self, out: &mut String, indent: usize, pretty: bool, depth: usize) -> Result<(), &'static str> {
        if depth > 64 {
            return Err("JSON nesting too deep");
        }
        self.skip_ws();
        let b = self.peek().ok_or("unexpected end of JSON")?;
        match b {
            b'{' => self.parse_object(out, indent, pretty, depth + 1),
            b'[' => self.parse_array(out, indent, pretty, depth + 1),
            b'"' => self.parse_string(out),
            b't' => self.expect_lit(b"true", out),
            b'f' => self.expect_lit(b"false", out),
            b'n' => self.expect_lit(b"null", out),
            b'-' | b'0'..=b'9' => self.parse_number(out),
            _ => Err("unexpected token in JSON"),
        }
    }

    fn expect_lit(&mut self, lit: &[u8], out: &mut String) -> Result<(), &'static str> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            if let Ok(s) = core::str::from_utf8(lit) {
                out.push_str(s);
            }
            Ok(())
        } else {
            Err("invalid JSON literal")
        }
    }

    fn parse_string(&mut self, out: &mut String) -> Result<(), &'static str> {
        if self.peek() != Some(b'"') {
            return Err("expected string quote");
        }
        let start = self.pos;
        self.pos += 1;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                if let Ok(s) = core::str::from_utf8(&self.bytes[start..self.pos]) {
                    out.push_str(s);
                }
                return Ok(());
            } else if b == b'\\' {
                self.pos += 1;
                let esc = self.peek().ok_or("unterminated escape")?;
                match esc {
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => self.pos += 1,
                    b'u' => {
                        self.pos += 1;
                        for _ in 0..4 {
                            let h = self.peek().ok_or("short unicode escape")?;
                            if !h.is_ascii_hexdigit() {
                                return Err("invalid hex in unicode escape");
                            }
                            self.pos += 1;
                        }
                    }
                    _ => return Err("invalid escape character"),
                }
            } else if b < 0x20 {
                return Err("unescaped control character in string");
            } else {
                self.pos += 1;
            }
        }
        Err("unterminated JSON string")
    }

    fn parse_number(&mut self, out: &mut String) -> Result<(), &'static str> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err("invalid JSON number"),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err("expected digits after decimal point");
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err("expected exponent digits");
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if let Ok(s) = core::str::from_utf8(&self.bytes[start..self.pos]) {
            out.push_str(s);
        }
        Ok(())
    }

    fn parse_object(&mut self, out: &mut String, indent: usize, pretty: bool, depth: usize) -> Result<(), &'static str> {
        self.pos += 1; // '{'
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            out.push_str("{}");
            return Ok(());
        }
        out.push('{');
        let next_indent = indent + 2;
        loop {
            if pretty {
                out.push('\n');
                push_spaces(out, next_indent);
            }
            self.skip_ws();
            self.parse_string(out)?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err("expected ':' after object key");
            }
            self.pos += 1;
            if pretty {
                out.push_str(": ");
            } else {
                out.push(':');
            }
            self.parse_value(out, next_indent, pretty, depth)?;
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    out.push(',');
                }
                Some(b'}') => {
                    self.pos += 1;
                    if pretty {
                        out.push('\n');
                        push_spaces(out, indent);
                    }
                    out.push('}');
                    return Ok(());
                }
                _ => return Err("expected ',' or '}' in object"),
            }
        }
    }

    fn parse_array(&mut self, out: &mut String, indent: usize, pretty: bool, depth: usize) -> Result<(), &'static str> {
        self.pos += 1; // '['
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            out.push_str("[]");
            return Ok(());
        }
        out.push('[');
        let next_indent = indent + 2;
        loop {
            if pretty {
                out.push('\n');
                push_spaces(out, next_indent);
            }
            self.parse_value(out, next_indent, pretty, depth)?;
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    out.push(',');
                }
                Some(b']') => {
                    self.pos += 1;
                    if pretty {
                        out.push('\n');
                        push_spaces(out, indent);
                    }
                    out.push(']');
                    return Ok(());
                }
                _ => return Err("expected ',' or ']' in array"),
            }
        }
    }
}

fn push_spaces(out: &mut String, count: usize) {
    for _ in 0..count {
        out.push(' ');
    }
}

pub fn pretty_print_json(src: &str) -> Result<String, &'static str> {
    let mut sc = JsonScanner::new(src);
    let mut out = String::with_capacity(src.len() + 64);
    sc.parse_value(&mut out, 0, true, 0)?;
    sc.skip_ws();
    if sc.pos != sc.bytes.len() {
        return Err("trailing characters after JSON");
    }
    Ok(out)
}

pub fn minify_json(src: &str) -> Result<String, &'static str> {
    let mut sc = JsonScanner::new(src);
    let mut out = String::with_capacity(src.len());
    sc.parse_value(&mut out, 0, false, 0)?;
    sc.skip_ws();
    if sc.pos != sc.bytes.len() {
        return Err("trailing characters after JSON");
    }
    Ok(out)
}

pub fn is_valid_json(src: &str) -> bool {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return true;
    }
    let mut sc = JsonScanner::new(trimmed);
    let mut sink = String::new();
    sc.parse_value(&mut sink, 0, false, 0).is_ok() && {
        sc.skip_ws();
        sc.pos == sc.bytes.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonTokenKind {
    Key,
    String,
    Number,
    BoolNull,
    Punct,
    Plain,
}

/// Tokenizes a single line of pretty-printed JSON into `(start, end, kind)` byte spans.
pub fn tokenize_json_line(line: &str) -> Vec<(usize, usize, JsonTokenKind)> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b' ' || b == b'\t' {
            let start = i;
            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
            out.push((start, i, JsonTokenKind::Plain));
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
            while look < bytes.len() && (bytes[look] == b' ' || bytes[look] == b'\t') {
                look += 1;
            }
            let kind = if look < bytes.len() && bytes[look] == b':' {
                JsonTokenKind::Key
            } else {
                JsonTokenKind::String
            };
            out.push((start, i, kind));
        } else if matches!(b, b'{' | b'}' | b'[' | b']' | b':' | b',') {
            out.push((i, i + 1, JsonTokenKind::Punct));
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
            out.push((start, i, JsonTokenKind::Number));
        } else if bytes[i..].starts_with(b"true") {
            out.push((i, i + 4, JsonTokenKind::BoolNull));
            i += 4;
        } else if bytes[i..].starts_with(b"false") {
            out.push((i, i + 5, JsonTokenKind::BoolNull));
            i += 5;
        } else if bytes[i..].starts_with(b"null") {
            out.push((i, i + 4, JsonTokenKind::BoolNull));
            i += 4;
        } else {
            let start = i;
            i += 1;
            while i < bytes.len()
                && !matches!(bytes[i], b' ' | b'\t' | b'"' | b'{' | b'}' | b'[' | b']' | b':' | b',')
            {
                i += 1;
            }
            out.push((start, i, JsonTokenKind::Plain));
        }
    }
    out
}

// ============================================================================
// Offline Mock Responder (instant simulation for mock:// or Env::Mock)
// ============================================================================

pub fn execute_mock_request(
    req: &ApiRequest,
    resolved_url: &str,
    env: Environment,
    seq: u64,
) -> ApiResponse {
    let parsed = parse_http_url(resolved_url).unwrap_or(ParsedHttpUrl {
        scheme: UrlScheme::Mock,
        host: String::from("sandbox.local"),
        port: 80,
        path_and_query: String::from("/"),
    });
    let (_, mut wire) = build_http_request_wire(req, &parsed, env);

    let (status, reason, latency_ms) = match req.method {
        HttpMethod::Post => (201u16, "Created", 24 + (seq % 19)),
        HttpMethod::Delete => (200u16, "OK", 18 + (seq % 13)),
        HttpMethod::Put | HttpMethod::Patch => (200u16, "OK", 29 + (seq % 17)),
        HttpMethod::Head => (200u16, "OK", 9 + (seq % 7)),
        HttpMethod::Get => (200u16, "OK", 16 + (seq % 21)),
    };

    let params = parse_query_params(resolved_url);
    let mut param_json = String::from("{");
    for (idx, p) in params.iter().enumerate() {
        if idx > 0 {
            param_json.push(',');
        }
        param_json.push_str(&format!(
            "\"{}\":\"{}\"",
            json_escape(&p.key),
            json_escape(&p.value)
        ));
    }
    param_json.push('}');

    let effective_headers = collect_effective_headers(req, env);
    let mut hdr_json = String::from("{");
    for (idx, (k, v)) in effective_headers.iter().enumerate() {
        if idx > 0 {
            hdr_json.push(',');
        }
        hdr_json.push_str(&format!("\"{}\":\"{}\"", json_escape(k), json_escape(v)));
    }
    hdr_json.push('}');

    let body_echo = if req.body.trim().is_empty() || matches!(req.method, HttpMethod::Get | HttpMethod::Head) {
        String::from("null")
    } else if let Ok(compact) = minify_json(&req.body) {
        compact
    } else {
        format!("\"{}\"", json_escape(req.body.trim()))
    };

    let raw_body = if req.method == HttpMethod::Head {
        String::new()
    } else {
        format!(
            "{{\"ok\":true,\"engine\":\"freemodos-mock\",\"request_seq\":{},\"method\":\"{}\",\"url\":\"{}\",\"path\":\"{}\",\"query\":{},\"headers_sent\":{},\"body_received\":{}}}",
            seq,
            req.method.as_str(),
            json_escape(resolved_url),
            json_escape(&parsed.path_and_query),
            param_json,
            hdr_json,
            body_echo,
        )
    };

    let resp_headers = vec![
        (String::from("Content-Type"), String::from("application/json; charset=utf-8")),
        (String::from("X-Powered-By"), String::from("FreeModOS-APIClient-Mock/0.1")),
        (String::from("X-Request-Seq"), format!("req_{seq:04}")),
        (String::from("Cache-Control"), String::from("no-store")),
        (String::from("Content-Length"), format!("{}", raw_body.len())),
    ];

    wire.push_str(&format!("\n<<< RESPONSE (Mock Engine)\n< HTTP/1.1 {status} {reason}\n"));
    for (k, v) in &resp_headers {
        wire.push_str(&format!("< {k}: {v}\n"));
    }

    ApiResponse::from_parts(
        status,
        reason.to_string(),
        latency_ms,
        "Mock",
        resp_headers,
        raw_body,
        wire,
    )
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

// ============================================================================
// Bruno-Inspired Collection Persistence (.bru format)
// ============================================================================

pub fn serialize_collections(requests: &[ApiRequest]) -> String {
    let mut out = String::from("# FreeModOS API Client Collection v1\n");
    for req in requests {
        out.push_str("===REQUEST===\n");
        out.push_str(&format!("name: {}\n", escape_line(&req.name)));
        out.push_str(&format!("method: {}\n", req.method.as_str()));
        out.push_str(&format!("url: {}\n", escape_line(&req.url)));
        out.push_str(&format!("saved: {}\n", if req.saved { "1" } else { "0" }));
        out.push_str(&format!("auth_kind: {}\n", req.auth.kind.to_tag()));
        out.push_str(&format!("auth_primary: {}\n", escape_line(&req.auth.primary)));
        out.push_str(&format!("auth_secondary: {}\n", escape_line(&req.auth.secondary)));
        for h in &req.headers {
            out.push_str(&format!(
                "header: {}|{}|{}\n",
                if h.enabled { "1" } else { "0" },
                escape_line(&h.key),
                escape_line(&h.value)
            ));
        }
        out.push_str("body_begin\n");
        for line in req.body.split('\n') {
            out.push_str("  ");
            out.push_str(line.trim_end_matches('\r'));
            out.push('\n');
        }
        out.push_str("body_end\n");
    }
    out
}

pub fn deserialize_collections(raw: &str) -> Vec<ApiRequest> {
    let mut out = Vec::new();
    let mut cur: Option<ApiRequest> = None;
    let mut in_body = false;
    let mut body_lines: Vec<String> = Vec::new();

    for raw_line in raw.lines() {
        let line = raw_line.trim_end_matches('\r');
        if in_body {
            if line == "body_end" {
                in_body = false;
                if let Some(req) = cur.as_mut() {
                    req.body = body_lines.join("\n");
                }
                body_lines.clear();
            } else {
                let stripped = line.strip_prefix("  ").unwrap_or(line);
                body_lines.push(stripped.to_string());
            }
            continue;
        }

        if line == "===REQUEST===" {
            if let Some(prev) = cur.take() {
                out.push(prev);
            }
            cur = Some(ApiRequest {
                name: String::from("Untitled Request"),
                method: HttpMethod::Get,
                url: String::from("https://api.freemodos.com/v1/health"),
                headers: Vec::new(),
                body: String::new(),
                auth: AuthConfig::default(),
                saved: true,
                last_response: ApiResponse::ready_placeholder(),
            });
            continue;
        }
        let Some(req) = cur.as_mut() else {
            continue;
        };
        if line == "body_begin" {
            in_body = true;
            body_lines.clear();
        } else if let Some(v) = line.strip_prefix("name: ") {
            req.name = unescape_line(v);
        } else if let Some(v) = line.strip_prefix("method: ") {
            req.method = HttpMethod::from_str_lossy(v);
        } else if let Some(v) = line.strip_prefix("url: ") {
            req.url = unescape_line(v);
        } else if let Some(v) = line.strip_prefix("saved: ") {
            req.saved = v.trim() != "0";
        } else if let Some(v) = line.strip_prefix("auth_kind: ") {
            req.auth.kind = AuthKind::from_tag(v);
        } else if let Some(v) = line.strip_prefix("auth_primary: ") {
            req.auth.primary = unescape_line(v);
        } else if let Some(v) = line.strip_prefix("auth_secondary: ") {
            req.auth.secondary = unescape_line(v);
        } else if let Some(v) = line.strip_prefix("header: ") {
            let mut parts = v.splitn(3, '|');
            let en = parts.next().unwrap_or("1") != "0";
            let k = unescape_line(parts.next().unwrap_or(""));
            let val = unescape_line(parts.next().unwrap_or(""));
            req.headers.push(KvRow {
                enabled: en,
                key: k,
                value: val,
            });
        }
    }
    if let Some(last) = cur.take() {
        out.push(last);
    }
    out
}

fn escape_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '|' => out.push_str("\\p"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('p') => out.push('|'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

// ============================================================================
// Starter Collection (Rich, Realistic First-Launch Workbench)
// ============================================================================

pub fn default_starter_collection() -> Vec<ApiRequest> {
    let r1_body = r#"{"channel":"stable","abi":1,"total":20,"featured":[{"id":"apiclient","name":"API Client","version":"0.2.0","category":"development","pqc_signed":true},{"id":"devkit","name":"DevKit Toolbox","version":"0.1.0","category":"development","pqc_signed":true},{"id":"chess","name":"FreeModOS Chess","version":"0.1.0","category":"games","pqc_signed":true}],"signature":"ed25519+mldsa65"}"#;
    let r1_resp = ApiResponse::from_parts(
        200,
        String::from("OK"),
        38,
        "Cached",
        vec![
            (String::from("Content-Type"), String::from("application/json; charset=utf-8")),
            (String::from("Cache-Control"), String::from("public, max-age=300")),
            (String::from("X-Catalog-Serial"), String::from("1766592401")),
            (String::from("X-PQC-Signature"), String::from("ML-DSA-65 verified")),
        ],
        r1_body.to_string(),
        String::from(">>> REQUEST\n> GET /v1/store/catalog?channel=stable&limit=10 HTTP/1.1\n> Host: api.freemodos.com\n> Accept: application/json\n> User-Agent: FreeModOS-APIClient/0.2\n\n<<< RESPONSE\n< HTTP/1.1 200 OK\n< Content-Type: application/json; charset=utf-8\n< X-PQC-Signature: ML-DSA-65 verified\n"),
    );

    let r2_req_body = "{\n  \"username\": \"ada_lovelace\",\n  \"display_name\": \"Ada Lovelace\",\n  \"role\": \"developer\",\n  \"capabilities\": [\n    \"home-files\",\n    \"network\"\n  ],\n  \"active\": true\n}";
    let r2_resp_body = r#"{"id":"usr_1042","username":"ada_lovelace","role":"developer","status":"provisioned","capabilities":["home-files","network"],"created_at":"2026-12-25T01:20:00Z","quota_mb":512}"#;
    let r2_resp = ApiResponse::from_parts(
        201,
        String::from("Created"),
        64,
        "Cached",
        vec![
            (String::from("Content-Type"), String::from("application/json")),
            (String::from("Location"), String::from("/v1/users/usr_1042")),
            (String::from("X-Request-Id"), String::from("req_8841c0a2")),
        ],
        r2_resp_body.to_string(),
        String::from(">>> REQUEST\n> POST /v1/users HTTP/1.1\n> Host: api.freemodos.com\n> Authorization: Bearer fmos_live_demo_token_94a2c\n> Content-Type: application/json\n\n<<< RESPONSE\n< HTTP/1.1 201 Created\n< Location: /v1/users/usr_1042\n"),
    );

    let r3_req_body = "{\n  \"theme\": \"slate\",\n  \"locale\": \"en-US\",\n  \"telemetry\": false,\n  \"editor_tab_size\": 2\n}";
    let r3_resp_body = r#"{"uid":1000,"updated":true,"theme":"slate","locale":"en-US","revision":14}"#;
    let r3_resp = ApiResponse::from_parts(
        200,
        String::from("OK"),
        47,
        "Cached",
        vec![
            (String::from("Content-Type"), String::from("application/json")),
            (String::from("ETag"), String::from("\"rev-14-slate\"")),
        ],
        r3_resp_body.to_string(),
        String::from(">>> REQUEST\n> PUT /v1/users/1000/profile HTTP/1.1\n> Host: api.freemodos.com\n\n<<< RESPONSE\n< HTTP/1.1 200 OK\n"),
    );

    let r4_req_body = "{\n  \"hybrid_pqc_verify\": true,\n  \"delta_updates\": true,\n  \"max_parallel_jobs\": 4\n}";
    let r4_resp_body = r#"{"flags":{"hybrid_pqc_verify":true,"delta_updates":true,"max_parallel_jobs":4},"applied_ms":12}"#;
    let r4_resp = ApiResponse::from_parts(
        200,
        String::from("OK"),
        31,
        "Cached",
        vec![(String::from("Content-Type"), String::from("application/json"))],
        r4_resp_body.to_string(),
        String::from(">>> REQUEST\n> PATCH /v1/config/flags HTTP/1.1\n> Host: api.freemodos.com\n\n<<< RESPONSE\n< HTTP/1.1 200 OK\n"),
    );

    let r5_resp_body = r#"{"revoked":true,"session_id":"sess_7f29a","remaining_sessions":1}"#;
    let r5_resp = ApiResponse::from_parts(
        200,
        String::from("OK"),
        29,
        "Cached",
        vec![
            (String::from("Content-Type"), String::from("application/json")),
            (String::from("X-Audit-Log"), String::from("recorded")),
        ],
        r5_resp_body.to_string(),
        String::from(">>> REQUEST\n> DELETE /v1/sessions/sess_7f29a HTTP/1.1\n> Host: api.freemodos.com\n\n<<< RESPONSE\n< HTTP/1.1 200 OK\n"),
    );

    let r6_resp_body = r#"{"service":"freemodos-host-gateway","status":"healthy","uptime_s":4821,"endpoints":["/health","/metrics","/v1/echo"]}"#;
    let r6_resp = ApiResponse::from_parts(
        200,
        String::from("OK"),
        6,
        "Cached",
        vec![
            (String::from("Content-Type"), String::from("application/json")),
            (String::from("Server"), String::from("HostDevServer/1.0")),
        ],
        r6_resp_body.to_string(),
        String::from(">>> REQUEST\n> GET /health HTTP/1.1\n> Host: 10.0.2.2:8080\n\n<<< RESPONSE\n< HTTP/1.1 200 OK\n"),
    );

    let r7_resp_body = r#"{"ok":true,"engine":"freemodos-mock","message":"Instant offline sandbox endpoint","try":"Click Send or Ctrl+Enter to test live mock echo!"}"#;
    let r7_resp = ApiResponse::from_parts(
        200,
        String::from("OK"),
        14,
        "Mock",
        vec![
            (String::from("Content-Type"), String::from("application/json; charset=utf-8")),
            (String::from("X-Powered-By"), String::from("FreeModOS-APIClient-Mock/0.1")),
        ],
        r7_resp_body.to_string(),
        String::from(">>> REQUEST\n> GET /v1/echo?format=pretty&demo=true HTTP/1.1\n> Host: sandbox.local\n\n<<< RESPONSE\n< HTTP/1.1 200 OK\n"),
    );

    vec![
        ApiRequest {
            name: String::from("Store Catalog"),
            method: HttpMethod::Get,
            url: String::from("{{base_url}}/v1/store/catalog?channel=stable"),
            headers: vec![
                KvRow::new("Accept", "application/json"),
                KvRow::new("User-Agent", "FreeModOS-APIClient/0.2"),
                KvRow::new("X-OS-ABI", "1"),
            ],
            body: String::new(),
            auth: AuthConfig::default(),
            saved: true,
            last_response: r1_resp,
        },
        ApiRequest {
            name: String::from("Create User"),
            method: HttpMethod::Post,
            url: String::from("{{base_url}}/v1/users"),
            headers: vec![
                KvRow::new("Content-Type", "application/json"),
                KvRow::new("Accept", "application/json"),
                KvRow::new("X-Client-Track", "native-uitk"),
            ],
            body: r2_req_body.to_string(),
            auth: AuthConfig {
                kind: AuthKind::Bearer,
                primary: String::from("{{token}}"),
                secondary: String::from("X-API-Key"),
            },
            saved: true,
            last_response: r2_resp,
        },
        ApiRequest {
            name: String::from("Update Profile"),
            method: HttpMethod::Put,
            url: String::from("{{base_url}}/v1/users/1000/profile"),
            headers: vec![
                KvRow::new("Content-Type", "application/json"),
                KvRow::new("Accept", "application/json"),
            ],
            body: r3_req_body.to_string(),
            auth: AuthConfig {
                kind: AuthKind::Bearer,
                primary: String::from("{{token}}"),
                secondary: String::from("X-API-Key"),
            },
            saved: true,
            last_response: r3_resp,
        },
        ApiRequest {
            name: String::from("Feature Flags"),
            method: HttpMethod::Patch,
            url: String::from("{{base_url}}/v1/config/flags"),
            headers: vec![
                KvRow::new("Content-Type", "application/json"),
                KvRow::new("X-Env", "{{env}}"),
            ],
            body: r4_req_body.to_string(),
            auth: AuthConfig::default(),
            saved: true,
            last_response: r4_resp,
        },
        ApiRequest {
            name: String::from("Revoke Session"),
            method: HttpMethod::Delete,
            url: String::from("{{base_url}}/v1/sessions/sess_7f29a"),
            headers: vec![KvRow::new("Accept", "application/json")],
            body: String::new(),
            auth: AuthConfig {
                kind: AuthKind::Bearer,
                primary: String::from("{{token}}"),
                secondary: String::from("X-API-Key"),
            },
            saved: true,
            last_response: r5_resp,
        },
        ApiRequest {
            name: String::from("Local Health"),
            method: HttpMethod::Get,
            url: String::from("http://10.0.2.2:8080/health"),
            headers: vec![KvRow::new("Accept", "application/json")],
            body: String::new(),
            auth: AuthConfig::default(),
            saved: true,
            last_response: r6_resp,
        },
        ApiRequest {
            name: String::from("Mock Echo Lab"),
            method: HttpMethod::Get,
            url: String::from("mock://sandbox.local/v1/echo?format=pretty&demo=true"),
            headers: vec![
                KvRow::new("Accept", "application/json"),
                KvRow::new("X-Demo-Mode", "offline"),
            ],
            body: String::new(),
            auth: AuthConfig::default(),
            saved: true,
            last_response: r7_resp,
        },
    ]
}

// ============================================================================
// Application State & Editing Operations
// ============================================================================

pub struct AppState {
    pub requests: Vec<ApiRequest>,
    pub selected: usize,
    pub history: Vec<HistoryEntry>,
    pub selected_history: Option<usize>,
    pub sidebar_filter: SidebarFilter,
    pub sidebar_scroll: usize,
    pub req_tab: RequestTab,
    pub resp_tab: ResponseTab,
    pub env: Environment,
    pub focus: FocusField,
    pub cursor: usize,
    pub kv_scroll: usize,
    pub body_scroll: usize,
    pub resp_scroll: usize,
    pub dirty: bool,
    pub sending: bool,
    pub mock_seq: u64,
    pub status_msg: String,
    pub params_cache: Vec<KvRow>,
    pub sem_log: SemanticLogger,
    pub clock_ms: u64,
}

impl AppState {
    pub fn new(loaded: Option<Vec<ApiRequest>>) -> Self {
        let from_disk = loaded.as_ref().is_some_and(|v| !v.is_empty());
        let requests = match loaded {
            Some(v) if !v.is_empty() => v,
            _ => default_starter_collection(),
        };
        let params_cache = parse_query_params(&requests[0].url);
        let count = requests.len();
        let mut sem_log = SemanticLogger::new("apiclient");
        #[cfg(target_os = "none")]
        let start_ms = userlib::syscall::clock_ns() / 1_000_000;
        #[cfg(not(target_os = "none"))]
        let start_ms = 1u64;
        if from_disk {
            sem_log.log_file(
                start_ms,
                LogActor::App,
                "collection.load",
                "/home/.appdata/apiclient/collections.bru",
                &format!("{count} requests"),
            );
        }
        sem_log.record(
            start_ms,
            app_semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "apiclient",
            &format!("requests={count} env=live"),
        );
        Self {
            requests,
            selected: 0,
            history: Vec::new(),
            selected_history: None,
            sidebar_filter: SidebarFilter::All,
            sidebar_scroll: 0,
            req_tab: RequestTab::Headers,
            resp_tab: ResponseTab::Pretty,
            env: Environment::Live,
            focus: FocusField::None,
            cursor: 0,
            kv_scroll: 0,
            body_scroll: 0,
            resp_scroll: 0,
            dirty: false,
            sending: false,
            mock_seq: 1,
            status_msg: format!("Loaded {count} requests  |  /home/.appdata/apiclient"),
            params_cache,
            sem_log,
            clock_ms: start_ms,
        }
    }

    pub fn now_ms(&mut self) -> u64 {
        #[cfg(target_os = "none")]
        {
            let ts = userlib::syscall::clock_ns() / 1_000_000;
            self.clock_ms = ts;
            ts
        }
        #[cfg(not(target_os = "none"))]
        {
            self.clock_ms = self.clock_ms.saturating_add(10);
            self.clock_ms
        }
    }

    pub fn select_request_index(&mut self, idx: usize) -> bool {
        if idx >= self.requests.len() {
            return false;
        }
        self.sidebar_filter = SidebarFilter::All;
        self.selected = idx;
        self.selected_history = None;
        self.focus = FocusField::None;
        self.kv_scroll = 0;
        self.body_scroll = 0;
        self.resp_scroll = 0;
        self.sync_params_from_url();
        self.ensure_selected_visible();
        let has_body =
            self.current().method.has_body_typically() && !self.current().body.trim().is_empty();
        self.req_tab = if has_body {
            RequestTab::Body
        } else {
            RequestTab::Headers
        };
        let name = self.current().name.clone();
        let method = self.current().method.as_str();
        let url = resolve_template(&self.current().url, self.env);
        self.status_msg = format!("Selected [{method}] {name}  ({url})");
        true
    }

    pub fn select_history_index(&mut self, idx: usize) -> bool {
        if idx >= self.history.len() {
            return false;
        }
        self.sidebar_filter = SidebarFilter::History;
        self.selected_history = Some(idx);
        self.resp_scroll = 0;
        let vis = crate::layout::SIDEBAR_VISIBLE_ROWS;
        if idx < self.sidebar_scroll {
            self.sidebar_scroll = idx;
        } else if idx >= self.sidebar_scroll + vis {
            self.sidebar_scroll = idx + 1 - vis;
        }
        if let Some(h) = self.history.get(idx) {
            self.status_msg = format!(
                "History: {} {} -> {} ({} ms)",
                h.method.as_str(),
                h.resolved_url,
                h.status,
                h.elapsed_ms
            );
        }
        true
    }

    pub fn rename_current(&mut self, name: &str) -> bool {
        let cleaned: String = name
            .trim()
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .take(48)
            .collect();
        if cleaned.is_empty() {
            return false;
        }
        self.current_mut().name = cleaned.clone();
        self.dirty = true;
        self.status_msg = format!("Renamed request to '{cleaned}'");
        true
    }

    pub fn upsert_param(&mut self, key: &str, value: &str) -> bool {
        let k = key.trim();
        if k.is_empty() {
            return false;
        }
        let v = value.trim();
        if let Some(pos) = self.params_cache.iter().position(|r| r.key == k) {
            self.params_cache[pos].value = v.to_string();
            self.params_cache[pos].enabled = true;
            self.ensure_kv_visible(pos);
        } else {
            self.params_cache.push(KvRow::new(k, v));
            let pos = self.params_cache.len() - 1;
            self.ensure_kv_visible(pos);
        }
        self.sync_url_from_params();
        self.status_msg = format!("Set query param '{k}'");
        true
    }

    pub fn upsert_header(&mut self, key: &str, value: &str) -> bool {
        let k = key.trim();
        if k.is_empty() {
            return false;
        }
        let v = value.trim();
        let headers = &mut self.current_mut().headers;
        let idx = if let Some(pos) = headers.iter().position(|r| r.key.eq_ignore_ascii_case(k)) {
            headers[pos].value = v.to_string();
            headers[pos].enabled = true;
            pos
        } else {
            headers.push(KvRow::new(k, v));
            headers.len() - 1
        };
        self.dirty = true;
        if self.req_tab == RequestTab::Headers {
            self.ensure_kv_visible(idx);
        }
        self.status_msg = format!("Set header '{k}'");
        true
    }

    pub fn delete_param_by_index_or_key(&mut self, spec: &str) -> bool {
        let s = spec.trim();
        let idx = if let Ok(i) = s.parse::<usize>() {
            (i < self.params_cache.len()).then_some(i)
        } else {
            self.params_cache.iter().position(|r| r.key == s)
        };
        let Some(i) = idx else {
            return false;
        };
        let removed = self.params_cache.remove(i);
        let max_scroll = self
            .params_cache
            .len()
            .saturating_sub(crate::layout::KV_VISIBLE_ROWS);
        self.kv_scroll = self.kv_scroll.min(max_scroll);
        self.sync_url_from_params();
        self.focus = FocusField::None;
        self.status_msg = format!("Removed query param '{}'", removed.key);
        true
    }

    pub fn delete_header_by_index_or_key(&mut self, spec: &str) -> bool {
        let s = spec.trim();
        let idx = if let Ok(i) = s.parse::<usize>() {
            (i < self.current().headers.len()).then_some(i)
        } else {
            self.current()
                .headers
                .iter()
                .position(|r| r.key.eq_ignore_ascii_case(s))
        };
        let Some(i) = idx else {
            return false;
        };
        let removed = self.current_mut().headers.remove(i);
        let max_scroll = self
            .current()
            .headers
            .len()
            .saturating_sub(crate::layout::KV_VISIBLE_ROWS);
        self.kv_scroll = self.kv_scroll.min(max_scroll);
        self.dirty = true;
        self.focus = FocusField::None;
        self.status_msg = format!("Removed header '{}'", removed.key);
        true
    }

    pub fn toggle_param_index(&mut self, idx: usize) -> bool {
        if let Some(row) = self.params_cache.get_mut(idx) {
            row.enabled = !row.enabled;
            let en = row.enabled;
            let k = row.key.clone();
            self.sync_url_from_params();
            self.status_msg = format!(
                "{} query param '{k}'",
                if en { "Enabled" } else { "Disabled" }
            );
            true
        } else {
            false
        }
    }

    pub fn toggle_header_index(&mut self, idx: usize) -> bool {
        if let Some(row) = self.current_mut().headers.get_mut(idx) {
            row.enabled = !row.enabled;
            let en = row.enabled;
            let k = row.key.clone();
            self.dirty = true;
            self.status_msg = format!(
                "{} header '{k}'",
                if en { "Enabled" } else { "Disabled" }
            );
            true
        } else {
            false
        }
    }

    pub fn current(&self) -> &ApiRequest {
        let idx = self.selected.min(self.requests.len().saturating_sub(1));
        &self.requests[idx]
    }

    pub fn current_mut(&mut self) -> &mut ApiRequest {
        let idx = self.selected.min(self.requests.len().saturating_sub(1));
        &mut self.requests[idx]
    }

    pub fn active_response(&self) -> &ApiResponse {
        if self.sidebar_filter == SidebarFilter::History {
            if let Some(hi) = self.selected_history {
                if let Some(entry) = self.history.get(hi) {
                    return &entry.response;
                }
            }
        }
        &self.current().last_response
    }

    pub fn sync_params_from_url(&mut self) {
        self.params_cache = parse_query_params(&self.current().url);
    }

    pub fn sync_url_from_params(&mut self) {
        let new_url = rebuild_url_with_params(&self.current().url, &self.params_cache);
        self.current_mut().url = new_url;
        self.dirty = true;
    }

    /// Indices into `requests` (for All / Saved) or `history` (for History).
    pub fn visible_sidebar_indices(&self) -> Vec<usize> {
        match self.sidebar_filter {
            SidebarFilter::All => (0..self.requests.len()).collect(),
            SidebarFilter::Saved => self
                .requests
                .iter()
                .enumerate()
                .filter_map(|(i, r)| r.saved.then_some(i))
                .collect(),
            SidebarFilter::History => (0..self.history.len()).collect(),
        }
    }

    pub fn select_sidebar_visible(&mut self, visible_row: usize) -> bool {
        let items = self.visible_sidebar_indices();
        let abs = self.sidebar_scroll + visible_row;
        let Some(&idx) = items.get(abs) else {
            return false;
        };
        if self.sidebar_filter == SidebarFilter::History {
            self.selected_history = Some(idx);
            self.resp_scroll = 0;
            if let Some(h) = self.history.get(idx) {
                self.status_msg = format!(
                    "History: {} {} -> {} ({} ms)",
                    h.method.as_str(),
                    h.resolved_url,
                    h.status,
                    h.elapsed_ms
                );
            }
            return true;
        }
        self.selected = idx;
        self.selected_history = None;
        self.focus = FocusField::None;
        self.kv_scroll = 0;
        self.body_scroll = 0;
        self.resp_scroll = 0;
        self.sync_params_from_url();
        // Automatically show Body tab for POST/PUT/PATCH requests, Headers for GET/DELETE/HEAD
        let has_body = self.current().method.has_body_typically() && !self.current().body.trim().is_empty();
        self.req_tab = if has_body {
            RequestTab::Body
        } else {
            RequestTab::Headers
        };
        let name = self.current().name.clone();
        let method = self.current().method.as_str();
        let url = resolve_template(&self.current().url, self.env);
        self.status_msg = format!("Selected [{method}] {name}  ({url})");
        true
    }

    pub fn add_new_request(&mut self) {
        let n = self.requests.len() + 1;
        let req = ApiRequest {
            name: format!("New Request {n}"),
            method: HttpMethod::Get,
            url: String::from("{{base_url}}/v1/resource"),
            headers: vec![KvRow::new("Accept", "application/json")],
            body: String::new(),
            auth: AuthConfig::default(),
            saved: true,
            last_response: ApiResponse::ready_placeholder(),
        };
        self.requests.push(req);
        self.sidebar_filter = SidebarFilter::All;
        self.selected = self.requests.len() - 1;
        self.selected_history = None;
        self.sync_params_from_url();
        self.focus = FocusField::Url;
        self.cursor = self.current().url.len();
        self.req_tab = RequestTab::Headers;
        self.dirty = true;
        self.ensure_selected_visible();
        self.status_msg = format!("Created request #{n}");
    }

    pub fn duplicate_selected(&mut self) {
        let mut copy = self.current().clone();
        copy.name = format!("{} Copy", copy.name);
        copy.saved = true;
        let insert_at = (self.selected + 1).min(self.requests.len());
        self.requests.insert(insert_at, copy);
        self.sidebar_filter = SidebarFilter::All;
        self.selected = insert_at;
        self.sync_params_from_url();
        self.dirty = true;
        self.ensure_selected_visible();
        self.status_msg = format!("Duplicated: {}", self.current().name);
    }

    pub fn delete_selected(&mut self) {
        if self.requests.len() <= 1 {
            self.status_msg = String::from("Cannot delete the last request in collection");
            return;
        }
        let removed = self.requests.remove(self.selected);
        if self.selected >= self.requests.len() {
            self.selected = self.requests.len() - 1;
        }
        self.sync_params_from_url();
        self.focus = FocusField::None;
        self.dirty = true;
        self.ensure_selected_visible();
        self.status_msg = format!("Deleted '{}'", removed.name);
    }

    fn ensure_selected_visible(&mut self) {
        let vis = crate::layout::SIDEBAR_VISIBLE_ROWS;
        if self.selected < self.sidebar_scroll {
            self.sidebar_scroll = self.selected;
        } else if self.selected >= self.sidebar_scroll + vis {
            self.sidebar_scroll = self.selected + 1 - vis;
        }
    }

    pub fn cycle_method(&mut self) {
        let next = self.current().method.next();
        self.set_method(next);
    }

    pub fn set_method(&mut self, method: HttpMethod) {
        self.current_mut().method = method;
        self.dirty = true;
        self.status_msg = format!("Method changed to {}", method.as_str());
    }

    pub fn cycle_env(&mut self) {
        self.set_env(self.env.next());
    }

    pub fn set_env(&mut self, env: Environment) {
        self.env = env;
        let resolved = resolve_template(&self.current().url, self.env);
        self.status_msg = format!("{} -> {}", self.env.label(), resolved);
    }

    pub fn set_url(&mut self, url: &str) {
        let cleaned: String = url
            .trim()
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .collect();
        self.current_mut().url = cleaned;
        self.sync_params_from_url();
        self.focus = FocusField::Url;
        self.cursor = self.current().url.len();
        self.dirty = true;
        let resolved = resolve_template(&self.current().url, self.env);
        self.status_msg = format!("URL updated ({resolved})");
    }

    pub fn set_body(&mut self, body: &str) {
        let normalized = body.replace("\r\n", "\n").replace('\r', "\n");
        let bytes = normalized.len();
        let validity = if normalized.trim().is_empty() {
            "Empty"
        } else if is_valid_json(&normalized) {
            "Valid JSON"
        } else {
            "Invalid JSON"
        };
        self.current_mut().body = normalized;
        self.body_scroll = 0;
        self.focus = FocusField::Body;
        self.cursor = self.current().body.len();
        self.dirty = true;
        self.status_msg = format!("Body updated ({bytes} B, {validity})");
    }

    pub fn set_auth_kind(&mut self, kind: AuthKind) {
        self.current_mut().auth.kind = kind;
        self.dirty = true;
        self.focus = if kind == AuthKind::None {
            FocusField::None
        } else {
            FocusField::AuthPrimary
        };
        self.cursor = self.current().auth.primary.len();
        self.status_msg = format!("Auth mode: {}", kind.label());
    }

    pub fn set_auth_field(&mut self, is_secondary: bool, value: &str) -> bool {
        let kind = self.current().auth.kind;
        if kind == AuthKind::None {
            return false;
        }
        if is_secondary && !matches!(kind, AuthKind::Basic | AuthKind::ApiKey) {
            return false;
        }
        let cleaned: String = value.chars().filter(|&c| c != '\r' && c != '\n').collect();
        if is_secondary {
            self.current_mut().auth.secondary = cleaned;
            self.focus = FocusField::AuthSecondary;
            self.cursor = self.current().auth.secondary.len();
        } else {
            self.current_mut().auth.primary = cleaned;
            self.focus = FocusField::AuthPrimary;
            self.cursor = self.current().auth.primary.len();
        }
        self.dirty = true;
        let field_name = match (kind, is_secondary) {
            (AuthKind::Bearer, false) => "Bearer token",
            (AuthKind::Basic, false) => "Basic username",
            (AuthKind::Basic, true) => "Basic password",
            (AuthKind::ApiKey, false) => "API key",
            (AuthKind::ApiKey, true) => "API key header",
            _ => "Auth field",
        };
        self.status_msg = format!("Updated {field_name}");
        true
    }

    pub fn set_kv_cell(&mut self, abs_idx: usize, is_value: bool, text: &str) -> bool {
        let cleaned: String = text.chars().filter(|&c| c != '\r' && c != '\n').collect();
        let is_params = self.req_tab == RequestTab::Params;
        let kind = if is_params { "query parameter" } else { "header" };
        let updated = if is_params {
            if let Some(row) = self.params_cache.get_mut(abs_idx) {
                if is_value {
                    row.value = cleaned;
                } else {
                    row.key = cleaned;
                }
                let key_preview = row.key.clone();
                self.sync_url_from_params();
                Some(key_preview)
            } else {
                None
            }
        } else if let Some(row) = self.current_mut().headers.get_mut(abs_idx) {
            if is_value {
                row.value = cleaned;
            } else {
                row.key = cleaned;
            }
            let key_preview = row.key.clone();
            self.dirty = true;
            Some(key_preview)
        } else {
            None
        };
        let Some(key_name) = updated else {
            return false;
        };
        self.focus = if is_value {
            FocusField::KvValue(abs_idx)
        } else {
            FocusField::KvKey(abs_idx)
        };
        self.cursor = self.active_field_text().map(|s| s.len()).unwrap_or(0);
        self.ensure_kv_visible(abs_idx);
        let label = if key_name.is_empty() {
            format!("#{}", abs_idx + 1)
        } else {
            key_name
        };
        self.status_msg = format!(
            "Updated {kind} '{}' {}",
            label,
            if is_value { "value" } else { "key" }
        );
        true
    }

    pub fn record_response(&mut self, resolved_url: String, resp: ApiResponse) {
        let name = self.current().name.clone();
        let method = self.current().method;
        let status = resp.status;
        let ms = resp.elapsed_ms;
        let reason = resp.reason.clone();
        self.current_mut().last_response = resp.clone();
        self.resp_scroll = 0;

        self.history.insert(
            0,
            HistoryEntry {
                name,
                method,
                resolved_url: resolved_url.clone(),
                status,
                elapsed_ms: ms,
                response: resp,
            },
        );
        if self.history.len() > 30 {
            self.history.truncate(30);
        }
        if status > 0 {
            self.status_msg = format!(
                "{} {} -> {} {} ({} ms)",
                method.as_str(),
                resolved_url,
                status,
                reason,
                ms
            );
        } else {
            self.status_msg = format!("{} {} -> {} ({} ms)", method.as_str(), resolved_url, reason, ms);
        }
    }

    pub fn should_use_mock(&self) -> (bool, String) {
        let resolved = resolve_template(self.current().url.trim(), self.env);
        let is_mock = self.env == Environment::Mock || resolved.starts_with("mock://");
        (is_mock, resolved)
    }

    pub fn kv_rows(&self) -> &[KvRow] {
        if self.req_tab == RequestTab::Params {
            &self.params_cache
        } else {
            &self.current().headers
        }
    }

    pub fn kv_add_row(&mut self) {
        if self.req_tab == RequestTab::Params {
            self.params_cache.push(KvRow::new("key", "value"));
            let idx = self.params_cache.len() - 1;
            self.sync_url_from_params();
            self.focus = FocusField::KvKey(idx);
            self.cursor = self.params_cache[idx].key.len();
            self.ensure_kv_visible(idx);
            self.status_msg = String::from("Added query parameter");
        } else {
            self.current_mut().headers.push(KvRow::new("X-Custom-Header", "value"));
            let idx = self.current().headers.len() - 1;
            self.focus = FocusField::KvKey(idx);
            self.cursor = self.current().headers[idx].key.len();
            self.dirty = true;
            self.ensure_kv_visible(idx);
            self.status_msg = String::from("Added HTTP header");
        }
    }

    pub fn kv_toggle_visible(&mut self, vis_idx: usize) -> bool {
        let idx = self.kv_scroll + vis_idx;
        if self.req_tab == RequestTab::Params {
            if let Some(row) = self.params_cache.get_mut(idx) {
                row.enabled = !row.enabled;
                let en = row.enabled;
                let k = row.key.clone();
                self.sync_url_from_params();
                self.status_msg = format!(
                    "{} query param '{}'",
                    if en { "Enabled" } else { "Disabled" },
                    k
                );
                return true;
            }
        } else if let Some(row) = self.current_mut().headers.get_mut(idx) {
            row.enabled = !row.enabled;
            let en = row.enabled;
            let k = row.key.clone();
            self.dirty = true;
            self.status_msg = format!(
                "{} header '{}'",
                if en { "Enabled" } else { "Disabled" },
                k
            );
            return true;
        }
        false
    }

    pub fn kv_delete_visible(&mut self, vis_idx: usize) -> bool {
        let idx = self.kv_scroll + vis_idx;
        if self.req_tab == RequestTab::Params {
            if idx < self.params_cache.len() {
                let removed = self.params_cache.remove(idx);
                let max_scroll = self.params_cache.len().saturating_sub(crate::layout::KV_VISIBLE_ROWS);
                self.kv_scroll = self.kv_scroll.min(max_scroll);
                self.sync_url_from_params();
                self.focus = FocusField::None;
                self.status_msg = format!("Removed query param '{}'", removed.key);
                return true;
            }
        } else if idx < self.current().headers.len() {
            let removed = self.current_mut().headers.remove(idx);
            let max_scroll = self.current().headers.len().saturating_sub(crate::layout::KV_VISIBLE_ROWS);
            self.kv_scroll = self.kv_scroll.min(max_scroll);
            self.dirty = true;
            self.focus = FocusField::None;
            self.status_msg = format!("Removed header '{}'", removed.key);
            return true;
        }
        false
    }

    pub fn scroll_kv(&mut self, delta: i32) {
        let total = self.kv_rows().len();
        let max_scroll = total.saturating_sub(crate::layout::KV_VISIBLE_ROWS);
        if delta < 0 {
            self.kv_scroll = self.kv_scroll.saturating_sub((-delta) as usize);
        } else {
            self.kv_scroll = (self.kv_scroll + (delta as usize)).min(max_scroll);
        }
    }

    /// Navigate up/down within the currently active sidebar filter (All, Saved, or History).
    pub fn select_sidebar_step(&mut self, delta: i32) -> bool {
        let indices = self.visible_sidebar_indices();
        if indices.is_empty() {
            return false;
        }
        let cur_pos = if self.sidebar_filter == SidebarFilter::History {
            self.selected_history
                .and_then(|hi| indices.iter().position(|&x| x == hi))
                .unwrap_or(0)
        } else {
            indices
                .iter()
                .position(|&x| x == self.selected)
                .unwrap_or(0)
        };
        let next_pos = if delta < 0 {
            cur_pos.saturating_sub((-delta) as usize)
        } else {
            (cur_pos + (delta as usize)).min(indices.len() - 1)
        };
        let vis = crate::layout::SIDEBAR_VISIBLE_ROWS;
        if next_pos < self.sidebar_scroll {
            self.sidebar_scroll = next_pos;
        } else if next_pos >= self.sidebar_scroll + vis {
            self.sidebar_scroll = next_pos + 1 - vis;
        }
        let vis_row = next_pos.saturating_sub(self.sidebar_scroll);
        self.select_sidebar_visible(vis_row)
    }

    /// Cycle keyboard focus (`Tab` / `Shift+Tab`) cleanly across all active controls.
    pub fn cycle_focus(&mut self, reverse: bool) {
        let mut order: Vec<FocusField> = Vec::new();
        order.push(FocusField::Url);
        match self.req_tab {
            RequestTab::Params | RequestTab::Headers => {
                let count = self.kv_rows().len();
                for i in 0..count {
                    order.push(FocusField::KvKey(i));
                    order.push(FocusField::KvValue(i));
                }
            }
            RequestTab::Body => {
                order.push(FocusField::Body);
            }
            RequestTab::Auth => {
                let kind = self.current().auth.kind;
                if kind != AuthKind::None {
                    order.push(FocusField::AuthPrimary);
                }
                if matches!(kind, AuthKind::Basic | AuthKind::ApiKey) {
                    order.push(FocusField::AuthSecondary);
                }
            }
            RequestTab::Curl => {}
        }
        order.push(FocusField::Response);
        order.push(FocusField::None);

        let cur_idx = order.iter().position(|&f| f == self.focus);
        let next = match cur_idx {
            Some(i) if reverse => {
                if i == 0 {
                    order[order.len() - 1]
                } else {
                    order[i - 1]
                }
            }
            Some(i) => order[(i + 1) % order.len()],
            None => {
                if reverse {
                    order[order.len().saturating_sub(2)]
                } else {
                    order[0]
                }
            }
        };
        self.focus = next;
        match next {
            FocusField::KvKey(i) | FocusField::KvValue(i) => self.ensure_kv_visible(i),
            _ => {}
        }
        self.cursor = self.active_field_text().map(|s| s.len()).unwrap_or(0);
        self.status_msg = match next {
            FocusField::Url => String::from("Focus: Request URL (Enter to send, Tab to move)"),
            FocusField::Body => String::from("Focus: JSON Body (F5 to format, Tab to move)"),
            FocusField::KvKey(i) => format!("Focus: Row {} Key", i + 1),
            FocusField::KvValue(i) => format!("Focus: Row {} Value", i + 1),
            FocusField::AuthPrimary => String::from("Focus: Auth Primary Field"),
            FocusField::AuthSecondary => String::from("Focus: Auth Secondary Field"),
            FocusField::Response => String::from("Focus: Response Viewer (Up/Down/PgUp/PgDn to scroll)"),
            FocusField::None => String::from("Focus: Collection List (Up/Down to select, Enter to send)"),
        };
    }

    /// Move to the next paired input cell when pressing Enter inside KV or Auth fields.
    pub fn advance_field_on_enter(&mut self) -> bool {
        match self.focus {
            FocusField::KvKey(i) => {
                self.focus = FocusField::KvValue(i);
                self.cursor = self.active_field_text().map(|s| s.len()).unwrap_or(0);
                true
            }
            FocusField::KvValue(i) => {
                if i + 1 < self.kv_rows().len() {
                    self.focus = FocusField::KvKey(i + 1);
                    self.ensure_kv_visible(i + 1);
                } else {
                    self.focus = FocusField::None;
                }
                self.cursor = self.active_field_text().map(|s| s.len()).unwrap_or(0);
                true
            }
            FocusField::AuthPrimary => {
                if matches!(self.current().auth.kind, AuthKind::Basic | AuthKind::ApiKey) {
                    self.focus = FocusField::AuthSecondary;
                    self.cursor = self.active_field_text().map(|s| s.len()).unwrap_or(0);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    pub fn kv_focus_cell(&mut self, vis_idx: usize, is_value: bool) {
        let idx = self.kv_scroll + vis_idx;
        let len = if self.req_tab == RequestTab::Params {
            self.params_cache
                .get(idx)
                .map(|r| if is_value { r.value.len() } else { r.key.len() })
        } else {
            self.current()
                .headers
                .get(idx)
                .map(|r| if is_value { r.value.len() } else { r.key.len() })
        };
        if let Some(l) = len {
            self.focus = if is_value {
                FocusField::KvValue(idx)
            } else {
                FocusField::KvKey(idx)
            };
            self.cursor = l;
        }
    }

    fn ensure_kv_visible(&mut self, idx: usize) {
        let vis = crate::layout::KV_VISIBLE_ROWS;
        if idx < self.kv_scroll {
            self.kv_scroll = idx;
        } else if idx >= self.kv_scroll + vis {
            self.kv_scroll = idx + 1 - vis;
        }
    }

    pub fn format_body_json(&mut self) {
        let src = self.current().body.clone();
        if src.trim().is_empty() {
            self.current_mut().body = String::from("{\n  \"key\": \"value\"\n}");
            self.cursor = self.current().body.len();
            self.dirty = true;
            self.status_msg = String::from("Inserted sample JSON object");
            return;
        }
        match pretty_print_json(&src) {
            Ok(pretty) => {
                self.current_mut().body = pretty;
                self.cursor = self.current().body.len();
                self.dirty = true;
                self.status_msg = String::from("Formatted JSON body (2-space indent)");
            }
            Err(e) => {
                self.status_msg = format!("JSON syntax error: {e}");
            }
        }
    }

    pub fn minify_body_json(&mut self) {
        let src = self.current().body.clone();
        if src.trim().is_empty() {
            return;
        }
        match minify_json(&src) {
            Ok(min) => {
                self.current_mut().body = min;
                self.cursor = self.current().body.len();
                self.body_scroll = 0;
                self.dirty = true;
                self.status_msg = String::from("Minified JSON body");
            }
            Err(e) => {
                self.status_msg = format!("JSON syntax error: {e}");
            }
        }
    }

    pub fn clear_body(&mut self) {
        self.current_mut().body.clear();
        self.cursor = 0;
        self.body_scroll = 0;
        self.dirty = true;
        self.status_msg = String::from("Cleared request body");
    }

    pub fn active_field_text(&self) -> Option<&str> {
        match self.focus {
            FocusField::Url => Some(&self.current().url),
            FocusField::Body => Some(&self.current().body),
            FocusField::KvKey(i) => self.kv_rows().get(i).map(|r| r.key.as_str()),
            FocusField::KvValue(i) => self.kv_rows().get(i).map(|r| r.value.as_str()),
            FocusField::AuthPrimary => Some(&self.current().auth.primary),
            FocusField::AuthSecondary => Some(&self.current().auth.secondary),
            _ => None,
        }
    }

    fn with_active_field_mut<F: FnOnce(&mut String, &mut usize) -> bool>(&mut self, f: F) -> bool {
        let mut cursor = self.cursor;
        let is_param_tab = self.req_tab == RequestTab::Params;
        let changed = match self.focus {
            FocusField::Url => f(&mut self.current_mut().url, &mut cursor),
            FocusField::Body => f(&mut self.current_mut().body, &mut cursor),
            FocusField::KvKey(i) => {
                if is_param_tab {
                    self.params_cache
                        .get_mut(i)
                        .map(|r| f(&mut r.key, &mut cursor))
                        .unwrap_or(false)
                } else {
                    self.current_mut()
                        .headers
                        .get_mut(i)
                        .map(|r| f(&mut r.key, &mut cursor))
                        .unwrap_or(false)
                }
            }
            FocusField::KvValue(i) => {
                if is_param_tab {
                    self.params_cache
                        .get_mut(i)
                        .map(|r| f(&mut r.value, &mut cursor))
                        .unwrap_or(false)
                } else {
                    self.current_mut()
                        .headers
                        .get_mut(i)
                        .map(|r| f(&mut r.value, &mut cursor))
                        .unwrap_or(false)
                }
            }
            FocusField::AuthPrimary => f(&mut self.current_mut().auth.primary, &mut cursor),
            FocusField::AuthSecondary => f(&mut self.current_mut().auth.secondary, &mut cursor),
            _ => false,
        };
        self.cursor = cursor;
        if changed {
            self.dirty = true;
            match self.focus {
                FocusField::Url => self.sync_params_from_url(),
                FocusField::Body => {
                    let safe = char_boundary_floor(&self.current().body, self.cursor.min(self.current().body.len()));
                    let line = self.current().body[..safe].bytes().filter(|&b| b == b'\n').count();
                    if line < self.body_scroll {
                        self.body_scroll = line;
                    } else if line >= self.body_scroll + 7 {
                        self.body_scroll = line + 1 - 7;
                    }
                }
                FocusField::KvKey(_) | FocusField::KvValue(_) if is_param_tab => {
                    self.sync_url_from_params();
                }
                _ => {}
            }
        }
        changed
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        if self.focus == FocusField::Body && ch == '\t' {
            return self.insert_str("  ");
        }
        if self.focus != FocusField::Body && (ch == '\n' || ch == '\r' || ch == '\t') {
            return false;
        }
        self.with_active_field_mut(|s, cur| {
            let pos = char_boundary_floor(s, (*cur).min(s.len()));
            s.insert(pos, ch);
            *cur = pos + ch.len_utf8();
            true
        })
    }

    pub fn insert_str(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let filtered: String = if self.focus == FocusField::Body {
            text.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            text.chars().filter(|&c| c != '\r' && c != '\n').collect()
        };
        if filtered.is_empty() {
            return false;
        }
        self.with_active_field_mut(|s, cur| {
            let pos = char_boundary_floor(s, (*cur).min(s.len()));
            s.insert_str(pos, &filtered);
            *cur = pos + filtered.len();
            true
        })
    }

    pub fn backspace(&mut self) -> bool {
        self.with_active_field_mut(|s, cur| {
            let pos = char_boundary_floor(s, (*cur).min(s.len()));
            if pos == 0 {
                return false;
            }
            let prev = prev_char_boundary(s, pos);
            s.drain(prev..pos);
            *cur = prev;
            true
        })
    }

    pub fn delete_forward(&mut self) -> bool {
        self.with_active_field_mut(|s, cur| {
            let pos = char_boundary_floor(s, (*cur).min(s.len()));
            if pos >= s.len() {
                return false;
            }
            let next = next_char_boundary(s, pos);
            s.drain(pos..next);
            *cur = pos;
            true
        })
    }

    pub fn move_cursor_left(&mut self) -> bool {
        let Some(s) = self.active_field_text() else {
            return false;
        };
        let pos = char_boundary_floor(s, self.cursor.min(s.len()));
        if pos == 0 {
            return false;
        }
        self.cursor = prev_char_boundary(s, pos);
        true
    }

    pub fn move_cursor_right(&mut self) -> bool {
        let Some(s) = self.active_field_text() else {
            return false;
        };
        let pos = char_boundary_floor(s, self.cursor.min(s.len()));
        if pos >= s.len() {
            return false;
        }
        self.cursor = next_char_boundary(s, pos);
        true
    }

    pub fn move_cursor_home(&mut self) -> bool {
        if self.active_field_text().is_none() {
            return false;
        }
        self.cursor = 0;
        true
    }

    pub fn move_cursor_end(&mut self) -> bool {
        let Some(len) = self.active_field_text().map(|s| s.len()) else {
            return false;
        };
        self.cursor = len;
        true
    }

    pub fn response_display_lines(&self) -> Vec<String> {
        let resp = self.active_response();
        match self.resp_tab {
            ResponseTab::Pretty => {
                if resp.pretty_body.is_empty() {
                    vec![String::from("(empty response body)")]
                } else {
                    resp.pretty_body.lines().map(|l| l.to_string()).collect()
                }
            }
            ResponseTab::Raw => {
                if resp.raw_body.is_empty() {
                    vec![String::from("(empty response body)")]
                } else {
                    wrap_lines(&resp.raw_body, 66)
                }
            }
            ResponseTab::Headers => {
                if resp.headers.is_empty() {
                    vec![String::from("(no response headers)")]
                } else {
                    resp.headers
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect()
                }
            }
            ResponseTab::Wire => resp.wire_trace.lines().map(|l| l.to_string()).collect(),
        }
    }

    pub fn scroll_response(&mut self, delta: i32) {
        let total = self.response_display_lines().len();
        let max_scroll = total.saturating_sub(crate::layout::RESP_VISIBLE_LINES);
        if delta < 0 {
            self.resp_scroll = self.resp_scroll.saturating_sub((-delta) as usize);
        } else {
            self.resp_scroll = (self.resp_scroll + (delta as usize)).min(max_scroll);
        }
    }

    pub fn scroll_body(&mut self, delta: i32) {
        let total = self.current().body.lines().count().max(1);
        let max_scroll = total.saturating_sub(7);
        if delta < 0 {
            self.body_scroll = self.body_scroll.saturating_sub((-delta) as usize);
        } else {
            self.body_scroll = (self.body_scroll + (delta as usize)).min(max_scroll);
        }
    }

    pub fn scroll_sidebar(&mut self, delta: i32) {
        let total = self.visible_sidebar_indices().len();
        let max_scroll = total.saturating_sub(crate::layout::SIDEBAR_VISIBLE_ROWS);
        if delta < 0 {
            self.sidebar_scroll = self.sidebar_scroll.saturating_sub((-delta) as usize);
        } else {
            self.sidebar_scroll = (self.sidebar_scroll + (delta as usize)).min(max_scroll);
        }
    }
}

pub fn wrap_lines(text: &str, max_cols: usize) -> Vec<String> {
    let mut out = Vec::new();
    let max_cols = max_cols.max(8);
    for raw in text.lines() {
        if raw.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        let mut cols = 0;
        for ch in raw.chars() {
            if cols >= max_cols {
                out.push(cur);
                cur = String::new();
                cols = 0;
            }
            cur.push(ch);
            cols += 1;
        }
        out.push(cur);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

pub fn char_boundary_floor(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

pub fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = char_boundary_floor(s, idx).saturating_sub(1);
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub fn next_char_boundary(s: &str, idx: usize) -> usize {
    let start = char_boundary_floor(s, idx);
    if start >= s.len() {
        return s.len();
    }
    let mut i = start + 1;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

// ============================================================================
// Thorough Unit Tests (Host `cargo test`)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{self, HitTarget};

    #[test]
    fn json_pretty_minify_and_validation() {
        let compact = r#"{"ok":true,"count":42,"ratio":-3.14e2,"tags":["api","rest"],"meta":null}"#;
        assert!(is_valid_json(compact));
        let pretty = pretty_print_json(compact).expect("valid json");
        assert!(pretty.contains("  \"ok\": true,"));
        assert!(pretty.contains("  \"tags\": [\n    \"api\",\n    \"rest\"\n  ]"));
        let round = minify_json(&pretty).expect("minify");
        assert_eq!(round, compact);

        // Invalid JSON cases must be rejected cleanly
        assert!(!is_valid_json("{bad}"));
        assert!(!is_valid_json(r#"{"a": 1,}"#));
        assert!(!is_valid_json(r#"{"unterminated": "abc"#));
        assert!(pretty_print_json("123 trailing").is_err());
    }

    #[test]
    fn json_syntax_highlighter_classifies_tokens() {
        let line = r#"  "status": "ok", "code": 201, "active": true, "err": null"#;
        let toks = tokenize_json_line(line);
        let mapped: Vec<(&str, JsonTokenKind)> = toks
            .into_iter()
            .filter(|&(_, _, k)| k != JsonTokenKind::Plain)
            .map(|(a, b, k)| (&line[a..b], k))
            .collect();
        assert!(mapped.contains(&("\"status\"", JsonTokenKind::Key)));
        assert!(mapped.contains(&("\"ok\"", JsonTokenKind::String)));
        assert!(mapped.contains(&("201", JsonTokenKind::Number)));
        assert!(mapped.contains(&("true", JsonTokenKind::BoolNull)));
        assert!(mapped.contains(&("null", JsonTokenKind::BoolNull)));
    }

    #[test]
    fn url_parser_ipv4_and_query_param_sync() {
        let u = parse_http_url("https://api.freemodos.com:8443/v1/apps?page=2&sort=asc#top").unwrap();
        assert_eq!(u.scheme, UrlScheme::Https);
        assert_eq!(u.host, "api.freemodos.com");
        assert_eq!(u.port, 8443);
        assert_eq!(u.path_and_query, "/v1/apps?page=2&sort=asc");

        let m = parse_http_url("mock://sandbox.local/echo?a=1").unwrap();
        assert_eq!(m.scheme, UrlScheme::Mock);
        assert_eq!(m.host, "sandbox.local");

        assert_eq!(parse_ipv4_literal("10.0.2.2"), Some([10, 0, 2, 2]));
        assert_eq!(parse_ipv4_literal("256.0.0.1"), None);
        assert_eq!(parse_ipv4_literal("api.freemodos.com"), None);

        let mut params = parse_query_params("https://ex.com/items?a=1&b=two");
        assert_eq!(params.len(), 2);
        params[0].enabled = false;
        params.push(KvRow::new("c", "3"));
        assert_eq!(
            rebuild_url_with_params("https://ex.com/items?a=1&b=two", &params),
            "https://ex.com/items?b=two&c=3"
        );
    }

    #[test]
    fn base64_and_http_wire_builder() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"alice:secret"), "YWxpY2U6c2VjcmV0");

        let mut req = default_starter_collection()[1].clone();
        req.auth = AuthConfig {
            kind: AuthKind::Basic,
            primary: String::from("alice"),
            secondary: String::from("secret"),
        };
        req.headers.push(KvRow {
            enabled: false,
            key: String::from("X-Disabled"),
            value: String::from("nope"),
        });
        let resolved = resolve_template(&req.url, Environment::Local);
        let parsed = parse_http_url(&resolved).unwrap();
        let (wire, trace) = build_http_request_wire(&req, &parsed, Environment::Local);
        let wire_str = core::str::from_utf8(&wire).unwrap();
        assert!(wire_str.starts_with("POST /v1/users HTTP/1.1\r\n"));
        assert!(wire_str.contains("Host: 10.0.2.2:8080\r\n"));
        assert!(wire_str.contains("Authorization: Basic YWxpY2U6c2VjcmV0\r\n"));
        assert!(wire_str.contains("Content-Length: "));
        assert!(!wire_str.contains("X-Disabled"));
        assert!(trace.contains(">>> REQUEST"));
    }

    #[test]
    fn http_response_head_parser_handles_chunked_and_redirects() {
        let raw = b"HTTP/1.1 302 Found\r\nLocation: /v2/catalog\r\nX-Trace-Id: abc123\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n";
        let head = parse_full_response_head(raw).unwrap();
        assert_eq!(head.status, 302);
        assert_eq!(head.reason, "Found");
        assert!(head.chunked);
        assert_eq!(head.location.as_deref(), Some("/v2/catalog"));
        assert_eq!(head.headers.len(), 3);
        assert_eq!(head.headers[1], (String::from("X-Trace-Id"), String::from("abc123")));
    }

    #[test]
    fn curl_command_builder_and_size_formatter() {
        let req = &default_starter_collection()[1];
        let cmd = build_curl_command(req, Environment::Live);
        assert!(cmd.contains("curl -X POST 'https://api.freemodos.com/v1/users'"));
        assert!(cmd.contains("-H 'Authorization: Bearer fmos_live_demo_token_94a2c'"));
        assert!(cmd.contains("-d '{\"username\":\"ada_lovelace\""));

        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(2 * 1024 * 1024), "2.0 MB");
    }

    #[test]
    fn collection_bru_roundtrip_preserves_all_fields() {
        let orig = default_starter_collection();
        let text = serialize_collections(&orig);
        let parsed = deserialize_collections(&text);
        assert_eq!(parsed.len(), orig.len());
        for (a, b) in orig.iter().zip(parsed.iter()) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.method, b.method);
            assert_eq!(a.url, b.url);
            assert_eq!(a.headers, b.headers);
            assert_eq!(a.body, b.body);
            assert_eq!(a.auth, b.auth);
            assert_eq!(a.saved, b.saved);
        }
    }

    #[test]
    fn mock_responder_and_history_tracking() {
        let mut state = AppState::new(None);
        state.env = Environment::Mock;
        assert!(state.select_sidebar_visible(1)); // POST Create User
        assert_eq!(state.current().method, HttpMethod::Post);
        assert_eq!(state.req_tab, RequestTab::Body);

        let (use_mock, resolved) = state.should_use_mock();
        assert!(use_mock);
        assert!(resolved.starts_with("mock://sandbox.local/v1/users"));

        let resp = execute_mock_request(state.current(), &resolved, state.env, 1);
        assert_eq!(resp.status, 201);
        assert!(resp.is_json);
        assert!(resp.pretty_body.contains("\"ada_lovelace\""));
        state.record_response(resolved, resp);
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.history[0].status, 201);
    }

    #[test]
    fn state_editing_and_crud_operations() {
        let mut state = AppState::new(None);
        let init_len = state.requests.len();
        state.add_new_request();
        assert_eq!(state.requests.len(), init_len + 1);
        assert_eq!(state.focus, FocusField::Url);
        state.insert_str("/extra");
        assert!(state.current().url.ends_with("/extra"));
        state.backspace();
        assert!(state.current().url.ends_with("/extr"));

        state.duplicate_selected();
        assert_eq!(state.requests.len(), init_len + 2);
        state.delete_selected();
        assert_eq!(state.requests.len(), init_len + 1);

        // Format and minify JSON body
        state.select_sidebar_visible(1);
        state.minify_body_json();
        assert!(!state.current().body.contains('\n'));
        state.format_body_json();
        assert!(state.current().body.contains('\n'));
    }

    #[test]
    fn layout_hit_testing_matches_key_controls() {
        // Sidebar row 1 (POST Create User)
        let row1 = layout::sidebar_row_rect(1);
        assert_eq!(
            layout::hit_test(row1.left + 20, row1.top + 15, 1, 7, 3),
            Some(HitTarget::SidebarItem(1))
        );
        // Send button
        assert_eq!(
            layout::hit_test(layout::SEND_BTN_RECT.left + 10, layout::SEND_BTN_RECT.top + 10, 1, 7, 3),
            Some(HitTarget::SendRequest)
        );
        // Method cycle button
        assert_eq!(
            layout::hit_test(layout::METHOD_BTN_RECT.left + 10, layout::METHOD_BTN_RECT.top + 10, 1, 7, 3),
            Some(HitTarget::CycleMethod)
        );
        // Request Body tab (index 2)
        let body_tab = layout::REQ_TAB_RECTS[2];
        assert_eq!(
            layout::hit_test(body_tab.left + 10, body_tab.top + 10, 1, 7, 3),
            Some(HitTarget::ReqTab(2))
        );
        // Response Headers tab (index 2)
        let resp_hdr = layout::RESP_TAB_RECTS[2];
        assert_eq!(
            layout::hit_test(resp_hdr.left + 10, resp_hdr.top + 10, 1, 7, 3),
            Some(HitTarget::RespTab(2))
        );
    }
}
