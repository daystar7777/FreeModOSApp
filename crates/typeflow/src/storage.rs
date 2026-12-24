//! Safe, panic-free persistence under `/home/.appdata/typeflow/` using `userlib::syscall`.

#![cfg(target_os = "none")]

use alloc::string::String;
use alloc::vec::Vec;
use userlib::syscall;

const APPDATA_ROOT: &str = "/home/.appdata";
const APP_DIR: &str = "/home/.appdata/typeflow";
const STATS_PATH: &str = "/home/.appdata/typeflow/stats.txt";
const DRILLS_PATH: &str = "/home/.appdata/typeflow/custom_drills.txt";
const MAX_READ_BYTES: usize = 64 * 1024;

fn ensure_app_dir() {
    let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
    let _ = syscall::mkdir(APP_DIR.as_bytes());
}

fn read_text_file(path: &str) -> Option<String> {
    let fd = syscall::open(path.as_bytes(), abi::O_RDONLY).ok()?;
    let mut bytes = Vec::new();
    let mut buf = [0u8; 1024];
    loop {
        if bytes.len() >= MAX_READ_BYTES {
            break;
        }
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_READ_BYTES.saturating_sub(bytes.len()));
                bytes.extend_from_slice(&buf[..take]);
            }
            Err(_) => {
                let _ = syscall::close(fd);
                return None;
            }
        }
    }
    let _ = syscall::close(fd);
    String::from_utf8(bytes).ok()
}

fn write_text_file(path: &str, contents: &str) -> bool {
    ensure_app_dir();
    let Ok(fd) = syscall::open(
        path.as_bytes(),
        abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC,
    ) else {
        return false;
    };
    let ok = userlib::io::write_all(fd, contents.as_bytes()).is_ok();
    let _ = syscall::close(fd);
    ok
}

pub fn load_stats() -> Option<String> {
    read_text_file(STATS_PATH)
}

pub fn save_stats(contents: &str) -> bool {
    write_text_file(STATS_PATH, contents)
}

pub fn load_custom_drills() -> Option<String> {
    read_text_file(DRILLS_PATH)
}

pub fn save_custom_drills(contents: &str) -> bool {
    write_text_file(DRILLS_PATH, contents)
}
