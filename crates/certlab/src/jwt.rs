//! Pure-integer RFC 7519 JWT decoder, JSON pretty-printer, `alg:none` security analyzer,
//! and RFC 2104 HMAC-SHA256 (`HS256`) signature verifier.
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec, vec::Vec};

use crate::crypto::{base64url_decode, base64url_encode, ct_eq, format_unix_utc, hmac_sha256};
use crate::x509::AUDIT_REF_UNIX;

/// Demo verification secret used solely to sign and verify the preloaded HS256 demo tokens.
/// Never exposed in semantic tree, status bar, UI plaintext, or exported reports!
pub const DEMO_HS256_SECRET: &str = "freemodos-certlab-demo-hs256-key";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JwtSigStatus {
    ValidHs256,
    InvalidSignature,
    InsecureAlgNone,
    MissingSecret,
    UnsupportedAlg,
    Malformed,
}

impl JwtSigStatus {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::ValidHs256 => "VALID HS256",
            Self::InvalidSignature => "INVALID SIG",
            Self::InsecureAlgNone => "ALERT: alg:none",
            Self::MissingSecret => "NO SECRET",
            Self::UnsupportedAlg => "UNVERIFIED ALG",
            Self::Malformed => "MALFORMED",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JwtReport {
    pub valid_format: bool,
    pub error: Option<String>,
    pub raw_header_b64: String,
    pub raw_payload_b64: String,
    pub raw_sig_b64: String,
    pub header_json_pretty: String,
    pub payload_json_pretty: String,
    pub alg: String,
    pub typ: String,
    pub kid: String,
    pub iss: String,
    pub sub: String,
    pub aud: String,
    pub role: String,
    pub scope: String,
    pub iat: Option<i64>,
    pub exp: Option<i64>,
    pub iat_utc: String,
    pub exp_utc: String,
    pub is_expired: bool,
    pub alg_none_vuln: bool,
    pub sig_status: JwtSigStatus,
    pub warnings: Vec<String>,
    pub header_bytes: usize,
    pub payload_bytes: usize,
    pub sig_bytes: usize,
}

impl Default for JwtReport {
    fn default() -> Self {
        Self {
            valid_format: false,
            error: Some(String::from("No JWT loaded")),
            raw_header_b64: String::new(),
            raw_payload_b64: String::new(),
            raw_sig_b64: String::new(),
            header_json_pretty: String::new(),
            payload_json_pretty: String::new(),
            alg: String::new(),
            typ: String::new(),
            kid: String::new(),
            iss: String::new(),
            sub: String::new(),
            aud: String::new(),
            role: String::new(),
            scope: String::new(),
            iat: None,
            exp: None,
            iat_utc: String::from("-"),
            exp_utc: String::from("-"),
            is_expired: false,
            alg_none_vuln: false,
            sig_status: JwtSigStatus::Malformed,
            warnings: Vec::new(),
            header_bytes: 0,
            payload_bytes: 0,
            sig_bytes: 0,
        }
    }
}

/// Sign raw JSON header and payload with HMAC-SHA256 (`HS256`) into compact JWS format.
pub fn sign_hs256_jwt(header_json: &str, payload_json: &str, secret: &[u8]) -> String {
    let h = base64url_encode(header_json.as_bytes());
    let p = base64url_encode(payload_json.as_bytes());
    let signing_input = format!("{h}.{p}");
    let mac = hmac_sha256(secret, signing_input.as_bytes());
    let s = base64url_encode(&mac);
    format!("{signing_input}.{s}")
}

/// Re-sign an existing decoded JWT's payload with HS256 using `secret`.
pub fn resign_jwt_hs256(token: &str, secret: &[u8]) -> Result<String, String> {
    let parts: Vec<&str> = token.trim().split('.').collect();
    if parts.len() != 3 {
        return Err(String::from("JWT must have 3 dot-separated segments"));
    }
    let payload_bytes = base64url_decode(parts[1])?;
    let payload_str =
        core::str::from_utf8(&payload_bytes).map_err(|_| String::from("Payload is not UTF-8"))?;
    let header_json = r#"{"alg":"HS256","typ":"JWT","kid":"fmos-resigned"}"#;
    Ok(sign_hs256_jwt(header_json, payload_str, secret))
}

/// Lightweight, panic-free JSON pretty-printer (2-space indentation, pure `no_std`).
pub fn pretty_print_json(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 64);
    let mut indent: usize = 0;
    let mut in_str = false;
    let mut escape = false;
    for ch in input.chars() {
        if in_str {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_str = true;
                out.push('"');
            }
            '{' | '[' => {
                out.push(ch);
                indent = indent.saturating_add(1).min(8);
                out.push('\n');
                for _ in 0..indent * 2 {
                    out.push(' ');
                }
            }
            '}' | ']' => {
                indent = indent.saturating_sub(1);
                out.push('\n');
                for _ in 0..indent * 2 {
                    out.push(' ');
                }
                out.push(ch);
            }
            ',' => {
                out.push(',');
                out.push('\n');
                for _ in 0..indent * 2 {
                    out.push(' ');
                }
            }
            ':' => {
                out.push_str(": ");
            }
            ' ' | '\n' | '\r' | '\t' => {}
            other => out.push(other),
        }
    }
    out
}

/// Extract a top-level string or primitive value for `key` from a JSON object string.
pub fn json_extract_field(json: &str, target_key: &str) -> Option<String> {
    let bytes = json.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    let mut depth: i32 = 0;

    let skip_ws = |idx: &mut usize| {
        while *idx < n && matches!(bytes[*idx], b' ' | b'\n' | b'\r' | b'\t') {
            *idx += 1;
        }
    };

    let parse_str = |idx: &mut usize| -> Option<String> {
        if *idx >= n || bytes[*idx] != b'"' {
            return None;
        }
        *idx += 1;
        let mut s = String::new();
        while *idx < n {
            let b = bytes[*idx];
            *idx += 1;
            if b == b'\\' && *idx < n {
                let esc = bytes[*idx];
                *idx += 1;
                match esc {
                    b'"' => s.push('"'),
                    b'\\' => s.push('\\'),
                    b'/' => s.push('/'),
                    b'n' => s.push('\n'),
                    b'r' => s.push('\r'),
                    b't' => s.push('\t'),
                    other => s.push(other as char),
                }
            } else if b == b'"' {
                return Some(s);
            } else {
                s.push(b as char);
            }
        }
        None
    };

    while i < n {
        skip_ws(&mut i);
        if i >= n {
            break;
        }
        match bytes[i] {
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                i += 1;
            }
            b'[' => {
                depth += 1;
                i += 1;
            }
            b']' => {
                depth -= 1;
                i += 1;
            }
            b'"' if depth == 1 => {
                let key = parse_str(&mut i)?;
                skip_ws(&mut i);
                if i < n && bytes[i] == b':' {
                    i += 1;
                    skip_ws(&mut i);
                    if i >= n {
                        return None;
                    }
                    let val = if bytes[i] == b'"' {
                        parse_str(&mut i)?
                    } else if bytes[i] == b'[' || bytes[i] == b'{' {
                        let start = i;
                        let mut sub_depth = 0i32;
                        let mut in_s = false;
                        let mut esc = false;
                        while i < n {
                            let c = bytes[i];
                            i += 1;
                            if in_s {
                                if esc {
                                    esc = false;
                                } else if c == b'\\' {
                                    esc = true;
                                } else if c == b'"' {
                                    in_s = false;
                                }
                            } else {
                                match c {
                                    b'"' => in_s = true,
                                    b'{' | b'[' => sub_depth += 1,
                                    b'}' | b']' => {
                                        sub_depth -= 1;
                                        if sub_depth == 0 {
                                            break;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        String::from(core::str::from_utf8(&bytes[start..i]).unwrap_or(""))
                    } else {
                        let start = i;
                        while i < n
                            && !matches!(bytes[i], b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t')
                        {
                            i += 1;
                        }
                        String::from(core::str::from_utf8(&bytes[start..i]).unwrap_or(""))
                    };
                    if key == target_key {
                        return Some(val);
                    }
                }
            }
            b'"' => {
                let _ = parse_str(&mut i);
            }
            _ => {
                i += 1;
            }
        }
    }
    None
}

/// Decode a JWT token and verify its HS256 signature against `secret` (never echoed!).
pub fn inspect_jwt(token: &str, secret: &[u8]) -> JwtReport {
    let mut rep = JwtReport::default();
    let trimmed = token.trim();
    if trimmed.is_empty() {
        rep.error = Some(String::from("Empty JWT string"));
        return rep;
    }
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() != 3 {
        rep.error = Some(format!(
            "Invalid JWT structure: expected 3 segments, got {}",
            parts.len()
        ));
        return rep;
    }

    rep.raw_header_b64 = String::from(parts[0]);
    rep.raw_payload_b64 = String::from(parts[1]);
    rep.raw_sig_b64 = String::from(parts[2]);

    let header_bytes = match base64url_decode(parts[0]) {
        Ok(b) => b,
        Err(e) => {
            rep.error = Some(format!("Header Base64url error: {e}"));
            return rep;
        }
    };
    let payload_bytes = match base64url_decode(parts[1]) {
        Ok(b) => b,
        Err(e) => {
            rep.error = Some(format!("Payload Base64url error: {e}"));
            return rep;
        }
    };
    let sig_bytes = if parts[2].is_empty() {
        Vec::new()
    } else {
        match base64url_decode(parts[2]) {
            Ok(b) => b,
            Err(e) => {
                rep.error = Some(format!("Signature Base64url error: {e}"));
                return rep;
            }
        }
    };

    let header_str = match core::str::from_utf8(&header_bytes) {
        Ok(s) => s,
        Err(_) => {
            rep.error = Some(String::from("Header is not valid UTF-8 JSON"));
            return rep;
        }
    };
    let payload_str = match core::str::from_utf8(&payload_bytes) {
        Ok(s) => s,
        Err(_) => {
            rep.error = Some(String::from("Payload is not valid UTF-8 JSON"));
            return rep;
        }
    };

    rep.valid_format = true;
    rep.error = None;
    rep.header_bytes = header_bytes.len();
    rep.payload_bytes = payload_bytes.len();
    rep.sig_bytes = sig_bytes.len();
    rep.header_json_pretty = pretty_print_json(header_str);
    rep.payload_json_pretty = pretty_print_json(payload_str);

    rep.alg = json_extract_field(header_str, "alg").unwrap_or_else(|| String::from("(missing)"));
    rep.typ = json_extract_field(header_str, "typ").unwrap_or_else(|| String::from("-"));
    rep.kid = json_extract_field(header_str, "kid").unwrap_or_else(|| String::from("-"));

    rep.iss = json_extract_field(payload_str, "iss").unwrap_or_else(|| String::from("-"));
    rep.sub = json_extract_field(payload_str, "sub").unwrap_or_else(|| String::from("-"));
    rep.aud = json_extract_field(payload_str, "aud").unwrap_or_else(|| String::from("-"));
    rep.role = json_extract_field(payload_str, "role").unwrap_or_else(|| String::from("-"));
    rep.scope = json_extract_field(payload_str, "scope").unwrap_or_else(|| String::from("-"));

    rep.iat = json_extract_field(payload_str, "iat").and_then(|v| v.parse::<i64>().ok());
    rep.exp = json_extract_field(payload_str, "exp").and_then(|v| v.parse::<i64>().ok());
    rep.iat_utc = rep
        .iat
        .map(format_unix_utc)
        .unwrap_or_else(|| String::from("-"));
    rep.exp_utc = rep
        .exp
        .map(format_unix_utc)
        .unwrap_or_else(|| String::from("-"));

    if let Some(exp) = rep.exp {
        if AUDIT_REF_UNIX > exp {
            rep.is_expired = true;
            rep.warnings.push(format!(
                "WARN: Token expired at {} (audit ref 2026-12-26)",
                rep.exp_utc
            ));
        }
    } else {
        rep.warnings
            .push(String::from("WARN: Missing 'exp' claim (non-expiring token)"));
    }

    let alg_lower = rep.alg.to_ascii_lowercase();
    if alg_lower == "none" {
        rep.alg_none_vuln = true;
        rep.sig_status = JwtSigStatus::InsecureAlgNone;
        rep.warnings.push(String::from(
            "CRITICAL: alg=none unsigned token bypass vulnerability! Reject immediately.",
        ));
    } else if rep.alg == "HS256" {
        if secret.is_empty() {
            rep.sig_status = JwtSigStatus::MissingSecret;
            rep.warnings.push(String::from(
                "INFO: Enter HMAC secret (masked) to verify HS256 signature.",
            ));
        } else {
            let signing_input = format!("{}.{}", parts[0], parts[1]);
            let expected = hmac_sha256(secret, signing_input.as_bytes());
            if ct_eq(&expected, &sig_bytes) {
                rep.sig_status = JwtSigStatus::ValidHs256;
            } else {
                rep.sig_status = JwtSigStatus::InvalidSignature;
                rep.warnings.push(String::from(
                    "CRITICAL: HS256 HMAC signature mismatch (tampered payload or wrong secret).",
                ));
            }
        }
    } else {
        rep.sig_status = JwtSigStatus::UnsupportedAlg;
        rep.warnings.push(format!(
            "INFO: Local verifier supports HS256; '{}' decoded read-only.",
            rep.alg
        ));
    }

    if rep.warnings.is_empty() {
        rep.warnings.push(String::from(
            "PASS: HS256 signature authentic, active expiry, no structural flaws.",
        ));
    }

    rep
}

#[derive(Debug, Clone)]
pub struct SampleJwtPreset {
    pub title: &'static str,
    pub badge: &'static str,
    pub token: String,
}

/// Build the 3 preloaded sample JWTs (`Valid Admin HS256`, `Expired Session`, `Insecure alg:none`).
pub fn builtin_sample_jwts() -> Vec<SampleJwtPreset> {
    let valid_token = sign_hs256_jwt(
        r#"{"alg":"HS256","typ":"JWT","kid":"fmos-auth-k1"}"#,
        r#"{"iss":"auth.freemodos.com","sub":"usr_admin_01","aud":"certlab-api","role":"security_admin","scope":"certs:read audit:write","iat":1798200000,"exp":1830000000}"#,
        DEMO_HS256_SECRET.as_bytes(),
    );

    let expired_token = sign_hs256_jwt(
        r#"{"alg":"HS256","typ":"JWT","kid":"fmos-legacy-k0"}"#,
        r#"{"iss":"auth.freemodos.com","sub":"svc_ci_runner","aud":"deploy-hook","role":"ci_deployer","scope":"builds:trigger","iat":1704067200,"exp":1704153600}"#,
        DEMO_HS256_SECRET.as_bytes(),
    );

    let none_header = base64url_encode(br#"{"alg":"none","typ":"JWT"}"#);
    let none_payload = base64url_encode(
        br#"{"iss":"untrusted-proxy","sub":"attacker_elevated","aud":"certlab-api","role":"superadmin","scope":"*","iat":1798200000,"exp":1893456000}"#,
    );
    let alg_none_token = format!("{none_header}.{none_payload}.");

    vec![
        SampleJwtPreset {
            title: "Valid Admin HS256",
            badge: "OK",
            token: valid_token,
        },
        SampleJwtPreset {
            title: "Expired Session",
            badge: "EXP",
            token: expired_token,
        },
        SampleJwtPreset {
            title: "Insecure alg:none",
            badge: "NONE",
            token: alg_none_token,
        },
    ]
}
