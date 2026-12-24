//! Safe, non-panicking persistence under `/home/.appdata/netprobe/state.cfg`.

use alloc::string::String;
use alloc::vec::Vec;

use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::{io, syscall};

const APPDATA_ROOT: &[u8] = b"/home/.appdata";
const APP_DIR: &[u8] = b"/home/.appdata/netprobe";
const CFG_PATH: &[u8] = b"/home/.appdata/netprobe/state.cfg";
const CFG_TMP: &[u8] = b"/home/.appdata/netprobe/state.tmp";
const MAX_LOAD_BYTES: usize = 64 * 1024;

fn ensure_dir(path: &[u8]) -> bool {
    matches!(syscall::mkdir(path), Ok(()) | Err(Errno::EEXIST))
}

pub fn load_config() -> Option<String> {
    let fd = syscall::open(CFG_PATH, O_RDONLY).ok()?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 2048];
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
    let text = String::from_utf8_lossy(&raw).into_owned();
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

pub fn save_config(content: &str) -> Result<usize, &'static str> {
    let _ = ensure_dir(APPDATA_ROOT);
    if !ensure_dir(APP_DIR) {
        return Err("could not create /home/.appdata/netprobe");
    }
    let bytes = content.as_bytes();

    if let Ok(fd) = syscall::open(CFG_TMP, O_CREAT | O_WRONLY | O_TRUNC) {
        let w = io::write_all(fd, bytes);
        let c = syscall::close(fd);
        if w.is_ok() && c.is_ok() && syscall::rename(CFG_TMP, CFG_PATH).is_ok() {
            return Ok(bytes.len());
        }
        let _ = syscall::unlink(CFG_TMP);
    }

    let fd = syscall::open(CFG_PATH, O_CREAT | O_WRONLY | O_TRUNC)
        .map_err(|_| "failed to open state.cfg")?;
    let w = io::write_all(fd, bytes);
    let c = syscall::close(fd);
    w.and(c).map_err(|_| "failed to write state.cfg")?;
    Ok(bytes.len())
}
