//! Safe FreeModOS VFS persistence adapter under `/home/.appdata/sheetlite`.
//! Ignores missing directories/files cleanly and never panics.

use crate::engine::{
    starter_csv_files, SavedFileEntry, Workbook, APPDATA_DIR, WORKBOOK_PATH,
};
use abi::{DirEntryEx, Errno, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use alloc::{format, string::String, vec::Vec};
use userlib::{io, syscall};

const MAX_READ_BYTES: usize = 256 * 1024;

pub fn ensure_dir(path: &str) -> bool {
    match syscall::mkdir(path.as_bytes()) {
        Ok(()) | Err(Errno::EEXIST) => true,
        Err(_) => false,
    }
}

pub fn ensure_appdata_dir() -> bool {
    let _ = ensure_dir("/home/.appdata");
    ensure_dir(APPDATA_DIR)
}

pub fn write_file_text(path: &str, text: &str) -> Result<usize, String> {
    let _ = ensure_appdata_dir();
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)
        .map_err(|e| format!("open failed ({})", io::errno_name(e)))?;
    let bytes = text.as_bytes();
    let res = io::write_all(fd, bytes);
    let _ = syscall::close(fd);
    match res {
        Ok(()) => Ok(bytes.len()),
        Err(e) => Err(format!("write failed ({})", io::errno_name(e))),
    }
}

pub fn read_file_text(path: &str) -> Option<String> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut out = Vec::new();
    let mut chunk = [0u8; 2048];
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
    String::from_utf8(out).ok()
}

/// Seeds starter CSV workbooks into `/home/.appdata/sheetlite/` if absent (or overwrites if `force`).
pub fn seed_starter_csvs(force: bool) -> usize {
    if !ensure_appdata_dir() {
        return 0;
    }
    let mut written = 0usize;
    for (filename, content) in starter_csv_files() {
        let path = format!("{APPDATA_DIR}/{filename}");
        if !force && syscall::open(path.as_bytes(), O_RDONLY).map(|fd| { let _ = syscall::close(fd); true }).unwrap_or(false) {
            continue;
        }
        if write_file_text(&path, &content).is_ok() {
            written += 1;
        }
    }
    written
}

pub fn load_workbook() -> Option<Workbook> {
    let text = read_file_text(WORKBOOK_PATH)?;
    Workbook::deserialize_slw(&text)
}

pub fn save_workbook(wb: &Workbook) -> Result<usize, String> {
    let slw = wb.serialize_slw();
    let bytes = write_file_text(WORKBOOK_PATH, &slw)?;
    // Also mirror the active sheet as a clean editable CSV in appdata
    let active = wb.active_sheet();
    let csv_path = format!("{APPDATA_DIR}/{}.csv", active.slug);
    let _ = write_file_text(&csv_path, &active.export_delimited(',', false));
    Ok(bytes)
}

pub fn export_sheet_file(slug: &str, ext: &str, content: &str) -> Result<(String, usize), String> {
    let filename = format!("{slug}_export.{ext}");
    let path = format!("{APPDATA_DIR}/{filename}");
    let bytes = write_file_text(&path, content)?;
    Ok((filename, bytes))
}

/// Lists `.csv` and `.tsv` files under `/home/.appdata/sheetlite` (and top-level `/home`).
pub fn list_spreadsheet_files() -> Vec<SavedFileEntry> {
    let mut entries = Vec::new();
    collect_dir_csvs(APPDATA_DIR, &mut entries);
    collect_dir_csvs("/home", &mut entries);
    entries.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    entries
}

fn collect_dir_csvs(dir: &str, out: &mut Vec<SavedFileEntry>) {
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
                if low.ends_with(".csv") || low.ends_with(".tsv") {
                    let path = format!("{dir}/{name}");
                    if !out.iter().any(|e| e.path == path) {
                        out.push(SavedFileEntry {
                            name: String::from(name),
                            path,
                            size: ent.size,
                        });
                    }
                }
            }
            _ => break,
        }
    }
    let _ = syscall::close(fd);
}
