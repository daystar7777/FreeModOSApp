//! Safe FreeModOS filesystem persistence & export under `/home/.appdata/spritepad/`.

use alloc::vec;
use alloc::vec::Vec;
use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::{io, syscall};

pub const APP_DIR: &str = "/home/.appdata/spritepad";
pub const PROJECT_PATH: &str = "/home/.appdata/spritepad/project.spr";
pub const PNG_PATH: &str = "/home/.appdata/spritepad/spritesheet.png";
pub const BMP_PATH: &str = "/home/.appdata/spritepad/spritesheet.bmp";
pub const PPM_PATH: &str = "/home/.appdata/spritepad/spritesheet.ppm";

const MAX_READ_BYTES: usize = 256 * 1024;

pub fn ensure_app_dir() {
    let _ = syscall::mkdir(b"/home/.appdata");
    let _ = syscall::mkdir(APP_DIR.as_bytes());
}

pub fn write_bytes(path: &str, data: &[u8]) -> Result<usize, Errno> {
    ensure_app_dir();
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
    let res = io::write_all(fd, data);
    let _ = syscall::close(fd);
    res.map(|()| data.len())
}

pub fn read_bytes(path: &str) -> Option<Vec<u8>> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut out = Vec::new();
    let mut chunk = vec![0u8; 4096];
    loop {
        match syscall::read(fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if out.len().saturating_add(n) > MAX_READ_BYTES {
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
