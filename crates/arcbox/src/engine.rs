//! Pure `no_std + alloc` application engine for ArcBox Archive Manager.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

use crate::archive::{
    build_demo_fmp, build_demo_tar, build_demo_zip, crc32, detect_and_parse, entry_type_label,
    format_bytes, has_ext_ci, is_likely_text, is_supported_archive_name, parse_tar, parse_zip,
    sanitize_extract_path, sha256, sha256_hex, sha256_short, write_tar, write_zip, ArchiveEntry,
    ArchiveFormat, ParsedArchive, ZipMethod, DEFAULT_SAMPLE_TXT,
};

pub const HOME_DIR: &str = "/home";
pub const REPO_DIR: &str = "/home/repo";
pub const SAMPLE_TXT_PATH: &str = "/home/sample.txt";
pub const EXTRACT_ROOT: &str = "/home/arcbox_out";
pub const MAX_READ_ARCHIVE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_LOG_ENTRIES: usize = 48;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskFile {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Abstract filesystem backend implemented by `NativeFs` on FreeModOS and `MemoryFs` in host tests.
pub trait FsBackend {
    fn list_dir(&self, path: &str) -> Result<Vec<DiskFile>, String>;
    fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, String>;
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String>;
    fn mkdir(&mut self, path: &str) -> Result<(), String>;
}

/// Pure in-memory filesystem backend for deterministic host tests & schema export.
#[cfg(not(target_os = "none"))]
#[derive(Debug, Default, Clone)]
pub struct MemoryFs {
    pub dirs: Vec<String>,
    pub files: Vec<(String, Vec<u8>)>,
}

#[cfg(not(target_os = "none"))]
impl MemoryFs {
    pub fn new() -> Self {
        let mut fs = Self::default();
        fs.dirs.push(String::from("/home"));
        fs.dirs.push(String::from("/home/repo"));
        fs
    }

    #[cfg(test)]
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
    fn ensure_dir_tree(&mut self, dir: &str) -> Result<(), String> {
        let mut cur = String::new();
        for seg in dir.split('/').filter(|s| !s.is_empty()) {
            cur.push('/');
            cur.push_str(seg);
            if !self.dirs.iter().any(|d| d == &cur) {
                self.dirs.push(cur.clone());
            }
        }
        Ok(())
    }
}

#[cfg(not(target_os = "none"))]
impl FsBackend for MemoryFs {
    fn list_dir(&self, path: &str) -> Result<Vec<DiskFile>, String> {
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
                    out.push(DiskFile {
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
                    out.push(DiskFile {
                        name: String::from(rest),
                        is_dir: false,
                        size: data.len() as u64,
                    });
                }
            }
        }
        Ok(out)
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
            if !self.dirs.iter().any(|d| d == &parent) {
                return Err(format!("Parent directory missing: {parent}"));
            }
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
        if !self.dirs.iter().any(|d| d == norm) {
            self.dirs.push(String::from(norm));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    DemoZip,
    DemoTar,
    HomeFiles,
    RepoFmp,
}

impl SourceKind {
    #[cfg(test)]
    pub const ALL: [Self; 4] = [Self::DemoZip, Self::DemoTar, Self::HomeFiles, Self::RepoFmp];

    pub const fn label(self) -> &'static str {
        match self {
            Self::DemoZip => "Demo ZIP",
            Self::DemoTar => "Demo TAR",
            Self::HomeFiles => "/home Files",
            Self::RepoFmp => "/home/repo .fmp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewTab {
    Content,
    Log,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegrityState {
    Verified,
    Warning,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredArchive {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub format_tag: &'static str,
}

pub struct ArcBoxEngine {
    pub source: SourceKind,
    pub archive: ParsedArchive,
    pub home_archives: Vec<DiscoveredArchive>,
    pub repo_archives: Vec<DiscoveredArchive>,
    pub selected_disk_idx: Option<usize>,
    pub filter: String,
    pub filter_focused: bool,
    pub filtered_indices: Vec<usize>,
    pub selected_row: usize,
    pub scroll_row: usize,
    pub preview_tab: PreviewTab,
    pub preview_scroll: usize,
    pub integrity: IntegrityState,
    pub integrity_summary: String,
    pub status: String,
    pub status_kind: StatusKind,
    pub logs: Vec<String>,
    pub sem_log: SemanticLogger,
    #[cfg(not(target_os = "none"))]
    pub log_tick: u64,
    pub new_zip_seq: u32,
    pub new_tar_seq: u32,
}

impl ArcBoxEngine {
    pub fn new() -> Self {
        let demo = build_demo_zip(None);
        let mut sem_log = SemanticLogger::new("arcbox");
        #[cfg(target_os = "none")]
        let start_ms = userlib::syscall::clock_ns() / 1_000_000;
        #[cfg(not(target_os = "none"))]
        let start_ms = 1u64;
        sem_log.record(
            start_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "arcbox",
            "source=demo_zip",
        );
        let mut engine = Self {
            source: SourceKind::DemoZip,
            archive: demo,
            home_archives: Vec::new(),
            repo_archives: Vec::new(),
            selected_disk_idx: None,
            filter: String::new(),
            filter_focused: false,
            filtered_indices: Vec::new(),
            selected_row: 0,
            scroll_row: 0,
            preview_tab: PreviewTab::Content,
            preview_scroll: 0,
            integrity: IntegrityState::Verified,
            integrity_summary: String::from("CRC32 OK"),
            status: String::from("ArcBox ready"),
            status_kind: StatusKind::Info,
            logs: Vec::new(),
            sem_log,
            #[cfg(not(target_os = "none"))]
            log_tick: start_ms,
            new_zip_seq: 1,
            new_tar_seq: 1,
        };
        engine.rebuild_filter();
        engine.evaluate_integrity_quiet();
        engine
    }

    pub fn now_ms(&mut self) -> u64 {
        #[cfg(target_os = "none")]
        {
            userlib::syscall::clock_ns() / 1_000_000
        }
        #[cfg(not(target_os = "none"))]
        {
            self.log_tick = self.log_tick.saturating_add(10);
            self.log_tick
        }
    }

    pub fn select_entry_by_spec(&mut self, spec: &str, visible_rows: usize) -> bool {
        let s = spec.trim();
        if s.is_empty() {
            return false;
        }
        if let Ok(idx) = s.parse::<usize>() {
            if idx < self.filtered_indices.len() {
                self.selected_row = idx;
                self.preview_scroll = 0;
                self.ensure_row_visible(visible_rows);
                return true;
            }
            return false;
        }
        let lower = s.to_ascii_lowercase();
        let found = self
            .filtered_indices
            .iter()
            .position(|&ei| self.archive.entries[ei].name.eq_ignore_ascii_case(s))
            .or_else(|| {
                self.filtered_indices
                    .iter()
                    .position(|&ei| self.archive.entries[ei].name.to_ascii_lowercase().contains(&lower))
            });
        if let Some(pos) = found {
            self.selected_row = pos;
            self.preview_scroll = 0;
            self.ensure_row_visible(visible_rows);
            true
        } else {
            false
        }
    }

    pub fn open_archive_by_path<F: FsBackend>(&mut self, fs: &F, path: &str) -> bool {
        let clean = path.trim();
        if clean.is_empty() {
            return false;
        }
        let name = clean.rsplit('/').next().unwrap_or(clean);
        let ts = self.now_ms();
        match fs.read_file(clean, MAX_READ_ARCHIVE_BYTES) {
            Ok(bytes) => match detect_and_parse(name, Some(String::from(clean)), &bytes) {
                Ok(parsed) => {
                    let count = parsed.entries.len();
                    let fmt_tag = parsed.format.tag();
                    self.archive = parsed;
                    self.selected_disk_idx = self
                        .active_disk_list()
                        .iter()
                        .position(|a| a.path == clean);
                    self.filter.clear();
                    self.selected_row = 0;
                    self.scroll_row = 0;
                    self.rebuild_filter();
                    self.evaluate_integrity_quiet();
                    self.push_log(format!("Opened {clean} ({fmt_tag}, {count} entries)"));
                    self.sem_log.log_file(
                        ts,
                        LogActor::Agent,
                        "archive.open",
                        clean,
                        &format!("{fmt_tag} {count} entries"),
                    );
                    self.set_status(
                        format!("Opened {name} ({count} entries, {})", self.integrity_summary),
                        StatusKind::Success,
                    );
                    true
                }
                Err(e) => {
                    self.push_log(format!("Parse error on {clean}: {}", e.message));
                    self.sem_log.log_error(ts, NID_APP_CTL, "archive.open", clean, &e.message);
                    self.set_status(
                        format!("Failed to parse {name}: {}", e.message),
                        StatusKind::Error,
                    );
                    false
                }
            },
            Err(e) => {
                self.push_log(format!("Read error on {clean}: {e}"));
                self.sem_log.log_error(ts, NID_APP_CTL, "archive.open", clean, &e);
                self.set_status(format!("Cannot read {name}: {e}"), StatusKind::Error);
                false
            }
        }
    }

    pub fn init<F: FsBackend>(&mut self, fs: &F) {
        let sample_override = fs.read_file(SAMPLE_TXT_PATH, 256 * 1024).ok();
        self.archive = build_demo_zip(sample_override.as_deref());
        self.source = SourceKind::DemoZip;
        self.selected_disk_idx = None;
        self.rebuild_filter();
        self.evaluate_integrity_quiet();
        self.scan_disk_sources(fs);

        let sample_src = if sample_override.is_some() {
            "loaded live /home/sample.txt"
        } else {
            "using built-in sample.txt"
        };
        self.push_log(format!(
            "ArcBox v0.1.1 initialized ({sample_src}; {} /home archives, {} /home/repo .fmp)",
            self.home_archives.len(),
            self.repo_archives.len()
        ));
        self.set_status(
            format!(
                "Loaded {} ({} entries, {}% saved) | /home: {} archives",
                self.archive.name,
                self.archive.entries.len(),
                self.archive.saved_ratio_pct(),
                self.home_archives.len()
            ),
            StatusKind::Success,
        );
    }

    pub fn set_status(&mut self, msg: impl Into<String>, kind: StatusKind) {
        self.status = msg.into();
        self.status_kind = kind;
    }

    pub fn push_log(&mut self, msg: impl Into<String>) {
        let seq = self.logs.len() + 1;
        let line = format!("[{:02}] {}", seq, msg.into());
        self.logs.push(line);
        if self.logs.len() > MAX_LOG_ENTRIES {
            let drain = self.logs.len() - MAX_LOG_ENTRIES;
            self.logs.drain(0..drain);
        }
    }

    pub fn active_disk_list(&self) -> &[DiscoveredArchive] {
        match self.source {
            SourceKind::RepoFmp => &self.repo_archives,
            _ => &self.home_archives,
        }
    }

    pub fn selected_entry(&self) -> Option<&ArchiveEntry> {
        let real_idx = *self.filtered_indices.get(self.selected_row)?;
        self.archive.entries.get(real_idx)
    }

    pub fn rebuild_filter(&mut self) {
        let q = self.filter.to_ascii_lowercase();
        self.filtered_indices.clear();
        for (i, e) in self.archive.entries.iter().enumerate() {
            if q.is_empty()
                || e.name.to_ascii_lowercase().contains(&q)
                || entry_type_label(&e.name, e.is_dir)
                    .to_ascii_lowercase()
                    .contains(&q)
            {
                self.filtered_indices.push(i);
            }
        }
        if self.filtered_indices.is_empty() {
            self.selected_row = 0;
            self.scroll_row = 0;
        } else {
            if self.selected_row >= self.filtered_indices.len() {
                self.selected_row = self.filtered_indices.len() - 1;
            }
            if self.scroll_row > self.selected_row {
                self.scroll_row = self.selected_row;
            }
        }
        self.preview_scroll = 0;
    }

    pub fn ensure_row_visible(&mut self, visible_rows: usize) {
        if visible_rows == 0 || self.filtered_indices.is_empty() {
            self.scroll_row = 0;
            return;
        }
        if self.selected_row < self.scroll_row {
            self.scroll_row = self.selected_row;
        } else if self.selected_row >= self.scroll_row + visible_rows {
            self.scroll_row = self.selected_row + 1 - visible_rows;
        }
    }

    pub fn move_selection(&mut self, delta: isize, visible_rows: usize) {
        if self.filtered_indices.is_empty() {
            return;
        }
        let max_i = self.filtered_indices.len() - 1;
        let next = if delta < 0 {
            self.selected_row.saturating_sub((-delta) as usize)
        } else {
            self.selected_row.saturating_add(delta as usize).min(max_i)
        };
        if next != self.selected_row {
            self.selected_row = next;
            self.preview_scroll = 0;
            self.ensure_row_visible(visible_rows);
        }
    }

    pub fn jump_selection(&mut self, to_end: bool, visible_rows: usize) {
        if self.filtered_indices.is_empty() {
            return;
        }
        self.selected_row = if to_end {
            self.filtered_indices.len() - 1
        } else {
            0
        };
        self.preview_scroll = 0;
        self.ensure_row_visible(visible_rows);
    }

    pub fn select_visible_row(&mut self, row_offset: usize, visible_rows: usize) -> bool {
        let target = self.scroll_row.saturating_add(row_offset);
        if target < self.filtered_indices.len() {
            self.selected_row = target;
            self.preview_scroll = 0;
            self.ensure_row_visible(visible_rows);
            return true;
        }
        false
    }

    pub fn activate_selected(&mut self) {
        self.preview_tab = PreviewTab::Content;
        self.preview_scroll = 0;
        if let Some(e) = self.selected_entry() {
            let name = e.name.clone();
            let size = format_bytes(e.raw_size);
            let crc = e.crc32;
            let sha = sha256_short(&e.sha256);
            self.set_status(
                format!("Preview: {name} ({size}, CRC32 {crc:08X}, SHA-256 {sha})"),
                StatusKind::Info,
            );
        }
    }

    pub fn set_filter(&mut self, query: String) {
        let clean: String = query
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect();
        self.filter = clean;
        self.selected_row = 0;
        self.scroll_row = 0;
        self.rebuild_filter();
        if self.filter.is_empty() {
            self.set_status("Filter cleared", StatusKind::Info);
        } else {
            self.set_status(
                format!(
                    "Filter '{}': {} of {} entries",
                    self.filter,
                    self.filtered_indices.len(),
                    self.archive.entries.len()
                ),
                StatusKind::Info,
            );
        }
    }

    pub fn filter_push_char(&mut self, ch: char) {
        if self.filter.len() < 40 && !ch.is_control() {
            let mut next = self.filter.clone();
            next.push(ch);
            self.set_filter(next);
        }
    }

    pub fn filter_backspace(&mut self) {
        if !self.filter.is_empty() {
            let mut next = self.filter.clone();
            next.pop();
            self.set_filter(next);
        }
    }

    pub fn clear_filter(&mut self) {
        self.filter_focused = false;
        if !self.filter.is_empty() {
            self.set_filter(String::new());
        }
    }

    pub fn scan_disk_sources<F: FsBackend>(&mut self, fs: &F) {
        self.home_archives.clear();
        if let Ok(list) = fs.list_dir(HOME_DIR) {
            let mut found: Vec<DiscoveredArchive> = list
                .into_iter()
                .filter(|f| !f.is_dir && is_supported_archive_name(&f.name))
                .map(|f| {
                    let tag = if has_ext_ci(&f.name, ".zip") {
                        "ZIP"
                    } else if has_ext_ci(&f.name, ".tar") {
                        "TAR"
                    } else {
                        "FMP"
                    };
                    let path = format!("{HOME_DIR}/{}", f.name);
                    DiscoveredArchive {
                        name: f.name,
                        path,
                        size: f.size,
                        format_tag: tag,
                    }
                })
                .collect();
            found.sort_by(|a, b| a.name.cmp(&b.name));
            self.home_archives = found;
        }

        self.repo_archives.clear();
        if let Ok(list) = fs.list_dir(REPO_DIR) {
            let mut found: Vec<DiscoveredArchive> = list
                .into_iter()
                .filter(|f| !f.is_dir && has_ext_ci(&f.name, ".fmp"))
                .map(|f| {
                    let path = format!("{REPO_DIR}/{}", f.name);
                    DiscoveredArchive {
                        name: f.name,
                        path,
                        size: f.size,
                        format_tag: "FMP",
                    }
                })
                .collect();
            found.sort_by(|a, b| a.name.cmp(&b.name));
            self.repo_archives = found;
        }
    }

    pub fn select_source<F: FsBackend>(&mut self, fs: &F, src: SourceKind) {
        self.source = src;
        self.filter_focused = false;
        self.filter.clear();
        self.selected_row = 0;
        self.scroll_row = 0;
        self.preview_scroll = 0;

        match src {
            SourceKind::DemoZip => {
                let sample = fs.read_file(SAMPLE_TXT_PATH, 256 * 1024).ok();
                self.archive = build_demo_zip(sample.as_deref());
                self.selected_disk_idx = None;
                self.rebuild_filter();
                self.evaluate_integrity_quiet();
                self.set_status(
                    format!(
                        "Source: Demo ZIP ({} entries, {}% saved)",
                        self.archive.entries.len(),
                        self.archive.saved_ratio_pct()
                    ),
                    StatusKind::Info,
                );
            }
            SourceKind::DemoTar => {
                let sample = fs.read_file(SAMPLE_TXT_PATH, 256 * 1024).ok();
                self.archive = build_demo_tar(sample.as_deref());
                self.selected_disk_idx = None;
                self.rebuild_filter();
                self.evaluate_integrity_quiet();
                self.set_status(
                    format!(
                        "Source: Demo TAR ({} entries, USTAR verified)",
                        self.archive.entries.len()
                    ),
                    StatusKind::Info,
                );
            }
            SourceKind::HomeFiles => {
                self.scan_disk_sources(fs);
                if !self.home_archives.is_empty() {
                    self.open_discovered_archive(fs, 0);
                } else {
                    self.selected_disk_idx = None;
                    self.archive = ParsedArchive {
                        name: String::from("/home (no archives yet)"),
                        source_path: None,
                        format: ArchiveFormat::Zip,
                        entries: Vec::new(),
                        manifest: None,
                        archive_sha256: [0u8; 32],
                        warnings: Vec::new(),
                    };
                    self.rebuild_filter();
                    self.integrity = IntegrityState::Warning;
                    self.integrity_summary = String::from("NO ARCHIVES");
                    self.set_status(
                        "No .zip/.tar/.fmp in /home yet - click New ZIP or Create TAR",
                        StatusKind::Warning,
                    );
                }
            }
            SourceKind::RepoFmp => {
                self.scan_disk_sources(fs);
                if !self.repo_archives.is_empty() {
                    self.open_discovered_archive(fs, 0);
                } else {
                    self.selected_disk_idx = None;
                    self.archive = build_demo_fmp();
                    self.rebuild_filter();
                    self.evaluate_integrity_quiet();
                    self.set_status(
                        "No .fmp in /home/repo - inspecting built-in FMPK sample package",
                        StatusKind::Info,
                    );
                }
            }
        }
    }

    pub fn open_discovered_archive<F: FsBackend>(&mut self, fs: &F, idx: usize) -> bool {
        let Some(item) = self.active_disk_list().get(idx).cloned() else {
            return false;
        };
        let ts = self.now_ms();
        match fs.read_file(&item.path, MAX_READ_ARCHIVE_BYTES) {
            Ok(bytes) => match detect_and_parse(&item.name, Some(item.path.clone()), &bytes) {
                Ok(parsed) => {
                    self.archive = parsed;
                    self.selected_disk_idx = Some(idx);
                    self.filter.clear();
                    self.selected_row = 0;
                    self.scroll_row = 0;
                    self.rebuild_filter();
                    self.evaluate_integrity_quiet();
                    let detail = format!(
                        "{} {} entries",
                        self.archive.format.tag(),
                        self.archive.entries.len()
                    );
                    self.push_log(format!(
                        "Opened {} ({}, {} entries)",
                        item.path,
                        self.archive.format.tag(),
                        self.archive.entries.len()
                    ));
                    self.sem_log
                        .log_file(ts, LogActor::App, "archive.open", &item.path, &detail);
                    self.set_status(
                        format!(
                            "Opened {} ({} entries, {})",
                            item.name,
                            self.archive.entries.len(),
                            self.integrity_summary
                        ),
                        StatusKind::Success,
                    );
                    true
                }
                Err(e) => {
                    self.push_log(format!("Parse error on {}: {}", item.path, e.message));
                    self.sem_log
                        .log_error(ts, 0, "archive.open", &item.path, &e.message);
                    self.set_status(
                        format!("Failed to parse {}: {}", item.name, e.message),
                        StatusKind::Error,
                    );
                    false
                }
            },
            Err(e) => {
                self.push_log(format!("Read error on {}: {e}", item.path));
                self.sem_log.log_error(ts, 0, "archive.open", &item.path, &e);
                self.set_status(format!("Cannot read {}: {e}", item.name), StatusKind::Error);
                false
            }
        }
    }

    pub fn action_new_zip<F: FsBackend>(&mut self, fs: &mut F) {
        self.filter_focused = false;
        let filename = format!("arcbox-new-{}.zip", self.new_zip_seq);
        self.new_zip_seq = self.new_zip_seq.saturating_add(1);
        let disk_path = format!("{HOME_DIR}/{filename}");

        let readme = b"# New ArcBox ZIP Archive\nCreated natively on FreeModOS with ArcBox.\nUse 'Add /home/sample.txt' to append files or 'Extract All' to unpack.\n";
        let sample = fs.read_file(SAMPLE_TXT_PATH, 256 * 1024).ok();
        let raw_zip = if let Some(ref s) = sample {
            write_zip(&[
                ("README.md", readme, ZipMethod::Deflate),
                ("sample.txt", s.as_slice(), ZipMethod::Deflate),
            ])
        } else {
            write_zip(&[("README.md", readme, ZipMethod::Deflate)])
        };

        let saved_ok = fs.write_file(&disk_path, &raw_zip).is_ok();
        let src_path = if saved_ok { Some(disk_path.clone()) } else { None };

        if let Ok(parsed) = parse_zip(&filename, src_path, &raw_zip) {
            self.archive = parsed;
            self.filter.clear();
            self.selected_row = 0;
            self.scroll_row = 0;
            self.rebuild_filter();
            self.evaluate_integrity_quiet();
            let ts = self.now_ms();
            if saved_ok {
                self.source = SourceKind::HomeFiles;
                self.scan_disk_sources(fs);
                self.selected_disk_idx = self
                    .home_archives
                    .iter()
                    .position(|a| a.path == disk_path);
                let sz = format_bytes(raw_zip.len() as u64);
                self.push_log(format!("Created {} ({sz})", disk_path));
                self.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "zip.create",
                    &disk_path,
                    &format!("{sz} {} entries", self.archive.entries.len()),
                );
                self.set_status(
                    format!(
                        "Created {} ({sz}, {} entries)",
                        disk_path,
                        self.archive.entries.len()
                    ),
                    StatusKind::Success,
                );
            } else {
                self.push_log(format!("Created in-memory ZIP {filename}"));
                self.sem_log
                    .log_error(ts, 0, "zip.create", &disk_path, "disk read-only");
                self.set_status(
                    format!("Created in-memory {} (disk read-only)", filename),
                    StatusKind::Warning,
                );
            }
        }
    }

    pub fn action_add_sample_txt<F: FsBackend>(&mut self, fs: &mut F) {
        self.filter_focused = false;
        let (sample_bytes, from_disk) = match fs.read_file(SAMPLE_TXT_PATH, 512 * 1024) {
            Ok(bytes) => (bytes, true),
            Err(_) => (DEFAULT_SAMPLE_TXT.to_vec(), false),
        };

        let mut items: Vec<(String, Vec<u8>)> = self
            .archive
            .entries
            .iter()
            .filter(|e| !e.is_dir && e.name != "sample.txt")
            .map(|e| (e.name.clone(), e.data.clone()))
            .collect();
        items.push((String::from("sample.txt"), sample_bytes.clone()));

        let target_format = match self.archive.format {
            ArchiveFormat::Tar => ArchiveFormat::Tar,
            ArchiveFormat::Zip | ArchiveFormat::Fmp => ArchiveFormat::Zip,
        };

        let (new_name, new_src_path, encoded) = match target_format {
            ArchiveFormat::Tar => {
                let refs: Vec<(&str, &[u8])> = items
                    .iter()
                    .map(|(n, d)| (n.as_str(), d.as_slice()))
                    .collect();
                let tar_bytes = write_tar(&refs);
                (
                    self.archive.name.clone(),
                    self.archive.source_path.clone(),
                    tar_bytes,
                )
            }
            ArchiveFormat::Zip | ArchiveFormat::Fmp => {
                let refs: Vec<(&str, &[u8], ZipMethod)> = items
                    .iter()
                    .map(|(n, d)| (n.as_str(), d.as_slice(), ZipMethod::Auto))
                    .collect();
                let zip_bytes = write_zip(&refs);
                let out_name = if self.archive.format == ArchiveFormat::Fmp {
                    format!("{}-bundle.zip", strip_archive_ext(&self.archive.name))
                } else if self.archive.name.starts_with("/home (") {
                    format!("arcbox-new-{}.zip", self.new_zip_seq)
                } else {
                    self.archive.name.clone()
                };
                let out_path = if self.archive.format == ArchiveFormat::Fmp {
                    None
                } else {
                    self.archive.source_path.clone()
                };
                (out_name, out_path, zip_bytes)
            }
        };

        if let Some(ref path) = new_src_path {
            let _ = fs.write_file(path, &encoded);
        }

        let reparsed = match target_format {
            ArchiveFormat::Tar => parse_tar(&new_name, new_src_path, &encoded),
            _ => parse_zip(&new_name, new_src_path, &encoded),
        };

        match reparsed {
            Ok(parsed) => {
                self.archive = parsed;
                self.filter.clear();
                self.rebuild_filter();
                if let Some(pos) = self
                    .filtered_indices
                    .iter()
                    .position(|&i| self.archive.entries[i].name == "sample.txt")
                {
                    self.selected_row = pos;
                }
                self.evaluate_integrity_quiet();
                self.scan_disk_sources(fs);
                let origin = if from_disk {
                    "/home/sample.txt"
                } else {
                    "built-in sample.txt"
                };
                let ts = self.now_ms();
                let sz = format_bytes(sample_bytes.len() as u64);
                let aname = self.archive.name.clone();
                self.push_log(format!("Added {origin} ({sz}) -> {aname}"));
                self.sem_log
                    .log_file(ts, LogActor::App, "archive.add", origin, &format!("{sz} -> {aname}"));
                self.set_status(
                    format!("Added {origin} ({sz}) to {aname}"),
                    StatusKind::Success,
                );
            }
            Err(e) => {
                let ts = self.now_ms();
                self.sem_log
                    .log_error(ts, 0, "archive.add", "sample.txt", &e.message);
                self.set_status(format!("Add sample.txt failed: {}", e.message), StatusKind::Error);
            }
        }
    }

    pub fn action_extract_selected<F: FsBackend>(&mut self, fs: &mut F) {
        self.filter_focused = false;
        let Some(entry) = self.selected_entry().cloned() else {
            self.set_status("No entry selected to extract", StatusKind::Warning);
            return;
        };

        let ts = self.now_ms();
        let safe_rel = match sanitize_extract_path(&entry.name) {
            Ok(p) => p,
            Err(e) => {
                self.push_log(format!("BLOCKED extraction of '{}': {}", entry.name, e.message));
                self.sem_log
                    .log_error(ts, 0, "extract.block", &entry.name, &e.message);
                self.set_status(
                    format!("Blocked unsafe path '{}': {}", entry.name, e.message),
                    StatusKind::Error,
                );
                return;
            }
        };

        let stem = safe_stem(&self.archive.name);
        let base = format!("{EXTRACT_ROOT}/{stem}");
        let dst = format!("{base}/{safe_rel}");

        if entry.is_dir {
            match ensure_dirs(fs, &dst) {
                Ok(()) => {
                    self.push_log(format!("Extracted directory -> {dst}"));
                    self.sem_log
                        .log_file(ts, LogActor::App, "archive.extract", &dst, "dir");
                    self.set_status(format!("Created directory {dst}"), StatusKind::Success);
                }
                Err(e) => {
                    self.sem_log.log_error(ts, 0, "archive.extract", &dst, &e);
                    self.set_status(format!("Extract failed: {e}"), StatusKind::Error);
                }
            }
            return;
        }

        if let Some(parent) = parent_dir(&dst) {
            if let Err(e) = ensure_dirs(fs, &parent) {
                self.sem_log.log_error(ts, 0, "archive.extract", &parent, &e);
                self.set_status(format!("Extract mkdir failed: {e}"), StatusKind::Error);
                return;
            }
        }

        match fs.write_file(&dst, &entry.data) {
            Ok(()) => {
                let sz = format_bytes(entry.data.len() as u64);
                self.push_log(format!("Extracted {} ({sz}) -> {dst}", entry.name));
                self.sem_log
                    .log_file(ts, LogActor::App, "archive.extract", &dst, &sz);
                self.set_status(
                    format!("Extracted {} ({sz}) -> {dst}", entry.name),
                    StatusKind::Success,
                );
            }
            Err(e) => {
                self.push_log(format!("Extract failed for {dst}: {e}"));
                self.sem_log.log_error(ts, 0, "archive.extract", &dst, &e);
                self.set_status(format!("Extract failed: {e}"), StatusKind::Error);
            }
        }
    }

    pub fn action_extract_all<F: FsBackend>(&mut self, fs: &mut F) {
        self.filter_focused = false;
        if self.archive.entries.is_empty() {
            self.set_status("Archive is empty - nothing to extract", StatusKind::Warning);
            return;
        }

        let stem = safe_stem(&self.archive.name);
        let base = format!("{EXTRACT_ROOT}/{stem}");
        if let Err(e) = ensure_dirs(fs, &base) {
            self.set_status(format!("Cannot create {base}: {e}"), StatusKind::Error);
            return;
        }

        let entries = self.archive.entries.clone();
        let mut extracted_files = 0usize;
        let mut extracted_bytes = 0u64;
        let mut blocked = 0usize;
        let mut errors = 0usize;

        for entry in &entries {
            let safe_rel = match sanitize_extract_path(&entry.name) {
                Ok(p) => p,
                Err(e) => {
                    blocked += 1;
                    self.push_log(format!("BLOCKED unsafe path '{}': {}", entry.name, e.message));
                    continue;
                }
            };
            let dst = format!("{base}/{safe_rel}");
            if entry.is_dir {
                if ensure_dirs(fs, &dst).is_err() {
                    errors += 1;
                }
                continue;
            }
            if let Some(parent) = parent_dir(&dst) {
                if ensure_dirs(fs, &parent).is_err() {
                    errors += 1;
                    continue;
                }
            }
            match fs.write_file(&dst, &entry.data) {
                Ok(()) => {
                    extracted_files += 1;
                    extracted_bytes = extracted_bytes.saturating_add(entry.data.len() as u64);
                }
                Err(_) => errors += 1,
            }
        }

        let ts = self.now_ms();
        let sz = format_bytes(extracted_bytes);
        self.push_log(format!(
            "Extract All -> {base}: {extracted_files} files ({sz}), {blocked} blocked, {errors} errors"
        ));

        if blocked > 0 || errors > 0 {
            self.sem_log.log_error(
                ts,
                0,
                "archive.extract_all",
                &base,
                &format!("{extracted_files} ok, {blocked} blocked, {errors} err"),
            );
            self.set_status(
                format!(
                    "Extracted {extracted_files} files to {base} ({blocked} unsafe blocked, {errors} err)"
                ),
                StatusKind::Warning,
            );
        } else {
            self.sem_log.log_file(
                ts,
                LogActor::App,
                "archive.extract_all",
                &base,
                &format!("{extracted_files} files {sz}"),
            );
            self.set_status(
                format!("Extracted {extracted_files} files ({sz}) to {base}"),
                StatusKind::Success,
            );
        }
    }

    pub fn evaluate_integrity_quiet(&mut self) -> (usize, usize, usize) {
        let total = self.archive.entries.len();
        let mut ok_count = 0usize;
        let mut corrupt_count = 0usize;
        let mut unsafe_count = 0usize;

        for e in &mut self.archive.entries {
            e.path_safe = sanitize_extract_path(&e.name).is_ok();
            if !e.path_safe {
                unsafe_count += 1;
            }
            match self.archive.format {
                ArchiveFormat::Zip => {
                    let actual_crc = crc32(&e.data);
                    e.crc32 = actual_crc;
                    let crc_match = e.expected_crc32.map(|exp| exp == actual_crc).unwrap_or(true);
                    let len_match = e.data.len() as u64 == e.raw_size;
                    e.integrity_ok = crc_match && len_match && e.note.is_empty();
                }
                ArchiveFormat::Tar => {
                    e.crc32 = crc32(&e.data);
                    e.sha256 = sha256(&e.data);
                }
                ArchiveFormat::Fmp => {
                    let actual_sha = sha256(&e.data);
                    e.sha256 = actual_sha;
                    if let Some(exp) = e.expected_sha256 {
                        if e.data.len() as u64 == e.raw_size {
                            e.integrity_ok = actual_sha == exp;
                        }
                    }
                }
            }
            if e.integrity_ok {
                ok_count += 1;
            } else {
                corrupt_count += 1;
            }
        }

        let algo = self.archive.format.integrity_algo();
        if total == 0 {
            self.integrity = IntegrityState::Warning;
            self.integrity_summary = String::from("EMPTY ARCHIVE");
        } else if corrupt_count > 0 {
            self.integrity = IntegrityState::Failed;
            self.integrity_summary = format!("{algo} FAIL ({corrupt_count} bad)");
        } else if unsafe_count > 0 {
            self.integrity = IntegrityState::Warning;
            self.integrity_summary = format!("{algo} OK | {unsafe_count} UNSAFE");
        } else {
            self.integrity = IntegrityState::Verified;
            self.integrity_summary = format!("{algo} OK ({ok_count}/{total})");
        }

        (ok_count, corrupt_count, unsafe_count)
    }

    pub fn action_verify_integrity(&mut self) {
        self.filter_focused = false;
        let total = self.archive.entries.len();
        let (ok_count, corrupt_count, unsafe_count) = self.evaluate_integrity_quiet();
        let algo = self.archive.format.integrity_algo();
        let pkg_hash = sha256_short(&self.archive.archive_sha256);

        let ts = self.now_ms();
        let aname = self.archive.name.clone();
        self.push_log(format!(
            "Verify {aname}: {algo} {ok_count}/{total} OK, {corrupt_count} corrupt, {unsafe_count} unsafe (archive sha256:{pkg_hash})"
        ));

        if total == 0 {
            self.set_status("Nothing to verify (archive is empty)", StatusKind::Warning);
        } else if corrupt_count > 0 {
            self.sem_log.log_error(
                ts,
                0,
                "archive.verify",
                &aname,
                &format!("{corrupt_count}/{total} failed {algo}"),
            );
            self.set_status(
                format!(
                    "Integrity FAILED: {corrupt_count}/{total} entries failed {algo} check!"
                ),
                StatusKind::Error,
            );
        } else if unsafe_count > 0 {
            self.sem_log.log_error(
                ts,
                0,
                "archive.verify",
                &aname,
                &format!("{unsafe_count} unsafe paths"),
            );
            self.set_status(
                format!(
                    "{algo} passed ({ok_count}/{total}), but {unsafe_count} unsafe paths blocked"
                ),
                StatusKind::Warning,
            );
        } else {
            self.sem_log.log_state(
                ts,
                "archive.verify",
                &aname,
                &format!("{algo} {ok_count}/{total} OK"),
            );
            self.set_status(
                format!(
                    "Verified {ok_count}/{total} entries ({algo} OK, archive sha256:{pkg_hash})"
                ),
                StatusKind::Success,
            );
        }
    }

    pub fn action_create_tar<F: FsBackend>(&mut self, fs: &mut F) {
        self.filter_focused = false;
        let filename = format!("arcbox-pack-{}.tar", self.new_tar_seq);
        self.new_tar_seq = self.new_tar_seq.saturating_add(1);
        let disk_path = format!("{HOME_DIR}/{filename}");

        let items: Vec<(String, Vec<u8>)> = if self.archive.entries.is_empty() {
            let sample = fs
                .read_file(SAMPLE_TXT_PATH, 256 * 1024)
                .unwrap_or_else(|_| DEFAULT_SAMPLE_TXT.to_vec());
            alloc::vec![(String::from("sample.txt"), sample)]
        } else {
            self.archive
                .entries
                .iter()
                .filter(|e| !e.is_dir)
                .map(|e| {
                    let clean_name = sanitize_extract_path(&e.name)
                        .unwrap_or_else(|_| String::from("sanitized.bin"));
                    (clean_name, e.data.clone())
                })
                .collect()
        };

        let refs: Vec<(&str, &[u8])> = items
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_slice()))
            .collect();
        let raw_tar = write_tar(&refs);
        let saved_ok = fs.write_file(&disk_path, &raw_tar).is_ok();
        let src_path = if saved_ok { Some(disk_path.clone()) } else { None };

        match parse_tar(&filename, src_path, &raw_tar) {
            Ok(parsed) => {
                self.archive = parsed;
                self.filter.clear();
                self.selected_row = 0;
                self.scroll_row = 0;
                self.rebuild_filter();
                self.evaluate_integrity_quiet();
                let ts = self.now_ms();
                if saved_ok {
                    self.source = SourceKind::HomeFiles;
                    self.scan_disk_sources(fs);
                    self.selected_disk_idx = self
                        .home_archives
                        .iter()
                        .position(|a| a.path == disk_path);
                    let sz = format_bytes(raw_tar.len() as u64);
                    self.push_log(format!(
                        "Created USTAR TAR {} ({sz}, {} files)",
                        disk_path,
                        self.archive.entries.len()
                    ));
                    self.sem_log.log_file(
                        ts,
                        LogActor::App,
                        "tar.create",
                        &disk_path,
                        &format!("{sz} {} files", self.archive.entries.len()),
                    );
                    self.set_status(
                        format!(
                            "Created {} ({sz}, {} files, USTAR OK)",
                            disk_path,
                            self.archive.entries.len()
                        ),
                        StatusKind::Success,
                    );
                } else {
                    self.push_log(format!("Created in-memory USTAR TAR {filename}"));
                    self.sem_log
                        .log_error(ts, 0, "tar.create", &disk_path, "disk read-only");
                    self.set_status(
                        format!("Created in-memory {} (disk read-only)", filename),
                        StatusKind::Warning,
                    );
                }
            }
            Err(e) => {
                let ts = self.now_ms();
                self.sem_log
                    .log_error(ts, 0, "tar.create", &disk_path, &e.message);
                self.set_status(format!("Create TAR failed: {}", e.message), StatusKind::Error);
            }
        }
    }

    pub fn action_refresh_home<F: FsBackend>(&mut self, fs: &F) {
        self.filter_focused = false;
        self.scan_disk_sources(fs);
        let ts = self.now_ms();
        let detail = format!(
            "{} /home, {} /home/repo",
            self.home_archives.len(),
            self.repo_archives.len()
        );
        self.push_log(format!(
            "Refreshed disk scan: {} archive(s) in /home, {} .fmp in /home/repo",
            self.home_archives.len(),
            self.repo_archives.len()
        ));
        self.sem_log
            .log_file(ts, LogActor::App, "home.scan", HOME_DIR, &detail);
        self.set_status(
            format!(
                "Scanned /home: {} archives | /home/repo: {} .fmp packages",
                self.home_archives.len(),
                self.repo_archives.len()
            ),
            StatusKind::Info,
        );
    }

    /// Generate human-readable preview lines for the bottom Preview/Log pane.
    pub fn preview_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.preview_tab == PreviewTab::Log {
            if self.logs.is_empty() {
                lines.push(String::from("No operations logged yet."));
            } else {
                for l in self.logs.iter().rev() {
                    lines.push(l.clone());
                }
            }
            return lines;
        }

        if let Some(ref m) = self.archive.manifest {
            lines.push(format!(
                "FMPK Manifest: {} v{} ({}) | abi={} | entry={} | caps=[{}]",
                m.id, m.version, m.name, m.abi, m.entry, m.caps
            ));
        }
        if let Some(first_warn) = self.archive.warnings.first() {
            lines.push(format!("Warning: {first_warn}"));
        }

        let Some(entry) = self.selected_entry() else {
            if self.archive.entries.is_empty() {
                lines.push(String::from("Archive has 0 entries."));
                lines.push(String::from(
                    "Click 'New ZIP', 'Add sample.txt', or pick a source tab on the left.",
                ));
            } else {
                lines.push(String::from("No entries match the current search filter."));
            }
            return lines;
        };

        let status_tag = if !entry.path_safe {
            "BLOCKED UNSAFE PATH"
        } else if entry.integrity_ok {
            "VERIFIED OK"
        } else {
            "INTEGRITY ERROR"
        };
        lines.push(format!(
            "SHA-256: {}  |  CRC32: {:08X}  |  {}  |  [{}]",
            sha256_hex(&entry.sha256),
            entry.crc32,
            entry.method.full_label(),
            status_tag
        ));

        if !entry.note.is_empty() {
            lines.push(format!("Warning: {}", entry.note));
        }

        if entry.is_dir {
            lines.push(format!("Directory entry: {}", entry.name));
            return lines;
        }

        if entry.data.is_empty() {
            lines.push(String::from("(Empty 0-byte file)"));
            return lines;
        }

        if is_likely_text(&entry.data) {
            if let Ok(text) = core::str::from_utf8(&entry.data) {
                for raw_line in text.lines().take(64) {
                    let clean: String = raw_line
                        .chars()
                        .map(|c| if c == '\t' { ' ' } else { c })
                        .filter(|c| !c.is_control())
                        .take(96)
                        .collect();
                    lines.push(clean);
                }
                return lines;
            }
        }

        // Binary hex preview (16 bytes per row, max 16 rows)
        for (row_idx, chunk) in entry.data.chunks(16).take(16).enumerate() {
            let off = row_idx * 16;
            let mut hex_part = String::with_capacity(48);
            let mut asc_part = String::with_capacity(16);
            for i in 0..16 {
                if let Some(&b) = chunk.get(i) {
                    hex_part.push_str(&format!("{b:02X} "));
                    asc_part.push(if (0x20..=0x7E).contains(&b) {
                        b as char
                    } else {
                        '.'
                    });
                } else {
                    hex_part.push_str("   ");
                }
            }
            lines.push(format!("{off:04X}: {hex_part} |{asc_part}|"));
        }
        lines
    }

    pub fn scroll_preview(&mut self, delta: isize) {
        let max_lines = self.preview_lines().len().saturating_sub(1);
        if delta < 0 {
            self.preview_scroll = self.preview_scroll.saturating_sub((-delta) as usize);
        } else {
            self.preview_scroll = self
                .preview_scroll
                .saturating_add(delta as usize)
                .min(max_lines);
        }
    }
}

fn parent_dir(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    let idx = trimmed.rfind('/')?;
    if idx == 0 {
        Some(String::from("/"))
    } else {
        Some(String::from(&trimmed[..idx]))
    }
}

fn ensure_dirs<F: FsBackend>(fs: &mut F, dir: &str) -> Result<(), String> {
    let mut cur = String::new();
    for seg in dir.split('/').filter(|s| !s.is_empty()) {
        cur.push('/');
        cur.push_str(seg);
        let _ = fs.mkdir(&cur);
    }
    Ok(())
}

fn strip_archive_ext(name: &str) -> String {
    for ext in [".zip", ".tar", ".fmp", ".ZIP", ".TAR", ".FMP"] {
        if let Some(stem) = name.strip_suffix(ext) {
            return String::from(stem);
        }
    }
    String::from(name)
}

fn safe_stem(name: &str) -> String {
    let base = strip_archive_ext(name);
    let clean: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    if clean.is_empty() {
        String::from("archive")
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{build_fmp, parse_fmp, sha256_hex};

    #[test]
    fn crc32_and_sha256_match_standard_vectors() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0x0000_0000);
        assert_eq!(
            sha256_hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn path_sanitizer_rejects_traversal_absolute_and_nul() {
        assert_eq!(
            sanitize_extract_path("notes/changelog.txt").unwrap(),
            "notes/changelog.txt"
        );
        assert!(sanitize_extract_path("../etc/passwd").is_err());
        assert!(sanitize_extract_path("notes/../../secret.txt").is_err());
        assert!(sanitize_extract_path("/etc/passwd").is_err());
        assert!(sanitize_extract_path("\\windows\\system32").is_err());
        assert!(sanitize_extract_path("a\\..\\b").is_err());
        assert!(sanitize_extract_path("bad\0name.txt").is_err());
        assert!(sanitize_extract_path("C:/evil.exe").is_err());
        assert!(sanitize_extract_path("trailingdot.").is_err());
        assert!(sanitize_extract_path("").is_err());
    }

    #[test]
    fn zip_roundtrip_store_and_deflate_with_crc_verification() {
        let repeat = b"FreeModOS ArcBox Deflate compression test line!\n".repeat(20);
        let raw_zip = write_zip(&[
            ("stored.txt", b"short", ZipMethod::Store),
            ("compressed.txt", &repeat, ZipMethod::Deflate),
        ]);
        let parsed = parse_zip("test.zip", None, &raw_zip).unwrap();
        assert_eq!(parsed.format, ArchiveFormat::Zip);
        assert_eq!(parsed.entries.len(), 2);
        assert_eq!(parsed.entries[0].method, crate::archive::CompressionMethod::Store);
        assert_eq!(parsed.entries[1].method, crate::archive::CompressionMethod::Deflate);
        assert!(parsed.entries[1].packed_size < parsed.entries[1].raw_size);
        assert!(parsed.entries.iter().all(|e| e.integrity_ok && e.path_safe));
        assert_eq!(parsed.entries[1].data, repeat);
    }

    #[test]
    fn zip_detects_corrupted_crc_without_panicking() {
        let mut raw_zip = write_zip(&[("data.txt", b"hello freemodos", ZipMethod::Store)]);
        // Flip one byte in the stored payload inside the local file entry (offset 30 + 8 = 38)
        raw_zip[38] ^= 0xFF;
        let parsed = parse_zip("corrupt.zip", None, &raw_zip).unwrap();
        assert_eq!(parsed.entries.len(), 1);
        assert!(!parsed.entries[0].integrity_ok);
    }

    #[test]
    fn tar_ustar_roundtrip_and_checksum_validation() {
        let raw_tar = write_tar(&[
            ("README.md", b"# Hello USTAR"),
            ("nested/dir/config.toml", b"key = 42\n"),
        ]);
        assert_eq!(raw_tar.len() % 512, 0);
        let parsed = parse_tar("pack.tar", None, &raw_tar).unwrap();
        assert_eq!(parsed.format, ArchiveFormat::Tar);
        assert_eq!(parsed.entries.len(), 2);
        assert!(parsed.entries.iter().all(|e| e.integrity_ok && e.path_safe));
        assert_eq!(parsed.entries[1].name, "nested/dir/config.toml");
        assert_eq!(parsed.entries[1].data, b"key = 42\n");

        // Corrupt the first header's name byte without updating checksum
        let mut bad_tar = raw_tar.clone();
        bad_tar[0] ^= 0x01;
        assert!(parse_tar("bad.tar", None, &bad_tar).is_err());
    }

    #[test]
    fn fmp_inspector_parses_manifest_and_detects_sha256_tampering() {
        let manifest = "id testapp\nversion 1.2.3\nname Test App\nsummary Demo\nkind app\nabi 1\nentry bin/testapp.elf\ncaps home-files\n";
        let mut blob = build_fmp(
            manifest,
            &[
                ("bin/testapp.elf", b"\x7fELFdemo-payload"),
                ("docs/readme.txt", b"hello fmp"),
            ],
        );
        let parsed = parse_fmp("testapp-1.2.3.fmp", None, &blob).unwrap();
        assert_eq!(parsed.format, ArchiveFormat::Fmp);
        let m = parsed.manifest.as_ref().unwrap();
        assert_eq!(m.id, "testapp");
        assert_eq!(m.version, "1.2.3");
        assert_eq!(m.caps, "home-files");
        assert!(parsed.entries.iter().all(|e| e.integrity_ok));

        // Flip last payload byte -> SHA-256 mismatch detected without panic
        let last = blob.len() - 1;
        blob[last] ^= 0x55;
        let tampered = parse_fmp("tampered.fmp", None, &blob).unwrap();
        assert!(tampered.entries[0].integrity_ok);
        assert!(!tampered.entries[1].integrity_ok);
    }

    #[test]
    fn malformed_inputs_never_panic() {
        for sample in [&[][..], &[0u8; 3][..], b"PK\x03\x04bad", b"FMPK\x01\x00\xff\x00", &[0xFF; 600][..]] {
            let _ = detect_and_parse("broken.zip", None, sample);
            let _ = parse_zip("broken.zip", None, sample);
            let _ = parse_tar("broken.tar", None, sample);
            let _ = parse_fmp("broken.fmp", None, sample);
        }
    }

    #[test]
    fn engine_scans_home_and_repo_and_extracts_safely() {
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/sample.txt", b"Live sample from /home!\n");
        let zip_blob = write_zip(&[
            ("safe.txt", b"ok content", ZipMethod::Deflate),
            ("../escape.txt", b"evil", ZipMethod::Store),
        ]);
        fs.insert_file("/home/mixed.zip", &zip_blob);

        let fmp_blob = build_fmp(
            "id repoapp\nversion 0.1.0\nname Repo App\nkind app\nabi 1\nentry bin/repoapp.elf\n",
            &[("bin/repoapp.elf", b"\x7fELF1234")],
        );
        fs.insert_file("/home/repo/repoapp-0.1.0.fmp", &fmp_blob);

        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);
        assert_eq!(engine.home_archives.len(), 1);
        assert_eq!(engine.repo_archives.len(), 1);
        assert_eq!(engine.archive.entries[0].data, b"Live sample from /home!\n");

        // Open /home/mixed.zip and extract all -> safe.txt written, ../escape.txt blocked!
        engine.select_source(&fs, SourceKind::HomeFiles);
        assert_eq!(engine.archive.name, "mixed.zip");
        engine.action_extract_all(&mut fs);
        assert_eq!(
            fs.read_file("/home/arcbox_out/mixed/safe.txt", 1024).unwrap(),
            b"ok content"
        );
        assert!(fs.read_file("/home/arcbox_out/escape.txt", 1024).is_err());

        // Inspect /home/repo .fmp
        engine.select_source(&fs, SourceKind::RepoFmp);
        assert_eq!(engine.archive.format, ArchiveFormat::Fmp);
        assert_eq!(engine.archive.manifest.as_ref().unwrap().id, "repoapp");
    }

    #[test]
    fn engine_toolbar_new_zip_add_sample_and_create_tar() {
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/sample.txt", b"Sample payload for toolbar test\n");
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);

        engine.action_new_zip(&mut fs);
        assert!(fs.read_file("/home/arcbox-new-1.zip", 65536).is_ok());
        assert_eq!(engine.archive.format, ArchiveFormat::Zip);

        engine.action_add_sample_txt(&mut fs);
        assert!(engine
            .archive
            .entries
            .iter()
            .any(|e| e.name == "sample.txt" && e.data == b"Sample payload for toolbar test\n"));

        engine.action_create_tar(&mut fs);
        assert!(fs.read_file("/home/arcbox-pack-1.tar", 65536).is_ok());
        assert_eq!(engine.archive.format, ArchiveFormat::Tar);
        assert_eq!(engine.integrity, IntegrityState::Verified);
    }

    #[test]
    fn engine_keyboard_navigation_filter_and_preview_scrolling() {
        let fs = MemoryFs::new();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);
        assert_eq!(engine.archive.dir_count(), 0);
        assert_eq!(engine.selected_row, 0);

        engine.move_selection(2, 10);
        assert_eq!(engine.selected_row, 2);
        engine.jump_selection(true, 10);
        assert_eq!(engine.selected_row, 3);
        engine.jump_selection(false, 10);
        assert_eq!(engine.selected_row, 0);

        engine.filter_push_char('r');
        engine.filter_push_char('e');
        engine.filter_push_char('a');
        assert_eq!(engine.filtered_indices.len(), 1);
        assert_eq!(engine.selected_entry().unwrap().name, "README.md");
        engine.filter_backspace();
        engine.filter_backspace();
        engine.filter_backspace();
        assert_eq!(engine.filtered_indices.len(), 4);

        engine.activate_selected();
        engine.scroll_preview(2);
        assert_eq!(engine.preview_scroll, 2);
        engine.scroll_preview(-5);
        assert_eq!(engine.preview_scroll, 0);
    }

    #[test]
    fn engine_binary_elf_preview_renders_hex_dump_and_fmp_manifest() {
        let fs = MemoryFs::new();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);
        engine.select_source(&fs, SourceKind::RepoFmp);
        let lines = engine.preview_lines();
        assert!(lines.iter().any(|l| l.starts_with("FMPK Manifest: arcbox-demo")));
        assert!(lines.iter().any(|l| l.contains("7F 45 4C 46")));
    }

    #[test]
    fn empty_archive_preview_fits_without_mid_word_truncation() {
        let fs = MemoryFs::new();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);
        engine.select_source(&fs, SourceKind::HomeFiles);
        assert!(engine.archive.entries.is_empty());
        let lines = engine.preview_lines();
        assert_eq!(lines.len(), 2);
        for line in &lines {
            assert!(
                line.chars().count() <= 72,
                "Empty preview line exceeds 72 cols: {line}"
            );
        }
    }
}
