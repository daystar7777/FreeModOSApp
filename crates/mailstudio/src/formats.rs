//! Pure `no_std + alloc` open PIM industry format readers & writers:
//! - RFC 5322 `.eml` email messages (UTF-8 Korean + RFC 2047 / QP / Base64 decode)
//! - RFC 4155 `.mbox` multi-message mailbox archives (mboxrd `>From ` escaping)
//! - RFC 5545 `.ics` iCalendar (`VCALENDAR` / `VEVENT`)
//! - RFC 6350 / RFC 2426 `.vcf` vCard 3.0 & 4.0 (`VCARD`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::model::{
    extract_email_addr, make_short_date, normalize_hhmm, parse_ymd, CalendarEvent, Contact,
    ContactGroup, MailFolder, MailMessage,
};

// ===========================================================================
// Low-level Base64 & Quoted-Printable & RFC 2047 Decoders (heap-safe)
// ===========================================================================

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((bytes.len() + 2) / 3) * 4);
    let mut i = 0usize;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
        let n = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < bytes.len() {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

/// Encode non-ASCII header text per RFC 2047 (`=?UTF-8?B?...?=`) while keeping ASCII
/// prefixes human-readable and preserving 100% 7-bit ASCII RFC 5322 compliance.
fn encode_rfc2047_text(raw: &str) -> String {
    let clean = sanitize_header_val(raw);
    if clean.is_ascii() {
        return clean;
    }
    let first_non_ascii = clean
        .char_indices()
        .find(|&(_, c)| !c.is_ascii())
        .map(|(i, _)| i)
        .unwrap_or(0);
    // Keep clean ASCII word prefix if split falls on whitespace
    let split_at = clean[..first_non_ascii]
        .rfind(' ')
        .map(|sp| sp + 1)
        .unwrap_or(0);
    let prefix = &clean[..split_at];
    let tail = &clean[split_at..];
    format!("{prefix}=?UTF-8?B?{}?=", encode_base64(tail.as_bytes()))
}

fn encode_rfc2047_address(raw: &str) -> String {
    let clean = sanitize_header_val(raw);
    if clean.is_ascii() {
        return clean;
    }
    if let (Some(lt), Some(gt)) = (clean.find('<'), clean.rfind('>')) {
        if lt < gt && clean[lt..=gt].is_ascii() {
            let name = clean[..lt].trim();
            let addr = &clean[lt..=gt];
            if !name.is_empty() {
                return format!("{} {addr}", encode_rfc2047_text(name));
            }
            return String::from(addr);
        }
    }
    encode_rfc2047_text(&clean)
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn decode_base64(input: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut quad = [0u8; 4];
    let mut qlen = 0usize;
    let mut pad = 0usize;

    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            quad[qlen] = 0;
            qlen += 1;
            pad += 1;
        } else if let Some(v) = b64_val(b) {
            quad[qlen] = v;
            qlen += 1;
        } else {
            continue;
        }
        if qlen == 4 {
            let n = ((quad[0] as u32) << 18)
                | ((quad[1] as u32) << 12)
                | ((quad[2] as u32) << 6)
                | (quad[3] as u32);
            out.push(((n >> 16) & 0xFF) as u8);
            if pad < 2 {
                out.push(((n >> 8) & 0xFF) as u8);
            }
            if pad < 1 {
                out.push((n & 0xFF) as u8);
            }
            qlen = 0;
            pad = 0;
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_qp(input: &str, underscore_as_space: bool) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'=' {
            if i + 2 < bytes.len() && bytes[i + 1] == b'\r' && bytes[i + 2] == b'\n' {
                i += 3;
                continue;
            }
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
                continue;
            }
            if i + 2 < bytes.len() {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                    continue;
                }
            }
            out.push(b'=');
            i += 1;
        } else if underscore_as_space && b == b'_' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}

/// Decode RFC 2047 `=?UTF-8?B?...?=` and `=?UTF-8?Q?...?=` header tokens while preserving UTF-8.
fn decode_rfc2047(raw: &str) -> String {
    if !raw.contains("=?") {
        return String::from(raw.trim());
    }
    let mut out = String::new();
    let mut rest = raw.trim();
    while let Some(start) = rest.find("=?") {
        let prefix = &rest[..start];
        if !prefix.trim().is_empty() || out.is_empty() {
            out.push_str(prefix);
        }
        let after = &rest[start + 2..];
        let Some(q1) = after.find('?') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let after_cs = &after[q1 + 1..];
        let Some(q2) = after_cs.find('?') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let enc = &after_cs[..q2];
        let after_enc = &after_cs[q2 + 1..];
        let Some(end) = after_enc.find("?=") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let payload = &after_enc[..end];
        let decoded_bytes = if enc.eq_ignore_ascii_case("B") {
            decode_base64(payload)
        } else if enc.eq_ignore_ascii_case("Q") {
            decode_qp(payload, true)
        } else {
            payload.as_bytes().to_vec()
        };
        out.push_str(&String::from_utf8_lossy(&decoded_bytes));
        rest = &after_enc[end + 2..];
    }
    out.push_str(rest);
    String::from(out.trim())
}

fn sanitize_header_val(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\r' | '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    String::from(out.trim())
}

fn normalize_lf(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

fn to_crlf(s: &str) -> String {
    let lf = normalize_lf(s);
    let mut out = String::with_capacity(lf.len() + 32);
    for ch in lf.chars() {
        if ch == '\n' {
            out.push_str("\r\n");
        } else {
            out.push(ch);
        }
    }
    out
}

// ===========================================================================
// 1. RFC 5322 `.eml` Email Reader & Writer
// ===========================================================================

pub fn write_eml(msg: &MailMessage) -> String {
    write_eml_with_eol(msg, "\r\n")
}

fn write_eml_with_eol(msg: &MailMessage, eol: &str) -> String {
    let mut out = String::new();
    out.push_str("From: ");
    out.push_str(&encode_rfc2047_address(&msg.from));
    out.push_str(eol);
    out.push_str("To: ");
    out.push_str(&encode_rfc2047_address(&msg.to));
    out.push_str(eol);
    out.push_str("Subject: ");
    out.push_str(&encode_rfc2047_text(&msg.subject));
    out.push_str(eol);
    out.push_str("Date: ");
    out.push_str(&sanitize_header_val(&msg.date));
    out.push_str(eol);
    out.push_str("Message-ID: ");
    let mid = if msg.message_id.trim().is_empty() {
        format!("<msg-{}@mailstudio.freemodos.local>", msg.id)
    } else {
        sanitize_header_val(&msg.message_id)
    };
    out.push_str(&mid);
    out.push_str(eol);
    if !msg.in_reply_to.trim().is_empty() {
        out.push_str("In-Reply-To: ");
        out.push_str(&sanitize_header_val(&msg.in_reply_to));
        out.push_str(eol);
    }
    out.push_str("MIME-Version: 1.0");
    out.push_str(eol);
    out.push_str("Content-Type: text/plain; charset=UTF-8");
    out.push_str(eol);
    out.push_str("Content-Transfer-Encoding: 8bit");
    out.push_str(eol);
    let stored_folder = match msg.folder {
        MailFolder::Starred => MailFolder::Inbox,
        other => other,
    };
    out.push_str("X-MailStudio-Folder: ");
    out.push_str(stored_folder.label());
    out.push_str(eol);
    let mut flags: Vec<&str> = Vec::new();
    if msg.unread {
        flags.push("unread");
    }
    if msg.starred {
        flags.push("starred");
    }
    out.push_str("X-MailStudio-Flags: ");
    out.push_str(&flags.join(","));
    out.push_str(eol);
    if !msg.thread_id.trim().is_empty() {
        out.push_str("X-MailStudio-Thread: ");
        out.push_str(&sanitize_header_val(&msg.thread_id));
        out.push_str(eol);
    }
    out.push_str(eol);

    if eol == "\r\n" {
        out.push_str(&to_crlf(&msg.body));
    } else {
        out.push_str(&normalize_lf(&msg.body));
    }
    if !out.ends_with(eol) {
        out.push_str(eol);
    }
    out
}

fn parse_headers(header_block: &str) -> Vec<(String, String)> {
    let mut unfolded: Vec<String> = Vec::new();
    for line in header_block.lines() {
        if (line.starts_with(' ') || line.starts_with('\t')) && !unfolded.is_empty() {
            if let Some(last) = unfolded.last_mut() {
                last.push(' ');
                last.push_str(line.trim());
            }
        } else if !line.trim().is_empty() {
            unfolded.push(String::from(line));
        }
    }
    let mut out = Vec::new();
    for line in unfolded {
        if let Some(colon) = line.find(':') {
            let k = line[..colon].trim();
            let v = line[colon + 1..].trim();
            if !k.is_empty() {
                out.push((String::from(k), String::from(v)));
            }
        }
    }
    out
}

fn extract_boundary(content_type: &str) -> Option<String> {
    for part in content_type.split(';') {
        let p = part.trim();
        if p.len() >= 9 && p[..9].eq_ignore_ascii_case("boundary=") {
            let val = p[9..].trim().trim_matches('"');
            if !val.is_empty() {
                return Some(String::from(val));
            }
        }
    }
    None
}

fn decode_body_by_cte(raw_body: &str, cte: &str) -> String {
    let enc = cte.trim();
    if enc.eq_ignore_ascii_case("base64") {
        let bytes = decode_base64(raw_body);
        normalize_lf(&String::from_utf8_lossy(&bytes))
    } else if enc.eq_ignore_ascii_case("quoted-printable") {
        let bytes = decode_qp(raw_body, false);
        normalize_lf(&String::from_utf8_lossy(&bytes))
    } else {
        normalize_lf(raw_body)
    }
}

pub fn parse_eml(raw: &str, fallback_id: u32) -> Result<MailMessage, String> {
    let norm = normalize_lf(raw);
    let trimmed = norm.trim_start_matches('\u{FEFF}');
    if trimmed.trim().is_empty() {
        return Err(String::from("Empty EML input"));
    }

    let (hdr_part, body_part) = match trimmed.find("\n\n") {
        Some(idx) => (&trimmed[..idx], &trimmed[idx + 2..]),
        None => (trimmed, ""),
    };

    let headers = parse_headers(hdr_part);
    if headers.is_empty() {
        return Err(String::from("No RFC 5322 headers found"));
    }

    let mut from = String::new();
    let mut to = String::new();
    let mut subject = String::new();
    let mut date = String::new();
    let mut message_id = String::new();
    let mut in_reply_to = String::new();
    let mut content_type = String::new();
    let mut cte = String::new();
    let mut folder = MailFolder::Inbox;
    let mut unread = true;
    let mut starred = false;
    let mut has_flags_hdr = false;
    let mut thread_id = String::new();
    let mut saw_mail_hdr = false;

    for (k, v) in &headers {
        if k.eq_ignore_ascii_case("from") {
            from = decode_rfc2047(v);
            saw_mail_hdr = true;
        } else if k.eq_ignore_ascii_case("to") {
            to = decode_rfc2047(v);
            saw_mail_hdr = true;
        } else if k.eq_ignore_ascii_case("subject") {
            subject = decode_rfc2047(v);
            saw_mail_hdr = true;
        } else if k.eq_ignore_ascii_case("date") {
            date = String::from(v.trim());
        } else if k.eq_ignore_ascii_case("message-id") {
            message_id = String::from(v.trim());
            saw_mail_hdr = true;
        } else if k.eq_ignore_ascii_case("in-reply-to") {
            in_reply_to = String::from(v.trim());
        } else if k.eq_ignore_ascii_case("content-type") {
            content_type = String::from(v.trim());
        } else if k.eq_ignore_ascii_case("content-transfer-encoding") {
            cte = String::from(v.trim());
        } else if k.eq_ignore_ascii_case("x-mailstudio-folder") {
            folder = MailFolder::from_name(v);
        } else if k.eq_ignore_ascii_case("x-mailstudio-flags") {
            has_flags_hdr = true;
            unread = false;
            starred = false;
            for f in v.split(',') {
                let ft = f.trim();
                if ft.eq_ignore_ascii_case("unread") {
                    unread = true;
                } else if ft.eq_ignore_ascii_case("starred") {
                    starred = true;
                }
            }
        } else if k.eq_ignore_ascii_case("x-mailstudio-thread") {
            thread_id = String::from(v.trim());
        }
    }

    if !saw_mail_hdr {
        return Err(String::from("Missing standard From/To/Subject/Message-ID header"));
    }

    if !has_flags_hdr && matches!(folder, MailFolder::Sent | MailFolder::Drafts | MailFolder::Archive)
    {
        unread = false;
    }

    // Handle multipart/* by selecting the first text/plain section if present
    let decoded_body = if content_type.to_ascii_lowercase().starts_with("multipart/") {
        if let Some(boundary) = extract_boundary(&content_type) {
            let marker = format!("--{boundary}");
            let mut found_text: Option<String> = None;
            for part in body_part.split(&marker).skip(1) {
                if part.starts_with("--") {
                    break;
                }
                let p = part.trim_start_matches('\n');
                if let Some(sep) = p.find("\n\n") {
                    let ph = parse_headers(&p[..sep]);
                    let pb = &p[sep + 2..];
                    let pct = ph
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                        .map(|(_, v)| v.as_str())
                        .unwrap_or("text/plain");
                    let pcte = ph
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-transfer-encoding"))
                        .map(|(_, v)| v.as_str())
                        .unwrap_or("8bit");
                    if pct.to_ascii_lowercase().contains("text/plain") {
                        found_text = Some(decode_body_by_cte(pb.trim_end_matches('\n'), pcte));
                        break;
                    }
                }
            }
            found_text.unwrap_or_else(|| decode_body_by_cte(body_part, &cte))
        } else {
            decode_body_by_cte(body_part, &cte)
        }
    } else {
        decode_body_by_cte(body_part, &cte)
    };

    let body = String::from(decoded_body.trim_end_matches('\n'));

    if subject.is_empty() {
        subject = String::from("(No Subject)");
    }
    if date.is_empty() {
        date = String::from("Fri, 25 Dec 2026 12:00:00 +0900");
    }
    if message_id.is_empty() {
        message_id = format!("<imported-{}@mailstudio.freemodos.local>", fallback_id);
    }
    if thread_id.is_empty() {
        thread_id = if !in_reply_to.is_empty() {
            in_reply_to.clone()
        } else {
            message_id.clone()
        };
    }

    let short_date = make_short_date(&date);
    Ok(MailMessage {
        id: fallback_id,
        message_id,
        in_reply_to,
        thread_id,
        from,
        to,
        subject,
        date,
        short_date,
        body,
        folder,
        unread,
        starred,
    })
}

// ===========================================================================
// 2. RFC 4155 `.mbox` Mailbox Reader & Writer (mboxrd escaping)
// ===========================================================================

fn mbox_asctime(rfc_date: &str) -> String {
    // Convert "Fri, 25 Dec 2026 09:30:00 +0900" -> "Fri Dec 25 09:30:00 2026"
    let toks: Vec<&str> = rfc_date.split_whitespace().collect();
    if toks.len() >= 5 {
        let wd = toks[0].trim_end_matches(',');
        let day = toks[1];
        let mon = toks[2];
        let year = toks[3];
        let hms = toks[4];
        return format!("{wd} {mon} {day} {hms} {year}");
    }
    String::from("Fri Dec 25 12:00:00 2026")
}

fn escape_mboxrd_body(body: &str) -> String {
    let norm = normalize_lf(body);
    let mut out = String::with_capacity(norm.len() + 16);
    for (i, line) in norm.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let stripped = line.trim_start_matches('>');
        if stripped.starts_with("From ") {
            out.push('>');
        }
        out.push_str(line);
    }
    out
}

fn unescape_mboxrd_body(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    for (i, line) in body.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if let Some(after) = line.strip_prefix('>') {
            if after.trim_start_matches('>').starts_with("From ") {
                out.push_str(after);
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

pub fn write_mbox(messages: &[MailMessage]) -> String {
    let mut out = String::new();
    for msg in messages {
        let addr = extract_email_addr(&msg.from);
        let ts = mbox_asctime(&msg.date);
        out.push_str("From ");
        out.push_str(&addr);
        out.push(' ');
        out.push_str(&ts);
        out.push('\n');

        let mut escaped_msg = msg.clone();
        escaped_msg.body = escape_mboxrd_body(&msg.body);
        out.push_str(&write_eml_with_eol(&escaped_msg, "\n"));
        out.push('\n');
    }
    out
}

pub fn parse_mbox(raw: &str, start_id: u32) -> Result<Vec<MailMessage>, String> {
    let norm = normalize_lf(raw);
    let mut chunks: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_msg = false;

    for line in norm.split('\n') {
        if line.starts_with("From ") {
            if in_msg && !cur.trim().is_empty() {
                chunks.push(cur);
                cur = String::new();
            }
            in_msg = true;
            continue;
        }
        if in_msg {
            cur.push_str(line);
            cur.push('\n');
        }
    }
    if in_msg && !cur.trim().is_empty() {
        chunks.push(cur);
    }

    if chunks.is_empty() {
        // Fallback: try parsing as a single EML if no "From " envelope exists
        if let Ok(single) = parse_eml(&norm, start_id) {
            return Ok(alloc::vec![single]);
        }
        return Err(String::from("No MBOX messages found"));
    }

    let mut out = Vec::with_capacity(chunks.len());
    let mut next_id = start_id;
    for chunk in chunks {
        if let Ok(mut msg) = parse_eml(&chunk, next_id) {
            msg.body = unescape_mboxrd_body(&msg.body);
            out.push(msg);
            next_id += 1;
        }
    }
    if out.is_empty() {
        return Err(String::from("Failed to parse MBOX messages"));
    }
    Ok(out)
}

// ===========================================================================
// 3. RFC 5545 `.ics` iCalendar Reader & Writer
// ===========================================================================

fn escape_ics_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in normalize_lf(s).chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

fn unescape_ics_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn format_ics_dt(date: &str, hhmm: &str) -> String {
    let (y, m, d) = parse_ymd(date).unwrap_or((2026, 12, 25));
    let hm = normalize_hhmm(hhmm, "09:00");
    let h = &hm[0..2];
    let min = &hm[3..5];
    format!("{:04}{:02}{:02}T{}{}00", y, m, d, h, min)
}

fn parse_ics_dt(val: &str) -> Option<(String, String)> {
    let clean = val.trim().trim_end_matches('Z');
    if clean.len() < 8 {
        return None;
    }
    let y: i32 = clean.get(0..4)?.parse().ok()?;
    let m: u32 = clean.get(4..6)?.parse().ok()?;
    let d: u32 = clean.get(6..8)?.parse().ok()?;
    let date = format!("{:04}-{:02}-{:02}", y, m.clamp(1, 12), d.clamp(1, 31));
    let time = if clean.len() >= 13 && clean.as_bytes()[8] == b'T' {
        let hh = clean.get(9..11).unwrap_or("09");
        let mm = clean.get(11..13).unwrap_or("00");
        normalize_hhmm(&format!("{hh}:{mm}"), "09:00")
    } else {
        String::from("09:00")
    };
    Some((date, time))
}

fn unfold_rfc_lines(raw: &str) -> Vec<String> {
    let norm = normalize_lf(raw);
    let mut lines: Vec<String> = Vec::new();
    for line in norm.trim_start_matches('\u{FEFF}').split('\n') {
        if (line.starts_with(' ') || line.starts_with('\t')) && !lines.is_empty() {
            if let Some(last) = lines.last_mut() {
                last.push_str(&line[1..]);
            }
        } else {
            lines.push(String::from(line));
        }
    }
    lines
}

pub fn write_ics(events: &[CalendarEvent]) -> String {
    let mut out = String::new();
    out.push_str("BEGIN:VCALENDAR\r\n");
    out.push_str("VERSION:2.0\r\n");
    out.push_str("PRODID:-//FreeModOS//MailStudio Pro 0.1//EN\r\n");
    out.push_str("CALSCALE:GREGORIAN\r\n");

    for ev in events {
        let uid = if ev.uid.trim().is_empty() {
            format!("evt-{}@mailstudio.freemodos.local", ev.id)
        } else {
            sanitize_header_val(&ev.uid)
        };
        out.push_str("BEGIN:VEVENT\r\n");
        out.push_str("UID:");
        out.push_str(&uid);
        out.push_str("\r\n");
        out.push_str("DTSTAMP:20261225T000000Z\r\n");
        out.push_str("DTSTART:");
        out.push_str(&format_ics_dt(&ev.date, &ev.start_time));
        out.push_str("\r\n");
        out.push_str("DTEND:");
        out.push_str(&format_ics_dt(&ev.date, &ev.end_time));
        out.push_str("\r\n");
        out.push_str("SUMMARY:");
        out.push_str(&escape_ics_text(&ev.title));
        out.push_str("\r\n");
        if !ev.location.trim().is_empty() {
            out.push_str("LOCATION:");
            out.push_str(&escape_ics_text(&ev.location));
            out.push_str("\r\n");
        }
        if !ev.notes.trim().is_empty() {
            out.push_str("DESCRIPTION:");
            out.push_str(&escape_ics_text(&ev.notes));
            out.push_str("\r\n");
        }
        out.push_str("END:VEVENT\r\n");
    }

    out.push_str("END:VCALENDAR\r\n");
    out
}

pub fn parse_ics(raw: &str, start_id: u32) -> Result<Vec<CalendarEvent>, String> {
    let lines = unfold_rfc_lines(raw);
    if !lines
        .iter()
        .any(|l| l.trim().eq_ignore_ascii_case("BEGIN:VCALENDAR"))
    {
        return Err(String::from("Missing BEGIN:VCALENDAR"));
    }

    let mut events = Vec::new();
    let mut in_event = false;
    let mut next_id = start_id;
    let mut uid = String::new();
    let mut title = String::new();
    let mut date = String::from("2026-12-25");
    let mut start_time = String::from("09:00");
    let mut end_time = String::from("10:00");
    let mut location = String::new();
    let mut notes = String::new();

    for line in &lines {
        let t = line.trim();
        if t.eq_ignore_ascii_case("BEGIN:VEVENT") {
            in_event = true;
            uid.clear();
            title.clear();
            date = String::from("2026-12-25");
            start_time = String::from("09:00");
            end_time = String::from("10:00");
            location.clear();
            notes.clear();
            continue;
        }
        if t.eq_ignore_ascii_case("END:VEVENT") {
            if in_event {
                if title.is_empty() {
                    title = String::from("Untitled Event");
                }
                if uid.is_empty() {
                    uid = format!("evt-imp-{}@mailstudio.freemodos.local", next_id);
                }
                events.push(CalendarEvent {
                    id: next_id,
                    uid: uid.clone(),
                    title: title.clone(),
                    date: date.clone(),
                    start_time: start_time.clone(),
                    end_time: end_time.clone(),
                    location: location.clone(),
                    notes: notes.clone(),
                    color_idx: (next_id % 4) as u8,
                });
                next_id += 1;
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        let Some(colon) = line.find(':') else {
            continue;
        };
        let prop_full = &line[..colon];
        let val = &line[colon + 1..];
        let prop = prop_full.split(';').next().unwrap_or(prop_full).trim();

        if prop.eq_ignore_ascii_case("UID") {
            uid = String::from(val.trim());
        } else if prop.eq_ignore_ascii_case("SUMMARY") {
            title = unescape_ics_text(val);
        } else if prop.eq_ignore_ascii_case("LOCATION") {
            location = unescape_ics_text(val);
        } else if prop.eq_ignore_ascii_case("DESCRIPTION") {
            notes = unescape_ics_text(val);
        } else if prop.eq_ignore_ascii_case("DTSTART") {
            if let Some((d, hm)) = parse_ics_dt(val) {
                date = d;
                start_time = hm;
            }
        } else if prop.eq_ignore_ascii_case("DTEND") {
            if let Some((_, hm)) = parse_ics_dt(val) {
                end_time = hm;
            }
        }
    }

    Ok(events)
}

// ===========================================================================
// 4. RFC 6350 / RFC 2426 `.vcf` vCard 3.0 / 4.0 Reader & Writer
// ===========================================================================

fn split_name_for_n(fn_name: &str) -> (String, String) {
    let base = fn_name.split('(').next().unwrap_or(fn_name).trim();
    let parts: Vec<&str> = base.split_whitespace().collect();
    if parts.len() >= 2 {
        (
            String::from(*parts.last().unwrap()),
            parts[..parts.len() - 1].join(" "),
        )
    } else {
        (String::from(base), String::new())
    }
}

pub fn write_vcf(contacts: &[Contact]) -> String {
    let mut out = String::new();
    for c in contacts {
        let (last, first) = split_name_for_n(&c.full_name);
        out.push_str("BEGIN:VCARD\r\n");
        out.push_str("VERSION:3.0\r\n");
        out.push_str("FN:");
        out.push_str(&escape_ics_text(&c.full_name));
        out.push_str("\r\n");
        out.push_str("N:");
        out.push_str(&escape_ics_text(&last));
        out.push(';');
        out.push_str(&escape_ics_text(&first));
        out.push_str(";;;\r\n");
        if !c.email.trim().is_empty() {
            out.push_str("EMAIL;TYPE=INTERNET:");
            out.push_str(&sanitize_header_val(&c.email));
            out.push_str("\r\n");
        }
        if !c.phone.trim().is_empty() {
            out.push_str("TEL;TYPE=CELL:");
            out.push_str(&sanitize_header_val(&c.phone));
            out.push_str("\r\n");
        }
        if !c.organization.trim().is_empty() {
            out.push_str("ORG:");
            out.push_str(&escape_ics_text(&c.organization));
            out.push_str("\r\n");
        }
        if !c.role.trim().is_empty() {
            out.push_str("TITLE:");
            out.push_str(&escape_ics_text(&c.role));
            out.push_str("\r\n");
        }
        out.push_str("CATEGORIES:");
        out.push_str(c.group.label());
        out.push_str("\r\n");
        if !c.notes.trim().is_empty() {
            out.push_str("NOTE:");
            out.push_str(&escape_ics_text(&c.notes));
            out.push_str("\r\n");
        }
        out.push_str("END:VCARD\r\n");
    }
    out
}

pub fn parse_vcf(raw: &str, start_id: u32) -> Result<Vec<Contact>, String> {
    let lines = unfold_rfc_lines(raw);
    if !lines
        .iter()
        .any(|l| l.trim().eq_ignore_ascii_case("BEGIN:VCARD"))
    {
        return Err(String::from("Missing BEGIN:VCARD"));
    }

    let mut contacts = Vec::new();
    let mut in_card = false;
    let mut next_id = start_id;
    let mut full_name = String::new();
    let mut n_fallback = String::new();
    let mut email = String::new();
    let mut phone = String::new();
    let mut organization = String::new();
    let mut role = String::new();
    let mut group = ContactGroup::Team;
    let mut notes = String::new();

    for line in &lines {
        let t = line.trim();
        if t.eq_ignore_ascii_case("BEGIN:VCARD") {
            in_card = true;
            full_name.clear();
            n_fallback.clear();
            email.clear();
            phone.clear();
            organization.clear();
            role.clear();
            group = ContactGroup::Team;
            notes.clear();
            continue;
        }
        if t.eq_ignore_ascii_case("END:VCARD") {
            if in_card {
                let name = if !full_name.trim().is_empty() {
                    full_name.clone()
                } else if !n_fallback.trim().is_empty() {
                    n_fallback.clone()
                } else {
                    email.clone()
                };
                if !name.trim().is_empty() || !email.trim().is_empty() {
                    contacts.push(Contact {
                        id: next_id,
                        full_name: name,
                        email: email.clone(),
                        phone: phone.clone(),
                        organization: organization.clone(),
                        role: role.clone(),
                        group,
                        notes: notes.clone(),
                    });
                    next_id += 1;
                }
            }
            in_card = false;
            continue;
        }
        if !in_card {
            continue;
        }
        let Some(colon) = line.find(':') else {
            continue;
        };
        let prop_full = &line[..colon];
        let val = &line[colon + 1..];
        let prop_with_group = prop_full.split(';').next().unwrap_or(prop_full).trim();
        let prop = prop_with_group
            .rsplit('.')
            .next()
            .unwrap_or(prop_with_group);

        if prop.eq_ignore_ascii_case("FN") {
            full_name = unescape_ics_text(val);
        } else if prop.eq_ignore_ascii_case("N") {
            let parts: Vec<&str> = val.split(';').collect();
            let last = parts.first().copied().unwrap_or("").trim();
            let first = parts.get(1).copied().unwrap_or("").trim();
            n_fallback = if !first.is_empty() && !last.is_empty() {
                format!("{first} {last}")
            } else if !first.is_empty() {
                String::from(first)
            } else {
                String::from(last)
            };
        } else if prop.eq_ignore_ascii_case("EMAIL") && email.is_empty() {
            email = String::from(val.trim().trim_start_matches("mailto:"));
        } else if prop.eq_ignore_ascii_case("TEL") && phone.is_empty() {
            phone = String::from(val.trim().trim_start_matches("tel:"));
        } else if prop.eq_ignore_ascii_case("ORG") {
            let clean = val.split(';').next().unwrap_or(val);
            organization = unescape_ics_text(clean);
        } else if prop.eq_ignore_ascii_case("TITLE") {
            role = unescape_ics_text(val);
        } else if prop.eq_ignore_ascii_case("CATEGORIES") {
            group = ContactGroup::from_category(val);
        } else if prop.eq_ignore_ascii_case("NOTE") {
            notes = unescape_ics_text(val);
        }
    }

    Ok(contacts)
}
