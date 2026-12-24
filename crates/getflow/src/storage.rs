//! Safe, non-panicking persistence and local file SHA-256 hashing under `/home/.appdata/getflow/`.

#![deny(clippy::float_arithmetic)]

use alloc::string::String;
use alloc::vec::Vec;

use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::{io, syscall};

use crate::engine::{
    deserialize_queue, serialize_queue, PersistedQueue, QueueState, Sha256,
};

const APPDATA_ROOT: &[u8] = b"/home/.appdata";
const APP_DIR: &[u8] = b"/home/.appdata/getflow";
const DOWNLOADS_DIR: &[u8] = b"/home/.appdata/getflow/downloads";
const QUEUE_PATH: &[u8] = b"/home/.appdata/getflow/queue.gfq";
const QUEUE_TMP: &[u8] = b"/home/.appdata/getflow/queue.tmp";
const MAX_QUEUE_BYTES: usize = 256 * 1024;
const MAX_HASH_BYTES: u64 = 16 * 1024 * 1024;

fn ensure_dir(path: &[u8]) -> bool {
    matches!(syscall::mkdir(path), Ok(()) | Err(Errno::EEXIST))
}

pub fn ensure_downloads_dir() -> bool {
    let _ = ensure_dir(APPDATA_ROOT);
    let _ = ensure_dir(APP_DIR);
    ensure_dir(DOWNLOADS_DIR)
}

pub fn load_queue() -> Option<PersistedQueue> {
    let fd = syscall::open(QUEUE_PATH, O_RDONLY).ok()?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len().saturating_add(n) > MAX_QUEUE_BYTES {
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
    deserialize_queue(&text)
}

pub fn save_queue(state: &QueueState) -> Result<usize, &'static str> {
    let _ = ensure_dir(APPDATA_ROOT);
    if !ensure_dir(APP_DIR) {
        return Err("could not create /home/.appdata/getflow");
    }
    let data = serialize_queue(state);
    let bytes = data.as_bytes();

    if let Ok(fd) = syscall::open(QUEUE_TMP, O_CREAT | O_WRONLY | O_TRUNC) {
        let w = io::write_all(fd, bytes);
        let c = syscall::close(fd);
        if w.is_ok() && c.is_ok() && syscall::rename(QUEUE_TMP, QUEUE_PATH).is_ok() {
            return Ok(bytes.len());
        }
        let _ = syscall::unlink(QUEUE_TMP);
    }

    let fd = syscall::open(QUEUE_PATH, O_CREAT | O_WRONLY | O_TRUNC)
        .map_err(|_| "failed to open queue.gfq")?;
    let w = io::write_all(fd, bytes);
    let c = syscall::close(fd);
    w.and(c).map_err(|_| "failed to write queue.gfq")?;
    Ok(bytes.len())
}

/// Streams a local file from FreeModOS storage and computes its real SHA-256 hex digest.
/// Returns `None` cleanly if the file does not exist or cannot be read.
pub fn hash_local_file(path: &str) -> Option<(u64, String)> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut buf = [0u8; 4096];
    loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                hasher.update(&buf[..n]);
                total = total.saturating_add(n as u64);
                if total >= MAX_HASH_BYTES {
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
    if total == 0 {
        return None;
    }
    Some((total, hasher.finalize_hex()))
}
