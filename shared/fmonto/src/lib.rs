//! `fmonto` — Crash-safe embedded storage engine (`FORMAT.ko.md` v0).
//!
//! Pure `no_std + alloc` core with zero external crate dependencies; enable the `std`
//! feature on host platforms for `StdEnv`/`StdDisk`.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod cache;
pub mod cipher;
pub mod crc;
pub mod delta;
pub mod env;
pub mod error;
pub mod format;
pub mod image;
pub mod log;
pub mod recover;
#[cfg(feature = "std")]
pub mod std_env;
pub mod store;
pub mod varint;

pub use cipher::{Cipher, NoCipher};
pub use env::{
    Alignment, BgWork, CacheAdjustAction, CacheAdjustResult, CacheBudgetMode, ClockSample, Config,
    Disk, Env, MemStats, Slab, StoreStats, VolumeInfo, BLOCKS_PER_SLAB, SLAB_BYTES,
};
pub use error::{
    CommitInfo, Error, IoError, Loss, LossFingerprint, LossKind, LossTableSnapshot, LostItem, Op,
    OwnedOp, RecoveredTxn, TableInfo,
};
#[cfg(feature = "std")]
pub use std_env::{StdDisk, StdEnv};
pub use store::{BgProgress, Store, VerifyReport};
