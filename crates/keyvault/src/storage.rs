//! Safe persistent encrypted vault storage & kernel CSPRNG access on FreeModOS.
//! Vault path: `/home/.appdata/keyvault/vault.kvlt` (`KVLT0001` authenticated binary format).
//! Never panics on missing directories, corrupted files, or syscall failures.

use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use userlib::{io, syscall};

use crate::crypto::{sha256, MAX_VAULT_PLAINTEXT};

const APPDATA_ROOT: &[u8] = b"/home/.appdata";
const APP_DIR: &[u8] = b"/home/.appdata/keyvault";
const VAULT_PATH: &[u8] = b"/home/.appdata/keyvault/vault.kvlt";
pub const BACKUP_EXPORT_PATH: &str = "/home/keyvault_backup.kvlt";
pub const AUDIT_EXPORT_PATH: &str = "/home/keyvault_audit.txt";
const MAX_FILE_BYTES: usize = MAX_VAULT_PLAINTEXT + 1024;

static FALLBACK_COUNTER: AtomicU64 = AtomicU64::new(1);

fn ensure_dirs() {
    for dir in [APPDATA_ROOT, APP_DIR] {
        match syscall::mkdir(dir) {
            Ok(()) | Err(Errno::EEXIST) => {}
            Err(_) => {}
        }
    }
}

/// Obtain 32 bytes of entropy from the FreeModOS kernel CSPRNG (`syscall::getrandom32`).
/// Falls back cleanly to hashed timer/counter mixing only if the syscall fails (never panics).
pub fn os_random_32() -> [u8; 32] {
    if let Ok(bytes) = syscall::getrandom32() {
        return bytes;
    }
    let ns = syscall::clock_ns();
    let ticks = syscall::ticks();
    let seq = FALLBACK_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut seed = [0u8; 32];
    seed[0..8].copy_from_slice(&ns.to_le_bytes());
    seed[8..16].copy_from_slice(&ticks.to_le_bytes());
    seed[16..24].copy_from_slice(&seq.to_le_bytes());
    seed[24..32].copy_from_slice(b"KVLTSEED");
    sha256(&seed)
}

pub fn load_vault_blob() -> Option<Vec<u8>> {
    let fd = syscall::open(VAULT_PATH, O_RDONLY).ok()?;
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if data.len().saturating_add(n) > MAX_FILE_BYTES {
                    let _ = syscall::close(fd);
                    return None;
                }
                data.extend_from_slice(&buf[..n]);
            }
            Err(_) => {
                let _ = syscall::close(fd);
                return None;
            }
        }
    }
    let _ = syscall::close(fd);
    if data.is_empty() {
        None
    } else {
        Some(data)
    }
}

pub fn save_vault_blob(data: &[u8]) -> bool {
    ensure_dirs();
    let Ok(fd) = syscall::open(VAULT_PATH, O_CREAT | O_WRONLY | O_TRUNC) else {
        return false;
    };
    let written = io::write_all(fd, data).is_ok();
    let closed = syscall::close(fd).is_ok();
    written && closed
}

pub fn write_export_file(path: &str, data: &[u8]) -> bool {
    let Ok(fd) = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC) else {
        return false;
    };
    let written = io::write_all(fd, data).is_ok();
    let closed = syscall::close(fd).is_ok();
    written && closed
}
