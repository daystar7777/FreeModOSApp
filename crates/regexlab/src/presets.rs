//! RegexLab — 6 curated developer presets, 4 unit test assertions per preset,
//! ReDoS safety demonstration preset, and interactive Cheat Sheet snippets.

use alloc::{string::String, vec::Vec};

use crate::regex::RegexFlags;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCase {
    pub label: String,
    pub input: String,
    pub expect_match: bool,
}

#[derive(Debug, Clone)]
pub struct PresetDef {
    pub short_name: &'static str,
    pub full_name: &'static str,
    pub pattern: &'static str,
    pub flags: RegexFlags,
    pub replacement: &'static str,
    pub test_text: &'static str,
    pub tests: [(&'static str, &'static str, bool); 4],
}

pub const PRESET_COUNT: usize = 6;

pub fn presets() -> [PresetDef; PRESET_COUNT] {
    [
        // 0. Default Showcase: Server Log & SemVer Extraction
        PresetDef {
            short_name: "Log & SemVer",
            full_name: "Server Log & SemVer Extraction",
            pattern: r"(\d{4}-\d{2}-\d{2})\s+\[(\w+)\]\s+([\w-]+):\s+v(\d+\.\d+\.\d+)",
            flags: RegexFlags {
                global: true,
                ignore_case: false,
                multiline: true,
                dot_all: false,
            },
            replacement: "$3@$4 ($2 on $1)",
            test_text: "2026-12-26 [INFO] kernel-vfs: v2.14.3 mounted /home rw\n\
2026-12-26 [WARN] net-stack: v1.9.0 tls pool warm-up 42ms\n\
# Maintenance heartbeat -- skipped (no semver tag)\n\
2026-12-26 [ERROR] pkg-daemon: v0.8.12 checksum mismatch\n\
2026-12-26 [INFO] auth-svc: v3.0.1 rotated ed25519 key\n\
2026-12-25 [DEBUG] regex-lab: v1.2.4 compiled 14 opcodes\n\
-- end of boot slice (non-matching summary line) --",
            tests: [
                ("Standard INFO release", "2026-12-26 [INFO] api-gw: v4.2.1 ready", true),
                ("Hyphenated ERROR svc", "2026-11-04 [ERROR] db-core: v0.12.9 timeout", true),
                ("Missing v-prefix", "2026-12-26 [INFO] api-gw: release-4", false),
                ("Short year & semver", "26-12-26 [WARN] boot: v1.0", false),
            ],
        },
        // 1. Email Addresses
        PresetDef {
            short_name: "Email",
            full_name: "Email Address Extraction",
            pattern: r"([a-zA-Z0-9._%+-]+)@([a-zA-Z0-9.-]+\.[a-zA-Z]{2,})",
            flags: RegexFlags {
                global: true,
                ignore_case: false,
                multiline: true,
                dot_all: false,
            },
            replacement: "$1 [at] $2",
            test_text: "Lead: alice.kim@freemodos.dev (core maintainer)\n\
Security: sec-ops+alerts@sub.kernel.org\n\
Invalid: local-only@localhost or @missing-user.io\n\
Release Bot: ci_bot99@build-farm.net\n\
Support: help@desk.co.kr",
            tests: [
                ("Dotted local + .dev", "alice.kim@freemodos.dev", true),
                ("Plus-tag + subdomain", "ops+v2@mail.kernel.org", true),
                ("Missing TLD dot", "admin@localhost", false),
                ("Missing local part", "@freemodos.dev", false),
            ],
        },
        // 2. IPv4 & Port
        PresetDef {
            short_name: "IPv4:Port",
            full_name: "IPv4 Socket & Port Parser",
            pattern: r"\b(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}):(\d{2,5})\b",
            flags: RegexFlags {
                global: true,
                ignore_case: false,
                multiline: true,
                dot_all: false,
            },
            replacement: "host=$1 port=$2",
            test_text: "upstream api   10.0.4.12:8080 weight=4\n\
upstream tls   192.168.1.50:443 weight=8\n\
loopback db    127.0.0.1:5432 max_conn=64\n\
gateway-only   10.0.0.1 (no port attached)\n\
metrics scrape 172.16.20.9:9100 interval=15s",
            tests: [
                ("Private LAN HTTPS", "connect 192.168.1.50:443 ok", true),
                ("Loopback Postgres", "127.0.0.1:5432", true),
                ("IPv4 without port", "gateway 10.0.0.1 up", false),
                ("Truncated 3-octet", "10.0.4:8080", false),
            ],
        },
        // 3. ISO Dates
        PresetDef {
            short_name: "ISO Dates",
            full_name: "Strict ISO-8601 Date Validation",
            pattern: r"\b(\d{4})-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])\b",
            flags: RegexFlags {
                global: true,
                ignore_case: false,
                multiline: true,
                dot_all: false,
            },
            replacement: "$3/$2/$1",
            test_text: "Milestone M1: 2026-01-15 kernel boot\n\
Milestone M2: 2026-06-30 uitk semantic bus\n\
Invalid date: 2026-13-40 (month 13 rejected)\n\
Invalid zero: 2026-00-10 (month 00 rejected)\n\
Release GA:   2026-12-26 wave v09 ship",
            tests: [
                ("Valid year-end date", "ship 2026-12-26", true),
                ("Valid leap-month day", "freeze 2026-02-28", true),
                ("Month 13 rejected", "bad 2026-13-05", false),
                ("Day 39 rejected", "bad 2026-04-39", false),
            ],
        },
        // 4. Key=Value Env
        PresetDef {
            short_name: "Key=Val",
            full_name: "DotEnv Key=Value Parser",
            pattern: r"^([A-Z][A-Z0-9_]+)=(.+?)$",
            flags: RegexFlags {
                global: true,
                ignore_case: false,
                multiline: true,
                dot_all: false,
            },
            replacement: "export $1=\"$2\"",
            test_text: "# FreeModOS service runtime configuration\n\
APP_ENV=production\n\
BIND_ADDR=0.0.0.0:8443\n\
LOG_LEVEL=debug\n\
lowercase_ignored=true\n\
MAX_STEPS=50000",
            tests: [
                ("Uppercase ENV pair", "APP_ENV=production", true),
                ("Digits in key", "TLS_V2_PORT=8443", true),
                ("Comment line", "# APP_ENV=staging", false),
                ("Lowercase key", "app_env=dev", false),
            ],
        },
        // 5. Markdown Links
        PresetDef {
            short_name: "MD Links",
            full_name: "Markdown HTTP(S) Link Extractor",
            pattern: r"\[([^\]]+)\]\((https?://[^)\s]+)\)",
            flags: RegexFlags {
                global: true,
                ignore_case: false,
                multiline: true,
                dot_all: false,
            },
            replacement: "$1 <$2>",
            test_text: "Visit [FreeModOS](https://freemodos.dev) for native apps.\n\
Read [UITK Guide](https://docs.freemodos.dev/uitk) and [API](http://api.local/v1).\n\
Relative [Local Spec](./spec.md) is intentionally skipped.\n\
Source at [RegexLab](https://git.freemodos.dev/regexlab).",
            tests: [
                ("HTTPS markdown link", "[Docs](https://freemodos.dev/docs)", true),
                ("HTTP local link", "[API](http://api.local/v1)", true),
                ("Relative path skipped", "[Local](./README.md)", false),
                ("Unclosed bracket", "[Broken(https://a.dev)", false),
            ],
        },
    ]
}

pub fn preset_test_cases(p: &PresetDef) -> Vec<TestCase> {
    p.tests
        .iter()
        .map(|(lbl, inp, exp)| TestCase {
            label: String::from(*lbl),
            input: String::from(*inp),
            expect_match: *exp,
        })
        .collect()
}

/// Pathological ReDoS test pattern and input to demonstrate bounded `MAX_STEPS` guard.
pub const REDOS_PATTERN: &str = "(a+)+b";
pub const REDOS_TEXT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa!\nSafe line: aab matches after guard demo";

#[derive(Debug, Clone, Copy)]
pub struct CheatEntry {
    pub token: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
}

/// 12 interactive cheat-sheet entries (click to append into active regex pattern).
pub const CHEAT_ENTRIES: [CheatEntry; 12] = [
    CheatEntry {
        token: r"\d+",
        title: "Digits",
        detail: "1+ ASCII digits (0-9)",
    },
    CheatEntry {
        token: r"\w+",
        title: "Word",
        detail: "Letters, digits, underscore",
    },
    CheatEntry {
        token: r"\s+",
        title: "Whitespace",
        detail: "Spaces, tabs, newlines",
    },
    CheatEntry {
        token: r"\b",
        title: "Boundary",
        detail: "Word edge assertion",
    },
    CheatEntry {
        token: "[a-z0-9_-]+",
        title: "Char Class",
        detail: "Slug character set",
    },
    CheatEntry {
        token: r"[^,\s]+",
        title: "Negated Set",
        detail: "Any char except , or space",
    },
    CheatEntry {
        token: "(a|b)",
        title: "Group / Alt",
        detail: "Capture group with OR",
    },
    CheatEntry {
        token: "(?:...)",
        title: "Non-Capture",
        detail: "Group without $N slot",
    },
    CheatEntry {
        token: "{2,4}",
        title: "Quantifier",
        detail: "Repeat 2 to 4 times",
    },
    CheatEntry {
        token: ".+?",
        title: "Lazy Match",
        detail: "Shortest 1+ match",
    },
    CheatEntry {
        token: "^...$",
        title: "Line Anchors",
        detail: "Start & end of line (/m)",
    },
    CheatEntry {
        token: "(a+)+b",
        title: "ReDoS Probe",
        detail: "Triggers 50k Step Guard",
    },
];

/// 6 compact quick-insert chips pinned at the bottom of the Groups/Explain inspector.
pub const QUICK_CHIPS: [(&'static str, &'static str); 6] = [
    (r"\d+", "Insert \\d+ (digits)"),
    (r"\w+", "Insert \\w+ (word)"),
    (r"\s+", "Insert \\s+ (space)"),
    ("[a-z]+", "Insert [a-z]+ (class)"),
    ("*?", "Insert *? (lazy)"),
    (r"\b", "Insert \\b (boundary)"),
];
