//! Safe persistence under `/home/.appdata/modchat/` using `userlib::syscall`.
//! Missing directories/files or I/O errors are ignored cleanly; never panics.

use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use alloc::string::String;
use alloc::vec::Vec;
use userlib::{io, syscall};

use crate::engine::{
    deserialize_config, deserialize_history, serialize_config, serialize_history, AppState,
};

const APPDATA_ROOT: &[u8] = b"/home/.appdata";
const APP_DIR: &[u8] = b"/home/.appdata/modchat";
const CONFIG_PATH: &[u8] = b"/home/.appdata/modchat/config.txt";
const HISTORY_PATH: &[u8] = b"/home/.appdata/modchat/history.txt";

const MAX_CONFIG_BYTES: usize = 32 * 1024;
const MAX_HISTORY_BYTES: usize = 256 * 1024;

fn ensure_dir(path: &[u8]) -> bool {
    matches!(syscall::mkdir(path), Ok(()) | Err(Errno::EEXIST))
}

fn read_file_bounded(path: &[u8], max_bytes: usize) -> Option<String> {
    let fd = syscall::open(path, O_RDONLY).ok()?;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len().saturating_add(n) > max_bytes {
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
    String::from_utf8(out).ok()
}

fn write_file_safe(path: &[u8], data: &[u8]) -> bool {
    if !ensure_dir(APPDATA_ROOT) || !ensure_dir(APP_DIR) {
        return false;
    }
    let Ok(fd) = syscall::open(path, O_CREAT | O_WRONLY | O_TRUNC) else {
        return false;
    };
    let ok = io::write_all(fd, data).is_ok();
    let _ = syscall::close(fd);
    ok
}

pub fn load_all(state: &mut AppState) {
    let mut loaded_cfg = false;
    let mut loaded_hist = false;

    if let Some(raw) = read_file_bounded(CONFIG_PATH, MAX_CONFIG_BYTES) {
        loaded_cfg = deserialize_config(state, &raw);
    }
    if let Some(raw) = read_file_bounded(HISTORY_PATH, MAX_HISTORY_BYTES) {
        loaded_hist = deserialize_history(state, &raw);
    }
    if loaded_cfg || loaded_hist {
        state.push_trace(
            "DISK",
            alloc::format!(
                "Loaded /home/.appdata/modchat (cfg={}, history={})",
                loaded_cfg,
                loaded_hist
            ),
        );
    }
}

pub fn save_config(state: &AppState) -> bool {
    let raw = serialize_config(state);
    write_file_safe(CONFIG_PATH, raw.as_bytes())
}

pub fn save_history(state: &AppState) -> bool {
    let raw = serialize_history(state);
    write_file_safe(HISTORY_PATH, raw.as_bytes())
}

pub fn save_all(state: &mut AppState) -> bool {
    let ok_cfg = save_config(state);
    let ok_hist = save_history(state);
    if ok_cfg && ok_hist {
        state.push_trace(
            "DISK",
            String::from("Saved config & history to /home/.appdata/modchat"),
        );
        true
    } else {
        state.push_trace(
            "DISK",
            alloc::format!("Partial/failed save (cfg={ok_cfg}, hist={ok_hist})"),
        );
        false
    }
}
