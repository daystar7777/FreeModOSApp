//! CiteVault — Core pure-integer academic reference data model.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryType {
    Article,
    InProceedings,
    Book,
    Misc,
}

impl EntryType {
    pub const fn bib_type(self) -> &'static str {
        match self {
            Self::Article => "article",
            Self::InProceedings => "inproceedings",
            Self::Book => "book",
            Self::Misc => "misc",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Article => "@article",
            Self::InProceedings => "@inproc",
            Self::Book => "@book",
            Self::Misc => "@misc",
        }
    }

    pub const fn ris_type(self) -> &'static str {
        match self {
            Self::Article => "JOUR",
            Self::InProceedings => "CONF",
            Self::Book => "BOOK",
            Self::Misc => "GEN",
        }
    }

    pub fn from_bib_type(raw: &str) -> Self {
        let low = raw.trim().to_ascii_lowercase();
        match low.as_str() {
            "article" => Self::Article,
            "inproceedings" | "conference" | "proceedings" => Self::InProceedings,
            "book" | "inbook" | "incollection" | "booklet" => Self::Book,
            _ => Self::Misc,
        }
    }

    pub fn from_ris_type(raw: &str) -> Self {
        let up = raw.trim().to_ascii_uppercase();
        match up.as_str() {
            "JOUR" | "EJOUR" | "JFULL" | "MGZN" => Self::Article,
            "CONF" | "CPAPER" => Self::InProceedings,
            "BOOK" | "EBOOK" | "CHAP" | "ECHAP" => Self::Book,
            _ => Self::Misc,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Article => Self::InProceedings,
            Self::InProceedings => Self::Book,
            Self::Book => Self::Misc,
            Self::Misc => Self::Article,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadStatus {
    Unread,
    Reading,
    Done,
}

impl ReadStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unread => "Unread",
            Self::Reading => "Reading",
            Self::Done => "Done",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Unread => "Unread",
            Self::Reading => "Reading",
            Self::Done => "Done",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Unread => Self::Reading,
            Self::Reading => Self::Done,
            Self::Done => Self::Unread,
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "reading" | "in-progress" => Self::Reading,
            "done" | "read" | "finished" => Self::Done,
            _ => Self::Unread,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Collection {
    All,
    AiLlms,
    OsSystems,
    Security,
    Starred,
}

impl Collection {
    pub const SIDEBAR: [Self; 5] = [
        Self::All,
        Self::AiLlms,
        Self::OsSystems,
        Self::Security,
        Self::Starred,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All Papers",
            Self::AiLlms => "AI & LLMs",
            Self::OsSystems => "OS & Systems",
            Self::Security => "Security",
            Self::Starred => "Starred",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::AiLlms => "AI & LLMs",
            Self::OsSystems => "OS & Sys",
            Self::Security => "Security",
            Self::Starred => "Starred",
        }
    }

    pub const fn next_assignable(self) -> Self {
        match self {
            Self::AiLlms => Self::OsSystems,
            Self::OsSystems => Self::Security,
            _ => Self::AiLlms,
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        let low = raw.trim().to_ascii_lowercase();
        if low.contains("ai") || low.contains("llm") || low.contains("ml") {
            Self::AiLlms
        } else if low.contains("sec") || low.contains("crypt") || low.contains("rust") {
            Self::Security
        } else {
            Self::OsSystems
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CitationStyle {
    Apa7,
    Ieee,
    Mla9,
    Chicago,
    Nature,
}

impl CitationStyle {
    pub const ALL: [Self; 5] = [
        Self::Apa7,
        Self::Ieee,
        Self::Mla9,
        Self::Chicago,
        Self::Nature,
    ];

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Apa7 => "APA 7",
            Self::Ieee => "IEEE",
            Self::Mla9 => "MLA 9",
            Self::Chicago => "Chicago",
            Self::Nature => "Nature",
        }
    }

    pub const fn full_label(self) -> &'static str {
        match self {
            Self::Apa7 => "APA 7th",
            Self::Ieee => "IEEE",
            Self::Mla9 => "MLA 9th",
            Self::Chicago => "Chicago",
            Self::Nature => "Nature",
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Apa7,
            1 => Self::Ieee,
            2 => Self::Mla9,
            3 => Self::Chicago,
            _ => Self::Nature,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    YearDesc,
    AuthorAsc,
    TitleAsc,
}

impl SortOrder {
    pub const ALL: [Self; 3] = [Self::YearDesc, Self::AuthorAsc, Self::TitleAsc];

    pub const fn label(self) -> &'static str {
        match self {
            Self::YearDesc => "Year Desc",
            Self::AuthorAsc => "Author A-Z",
            Self::TitleAsc => "Title A-Z",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Citation,
    Edit,
    Notes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFormat {
    BibTex,
    Ris,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Search,
    FilePath,
    EditCitekey,
    EditTitle,
    EditAuthors,
    EditVenue,
    EditYear,
    EditVolume,
    EditPages,
    EditDoi,
    EditUrl,
    EditTags,
    EditAbstract,
    EditNotes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperEntry {
    pub id: u32,
    pub entry_type: EntryType,
    pub citekey: String,
    pub title: String,
    /// Standard BibTeX author list separated by `" and "`, e.g. `"Vaswani, Ashish and Shazeer, Noam"`.
    pub authors: String,
    /// Journal name (for `@article`) or proceedings booktitle / publisher (for `@inproceedings`/`@book`/`@misc`).
    pub venue: String,
    pub year: u16,
    pub volume: String,
    pub pages: String,
    pub doi: String,
    pub url: String,
    pub abstract_text: String,
    pub tags: Vec<String>,
    pub collection: Collection,
    pub status: ReadStatus,
    pub starred: bool,
    pub notes: String,
}

impl PaperEntry {
    pub fn display_title(&self) -> String {
        strip_tex_braces(&self.title)
    }

    pub fn display_venue(&self) -> String {
        strip_tex_braces(&self.venue)
    }

    pub fn tags_csv(&self) -> String {
        self.tags.join(", ")
    }

    pub fn set_tags_from_csv(&mut self, csv: &str) {
        self.tags = parse_tag_list(csv);
    }

    pub fn matches_collection(&self, col: Collection) -> bool {
        match col {
            Collection::All => true,
            Collection::Starred => self.starred,
            other => self.collection == other,
        }
    }

    pub fn first_author_sort_key(&self) -> String {
        let first = split_authors(&self.authors)
            .into_iter()
            .next()
            .unwrap_or_default();
        let parsed = parse_author_name(&first);
        parsed.family.to_ascii_lowercase()
    }

    pub fn short_authors_display(&self) -> String {
        let list = split_authors(&self.authors);
        if list.is_empty() {
            return String::from("Unknown");
        }
        let first = parse_author_name(&list[0]);
        if list.len() == 1 {
            first.family
        } else if list.len() == 2 {
            let second = parse_author_name(&list[1]);
            format!("{} & {}", first.family, second.family)
        } else {
            format!("{} et al.", first.family)
        }
    }

    pub fn generate_citekey(&self) -> String {
        let first_author = split_authors(&self.authors)
            .into_iter()
            .next()
            .unwrap_or_else(|| String::from("ref"));
        let fam = parse_author_name(&first_author).family;
        let fam_clean: String = fam
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .take(12)
            .collect();
        let fam_part = if fam_clean.is_empty() {
            String::from("ref")
        } else {
            fam_clean
        };

        let clean_title = strip_tex_braces(&self.title);
        let word_part = clean_title
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .find(|w| {
                let low = w.to_ascii_lowercase();
                !matches!(
                    low.as_str(),
                    "a" | "an" | "the" | "of" | "in" | "on" | "for" | "to" | "and" | "with" | "is"
                )
            })
            .unwrap_or("paper")
            .to_ascii_lowercase();

        let yr = if self.year > 0 { self.year } else { 2025 };
        format!("{fam_part}{yr}{word_part}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorName {
    pub family: String,
    pub given: String,
    pub is_org: bool,
}

impl AuthorName {
    pub fn initials_spaced(&self) -> String {
        let mut out = Vec::new();
        for tok in self.given.split(|c: char| c.is_whitespace() || c == '-') {
            let trimmed = tok.trim_matches('.');
            if let Some(ch) = trimmed.chars().next() {
                if ch.is_alphabetic() {
                    let up = ch.to_ascii_uppercase();
                    out.push(format!("{up}."));
                }
            }
        }
        out.join(" ")
    }
}

/// Remove TeX grouping braces `{...}` for readable display & citation formatting.
pub fn strip_tex_braces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(&next) = chars.peek() {
                if matches!(next, '{' | '}' | '&' | '%' | '_' | '#') {
                    out.push(next);
                    chars.next();
                    continue;
                }
            }
            out.push(ch);
        } else if ch == '{' || ch == '}' {
            continue;
        } else {
            out.push(ch);
        }
    }
    out
}

/// Split a BibTeX author list on top-level `and` (respecting `{...}` brace depth).
pub fn split_authors(raw: &str) -> Vec<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth = (depth - 1).max(0),
            _ => {}
        }
        if depth == 0 && i + 5 <= bytes.len() {
            let prev_ws = i == 0 || bytes[i - 1].is_ascii_whitespace();
            let slice = &bytes[i..i + 3];
            let next_ws = i + 3 < bytes.len() && bytes[i + 3].is_ascii_whitespace();
            if prev_ws
                && next_ws
                && (slice == b"and" || slice == b"AND" || slice == b"And")
                && i > start
            {
                let part = raw[start..i].trim();
                if !part.is_empty() {
                    out.push(part.to_string());
                }
                i += 3;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                start = i;
                continue;
            }
        }
        i += 1;
    }
    let tail = raw[start..].trim();
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    out
}

/// Parse a single author string (`"Last, First"`, `"First Last"`, or `"{Organization}"`).
pub fn parse_author_name(raw: &str) -> AuthorName {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') && trimmed.len() >= 2 {
        return AuthorName {
            family: strip_tex_braces(trimmed),
            given: String::new(),
            is_org: true,
        };
    }
    let cleaned = strip_tex_braces(trimmed);
    if let Some(comma) = cleaned.find(',') {
        let family = cleaned[..comma].trim().to_string();
        let given = cleaned[comma + 1..].trim().to_string();
        return AuthorName {
            family,
            given,
            is_org: false,
        };
    }
    let lower = cleaned.to_ascii_lowercase();
    if lower.contains("institute")
        || lower.contains("organization")
        || lower.contains("committee")
        || lower.contains("consortium")
        || lower == "nist"
    {
        return AuthorName {
            family: cleaned,
            given: String::new(),
            is_org: true,
        };
    }
    let parts: Vec<&str> = cleaned.split_whitespace().collect();
    if parts.len() <= 1 {
        AuthorName {
            family: cleaned,
            given: String::new(),
            is_org: false,
        }
    } else {
        let family = parts[parts.len() - 1].to_string();
        let given = parts[..parts.len() - 1].join(" ");
        AuthorName {
            family,
            given,
            is_org: false,
        }
    }
}

pub fn parse_tag_list(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for piece in raw.split(|c| c == ',' || c == ';') {
        let t = piece.trim().to_ascii_lowercase();
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

pub fn normalize_pages_split(pages: &str) -> (String, String) {
    let clean = pages.trim().replace("--", "-").replace('\u{2013}', "-");
    if let Some(idx) = clean.find('-') {
        let sp = clean[..idx].trim().to_string();
        let ep = clean[idx + 1..].trim().to_string();
        (sp, ep)
    } else {
        (clean, String::new())
    }
}

pub fn doi_url(doi: &str) -> String {
    let trimmed = doi.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://doi.org/{trimmed}")
    }
}
