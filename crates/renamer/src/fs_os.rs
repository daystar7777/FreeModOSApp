//! FreeModOS VFS adapter using `userlib::syscall`. Never panics on missing directories or errors.

use crate::{
    engine::{
        default_sample_files, execute_two_phase_rename, is_protected_entry, join_path, sort_items,
        FileItem, FileSystemOps, APPDATA_DIR, SAMPLES_DIR, STATE_PATH,
    },
    state::RenamerBackend,
};
use abi::{DirEntryEx, Errno, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use alloc::{format, string::String, vec::Vec};
use userlib::{io, syscall};

pub fn ensure_dir(path: &str) -> bool {
    match syscall::mkdir(path.as_bytes()) {
        Ok(()) | Err(Errno::EEXIST) => true,
        Err(_) => false,
    }
}

pub fn ensure_appdata_dirs() -> bool {
    let _ = ensure_dir("/home/.appdata");
    let ok_app = ensure_dir(APPDATA_DIR);
    let ok_samples = ensure_dir(SAMPLES_DIR);
    ok_app && ok_samples
}

fn write_file_bytes(path: &str, data: &[u8]) -> Result<(), Errno> {
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
    let res = io::write_all(fd, data);
    let _ = syscall::close(fd);
    res
}

pub fn read_file_text(path: &str, max_bytes: usize) -> Option<String> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut out = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        match syscall::read(fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(max_bytes.saturating_sub(out.len()));
                out.extend_from_slice(&chunk[..take]);
                if out.len() >= max_bytes {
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
    String::from_utf8(out).ok()
}

pub fn save_state_text(data: &str) -> bool {
    let _ = ensure_dir("/home/.appdata");
    let _ = ensure_dir(APPDATA_DIR);
    write_file_bytes(STATE_PATH, data.as_bytes()).is_ok()
}

pub fn load_state_text() -> Option<String> {
    read_file_text(STATE_PATH, 32 * 1024)
}

pub fn list_directory(dir: &str, ascending: bool) -> Result<Vec<FileItem>, String> {
    let fd = syscall::open(dir.as_bytes(), O_RDONLY | O_DIRECTORY)
        .map_err(|e| format!("Cannot open {dir} ({})", io::errno_name(e)))?;
    let mut items = Vec::new();
    let mut ent = DirEntryEx::EMPTY;
    let mut guard = 0usize;
    while guard < 1024 {
        guard += 1;
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                    continue;
                };
                if name.is_empty() || name == "." || name == ".." || name.starts_with(".__ren_") {
                    continue;
                }
                let is_dir = ent.is_dir != 0;
                let protected = is_protected_entry(dir, name);
                items.push(FileItem {
                    name: String::from(name),
                    is_dir,
                    size: ent.size,
                    selected: !is_dir && !protected,
                    protected,
                });
            }
            Ok(false) => break,
            Err(_) => break,
        }
    }
    let _ = syscall::close(fd);
    sort_items(&mut items, ascending);
    Ok(items)
}

/// Seeds `/home/.appdata/renamer/samples` with realistic demo files if empty (or resets when `reset == true`).
pub fn seed_samples(reset: bool) -> bool {
    if !ensure_appdata_dirs() {
        return false;
    }
    let existing = list_directory(SAMPLES_DIR, true).unwrap_or_default();
    if reset {
        for item in &existing {
            if !item.is_dir {
                let p = join_path(SAMPLES_DIR, &item.name);
                let _ = syscall::unlink(p.as_bytes());
            }
        }
    } else if !existing.is_empty() {
        return true;
    }
    let mut created = 0usize;
    for (name, data) in default_sample_files() {
        let p = join_path(SAMPLES_DIR, name);
        if write_file_bytes(&p, data).is_ok() {
            created += 1;
        }
    }
    created > 0
}

pub struct OsFs;

impl FileSystemOps for OsFs {
    fn rename(&mut self, old_path: &str, new_path: &str) -> Result<(), String> {
        syscall::rename(old_path.as_bytes(), new_path.as_bytes())
            .map_err(|e| String::from(io::errno_name(e)))
    }
}

pub struct OsBackend;

impl RenamerBackend for OsBackend {
    fn list_dir(&mut self, dir: &str, ascending: bool) -> Result<Vec<FileItem>, String> {
        list_directory(dir, ascending)
    }

    fn seed_samples(&mut self, reset: bool) -> bool {
        seed_samples(reset)
    }

    fn rename_batch(
        &mut self,
        dir: &str,
        ops: &[(String, String)],
        nonce: u64,
    ) -> Result<usize, String> {
        let mut fs = OsFs;
        execute_two_phase_rename(&mut fs, dir, ops, nonce)
    }
}
