//! Pure `no_std + alloc` JWT decoder and Unix / ISO-8601 / RFC 2822 timestamp converter.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::crypto::{base64_decode, bytes_to_hex};
use crate::json::{format_json, parse_json, JsonValue};

// ---------------------------------------------------------------------------
// Exact Integer Gregorian Calendar (Howard Hinnant's algorithm)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CivilDateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap_year(year) { 29 } else { 28 },
        _ => 30,
    }
}

/// Days since 1970-01-01 (can be negative for pre-1970 dates).
pub fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let y = (year as i64) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + (doe as i64) - 719468
}

/// Civil date from days since 1970-01-01.
pub fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u8, d as u8)
}

pub fn civil_to_unix(dt: CivilDateTime) -> i64 {
    let days = days_from_civil(dt.year, dt.month, dt.day);
    days * 86400 + (dt.hour as i64) * 3600 + (dt.minute as i64) * 60 + (dt.second as i64)
}

pub fn unix_to_civil(epoch_secs: i64) -> CivilDateTime {
    let days = epoch_secs.div_euclid(86400);
    let rem = epoch_secs.rem_euclid(86400) as u32;
    let (year, month, day) = civil_from_days(days);
    let hour = (rem / 3600) as u8;
    let minute = ((rem % 3600) / 60) as u8;
    let second = (rem % 60) as u8;
    CivilDateTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    }
}

/// 0 = Sunday .. 6 = Saturday. 1970-01-01 was Thursday (4).
pub fn weekday_index(days_since_epoch: i64) -> usize {
    (days_since_epoch + 4).rem_euclid(7) as usize
}

pub fn day_of_year(year: i32, month: u8, day: u8) -> u16 {
    let mut total = day as u16;
    for m in 1..month {
        total += days_in_month(year, m) as u16;
    }
    total
}

const WEEKDAY_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const WEEKDAY_FULL: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTH_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn format_iso8601(dt: CivilDateTime) -> String {
    if dt.year < 0 {
        format!(
            "-{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            dt.year.unsigned_abs(),
            dt.month,
            dt.day,
            dt.hour,
            dt.minute,
            dt.second
        )
    } else {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
        )
    }
}

pub fn format_rfc2822(dt: CivilDateTime) -> String {
    let days = days_from_civil(dt.year, dt.month, dt.day);
    let wd = WEEKDAY_SHORT[weekday_index(days)];
    let mon = MONTH_SHORT[(dt.month.saturating_sub(1) as usize).min(11)];
    format!(
        "{wd}, {:02} {mon} {:04} {:02}:{:02}:{:02} +0000",
        dt.day, dt.year, dt.hour, dt.minute, dt.second
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeReport {
    pub detected_kind: &'static str,
    pub unix_secs: i64,
    pub unix_ms: i64,
    pub iso8601: String,
    pub rfc2822: String,
    pub unix_hex: String,
    pub filetime: String,
    pub calendar_detail: String,
    pub relative_detail: String,
}

fn parse_u32_digits(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u32>().ok()
}

/// Parses ISO-8601 (`YYYY-MM-DD`, `YYYY-MM-DD HH:MM:SS`, `YYYY-MM-DDTHH:MM:SSZ`, optional `.ms`),
/// Unix seconds, or Unix milliseconds (13+ digits or `ms` suffix).
pub fn parse_timestamp_input(input: &str, ref_epoch: i64) -> Result<TimeReport, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err(String::from("Enter a Unix epoch (sec/ms) or ISO-8601 date"));
    }

    let (detected_kind, unix_secs, extra_ms) = if let Some(stripped) =
        s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))
    {
        let val = i64::from_str_radix(stripped, 16)
            .map_err(|_| String::from("Invalid hexadecimal timestamp"))?;
        ("Hex Epoch (s)", val, 0i64)
    } else if s.contains('-') && s.len() >= 10 && s.as_bytes()[0].is_ascii_digit() {
        let dt = parse_iso8601(s)?;
        ("ISO-8601 UTC", civil_to_unix(dt), 0i64)
    } else {
        let (num_str, force_ms) = if let Some(m) = s.strip_suffix("ms") {
            (m.trim(), true)
        } else if let Some(sec) = s.strip_suffix('s') {
            (sec.trim(), false)
        } else {
            (s, false)
        };
        let val = num_str
            .parse::<i64>()
            .map_err(|_| String::from("Expected integer Unix epoch or YYYY-MM-DD[THH:MM:SSZ]"))?;
        let is_ms = force_ms || val.abs() >= 100_000_000_000;
        if is_ms {
            let secs = val.div_euclid(1000);
            let rem_ms = val.rem_euclid(1000);
            ("Unix Milliseconds", secs, rem_ms)
        } else {
            ("Unix Seconds", val, 0i64)
        }
    };

    if !(-62_135_596_800..=253_402_300_799).contains(&unix_secs) {
        return Err(String::from("Timestamp out of supported range (0001..9999 UTC)"));
    }

    let dt = unix_to_civil(unix_secs);
    let unix_ms = unix_secs.saturating_mul(1000).saturating_add(extra_ms);
    let days = days_from_civil(dt.year, dt.month, dt.day);
    let wd = WEEKDAY_FULL[weekday_index(days)];
    let doy = day_of_year(dt.year, dt.month, dt.day);
    let year_days = if is_leap_year(dt.year) { 366 } else { 365 };
    let week = ((doy as u32 - 1) / 7) + 1;
    let leap_label = if is_leap_year(dt.year) { "Leap Year" } else { "Common Year" };

    // Windows FILETIME: 100ns intervals since 1601-01-01 (diff = 11_644_473_600 s)
    let ft_secs = unix_secs.saturating_add(11_644_473_600);
    let filetime = if ft_secs >= 0 {
        let ticks = (ft_secs as u128)
            .saturating_mul(10_000_000)
            .saturating_add((extra_ms as u128) * 10_000);
        format!("{ticks}")
    } else {
        String::from("N/A (pre-1601)")
    };

    let unix_hex = if unix_secs >= 0 {
        format!("0x{:08X}", unix_secs as u64)
    } else {
        format!("-0x{:08X}", unix_secs.unsigned_abs())
    };

    let diff = unix_secs - ref_epoch;
    let relative_detail = format_relative_delta(diff, days);

    Ok(TimeReport {
        detected_kind,
        unix_secs,
        unix_ms,
        iso8601: format_iso8601(dt),
        rfc2822: format_rfc2822(dt),
        unix_hex,
        filetime,
        calendar_detail: format!("{wd} | Day {doy}/{year_days} | Wk {week:02} | {leap_label}"),
        relative_detail,
    })
}

fn format_relative_delta(diff: i64, days_since_epoch: i64) -> String {
    if diff == 0 {
        return format!("Matches reference | Epoch day {days_since_epoch}");
    }
    let sign = if diff > 0 { "+" } else { "-" };
    let abs = diff.unsigned_abs();
    let d = abs / 86400;
    let h = (abs % 86400) / 3600;
    let m = (abs % 3600) / 60;
    let s = abs % 60;
    if d > 0 {
        format!("{sign}{d}d {h}h {m}m vs ref | Epoch day {days_since_epoch}")
    } else if h > 0 {
        format!("{sign}{h}h {m}m {s}s vs ref | Epoch day {days_since_epoch}")
    } else if m > 0 {
        format!("{sign}{m}m {s}s vs ref | Epoch day {days_since_epoch}")
    } else {
        format!("{sign}{s}s vs ref | Epoch day {days_since_epoch}")
    }
}

pub fn parse_iso8601(s: &str) -> Result<CivilDateTime, String> {
    let trimmed = s.trim().trim_end_matches(['Z', 'z']);
    let (date_part, time_part) = match trimmed.find(['T', 't', ' ']) {
        Some(idx) => (&trimmed[..idx], Some(trimmed[idx + 1..].trim())),
        None => (trimmed, None),
    };
    let d_parts: Vec<&str> = date_part.split('-').collect();
    if d_parts.len() != 3 {
        return Err(String::from("Expected date as YYYY-MM-DD"));
    }
    let year = parse_u32_digits(d_parts[0]).ok_or_else(|| String::from("Invalid year"))? as i32;
    let month = parse_u32_digits(d_parts[1]).ok_or_else(|| String::from("Invalid month"))? as u8;
    let day = parse_u32_digits(d_parts[2]).ok_or_else(|| String::from("Invalid day"))? as u8;
    if !(1..=12).contains(&month) {
        return Err(String::from("Month must be 01..12"));
    }
    let max_d = days_in_month(year, month);
    if day == 0 || day > max_d {
        return Err(format!("Day must be 01..{max_d:02} for {year:04}-{month:02}"));
    }
    let (hour, minute, second) = if let Some(tp) = time_part {
        let tp = tp.split('.').next().unwrap_or(tp);
        let tp = tp.split(['+', '-']).next().unwrap_or(tp);
        let t_parts: Vec<&str> = tp.split(':').collect();
        if t_parts.len() < 2 || t_parts.len() > 3 {
            return Err(String::from("Expected time as HH:MM or HH:MM:SS"));
        }
        let h = parse_u32_digits(t_parts[0]).ok_or_else(|| String::from("Invalid hour"))? as u8;
        let m = parse_u32_digits(t_parts[1]).ok_or_else(|| String::from("Invalid minute"))? as u8;
        let sec = if t_parts.len() == 3 {
            parse_u32_digits(t_parts[2]).ok_or_else(|| String::from("Invalid second"))? as u8
        } else {
            0
        };
        if h > 23 || m > 59 || sec > 59 {
            return Err(String::from("Time values out of range (00:00:00..23:59:59)"));
        }
        (h, m, sec)
    } else {
        (0, 0, 0)
    };
    Ok(CivilDateTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    })
}

// ---------------------------------------------------------------------------
// JWT Inspector (Offline JWS Header & Payload Decoder)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JwtDecoded {
    pub alg: String,
    pub typ: String,
    pub sub: Option<String>,
    pub iss: Option<String>,
    pub iat_human: Option<String>,
    pub exp_human: Option<String>,
    pub exp_epoch: Option<i64>,
    pub header_pretty: String,
    pub payload_pretty: String,
    pub sig_bytes: usize,
    pub sig_hex_preview: String,
}

fn find_obj_field<'a>(val: &'a JsonValue, key: &str) -> Option<&'a JsonValue> {
    if let JsonValue::Object(entries) = val {
        for (k, v) in entries {
            if k == key {
                return Some(v);
            }
        }
    }
    None
}

fn json_str_field(val: &JsonValue, key: &str) -> Option<String> {
    match find_obj_field(val, key)? {
        JsonValue::Str(s) => Some(s.clone()),
        JsonValue::Number(n) => Some(n.clone()),
        JsonValue::Bool(b) => Some(String::from(if *b { "true" } else { "false" })),
        _ => None,
    }
}

fn json_i64_field(val: &JsonValue, key: &str) -> Option<i64> {
    match find_obj_field(val, key)? {
        JsonValue::Number(n) => n.split('.').next()?.parse::<i64>().ok(),
        _ => None,
    }
}

pub fn decode_jwt(token: &str) -> Result<JwtDecoded, String> {
    let cleaned: String = token.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return Err(String::from("Paste a JWT token (header.payload.signature)"));
    }
    let parts: Vec<&str> = cleaned.split('.').collect();
    if parts.len() != 3 {
        return Err(format!(
            "Invalid JWT format: expected 3 dot-separated segments, found {}",
            parts.len()
        ));
    }
    let hdr_bytes = base64_decode(parts[0])
        .map_err(|e| format!("Header Base64URL error: {e}"))?;
    let pay_bytes = base64_decode(parts[1])
        .map_err(|e| format!("Payload Base64URL error: {e}"))?;
    let sig_bytes_vec = if parts[2].is_empty() {
        Vec::new()
    } else {
        base64_decode(parts[2]).map_err(|e| format!("Signature Base64URL error: {e}"))?
    };

    let hdr_str = core::str::from_utf8(&hdr_bytes)
        .map_err(|_| String::from("JWT header is not valid UTF-8"))?;
    let pay_str = core::str::from_utf8(&pay_bytes)
        .map_err(|_| String::from("JWT payload is not valid UTF-8"))?;

    let hdr_json = parse_json(hdr_str)
        .map_err(|e| format!("JWT header JSON error (L{}:C{}): {}", e.line, e.col, e.message))?;
    let pay_json = parse_json(pay_str)
        .map_err(|e| format!("JWT payload JSON error (L{}:C{}): {}", e.line, e.col, e.message))?;

    let alg = json_str_field(&hdr_json, "alg").unwrap_or_else(|| String::from("none"));
    let typ = json_str_field(&hdr_json, "typ").unwrap_or_else(|| String::from("JWT"));
    let sub = json_str_field(&pay_json, "sub");
    let iss = json_str_field(&pay_json, "iss");
    let iat_human = json_i64_field(&pay_json, "iat").map(|ts| format_iso8601(unix_to_civil(ts)));
    let exp_epoch = json_i64_field(&pay_json, "exp");
    let exp_human = exp_epoch.map(|ts| format_iso8601(unix_to_civil(ts)));

    let preview_len = sig_bytes_vec.len().min(12);
    let sig_hex_preview = if sig_bytes_vec.is_empty() {
        String::from("(unsigned)")
    } else {
        let mut h = bytes_to_hex(&sig_bytes_vec[..preview_len], false);
        if sig_bytes_vec.len() > preview_len {
            h.push_str("...");
        }
        h
    };

    Ok(JwtDecoded {
        alg,
        typ,
        sub,
        iss,
        iat_human,
        exp_human,
        exp_epoch,
        header_pretty: format_json(&hdr_json, Some(2)),
        payload_pretty: format_json(&pay_json, Some(2)),
        sig_bytes: sig_bytes_vec.len(),
        sig_hex_preview,
    })
}
