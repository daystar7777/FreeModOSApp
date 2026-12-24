//! Safe FreeModOS VFS storage, `/home` image browser, and `/home/.appdata/snapnote` persistence.
//! Never panics on missing directories, permissions, or malformed files.

#![cfg(target_os = "none")]

use alloc::{format, string::String, vec::Vec};
use abi::{DirEntryEx, Errno, FileStat, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::syscall;

use crate::engine::{
    decode_image_auto, encode_bmp, encode_ppm, CanvasImage, FileEntry,
};

pub const APPDATA_ROOT: &str = "/home/.appdata";
pub const APPDATA_DIR: &str = "/home/.appdata/snapnote";
pub const STATE_PATH: &str = "/home/.appdata/snapnote/state.snote";

const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_STATE_BYTES: usize = 128 * 1024;
const READ_CHUNK: usize = 4096;
const WRITE_CHUNK: usize = 64 * 1024;

pub fn ensure_appdata_dir() {
    let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
    let _ = syscall::mkdir(APPDATA_DIR.as_bytes());
}

pub fn read_file_bounded(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut st = FileStat::EMPTY;
    if syscall::fstat(fd, &mut st).is_ok() {
        if st.is_dir != 0 || st.size as usize > max_bytes {
            let _ = syscall::close(fd);
            return None;
        }
    }
    let mut out = Vec::new();
    let mut chunk = [0u8; READ_CHUNK];
    loop {
        match syscall::read(fd, &mut chunk) {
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
                out.extend_from_slice(&chunk[..n]);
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
    let mut offset = 0usize;
    let res = loop {
        if offset >= data.len() {
            break Ok(());
        }
        let end = (offset + WRITE_CHUNK).min(data.len());
        let slice = &data[offset..end];
        let written = match syscall::write_file_bulk(fd, slice) {
            Ok(n) => n,
            Err(_) => {
                let small_end = (offset + READ_CHUNK).min(data.len());
                match syscall::write(fd, &data[offset..small_end]) {
                    Ok(n) => n,
                    Err(e) => break Err(e),
                }
            }
        };
        if written == 0 {
            break Err(Errno::EIO);
        }
        offset += written;
    };
    let _ = syscall::close(fd);
    res
}

pub fn list_image_files(dir: &str) -> Vec<FileEntry> {
    let mut entries = Vec::new();
    let Ok(fd) = syscall::open(dir.as_bytes(), O_RDONLY | O_DIRECTORY) else {
        return entries;
    };
    let mut ent = DirEntryEx::EMPTY;
    for _ in 0..256 {
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                if ent.is_dir != 0 {
                    continue;
                }
                let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                    continue;
                };
                let lower = name.to_ascii_lowercase();
                let is_bmp = lower.ends_with(".bmp");
                let is_ppm = lower.ends_with(".ppm");
                if !is_bmp && !is_ppm {
                    continue;
                }
                let full_path = if dir.ends_with('/') {
                    format!("{dir}{name}")
                } else {
                    format!("{dir}/{name}")
                };
                entries.push(FileEntry {
                    name: String::from(name),
                    path: full_path,
                    size: ent.size,
                    is_ppm,
                });
                if entries.len() >= 64 {
                    break;
                }
            }
            Ok(false) | Err(_) => break,
        }
    }
    let _ = syscall::close(fd);
    entries.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    entries
}

pub fn load_session_text() -> Option<String> {
    let bytes = read_file_bounded(STATE_PATH, MAX_STATE_BYTES)?;
    String::from_utf8(bytes).ok()
}

pub fn save_session_text(text: &str) -> bool {
    ensure_appdata_dir();
    write_file_all(STATE_PATH, text.as_bytes()).is_ok()
}

pub fn save_canvas_image(path: &str, img: &CanvasImage, as_ppm: bool) -> Result<usize, &'static str> {
    let bytes = if as_ppm {
        encode_ppm(img).ok_or("PPM encode failed")?
    } else {
        encode_bmp(img).ok_or("BMP encode failed")?
    };
    let len = bytes.len();
    write_file_all(path, &bytes).map_err(|_| "Disk write failed")?;
    Ok(len)
}

pub fn load_canvas_image(path: &str) -> Result<CanvasImage, &'static str> {
    let bytes = read_file_bounded(path, MAX_IMAGE_BYTES).ok_or("Unable to read image file")?;
    decode_image_auto(&bytes).ok_or("Unsupported or corrupt BMP/PPM")
}
