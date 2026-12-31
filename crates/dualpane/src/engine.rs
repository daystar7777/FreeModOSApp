//! Core DualPane Commander engine, virtual filesystem abstraction, and state machine.
//! Pure `no_std + alloc` (zero float) so all logic compiles and tests on host AND bare-metal.
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::{
    collections::BTreeSet,
    format,
    string::String,
    vec,
    vec::Vec,
};
#[cfg(not(target_os = "none"))]
use alloc::collections::BTreeMap;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

use crate::layout::{PaneSide, SortColumn};

#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

pub const APPDATA_DIR: &str = "/home/.appdata/dualpane";
pub const STATE_FILE: &str = "/home/.appdata/dualpane/state.ini";
pub const WORKSPACE_DIR: &str = "/home/.appdata/dualpane/workspace";
pub const WORKSPACE_DOCS_DIR: &str = "/home/.appdata/dualpane/workspace/docs";
pub const HOME_DIR: &str = "/home";
pub const APPS_DIR: &str = "/home/apps";

pub const MAX_PREVIEW_BYTES: usize = 16 * 1024;
pub const MAX_VIEWER_BYTES: usize = 64 * 1024;
pub const MAX_EDITOR_BYTES: usize = 32 * 1024;
pub const MAX_COPY_DEPTH: usize = 16;

pub const FAT_ATTR_READ_ONLY: u32 = 0x01;
pub const FAT_ATTR_HIDDEN: u32 = 0x02;
pub const FAT_ATTR_SYSTEM: u32 = 0x04;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

impl SortDir {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewMode {
    Text,
    Hex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Parent,
    Directory,
    Markdown,
    Code,
    Config,
    Script,
    Data,
    Text,
    Binary,
}

impl FileKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Parent => "Parent Dir",
            Self::Directory => "Directory",
            Self::Markdown => "Markdown",
            Self::Code => "Source Code",
            Self::Config => "Config",
            Self::Script => "Script",
            Self::Data => "Structured Data",
            Self::Text => "Plain Text",
            Self::Binary => "Binary / Asset",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_parent: bool,
    pub size: u64,
    pub attr: u32,
    pub mod_date: u16,
    pub mod_time: u16,
}

impl FileEntry {
    #[cfg(not(target_os = "none"))]
    pub fn file(name: &str, size: u64) -> Self {
        Self {
            name: String::from(name),
            is_dir: false,
            is_parent: false,
            size,
            attr: 0,
            mod_date: 0,
            mod_time: 0,
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn dir(name: &str) -> Self {
        Self {
            name: String::from(name),
            is_dir: true,
            is_parent: false,
            size: 0,
            attr: 0,
            mod_date: 0,
            mod_time: 0,
        }
    }

    pub fn parent() -> Self {
        Self {
            name: String::from(".."),
            is_dir: true,
            is_parent: true,
            size: 0,
            attr: 0,
            mod_date: 0,
            mod_time: 0,
        }
    }

    pub fn is_hidden(&self) -> bool {
        if self.is_parent {
            return false;
        }
        self.name.starts_with('.') || (self.attr & (FAT_ATTR_HIDDEN | FAT_ATTR_SYSTEM)) != 0
    }

    pub fn ext(&self) -> &str {
        if self.is_dir || self.is_parent {
            return "";
        }
        file_extension(&self.name)
    }

    pub fn kind(&self) -> FileKind {
        if self.is_parent {
            return FileKind::Parent;
        }
        if self.is_dir {
            return FileKind::Directory;
        }
        classify_file_kind(&self.name)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CopyStats {
    pub files: usize,
    pub dirs: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsError {
    pub message: String,
}

impl FsError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self { message: msg.into() }
    }
}

/// Abstract filesystem backend: native FreeModOS syscalls on target_os="none",
/// or `MemoryFs` for host tests and graceful offline fallback.
pub trait FsBackend {
    fn list_dir(&self, path: &str) -> Result<Vec<FileEntry>, FsError>;
    fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, FsError>;
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), FsError>;
    fn mkdir(&mut self, path: &str) -> Result<(), FsError>;
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError>;
    fn delete_entry(&mut self, path: &str) -> Result<usize, FsError>;
    fn copy_entry(&mut self, src: &str, dst: &str) -> Result<CopyStats, FsError>;
    fn stat(&self, path: &str) -> Result<FileEntry, FsError>;
    fn exists(&self, path: &str) -> bool {
        self.stat(path).is_ok()
    }
    fn free_space(&self, _path: &str) -> Option<(u64, u64)> {
        None
    }
}

// ============================================================================
// Pure Path & Formatting Helpers
// ============================================================================

pub fn normalize_path(raw: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    if parts.is_empty() {
        String::from("/")
    } else {
        let mut out = String::new();
        for p in parts {
            out.push('/');
            out.push_str(p);
        }
        out
    }
}

pub fn join_path(dir: &str, name: &str) -> String {
    if name.starts_with('/') {
        return normalize_path(name);
    }
    let clean_dir = normalize_path(dir);
    let clean_name = name.trim_matches('/');
    if clean_name.is_empty() {
        return clean_dir;
    }
    if clean_dir == "/" {
        format!("/{clean_name}")
    } else {
        format!("{clean_dir}/{clean_name}")
    }
}

pub fn parent_path(path: &str) -> String {
    let norm = normalize_path(path);
    if norm == "/" {
        return norm;
    }
    match norm.rfind('/') {
        Some(0) | None => String::from("/"),
        Some(idx) => String::from(&norm[..idx]),
    }
}

pub fn file_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/";
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

pub fn file_extension(name: &str) -> &str {
    if let Some((stem, ext)) = name.rsplit_once('.') {
        if !stem.is_empty() && !ext.is_empty() && ext.len() <= 10 {
            return ext;
        }
    }
    ""
}

pub fn is_valid_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.len() > 200
        || trimmed.ends_with('.')
        || trimmed.ends_with(' ')
    {
        return false;
    }
    !trimmed.bytes().any(|b| {
        b < 0x20 || matches!(b, b'/' | b'\\' | b':' | b'*' | b'?' | b'"' | b'<' | b'>' | b'|')
    })
}

/// Refuses destructive mutations (delete/move/rename) on critical OS or account roots.
pub fn is_protected_path(path: &str) -> bool {
    let norm = normalize_path(path);
    let low = norm.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "/" | "/home"
            | "/home/apps"
            | "/home/.appdata"
            | "/home/.sys"
            | "/home/.sysconf"
            | "/bin"
            | "/sys"
            | "/etc"
    ) {
        return true;
    }
    if let Some(rest) = low.strip_prefix("/home/") {
        if rest.len() == 8 && rest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return true;
        }
        if rest == ".appdata/dualpane" {
            return true;
        }
    }
    false
}

pub fn is_subpath(candidate: &str, ancestor: &str) -> bool {
    let c = normalize_path(candidate).to_ascii_lowercase();
    let a = normalize_path(ancestor).to_ascii_lowercase();
    if a == "/" {
        return true;
    }
    c == a || (c.starts_with(&a) && c.as_bytes().get(a.len()) == Some(&b'/'))
}

pub fn classify_file_kind(name: &str) -> FileKind {
    let ext = file_extension(name).to_ascii_lowercase();
    match ext.as_str() {
        "md" | "markdown" => FileKind::Markdown,
        "rs" | "c" | "h" | "cpp" | "py" | "js" | "ts" | "html" | "css" | "go" => FileKind::Code,
        "toml" | "ini" | "cfg" | "conf" | "yaml" | "yml" | "env" => FileKind::Config,
        "sh" | "bat" | "cmd" | "ps1" | "fms" => FileKind::Script,
        "json" | "csv" | "tsv" | "xml" | "sql" => FileKind::Data,
        "txt" | "log" | "license" | "readme" => FileKind::Text,
        "" => {
            let low = name.to_ascii_lowercase();
            if low == "readme" || low == "license" || low == "makefile" || low == "notes" {
                FileKind::Text
            } else {
                FileKind::Binary
            }
        }
        _ => FileKind::Binary,
    }
}

pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        let kb10 = (bytes * 10) / 1024;
        if kb10 >= 100 {
            format!("{} KB", kb10 / 10)
        } else {
            format!("{}.{} KB", kb10 / 10, kb10 % 10)
        }
    } else if bytes < 1024 * 1024 * 1024 {
        let mb10 = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MB", mb10 / 10, mb10 % 10)
    } else {
        let gb10 = (bytes * 10) / (1024 * 1024 * 1024);
        format!("{}.{} GB", gb10 / 10, gb10 % 10)
    }
}

pub fn format_dos_datetime(date: u16, time: u16) -> String {
    if date == 0 {
        return String::from("Local FS");
    }
    let year = 1980u32 + ((date >> 9) & 0x7F) as u32;
    let month = ((date >> 5) & 0x0F).clamp(1, 12);
    let day = (date & 0x1F).clamp(1, 31);
    let hour = ((time >> 11) & 0x1F).min(23);
    let min = ((time >> 5) & 0x3F).min(59);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}")
}

pub fn format_attrs(attr: u32, is_dir: bool) -> String {
    let mut s = String::with_capacity(5);
    s.push(if is_dir { 'D' } else { '-' });
    s.push(if attr & FAT_ATTR_READ_ONLY != 0 { 'R' } else { 'W' });
    s.push(if attr & FAT_ATTR_HIDDEN != 0 { 'H' } else { '-' });
    s.push(if attr & FAT_ATTR_SYSTEM != 0 { 'S' } else { '-' });
    s
}

pub fn is_likely_binary(data: &[u8]) -> bool {
    let sample = &data[..data.len().min(512)];
    if sample.is_empty() {
        return false;
    }
    if sample.contains(&0) {
        return true;
    }
    let mut bad = 0usize;
    for &b in sample {
        if b < 0x09 || (b > 0x0D && b < 0x20) {
            bad += 1;
        }
    }
    bad * 10 > sample.len()
}

pub fn split_text_lines(data: &[u8], max_lines: usize, max_cols: usize) -> Vec<String> {
    let text = String::from_utf8_lossy(data);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cols = 0usize;
    for ch in text.chars() {
        if out.len() >= max_lines {
            break;
        }
        if ch == '\r' {
            continue;
        }
        if ch == '\n' {
            out.push(cur);
            cur = String::new();
            cols = 0;
            continue;
        }
        let mapped = if ch == '\t' {
            ' '
        } else if ch.is_control() {
            '.'
        } else {
            ch
        };
        cur.push(mapped);
        cols += 1;
        if cols >= max_cols {
            out.push(cur);
            cur = String::new();
            cols = 0;
        }
    }
    if out.len() < max_lines && (!cur.is_empty() || out.is_empty()) {
        out.push(cur);
    }
    out
}

pub fn format_hex_lines(data: &[u8], max_rows: usize) -> Vec<String> {
    if data.is_empty() {
        return vec![String::from("000000: <empty file>")];
    }
    let mut rows = Vec::new();
    let total_rows = ((data.len() + 15) / 16).min(max_rows);
    for r in 0..total_rows {
        let off = r * 16;
        let chunk = &data[off..(off + 16).min(data.len())];
        let mut line = format!("{off:06x}: ");
        for i in 0..16 {
            if i == 8 {
                line.push(' ');
            }
            if let Some(&b) = chunk.get(i) {
                line.push_str(&format!("{b:02x} "));
            } else {
                line.push_str("   ");
            }
        }
        line.push('|');
        for &b in chunk {
            let c = if (0x20..=0x7E).contains(&b) { b as char } else { '.' };
            line.push(c);
        }
        rows.push(line);
    }
    rows
}

pub fn truncate_left(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars || max_chars < 4 {
        return String::from(s);
    }
    let skip = count - (max_chars - 3);
    let mut out = String::from("...");
    for ch in s.chars().skip(skip) {
        out.push(ch);
    }
    out
}

pub fn plural(n: usize, singular: &'static str, plural: &'static str) -> &'static str {
    if n == 1 { singular } else { plural }
}

pub fn pane_summary_text(pane: &PaneState) -> String {
    let (dirs, files, total_sz, marked_n, marked_sz) = pane.summary_counts();
    if marked_n > 0 {
        let total = dirs + files;
        format!(
            "{marked_n} marked ({}) / {} {}",
            format_size(marked_sz),
            total,
            plural(total, "item", "items")
        )
    } else {
        format!(
            "{dirs} {}, {files} {} • {}",
            plural(dirs, "dir", "dirs"),
            plural(files, "file", "files"),
            format_size(total_sz)
        )
    }
}

pub fn truncate_right(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars || max_chars < 4 {
        return String::from(s);
    }
    let mut out = String::new();
    for ch in s.chars().take(max_chars - 2) {
        out.push(ch);
    }
    out.push_str("..");
    out
}

// ============================================================================
// Starter Workspace Files (seeded into /home/.appdata/dualpane/workspace)
// ============================================================================

pub const STARTER_DIRS: &[&str] = &[
    "/home/.appdata/dualpane/workspace",
    "/home/.appdata/dualpane/workspace/docs",
    "/home/.appdata/dualpane/workspace/scripts",
    "/home/.appdata/dualpane/workspace/archive",
];

pub const STARTER_FILES: &[(&str, &str)] = &[
    (
        "/home/.appdata/dualpane/workspace/README.md",
        "# DualPane Commander\n\n\
         Native FreeModOS orthodox dual-pane file manager.\n\n\
         ## Keyboard Workflow\n\
         - Tab         : Switch active pane (Left / Right)\n\
         - Arrows      : Navigate entries (Enter to open)\n\
         - Space / Ins : Mark / unmark items for batch ops\n\
         - / or Ctrl+F : Live quick-filter active pane\n\
         - F3 View     : Full text & hexadecimal file viewer\n\
         - F4 Edit     : Quick built-in text file editor\n\
         - F5 Copy     : Copy item(s) to opposite pane\n\
         - F6 Move     : Move item(s) to opposite pane\n\
         - F7 MkDir    : Create new subdirectory\n\
         - F8 Delete   : Safe delete with confirmation\n\
         - Ctrl+U      : Swap left and right panes\n\
         - Ctrl+Q      : Toggle quick preview panel\n",
    ),
    (
        "/home/.appdata/dualpane/workspace/config.toml",
        "[commander]\n\
         theme = \"dark-glass\"\n\
         default_sort = \"name\"\n\
         confirm_delete = true\n\
         show_hidden = false\n\n\
         [preview]\n\
         enabled = true\n\
         mode = \"text\"\n\
         max_bytes = 16384\n\n\
         [bookmarks]\n\
         home = \"/home\"\n\
         workspace = \"/home/.appdata/dualpane/workspace\"\n",
    ),
    (
        "/home/.appdata/dualpane/workspace/manifest.json",
        "{\n\
           \"app\": \"DualPane Commander\",\n\
           \"id\": \"dualpane\",\n\
           \"version\": \"0.2.0\",\n\
           \"platform\": \"FreeModOS x86_64\",\n\
           \"capabilities\": [\"home-files\"],\n\
           \"features\": [\n\
             \"dual-pane\",\n\
             \"f3-f8-workflow\",\n\
             \"quick-preview\",\n\
             \"hex-inspector\",\n\
             \"semantic-ui\"\n\
           ]\n\
         }\n",
    ),
    (
        "/home/.appdata/dualpane/workspace/todo.txt",
        "DualPane Commander Checklist\n\
         ============================\n\
         [x] Browse two /home folders side by side\n\
         [x] Multi-select with Space / Insert / Right-click\n\
         [x] Copy (F5) and Move (F6) across panes\n\
         [x] Rename in-place and Create Directory (F7)\n\
         [x] Safe Delete confirmation (F8) with root guard\n\
         [x] Quick Preview (Text + Hex) and F4 Quick Edit\n",
    ),
    (
        "/home/.appdata/dualpane/workspace/metrics.csv",
        "module,lines,category,status\n\
         engine.rs,780,core,verified\n\
         layout.rs,260,ui-geo,verified\n\
         render.rs,520,graphics,verified\n\
         native_fs.rs,210,syscalls,verified\n\
         main.rs,340,event-loop,verified\n",
    ),
    (
        "/home/.appdata/dualpane/workspace/docs/shortcuts.txt",
        "Orthodox File Manager Quick Reference\n\
         -------------------------------------\n\
         Tab         Switch Left <-> Right pane\n\
         Enter       Open directory or view file\n\
         Backspace   Go to parent directory (..)\n\
         Space       Mark / unmark entry\n\
         Ctrl+A      Select / clear all in pane\n\
         Ctrl+U      Swap Left and Right paths\n\
         Ctrl+E      Sync opposite pane to current\n\
         Ctrl+H      Show / hide dotfiles\n\
         Ctrl+Q      Toggle Quick Preview drawer\n\
         Ctrl+R / F2 Reload both directories\n\
         F3          Full file viewer (Text/Hex)\n\
         F4          Edit selected text file\n\
         F5          Copy marked/selected -> other pane\n\
         F6          Move marked/selected -> other pane\n\
         Shift+F6    Rename selected entry in-place\n\
         F7          Create new directory\n\
         F8 / Del    Safe delete with confirmation\n",
    ),
    (
        "/home/.appdata/dualpane/workspace/docs/release_notes.md",
        "# Release 0.2.0\n\n\
         - Full OS-native Semantic UI tree and direct OP_SEMANTIC_ACT support.\n\
         - Left/Right pane focus keys, enhanced F4 Editor keys, and Alt+F4 close.\n\n\
         # Release 0.1.0\n\n\
         - Initial native FreeModOS uitk Rust implementation.\n\
         - Side-by-side directory browsing with Name/Ext/Size sorting.\n\
         - Real VFS operations via userlib::syscall.\n\
         - Built-in Text/Hex viewer and quick file editor.\n",
    ),
    (
        "/home/.appdata/dualpane/workspace/scripts/backup.sh",
        "#!/bin/sh\n\
         # Sample FreeModOS workspace backup script\n\
         SRC=\"/home/.appdata/dualpane/workspace\"\n\
         DST=\"/home/.appdata/dualpane/workspace/archive\"\n\
         echo \"Syncing $SRC -> $DST\"\n",
    ),
    (
        "/home/.appdata/dualpane/workspace/archive/sample.log",
        "[00:00.01] dualpane: initialized workspace\n\
         [00:00.02] vfs: mounted /home (rw)\n\
         [00:00.03] ui: dual-pane layout 820x560 ready\n",
    ),
];

// ============================================================================
// In-Memory Filesystem (for Host Unit Tests & Graceful Fallback)
// ============================================================================

#[cfg(not(target_os = "none"))]
#[derive(Debug, Clone)]
enum MemNode {
    Dir,
    File(Vec<u8>),
}

#[cfg(not(target_os = "none"))]
#[derive(Debug, Clone)]
pub struct MemoryFs {
    nodes: BTreeMap<String, MemNode>,
}

#[cfg(not(target_os = "none"))]
impl MemoryFs {
    pub fn new() -> Self {
        let mut fs = Self {
            nodes: BTreeMap::new(),
        };
        for d in ["/", "/home", "/home/apps", "/home/.appdata", APPDATA_DIR] {
            fs.nodes.insert(String::from(d), MemNode::Dir);
        }
        fs
    }

    pub fn with_starter_tree() -> Self {
        let mut fs = Self::new();
        let _ = seed_starter_workspace(&mut fs);
        let _ = fs.mkdir("/home/Documents");
        let _ = fs.write_file("/home/welcome.txt", b"Welcome to FreeModOS /home!\n");
        fs
    }

    fn ensure_parent_exists(&self, path: &str) -> Result<(), FsError> {
        let p = parent_path(path);
        match self.nodes.get(&p) {
            Some(MemNode::Dir) => Ok(()),
            Some(MemNode::File(_)) => Err(FsError::new("Parent is not a directory")),
            None => Err(FsError::new("Parent directory not found")),
        }
    }
}

#[cfg(not(target_os = "none"))]
impl Default for MemoryFs {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(not(target_os = "none"))]
impl FsBackend for MemoryFs {
    fn list_dir(&self, path: &str) -> Result<Vec<FileEntry>, FsError> {
        let norm = normalize_path(path);
        match self.nodes.get(&norm) {
            Some(MemNode::Dir) => {}
            Some(MemNode::File(_)) => return Err(FsError::new("Not a directory")),
            None => return Err(FsError::new("Directory not found")),
        }
        let prefix = if norm == "/" {
            String::from("/")
        } else {
            format!("{norm}/")
        };
        let mut out = Vec::new();
        for (k, v) in &self.nodes {
            if k == &norm {
                continue;
            }
            if let Some(rest) = k.strip_prefix(&prefix) {
                if !rest.is_empty() && !rest.contains('/') {
                    let entry = match v {
                        MemNode::Dir => FileEntry::dir(rest),
                        MemNode::File(data) => FileEntry::file(rest, data.len() as u64),
                    };
                    out.push(entry);
                }
            }
        }
        Ok(out)
    }

    fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, FsError> {
        let norm = normalize_path(path);
        match self.nodes.get(&norm) {
            Some(MemNode::File(data)) => Ok(data[..data.len().min(max_bytes)].to_vec()),
            Some(MemNode::Dir) => Err(FsError::new("Cannot read a directory")),
            None => Err(FsError::new("File not found")),
        }
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), FsError> {
        let norm = normalize_path(path);
        if norm == "/" {
            return Err(FsError::new("Invalid path"));
        }
        self.ensure_parent_exists(&norm)?;
        if matches!(self.nodes.get(&norm), Some(MemNode::Dir)) {
            return Err(FsError::new("Target is a directory"));
        }
        self.nodes.insert(norm, MemNode::File(data.to_vec()));
        Ok(())
    }

    fn mkdir(&mut self, path: &str) -> Result<(), FsError> {
        let norm = normalize_path(path);
        if norm == "/" {
            return Ok(());
        }
        if self.nodes.contains_key(&norm) {
            return Err(FsError::new("Already exists"));
        }
        self.ensure_parent_exists(&norm)?;
        self.nodes.insert(norm, MemNode::Dir);
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let src = normalize_path(from);
        let dst = normalize_path(to);
        if src == dst {
            return Ok(());
        }
        if is_protected_path(&src) {
            return Err(FsError::new("Protected system path"));
        }
        if !self.nodes.contains_key(&src) {
            return Err(FsError::new("Source not found"));
        }
        if self.nodes.contains_key(&dst) {
            return Err(FsError::new("Destination already exists"));
        }
        if is_subpath(&dst, &src) {
            return Err(FsError::new("Cannot move folder into itself"));
        }
        self.ensure_parent_exists(&dst)?;

        let prefix = format!("{src}/");
        let moving: Vec<(String, MemNode)> = self
            .nodes
            .iter()
            .filter(|(k, _)| *k == &src || k.starts_with(&prefix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (k, _) in &moving {
            self.nodes.remove(k);
        }
        for (k, v) in moving {
            let new_k = if k == src {
                dst.clone()
            } else {
                format!("{dst}{}", &k[src.len()..])
            };
            self.nodes.insert(new_k, v);
        }
        Ok(())
    }

    fn delete_entry(&mut self, path: &str) -> Result<usize, FsError> {
        let norm = normalize_path(path);
        if is_protected_path(&norm) {
            return Err(FsError::new("Protected system path"));
        }
        if !self.nodes.contains_key(&norm) {
            return Err(FsError::new("Not found"));
        }
        let prefix = format!("{norm}/");
        let doomed: Vec<String> = self
            .nodes
            .keys()
            .filter(|k| *k == &norm || k.starts_with(&prefix))
            .cloned()
            .collect();
        let count = doomed.len();
        for k in doomed {
            self.nodes.remove(&k);
        }
        Ok(count)
    }

    fn copy_entry(&mut self, src: &str, dst: &str) -> Result<CopyStats, FsError> {
        let src_n = normalize_path(src);
        let dst_n = normalize_path(dst);
        if src_n == dst_n {
            return Err(FsError::new("Source and destination are identical"));
        }
        if is_subpath(&dst_n, &src_n) {
            return Err(FsError::new("Cannot copy folder inside itself"));
        }
        if !self.nodes.contains_key(&src_n) {
            return Err(FsError::new("Source not found"));
        }
        self.ensure_parent_exists(&dst_n)?;

        let prefix = format!("{src_n}/");
        let items: Vec<(String, MemNode)> = self
            .nodes
            .iter()
            .filter(|(k, _)| *k == &src_n || k.starts_with(&prefix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        let mut stats = CopyStats::default();
        for (k, v) in items {
            let target = if k == src_n {
                dst_n.clone()
            } else {
                format!("{dst_n}{}", &k[src_n.len()..])
            };
            match &v {
                MemNode::Dir => stats.dirs += 1,
                MemNode::File(d) => {
                    stats.files += 1;
                    stats.bytes += d.len() as u64;
                }
            }
            self.nodes.insert(target, v);
        }
        Ok(stats)
    }

    fn stat(&self, path: &str) -> Result<FileEntry, FsError> {
        let norm = normalize_path(path);
        match self.nodes.get(&norm) {
            Some(MemNode::Dir) => Ok(FileEntry::dir(file_name(&norm))),
            Some(MemNode::File(d)) => Ok(FileEntry::file(file_name(&norm), d.len() as u64)),
            None => Err(FsError::new("Not found")),
        }
    }

    fn free_space(&self, _path: &str) -> Option<(u64, u64)> {
        Some((128 * 1024 * 1024, 256 * 1024 * 1024))
    }
}

pub fn seed_starter_workspace<F: FsBackend>(fs: &mut F) -> Result<bool, FsError> {
    let _ = fs.mkdir("/home/.appdata");
    let _ = fs.mkdir(APPDATA_DIR);
    if fs.exists(WORKSPACE_DIR) {
        return Ok(false);
    }
    for &d in STARTER_DIRS {
        let _ = fs.mkdir(d);
    }
    for &(path, content) in STARTER_FILES {
        if !fs.exists(path) {
            let _ = fs.write_file(path, content.as_bytes());
        }
    }
    Ok(true)
}

// ============================================================================
// Pane, Preview, and Modal State
// ============================================================================

#[derive(Debug, Clone)]
pub struct PaneState {
    pub cwd: String,
    pub all_entries: Vec<FileEntry>,
    pub entries: Vec<FileEntry>,
    pub cursor: usize,
    pub scroll: usize,
    pub marked: BTreeSet<String>,
    pub sort_col: SortColumn,
    pub sort_dir: SortDir,
    pub filter: String,
    pub free_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
}

impl PaneState {
    pub fn new(cwd: &str) -> Self {
        Self {
            cwd: normalize_path(cwd),
            all_entries: Vec::new(),
            entries: Vec::new(),
            cursor: 0,
            scroll: 0,
            marked: BTreeSet::new(),
            sort_col: SortColumn::Name,
            sort_dir: SortDir::Asc,
            filter: String::new(),
            free_bytes: None,
            total_bytes: None,
        }
    }

    pub fn selected_entry(&self) -> Option<&FileEntry> {
        self.entries.get(self.cursor)
    }

    #[cfg(test)]
    pub fn selected_path(&self) -> Option<String> {
        let entry = self.selected_entry()?;
        if entry.is_parent {
            Some(parent_path(&self.cwd))
        } else {
            Some(join_path(&self.cwd, &entry.name))
        }
    }

    pub fn is_marked(&self, name: &str) -> bool {
        self.marked.contains(name)
    }

    pub fn rebuild_visible(&mut self, show_hidden: bool, prefer_name: Option<&str>) {
        let filter_low = self.filter.to_ascii_lowercase();
        let mut items: Vec<FileEntry> = self
            .all_entries
            .iter()
            .filter(|e| show_hidden || !e.is_hidden())
            .filter(|e| {
                filter_low.is_empty() || e.name.to_ascii_lowercase().contains(&filter_low)
            })
            .cloned()
            .collect();

        sort_entries(&mut items, self.sort_col, self.sort_dir);

        let mut visible = Vec::with_capacity(items.len() + 1);
        if self.cwd != "/" {
            visible.push(FileEntry::parent());
        }
        visible.extend(items);

        // Keep only marks that still exist in all_entries
        let existing: BTreeSet<&str> = self.all_entries.iter().map(|e| e.name.as_str()).collect();
        self.marked.retain(|m| existing.contains(m.as_str()));

        self.entries = visible;
        if let Some(target) = prefer_name {
            if let Some(idx) = self.entries.iter().position(|e| e.name == target) {
                self.cursor = idx;
                return;
            }
        }
        if self.entries.is_empty() {
            self.cursor = 0;
            self.scroll = 0;
        } else if self.cursor >= self.entries.len() {
            self.cursor = self.entries.len() - 1;
        }
    }

    pub fn ensure_cursor_visible(&mut self, visible_rows: usize) {
        let rows = visible_rows.max(1);
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll + rows {
            self.scroll = self.cursor + 1 - rows;
        }
        let max_scroll = self.entries.len().saturating_sub(rows);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
    }

    pub fn summary_counts(&self) -> (usize, usize, u64, usize, u64) {
        let mut dirs = 0usize;
        let mut files = 0usize;
        let mut total_size = 0u64;
        let mut marked_count = 0usize;
        let mut marked_size = 0u64;
        for e in &self.entries {
            if e.is_parent {
                continue;
            }
            if e.is_dir {
                dirs += 1;
            } else {
                files += 1;
                total_size = total_size.saturating_add(e.size);
            }
            if self.marked.contains(&e.name) {
                marked_count += 1;
                if !e.is_dir {
                    marked_size = marked_size.saturating_add(e.size);
                }
            }
        }
        (dirs, files, total_size, marked_count, marked_size)
    }

    /// Targets for F5 Copy / F6 Move / F8 Delete: marked entries, or current non-parent entry.
    pub fn action_targets(&self) -> Vec<FileEntry> {
        if !self.marked.is_empty() {
            let mut out = Vec::new();
            for e in &self.entries {
                if !e.is_parent && self.marked.contains(&e.name) {
                    out.push(e.clone());
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
        match self.selected_entry() {
            Some(e) if !e.is_parent => vec![e.clone()],
            _ => Vec::new(),
        }
    }
}

pub fn sort_entries(entries: &mut [FileEntry], col: SortColumn, dir: SortDir) {
    entries.sort_by(|a, b| {
        // Directories always appear before files in orthodox file managers
        match (a.is_dir, b.is_dir) {
            (true, false) => return core::cmp::Ordering::Less,
            (false, true) => return core::cmp::Ordering::Greater,
            _ => {}
        }
        let primary = match col {
            SortColumn::Name => cmp_ascii_ci(&a.name, &b.name),
            SortColumn::Ext => cmp_ascii_ci(a.ext(), b.ext()).then_with(|| cmp_ascii_ci(&a.name, &b.name)),
            SortColumn::Size => a.size.cmp(&b.size).then_with(|| cmp_ascii_ci(&a.name, &b.name)),
        };
        match dir {
            SortDir::Asc => primary,
            SortDir::Desc => primary.reverse(),
        }
    });
}

fn cmp_ascii_ci(a: &str, b: &str) -> core::cmp::Ordering {
    for (ca, cb) in a.bytes().zip(b.bytes()) {
        let la = ca.to_ascii_lowercase();
        let lb = cb.to_ascii_lowercase();
        if la != lb {
            return la.cmp(&lb);
        }
    }
    a.len().cmp(&b.len())
}

#[derive(Debug, Clone)]
pub struct PreviewData {
    pub path: String,
    pub name: String,
    pub kind: FileKind,
    pub is_dir: bool,
    pub size: u64,
    pub attr: u32,
    pub mod_date: u16,
    pub mod_time: u16,
    pub text_lines: Vec<String>,
    pub hex_lines: Vec<String>,
    pub line_count: usize,
    pub item_count: usize,
    #[cfg_attr(target_os = "none", allow(dead_code))]
    pub is_binary: bool,
}

impl Default for PreviewData {
    fn default() -> Self {
        Self {
            path: String::new(),
            name: String::from("(none)"),
            kind: FileKind::Text,
            is_dir: false,
            size: 0,
            attr: 0,
            mod_date: 0,
            mod_time: 0,
            text_lines: vec![String::from("Select a file or folder to inspect.")],
            hex_lines: vec![String::from("000000: --")],
            line_count: 0,
            item_count: 0,
            is_binary: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    MkDir,
    Rename,
    Copy,
    Move,
    NewFile,
}

#[derive(Debug, Clone)]
pub enum ModalState {
    None,
    Viewer {
        path: String,
        title: String,
        text_lines: Vec<String>,
        hex_lines: Vec<String>,
        mode: PreviewMode,
        scroll: usize,
        size: u64,
        raw_text: String,
    },
    Editor {
        path: String,
        title: String,
        lines: Vec<String>,
        cursor_row: usize,
        cursor_col: usize,
        scroll: usize,
        dirty: bool,
    },
    Input {
        kind: InputKind,
        title: String,
        prompt: String,
        value: String,
        sources: Vec<String>,
        error: String,
    },
    ConfirmDelete {
        targets: Vec<String>,
        summary: String,
    },
}

#[derive(Debug, Clone)]
pub struct CommanderEngine {
    pub left: PaneState,
    pub right: PaneState,
    pub active: PaneSide,
    pub show_hidden: bool,
    pub preview_open: bool,
    pub preview_mode: PreviewMode,
    pub preview: PreviewData,
    pub filter_focused: bool,
    pub modal: ModalState,
    pub status: String,
    pub status_kind: StatusKind,
    pub last_click: Option<(PaneSide, usize, u64)>,
    pub sem_log: SemanticLogger,
}

impl CommanderEngine {
    pub fn new() -> Self {
        let mut sem_log = SemanticLogger::new("dualpane");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "dualpane",
            "dual-pane commander initialized",
        );
        Self {
            left: PaneState::new(WORKSPACE_DIR),
            right: PaneState::new(HOME_DIR),
            active: PaneSide::Left,
            show_hidden: false,
            preview_open: true,
            preview_mode: PreviewMode::Text,
            preview: PreviewData::default(),
            filter_focused: false,
            modal: ModalState::None,
            status: String::from("Ready — F3 View • F4 Edit • F5 Copy • F6 Move • F7 MkDir • F8 Delete"),
            status_kind: StatusKind::Info,
            last_click: None,
            sem_log,
        }
    }

    pub fn active_pane(&self) -> &PaneState {
        match self.active {
            PaneSide::Left => &self.left,
            PaneSide::Right => &self.right,
        }
    }

    pub fn active_pane_mut(&mut self) -> &mut PaneState {
        match self.active {
            PaneSide::Left => &mut self.left,
            PaneSide::Right => &mut self.right,
        }
    }

    pub fn other_pane(&self) -> &PaneState {
        match self.active {
            PaneSide::Left => &self.right,
            PaneSide::Right => &self.left,
        }
    }

    pub fn pane(&self, side: PaneSide) -> &PaneState {
        match side {
            PaneSide::Left => &self.left,
            PaneSide::Right => &self.right,
        }
    }

    pub fn pane_mut(&mut self, side: PaneSide) -> &mut PaneState {
        match side {
            PaneSide::Left => &mut self.left,
            PaneSide::Right => &mut self.right,
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>, kind: StatusKind) {
        self.status = msg.into();
        self.status_kind = kind;
    }

    pub fn init_and_seed<F: FsBackend>(&mut self, fs: &mut F, visible_rows: usize) {
        let seeded = seed_starter_workspace(fs).unwrap_or(false);
        // Load persisted preferences if available
        if let Ok(bytes) = fs.read_file(STATE_FILE, 4096) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                self.apply_saved_state(text);
            }
        }
        // Validate starting paths exist; fall back cleanly
        if !fs.exists(&self.left.cwd) {
            self.left.cwd = if fs.exists(WORKSPACE_DIR) {
                String::from(WORKSPACE_DIR)
            } else {
                String::from(HOME_DIR)
            };
        }
        if !fs.exists(&self.right.cwd) {
            self.right.cwd = String::from(HOME_DIR);
        }

        self.reload_pane(fs, PaneSide::Left, None, visible_rows);
        self.reload_pane(fs, PaneSide::Right, None, visible_rows);

        // On initial load, highlight README.md (or first regular file) in Left pane so Quick Preview shines immediately!
        if let Some(idx) = self
            .left
            .entries
            .iter()
            .position(|e| e.name.eq_ignore_ascii_case("README.md"))
            .or_else(|| self.left.entries.iter().position(|e| !e.is_dir && !e.is_parent))
        {
            self.left.cursor = idx;
            self.left.ensure_cursor_visible(visible_rows);
        }

        self.refresh_preview(fs);
        if seeded {
            self.set_status(
                "Workspace initialized • Tab switches pane • F3-F8 file operations",
                StatusKind::Success,
            );
        } else {
            self.set_status(
                "Ready • Tab: Pane • Space: Mark • /: Filter • F3-F8: File Ops",
                StatusKind::Info,
            );
        }
    }

    pub fn serialize_state(&self) -> String {
        let sort_name = |c: SortColumn| match c {
            SortColumn::Name => "name",
            SortColumn::Ext => "ext",
            SortColumn::Size => "size",
        };
        let dir_name = |d: SortDir| match d {
            SortDir::Asc => "asc",
            SortDir::Desc => "desc",
        };
        format!(
            "left={}\nright={}\nactive={}\nshow_hidden={}\npreview_open={}\npreview_mode={}\nleft_sort={}:{}\nright_sort={}:{}\n",
            self.left.cwd,
            self.right.cwd,
            if self.active == PaneSide::Left { "left" } else { "right" },
            if self.show_hidden { "1" } else { "0" },
            if self.preview_open { "1" } else { "0" },
            if self.preview_mode == PreviewMode::Hex { "hex" } else { "text" },
            sort_name(self.left.sort_col),
            dir_name(self.left.sort_dir),
            sort_name(self.right.sort_col),
            dir_name(self.right.sort_dir),
        )
    }

    pub fn apply_saved_state(&mut self, text: &str) {
        let parse_sort = |val: &str| -> Option<(SortColumn, SortDir)> {
            let (c, d) = val.split_once(':')?;
            let col = match c {
                "name" => SortColumn::Name,
                "ext" => SortColumn::Ext,
                "size" => SortColumn::Size,
                _ => return None,
            };
            let dir = match d {
                "desc" => SortDir::Desc,
                _ => SortDir::Asc,
            };
            Some((col, dir))
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "left" if v.starts_with('/') => self.left.cwd = normalize_path(v),
                "right" if v.starts_with('/') => self.right.cwd = normalize_path(v),
                "active" => {
                    self.active = if v == "right" {
                        PaneSide::Right
                    } else {
                        PaneSide::Left
                    };
                }
                "show_hidden" => self.show_hidden = v == "1",
                "preview_open" => self.preview_open = v != "0",
                "preview_mode" => {
                    self.preview_mode = if v == "hex" {
                        PreviewMode::Hex
                    } else {
                        PreviewMode::Text
                    };
                }
                "left_sort" => {
                    if let Some((c, d)) = parse_sort(v) {
                        self.left.sort_col = c;
                        self.left.sort_dir = d;
                    }
                }
                "right_sort" => {
                    if let Some((c, d)) = parse_sort(v) {
                        self.right.sort_col = c;
                        self.right.sort_dir = d;
                    }
                }
                _ => {}
            }
        }
    }

    pub fn save_state<F: FsBackend>(&mut self, fs: &mut F) {
        let _ = fs.mkdir("/home/.appdata");
        let _ = fs.mkdir(APPDATA_DIR);
        let data = self.serialize_state();
        match fs.write_file(STATE_FILE, data.as_bytes()) {
            Ok(()) => {
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "state.save",
                    STATE_FILE,
                    &format!("{}B", data.len()),
                );
            }
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 0, "state.save", STATE_FILE, &e.message);
            }
        }
    }

    pub fn reload_pane<F: FsBackend>(
        &mut self,
        fs: &F,
        side: PaneSide,
        prefer_name: Option<&str>,
        visible_rows: usize,
    ) -> bool {
        let cwd = self.pane(side).cwd.clone();
        match fs.list_dir(&cwd) {
            Ok(entries) => {
                let space = fs.free_space(&cwd);
                let show_hidden = self.show_hidden;
                let pane = self.pane_mut(side);
                pane.all_entries = entries;
                if let Some((free, total)) = space {
                    pane.free_bytes = Some(free);
                    pane.total_bytes = Some(total);
                }
                pane.rebuild_visible(show_hidden, prefer_name);
                pane.ensure_cursor_visible(visible_rows);
                true
            }
            Err(e) => {
                self.set_status(format!("Cannot open {cwd}: {}", e.message), StatusKind::Error);
                false
            }
        }
    }

    pub fn reload_both<F: FsBackend>(&mut self, fs: &F, visible_rows: usize) {
        let lp = self.left.selected_entry().map(|e| e.name.clone());
        let rp = self.right.selected_entry().map(|e| e.name.clone());
        self.reload_pane(fs, PaneSide::Left, lp.as_deref(), visible_rows);
        self.reload_pane(fs, PaneSide::Right, rp.as_deref(), visible_rows);
        self.refresh_preview(fs);
    }

    pub fn navigate_pane<F: FsBackend>(
        &mut self,
        fs: &F,
        side: PaneSide,
        dest: &str,
        prefer_name: Option<&str>,
        visible_rows: usize,
    ) -> bool {
        let norm = normalize_path(dest);
        match fs.list_dir(&norm) {
            Ok(entries) => {
                let space = fs.free_space(&norm);
                let show_hidden = self.show_hidden;
                let pane = self.pane_mut(side);
                pane.cwd = norm.clone();
                pane.all_entries = entries;
                pane.marked.clear();
                pane.filter.clear();
                pane.cursor = 0;
                pane.scroll = 0;
                if let Some((free, total)) = space {
                    pane.free_bytes = Some(free);
                    pane.total_bytes = Some(total);
                }
                pane.rebuild_visible(show_hidden, prefer_name);
                pane.ensure_cursor_visible(visible_rows);
                if side == self.active {
                    self.refresh_preview(fs);
                }
                self.set_status(format!("Opened {norm}"), StatusKind::Info);
                true
            }
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 0, "fs.open_dir", &norm, &e.message);
                self.set_status(format!("Cannot open {norm}: {}", e.message), StatusKind::Error);
                false
            }
        }
    }

    pub fn go_parent<F: FsBackend>(&mut self, fs: &F, side: PaneSide, visible_rows: usize) {
        let cur = self.pane(side).cwd.clone();
        if cur == "/" {
            self.set_status("Already at filesystem root /", StatusKind::Info);
            return;
        }
        let child_name = String::from(file_name(&cur));
        let parent = parent_path(&cur);
        self.navigate_pane(fs, side, &parent, Some(&child_name), visible_rows);
    }

    pub fn switch_pane<F: FsBackend>(&mut self, fs: &F, side: PaneSide) {
        if self.active != side {
            self.active = side;
            self.filter_focused = false;
            self.refresh_preview(fs);
            let label = if side == PaneSide::Left { "Left" } else { "Right" };
            let cwd = self.pane(side).cwd.clone();
            self.set_status(format!("Active pane: {label} ({cwd})"), StatusKind::Info);
        } else {
            self.filter_focused = false;
        }
    }

    pub fn toggle_active_pane<F: FsBackend>(&mut self, fs: &F) {
        let next = self.active.other();
        self.switch_pane(fs, next);
    }

    pub fn swap_panes<F: FsBackend>(&mut self, fs: &F, visible_rows: usize) {
        core::mem::swap(&mut self.left, &mut self.right);
        self.left.ensure_cursor_visible(visible_rows);
        self.right.ensure_cursor_visible(visible_rows);
        self.refresh_preview(fs);
        self.set_status(
            format!("Swapped panes: {} <-> {}", self.left.cwd, self.right.cwd),
            StatusKind::Info,
        );
    }

    pub fn sync_pane_to<F: FsBackend>(&mut self, fs: &F, from_side: PaneSide, visible_rows: usize) {
        let target_side = from_side.other();
        let src_dir = self.pane(from_side).cwd.clone();
        if self.navigate_pane(fs, target_side, &src_dir, None, visible_rows) {
            self.set_status(format!("Synced both panes to {src_dir}"), StatusKind::Success);
        }
    }

    pub fn toggle_hidden<F: FsBackend>(&mut self, fs: &F, visible_rows: usize) {
        self.show_hidden = !self.show_hidden;
        let show = self.show_hidden;
        let lp = self.left.selected_entry().map(|e| e.name.clone());
        let rp = self.right.selected_entry().map(|e| e.name.clone());
        self.left.rebuild_visible(show, lp.as_deref());
        self.left.ensure_cursor_visible(visible_rows);
        self.right.rebuild_visible(show, rp.as_deref());
        self.right.ensure_cursor_visible(visible_rows);
        self.refresh_preview(fs);
        self.set_status(
            if show { "Showing hidden dotfiles" } else { "Hiding dotfiles" },
            StatusKind::Info,
        );
    }

    pub fn toggle_preview<F: FsBackend>(&mut self, fs: &F, new_visible_rows: usize) {
        self.preview_open = !self.preview_open;
        self.left.ensure_cursor_visible(new_visible_rows);
        self.right.ensure_cursor_visible(new_visible_rows);
        if self.preview_open {
            self.refresh_preview(fs);
        }
        self.set_status(
            if self.preview_open { "Quick Preview enabled" } else { "Quick Preview collapsed (expanded pane view)" },
            StatusKind::Info,
        );
    }

    pub fn set_sort<F: FsBackend>(
        &mut self,
        fs: &F,
        side: PaneSide,
        col: SortColumn,
        visible_rows: usize,
    ) {
        self.active = side;
        let show = self.show_hidden;
        let pane = self.pane_mut(side);
        let cur_name = pane.selected_entry().map(|e| e.name.clone());
        if pane.sort_col == col {
            pane.sort_dir = pane.sort_dir.toggle();
        } else {
            pane.sort_col = col;
            pane.sort_dir = SortDir::Asc;
        }
        pane.rebuild_visible(show, cur_name.as_deref());
        pane.ensure_cursor_visible(visible_rows);
        let dir_label = if pane.sort_dir == SortDir::Asc { "asc" } else { "desc" };
        let col_label = match col {
            SortColumn::Name => "Name",
            SortColumn::Ext => "Ext",
            SortColumn::Size => "Size",
        };
        let side_label = if side == PaneSide::Left { "Left" } else { "Right" };
        self.refresh_preview(fs);
        self.set_status(
            format!("Sorted {side_label} pane by {col_label} ({dir_label})"),
            StatusKind::Info,
        );
    }

    pub fn move_cursor<F: FsBackend>(&mut self, fs: &F, delta: isize, visible_rows: usize) {
        let pane = self.active_pane_mut();
        if pane.entries.is_empty() {
            return;
        }
        let next = (pane.cursor as isize + delta)
            .clamp(0, (pane.entries.len() - 1) as isize) as usize;
        if next != pane.cursor {
            pane.cursor = next;
            pane.ensure_cursor_visible(visible_rows);
            self.refresh_preview(fs);
        }
    }

    pub fn jump_cursor<F: FsBackend>(&mut self, fs: &F, to_end: bool, visible_rows: usize) {
        let pane = self.active_pane_mut();
        if pane.entries.is_empty() {
            return;
        }
        pane.cursor = if to_end { pane.entries.len() - 1 } else { 0 };
        pane.ensure_cursor_visible(visible_rows);
        self.refresh_preview(fs);
    }

    pub fn scroll_pane(&mut self, side: PaneSide, delta: isize, visible_rows: usize) {
        let pane = self.pane_mut(side);
        let max_scroll = pane.entries.len().saturating_sub(visible_rows.max(1));
        pane.scroll = (pane.scroll as isize + delta).clamp(0, max_scroll as isize) as usize;
    }

    pub fn select_row<F: FsBackend>(
        &mut self,
        fs: &F,
        side: PaneSide,
        visible_row: usize,
        visible_rows: usize,
    ) -> Option<usize> {
        self.active = side;
        self.filter_focused = false;
        let idx = self.pane(side).scroll + visible_row;
        if idx < self.pane(side).entries.len() {
            self.pane_mut(side).cursor = idx;
            self.pane_mut(side).ensure_cursor_visible(visible_rows);
            self.refresh_preview(fs);
            Some(idx)
        } else {
            None
        }
    }

    pub fn toggle_mark_current<F: FsBackend>(&mut self, fs: &F, visible_rows: usize) {
        let mut msg: Option<String> = None;
        let pane = self.active_pane_mut();
        if let Some(entry) = pane.entries.get(pane.cursor) {
            if !entry.is_parent {
                let name = entry.name.clone();
                let now_marked = if pane.marked.remove(&name) {
                    false
                } else {
                    pane.marked.insert(name.clone());
                    true
                };
                let count = pane.marked.len();
                msg = Some(if now_marked {
                    format!("Marked '{name}' ({count} marked)")
                } else {
                    format!("Unmarked '{name}' ({count} marked)")
                });
            }
            if pane.cursor + 1 < pane.entries.len() {
                pane.cursor += 1;
                pane.ensure_cursor_visible(visible_rows);
            }
        }
        self.refresh_preview(fs);
        if let Some(m) = msg {
            self.set_status(m, StatusKind::Info);
        }
    }

    pub fn toggle_mark_at<F: FsBackend>(
        &mut self,
        fs: &F,
        side: PaneSide,
        visible_row: usize,
        visible_rows: usize,
    ) {
        if let Some(idx) = self.select_row(fs, side, visible_row, visible_rows) {
            let mut msg: Option<String> = None;
            let pane = self.pane_mut(side);
            if let Some(entry) = pane.entries.get(idx) {
                if !entry.is_parent {
                    let name = entry.name.clone();
                    let now_marked = if pane.marked.remove(&name) {
                        false
                    } else {
                        pane.marked.insert(name.clone());
                        true
                    };
                    let count = pane.marked.len();
                    msg = Some(if now_marked {
                        format!("Marked '{name}' ({count} marked)")
                    } else {
                        format!("Unmarked '{name}' ({count} marked)")
                    });
                }
            }
            if let Some(m) = msg {
                self.set_status(m, StatusKind::Info);
            }
        }
    }

    pub fn toggle_select_all(&mut self) {
        let pane = self.active_pane_mut();
        let selectable: Vec<String> = pane
            .entries
            .iter()
            .filter(|e| !e.is_parent)
            .map(|e| e.name.clone())
            .collect();
        if selectable.is_empty() {
            return;
        }
        if pane.marked.len() >= selectable.len() {
            pane.marked.clear();
            self.set_status("Cleared all marks in active pane", StatusKind::Info);
        } else {
            pane.marked.clear();
            for n in selectable {
                pane.marked.insert(n);
            }
            let c = pane.marked.len();
            self.set_status(
                format!("Marked {c} {} in active pane", plural(c, "item", "items")),
                StatusKind::Info,
            );
        }
    }

    pub fn enter_selected<F: FsBackend>(&mut self, fs: &F, visible_rows: usize) {
        let side = self.active;
        let Some(entry) = self.pane(side).selected_entry().cloned() else {
            return;
        };
        if entry.is_parent {
            self.go_parent(fs, side, visible_rows);
        } else if entry.is_dir {
            let target = join_path(&self.pane(side).cwd, &entry.name);
            self.navigate_pane(fs, side, &target, None, visible_rows);
        } else {
            self.open_viewer(fs);
        }
    }

    // ---- Live Filter ----

    pub fn apply_filter<F: FsBackend>(&mut self, fs: &F, text: String, visible_rows: usize) {
        let show = self.show_hidden;
        let pane = self.active_pane_mut();
        pane.filter = text;
        pane.cursor = 0;
        pane.scroll = 0;
        pane.rebuild_visible(show, None);
        // If first row is `..` and there is a real matching entry right after, select the match!
        if !pane.filter.is_empty()
            && pane.entries.len() > 1
            && pane.entries[0].is_parent
        {
            pane.cursor = 1;
        }
        pane.ensure_cursor_visible(visible_rows);
        let matches = pane.entries.iter().filter(|e| !e.is_parent).count();
        let ftext = pane.filter.clone();
        self.refresh_preview(fs);
        if ftext.is_empty() {
            self.set_status("Filter cleared", StatusKind::Info);
        } else {
            self.set_status(
                format!(
                    "Filter: \"{ftext}\" ({matches} {})",
                    plural(matches, "match", "matches")
                ),
                StatusKind::Info,
            );
        }
    }

    pub fn filter_push_char<F: FsBackend>(&mut self, fs: &F, ch: char, visible_rows: usize) {
        if self.active_pane().filter.len() >= 32 {
            return;
        }
        let mut next = self.active_pane().filter.clone();
        next.push(ch);
        self.apply_filter(fs, next, visible_rows);
    }

    pub fn filter_backspace<F: FsBackend>(&mut self, fs: &F, visible_rows: usize) {
        let mut next = self.active_pane().filter.clone();
        if next.pop().is_some() {
            self.apply_filter(fs, next, visible_rows);
        }
    }

    pub fn clear_filter<F: FsBackend>(&mut self, fs: &F, visible_rows: usize) {
        let was_focused = self.filter_focused;
        self.filter_focused = false;
        if !self.active_pane().filter.is_empty() {
            self.apply_filter(fs, String::new(), visible_rows);
        } else if was_focused {
            self.set_status("Filter closed", StatusKind::Info);
        }
    }

    // ---- Quick Preview ----

    pub fn refresh_preview<F: FsBackend>(&mut self, fs: &F) {
        let pane = self.active_pane();
        let Some(entry) = pane.selected_entry().cloned() else {
            self.preview = PreviewData::default();
            return;
        };
        let path = if entry.is_parent {
            parent_path(&pane.cwd)
        } else {
            join_path(&pane.cwd, &entry.name)
        };

        if entry.is_dir {
            let mut lines = Vec::new();
            let mut item_count = 0usize;
            match fs.list_dir(&path) {
                Ok(mut sub) => {
                    item_count = sub.len();
                    sort_entries(&mut sub, SortColumn::Name, SortDir::Asc);
                    if sub.is_empty() {
                        lines.push(String::from("(empty directory)"));
                    } else {
                        for item in sub.iter().take(12) {
                            if item.is_dir {
                                lines.push(format!("[DIR]  {}/", item.name));
                            } else {
                                lines.push(format!(
                                    "[FILE] {:<28} {:>9}",
                                    truncate_right(&item.name, 28),
                                    format_size(item.size)
                                ));
                            }
                        }
                        if sub.len() > 12 {
                            let rem = sub.len() - 12;
                            lines.push(format!("... and {rem} more {}", plural(rem, "item", "items")));
                        }
                    }
                }
                Err(e) => {
                    lines.push(format!("(unreadable: {})", e.message));
                }
            }
            self.preview = PreviewData {
                path,
                name: entry.name.clone(),
                kind: entry.kind(),
                is_dir: true,
                size: 0,
                attr: entry.attr,
                mod_date: entry.mod_date,
                mod_time: entry.mod_time,
                text_lines: lines,
                hex_lines: vec![String::from("Directory selected — press Enter to open.")],
                line_count: 0,
                item_count,
                is_binary: false,
            };
            return;
        }

        match fs.read_file(&path, MAX_PREVIEW_BYTES) {
            Ok(bytes) => {
                let binary = is_likely_binary(&bytes);
                let hex_lines = format_hex_lines(&bytes, 16);
                let (text_lines, line_count) = if binary {
                    (
                        vec![
                            format!("Binary file ({} bytes)", entry.size),
                            String::from("Switch to [Hex] mode or press F3 to inspect bytes."),
                        ],
                        0,
                    )
                } else {
                    let all = split_text_lines(&bytes, 256, 72);
                    let lc = all.len();
                    (all.into_iter().take(12).collect(), lc)
                };
                self.preview = PreviewData {
                    path,
                    name: entry.name.clone(),
                    kind: entry.kind(),
                    is_dir: false,
                    size: entry.size,
                    attr: entry.attr,
                    mod_date: entry.mod_date,
                    mod_time: entry.mod_time,
                    text_lines,
                    hex_lines,
                    line_count,
                    item_count: 0,
                    is_binary: binary,
                };
            }
            Err(e) => {
                self.preview = PreviewData {
                    path,
                    name: entry.name.clone(),
                    kind: entry.kind(),
                    is_dir: false,
                    size: entry.size,
                    attr: entry.attr,
                    mod_date: entry.mod_date,
                    mod_time: entry.mod_time,
                    text_lines: vec![format!("Preview unavailable: {}", e.message)],
                    hex_lines: vec![format!("Read error: {}", e.message)],
                    line_count: 0,
                    item_count: 0,
                    is_binary: false,
                };
            }
        }
    }

    // ---- F3 Viewer ----

    pub fn open_viewer<F: FsBackend>(&mut self, fs: &F) {
        let Some(entry) = self.active_pane().selected_entry().cloned() else {
            return;
        };
        if entry.is_dir || entry.is_parent {
            self.set_status("Select a file to inspect with F3 View", StatusKind::Info);
            return;
        }
        let path = join_path(&self.active_pane().cwd, &entry.name);
        match fs.read_file(&path, MAX_VIEWER_BYTES) {
            Ok(bytes) => {
                let binary = is_likely_binary(&bytes);
                let text_lines = if binary {
                    vec![
                        format!("Binary file: {} ({})", entry.name, format_size(entry.size)),
                        String::from("Showing Hex mode by default."),
                    ]
                } else {
                    split_text_lines(&bytes, 600, 82)
                };
                let hex_lines = format_hex_lines(&bytes, 256);
                let raw_text = if binary {
                    hex_lines.join("\n")
                } else {
                    String::from_utf8_lossy(&bytes).into_owned()
                };
                let mode = if binary { PreviewMode::Hex } else { self.preview_mode };
                self.modal = ModalState::Viewer {
                    path,
                    title: entry.name,
                    text_lines,
                    hex_lines,
                    mode,
                    scroll: 0,
                    size: entry.size,
                    raw_text,
                };
                self.filter_focused = false;
            }
            Err(e) => {
                self.set_status(format!("F3 View failed: {}", e.message), StatusKind::Error);
            }
        }
    }

    // ---- F4 Quick Editor ----

    pub fn open_editor<F: FsBackend>(&mut self, fs: &F) {
        let Some(entry) = self.active_pane().selected_entry().cloned() else {
            self.open_new_file_modal();
            return;
        };
        if entry.is_dir || entry.is_parent {
            self.open_new_file_modal();
            return;
        }
        let path = join_path(&self.active_pane().cwd, &entry.name);
        match fs.read_file(&path, MAX_EDITOR_BYTES) {
            Ok(bytes) => {
                if is_likely_binary(&bytes) {
                    self.set_status("Binary file cannot be edited as text (use F3 Hex)", StatusKind::Error);
                    return;
                }
                let text = String::from_utf8_lossy(&bytes);
                let mut lines: Vec<String> = text
                    .split('\n')
                    .map(|l| String::from(l.trim_end_matches('\r')))
                    .collect();
                if lines.is_empty() {
                    lines.push(String::new());
                }
                self.modal = ModalState::Editor {
                    path,
                    title: entry.name,
                    lines,
                    cursor_row: 0,
                    cursor_col: 0,
                    scroll: 0,
                    dirty: false,
                };
                self.filter_focused = false;
            }
            Err(e) => {
                self.set_status(format!("F4 Edit failed: {}", e.message), StatusKind::Error);
            }
        }
    }

    pub fn open_new_file_modal(&mut self) {
        self.filter_focused = false;
        self.modal = ModalState::Input {
            kind: InputKind::NewFile,
            title: String::from("New Text File (F4)"),
            prompt: format!("Create file in {}:", self.active_pane().cwd),
            value: String::from("note.txt"),
            sources: Vec::new(),
            error: String::new(),
        };
    }

    pub fn save_editor<F: FsBackend>(&mut self, fs: &mut F, visible_rows: usize) -> bool {
        let (path, content) = match &self.modal {
            ModalState::Editor { path, lines, .. } => (path.clone(), lines.join("\n")),
            _ => return false,
        };
        match fs.write_file(&path, content.as_bytes()) {
            Ok(()) => {
                let fname = String::from(file_name(&path));
                self.modal = ModalState::None;
                self.reload_both(fs, visible_rows);
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "file.save",
                    &path,
                    &format!("{}B", content.len()),
                );
                self.set_status(
                    format!("Saved '{}' ({})", fname, format_size(content.len() as u64)),
                    StatusKind::Success,
                );
                true
            }
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 0, "file.save", &path, &e.message);
                self.set_status(format!("Save failed: {}", e.message), StatusKind::Error);
                false
            }
        }
    }

    // ---- F5 Copy / F6 Move / Rename / F7 MkDir / F8 Delete ----

    pub fn open_copy_modal(&mut self) {
        let targets = self.active_pane().action_targets();
        if targets.is_empty() {
            self.set_status("No file or folder selected to copy", StatusKind::Info);
            return;
        }
        let src_dir = self.active_pane().cwd.clone();
        let dst_dir = self.other_pane().cwd.clone();
        let sources: Vec<String> = targets.iter().map(|e| join_path(&src_dir, &e.name)).collect();
        let (prompt, default_val) = if targets.len() == 1 {
            (
                format!("Copy '{}' to:", targets[0].name),
                join_path(&dst_dir, &targets[0].name),
            )
        } else {
            (
                format!(
                    "Copy {} marked {} to directory:",
                    targets.len(),
                    plural(targets.len(), "item", "items")
                ),
                dst_dir,
            )
        };
        self.filter_focused = false;
        self.modal = ModalState::Input {
            kind: InputKind::Copy,
            title: String::from("F5 Copy"),
            prompt,
            value: default_val,
            sources,
            error: String::new(),
        };
    }

    pub fn open_move_modal(&mut self) {
        let targets = self.active_pane().action_targets();
        if targets.is_empty() {
            self.set_status("No file or folder selected to move", StatusKind::Info);
            return;
        }
        let src_dir = self.active_pane().cwd.clone();
        let dst_dir = self.other_pane().cwd.clone();
        let sources: Vec<String> = targets.iter().map(|e| join_path(&src_dir, &e.name)).collect();
        if let Some(prot) = sources.iter().find(|p| is_protected_path(p)) {
            self.set_status(format!("Protected path cannot be moved: {prot}"), StatusKind::Error);
            return;
        }
        let (prompt, default_val) = if targets.len() == 1 {
            (
                format!("Move '{}' to:", targets[0].name),
                join_path(&dst_dir, &targets[0].name),
            )
        } else {
            (
                format!(
                    "Move {} marked {} to directory:",
                    targets.len(),
                    plural(targets.len(), "item", "items")
                ),
                dst_dir,
            )
        };
        self.filter_focused = false;
        self.modal = ModalState::Input {
            kind: InputKind::Move,
            title: String::from("F6 Move"),
            prompt,
            value: default_val,
            sources,
            error: String::new(),
        };
    }

    pub fn open_rename_modal(&mut self) {
        let Some(entry) = self.active_pane().selected_entry().cloned() else {
            return;
        };
        if entry.is_parent {
            self.set_status("Cannot rename parent directory '..'", StatusKind::Info);
            return;
        }
        let src = join_path(&self.active_pane().cwd, &entry.name);
        if is_protected_path(&src) {
            self.set_status(format!("Protected path cannot be renamed: {src}"), StatusKind::Error);
            return;
        }
        self.filter_focused = false;
        self.modal = ModalState::Input {
            kind: InputKind::Rename,
            title: String::from("Rename Entry"),
            prompt: format!("New name for '{}':", entry.name),
            value: entry.name,
            sources: vec![src],
            error: String::new(),
        };
    }

    pub fn open_mkdir_modal(&mut self) {
        self.filter_focused = false;
        self.modal = ModalState::Input {
            kind: InputKind::MkDir,
            title: String::from("F7 Create Directory"),
            prompt: format!("New folder inside {}:", self.active_pane().cwd),
            value: String::new(),
            sources: Vec::new(),
            error: String::new(),
        };
    }

    pub fn open_delete_modal(&mut self) {
        let targets = self.active_pane().action_targets();
        if targets.is_empty() {
            self.set_status("No file or folder selected to delete", StatusKind::Info);
            return;
        }
        let cwd = self.active_pane().cwd.clone();
        let paths: Vec<String> = targets.iter().map(|e| join_path(&cwd, &e.name)).collect();
        if let Some(prot) = paths.iter().find(|p| is_protected_path(p)) {
            self.set_status(format!("Blocked: protected path {prot}"), StatusKind::Error);
            return;
        }
        let summary = if targets.len() == 1 {
            format!(
                "{} '{}'",
                if targets[0].is_dir { "folder" } else { "file" },
                targets[0].name
            )
        } else {
            let names: Vec<&str> = targets.iter().take(3).map(|e| e.name.as_str()).collect();
            if targets.len() > 3 {
                format!("{} items ({}, ...)", targets.len(), names.join(", "))
            } else {
                format!("{} items ({})", targets.len(), names.join(", "))
            }
        };
        self.filter_focused = false;
        self.modal = ModalState::ConfirmDelete {
            targets: paths,
            summary,
        };
    }

    pub fn cancel_modal(&mut self) {
        self.modal = ModalState::None;
    }

    pub fn confirm_modal<F: FsBackend>(&mut self, fs: &mut F, visible_rows: usize) -> bool {
        let current = core::mem::replace(&mut self.modal, ModalState::None);
        match current {
            ModalState::Input {
                kind,
                title,
                prompt,
                value,
                sources,
                ..
            } => {
                let res = self.execute_input_op(fs, kind, &value, &sources, visible_rows);
                match res {
                    Ok(msg) => {
                        self.set_status(msg, StatusKind::Success);
                        true
                    }
                    Err(err) => {
                        self.modal = ModalState::Input {
                            kind,
                            title,
                            prompt,
                            value,
                            sources,
                            error: err,
                        };
                        false
                    }
                }
            }
            ModalState::ConfirmDelete { targets, .. } => {
                let mut deleted = 0usize;
                for p in &targets {
                    if is_protected_path(p) {
                        self.sem_log.log_error(now_ms(), 0, "file.delete", p, "protected path");
                        self.set_status(format!("Blocked protected path: {p}"), StatusKind::Error);
                        return false;
                    }
                    match fs.delete_entry(p) {
                        Ok(n) => {
                            deleted += n.max(1);
                            self.sem_log.log_file(
                                now_ms(),
                                LogActor::App,
                                "file.delete",
                                p,
                                &format!("{} entries", n.max(1)),
                            );
                        }
                        Err(e) => {
                            self.sem_log
                                .log_error(now_ms(), 0, "file.delete", p, &e.message);
                            self.reload_both(fs, visible_rows);
                            self.set_status(
                                format!("Delete failed on {}: {}", file_name(p), e.message),
                                StatusKind::Error,
                            );
                            return false;
                        }
                    }
                }
                self.active_pane_mut().marked.clear();
                self.reload_both(fs, visible_rows);
                self.set_status(
                    format!(
                        "Deleted {} {} safely",
                        deleted,
                        plural(deleted, "entry", "entries")
                    ),
                    StatusKind::Success,
                );
                true
            }
            other => {
                self.modal = other;
                false
            }
        }
    }

    fn execute_input_op<F: FsBackend>(
        &mut self,
        fs: &mut F,
        kind: InputKind,
        raw_val: &str,
        sources: &[String],
        visible_rows: usize,
    ) -> Result<String, String> {
        let trimmed = raw_val.trim();
        let active_cwd = self.active_pane().cwd.clone();
        match kind {
            InputKind::MkDir => {
                if !is_valid_name(trimmed) {
                    return Err(String::from("Invalid folder name"));
                }
                let path = join_path(&active_cwd, trimmed);
                if let Err(e) = fs.mkdir(&path) {
                    self.sem_log.log_error(now_ms(), 0, "file.mkdir", &path, &e.message);
                    return Err(e.message);
                }
                self.sem_log.log_file(now_ms(), LogActor::App, "file.mkdir", &path, "created");
                let side = self.active;
                self.reload_pane(fs, side, Some(trimmed), visible_rows);
                self.reload_pane(fs, side.other(), None, visible_rows);
                self.refresh_preview(fs);
                Ok(format!("Created directory '{trimmed}'"))
            }
            InputKind::NewFile => {
                if !is_valid_name(trimmed) {
                    return Err(String::from("Invalid file name"));
                }
                let path = join_path(&active_cwd, trimmed);
                if fs.exists(&path) {
                    return Err(String::from("File already exists"));
                }
                if let Err(e) = fs.write_file(&path, b"") {
                    self.sem_log.log_error(now_ms(), 0, "file.create", &path, &e.message);
                    return Err(e.message);
                }
                self.sem_log.log_file(now_ms(), LogActor::App, "file.create", &path, "0B");
                let side = self.active;
                self.reload_pane(fs, side, Some(trimmed), visible_rows);
                self.reload_pane(fs, side.other(), None, visible_rows);
                self.modal = ModalState::Editor {
                    path,
                    title: String::from(trimmed),
                    lines: vec![String::new()],
                    cursor_row: 0,
                    cursor_col: 0,
                    scroll: 0,
                    dirty: false,
                };
                Ok(format!("Created '{trimmed}' — editing"))
            }
            InputKind::Rename => {
                if !is_valid_name(trimmed) {
                    return Err(String::from("Invalid target name"));
                }
                let Some(src) = sources.first() else {
                    return Err(String::from("Missing source"));
                };
                let dst = join_path(&parent_path(src), trimmed);
                if dst == *src {
                    return Ok(String::from("Name unchanged"));
                }
                if let Err(e) = fs.rename(src, &dst) {
                    self.sem_log.log_error(now_ms(), 0, "file.rename", src, &e.message);
                    return Err(e.message);
                }
                self.sem_log.log_file(now_ms(), LogActor::App, "file.rename", &dst, &format!("from {}", file_name(src)));
                let side = self.active;
                self.reload_pane(fs, side, Some(trimmed), visible_rows);
                self.reload_pane(fs, side.other(), None, visible_rows);
                self.refresh_preview(fs);
                Ok(format!("Renamed '{}' -> '{trimmed}'", file_name(src)))
            }
            InputKind::Copy => {
                if trimmed.is_empty() {
                    return Err(String::from("Destination cannot be empty"));
                }
                let mut total = CopyStats::default();
                if sources.len() == 1 {
                    let src = &sources[0];
                    let dst_norm = if trimmed.starts_with('/') {
                        normalize_path(trimmed)
                    } else {
                        join_path(&active_cwd, trimmed)
                    };
                    let final_dst = match fs.stat(&dst_norm) {
                        Ok(st) if st.is_dir => join_path(&dst_norm, file_name(src)),
                        _ => dst_norm,
                    };
                    let s = match fs.copy_entry(src, &final_dst) {
                        Ok(s) => s,
                        Err(e) => {
                            self.sem_log.log_error(now_ms(), 0, "file.copy", src, &e.message);
                            return Err(e.message);
                        }
                    };
                    self.sem_log.log_file(now_ms(), LogActor::App, "file.copy", &final_dst, &format!("{}B", s.bytes));
                    total.files += s.files;
                    total.dirs += s.dirs;
                    total.bytes += s.bytes;
                } else {
                    let dst_dir = normalize_path(trimmed);
                    match fs.stat(&dst_dir) {
                        Ok(st) if st.is_dir => {}
                        _ => return Err(String::from("Destination must be an existing directory")),
                    }
                    for src in sources {
                        let target = join_path(&dst_dir, file_name(src));
                        let s = match fs.copy_entry(src, &target) {
                            Ok(s) => s,
                            Err(e) => {
                                self.sem_log.log_error(now_ms(), 0, "file.copy", src, &e.message);
                                return Err(e.message);
                            }
                        };
                        self.sem_log.log_file(now_ms(), LogActor::App, "file.copy", &target, &format!("{}B", s.bytes));
                        total.files += s.files;
                        total.dirs += s.dirs;
                        total.bytes += s.bytes;
                    }
                }
                self.active_pane_mut().marked.clear();
                self.reload_both(fs, visible_rows);
                Ok(format!(
                    "Copied {} {}, {} {} ({})",
                    total.files,
                    plural(total.files, "file", "files"),
                    total.dirs,
                    plural(total.dirs, "dir", "dirs"),
                    format_size(total.bytes)
                ))
            }
            InputKind::Move => {
                if trimmed.is_empty() {
                    return Err(String::from("Destination cannot be empty"));
                }
                let mut moved = 0usize;
                if sources.len() == 1 {
                    let src = &sources[0];
                    let dst_norm = if trimmed.starts_with('/') {
                        normalize_path(trimmed)
                    } else {
                        join_path(&active_cwd, trimmed)
                    };
                    let final_dst = match fs.stat(&dst_norm) {
                        Ok(st) if st.is_dir => join_path(&dst_norm, file_name(src)),
                        _ => dst_norm,
                    };
                    if let Err(e) = fs.rename(src, &final_dst) {
                        self.sem_log.log_error(now_ms(), 0, "file.move", src, &e.message);
                        return Err(e.message);
                    }
                    self.sem_log.log_file(now_ms(), LogActor::App, "file.move", &final_dst, &format!("from {}", file_name(src)));
                    moved = 1;
                } else {
                    let dst_dir = normalize_path(trimmed);
                    match fs.stat(&dst_dir) {
                        Ok(st) if st.is_dir => {}
                        _ => return Err(String::from("Destination must be an existing directory")),
                    }
                    for src in sources {
                        let target = join_path(&dst_dir, file_name(src));
                        if let Err(e) = fs.rename(src, &target) {
                            self.sem_log.log_error(now_ms(), 0, "file.move", src, &e.message);
                            return Err(e.message);
                        }
                        self.sem_log.log_file(now_ms(), LogActor::App, "file.move", &target, &format!("from {}", file_name(src)));
                        moved += 1;
                    }
                }
                self.active_pane_mut().marked.clear();
                self.reload_both(fs, visible_rows);
                Ok(format!("Moved {moved} {}", plural(moved, "item", "items")))
            }
        }
    }

    // ---- Editor Helpers ----

    pub fn editor_insert_char(&mut self, ch: char, visible_lines: usize) {
        if let ModalState::Editor {
            lines,
            cursor_row,
            cursor_col,
            scroll,
            dirty,
            ..
        } = &mut self.modal
        {
            if lines.is_empty() {
                lines.push(String::new());
            }
            let row = (*cursor_row).min(lines.len() - 1);
            let line = &mut lines[row];
            let byte_idx = char_to_byte_idx(line, *cursor_col);
            line.insert(byte_idx, ch);
            *cursor_col += 1;
            *dirty = true;
            ensure_editor_visible(*cursor_row, scroll, visible_lines);
        }
    }

    pub fn editor_enter(&mut self, visible_lines: usize) {
        if let ModalState::Editor {
            lines,
            cursor_row,
            cursor_col,
            scroll,
            dirty,
            ..
        } = &mut self.modal
        {
            if lines.len() >= 400 {
                return;
            }
            let row = (*cursor_row).min(lines.len().saturating_sub(1));
            let byte_idx = char_to_byte_idx(&lines[row], *cursor_col);
            let tail = lines[row].split_off(byte_idx);
            lines.insert(row + 1, tail);
            *cursor_row = row + 1;
            *cursor_col = 0;
            *dirty = true;
            ensure_editor_visible(*cursor_row, scroll, visible_lines);
        }
    }

    pub fn editor_backspace(&mut self, visible_lines: usize) {
        if let ModalState::Editor {
            lines,
            cursor_row,
            cursor_col,
            scroll,
            dirty,
            ..
        } = &mut self.modal
        {
            if lines.is_empty() {
                return;
            }
            let row = (*cursor_row).min(lines.len() - 1);
            if *cursor_col > 0 {
                let start = char_to_byte_idx(&lines[row], *cursor_col - 1);
                let end = char_to_byte_idx(&lines[row], *cursor_col);
                lines[row].replace_range(start..end, "");
                *cursor_col -= 1;
                *dirty = true;
            } else if row > 0 {
                let cur_line = lines.remove(row);
                let prev_len = lines[row - 1].chars().count();
                lines[row - 1].push_str(&cur_line);
                *cursor_row = row - 1;
                *cursor_col = prev_len;
                *dirty = true;
            }
            ensure_editor_visible(*cursor_row, scroll, visible_lines);
        }
    }

    pub fn editor_move(&mut self, dr: isize, dc: isize, visible_lines: usize) {
        if let ModalState::Editor {
            lines,
            cursor_row,
            cursor_col,
            scroll,
            ..
        } = &mut self.modal
        {
            if lines.is_empty() {
                return;
            }
            if dr != 0 {
                *cursor_row = (*cursor_row as isize + dr)
                    .clamp(0, (lines.len() - 1) as isize) as usize;
                let max_c = lines[*cursor_row].chars().count();
                if *cursor_col > max_c {
                    *cursor_col = max_c;
                }
            }
            if dc < 0 {
                if *cursor_col > 0 {
                    *cursor_col -= 1;
                } else if *cursor_row > 0 {
                    *cursor_row -= 1;
                    *cursor_col = lines[*cursor_row].chars().count();
                }
            } else if dc > 0 {
                let max_c = lines[*cursor_row].chars().count();
                if *cursor_col < max_c {
                    *cursor_col += 1;
                } else if *cursor_row + 1 < lines.len() {
                    *cursor_row += 1;
                    *cursor_col = 0;
                }
            }
            ensure_editor_visible(*cursor_row, scroll, visible_lines);
        }
    }

    pub fn editor_delete_forward(&mut self, visible_lines: usize) {
        if let ModalState::Editor {
            lines,
            cursor_row,
            cursor_col,
            scroll,
            dirty,
            ..
        } = &mut self.modal
        {
            if lines.is_empty() {
                return;
            }
            let row = (*cursor_row).min(lines.len() - 1);
            let line_chars = lines[row].chars().count();
            if *cursor_col < line_chars {
                let start = char_to_byte_idx(&lines[row], *cursor_col);
                let end = char_to_byte_idx(&lines[row], *cursor_col + 1);
                lines[row].replace_range(start..end, "");
                *dirty = true;
            } else if row + 1 < lines.len() {
                let next_line = lines.remove(row + 1);
                lines[row].push_str(&next_line);
                *dirty = true;
            }
            ensure_editor_visible(*cursor_row, scroll, visible_lines);
        }
    }

    pub fn editor_home(&mut self) {
        if let ModalState::Editor { cursor_col, .. } = &mut self.modal {
            *cursor_col = 0;
        }
    }

    pub fn editor_end(&mut self) {
        if let ModalState::Editor {
            lines,
            cursor_row,
            cursor_col,
            ..
        } = &mut self.modal
        {
            if let Some(line) = lines.get(*cursor_row) {
                *cursor_col = line.chars().count();
            }
        }
    }

    pub fn editor_set_cursor(&mut self, row: usize, col: usize, visible_lines: usize) {
        if let ModalState::Editor {
            lines,
            cursor_row,
            cursor_col,
            scroll,
            ..
        } = &mut self.modal
        {
            if lines.is_empty() {
                return;
            }
            *cursor_row = row.min(lines.len() - 1);
            let max_c = lines[*cursor_row].chars().count();
            *cursor_col = col.min(max_c);
            ensure_editor_visible(*cursor_row, scroll, visible_lines);
        }
    }

    pub fn editor_set_content(&mut self, text: &str, visible_lines: usize) {
        if let ModalState::Editor {
            lines,
            cursor_row,
            cursor_col,
            scroll,
            dirty,
            ..
        } = &mut self.modal
        {
            let mut next_lines: Vec<String> = text
                .split('\n')
                .take(400)
                .map(|l| {
                    l.trim_end_matches('\r')
                        .chars()
                        .filter(|c| !c.is_control() || *c == '\t')
                        .map(|c| if c == '\t' { ' ' } else { c })
                        .collect()
                })
                .collect();
            if next_lines.is_empty() {
                next_lines.push(String::new());
            }
            *cursor_row = next_lines.len() - 1;
            *cursor_col = next_lines[*cursor_row].chars().count();
            *lines = next_lines;
            *dirty = true;
            *scroll = 0;
            ensure_editor_visible(*cursor_row, scroll, visible_lines);
        }
    }

    pub fn viewer_scroll(&mut self, delta: isize, visible_lines: usize) {
        if let ModalState::Viewer {
            text_lines,
            hex_lines,
            mode,
            scroll,
            ..
        } = &mut self.modal
        {
            let total = match mode {
                PreviewMode::Text => text_lines.len(),
                PreviewMode::Hex => hex_lines.len(),
            };
            let max_s = total.saturating_sub(visible_lines.max(1));
            *scroll = (*scroll as isize + delta).clamp(0, max_s as isize) as usize;
        }
    }
}

impl Default for CommanderEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

fn ensure_editor_visible(row: usize, scroll: &mut usize, visible: usize) {
    let v = visible.max(1);
    if row < *scroll {
        *scroll = row;
    } else if row >= *scroll + v {
        *scroll = row + 1 - v;
    }
}

// ============================================================================
// Comprehensive Host Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{
        AppLayout, HitTarget, ModalHit, PreviewAction, ToolbarAction, WIN_X, WIN_Y,
    };

    #[test]
    fn path_normalization_and_protection_rules() {
        assert_eq!(normalize_path("/home//docs/./sub/.."), "/home/docs");
        assert_eq!(normalize_path("/"), "/");
        assert_eq!(normalize_path("/home/../../.."), "/");
        assert_eq!(join_path("/home", "notes.txt"), "/home/notes.txt");
        assert_eq!(join_path("/", "home"), "/home");
        assert_eq!(parent_path("/home/docs/a.txt"), "/home/docs");
        assert_eq!(parent_path("/home"), "/");
        assert_eq!(parent_path("/"), "/");
        assert_eq!(file_extension("README.md"), "md");
        assert_eq!(file_extension(".hidden"), "");
        assert_eq!(file_extension("Makefile"), "");

        // Critical roots must be protected
        assert!(is_protected_path("/"));
        assert!(is_protected_path("/home"));
        assert!(is_protected_path("/home/apps"));
        assert!(is_protected_path("/home/.appdata"));
        assert!(is_protected_path("/home/.appdata/dualpane"));
        assert!(is_protected_path("/home/000003e8"));
        // Ordinary user files & workspace items are mutable
        assert!(!is_protected_path("/home/notes.txt"));
        assert!(!is_protected_path("/home/.appdata/dualpane/workspace/todo.txt"));
        assert!(is_valid_name("project_v2.toml"));
        assert!(!is_valid_name("../evil"));
        assert!(!is_valid_name("bad/name"));
        assert!(!is_valid_name("trailing."));
    }

    #[test]
    fn seed_workspace_and_initial_preview_load() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        engine.init_and_seed(&mut fs, 11);

        assert_eq!(engine.left.cwd, WORKSPACE_DIR);
        assert_eq!(engine.right.cwd, HOME_DIR);
        assert_eq!(engine.active, PaneSide::Left);
        // README.md should be auto-selected so preview immediately shows meaningful text
        assert_eq!(
            engine.left.selected_entry().map(|e| e.name.as_str()),
            Some("README.md")
        );
        assert!(!engine.preview.is_dir);
        assert!(!engine.preview.is_binary);
        assert!(engine.preview.text_lines.iter().any(|l| l.contains("DualPane Commander")));
        assert!(engine.right.entries.iter().any(|e| e.name == "welcome.txt"));
    }

    #[test]
    fn sorting_filtering_and_hidden_toggle() {
        let mut fs = MemoryFs::with_starter_tree();
        fs.write_file("/home/.appdata/dualpane/workspace/.secret", b"hidden")
            .unwrap();
        let mut engine = CommanderEngine::new();
        engine.init_and_seed(&mut fs, 11);

        // Hidden dotfile excluded by default
        assert!(!engine.left.entries.iter().any(|e| e.name == ".secret"));
        engine.toggle_hidden(&fs, 11);
        assert!(engine.left.entries.iter().any(|e| e.name == ".secret"));

        // Directories always sort before regular files even when sorting by Size Desc
        engine.set_sort(&fs, PaneSide::Left, SortColumn::Size, 11);
        engine.set_sort(&fs, PaneSide::Left, SortColumn::Size, 11);
        assert_eq!(engine.left.sort_dir, SortDir::Desc);
        let first_file_idx = engine
            .left
            .entries
            .iter()
            .position(|e| !e.is_dir && !e.is_parent)
            .unwrap();
        assert!(engine.left.entries[1..first_file_idx].iter().all(|e| e.is_dir));

        // Live filter narrows to config.toml and updates preview immediately
        engine.apply_filter(&fs, String::from("config"), 11);
        let non_parent: Vec<&str> = engine
            .left
            .entries
            .iter()
            .filter(|e| !e.is_parent)
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(non_parent, vec!["config.toml"]);
        assert_eq!(engine.preview.name, "config.toml");
        assert!(engine.preview.text_lines.iter().any(|l| l.contains("dark-glass")));
    }

    #[test]
    fn f5_copy_and_f6_move_multi_marked_between_panes() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        engine.init_and_seed(&mut fs, 11);

        // Mark todo.txt and metrics.csv in Left pane
        let todo_idx = engine.left.entries.iter().position(|e| e.name == "todo.txt").unwrap();
        let csv_idx = engine.left.entries.iter().position(|e| e.name == "metrics.csv").unwrap();
        engine.left.cursor = todo_idx;
        engine.toggle_mark_current(&fs, 11);
        engine.left.cursor = csv_idx;
        engine.toggle_mark_current(&fs, 11);
        assert_eq!(engine.left.marked.len(), 2);

        // F5 Copy to Right pane (/home)
        engine.open_copy_modal();
        assert!(matches!(engine.modal, ModalState::Input { kind: InputKind::Copy, .. }));
        assert!(engine.confirm_modal(&mut fs, 11));
        assert!(fs.exists("/home/todo.txt"));
        assert!(fs.exists("/home/metrics.csv"));
        assert!(fs.exists("/home/.appdata/dualpane/workspace/todo.txt"));
        assert!(engine.left.marked.is_empty());

        // Switch to Right pane, select copied todo.txt, F6 Move into /home/Documents
        engine.switch_pane(&fs, PaneSide::Right);
        engine.navigate_pane(&fs, PaneSide::Left, "/home/Documents", None, 11);
        let idx = engine.right.entries.iter().position(|e| e.name == "todo.txt").unwrap();
        engine.right.cursor = idx;
        engine.open_move_modal();
        assert!(engine.confirm_modal(&mut fs, 11));
        assert!(!fs.exists("/home/todo.txt"));
        assert!(fs.exists("/home/Documents/todo.txt"));
    }

    #[test]
    fn f7_mkdir_rename_and_f8_safe_delete_with_protection() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        engine.init_and_seed(&mut fs, 11);

        // F7 MkDir
        engine.open_mkdir_modal();
        if let ModalState::Input { value, .. } = &mut engine.modal {
            *value = String::from("reports");
        }
        assert!(engine.confirm_modal(&mut fs, 11));
        assert!(fs.exists("/home/.appdata/dualpane/workspace/reports"));

        // Rename reports -> quarterly
        let idx = engine.left.entries.iter().position(|e| e.name == "reports").unwrap();
        engine.left.cursor = idx;
        engine.open_rename_modal();
        if let ModalState::Input { value, .. } = &mut engine.modal {
            *value = String::from("quarterly");
        }
        assert!(engine.confirm_modal(&mut fs, 11));
        assert!(!fs.exists("/home/.appdata/dualpane/workspace/reports"));
        assert!(fs.exists("/home/.appdata/dualpane/workspace/quarterly"));

        // F8 Safe Delete
        let idx = engine.left.entries.iter().position(|e| e.name == "quarterly").unwrap();
        engine.left.cursor = idx;
        engine.open_delete_modal();
        assert!(matches!(engine.modal, ModalState::ConfirmDelete { .. }));
        assert!(engine.confirm_modal(&mut fs, 11));
        assert!(!fs.exists("/home/.appdata/dualpane/workspace/quarterly"));

        // Attempting to delete /home/apps must be refused
        engine.navigate_pane(&fs, PaneSide::Left, HOME_DIR, None, 11);
        let apps_idx = engine.left.entries.iter().position(|e| e.name == "apps").unwrap();
        engine.left.cursor = apps_idx;
        engine.open_delete_modal();
        assert!(matches!(engine.modal, ModalState::None));
        assert_eq!(engine.status_kind, StatusKind::Error);
        assert!(fs.exists("/home/apps"));
    }

    #[test]
    fn f3_viewer_f4_editor_and_hex_dump() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        engine.init_and_seed(&mut fs, 11);

        // F3 Viewer on README.md
        engine.open_viewer(&fs);
        assert!(matches!(engine.modal, ModalState::Viewer { .. }));
        engine.viewer_scroll(3, 18);
        engine.cancel_modal();

        // F4 Edit todo.txt, type a new line, save
        let idx = engine.left.entries.iter().position(|e| e.name == "todo.txt").unwrap();
        engine.left.cursor = idx;
        engine.open_editor(&fs);
        engine.editor_insert_char('#', 18);
        engine.editor_insert_char(' ', 18);
        engine.editor_enter(18);
        engine.editor_backspace(18);
        assert!(engine.save_editor(&mut fs, 11));
        let saved = fs
            .read_file("/home/.appdata/dualpane/workspace/todo.txt", 4096)
            .unwrap();
        assert!(saved.starts_with(b"# DualPane"));

        // Binary file hex dump detection
        let bin = [0x7f, b'E', b'L', b'F', 0x02, 0x01, 0x01, 0x00, 0x41, 0x42];
        assert!(is_likely_binary(&bin));
        let hex = format_hex_lines(&bin, 4);
        assert_eq!(hex.len(), 1);
        assert!(hex[0].contains("7f 45 4c 46"));
        assert!(hex[0].contains("|.ELF....AB"));
    }

    #[test]
    fn state_persistence_roundtrip_and_swap_sync() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        engine.init_and_seed(&mut fs, 11);

        engine.swap_panes(&fs, 11);
        assert_eq!(engine.left.cwd, HOME_DIR);
        assert_eq!(engine.right.cwd, WORKSPACE_DIR);

        engine.show_hidden = true;
        engine.preview_mode = PreviewMode::Hex;
        engine.active = PaneSide::Right;
        engine.save_state(&mut fs);

        let mut reloaded = CommanderEngine::new();
        reloaded.init_and_seed(&mut fs, 11);
        assert_eq!(reloaded.left.cwd, HOME_DIR);
        assert_eq!(reloaded.right.cwd, WORKSPACE_DIR);
        assert_eq!(reloaded.active, PaneSide::Right);
        assert!(reloaded.show_hidden);
        assert_eq!(reloaded.preview_mode, PreviewMode::Hex);

        reloaded.sync_pane_to(&fs, PaneSide::Right, 11);
        assert_eq!(reloaded.left.cwd, WORKSPACE_DIR);
    }

    #[test]
    fn layout_hit_testing_and_screen_coordinates() {
        let layout = AppLayout::compute(true);
        // Verify FilterBox center hits FocusFilter (used for deterministic QEMU interaction!)
        let fx = (layout.filter_box.left + layout.filter_box.right) / 2;
        let fy = (layout.filter_box.top + layout.filter_box.bottom) / 2;
        assert_eq!(
            layout.hit_test(fx, fy, false),
            Some(HitTarget::Toolbar(ToolbarAction::FocusFilter))
        );
        // Screen coordinates fit comfortably inside 1024x768
        assert!(WIN_X + fx < 1024 && WIN_Y + fy < 768);

        // Verify Swap button
        let sx = (layout.btn_swap.left + layout.btn_swap.right) / 2;
        let sy = (layout.btn_swap.top + layout.btn_swap.bottom) / 2;
        assert_eq!(
            layout.hit_test(sx, sy, false),
            Some(HitTarget::Toolbar(ToolbarAction::SwapPanes))
        );

        // Verify F3..F8 bar hit targets
        for &(act, rect) in &layout.fkeys {
            let cx = (rect.left + rect.right) / 2;
            let cy = (rect.top + rect.bottom) / 2;
            assert_eq!(layout.hit_test(cx, cy, false), Some(HitTarget::FKey(act)));
        }

        // Verify Preview Hex toggle
        let prev = layout.preview.unwrap();
        let hx = (prev.mode_hex_btn.left + prev.mode_hex_btn.right) / 2;
        let hy = (prev.mode_hex_btn.top + prev.mode_hex_btn.bottom) / 2;
        assert_eq!(
            layout.hit_test(hx, hy, false),
            Some(HitTarget::Preview(PreviewAction::ModeHex))
        );

        // Verify modal hit-testing
        let dl = crate::layout::dialog_modal_layout();
        assert_eq!(
            crate::layout::hit_test_dialog(dl.btn_ok.left + 5, dl.btn_ok.top + 5),
            ModalHit::ConfirmOk
        );
        assert_eq!(
            crate::layout::hit_test_dialog(dl.btn_cancel.left + 5, dl.btn_cancel.top + 5),
            ModalHit::ConfirmCancel
        );

        // Verify formatting helpers
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(3 * 1024 * 1024), "3.0 MB");
        assert_eq!(format_dos_datetime(0, 0), "Local FS");
        assert_eq!(format_dos_datetime((46 << 9) | (12 << 5) | 25, (14 << 11) | (30 << 5)), "2026-12-25 14:30");
        assert_eq!(format_attrs(FAT_ATTR_READ_ONLY | FAT_ATTR_HIDDEN, false), "-RH-");
        assert_eq!(format_attrs(0, true), "DW--");
        assert_eq!(truncate_left("/home/.appdata/dualpane/workspace/docs", 20), "...ne/workspace/docs");
    }

    #[test]
    fn navigation_double_pane_and_editor_cursor_movement() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        engine.init_and_seed(&mut fs, 11);

        // Navigate into docs/ subdirectory via enter_selected
        let docs_idx = engine.left.entries.iter().position(|e| e.name == "docs").unwrap();
        engine.left.cursor = docs_idx;
        engine.enter_selected(&fs, 11);
        assert_eq!(engine.left.cwd, WORKSPACE_DOCS_DIR);
        assert!(engine.left.entries.iter().any(|e| e.name == "shortcuts.txt"));

        // Go back to parent selects "docs" again
        engine.go_parent(&fs, PaneSide::Left, 11);
        assert_eq!(engine.left.cwd, WORKSPACE_DIR);
        assert_eq!(engine.left.selected_entry().map(|e| e.name.as_str()), Some("docs"));

        // Create a brand new file via NewFile modal and edit multiline content
        engine.open_new_file_modal();
        if let ModalState::Input { value, .. } = &mut engine.modal {
            *value = String::from("scratch.txt");
        }
        assert!(engine.confirm_modal(&mut fs, 11));
        assert!(matches!(engine.modal, ModalState::Editor { .. }));
        for ch in "hello".chars() {
            engine.editor_insert_char(ch, 18);
        }
        engine.editor_enter(18);
        for ch in "world".chars() {
            engine.editor_insert_char(ch, 18);
        }
        engine.editor_move(-1, 0, 18);
        engine.editor_move(0, -1, 18);
        assert!(engine.save_editor(&mut fs, 11));
        let data = fs.read_file("/home/.appdata/dualpane/workspace/scratch.txt", 1024).unwrap();
        assert_eq!(data, b"hello\nworld");
    }

    #[test]
    fn copy_folder_recursively_and_reject_self_nest() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        engine.init_and_seed(&mut fs, 11);

        // Copy docs/ folder to /home/docs_copy
        let stats = fs.copy_entry(WORKSPACE_DOCS_DIR, "/home/docs_copy").unwrap();
        assert_eq!(stats.dirs, 1);
        assert_eq!(stats.files, 2);
        assert!(fs.exists("/home/docs_copy/shortcuts.txt"));
        assert!(fs.exists("/home/docs_copy/release_notes.md"));

        // Copying a directory inside itself must fail safely
        let err = fs.copy_entry(WORKSPACE_DIR, "/home/.appdata/dualpane/workspace/nested_copy");
        assert!(err.is_err());

        // Select all toggles cleanly
        engine.toggle_select_all();
        assert!(engine.left.marked.len() >= 5);
        engine.toggle_select_all();
        assert!(engine.left.marked.is_empty());
    }

    #[test]
    fn editor_home_end_delete_and_natural_plurals() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        engine.init_and_seed(&mut fs, 11);

        let idx = engine.left.entries.iter().position(|e| e.name == "todo.txt").unwrap();
        engine.left.cursor = idx;
        engine.open_editor(&fs);
        engine.editor_set_content("alpha\nbeta", 18);
        engine.editor_set_cursor(0, 2, 18);
        engine.editor_home();
        engine.editor_delete_forward(18); // removes 'a' -> "lpha"
        engine.editor_end();
        engine.editor_delete_forward(18); // joins next line -> "lphabeta"
        assert!(engine.save_editor(&mut fs, 11));
        let saved = fs
            .read_file("/home/.appdata/dualpane/workspace/todo.txt", 1024)
            .unwrap();
        assert_eq!(saved, b"lphabeta");

        // Natural pluralization
        assert_eq!(plural(1, "match", "matches"), "match");
        assert_eq!(plural(0, "match", "matches"), "matches");
        assert_eq!(plural(3, "dir", "dirs"), "dirs");
        let summary = pane_summary_text(&engine.left);
        assert!(summary.contains("dirs") && summary.contains("files"));
    }
}
