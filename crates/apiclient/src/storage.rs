//! Safe, non-panicking persistence under `/home/.appdata/apiclient/collections.bru`.

use alloc::string::String;
use alloc::vec::Vec;

use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::{io, syscall};

use crate::engine::{deserialize_collections, serialize_collections, ApiRequest};

const APPDATA_ROOT: &[u8] = b"/home/.appdata";
const APP_DIR: &[u8] = b"/home/.appdata/apiclient";
const COLLECTIONS_PATH: &[u8] = b"/home/.appdata/apiclient/collections.bru";
const COLLECTIONS_TMP: &[u8] = b"/home/.appdata/apiclient/collections.tmp";
const MAX_LOAD_BYTES: usize = 256 * 1024;

fn ensure_dir(path: &[u8]) -> bool {
    matches!(syscall::mkdir(path), Ok(()) | Err(Errno::EEXIST))
}

pub fn load_collections() -> Option<Vec<ApiRequest>> {
    let fd = syscall::open(COLLECTIONS_PATH, O_RDONLY).ok()?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len().saturating_add(n) > MAX_LOAD_BYTES {
                    let _ = syscall::close(fd);
                    return None;
                }
                raw.extend_from_slice(&buf[..n]);
            }
            Err(_) => {
                let _ = syscall::close(fd);
                return None;
            }
        }
    }
    let _ = syscall::close(fd);
    let text = String::from_utf8_lossy(&raw);
    let parsed = deserialize_collections(&text);
    if parsed.is_empty() {
        None
    } else {
        Some(parsed)
    }
}

pub fn save_collections(requests: &[ApiRequest]) -> Result<usize, &'static str> {
    let _ = ensure_dir(APPDATA_ROOT);
    if !ensure_dir(APP_DIR) {
        return Err("could not create /home/.appdata/apiclient");
    }
    let data = serialize_collections(requests);
    let bytes = data.as_bytes();

    // Try atomic temp-write + rename; fall back to direct write if rename is unavailable.
    if let Ok(fd) = syscall::open(COLLECTIONS_TMP, O_CREAT | O_WRONLY | O_TRUNC) {
        let w = io::write_all(fd, bytes);
        let c = syscall::close(fd);
        if w.is_ok() && c.is_ok() && syscall::rename(COLLECTIONS_TMP, COLLECTIONS_PATH).is_ok() {
            return Ok(bytes.len());
        }
        let _ = syscall::unlink(COLLECTIONS_TMP);
    }

    let fd = syscall::open(COLLECTIONS_PATH, O_CREAT | O_WRONLY | O_TRUNC)
        .map_err(|_| "failed to open collections.bru")?;
    let w = io::write_all(fd, bytes);
    let c = syscall::close(fd);
    w.and(c).map_err(|_| "failed to write collections.bru")?;
    Ok(bytes.len())
}
