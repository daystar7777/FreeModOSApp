//! Pure `no_std + alloc` network diagnostics engine:
//! - IPv4 CIDR subnet & VLSM splitter (zero-float, exact u32/u64 math)
//! - Port range specification parser & IANA common service reference table
//! - Latency telemetry statistics (Min, Avg, P95, Max, Jitter, Loss%)
//! - Watchlist, scan profiles, text input editing, report formatting & state persistence

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};

use crate::layout;

pub const QUICK_PREFIXES: [u8; 7] = [8, 16, 20, 24, 26, 28, 30];

pub const CIDR_PRESETS: [(&str, &str); 4] = [
    ("QEMU", "10.0.2.15/24"),
    ("LAN", "192.168.1.10/24"),
    ("VPC", "172.16.32.5/20"),
    ("P2P", "10.255.0.1/30"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab {
    Latency,
    Scanner,
    Cidr,
    Reference,
}

impl AppTab {
    pub fn to_idx(self) -> usize {
        match self {
            Self::Latency => 0,
            Self::Scanner => 1,
            Self::Cidr => 2,
            Self::Reference => 3,
        }
    }

    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Scanner,
            2 => Self::Cidr,
            3 => Self::Reference,
            _ => Self::Latency,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Latency => "1 Latency",
            Self::Scanner => "2 Port Scan",
            Self::Cidr => "3 CIDR Calc",
            Self::Reference => "4 Port Ref",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    ProbeTarget,
    ScanHost,
    ScanPorts,
    CidrInput,
    RefSearch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeProto {
    Http,
    Https,
    Tcp,
}

impl ProbeProto {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::Https => "HTTPS",
            Self::Tcp => "TCP",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Http => Self::Https,
            Self::Https => Self::Tcp,
            Self::Tcp => Self::Http,
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        if s.eq_ignore_ascii_case("https") {
            Self::Https
        } else if s.eq_ignore_ascii_case("tcp") {
            Self::Tcp
        } else {
            Self::Http
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
            Self::Tcp => 80,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeSample {
    pub seq: u32,
    pub target: String,
    pub proto: ProbeProto,
    pub resolved_ip: String,
    pub status_label: String,
    pub status_code: Option<u16>,
    pub dns_ms: u32,
    pub connect_ms: u32,
    pub total_ms: u32,
    pub ok: bool,
    pub live: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LatencyStats {
    pub total: usize,
    pub ok_count: usize,
    pub loss_pct: u32,
    pub last_ms: u32,
    pub min_ms: u32,
    pub avg_ms: u32,
    pub p95_ms: u32,
    pub max_ms: u32,
    pub jitter_ms: u32,
}

pub fn compute_latency_stats(samples: &[ProbeSample]) -> LatencyStats {
    if samples.is_empty() {
        return LatencyStats::default();
    }
    let total = samples.len();
    let mut ok_rtts: Vec<u32> = Vec::with_capacity(total);
    let mut prev_ok: Option<u32> = None;
    let mut jitter_sum: u64 = 0;
    let mut jitter_n: u64 = 0;

    for s in samples {
        if s.ok {
            ok_rtts.push(s.total_ms);
            if let Some(p) = prev_ok {
                jitter_sum += s.total_ms.abs_diff(p) as u64;
                jitter_n += 1;
            }
            prev_ok = Some(s.total_ms);
        }
    }

    let ok_count = ok_rtts.len();
    let fail_count = total - ok_count;
    let loss_pct = ((fail_count * 100 + total / 2) / total) as u32;

    if ok_rtts.is_empty() {
        return LatencyStats {
            total,
            ok_count: 0,
            loss_pct,
            last_ms: 0,
            min_ms: 0,
            avg_ms: 0,
            p95_ms: 0,
            max_ms: 0,
            jitter_ms: 0,
        };
    }

    let last_ms = *ok_rtts.last().unwrap_or(&0);
    let sum: u64 = ok_rtts.iter().map(|&v| v as u64).sum();
    let avg_ms = ((sum + (ok_count as u64) / 2) / (ok_count as u64)) as u32;
    let jitter_ms = if jitter_n > 0 {
        ((jitter_sum + jitter_n / 2) / jitter_n) as u32
    } else {
        0
    };

    ok_rtts.sort_unstable();
    let min_ms = ok_rtts[0];
    let max_ms = ok_rtts[ok_count - 1];
    // Nearest-rank P95 index: ceil(0.95 * N) - 1
    let p95_idx = ((ok_count * 95 + 99) / 100).saturating_sub(1).min(ok_count - 1);
    let p95_ms = ok_rtts[p95_idx];

    LatencyStats {
        total,
        ok_count,
        loss_pct,
        last_ms,
        min_ms,
        avg_ms,
        p95_ms,
        max_ms,
        jitter_ms,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortState {
    Open,
    Closed,
    Timeout,
    Filtered,
}

impl PortState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "OPEN",
            Self::Closed => "CLOSED",
            Self::Timeout => "TIMEOUT",
            Self::Filtered => "FILTERED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanFilter {
    All,
    OpenOnly,
    ClosedOrErr,
}

impl ScanFilter {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::OpenOnly,
            2 => Self::ClosedOrErr,
            _ => Self::All,
        }
    }

    pub fn matches(self, state: PortState) -> bool {
        match self {
            Self::All => true,
            Self::OpenOnly => state == PortState::Open,
            Self::ClosedOrErr => state != PortState::Open,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortScanRow {
    pub port: u16,
    pub state: PortState,
    pub rtt_ms: u32,
    pub service: &'static str,
    pub note: String,
    pub live: bool,
}

pub const SCAN_PROFILES: [(&str, &str); 4] = [
    ("Web", "80,443,3000,8000,8080,8443"),
    ("Infra", "22,53,123,389,445,636,6443,9090"),
    ("Data", "1433,3306,5432,5672,6379,9200,11211,27017"),
    ("Top 12", "21,22,25,53,80,110,143,443,445,3306,5432,8080"),
];

pub fn parse_port_spec(spec: &str, max_ports: usize) -> Result<Vec<u16>, &'static str> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Empty port specification");
    }
    let mut ports: Vec<u16> = Vec::new();
    for raw_tok in trimmed.split(',') {
        let tok = raw_tok.trim();
        if tok.is_empty() {
            continue;
        }
        if let Some((a_str, b_str)) = tok.split_once('-') {
            let a = parse_port_u16(a_str.trim())?;
            let b = parse_port_u16(b_str.trim())?;
            if a > b {
                return Err("Inverted port range (start > end)");
            }
            let span = (b as usize) - (a as usize) + 1;
            if span > max_ports {
                return Err("Port range exceeds max ports limit");
            }
            for p in a..=b {
                if !ports.contains(&p) {
                    if ports.len() >= max_ports {
                        return Err("Too many ports in scan list");
                    }
                    ports.push(p);
                }
            }
        } else {
            let p = parse_port_u16(tok)?;
            if !ports.contains(&p) {
                if ports.len() >= max_ports {
                    return Err("Too many ports in scan list");
                }
                ports.push(p);
            }
        }
    }
    if ports.is_empty() {
        return Err("No valid ports found");
    }
    ports.sort_unstable();
    Ok(ports)
}

fn parse_port_u16(s: &str) -> Result<u16, &'static str> {
    if s.is_empty() {
        return Err("Invalid empty port number");
    }
    let mut v: u32 = 0;
    for b in s.bytes() {
        if !b.is_ascii_digit() {
            return Err("Non-numeric port value");
        }
        v = v * 10 + (b - b'0') as u32;
        if v > 65535 {
            return Err("Port number out of range (1-65535)");
        }
    }
    if v == 0 {
        return Err("Port 0 is reserved");
    }
    Ok(v as u16)
}

// --- IANA Common Service Port Directory ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortCategory {
    All,
    Web,
    Remote,
    Data,
    Mail,
    Infra,
}

impl PortCategory {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Web,
            2 => Self::Remote,
            3 => Self::Data,
            4 => Self::Mail,
            5 => Self::Infra,
            _ => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Web => "Web",
            Self::Remote => "Remote",
            Self::Data => "Data",
            Self::Mail => "Mail",
            Self::Infra => "Infra",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsKind {
    Encrypted,
    Plaintext,
    Optional,
}

impl TlsKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Encrypted => "TLS",
            Self::Plaintext => "PLAIN",
            Self::Optional => "STARTTLS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceEntry {
    pub port: u16,
    pub proto: &'static str,
    pub name: &'static str,
    pub category: PortCategory,
    pub tls: TlsKind,
    pub description: &'static str,
}

pub const SERVICE_TABLE: &[ServiceEntry] = &[
    ServiceEntry { port: 20, proto: "TCP", name: "FTP-DATA", category: PortCategory::Remote, tls: TlsKind::Plaintext, description: "File Transfer Protocol active data channel" },
    ServiceEntry { port: 21, proto: "TCP", name: "FTP", category: PortCategory::Remote, tls: TlsKind::Optional, description: "File Transfer Protocol control (prefer SFTP/FTPS)" },
    ServiceEntry { port: 22, proto: "TCP", name: "SSH", category: PortCategory::Remote, tls: TlsKind::Encrypted, description: "Secure Shell encrypted remote terminal & SFTP" },
    ServiceEntry { port: 23, proto: "TCP", name: "TELNET", category: PortCategory::Remote, tls: TlsKind::Plaintext, description: "Unencrypted remote terminal (legacy, avoid on WAN)" },
    ServiceEntry { port: 25, proto: "TCP", name: "SMTP", category: PortCategory::Mail, tls: TlsKind::Optional, description: "Simple Mail Transfer Protocol server-to-server relay" },
    ServiceEntry { port: 53, proto: "TCP/UDP", name: "DNS", category: PortCategory::Infra, tls: TlsKind::Plaintext, description: "Domain Name System resolver & zone transfers" },
    ServiceEntry { port: 67, proto: "UDP", name: "DHCP-S", category: PortCategory::Infra, tls: TlsKind::Plaintext, description: "DHCP Server dynamic IPv4 lease assignment" },
    ServiceEntry { port: 68, proto: "UDP", name: "DHCP-C", category: PortCategory::Infra, tls: TlsKind::Plaintext, description: "DHCP Client lease listener" },
    ServiceEntry { port: 80, proto: "TCP", name: "HTTP", category: PortCategory::Web, tls: TlsKind::Plaintext, description: "Hypertext Transfer Protocol (cleartext web traffic)" },
    ServiceEntry { port: 110, proto: "TCP", name: "POP3", category: PortCategory::Mail, tls: TlsKind::Optional, description: "Post Office Protocol v3 mailbox retrieval" },
    ServiceEntry { port: 123, proto: "UDP", name: "NTP", category: PortCategory::Infra, tls: TlsKind::Plaintext, description: "Network Time Protocol clock synchronization" },
    ServiceEntry { port: 143, proto: "TCP", name: "IMAP", category: PortCategory::Mail, tls: TlsKind::Optional, description: "Internet Message Access Protocol mail sync" },
    ServiceEntry { port: 161, proto: "UDP", name: "SNMP", category: PortCategory::Infra, tls: TlsKind::Optional, description: "Simple Network Management Protocol telemetry" },
    ServiceEntry { port: 389, proto: "TCP", name: "LDAP", category: PortCategory::Infra, tls: TlsKind::Optional, description: "Lightweight Directory Access Protocol directory query" },
    ServiceEntry { port: 443, proto: "TCP", name: "HTTPS", category: PortCategory::Web, tls: TlsKind::Encrypted, description: "HTTP over TLS 1.2/1.3 encrypted web transport" },
    ServiceEntry { port: 445, proto: "TCP", name: "SMB", category: PortCategory::Remote, tls: TlsKind::Optional, description: "Server Message Block Windows/Samba file sharing" },
    ServiceEntry { port: 465, proto: "TCP", name: "SMTPS", category: PortCategory::Mail, tls: TlsKind::Encrypted, description: "Implicit-TLS authenticated mail submission" },
    ServiceEntry { port: 514, proto: "UDP", name: "SYSLOG", category: PortCategory::Infra, tls: TlsKind::Plaintext, description: "System log collector & network event forwarding" },
    ServiceEntry { port: 587, proto: "TCP", name: "SUBMISSION", category: PortCategory::Mail, tls: TlsKind::Optional, description: "Authenticated SMTP email client submission (STARTTLS)" },
    ServiceEntry { port: 636, proto: "TCP", name: "LDAPS", category: PortCategory::Infra, tls: TlsKind::Encrypted, description: "LDAP directory queries wrapped in TLS" },
    ServiceEntry { port: 853, proto: "TCP", name: "DoT", category: PortCategory::Infra, tls: TlsKind::Encrypted, description: "DNS over TLS encrypted recursive resolution" },
    ServiceEntry { port: 993, proto: "TCP", name: "IMAPS", category: PortCategory::Mail, tls: TlsKind::Encrypted, description: "IMAP mail access over implicit TLS" },
    ServiceEntry { port: 995, proto: "TCP", name: "POP3S", category: PortCategory::Mail, tls: TlsKind::Encrypted, description: "POP3 mailbox retrieval over implicit TLS" },
    ServiceEntry { port: 1080, proto: "TCP", name: "SOCKS", category: PortCategory::Web, tls: TlsKind::Optional, description: "SOCKS4/5 TCP proxy tunnel endpoint" },
    ServiceEntry { port: 1433, proto: "TCP", name: "MSSQL", category: PortCategory::Data, tls: TlsKind::Optional, description: "Microsoft SQL Server TDS database engine" },
    ServiceEntry { port: 1521, proto: "TCP", name: "ORACLE", category: PortCategory::Data, tls: TlsKind::Optional, description: "Oracle Database TNS listener service" },
    ServiceEntry { port: 1883, proto: "TCP", name: "MQTT", category: PortCategory::Infra, tls: TlsKind::Plaintext, description: "MQTT IoT pub/sub message broker (8883 for TLS)" },
    ServiceEntry { port: 2049, proto: "TCP/UDP", name: "NFS", category: PortCategory::Remote, tls: TlsKind::Optional, description: "Network File System POSIX remote mount" },
    ServiceEntry { port: 2375, proto: "TCP", name: "DOCKER", category: PortCategory::Infra, tls: TlsKind::Plaintext, description: "Docker Engine REST API (unencrypted; use 2376 TLS)" },
    ServiceEntry { port: 3000, proto: "TCP", name: "DEV-HTTP", category: PortCategory::Web, tls: TlsKind::Plaintext, description: "Common Node/Grafana/web dev server HTTP port" },
    ServiceEntry { port: 3306, proto: "TCP", name: "MYSQL", category: PortCategory::Data, tls: TlsKind::Optional, description: "MySQL / MariaDB relational database protocol" },
    ServiceEntry { port: 3389, proto: "TCP", name: "RDP", category: PortCategory::Remote, tls: TlsKind::Encrypted, description: "Remote Desktop Protocol graphical session" },
    ServiceEntry { port: 5000, proto: "TCP", name: "REGISTRY", category: PortCategory::Web, tls: TlsKind::Optional, description: "Container registry / Flask / local API listener" },
    ServiceEntry { port: 5432, proto: "TCP", name: "POSTGRES", category: PortCategory::Data, tls: TlsKind::Optional, description: "PostgreSQL relational database client connection" },
    ServiceEntry { port: 5672, proto: "TCP", name: "AMQP", category: PortCategory::Data, tls: TlsKind::Optional, description: "RabbitMQ / AMQP 0-9-1 message queue broker" },
    ServiceEntry { port: 5900, proto: "TCP", name: "VNC", category: PortCategory::Remote, tls: TlsKind::Plaintext, description: "Virtual Network Computing RFB framebuffer remote" },
    ServiceEntry { port: 6379, proto: "TCP", name: "REDIS", category: PortCategory::Data, tls: TlsKind::Optional, description: "Redis / Valkey in-memory key-value data store" },
    ServiceEntry { port: 6443, proto: "TCP", name: "K8S-API", category: PortCategory::Infra, tls: TlsKind::Encrypted, description: "Kubernetes control plane HTTPS API server" },
    ServiceEntry { port: 8000, proto: "TCP", name: "HTTP-DEV", category: PortCategory::Web, tls: TlsKind::Plaintext, description: "Alternate HTTP app server (Python/Rust/Django)" },
    ServiceEntry { port: 8080, proto: "TCP", name: "HTTP-ALT", category: PortCategory::Web, tls: TlsKind::Plaintext, description: "Alternate HTTP web server, reverse proxy, or host GW" },
    ServiceEntry { port: 8443, proto: "TCP", name: "HTTPS-ALT", category: PortCategory::Web, tls: TlsKind::Encrypted, description: "Alternate HTTPS TLS endpoint & admin consoles" },
    ServiceEntry { port: 9090, proto: "TCP", name: "PROMETHEUS", category: PortCategory::Infra, tls: TlsKind::Plaintext, description: "Prometheus metrics server & cockpit web UI" },
    ServiceEntry { port: 9200, proto: "TCP", name: "ELASTIC", category: PortCategory::Data, tls: TlsKind::Optional, description: "Elasticsearch / OpenSearch HTTP JSON search API" },
    ServiceEntry { port: 11211, proto: "TCP", name: "MEMCACHED", category: PortCategory::Data, tls: TlsKind::Plaintext, description: "Memcached distributed in-memory object cache" },
    ServiceEntry { port: 27017, proto: "TCP", name: "MONGODB", category: PortCategory::Data, tls: TlsKind::Optional, description: "MongoDB document database wire protocol" },
];

pub fn lookup_service(port: u16) -> Option<&'static ServiceEntry> {
    SERVICE_TABLE.iter().find(|e| e.port == port)
}

pub fn service_name(port: u16) -> &'static str {
    lookup_service(port).map(|e| e.name).unwrap_or("CUSTOM")
}

pub fn filter_services(query: &str, category: PortCategory) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    for (idx, e) in SERVICE_TABLE.iter().enumerate() {
        if category != PortCategory::All && e.category != category {
            continue;
        }
        if q.is_empty() {
            out.push(idx);
            continue;
        }
        let port_str = format!("{}", e.port);
        if port_str.contains(&q)
            || e.name.to_ascii_lowercase().contains(&q)
            || e.proto.to_ascii_lowercase().contains(&q)
            || e.description.to_ascii_lowercase().contains(&q)
            || e.category.label().to_ascii_lowercase().contains(&q)
        {
            out.push(idx);
        }
    }
    out
}

// --- IPv4 & CIDR Subnet Calculator Engine ---

pub fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let s = s.trim();
    let mut octets = [0u8; 4];
    let mut count = 0usize;
    for part in s.split('.') {
        if count >= 4 || part.is_empty() || part.len() > 3 {
            return None;
        }
        let mut val: u16 = 0;
        for b in part.bytes() {
            if !b.is_ascii_digit() {
                return None;
            }
            val = val * 10 + (b - b'0') as u16;
        }
        if val > 255 {
            return None;
        }
        octets[count] = val as u8;
        count += 1;
    }
    if count == 4 {
        Some(octets)
    } else {
        None
    }
}

pub fn format_ipv4(ip: [u8; 4]) -> String {
    format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
}

pub fn parse_cidr(raw: &str) -> Option<([u8; 4], u8)> {
    let s = raw.trim();
    if let Some((ip_part, pref_part)) = s.split_once('/') {
        let ip = parse_ipv4(ip_part)?;
        let p_str = pref_part.trim();
        if p_str.is_empty() || p_str.len() > 2 {
            return None;
        }
        let mut p: u8 = 0;
        for b in p_str.bytes() {
            if !b.is_ascii_digit() {
                return None;
            }
            p = p.checked_mul(10)?.checked_add(b - b'0')?;
        }
        if p > 32 {
            return None;
        }
        Some((ip, p))
    } else {
        let ip = parse_ipv4(s)?;
        Some((ip, 24))
    }
}

pub fn mask_to_prefix(mask: [u8; 4]) -> u8 {
    let m = u32::from_be_bytes(mask);
    m.leading_ones() as u8
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CidrInfo {
    pub input_ip: [u8; 4],
    pub prefix: u8,
    pub network: [u8; 4],
    pub broadcast: [u8; 4],
    pub netmask: [u8; 4],
    pub wildcard: [u8; 4],
    pub first_host: [u8; 4],
    pub last_host: [u8; 4],
    pub total_addrs: u64,
    pub usable_hosts: u64,
    pub ip_class: &'static str,
    pub scope: &'static str,
    pub bits: [u8; 32],
    pub hex_ip: String,
}

pub fn calculate_cidr(ip: [u8; 4], prefix: u8) -> CidrInfo {
    let prefix = prefix.min(32);
    let ip_u32 = u32::from_be_bytes(ip);
    let mask_u32: u32 = if prefix == 0 {
        0
    } else {
        !0u32 << (32 - prefix)
    };
    let wild_u32 = !mask_u32;
    let net_u32 = ip_u32 & mask_u32;
    let bcast_u32 = net_u32 | wild_u32;

    let host_bits = 32 - prefix;
    let total_addrs: u64 = 1u64 << host_bits;
    let (first_u32, last_u32, usable_hosts) = match prefix {
        32 => (net_u32, net_u32, 1),
        31 => (net_u32, bcast_u32, 2), // RFC 3021 Point-to-Point
        _ => (
            net_u32.saturating_add(1),
            bcast_u32.saturating_sub(1),
            total_addrs.saturating_sub(2),
        ),
    };

    let ip_class = match ip[0] {
        0..=127 => "Class A",
        128..=191 => "Class B",
        192..=223 => "Class C",
        224..=239 => "Class D (Multicast)",
        _ => "Class E (Reserved)",
    };

    let scope = classify_ipv4_scope(ip);

    let mut bits = [0u8; 32];
    for i in 0..32 {
        bits[i] = ((ip_u32 >> (31 - i)) & 1) as u8;
    }

    CidrInfo {
        input_ip: ip,
        prefix,
        network: net_u32.to_be_bytes(),
        broadcast: bcast_u32.to_be_bytes(),
        netmask: mask_u32.to_be_bytes(),
        wildcard: wild_u32.to_be_bytes(),
        first_host: first_u32.to_be_bytes(),
        last_host: last_u32.to_be_bytes(),
        total_addrs,
        usable_hosts,
        ip_class,
        scope,
        bits,
        hex_ip: format!("0x{:08X}", ip_u32),
    }
}

pub fn classify_ipv4_scope(ip: [u8; 4]) -> &'static str {
    match ip {
        [0, ..] => "This-Network (RFC1122)",
        [10, ..] => "Private RFC1918 (10/8)",
        [100, b, ..] if (64..=127).contains(&b) => "CGNAT RFC6598 (100.64)",
        [127, ..] => "Loopback (RFC1122)",
        [169, 254, ..] => "Link-Local (RFC3927)",
        [172, b, ..] if (16..=31).contains(&b) => "Private RFC1918 (172.16)",
        [192, 0, 2, _] | [198, 51, 100, _] | [203, 0, 113, _] => "Docs (RFC5737)",
        [192, 168, ..] => "Private RFC1918 (192.168)",
        [224..=239, ..] => "Multicast (RFC5771)",
        [255, 255, 255, 255] => "Limited Broadcast",
        [240..=255, ..] => "Reserved (RFC1112)",
        _ => "Global Public Routable",
    }
}

pub fn split_subnets(info: &CidrInfo, ways: u8) -> Vec<CidrInfo> {
    let add_bits: u8 = match ways {
        2 => 1,
        4 => 2,
        8 => 3,
        _ => return Vec::new(),
    };
    if info.prefix.saturating_add(add_bits) > 32 {
        return Vec::new();
    }
    let child_prefix = info.prefix + add_bits;
    let step: u64 = 1u64 << (32 - child_prefix);
    let base: u64 = u32::from_be_bytes(info.network) as u64;
    let mut out = Vec::with_capacity(ways as usize);
    for i in 0..(ways as u64) {
        let child_net = (base + i * step) as u32;
        out.push(calculate_cidr(child_net.to_be_bytes(), child_prefix));
    }
    out
}

pub fn adjacent_subnet(info: &CidrInfo, delta: i32) -> Option<([u8; 4], u8)> {
    if info.prefix == 0 {
        return None;
    }
    let step: u64 = 1u64 << (32 - info.prefix);
    let cur = u32::from_be_bytes(info.network) as u64;
    let next = if delta >= 0 {
        cur.checked_add(step * (delta as u64))?
    } else {
        cur.checked_sub(step * (delta.unsigned_abs() as u64))?
    };
    if next > u32::MAX as u64 {
        return None;
    }
    Some(((next as u32).to_be_bytes(), info.prefix))
}

pub fn format_count(n: u64) -> String {
    let raw = format!("{n}");
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(bytes.len() + bytes.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

// --- NIC Status Snapshot ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NicSnapshot {
    pub ip: [u8; 4],
    pub mask: [u8; 4],
    pub gw: [u8; 4],
    pub dns: [u8; 4],
    pub mac: [u8; 6],
}

impl NicSnapshot {
    pub fn cidr_string(&self) -> String {
        format!("{}/{}", format_ipv4(self.ip), mask_to_prefix(self.mask))
    }

    pub fn mac_string(&self) -> String {
        format!(
            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            self.mac[0], self.mac[1], self.mac[2], self.mac[3], self.mac[4], self.mac[5]
        )
    }
}

// --- Target Profiles & Application State ---

#[derive(Debug, Clone)]
pub struct TargetProfile {
    pub name: String,
    pub host: String,
    pub probe_url: String,
    pub proto: ProbeProto,
    pub cidr_hint: String,
    pub resolved_ip: String,
    pub samples: Vec<ProbeSample>,
    pub scan_rows: Vec<PortScanRow>,
    pub scan_is_live: bool,
    pub next_seq: u32,
}

impl TargetProfile {
    pub fn avg_rtt_label(&self) -> String {
        let st = compute_latency_stats(&self.samples);
        if st.ok_count > 0 {
            format!("{}ms", st.avg_ms)
        } else if !self.samples.is_empty() {
            "ERR".to_string()
        } else {
            "--".to_string()
        }
    }

    pub fn open_ports_count(&self) -> usize {
        self.scan_rows.iter().filter(|r| r.state == PortState::Open).count()
    }
}

pub struct AppState {
    pub tab: AppTab,
    pub focus: FocusField,
    pub cursor: usize,

    pub targets: Vec<TargetProfile>,
    pub selected_target: usize,
    pub sidebar_scroll: usize,

    // Tab 0: Latency Probe
    pub probe_proto: ProbeProto,
    pub probe_input: String,
    pub selected_sample: Option<usize>,
    pub probe_scroll: usize,

    // Tab 1: Port Scanner
    pub scan_host: String,
    pub scan_ports: String,
    pub scan_profile_idx: usize,
    pub scan_filter: ScanFilter,
    pub scan_selected: usize,
    pub scan_scroll: usize,

    // Tab 2: CIDR Calculator
    pub cidr_input: String,
    pub cidr_info: Option<CidrInfo>,
    pub cidr_error: Option<String>,
    pub cidr_split_ways: u8,
    pub cidr_split_scroll: usize,

    // Tab 3: Port Reference
    pub ref_search: String,
    pub ref_category: PortCategory,
    pub ref_selected: usize,
    pub ref_scroll: usize,

    // Global / Live Status
    pub nic: Option<NicSnapshot>,
    pub busy_label: Option<String>,
    pub status_msg: String,
    pub dirty: bool,
    pub live_probes_run: u32,
    pub sem_log: SemanticLogger,
}

fn make_sample_trace(
    target: &str,
    proto: ProbeProto,
    ip: &str,
    code: u16,
    status_label: &str,
    rtts: &[(u32, u32, u32, bool)],
) -> Vec<ProbeSample> {
    let mut out = Vec::with_capacity(rtts.len());
    for (i, &(dns, conn, tot, ok)) in rtts.iter().enumerate() {
        out.push(ProbeSample {
            seq: (i + 1) as u32,
            target: target.to_string(),
            proto,
            resolved_ip: ip.to_string(),
            status_label: if ok {
                status_label.to_string()
            } else {
                "TIMEOUT".to_string()
            },
            status_code: if ok && code > 0 { Some(code) } else { None },
            dns_ms: dns,
            connect_ms: conn,
            total_ms: tot,
            ok,
            live: false,
        });
    }
    out
}

fn make_scan_row(port: u16, state: PortState, rtt_ms: u32, note: &str) -> PortScanRow {
    PortScanRow {
        port,
        state,
        rtt_ms,
        service: service_name(port),
        note: note.to_string(),
        live: false,
    }
}

pub fn default_targets() -> Vec<TargetProfile> {
    vec![
        TargetProfile {
            name: "example.com".to_string(),
            host: "example.com".to_string(),
            probe_url: "https://example.com/".to_string(),
            proto: ProbeProto::Https,
            cidr_hint: "93.184.216.34/24".to_string(),
            resolved_ip: "93.184.216.34".to_string(),
            samples: make_sample_trace(
                "https://example.com/",
                ProbeProto::Https,
                "93.184.216.34",
                200,
                "200 OK",
                &[
                    (5, 14, 28, true),
                    (4, 13, 25, true),
                    (4, 16, 31, true),
                    (3, 12, 22, true),
                    (5, 18, 36, true),
                    (4, 13, 24, true),
                    (4, 14, 27, true),
                    (6, 22, 43, true),
                    (4, 12, 23, true),
                    (3, 13, 25, true),
                    (4, 15, 29, true),
                    (3, 12, 24, true),
                ],
            ),
            scan_rows: vec![
                make_scan_row(22, PortState::Filtered, 0, "Sample: edge firewall drop"),
                make_scan_row(53, PortState::Closed, 16, "Sample: TCP RST"),
                make_scan_row(80, PortState::Open, 14, "Sample: HTTP/1.1 edge redirect"),
                make_scan_row(443, PortState::Open, 15, "Sample: TLS 1.3 CDN origin"),
                make_scan_row(3000, PortState::Closed, 18, "Sample: connection refused"),
                make_scan_row(5432, PortState::Filtered, 0, "Sample: no SYN-ACK"),
                make_scan_row(8080, PortState::Closed, 16, "Sample: TCP RST"),
                make_scan_row(8443, PortState::Open, 19, "Sample: alt HTTPS listener"),
            ],
            scan_is_live: false,
            next_seq: 13,
        },
        TargetProfile {
            name: "1.1.1.1 DNS".to_string(),
            host: "1.1.1.1".to_string(),
            probe_url: "https://1.1.1.1/".to_string(),
            proto: ProbeProto::Https,
            cidr_hint: "1.1.1.1/24".to_string(),
            resolved_ip: "1.1.1.1".to_string(),
            samples: make_sample_trace(
                "https://1.1.1.1/",
                ProbeProto::Https,
                "1.1.1.1",
                200,
                "200 OK",
                &[
                    (0, 7, 15, true),
                    (0, 6, 13, true),
                    (0, 8, 17, true),
                    (0, 6, 14, true),
                    (0, 7, 15, true),
                    (0, 9, 19, true),
                    (0, 6, 13, true),
                    (0, 7, 14, true),
                    (0, 6, 12, true),
                    (0, 7, 15, true),
                ],
            ),
            scan_rows: vec![
                make_scan_row(53, PortState::Open, 6, "Sample: Anycast DNS TCP"),
                make_scan_row(80, PortState::Open, 7, "Sample: Cloudflare edge HTTP"),
                make_scan_row(443, PortState::Open, 8, "Sample: DoH / HTTPS"),
                make_scan_row(853, PortState::Open, 9, "Sample: DNS-over-TLS"),
                make_scan_row(22, PortState::Filtered, 0, "Sample: dropped"),
                make_scan_row(8080, PortState::Closed, 9, "Sample: refused"),
            ],
            scan_is_live: false,
            next_seq: 11,
        },
        TargetProfile {
            name: "10.0.2.2 GW".to_string(),
            host: "10.0.2.2".to_string(),
            probe_url: "http://10.0.2.2:8080/".to_string(),
            proto: ProbeProto::Http,
            cidr_hint: "10.0.2.2/24".to_string(),
            resolved_ip: "10.0.2.2".to_string(),
            samples: make_sample_trace(
                "http://10.0.2.2:8080/",
                ProbeProto::Http,
                "10.0.2.2",
                200,
                "200 OK",
                &[
                    (0, 2, 4, true),
                    (0, 1, 3, true),
                    (0, 2, 5, true),
                    (0, 2, 4, true),
                    (0, 1, 3, true),
                    (0, 3, 6, true),
                    (0, 1, 3, true),
                    (0, 2, 4, true),
                ],
            ),
            scan_rows: vec![
                make_scan_row(22, PortState::Closed, 2, "Sample: host SSH not exposed"),
                make_scan_row(53, PortState::Open, 1, "Sample: SLIRP DNS forwarder"),
                make_scan_row(80, PortState::Closed, 2, "Sample: TCP RST"),
                make_scan_row(3000, PortState::Closed, 2, "Sample: TCP RST"),
                make_scan_row(8080, PortState::Open, 2, "Sample: Local dev HTTP server"),
                make_scan_row(8443, PortState::Closed, 2, "Sample: TCP RST"),
            ],
            scan_is_live: false,
            next_seq: 9,
        },
        TargetProfile {
            name: "10.0.2.15 NIC".to_string(),
            host: "10.0.2.15".to_string(),
            probe_url: "10.0.2.15:80".to_string(),
            proto: ProbeProto::Tcp,
            cidr_hint: "10.0.2.15/24".to_string(),
            resolved_ip: "10.0.2.15".to_string(),
            samples: make_sample_trace(
                "10.0.2.15:80",
                ProbeProto::Tcp,
                "10.0.2.15",
                0,
                "TCP OPEN",
                &[
                    (0, 1, 1, true),
                    (0, 1, 1, true),
                    (0, 2, 2, true),
                    (0, 1, 1, true),
                    (0, 1, 1, true),
                    (0, 1, 1, true),
                ],
            ),
            scan_rows: vec![
                make_scan_row(22, PortState::Closed, 1, "Sample: local closed"),
                make_scan_row(80, PortState::Closed, 1, "Sample: local closed"),
                make_scan_row(443, PortState::Closed, 1, "Sample: local closed"),
                make_scan_row(8080, PortState::Closed, 1, "Sample: local closed"),
            ],
            scan_is_live: false,
            next_seq: 7,
        },
        TargetProfile {
            name: "192.168.1.1".to_string(),
            host: "192.168.1.1".to_string(),
            probe_url: "http://192.168.1.1/".to_string(),
            proto: ProbeProto::Http,
            cidr_hint: "192.168.1.1/24".to_string(),
            resolved_ip: "192.168.1.1".to_string(),
            samples: make_sample_trace(
                "http://192.168.1.1/",
                ProbeProto::Http,
                "192.168.1.1",
                200,
                "200 OK",
                &[
                    (0, 3, 7, true),
                    (0, 4, 8, true),
                    (0, 3, 6, true),
                    (0, 0, 0, false),
                    (0, 5, 11, true),
                    (0, 3, 7, true),
                    (0, 4, 9, true),
                    (0, 3, 6, true),
                ],
            ),
            scan_rows: vec![
                make_scan_row(22, PortState::Open, 3, "Sample: Dropbear SSH admin"),
                make_scan_row(53, PortState::Open, 2, "Sample: dnsmasq LAN resolver"),
                make_scan_row(80, PortState::Open, 4, "Sample: Router admin HTTP"),
                make_scan_row(443, PortState::Open, 5, "Sample: Router HTTPS"),
                make_scan_row(445, PortState::Closed, 3, "Sample: SMB disabled"),
                make_scan_row(8080, PortState::Closed, 3, "Sample: TCP RST"),
            ],
            scan_is_live: false,
            next_seq: 9,
        },
        TargetProfile {
            name: "github.com".to_string(),
            host: "github.com".to_string(),
            probe_url: "https://github.com/".to_string(),
            proto: ProbeProto::Https,
            cidr_hint: "140.82.121.4/24".to_string(),
            resolved_ip: "140.82.121.4".to_string(),
            samples: make_sample_trace(
                "https://github.com/",
                ProbeProto::Https,
                "140.82.121.4",
                200,
                "200 OK",
                &[
                    (9, 44, 78, true),
                    (7, 42, 74, true),
                    (8, 51, 92, true),
                    (6, 45, 80, true),
                    (7, 68, 124, true),
                    (6, 43, 76, true),
                    (8, 46, 82, true),
                    (7, 41, 72, true),
                ],
            ),
            scan_rows: vec![
                make_scan_row(22, PortState::Open, 43, "Sample: Git SSH transport"),
                make_scan_row(80, PortState::Open, 42, "Sample: HTTPS redirect"),
                make_scan_row(443, PortState::Open, 45, "Sample: TLS 1.3 web + git"),
                make_scan_row(3306, PortState::Filtered, 0, "Sample: firewalled"),
                make_scan_row(5432, PortState::Filtered, 0, "Sample: firewalled"),
                make_scan_row(8080, PortState::Filtered, 0, "Sample: firewalled"),
            ],
            scan_is_live: false,
            next_seq: 9,
        },
    ]
}

impl AppState {
    pub fn new(loaded_cfg: Option<&str>) -> Self {
        let targets = default_targets();
        let mut sem_log = SemanticLogger::new("netprobe");
        sem_log.record(
            0,
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            "app.start",
            "netprobe",
            "NetProbe started (offline starter traces)",
        );
        let mut st = Self {
            tab: AppTab::Latency,
            focus: FocusField::None,
            cursor: 0,
            selected_target: 0,
            sidebar_scroll: 0,
            probe_proto: targets[0].proto,
            probe_input: targets[0].probe_url.clone(),
            selected_sample: Some(targets[0].samples.len().saturating_sub(1)),
            probe_scroll: 0,
            scan_host: targets[0].host.clone(),
            scan_ports: SCAN_PROFILES[0].1.to_string(),
            scan_profile_idx: 0,
            scan_filter: ScanFilter::All,
            scan_selected: 0,
            scan_scroll: 0,
            cidr_input: "192.168.10.42/24".to_string(),
            cidr_info: None,
            cidr_error: None,
            cidr_split_ways: 4,
            cidr_split_scroll: 0,
            ref_search: String::new(),
            ref_category: PortCategory::All,
            ref_selected: 0,
            ref_scroll: 0,
            nic: None,
            busy_label: None,
            status_msg: "Ready (offline starter traces) • Click Probe Live or Scan Live for on-demand network tests".to_string(),
            dirty: false,
            live_probes_run: 0,
            sem_log,
            targets,
        };
        st.recalc_cidr();
        if let Some(cfg) = loaded_cfg {
            st.apply_saved_config(cfg);
        }
        st
    }

    pub fn current_target(&self) -> &TargetProfile {
        &self.targets[self.selected_target.min(self.targets.len().saturating_sub(1))]
    }

    pub fn current_target_mut(&mut self) -> &mut TargetProfile {
        let idx = self.selected_target.min(self.targets.len().saturating_sub(1));
        &mut self.targets[idx]
    }

    pub fn switch_tab(&mut self, tab: AppTab) {
        self.tab = tab;
        self.focus = FocusField::None;
        self.status_msg = match tab {
            AppTab::Latency => String::from("Latency Probe — inspect sparkline or click Probe Live"),
            AppTab::Scanner => String::from("TCP Port Scanner — choose preset or click Scan Live"),
            AppTab::Cidr => String::from("IPv4 CIDR Calculator — offline subnet & VLSM splitter"),
            AppTab::Reference => String::from("IANA Port Reference — filter common services offline"),
        };
    }

    pub fn select_target(&mut self, idx: usize) {
        if idx >= self.targets.len() {
            return;
        }
        self.selected_target = idx;
        if idx < self.sidebar_scroll {
            self.sidebar_scroll = idx;
        } else if idx >= self.sidebar_scroll + layout::SIDEBAR_VISIBLE_ROWS {
            self.sidebar_scroll = idx + 1 - layout::SIDEBAR_VISIBLE_ROWS;
        }
        let t = &self.targets[idx];
        self.probe_proto = t.proto;
        self.probe_input = t.probe_url.clone();
        self.scan_host = t.host.clone();
        self.selected_sample = if t.samples.is_empty() {
            None
        } else {
            Some(t.samples.len() - 1)
        };
        self.probe_scroll = 0;
        self.scan_selected = 0;
        self.scan_scroll = 0;
        self.focus = FocusField::None;
        self.status_msg = format!("Selected target {} ({})", t.name, t.resolved_ip);
    }

    pub fn add_custom_target(&mut self) {
        if self.targets.len() >= 16 {
            self.status_msg = "Watchlist limit reached (16 targets)".to_string();
            return;
        }
        let raw_host = if !self.scan_host.trim().is_empty() && self.tab == AppTab::Scanner {
            self.scan_host.trim().to_string()
        } else {
            extract_host_from_input(&self.probe_input)
        };
        let already_exists = !raw_host.is_empty()
            && self
                .targets
                .iter()
                .any(|t| t.host.eq_ignore_ascii_case(&raw_host));
        let (host, created_placeholder) = if raw_host.is_empty() || already_exists {
            let mut oct = 20usize + self.targets.len();
            let mut candidate = format!("10.0.2.{oct}");
            while self.targets.iter().any(|t| t.host == candidate) && oct < 250 {
                oct += 1;
                candidate = format!("10.0.2.{oct}");
            }
            (candidate, true)
        } else {
            (raw_host, false)
        };
        let proto = self.probe_proto;
        let probe_url = match proto {
            ProbeProto::Http => {
                if !created_placeholder && self.probe_input.starts_with("http://") {
                    self.probe_input.clone()
                } else {
                    format!("http://{host}/")
                }
            }
            ProbeProto::Https => {
                if !created_placeholder && self.probe_input.starts_with("https://") {
                    self.probe_input.clone()
                } else {
                    format!("https://{host}/")
                }
            }
            ProbeProto::Tcp => format!("{host}:{}", proto.default_port()),
        };
        let cidr_hint = if parse_ipv4(&host).is_some() {
            format!("{host}/24")
        } else {
            self.cidr_input.clone()
        };
        let resolved_ip = if parse_ipv4(&host).is_some() {
            host.clone()
        } else {
            "unresolved".to_string()
        };
        let new_t = TargetProfile {
            name: host.clone(),
            host: host.clone(),
            probe_url,
            proto,
            cidr_hint,
            resolved_ip,
            samples: Vec::new(),
            scan_rows: Vec::new(),
            scan_is_live: false,
            next_seq: 1,
        };
        self.targets.push(new_t);
        let new_idx = self.targets.len() - 1;
        self.select_target(new_idx);
        if created_placeholder {
            match self.tab {
                AppTab::Latency => self.focus_field(FocusField::ProbeTarget),
                AppTab::Scanner => self.focus_field(FocusField::ScanHost),
                _ => {}
            }
        }
        self.dirty = true;
        self.status_msg = format!("Added target '{}' to watchlist", host);
    }

    pub fn delete_selected_target(&mut self) {
        if self.targets.len() <= 1 {
            self.status_msg = "At least one watchlist target must remain".to_string();
            return;
        }
        let removed = self.targets.remove(self.selected_target);
        if self.selected_target >= self.targets.len() {
            self.selected_target = self.targets.len() - 1;
        }
        if self.sidebar_scroll > self.selected_target {
            self.sidebar_scroll = self.selected_target;
        }
        self.select_target(self.selected_target);
        self.dirty = true;
        self.status_msg = format!("Removed target '{}'", removed.name);
    }

    pub fn cycle_probe_proto(&mut self) {
        self.probe_proto = self.probe_proto.next();
        let host = extract_host_from_input(&self.probe_input);
        if !host.is_empty() {
            self.probe_input = match self.probe_proto {
                ProbeProto::Http => format!("http://{host}/"),
                ProbeProto::Https => format!("https://{host}/"),
                ProbeProto::Tcp => format!("{host}:80"),
            };
        }
        let p = self.probe_proto;
        let url = self.probe_input.clone();
        let t = self.current_target_mut();
        t.proto = p;
        t.probe_url = url;
        self.dirty = true;
        self.status_msg = format!("Probe protocol set to {}", p.as_str());
    }

    pub fn record_probe_sample(&mut self, mut sample: ProbeSample) {
        let probe_url = self.probe_input.clone();
        let probe_proto = self.probe_proto;
        let t = self.current_target_mut();
        sample.seq = t.next_seq;
        t.next_seq = t.next_seq.saturating_add(1);
        if !sample.resolved_ip.is_empty() && sample.resolved_ip != "-" {
            t.resolved_ip = sample.resolved_ip.clone();
        }
        t.probe_url = probe_url;
        t.proto = probe_proto;
        let ok = sample.ok;
        let ms = sample.total_ms;
        let label = sample.status_label.clone();
        t.samples.push(sample);
        if t.samples.len() > 64 {
            t.samples.remove(0);
        }
        let n = t.samples.len();
        self.selected_sample = Some(n - 1);
        self.probe_scroll = 0;
        self.live_probes_run = self.live_probes_run.saturating_add(1);
        self.dirty = true;
        self.status_msg = if ok {
            format!("Live probe OK: {} in {} ms", label, ms)
        } else {
            format!("Live probe failed: {}", label)
        };
    }

    pub fn clear_probe_samples(&mut self) {
        let t = self.current_target_mut();
        t.samples.clear();
        t.next_seq = 1;
        self.selected_sample = None;
        self.probe_scroll = 0;
        self.status_msg = "Cleared latency trace for current target".to_string();
    }

    pub fn apply_scan_profile(&mut self, idx: usize) {
        if let Some((name, spec)) = SCAN_PROFILES.get(idx) {
            self.scan_profile_idx = idx;
            self.scan_ports = (*spec).to_string();
            self.dirty = true;
            self.status_msg = format!("Loaded '{}' scan profile ({})", name, spec);
        }
    }

    pub fn filtered_scan_indices(&self) -> Vec<usize> {
        let rows = &self.current_target().scan_rows;
        rows.iter()
            .enumerate()
            .filter(|(_, r)| self.scan_filter.matches(r.state))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn record_scan_results(&mut self, resolved_ip: Option<[u8; 4]>, rows: Vec<PortScanRow>, summary: &str) {
        let open_n = rows.iter().filter(|r| r.state == PortState::Open).count();
        let total_n = rows.len();
        let host = self.scan_host.clone();
        let t = self.current_target_mut();
        t.host = host;
        if let Some(ip) = resolved_ip {
            t.resolved_ip = format_ipv4(ip);
        }
        t.scan_rows = rows;
        t.scan_is_live = true;
        self.scan_selected = 0;
        self.scan_scroll = 0;
        self.live_probes_run = self.live_probes_run.saturating_add(1);
        self.dirty = true;
        self.status_msg = format!("Scan done: {open_n}/{total_n} open ({summary})");
    }

    pub fn jump_probe_selected_scan_port(&mut self) {
        let vis = self.filtered_scan_indices();
        let Some(&row_idx) = vis.get(self.scan_selected) else {
            return;
        };
        let port = self.current_target().scan_rows[row_idx].port;
        let host = self.scan_host.trim().to_string();
        if host.is_empty() {
            return;
        }
        match port {
            443 | 8443 | 6443 => {
                self.probe_proto = ProbeProto::Https;
                self.probe_input = if port == 443 {
                    format!("https://{host}/")
                } else {
                    format!("https://{host}:{port}/")
                };
            }
            80 | 3000 | 5000 | 8000 | 8080 | 9090 | 9200 => {
                self.probe_proto = ProbeProto::Http;
                self.probe_input = if port == 80 {
                    format!("http://{host}/")
                } else {
                    format!("http://{host}:{port}/")
                };
            }
            _ => {
                self.probe_proto = ProbeProto::Tcp;
                self.probe_input = format!("{host}:{port}");
            }
        }
        self.tab = AppTab::Latency;
        self.focus = FocusField::None;
        self.status_msg = format!("Prepared {} probe for {}:{}", self.probe_proto.as_str(), host, port);
    }

    // --- CIDR Calculator Operations ---

    pub fn recalc_cidr(&mut self) {
        match parse_cidr(&self.cidr_input) {
            Some((ip, prefix)) => {
                self.cidr_info = Some(calculate_cidr(ip, prefix));
                self.cidr_error = None;
                self.cidr_split_scroll = 0;
            }
            None => {
                self.cidr_info = None;
                self.cidr_error = Some("Invalid IPv4/CIDR — expected e.g. 192.168.10.42/24".to_string());
            }
        }
    }

    pub fn adjust_cidr_prefix(&mut self, delta: i32) {
        if let Some(info) = &self.cidr_info {
            let new_p = (info.prefix as i32 + delta).clamp(0, 32) as u8;
            self.cidr_input = format!("{}/{}", format_ipv4(info.input_ip), new_p);
            self.recalc_cidr();
            self.dirty = true;
            self.status_msg = format!("CIDR prefix updated to /{new_p}");
        }
    }

    pub fn set_cidr_prefix(&mut self, prefix: u8) {
        let ip = self
            .cidr_info
            .as_ref()
            .map(|i| i.input_ip)
            .unwrap_or([192, 168, 10, 42]);
        self.cidr_input = format!("{}/{}", format_ipv4(ip), prefix.min(32));
        self.recalc_cidr();
        self.dirty = true;
        self.status_msg = format!("CIDR set to {}", self.cidr_input);
    }

    pub fn step_cidr_subnet(&mut self, delta: i32) {
        if let Some(info) = &self.cidr_info {
            if let Some((ip, p)) = adjacent_subnet(info, delta) {
                self.cidr_input = format!("{}/{}", format_ipv4(ip), p);
                self.recalc_cidr();
                self.dirty = true;
                self.status_msg = format!("Stepped to subnet {}", self.cidr_input);
            } else {
                self.status_msg = "Subnet boundary reached".to_string();
            }
        }
    }

    pub fn load_cidr_string(&mut self, cidr: &str) {
        self.cidr_input = cidr.to_string();
        self.recalc_cidr();
        self.dirty = true;
        self.status_msg = format!("Calculated subnet {}", self.cidr_input);
    }

    pub fn load_target_cidr(&mut self) {
        let hint = self.current_target().cidr_hint.clone();
        let ip = self.current_target().resolved_ip.clone();
        if parse_cidr(&hint).is_some() {
            self.load_cidr_string(&hint);
        } else if parse_ipv4(&ip).is_some() {
            self.load_cidr_string(&format!("{ip}/24"));
        } else {
            self.status_msg = "Selected target has no IPv4 address yet".to_string();
        }
    }

    pub fn cidr_child_subnets(&self) -> Vec<CidrInfo> {
        match &self.cidr_info {
            Some(info) => split_subnets(info, self.cidr_split_ways),
            None => Vec::new(),
        }
    }

    // --- Port Reference Operations ---

    pub fn filtered_ref_indices(&self) -> Vec<usize> {
        filter_services(&self.ref_search, self.ref_category)
    }

    pub fn add_selected_ref_to_scanner(&mut self) {
        let vis = self.filtered_ref_indices();
        let Some(&tbl_idx) = vis.get(self.ref_selected) else {
            return;
        };
        let entry = SERVICE_TABLE[tbl_idx];
        let mut ports = parse_port_spec(&self.scan_ports, 64).unwrap_or_default();
        if !ports.contains(&entry.port) {
            ports.push(entry.port);
            ports.sort_unstable();
            let parts: Vec<String> = ports.iter().map(|p| format!("{p}")).collect();
            self.scan_ports = parts.join(",");
        }
        self.tab = AppTab::Scanner;
        self.focus = FocusField::None;
        self.dirty = true;
        self.status_msg = format!("Added port {} ({}) to Port Scanner", entry.port, entry.name);
    }

    // --- Editable Text Input Support ---

    fn focused_string_mut(&mut self) -> Option<&mut String> {
        match self.focus {
            FocusField::ProbeTarget => Some(&mut self.probe_input),
            FocusField::ScanHost => Some(&mut self.scan_host),
            FocusField::ScanPorts => Some(&mut self.scan_ports),
            FocusField::CidrInput => Some(&mut self.cidr_input),
            FocusField::RefSearch => Some(&mut self.ref_search),
            FocusField::None => None,
        }
    }

    fn on_text_changed(&mut self) {
        self.dirty = true;
        match self.focus {
            FocusField::CidrInput => self.recalc_cidr(),
            FocusField::RefSearch => {
                self.ref_selected = 0;
                self.ref_scroll = 0;
            }
            _ => {}
        }
    }

    pub fn focus_field(&mut self, field: FocusField) {
        self.focus = field;
        self.cursor = match field {
            FocusField::ProbeTarget => self.probe_input.len(),
            FocusField::ScanHost => self.scan_host.len(),
            FocusField::ScanPorts => self.scan_ports.len(),
            FocusField::CidrInput => self.cidr_input.len(),
            FocusField::RefSearch => self.ref_search.len(),
            FocusField::None => 0,
        };
    }

    pub fn cycle_focus(&mut self, reverse: bool) {
        let next = match (self.tab, self.focus, reverse) {
            (AppTab::Latency, FocusField::None, _) => FocusField::ProbeTarget,
            (AppTab::Latency, _, _) => FocusField::None,
            (AppTab::Scanner, FocusField::None, false) => FocusField::ScanHost,
            (AppTab::Scanner, FocusField::ScanHost, false) => FocusField::ScanPorts,
            (AppTab::Scanner, FocusField::ScanPorts, false) => FocusField::None,
            (AppTab::Scanner, FocusField::None, true) => FocusField::ScanPorts,
            (AppTab::Scanner, FocusField::ScanPorts, true) => FocusField::ScanHost,
            (AppTab::Scanner, _, true) => FocusField::None,
            (AppTab::Scanner, _, false) => FocusField::ScanHost,
            (AppTab::Cidr, FocusField::None, _) => FocusField::CidrInput,
            (AppTab::Cidr, _, _) => FocusField::None,
            (AppTab::Reference, FocusField::None, _) => FocusField::RefSearch,
            (AppTab::Reference, _, _) => FocusField::None,
        };
        self.focus_field(next);
        self.status_msg = match next {
            FocusField::ProbeTarget => {
                String::from("Focused Probe Target — type URL/host:port, Enter to probe, Esc to unfocus")
            }
            FocusField::ScanHost => {
                String::from("Focused Scan Host — type host/IPv4, Tab for Ports, Enter to scan")
            }
            FocusField::ScanPorts => {
                String::from("Focused Scan Ports — type ports/ranges (e.g. 22,80,443), Enter to scan")
            }
            FocusField::CidrInput => {
                String::from("Focused CIDR Input — type IPv4/prefix (e.g. 10.0.2.15/24), Esc to unfocus")
            }
            FocusField::RefSearch => {
                String::from("Focused Port Reference Search — filter by port, service, or protocol")
            }
            FocusField::None => {
                String::from("Navigation mode — 1-4 Tabs, Arrows, Enter to activate, Ctrl+F to edit")
            }
        };
    }

    pub fn focus_primary_input(&mut self) {
        let field = match self.tab {
            AppTab::Latency => FocusField::ProbeTarget,
            AppTab::Scanner => FocusField::ScanHost,
            AppTab::Cidr => FocusField::CidrInput,
            AppTab::Reference => FocusField::RefSearch,
        };
        self.focus_field(field);
        self.status_msg = match field {
            FocusField::ProbeTarget => {
                String::from("Focused Probe Target input (Ctrl+U clear, Enter probe)")
            }
            FocusField::ScanHost => {
                String::from("Focused Scan Host input (Tab for Ports, Enter scan)")
            }
            FocusField::CidrInput => String::from("Focused CIDR input (e.g. 192.168.10.42/24)"),
            FocusField::RefSearch => {
                String::from("Focused Port Reference search (Esc unfocus/clear)")
            }
            FocusField::ScanPorts => {
                String::from("Focused Scan Ports input (Enter to scan)")
            }
            FocusField::None => String::new(),
        };
    }

    pub fn set_input_value(&mut self, field: FocusField, raw: &str) -> bool {
        let max_len = match field {
            FocusField::ProbeTarget => 120,
            FocusField::ScanHost => 64,
            FocusField::ScanPorts => 96,
            FocusField::CidrInput => 24,
            FocusField::RefSearch => 40,
            FocusField::None => return false,
        };
        let clean = sanitize_ascii_input(raw, max_len);
        self.focus = field;
        self.cursor = clean.len();
        match field {
            FocusField::ProbeTarget => {
                if clean.starts_with("https://") {
                    self.probe_proto = ProbeProto::Https;
                } else if clean.starts_with("http://") {
                    self.probe_proto = ProbeProto::Http;
                }
                self.probe_input = clean.clone();
                let p = self.probe_proto;
                let t = self.current_target_mut();
                t.probe_url = clean.clone();
                t.proto = p;
                self.dirty = true;
                self.status_msg = if clean.is_empty() {
                    String::from("Cleared probe target input")
                } else {
                    format!("Probe target set to {}", clean)
                };
            }
            FocusField::ScanHost => {
                self.scan_host = clean.clone();
                self.dirty = true;
                self.status_msg = if clean.is_empty() {
                    String::from("Cleared scan host input")
                } else {
                    format!("Scan host set to {}", clean)
                };
            }
            FocusField::ScanPorts => {
                self.scan_ports = clean.clone();
                self.dirty = true;
                if clean.is_empty() {
                    self.status_msg = String::from("Cleared scan port list");
                } else {
                    match parse_port_spec(&clean, 64) {
                        Ok(ports) => {
                            self.status_msg = format!("Scan port list set ({} ports)", ports.len());
                        }
                        Err(e) => {
                            self.status_msg = format!("Invalid port spec: {e}");
                        }
                    }
                }
            }
            FocusField::CidrInput => {
                self.cidr_input = clean.clone();
                self.recalc_cidr();
                self.dirty = true;
                if let Some(info) = &self.cidr_info {
                    self.status_msg = format!(
                        "Calculated {}/{} ({} usable hosts)",
                        format_ipv4(info.network),
                        info.prefix,
                        format_count(info.usable_hosts)
                    );
                } else {
                    self.status_msg = format!("Invalid CIDR input '{}'", clean);
                }
            }
            FocusField::RefSearch => {
                self.ref_search = clean.clone();
                self.ref_selected = 0;
                self.ref_scroll = 0;
                let n = self.filtered_ref_indices().len();
                if clean.is_empty() {
                    self.status_msg = format!("Cleared port search ({n} services)");
                } else {
                    self.status_msg = format!("Port search '{}': {n} matches", clean);
                }
            }
            FocusField::None => return false,
        }
        true
    }

    pub fn clear_focused_input(&mut self) -> bool {
        if self.focus == FocusField::None {
            return false;
        }
        let field = self.focus;
        self.set_input_value(field, "")
    }

    pub fn insert_ascii(&mut self, ch: u8) -> bool {
        if !(0x20..=0x7E).contains(&ch) {
            return false;
        }
        let max_len = match self.focus {
            FocusField::ProbeTarget => 120,
            FocusField::ScanHost => 64,
            FocusField::ScanPorts => 96,
            FocusField::CidrInput => 24,
            FocusField::RefSearch => 40,
            FocusField::None => return false,
        };
        let cur = self.cursor;
        let Some(s) = self.focused_string_mut() else {
            return false;
        };
        if s.len() >= max_len {
            return false;
        }
        let pos = cur.min(s.len());
        s.insert(pos, ch as char);
        self.cursor = pos + 1;
        self.on_text_changed();
        true
    }

    pub fn insert_str(&mut self, text: &str) -> bool {
        let mut changed = false;
        for b in text.bytes() {
            if b == b'\r' || b == b'\n' {
                break;
            }
            if self.insert_ascii(b) {
                changed = true;
            }
        }
        changed
    }

    pub fn backspace(&mut self) -> bool {
        let cur = self.cursor;
        let Some(s) = self.focused_string_mut() else {
            return false;
        };
        let pos = cur.min(s.len());
        if pos == 0 {
            return false;
        }
        s.remove(pos - 1);
        self.cursor = pos - 1;
        self.on_text_changed();
        true
    }

    pub fn delete_char(&mut self) -> bool {
        let cur = self.cursor;
        let Some(s) = self.focused_string_mut() else {
            return false;
        };
        let pos = cur.min(s.len());
        if pos >= s.len() {
            return false;
        }
        s.remove(pos);
        self.on_text_changed();
        true
    }

    pub fn move_cursor(&mut self, delta: i32) -> bool {
        let Some(len) = self.focused_string_mut().map(|s| s.len()) else {
            return false;
        };
        let next = (self.cursor as i32 + delta).clamp(0, len as i32) as usize;
        if next != self.cursor {
            self.cursor = next;
            true
        } else {
            false
        }
    }

    pub fn move_cursor_home(&mut self) -> bool {
        if self.focus == FocusField::None {
            return false;
        }
        self.cursor = 0;
        true
    }

    pub fn move_cursor_end(&mut self) -> bool {
        let Some(len) = self.focused_string_mut().map(|s| s.len()) else {
            return false;
        };
        self.cursor = len;
        true
    }

    // --- Clipboard Report Export ---

    pub fn format_clipboard_report(&self) -> String {
        match self.tab {
            AppTab::Latency => {
                let t = self.current_target();
                let st = compute_latency_stats(&t.samples);
                format!(
                    "NetProbe Latency Report\nTarget: {} ({})\nProto: {}\nSamples: {}/{} OK ({}% loss)\nRTT: min={}ms avg={}ms p95={}ms max={}ms jitter={}ms\n",
                    t.probe_url,
                    t.resolved_ip,
                    t.proto.as_str(),
                    st.ok_count,
                    st.total,
                    st.loss_pct,
                    st.min_ms,
                    st.avg_ms,
                    st.p95_ms,
                    st.max_ms,
                    st.jitter_ms
                )
            }
            AppTab::Scanner => {
                let t = self.current_target();
                let mut out = format!(
                    "NetProbe Port Scan Report\nHost: {} ({})\n",
                    self.scan_host, t.resolved_ip
                );
                for r in &t.scan_rows {
                    out.push_str(&format!(
                        "{}/tcp  {:8}  {:3}ms  {}  ({})\n",
                        r.port,
                        r.state.label(),
                        r.rtt_ms,
                        r.service,
                        r.note
                    ));
                }
                out
            }
            AppTab::Cidr => {
                if let Some(info) = &self.cidr_info {
                    format!(
                        "NetProbe CIDR Report\nInput: {}/{}\nNetwork: {}/{}\nBroadcast: {}\nNetmask: {}\nWildcard: {}\nRange: {} - {}\nUsable Hosts: {} (Total: {})\nScope: {} ({})\n",
                        format_ipv4(info.input_ip),
                        info.prefix,
                        format_ipv4(info.network),
                        info.prefix,
                        format_ipv4(info.broadcast),
                        format_ipv4(info.netmask),
                        format_ipv4(info.wildcard),
                        format_ipv4(info.first_host),
                        format_ipv4(info.last_host),
                        format_count(info.usable_hosts),
                        format_count(info.total_addrs),
                        info.scope,
                        info.ip_class
                    )
                } else {
                    format!("NetProbe CIDR: invalid input '{}'\n", self.cidr_input)
                }
            }
            AppTab::Reference => {
                let vis = self.filtered_ref_indices();
                if let Some(&idx) = vis.get(self.ref_selected) {
                    let e = SERVICE_TABLE[idx];
                    format!(
                        "Port {}/{} {} [{}] ({}): {}\n",
                        e.port,
                        e.proto,
                        e.name,
                        e.category.label(),
                        e.tls.badge(),
                        e.description
                    )
                } else {
                    "NetProbe Port Reference\n".to_string()
                }
            }
        }
    }

    // --- Persistence Serialization ---

    pub fn serialize_state(&self) -> String {
        let mut out = String::new();
        out.push_str("NETPROBE_CFG_V1\n");
        out.push_str(&format!("tab={}\n", self.tab.to_idx()));
        out.push_str(&format!("selected_target={}\n", self.selected_target));
        out.push_str(&format!("cidr={}\n", sanitize_cfg_val(&self.cidr_input)));
        out.push_str(&format!("split_ways={}\n", self.cidr_split_ways));
        out.push_str(&format!("scan_ports={}\n", sanitize_cfg_val(&self.scan_ports)));
        for t in &self.targets {
            out.push_str(&format!(
                "target={}|{}|{}|{}|{}|{}\n",
                sanitize_cfg_val(&t.name),
                sanitize_cfg_val(&t.host),
                t.proto.as_str(),
                sanitize_cfg_val(&t.probe_url),
                sanitize_cfg_val(&t.cidr_hint),
                sanitize_cfg_val(&t.resolved_ip),
            ));
        }
        out
    }

    pub fn apply_saved_config(&mut self, text: &str) {
        let mut lines = text.lines();
        if lines.next().map(str::trim) != Some("NETPROBE_CFG_V1") {
            return;
        }
        let mut parsed_targets: Vec<TargetProfile> = Vec::new();
        let mut saved_selected: Option<usize> = None;

        for line in lines {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "tab" => {
                    if let Ok(i) = v.trim().parse::<usize>() {
                        self.tab = AppTab::from_idx(i);
                    }
                }
                "selected_target" => {
                    saved_selected = v.trim().parse::<usize>().ok();
                }
                "cidr" => {
                    if parse_cidr(v.trim()).is_some() {
                        self.cidr_input = v.trim().to_string();
                        self.recalc_cidr();
                    }
                }
                "split_ways" => {
                    if let Ok(w) = v.trim().parse::<u8>() {
                        if matches!(w, 2 | 4 | 8) {
                            self.cidr_split_ways = w;
                        }
                    }
                }
                "scan_ports" => {
                    if parse_port_spec(v.trim(), 64).is_ok() {
                        self.scan_ports = v.trim().to_string();
                    }
                }
                "target" => {
                    let parts: Vec<&str> = v.split('|').collect();
                    if parts.len() >= 6 && !parts[1].trim().is_empty() {
                        let host = parts[1].trim().to_string();
                        // Reuse starter samples/scan_rows if matching a default target host!
                        let starter = self.targets.iter().find(|t| t.host == host).cloned();
                        let proto = ProbeProto::from_str_lossy(parts[2].trim());
                        let t = TargetProfile {
                            name: parts[0].trim().to_string(),
                            host: host.clone(),
                            proto,
                            probe_url: parts[3].trim().to_string(),
                            cidr_hint: parts[4].trim().to_string(),
                            resolved_ip: parts[5].trim().to_string(),
                            samples: starter.as_ref().map(|s| s.samples.clone()).unwrap_or_default(),
                            scan_rows: starter.as_ref().map(|s| s.scan_rows.clone()).unwrap_or_default(),
                            scan_is_live: false,
                            next_seq: starter.as_ref().map(|s| s.next_seq).unwrap_or(1),
                        };
                        parsed_targets.push(t);
                    }
                }
                _ => {}
            }
        }

        if !parsed_targets.is_empty() {
            self.targets = parsed_targets;
        }
        let sel = saved_selected
            .unwrap_or(0)
            .min(self.targets.len().saturating_sub(1));
        self.select_target(sel);
        self.dirty = false;
        self.status_msg = format!(
            "Loaded {} targets from /home/.appdata/netprobe/state.cfg",
            self.targets.len()
        );
    }
}

fn sanitize_ascii_input(raw: &str, max_len: usize) -> String {
    let mut out = String::new();
    for b in raw.bytes() {
        if b == b'\r' || b == b'\n' {
            break;
        }
        if (0x20..=0x7E).contains(&b) {
            if out.len() >= max_len {
                break;
            }
            out.push(b as char);
        }
    }
    out
}

fn sanitize_cfg_val(s: &str) -> String {
    s.chars()
        .filter(|&c| (0x20..=0x7E).contains(&(c as u32)) && c != '|')
        .collect()
}

pub fn extract_host_from_input(raw: &str) -> String {
    let s = raw.trim();
    let rest = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.split(':').next().unwrap_or("");
    host.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv4_and_cidr_parsing() {
        assert_eq!(parse_ipv4("192.168.10.42"), Some([192, 168, 10, 42]));
        assert_eq!(parse_ipv4("0.0.0.0"), Some([0, 0, 0, 0]));
        assert_eq!(parse_ipv4("255.255.255.255"), Some([255, 255, 255, 255]));
        assert_eq!(parse_ipv4("256.0.0.1"), None);
        assert_eq!(parse_ipv4("10.0.1"), None);
        assert_eq!(parse_ipv4("10.0.0.1.2"), None);
        assert_eq!(parse_ipv4("abc.def.0.1"), None);

        assert_eq!(parse_cidr("10.0.2.15/24"), Some(([10, 0, 2, 15], 24)));
        assert_eq!(parse_cidr("172.16.0.1/0"), Some(([172, 16, 0, 1], 0)));
        assert_eq!(parse_cidr("1.1.1.1/32"), Some(([1, 1, 1, 1], 32)));
        assert_eq!(parse_cidr("192.168.1.1"), Some(([192, 168, 1, 1], 24)));
        assert_eq!(parse_cidr("10.0.0.1/33"), None);
        assert_eq!(parse_cidr("10.0.0.1/"), None);
    }

    #[test]
    fn cidr_subnet_math_standard_and_edge_prefixes() {
        let c24 = calculate_cidr([192, 168, 10, 42], 24);
        assert_eq!(c24.network, [192, 168, 10, 0]);
        assert_eq!(c24.broadcast, [192, 168, 10, 255]);
        assert_eq!(c24.netmask, [255, 255, 255, 0]);
        assert_eq!(c24.wildcard, [0, 0, 0, 255]);
        assert_eq!(c24.first_host, [192, 168, 10, 1]);
        assert_eq!(c24.last_host, [192, 168, 10, 254]);
        assert_eq!(c24.total_addrs, 256);
        assert_eq!(c24.usable_hosts, 254);
        assert_eq!(c24.ip_class, "Class C");
        assert_eq!(c24.hex_ip, "0xC0A80A2A");

        // RFC 3021 /31 point-to-point link has 2 usable hosts
        let c31 = calculate_cidr([10, 255, 0, 1], 31);
        assert_eq!(c31.network, [10, 255, 0, 0]);
        assert_eq!(c31.broadcast, [10, 255, 0, 1]);
        assert_eq!(c31.first_host, [10, 255, 0, 0]);
        assert_eq!(c31.last_host, [10, 255, 0, 1]);
        assert_eq!(c31.usable_hosts, 2);

        // /32 host route
        let c32 = calculate_cidr([8, 8, 8, 8], 32);
        assert_eq!(c32.network, [8, 8, 8, 8]);
        assert_eq!(c32.first_host, [8, 8, 8, 8]);
        assert_eq!(c32.last_host, [8, 8, 8, 8]);
        assert_eq!(c32.usable_hosts, 1);

        // /0 default route without shift overflow
        let c0 = calculate_cidr([0, 0, 0, 0], 0);
        assert_eq!(c0.netmask, [0, 0, 0, 0]);
        assert_eq!(c0.wildcard, [255, 255, 255, 255]);
        assert_eq!(c0.total_addrs, 4_294_967_296);
        assert_eq!(c0.usable_hosts, 4_294_967_294);
    }

    #[test]
    fn cidr_scope_classification_and_binary_bits() {
        assert!(classify_ipv4_scope([10, 0, 2, 15]).contains("RFC1918"));
        assert!(classify_ipv4_scope([172, 20, 1, 1]).contains("RFC1918"));
        assert!(classify_ipv4_scope([192, 168, 0, 1]).contains("RFC1918"));
        assert!(classify_ipv4_scope([100, 64, 1, 1]).contains("CGNAT"));
        assert!(classify_ipv4_scope([127, 0, 0, 1]).contains("Loopback"));
        assert!(classify_ipv4_scope([169, 254, 12, 34]).contains("Link-Local"));
        assert!(classify_ipv4_scope([1, 1, 1, 1]).contains("Public"));

        let info = calculate_cidr([192, 0, 0, 1], 24);
        assert_eq!(&info.bits[0..8], &[1, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&info.bits[24..32], &[0, 0, 0, 0, 0, 0, 0, 1]);
    }

    #[test]
    fn cidr_vlsm_splitting_and_adjacent_stepping() {
        let base = calculate_cidr([192, 168, 10, 42], 24);
        let children = split_subnets(&base, 4);
        assert_eq!(children.len(), 4);
        assert_eq!(children[0].prefix, 26);
        assert_eq!(children[0].network, [192, 168, 10, 0]);
        assert_eq!(children[1].network, [192, 168, 10, 64]);
        assert_eq!(children[2].network, [192, 168, 10, 128]);
        assert_eq!(children[3].network, [192, 168, 10, 192]);
        assert_eq!(children[3].broadcast, [192, 168, 10, 255]);
        assert_eq!(children[3].usable_hosts, 62);

        // Cannot split /31 into 4 (/33 invalid)
        let tiny = calculate_cidr([10, 0, 0, 0], 31);
        assert!(split_subnets(&tiny, 4).is_empty());
        assert_eq!(split_subnets(&tiny, 2).len(), 2);

        // Adjacent stepping
        assert_eq!(adjacent_subnet(&base, 1), Some(([192, 168, 11, 0], 24)));
        assert_eq!(adjacent_subnet(&base, -1), Some(([192, 168, 9, 0], 24)));
        let zero = calculate_cidr([0, 0, 0, 0], 24);
        assert_eq!(adjacent_subnet(&zero, -1), None);
    }

    #[test]
    fn port_spec_parser_handles_lists_ranges_and_errors() {
        let p = parse_port_spec("443, 80, 22, 80, 8000-8002", 64).unwrap();
        assert_eq!(p, vec![22, 80, 443, 8000, 8001, 8002]);

        assert!(parse_port_spec("", 64).is_err());
        assert!(parse_port_spec("0", 64).is_err());
        assert!(parse_port_spec("70000", 64).is_err());
        assert!(parse_port_spec("9000-8000", 64).is_err());
        assert!(parse_port_spec("1-100", 32).is_err());
        assert!(parse_port_spec("http", 64).is_err());
    }

    #[test]
    fn latency_statistics_and_jitter_calculation() {
        assert_eq!(compute_latency_stats(&[]), LatencyStats::default());

        let samples = make_sample_trace(
            "https://test/",
            ProbeProto::Https,
            "1.2.3.4",
            200,
            "200 OK",
            &[
                (2, 8, 10, true),
                (2, 18, 20, true),
                (0, 0, 0, false), // 1 timeout out of 5 = 20% loss
                (2, 28, 30, true),
                (2, 98, 100, true),
            ],
        );
        let st = compute_latency_stats(&samples);
        assert_eq!(st.total, 5);
        assert_eq!(st.ok_count, 4);
        assert_eq!(st.loss_pct, 20);
        assert_eq!(st.min_ms, 10);
        assert_eq!(st.max_ms, 100);
        assert_eq!(st.last_ms, 100);
        assert_eq!(st.avg_ms, 40); // (10+20+30+100)/4 = 40
        assert_eq!(st.p95_ms, 100);
        // Consecutive ok deltas: |20-10|=10, |30-20|=10, |100-30|=70 => avg 90/3 = 30
        assert_eq!(st.jitter_ms, 30);
    }

    #[test]
    fn service_reference_lookup_and_filtering() {
        assert_eq!(service_name(443), "HTTPS");
        assert_eq!(service_name(5432), "POSTGRES");
        assert_eq!(service_name(65432), "CUSTOM");

        let ssh = filter_services("ssh", PortCategory::All);
        assert!(ssh.iter().any(|&i| SERVICE_TABLE[i].port == 22));

        let port_match = filter_services("6379", PortCategory::Data);
        assert_eq!(port_match.len(), 1);
        assert_eq!(SERVICE_TABLE[port_match[0]].name, "REDIS");

        let web_only = filter_services("", PortCategory::Web);
        assert!(!web_only.is_empty());
        assert!(web_only.iter().all(|&i| SERVICE_TABLE[i].category == PortCategory::Web));
    }

    #[test]
    fn state_serialization_roundtrip_and_text_editing() {
        let mut st = AppState::new(None);
        st.tab = AppTab::Cidr;
        st.load_cidr_string("172.16.40.1/20");
        st.cidr_split_ways = 8;
        st.focus_field(FocusField::ScanPorts);
        st.backspace();
        st.insert_ascii(b'1');
        let serialized = st.serialize_state();

        let restored = AppState::new(Some(&serialized));
        assert_eq!(restored.tab, AppTab::Cidr);
        assert_eq!(restored.cidr_input, "172.16.40.1/20");
        assert_eq!(restored.cidr_split_ways, 8);
        assert_eq!(restored.cidr_info.as_ref().unwrap().network, [172, 16, 32, 0]);
        assert_eq!(restored.targets.len(), st.targets.len());

        // Corrupted config should fall back gracefully without panicking
        let fallback = AppState::new(Some("GARBAGE\nbad=line\n"));
        assert_eq!(fallback.tab, AppTab::Latency);
        assert!(!fallback.targets.is_empty());
    }

    #[test]
    fn layout_hit_testing_accuracy() {
        // Tab buttons
        for i in 0..4 {
            let r = layout::tab_rect(i);
            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            assert_eq!(
                layout::hit_test(cx, cy, 0, 6, 12, 6, 8, 4, 12),
                Some(layout::HitTarget::Tab(i))
            );
        }
        // Probe Live button on Tab 0
        let pr = layout::PROBE_RUN_BTN;
        assert_eq!(
            layout::hit_test((pr.left + pr.right) / 2, (pr.top + pr.bottom) / 2, 0, 6, 12, 6, 8, 4, 12),
            Some(layout::HitTarget::ProbeRunLive)
        );
        // CIDR prefix increment button on Tab 2
        let ci = layout::CIDR_PREFIX_INC;
        assert_eq!(
            layout::hit_test((ci.left + ci.right) / 2, (ci.top + ci.bottom) / 2, 2, 6, 0, 0, 0, 4, 0),
            Some(layout::HitTarget::CidrPrefixInc)
        );
        // Sidebar row 2
        let sr = layout::sidebar_row_rect(2);
        assert_eq!(
            layout::hit_test((sr.left + sr.right) / 2, (sr.top + sr.bottom) / 2, 1, 6, 0, 0, 6, 0, 0),
            Some(layout::HitTarget::SidebarTarget(2))
        );
        // Verify all window rects fit inside WIDTH x HEIGHT
        assert!(layout::WORKSPACE_RECT.right <= layout::WIDTH as i32);
        assert!(layout::STATUSBAR_RECT.bottom <= layout::HEIGHT as i32);
    }

    #[test]
    fn focus_cycling_target_scroll_and_input_sanitization() {
        let mut st = AppState::new(None);
        st.switch_tab(AppTab::Scanner);
        assert_eq!(st.focus, FocusField::None);
        st.cycle_focus(false);
        assert_eq!(st.focus, FocusField::ScanHost);
        st.cycle_focus(false);
        assert_eq!(st.focus, FocusField::ScanPorts);
        st.cycle_focus(false);
        assert_eq!(st.focus, FocusField::None);
        st.cycle_focus(true);
        assert_eq!(st.focus, FocusField::ScanPorts);

        // Non-ASCII and control bytes are stripped safely
        assert!(st.set_input_value(FocusField::ScanHost, "10.0.2.2\nignored"));
        assert_eq!(st.scan_host, "10.0.2.2");
        assert!(st.clear_focused_input());
        assert_eq!(st.scan_host, "");

        // Adding targets beyond visible rows keeps selection scrolled into view
        let initial_len = st.targets.len();
        st.add_custom_target();
        st.add_custom_target();
        assert_eq!(st.targets.len(), initial_len + 2);
        assert_eq!(st.selected_target, st.targets.len() - 1);
        assert!(st.selected_target < st.sidebar_scroll + layout::SIDEBAR_VISIBLE_ROWS);
        st.select_target(0);
        assert_eq!(st.sidebar_scroll, 0);
    }
}
