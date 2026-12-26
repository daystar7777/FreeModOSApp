//! Error taxonomy, damage reports (`Loss`), transaction metadata, and operations
//! (`FORMAT.ko.md` §5.3, §8, §9).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

/// Low-level I/O error classification needed by `FORMAT.ko.md` §7.3 & §10.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoError {
    /// Permanent or transient read/write/flush device error (`EIO`).
    Io,
    /// Volume has no free space (`ENOSPC`).
    NoSpace,
    /// File or device temporarily busy / lock contention (`EBUSY` / `EAGAIN`).
    Busy,
    /// Temporary memory shortage (`ENOMEM`).
    NoMem,
    /// Buffer fault (`EFAULT`).
    Fault,
    /// Volume or handle is read-only (`EROFS` / `EACCES`).
    ReadOnly,
    /// Requested file does not exist (`ENOENT`).
    NotFound,
    /// Any other OS errno.
    Other(i32),
}

impl IoError {
    /// Returns `true` when the error means nothing was written and the disk location is not
    /// necessarily bad (`FORMAT.ko.md` §7.3: `EBUSY`, `ENOMEM`, `EFAULT`).
    #[inline]
    pub const fn is_transient_busy(self) -> bool {
        matches!(self, Self::Busy | Self::NoMem | Self::Fault)
    }
}

/// First damage category discovered in the canonical §8.1 survey order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LossKind {
    Header,
    Image,
    Log,
}

impl LossKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Header => "header",
            Self::Image => "image",
            Self::Log => "log",
        }
    }
}

/// A single row or entire leaf block that could not be read from an image (`FORMAT.ko.md` §9.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LostItem {
    pub table: u32,
    pub key: Vec<u8>,
    /// `true` = entire leaf starting at `key` is unreadable; `false` = single row (bad overflow).
    pub leaf: bool,
}

/// Internal lost item tracking also the upper key boundary of a missing leaf for `still_lost`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ImageLostItem {
    pub table: u32,
    pub key: Vec<u8>,
    pub leaf: bool,
    pub end_key: Option<Vec<u8>>,
}

/// Commit metadata stored at the start of every transaction payload (`FORMAT.ko.md` §5.3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitInfo {
    pub time_ms: u64,
    pub time_ok: bool,
    pub user: Option<u64>,
    pub request: Vec<u8>,
}

/// Borrowed transaction operation passed by callers to `Store::commit` / `Store::bulk_import`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op<'a> {
    Put {
        table: u32,
        key: &'a [u8],
        value: &'a [u8],
    },
    Del {
        table: u32,
        key: &'a [u8],
    },
    DelRange {
        table: u32,
        start: &'a [u8],
        end: &'a [u8],
    },
    Create {
        table: u32,
        flags: u8,
        name: &'a str,
    },
    Drop {
        table: u32,
    },
    Purge {
        table: u32,
        start: &'a [u8],
        end: &'a [u8],
    },
}

/// Owned transaction operation decoded from a log frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnedOp {
    Put {
        table: u32,
        key: Vec<u8>,
        value: Vec<u8>,
    },
    Del {
        table: u32,
        key: Vec<u8>,
    },
    DelRange {
        table: u32,
        start: Vec<u8>,
        end: Vec<u8>,
    },
    Create {
        table: u32,
        flags: u8,
        name: String,
    },
    Drop {
        table: u32,
    },
    Purge {
        table: u32,
        start: Vec<u8>,
        end: Vec<u8>,
    },
}

impl OwnedOp {
    pub fn as_op(&self) -> Op<'_> {
        match self {
            Self::Put { table, key, value } => Op::Put {
                table: *table,
                key,
                value,
            },
            Self::Del { table, key } => Op::Del {
                table: *table,
                key,
            },
            Self::DelRange { table, start, end } => Op::DelRange {
                table: *table,
                start,
                end,
            },
            Self::Create { table, flags, name } => Op::Create {
                table: *table,
                flags: *flags,
                name,
            },
            Self::Drop { table } => Op::Drop { table: *table },
            Self::Purge { table, start, end } => Op::Purge {
                table: *table,
                start,
                end,
            },
        }
    }

    pub fn is_delete_only(&self) -> bool {
        matches!(
            self,
            Self::Del { .. } | Self::DelRange { .. } | Self::Drop { .. } | Self::Purge { .. }
        )
    }
}

/// A complete transaction decoded from the logs (either applied at open or handed out in `behind`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveredTxn {
    pub commit: u64,
    pub info: CommitInfo,
    pub ops: Vec<OwnedOp>,
}

/// Immutable table descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableInfo {
    pub id: u32,
    pub flags: u8,
    pub name: String,
}

/// Snapshot of a surviving table returned inside a `Loss` report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LossTableSnapshot {
    pub id: u32,
    pub flags: u8,
    pub name: String,
    pub rows: Vec<(Vec<u8>, Vec<u8>)>,
}

/// Compact fingerprint proving two damage reports show the exact same loss (`FORMAT.ko.md` §9.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LossFingerprint {
    pub heads: [Option<(u64, u32)>; 2],
    pub commit: u64,
    pub rows: Option<usize>,
    pub lost: Vec<LostItem>,
    pub behind_commits: Vec<u64>,
    pub missing: Vec<(u64, u64)>,
    pub unnamed: bool,
}

/// Damage report returned on `Error::Damaged` or `Store::salvage` (`FORMAT.ko.md` §9.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    pub kind: LossKind,
    pub why: String,
    pub commit: u64,
    /// Surviving tables at `commit`, minus `lost`. `None` means no recoverable state exists.
    pub tables: Option<Vec<LossTableSnapshot>>,
    /// Applied log commits up to `commit` (included in `tables`).
    pub applied_commits: Vec<RecoveredTxn>,
    pub lost: Vec<LostItem>,
    /// Whole transactions standing behind the gap that can be re-applied by the caller (§9.3-1).
    pub behind: Vec<RecoveredTxn>,
    /// Inclusive ranges `(first, last)` of commits known to have existed but unreadable.
    pub missing: Vec<(u64, u64)>,
    /// `true` when additional commits may be gone whose commit numbers cannot be named.
    pub unnamed: bool,
    /// Highest session number seen in any frame or base commit.
    pub newest: u32,
    pub heads: [Option<(u64, u32)>; 2],
    pub older: bool,
}

impl Loss {
    pub fn fingerprint(&self) -> LossFingerprint {
        let rows = self
            .tables
            .as_ref()
            .map(|ts| ts.iter().map(|t| t.rows.len()).sum());
        LossFingerprint {
            heads: self.heads,
            commit: self.commit,
            rows,
            lost: self.lost.clone(),
            behind_commits: self.behind.iter().map(|t| t.commit).collect(),
            missing: self.missing.clone(),
            unnamed: self.unnamed,
        }
    }
}

/// Public error type for all `fmonto` operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Store cannot be read completely without giving something up.
    Damaged(Box<Loss>),
    /// Newer format version, unknown `need` feature, or unsupported `cipher`.
    Newer,
    /// `.FM0` and `.FM1` belong to different stores or disagree on `file_no`/`log_bytes`.
    Foreign,
    /// Store creation was interrupted before completion; call `create` again.
    Unfinished,
    /// Background work must progress/finish before this operation can proceed.
    Wait,
    /// Not enough free space for two generations of the resulting state.
    Full,
    /// Transaction is larger than the log; use `bulk_import`.
    TooLarge,
    /// On `accept_loss`, re-reading the store showed a different damage fingerprint (§9.3).
    NotShown(Box<Loss>),
    /// Another process already holds the exclusive lock on the store.
    Busy,
    /// Store or volume is read-only.
    ReadOnly,
    /// Store stopped after an unrecoverable write error; close and reopen.
    Halted,
    /// Caller request violates constraints (invalid key/value/table/log size/flag).
    InvalidInput(&'static str),
    /// Operation refused by policy (e.g., `accept_loss` on `REBUILDABLE`, counter exhaustion, etc.).
    Refused(&'static str),
    /// Low-level I/O error.
    Io(IoError),
}

impl From<IoError> for Error {
    fn from(e: IoError) -> Self {
        match e {
            IoError::ReadOnly => Self::ReadOnly,
            other => Self::Io(other),
        }
    }
}
