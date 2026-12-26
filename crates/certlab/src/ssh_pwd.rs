//! OpenSSH public key parser & fingerprint calculator (`SHA256:<base64>` and `MD5:<colon-hex>`)
//! plus pure-integer Password Entropy & Strength Auditor (strictly zero-leak).
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec, vec::Vec};

use crate::crypto::{
    base64_decode, base64_encode, base64_encode_nopad, md5, sha256, to_hex_colon_lower,
};
use crate::x509::integer_bit_len;

// ============================================================================
// OpenSSH Public Key Parser & Fingerprint Calculator
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshKeyInfo {
    pub key_type: String,
    pub inner_type: String,
    pub key_bits: u32,
    pub comment: String,
    pub sha256_fp: String, // "SHA256:<base64-no-pad>"
    pub md5_fp: String,    // "MD5:xx:xx:..."
    pub wire_len: usize,
    pub grade: &'static str,
    pub notes: String,
}

fn read_ssh_string<'a>(buf: &'a [u8], pos: &mut usize) -> Result<&'a [u8], String> {
    if *pos + 4 > buf.len() {
        return Err(String::from("Truncated OpenSSH string length"));
    }
    let len = u32::from_be_bytes([buf[*pos], buf[*pos + 1], buf[*pos + 2], buf[*pos + 3]]) as usize;
    *pos += 4;
    if *pos + len > buf.len() {
        return Err(String::from("Truncated OpenSSH string payload"));
    }
    let slice = &buf[*pos..*pos + len];
    *pos += len;
    Ok(slice)
}

fn push_ssh_string(out: &mut Vec<u8>, data: &[u8]) {
    let len = data.len() as u32;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(data);
}

/// Parse an OpenSSH public key line (`<type> <base64-blob> [comment]`) and compute authentic
/// `SHA256:<base64>` and `MD5:<colon-hex>` fingerprints matching `ssh-keygen -lf`.
pub fn parse_openssh_pubkey(line: &str) -> Result<SshKeyInfo, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err(String::from("Empty SSH public key input"));
    }
    let mut parts = trimmed.split_whitespace();
    let key_type = parts
        .next()
        .ok_or_else(|| String::from("Missing SSH key type"))?;
    let b64_blob = parts
        .next()
        .ok_or_else(|| String::from("Missing SSH key Base64 blob"))?;
    let comment_parts: Vec<&str> = parts.collect();
    let comment = if comment_parts.is_empty() {
        String::from("(no comment)")
    } else {
        comment_parts.join(" ")
    };

    let wire = base64_decode(b64_blob)?;
    if wire.len() < 8 {
        return Err(String::from("OpenSSH wire key blob too short"));
    }

    let mut pos = 0usize;
    let inner_bytes = read_ssh_string(&wire, &mut pos)?;
    let inner_type = core::str::from_utf8(inner_bytes)
        .map_err(|_| String::from("Invalid UTF-8 inner SSH key type"))?;

    if inner_type != key_type {
        return Err(format!(
            "Key type mismatch: header '{}' vs wire '{}'",
            key_type, inner_type
        ));
    }

    let (key_bits, grade, notes) = match key_type {
        "ssh-ed25519" => {
            let pk = read_ssh_string(&wire, &mut pos)?;
            if pk.len() != 32 {
                return Err(format!("Expected 32-byte Ed25519 key, got {} bytes", pk.len()));
            }
            (
                256u32,
                "STRONG",
                String::from("Modern Curve25519 EdDSA key; recommended default."),
            )
        }
        "ssh-rsa" => {
            let _e = read_ssh_string(&wire, &mut pos)?;
            let n = read_ssh_string(&wire, &mut pos)?;
            let bits = integer_bit_len(n);
            let (grade, note) = if bits >= 3072 {
                ("STRONG", "RSA >= 3072-bit meets modern compliance.")
            } else if bits >= 2048 {
                ("MODERATE", "RSA-2048 acceptable; prefer Ed25519 or RSA-4096.")
            } else {
                ("WEAK", "RSA < 2048-bit is deprecated and unsafe!")
            };
            (bits, grade, String::from(note))
        }
        "ecdsa-sha2-nistp256" => {
            let _curve = read_ssh_string(&wire, &mut pos)?;
            let _q = read_ssh_string(&wire, &mut pos)?;
            (256u32, "STRONG", String::from("NIST P-256 ECDSA SSH key."))
        }
        "ecdsa-sha2-nistp384" => {
            let _curve = read_ssh_string(&wire, &mut pos)?;
            let _q = read_ssh_string(&wire, &mut pos)?;
            (384u32, "STRONG", String::from("NIST P-384 ECDSA SSH key."))
        }
        "ecdsa-sha2-nistp521" => {
            let _curve = read_ssh_string(&wire, &mut pos)?;
            let _q = read_ssh_string(&wire, &mut pos)?;
            (521u32, "STRONG", String::from("NIST P-521 ECDSA SSH key."))
        }
        "sk-ssh-ed25519@openssh.com" => {
            let _pk = read_ssh_string(&wire, &mut pos)?;
            let _app = read_ssh_string(&wire, &mut pos)?;
            (
                256u32,
                "STRONG",
                String::from("FIDO2 hardware-backed Ed25519 security key."),
            )
        }
        other => {
            return Err(format!("Unsupported OpenSSH key algorithm: {other}"));
        }
    };

    let digest_sha256 = sha256(&wire);
    let sha256_fp = format!("SHA256:{}", base64_encode_nopad(&digest_sha256));
    let digest_md5 = md5(&wire);
    let md5_fp = format!("MD5:{}", to_hex_colon_lower(&digest_md5));

    Ok(SshKeyInfo {
        key_type: String::from(key_type),
        inner_type: String::from(inner_type),
        key_bits,
        comment,
        sha256_fp,
        md5_fp,
        wire_len: wire.len(),
        grade,
        notes,
    })
}

/// Generate a deterministic, RFC-valid OpenSSH `ssh-ed25519` public key from a seed & comment.
pub fn generate_demo_ed25519_pubkey(seed: u32, comment: &str) -> String {
    let seed_msg = format!("certlab-ed25519-demo-seed-{seed}");
    let pk32 = sha256(seed_msg.as_bytes());
    let mut wire = Vec::with_capacity(51);
    push_ssh_string(&mut wire, b"ssh-ed25519");
    push_ssh_string(&mut wire, &pk32);
    format!("ssh-ed25519 {} {}", base64_encode(&wire), comment)
}

/// Generate a deterministic, RFC-valid OpenSSH `ssh-rsa` 2048-bit public key for inspection.
pub fn generate_demo_rsa2048_pubkey(seed: u32, comment: &str) -> String {
    let mut modulus = [0u8; 257]; // leading 0x00 positive mpint sign byte + 256-byte modulus
    modulus[0] = 0x00;
    for i in 0..8 {
        let msg = format!("certlab-rsa2048-seed-{seed}-blk-{i}");
        let h = sha256(msg.as_bytes());
        modulus[1 + i * 32..1 + (i + 1) * 32].copy_from_slice(&h);
    }
    modulus[1] |= 0xC0; // Full 2048 bits
    modulus[256] |= 0x01; // Odd
    let mut wire = Vec::with_capacity(280);
    push_ssh_string(&mut wire, b"ssh-rsa");
    push_ssh_string(&mut wire, &[0x01, 0x00, 0x01]); // e = 65537
    push_ssh_string(&mut wire, &modulus);
    format!("ssh-rsa {} {}", base64_encode(&wire), comment)
}

#[derive(Debug, Clone)]
pub struct SampleSshPreset {
    pub label: &'static str,
    pub badge: &'static str,
    pub pubkey_line: String,
}

pub fn builtin_sample_ssh_keys() -> Vec<SampleSshPreset> {
    vec![
        SampleSshPreset {
            label: "ops@freemodos-prod",
            badge: "ED25519",
            pubkey_line: generate_demo_ed25519_pubkey(1, "ops@freemodos-prod"),
        },
        SampleSshPreset {
            label: "deploy@legacy-rsa",
            badge: "RSA2048",
            pubkey_line: generate_demo_rsa2048_pubkey(2, "deploy@legacy-rsa"),
        },
    ]
}

// ============================================================================
// Pure-Integer Password Entropy & Strength Auditor (ZERO FLOATS, ZERO LEAKS)
// ============================================================================

/// Pure-integer fixed-point `floor(log2(n) * 1000)` using Q16.16 squaring (ZERO floats).
/// Accurate to +/- 0.001 bits for all `n >= 1`.
pub fn log2_x1000(n: u32) -> u32 {
    if n <= 1 {
        return 0;
    }
    let k = 31 - n.leading_zeros();
    // Normalize n into Q16.16 in range [65536, 131072) representing [1.0, 2.0)
    let mut m: u64 = ((n as u64) << 16) >> k;
    let mut frac: u32 = 0;
    for bit in (0..12).rev() {
        m = (m * m) >> 16;
        if m >= 131_072 {
            frac |= 1 << bit;
            m >>= 1;
        }
    }
    k * 1000 + (frac * 1000 + 2048) / 4096
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordTier {
    Empty,
    Critical,
    Weak,
    Fair,
    Strong,
    Excellent,
}

impl PasswordTier {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Empty => "EMPTY",
            Self::Critical => "CRITICAL",
            Self::Weak => "WEAK",
            Self::Fair => "FAIR",
            Self::Strong => "STRONG",
            Self::Excellent => "EXCELLENT",
        }
    }

    pub const fn crack_resistance(self) -> &'static str {
        match self {
            Self::Empty => "-",
            Self::Critical => "Instant (< 1 sec)",
            Self::Weak => "Seconds to Minutes",
            Self::Fair => "Hours to Days",
            Self::Strong => "Years to Centuries",
            Self::Excellent => "Millennia+ (Offline Safe)",
        }
    }

    pub const fn score_pct(self) -> u32 {
        match self {
            Self::Empty => 0,
            Self::Critical => 15,
            Self::Weak => 35,
            Self::Fair => 60,
            Self::Strong => 85,
            Self::Excellent => 100,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditCheckItem {
    pub passed: bool,
    pub label: &'static str,
    pub advice: &'static str,
}

/// Strictly redacted password audit report — NEVER stores or embeds the password string!
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordAudit {
    pub length: usize,
    pub unique_chars: usize,
    pub pool_size: u32,
    pub raw_entropy_tenths: u32,
    pub effective_entropy_tenths: u32,
    pub effective_entropy_bits: u32,
    pub penalty_bits: u32,
    pub tier: PasswordTier,
    pub has_lower: bool,
    pub has_upper: bool,
    pub has_digit: bool,
    pub has_symbol: bool,
    pub has_unicode: bool,
    pub has_common_pattern: bool,
    pub has_repeat_or_seq: bool,
    pub checks: Vec<AuditCheckItem>,
}

const COMMON_SUBSTRINGS: &[&str] = &[
    "password", "passwd", "admin", "qwerty", "letmein", "welcome", "123456", "12345",
    "000000", "abcdef", "root", "freemod", "secret", "iloveyou", "monkey", "dragon",
];

fn has_repeated_or_sequential_run(pwd: &str) -> bool {
    let chars: Vec<u32> = pwd.chars().map(|c| c as u32).collect();
    if chars.len() < 3 {
        return false;
    }
    for i in 0..chars.len() - 2 {
        let (a, b, c) = (chars[i], chars[i + 1], chars[i + 2]);
        // 3 identical chars in a row (e.g. "aaa", "111")
        if a == b && b == c {
            return true;
        }
        // 3 consecutive ascending or descending ASCII chars (e.g. "abc", "123", "987")
        if a < 128 && b < 128 && c < 128 {
            let la = (a as u8).to_ascii_lowercase() as i32;
            let lb = (b as u8).to_ascii_lowercase() as i32;
            let lc = (c as u8).to_ascii_lowercase() as i32;
            if (lb - la == 1 && lc - lb == 1) || (la - lb == 1 && lb - lc == 1) {
                return true;
            }
        }
    }
    false
}

/// Perform pure-integer entropy and weakness analysis on `pwd` without storing `pwd`.
pub fn audit_password(pwd: &str) -> PasswordAudit {
    let length = pwd.chars().count();
    let mut has_lower = false;
    let mut has_upper = false;
    let mut has_digit = false;
    let mut has_symbol = false;
    let mut has_unicode = false;
    let mut uniq: Vec<char> = Vec::new();

    for ch in pwd.chars() {
        if !uniq.contains(&ch) {
            uniq.push(ch);
        }
        if ch.is_ascii_lowercase() {
            has_lower = true;
        } else if ch.is_ascii_uppercase() {
            has_upper = true;
        } else if ch.is_ascii_digit() {
            has_digit = true;
        } else if ch.is_ascii() {
            has_symbol = true;
        } else {
            has_unicode = true;
        }
    }

    let mut pool_size: u32 = 0;
    if has_lower {
        pool_size += 26;
    }
    if has_upper {
        pool_size += 26;
    }
    if has_digit {
        pool_size += 10;
    }
    if has_symbol {
        pool_size += 33;
    }
    if has_unicode {
        pool_size += 64;
    }

    let lower_pwd = pwd.to_ascii_lowercase();
    let has_common_pattern = length > 0
        && COMMON_SUBSTRINGS
            .iter()
            .any(|pat| lower_pwd.contains(pat));
    let has_repeat_or_seq = has_repeated_or_sequential_run(pwd);

    let per_char_x1000 = log2_x1000(pool_size);
    let raw_milli = (length as u32).saturating_mul(per_char_x1000);
    let raw_entropy_tenths = (raw_milli + 50) / 100;

    // Penalize predictable structure cleanly in integer bits
    let mut penalty_bits: u32 = 0;
    if has_common_pattern {
        penalty_bits += 22;
    }
    if has_repeat_or_seq {
        penalty_bits += 10;
    }
    if length >= 6 && uniq.len() * 2 < length {
        penalty_bits += 12;
    }

    let eff_tenths = raw_entropy_tenths.saturating_sub(penalty_bits * 10);
    let eff_bits = eff_tenths / 10;

    let tier = if length == 0 {
        PasswordTier::Empty
    } else if eff_bits < 28 {
        PasswordTier::Critical
    } else if eff_bits < 45 {
        PasswordTier::Weak
    } else if eff_bits < 65 {
        PasswordTier::Fair
    } else if eff_bits < 85 {
        PasswordTier::Strong
    } else {
        PasswordTier::Excellent
    };

    let checks = vec![
        AuditCheckItem {
            passed: length >= 12,
            label: "Length >= 12 chars",
            advice: "Use at least 12-16 characters to resist offline GPU cracking.",
        },
        AuditCheckItem {
            passed: has_lower && has_upper,
            label: "Upper + Lowercase",
            advice: "Mix uppercase and lowercase letters to double the alphabetic pool.",
        },
        AuditCheckItem {
            passed: has_digit,
            label: "Digits (0-9)",
            advice: "Include non-sequential numbers for extra pool size.",
        },
        AuditCheckItem {
            passed: has_symbol || has_unicode,
            label: "Symbols (!@#$...)",
            advice: "Add punctuation or symbols (+33 character pool).",
        },
        AuditCheckItem {
            passed: length > 0 && !has_common_pattern,
            label: "No common dictionary words",
            advice: "Avoid predictable words like password, admin, qwerty, or 123456.",
        },
        AuditCheckItem {
            passed: length > 0 && !has_repeat_or_seq,
            label: "No repeated/sequential runs",
            advice: "Avoid repeated characters (aaa) or keyboard/numeric runs (123, abc).",
        },
    ];

    PasswordAudit {
        length,
        unique_chars: uniq.len(),
        pool_size,
        raw_entropy_tenths,
        effective_entropy_tenths: eff_tenths,
        effective_entropy_bits: eff_bits,
        penalty_bits,
        tier,
        has_lower,
        has_upper,
        has_digit,
        has_symbol,
        has_unicode,
        has_common_pattern,
        has_repeat_or_seq,
        checks,
    }
}

/// Generate a masked high-entropy deterministic demo passphrase in memory (never displayed!).
pub fn generate_strong_demo_password(seed: u32) -> String {
    const ALPHA: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_+=";
    let h = sha256(format!("certlab-pwd-gen-seed-{seed}").as_bytes());
    let mut out = String::with_capacity(20);
    // Guarantee all 4 classes while keeping high entropy
    out.push((b'A' + (h[0] % 24)) as char);
    out.push((b'a' + (h[1] % 24)) as char);
    out.push((b'2' + (h[2] % 8)) as char);
    out.push(b"!@#$%^&*"[(h[3] % 8) as usize] as char);
    for &b in &h[4..20] {
        out.push(ALPHA[(b as usize) % ALPHA.len()] as char);
    }
    out
}
