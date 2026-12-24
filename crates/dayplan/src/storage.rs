//! Safe FreeModOS VFS storage and RTC clock access for DayPlan.
//! Persists planner state and RFC 5545 `.ics` exports under `/home/.appdata/dayplan/`.
//! Never panics on missing directories, read-only mounts, or malformed files.

#![cfg(target_os = "none")]

use alloc::{string::String, vec::Vec};
use abi::{DirEntryEx, Errno, FileStat, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::syscall;

use crate::engine::{Date, SavedFileInfo};

pub const APPDATA_ROOT: &str = "/home/.appdata";
pub const APPDATA_DIR: &str = "/home/.appdata/dayplan";
pub const STATE_PATH: &str = "/home/.appdata/dayplan/planner.txt";
pub const ICS_PATH: &str = "/home/.appdata/dayplan/schedule.ics";

const MAX_STATE_BYTES: usize = 256 * 1024;
const READ_CHUNK: usize = 4096;
const WRITE_CHUNK: usize = 32 * 1024;

pub fn read_rtc_today() -> Date {
    match syscall::calendar_time() {
        Ok(ct) => Date::from_rtc_or_default(ct.year, ct.month, ct.day),
        Err(_) => crate::engine::DEFAULT_TODAY,
    }
}

pub fn ensure_appdata_dir() {
    let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
    let _ = syscall::mkdir(APPDATA_DIR.as_bytes());
}

fn read_file_bounded(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut st = FileStat::EMPTY;
    if syscall::fstat(fd, &mut st).is_ok()
        && (st.is_dir != 0 || st.size as usize > max_bytes)
    {
        let _ = syscall::close(fd);
        return None;
    }
    let mut out = Vec::new();
    let mut chunk = [0u8; READ_CHUNK];
    loop {
        match syscall::read(fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if out.len().saturating_add(n) > max_bytes || out.try_reserve(n).is_err() {
                    let _ = syscall::close(fd);
                    return None;
                }
                out.extend_from_slice(&chunk[..n]);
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

fn write_file_all(path: &str, data: &[u8]) -> Result<(), Errno> {
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
    let mut offset = 0usize;
    let res = loop {
        if offset >= data.len() {
            break Ok(());
        }
        let end = (offset + WRITE_CHUNK).min(data.len());
        let written = match syscall::write_file_bulk(fd, &data[offset..end]) {
            Ok(n) => n,
            Err(_) => {
                let small_end = (offset + READ_CHUNK).min(data.len());
                match syscall::write(fd, &data[offset..small_end]) {
                    Ok(n) => n,
                    Err(e) => break Err(e),
                }
            }
        };
        if written == 0 {
            break Err(Errno::EIO);
        }
        offset += written;
    };
    let _ = syscall::close(fd);
    res
}

pub fn load_planner_text() -> Option<String> {
    let bytes = read_file_bounded(STATE_PATH, MAX_STATE_BYTES)?;
    String::from_utf8(bytes).ok()
}

pub fn save_planner_text(text: &str) -> bool {
    ensure_appdata_dir();
    write_file_all(STATE_PATH, text.as_bytes()).is_ok()
}

pub fn export_ics_file(ics_text: &str) -> Result<usize, &'static str> {
    ensure_appdata_dir();
    write_file_all(ICS_PATH, ics_text.as_bytes()).map_err(|_| "Disk write failed")?;
    Ok(ics_text.len())
}

pub fn list_appdata_files() -> Vec<SavedFileInfo> {
    let mut out = Vec::new();
    let Ok(fd) = syscall::open(APPDATA_DIR.as_bytes(), O_RDONLY | O_DIRECTORY) else {
        return out;
    };
    let mut ent = DirEntryEx::EMPTY;
    for _ in 0..32 {
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                if ent.is_dir != 0 {
                    continue;
                }
                if let Ok(name) = core::str::from_utf8(ent.name_bytes()) {
                    out.push(SavedFileInfo {
                        name: String::from(name),
                        size: ent.size,
                    });
                }
            }
            Ok(false) | Err(_) => break,
        }
    }
    let _ = syscall::close(fd);
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
