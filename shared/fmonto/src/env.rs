//! Platform environment (`Env`), single-file I/O (`Disk`), 256 KiB slab ownership (`Slab`),
//! configuration, and diagnostic statistics (`FORMAT.ko.md` §1, `DESIGN.ko.md` §7.2).

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};

use crate::error::IoError;
use crate::format::BLOCK;

/// Unit of allocation requested from and returned to the host/kernel (`DESIGN.ko.md` §7.2).
pub const SLAB_BYTES: usize = 256 * 1024;
/// Number of 16 KiB block cache slots per 256 KiB slab.
pub const BLOCKS_PER_SLAB: usize = SLAB_BYTES / BLOCK;

/// An owned 256 KiB slab backing 16 cache slots of 16 KiB each.
///
/// Backed either by the Rust global allocator (`Vec<u8>`) or an OS-mapped region (e.g.
/// FreeModOS `SYS_MMAP`/`SYS_MUNMAP`) via a custom drop function.
pub struct Slab {
    ptr: *mut u8,
    len: usize,
    cap: usize,
    /// `None` => allocated via `Vec<u8>`; `Some(f)` => custom releaser called with `(ptr, len)`.
    releaser: Option<unsafe fn(*mut u8, usize)>,
}

// SAFETY: A `Slab` exclusively owns its memory buffer.
unsafe impl Send for Slab {}
unsafe impl Sync for Slab {}

impl Slab {
    /// Allocates a zeroed 256 KiB slab from the global allocator.
    pub fn alloc_heap() -> Result<Self, IoError> {
        let mut v: Vec<u8> = Vec::new();
        v.try_reserve_exact(SLAB_BYTES)
            .map_err(|_| IoError::NoMem)?;
        v.resize(SLAB_BYTES, 0);
        let ptr = v.as_mut_ptr();
        let len = v.len();
        let cap = v.capacity();
        core::mem::forget(v);
        Ok(Self {
            ptr,
            len,
            cap,
            releaser: None,
        })
    }

    /// Wraps an OS-allocated 256 KiB region (such as `SYS_MMAP`).
    ///
    /// # Safety
    /// `ptr` must point to a valid, exclusively owned, readable/writable allocation of
    /// `SLAB_BYTES` bytes that remains valid until `releaser(ptr, SLAB_BYTES)` is invoked.
    pub unsafe fn from_raw(
        ptr: *mut u8,
        releaser: unsafe fn(*mut u8, usize),
    ) -> Self {
        Self {
            ptr,
            len: SLAB_BYTES,
            cap: SLAB_BYTES,
            releaser: Some(releaser),
        }
    }

    #[inline]
    pub fn slot(&self, index: usize) -> &[u8] {
        debug_assert!(index < BLOCKS_PER_SLAB);
        let off = index * BLOCK;
        &self.as_slice()[off..off + BLOCK]
    }

    #[inline]
    pub fn slot_mut(&mut self, index: usize) -> &mut [u8] {
        debug_assert!(index < BLOCKS_PER_SLAB);
        let off = index * BLOCK;
        &mut self.as_mut_slice()[off..off + BLOCK]
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: `ptr` is valid for `len` bytes for the lifetime of `self`.
        unsafe { core::slice::from_raw_parts(self.ptr, self.len) }
    }

    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: `ptr` is exclusively owned and valid for `len` bytes.
        unsafe { core::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Deref for Slab {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.as_slice()
    }
}

impl DerefMut for Slab {
    fn deref_mut(&mut self) -> &mut [u8] {
        self.as_mut_slice()
    }
}

impl Drop for Slab {
    fn drop(&mut self) {
        if let Some(release) = self.releaser {
            // SAFETY: Guaranteed by `Slab::from_raw`.
            unsafe { release(self.ptr, self.len) };
        } else {
            // SAFETY: Reconstructs the `Vec<u8>` forgotten in `alloc_heap`.
            let _ = unsafe { Vec::from_raw_parts(self.ptr, self.len, self.cap) };
        }
    }
}

/// Low-level random-access file handle for one of the two store files (`.FM0` or `.FM1`).
pub trait Disk {
    /// Current byte length of the file.
    fn len(&self) -> Result<u64, IoError>;

    /// Reads bytes starting at `offset` into `buf`, returning actual bytes read (may be short at EOF).
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, IoError>;

    /// Writes `buf` completely at `offset`, extending the file when writing past EOF.
    fn write_at(&mut self, offset: u64, buf: &[u8]) -> Result<(), IoError>;

    /// Flushes all prior writes on this file to stable storage (`PROC_CTL_FILE_SYNC` on FreeModOS).
    fn flush(&mut self) -> Result<(), IoError>;
}

/// Whether the volume's clusters are known to align to 4 KiB physical disk blocks (`FORMAT.ko.md` §5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    Aligned4K,
    /// Alignment unknown or shifted — engine reserves `SLACK = 3584` trailing bytes in DATA frames.
    Unknown,
}

/// Filesystem/volume metadata used for §5.1 slack, §10 space reservation, and read-only detection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VolumeInfo {
    pub read_only: bool,
    pub cluster_bytes: u32,
    pub free_bytes: u64,
    pub alignment: Alignment,
    pub flush_supported: bool,
}

impl Default for VolumeInfo {
    fn default() -> Self {
        Self {
            read_only: false,
            cluster_bytes: 4096,
            free_bytes: 1u64 << 40,
            alignment: Alignment::Aligned4K,
            flush_supported: true,
        }
    }
}

/// System memory snapshot matching FreeModOS `PROC_CTL_MEM_STATS` (`DESIGN.ko.md` §7.2–§7.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemStats {
    pub page_size: u64,
    pub total_phys: u64,
    pub avail_phys: u64,
    pub commit_limit: u64,
    pub commit_system_reserve: u64,
    pub commit_charge: u64,
    pub pagefile_total: u64,
    /// Cumulative `ENOMEM` commit refusals reported by `MemStatsWire::commit_failures` (§7.3).
    pub commit_failures: u64,
}

/// Outcome of dynamic runtime cache budget regulation (`DESIGN.ko.md` §7.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheAdjustAction { Unchanged, ShrunkPressure, ShrunkCommitFailure, GrownSustained }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheAdjustResult {
    pub action: CacheAdjustAction,
    pub old_budget_bytes: usize,
    pub new_budget_bytes: usize,
    pub slabs_before: usize,
    pub slabs_after: usize,
    pub headroom_bytes: i64,
}

/// Wall-clock timestamp sample (`FORMAT.ko.md` §5.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClockSample {
    pub unix_ms: u64,
    pub trusted: bool,
}

/// Host/OS environment abstraction injected into `Store`.
pub trait Env {
    type Disk: Disk;

    /// Opens the `.FM0` and `.FM1` file pair and acquires a non-blocking exclusive lock on both.
    ///
    /// - When `create == true`, creates missing files (read-write).
    /// - When `create == false`, returns `None` for any file that does not exist (treated as length 0).
    /// - If another process already holds a conflicting lock, returns `Err(IoError::Busy)`.
    fn open_pair(
        &self,
        create: bool,
        read_only: bool,
    ) -> Result<(Option<Self::Disk>, Option<Self::Disk>), IoError>;

    /// Returns current volume information (free space, cluster size, read-only, alignment).
    fn volume_info(&self) -> Result<VolumeInfo, IoError>;

    /// Fills `dst` with cryptographically strong random bytes (fail-closed).
    fn fill_random(&self, dst: &mut [u8]) -> Result<(), IoError>;

    /// Returns current wall clock sample.
    fn now(&self) -> ClockSample {
        ClockSample::default()
    }

    /// Optional system memory stats for `CacheBudgetMode::Auto` (§7.2).
    fn mem_stats(&self) -> Option<MemStats> {
        None
    }

    /// Allocates a 256 KiB cache slab.
    fn alloc_slab(&self) -> Result<Slab, IoError> {
        Slab::alloc_heap()
    }
}

/// Open-time resident block cache sizing policy (`DESIGN.ko.md` §7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheBudgetMode {
    /// Compute budget once at open from `Env::mem_stats()` using the §7.2 formula.
    Auto {
        max_bytes: usize,
        ratio_num: usize,
        ratio_den: usize,
    },
    /// Keep the entire active image resident (up to `max_bytes` safety cap).
    Full { max_bytes: usize },
    /// Fixed resident block-cache capacity in bytes (rounded down to 16 KiB slots, min 1 slot).
    Fixed(usize),
}

impl Default for CacheBudgetMode {
    fn default() -> Self {
        Self::Auto {
            max_bytes: 64 * 1024 * 1024,
            ratio_num: 1,
            ratio_den: 8,
        }
    }
}

/// Store creation/open configuration.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Log region size in bytes (`MIN_LOG..=MAX_LOG`, multiple of 64 KiB). Used on `create`.
    pub log_bytes: u32,
    /// Optional header flags for `create` (e.g. `FLAG_REBUILDABLE`).
    pub create_flags: u8,
    /// Maximum pages per DATA frame (`1..=16`).
    pub max_pages: u16,
    /// Override slack bytes; `None` selects `0` for `Aligned4K` and `SLACK (3584)` for `Unknown`.
    pub slack_override: Option<usize>,
    /// Resident 16 KiB block cache policy.
    pub cache_mode: CacheBudgetMode,
    /// Allow §9.2 automatic repair from previous generation (default `true`; tests may toggle).
    pub may_repair: bool,
    /// Allow §7.4-1 in-place rewrite of a damaged block from resident cache before switching.
    pub may_inline_repair: bool,
    /// Retry budget for transient busy I/O errors (§7.3).
    pub busy_patience: u32,
    /// Format version written on `create` (default `VERSION = 1` = v1.0).
    pub format_version: u16,
    /// Image size threshold above which unmodified tables reuse verified blocks (`FORMAT.ko.md` §13).
    pub incremental_threshold_bytes: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            log_bytes: 1024 * 1024,
            create_flags: 0,
            max_pages: crate::format::MAX_PAGES,
            slack_override: None,
            cache_mode: CacheBudgetMode::default(),
            may_repair: true,
            may_inline_repair: true,
            busy_patience: 1000,
            format_version: crate::format::VERSION,
            incremental_threshold_bytes: 64 * 1024 * 1024,
        }
    }
}

/// Pending background maintenance item reported in diagnostics & `vectors.txt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BgWork {
    Image,
    Retire,
    Wipe,
    Clear,
    Purge,
    RestoreSpare,
}

impl BgWork {
    pub const fn as_vector_str(self) -> Option<&'static str> {
        match self {
            Self::Image => Some("image"),
            Self::Retire => Some("retire"),
            Self::Wipe => Some("wipe"),
            Self::Clear => Some("clear"),
            Self::Purge => Some("purge"),
            // Stage 2 post-purge spare-generation rebuild is an opportunistic background task
            // that does not alter on-disk state reported by `vectors.txt`.
            Self::RestoreSpare => None,
        }
    }
}

/// Runtime telemetry and memory-sizing explanation (`DESIGN.ko.md` §7.2, §9).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoreStats {
    pub active_file: u8,
    pub active_generation: u64,
    pub active_session: u32,
    pub last_commit: u64,
    pub log_used_bytes: u64,
    pub log_capacity_bytes: u32,
    pub image_blocks: u32,
    pub cache_budget_bytes: usize,
    pub cache_slots_cap: usize,
    pub cache_slots_used: usize,
    pub cache_slabs_allocated: usize,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub cache_evictions: u64,
    pub bytes_written: u64,
    pub flush_count: u64,
    pub inline_repairs: u64,
    pub skipped_bad_blocks: u64,
    pub incremental_reused_blocks: u64,
    pub cipher_id: u8,
    pub key_no: u32,
    pub format_version: u16,
    pub mem_stats_used: Option<MemStats>,
}

/// Helper to create a zeroed boxed 16 KiB buffer without overflowing small user stacks.
#[inline]
pub fn alloc_block_buf() -> Box<[u8; BLOCK]> {
    let v = vec![0u8; BLOCK];
    let b = v.into_boxed_slice();
    // SAFETY: `v` has exact length `BLOCK`.
    let raw = Box::into_raw(b) as *mut [u8; BLOCK];
    unsafe { Box::from_raw(raw) }
}
