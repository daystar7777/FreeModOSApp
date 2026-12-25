//! Bare-metal FreeModOS `NativeFs` backend implementing `FsBackend` via `userlib::syscall`.
//! Stack-safe: avoids large stack buffers so RuleBox stays comfortably inside the 64 KiB user stack.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use abi::{DirEntryEx, Errno, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use userlib::{errno_name, io, syscall};

use crate::model::{parent_dir, DiskEntry, FsBackend};

pub struct NativeFs;

impl NativeFs {
    pub const fn new() -> Self {
        Self
    }

    fn map_err(op: &str, err: Errno) -> String {
        let detail = match err {
            Errno::ENOENT => "Not found",
            Errno::EEXIST => "Already exists",
            Errno::EACCES | Errno::EPERM => "Permission denied",
            Errno::ENOTDIR => "Not a directory",
            Errno::EISDIR => "Is a directory",
            Errno::ENOSPC => "No space left",
            Errno::EROFS => "Read-only volume",
            Errno::EBUSY => "File in use",
            _ => errno_name(err),
        };
        format!("{op}: {detail}")
    }
}

impl FsBackend for NativeFs {
    fn list_dir(&self, path: &str) -> Result<Vec<DiskEntry>, String> {
        let fd = syscall::open(path.as_bytes(), O_RDONLY | O_DIRECTORY)
            .map_err(|e| Self::map_err("opendir", e))?;
        let mut out = Vec::new();
        let mut ent = DirEntryEx::EMPTY;
        for _ in 0..1024 {
            match syscall::readdir_ex(fd, &mut ent) {
                Ok(true) => {
                    let nb = ent.name_bytes();
                    if nb.is_empty() || nb == b"." || nb == b".." {
                        continue;
                    }
                    if let Ok(name) = core::str::from_utf8(nb) {
                        out.push(DiskEntry {
                            name: String::from(name),
                            is_dir: ent.is_dir != 0,
                            size: ent.size,
                        });
                    }
                }
                Ok(false) | Err(_) => break,
            }
        }
        let _ = syscall::close(fd);
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn exists(&self, path: &str) -> bool {
        if let Ok(fd) = syscall::open(path.as_bytes(), O_RDONLY) {
            let _ = syscall::close(fd);
            return true;
        }
        if let Ok(fd) = syscall::open(path.as_bytes(), O_RDONLY | O_DIRECTORY) {
            let _ = syscall::close(fd);
            return true;
        }
        false
    }

    fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        let fd = syscall::open(path.as_bytes(), O_RDONLY)
            .map_err(|e| Self::map_err("open", e))?;
        let mut out = Vec::new();
        let mut buf = vec![0u8; 4096];
        let mut err_out = None;
        while out.len() < max_bytes {
            let want = (max_bytes - out.len()).min(buf.len());
            match syscall::read(fd, &mut buf[..want]) {
                Ok(0) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
                Err(e) => {
                    err_out = Some(e);
                    break;
                }
            }
        }
        let _ = syscall::close(fd);
        if let Some(e) = err_out {
            return Err(Self::map_err("read", e));
        }
        Ok(out)
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        if let Some(parent) = parent_dir(path) {
            let _ = self.ensure_dir_tree(&parent);
        }
        let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)
            .map_err(|e| Self::map_err("create", e))?;
        let w = io::write_all(fd, data).map_err(|e| Self::map_err("write", e));
        let c = syscall::close(fd).map_err(|e| Self::map_err("close", e));
        w?;
        c
    }

    fn mkdir(&mut self, path: &str) -> Result<(), String> {
        match syscall::mkdir(path.as_bytes()) {
            Ok(()) | Err(Errno::EEXIST) => Ok(()),
            Err(e) => Err(Self::map_err("mkdir", e)),
        }
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        if let Some(parent) = parent_dir(to) {
            let _ = self.ensure_dir_tree(&parent);
        }
        syscall::rename(from.as_bytes(), to.as_bytes())
            .map_err(|e| Self::map_err("rename", e))
    }

    fn unlink(&mut self, path: &str) -> Result<(), String> {
        syscall::unlink(path.as_bytes()).map_err(|e| Self::map_err("unlink", e))
    }
}
