//! Safe file persistence and clipboard helpers for CardDeck FSRS on FreeModOS.
//! Never panics on missing directories, read-only mounts, or I/O errors.

use alloc::string::String;
use alloc::vec::Vec;
use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::{io, syscall};

pub const APPDATA_ROOT: &str = "/home/.appdata";
pub const APP_DIR: &str = "/home/.appdata/carddeck";
pub const STATE_PATH: &str = "/home/.appdata/carddeck/state.csv";

const MAX_READ_BYTES: usize = 512 * 1024;

pub fn ensure_app_dir() {
    let _ = syscall::mkdir(b"/home");
    let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
    let _ = syscall::mkdir(APP_DIR.as_bytes());
}

pub fn read_text_file(path: &str) -> Result<String, Errno> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY)?;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    let res = loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => {
                if out.len().saturating_add(n) > MAX_READ_BYTES {
                    break Err(Errno::EFBIG);
                }
                out.extend_from_slice(&buf[..n]);
            }
            Err(e) => break Err(e),
        }
    };
    let _ = syscall::close(fd);
    res?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

pub fn write_text_file(path: &str, content: &str) -> Result<(), Errno> {
    if path.starts_with(APP_DIR) {
        ensure_app_dir();
    }
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
    let w = io::write_all(fd, content.as_bytes());
    let c = syscall::close(fd);
    w.and(c)
}

pub fn clipboard_set_text(text: &str) -> bool {
    uitk::clipboard::fs_set(uitk::clipboard::CF_UTF8, text.as_bytes()).is_ok()
}

pub fn clipboard_get_text() -> Option<String> {
    let bytes = uitk::clipboard::fs_get(uitk::clipboard::CF_UTF8)?;
    if bytes.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
