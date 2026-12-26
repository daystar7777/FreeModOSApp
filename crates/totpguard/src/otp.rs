//! TotpGuard — RFC 4648 Base32, RFC 4226 HOTP, RFC 6238 TOTP, and `otpauth://` URI engine.
//! 100% pure integer Rust (`no_std + alloc`, zero floats).

use alloc::{format, string::String, vec::Vec};

use crate::crypto::{hmac_sha1, hmac_sha256, zeroize_bytes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashAlgo {
    Sha1,
    Sha256,
}

impl HashAlgo {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sha1 => "SHA1",
            Self::Sha256 => "SHA256",
        }
    }

    pub fn display_str(self) -> &'static str {
        match self {
            Self::Sha1 => "SHA-1",
            Self::Sha256 => "SHA-256",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let up = s.trim().to_ascii_uppercase();
        match up.as_str() {
            "SHA1" | "SHA-1" => Some(Self::Sha1),
            "SHA256" | "SHA-256" => Some(Self::Sha256),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtpType {
    Totp,
    Hotp,
}

impl OtpType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Totp => "totp",
            Self::Hotp => "hotp",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Totp => "TOTP",
            Self::Hotp => "HOTP",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Work,
    Cloud,
    Personal,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Work => "Work",
            Self::Cloud => "Cloud",
            Self::Personal => "Personal",
        }
    }
}

// ============================================================================
// RFC 4648 Base32 Codec
// ============================================================================

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Encode raw bytes to canonical uppercase RFC 4648 Base32.
pub fn base32_encode(input: &[u8], pad: bool) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity((input.len() * 8).div_ceil(5) + 6);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for &b in input {
        buffer = (buffer << 8) | (b as u32);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = ((buffer >> bits) & 0x1F) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    if bits > 0 {
        let idx = ((buffer << (5 - bits)) & 0x1F) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    if pad {
        while out.len() % 8 != 0 {
            out.push('=');
        }
    }
    out
}

/// Decode RFC 4648 Base32 (case-insensitive, ignores spaces/hyphens, allows optional `=`).
pub fn base32_decode(input: &str) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::with_capacity((input.len() * 5) / 8 + 1);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    let mut seen_pad = false;

    for b in input.bytes() {
        match b {
            b' ' | b'-' | b'\t' | b'\r' | b'\n' => continue,
            b'=' => {
                seen_pad = true;
                continue;
            }
            _ => {}
        }
        if seen_pad {
            return Err("Invalid Base32: characters after padding");
        }
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a') as u32,
            b'2'..=b'7' => (b - b'2' + 26) as u32,
            _ => return Err("Invalid Base32 character (expected A-Z, 2-7)"),
        };
        buffer = (buffer << 5) | val;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

// ============================================================================
// RFC 4226 HOTP & RFC 6238 TOTP
// ============================================================================

/// Compute an RFC 4226 HOTP value (6 or 8 digits) using SHA-1 or SHA-256.
pub fn hotp(secret: &[u8], counter: u64, algo: HashAlgo, digits: u8) -> u32 {
    let msg = counter.to_be_bytes();
    let dbc: u32 = match algo {
        HashAlgo::Sha1 => {
            let mut mac = hmac_sha1(secret, &msg);
            let offset = (mac[19] & 0x0F) as usize;
            let code = ((mac[offset] as u32 & 0x7F) << 24)
                | ((mac[offset + 1] as u32) << 16)
                | ((mac[offset + 2] as u32) << 8)
                | (mac[offset + 3] as u32);
            zeroize_bytes(&mut mac);
            code
        }
        HashAlgo::Sha256 => {
            let mut mac = hmac_sha256(secret, &msg);
            let offset = (mac[31] & 0x0F) as usize;
            let code = ((mac[offset] as u32 & 0x7F) << 24)
                | ((mac[offset + 1] as u32) << 16)
                | ((mac[offset + 2] as u32) << 8)
                | (mac[offset + 3] as u32);
            zeroize_bytes(&mut mac);
            code
        }
    };
    let modulus = if digits == 8 { 100_000_000u32 } else { 1_000_000u32 };
    dbc % modulus
}

/// Compute an RFC 6238 TOTP value at `unix_secs` with `period` (30s or 60s).
pub fn totp(secret: &[u8], unix_secs: u64, period: u64, algo: HashAlgo, digits: u8) -> u32 {
    let step = period.max(1);
    let counter = unix_secs / step;
    hotp(secret, counter, algo, digits)
}

/// Seconds remaining in the current TOTP time step (always in `1..=period`).
pub fn totp_remaining_secs(unix_secs: u64, period: u64) -> u64 {
    let step = period.max(1);
    step - (unix_secs % step)
}

/// Format an OTP integer with leading zeros (no spaces, suitable for clipboard).
pub fn format_otp_raw(code: u32, digits: u8) -> String {
    if digits == 8 {
        format!("{:08}", code)
    } else {
        format!("{:06}", code)
    }
}

/// Format an OTP integer with visual grouping (`123 456` or `1234 5678`).
pub fn format_otp_grouped(code: u32, digits: u8) -> String {
    if digits == 8 {
        let s = format!("{:08}", code);
        format!("{} {}", &s[..4], &s[4..])
    } else {
        let s = format!("{:06}", code);
        format!("{} {}", &s[..3], &s[3..])
    }
}

// ============================================================================
// `otpauth://` URI Parser & Generator
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedOtpAuth {
    pub otp_type: OtpType,
    pub issuer: String,
    pub account: String,
    pub secret: Vec<u8>,
    pub algo: HashAlgo,
    pub digits: u8,
    pub period: u64,
    pub counter: u64,
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn percent_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() + 12);
    for &b in input.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'@');
        if unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// Parse a standard `otpauth://totp/...` or `otpauth://hotp/...` provisioning URI.
pub fn parse_otpauth_uri(uri: &str) -> Result<ParsedOtpAuth, &'static str> {
    let trimmed = uri.trim();
    let rest = trimmed
        .strip_prefix("otpauth://")
        .or_else(|| trimmed.strip_prefix("OTPAUTH://"))
        .ok_or("URI must start with otpauth://")?;

    let (kind_str, after_kind) = rest
        .split_once('/')
        .ok_or("Missing label path after otpauth://<type>/")?;

    let otp_type = match kind_str.to_ascii_lowercase().as_str() {
        "totp" => OtpType::Totp,
        "hotp" => OtpType::Hotp,
        _ => return Err("Unsupported OTP type (expected totp or hotp)"),
    };

    let (raw_label, query) = after_kind
        .split_once('?')
        .ok_or("Missing query parameters (?secret=...)")?;

    let decoded_label = percent_decode(raw_label);
    let (mut issuer, account) = if let Some((iss, acc)) = decoded_label.split_once(':') {
        (String::from(iss.trim()), String::from(acc.trim()))
    } else {
        (String::new(), String::from(decoded_label.trim()))
    };

    let mut secret_b32: Option<String> = None;
    let mut algo = HashAlgo::Sha1;
    let mut digits: u8 = 6;
    let mut period: u64 = 30;
    let mut counter: u64 = 0;

    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k.to_ascii_lowercase().as_str() {
            "secret" => {
                secret_b32 = Some(percent_decode(v));
            }
            "issuer" => {
                let dec = percent_decode(v);
                if !dec.trim().is_empty() {
                    issuer = String::from(dec.trim());
                }
            }
            "algorithm" => {
                algo = HashAlgo::parse(&percent_decode(v))
                    .ok_or("Unsupported algorithm (expected SHA1 or SHA256)")?;
            }
            "digits" => {
                let d: u8 = v.parse().map_err(|_| "Invalid digits parameter")?;
                if d != 6 && d != 8 {
                    return Err("Digits must be 6 or 8");
                }
                digits = d;
            }
            "period" => {
                let p: u64 = v.parse().map_err(|_| "Invalid period parameter")?;
                if p == 0 || p > 300 {
                    return Err("Period must be between 1 and 300 seconds");
                }
                period = p;
            }
            "counter" => {
                counter = v.parse().map_err(|_| "Invalid counter parameter")?;
            }
            _ => {}
        }
    }

    let mut sb32 = secret_b32.ok_or("Missing secret parameter in otpauth URI")?;
    let secret = base32_decode(&sb32)?;
    crate::crypto::zeroize_string(&mut sb32);
    if secret.is_empty() {
        return Err("Empty Base32 secret in otpauth URI");
    }

    if issuer.is_empty() {
        issuer = String::from("Imported Account");
    }
    let final_account = if account.is_empty() {
        String::from("user@local")
    } else {
        account
    };

    Ok(ParsedOtpAuth {
        otp_type,
        issuer,
        account: final_account,
        secret,
        algo,
        digits,
        period,
        counter,
    })
}

/// Build a canonical `otpauth://` provisioning URI. Caller should zeroize the returned String after use.
#[cfg(test)]
pub fn build_otpauth_uri(
    otp_type: OtpType,
    issuer: &str,
    account: &str,
    secret: &[u8],
    algo: HashAlgo,
    digits: u8,
    period: u64,
    counter: u64,
) -> String {
    let mut b32 = base32_encode(secret, false);
    let label = if issuer.is_empty() {
        percent_encode(account)
    } else {
        format!("{}:{}", percent_encode(issuer), percent_encode(account))
    };
    let mut uri = format!(
        "otpauth://{}/{}?secret={}",
        otp_type.as_str(),
        label,
        b32
    );
    crate::crypto::zeroize_string(&mut b32);
    if !issuer.is_empty() {
        uri.push_str("&issuer=");
        uri.push_str(&percent_encode(issuer));
    }
    uri.push_str("&algorithm=");
    uri.push_str(algo.as_str());
    uri.push_str(&format!("&digits={}", digits));
    match otp_type {
        OtpType::Totp => uri.push_str(&format!("&period={}", period.max(1))),
        OtpType::Hotp => uri.push_str(&format!("&counter={}", counter)),
    }
    uri
}

/// Build a compact `otpauth://` URI omitting default parameters (`SHA1`, `6`, `30s`) when possible
/// so QR codes stay at compact scannable Versions 2–4.
pub fn build_compact_otpauth_uri(
    otp_type: OtpType,
    issuer: &str,
    account: &str,
    secret: &[u8],
    algo: HashAlgo,
    digits: u8,
    period: u64,
    counter: u64,
) -> String {
    let mut b32 = base32_encode(secret, false);
    let label = if issuer.is_empty() {
        percent_encode(account)
    } else {
        format!("{}:{}", percent_encode(issuer), percent_encode(account))
    };
    let mut uri = format!(
        "otpauth://{}/{}?secret={}",
        otp_type.as_str(),
        label,
        b32
    );
    crate::crypto::zeroize_string(&mut b32);
    if !issuer.is_empty() {
        uri.push_str("&issuer=");
        uri.push_str(&percent_encode(issuer));
    }
    if algo != HashAlgo::Sha1 {
        uri.push_str("&algorithm=");
        uri.push_str(algo.as_str());
    }
    if digits != 6 {
        uri.push_str(&format!("&digits={}", digits));
    }
    match otp_type {
        OtpType::Totp => {
            if period != 30 {
                uri.push_str(&format!("&period={}", period.max(1)));
            }
        }
        OtpType::Hotp => {
            uri.push_str(&format!("&counter={}", counter));
        }
    }
    uri
}
