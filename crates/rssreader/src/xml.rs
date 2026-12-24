//! Pure `no_std + alloc` RSS 2.0, Atom 1.0, and OPML 2.0 XML parser & exporter.
//! Zero floating-point arithmetic, zero panics on malformed or untrusted input.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedFormat {
    Rss2,
    Atom1,
}

impl FeedFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rss2 => "RSS 2.0",
            Self::Atom1 => "Atom 1.0",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Rss2 => "rss2",
            Self::Atom1 => "atom1",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "atom1" | "atom" => Self::Atom1,
            _ => Self::Rss2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedArticle {
    pub guid: String,
    pub title: String,
    pub link: String,
    pub author: String,
    pub published: String,
    pub summary: String,
    pub content: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedFeed {
    pub format: FeedFormat,
    pub title: String,
    pub site_url: String,
    pub description: String,
    pub items: Vec<ParsedArticle>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpmlFeed {
    pub title: String,
    pub xml_url: String,
    pub html_url: String,
    pub category: String,
}

#[derive(Debug, Clone)]
struct XmlElem {
    attrs: Vec<(String, String)>,
    body: String,
}

impl XmlElem {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}

fn local_name(tag: &str) -> &str {
    match tag.rfind(':') {
        Some(idx) => &tag[idx + 1..],
        None => tag,
    }
}

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.')
}

/// Decodes common HTML/XML named entities and decimal/hex numeric character references.
pub fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(rel_semi) = bytes[i + 1..].iter().take(12).position(|&b| b == b';') {
                let entity = &input[i + 1..i + 1 + rel_semi];
                if let Some(decoded) = decode_single_entity(entity) {
                    out.push_str(decoded);
                    i += rel_semi + 2;
                    continue;
                }
                if let Some(ch) = decode_numeric_entity(entity) {
                    out.push(ch);
                    i += rel_semi + 2;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_single_entity(entity: &str) -> Option<&'static str> {
    match entity {
        "amp" => Some("&"),
        "lt" => Some("<"),
        "gt" => Some(">"),
        "quot" => Some("\""),
        "apos" | "#39" | "#039" => Some("'"),
        "nbsp" => Some(" "),
        "mdash" => Some("—"),
        "ndash" => Some("–"),
        "hellip" => Some("..."),
        "lsquo" | "rsquo" => Some("'"),
        "ldquo" | "rdquo" => Some("\""),
        "bull" => Some("*"),
        "middot" => Some("·"),
        "copy" => Some("(c)"),
        "rarr" => Some("->"),
        "larr" => Some("<-"),
        _ => None,
    }
}

fn decode_numeric_entity(entity: &str) -> Option<char> {
    let rest = entity.strip_prefix('#')?;
    let val = if let Some(hex) = rest.strip_prefix('x').or_else(|| rest.strip_prefix('X')) {
        u32::from_str_radix(hex, 16).ok()?
    } else {
        rest.parse::<u32>().ok()?
    };
    if val == 0 {
        return None;
    }
    char::from_u32(val)
}

/// Escapes special XML characters for safe OPML/XML output.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\r' | '\n' | '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Strips CDATA wrappers and decodes XML text, then turns HTML markup into clean readable paragraphs.
pub fn html_to_readable_text(raw: &str) -> String {
    let unescaped = extract_text_and_cdata(raw);
    let mut stripped = String::with_capacity(unescaped.len());
    let mut text_chunk = String::new();
    let bytes = unescaped.as_bytes();
    let mut i = 0usize;
    let mut skip_until_tag: Option<&'static str> = None;

    let flush_text = |chunk: &mut String, out: &mut String| {
        if !chunk.is_empty() {
            out.push_str(&decode_entities(chunk));
            chunk.clear();
        }
    };

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if unescaped[i..].starts_with("<!--") {
                flush_text(&mut text_chunk, &mut stripped);
                if let Some(end) = unescaped[i + 4..].find("-->") {
                    i = i + 4 + end + 3;
                    continue;
                } else {
                    break;
                }
            }
            if let Some(rel_gt) = find_tag_end(&unescaped[i..]) {
                flush_text(&mut text_chunk, &mut stripped);
                let tag_inner = unescaped[i + 1..i + rel_gt].trim();
                let is_closing = tag_inner.starts_with('/');
                let name_raw = tag_inner
                    .trim_start_matches('/')
                    .split(|c: char| c.is_ascii_whitespace() || c == '/')
                    .next()
                    .unwrap_or("");
                let name_lower = name_raw.to_ascii_lowercase();

                if let Some(skip_tag) = skip_until_tag {
                    if is_closing && name_lower == skip_tag {
                        skip_until_tag = None;
                    }
                    i += rel_gt + 1;
                    continue;
                }

                if !is_closing && name_lower == "script" {
                    skip_until_tag = Some("script");
                    i += rel_gt + 1;
                    continue;
                }
                if !is_closing && name_lower == "style" {
                    skip_until_tag = Some("style");
                    i += rel_gt + 1;
                    continue;
                }

                match name_lower.as_str() {
                    "br" | "hr" => {
                        push_newline(&mut stripped, 1);
                    }
                    "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "section"
                    | "article" => {
                        push_newline(&mut stripped, 2);
                    }
                    "blockquote" => {
                        push_newline(&mut stripped, 2);
                        if !is_closing {
                            stripped.push_str("> ");
                        }
                    }
                    "li" => {
                        if !is_closing {
                            push_newline(&mut stripped, 1);
                            stripped.push_str("- ");
                        } else {
                            push_newline(&mut stripped, 1);
                        }
                    }
                    _ => {}
                }
                i += rel_gt + 1;
                continue;
            }
        }

        if skip_until_tag.is_some() {
            let ch = unescaped[i..].chars().next().unwrap_or(' ');
            i += ch.len_utf8();
            continue;
        }

        let ch = unescaped[i..].chars().next().unwrap_or(' ');
        if ch == '\r' {
            i += 1;
            continue;
        }
        text_chunk.push(ch);
        i += ch.len_utf8();
    }

    flush_text(&mut text_chunk, &mut stripped);
    normalize_paragraphs(&stripped)
}

fn push_newline(buf: &mut String, count: usize) {
    let trailing = buf.bytes().rev().take_while(|&b| b == b'\n').count();
    for _ in trailing..count {
        if !buf.is_empty() {
            buf.push('\n');
        }
    }
}

fn normalize_paragraphs(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut blank_run = 0usize;
    for raw_line in input.split('\n') {
        let mut line = String::new();
        let mut prev_space = false;
        for ch in raw_line.trim().chars() {
            if ch.is_whitespace() {
                if !prev_space {
                    line.push(' ');
                    prev_space = true;
                }
            } else if !ch.is_control() {
                line.push(ch);
                prev_space = false;
            }
        }
        if line.is_empty() {
            blank_run += 1;
        } else {
            if !out.is_empty() {
                if blank_run > 0 {
                    out.push_str("\n\n");
                } else {
                    out.push('\n');
                }
            }
            out.push_str(&line);
            blank_run = 0;
        }
    }
    out
}

/// Extracts plain text from an XML element body, unwrapping `<![CDATA[...]]>` segments
/// and decoding XML entities outside CDATA.
pub fn extract_text_and_cdata(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while !rest.is_empty() {
        if let Some(pos) = rest.find("<![CDATA[") {
            if pos > 0 {
                out.push_str(&decode_entities(&rest[..pos]));
            }
            let after_start = &rest[pos + 9..];
            if let Some(end) = after_start.find("]]>") {
                out.push_str(&after_start[..end]);
                rest = &after_start[end + 3..];
            } else {
                out.push_str(after_start);
                break;
            }
        } else {
            out.push_str(&decode_entities(rest));
            break;
        }
    }
    out
}

fn plain_single_line(raw: &str) -> String {
    let text = extract_text_and_cdata(raw);
    let mut out = String::with_capacity(text.len());
    let mut prev_sp = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            if !prev_sp {
                out.push(' ');
                prev_sp = true;
            }
        } else if !ch.is_control() {
            out.push(ch);
            prev_sp = false;
        }
    }
    out
}

fn find_tag_end(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = 1usize;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => {
                if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'>' {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_attrs(attr_str: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = attr_str.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let k_start = i;
        while i < bytes.len() && is_name_char(bytes[i]) {
            i += 1;
        }
        if i == k_start {
            i += 1;
            continue;
        }
        let key = attr_str[k_start..i].to_string();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let val = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            let v_start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let raw_v = &attr_str[v_start..i];
            if i < bytes.len() {
                i += 1;
            }
            decode_entities(raw_v)
        } else {
            let v_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'/' {
                i += 1;
            }
            decode_entities(&attr_str[v_start..i])
        };
        attrs.push((key, val));
    }
    attrs
}

/// Finds all direct-level elements matching `target_local` inside `xml`, respecting nesting,
/// CDATA, and XML comments.
fn find_elements(xml: &str, target_local: &str) -> Vec<XmlElem> {
    let mut out = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if xml[i..].starts_with("<!--") {
            if let Some(end) = xml[i + 4..].find("-->") {
                i = i + 4 + end + 3;
                continue;
            }
            break;
        }
        if xml[i..].starts_with("<![CDATA[") {
            if let Some(end) = xml[i + 9..].find("]]>") {
                i = i + 9 + end + 3;
                continue;
            }
            break;
        }
        if xml[i..].starts_with("<?") {
            if let Some(end) = xml[i + 2..].find("?>") {
                i = i + 2 + end + 2;
                continue;
            }
            break;
        }
        if xml[i..].starts_with("<!") {
            if let Some(end) = find_tag_end(&xml[i..]) {
                i += end + 1;
                continue;
            }
            break;
        }
        let Some(rel_gt) = find_tag_end(&xml[i..]) else {
            break;
        };
        let open_inner = xml[i + 1..i + rel_gt].trim();
        if open_inner.starts_with('/') || open_inner.is_empty() {
            i += rel_gt + 1;
            continue;
        }
        let self_closing = open_inner.ends_with('/');
        let inner_clean = open_inner.trim_end_matches('/').trim();
        let name_end = inner_clean
            .bytes()
            .position(|b| !is_name_char(b))
            .unwrap_or(inner_clean.len());
        let full_name = &inner_clean[..name_end];
        let attr_part = &inner_clean[name_end..];
        let after_open = i + rel_gt + 1;

        let matches = local_name(full_name).eq_ignore_ascii_case(target_local)
            || full_name.eq_ignore_ascii_case(target_local);

        if self_closing {
            if matches {
                out.push(XmlElem {
                    attrs: parse_attrs(attr_part),
                    body: String::new(),
                });
            }
            i = after_open;
            continue;
        }

        if matches {
            let (body_end, next_pos) = find_matching_close(xml, after_open, full_name);
            out.push(XmlElem {
                attrs: parse_attrs(attr_part),
                body: xml[after_open..body_end].to_string(),
            });
            i = next_pos;
        } else {
            i = after_open;
        }
    }
    out
}

fn find_matching_close(xml: &str, start: usize, tag_name: &str) -> (usize, usize) {
    let bytes = xml.as_bytes();
    let mut i = start;
    let mut depth = 1usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if xml[i..].starts_with("<!--") {
            if let Some(end) = xml[i + 4..].find("-->") {
                i = i + 4 + end + 3;
                continue;
            }
            break;
        }
        if xml[i..].starts_with("<![CDATA[") {
            if let Some(end) = xml[i + 9..].find("]]>") {
                i = i + 9 + end + 3;
                continue;
            }
            break;
        }
        let Some(rel_gt) = find_tag_end(&xml[i..]) else {
            break;
        };
        let inner = xml[i + 1..i + rel_gt].trim();
        let after = i + rel_gt + 1;
        if let Some(close_rest) = inner.strip_prefix('/') {
            let cname = close_rest
                .split(|c: char| c.is_ascii_whitespace())
                .next()
                .unwrap_or("");
            if cname.eq_ignore_ascii_case(tag_name)
                || local_name(cname).eq_ignore_ascii_case(local_name(tag_name))
            {
                depth -= 1;
                if depth == 0 {
                    return (i, after);
                }
            }
        } else if !inner.ends_with('/') && !inner.starts_with('!') && !inner.starts_with('?') {
            let name_end = inner
                .bytes()
                .position(|b| !is_name_char(b))
                .unwrap_or(inner.len());
            let oname = &inner[..name_end];
            if oname.eq_ignore_ascii_case(tag_name)
                || local_name(oname).eq_ignore_ascii_case(local_name(tag_name))
            {
                depth += 1;
            }
        }
        i = after;
    }
    (xml.len(), xml.len())
}

fn first_elem_text(xml: &str, tag: &str) -> Option<String> {
    find_elements(xml, tag)
        .into_iter()
        .next()
        .map(|e| plain_single_line(&e.body))
        .filter(|s| !s.is_empty())
}

fn first_elem_body(xml: &str, tag: &str) -> Option<String> {
    find_elements(xml, tag)
        .into_iter()
        .next()
        .map(|e| e.body)
        .filter(|s| !s.trim().is_empty())
}

fn make_summary(content: &str) -> String {
    let mut out = String::new();
    let mut prev_sp = false;
    for ch in content.chars() {
        if out.chars().count() >= 180 {
            out.push_str("...");
            break;
        }
        if ch.is_whitespace() {
            if !prev_sp && !out.is_empty() {
                out.push(' ');
                prev_sp = true;
            }
        } else {
            out.push(ch);
            prev_sp = false;
        }
    }
    out
}

/// Formats common RSS RFC-2822 or Atom ISO-8601 dates into a concise human label like `Dec 24, 2026`.
pub fn format_short_date(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::from("Recent");
    }
    // ISO-8601: 2026-12-24T10:30:00Z
    if s.len() >= 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' {
        let year = &s[0..4];
        let month = match &s[5..7] {
            "01" => "Jan",
            "02" => "Feb",
            "03" => "Mar",
            "04" => "Apr",
            "05" => "May",
            "06" => "Jun",
            "07" => "Jul",
            "08" => "Aug",
            "09" => "Sep",
            "10" => "Oct",
            "11" => "Nov",
            "12" => "Dec",
            _ => &s[5..7],
        };
        let day = s[8..10].trim_start_matches('0');
        let day = if day.is_empty() { "1" } else { day };
        let mut out = String::new();
        out.push_str(month);
        out.push(' ');
        out.push_str(day);
        out.push_str(", ");
        out.push_str(year);
        return out;
    }
    // RFC-2822: Thu, 24 Dec 2026 09:15:00 GMT
    let after_comma = match s.find(',') {
        Some(idx) => s[idx + 1..].trim(),
        None => s,
    };
    let parts: Vec<&str> = after_comma.split_whitespace().collect();
    if parts.len() >= 3 && parts[0].bytes().all(|b| b.is_ascii_digit()) {
        let day = parts[0].trim_start_matches('0');
        let day = if day.is_empty() { parts[0] } else { day };
        let mut out = String::new();
        out.push_str(parts[1]);
        out.push(' ');
        out.push_str(day);
        out.push_str(", ");
        out.push_str(parts[2]);
        return out;
    }
    s.chars().take(18).collect()
}

/// Auto-detects and parses an RSS 2.0 or Atom 1.0 XML feed.
pub fn parse_feed_xml(xml: &str, fallback_url: &str) -> Result<ParsedFeed, &'static str> {
    let trimmed = xml.trim();
    if trimmed.is_empty() {
        return Err("empty feed response");
    }

    // Strip leading BOM if present
    let xml = trimmed.strip_prefix('\u{feff}').unwrap_or(trimmed);

    // Detect Atom vs RSS 2.0
    let atom_feeds = find_elements(xml, "feed");
    let rss_channels = find_elements(xml, "channel");

    if !rss_channels.is_empty() {
        parse_rss_channel(&rss_channels[0].body, xml, fallback_url)
    } else if !atom_feeds.is_empty() {
        parse_atom_feed(&atom_feeds[0].body, fallback_url)
    } else {
        Err("unrecognized XML (expected RSS 2.0 or Atom 1.0)")
    }
}

fn parse_rss_channel(channel_body: &str, full_xml: &str, fallback_url: &str) -> Result<ParsedFeed, &'static str> {
    let items_elems = {
        let direct = find_elements(channel_body, "item");
        if direct.is_empty() {
            find_elements(full_xml, "item")
        } else {
            direct
        }
    };

    // Strip out <item> blocks when reading channel header metadata so we don't pick item titles!
    let header_slice = match channel_body.find("<item") {
        Some(idx) => &channel_body[..idx],
        None => channel_body,
    };

    let title = first_elem_text(header_slice, "title")
        .unwrap_or_else(|| host_from_url(fallback_url));
    let site_url = first_elem_text(header_slice, "link")
        .unwrap_or_else(|| fallback_url.to_string());
    let description = first_elem_text(header_slice, "description").unwrap_or_default();

    let mut items = Vec::new();
    for (idx, item_el) in items_elems.iter().enumerate() {
        let b = &item_el.body;
        let it_title = first_elem_text(b, "title").unwrap_or_else(|| String::from("(Untitled)"));
        let it_link = first_elem_text(b, "link").unwrap_or_else(|| site_url.clone());
        let it_guid = first_elem_text(b, "guid").unwrap_or_else(|| {
            if !it_link.is_empty() {
                it_link.clone()
            } else {
                alloc::format!("{}#{}", fallback_url, idx)
            }
        });
        let it_author = first_elem_text(b, "dc:creator")
            .or_else(|| first_elem_text(b, "creator"))
            .or_else(|| first_elem_text(b, "author"))
            .unwrap_or_else(|| title.clone());
        let it_date = first_elem_text(b, "pubDate")
            .or_else(|| first_elem_text(b, "dc:date"))
            .or_else(|| first_elem_text(b, "date"))
            .map(|d| format_short_date(&d))
            .unwrap_or_else(|| String::from("Recent"));

        let encoded = first_elem_body(b, "content:encoded").or_else(|| first_elem_body(b, "encoded"));
        let desc = first_elem_body(b, "description");

        let content_raw = encoded.as_deref().or(desc.as_deref()).unwrap_or("");
        let content = html_to_readable_text(content_raw);
        let summary_src = desc
            .as_deref()
            .map(html_to_readable_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| content.clone());
        let summary = make_summary(&summary_src);

        let mut tags = Vec::new();
        for cat in find_elements(b, "category") {
            let t = plain_single_line(&cat.body);
            if !t.is_empty() && !tags.contains(&t) && tags.len() < 5 {
                tags.push(t);
            }
        }

        items.push(ParsedArticle {
            guid: it_guid,
            title: it_title,
            link: it_link,
            author: it_author,
            published: it_date,
            summary,
            content: if content.is_empty() {
                String::from("No article summary was provided in this RSS item.")
            } else {
                content
            },
            tags,
        });
    }

    Ok(ParsedFeed {
        format: FeedFormat::Rss2,
        title,
        site_url,
        description,
        items,
    })
}

fn parse_atom_feed(feed_body: &str, fallback_url: &str) -> Result<ParsedFeed, &'static str> {
    let entries = find_elements(feed_body, "entry");
    let header_slice = match feed_body.find("<entry") {
        Some(idx) => &feed_body[..idx],
        None => feed_body,
    };

    let title = first_elem_text(header_slice, "title")
        .unwrap_or_else(|| host_from_url(fallback_url));
    let description = first_elem_text(header_slice, "subtitle").unwrap_or_default();
    let site_url = pick_atom_link(header_slice).unwrap_or_else(|| fallback_url.to_string());

    let mut items = Vec::new();
    for (idx, entry_el) in entries.iter().enumerate() {
        let b = &entry_el.body;
        let it_title = first_elem_text(b, "title").unwrap_or_else(|| String::from("(Untitled)"));
        let it_link = pick_atom_link(b).unwrap_or_else(|| site_url.clone());
        let it_guid = first_elem_text(b, "id").unwrap_or_else(|| {
            if !it_link.is_empty() {
                it_link.clone()
            } else {
                alloc::format!("{}#entry-{}", fallback_url, idx)
            }
        });
        let it_author = find_elements(b, "author")
            .into_iter()
            .next()
            .and_then(|a| first_elem_text(&a.body, "name").or_else(|| {
                let plain = plain_single_line(&a.body);
                (!plain.is_empty()).then_some(plain)
            }))
            .unwrap_or_else(|| title.clone());
        let it_date = first_elem_text(b, "published")
            .or_else(|| first_elem_text(b, "updated"))
            .map(|d| format_short_date(&d))
            .unwrap_or_else(|| String::from("Recent"));

        let content_el = first_elem_body(b, "content");
        let summary_el = first_elem_body(b, "summary");
        let content_raw = content_el.as_deref().or(summary_el.as_deref()).unwrap_or("");
        let content = html_to_readable_text(content_raw);
        let summary_src = summary_el
            .as_deref()
            .map(html_to_readable_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| content.clone());
        let summary = make_summary(&summary_src);

        let mut tags = Vec::new();
        for cat in find_elements(b, "category") {
            let t = cat
                .attr("label")
                .or_else(|| cat.attr("term"))
                .map(|s| plain_single_line(s))
                .unwrap_or_else(|| plain_single_line(&cat.body));
            if !t.is_empty() && !tags.contains(&t) && tags.len() < 5 {
                tags.push(t);
            }
        }

        items.push(ParsedArticle {
            guid: it_guid,
            title: it_title,
            link: it_link,
            author: it_author,
            published: it_date,
            summary,
            content: if content.is_empty() {
                String::from("No content body was provided in this Atom entry.")
            } else {
                content
            },
            tags,
        });
    }

    Ok(ParsedFeed {
        format: FeedFormat::Atom1,
        title,
        site_url,
        description,
        items,
    })
}

fn pick_atom_link(xml: &str) -> Option<String> {
    let links = find_elements(xml, "link");
    // Prefer rel="alternate" (or missing rel, which defaults to alternate per RFC 4287)
    for l in &links {
        let rel = l.attr("rel").unwrap_or("alternate");
        if rel.eq_ignore_ascii_case("alternate") {
            if let Some(href) = l.attr("href") {
                let h = href.trim();
                if !h.is_empty() {
                    return Some(h.to_string());
                }
            }
        }
    }
    for l in &links {
        if let Some(href) = l.attr("href") {
            let h = href.trim();
            if !h.is_empty() {
                return Some(h.to_string());
            }
        }
        let body = plain_single_line(&l.body);
        if !body.is_empty() {
            return Some(body);
        }
    }
    None
}

pub fn host_from_url(url: &str) -> String {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let host = rest.split('/').next().unwrap_or(rest).trim();
    if host.is_empty() {
        String::from("Custom Feed")
    } else {
        host.to_string()
    }
}

/// Exports a list of feed subscriptions as a standard OPML 2.0 XML document.
pub fn export_opml(feeds: &[OpmlFeed]) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<opml version=\"2.0\">\n");
    out.push_str("  <head>\n");
    out.push_str("    <title>FreeModOS RSS Reader Subscriptions</title>\n");
    out.push_str("  </head>\n");
    out.push_str("  <body>\n");
    for f in feeds {
        let title = escape_xml(&f.title);
        let xml_url = escape_xml(&f.xml_url);
        let html_url = escape_xml(&f.html_url);
        let cat = escape_xml(&f.category);
        out.push_str("    <outline type=\"rss\" text=\"");
        out.push_str(&title);
        out.push_str("\" title=\"");
        out.push_str(&title);
        out.push_str("\" xmlUrl=\"");
        out.push_str(&xml_url);
        out.push_str("\" htmlUrl=\"");
        out.push_str(&html_url);
        if !cat.is_empty() {
            out.push_str("\" category=\"");
            out.push_str(&cat);
        }
        out.push_str("\"/>\n");
    }
    out.push_str("  </body>\n");
    out.push_str("</opml>\n");
    out
}

/// Parses an OPML 1.0/2.0 XML document (supports both flat outlines and nested category folders).
pub fn parse_opml(xml: &str) -> Vec<OpmlFeed> {
    let mut out = Vec::new();
    let body = find_elements(xml, "body")
        .into_iter()
        .next()
        .map(|b| b.body)
        .unwrap_or_else(|| xml.to_string());
    collect_opml_outlines(&body, "", &mut out);
    out
}

fn collect_opml_outlines(xml: &str, parent_category: &str, out: &mut Vec<OpmlFeed>) {
    for el in find_elements(xml, "outline") {
        let xml_url = el
            .attr("xmlUrl")
            .or_else(|| el.attr("xmlurl"))
            .or_else(|| el.attr("url"))
            .map(|s| s.trim())
            .unwrap_or("");
        let title = el
            .attr("title")
            .or_else(|| el.attr("text"))
            .map(|s| s.trim())
            .unwrap_or("");
        let html_url = el
            .attr("htmlUrl")
            .or_else(|| el.attr("htmlurl"))
            .map(|s| s.trim())
            .unwrap_or("");
        let cat = el
            .attr("category")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(parent_category);

        if !xml_url.is_empty() {
            let final_title = if title.is_empty() {
                host_from_url(xml_url)
            } else {
                title.to_string()
            };
            let final_cat = if cat.is_empty() {
                String::from("General")
            } else {
                cat.to_string()
            };
            if !out.iter().any(|existing| existing.xml_url == xml_url) {
                out.push(OpmlFeed {
                    title: final_title,
                    xml_url: xml_url.to_string(),
                    html_url: html_url.to_string(),
                    category: final_cat,
                });
            }
        } else if !el.body.trim().is_empty() {
            let folder = if !title.is_empty() { title } else { parent_category };
            collect_opml_outlines(&el.body, folder, out);
        }
    }
}
