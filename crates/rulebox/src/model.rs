//! Pure data model, filesystem abstraction (`FsBackend` + `MemoryFs`),
//! path-safety guardrails, curated Hazel-style rules, and 10-file sandbox fixtures
//! for RuleBox (`no_std + alloc`, zero floating-point arithmetic).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const APPDATA_DIR: &str = "/home/.appdata/rulebox";
pub const RULES_SAVE_PATH: &str = "/home/.appdata/rulebox/rules.json";
pub const EXPORT_JSON_PATH: &str = "/home/rulebox_rules.json";
pub const EXPORT_MD_PATH: &str = "/home/rulebox_audit.md";
pub const EXPORT_CSV_PATH: &str = "/home/rulebox_audit.csv";

/// Maximum file size backed up in memory when ConflictPolicy::Overwrite replaces a target.
pub const MAX_OVERWRITE_BACKUP_BYTES: usize = 256 * 1024;
/// Maximum file size read during Copy / safe fallback moves (2 MiB).
pub const MAX_COPY_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchMode {
    Extensions,
    Prefix,
    Contains,
    Glob,
}

impl MatchMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Extensions => "extensions",
            Self::Prefix => "prefix",
            Self::Contains => "contains",
            Self::Glob => "glob",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Extensions => "Ext",
            Self::Prefix => "Prefix",
            Self::Contains => "Contains",
            Self::Glob => "Glob *?",
        }
    }

    pub fn from_str_id(s: &str) -> Self {
        match s.trim() {
            "prefix" | "Prefix" => Self::Prefix,
            "contains" | "Contains" => Self::Contains,
            "glob" | "Glob" => Self::Glob,
            _ => Self::Extensions,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleAction {
    Move,
    Copy,
    RenamePattern,
    AuditOnly,
}

impl RuleAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Copy => "copy",
            Self::RenamePattern => "rename_pattern",
            Self::AuditOnly => "audit_only",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Move => "Move",
            Self::Copy => "Copy",
            Self::RenamePattern => "Rename",
            Self::AuditOnly => "Audit",
        }
    }

    pub fn from_str_id(s: &str) -> Self {
        match s.trim() {
            "copy" | "Copy" => Self::Copy,
            "rename_pattern" | "rename" | "Rename" => Self::RenamePattern,
            "audit_only" | "audit" | "Audit" => Self::AuditOnly,
            _ => Self::Move,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    Skip,
    NumberSuffix,
    Overwrite,
}

impl ConflictPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::NumberSuffix => "number_suffix",
            Self::Overwrite => "overwrite",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Skip => "Skip",
            Self::NumberSuffix => "Number Suffix",
            Self::Overwrite => "Overwrite",
        }
    }

    pub fn from_str_id(s: &str) -> Self {
        match s.trim() {
            "skip" | "Skip" => Self::Skip,
            "overwrite" | "Overwrite" => Self::Overwrite,
            _ => Self::NumberSuffix,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRule {
    pub id: u32,
    pub name: String,
    pub enabled: bool,
    pub watch_folder: String,
    pub match_mode: MatchMode,
    pub match_pattern: String,
    /// Strictly greater than `min_size_kib * 1024` bytes when > 0.
    pub min_size_kib: u64,
    /// Less than or equal to `max_size_kib * 1024` bytes when > 0.
    pub max_size_kib: u64,
    pub action: RuleAction,
    pub dest_dir: String,
    /// Supports `{stem}`, `{ext}`, `{idx}` tokens. Empty keeps original filename.
    pub rename_pattern: String,
    pub conflict_policy: ConflictPolicy,
    /// Optional organizational tag recorded in preview & audit logs.
    pub tag: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    None,
    Numbered,
    Skipped,
    Overwritten,
}

impl ConflictKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::None => "OK",
            Self::Numbered => "Suffix",
            Self::Skipped => "Skip",
            Self::Overwritten => "Overwrite",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanStatus {
    Planned,
    AuditOnly,
    SkippedConflict,
    BlockedSecurity,
    Applied,
    Failed,
}

impl PlanStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "Planned",
            Self::AuditOnly => "Audit",
            Self::SkippedConflict => "Skip",
            Self::BlockedSecurity => "Blocked",
            Self::Applied => "Applied",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanEntry {
    pub seq: usize,
    pub rule_id: u32,
    pub rule_name: String,
    pub action: RuleAction,
    pub source_path: String,
    pub target_path: String,
    pub size_bytes: u64,
    pub conflict: ConflictKind,
    pub status: PlanStatus,
    pub note: String,
    pub tag: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RollbackKind {
    MoveBack {
        current_path: String,
        original_path: String,
        overwritten_backup: Option<Vec<u8>>,
    },
    RemoveCopied {
        created_path: String,
        overwritten_backup: Option<Vec<u8>>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackEntry {
    pub rule_name: String,
    pub summary: String,
    pub kind: RollbackKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    DarkSlate,
    LightPaper,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::DarkSlate => Self::LightPaper,
            Self::LightPaper => Self::DarkSlate,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::DarkSlate => "Dark",
            Self::LightPaper => "Light",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightTab {
    DryRunDiff,
    ExecutionLog,
    RollbackJournal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    All,
    Actionable,
    BlockedOrConflict,
}

impl FilterMode {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Actionable,
            Self::Actionable => Self::BlockedOrConflict,
            Self::BlockedOrConflict => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Actionable => "Matched",
            Self::BlockedOrConflict => "Alerts",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceMode {
    LiveHome,
    SandboxDemo,
}

impl SourceMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::LiveHome => "Live /home",
            Self::SandboxDemo => "Sandbox 10",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Abstract filesystem backend shared between host `MemoryFs` (and in-app Sandbox)
/// and bare-metal FreeModOS `NativeFs` (`userlib::syscall`).
pub trait FsBackend {
    fn list_dir(&self, path: &str) -> Result<Vec<DiskEntry>, String>;
    fn exists(&self, path: &str) -> bool;
    fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, String>;
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String>;
    fn mkdir(&mut self, path: &str) -> Result<(), String>;
    fn rename(&mut self, from: &str, to: &str) -> Result<(), String>;
    fn unlink(&mut self, path: &str) -> Result<(), String>;

    fn ensure_dir_tree(&mut self, dir: &str) -> Result<(), String> {
        let mut cur = String::new();
        for seg in dir.split('/').filter(|s| !s.is_empty()) {
            cur.push('/');
            cur.push_str(seg);
            let _ = self.mkdir(&cur);
        }
        Ok(())
    }
}

/// Returns parent directory of an absolute normalized path.
pub fn parent_dir(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    let idx = trimmed.rfind('/')?;
    if idx == 0 {
        Some(String::from("/"))
    } else {
        Some(String::from(&trimmed[..idx]))
    }
}

/// Joins a normalized directory path and a single filename segment.
pub fn join_path(dir: &str, name: &str) -> String {
    let d = dir.trim_end_matches('/');
    if d.is_empty() {
        format!("/{name}")
    } else {
        format!("{d}/{name}")
    }
}

/// Extracts filename component from a path.
pub fn file_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(i) => &trimmed[i + 1..],
        None => trimmed,
    }
}

/// Protected system roots that user rules MUST NEVER read, write, move, or target.
pub const PROTECTED_PREFIXES: &[&str] = &[
    "/sys",
    "/bin",
    "/etc",
    "/boot",
    "/dev",
    "/proc",
    "/sbin",
    "/usr",
    "/lib",
    "/var",
    "/root",
    "/tmp",
    "/home/.appdata",
    "/home/apps",
];

/// Strictly validates that a user-configured rule path is canonical, free of
/// path traversal (`..`), and strictly confined inside `/home` (excluding
/// `/home/.appdata` and `/home/apps` as well as `/sys`, `/bin`, `/etc`, etc.).
pub fn validate_safe_home_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(String::from("Path cannot be empty"));
    }
    if !trimmed.starts_with('/') {
        return Err(format!("Relative path blocked: {trimmed}"));
    }
    if trimmed.contains('\\') || trimmed.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err(format!("Illegal path character in: {trimmed}"));
    }

    let mut segments: Vec<&str> = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() {
            continue;
        }
        if seg == ".." {
            return Err(format!("Path traversal '..' blocked: {trimmed}"));
        }
        if seg == "." {
            return Err(format!("Dot segment '.' blocked: {trimmed}"));
        }
        segments.push(seg);
    }

    if segments.is_empty() {
        return Err(String::from("Root '/' is protected"));
    }

    let mut normalized = String::new();
    for seg in &segments {
        normalized.push('/');
        normalized.push_str(seg);
    }

    let low = normalized.to_ascii_lowercase();
    for &prot in PROTECTED_PREFIXES {
        if low == prot || low.starts_with(&format!("{prot}/")) {
            return Err(format!("Protected path blocked: {normalized}"));
        }
    }

    if low != "/home" && !low.starts_with("/home/") {
        return Err(format!("Path outside /home blocked: {normalized}"));
    }

    Ok(normalized)
}

/// Validates a single output filename (rejecting path separators, `..`, or control chars).
pub fn validate_safe_filename(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err(format!("Invalid filename: {trimmed}"));
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err(format!("Unsafe filename traversal blocked: {trimmed}"));
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err(String::from("Control character in filename blocked"));
    }
    Ok(String::from(trimmed))
}

/// Preloaded 5 curated Hazel-style Smart Folder Rules.
pub fn default_curated_rules() -> Vec<FolderRule> {
    vec![
        FolderRule {
            id: 1,
            name: String::from("Sort Images"),
            enabled: true,
            watch_folder: String::from("/home"),
            match_mode: MatchMode::Extensions,
            match_pattern: String::from(".png,.jpg,.bmp,.gif,.svg"),
            min_size_kib: 0,
            max_size_kib: 0,
            action: RuleAction::Move,
            dest_dir: String::from("/home/Pictures"),
            rename_pattern: String::new(),
            conflict_policy: ConflictPolicy::NumberSuffix,
            tag: String::from("images"),
        },
        FolderRule {
            id: 2,
            name: String::from("Collect Documents"),
            enabled: true,
            watch_folder: String::from("/home"),
            match_mode: MatchMode::Extensions,
            match_pattern: String::from(".pdf,.docx,.xlsx,.pptx,.md"),
            min_size_kib: 0,
            max_size_kib: 0,
            action: RuleAction::Move,
            dest_dir: String::from("/home/Documents"),
            rename_pattern: String::new(),
            conflict_policy: ConflictPolicy::NumberSuffix,
            tag: String::from("docs"),
        },
        FolderRule {
            id: 3,
            name: String::from("Archive Logs"),
            enabled: true,
            watch_folder: String::from("/home"),
            match_mode: MatchMode::Extensions,
            match_pattern: String::from(".log,.tmp"),
            min_size_kib: 1,
            max_size_kib: 0,
            action: RuleAction::RenamePattern,
            dest_dir: String::from("/home/Logs"),
            rename_pattern: String::from("log_{stem}.{ext}"),
            conflict_policy: ConflictPolicy::NumberSuffix,
            tag: String::from("logs"),
        },
        FolderRule {
            id: 4,
            name: String::from("Organize Media"),
            enabled: true,
            watch_folder: String::from("/home"),
            match_mode: MatchMode::Extensions,
            match_pattern: String::from(".wav,.mid,.mp3"),
            min_size_kib: 0,
            max_size_kib: 0,
            action: RuleAction::Move,
            dest_dir: String::from("/home/Media"),
            rename_pattern: String::new(),
            conflict_policy: ConflictPolicy::NumberSuffix,
            tag: String::from("media"),
        },
        FolderRule {
            id: 5,
            name: String::from("Group Code & Data"),
            enabled: true,
            watch_folder: String::from("/home"),
            match_mode: MatchMode::Extensions,
            match_pattern: String::from(".rs,.json,.toml,.csv,.dxf,.stl"),
            min_size_kib: 0,
            max_size_kib: 0,
            action: RuleAction::Copy,
            dest_dir: String::from("/home/Projects"),
            rename_pattern: String::new(),
            conflict_policy: ConflictPolicy::NumberSuffix,
            tag: String::from("projects"),
        },
    ]
}

/// In-memory filesystem usable both in host unit tests and as RuleBox's built-in
/// 10-file Sandbox Sample Folder mode on bare-metal FreeModOS when `/home` is empty!
#[derive(Debug, Default, Clone)]
pub struct MemoryFs {
    pub dirs: Vec<String>,
    pub files: Vec<(String, Vec<u8>)>,
}

impl MemoryFs {
    pub fn new() -> Self {
        let mut fs = Self::default();
        fs.dirs.push(String::from("/home"));
        fs
    }

    /// Creates a realistic 10-file Sandbox Sample Folder under `/home` covering
    /// all 5 curated rules plus an edge-case small `.log` (<= 1 KiB).
    pub fn new_sandbox_sample() -> Self {
        let mut fs = Self::new();
        let samples: &[(&str, usize, u8)] = &[
            ("/home/holiday_photo.png", 24_576, 0x89),
            ("/home/wireframe_logo.svg", 4_096, b'<'),
            ("/home/q4_roadmap.pdf", 81_920, b'%'),
            ("/home/meeting_notes.md", 3_200, b'#'),
            ("/home/kernel_crash.log", 6_144, b'['),
            ("/home/build_cache.tmp", 2_048, b'T'),
            ("/home/tiny_trace.log", 512, b'.'),
            ("/home/synth_pad.wav", 65_536, b'R'),
            ("/home/main_engine.rs", 5_120, b'/'),
            ("/home/metrics_export.csv", 1_840, b'k'),
        ];
        for &(path, size, fill) in samples {
            let mut data = vec![fill; size];
            let hdr = format!("RuleBox sample: {path}\n");
            let hb = hdr.as_bytes();
            let copy_len = hb.len().min(data.len());
            data[..copy_len].copy_from_slice(&hb[..copy_len]);
            fs.insert_file(path, &data);
        }
        fs
    }

    pub fn insert_file(&mut self, path: &str, bytes: &[u8]) {
        if let Some(parent) = parent_dir(path) {
            let _ = self.ensure_dir_tree(&parent);
        }
        if let Some(slot) = self.files.iter_mut().find(|(p, _)| p == path) {
            slot.1 = bytes.to_vec();
        } else {
            self.files.push((String::from(path), bytes.to_vec()));
        }
    }

    #[cfg(test)]
    pub fn file_paths(&self) -> Vec<String> {
        let mut out: Vec<String> = self.files.iter().map(|(p, _)| p.clone()).collect();
        out.sort();
        out
    }
}

impl FsBackend for MemoryFs {
    fn list_dir(&self, path: &str) -> Result<Vec<DiskEntry>, String> {
        let norm = path.trim_end_matches('/');
        let norm = if norm.is_empty() { "/" } else { norm };
        if !self.dirs.iter().any(|d| d == norm) {
            return Err(format!("Directory not found: {norm}"));
        }
        let prefix = if norm == "/" {
            String::from("/")
        } else {
            format!("{norm}/")
        };
        let mut out = Vec::new();
        for d in &self.dirs {
            if let Some(rest) = d.strip_prefix(&prefix) {
                if !rest.is_empty() && !rest.contains('/') {
                    out.push(DiskEntry {
                        name: String::from(rest),
                        is_dir: true,
                        size: 0,
                    });
                }
            }
        }
        for (p, data) in &self.files {
            if let Some(rest) = p.strip_prefix(&prefix) {
                if !rest.is_empty() && !rest.contains('/') {
                    out.push(DiskEntry {
                        name: String::from(rest),
                        is_dir: false,
                        size: data.len() as u64,
                    });
                }
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn exists(&self, path: &str) -> bool {
        let norm = path.trim_end_matches('/');
        self.files.iter().any(|(p, _)| p == norm) || self.dirs.iter().any(|d| d == norm)
    }

    fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        self.files
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, data)| data[..data.len().min(max_bytes)].to_vec())
            .ok_or_else(|| format!("File not found: {path}"))
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        if let Some(parent) = parent_dir(path) {
            let _ = self.ensure_dir_tree(&parent);
        }
        if let Some(slot) = self.files.iter_mut().find(|(p, _)| p == path) {
            slot.1 = data.to_vec();
        } else {
            self.files.push((String::from(path), data.to_vec()));
        }
        Ok(())
    }

    fn mkdir(&mut self, path: &str) -> Result<(), String> {
        let norm = path.trim_end_matches('/');
        if !norm.is_empty() && !self.dirs.iter().any(|d| d == norm) {
            self.dirs.push(String::from(norm));
        }
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        let idx = self
            .files
            .iter()
            .position(|(p, _)| p == from)
            .ok_or_else(|| format!("Source file not found: {from}"))?;
        let (_, data) = self.files.remove(idx);
        if let Some(parent) = parent_dir(to) {
            let _ = self.ensure_dir_tree(&parent);
        }
        if let Some(slot) = self.files.iter_mut().find(|(p, _)| p == to) {
            slot.1 = data;
        } else {
            self.files.push((String::from(to), data));
        }
        Ok(())
    }

    fn unlink(&mut self, path: &str) -> Result<(), String> {
        if let Some(idx) = self.files.iter().position(|(p, _)| p == path) {
            self.files.remove(idx);
            Ok(())
        } else {
            Err(format!("Cannot unlink missing file: {path}"))
        }
    }
}
