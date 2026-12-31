//! Pure `no_std + alloc` search engine, query DSL parser, fuzzy/glob/exact matcher,
//! file preview formatter, manifest parser, and state serializer for QuickFind.

use alloc::{
    format,
    string::String,
    vec,
    vec::Vec,
};
use core::cmp::Ordering;

pub const APPDATA_DIR: &str = "/home/.appdata/quickfind";
pub const WORKSPACE_DIR: &str = "/home/.appdata/quickfind/workspace";
pub const WORKSPACE_DOCS_DIR: &str = "/home/.appdata/quickfind/workspace/docs";
pub const STATE_PATH: &str = "/home/.appdata/quickfind/state.txt";
pub const MAX_PINNED: usize = 32;
pub const MAX_RECENT_QUERIES: usize = 8;

/// High-level semantic file/item category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    App,
    Dir,
    Doc,
    Code,
    Media,
    Archive,
    Binary,
    Other,
}

impl EntryKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::App => "APP",
            Self::Dir => "DIR",
            Self::Doc => "DOC",
            Self::Code => "SRC",
            Self::Media => "MED",
            Self::Archive => "ARC",
            Self::Binary => "BIN",
            Self::Other => "FIL",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::App => "Application",
            Self::Dir => "Directory",
            Self::Doc => "Document",
            Self::Code => "Source Code",
            Self::Media => "Media / Asset",
            Self::Archive => "Package / Archive",
            Self::Binary => "Executable / Binary",
            Self::Other => "File",
        }
    }
}

/// Top-level filter scope tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Apps,
    Docs,
    Code,
    Media,
    Pinned,
}

impl Scope {
    #[allow(dead_code)]
    pub const ALL_TABS: [Self; 6] = [
        Self::All,
        Self::Apps,
        Self::Docs,
        Self::Code,
        Self::Media,
        Self::Pinned,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Apps => "Apps",
            Self::Docs => "Docs",
            Self::Code => "Code",
            Self::Media => "Media",
            Self::Pinned => "Pinned",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Apps => "apps",
            Self::Docs => "docs",
            Self::Code => "code",
            Self::Media => "media",
            Self::Pinned => "pinned",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim() {
            "all" => Some(Self::All),
            "apps" => Some(Self::Apps),
            "docs" => Some(Self::Docs),
            "code" => Some(Self::Code),
            "media" => Some(Self::Media),
            "pinned" => Some(Self::Pinned),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Apps,
            Self::Apps => Self::Docs,
            Self::Docs => Self::Code,
            Self::Code => Self::Media,
            Self::Media => Self::Pinned,
            Self::Pinned => Self::All,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::All => Self::Pinned,
            Self::Apps => Self::All,
            Self::Docs => Self::Apps,
            Self::Code => Self::Docs,
            Self::Media => Self::Code,
            Self::Pinned => Self::Media,
        }
    }
}

/// Quick size threshold filter pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeFilter {
    Any,
    Over1K,
    Over10K,
    Over100K,
}

impl SizeFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Any Size",
            Self::Over1K => "> 1 KB",
            Self::Over10K => "> 10 KB",
            Self::Over100K => "> 100 KB",
        }
    }

    pub fn min_bytes(self) -> Option<u64> {
        match self {
            Self::Any => None,
            Self::Over1K => Some(1024),
            Self::Over10K => Some(10 * 1024),
            Self::Over100K => Some(100 * 1024),
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "any" | "all" | "0" => Some(Self::Any),
            "1k" | "1kb" | ">1k" | ">1kb" => Some(Self::Over1K),
            "10k" | "10kb" | ">10k" | ">10kb" => Some(Self::Over10K),
            "100k" | "100kb" | ">100k" | ">100kb" => Some(Self::Over100K),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Any => Self::Over1K,
            Self::Over1K => Self::Over10K,
            Self::Over10K => Self::Over100K,
            Self::Over100K => Self::Any,
        }
    }
}

/// Result sort ordering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortMode {
    Relevance,
    NameAsc,
    SizeDesc,
    ExtAsc,
}

impl SortMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Relevance => "Sort: Score",
            Self::NameAsc => "Sort: Name",
            Self::SizeDesc => "Sort: Size",
            Self::ExtAsc => "Sort: Type",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::NameAsc => "name",
            Self::SizeDesc => "size",
            Self::ExtAsc => "ext",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim() {
            "relevance" => Some(Self::Relevance),
            "name" => Some(Self::NameAsc),
            "size" => Some(Self::SizeDesc),
            "ext" => Some(Self::ExtAsc),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Relevance => Self::NameAsc,
            Self::NameAsc => Self::SizeDesc,
            Self::SizeDesc => Self::ExtAsc,
            Self::ExtAsc => Self::Relevance,
        }
    }
}

/// Text matching algorithm for plain query terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchMode {
    Fuzzy,
    Exact,
    Glob,
    Regex,
}

impl MatchMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fuzzy => "Mode: Fuzzy",
            Self::Exact => "Mode: Exact",
            Self::Glob => "Mode: Glob *",
            Self::Regex => "Mode: Regex",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Fuzzy => "fuzzy",
            Self::Exact => "exact",
            Self::Glob => "glob",
            Self::Regex => "regex",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim() {
            "fuzzy" => Some(Self::Fuzzy),
            "exact" => Some(Self::Exact),
            "glob" => Some(Self::Glob),
            "regex" | "re" => Some(Self::Regex),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Fuzzy => Self::Exact,
            Self::Exact => Self::Glob,
            Self::Glob => Self::Regex,
            Self::Regex => Self::Fuzzy,
        }
    }
}

/// One indexed file, directory, or application record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexedEntry {
    pub path: String,
    pub name: String,
    pub dir: String,
    pub ext: String,
    pub size: u64,
    pub is_dir: bool,
    pub kind: EntryKind,
    pub app_id: String,
    pub version: String,
    pub summary: String,
    pub entry_exec: String,
    pub is_virtual: bool,
}

impl IndexedEntry {
    pub fn from_file(path: String, name: String, dir: String, size: u64, is_dir: bool) -> Self {
        let ext = if is_dir {
            String::new()
        } else {
            extract_extension(&name)
        };
        let kind = classify_entry(&ext, is_dir);
        Self {
            path,
            name,
            dir,
            ext,
            size,
            is_dir,
            kind,
            app_id: String::new(),
            version: String::new(),
            summary: String::new(),
            entry_exec: String::new(),
            is_virtual: false,
        }
    }

    pub fn from_app(
        app_id: String,
        display_name: String,
        version: String,
        summary: String,
        app_dir: String,
        entry_exec: String,
        binary_size: u64,
    ) -> Self {
        Self {
            path: entry_exec.clone(),
            name: display_name,
            dir: app_dir,
            ext: String::from("app"),
            size: binary_size,
            is_dir: false,
            kind: EntryKind::App,
            app_id,
            version,
            summary,
            entry_exec,
            is_virtual: false,
        }
    }
}

/// A search result pointing into the index with computed score and matched name character positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub index: usize,
    pub score: i32,
    pub matched_chars: Vec<usize>,
    pub pinned: bool,
}

/// Parsed representation of the user's search query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedQuery {
    pub terms: Vec<String>,
    pub exclude_terms: Vec<String>,
    pub extensions: Vec<String>,
    pub path_filters: Vec<String>,
    pub kind_filter: Option<EntryKind>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
}

impl ParsedQuery {
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.exclude_terms.is_empty()
            && self.extensions.is_empty()
            && self.path_filters.is_empty()
            && self.kind_filter.is_none()
            && self.min_size.is_none()
            && self.max_size.is_none()
    }
}

/// Parsed FreeModOS package `.manifest` metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub summary: String,
    pub entry: String,
    pub caps: String,
}

/// Inspector preview data ready to render in the right pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewContent {
    Empty,
    Text {
        encoding: &'static str,
        lines: Vec<String>,
        total_lines: usize,
        truncated: bool,
    },
    Hex {
        format_label: &'static str,
        rows: Vec<String>,
        total_bytes: u64,
    },
    Directory {
        child_count: usize,
        children: Vec<String>,
    },
    App {
        app_id: String,
        version: String,
        summary: String,
        exec_path: String,
        caps_hint: String,
    },
}

/// Index summary metrics displayed in the footer bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IndexStats {
    pub total_entries: usize,
    pub file_count: usize,
    pub dir_count: usize,
    pub app_count: usize,
    pub total_bytes: u64,
    pub scan_ms: u64,
}

/// Persisted user preferences & bookmarks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersistedState {
    pub scope: Scope,
    pub sort: SortMode,
    pub mode: MatchMode,
    pub pinned_paths: Vec<String>,
    pub recent_queries: Vec<String>,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            scope: Scope::All,
            sort: SortMode::Relevance,
            mode: MatchMode::Fuzzy,
            pinned_paths: Vec::new(),
            recent_queries: default_preset_queries()
                .iter()
                .take(4)
                .map(|(q, _)| String::from(*q))
                .collect(),
        }
    }
}

/// Starter / power query presets shown in the inspector `Queries` tab.
pub fn default_preset_queries() -> &'static [(&'static str, &'static str)] {
    &[
        ("ext:md", "All Markdown guides & docs"),
        ("ext:rs", "Rust source files in /home"),
        ("app:", "Installed & system apps"),
        (">1kb", "Files larger than 1 KB"),
        ("in:workspace", "Files inside QuickFind workspace"),
        ("config", "Fuzzy search config & TOML"),
        ("ext:json,toml", "JSON & TOML config files"),
        ("!csv ext:txt,md", "Text & Markdown excluding CSV"),
    ]
}

/// Extract lowercase file extension (without leading dot), ignoring dotfiles like `.manifest`.
pub fn extract_extension(name: &str) -> String {
    let trimmed = name.trim();
    let Some((stem, ext)) = trimmed.rsplit_once('.') else {
        return String::new();
    };
    if stem.is_empty() || ext.is_empty() || ext.len() > 12 {
        return String::new();
    }
    ext.to_ascii_lowercase()
}

/// Categorize a file entry by its lowercase extension and directory flag.
pub fn classify_entry(ext: &str, is_dir: bool) -> EntryKind {
    if is_dir {
        return EntryKind::Dir;
    }
    match ext {
        "md" | "txt" | "rtf" | "pdf" | "doc" | "docx" | "csv" | "log" | "rst" | "org" | "tex" => {
            EntryKind::Doc
        }
        "rs" | "c" | "h" | "cpp" | "hpp" | "py" | "js" | "ts" | "tsx" | "jsx" | "go" | "java"
        | "sh" | "toml" | "json" | "yaml" | "yml" | "xml" | "ini" | "cfg" | "conf" | "html"
        | "css" | "sql" | "asm" | "s" | "ld" | "makefile" => EntryKind::Code,
        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "svg" | "ico" | "wav" | "mp3"
        | "ogg" | "flac" | "mp4" | "webm" | "avi" | "mkv" => EntryKind::Media,
        "fmp" | "zip" | "tar" | "gz" | "xz" | "7z" | "rar" | "zst" => EntryKind::Archive,
        "elf" | "exe" | "dll" | "so" | "bin" | "o" | "a" | "wasm" => EntryKind::Binary,
        _ => EntryKind::Other,
    }
}

/// Join directory and child name cleanly without duplicate slashes.
pub fn join_path(dir: &str, child: &str) -> String {
    let base = dir.trim_end_matches('/');
    let leaf = child.trim_start_matches('/');
    if base.is_empty() {
        format!("/{leaf}")
    } else if leaf.is_empty() {
        String::from(base)
    } else {
        format!("{base}/{leaf}")
    }
}

/// Human-readable byte size string (zero-float integer formatting).
pub fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * 1024 * 1024;
    if bytes >= GB {
        let whole = bytes / GB;
        let tenth = ((bytes % GB) * 10) / GB;
        format!("{whole}.{tenth} GB")
    } else if bytes >= MB {
        let whole = bytes / MB;
        let tenth = ((bytes % MB) * 10) / MB;
        format!("{whole}.{tenth} MB")
    } else if bytes >= KB {
        let whole = bytes / KB;
        let tenth = ((bytes % KB) * 10) / KB;
        format!("{whole}.{tenth} KB")
    } else {
        format!("{bytes} B")
    }
}

/// Parse byte size literals such as `500`, `4k`, `10kb`, `2mb`, `1gb`.
pub fn parse_size_literal(raw: &str) -> Option<u64> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    let split_at = s
        .bytes()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(s.len());
    if split_at == 0 {
        return None;
    }
    let num: u64 = s[..split_at].parse().ok()?;
    let unit = &s[split_at..];
    let mult = match unit {
        "" | "b" => 1u64,
        "k" | "kb" | "kib" => 1024u64,
        "m" | "mb" | "mib" => 1024u64 * 1024,
        "g" | "gb" | "gib" => 1024u64 * 1024 * 1024,
        _ => return None,
    };
    num.checked_mul(mult)
}

/// Parse an Everything/Raycast-style query string into structured filters + search terms.
pub fn parse_query(input: &str) -> ParsedQuery {
    let mut q = ParsedQuery::default();
    for raw_tok in input.split_whitespace() {
        let tok = raw_tok.trim();
        if tok.is_empty() {
            continue;
        }
        let low = tok.to_ascii_lowercase();

        // Extension filter: `ext:rs` or `ext:md,txt`
        if let Some(rest) = low.strip_prefix("ext:") {
            for part in rest.split(',') {
                let ext = part.trim().trim_start_matches('.');
                if !ext.is_empty() {
                    q.extensions.push(String::from(ext));
                }
            }
            continue;
        }

        // Shorthand `.rs` extension token when >= 2 chars and purely alphanumeric
        if let Some(rest) = low.strip_prefix('.') {
            if !rest.is_empty()
                && rest.len() <= 8
                && rest.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                q.extensions.push(String::from(rest));
                continue;
            }
        }

        // App shorthand: `app:` or `app:calc`
        if let Some(rest) = low.strip_prefix("app:") {
            q.kind_filter = Some(EntryKind::App);
            if !rest.is_empty() {
                q.terms.push(String::from(rest));
            }
            continue;
        }

        // Kind filter: `type:doc`, `kind:code`, `is:dir`
        if let Some(rest) = low
            .strip_prefix("type:")
            .or_else(|| low.strip_prefix("kind:"))
            .or_else(|| low.strip_prefix("is:"))
        {
            q.kind_filter = match rest {
                "app" | "apps" => Some(EntryKind::App),
                "dir" | "folder" | "folders" => Some(EntryKind::Dir),
                "doc" | "docs" | "text" => Some(EntryKind::Doc),
                "code" | "src" | "source" => Some(EntryKind::Code),
                "media" | "img" | "image" | "audio" | "video" => Some(EntryKind::Media),
                "arc" | "archive" | "pkg" => Some(EntryKind::Archive),
                "bin" | "binary" | "exe" | "elf" => Some(EntryKind::Binary),
                _ => q.kind_filter,
            };
            continue;
        }

        // Path substring filter: `in:docs` or `path:apps`
        if let Some(rest) = low
            .strip_prefix("in:")
            .or_else(|| low.strip_prefix("path:"))
        {
            if !rest.is_empty() {
                q.path_filters.push(String::from(rest));
            }
            continue;
        }

        // Size filter: `size:>10kb`, `>10kb`, `>=1kb`, `<50kb`, `<=2mb`
        let size_expr = low.strip_prefix("size:").unwrap_or(&low);
        if let Some(rest) = size_expr.strip_prefix(">=") {
            if let Some(bytes) = parse_size_literal(rest) {
                q.min_size = Some(q.min_size.map_or(bytes, |cur| cur.max(bytes)));
                continue;
            }
        } else if let Some(rest) = size_expr.strip_prefix('>') {
            if let Some(bytes) = parse_size_literal(rest) {
                let bound = bytes.saturating_add(1);
                q.min_size = Some(q.min_size.map_or(bound, |cur| cur.max(bound)));
                continue;
            }
        } else if let Some(rest) = size_expr.strip_prefix("<=") {
            if let Some(bytes) = parse_size_literal(rest) {
                q.max_size = Some(q.max_size.map_or(bytes, |cur| cur.min(bytes)));
                continue;
            }
        } else if let Some(rest) = size_expr.strip_prefix('<') {
            if let Some(bytes) = parse_size_literal(rest) {
                let bound = bytes.saturating_sub(1);
                q.max_size = Some(q.max_size.map_or(bound, |cur| cur.min(bound)));
                continue;
            }
        }

        // Negation term: `!tmp` or `-log`
        if let Some(rest) = low
            .strip_prefix('!')
            .or_else(|| low.strip_prefix('-'))
        {
            if !rest.is_empty() {
                q.exclude_terms.push(String::from(rest));
                continue;
            }
        }

        q.terms.push(low);
    }
    q
}

fn is_boundary_char(prev: char, curr: char) -> bool {
    matches!(prev, '/' | '_' | '-' | '.' | ' ' | '\\')
        || (prev.is_ascii_lowercase() && curr.is_ascii_uppercase())
}

/// Fuzzy subsequence match of `needle` (already lowercase) against `haystack`.
/// Returns `(score, matched_char_indices)`.
pub fn fuzzy_match(haystack: &str, needle: &str) -> Option<(i32, Vec<usize>)> {
    if needle.is_empty() {
        return Some((0, Vec::new()));
    }
    let hay_chars: Vec<char> = haystack.chars().collect();
    let hay_low: Vec<char> = hay_chars.iter().map(|c| c.to_ascii_lowercase()).collect();
    let ndl_chars: Vec<char> = needle.chars().map(|c| c.to_ascii_lowercase()).collect();
    if ndl_chars.len() > hay_low.len() {
        return None;
    }

    // Fast path: check exact or contiguous substring first for best visual highlight spans.
    let hay_str_low: String = hay_low.iter().collect();
    let ndl_str: String = ndl_chars.iter().collect();
    if hay_str_low == ndl_str {
        let idxs: Vec<usize> = (0..hay_low.len()).collect();
        return Some((320 + (ndl_chars.len() as i32 * 10), idxs));
    }
    if let Some(byte_pos) = hay_str_low.find(&ndl_str) {
        let char_pos = hay_str_low[..byte_pos].chars().count();
        let idxs: Vec<usize> = (char_pos..char_pos + ndl_chars.len()).collect();
        let mut score = 160 + (ndl_chars.len() as i32 * 12);
        if char_pos == 0 {
            score += 95;
        } else if is_boundary_char(hay_chars[char_pos - 1], hay_chars[char_pos]) {
            score += 45;
        }
        score -= (char_pos as i32).min(40);
        score -= ((hay_low.len() - ndl_chars.len()) as i32).min(30);
        return Some((score, idxs));
    }

    // General fuzzy subsequence match preferring word boundaries and consecutive runs.
    let mut positions = Vec::with_capacity(ndl_chars.len());
    let mut h_idx = 0usize;
    let mut score = 40i32;
    let mut prev_match: Option<usize> = None;

    for &nc in &ndl_chars {
        let mut chosen: Option<usize> = None;
        let mut fallback: Option<usize> = None;
        let mut scan = h_idx;
        while scan < hay_low.len() {
            if hay_low[scan] == nc {
                if fallback.is_none() {
                    fallback = Some(scan);
                }
                let boundary = scan == 0 || is_boundary_char(hay_chars[scan - 1], hay_chars[scan]);
                let consecutive = prev_match.is_some_and(|p| p + 1 == scan);
                if boundary || consecutive {
                    chosen = Some(scan);
                    break;
                }
            }
            scan += 1;
        }
        let pos = chosen.or(fallback)?;
        positions.push(pos);
        if pos == 0 {
            score += 30;
        } else if is_boundary_char(hay_chars[pos - 1], hay_chars[pos]) {
            score += 22;
        }
        if let Some(prev) = prev_match {
            if pos == prev + 1 {
                score += 18;
            } else {
                let gap = (pos - prev - 1) as i32;
                score -= gap.min(12);
            }
        } else {
            score -= (pos as i32).min(24);
        }
        prev_match = Some(pos);
        h_idx = pos + 1;
    }

    // Slight preference for shorter names when scores tie.
    score -= ((hay_low.len() - ndl_chars.len()) as i32 / 2).min(25);
    Some((score.max(1), positions))
}

/// Case-insensitive exact substring match returning `(score, matched_char_indices)`.
pub fn exact_match(haystack: &str, needle: &str) -> Option<(i32, Vec<usize>)> {
    if needle.is_empty() {
        return Some((0, Vec::new()));
    }
    let hay_low = haystack.to_ascii_lowercase();
    let ndl_low = needle.to_ascii_lowercase();
    let byte_pos = hay_low.find(&ndl_low)?;
    let char_pos = hay_low[..byte_pos].chars().count();
    let char_len = ndl_low.chars().count();
    let idxs: Vec<usize> = (char_pos..char_pos + char_len).collect();
    let mut score = 150 + (char_len as i32 * 10);
    if hay_low == ndl_low {
        score += 150;
    } else if char_pos == 0 {
        score += 80;
    }
    score -= (char_pos as i32).min(40);
    Some((score, idxs))
}

/// Wildcard glob matcher supporting `*` and `?` (case-insensitive, iterative DP / two-pointer).
pub fn glob_match(haystack: &str, pattern: &str) -> bool {
    let h: Vec<char> = haystack.chars().map(|c| c.to_ascii_lowercase()).collect();
    let p: Vec<char> = pattern.chars().map(|c| c.to_ascii_lowercase()).collect();
    let (mut hi, mut pi) = (0usize, 0usize);
    let (mut star_pi, mut star_hi) = (None, 0usize);

    while hi < h.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == h[hi]) {
            hi += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_hi = hi;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_hi += 1;
            hi = star_hi;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Clone, Debug)]
enum ReAtom {
    Any,
    Lit(char),
    Digit,
    Word,
    Space,
    Class { negated: bool, ranges: Vec<(char, char)> },
    Group(Vec<Vec<ReToken>>),
}

impl ReAtom {
    fn matches_char(&self, ch: char) -> bool {
        let low = ch.to_ascii_lowercase();
        match self {
            ReAtom::Any => true,
            ReAtom::Lit(c) => low == *c,
            ReAtom::Digit => low.is_ascii_digit(),
            ReAtom::Word => low.is_ascii_alphanumeric() || low == '_',
            ReAtom::Space => low.is_whitespace(),
            ReAtom::Class { negated, ranges } => {
                let hit = ranges.iter().any(|&(a, b)| low >= a && low <= b);
                if *negated { !hit } else { hit }
            }
            ReAtom::Group(_) => false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum ReQuant {
    One,
    ZeroOrOne,
    ZeroOrMore,
    OneOrMore,
}

#[derive(Clone, Debug)]
struct ReToken {
    atom: ReAtom,
    quant: ReQuant,
}

fn split_top_alternation<'a>(pat: &'a [char]) -> Vec<&'a [char]> {
    let mut branches = Vec::new();
    let mut start = 0usize;
    let mut in_class = false;
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < pat.len() {
        match pat[i] {
            '\\' => {
                i += 2;
                continue;
            }
            '[' if !in_class => in_class = true,
            ']' if in_class => in_class = false,
            '(' if !in_class => depth += 1,
            ')' if !in_class && depth > 0 => depth -= 1,
            '|' if !in_class && depth == 0 => {
                branches.push(&pat[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    branches.push(&pat[start..]);
    branches
}

fn parse_regex_seq(pat: &[char], depth: usize) -> Option<Vec<ReToken>> {
    if depth > 8 {
        return None;
    }
    let mut i = 0usize;
    let end = pat.len();
    let mut tokens = Vec::new();
    while i < end {
        let atom = match pat[i] {
            '.' => {
                i += 1;
                ReAtom::Any
            }
            '\\' => {
                i += 1;
                if i >= end {
                    return None;
                }
                let esc = pat[i];
                i += 1;
                match esc {
                    'd' => ReAtom::Digit,
                    'w' => ReAtom::Word,
                    's' => ReAtom::Space,
                    c => ReAtom::Lit(c.to_ascii_lowercase()),
                }
            }
            '(' => {
                i += 1;
                let g_start = i;
                let mut g_depth = 1usize;
                let mut in_class = false;
                while i < end && g_depth > 0 {
                    match pat[i] {
                        '\\' => {
                            i += 2;
                            continue;
                        }
                        '[' if !in_class => in_class = true,
                        ']' if in_class => in_class = false,
                        '(' if !in_class => g_depth += 1,
                        ')' if !in_class => g_depth -= 1,
                        _ => {}
                    }
                    if g_depth > 0 {
                        i += 1;
                    }
                }
                if g_depth != 0 {
                    return None;
                }
                let inner = &pat[g_start..i];
                i += 1; // skip ')'
                let mut alts = Vec::new();
                for br in split_top_alternation(inner) {
                    alts.push(parse_regex_seq(br, depth + 1)?);
                }
                ReAtom::Group(alts)
            }
            ')' => return None,
            '[' => {
                i += 1;
                let mut negated = false;
                if i < end && pat[i] == '^' {
                    negated = true;
                    i += 1;
                }
                let mut ranges = Vec::new();
                let mut closed = false;
                while i < end {
                    if pat[i] == ']' && !ranges.is_empty() {
                        i += 1;
                        closed = true;
                        break;
                    }
                    let start_c = if pat[i] == '\\' && i + 1 < end {
                        i += 1;
                        let c = pat[i].to_ascii_lowercase();
                        i += 1;
                        c
                    } else {
                        let c = pat[i].to_ascii_lowercase();
                        i += 1;
                        c
                    };
                    if i + 1 < end && pat[i] == '-' && pat[i + 1] != ']' {
                        i += 1;
                        let end_c = pat[i].to_ascii_lowercase();
                        i += 1;
                        if start_c <= end_c {
                            ranges.push((start_c, end_c));
                        } else {
                            ranges.push((end_c, start_c));
                        }
                    } else {
                        ranges.push((start_c, start_c));
                    }
                }
                if !closed {
                    return None;
                }
                ReAtom::Class { negated, ranges }
            }
            c => {
                i += 1;
                ReAtom::Lit(c.to_ascii_lowercase())
            }
        };
        let quant = if i < end {
            match pat[i] {
                '*' => {
                    i += 1;
                    ReQuant::ZeroOrMore
                }
                '+' => {
                    i += 1;
                    ReQuant::OneOrMore
                }
                '?' => {
                    i += 1;
                    ReQuant::ZeroOrOne
                }
                _ => ReQuant::One,
            }
        } else {
            ReQuant::One
        };
        tokens.push(ReToken { atom, quant });
    }
    Some(tokens)
}

fn parse_regex_branch(pat: &[char]) -> Option<(bool, bool, Vec<ReToken>)> {
    let mut start = 0usize;
    let anchor_start = pat.first() == Some(&'^');
    if anchor_start {
        start += 1;
    }
    let mut end = pat.len();
    let anchor_end = end > start && pat[end - 1] == '$' && (end < start + 2 || pat[end - 2] != '\\');
    if anchor_end {
        end -= 1;
    }
    let tokens = parse_regex_seq(&pat[start..end], 0)?;
    Some((anchor_start, anchor_end, tokens))
}

fn eval_atom_once(
    hay: &[char],
    atom: &ReAtom,
    hi: usize,
    budget: &mut usize,
) -> Vec<usize> {
    let mut ends = Vec::new();
    match atom {
        ReAtom::Group(alts) => {
            for alt in alts {
                if let Some(e) = eval_regex_from(hay, alt, false, 0, hi, budget) {
                    if !ends.contains(&e) {
                        ends.push(e);
                    }
                }
            }
        }
        _ => {
            if hi < hay.len() && atom.matches_char(hay[hi]) {
                ends.push(hi + 1);
            }
        }
    }
    ends
}

fn eval_regex_from(
    hay: &[char],
    tokens: &[ReToken],
    anchor_end: bool,
    ti: usize,
    hi: usize,
    budget: &mut usize,
) -> Option<usize> {
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    if ti == tokens.len() {
        return if !anchor_end || hi == hay.len() {
            Some(hi)
        } else {
            None
        };
    }
    let tok = &tokens[ti];
    match tok.quant {
        ReQuant::One => {
            for next_hi in eval_atom_once(hay, &tok.atom, hi, budget) {
                if let Some(end) = eval_regex_from(hay, tokens, anchor_end, ti + 1, next_hi, budget)
                {
                    return Some(end);
                }
            }
            None
        }
        ReQuant::ZeroOrOne => {
            for next_hi in eval_atom_once(hay, &tok.atom, hi, budget) {
                if let Some(end) = eval_regex_from(hay, tokens, anchor_end, ti + 1, next_hi, budget)
                {
                    return Some(end);
                }
            }
            eval_regex_from(hay, tokens, anchor_end, ti + 1, hi, budget)
        }
        ReQuant::ZeroOrMore | ReQuant::OneOrMore => {
            let min_rep = matches!(tok.quant, ReQuant::OneOrMore) as usize;
            let mut positions = vec![hi];
            let mut cur = hi;
            while positions.len() <= hay.len() + 1 {
                let nexts = eval_atom_once(hay, &tok.atom, cur, budget);
                let Some(&adv) = nexts.iter().find(|&&n| n > cur) else {
                    break;
                };
                cur = adv;
                positions.push(cur);
            }
            if positions.len() - 1 < min_rep {
                return None;
            }
            for &try_hi in positions[min_rep..].iter().rev() {
                if let Some(end) = eval_regex_from(hay, tokens, anchor_end, ti + 1, try_hi, budget)
                {
                    return Some(end);
                }
            }
            None
        }
    }
}

/// Bounded zero-float case-insensitive regex matcher supporting `^`, `$`, `.`, `*`, `+`, `?`,
/// `[a-z]`/`[^a-z]`, `\d`/`\w`/`\s`, `(...)` groups, and `|` alternation.
/// Returns `(score, matched_char_indices)`.
pub fn regex_match(haystack: &str, pattern: &str) -> Option<(i32, Vec<usize>)> {
    if pattern.is_empty() {
        return Some((0, Vec::new()));
    }
    let hay: Vec<char> = haystack.chars().collect();
    let pat_chars: Vec<char> = pattern.chars().collect();
    let branches = split_top_alternation(&pat_chars);

    let mut budget = 4096usize;
    for branch in branches {
        let Some((anchor_start, anchor_end, tokens)) = parse_regex_branch(branch) else {
            continue;
        };
        let max_start = if anchor_start { 0 } else { hay.len() };
        for s in 0..=max_start {
            if let Some(end) = eval_regex_from(&hay, &tokens, anchor_end, 0, s, &mut budget) {
                let idxs: Vec<usize> = (s..end).collect();
                let span = (end - s) as i32;
                let mut score = 140 + span * 10;
                if s == 0 {
                    score += 60;
                }
                if end == hay.len() {
                    score += 30;
                }
                return Some((score, idxs));
            }
        }
    }
    None
}

fn match_scope(entry: &IndexedEntry, scope: Scope, is_pinned: bool) -> bool {
    match scope {
        Scope::All => true,
        Scope::Apps => entry.kind == EntryKind::App,
        Scope::Docs => entry.kind == EntryKind::Doc,
        Scope::Code => entry.kind == EntryKind::Code,
        Scope::Media => entry.kind == EntryKind::Media,
        Scope::Pinned => is_pinned,
    }
}

/// Filter, score, and sort the entire index instantaneously.
pub fn run_search(
    entries: &[IndexedEntry],
    raw_query: &str,
    scope: Scope,
    size_filter: SizeFilter,
    sort: SortMode,
    mode: MatchMode,
    pinned_paths: &[String],
) -> Vec<SearchHit> {
    let parsed = parse_query(raw_query);
    let effective_min_size = match (parsed.min_size, size_filter.min_bytes()) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };

    let mut hits = Vec::new();
    for (idx, entry) in entries.iter().enumerate() {
        let is_pinned = pinned_paths.iter().any(|p| p == &entry.path);
        if !match_scope(entry, scope, is_pinned) {
            continue;
        }
        if let Some(k) = parsed.kind_filter {
            if entry.kind != k {
                continue;
            }
        }
        if !parsed.extensions.is_empty() {
            if !parsed
                .extensions
                .iter()
                .any(|ext| entry.ext.eq_ignore_ascii_case(ext))
            {
                continue;
            }
        }
        if let Some(min_b) = effective_min_size {
            if entry.is_dir || entry.size < min_b {
                continue;
            }
        }
        if let Some(max_b) = parsed.max_size {
            if entry.is_dir || entry.size > max_b {
                continue;
            }
        }

        let path_low = entry.path.to_ascii_lowercase();
        let name_low = entry.name.to_ascii_lowercase();
        let summary_low = entry.summary.to_ascii_lowercase();

        if !parsed
            .path_filters
            .iter()
            .all(|pf| path_low.contains(pf.as_str()))
        {
            continue;
        }
        if parsed
            .exclude_terms
            .iter()
            .any(|ex| name_low.contains(ex.as_str()) || path_low.contains(ex.as_str()))
        {
            continue;
        }

        let mut total_score = 0i32;
        let mut matched_chars = Vec::new();
        let mut all_matched = true;

        for term in &parsed.terms {
            match mode {
                MatchMode::Fuzzy => {
                    if let Some((s, idxs)) = fuzzy_match(&entry.name, term) {
                        total_score += s + 40;
                        matched_chars.extend(idxs);
                    } else if let Some((s, _)) = fuzzy_match(&entry.path, term) {
                        total_score += s / 2;
                    } else if !summary_low.is_empty() && summary_low.contains(term.as_str()) {
                        total_score += 25;
                    } else {
                        all_matched = false;
                        break;
                    }
                }
                MatchMode::Exact => {
                    if let Some((s, idxs)) = exact_match(&entry.name, term) {
                        total_score += s + 40;
                        matched_chars.extend(idxs);
                    } else if path_low.contains(term.as_str()) {
                        total_score += 50;
                    } else if !summary_low.is_empty() && summary_low.contains(term.as_str()) {
                        total_score += 25;
                    } else {
                        all_matched = false;
                        break;
                    }
                }
                MatchMode::Glob => {
                    let effective_pat = if term.contains('*') || term.contains('?') {
                        term.clone()
                    } else {
                        format!("*{term}*")
                    };
                    let target = if effective_pat.contains('/') {
                        entry.path.as_str()
                    } else {
                        entry.name.as_str()
                    };
                    if glob_match(target, &effective_pat) {
                        total_score += 120;
                        // Highlight literal non-wildcard chars in name if found
                        let literal: String = term
                            .chars()
                            .filter(|&c| c != '*' && c != '?' && c != '/')
                            .collect();
                        if let Some((_, idxs)) = exact_match(&entry.name, &literal) {
                            matched_chars.extend(idxs);
                        }
                    } else {
                        all_matched = false;
                        break;
                    }
                }
                MatchMode::Regex => {
                    if let Some((s, idxs)) = regex_match(&entry.name, term) {
                        total_score += s + 40;
                        matched_chars.extend(idxs);
                    } else if let Some((s, _)) = regex_match(&entry.path, term) {
                        total_score += s / 2;
                    } else if !summary_low.is_empty() && regex_match(&entry.summary, term).is_some()
                    {
                        total_score += 30;
                    } else {
                        all_matched = false;
                        break;
                    }
                }
            }
        }

        if !all_matched {
            continue;
        }

        // Base priority boosts when ranking by relevance:
        if is_pinned {
            total_score += 45;
        }
        if entry.kind == EntryKind::App {
            total_score += 30;
        }
        if parsed.terms.is_empty() {
            // Default informative ordering when query is blank: Pinned -> Apps -> Docs/Code -> Dirs -> Other
            total_score += match entry.kind {
                EntryKind::App => 60,
                EntryKind::Doc => 42,
                EntryKind::Code => 40,
                EntryKind::Media => 35,
                EntryKind::Dir => 28,
                EntryKind::Archive => 20,
                EntryKind::Binary => 15,
                EntryKind::Other => 10,
            };
        }

        matched_chars.sort_unstable();
        matched_chars.dedup();
        hits.push(SearchHit {
            index: idx,
            score: total_score,
            matched_chars,
            pinned: is_pinned,
        });
    }

    hits.sort_by(|a, b| {
        let ea = &entries[a.index];
        let eb = &entries[b.index];
        match sort {
            SortMode::Relevance => b
                .score
                .cmp(&a.score)
                .then_with(|| cmp_ascii_ci(&ea.name, &eb.name))
                .then_with(|| ea.path.cmp(&eb.path)),
            SortMode::NameAsc => cmp_ascii_ci(&ea.name, &eb.name)
                .then_with(|| ea.path.cmp(&eb.path)),
            SortMode::SizeDesc => eb
                .size
                .cmp(&ea.size)
                .then_with(|| cmp_ascii_ci(&ea.name, &eb.name)),
            SortMode::ExtAsc => ea
                .ext
                .cmp(&eb.ext)
                .then_with(|| cmp_ascii_ci(&ea.name, &eb.name)),
        }
    });

    hits
}

fn cmp_ascii_ci(a: &str, b: &str) -> Ordering {
    let mut ia = a.bytes().map(|c| c.to_ascii_lowercase());
    let mut ib = b.bytes().map(|c| c.to_ascii_lowercase());
    loop {
        match (ia.next(), ib.next()) {
            (Some(ca), Some(cb)) => {
                if ca != cb {
                    return ca.cmp(&cb);
                }
            }
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (None, None) => return a.cmp(b),
        }
    }
}

/// Compute aggregate counts across an index.
pub fn compute_stats(entries: &[IndexedEntry], scan_ms: u64) -> IndexStats {
    let mut stats = IndexStats {
        total_entries: entries.len(),
        scan_ms,
        ..IndexStats::default()
    };
    for e in entries {
        if e.kind == EntryKind::App {
            stats.app_count += 1;
        } else if e.is_dir {
            stats.dir_count += 1;
        } else {
            stats.file_count += 1;
            stats.total_bytes = stats.total_bytes.saturating_add(e.size);
        }
    }
    stats
}

/// Parse a FreeModOS `/home/apps/<id>/.manifest` file.
pub fn parse_app_manifest(text: &str) -> AppManifest {
    let mut m = AppManifest::default();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, val)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let val = val.trim();
        match key {
            "id" => m.id = String::from(val),
            "name" => m.name = String::from(val),
            "version" => m.version = String::from(val),
            "summary" => m.summary = String::from(val),
            "entry" => m.entry = String::from(val),
            "caps" => m.caps = String::from(val),
            _ => {}
        }
    }
    m
}

/// Format an app version cleanly without producing "vsystem" or "vinstalled".
pub fn format_app_version(version: &str) -> String {
    let v = version.trim();
    if v.is_empty() {
        String::from("--")
    } else if v.eq_ignore_ascii_case("system")
        || v.eq_ignore_ascii_case("installed")
        || v.starts_with('v')
        || v.starts_with('V')
    {
        String::from(v)
    } else {
        format!("v{v}")
    }
}

/// Format raw file bytes into either a readable UTF-8 text preview or an 8-byte hex dump.
pub fn format_bytes_preview(data: &[u8], total_size: u64, max_lines: usize, max_cols: usize) -> PreviewContent {
    if data.is_empty() {
        return PreviewContent::Text {
            encoding: "UTF-8 (empty)",
            lines: vec![String::from("(Empty file - 0 bytes)")],
            total_lines: 0,
            truncated: false,
        };
    }

    if is_binary_payload(data) {
        let label = sniff_binary_format(data);
        let mut rows = Vec::new();
        let row_count = max_lines.min(10);
        for row_idx in 0..row_count {
            let offset = row_idx * 8;
            if offset >= data.len() {
                break;
            }
            let slice = &data[offset..(offset + 8).min(data.len())];
            let mut hex_part = String::with_capacity(18);
            let mut ascii_part = String::with_capacity(8);
            for i in 0..8 {
                if i == 4 {
                    hex_part.push(' ');
                }
                if let Some(&b) = slice.get(i) {
                    hex_part.push_str(&format!("{b:02X}"));
                    let ch = if (0x20..=0x7E).contains(&b) {
                        b as char
                    } else {
                        '.'
                    };
                    ascii_part.push(ch);
                } else {
                    hex_part.push_str("  ");
                    ascii_part.push(' ');
                }
            }
            rows.push(format!("{offset:04X} {hex_part} {ascii_part}"));
        }
        return PreviewContent::Hex {
            format_label: label,
            rows,
            total_bytes: total_size.max(data.len() as u64),
        };
    }

    let text = String::from_utf8_lossy(data);
    let mut lines = Vec::new();
    let mut total_lines = 0usize;
    let mut truncated = false;

    for raw_line in text.split('\n') {
        total_lines += 1;
        if lines.len() >= max_lines {
            truncated = true;
            continue;
        }
        let clean = raw_line.trim_end_matches('\r');
        let mut expanded = Vec::new();
        for ch in clean.chars() {
            if ch == '\t' {
                expanded.push(' ');
                expanded.push(' ');
            } else if ch.is_control() {
                continue;
            } else {
                expanded.push(ch);
            }
        }
        let mut rendered = String::new();
        if expanded.len() > max_cols && max_cols >= 6 {
            for &ch in &expanded[..(max_cols - 3)] {
                rendered.push(ch);
            }
            rendered.push_str("...");
        } else {
            for &ch in expanded.iter().take(max_cols) {
                rendered.push(ch);
            }
        }
        lines.push(rendered);
    }

    if total_size > data.len() as u64 {
        truncated = true;
    }

    PreviewContent::Text {
        encoding: if data.is_ascii() { "ASCII" } else { "UTF-8" },
        lines,
        total_lines,
        truncated,
    }
}

fn is_binary_payload(data: &[u8]) -> bool {
    let sample = &data[..data.len().min(512)];
    if sample.contains(&0) {
        return true;
    }
    let mut ctrl = 0usize;
    for &b in sample {
        if b < 0x20 && !matches!(b, b'\n' | b'\r' | b'\t') {
            ctrl += 1;
        }
    }
    ctrl * 10 > sample.len()
}

fn sniff_binary_format(data: &[u8]) -> &'static str {
    if data.starts_with(b"\x7FELF") {
        "ELF64 Native Executable"
    } else if data.starts_with(b"FMPK") || data.starts_with(b"FMP1") {
        "FreeModOS Package (.fmp)"
    } else if data.starts_with(b"\x89PNG\r\n\x1A\n") {
        "PNG Raster Image"
    } else if data.starts_with(b"BM") {
        "BMP Bitmap Image"
    } else if data.starts_with(b"PK\x03\x04") {
        "ZIP Compressed Archive"
    } else if data.starts_with(b"MZ") {
        "Windows PE Executable"
    } else {
        "Binary Data"
    }
}

/// Toggle a path in `pinned_paths` (capped at `MAX_PINNED`). Returns `true` if now pinned.
pub fn toggle_pin(pinned_paths: &mut Vec<String>, path: &str) -> bool {
    if let Some(pos) = pinned_paths.iter().position(|p| p == path) {
        pinned_paths.remove(pos);
        false
    } else {
        if pinned_paths.len() >= MAX_PINNED {
            pinned_paths.remove(0);
        }
        pinned_paths.push(String::from(path));
        true
    }
}

/// Record a query in `recent_queries` (deduplicated, MRU front, capped at `MAX_RECENT_QUERIES`).
pub fn push_recent_query(recent: &mut Vec<String>, query: &str) {
    let q = query.trim();
    if q.is_empty() {
        return;
    }
    recent.retain(|item| !item.eq_ignore_ascii_case(q));
    recent.insert(0, String::from(q));
    if recent.len() > MAX_RECENT_QUERIES {
        recent.truncate(MAX_RECENT_QUERIES);
    }
}

/// Serialize persisted state to clean line-oriented UTF-8 text.
pub fn serialize_state(state: &PersistedState) -> String {
    let mut out = String::new();
    out.push_str("version=1\n");
    out.push_str(&format!("scope={}\n", state.scope.id()));
    out.push_str(&format!("sort={}\n", state.sort.id()));
    out.push_str(&format!("mode={}\n", state.mode.id()));
    for p in state.pinned_paths.iter().take(MAX_PINNED) {
        let clean = p.replace(['\r', '\n'], "");
        if !clean.is_empty() {
            out.push_str(&format!("pin={clean}\n"));
        }
    }
    for q in state.recent_queries.iter().take(MAX_RECENT_QUERIES) {
        let clean = q.replace(['\r', '\n'], "");
        if !clean.is_empty() {
            out.push_str(&format!("recent={clean}\n"));
        }
    }
    out
}

/// Deserialize persisted state cleanly, ignoring malformed or unknown lines.
pub fn deserialize_state(text: &str) -> PersistedState {
    let mut state = PersistedState {
        scope: Scope::All,
        sort: SortMode::Relevance,
        mode: MatchMode::Fuzzy,
        pinned_paths: Vec::new(),
        recent_queries: Vec::new(),
    };
    let mut saw_recent = false;
    for line in text.lines() {
        let trimmed = line.trim();
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        match k {
            "scope" => {
                if let Some(s) = Scope::from_id(v) {
                    state.scope = s;
                }
            }
            "sort" => {
                if let Some(s) = SortMode::from_id(v) {
                    state.sort = s;
                }
            }
            "mode" => {
                if let Some(m) = MatchMode::from_id(v) {
                    state.mode = m;
                }
            }
            "pin" => {
                if !v.is_empty()
                    && state.pinned_paths.len() < MAX_PINNED
                    && !state.pinned_paths.iter().any(|p| p == v)
                {
                    state.pinned_paths.push(String::from(v));
                }
            }
            "recent" => {
                saw_recent = true;
                if !v.is_empty()
                    && state.recent_queries.len() < MAX_RECENT_QUERIES
                    && !state.recent_queries.iter().any(|q| q == v)
                {
                    state.recent_queries.push(String::from(v));
                }
            }
            _ => {}
        }
    }
    if !saw_recent {
        state.recent_queries = PersistedState::default().recent_queries;
    }
    state
}

/// Rich starter files seeded into `/home/.appdata/quickfind/workspace` on first launch,
/// and also used as fallback preview payloads if disk write is unavailable.
pub fn starter_workspace_files() -> &'static [(&'static str, &'static [u8])] {
    &[
        (
            "welcome_guide.md",
            b"# QuickFind Search Guide\n\nInstant Everything + Raycast search for FreeModOS.\n\n## Power Query Syntax\n- ext:rs,md     Filter by extension\n- >10kb / <5kb  Filter by file size\n- app:calc      Search installed apps\n- in:workspace  Match folder path\n- !csv          Exclude matching items\n\n## Keyboard Shortcuts\n- Up / Down     Navigate results\n- Enter         Open or Launch selected\n- Tab           Cycle filter scope\n- Ctrl+F / K    Focus search input\n- Ctrl+P        Pin / Unpin favorite\n- F5 / Ctrl+R   Reindex /home & /home/apps\n",
        ),
        (
            "fuzzy_scorer.rs",
            b"//! Fast subsequence fuzzy matcher for QuickFind\npub fn score_candidate(name: &str, query: &str) -> i32 {\n    if name.eq_ignore_ascii_case(query) {\n        return 320;\n    }\n    let mut score = 40;\n    for ch in query.chars() {\n        if name.contains(ch) {\n            score += 22;\n        }\n    }\n    score\n}\n",
        ),
        (
            "freemodos_notes.txt",
            b"FreeModOS Desktop Quick Notes\n=============================\nUser files root: /home\nInstalled apps:  /home/apps/<id>/bin/<id>.elf\nApp data root:   /home/.appdata/<id>/\n\nTip: Press Ctrl+K anytime to jump to the\nsearch bar, or click Queries in the inspector\nfor one-click filter presets.\n",
        ),
        (
            "keymap.toml",
            b"[quickfind]\nfocus_search = \"Ctrl+F / Ctrl+K\"\npin_selected = \"Ctrl+P\"\ncopy_path = \"Ctrl+C\"\nreindex = \"F5 / Ctrl+R\"\ncycle_scope = \"Tab\"\ntoggle_queries = \"Ctrl+Q\"\n\n[index]\nroots = [\"/home\", \"/home/apps\"]\nmax_depth = 6\nmax_entries = 1200\n",
        ),
        (
            "project_meta.json",
            b"{\n  \"name\": \"freemodos-workspace\",\n  \"version\": \"0.4.2\",\n  \"target\": \"x86_64-unknown-none\",\n  \"toolkit\": \"uitk\",\n  \"apps\": [\"quickfind\", \"dualpane\", \"renamer\"]\n}\n",
        ),
        (
            "benchmark_log.csv",
            b"operation,entries,elapsed_ms,memory_kb\nindex_home,428,4,184\nfuzzy_query,428,0,16\next_filter,428,0,12\npreview_read,1,1,4\n",
        ),
        (
            "deploy_check.sh",
            b"#!/bin/sh\n# FreeModOS package verification script\necho \"Checking /home/apps manifests...\"\nls -la /home/apps\necho \"Done.\"\n",
        ),
        (
            "ui_diagram.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 320 180\">\n  <rect width=\"320\" height=\"180\" rx=\"12\" fill=\"#131926\"/>\n  <rect x=\"16\" y=\"16\" width=\"288\" height=\"32\" rx=\"6\" fill=\"#0F766E\"/>\n  <text x=\"28\" y=\"37\" fill=\"#F1F6FC\">QuickFind Spotlight UI</text>\n</svg>\n",
        ),
        (
            "docs/architecture.md",
            b"# QuickFind Architecture\n\n1. VFS Scanner walks /home up to depth 6.\n2. App Detector parses /home/apps/*/.manifest.\n3. Search Engine scores fuzzy, exact, and glob queries.\n4. Inspector reads bounded 4 KiB text or hex previews.\n",
        ),
        (
            "docs/changelog.md",
            b"# Changelog\n\n## v0.2.0\n- Full OS-native Semantic UI & direct OP_SEMANTIC_ACT\n- Ctrl+F focus, Alt+F4 close, horizontal query scroll\n- Clean preview ellipsis & accurate app version metadata\n\n## v0.1.0\n- Instant fuzzy, exact, and wildcard glob search\n- Power DSL filters: ext:, app:, type:, in:, >size\n- Live text, hex, directory, and app inspector\n- Persistent favorites & recent searches\n",
        ),
    ]
}

/// Lookup embedded content for a virtual/fallback workspace file path.
pub fn starter_file_bytes(path: &str) -> Option<&'static [u8]> {
    for &(rel, bytes) in starter_workspace_files() {
        let full = join_path(WORKSPACE_DIR, rel);
        if path == full {
            return Some(bytes);
        }
    }
    None
}

/// Build an in-memory fallback catalog if the filesystem cannot be read/seeded.
pub fn fallback_sample_entries() -> Vec<IndexedEntry> {
    let mut out = Vec::new();
    out.push(IndexedEntry::from_app(
        String::from("quickfind"),
        String::from("QuickFind"),
        String::from("0.2.0"),
        String::from("Instant Everything-style file search indexer and app launcher"),
        String::from("/home/apps/quickfind"),
        String::from("/home/apps/quickfind/bin/quickfind.elf"),
        196_608,
    ));
    out.push(IndexedEntry::from_file(
        String::from(WORKSPACE_DIR),
        String::from("workspace"),
        String::from(APPDATA_DIR),
        0,
        true,
    ));
    out.push(IndexedEntry::from_file(
        String::from(WORKSPACE_DOCS_DIR),
        String::from("docs"),
        String::from(WORKSPACE_DIR),
        0,
        true,
    ));
    for &(rel, bytes) in starter_workspace_files() {
        let full = join_path(WORKSPACE_DIR, rel);
        let (dir, name) = match full.rsplit_once('/') {
            Some((d, n)) => (String::from(d), String::from(n)),
            None => (String::from(WORKSPACE_DIR), String::from(rel)),
        };
        let mut e = IndexedEntry::from_file(full, name, dir, bytes.len() as u64, false);
        e.is_virtual = true;
        out.push(e);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_index() -> Vec<IndexedEntry> {
        let mut entries = fallback_sample_entries();
        entries.push(IndexedEntry::from_app(
            String::from("calc"),
            String::from("Calculator"),
            String::from("0.1.2"),
            String::from("Standard and scientific desktop calculator"),
            String::from("/home/apps/calc"),
            String::from("/home/apps/calc/bin/calc.elf"),
            142_000,
        ));
        entries.push(IndexedEntry::from_file(
            String::from("/home/projects/kernel_notes.md"),
            String::from("kernel_notes.md"),
            String::from("/home/projects"),
            18_432,
            false,
        ));
        entries
    }

    #[test]
    fn parses_compound_query_dsl() {
        let q = parse_query("ext:rs,md >10kb <2mb in:projects !backup fuzzy");
        assert_eq!(q.extensions, vec!["rs", "md"]);
        assert_eq!(q.min_size, Some(10 * 1024 + 1));
        assert_eq!(q.max_size, Some(2 * 1024 * 1024 - 1));
        assert_eq!(q.path_filters, vec!["projects"]);
        assert_eq!(q.exclude_terms, vec!["backup"]);
        assert_eq!(q.terms, vec!["fuzzy"]);

        let q2 = parse_query("app:calc .toml >=4k");
        assert_eq!(q2.kind_filter, Some(EntryKind::App));
        assert_eq!(q2.terms, vec!["calc"]);
        assert_eq!(q2.extensions, vec!["toml"]);
        assert_eq!(q2.min_size, Some(4096));
    }

    #[test]
    fn fuzzy_matching_ranks_exact_and_boundaries_highest() {
        let (s_exact, idx_exact) = fuzzy_match("fuzzy_scorer.rs", "fuzzy_scorer.rs").unwrap();
        let (s_prefix, idx_prefix) = fuzzy_match("fuzzy_scorer.rs", "fuzzy").unwrap();
        let (s_subseq, idx_subseq) = fuzzy_match("fuzzy_scorer.rs", "fsr").unwrap();

        assert!(s_exact > s_prefix);
        assert!(s_prefix > s_subseq);
        assert_eq!(idx_exact.len(), "fuzzy_scorer.rs".len());
        assert_eq!(idx_prefix, vec![0, 1, 2, 3, 4]);
        // 'f' at 0, 's' at 6 (boundary after '_'), 'r' at 13 (boundary after '.')
        assert_eq!(idx_subseq, vec![0, 6, 13]);
        assert!(fuzzy_match("keymap.toml", "zzz").is_none());
    }

    #[test]
    fn glob_and_exact_match_modes_work() {
        assert!(glob_match("welcome_guide.md", "*.md"));
        assert!(glob_match("keymap.toml", "key???.toml"));
        assert!(!glob_match("keymap.toml", "key??.toml"));
        assert!(glob_match("QuickFind", "*find"));

        let entries = sample_index();
        let glob_hits = run_search(
            &entries,
            "*_guide.md",
            Scope::All,
            SizeFilter::Any,
            SortMode::Relevance,
            MatchMode::Glob,
            &[],
        );
        assert_eq!(glob_hits.len(), 1);
        assert_eq!(entries[glob_hits[0].index].name, "welcome_guide.md");

        let exact_hits = run_search(
            &entries,
            "fsc",
            Scope::All,
            SizeFilter::Any,
            SortMode::Relevance,
            MatchMode::Exact,
            &[],
        );
        assert!(exact_hits.is_empty());
    }

    #[test]
    fn scope_size_extension_and_exclusion_filters_compose() {
        let entries = sample_index();
        let pinned = vec![String::from("/home/projects/kernel_notes.md")];

        let pinned_hits = run_search(
            &entries,
            "",
            Scope::Pinned,
            SizeFilter::Any,
            SortMode::Relevance,
            MatchMode::Fuzzy,
            &pinned,
        );
        assert_eq!(pinned_hits.len(), 1);
        assert_eq!(entries[pinned_hits[0].index].name, "kernel_notes.md");

        let big_md = run_search(
            &entries,
            "ext:md",
            Scope::Docs,
            SizeFilter::Over10K,
            SortMode::SizeDesc,
            MatchMode::Fuzzy,
            &pinned,
        );
        assert_eq!(big_md.len(), 1);
        assert_eq!(entries[big_md[0].index].size, 18_432);

        let excluded = run_search(
            &entries,
            "ext:md !kernel",
            Scope::Docs,
            SizeFilter::Any,
            SortMode::NameAsc,
            MatchMode::Fuzzy,
            &[],
        );
        assert!(!excluded.is_empty());
        assert!(excluded
            .iter()
            .all(|h| !entries[h.index].name.contains("kernel")));
    }

    #[test]
    fn parses_freemodos_app_manifest_safely() {
        let raw = "\
# comment
id quickfind
version 0.1.0
name QuickFind
summary Instant search utility
kind app
entry bin/quickfind.elf
caps home-files
";
        let m = parse_app_manifest(raw);
        assert_eq!(m.id, "quickfind");
        assert_eq!(m.version, "0.1.0");
        assert_eq!(m.name, "QuickFind");
        assert_eq!(m.summary, "Instant search utility");
        assert_eq!(m.entry, "bin/quickfind.elf");
        assert_eq!(m.caps, "home-files");
    }

    #[test]
    fn preview_formats_text_and_binary_hex_cleanly() {
        let text = b"line one\r\n\tindented\nline three\nline four\n";
        match format_bytes_preview(text, text.len() as u64, 2, 20) {
            PreviewContent::Text {
                encoding,
                lines,
                total_lines,
                truncated,
            } => {
                assert_eq!(encoding, "ASCII");
                assert_eq!(lines, vec!["line one", "  indented"]);
                assert_eq!(total_lines, 5);
                assert!(truncated);
            }
            other => panic!("expected text preview, got {other:?}"),
        }

        let elf = b"\x7FELF\x02\x01\x01\x00\x00\x00\x00\x00";
        match format_bytes_preview(elf, 65536, 4, 32) {
            PreviewContent::Hex {
                format_label,
                rows,
                total_bytes,
            } => {
                assert_eq!(format_label, "ELF64 Native Executable");
                assert_eq!(total_bytes, 65536);
                assert!(rows[0].starts_with("0000 7F454C46"));
                assert!(rows[0].contains(".ELF"));
            }
            other => panic!("expected hex preview, got {other:?}"),
        }
    }

    #[test]
    fn state_serialization_round_trips_and_tolerates_corrupt_lines() {
        let mut st = PersistedState {
            scope: Scope::Code,
            sort: SortMode::SizeDesc,
            mode: MatchMode::Glob,
            pinned_paths: vec![
                String::from("/home/a.rs"),
                String::from("/home/apps/quickfind/bin/quickfind.elf"),
            ],
            recent_queries: vec![String::from("ext:rs"), String::from("app:")],
        };
        assert!(!toggle_pin(&mut st.pinned_paths, "/home/a.rs"));
        assert!(toggle_pin(&mut st.pinned_paths, "/home/b.md"));
        push_recent_query(&mut st.recent_queries, "keymap");

        let serialized = serialize_state(&st);
        let noisy = format!("garbage\n{serialized}unknown=value\nscope=invalid\n");
        let parsed = deserialize_state(&noisy);

        assert_eq!(parsed.scope, Scope::Code);
        assert_eq!(parsed.sort, SortMode::SizeDesc);
        assert_eq!(parsed.mode, MatchMode::Glob);
        assert_eq!(parsed.pinned_paths, st.pinned_paths);
        assert_eq!(parsed.recent_queries[0], "keymap");
    }

    #[test]
    fn size_parsing_formatting_and_classification() {
        assert_eq!(parse_size_literal("512b"), Some(512));
        assert_eq!(parse_size_literal("4k"), Some(4096));
        assert_eq!(parse_size_literal("2MB"), Some(2 * 1024 * 1024));
        assert_eq!(parse_size_literal("bad"), None);

        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(2 * 1024 * 1024 + 512 * 1024), "2.5 MB");

        assert_eq!(extract_extension(".manifest"), "");
        assert_eq!(extract_extension("Archive.FMP"), "fmp");
        assert_eq!(classify_entry("fmp", false), EntryKind::Archive);
        assert_eq!(classify_entry("rs", false), EntryKind::Code);
        assert_eq!(classify_entry("svg", false), EntryKind::Media);
        assert_eq!(classify_entry("", true), EntryKind::Dir);
    }

    #[test]
    fn sorting_modes_order_deterministically() {
        let entries = sample_index();
        let by_size = run_search(
            &entries,
            "",
            Scope::All,
            SizeFilter::Any,
            SortMode::SizeDesc,
            MatchMode::Fuzzy,
            &[],
        );
        assert!(by_size.len() >= 4);
        for pair in by_size.windows(2) {
            assert!(entries[pair[0].index].size >= entries[pair[1].index].size);
        }

        let by_name = run_search(
            &entries,
            "",
            Scope::Docs,
            SizeFilter::Any,
            SortMode::NameAsc,
            MatchMode::Fuzzy,
            &[],
        );
        for pair in by_name.windows(2) {
            let a = entries[pair[0].index].name.to_ascii_lowercase();
            let b = entries[pair[1].index].name.to_ascii_lowercase();
            assert!(a <= b);
        }
    }

    #[test]
    fn scope_tabs_and_empty_query_cycle_cleanly() {
        assert_eq!(Scope::ALL_TABS.len(), 6);
        assert!(parse_query("   ").is_empty());
        assert!(!parse_query("ext:rs").is_empty());
        let mut s = Scope::All;
        for expected in Scope::ALL_TABS {
            assert_eq!(s, expected);
            s = s.next();
        }
        assert_eq!(s, Scope::All);
    }

    #[test]
    fn formats_app_versions_and_preview_ellipsis_cleanly() {
        assert_eq!(format_app_version("system"), "system");
        assert_eq!(format_app_version("installed"), "installed");
        assert_eq!(format_app_version("0.2.0"), "v0.2.0");
        assert_eq!(format_app_version("v1.0.0"), "v1.0.0");
        assert_eq!(format_app_version(""), "--");

        let long_line = b"0123456789abcdefghijklmnopqrstuvwxyz";
        match format_bytes_preview(long_line, long_line.len() as u64, 4, 15) {
            PreviewContent::Text { lines, .. } => {
                assert_eq!(lines[0].len(), 15);
                assert!(lines[0].ends_with("..."));
            }
            other => panic!("expected text preview, got {other:?}"),
        }
    }

    #[test]
    fn regex_matcher_supports_anchors_classes_alternation_and_quantifiers() {
        assert!(regex_match("fuzzy_scorer.rs", r"^fuzzy.*\.rs$").is_some());
        assert!(regex_match("fuzzy_scorer.rs", r"^exact").is_none());
        assert!(regex_match("report_2026.md", r"report_\d+\.(md|txt)$").is_some());
        assert!(regex_match("main.rs", r"[a-z]+\.rs").is_some());
        assert!(regex_match("123.rs", r"[^0-9]+\.rs").is_none());
        assert!(regex_match("anything", "[unclosed").is_none());

        let entries = sample_index();
        let hits = run_search(
            &entries,
            r"\.(rs|toml)$",
            Scope::All,
            SizeFilter::Any,
            SortMode::Relevance,
            MatchMode::Regex,
            &[],
        );
        assert!(!hits.is_empty());
        assert!(hits
            .iter()
            .all(|h| matches!(entries[h.index].ext.as_str(), "rs" | "toml")));
    }
}
