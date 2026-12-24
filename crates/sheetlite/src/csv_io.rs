//! RFC 4180 CSV & TSV parser/serializer plus SheetLite workbook (`.slw`) persistence format.

use alloc::{format, string::String, vec::Vec};

/// Auto-detect delimiter (`\t` vs `,`) from the first few non-empty lines.
pub fn detect_delimiter(text: &str) -> char {
    let mut tabs = 0usize;
    let mut commas = 0usize;
    for line in text.lines().take(8) {
        if line.trim().is_empty() {
            continue;
        }
        let mut in_quotes = false;
        for ch in line.chars() {
            match ch {
                '"' => in_quotes = !in_quotes,
                '\t' if !in_quotes => tabs += 1,
                ',' if !in_quotes => commas += 1,
                _ => {}
            }
        }
    }
    if tabs > commas {
        '\t'
    } else {
        ','
    }
}

/// Parse RFC 4180 delimited text (CSV or TSV) into rows of cell strings.
pub fn parse_delimited(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let clean = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = clean.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else if ch == '"' && field.is_empty() {
            in_quotes = true;
        } else if ch == delimiter {
            row.push(core::mem::take(&mut field));
        } else if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(core::mem::take(&mut field));
            rows.push(core::mem::take(&mut row));
        } else if ch == '\n' {
            row.push(core::mem::take(&mut field));
            rows.push(core::mem::take(&mut row));
        } else {
            field.push(ch);
        }
    }

    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }

    // Drop trailing completely empty rows
    while let Some(last) = rows.last() {
        if last.iter().all(|c| c.is_empty()) {
            rows.pop();
        } else {
            break;
        }
    }
    rows
}

/// Serialize a 2D table into clean RFC 4180 CSV or TSV text.
pub fn serialize_delimited(rows: &[Vec<String>], delimiter: char) -> String {
    // Find bounding non-empty dimensions
    let mut max_row = 0usize;
    let mut max_col = 0usize;
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if !cell.is_empty() {
                max_row = max_row.max(r + 1);
                max_col = max_col.max(c + 1);
            }
        }
    }
    if max_row == 0 || max_col == 0 {
        return String::new();
    }

    let mut out = String::new();
    for row in rows.iter().take(max_row) {
        for c in 0..max_col {
            if c > 0 {
                out.push(delimiter);
            }
            let val = row.get(c).map(|s| s.as_str()).unwrap_or("");
            let needs_quote = val.contains(delimiter)
                || val.contains('"')
                || val.contains('\n')
                || val.contains('\r');
            if needs_quote {
                out.push('"');
                for ch in val.chars() {
                    if ch == '"' {
                        out.push('"');
                    }
                    out.push(ch);
                }
                out.push('"');
            } else {
                out.push_str(val);
            }
        }
        out.push('\n');
    }
    out
}

/// Escape single-line text for `.slw` workbook records (`\\`, `\n`, `\t`).
pub fn escape_record(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

/// Unescape single-line `.slw` record text.
pub fn unescape_record(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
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

/// Make a safe lowercase filename stem (`[a-z0-9_-]`) from any sheet name.
pub fn slugify_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == ' ' || ch == '-' || ch == '_') && !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
        if out.len() >= 24 {
            break;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        String::from("sheet")
    } else {
        out
    }
}

/// Format a byte count cleanly for status bar notifications.
pub fn format_bytes(n: usize) -> String {
    if n < 1024 {
        format!("{n} B")
    } else {
        let kb_tenths = (n * 10 + 512) / 1024;
        format!("{}.{} KiB", kb_tenths / 10, kb_tenths % 10)
    }
}
