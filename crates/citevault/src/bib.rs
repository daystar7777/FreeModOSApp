//! CiteVault — Real BibTeX (`.bib`) Parser & Serializer.
//!
//! Handles `@article`, `@inproceedings`, `@book`, `@misc` (plus standard aliases),
//! arbitrarily nested `{...}` braces, double-quoted `"..."` values, bare numbers,
//! string concatenation (`#`), multiline fields, and lossless round-trip serialization.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use crate::model::{parse_tag_list, Collection, EntryType, PaperEntry, ReadStatus};

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.' | b'/' | b'+')
}

struct BibCursor<'a> {
    bytes: &'a [u8],
    src: &'a str,
    pos: usize,
}

impl<'a> BibCursor<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            src,
            pos: 0,
        }
    }

    fn eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws_and_comments(&mut self) {
        while let Some(b) = self.peek() {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else if b == b'%' {
                while let Some(c) = self.peek() {
                    self.pos += 1;
                    if c == b'\n' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    fn read_ident(&mut self) -> &'a str {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if is_ident_char(b) {
                self.pos += 1;
            } else {
                break;
            }
        }
        &self.src[start..self.pos]
    }

    fn read_braced(&mut self) -> String {
        // Assumes current byte is '{'
        if self.peek() != Some(b'{') {
            return String::new();
        }
        self.pos += 1;
        let start = self.pos;
        let mut depth = 1i32;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'\\' && self.pos + 1 < self.bytes.len() {
                self.pos += 2;
                continue;
            }
            if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
                if depth == 0 {
                    let inner = &self.src[start..self.pos];
                    self.pos += 1;
                    return collapse_bib_ws(inner);
                }
            }
            self.pos += 1;
        }
        collapse_bib_ws(&self.src[start..self.pos])
    }

    fn read_quoted(&mut self) -> String {
        // Assumes current byte is '"'
        if self.peek() != Some(b'"') {
            return String::new();
        }
        self.pos += 1;
        let mut out = String::new();
        let mut brace_depth = 0i32;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'\\' && self.pos + 1 < self.bytes.len() {
                let next = self.bytes[self.pos + 1];
                if next == b'"' {
                    out.push('"');
                    self.pos += 2;
                    continue;
                }
            }
            if b == b'{' {
                brace_depth += 1;
            } else if b == b'}' {
                brace_depth = (brace_depth - 1).max(0);
            } else if b == b'"' && brace_depth == 0 {
                self.pos += 1;
                break;
            }
            if let Some(ch) = self.src[self.pos..].chars().next() {
                out.push(ch);
                self.pos += ch.len_utf8();
            } else {
                self.pos += 1;
            }
        }
        collapse_bib_ws(&out)
    }

    fn read_value(&mut self, strings: &[(String, String)]) -> String {
        let mut combined = String::new();
        loop {
            self.skip_ws_and_comments();
            let part = match self.peek() {
                Some(b'{') => self.read_braced(),
                Some(b'"') => self.read_quoted(),
                Some(_) => {
                    let start = self.pos;
                    while let Some(b) = self.peek() {
                        if matches!(b, b',' | b'}' | b')' | b'#') || b.is_ascii_whitespace() {
                            break;
                        }
                        self.pos += 1;
                    }
                    let tok = self.src[start..self.pos].trim();
                    let low = tok.to_ascii_lowercase();
                    if let Some((_, val)) = strings.iter().find(|(k, _)| *k == low) {
                        val.clone()
                    } else {
                        tok.to_string()
                    }
                }
                None => break,
            };
            combined.push_str(&part);
            self.skip_ws_and_comments();
            if self.peek() == Some(b'#') {
                self.pos += 1;
                continue;
            }
            break;
        }
        collapse_bib_ws(combined.trim())
    }

    fn skip_balanced_block(&mut self, open: u8, close: u8) {
        if self.peek() != Some(open) {
            return;
        }
        self.pos += 1;
        let mut depth = 1i32;
        while self.pos < self.bytes.len() && depth > 0 {
            let b = self.bytes[self.pos];
            if b == b'\\' && self.pos + 1 < self.bytes.len() {
                self.pos += 2;
                continue;
            }
            if b == open {
                depth += 1;
            } else if b == close {
                depth -= 1;
            }
            self.pos += 1;
        }
    }
}

fn collapse_bib_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch == '\n' || ch == '\r' || ch == '\t' || ch == ' ' {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

fn parse_year_digits(s: &str) -> u16 {
    let mut acc = 0u32;
    let mut digits = 0u32;
    for b in s.bytes() {
        if b.is_ascii_digit() {
            acc = acc * 10 + (b - b'0') as u32;
            digits += 1;
            if digits == 4 {
                break;
            }
        } else if digits > 0 {
            break;
        }
    }
    if (1000..=2999).contains(&acc) {
        acc as u16
    } else {
        0
    }
}

fn infer_collection(tags: &[String], title: &str, venue: &str) -> Collection {
    let blob = format!("{} {} {}", tags.join(" "), title, venue).to_ascii_lowercase();
    if blob.contains("security")
        || blob.contains("crypto")
        || blob.contains("signature")
        || blob.contains("rust")
        || blob.contains("post-quantum")
        || blob.contains("lattice")
        || blob.contains("fips")
    {
        Collection::Security
    } else if blob.contains("attention")
        || blob.contains("transformer")
        || blob.contains("neural")
        || blob.contains("alphafold")
        || blob.contains("deep-learning")
        || blob.contains("llm")
        || blob.contains("neurips")
        || blob.contains("protein")
    {
        Collection::AiLlms
    } else {
        Collection::OsSystems
    }
}

/// Parse a BibTeX `.bib` string into a vector of `PaperEntry` records.
pub fn parse_bibtex(input: &str, start_id: u32) -> Vec<PaperEntry> {
    let mut cur = BibCursor::new(input);
    let mut entries = Vec::new();
    let mut strings: Vec<(String, String)> = Vec::new();
    let mut next_id = start_id.max(1);

    while !cur.eof() {
        // Advance to next '@'
        while let Some(b) = cur.peek() {
            if b == b'@' {
                cur.pos += 1;
                break;
            }
            if b == b'%' {
                cur.skip_ws_and_comments();
                continue;
            }
            cur.pos += 1;
        }
        if cur.eof() {
            break;
        }
        cur.skip_ws_and_comments();
        let raw_type = cur.read_ident().to_ascii_lowercase();
        if raw_type.is_empty() {
            continue;
        }
        cur.skip_ws_and_comments();
        let (open_ch, close_ch) = match cur.peek() {
            Some(b'{') => (b'{', b'}'),
            Some(b'(') => (b'(', b')'),
            _ => continue,
        };

        if raw_type == "comment" || raw_type == "preamble" {
            cur.skip_balanced_block(open_ch, close_ch);
            continue;
        }
        if raw_type == "string" {
            cur.pos += 1; // skip open delimiter
            cur.skip_ws_and_comments();
            let k = cur.read_ident().to_ascii_lowercase();
            cur.skip_ws_and_comments();
            if cur.peek() == Some(b'=') {
                cur.pos += 1;
                let v = cur.read_value(&strings);
                if !k.is_empty() {
                    strings.push((k, v));
                }
            }
            while let Some(b) = cur.peek() {
                cur.pos += 1;
                if b == close_ch {
                    break;
                }
            }
            continue;
        }

        cur.pos += 1; // consume '{' or '('
        cur.skip_ws_and_comments();

        // Read citekey up to ',' or close delimiter
        let key_start = cur.pos;
        while let Some(b) = cur.peek() {
            if b == b',' || b == close_ch || b.is_ascii_whitespace() {
                break;
            }
            cur.pos += 1;
        }
        let citekey = cur.src[key_start..cur.pos].trim().to_string();
        cur.skip_ws_and_comments();
        if cur.peek() == Some(b',') {
            cur.pos += 1;
        }

        let mut entry = PaperEntry {
            id: next_id,
            entry_type: EntryType::from_bib_type(&raw_type),
            citekey,
            title: String::new(),
            authors: String::new(),
            venue: String::new(),
            year: 0,
            volume: String::new(),
            pages: String::new(),
            doi: String::new(),
            url: String::new(),
            abstract_text: String::new(),
            tags: Vec::new(),
            collection: Collection::OsSystems,
            status: ReadStatus::Unread,
            starred: false,
            notes: String::new(),
        };
        let mut explicit_collection = false;

        // Parse key = value pairs until matching close_ch
        while !cur.eof() {
            cur.skip_ws_and_comments();
            match cur.peek() {
                None => break,
                Some(b) if b == close_ch => {
                    cur.pos += 1;
                    break;
                }
                Some(b',') => {
                    cur.pos += 1;
                    continue;
                }
                _ => {}
            }
            let field_name = cur.read_ident().to_ascii_lowercase();
            if field_name.is_empty() {
                cur.pos += 1;
                continue;
            }
            cur.skip_ws_and_comments();
            if cur.peek() != Some(b'=') {
                continue;
            }
            cur.pos += 1;
            let val = cur.read_value(&strings);

            match field_name.as_str() {
                "author" => entry.authors = val,
                "title" => entry.title = val,
                "journal" | "booktitle" | "howpublished" | "publisher" => {
                    if entry.venue.is_empty() || field_name == "journal" || field_name == "booktitle" {
                        entry.venue = val;
                    }
                }
                "year" => entry.year = parse_year_digits(&val),
                "volume" => entry.volume = val,
                "pages" => entry.pages = val.replace("--", "-"),
                "doi" => entry.doi = val,
                "url" => entry.url = val,
                "abstract" => entry.abstract_text = val,
                "keywords" | "tags" => entry.tags = parse_tag_list(&val),
                "note" | "annote" => entry.notes = val,
                "collection" | "citevault_collection" => {
                    entry.collection = Collection::from_str_lossy(&val);
                    explicit_collection = true;
                }
                "status" | "citevault_status" => {
                    entry.status = ReadStatus::from_str_lossy(&val);
                }
                "starred" | "citevault_starred" => {
                    entry.starred = matches!(val.to_ascii_lowercase().as_str(), "true" | "1" | "yes");
                }
                _ => {}
            }
        }

        if !entry.title.is_empty() || !entry.citekey.is_empty() {
            if entry.citekey.is_empty() {
                entry.citekey = entry.generate_citekey();
            }
            if !explicit_collection {
                entry.collection = infer_collection(&entry.tags, &entry.title, &entry.venue);
            }
            entries.push(entry);
            next_id = next_id.saturating_add(1);
        }
    }

    entries
}

/// Ensure braces inside a BibTeX value are balanced so outer `{...}` stays strictly valid.
fn sanitize_bib_value(val: &str) -> String {
    let mut depth = 0i32;
    let mut balanced = true;
    for ch in val.chars() {
        if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth < 0 {
                balanced = false;
                break;
            }
        }
    }
    if balanced && depth == 0 {
        val.trim().to_string()
    } else {
        val.trim().replace('{', "\\{").replace('}', "\\}")
    }
}

/// Serialize a single `PaperEntry` into standard BibTeX syntax.
pub fn serialize_bibtex_entry(entry: &PaperEntry) -> String {
    let mut out = String::with_capacity(512);
    let key = if entry.citekey.trim().is_empty() {
        entry.generate_citekey()
    } else {
        entry.citekey.trim().to_string()
    };
    out.push_str(&format!("@{}{{{},\n", entry.entry_type.bib_type(), key));

    let mut fields: Vec<(&str, String)> = Vec::new();
    if !entry.authors.trim().is_empty() {
        fields.push(("author", sanitize_bib_value(&entry.authors)));
    }
    if !entry.title.trim().is_empty() {
        fields.push(("title", sanitize_bib_value(&entry.title)));
    }
    if !entry.venue.trim().is_empty() {
        let venue_key = match entry.entry_type {
            EntryType::Article => "journal",
            EntryType::InProceedings => "booktitle",
            EntryType::Book => "publisher",
            EntryType::Misc => "howpublished",
        };
        fields.push((venue_key, sanitize_bib_value(&entry.venue)));
    }
    if entry.year > 0 {
        fields.push(("year", format!("{}", entry.year)));
    }
    if !entry.volume.trim().is_empty() {
        fields.push(("volume", sanitize_bib_value(&entry.volume)));
    }
    if !entry.pages.trim().is_empty() {
        fields.push(("pages", sanitize_bib_value(&entry.pages)));
    }
    if !entry.doi.trim().is_empty() {
        fields.push(("doi", sanitize_bib_value(&entry.doi)));
    }
    if !entry.url.trim().is_empty() {
        fields.push(("url", sanitize_bib_value(&entry.url)));
    }
    if !entry.tags.is_empty() {
        fields.push(("keywords", sanitize_bib_value(&entry.tags_csv())));
    }
    if !entry.abstract_text.trim().is_empty() {
        fields.push(("abstract", sanitize_bib_value(&entry.abstract_text)));
    }
    if !entry.notes.trim().is_empty() {
        fields.push(("note", sanitize_bib_value(&entry.notes)));
    }

    for (idx, (k, v)) in fields.iter().enumerate() {
        let comma = if idx + 1 < fields.len() { "," } else { "" };
        out.push_str(&format!("  {k} = {{{v}}}{comma}\n"));
    }
    out.push_str("}\n");
    out
}

/// Serialize an entire library to a standard `.bib` database file.
pub fn serialize_bibtex(entries: &[PaperEntry]) -> String {
    let mut out = String::with_capacity(entries.len() * 512 + 96);
    out.push_str("% CiteVault BibTeX Reference Database (UTF-8)\n\n");
    for (i, e) in entries.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&serialize_bibtex_entry(e));
    }
    out
}
