//! Host `std` environment (`StdEnv` / `StdDisk`) with zero external crate dependencies.
//!
//! Uses `std::fs::File::try_lock` (Rust 1.89+) for non-blocking exclusive locks, `sync_all`
//! for durability barriers, `FileExt::{read_at, write_all_at}` on Unix, and `/dev/urandom`
//! for fail-closed entropy.

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::fs::FileExt;
#[cfg(windows)]
use std::os::windows::fs::FileExt;

use crate::env::{Alignment, ClockSample, Disk, Env, VolumeInfo};
use crate::error::IoError;

fn map_io_err(e: &io::Error) -> IoError {
    match e.kind() {
        ErrorKind::NotFound => IoError::NotFound,
        ErrorKind::PermissionDenied => IoError::ReadOnly,
        ErrorKind::WouldBlock => IoError::Busy,
        ErrorKind::OutOfMemory => IoError::NoMem,
        _ => match e.raw_os_error() {
            Some(28) => IoError::NoSpace,  // ENOSPC
            Some(30) => IoError::ReadOnly, // EROFS
            Some(11 | 16 | 35) => IoError::Busy, // EAGAIN/EBUSY/EWOULDBLOCK
            Some(12) => IoError::NoMem,    // ENOMEM
            Some(14) => IoError::Fault,    // EFAULT
            Some(5) => IoError::Io,        // EIO
            Some(code) => IoError::Other(code),
            None => IoError::Io,
        },
    }
}

/// Host filesystem handle for one `.FM0` / `.FM1` file.
pub struct StdDisk {
    file: File,
}

impl Disk for StdDisk {
    fn len(&self) -> Result<u64, IoError> {
        self.file.metadata().map(|m| m.len()).map_err(|e| map_io_err(&e))
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        #[cfg(unix)]
        {
            self.file.read_at(buf, offset).map_err(|e| map_io_err(&e))
        }
        #[cfg(windows)]
        {
            self.file.seek_read(buf, offset).map_err(|e| map_io_err(&e))
        }
    }

    fn write_at(&mut self, offset: u64, buf: &[u8]) -> Result<(), IoError> {
        #[cfg(unix)]
        {
            self.file.write_all_at(buf, offset).map_err(|e| map_io_err(&e))
        }
        #[cfg(windows)]
        {
            let mut off = offset;
            let mut rem = buf;
            while !rem.is_empty() {
                let n = self.file.seek_write(rem, off).map_err(|e| map_io_err(&e))?;
                if n == 0 {
                    return Err(IoError::Io);
                }
                off += n as u64;
                rem = &rem[n..];
            }
            Ok(())
        }
    }

    fn flush(&mut self) -> Result<(), IoError> {
        self.file.sync_all().map_err(|e| map_io_err(&e))
    }
}

/// Host filesystem environment managing `<base>.FM0` and `<base>.FM1`.
#[derive(Clone, Debug)]
pub struct StdEnv {
    base: PathBuf,
    volume: VolumeInfo,
}

impl StdEnv {
    /// Creates an environment targeting `<base>.FM0` and `<base>.FM1`.
    pub fn new(base: impl AsRef<Path>) -> Self {
        Self {
            base: base.as_ref().to_path_buf(),
            volume: VolumeInfo {
                read_only: false,
                cluster_bytes: 4096,
                free_bytes: 1u64 << 40,
                alignment: Alignment::Unknown,
                flush_supported: true,
            },
        }
    }

    pub fn with_volume_info(mut self, volume: VolumeInfo) -> Self {
        self.volume = volume;
        self
    }

    pub fn file_path(&self, index: usize) -> PathBuf {
        let mut os = self.base.as_os_str().to_os_string();
        os.push(if index == 0 { ".FM0" } else { ".FM1" });
        PathBuf::from(os)
    }

    fn open_one(
        &self,
        index: usize,
        create: bool,
        read_only: bool,
    ) -> Result<Option<StdDisk>, IoError> {
        let path = self.file_path(index);
        if !create && !path.exists() {
            return Ok(None);
        }
        let mut opts = OpenOptions::new();
        opts.read(true);
        if !read_only {
            opts.write(true).create(create);
        }
        let file = opts.open(&path).map_err(|e| map_io_err(&e))?;
        let lock_res = if read_only {
            file.try_lock_shared()
        } else {
            file.try_lock()
        };
        if let Err(err) = lock_res {
            return Err(match err {
                std::fs::TryLockError::WouldBlock => IoError::Busy,
                std::fs::TryLockError::Error(io_err) => map_io_err(&io_err),
            });
        }
        Ok(Some(StdDisk { file }))
    }
}

impl Env for StdEnv {
    type Disk = StdDisk;

    fn open_pair(
        &self,
        create: bool,
        read_only: bool,
    ) -> Result<(Option<Self::Disk>, Option<Self::Disk>), IoError> {
        let d0 = self.open_one(0, create, read_only)?;
        let d1 = self.open_one(1, create, read_only)?;
        Ok((d0, d1))
    }

    fn volume_info(&self) -> Result<VolumeInfo, IoError> {
        Ok(self.volume)
    }

    fn fill_random(&self, dst: &mut [u8]) -> Result<(), IoError> {
        #[cfg(unix)]
        {
            let mut f = File::open("/dev/urandom").map_err(|e| map_io_err(&e))?;
            f.read_exact(dst).map_err(|e| map_io_err(&e))
        }
        #[cfg(not(unix))]
        {
            use std::collections::hash_map::RandomState;
            use std::hash::{BuildHasher, Hasher};
            for chunk in dst.chunks_mut(8) {
                let v = RandomState::new().build_hasher().finish().to_le_bytes();
                chunk.copy_from_slice(&v[..chunk.len()]);
            }
            Ok(())
        }
    }

    fn now(&self) -> ClockSample {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(dur) => ClockSample {
                unix_ms: dur.as_millis() as u64,
                trusted: true,
            },
            Err(_) => ClockSample {
                unix_ms: 0,
                trusted: false,
            },
        }
    }
}
