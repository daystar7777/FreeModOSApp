//! FreeModOS VFS adapter using `userlib::syscall`.
//! All operations fail cleanly without panicking on missing directories or permissions.

use alloc::{format, string::String, vec::Vec};
use abi::{DirEntryEx, Errno, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::{io, syscall};

use crate::engine::{
    join_path, FileEntry, APPDATA_DIR, APPDATA_PARENT, MAX_FILE_BYTES, SAMPLES_DIR, STATE_PATH,
};
use crate::formats::PresetKind;

pub fn ensure_dir(path: &str) -> bool {
    match syscall::mkdir(path.as_bytes()) {
        Ok(()) | Err(Errno::EEXIST) => true,
        Err(_) => false,
    }
}

pub fn ensure_appdata_dirs() -> bool {
    let _ = ensure_dir(APPDATA_PARENT);
    let ok_app = ensure_dir(APPDATA_DIR);
    let ok_samples = ensure_dir(SAMPLES_DIR);
    ok_app && ok_samples
}

pub fn write_file_bytes(path: &str, data: &[u8]) -> Result<(), String> {
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)
        .map_err(|e| format!("Open failed ({})", io::errno_name(e)))?;
    let w = io::write_all(fd, data).map_err(|e| format!("Write failed ({})", io::errno_name(e)));
    let _ = syscall::close(fd);
    w
}

pub fn read_file_bytes(path: &str, max_bytes: usize) -> Result<(Vec<u8>, bool), String> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY)
        .map_err(|e| format!("Cannot open {path} ({})", io::errno_name(e)))?;
    let mut out = Vec::new();
    let mut chunk = [0u8; 2048];
    let mut truncated = false;
    loop {
        match syscall::read(fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let remaining = max_bytes.saturating_sub(out.len());
                if remaining == 0 {
                    truncated = true;
                    break;
                }
                let take = n.min(remaining);
                out.extend_from_slice(&chunk[..take]);
                if take < n {
                    truncated = true;
                    break;
                }
            }
            Err(e) => {
                let _ = syscall::close(fd);
                return Err(format!("Read error ({})", io::errno_name(e)));
            }
        }
    }
    let _ = syscall::close(fd);
    Ok((out, truncated))
}

pub fn load_state_text() -> Option<String> {
    let (bytes, _) = read_file_bytes(STATE_PATH, 16 * 1024).ok()?;
    String::from_utf8(bytes).ok()
}

pub fn save_state_text(text: &str) {
    let _ = ensure_dir(APPDATA_PARENT);
    let _ = ensure_dir(APPDATA_DIR);
    let _ = write_file_bytes(STATE_PATH, text.as_bytes());
}

pub fn list_directory(dir: &str) -> Result<Vec<FileEntry>, String> {
    let fd = syscall::open(dir.as_bytes(), O_RDONLY | O_DIRECTORY)
        .map_err(|e| format!("Cannot open {dir} ({})", io::errno_name(e)))?;
    let mut entries = Vec::new();
    let mut ent = DirEntryEx::EMPTY;
    for _ in 0..512 {
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                    continue;
                };
                if name.is_empty() || name == "." || name == ".." {
                    continue;
                }
                entries.push(FileEntry {
                    name: String::from(name),
                    is_dir: ent.is_dir != 0,
                    size: ent.size,
                });
            }
            Ok(false) | Err(_) => break,
        }
    }
    let _ = syscall::close(fd);
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    Ok(entries)
}

/// Seeds realistic sample binary files into `/home/.appdata/hexview/samples/` if not yet present.
pub fn seed_samples() -> bool {
    if !ensure_appdata_dirs() {
        return false;
    }
    let existing = list_directory(SAMPLES_DIR).unwrap_or_default();
    let mut ok_any = !existing.is_empty();
    for preset in PresetKind::ALL {
        let name = preset.filename();
        if existing.iter().any(|e| e.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        let path = join_path(SAMPLES_DIR, name);
        if write_file_bytes(&path, &preset.bytes()).is_ok() {
            ok_any = true;
        }
    }
    ok_any
}

pub fn load_binary_file(path: &str) -> Result<(Vec<u8>, bool), String> {
    read_file_bytes(path, MAX_FILE_BYTES)
}
