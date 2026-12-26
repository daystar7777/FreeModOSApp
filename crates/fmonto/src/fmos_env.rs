//! FreeModOS bare-metal `fmonto::Env` & `fmonto::Disk` implementation.
//!
//! Uses only standard FreeModOS user-space syscalls (`SYS_FILE_LOCK`, `PROC_CTL_FILE_SYNC`,
//! `SYS_FILE_READ_AT`, `write_file_bulk`, `statfs`, `getrandom32`, `utc_sample`,
//! `PROC_CTL_MEM_STATS`, `mmap`/`munmap`). Compatible with both current and newer kernels
//! (`STATFS_NO_FLUSH` bit 12 safely defaults to 0 on kernels without the flag).
#![forbid(unsafe_op_in_unsafe_fn)]

use alloc::vec::Vec;

use fmonto::env::{Alignment, ClockSample, Disk, Env, MemStats, Slab, VolumeInfo, SLAB_BYTES};
use fmonto::error::IoError;
use userlib::{abi, syscall as sys};

/// Maximum single `SYS_FILE_READ_AT` chunk size (256 KiB per `shared/abi`).
const MAX_READ_AT_CHUNK: usize = 256 * 1024;
/// Windows FILETIME epoch (1601-01-01) to Unix epoch (1970-01-01) in 100 ns ticks.
const FILETIME_UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;
/// `SYS_STATFS` bit 12: backing volume has no durable hardware flush.
const STATFS_NO_FLUSH: u32 = 4096;

fn map_errno(e: abi::Errno) -> IoError {
    match e {
        abi::Errno::ENOSPC => IoError::NoSpace,
        abi::Errno::EROFS | abi::Errno::EACCES | abi::Errno::EPERM => IoError::ReadOnly,
        abi::Errno::EBUSY | abi::Errno::EAGAIN => IoError::Busy,
        abi::Errno::ENOMEM => IoError::NoMem,
        abi::Errno::EFAULT => IoError::Fault,
        abi::Errno::ENOENT => IoError::NotFound,
        abi::Errno::EIO => IoError::Io,
        other => IoError::Other(other as i32),
    }
}

/// Non-blocking exclusive byte-range lock on the entire file (`SYS_FILE_LOCK`).
fn try_lock_file(fd: u32) -> Result<(), IoError> {
    let rc = unsafe {
        sys::syscall4(
            abi::SYS_FILE_LOCK,
            u64::from(fd),
            0,
            u64::MAX,
            abi::FILE_LOCK_EXCLUSIVE,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(map_errno(
            abi::Errno::from_neg_isize(rc).unwrap_or(abi::Errno::EIO),
        ))
    }
}

/// Unconditional durability barrier (`PROC_CTL_FILE_SYNC`, op 47).
fn sync_file(fd: u32) -> Result<(), IoError> {
    sys::proc_ctl(abi::PROC_CTL_FILE_SYNC, u64::from(fd), 0, 0)
        .map(|_| ())
        .map_err(map_errno)
}

/// Read-at without advancing file cursor (`SYS_FILE_READ_AT`, `advance_cursor = 0`).
fn read_at_exact_chunk(fd: u32, offset: u64, dst: &mut [u8]) -> Result<usize, IoError> {
    let ptr = if dst.is_empty() {
        0
    } else {
        dst.as_mut_ptr() as u64
    };
    let rc = unsafe {
        sys::syscall5(
            abi::SYS_FILE_READ_AT,
            u64::from(fd),
            ptr,
            dst.len() as u64,
            offset,
            0,
        )
    };
    if rc >= 0 {
        Ok(rc as usize)
    } else {
        Err(map_errno(
            abi::Errno::from_neg_isize(rc).unwrap_or(abi::Errno::EIO),
        ))
    }
}

/// Single open `.FM0` or `.FM1` file descriptor on FreeModOS.
pub struct FmosDisk {
    fd: u32,
}

impl FmosDisk {
    fn open(path: &[u8], create: bool, read_only: bool) -> Result<Option<Self>, IoError> {
        let flags = if read_only {
            abi::O_RDONLY
        } else if create {
            abi::O_RDWR | abi::O_CREAT
        } else {
            abi::O_RDWR
        };
        let fd = match sys::open(path, flags) {
            Ok(fd) => fd,
            Err(abi::Errno::ENOENT) if !create => return Ok(None),
            Err(e) => return Err(map_errno(e)),
        };
        if let Err(e) = try_lock_file(fd) {
            let _ = sys::close(fd);
            return Err(e);
        }
        Ok(Some(Self { fd }))
    }
}

impl Drop for FmosDisk {
    fn drop(&mut self) {
        let _ = sys::close(self.fd);
    }
}

impl Disk for FmosDisk {
    fn len(&self) -> Result<u64, IoError> {
        // SAFETY: `abi::FileStat` is a `#[repr(C)]` plain-old-data syscall output struct.
        let mut st: abi::FileStat = unsafe { core::mem::zeroed() };
        sys::fstat(self.fd, &mut st).map_err(map_errno)?;
        Ok(st.size)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let mut total = 0usize;
        while total < buf.len() {
            let chunk = (buf.len() - total).min(MAX_READ_AT_CHUNK);
            let got = read_at_exact_chunk(
                self.fd,
                offset.saturating_add(total as u64),
                &mut buf[total..total + chunk],
            )?;
            total += got;
            if got == 0 || got < chunk {
                break;
            }
        }
        Ok(total)
    }

    fn write_at(&mut self, offset: u64, buf: &[u8]) -> Result<(), IoError> {
        if buf.is_empty() {
            return Ok(());
        }
        sys::seek(self.fd, offset as i64, 0).map_err(map_errno)?;
        let mut written = 0usize;
        while written < buf.len() {
            let n = sys::write_file_bulk(self.fd, &buf[written..]).map_err(map_errno)?;
            if n == 0 {
                return Err(IoError::Io);
            }
            written += n;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), IoError> {
        sync_file(self.fd)
    }
}

/// FreeModOS `fmonto::Env` managing `<base_path>.FM0` and `<base_path>.FM1`.
#[derive(Clone, Debug)]
pub struct FmosEnv {
    base_path: Vec<u8>,
    statfs_dir: Vec<u8>,
}

impl FmosEnv {
    pub fn new(base_path: &[u8]) -> Self {
        let dir = match base_path.iter().rposition(|&b| b == b'/') {
            Some(0) | None => b"/".to_vec(),
            Some(pos) => base_path[..pos].to_vec(),
        };
        Self {
            base_path: base_path.to_vec(),
            statfs_dir: dir,
        }
    }

    fn file_path(&self, idx: usize) -> Vec<u8> {
        let mut p = Vec::with_capacity(self.base_path.len() + 4);
        p.extend_from_slice(&self.base_path);
        p.extend_from_slice(if idx == 0 { b".FM0" } else { b".FM1" });
        p
    }
}

unsafe fn munmap_slab_256k(ptr: *mut u8, len: usize) {
    let _ = sys::munmap(ptr as u64, len as u64);
}

impl Env for FmosEnv {
    type Disk = FmosDisk;

    fn open_pair(
        &self,
        create: bool,
        read_only: bool,
    ) -> Result<(Option<Self::Disk>, Option<Self::Disk>), IoError> {
        let p0 = self.file_path(0);
        let p1 = self.file_path(1);
        let d0 = FmosDisk::open(&p0, create, read_only)?;
        let d1 = match FmosDisk::open(&p1, create, read_only) {
            Ok(d) => d,
            Err(e) => {
                drop(d0);
                return Err(e);
            }
        };
        Ok((d0, d1))
    }

    fn volume_info(&self) -> Result<VolumeInfo, IoError> {
        let st = sys::statfs(&self.statfs_dir).map_err(map_errno)?;
        Ok(VolumeInfo {
            read_only: (st.flags & (abi::STATFS_RO | abi::STATFS_DIRTY)) != 0,
            cluster_bytes: st.cluster_bytes.max(512),
            free_bytes: st.free_bytes,
            alignment: Alignment::Unknown,
            flush_supported: (st.flags & STATFS_NO_FLUSH) == 0,
        })
    }

    fn fill_random(&self, dst: &mut [u8]) -> Result<(), IoError> {
        let mut off = 0usize;
        while off < dst.len() {
            let chunk = sys::getrandom32().map_err(map_errno)?;
            let take = (dst.len() - off).min(chunk.len());
            dst[off..off + take].copy_from_slice(&chunk[..take]);
            off += take;
        }
        Ok(())
    }

    fn now(&self) -> ClockSample {
        if let Ok(s) = sys::utc_sample() {
            let unix_ms = s.filetime.saturating_sub(FILETIME_UNIX_EPOCH_TICKS) / 10_000;
            return ClockSample {
                unix_ms,
                trusted: s.configured && s.valid,
            };
        }
        ClockSample::default()
    }

    fn mem_stats(&self) -> Option<MemStats> {
        let mut wire = abi::MemStatsWire::new();
        sys::proc_ctl(
            abi::PROC_CTL_MEM_STATS,
            &mut wire as *mut abi::MemStatsWire as u64,
            0,
            0,
        )
        .ok()?;
        Some(MemStats {
            page_size: u64::from(wire.page_size.max(4096)),
            total_phys: wire.total_phys,
            avail_phys: wire.avail_phys,
            commit_limit: wire.commit_limit,
            commit_system_reserve: wire.commit_system_reserve,
            commit_charge: wire.commit_charge,
            pagefile_total: wire.pagefile_total,
            commit_failures: wire.commit_failures,
        })
    }

    fn alloc_slab(&self) -> Result<Slab, IoError> {
        let spec = abi::MmapSpec::new_anon(
            0,
            SLAB_BYTES as u64,
            abi::PROT_READ | abi::PROT_WRITE,
            abi::MAP_PRIVATE | abi::MAP_ANONYMOUS,
        );
        let addr = sys::mmap(&spec).map_err(map_errno)?;
        // SAFETY: `SYS_MMAP` returns a freshly allocated, zeroed, exclusively owned 256 KiB slab.
        Ok(unsafe { Slab::from_raw(addr as *mut u8, munmap_slab_256k) })
    }
}
