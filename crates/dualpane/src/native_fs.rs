//! Native FreeModOS filesystem backend built on `userlib::syscall`.

use alloc::{format, string::String, vec::Vec};

use abi::{
    DirEntryEx, Errno, FatFileTimes, FileStat, TimedDirEntry, O_CREAT, O_DIRECTORY, O_RDONLY,
    O_TRUNC, O_WRONLY,
};
use userlib::{errno_name, io, syscall};

use crate::engine::{
    file_name, is_protected_path, is_subpath, join_path, normalize_path, CopyStats, FileEntry,
    FsBackend, FsError, MAX_COPY_DEPTH,
};

pub struct NativeFs;

impl NativeFs {
    pub const fn new() -> Self {
        Self
    }

    fn map_err(op: &str, err: Errno) -> FsError {
        let detail = match err {
            Errno::ENOENT => "Not found",
            Errno::EEXIST => "Already exists",
            Errno::EACCES | Errno::EPERM => "Permission denied",
            Errno::ENOTDIR => "Not a directory",
            Errno::EISDIR => "Is a directory",
            Errno::ENOTEMPTY => "Directory not empty",
            Errno::ENOSPC => "No space left",
            Errno::EROFS => "Read-only volume",
            Errno::EBUSY => "File in use",
            Errno::ENAMETOOLONG => "Path too long",
            _ => errno_name(err),
        };
        FsError::new(format!("{op}: {detail}"))
    }

    fn delete_recursive(&mut self, path: &str, depth: usize) -> Result<usize, FsError> {
        if depth > MAX_COPY_DEPTH {
            return Err(FsError::new("Directory nesting exceeds safety limit"));
        }
        let norm = normalize_path(path);
        if is_protected_path(&norm) {
            return Err(FsError::new("Protected system path"));
        }
        let st = self.stat(&norm)?;
        if !st.is_dir {
            syscall::unlink(norm.as_bytes()).map_err(|e| Self::map_err("unlink", e))?;
            return Ok(1);
        }
        let children = self.list_dir(&norm)?;
        let mut removed = 0usize;
        for child in children {
            let child_path = join_path(&norm, &child.name);
            removed += self.delete_recursive(&child_path, depth + 1)?;
        }
        syscall::unlink(norm.as_bytes()).map_err(|e| Self::map_err("rmdir", e))?;
        Ok(removed + 1)
    }

    fn copy_file_streaming(&mut self, src: &str, dst: &str) -> Result<u64, FsError> {
        let in_fd =
            syscall::open(src.as_bytes(), O_RDONLY).map_err(|e| Self::map_err("open src", e))?;
        let out_fd = match syscall::open(dst.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC) {
            Ok(fd) => fd,
            Err(e) => {
                let _ = syscall::close(in_fd);
                return Err(Self::map_err("create dst", e));
            }
        };

        let mut buf = [0u8; 4096];
        let mut copied = 0u64;
        let res = loop {
            match syscall::read(in_fd, &mut buf) {
                Ok(0) => break Ok(copied),
                Ok(n) => {
                    if let Err(e) = io::write_all(out_fd, &buf[..n]) {
                        break Err(Self::map_err("write", e));
                    }
                    copied = copied.saturating_add(n as u64);
                }
                Err(e) => break Err(Self::map_err("read", e)),
            }
        };

        let _ = syscall::close(in_fd);
        let close_out = syscall::close(out_fd);
        if res.is_ok() {
            if let Err(e) = close_out {
                return Err(Self::map_err("close dst", e));
            }
        }
        res
    }

    fn copy_recursive(&mut self, src: &str, dst: &str, depth: usize) -> Result<CopyStats, FsError> {
        if depth > MAX_COPY_DEPTH {
            return Err(FsError::new("Directory nesting exceeds copy depth limit"));
        }
        let src_n = normalize_path(src);
        let dst_n = normalize_path(dst);
        if src_n == dst_n {
            return Err(FsError::new("Source and destination are identical"));
        }
        if is_subpath(&dst_n, &src_n) {
            return Err(FsError::new("Cannot copy folder inside itself"));
        }
        let st = self.stat(&src_n)?;
        if !st.is_dir {
            let bytes = self.copy_file_streaming(&src_n, &dst_n)?;
            return Ok(CopyStats {
                files: 1,
                dirs: 0,
                bytes,
            });
        }
        match syscall::mkdir(dst_n.as_bytes()) {
            Ok(()) | Err(Errno::EEXIST) => {}
            Err(e) => return Err(Self::map_err("mkdir", e)),
        }
        let mut total = CopyStats {
            files: 0,
            dirs: 1,
            bytes: 0,
        };
        let children = self.list_dir(&src_n)?;
        for child in children {
            let c_src = join_path(&src_n, &child.name);
            let c_dst = join_path(&dst_n, &child.name);
            let sub = self.copy_recursive(&c_src, &c_dst, depth + 1)?;
            total.files += sub.files;
            total.dirs += sub.dirs;
            total.bytes = total.bytes.saturating_add(sub.bytes);
        }
        Ok(total)
    }
}

impl FsBackend for NativeFs {
    fn list_dir(&self, path: &str) -> Result<Vec<FileEntry>, FsError> {
        let norm = normalize_path(path);
        let fd = syscall::open(norm.as_bytes(), O_RDONLY | O_DIRECTORY)
            .map_err(|e| Self::map_err("opendir", e))?;
        let mut entries = Vec::new();
        let mut timed = TimedDirEntry {
            entry: DirEntryEx::EMPTY,
            times: FatFileTimes::default(),
        };
        let mut use_times = true;
        let mut err_out: Option<Errno> = None;

        for _ in 0..4096 {
            let step = if use_times {
                match syscall::readdir_times(fd, &mut timed) {
                    Err(Errno::ENOSYS) => {
                        use_times = false;
                        timed.times = FatFileTimes::default();
                        syscall::readdir_ex(fd, &mut timed.entry)
                    }
                    other => other,
                }
            } else {
                timed.times = FatFileTimes::default();
                syscall::readdir_ex(fd, &mut timed.entry)
            };

            match step {
                Ok(true) => {
                    let nb = timed.entry.name_bytes();
                    if nb.is_empty() || nb == b"." || nb == b".." {
                        continue;
                    }
                    if let Ok(name) = core::str::from_utf8(nb) {
                        entries.push(FileEntry {
                            name: String::from(name),
                            is_dir: timed.entry.is_dir != 0,
                            is_parent: false,
                            size: timed.entry.size,
                            attr: timed.entry.attr,
                            mod_date: timed.times.modified_date,
                            mod_time: timed.times.modified_time,
                        });
                    }
                }
                Ok(false) => break,
                Err(e) => {
                    err_out = Some(e);
                    break;
                }
            }
        }
        let _ = syscall::close(fd);
        if let Some(e) = err_out {
            if entries.is_empty() {
                return Err(Self::map_err("readdir", e));
            }
        }
        Ok(entries)
    }

    fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, FsError> {
        let norm = normalize_path(path);
        let fd = syscall::open(norm.as_bytes(), O_RDONLY).map_err(|e| Self::map_err("open", e))?;
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        let mut read_err = None;
        while out.len() < max_bytes {
            let want = (max_bytes - out.len()).min(buf.len());
            match syscall::read(fd, &mut buf[..want]) {
                Ok(0) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
                Err(e) => {
                    read_err = Some(e);
                    break;
                }
            }
        }
        let _ = syscall::close(fd);
        if let Some(e) = read_err {
            return Err(Self::map_err("read", e));
        }
        Ok(out)
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), FsError> {
        let norm = normalize_path(path);
        let fd = syscall::open(norm.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)
            .map_err(|e| Self::map_err("write open", e))?;
        let w = io::write_all(fd, data).map_err(|e| Self::map_err("write", e));
        let c = syscall::close(fd).map_err(|e| Self::map_err("close", e));
        w?;
        c
    }

    fn mkdir(&mut self, path: &str) -> Result<(), FsError> {
        let norm = normalize_path(path);
        syscall::mkdir(norm.as_bytes()).map_err(|e| Self::map_err("mkdir", e))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let src = normalize_path(from);
        let dst = normalize_path(to);
        if is_protected_path(&src) {
            return Err(FsError::new("Protected system path"));
        }
        if is_subpath(&dst, &src) {
            return Err(FsError::new("Cannot move folder into itself"));
        }
        syscall::rename(src.as_bytes(), dst.as_bytes()).map_err(|e| Self::map_err("rename", e))
    }

    fn delete_entry(&mut self, path: &str) -> Result<usize, FsError> {
        self.delete_recursive(path, 0)
    }

    fn copy_entry(&mut self, src: &str, dst: &str) -> Result<CopyStats, FsError> {
        self.copy_recursive(src, dst, 0)
    }

    fn stat(&self, path: &str) -> Result<FileEntry, FsError> {
        let norm = normalize_path(path);
        let fd = match syscall::open(norm.as_bytes(), O_RDONLY) {
            Ok(fd) => fd,
            Err(_) => syscall::open(norm.as_bytes(), O_RDONLY | O_DIRECTORY)
                .map_err(|e| Self::map_err("stat", e))?,
        };
        let mut st = FileStat::EMPTY;
        let res = syscall::fstat(fd, &mut st);
        let _ = syscall::close(fd);
        res.map_err(|e| Self::map_err("fstat", e))?;
        Ok(FileEntry {
            name: String::from(file_name(&norm)),
            is_dir: st.is_dir != 0,
            is_parent: false,
            size: st.size,
            attr: st.attr,
            mod_date: 0,
            mod_time: 0,
        })
    }

    fn free_space(&self, path: &str) -> Option<(u64, u64)> {
        let norm = normalize_path(path);
        let st = syscall::statfs(norm.as_bytes()).ok()?;
        if st.total_bytes == 0 {
            None
        } else {
            Some((st.free_bytes, st.total_bytes))
        }
    }
}
