//! Safe persistent storage under `/home/.appdata/cliptray/` using FreeModOS syscalls.
//! Missing directories/files and I/O errors are handled cleanly without panicking.

use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use alloc::vec::Vec;
use userlib::{io, syscall};

use crate::engine::{ClipTrayEngine, MAX_CLIP_BYTES, MAX_HISTORY_ITEMS};

const APPDATA_ROOT: &[u8] = b"/home/.appdata";
const APP_DIR: &[u8] = b"/home/.appdata/cliptray";
const HISTORY_PATH: &[u8] = b"/home/.appdata/cliptray/history.dat";
const MAX_FILE_BYTES: usize = MAX_HISTORY_ITEMS * 2048 + MAX_CLIP_BYTES;

fn ensure_dirs() {
    for dir in [APPDATA_ROOT, APP_DIR] {
        match syscall::mkdir(dir) {
            Ok(()) | Err(Errno::EEXIST) => {}
            Err(_) => {}
        }
    }
}

pub fn load_history() -> Option<ClipTrayEngine> {
    let fd = syscall::open(HISTORY_PATH, O_RDONLY).ok()?;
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
    ClipTrayEngine::deserialize(&data)
}

pub fn save_history(eng: &ClipTrayEngine) -> bool {
    ensure_dirs();
    let payload = eng.serialize();
    let Ok(fd) = syscall::open(HISTORY_PATH, O_CREAT | O_WRONLY | O_TRUNC) else {
        return false;
    };
    let written = io::write_all(fd, &payload).is_ok();
    let closed = syscall::close(fd).is_ok();
    written && closed
}
