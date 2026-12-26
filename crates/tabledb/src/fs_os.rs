//! Safe FreeModOS VFS adapter for TableDB v1.0.0 (`/home` & `/home/.appdata/tabledb`).
//! Supports SQLite3 `.db` bidirectional read/write, CRC32C `.tdbwal` persistence, CSV/SQL export,
//! and implements `CliStorage` for headless CLI commands.

#![cfg(target_os = "none")]
#![deny(clippy::float_arithmetic)]

use crate::{
    cli::CliStorage,
    engine::{
        DiscoveredFile, DiscoveredKind, APPDATA_DIR, EXPORT_CSV_PATH, EXPORT_SQL_PATH,
        SAMPLE_DB_PATH,
    },
    sqlite_fmt,
};
use abi::{DirEntryEx, Errno, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use alloc::{format, string::String, vec::Vec};
use userlib::{io, syscall};

const MAX_READ_BYTES: usize = 2 * 1024 * 1024;

fn ensure_dir(path: &str) -> bool {
    match syscall::mkdir(path.as_bytes()) {
        Ok(()) | Err(Errno::EEXIST) => true,
        Err(_) => false,
    }
}

pub fn ensure_appdata_dir() -> bool {
    let _ = ensure_dir("/home/.appdata");
    ensure_dir(APPDATA_DIR)
}

pub fn ensure_parent_dir(path: &str) {
    let _ = ensure_appdata_dir();
    if let Some(slash) = path.rfind('/') {
        if slash > 1 {
            let _ = ensure_dir(&path[..slash]);
        }
    }
}

pub fn write_file_bytes(path: &str, bytes: &[u8]) -> Result<usize, String> {
    ensure_parent_dir(path);
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)
        .map_err(|e| format!("open failed ({})", io::errno_name(e)))?;
    let res = io::write_all(fd, bytes);
    let _ = syscall::close(fd);
    match res {
        Ok(()) => Ok(bytes.len()),
        Err(e) => Err(format!("write failed ({})", io::errno_name(e))),
    }
}

pub fn read_file_bytes(path: &str) -> Option<Vec<u8>> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match syscall::read(fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_READ_BYTES.saturating_sub(out.len()));
                out.extend_from_slice(&chunk[..take]);
                if out.len() >= MAX_READ_BYTES {
                    break;
                }
            }
            Err(_) => {
                let _ = syscall::close(fd);
                return None;
            }
        }
    }
    let _ = syscall::close(fd);
    Some(out)
}

/// Seeds a real spec-compliant SQLite3 database (`/home/.appdata/tabledb/sample.db`) if absent.
pub fn seed_sample_db() {
    if !ensure_appdata_dir() {
        return;
    }
    let exists = syscall::open(SAMPLE_DB_PATH.as_bytes(), O_RDONLY)
        .map(|fd| {
            let _ = syscall::close(fd);
            true
        })
        .unwrap_or(false);
    if !exists {
        let bin = sqlite_fmt::build_sample_sqlite_db();
        let _ = write_file_bytes(SAMPLE_DB_PATH, &bin);
    }
}

pub fn export_csv(csv_text: &str) -> Result<usize, String> {
    write_file_bytes(EXPORT_CSV_PATH, csv_text.as_bytes())
}

pub fn export_sql_dump(sql_text: &str) -> Result<usize, String> {
    write_file_bytes(EXPORT_SQL_PATH, sql_text.as_bytes())
}

/// Scans `/home`, `/home/.appdata/tabledb`, `/home/Documents`, and `/home/Downloads`
/// for `.db`, `.sqlite`, `.sqlite3`, `.csv`, and `.tsv` files.
pub fn scan_home_db_files() -> Vec<DiscoveredFile> {
    let mut entries = Vec::new();
    collect_dir("/home", &mut entries);
    collect_dir(APPDATA_DIR, &mut entries);
    collect_dir("/home/Documents", &mut entries);
    collect_dir("/home/Downloads", &mut entries);
    entries.sort_by(|a, b| {
        let rank = |k: DiscoveredKind| match k {
            DiscoveredKind::Sqlite3 => 0u8,
            DiscoveredKind::Csv => 1u8,
            DiscoveredKind::Tsv => 2u8,
        };
        rank(a.kind)
            .cmp(&rank(b.kind))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    entries
}

fn collect_dir(dir: &str, out: &mut Vec<DiscoveredFile>) {
    let Ok(fd) = syscall::open(dir.as_bytes(), O_RDONLY | O_DIRECTORY) else {
        return;
    };
    let mut ent = DirEntryEx::EMPTY;
    for _ in 0..256 {
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                if ent.is_dir != 0 {
                    continue;
                }
                let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                    continue;
                };
                let low = name.to_ascii_lowercase();
                let kind = if low.ends_with(".db")
                    || low.ends_with(".sqlite")
                    || low.ends_with(".sqlite3")
                {
                    DiscoveredKind::Sqlite3
                } else if low.ends_with(".csv") {
                    DiscoveredKind::Csv
                } else if low.ends_with(".tsv") {
                    DiscoveredKind::Tsv
                } else {
                    continue;
                };
                let path = format!("{dir}/{name}");
                if !out.iter().any(|e| e.path == path) {
                    out.push(DiscoveredFile {
                        name: String::from(name),
                        path,
                        size: ent.size,
                        kind,
                    });
                }
            }
            _ => break,
        }
    }
    let _ = syscall::close(fd);
}

pub struct OsStorage;

impl CliStorage for OsStorage {
    fn read_file(&self, path: &str) -> Option<Vec<u8>> {
        read_file_bytes(path)
    }

    fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        write_file_bytes(path, bytes).map(|_| ())
    }
}
