//! Shared filesystem abstraction for FreeModOS Studio apps (`NativeFs` on bare-metal
//! `target_os = "none"`, `MemoryFs` in host unit tests).

use alloc::{format, string::String, vec::Vec};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskFile {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

pub fn parent_dir(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    let idx = trimmed.rfind('/')?;
    if idx == 0 {
        Some(String::from("/"))
    } else {
        Some(String::from(&trimmed[..idx]))
    }
}

pub trait FsBackend {
    fn list_dir(&self, path: &str) -> Result<Vec<DiskFile>, String>;
    fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, String>;
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String>;
    fn mkdir(&mut self, path: &str) -> Result<(), String>;

    fn ensure_dir_tree(&mut self, dir: &str) -> Result<(), String> {
        let mut cur = String::new();
        for seg in dir.split('/').filter(|s| !s.is_empty()) {
            cur.push('/');
            cur.push_str(seg);
            let _ = self.mkdir(&cur);
        }
        Ok(())
    }
}

#[cfg(target_os = "none")]
pub struct NativeFs;

#[cfg(target_os = "none")]
impl NativeFs {
    pub const fn new() -> Self {
        Self
    }

    fn map_err(op: &str, err: abi::Errno) -> String {
        use abi::Errno;
        let detail = match err {
            Errno::ENOENT => "Not found",
            Errno::EEXIST => "Already exists",
            Errno::EACCES | Errno::EPERM => "Permission denied",
            Errno::ENOTDIR => "Not a directory",
            Errno::EISDIR => "Is a directory",
            Errno::ENOSPC => "No space left",
            Errno::EROFS => "Read-only volume",
            _ => userlib::errno_name(err),
        };
        format!("{op}: {detail}")
    }
}

#[cfg(target_os = "none")]
impl FsBackend for NativeFs {
    fn list_dir(&self, path: &str) -> Result<Vec<DiskFile>, String> {
        use abi::{DirEntryEx, O_DIRECTORY, O_RDONLY};
        use userlib::syscall;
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
                        out.push(DiskFile {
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
        Ok(out)
    }

    fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        use abi::O_RDONLY;
        use userlib::syscall;
        let fd = syscall::open(path.as_bytes(), O_RDONLY).map_err(|e| Self::map_err("open", e))?;
        let mut out = Vec::new();
        let mut buf = alloc::vec![0u8; 4096];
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
        use abi::{O_CREAT, O_TRUNC, O_WRONLY};
        use userlib::{io, syscall};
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
        use abi::Errno;
        use userlib::syscall;
        match syscall::mkdir(path.as_bytes()) {
            Ok(()) | Err(Errno::EEXIST) => Ok(()),
            Err(e) => Err(Self::map_err("mkdir", e)),
        }
    }
}

#[cfg(not(target_os = "none"))]
#[derive(Debug, Default, Clone)]
pub struct MemoryFs {
    pub dirs: Vec<String>,
    pub files: Vec<(String, Vec<u8>)>,
}

#[cfg(not(target_os = "none"))]
impl MemoryFs {
    pub fn new() -> Self {
        let mut fs = Self::default();
        fs.dirs.push(String::from("/home"));
        fs
    }

    pub fn insert_file(&mut self, path: &str, bytes: &[u8]) {
        if let Some(parent) = parent_dir(path) {
            let _ = self.ensure_dir_tree(&parent);
        }
        if let Some(slot) = self.files.iter_mut().find(|(p, _)| p == path) {
            slot.1 = bytes.to_vec();
        } else {
            self.files.push((String::from(path), bytes.to_vec()));
        }
    }
}

#[cfg(not(target_os = "none"))]
impl FsBackend for MemoryFs {
    fn list_dir(&self, path: &str) -> Result<Vec<DiskFile>, String> {
        let norm = path.trim_end_matches('/');
        let norm = if norm.is_empty() { "/" } else { norm };
        if !self.dirs.iter().any(|d| d == norm) {
            return Err(format!("Directory not found: {norm}"));
        }
        let prefix = if norm == "/" {
            String::from("/")
        } else {
            format!("{norm}/")
        };
        let mut out = Vec::new();
        for d in &self.dirs {
            if let Some(rest) = d.strip_prefix(&prefix) {
                if !rest.is_empty() && !rest.contains('/') {
                    out.push(DiskFile {
                        name: String::from(rest),
                        is_dir: true,
                        size: 0,
                    });
                }
            }
        }
        for (p, data) in &self.files {
            if let Some(rest) = p.strip_prefix(&prefix) {
                if !rest.is_empty() && !rest.contains('/') {
                    out.push(DiskFile {
                        name: String::from(rest),
                        is_dir: false,
                        size: data.len() as u64,
                    });
                }
            }
        }
        Ok(out)
    }

    fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        self.files
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, data)| data[..data.len().min(max_bytes)].to_vec())
            .ok_or_else(|| format!("File not found: {path}"))
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        if let Some(parent) = parent_dir(path) {
            let _ = self.ensure_dir_tree(&parent);
        }
        if let Some(slot) = self.files.iter_mut().find(|(p, _)| p == path) {
            slot.1 = data.to_vec();
        } else {
            self.files.push((String::from(path), data.to_vec()));
        }
        Ok(())
    }

    fn mkdir(&mut self, path: &str) -> Result<(), String> {
        let norm = path.trim_end_matches('/');
        if !self.dirs.iter().any(|d| d == norm) {
            self.dirs.push(String::from(norm));
        }
        Ok(())
    }
}
