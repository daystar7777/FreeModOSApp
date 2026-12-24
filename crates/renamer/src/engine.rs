//! Core PowerRename-style batch renaming engine (`no_std + alloc`, zero float).
//! Handles find/replace (literal & wildcard `*`/`?` with `$1..$9` captures),
//! prefix/suffix, case transforms, sequential numbering, FAT/LFN validation,
//! case-insensitive collision detection, two-phase safe rename execution,
//! undo stack, presets, and state serialization.

use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};

pub const SAMPLES_DIR: &str = "/home/.appdata/renamer/samples";
pub const APPDATA_DIR: &str = "/home/.appdata/renamer";
pub const STATE_PATH: &str = "/home/.appdata/renamer/state.txt";
pub const MAX_UNDO_BATCHES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileItem {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub selected: bool,
    pub protected: bool,
}

impl FileItem {
    pub fn file(name: impl Into<String>, size: u64) -> Self {
        Self {
            name: name.into(),
            is_dir: false,
            size,
            selected: true,
            protected: false,
        }
    }

    #[cfg(test)]
    pub fn dir(name: impl Into<String>, protected: bool) -> Self {
        Self {
            name: name.into(),
            is_dir: true,
            size: 0,
            selected: false,
            protected,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseMode {
    Keep,
    Lower,
    Upper,
    Title,
    Snake,
    Kebab,
}

impl CaseMode {
    pub const ALL: [Self; 6] = [
        Self::Keep,
        Self::Lower,
        Self::Upper,
        Self::Title,
        Self::Snake,
        Self::Kebab,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Keep => "Keep",
            Self::Lower => "lower",
            Self::Upper => "UPPER",
            Self::Title => "Title",
            Self::Snake => "snake",
            Self::Kebab => "kebab",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Lower => "lower",
            Self::Upper => "upper",
            Self::Title => "title",
            Self::Snake => "snake",
            Self::Kebab => "kebab",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "lower" => Self::Lower,
            "upper" => Self::Upper,
            "title" => Self::Title,
            "snake" => Self::Snake,
            "kebab" => Self::Kebab,
            _ => Self::Keep,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyScope {
    NameOnly,
    NameAndExt,
    ExtOnly,
}

impl ApplyScope {
    pub const ALL: [Self; 3] = [Self::NameOnly, Self::NameAndExt, Self::ExtOnly];

    pub const fn label(self) -> &'static str {
        match self {
            Self::NameOnly => "Stem",
            Self::NameAndExt => "Full",
            Self::ExtOnly => "Ext",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::NameOnly => "stem",
            Self::NameAndExt => "full",
            Self::ExtOnly => "ext",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "full" => Self::NameAndExt,
            "ext" => Self::ExtOnly,
            _ => Self::NameOnly,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberPos {
    Off,
    Prefix,
    Suffix,
}

impl NumberPos {
    pub const ALL: [Self; 3] = [Self::Off, Self::Prefix, Self::Suffix];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Prefix => "Prefix",
            Self::Suffix => "Suffix",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Prefix => "prefix",
            Self::Suffix => "suffix",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "prefix" => Self::Prefix,
            "suffix" => Self::Suffix,
            _ => Self::Off,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameRule {
    pub find: String,
    pub replace: String,
    pub case_sensitive: bool,
    pub use_wildcards: bool,
    pub prefix: String,
    pub suffix: String,
    pub case_mode: CaseMode,
    pub scope: ApplyScope,
    pub num_pos: NumberPos,
    pub num_start: u32,
    pub num_step: u32,
    pub num_pad: u8,
    pub num_sep: String,
    pub include_dirs: bool,
}

impl Default for RenameRule {
    fn default() -> Self {
        Self {
            find: String::new(),
            replace: String::new(),
            case_sensitive: false,
            use_wildcards: false,
            prefix: String::new(),
            suffix: String::new(),
            case_mode: CaseMode::Keep,
            scope: ApplyScope::NameOnly,
            num_pos: NumberPos::Off,
            num_start: 1,
            num_step: 1,
            num_pad: 3,
            num_sep: String::from("_"),
            include_dirs: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    PhotoWeb = 0,
    Numbered = 1,
    DraftFinal = 2,
    Clear = 3,
}

impl PresetKind {
    pub const ALL: [Self; 4] = [
        Self::PhotoWeb,
        Self::Numbered,
        Self::DraftFinal,
        Self::Clear,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::PhotoWeb => "Photo & Web",
            Self::Numbered => "Numbered 001",
            Self::DraftFinal => "Draft -> Final",
            Self::Clear => "Clear Rules",
        }
    }

    pub fn rule(self) -> RenameRule {
        match self {
            Self::PhotoWeb => RenameRule {
                find: String::from("IMG_2026_"),
                replace: String::from("trip_"),
                case_sensitive: false,
                use_wildcards: false,
                prefix: String::new(),
                suffix: String::new(),
                case_mode: CaseMode::Snake,
                scope: ApplyScope::NameAndExt,
                num_pos: NumberPos::Off,
                num_start: 1,
                num_step: 1,
                num_pad: 3,
                num_sep: String::from("_"),
                include_dirs: false,
            },
            Self::Numbered => RenameRule {
                find: String::new(),
                replace: String::new(),
                case_sensitive: false,
                use_wildcards: false,
                prefix: String::new(),
                suffix: String::new(),
                case_mode: CaseMode::Keep,
                scope: ApplyScope::NameOnly,
                num_pos: NumberPos::Prefix,
                num_start: 1,
                num_step: 1,
                num_pad: 3,
                num_sep: String::from("_"),
                include_dirs: false,
            },
            Self::DraftFinal => RenameRule {
                find: String::from("Draft"),
                replace: String::from("Final"),
                case_sensitive: false,
                use_wildcards: false,
                prefix: String::new(),
                suffix: String::from("_v2"),
                case_mode: CaseMode::Title,
                scope: ApplyScope::NameOnly,
                num_pos: NumberPos::Off,
                num_start: 1,
                num_step: 1,
                num_pad: 3,
                num_sep: String::from("_"),
                include_dirs: false,
            },
            Self::Clear => RenameRule::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewStatus {
    Ready,
    Unchanged,
    Unchecked,
    SkippedDir,
    Protected,
    Collision,
    InvalidName,
}

impl PreviewStatus {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Ready => "READY",
            Self::Unchanged => "SAME",
            Self::Unchecked => "SKIP",
            Self::SkippedDir => "FOLDER",
            Self::Protected => "LOCKED",
            Self::Collision => "CONFLICT",
            Self::InvalidName => "INVALID",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRow {
    pub item_index: usize,
    pub old_name: String,
    pub new_name: String,
    pub is_dir: bool,
    pub size: u64,
    pub selected: bool,
    pub protected: bool,
    pub status: PreviewStatus,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PreviewSummary {
    pub total: usize,
    pub selected: usize,
    pub ready: usize,
    pub unchanged: usize,
    pub collisions: usize,
    pub invalid: usize,
}

impl PreviewSummary {
    pub const fn can_apply(self) -> bool {
        self.ready > 0 && self.collisions == 0 && self.invalid == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameBatch {
    pub dir: String,
    pub ops: Vec<(String, String)>, // (old_name, new_name)
}

/// Starter demo dataset seeded into `/home/.appdata/renamer/samples` (or used in-memory).
pub fn default_sample_files() -> Vec<(&'static str, &'static [u8])> {
    alloc::vec![
        ("IMG_2026_001.JPG", b"FreeModOS sample photo asset #1\n"),
        ("IMG_2026_002.JPG", b"FreeModOS sample photo asset #2\n"),
        ("IMG_2026_003.JPG", b"FreeModOS sample photo asset #3\n"),
        ("IMG_2026_004.JPG", b"FreeModOS sample photo asset #4\n"),
        ("Meeting Notes Draft.txt", b"Q4 Architecture Sync - Draft Notes\n"),
        ("Project Spec Draft.md", b"# FreeModOS Batch Renamer Spec (Draft)\n"),
        ("Capture_Raw_01.PNG", b"Sample screenshot metadata #1\n"),
        ("Capture_Raw_02.PNG", b"Sample screenshot metadata #2\n"),
        ("changelog.md", b"# Changelog\n- 0.1.0 Initial release\n"),
        ("readme.txt", b"Batch Renamer sample workspace.\n"),
    ]
}

pub fn default_sample_items() -> Vec<FileItem> {
    default_sample_files()
        .into_iter()
        .map(|(name, data)| FileItem::file(name, data.len() as u64))
        .collect()
}

/// Splits filename into `(stem, ext_with_dot)`.
/// Directories have no extension (`(name, "")`).
/// Dotfiles like `.gitignore` keep stem = `.gitignore`, ext = `""`.
pub fn split_stem_ext(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    match name.rfind('.') {
        Some(pos) if pos > 0 && pos + 1 < name.len() => (&name[..pos], &name[pos..]),
        _ => (name, ""),
    }
}

/// Validates a single FAT32/LFN filename component.
pub fn is_valid_filename(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 255 || bytes == b"." || bytes == b".." {
        return false;
    }
    if matches!(bytes.last(), Some(b'.' | b' ')) {
        return false;
    }
    for ch in name.chars() {
        let code = ch as u32;
        if code < 0x20 || code == 0x7F {
            return false;
        }
        if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            return false;
        }
    }
    true
}

/// Checks if a directory path is permitted under `/home` without traversal.
pub fn sanitize_home_dir(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() || !parts[0].eq_ignore_ascii_case("home") {
        return None;
    }
    let mut out = String::from("/home");
    for seg in &parts[1..] {
        out.push('/');
        out.push_str(seg);
    }
    Some(out)
}

pub fn join_path(dir: &str, name: &str) -> String {
    let mut out = String::from(dir.trim_end_matches('/'));
    if out.is_empty() {
        out.push('/');
    } else {
        out.push('/');
    }
    out.push_str(name);
    out
}

pub fn parent_home_dir(dir: &str) -> String {
    let trimmed = dir.trim_end_matches('/');
    if trimmed.eq_ignore_ascii_case("/home") || trimmed.is_empty() {
        return String::from("/home");
    }
    // From inside appdata samples, "Up" jumps directly to /home rather than internal .appdata.
    if trimmed.eq_ignore_ascii_case(SAMPLES_DIR) || trimmed.eq_ignore_ascii_case(APPDATA_DIR) {
        return String::from("/home");
    }
    match trimmed.rfind('/') {
        Some(pos) if pos >= 5 => {
            let parent = &trimmed[..pos];
            if parent.len() < 5 || !parent[..5].eq_ignore_ascii_case("/home") {
                String::from("/home")
            } else {
                String::from(parent)
            }
        }
        _ => String::from("/home"),
    }
}

fn is_account_hex_dir(name: &str) -> bool {
    name.len() == 8 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Protects system directories directly under `/home` from accidental renaming,
/// while keeping `/home/.appdata/renamer/samples` freely editable.
pub fn is_protected_entry(dir: &str, name: &str) -> bool {
    let d = dir.trim_end_matches('/');
    if d.eq_ignore_ascii_case(SAMPLES_DIR) {
        return false;
    }
    if name.starts_with(".__ren_") {
        return true;
    }
    if d.eq_ignore_ascii_case("/home") {
        if ["apps", ".sys", ".sysconf", ".appdata", ".trash", ".pkgd"]
            .iter()
            .any(|p| p.eq_ignore_ascii_case(name))
        {
            return true;
        }
        if is_account_hex_dir(name) {
            return true;
        }
    }
    false
}

/// Case-insensitive or case-sensitive substring replace (UTF-8 safe).
pub fn replace_literal(input: &str, find: &str, replace: &str, case_sensitive: bool) -> String {
    if find.is_empty() {
        return String::from(input);
    }
    if case_sensitive {
        return input.replace(find, replace);
    }
    let hay_chars: Vec<(usize, char)> = input.char_indices().collect();
    let needle_lower: Vec<char> = find.chars().map(|c| c.to_ascii_lowercase()).collect();
    if needle_lower.is_empty() || hay_chars.len() < needle_lower.len() {
        return String::from(input);
    }
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < hay_chars.len() {
        if i + needle_lower.len() <= hay_chars.len() {
            let mut matched = true;
            for j in 0..needle_lower.len() {
                if hay_chars[i + j].1.to_ascii_lowercase() != needle_lower[j] {
                    matched = false;
                    break;
                }
            }
            if matched {
                out.push_str(replace);
                i += needle_lower.len();
                continue;
            }
        }
        out.push(hay_chars[i].1);
        i += 1;
    }
    out
}

/// Matches a wildcard pattern (`*` = 0+ chars, `?` = 1 char) against `text` and returns
/// captured group strings for each `*` and `?` token in order.
fn wildcard_match_captures(
    text: &[char],
    pat: &[char],
    case_sensitive: bool,
) -> Option<Vec<String>> {
    fn eq_ch(a: char, b: char, cs: bool) -> bool {
        if cs {
            a == b
        } else {
            a.to_ascii_lowercase() == b.to_ascii_lowercase()
        }
    }

    fn dfs(
        text: &[char],
        ti: usize,
        pat: &[char],
        pi: usize,
        cs: bool,
        caps: &mut Vec<(usize, usize)>,
        steps: &mut usize,
    ) -> bool {
        *steps += 1;
        if *steps > 4096 {
            return false;
        }
        if pi == pat.len() {
            return ti == text.len();
        }
        match pat[pi] {
            '*' => {
                // Non-greedy first so `IMG_*_*` splits cleanly on first `_`
                let cap_idx = caps.len();
                caps.push((ti, ti));
                for end in ti..=text.len() {
                    caps[cap_idx] = (ti, end);
                    if dfs(text, end, pat, pi + 1, cs, caps, steps) {
                        return true;
                    }
                }
                caps.pop();
                false
            }
            '?' => {
                if ti < text.len() {
                    caps.push((ti, ti + 1));
                    if dfs(text, ti + 1, pat, pi + 1, cs, caps, steps) {
                        return true;
                    }
                    caps.pop();
                }
                false
            }
            pc => {
                if ti < text.len() && eq_ch(text[ti], pc, cs) {
                    dfs(text, ti + 1, pat, pi + 1, cs, caps, steps)
                } else {
                    false
                }
            }
        }
    }

    let mut spans = Vec::new();
    let mut steps = 0;
    if dfs(text, 0, pat, 0, case_sensitive, &mut spans, &mut steps) {
        let mut out = Vec::with_capacity(spans.len());
        for (s, e) in spans {
            let seg: String = text[s..e].iter().collect();
            out.push(seg);
        }
        Some(out)
    } else {
        None
    }
}

/// Applies find/replace using either literal matching or `*`/`?` wildcard capture replacement.
pub fn apply_find_replace(
    input: &str,
    find: &str,
    replace: &str,
    case_sensitive: bool,
    use_wildcards: bool,
) -> String {
    if find.is_empty() {
        return String::from(input);
    }
    if !use_wildcards || (!find.contains('*') && !find.contains('?')) {
        return replace_literal(input, find, replace, case_sensitive);
    }
    let text_chars: Vec<char> = input.chars().collect();
    let pat_chars: Vec<char> = find.chars().collect();
    let Some(caps) = wildcard_match_captures(&text_chars, &pat_chars, case_sensitive) else {
        return String::from(input);
    };
    let mut out = String::new();
    let mut chars = replace.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' {
            match chars.peek().copied() {
                Some('$') => {
                    chars.next();
                    out.push('$');
                }
                Some('0') => {
                    chars.next();
                    out.push_str(input);
                }
                Some(d @ '1'..='9') => {
                    chars.next();
                    let idx = (d as u8 - b'1') as usize;
                    if let Some(val) = caps.get(idx) {
                        out.push_str(val);
                    }
                }
                _ => out.push('$'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn apply_case_str(input: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Keep => String::from(input),
        CaseMode::Lower => input.to_lowercase(),
        CaseMode::Upper => input.to_uppercase(),
        CaseMode::Title => {
            let mut out = String::with_capacity(input.len());
            let mut new_word = true;
            for ch in input.chars() {
                if matches!(ch, ' ' | '_' | '-' | '.' | '(' | '[' | '/') {
                    out.push(ch);
                    new_word = true;
                } else if new_word {
                    for uc in ch.to_uppercase() {
                        out.push(uc);
                    }
                    new_word = false;
                } else {
                    for lc in ch.to_lowercase() {
                        out.push(lc);
                    }
                }
            }
            out
        }
        CaseMode::Snake => to_delimited_case(input, '_'),
        CaseMode::Kebab => to_delimited_case(input, '-'),
    }
}

fn to_delimited_case(input: &str, delim: char) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 4);
    let mut prev_was_delim = true;
    for i in 0..chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() || ch == '_' || ch == '-' {
            if !prev_was_delim {
                out.push(delim);
                prev_was_delim = true;
            }
            continue;
        }
        // Insert separator at camelCase boundaries (e.g. `myFile` -> `my_file`, `HTMLDoc` -> `html_doc`)
        if i > 0 && ch.is_uppercase() && !prev_was_delim {
            let prev = chars[i - 1];
            let next_lower = i + 1 < chars.len() && chars[i + 1].is_lowercase();
            if prev.is_lowercase() || prev.is_ascii_digit() || (prev.is_uppercase() && next_lower) {
                out.push(delim);
            }
        }
        for lc in ch.to_lowercase() {
            out.push(lc);
        }
        prev_was_delim = false;
    }
    while out.ends_with(delim) {
        out.pop();
    }
    out
}

/// Formats a sequential counter value with zero-padding (`1..=6` digits).
pub fn format_counter(value: u32, pad: u8) -> String {
    let width = (pad.clamp(1, 6)) as usize;
    format!("{:0width$}", value, width = width)
}

/// Computes the candidate new filename for a single item at counter value `seq_val`.
pub fn transform_name(item: &FileItem, rule: &RenameRule, seq_val: u32) -> String {
    let (raw_stem, raw_ext_dot) = split_stem_ext(&item.name, item.is_dir);
    let raw_ext = raw_ext_dot.strip_prefix('.').unwrap_or("");

    // Step 1: Find & Replace according to scope
    let (mut stem, mut ext_dot) = match rule.scope {
        ApplyScope::NameOnly => (
            apply_find_replace(
                raw_stem,
                &rule.find,
                &rule.replace,
                rule.case_sensitive,
                rule.use_wildcards,
            ),
            String::from(raw_ext_dot),
        ),
        ApplyScope::ExtOnly => {
            if raw_ext_dot.is_empty() {
                (String::from(raw_stem), String::new())
            } else {
                let replaced_ext = apply_find_replace(
                    raw_ext,
                    &rule.find,
                    &rule.replace,
                    rule.case_sensitive,
                    rule.use_wildcards,
                );
                let new_ext_dot = if replaced_ext.is_empty() {
                    String::new()
                } else {
                    format!(".{replaced_ext}")
                };
                (String::from(raw_stem), new_ext_dot)
            }
        }
        ApplyScope::NameAndExt => {
            let full = apply_find_replace(
                &item.name,
                &rule.find,
                &rule.replace,
                rule.case_sensitive,
                rule.use_wildcards,
            );
            let (s, e) = split_stem_ext(&full, item.is_dir);
            (String::from(s), String::from(e))
        }
    };

    // Step 2: Prefix & Suffix (always on stem so extensions stay intact)
    if !rule.prefix.is_empty() {
        let mut s = String::with_capacity(rule.prefix.len() + stem.len());
        s.push_str(&rule.prefix);
        s.push_str(&stem);
        stem = s;
    }
    if !rule.suffix.is_empty() {
        stem.push_str(&rule.suffix);
    }

    // Step 3: Case transform
    match rule.scope {
        ApplyScope::NameOnly => {
            stem = apply_case_str(&stem, rule.case_mode);
        }
        ApplyScope::ExtOnly => {
            if !ext_dot.is_empty() {
                let ext_case = match rule.case_mode {
                    CaseMode::Snake | CaseMode::Kebab => CaseMode::Lower,
                    other => other,
                };
                let e = apply_case_str(&ext_dot[1..], ext_case);
                ext_dot = if e.is_empty() { String::new() } else { format!(".{e}") };
            }
        }
        ApplyScope::NameAndExt => {
            stem = apply_case_str(&stem, rule.case_mode);
            if !ext_dot.is_empty() {
                let ext_case = match rule.case_mode {
                    CaseMode::Snake | CaseMode::Kebab => CaseMode::Lower,
                    other => other,
                };
                let e = apply_case_str(&ext_dot[1..], ext_case);
                ext_dot = if e.is_empty() { String::new() } else { format!(".{e}") };
            }
        }
    }

    // Step 4: Sequential numbering
    match rule.num_pos {
        NumberPos::Off => {}
        NumberPos::Prefix => {
            let num = format_counter(seq_val, rule.num_pad);
            stem = format!("{num}{}{stem}", rule.num_sep);
        }
        NumberPos::Suffix => {
            let num = format_counter(seq_val, rule.num_pad);
            stem = format!("{stem}{}{num}", rule.num_sep);
        }
    }

    let mut out = stem;
    out.push_str(&ext_dot);
    out
}

/// Computes live preview rows and collision-checked summary for all directory items.
pub fn compute_preview(items: &[FileItem], rule: &RenameRule) -> (Vec<PreviewRow>, PreviewSummary) {
    let mut rows = Vec::with_capacity(items.len());
    let mut seq = rule.num_start;
    let step = rule.num_step.max(1);

    for (idx, item) in items.iter().enumerate() {
        if item.protected {
            rows.push(PreviewRow {
                item_index: idx,
                old_name: item.name.clone(),
                new_name: item.name.clone(),
                is_dir: item.is_dir,
                size: item.size,
                selected: false,
                protected: true,
                status: PreviewStatus::Protected,
            });
            continue;
        }
        if item.is_dir && !rule.include_dirs {
            rows.push(PreviewRow {
                item_index: idx,
                old_name: item.name.clone(),
                new_name: item.name.clone(),
                is_dir: true,
                size: item.size,
                selected: false,
                protected: false,
                status: PreviewStatus::SkippedDir,
            });
            continue;
        }
        if !item.selected {
            rows.push(PreviewRow {
                item_index: idx,
                old_name: item.name.clone(),
                new_name: item.name.clone(),
                is_dir: item.is_dir,
                size: item.size,
                selected: false,
                protected: false,
                status: PreviewStatus::Unchecked,
            });
            continue;
        }

        let new_name = transform_name(item, rule, seq);
        seq = seq.saturating_add(step);

        let status = if !is_valid_filename(&new_name) {
            PreviewStatus::InvalidName
        } else if new_name == item.name {
            PreviewStatus::Unchanged
        } else {
            PreviewStatus::Ready
        };

        rows.push(PreviewRow {
            item_index: idx,
            old_name: item.name.clone(),
            new_name,
            is_dir: item.is_dir,
            size: item.size,
            selected: true,
            protected: false,
            status,
        });
    }

    // FAT32-safe case-insensitive collision detection across the whole directory.
    let mut final_counts: BTreeMap<String, usize> = BTreeMap::new();
    for row in &rows {
        let effective = match row.status {
            PreviewStatus::Ready => row.new_name.to_ascii_lowercase(),
            _ => row.old_name.to_ascii_lowercase(),
        };
        *final_counts.entry(effective).or_insert(0) += 1;
    }

    let mut summary = PreviewSummary {
        total: rows.len(),
        ..PreviewSummary::default()
    };

    for row in &mut rows {
        if row.selected {
            summary.selected += 1;
        }
        if row.status == PreviewStatus::Ready {
            let key = row.new_name.to_ascii_lowercase();
            if final_counts.get(&key).copied().unwrap_or(0) > 1 {
                row.status = PreviewStatus::Collision;
            }
        }
        match row.status {
            PreviewStatus::Ready => summary.ready += 1,
            PreviewStatus::Unchanged => summary.unchanged += 1,
            PreviewStatus::Collision => summary.collisions += 1,
            PreviewStatus::InvalidName => summary.invalid += 1,
            _ => {}
        }
    }

    (rows, summary)
}

/// Abstract filesystem rename hook so 2-phase execution & rollback can be thoroughly unit-tested on host.
pub trait FileSystemOps {
    fn rename(&mut self, old_path: &str, new_path: &str) -> Result<(), String>;
}

/// Executes a batch of `(old_name, new_name)` renames inside `dir` using a 2-phase temporary
/// staging protocol so case-only renames (`IMG.JPG -> img.jpg`), swaps (`a -> b, b -> a`),
/// and chains (`1 -> 2, 2 -> 3`) succeed safely and roll back cleanly on any I/O error.
pub fn execute_two_phase_rename<F: FileSystemOps>(
    fs: &mut F,
    dir: &str,
    ops: &[(String, String)],
    batch_nonce: u64,
) -> Result<usize, String> {
    if ops.is_empty() {
        return Ok(0);
    }
    let mut temps: Vec<String> = Vec::with_capacity(ops.len());
    for i in 0..ops.len() {
        temps.push(format!(".__ren_{:x}_{}.tmp", batch_nonce, i));
    }

    // Phase 1: move each source -> unique temporary name
    let mut staged = 0usize;
    for (i, (old_name, _)) in ops.iter().enumerate() {
        let src = join_path(dir, old_name);
        let tmp = join_path(dir, &temps[i]);
        if let Err(err) = fs.rename(&src, &tmp) {
            // Roll back phase 1
            for j in (0..staged).rev() {
                let r_tmp = join_path(dir, &temps[j]);
                let r_src = join_path(dir, &ops[j].0);
                let _ = fs.rename(&r_tmp, &r_src);
            }
            return Err(format!("Stage failed for '{old_name}': {err}"));
        }
        staged += 1;
    }

    // Phase 2: move each temporary name -> final destination name
    let mut finalized = 0usize;
    for (i, (_, new_name)) in ops.iter().enumerate() {
        let tmp = join_path(dir, &temps[i]);
        let dst = join_path(dir, new_name);
        if let Err(err) = fs.rename(&tmp, &dst) {
            // Roll back finalized items back to temp, then all temps back to original sources
            for j in (0..finalized).rev() {
                let r_dst = join_path(dir, &ops[j].1);
                let r_tmp = join_path(dir, &temps[j]);
                let _ = fs.rename(&r_dst, &r_tmp);
            }
            for j in (0..staged).rev() {
                let r_tmp = join_path(dir, &temps[j]);
                let r_src = join_path(dir, &ops[j].0);
                let _ = fs.rename(&r_tmp, &r_src);
            }
            return Err(format!("Commit failed for '{new_name}': {err}"));
        }
        finalized += 1;
    }

    Ok(finalized)
}

/// Builds the reversed op list to undo a completed `RenameBatch`.
pub fn invert_batch(batch: &RenameBatch) -> Vec<(String, String)> {
    batch
        .ops
        .iter()
        .rev()
        .map(|(old_name, new_name)| (new_name.clone(), old_name.clone()))
        .collect()
}

pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        let kb = bytes / 1024;
        let tenth = ((bytes % 1024) * 10) / 1024;
        format!("{kb}.{tenth} KB")
    } else {
        let mb = bytes / (1024 * 1024);
        let tenth = ((bytes % (1024 * 1024)) * 10) / (1024 * 1024);
        format!("{mb}.{tenth} MB")
    }
}

pub fn sort_items(items: &mut [FileItem], ascending: bool) {
    items.sort_by(|a, b| {
        // Directories always first
        match (a.is_dir, b.is_dir) {
            (true, false) => return core::cmp::Ordering::Less,
            (false, true) => return core::cmp::Ordering::Greater,
            _ => {}
        }
        let al = a.name.to_ascii_lowercase();
        let bl = b.name.to_ascii_lowercase();
        let ord = al.cmp(&bl).then_with(|| a.name.cmp(&b.name));
        if ascending {
            ord
        } else {
            ord.reverse()
        }
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedState {
    pub dir: String,
    pub rule: RenameRule,
    pub undo_stack: Vec<RenameBatch>,
}

fn sanitize_line_val(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '\n' && c != '\r' && c != '\t')
        .collect()
}

pub fn serialize_state(state: &PersistedState) -> String {
    let r = &state.rule;
    let mut out = String::new();
    out.push_str("version=1\n");
    out.push_str(&format!("dir={}\n", sanitize_line_val(&state.dir)));
    out.push_str(&format!("find={}\n", sanitize_line_val(&r.find)));
    out.push_str(&format!("replace={}\n", sanitize_line_val(&r.replace)));
    out.push_str(&format!("prefix={}\n", sanitize_line_val(&r.prefix)));
    out.push_str(&format!("suffix={}\n", sanitize_line_val(&r.suffix)));
    out.push_str(&format!("case_sensitive={}\n", u8::from(r.case_sensitive)));
    out.push_str(&format!("use_wildcards={}\n", u8::from(r.use_wildcards)));
    out.push_str(&format!("case_mode={}\n", r.case_mode.code()));
    out.push_str(&format!("scope={}\n", r.scope.code()));
    out.push_str(&format!("num_pos={}\n", r.num_pos.code()));
    out.push_str(&format!("num_start={}\n", r.num_start));
    out.push_str(&format!("num_step={}\n", r.num_step));
    out.push_str(&format!("num_pad={}\n", r.num_pad));
    out.push_str(&format!("num_sep={}\n", sanitize_line_val(&r.num_sep)));
    out.push_str(&format!("include_dirs={}\n", u8::from(r.include_dirs)));
    for batch in state.undo_stack.iter().rev().take(MAX_UNDO_BATCHES).rev() {
        out.push_str(&format!("batch_dir={}\n", sanitize_line_val(&batch.dir)));
        for (old_n, new_n) in &batch.ops {
            out.push_str(&format!(
                "batch_op={}\t{}\n",
                sanitize_line_val(old_n),
                sanitize_line_val(new_n)
            ));
        }
        out.push_str("batch_end=1\n");
    }
    out
}

pub fn deserialize_state(raw: &str) -> Option<PersistedState> {
    let mut dir = String::from(SAMPLES_DIR);
    let mut rule = RenameRule::default();
    let mut undo_stack: Vec<RenameBatch> = Vec::new();
    let mut cur_batch: Option<RenameBatch> = None;
    let mut saw_version = false;

    for line in raw.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k {
            "version" if v == "1" => saw_version = true,
            "dir" => {
                if let Some(clean) = sanitize_home_dir(v) {
                    dir = clean;
                }
            }
            "find" => rule.find = v.to_string(),
            "replace" => rule.replace = v.to_string(),
            "prefix" => rule.prefix = v.to_string(),
            "suffix" => rule.suffix = v.to_string(),
            "case_sensitive" => rule.case_sensitive = v == "1",
            "use_wildcards" => rule.use_wildcards = v == "1",
            "case_mode" => rule.case_mode = CaseMode::from_code(v),
            "scope" => rule.scope = ApplyScope::from_code(v),
            "num_pos" => rule.num_pos = NumberPos::from_code(v),
            "num_start" => {
                if let Ok(n) = v.parse::<u32>() {
                    rule.num_start = n.min(9999);
                }
            }
            "num_step" => {
                if let Ok(n) = v.parse::<u32>() {
                    rule.num_step = n.clamp(1, 100);
                }
            }
            "num_pad" => {
                if let Ok(n) = v.parse::<u8>() {
                    rule.num_pad = n.clamp(1, 6);
                }
            }
            "num_sep" => rule.num_sep = v.to_string(),
            "include_dirs" => rule.include_dirs = v == "1",
            "batch_dir" => {
                if let Some(clean) = sanitize_home_dir(v) {
                    cur_batch = Some(RenameBatch {
                        dir: clean,
                        ops: Vec::new(),
                    });
                }
            }
            "batch_op" => {
                if let Some(ref mut batch) = cur_batch {
                    if let Some((old_n, new_n)) = v.split_once('\t') {
                        if is_valid_filename(old_n) && is_valid_filename(new_n) {
                            batch.ops.push((old_n.to_string(), new_n.to_string()));
                        }
                    }
                }
            }
            "batch_end" => {
                if let Some(batch) = cur_batch.take() {
                    if !batch.ops.is_empty() && undo_stack.len() < MAX_UNDO_BATCHES {
                        undo_stack.push(batch);
                    }
                }
            }
            _ => {}
        }
    }

    if !saw_version {
        return None;
    }
    Some(PersistedState {
        dir,
        rule,
        undo_stack,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{collections::BTreeSet, vec};

    struct MockFs {
        files: BTreeMap<String, String>, // lower_path -> actual_path
        fail_on_dest: Option<String>,
    }

    impl MockFs {
        fn new(paths: &[&str]) -> Self {
            let mut files = BTreeMap::new();
            for p in paths {
                files.insert(p.to_ascii_lowercase(), (*p).to_string());
            }
            Self {
                files,
                fail_on_dest: None,
            }
        }

        fn actual_names(&self) -> BTreeSet<String> {
            self.files.values().cloned().collect()
        }
    }

    impl FileSystemOps for MockFs {
        fn rename(&mut self, old_path: &str, new_path: &str) -> Result<(), String> {
            if let Some(ref bad) = self.fail_on_dest {
                if new_path == bad {
                    return Err(String::from("simulated EIO"));
                }
            }
            let old_key = old_path.to_ascii_lowercase();
            let new_key = new_path.to_ascii_lowercase();
            if !self.files.contains_key(&old_key) {
                return Err(format!("ENOENT: {old_path}"));
            }
            // Match FreeModOS FAT32 semantics: SYS_RENAME refuses existing destination (case-insensitively)
            if self.files.contains_key(&new_key) {
                return Err(format!("EEXIST: {new_path}"));
            }
            self.files.remove(&old_key);
            self.files.insert(new_key, new_path.to_string());
            Ok(())
        }
    }

    #[test]
    fn default_photo_web_preset_produces_clean_preview() {
        let items = default_sample_items();
        let rule = PresetKind::PhotoWeb.rule();
        let (rows, summary) = compute_preview(&items, &rule);

        assert_eq!(summary.total, 10);
        assert_eq!(summary.ready, 8);
        assert_eq!(summary.unchanged, 2);
        assert_eq!(summary.collisions, 0);
        assert_eq!(summary.invalid, 0);
        assert!(summary.can_apply());
        assert_eq!(rows[0].new_name, "trip_001.jpg");
        assert_eq!(rows[4].new_name, "meeting_notes_draft.txt");
        assert_eq!(rows[8].status, PreviewStatus::Unchanged);
        assert_eq!(rows[9].status, PreviewStatus::Unchanged);
    }

    #[test]
    fn find_replace_literal_and_case_sensitivity() {
        assert_eq!(
            apply_find_replace("Report_DRAFT_draft.txt", "draft", "final", false, false),
            "Report_final_final.txt"
        );
        assert_eq!(
            apply_find_replace("Report_DRAFT_draft.txt", "draft", "final", true, false),
            "Report_DRAFT_final.txt"
        );
    }

    #[test]
    fn wildcard_capture_and_backreference_replacement() {
        assert_eq!(
            apply_find_replace("IMG_2026_004", "IMG_*_*", "trip_$2_$1", false, true),
            "trip_004_2026"
        );
        assert_eq!(
            apply_find_replace("log_A_2026", "log_?_*", "$2-$1", true, true),
            "2026-A"
        );
        // Non-matching pattern leaves input untouched
        assert_eq!(
            apply_find_replace("readme", "IMG_*", "photo_$1", false, true),
            "readme"
        );
    }

    #[test]
    fn case_transforms_and_scopes_preserve_extensions() {
        let item = FileItem::file("MyCamera Shot 01.JPG", 1024);

        let mut rule = RenameRule {
            case_mode: CaseMode::Snake,
            scope: ApplyScope::NameOnly,
            ..RenameRule::default()
        };
        assert_eq!(transform_name(&item, &rule, 1), "my_camera_shot_01.JPG");

        rule.scope = ApplyScope::NameAndExt;
        assert_eq!(transform_name(&item, &rule, 1), "my_camera_shot_01.jpg");

        rule.case_mode = CaseMode::Kebab;
        assert_eq!(transform_name(&item, &rule, 1), "my-camera-shot-01.jpg");

        rule.case_mode = CaseMode::Upper;
        rule.scope = ApplyScope::ExtOnly;
        let lower_item = FileItem::file("notes.txt", 10);
        assert_eq!(transform_name(&lower_item, &rule, 1), "notes.TXT");

        rule.case_mode = CaseMode::Title;
        rule.scope = ApplyScope::NameOnly;
        let snake_item = FileItem::file("hello_world-notes.md", 10);
        assert_eq!(transform_name(&snake_item, &rule, 1), "Hello_World-Notes.md");
    }

    #[test]
    fn numbering_prefix_suffix_padding_and_step() {
        let items = vec![
            FileItem::file("alpha.png", 10),
            FileItem::file("beta.png", 10),
            FileItem {
                selected: false,
                ..FileItem::file("skipped.png", 10)
            },
            FileItem::file("gamma.png", 10),
        ];
        let rule = RenameRule {
            num_pos: NumberPos::Prefix,
            num_start: 10,
            num_step: 5,
            num_pad: 4,
            num_sep: String::from("-"),
            ..RenameRule::default()
        };
        let (rows, summary) = compute_preview(&items, &rule);
        assert_eq!(summary.ready, 3);
        assert_eq!(rows[0].new_name, "0010-alpha.png");
        assert_eq!(rows[1].new_name, "0015-beta.png");
        assert_eq!(rows[2].status, PreviewStatus::Unchecked);
        assert_eq!(rows[3].new_name, "0020-gamma.png");
    }

    #[test]
    fn collision_detection_catches_duplicates_and_untouched_conflicts_but_allows_swaps() {
        // Case 1: duplicate targets (case-insensitive on FAT32)
        let items = vec![
            FileItem::file("a_draft.txt", 10),
            FileItem::file("A_FINAL.txt", 10),
        ];
        let rule = RenameRule {
            find: String::from("draft"),
            replace: String::from("final"),
            ..RenameRule::default()
        };
        let (rows, summary) = compute_preview(&items, &rule);
        assert_eq!(summary.collisions, 1);
        assert!(!summary.can_apply());
        assert_eq!(rows[0].status, PreviewStatus::Collision);
        assert_eq!(rows[1].status, PreviewStatus::Unchanged);

        // Case 2: case-only self-rename is NOT a collision
        let single = vec![FileItem::file("README.TXT", 10)];
        let lower_rule = RenameRule {
            case_mode: CaseMode::Lower,
            scope: ApplyScope::NameAndExt,
            ..RenameRule::default()
        };
        let (rows2, summary2) = compute_preview(&single, &lower_rule);
        assert_eq!(summary2.ready, 1);
        assert_eq!(summary2.collisions, 0);
        assert!(summary2.can_apply());
        assert_eq!(rows2[0].new_name, "readme.txt");
    }

    #[test]
    fn invalid_filename_detection_blocks_apply() {
        let items = vec![FileItem::file("note.txt", 10)];
        let rule = RenameRule {
            prefix: String::from("bad:name/"),
            ..RenameRule::default()
        };
        let (rows, summary) = compute_preview(&items, &rule);
        assert_eq!(rows[0].status, PreviewStatus::InvalidName);
        assert_eq!(summary.invalid, 1);
        assert!(!summary.can_apply());
        assert!(!is_valid_filename("trailing."));
        assert!(!is_valid_filename("trailing "));
        assert!(!is_valid_filename(".."));
        assert!(is_valid_filename(".gitignore"));
    }

    #[test]
    fn two_phase_rename_handles_case_only_swaps_undo_and_rollback() {
        // Swap + case-only rename simultaneously on case-insensitive FAT32 mock!
        let mut fs = MockFs::new(&["/home/a.txt", "/home/b.txt", "/home/PHOTO.JPG"]);
        let ops = vec![
            ("a.txt".to_string(), "b.txt".to_string()),
            ("b.txt".to_string(), "a.txt".to_string()),
            ("PHOTO.JPG".to_string(), "photo.jpg".to_string()),
        ];
        let count = execute_two_phase_rename(&mut fs, "/home", &ops, 1).expect("rename ok");
        assert_eq!(count, 3);
        let names = fs.actual_names();
        assert!(names.contains("/home/a.txt"));
        assert!(names.contains("/home/b.txt"));
        assert!(names.contains("/home/photo.jpg"));
        assert!(!names.contains("/home/PHOTO.JPG"));

        // Undo restores exact original casing
        let batch = RenameBatch {
            dir: String::from("/home"),
            ops: ops.clone(),
        };
        let undo_ops = invert_batch(&batch);
        execute_two_phase_rename(&mut fs, "/home", &undo_ops, 2).expect("undo ok");
        assert!(fs.actual_names().contains("/home/PHOTO.JPG"));

        // Simulated Phase-2 error rolls back EVERY file cleanly!
        fs.fail_on_dest = Some(String::from("/home/photo.jpg"));
        let err = execute_two_phase_rename(&mut fs, "/home", &ops, 3);
        assert!(err.is_err());
        let after_rb = fs.actual_names();
        assert_eq!(after_rb.len(), 3);
        assert!(after_rb.contains("/home/a.txt"));
        assert!(after_rb.contains("/home/b.txt"));
        assert!(after_rb.contains("/home/PHOTO.JPG"));
    }

    #[test]
    fn protected_paths_and_home_dir_sanitization() {
        assert_eq!(sanitize_home_dir("/home"), Some(String::from("/home")));
        assert_eq!(
            sanitize_home_dir("/home/docs/2026/"),
            Some(String::from("/home/docs/2026"))
        );
        assert_eq!(sanitize_home_dir("/etc/passwd"), None);
        assert_eq!(sanitize_home_dir("/home/../sys"), None);

        assert!(is_protected_entry("/home", "apps"));
        assert!(is_protected_entry("/home", ".sysconf"));
        assert!(is_protected_entry("/home", "000003e8"));
        assert!(!is_protected_entry("/home", "photos"));
        assert!(!is_protected_entry(SAMPLES_DIR, "IMG_2026_001.JPG"));
        assert_eq!(parent_home_dir(SAMPLES_DIR), "/home");
        assert_eq!(parent_home_dir("/home/photos/2026"), "/home/photos");
    }

    #[test]
    fn directories_sorting_and_include_dirs_behavior() {
        let mut items = vec![
            FileItem::file("z_file.txt", 2048),
            FileItem::dir("SubFolder", false),
            FileItem::dir("apps", true),
            FileItem::file("a_file.txt", 512),
        ];
        sort_items(&mut items, true);
        assert!(items[0].is_dir && items[0].name == "apps");
        assert!(items[1].is_dir && items[1].name == "SubFolder");
        assert!(!items[2].is_dir && items[2].name == "a_file.txt");

        let mut rule = RenameRule {
            case_mode: CaseMode::Lower,
            include_dirs: false,
            ..RenameRule::default()
        };
        let (rows, _) = compute_preview(&items, &rule);
        assert_eq!(rows[0].status, PreviewStatus::Protected);
        assert_eq!(rows[1].status, PreviewStatus::SkippedDir);

        rule.include_dirs = true;
        items[1].selected = true;
        let (rows2, summary2) = compute_preview(&items, &rule);
        assert_eq!(rows2[1].status, PreviewStatus::Ready);
        assert_eq!(rows2[1].new_name, "subfolder");
        assert_eq!(summary2.ready, 1);

        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(2 * 1024 * 1024), "2.0 MB");
    }

    #[test]
    fn state_persistence_round_trip() {
        let state = PersistedState {
            dir: String::from("/home/photos"),
            rule: RenameRule {
                find: String::from("IMG_*"),
                replace: String::from("pic_$1"),
                case_sensitive: true,
                use_wildcards: true,
                prefix: String::from("2026_"),
                suffix: String::from("_web"),
                case_mode: CaseMode::Kebab,
                scope: ApplyScope::NameAndExt,
                num_pos: NumberPos::Suffix,
                num_start: 5,
                num_step: 2,
                num_pad: 4,
                num_sep: String::from("-"),
                include_dirs: true,
            },
            undo_stack: vec![RenameBatch {
                dir: String::from("/home/photos"),
                ops: vec![("OLD.JPG".to_string(), "new.jpg".to_string())],
            }],
        };
        let encoded = serialize_state(&state);
        let decoded = deserialize_state(&encoded).expect("valid state");
        assert_eq!(decoded, state);
    }
}
