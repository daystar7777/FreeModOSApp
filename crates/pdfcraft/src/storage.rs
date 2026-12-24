//! Safe FreeModOS VFS persistence under `/home/.appdata/pdfcraft`.
//! Never panics on missing directories, read-only mounts, or malformed files.

#![cfg(target_os = "none")]

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use abi::{DirEntryEx, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::{io, syscall};

pub const APPDATA_ROOT: &str = "/home/.appdata";
pub const APPDATA_DIR: &str = "/home/.appdata/pdfcraft";
const MAX_READ_BYTES: usize = 512 * 1024;

pub fn ensure_dirs() {
    let _ = syscall::mkdir(b"/home");
    let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
    let _ = syscall::mkdir(APPDATA_DIR.as_bytes());
}

fn ends_with_pdf(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.len() < 5 {
        return false;
    }
    let tail = &bytes[bytes.len() - 4..];
    tail[0] == b'.'
        && tail[1].eq_ignore_ascii_case(&b'p')
        && tail[2].eq_ignore_ascii_case(&b'd')
        && tail[3].eq_ignore_ascii_case(&b'f')
}

pub fn list_saved_pdfs() -> Vec<(String, u64)> {
    ensure_dirs();
    let Ok(fd) = syscall::open(APPDATA_DIR.as_bytes(), O_RDONLY | O_DIRECTORY) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut ent = DirEntryEx::EMPTY;
    for _ in 0..64 {
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                if ent.is_dir != 0 {
                    continue;
                }
                if let Ok(name) = core::str::from_utf8(ent.name_bytes()) {
                    if ends_with_pdf(name) {
                        out.push((name.to_string(), ent.size));
                    }
                }
            }
            _ => break,
        }
    }
    let _ = syscall::close(fd);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub fn write_pdf_file(filename: &str, data: &[u8]) -> bool {
    if filename.is_empty() || filename.contains('/') || filename.contains("..") {
        return false;
    }
    ensure_dirs();
    let path = format!("{}/{}", APPDATA_DIR, filename);
    let Ok(fd) = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC) else {
        return false;
    };
    let ok = io::write_all(fd, data).is_ok();
    let _ = syscall::close(fd);
    ok
}

pub fn read_pdf_file(filename: &str) -> Option<Vec<u8>> {
    if filename.is_empty() || filename.contains('/') || filename.contains("..") {
        return None;
    }
    let path = format!("{}/{}", APPDATA_DIR, filename);
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        if out.len() >= MAX_READ_BYTES {
            break;
        }
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_READ_BYTES - out.len());
                out.extend_from_slice(&buf[..take]);
            }
            Err(_) => {
                let _ = syscall::close(fd);
                return None;
            }
        }
    }
    let _ = syscall::close(fd);
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}
