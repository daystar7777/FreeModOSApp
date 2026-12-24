//! Safe FreeModOS VFS storage for WikiNote under `/home/.appdata/wikinote/`.
//! Never panics on missing directories, read-only mounts, or malformed files.

#![cfg(target_os = "none")]

use alloc::{format, string::String, vec::Vec};
use abi::{DirEntryEx, Errno, FileStat, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::syscall;

use crate::engine::{infer_note_title, slugify_title, Note, MAX_NOTE_BYTES};

pub const APPDATA_ROOT: &str = "/home/.appdata";
pub const VAULT_DIR: &str = "/home/.appdata/wikinote";
pub const CONFIG_PATH: &str = "/home/.appdata/wikinote/.wikinote.cfg";

const MAX_CONFIG_BYTES: usize = 16 * 1024;
const READ_CHUNK: usize = 4096;

pub fn ensure_vault_dir() {
    let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
    let _ = syscall::mkdir(VAULT_DIR.as_bytes());
}

pub fn note_path(slug: &str) -> String {
    let safe = slugify_title(slug);
    format!("{VAULT_DIR}/{safe}.md")
}

pub fn read_file_bounded(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut st = FileStat::EMPTY;
    if syscall::fstat(fd, &mut st).is_ok() {
        if st.is_dir != 0 || (st.size as usize) > max_bytes {
            let _ = syscall::close(fd);
            return None;
        }
    }
    let mut out = Vec::new();
    let mut buf = [0u8; READ_CHUNK];
    loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len().saturating_add(n) > max_bytes {
                    let _ = syscall::close(fd);
                    return None;
                }
                if out.try_reserve(n).is_err() {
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
    Some(out)
}

pub fn write_file_all(path: &str, data: &[u8]) -> Result<(), Errno> {
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
    let res = userlib::io::write_all(fd, data);
    let _ = syscall::close(fd);
    res
}

pub fn load_vault_notes() -> Vec<Note> {
    ensure_vault_dir();
    let mut notes = Vec::new();
    let Ok(fd) = syscall::open(VAULT_DIR.as_bytes(), O_RDONLY | O_DIRECTORY) else {
        return notes;
    };
    let mut ent = DirEntryEx::EMPTY;
    for _ in 0..128 {
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                if ent.is_dir != 0 {
                    continue;
                }
                let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                    continue;
                };
                if name.starts_with('.') {
                    continue;
                }
                let lower = name.to_ascii_lowercase();
                if !lower.ends_with(".md") {
                    continue;
                }
                let full_path = format!("{VAULT_DIR}/{name}");
                let Some(bytes) = read_file_bounded(&full_path, MAX_NOTE_BYTES) else {
                    continue;
                };
                let body = match String::from_utf8(bytes) {
                    Ok(s) => s,
                    Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
                };
                let stem = name
                    .strip_suffix(".md")
                    .or_else(|| name.strip_suffix(".MD"))
                    .unwrap_or(name);
                let slug = slugify_title(stem);
                if notes.iter().any(|n: &Note| n.slug == slug) {
                    continue;
                }
                let title = infer_note_title(name, &body);
                notes.push(Note {
                    slug,
                    title,
                    body,
                    pinned: false,
                    dirty: false,
                });
                if notes.len() >= 64 {
                    break;
                }
            }
            Ok(false) | Err(_) => break,
        }
    }
    let _ = syscall::close(fd);
    notes.sort_by(|a, b| a.slug.cmp(&b.slug));
    notes
}

pub fn save_note(note: &Note) -> bool {
    ensure_vault_dir();
    let path = note_path(&note.slug);
    write_file_all(&path, note.body.as_bytes()).is_ok()
}

pub fn seed_notes_to_disk(notes: &[Note]) -> usize {
    ensure_vault_dir();
    let mut written = 0usize;
    for note in notes {
        if save_note(note) {
            written += 1;
        }
    }
    written
}

pub fn rename_note_file(old_slug: &str, new_slug: &str) {
    let old_p = note_path(old_slug);
    let new_p = note_path(new_slug);
    if old_p != new_p {
        let _ = syscall::rename(old_p.as_bytes(), new_p.as_bytes());
    }
}

pub fn delete_note_file(slug: &str) {
    let path = note_path(slug);
    let _ = syscall::unlink(path.as_bytes());
}

pub fn load_config() -> Option<String> {
    let bytes = read_file_bounded(CONFIG_PATH, MAX_CONFIG_BYTES)?;
    String::from_utf8(bytes).ok()
}

pub fn save_config(cfg: &str) -> bool {
    ensure_vault_dir();
    write_file_all(CONFIG_PATH, cfg.as_bytes()).is_ok()
}
