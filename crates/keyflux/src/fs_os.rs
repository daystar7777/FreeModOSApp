//! Safe FreeModOS VFS adapter for KeyFlux v1.0.0 (`/home/.appdata/keyflux`).
//! Stores `dump.kfdb` (CRC32C snapshot) and `appendonly.aof` (standard Redis RESP AOF).

#![cfg(target_os = "none")]
#![deny(clippy::float_arithmetic)]

use crate::cli::{CliStorage, APPDATA_DIR};
use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use alloc::{format, string::String, vec::Vec};
use userlib::{io, syscall};

const MAX_READ_BYTES: usize = 4 * 1024 * 1024;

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

pub fn write_file_bytes(path: &str, bytes: &[u8]) -> Result<usize, String> {
    let _ = ensure_appdata_dir();
    if let Some(slash) = path.rfind('/') {
        if slash > 1 {
            let _ = ensure_dir(&path[..slash]);
        }
    }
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

pub struct OsStorage;

impl CliStorage for OsStorage {
    fn read_file(&self, path: &str) -> Option<Vec<u8>> {
        read_file_bytes(path)
    }

    fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        write_file_bytes(path, bytes).map(|_| ())
    }
}
