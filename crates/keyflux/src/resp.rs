//! Pure-Rust RESP2 & RESP3 wire protocol parser, serializer, inline command tokenizer,
//! and human-readable formatter (zero-float, `no_std + alloc`).

#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec::Vec};

/// Maximum bulk string payload accepted over the wire (4 MiB).
pub const MAX_BULK_LEN: usize = 4 * 1024 * 1024;
/// Maximum array elements in a single command/frame.
pub const MAX_ARRAY_LEN: usize = 65_536;

/// Unified RESP2 / RESP3 value model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RespValue {
    SimpleString(String),
    Error(String),
    Integer(i64),
    BulkString(Vec<u8>),
    Null,
    NullArray,
    Array(Vec<RespValue>),
    Map(Vec<(RespValue, RespValue)>),
    Set(Vec<RespValue>),
    Bool(bool),
    /// Decimal string encoded as RESP3 `,double\r\n` or RESP2 bulk string (zero float!).
    Double(String),
    /// Out-of-band push frame (`>` in RESP3, `*` in RESP2 — used for Pub/Sub).
    Push(Vec<RespValue>),
}

impl RespValue {
    pub fn ok() -> Self {
        Self::SimpleString(String::from("OK"))
    }

    pub fn queued() -> Self {
        Self::SimpleString(String::from("QUEUED"))
    }

    pub fn simple(s: impl Into<String>) -> Self {
        Self::SimpleString(s.into())
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self::Error(msg.into())
    }

    pub fn bulk(b: impl Into<Vec<u8>>) -> Self {
        Self::BulkString(b.into())
    }

    pub fn bulk_str(s: &str) -> Self {
        Self::BulkString(s.as_bytes().to_vec())
    }

    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    pub fn as_str_lossy(&self) -> Option<String> {
        match self {
            Self::SimpleString(s) | Self::Error(s) | Self::Double(s) => Some(s.clone()),
            Self::BulkString(b) => Some(String::from_utf8_lossy(b).into_owned()),
            Self::Integer(n) => Some(format!("{n}")),
            Self::Bool(b) => Some(String::from(if *b { "true" } else { "false" })),
            _ => None,
        }
    }

    /// Encode this value onto the wire in RESP2 (`resp3 = false`) or RESP3 (`resp3 = true`).
    pub fn encode(&self, resp3: bool) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_into(&mut out, resp3);
        out
    }

    pub fn encode_into(&self, out: &mut Vec<u8>, resp3: bool) {
        match self {
            Self::SimpleString(s) => {
                out.push(b'+');
                for b in s.bytes() {
                    if b != b'\r' && b != b'\n' {
                        out.push(b);
                    }
                }
                out.extend_from_slice(b"\r\n");
            }
            Self::Error(e) => {
                out.push(b'-');
                for b in e.bytes() {
                    if b != b'\r' && b != b'\n' {
                        out.push(b);
                    }
                }
                out.extend_from_slice(b"\r\n");
            }
            Self::Integer(n) => {
                out.push(b':');
                out.extend_from_slice(format!("{n}").as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            Self::BulkString(b) => {
                out.push(b'$');
                out.extend_from_slice(format!("{}", b.len()).as_bytes());
                out.extend_from_slice(b"\r\n");
                out.extend_from_slice(b);
                out.extend_from_slice(b"\r\n");
            }
            Self::Null => {
                if resp3 {
                    out.extend_from_slice(b"_\r\n");
                } else {
                    out.extend_from_slice(b"$-1\r\n");
                }
            }
            Self::NullArray => {
                if resp3 {
                    out.extend_from_slice(b"_\r\n");
                } else {
                    out.extend_from_slice(b"*-1\r\n");
                }
            }
            Self::Array(items) => {
                out.push(b'*');
                out.extend_from_slice(format!("{}", items.len()).as_bytes());
                out.extend_from_slice(b"\r\n");
                for item in items {
                    item.encode_into(out, resp3);
                }
            }
            Self::Map(pairs) => {
                if resp3 {
                    out.push(b'%');
                    out.extend_from_slice(format!("{}", pairs.len()).as_bytes());
                    out.extend_from_slice(b"\r\n");
                    for (k, v) in pairs {
                        k.encode_into(out, resp3);
                        v.encode_into(out, resp3);
                    }
                } else {
                    out.push(b'*');
                    out.extend_from_slice(format!("{}", pairs.len() * 2).as_bytes());
                    out.extend_from_slice(b"\r\n");
                    for (k, v) in pairs {
                        k.encode_into(out, resp3);
                        v.encode_into(out, resp3);
                    }
                }
            }
            Self::Set(items) => {
                out.push(if resp3 { b'~' } else { b'*' });
                out.extend_from_slice(format!("{}", items.len()).as_bytes());
                out.extend_from_slice(b"\r\n");
                for item in items {
                    item.encode_into(out, resp3);
                }
            }
            Self::Bool(b) => {
                if resp3 {
                    out.extend_from_slice(if *b { b"#t\r\n" } else { b"#f\r\n" });
                } else {
                    out.extend_from_slice(if *b { b":1\r\n" } else { b":0\r\n" });
                }
            }
            Self::Double(s) => {
                if resp3 {
                    out.push(b',');
                    out.extend_from_slice(s.as_bytes());
                    out.extend_from_slice(b"\r\n");
                } else {
                    out.push(b'$');
                    out.extend_from_slice(format!("{}", s.len()).as_bytes());
                    out.extend_from_slice(b"\r\n");
                    out.extend_from_slice(s.as_bytes());
                    out.extend_from_slice(b"\r\n");
                }
            }
            Self::Push(items) => {
                out.push(if resp3 { b'>' } else { b'*' });
                out.extend_from_slice(format!("{}", items.len()).as_bytes());
                out.extend_from_slice(b"\r\n");
                for item in items {
                    item.encode_into(out, resp3);
                }
            }
        }
    }

    /// Format a RESP value cleanly for CLI / GUI console display.
    pub fn format_pretty(&self) -> String {
        let mut out = String::new();
        self.format_pretty_indent(&mut out, 0);
        out
    }

    fn format_pretty_indent(&self, out: &mut String, depth: usize) {
        let pad = "  ".repeat(depth);
        match self {
            Self::SimpleString(s) => out.push_str(s),
            Self::Error(e) => {
                out.push_str("(error) ");
                out.push_str(e);
            }
            Self::Integer(n) => out.push_str(&format!("(integer) {n}")),
            Self::BulkString(b) => {
                out.push('"');
                out.push_str(&escape_bytes_preview(b));
                out.push('"');
            }
            Self::Null | Self::NullArray => out.push_str("(nil)"),
            Self::Bool(b) => out.push_str(if *b { "(boolean) true" } else { "(boolean) false" }),
            Self::Double(s) => out.push_str(&format!("(double) {s}")),
            Self::Array(items) | Self::Set(items) | Self::Push(items) => {
                if items.is_empty() {
                    out.push_str("(empty array)");
                } else {
                    for (i, item) in items.iter().enumerate() {
                        if i > 0 {
                            out.push('\n');
                            out.push_str(&pad);
                        }
                        out.push_str(&format!("{}) ", i + 1));
                        item.format_pretty_indent(out, depth + 1);
                    }
                }
            }
            Self::Map(pairs) => {
                if pairs.is_empty() {
                    out.push_str("(empty map)");
                } else {
                    for (i, (k, v)) in pairs.iter().enumerate() {
                        if i > 0 {
                            out.push('\n');
                            out.push_str(&pad);
                        }
                        out.push_str(&format!("{}) ", i + 1));
                        k.format_pretty_indent(out, depth + 1);
                        out.push_str(" => ");
                        v.format_pretty_indent(out, depth + 1);
                    }
                }
            }
        }
    }
}

/// Encode a command argv list as a standard RESP array (used for client requests & AOF).
pub fn encode_command(args: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(args.len() * 12 + 8);
    out.push(b'*');
    out.extend_from_slice(format!("{}", args.len()).as_bytes());
    out.extend_from_slice(b"\r\n");
    for arg in args {
        out.push(b'$');
        out.extend_from_slice(format!("{}", arg.len()).as_bytes());
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(arg);
        out.extend_from_slice(b"\r\n");
    }
    out
}

pub fn encode_command_vecs(args: &[Vec<u8>]) -> Vec<u8> {
    let slices: Vec<&[u8]> = args.iter().map(Vec::as_slice).collect();
    encode_command(&slices)
}

/// Escape bytes safely for human-readable single-line console preview.
pub fn escape_bytes_preview(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len());
    for &ch in b {
        match ch {
            b'\r' => out.push_str("\\r"),
            b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"),
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            0x20..=0x7E => out.push(ch as char),
            other => {
                // Keep valid UTF-8 sequences readable if the whole slice is UTF-8
                if let Ok(s) = core::str::from_utf8(b) {
                    return s
                        .replace('\\', "\\\\")
                        .replace('"', "\\\"")
                        .replace('\r', "\\r")
                        .replace('\n', "\\n")
                        .replace('\t', "\\t");
                }
                out.push_str(&format!("\\x{other:02x}"));
            }
        }
    }
    out
}

/// Find `\r\n` starting at `pos`, returning index of `\r`.
fn find_crlf(buf: &[u8], pos: usize) -> Option<usize> {
    if pos + 1 >= buf.len() {
        return None;
    }
    for i in pos..buf.len() - 1 {
        if buf[i] == b'\r' && buf[i + 1] == b'\n' {
            return Some(i);
        }
    }
    None
}

/// Find `\n` starting at `pos` (for inline commands that may use `\n` or `\r\n`).
fn find_lf(buf: &[u8], pos: usize) -> Option<usize> {
    buf[pos..].iter().position(|&b| b == b'\n').map(|o| pos + o)
}

/// Parse one RESP value starting at `buf[pos..]`, returning `Ok(Some((val, next_pos)))`
/// or `Ok(None)` if more bytes are needed.
pub fn parse_resp_value_at(buf: &[u8], pos: usize) -> Result<Option<(RespValue, usize)>, String> {
    if pos >= buf.len() {
        return Ok(None);
    }
    let tag = buf[pos];
    match tag {
        b'+' => {
            let Some(end) = find_crlf(buf, pos + 1) else {
                return Ok(None);
            };
            let s = String::from_utf8_lossy(&buf[pos + 1..end]).into_owned();
            Ok(Some((RespValue::SimpleString(s), end + 2)))
        }
        b'-' => {
            let Some(end) = find_crlf(buf, pos + 1) else {
                return Ok(None);
            };
            let s = String::from_utf8_lossy(&buf[pos + 1..end]).into_owned();
            Ok(Some((RespValue::Error(s), end + 2)))
        }
        b':' => {
            let Some(end) = find_crlf(buf, pos + 1) else {
                return Ok(None);
            };
            let s = core::str::from_utf8(&buf[pos + 1..end])
                .map_err(|_| String::from("ERR invalid integer utf8"))?;
            let n = s
                .trim()
                .parse::<i64>()
                .map_err(|_| String::from("ERR invalid RESP integer"))?;
            Ok(Some((RespValue::Integer(n), end + 2)))
        }
        b'_' => {
            let Some(end) = find_crlf(buf, pos + 1) else {
                return Ok(None);
            };
            Ok(Some((RespValue::Null, end + 2)))
        }
        b'#' => {
            let Some(end) = find_crlf(buf, pos + 1) else {
                return Ok(None);
            };
            let b = match &buf[pos + 1..end] {
                b"t" => true,
                b"f" => false,
                _ => return Err(String::from("ERR invalid RESP3 bool")),
            };
            Ok(Some((RespValue::Bool(b), end + 2)))
        }
        b',' => {
            let Some(end) = find_crlf(buf, pos + 1) else {
                return Ok(None);
            };
            let s = String::from_utf8_lossy(&buf[pos + 1..end]).into_owned();
            Ok(Some((RespValue::Double(s), end + 2)))
        }
        b'$' => {
            let Some(end) = find_crlf(buf, pos + 1) else {
                return Ok(None);
            };
            let len_str = core::str::from_utf8(&buf[pos + 1..end])
                .map_err(|_| String::from("ERR invalid bulk len"))?;
            let len = len_str
                .trim()
                .parse::<i64>()
                .map_err(|_| String::from("ERR invalid bulk length"))?;
            if len < 0 {
                return Ok(Some((RespValue::Null, end + 2)));
            }
            let len = len as usize;
            if len > MAX_BULK_LEN {
                return Err(String::from("ERR bulk length exceeds limit"));
            }
            let data_start = end + 2;
            let total_end = data_start.saturating_add(len).saturating_add(2);
            if buf.len() < total_end {
                return Ok(None);
            }
            if buf[data_start + len] != b'\r' || buf[data_start + len + 1] != b'\n' {
                return Err(String::from("ERR missing CRLF after bulk string"));
            }
            let data = buf[data_start..data_start + len].to_vec();
            Ok(Some((RespValue::BulkString(data), total_end)))
        }
        b'*' | b'~' | b'>' => {
            let Some(end) = find_crlf(buf, pos + 1) else {
                return Ok(None);
            };
            let len_str = core::str::from_utf8(&buf[pos + 1..end])
                .map_err(|_| String::from("ERR invalid array len"))?;
            let len = len_str
                .trim()
                .parse::<i64>()
                .map_err(|_| String::from("ERR invalid array length"))?;
            if len < 0 {
                return Ok(Some((RespValue::NullArray, end + 2)));
            }
            let count = len as usize;
            if count > MAX_ARRAY_LEN {
                return Err(String::from("ERR array length exceeds limit"));
            }
            let mut cur = end + 2;
            let mut items = Vec::with_capacity(count.min(64));
            for _ in 0..count {
                match parse_resp_value_at(buf, cur)? {
                    Some((v, next)) => {
                        items.push(v);
                        cur = next;
                    }
                    None => return Ok(None),
                }
            }
            let val = match tag {
                b'~' => RespValue::Set(items),
                b'>' => RespValue::Push(items),
                _ => RespValue::Array(items),
            };
            Ok(Some((val, cur)))
        }
        b'%' => {
            let Some(end) = find_crlf(buf, pos + 1) else {
                return Ok(None);
            };
            let len_str = core::str::from_utf8(&buf[pos + 1..end])
                .map_err(|_| String::from("ERR invalid map len"))?;
            let count = len_str
                .trim()
                .parse::<usize>()
                .map_err(|_| String::from("ERR invalid map length"))?;
            if count > MAX_ARRAY_LEN {
                return Err(String::from("ERR map length exceeds limit"));
            }
            let mut cur = end + 2;
            let mut pairs = Vec::with_capacity(count.min(64));
            for _ in 0..count {
                let Some((k, n1)) = parse_resp_value_at(buf, cur)? else {
                    return Ok(None);
                };
                let Some((v, n2)) = parse_resp_value_at(buf, n1)? else {
                    return Ok(None);
                };
                pairs.push((k, v));
                cur = n2;
            }
            Ok(Some((RespValue::Map(pairs), cur)))
        }
        _ => Err(format!("ERR unexpected RESP tag byte 0x{tag:02x}")),
    }
}

/// Pop one RESP value from the front of `buf` (for client replies and AOF).
pub fn pop_resp_value(buf: &mut Vec<u8>) -> Result<Option<RespValue>, String> {
    match parse_resp_value_at(buf, 0)? {
        Some((v, consumed)) => {
            buf.drain(..consumed);
            Ok(Some(v))
        }
        None => Ok(None),
    }
}

/// Pop one client command from `buf`, supporting BOTH RESP multibulk (`*N\r\n...`) and
/// inline commands (`PING\r\n`, `SET a "hello world"\r\n`).
pub fn pop_client_command(buf: &mut Vec<u8>) -> Result<Option<Vec<Vec<u8>>>, String> {
    // Skip leading empty CR/LF lines between inline commands
    while !buf.is_empty() && (buf[0] == b'\r' || buf[0] == b'\n') {
        buf.remove(0);
    }
    if buf.is_empty() {
        return Ok(None);
    }
    if buf[0] == b'*' {
        match parse_resp_value_at(buf, 0)? {
            Some((RespValue::Array(items), consumed)) => {
                buf.drain(..consumed);
                let mut argv = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        RespValue::BulkString(b) => argv.push(b),
                        RespValue::SimpleString(s) => argv.push(s.into_bytes()),
                        RespValue::Integer(n) => argv.push(format!("{n}").into_bytes()),
                        _ => return Err(String::from("ERR protocol error: expected bulk string in command")),
                    }
                }
                Ok(Some(argv))
            }
            Some((RespValue::NullArray, consumed)) => {
                buf.drain(..consumed);
                Ok(Some(Vec::new()))
            }
            Some(_) => Err(String::from("ERR protocol error: expected multibulk array")),
            None => Ok(None),
        }
    } else {
        // Inline command terminated by `\n` (optional `\r`)
        let Some(lf) = find_lf(buf, 0) else {
            return Ok(None);
        };
        let end = if lf > 0 && buf[lf - 1] == b'\r' { lf - 1 } else { lf };
        let line = core::str::from_utf8(&buf[..end])
            .map_err(|_| String::from("ERR invalid inline UTF-8"))?;
        let argv = tokenize_inline_command(line)?;
        buf.drain(..=lf);
        Ok(Some(argv))
    }
}

/// Tokenize a human/inline Redis command string (supports `"..."` with `\n`/`\r`/`\t`/`\"`/`\\`,
/// `'...'`, and unquoted tokens).
pub fn tokenize_inline_command(line: &str) -> Result<Vec<Vec<u8>>, String> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let mut tok = Vec::new();
            let mut closed = false;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'\\' && quote == b'"' && i + 1 < bytes.len() {
                    i += 1;
                    match bytes[i] {
                        b'n' => tok.push(b'\n'),
                        b'r' => tok.push(b'\r'),
                        b't' => tok.push(b'\t'),
                        b'"' => tok.push(b'"'),
                        b'\\' => tok.push(b'\\'),
                        other => {
                            tok.push(b'\\');
                            tok.push(other);
                        }
                    }
                    i += 1;
                } else if c == b'\\' && quote == b'\'' && i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    tok.push(b'\'');
                    i += 2;
                } else if c == quote {
                    i += 1;
                    closed = true;
                    break;
                } else {
                    tok.push(c);
                    i += 1;
                }
            }
            if !closed {
                return Err(String::from("ERR unbalanced quotes in request"));
            }
            out.push(tok);
        } else {
            let mut tok = Vec::new();
            while i < bytes.len() && bytes[i] != b' ' && bytes[i] != b'\t' {
                tok.push(bytes[i]);
                i += 1;
            }
            out.push(tok);
        }
    }
    Ok(out)
}

/// Split a multi-command console input (by newline or top-level `;` outside quotes) into commands.
pub fn split_console_commands(input: &str) -> Result<Vec<Vec<Vec<u8>>>, String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in input.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && quote == Some('"') {
            cur.push(ch);
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            cur.push(ch);
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            cur.push(ch);
        } else if ch == '\n' || ch == ';' {
            let trimmed = cur.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                lines.push(tokenize_inline_command(trimmed)?);
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    let trimmed = cur.trim();
    if !trimmed.is_empty() && !trimmed.starts_with('#') {
        lines.push(tokenize_inline_command(trimmed)?);
    }
    Ok(lines)
}
