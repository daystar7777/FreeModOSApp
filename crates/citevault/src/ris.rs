//! CiteVault — Real RIS (`.ris`) Parser & Serializer.
//!
//! Handles standard Research Information Systems tags:
//! `TY  - JOUR/CONF/BOOK/GEN`, `ID  -`, `AU  -`, `TI  -`, `JO  -`, `PY  -`,
//! `VL  -`, `SP  -`, `EP  -`, `DO  -`, `UR  -`, `KW  -`, `AB  -`, `N1  -`, `ER  -`.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use crate::model::{
    normalize_pages_split, split_authors, strip_tex_braces, Collection, EntryType, PaperEntry,
    ReadStatus,
};

fn parse_ris_year(val: &str) -> u16 {
    let mut acc = 0u32;
    let mut digits = 0u32;
    for b in val.bytes() {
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

/// Parse an RIS `.ris` file into `PaperEntry` records.
pub fn parse_ris(input: &str, start_id: u32) -> Vec<PaperEntry> {
    let mut out = Vec::new();
    let mut next_id = start_id.max(1);

    let mut in_record = false;
    let mut entry_type = EntryType::Misc;
    let mut citekey = String::new();
    let mut authors: Vec<String> = Vec::new();
    let mut title = String::new();
    let mut venue = String::new();
    let mut year = 0u16;
    let mut volume = String::new();
    let mut start_page = String::new();
    let mut end_page = String::new();
    let mut doi = String::new();
    let mut url = String::new();
    let mut abstract_text = String::new();
    let mut tags: Vec<String> = Vec::new();
    let mut notes = String::new();

    let flush_record = |out: &mut Vec<PaperEntry>,
                        next_id: &mut u32,
                        entry_type: EntryType,
                        citekey: &mut String,
                        authors: &mut Vec<String>,
                        title: &mut String,
                        venue: &mut String,
                        year: &mut u16,
                        volume: &mut String,
                        start_page: &mut String,
                        end_page: &mut String,
                        doi: &mut String,
                        url: &mut String,
                        abstract_text: &mut String,
                        tags: &mut Vec<String>,
                        notes: &mut String| {
        if title.is_empty() && authors.is_empty() && citekey.is_empty() {
            return;
        }
        let pages = if !start_page.is_empty() && !end_page.is_empty() {
            format!("{start_page}-{end_page}")
        } else if !start_page.is_empty() {
            start_page.clone()
        } else {
            end_page.clone()
        };
        let col = infer_collection(tags, title, venue);
        let mut entry = PaperEntry {
            id: *next_id,
            entry_type,
            citekey: core::mem::take(citekey),
            title: core::mem::take(title),
            authors: authors.join(" and "),
            venue: core::mem::take(venue),
            year: *year,
            volume: core::mem::take(volume),
            pages,
            doi: core::mem::take(doi),
            url: core::mem::take(url),
            abstract_text: core::mem::take(abstract_text),
            tags: core::mem::take(tags),
            collection: col,
            status: ReadStatus::Unread,
            starred: false,
            notes: core::mem::take(notes),
        };
        authors.clear();
        *year = 0;
        start_page.clear();
        end_page.clear();
        if entry.citekey.is_empty() {
            entry.citekey = entry.generate_citekey();
        }
        out.push(entry);
        *next_id = next_id.saturating_add(1);
    };

    for raw_line in input.lines() {
        let line = raw_line.trim_end_matches('\r');
        // Standard RIS line: `XX  - value` (or `ER  -`)
        let bytes = line.as_bytes();
        let is_tag_line = bytes.len() >= 5
            && bytes[0].is_ascii_alphanumeric()
            && bytes[1].is_ascii_alphanumeric()
            && bytes[2] == b' '
            && bytes[3] == b' '
            && bytes[4] == b'-';

        if !is_tag_line {
            continue;
        }
        let tag = &line[0..2];
        let val = if line.len() > 5 { line[5..].trim() } else { "" };

        match tag {
            "TY" => {
                if in_record {
                    flush_record(
                        &mut out,
                        &mut next_id,
                        entry_type,
                        &mut citekey,
                        &mut authors,
                        &mut title,
                        &mut venue,
                        &mut year,
                        &mut volume,
                        &mut start_page,
                        &mut end_page,
                        &mut doi,
                        &mut url,
                        &mut abstract_text,
                        &mut tags,
                        &mut notes,
                    );
                }
                in_record = true;
                entry_type = EntryType::from_ris_type(val);
            }
            "ER" => {
                if in_record {
                    flush_record(
                        &mut out,
                        &mut next_id,
                        entry_type,
                        &mut citekey,
                        &mut authors,
                        &mut title,
                        &mut venue,
                        &mut year,
                        &mut volume,
                        &mut start_page,
                        &mut end_page,
                        &mut doi,
                        &mut url,
                        &mut abstract_text,
                        &mut tags,
                        &mut notes,
                    );
                    in_record = false;
                }
            }
            _ if in_record => match tag {
                "ID" => {
                    if !val.is_empty() {
                        citekey = val.to_string();
                    }
                }
                "AU" | "A1" => {
                    if !val.is_empty() {
                        authors.push(val.to_string());
                    }
                }
                "TI" | "T1" => {
                    if title.is_empty() && !val.is_empty() {
                        title = val.to_string();
                    }
                }
                "JO" | "JF" | "T2" | "BT" | "PB" => {
                    if venue.is_empty() || tag == "JO" || tag == "JF" {
                        if !val.is_empty() {
                            venue = val.to_string();
                        }
                    }
                }
                "PY" | "Y1" => {
                    let y = parse_ris_year(val);
                    if y > 0 {
                        year = y;
                    }
                }
                "VL" => {
                    if !val.is_empty() {
                        volume = val.to_string();
                    }
                }
                "SP" => {
                    if !val.is_empty() {
                        start_page = val.to_string();
                    }
                }
                "EP" => {
                    if !val.is_empty() {
                        end_page = val.to_string();
                    }
                }
                "DO" => {
                    if !val.is_empty() {
                        doi = val.to_string();
                    }
                }
                "UR" => {
                    if !val.is_empty() {
                        url = val.to_string();
                    }
                }
                "AB" | "N2" => {
                    if !val.is_empty() {
                        if !abstract_text.is_empty() {
                            abstract_text.push(' ');
                        }
                        abstract_text.push_str(val);
                    }
                }
                "KW" => {
                    let t = val.to_ascii_lowercase();
                    if !t.is_empty() && !tags.contains(&t) {
                        tags.push(t);
                    }
                }
                "N1" => {
                    if !val.is_empty() {
                        if !notes.is_empty() {
                            notes.push(' ');
                        }
                        notes.push_str(val);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    if in_record {
        flush_record(
            &mut out,
            &mut next_id,
            entry_type,
            &mut citekey,
            &mut authors,
            &mut title,
            &mut venue,
            &mut year,
            &mut volume,
            &mut start_page,
            &mut end_page,
            &mut doi,
            &mut url,
            &mut abstract_text,
            &mut tags,
            &mut notes,
        );
    }

    out
}

/// Serialize a single `PaperEntry` into standard RIS lines.
pub fn serialize_ris_entry(entry: &PaperEntry) -> String {
    let mut out = String::with_capacity(384);
    out.push_str(&format!("TY  - {}\n", entry.entry_type.ris_type()));
    if !entry.citekey.trim().is_empty() {
        out.push_str(&format!("ID  - {}\n", entry.citekey.trim()));
    }
    for au in split_authors(&entry.authors) {
        let clean = strip_tex_braces(&au);
        if !clean.is_empty() {
            out.push_str(&format!("AU  - {clean}\n"));
        }
    }
    let title = entry.display_title();
    if !title.is_empty() {
        out.push_str(&format!("TI  - {title}\n"));
    }
    let venue = entry.display_venue();
    if !venue.is_empty() {
        out.push_str(&format!("JO  - {venue}\n"));
    }
    if entry.year > 0 {
        out.push_str(&format!("PY  - {}\n", entry.year));
    }
    if !entry.volume.trim().is_empty() {
        out.push_str(&format!("VL  - {}\n", entry.volume.trim()));
    }
    if !entry.pages.trim().is_empty() {
        let (sp, ep) = normalize_pages_split(&entry.pages);
        if !sp.is_empty() {
            out.push_str(&format!("SP  - {sp}\n"));
        }
        if !ep.is_empty() {
            out.push_str(&format!("EP  - {ep}\n"));
        }
    }
    if !entry.doi.trim().is_empty() {
        out.push_str(&format!("DO  - {}\n", entry.doi.trim()));
    }
    if !entry.url.trim().is_empty() {
        out.push_str(&format!("UR  - {}\n", entry.url.trim()));
    }
    for kw in &entry.tags {
        if !kw.trim().is_empty() {
            out.push_str(&format!("KW  - {}\n", kw.trim()));
        }
    }
    if !entry.abstract_text.trim().is_empty() {
        let clean = entry.abstract_text.replace(['\r', '\n'], " ");
        out.push_str(&format!("AB  - {}\n", clean.trim()));
    }
    if !entry.notes.trim().is_empty() {
        let clean = entry.notes.replace(['\r', '\n'], " ");
        out.push_str(&format!("N1  - {}\n", clean.trim()));
    }
    out.push_str("ER  -\n");
    out
}

/// Serialize a slice of `PaperEntry` records into a standard `.ris` database file.
pub fn serialize_ris(entries: &[PaperEntry]) -> String {
    let mut out = String::with_capacity(entries.len() * 384);
    for (i, e) in entries.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&serialize_ris_entry(e));
    }
    out
}
