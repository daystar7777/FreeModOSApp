//! Safe FreeModOS filesystem persistence under `/home/.appdata/snipbox/`.
//! Ignores missing directories/files cleanly and never panics.

use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use alloc::string::String;
use alloc::vec::Vec;
use userlib::{io, syscall};

use crate::engine::{deserialize_snippets, serialize_snippets, Snippet};

const APPDATA_ROOT: &str = "/home/.appdata";
const APP_DIR: &str = "/home/.appdata/snipbox";
const SNIPPETS_FILE: &str = "/home/.appdata/snipbox/snippets.dat";
const EXPORT_FILE: &str = "/home/.appdata/snipbox/expanded.txt";
const MAX_READ_BYTES: usize = 256 * 1024;

fn ensure_app_dir() -> Result<(), Errno> {
    match syscall::mkdir(APPDATA_ROOT.as_bytes()) {
        Ok(()) | Err(Errno::EEXIST) => {}
        Err(e) => return Err(e),
    }
    match syscall::mkdir(APP_DIR.as_bytes()) {
        Ok(()) | Err(Errno::EEXIST) => Ok(()),
        Err(e) => Err(e),
    }
}

fn read_file_bounded(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() + n > max_bytes {
                    let _ = syscall::close(fd);
                    return None;
                }
                out.extend_from_slice(&buf[..n]);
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

fn write_file_safe(path: &str, data: &[u8]) -> Result<(), Errno> {
    ensure_app_dir()?;
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
    let w = io::write_all(fd, data);
    let c = syscall::close(fd);
    w.and(c)
}

pub fn load_snippets() -> Option<Vec<Snippet>> {
    let bytes = read_file_bounded(SNIPPETS_FILE, MAX_READ_BYTES)?;
    let text = core::str::from_utf8(&bytes).ok()?;
    deserialize_snippets(text)
}

pub fn save_snippets(snippets: &[Snippet]) -> Result<(), Errno> {
    let serialized = serialize_snippets(snippets);
    write_file_safe(SNIPPETS_FILE, serialized.as_bytes())
}

pub fn export_expanded_text(text: &str) -> Result<&'static str, Errno> {
    write_file_safe(EXPORT_FILE, text.as_bytes())?;
    Ok(EXPORT_FILE)
}

pub fn snippets_path() -> String {
    String::from(SNIPPETS_FILE)
}
