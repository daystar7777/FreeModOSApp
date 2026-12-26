//! Core `Store<E, C>` engine implementing `FORMAT.ko.md` v0 write ordering (§7),
//! partial-resident 16 KiB block cache reads, §6.4/§7.4-1/§7.6 production features,
//! §9.3 `salvage` / `accept_loss`, and §10 room reservation.

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::{Bound, ControlFlow};

use crate::cache::{
    compute_budget_detail, compute_cache_budget, leaf_decode_all, leaf_lookup, BlockCache,
    LeafValueRef,
};
use crate::cipher::{Cipher, NoCipher};
use crate::delta::{DeltaLookup, OverlayState, ParsedToc};
use crate::env::{
    Alignment, BgWork, CacheAdjustAction, CacheAdjustResult, Config, Disk, Env, MemStats,
    StoreStats,
};
use crate::error::{
    CommitInfo, Error, IoError, Loss, LossFingerprint, Op, OwnedOp, RecoveredTxn, TableInfo,
};
use crate::format::{
    next_commit, pack_block_into_with_cipher, pack_frame_with_cipher, pack_transaction, pages_for,
    parse_block, parse_block_head_unchecked, parse_block_with_cipher, split_payload, Header, BLOCK,
    BLOCK_LEAF, BLOCK_OVERFLOW, COPIES, FLAG_LOSSY, FLAG_REBUILDABLE, FLAG_WIPING, FRAME_DATA,
    FRAME_FLAG_LAST, FRAME_MAGIC, FRAME_SEAL, GUARD, KNOWN_HEADER_FLAGS, LOG_AT, MAX_FILE, MAX_LOG,
    MIN_LOG, NEED_INCREMENTAL, PAGE, SECTOR, SKIP_SESSIONS, SLACK, STATE_ACTIVE, STATE_BUILDING,
    STATE_CREATING, STATE_RETIRED, TABLE_HAS_VALUES, VERSION,
};
use crate::image::{
    build_empty_image_with_cipher, build_image_streaming_with_cipher, image_bound_from_stats,
    read_overflow_value, row_bound_contrib, verify_image_with_cipher, ImageFields, ReusedLeaf,
};
use crate::log::{read_log_with_cipher, scan_frames, work_after};
use crate::recover::{
    counting_copy, detect_creation, file_size, read_header_copies, read_safe, survey,
    try_repair_source, verify_file_image, CreationState,
};

/// Chunk size for zero-filling during create, reserve, and wipe (256 KiB).
const ZERO_CHUNK: usize = 256 * 1024;
/// Maximum bad blocks skipped during a single `build_image` (§6.4) before treating disk as failed.
const MAX_BAD_BLOCK_SKIPS: u32 = 64;

/// State of an in-flight background image build (`FORMAT.ko.md` §7.4 steps 4–5).
struct BuildingJob {
    /// Snapshot of `OverlayState` at `heads[x].base` (built on top of `image_file`'s `toc`).
    base_state: OverlayState,
    /// When pre-materialized in chunks (optional) or built incrementally:
    /// For small-to-medium incremental `step_background(blocks)`, we track how many blocks have
    /// been written so `step_background` honors bounded work per tick while keeping peak RAM tiny.
    /// Wait: streaming directly into `x` in `finish_build` or chunked batches:
    /// `blocks_remaining_budget` drives incremental progress if caller passes small `blocks`.
    prepared: Option<PreparedBuild>,
}

struct PreparedBuild {
    fields: ImageFields,
    toc: ParsedToc,
    written: Vec<(u32, u32, u64)>,
    next_confirm_idx: usize,
    used_incremental: bool,
}

/// Result of `step_background`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BgProgress {
    /// No background work remained.
    Idle,
    /// Performed one unit of background work; more may remain.
    Progressed,
}

/// Verification summary returned by `Store::verify_all_blocks`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VerifyReport {
    pub blocks_checked: u32,
    pub intact: bool,
    pub why: String,
}

/// Open `fmonto` store instance.
pub struct Store<E: Env, C: Cipher = NoCipher> {
    env: E,
    cipher: C,
    config: Config,
    disks: [Option<E::Disk>; 2],
    heads: [Option<Header>; 2],
    sectors: [[u8; SECTOR]; 2],
    chosen: [usize; 2],
    /// Highest session seen anywhere; incremented on `_start_session`.
    newest: u32,
    /// File whose log currently accepts writes (`0` or `1`).
    x: usize,
    /// File holding the active base image (`x` when ACTIVE, `1 - x` while BUILDING).
    image_file: usize,
    toc: ParsedToc,
    state: OverlayState,
    /// Commits applied from logs at open (reported in diagnostics / vectors).
    open_commits: Vec<RecoveredTxn>,
    /// Commits written to `x`'s log since `heads[x].base` while `x` is `BUILDING`.
    post_base_ops: Vec<Vec<OwnedOp>>,
    /// Damaged leaves/rows from an `accept_loss` partial image (empty on healthy stores).
    damaged_leaves: BTreeSet<(u32, u32)>,
    damaged_rows: BTreeSet<(u32, Vec<u8>)>,
    /// Log cursor inside `x`.
    at: u64,
    number: u64,
    link: u32,
    last: u64,
    room: usize,
    unsealed: bool,
    fresh: bool,
    slack: usize,
    /// In-flight background image build (`Some` iff `heads[x].state == STATE_BUILDING`).
    building: Option<BuildingJob>,
    /// Ordered background work after image completes (`Retire`, `Wipe`, `Clear`, `RestoreSpare`).
    after: Vec<BgWork>,
    /// `0` = none, `1` = purge committed & sealed, `2` = spare file wiped, waiting switch.
    purge: u8,
    lossy: bool,
    discard: bool,
    halted: bool,
    read_only: bool,
    /// Resident 16 KiB block cache backed by 256 KiB slabs.
    cache: BlockCache,
    /// Cached conservative bound for base image blocks to make `commit` room check O(1).
    base_bound_blocks: u32,
    delta_added_bytes: usize,
    delta_added_ovf: usize,
    /// Telemetry counters.
    bytes_written: u64,
    flush_count: u64,
    inline_repairs: u64,
    skipped_bad_blocks: u64,
    incremental_reused_blocks: u64,
    last_commit_failures: u64,
    positive_headroom_since_ms: Option<u64>,
    mem_stats_used: Option<MemStats>,
}

impl<E: Env> Store<E, NoCipher> {
    pub fn create(env: E, config: Config) -> Result<Self, Error> { Self::create_with_cipher(env, config, NoCipher) }
    pub fn open(env: E, config: Config) -> Result<Self, Error> { Self::open_with_cipher(env, config, NoCipher) }
    pub fn look(env: E, config: Config) -> Result<Self, Error> { Self::look_with_cipher(env, config, NoCipher) }
    pub fn salvage(env: &E, config: Config, older: bool) -> Result<Option<Loss>, Error> {
        Self::salvage_with_cipher(env, config, &NoCipher, older)
    }
    pub fn accept_loss(env: E, config: Config, shown: &LossFingerprint, older: bool, shown_newest: u32) -> Result<Self, Error> {
        Self::accept_loss_with_cipher(env, config, NoCipher, shown, older, shown_newest)
    }
}

fn map_open_err(e: IoError) -> Error {
    match e {
        IoError::Busy => Error::Busy,
        IoError::ReadOnly => Error::ReadOnly,
        other => Error::Io(other),
    }
}

impl<E: Env, C: Cipher> Store<E, C> {
    fn empty_shell(env: E, cipher: C, config: Config, disks: [Option<E::Disk>; 2], slack: usize) -> Self {
        let mem_stats_used = env.mem_stats();
        let (slots, budget) = compute_cache_budget(config.cache_mode, mem_stats_used, 64 * 1024, 0);
        let last_commit_failures = mem_stats_used.map_or(0, |m| m.commit_failures);
        Self {
            env, cipher, config, disks, heads: [None, None], sectors: [[0u8; SECTOR]; 2],
            chosen: [1, 1], newest: 0, x: 0, image_file: 0, toc: ParsedToc::empty(),
            state: OverlayState::default(), open_commits: Vec::new(), post_base_ops: Vec::new(),
            damaged_leaves: BTreeSet::new(), damaged_rows: BTreeSet::new(), at: 0, number: 0,
            link: 0, last: 0, room: PAGE, unsealed: false, fresh: true, slack, building: None,
            after: Vec::new(), purge: 0, lossy: false, discard: false, halted: false,
            read_only: false, cache: BlockCache::new(slots, budget), base_bound_blocks: 1,
            delta_added_bytes: 0, delta_added_ovf: 0, bytes_written: 0, flush_count: 0,
            inline_repairs: 0, skipped_bad_blocks: 0, incremental_reused_blocks: 0,
            last_commit_failures, positive_headroom_since_ms: None, mem_stats_used,
        }
    }

    fn effective_slack(config: &Config, vol: &crate::env::VolumeInfo) -> usize {
        config.slack_override.unwrap_or(match vol.alignment { Alignment::Aligned4K => 0, Alignment::Unknown => SLACK })
    }

    fn random_16(&self) -> Result<[u8; 16], Error> {
        let mut buf = [0u8; 16];
        self.env.fill_random(&mut buf)?;
        Ok(buf)
    }

    /// Surveys a damaged store with the given cipher without writing (`FORMAT.ko.md` §9.3-1).
    pub fn salvage_with_cipher(env: &E, config: Config, cipher: &C, older: bool) -> Result<Option<Loss>, Error> {
        let (d0, d1) = env.open_pair(false, true).map_err(map_open_err)?;
        let mut disks = [d0, d1];
        let (slots, budget) = compute_cache_budget(config.cache_mode, env.mem_stats(), 64 * 1024, 0);
        let mut cache = BlockCache::new(slots, budget);
        let sr = survey(env, &mut disks, &mut cache, cipher, config.may_repair, older)?;
        Ok(sr.loss)
    }

    /// §7.1 Create a new store pair (Format v1.0, optional AEAD cipher).
    pub fn create_with_cipher(env: E, config: Config, cipher: C) -> Result<Self, Error> {
        if config.log_bytes % 65536 != 0 || !(MIN_LOG..=MAX_LOG).contains(&config.log_bytes) {
            return Err(Error::InvalidInput("log size not allowed"));
        }
        if (config.create_flags & !KNOWN_HEADER_FLAGS) != 0 || config.format_version > VERSION {
            return Err(Error::InvalidInput("unknown header flags or format version"));
        }
        let vol = env.volume_info()?;
        if vol.read_only { return Err(Error::ReadOnly); }
        let slack = Self::effective_slack(&config, &vol);
        let (d0, d1) = env.open_pair(true, false).map_err(map_open_err)?;
        let mut s = Self::empty_shell(env, cipher, config, [d0, d1], slack);

        let (size0, size1) = (file_size(s.disks[0].as_ref()), file_size(s.disks[1].as_ref()));
        if size0 > 0 || size1 > 0 {
            let (c0, c1) = (read_header_copies(s.disks[0].as_ref())?, read_header_copies(s.disks[1].as_ref())?);
            let (p0, p1) = (counting_copy(c0[0].0.as_ref(), c0[1].0.as_ref()), counting_copy(c1[0].0.as_ref(), c1[1].0.as_ref()));
            s.chosen = [p0, p1]; s.sectors = [c0[p0].1, c1[p1].1];
            if detect_creation(&s.disks, c0[p0].0.as_ref(), c1[p1].0.as_ref()) != CreationState::Again {
                return Err(Error::Refused("store files already exist"));
            }
        }

        let store_id = match Header::parse_sector(&s.sectors[1]).ok().flatten() {
            Some(h) => h.store_id, None => s.random_16()?,
        };
        let mut spare = Header::empty_retired(1);
        spare.version = config.format_version;
        spare.store_id = store_id;
        spare.log_bytes = config.log_bytes;
        spare.log_nonce = s.random_16()?;
        spare.state = STATE_CREATING;
        spare.flags = config.create_flags & KNOWN_HEADER_FLAGS;
        spare.cipher = s.cipher.cipher_id();
        spare.key_no = s.cipher.key_no();

        let mut h0 = spare; h0.file_no = 0;
        s.heads = [Some(h0), Some(spare)];
        s.put_header(1, |_| {})?;

        let end = LOG_AT + u64::from(config.log_bytes) + (BLOCK as u64) + (PAGE as u64);
        let zeros = vec![0u8; ZERO_CHUNK];
        let gap = (COPIES[1] - PAGE as u64) as usize;
        s.write_durable(1, COPIES[0] + PAGE as u64, &zeros[..gap])?;

        for &(f, start) in &[(1usize, COPIES[1] + PAGE as u64), (0usize, 0u64)] {
            let mut at = start;
            while at < end {
                let n = (ZERO_CHUNK as u64).min(end - at) as usize;
                s.write_raw_retry(f, at, &zeros[..n])?;
                at += n as u64;
            }
            s.flush_file(f)?;
        }

        let mut active0 = s.heads[0].unwrap();
        active0.state = STATE_ACTIVE; active0.generation = 1; active0.session = 1;
        active0.log_nonce = s.random_16()?; active0.session_nonce = s.random_16()?;
        let (empty_blk, fields, _) = build_empty_image_with_cipher(&active0, &s.cipher);
        s.heads[0] = Some(active0);
        s.write_durable(0, LOG_AT + u64::from(config.log_bytes), &empty_blk[..])?;
        s.put_header(0, |h| {
            h.image_blocks = fields.image_blocks; h.toc_block = fields.toc_block;
            h.toc_bytes = fields.toc_bytes; h.toc_crc = fields.toc_crc; h.rows = fields.rows;
        })?;
        s.put_header(1, |h| { h.state = STATE_RETIRED; })?;

        let (env, cipher) = (s.env, s.cipher);
        drop(s.disks);
        Self::open_with_cipher(env, config, cipher)
    }

    /// §7.2 Open with crash recovery & new session start.
    pub fn open_with_cipher(env: E, config: Config, cipher: C) -> Result<Self, Error> {
        let vol = env.volume_info()?;
        let slack = Self::effective_slack(&config, &vol);
        let (d0, d1) = env.open_pair(false, vol.read_only).map_err(map_open_err)?;
        let mut s = Self::empty_shell(env, cipher, config, [d0, d1], slack);
        s.read_only = vol.read_only;
        s.run_survey(false)?;
        if !s.read_only { s.start_session()?; }
        Ok(s)
    }

    /// Read-only open (never modifies disk).
    pub fn look_with_cipher(env: E, config: Config, cipher: C) -> Result<Self, Error> {
        let vol = env.volume_info()?;
        let slack = Self::effective_slack(&config, &vol);
        let (d0, d1) = env.open_pair(false, true).map_err(map_open_err)?;
        let mut s = Self::empty_shell(env, cipher, config, [d0, d1], slack);
        s.read_only = true;
        s.run_survey(false)?;
        Ok(s)
    }

    /// §9.3 Accept previously shown loss and continue writing.
    pub fn accept_loss_with_cipher(
        env: E, config: Config, cipher: C, shown: &LossFingerprint, older: bool, shown_newest: u32,
    ) -> Result<Self, Error> {
        let vol = env.volume_info()?;
        if vol.read_only { return Err(Error::ReadOnly); }
        let slack = Self::effective_slack(&config, &vol);
        let (d0, d1) = env.open_pair(false, false).map_err(map_open_err)?;
        let mut s = Self::empty_shell(env, cipher, config, [d0, d1], slack);

        let sr = survey(&s.env, &mut s.disks, &mut s.cache, &s.cipher, s.config.may_repair, older)?;
        let Some(now_loss) = sr.loss.clone() else { return Err(Error::Refused("nothing is damaged; open the store normally")); };
        if now_loss.fingerprint() != *shown { return Err(Error::NotShown(Box::new(now_loss))); }
        if now_loss.tables.is_none() { return Err(Error::Damaged(Box::new(now_loss))); }
        s.apply_survey(sr);
        if s.heads[s.x].is_some_and(|h| (h.flags & FLAG_REBUILDABLE) != 0) {
            return Err(Error::Refused("store is rebuildable; recreate instead of accepting loss"));
        }
        s.newest = s.newest.max(shown_newest);
        let state_snap = s.state.clone();
        let need = s.exact_image_bound(&state_snap);
        s.find_room(&[0, 1], need)?;
        s.start_session()?;
        s.reserve(&[0, 1], need)?;
        if s.lossy { s.new_image_immediately()?; }
        Ok(s)
    }

    fn run_survey(&mut self, older: bool) -> Result<(), Error> {
        let sr = survey(&self.env, &mut self.disks, &mut self.cache, &self.cipher, self.config.may_repair, older)?;
        if let Some(loss) = sr.loss { return Err(Error::Damaged(Box::new(loss))); }
        self.apply_survey(sr);
        let image_bytes = self.heads[self.image_file].map_or(0, |h| (h.image_blocks as usize).saturating_mul(BLOCK));
        let (slots, budget) = compute_cache_budget(self.config.cache_mode, self.mem_stats_used, self.fixed_ram_estimate(), image_bytes);
        self.cache.resize_cap(slots, budget);
        Ok(())
    }

    fn apply_survey(&mut self, sr: crate::recover::SurveyResult) {
        self.heads = sr.heads;
        self.sectors = sr.sectors;
        self.chosen = sr.chosen;
        self.newest = sr.max_session_seen;
        self.x = sr.active_file;
        self.image_file = sr.image_file;
        self.toc = sr.toc;
        self.state = sr.state;
        self.open_commits = sr.commits;
        self.post_base_ops = sr
            .post_base_commits
            .into_iter()
            .map(|c| c.ops)
            .collect();
        self.damaged_leaves = sr.bad_leaves;
        self.damaged_rows = sr.bad_rows;
        self.at = sr.at;
        self.number = sr.number;
        self.link = sr.link;
        self.last = sr.last;
        self.room = sr.room;
        self.building = sr.building_base_state.map(|base_state| BuildingJob {
            base_state,
            prepared: None,
        });
        self.after = sr.after;
        self.purge = u8::from(sr.has_pending_purge);
        self.lossy = sr.lossy;
        self.discard = sr.discard;
        if sr.read_only_header {
            self.read_only = true;
        }
        self.base_bound_blocks = self.heads[self.image_file]
            .map_or(1, |h| h.image_blocks.max(1));
        self.delta_added_bytes = self.state.approx_bytes();
        self.delta_added_ovf = 0;
    }

    fn fixed_ram_estimate(&self) -> usize {
        let toc_bytes: usize = self
            .toc
            .tables
            .values()
            .map(|t| 96 + t.name.len() + t.leaves.len() * 48)
            .sum();
        64 * 1024 + toc_bytes + self.state.approx_bytes()
    }

    // -----------------------------------------------------------------------
    // Low-level disk helpers (§7.3)
    // -----------------------------------------------------------------------

    fn may_write(&self) -> Result<(), Error> {
        if self.halted {
            return Err(Error::Halted);
        }
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        Ok(())
    }

    fn write_raw_retry(&mut self, file: usize, at: u64, data: &[u8]) -> Result<(), Error> {
        let mut failed = 0u32;
        let mut busy = 0u32;
        loop {
            let res = match self.disks[file].as_mut() {
                Some(d) => d.write_at(at, data),
                None => Err(IoError::Io),
            };
            match res {
                Ok(()) => {
                    self.bytes_written = self.bytes_written.saturating_add(data.len() as u64);
                    return Ok(());
                }
                Err(e) => {
                    if e.is_transient_busy() {
                        busy += 1;
                        if busy >= self.config.busy_patience {
                            return Err(Error::Io(e));
                        }
                    } else {
                        failed += 1;
                        if failed >= 3 {
                            return Err(Error::Io(e));
                        }
                    }
                }
            }
        }
    }

    fn flush_file(&mut self, file: usize) -> Result<(), Error> {
        let mut failed = 0u32;
        let mut busy = 0u32;
        loop {
            let res = match self.disks[file].as_mut() {
                Some(d) => d.flush(),
                None => Err(IoError::Io),
            };
            match res {
                Ok(()) => {
                    self.flush_count = self.flush_count.saturating_add(1);
                    return Ok(());
                }
                Err(e) => {
                    if e.is_transient_busy() {
                        busy += 1;
                        if busy >= self.config.busy_patience {
                            return Err(Error::Io(e));
                        }
                    } else {
                        failed += 1;
                        if failed >= 3 {
                            return Err(Error::Io(e));
                        }
                    }
                }
            }
        }
    }

    /// Durable single write + flush; halts the store on permanent failure (§7.3).
    fn write_durable(&mut self, file: usize, at: u64, data: &[u8]) -> Result<(), Error> {
        self.may_write()?;
        if let Err(e) = self
            .write_raw_retry(file, at, data)
            .and_then(|()| self.flush_file(file))
        {
            self.halted = true;
            return Err(e);
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Section 4: Header writes (strict 2-copy ordering)
    // -----------------------------------------------------------------------

    fn put_copy(&mut self, file: usize, copy_idx: usize, sector: &[u8; SECTOR]) -> Result<(), Error> {
        let mut page = vec![0u8; PAGE];
        page[..SECTOR].copy_from_slice(sector);
        if self.write_durable(file, COPIES[copy_idx], &page).is_err() {
            // Fallback: write only the 512-byte sector if the trailing pages cannot be written.
            self.halted = false;
            self.write_durable(file, COPIES[copy_idx], sector)?;
        }
        Ok(())
    }

    fn put_header<F>(&mut self, file: usize, mutate: F) -> Result<(), Error>
    where
        F: FnOnce(&mut Header),
    {
        self.may_write()?;
        let copies = read_header_copies(self.disks[file].as_ref())?;
        let mut new = self.heads[file].ok_or(Error::Refused("missing base header"))?;
        let mut max_seq = new.seq;
        for (h_opt, _) in &copies {
            if let Some(h) = h_opt {
                max_seq = max_seq.max(h.seq);
            }
        }
        mutate(&mut new);
        new.seq = max_seq
            .checked_add(1)
            .ok_or(Error::Refused("header sequence counter exhausted"))?;
        new.optional = 0;
        new.flags &= KNOWN_HEADER_FLAGS;

        let known_valid = Header::parse_sector(&self.sectors[file])
            .ok()
            .flatten()
            .is_some();
        let last_copy = if known_valid && copies[0].1 == self.sectors[file] {
            0
        } else if known_valid && copies[1].1 == self.sectors[file] {
            1
        } else {
            self.chosen[file]
        };

        let sector = new.pack_sector();
        self.put_copy(file, 1 - last_copy, &sector)?;
        self.put_copy(file, last_copy, &sector)?;
        self.heads[file] = Some(new);
        self.sectors[file] = sector;
        Ok(())
    }

    fn start_session(&mut self) -> Result<(), Error> {
        let bump = 1u32 + if self.heads[0].is_none() || self.heads[1].is_none() {
            SKIP_SESSIONS
        } else {
            0
        };
        self.newest = self
            .newest
            .checked_add(bump)
            .ok_or(Error::Refused("session counter exhausted"))?;

        let x = self.x;
        let was_active_on_disk = Header::parse_sector(&self.sectors[x])
            .ok()
            .flatten()
            .is_some_and(|h| h.state == STATE_ACTIVE);
        if self.heads[x].is_some_and(|h| h.state == STATE_BUILDING) && was_active_on_disk {
            // §9.2 repair begins: settle the older file first so it stays authoritative.
            self.settle(1 - x)?;
        }

        let new_session = self.newest;
        let new_at = self.at;
        let new_nonce = self.random_16()?;
        let discard = self.discard;
        self.put_header(x, |h| {
            h.session = new_session;
            h.session_at = new_at;
            h.session_nonce = new_nonce;
            if discard {
                h.state = STATE_ACTIVE;
            }
        })?;

        if self.discard {
            self.retire_empty(1 - x)?;
        } else {
            self.settle(1 - x)?;
        }
        self.unsealed = false;
        self.discard = false;
        Ok(())
    }

    fn settle(&mut self, y: usize) -> Result<(), Error> {
        let copies = read_header_copies(self.disks[y].as_ref())?;
        let both_active = self.heads[y].is_some_and(|h| h.state == STATE_ACTIVE)
            && self.heads[1 - y].is_some_and(|h| h.state == STATE_ACTIVE);
        let any_creating = copies
            .iter()
            .any(|(h_opt, _)| h_opt.is_some_and(|h| h.state == STATE_CREATING));
        if both_active || any_creating {
            return self.put_header(y, |h| h.state = STATE_RETIRED);
        }
        let target_sector = self.sectors[y];
        let order = [1 - self.chosen[y], self.chosen[y]];
        for i in order {
            if copies[i].1 != target_sector {
                self.put_copy(y, i, &target_sector)?;
            }
        }
        Ok(())
    }

    fn retire_empty(&mut self, file: usize) -> Result<(), Error> {
        if self.heads[file].is_none() {
            let mut other = self.heads[1 - file].ok_or(Error::Refused("no surviving header"))?;
            other.file_no = file as u8;
            other.seq = 0;
            other.session_at = 0;
            other.log_nonce = self.random_16()?;
            self.heads[file] = Some(other);
        }
        self.put_header(file, |h| {
            h.state = STATE_RETIRED;
            h.generation = 0;
            h.base = 0;
            h.flags &= FLAG_REBUILDABLE;
            h.clear_image();
        })
    }

    // -----------------------------------------------------------------------
    // Read API (Partial-Resident 16 KiB Block Cache + LogDelta merge)
    // -----------------------------------------------------------------------

    /// Lists all active tables.
    pub fn tables(&self) -> Vec<TableInfo> {
        self.state.table_infos()
    }

    /// Borrow the underlying platform environment (`Env`).
    #[inline]
    pub fn env(&self) -> &E {
        &self.env
    }

    /// Returns `true` if this store was opened after accepting data loss (`FLAG_LOSSY`).
    #[inline]
    pub fn is_lossy(&self) -> bool {
        self.lossy
    }

    /// Returns `true` if this store is read-only.
    #[inline]
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Predicts the exact commit number that the next commit or bulk import will receive.
    pub fn next_commit_no(&self) -> u64 {
        let sess = self.heads[self.x].map_or(1, |h| h.session);
        let n = next_commit(self.last, sess);
        if n != 0 {
            n
        } else {
            (u64::from(sess.saturating_add(1)) << 32) | 1
        }
    }

    /// Returns the commits recovered from the logs when this store was opened.
    pub fn open_commits(&self) -> &[RecoveredTxn] {
        &self.open_commits
    }

    /// Pending background work items.
    pub fn pending_background(&self) -> Vec<BgWork> {
        let mut out = Vec::new();
        if self.building.is_some() {
            out.push(BgWork::Image);
        }
        out.extend_from_slice(&self.after);
        if self.purge != 0 {
            out.push(BgWork::Purge);
        }
        out
    }

    /// Runtime statistics and §7.2 cache budget report.
    pub fn stats(&self) -> StoreStats {
        let h = self.heads[self.x];
        StoreStats {
            active_file: self.x as u8,
            active_generation: h.map_or(0, |h| h.generation),
            active_session: h.map_or(0, |h| h.session),
            last_commit: self.last,
            log_used_bytes: self.at,
            log_capacity_bytes: h.map_or(0, |h| h.log_bytes),
            image_blocks: self.heads[self.image_file].map_or(0, |h| h.image_blocks),
            cache_budget_bytes: self.cache.budget_bytes(),
            cache_slots_cap: self.cache.slots_cap(),
            cache_slots_used: self.cache.slots_used(),
            cache_slabs_allocated: self.cache.slabs_allocated(),
            cache_hits: self.cache.hits,
            cache_misses: self.cache.misses,
            cache_evictions: self.cache.evictions,
            bytes_written: self.bytes_written,
            flush_count: self.flush_count,
            inline_repairs: self.inline_repairs,
            skipped_bad_blocks: self.skipped_bad_blocks,
            incremental_reused_blocks: self.incremental_reused_blocks,
            cipher_id: self.cipher.cipher_id(),
            key_no: self.cipher.key_no(),
            format_version: h.map_or(VERSION, |h| h.version),
            mem_stats_used: self.mem_stats_used,
        }
    }

    /// Stage 6 dynamic runtime memory regulation (`DESIGN.ko.md` §7.3):
    /// - On commit refusal (`commit_failures` increased): drop cache immediately to floor.
    /// - On negative headroom: shrink immediately by `deficit + 4 MiB` (clamped at floor).
    /// - On positive headroom: re-grow ONLY after 60 s continuous positive headroom.
    pub fn adjust_cache_budget(&mut self, stats: MemStats, now_ms: u64) -> CacheAdjustResult {
        let old_budget = self.cache.budget_bytes();
        let slabs_before = self.cache.slabs_allocated();
        let image_bytes = self.heads[self.image_file].map_or(0, |h| (h.image_blocks as usize).saturating_mul(BLOCK));
        let (want_slots, want_budget, headroom, floor_cache) =
            compute_budget_detail(self.config.cache_mode, Some(stats), self.fixed_ram_estimate(), image_bytes);
        let floor_slots = (floor_cache / BLOCK).max(1);
        let floor_budget = floor_slots * BLOCK;
        self.mem_stats_used = Some(stats);

        let action = if stats.commit_failures > self.last_commit_failures {
            self.last_commit_failures = stats.commit_failures;
            self.positive_headroom_since_ms = None;
            if floor_budget < old_budget {
                self.cache.resize_cap(floor_slots, floor_budget);
                CacheAdjustAction::ShrunkCommitFailure
            } else { CacheAdjustAction::Unchanged }
        } else if headroom < 0 {
            self.positive_headroom_since_ms = None;
            let drop_bytes = (headroom.unsigned_abs() as usize).saturating_add(4 * 1024 * 1024);
            let target_bytes = old_budget.saturating_sub(drop_bytes).max(floor_budget);
            let target_slots = (target_bytes / BLOCK).max(1);
            if target_slots < self.cache.slots_cap() {
                self.cache.resize_cap(target_slots, target_slots * BLOCK);
                CacheAdjustAction::ShrunkPressure
            } else { CacheAdjustAction::Unchanged }
        } else if want_budget > old_budget {
            let since = *self.positive_headroom_since_ms.get_or_insert(now_ms);
            if now_ms.saturating_sub(since) >= 60_000 {
                self.cache.resize_cap(want_slots, want_budget);
                self.positive_headroom_since_ms = Some(now_ms);
                CacheAdjustAction::GrownSustained
            } else { CacheAdjustAction::Unchanged }
        } else {
            self.positive_headroom_since_ms = None;
            CacheAdjustAction::Unchanged
        };
        CacheAdjustResult {
            action, old_budget_bytes: old_budget, new_budget_bytes: self.cache.budget_bytes(),
            slabs_before, slabs_after: self.cache.slabs_allocated(), headroom_bytes: headroom,
        }
    }

    /// Stage 4 key rotation (`FORMAT.ko.md` §11 + §7.6): switches to `new_cipher` (`key_no`),
    /// rebuilds the active image encrypted under the new key, and wipes the old generation file.
    pub fn rotate_key(&mut self, new_cipher: C) -> Result<(), Error> {
        self.may_write()?;
        if new_cipher.cipher_id() != self.cipher.cipher_id() {
            return Err(Error::InvalidInput("cannot change cipher_id during key rotation"));
        }
        self.flush_background()?;
        self.cipher = new_cipher;
        self.purge = 1;
        self.flush_background()?;
        Ok(())
    }

    fn load_verified_block(
        &mut self, file: usize, kind: u8, block_no: u32, table: u32, build: Option<crate::format::BuildId>,
    ) -> Result<Vec<u8>, Error> {
        if let Some(hit) = self.cache.get(file as u8, block_no) {
            if parse_block_head_unchecked(hit, kind, block_no, table, build).is_ok() {
                return Ok(hit.to_vec());
            }
        }
        let h = self.heads[file].ok_or(Error::Io(IoError::Io))?;
        let mut raw = read_safe(self.disks[file].as_ref(), h.image_offset(block_no), BLOCK);
        if parse_block_with_cipher(&h, &mut raw, kind, block_no, table, build, &self.cipher).is_err() {
            self.halted = true;
            return Err(Error::Io(IoError::Io));
        }
        let _ = self.cache.insert(&self.env, file as u8, block_no, &raw);
        Ok(raw)
    }

    /// Point lookup merging `LogDelta` with the 16 KiB `BlockCache` (§6.2 restart binary search).
    pub fn get(&mut self, table: u32, key: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        let Some(ov) = self.state.tables.get(&table) else {
            return Ok(None);
        };
        match ov.lookup(key) {
            DeltaLookup::Present(v) => return Ok(Some(v.to_vec())),
            DeltaLookup::Deleted => return Ok(None),
            DeltaLookup::Fallthrough => {}
        }

        let Some(toc_t) = self.toc.tables.get(&table) else {
            return Ok(None);
        };
        let Some(build) = self.toc.build else {
            return Ok(None);
        };
        let Some(leaf_idx) = toc_t.leaf_for_key(key) else {
            return Ok(None);
        };
        let block_no = toc_t.leaves[leaf_idx].block_no;
        let flags = toc_t.flags;
        let img_f = self.image_file;
        let h = self.heads[img_f].ok_or(Error::Io(IoError::Io))?;

        let raw = self.load_verified_block(img_f, BLOCK_LEAF, block_no, table, Some(build))?;
        let val_ref = leaf_lookup(&raw, flags, key).map_err(|_| {
            self.halted = true;
            Error::Io(IoError::Io)
        })?;
        match val_ref {
            None => Ok(None),
            Some(LeafValueRef::Inline(s)) => Ok(Some(s.to_vec())),
            Some(LeafValueRef::Overflow { size, first_block }) => {
                let res = read_overflow_value(&h, build, table, first_block, size, |b| {
                    self.load_verified_block(img_f, BLOCK_OVERFLOW, b, table, Some(build))
                        .map_err(|_| String::from("overflow read error"))
                });
                match res {
                    Ok(v) => Ok(Some(v)),
                    Err(_) => {
                        self.halted = true;
                        Err(Error::Io(IoError::Io))
                    }
                }
            }
        }
    }

    /// Ordered range scan merging active base image leaves with `LogDelta` in ascending key order.
    #[inline]
    pub fn scan<F>(&mut self, table: u32, start: Bound<&[u8]>, end: Bound<&[u8]>, mut visitor: F) -> Result<(), Error>
    where F: FnMut(&[u8], &[u8]) -> ControlFlow<()> {
        self.scan_dyn(table, start, end, &mut visitor)
    }

    fn scan_dyn(&mut self, table: u32, start: Bound<&[u8]>, end: Bound<&[u8]>, visitor: &mut dyn FnMut(&[u8], &[u8]) -> ControlFlow<()>) -> Result<(), Error> {
        let Some(ov) = self.state.tables.get(&table).cloned() else {
            return Ok(());
        };

        let in_start = |k: &[u8]| -> bool {
            match start {
                Bound::Unbounded => true,
                Bound::Included(s) => k >= s,
                Bound::Excluded(s) => k > s,
            }
        };
        let in_end = |k: &[u8]| -> bool {
            match end {
                Bound::Unbounded => true,
                Bound::Included(e) => k <= e,
                Bound::Excluded(e) => k < e,
            }
        };

        // Collect live delta entries in `[start, end]`.
        let delta_entries: Vec<(Vec<u8>, Vec<u8>)> = ov
            .point_ops
            .iter()
            .filter_map(|(k, (p_seq, opt_v))| {
                if *p_seq <= ov.max_del_range_seq(k) {
                    return None;
                }
                let v = opt_v.as_ref()?;
                if in_start(k) && in_end(k) {
                    Some((k.clone(), v.clone()))
                } else {
                    None
                }
            })
            .collect();

        // Fast path when table has no base image leaves.
        let base_leaves: Vec<(u32, u8)> = if ov.base_dropped {
            Vec::new()
        } else if let Some(toc_t) = self.toc.tables.get(&table) {
            let first_idx = match start {
                Bound::Unbounded => 0,
                Bound::Included(s) | Bound::Excluded(s) => {
                    toc_t.leaf_for_key(s).unwrap_or(0)
                }
            };
            let mut list = Vec::new();
            for leaf in &toc_t.leaves[first_idx..] {
                if !in_end(&leaf.first_key) {
                    break;
                }
                list.push((leaf.block_no, toc_t.flags));
            }
            list
        } else {
            Vec::new()
        };

        if base_leaves.is_empty() {
            for (k, v) in &delta_entries {
                if visitor(k, v).is_break() {
                    break;
                }
            }
            return Ok(());
        }

        let img_f = self.image_file;
        let h = self.heads[img_f].ok_or(Error::Io(IoError::Io))?;
        let build = self.toc.build.ok_or(Error::Io(IoError::Io))?;
        let mut d_idx = 0usize;

        for (block_no, flags) in base_leaves {
            let raw = self.load_verified_block(img_f, BLOCK_LEAF, block_no, table, Some(build))?;
            let entries = leaf_decode_all(&raw, flags).map_err(|_| {
                self.halted = true;
                Error::Io(IoError::Io)
            })?;
            for (k, vref) in entries {
                if !in_start(&k) {
                    continue;
                }
                if !in_end(&k) {
                    // Flush remaining delta entries before exiting.
                    while d_idx < delta_entries.len() {
                        if visitor(&delta_entries[d_idx].0, &delta_entries[d_idx].1).is_break() {
                            return Ok(());
                        }
                        d_idx += 1;
                    }
                    return Ok(());
                }
                if ov.hides_base_key(&k) {
                    continue;
                }
                // Emit any delta keys strictly smaller than `k`.
                while d_idx < delta_entries.len() && delta_entries[d_idx].0 < k {
                    if visitor(&delta_entries[d_idx].0, &delta_entries[d_idx].1).is_break() {
                        return Ok(());
                    }
                    d_idx += 1;
                }
                let val = match vref {
                    LeafValueRef::Inline(s) => s.to_vec(),
                    LeafValueRef::Overflow { size, first_block } => read_overflow_value(
                        &h,
                        build,
                        table,
                        first_block,
                        size,
                        |b| {
                            self.load_verified_block(img_f, BLOCK_OVERFLOW, b, table, Some(build))
                                .map_err(|_| String::from("overflow read error"))
                        },
                    )
                    .map_err(|_| {
                        self.halted = true;
                        Error::Io(IoError::Io)
                    })?,
                };
                if visitor(&k, &val).is_break() {
                    return Ok(());
                }
            }
        }

        while d_idx < delta_entries.len() {
            if visitor(&delta_entries[d_idx].0, &delta_entries[d_idx].1).is_break() {
                break;
            }
            d_idx += 1;
        }
        Ok(())
    }

    /// Verifies every block of the current active image.
    pub fn verify_all_blocks(&mut self) -> VerifyReport {
        let f = self.image_file;
        let Some(h) = self.heads[f] else {
            return VerifyReport {
                blocks_checked: 0,
                intact: false,
                why: String::from("no active image header"),
            };
        };
        let img = verify_file_image(&self.env, self.disks[f].as_ref(), f, &h, &mut self.cache, &self.cipher);
        VerifyReport {
            blocks_checked: h.image_blocks,
            intact: img.is_ok(),
            why: img.why,
        }
    }

    // -----------------------------------------------------------------------
    // Write API (§7.3–§7.6, §10)
    // -----------------------------------------------------------------------

    /// Commits one transaction to the active log (`FORMAT.ko.md` §7.3).
    /// A single-fact commit writes ≤ 4 KiB (`8 KiB` with slack) and performs exactly 1 `flush()`.
    pub fn commit(&mut self, ops: &[Op<'_>], info: CommitInfo) -> Result<u64, Error> {
        self.may_write()?;
        self.state.validate_ops(ops)?;
        let payload = pack_transaction(ops, &info)?;
        let is_purge = ops.iter().any(|op| matches!(op, Op::Purge { .. }));
        let is_delete_only = ops.iter().all(|op| matches!(op, Op::Del { .. } | Op::DelRange { .. } | Op::Drop { .. } | Op::Purge { .. }));

        let room_max = usize::from(self.config.max_pages) * PAGE - 96 - self.slack;
        let parts = if self.cipher.cipher_id() == 0 {
            split_payload(&payload, self.config.max_pages, self.slack)
        } else {
            // Conservative upper bound check; ciphertext FMFR splitting happens during `write_encrypted_parts`.
            let mut v = Vec::new();
            let mut a = 0;
            while a < payload.len() { let e = (a + room_max).min(payload.len()); v.push(&payload[a..e]); a = e; }
            v
        };
        let need: u64 = parts.iter().map(|p| (pages_for(p.len(), self.slack) as u64) * (PAGE as u64)).sum();
        let end = u64::from(self.heads[self.x].unwrap().log_bytes) - GUARD;
        if need + (PAGE as u64) > end { return Err(Error::TooLarge); }
        if !is_delete_only { self.keep_room_for_ops(ops)?; }
        if next_commit(self.last, self.heads[self.x].unwrap().session) == 0 { self.start_session()?; }
        if self.at + need + if is_purge { PAGE as u64 } else { 0 } > end || (self.room < SLACK && SLACK <= self.slack) {
            self.switch()?;
        }

        let saved = (self.at, self.number, self.link, self.room);
        let was_fresh = self.fresh;
        self.fresh = false;
        let commit_no = match self.put_payload(&payload, &parts) {
            Ok(n) => n,
            Err(Error::Io(e)) if was_fresh && !e.is_transient_busy() => {
                (self.at, self.number, self.link, self.room) = saved;
                self.leave_log()?;
                self.put_payload(&payload, &parts)?
            }
            Err(e) => return Err(e),
        };

        // Durable on disk — now update in-memory state.
        self.state.apply_ops(ops)?;
        self.record_delta_growth(ops);
        if self.building.is_some() {
            self.post_base_ops
                .push(ops.iter().map(op_to_owned).collect());
        }
        self.last = commit_no;
        self.unsealed = true;

        if is_purge {
            let _ = self.seal()?;
            self.purge = 1;
        }
        Ok(commit_no)
    }

    fn put_payload(&mut self, full: &[u8], plain_parts: &[&[u8]]) -> Result<u64, Error> {
        let number = next_commit(self.last, self.heads[self.x].unwrap().session);
        if number == 0 { return Err(Error::Refused("session commit counter exhausted")); }
        if self.cipher.cipher_id() == 0 {
            for (idx, p) in plain_parts.iter().enumerate() {
                let flags = if idx + 1 == plain_parts.len() { FRAME_FLAG_LAST } else { 0 };
                self.write_frame(FRAME_DATA, flags, number, (idx + 1) as u16, p)?;
            }
            return Ok(number);
        }
        // §11: FMFR interior-page splitting MUST be enforced on the ciphertext!
        let room_max = usize::from(self.config.max_pages) * PAGE - 96 - self.slack;
        let (mut at, mut part_no) = (0usize, 1u16);
        while at < full.len() {
            let mut end = (at + room_max).min(full.len());
            let mut flags = if end == full.len() { FRAME_FLAG_LAST } else { 0 };
            let h = self.heads[self.x].unwrap();
            let (mut data, mut mark) = pack_frame_with_cipher(&h, FRAME_DATA, flags, self.number + 1, number, part_no, self.link, &full[at..end], self.slack, &self.cipher)?;
            let mut p = PAGE;
            while p < data.len() {
                if p + 4 <= data.len() && data[p..p + 4] == FRAME_MAGIC {
                    end = at + (p - 96);
                    flags = 0;
                    let res = pack_frame_with_cipher(&h, FRAME_DATA, flags, self.number + 1, number, part_no, self.link, &full[at..end], self.slack, &self.cipher)?;
                    data = res.0; mark = res.1;
                    break;
                }
                p += PAGE;
            }
            let log_limit = u64::from(h.log_bytes) - GUARD;
            if self.at + data.len() as u64 > log_limit { return Err(Error::TooLarge); }
            self.write_durable(self.x, LOG_AT + self.at, &data)?;
            self.at += data.len() as u64; self.number += 1; self.link = mark;
            self.room = data.len() - 96 - (end - at);
            at = end; part_no += 1;
        }
        Ok(number)
    }

    fn write_frame(&mut self, kind: u8, flags: u8, commit: u64, part: u16, payload: &[u8]) -> Result<(), Error> {
        let h = self.heads[self.x].unwrap();
        let frame_slack = if kind == FRAME_DATA { self.slack } else { 0 };
        let (data, mark) = pack_frame_with_cipher(
            &h, kind, flags, self.number + 1, commit, part, self.link, payload, frame_slack, &self.cipher,
        )?;
        self.write_durable(self.x, LOG_AT + self.at, &data)?;
        self.at += data.len() as u64; self.number += 1; self.link = mark;
        self.room = data.len() - 96 - payload.len();
        Ok(())
    }

    /// Writes an empty `SEAL` frame when the latest commit is unsealed (`FORMAT.ko.md` §5.1, §8.3).
    pub fn seal(&mut self) -> Result<bool, Error> {
        if !self.unsealed {
            return Ok(false);
        }
        let end = u64::from(self.heads[self.x].unwrap().log_bytes) - GUARD;
        if self.at + (PAGE as u64) > end {
            return Ok(false);
        }
        self.write_frame(FRAME_SEAL, FRAME_FLAG_LAST, self.last, 1, &[])?;
        self.unsealed = false;
        Ok(true)
    }

    /// Orderly close: seals the last commit (or switches if log is full) so no commit is left
    /// unprotected against a subsequent bad sector (`FORMAT.ko.md` §8.3).
    pub fn close(&mut self) -> Result<(), Error> {
        while self.unsealed && !self.halted && !self.read_only {
            if self.seal()? {
                break;
            }
            match self.switch() {
                Ok(()) => break,
                Err(Error::Wait) => {
                    self.step_background(16)?;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn leave_log(&mut self) -> Result<(), Error> {
        self.halted = false;
        self.start_session()?;
        let old_x = self.x;
        while self.x == old_x {
            match self.switch() {
                Ok(()) => break,
                Err(Error::Wait) => {
                    self.step_background(16)?;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Section 7.4: Switch, Background Image Build, & Production Features #1–#3
    // -----------------------------------------------------------------------

    fn switch(&mut self) -> Result<(), Error> {
        let blocking_after = self
            .after
            .iter()
            .any(|w| !matches!(w, BgWork::Retire | BgWork::RestoreSpare));
        if self.building.is_some() || blocking_after || self.purge == 1 {
            return Err(Error::Wait);
        }
        if self.check_active_image()? == ImageHealth::Repairing {
            return Err(Error::Wait);
        }
        let snapshot = self.state.clone();
        let base = self.last;
        self.begin_switch(snapshot, base)
    }

    fn begin_switch(&mut self, base_state: OverlayState, base: u64) -> Result<(), Error> {
        let x = self.x;
        let y = 1 - x;
        let hx = self.heads[x].unwrap();
        let wiping = if self.purge == 2 { FLAG_WIPING } else { 0 };
        let new_nonce = self.random_16()?;
        let new_gen = hx
            .generation
            .checked_add(1)
            .ok_or(Error::Refused("generation counter exhausted"))?;

        // Reserve room on `y` BEFORE writing `y`'s BUILDING header (§7.4-2).
        let bound = self.fast_or_exact_bound(&base_state);
        self.reserve(&[y], bound)?;

        if self.heads[y].is_none() {
            let mut h_y = hx;
            h_y.file_no = y as u8;
            h_y.seq = 0;
            self.heads[y] = Some(h_y);
        }
        let key_no = self.cipher.key_no();
        let cipher_id = self.cipher.cipher_id();
        self.put_header(y, |h| {
            h.state = STATE_BUILDING;
            h.generation = new_gen;
            h.base = base;
            h.session = hx.session;
            h.session_at = 0;
            h.log_nonce = new_nonce;
            h.session_nonce = hx.session_nonce;
            h.flags = (hx.flags & FLAG_REBUILDABLE) | wiping;
            h.cipher = cipher_id;
            h.key_no = key_no;
            h.need &= !NEED_INCREMENTAL;
            h.clear_image();
        })?;

        self.x = y;
        self.at = 0;
        self.number = 0;
        self.link = self.heads[y].unwrap().root_link();
        self.unsealed = false;
        self.room = PAGE;
        self.post_base_ops.clear();
        self.building = Some(BuildingJob {
            base_state,
            prepared: None,
        });
        self.after = work_after(&self.heads[y].unwrap());
        self.purge = 0;
        Ok(())
    }

    /// §7.4 step 1 + Production Feature #2: before overwriting `1 - x`, verify `x`'s image
    /// directly against DISK (bypassing `self.cache` so on-disk media bit-rot is always caught!).
    /// If a block is damaged on disk AND we hold its verified 16 KiB copy in `self.cache`,
    /// attempt an in-place rewrite + flush + read-back verification before falling back to §9.2!
    fn check_active_image(&mut self) -> Result<ImageHealth, Error> {
        let x = self.x;
        let hx = self.heads[x].unwrap();
        let flen = file_size(self.disks[x].as_ref());
        let img = verify_image_with_cipher(&hx, flen, |b| {
            read_safe(self.disks[x].as_ref(), hx.image_offset(b), BLOCK)
        }, |_, _| {}, &self.cipher);
        if img.is_ok() {
            return Ok(ImageHealth::Good);
        }

        // Production Feature #2 (§7.4-1): in-place repair rewrite from resident cache (unencrypted only).
        if self.config.may_inline_repair && !self.read_only && self.cipher.cipher_id() == 0 {
            let mut repaired_any = false;
            for b in 0..hx.image_blocks {
                let Some(cached) = self.cache.peek(x as u8, b).map(|s| s.to_vec()) else {
                    continue;
                };
                // Check whether disk disagrees with our verified cached copy.
                let on_disk = read_safe(self.disks[x].as_ref(), hx.image_offset(b), BLOCK);
                if on_disk == cached {
                    continue;
                }
                // Verify cached copy matches this header's generation/session before trusting it.
                let kind = cached[4];
                let table = u32::from_le_bytes([cached[12], cached[13], cached[14], cached[15]]);
                if parse_block(&hx, &cached, kind, b, table, None).is_err() {
                    continue;
                }
                if self.write_durable(x, hx.image_offset(b), &cached).is_ok() {
                    let check_back = read_safe(self.disks[x].as_ref(), hx.image_offset(b), BLOCK);
                    if check_back == cached {
                        self.inline_repairs = self.inline_repairs.saturating_add(1);
                        repaired_any = true;
                    }
                } else {
                    self.halted = false;
                }
            }
            if repaired_any {
                let flen2 = file_size(self.disks[x].as_ref());
                let recheck = verify_image_with_cipher(&hx, flen2, |b| {
                    read_safe(self.disks[x].as_ref(), hx.image_offset(b), BLOCK)
                }, |_, _| {}, &self.cipher);
                if recheck.is_ok() {
                    return Ok(ImageHealth::Good);
                }
            }
        }

        // Fallback to §9.2 previous-generation repair.
        let log_size = self.heads.iter().flatten().map(|h| h.log_bytes as usize).max().unwrap_or(0);
        let logs = [read_safe(self.disks[0].as_ref(), LOG_AT, log_size), read_safe(self.disks[1].as_ref(), LOG_AT, log_size)];
        if let Some(src_img) = try_repair_source(&self.env, &self.disks, &self.heads, &logs, x, &mut self.cache, &self.cipher, self.config.may_repair) {
            let old_h = self.heads[1 - x].unwrap();
            let src_toc = src_img.toc.unwrap_or_default();
            let old_log = read_log_with_cipher(&old_h, &logs[1 - x], OverlayState::from_toc(&src_toc), Some(hx.base), &self.cipher);
            if old_log.damage.is_empty() {
                let x_log = read_log_with_cipher(&hx, &logs[x], old_log.state.clone(), None, &self.cipher);
                self.post_base_ops = x_log.commits.into_iter().map(|c| c.ops).collect();

                self.settle(1 - x)?;
                self.put_header(x, |h| {
                    h.state = STATE_BUILDING;
                    h.clear_image();
                })?;
                self.image_file = 1 - x;
                self.toc = src_toc;
                self.building = Some(BuildingJob {
                    base_state: old_log.state,
                    prepared: None,
                });
                self.after = work_after(&self.heads[x].unwrap());
                return Ok(ImageHealth::Repairing);
            }
        }

        Ok(ImageHealth::Bad)
    }

    /// Executes one bounded step of background maintenance (`FORMAT.ko.md` §7.4–§7.6).
    pub fn step_background(&mut self, budget_blocks: usize) -> Result<BgProgress, Error> {
        self.may_write()?;
        let budget = budget_blocks.max(1);

        if self.building.is_some() {
            self.drive_image_build(budget)?;
            return Ok(BgProgress::Progressed);
        }
        if let Some(&next_work) = self.after.first() {
            self.follow_image(next_work)?;
            return Ok(BgProgress::Progressed);
        }
        if self.purge == 1 {
            if self.check_active_image()? != ImageHealth::Repairing {
                self.wipe_file(1 - self.x)?;
                self.purge = 2;
            }
            return Ok(BgProgress::Progressed);
        }
        let half_log = u64::from(self.heads[self.x].unwrap().log_bytes) / 2;
        if self.purge == 2 || self.at > half_log {
            match self.switch() {
                Ok(()) | Err(Error::Wait) => {}
                Err(e) => return Err(e),
            }
            return Ok(BgProgress::Progressed);
        }
        Ok(BgProgress::Idle)
    }

    /// Runs background work until idle.
    pub fn flush_background(&mut self) -> Result<(), Error> {
        while self.step_background(64)? == BgProgress::Progressed {}
        Ok(())
    }

    fn drive_image_build(&mut self, budget_blocks: usize) -> Result<(), Error> {
        let x = self.x;
        let hx = self.heads[x].unwrap();

        let has_prepared = self
            .building
            .as_ref()
            .is_some_and(|j| j.prepared.is_some());

        if !has_prepared {
            let base_state = self.building.as_ref().unwrap().base_state.clone();
            let bound = self.fast_or_exact_bound(&base_state);
            self.reserve(&[x], bound)?;
            let (fields, new_toc, written, skipped, reused) = self.stream_write_image(x, &hx, &base_state)?;
            self.skipped_bad_blocks = self.skipped_bad_blocks.saturating_add(u64::from(skipped));
            self.incremental_reused_blocks = self.incremental_reused_blocks.saturating_add(reused);
            self.flush_file(x)?;
            if let Some(job) = self.building.as_mut() {
                job.prepared = Some(PreparedBuild { fields, toc: new_toc, written, next_confirm_idx: 0, used_incremental: reused > 0 });
            }
            return Ok(());
        }

        let (done, fields, new_toc, used_inc) = {
            let job = self.building.as_mut().unwrap();
            let prep = job.prepared.as_mut().unwrap();
            let start = prep.next_confirm_idx;
            let end = (start + budget_blocks).min(prep.written.len());
            for &(bno, want_crc, want_sum) in &prep.written[start..end] {
                let raw = read_safe(self.disks[x].as_ref(), hx.image_offset(bno), BLOCK);
                if raw.len() != BLOCK || u32::from_le_bytes([raw[28], raw[29], raw[30], raw[31]]) != want_crc || hx.sum(&raw[32..]) != want_sum {
                    self.halted = true;
                    return Err(Error::Io(IoError::Io));
                }
            }
            prep.next_confirm_idx = end;
            if end >= prep.written.len() { (true, prep.fields, prep.toc.clone(), prep.used_incremental) }
            else { (false, ImageFields::default(), ParsedToc::empty(), false) }
        };

        if done {
            let lossy_flag = if self.lossy { FLAG_LOSSY } else { 0 };
            self.put_header(x, |h| {
                h.state = STATE_ACTIVE;
                h.flags |= lossy_flag;
                if used_inc { h.need |= NEED_INCREMENTAL; } else { h.need &= !NEED_INCREMENTAL; }
                h.image_blocks = fields.image_blocks; h.toc_block = fields.toc_block;
                h.toc_bytes = fields.toc_bytes; h.toc_crc = fields.toc_crc; h.rows = fields.rows;
            })?;
            self.finish_activation(x, new_toc, fields.image_blocks)?;
        }
        Ok(())
    }

    fn finish_activation(
        &mut self,
        new_active: usize,
        new_toc: ParsedToc,
        new_image_blocks: u32,
    ) -> Result<(), Error> {
        let old_image_file = self.image_file;
        if old_image_file != new_active {
            self.cache.invalidate_file(old_image_file as u8);
        }
        self.cache.invalidate_file(new_active as u8);
        self.image_file = new_active;
        self.toc = new_toc;
        self.damaged_leaves.clear();
        self.damaged_rows.clear();

        // Rebase `self.state` cleanly onto the new image + commits written to `new_active`'s log.
        let mut rebased = OverlayState::from_toc(&self.toc);
        let pending = core::mem::take(&mut self.post_base_ops);
        for ops in pending {
            rebased.apply_owned_ops(&ops)?;
        }
        self.state = rebased;
        self.building = None;
        self.lossy = false;
        self.base_bound_blocks = new_image_blocks.max(1);
        self.delta_added_bytes = self.state.approx_bytes();
        self.delta_added_ovf = 0;
        Ok(())
    }

    /// Streams merged `(base image + overlay)` rows directly to `target_file`'s image region.
    fn stream_write_image(
        &mut self, target_file: usize, target_h: &Header, overlay: &OverlayState,
    ) -> Result<(ImageFields, ParsedToc, Vec<(u32, u32, u64)>, u32, u64), Error> {
        let table_metas: Vec<(u32, u8, String)> = overlay.tables.values().map(|t| (t.id, t.flags, t.name.clone())).collect();
        if table_metas.is_empty() {
            let (mut cur_blk, fields, toc) = build_empty_image_with_cipher(target_h, &self.cipher);
            let (mut bno, mut skipped) = (0u32, 0u32);
            loop {
                if bno > 0 {
                    pack_block_into_with_cipher(target_h, crate::format::BLOCK_TOC, bno, 0, &[0u8], 0, 0, &mut cur_blk, &self.cipher)?;
                }
                match self.write_raw_retry(target_file, target_h.image_offset(bno), &cur_blk[..]) {
                    Ok(()) => {
                        let stored_crc = u32::from_le_bytes([cur_blk[28], cur_blk[29], cur_blk[30], cur_blk[31]]);
                        let mut f2 = fields;
                        f2.image_blocks = bno + 1; f2.toc_block = bno;
                        f2.toc_crc = crate::format::toc_crc(target_h, &cur_blk[64..65]);
                        return Ok((f2, toc, vec![(bno, stored_crc, target_h.sum(&cur_blk[32..]))], skipped, 0));
                    }
                    Err(Error::Io(e)) if !e.is_transient_busy() && e != IoError::NoSpace && skipped < MAX_BAD_BLOCK_SKIPS => {
                        bno += 1; skipped += 1; self.reserve(&[target_file], bno + 1)?;
                    }
                    Err(e) => { self.halted = true; return Err(e); }
                }
            }
        }

        let (src_file, src_h, src_toc) = (self.image_file, self.heads[self.image_file], self.toc.clone());
        let (damaged_leaves, damaged_rows) = (self.damaged_leaves.clone(), self.damaged_rows.clone());
        let allow_incremental = src_h.is_some_and(|sh| {
            u64::from(sh.image_blocks) * (BLOCK as u64) >= self.config.incremental_threshold_bytes
                && sh.key_no == target_h.key_no
        }) && damaged_leaves.is_empty() && damaged_rows.is_empty() && self.purge == 0;

        debug_assert_ne!(src_file, target_file);
        let mut target_disk = self.disks[target_file].take();
        let patience = self.config.busy_patience;
        let mut bytes_written_local = 0u64;
        let mut reserved_blocks = file_size(target_disk.as_ref()).saturating_sub(LOG_AT + u64::from(target_h.log_bytes) + PAGE as u64) / (BLOCK as u64);

        let load_src_block = |env: &E, disks: &[Option<E::Disk>; 2], cache: &mut BlockCache, cipher: &C, sh: &Header, kind: u8, bno: u32, tid: u32, build: Option<crate::format::BuildId>| -> Result<Vec<u8>, Error> {
            if let Some(hit) = cache.get(src_file as u8, bno) {
                if parse_block_head_unchecked(hit, kind, bno, tid, build).is_ok() { return Ok(hit.to_vec()); }
            }
            let mut r = read_safe(disks[src_file].as_ref(), sh.image_offset(bno), BLOCK);
            parse_block_with_cipher(sh, &mut r, kind, bno, tid, build, cipher).map_err(|_| Error::Io(IoError::Io))?;
            let _ = cache.insert(env, src_file as u8, bno, &r);
            Ok(r)
        };

        let env_ref = &self.env;
        let disks_ref = &self.disks;
        let cache_ref = &mut self.cache;
        let cipher_ref = &self.cipher;

        let res = build_image_streaming_with_cipher(
            target_h,
            &table_metas,
            cipher_ref,
            |table_id| -> Result<Option<(u64, Vec<ReusedLeaf>)>, Error> {
                if !allow_incremental { return Ok(None); }
                let ov = &overlay.tables[&table_id];
                if ov.base_dropped || !ov.point_ops.is_empty() || !ov.del_ranges.is_empty() { return Ok(None); }
                let (Some(sh), Some(build), Some(toc_t)) = (src_h, src_toc.build, src_toc.tables.get(&table_id)) else { return Ok(None); };
                if toc_t.leaves.is_empty() { return Ok(None); }
                let mut out = Vec::with_capacity(toc_t.leaves.len());
                for leaf in &toc_t.leaves {
                    let mut raw = read_safe(disks_ref[src_file].as_ref(), sh.image_offset(leaf.block_no), BLOCK);
                    let head = parse_block_with_cipher(&sh, &mut raw, BLOCK_LEAF, leaf.block_no, table_id, Some(build), cipher_ref)
                        .map_err(|_| Error::Io(IoError::Io))?;
                    if (toc_t.flags & TABLE_HAS_VALUES) != 0 {
                        let entries = leaf_decode_all(&raw, toc_t.flags).map_err(|_| Error::Io(IoError::Io))?;
                        if entries.iter().any(|(_, v)| matches!(v, LeafValueRef::Overflow { .. })) { return Ok(None); }
                    }
                    out.push(ReusedLeaf { first_key: leaf.first_key.clone(), rows: head.rows, restarts: head.restarts, body: raw[64..64 + (head.used as usize)].to_vec() });
                }
                Ok(Some((toc_t.row_count, out)))
            },
            |table_id, emit_row| -> Result<(), Error> {
                let ov = &overlay.tables[&table_id];
                let delta_rows: Vec<(&[u8], &[u8])> = ov.point_ops.iter()
                    .filter_map(|(k, (p_seq, opt_v))| (*p_seq > ov.max_del_range_seq(k)).then(|| opt_v.as_deref().map(|v| (k.as_slice(), v))).flatten())
                    .collect();
                let mut d_idx = 0usize;
                if !ov.base_dropped {
                    if let (Some(sh), Some(build), Some(toc_t)) = (src_h, src_toc.build, src_toc.tables.get(&table_id)) {
                        for leaf in &toc_t.leaves {
                            if damaged_leaves.contains(&(table_id, leaf.block_no)) { continue; }
                            let raw = load_src_block(env_ref, disks_ref, cache_ref, cipher_ref, &sh, BLOCK_LEAF, leaf.block_no, table_id, Some(build))?;
                            let entries = leaf_decode_all(&raw, toc_t.flags).map_err(|_| Error::Io(IoError::Io))?;
                            for (k, vref) in entries {
                                if damaged_rows.contains(&(table_id, k.clone())) || ov.hides_base_key(&k) { continue; }
                                while d_idx < delta_rows.len() && delta_rows[d_idx].0 < k.as_slice() {
                                    emit_row(delta_rows[d_idx].0, delta_rows[d_idx].1)?; d_idx += 1;
                                }
                                match vref {
                                    LeafValueRef::Inline(s) => emit_row(&k, s)?,
                                    LeafValueRef::Overflow { size, first_block } => {
                                        let v = read_overflow_value(&sh, build, table_id, first_block, size, |b| {
                                            load_src_block(env_ref, disks_ref, cache_ref, cipher_ref, &sh, BLOCK_OVERFLOW, b, table_id, Some(build))
                                                .map_err(|_| String::from("overflow read error"))
                                        }).map_err(|_| Error::Io(IoError::Io))?;
                                        emit_row(&k, &v)?;
                                    }
                                }
                            }
                        }
                    }
                }
                while d_idx < delta_rows.len() { emit_row(delta_rows[d_idx].0, delta_rows[d_idx].1)?; d_idx += 1; }
                Ok(())
            },
            |bno, blk| -> Result<bool, Error> {
                // Ensure room for skipped blocks (leaving the trailing guard page zeroed).
                let need_end = target_h.image_offset(bno) + (BLOCK as u64) + (PAGE as u64);
                if need_end > MAX_FILE {
                    return Err(Error::Full);
                }
                if u64::from(bno) + 1 > reserved_blocks {
                    // Extend file by 1 block + guard page on bad-block skip.
                    let cur_len = file_size(target_disk.as_ref());
                    if need_end > cur_len {
                        let pad = vec![0u8; (need_end - cur_len) as usize];
                        if let Some(d) = target_disk.as_mut() {
                            if let Err(e) = d.write_at(cur_len, &pad) {
                                if e == IoError::NoSpace {
                                    return Err(Error::Full);
                                }
                                return Err(Error::Io(e));
                            }
                        }
                    }
                    reserved_blocks = u64::from(bno) + 1;
                }
                let mut failed = 0u32;
                let mut busy = 0u32;
                loop {
                    let wr = match target_disk.as_mut() {
                        Some(d) => d.write_at(target_h.image_offset(bno), blk),
                        None => Err(IoError::Io),
                    };
                    match wr {
                        Ok(()) => {
                            bytes_written_local =
                                bytes_written_local.saturating_add(BLOCK as u64);
                            return Ok(true);
                        }
                        Err(e) if e.is_transient_busy() => {
                            busy += 1;
                            if busy >= patience {
                                return Err(Error::Io(e));
                            }
                        }
                        Err(IoError::NoSpace) => return Err(Error::Full),
                        Err(e) => {
                            failed += 1;
                            if failed >= 3 {
                                // §6.4: signal builder to skip this permanently unwritable block!
                                let _ = e;
                                return Ok(false);
                            }
                        }
                    }
                }
            },
            MAX_BAD_BLOCK_SKIPS,
        );

        self.disks[target_file] = target_disk;
        self.bytes_written = self.bytes_written.saturating_add(bytes_written_local);
        match res {
            Ok(ok) => Ok(ok),
            Err(Error::Full) => Err(Error::Full),
            Err(e) => {
                self.halted = true;
                Err(e)
            }
        }
    }

    fn follow_image(&mut self, what: BgWork) -> Result<(), Error> {
        let x = self.x;
        let y = 1 - x;
        match what {
            BgWork::Wipe => {
                let health = self.check_active_image()?;
                if health == ImageHealth::Repairing {
                    // Old file `y` is needed to repair `x`; do not wipe it yet!
                    return Ok(());
                }
                self.wipe_file(y)?;
                if health == ImageHealth::Bad {
                    // Active image on disk is bad and could not be repaired from `y`;
                    // switch back to build a fresh copy in `y` then wipe `x` (§7.6).
                    self.after.clear();
                    self.purge = 2;
                    return Ok(());
                }
                self.after.remove(0);
            }
            BgWork::Clear => {
                self.put_header(x, |h| {
                    h.flags &= !FLAG_WIPING;
                })?;
                self.after.remove(0);
                // Production Feature #3 (§7.6): schedule one background switch to restore a
                // healthy spare generation in `1 - x` after purge wiped it to generation 0!
                if self.heads[1 - x].is_some_and(|h| h.generation == 0) {
                    self.after.push(BgWork::RestoreSpare);
                }
            }
            BgWork::Retire => {
                if self.heads[y].is_some_and(|h| h.state != STATE_RETIRED) {
                    self.put_header(y, |h| h.state = STATE_RETIRED)?;
                }
                self.after.remove(0);
            }
            BgWork::RestoreSpare => {
                self.after.remove(0);
                if self.heads[1 - x].is_some_and(|h| h.generation == 0) {
                    let _ = self.switch();
                }
            }
            BgWork::Image | BgWork::Purge => {
                self.after.remove(0);
            }
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Section 7.5: Bulk Import
    // -----------------------------------------------------------------------

    /// Commits a transaction of arbitrary size directly as a new image (`FORMAT.ko.md` §7.5).
    pub fn bulk_import(&mut self, ops: &[Op<'_>], info: CommitInfo) -> Result<u64, Error> {
        self.may_write()?;
        crate::format::check_info(&info)?;
        if ops.iter().any(|op| matches!(op, Op::Purge { .. })) {
            return Err(Error::Refused("a purge must go through the log"));
        }
        // Optional `RestoreSpare` does not block `bulk_import` since bulk_import switches files.
        let blocking_after = self.after.iter().any(|w| *w != BgWork::RestoreSpare);
        if self.building.is_some() || blocking_after || self.purge != 0 {
            return Err(Error::Wait);
        }
        self.after.clear();
        self.state.validate_ops(ops)?;

        let mut next_state = self.state.clone();
        next_state.apply_ops(ops)?;
        let need = self.exact_image_bound(&next_state);
        self.reserve(&[0, 1], need)?;

        if next_commit(self.last, self.heads[self.x].unwrap().session) == 0 {
            self.start_session()?;
        }
        let number = next_commit(self.last, self.heads[self.x].unwrap().session);
        if number == 0 {
            return Err(Error::Refused("session commit counter exhausted"));
        }
        if self.check_active_image()? == ImageHealth::Repairing {
            return Err(Error::Wait);
        }

        let old_base = self.last;
        self.begin_switch(next_state.clone(), old_base)?;
        let x = self.x;
        let hx = self.heads[x].unwrap();
        let (fields, new_toc, written, skipped, reused) = self.stream_write_image(x, &hx, &next_state)?;
        self.skipped_bad_blocks = self.skipped_bad_blocks.saturating_add(u64::from(skipped));
        self.incremental_reused_blocks = self.incremental_reused_blocks.saturating_add(reused);
        self.flush_file(x)?;

        // Read-back confirmation (§7.5).
        for &(bno, want_crc, want_sum) in &written {
            let raw = read_safe(self.disks[x].as_ref(), hx.image_offset(bno), BLOCK);
            if raw.len() != BLOCK || u32::from_le_bytes([raw[28], raw[29], raw[30], raw[31]]) != want_crc || hx.sum(&raw[32..]) != want_sum {
                self.halted = true;
                return Err(Error::Io(IoError::Io));
            }
        }

        self.put_header(x, |h| {
            h.state = STATE_ACTIVE;
            h.base = number;
            if reused > 0 { h.need |= NEED_INCREMENTAL; } else { h.need &= !NEED_INCREMENTAL; }
            h.image_blocks = fields.image_blocks; h.toc_block = fields.toc_block;
            h.toc_bytes = fields.toc_bytes; h.toc_crc = fields.toc_crc; h.rows = fields.rows;
        })?;
        self.last = number;
        self.link = self.heads[x].unwrap().root_link();
        self.finish_activation(x, new_toc, fields.image_blocks)?;
        Ok(number)
    }

    // -----------------------------------------------------------------------
    // Section 7.6: Purge Wipe & Unwiped Audit
    // -----------------------------------------------------------------------

    fn wipe_file(&mut self, file: usize) -> Result<(), Error> {
        if self.heads[file].is_some_and(|h| h.generation > 0) {
            self.retire_empty(file)?;
        }
        self.cache.invalidate_file(file as u8);
        let len = file_size(self.disks[file].as_ref());
        let zeros = vec![0u8; ZERO_CHUNK];
        let mut at = LOG_AT;
        while at < len {
            let n = (ZERO_CHUNK as u64).min(len - at) as usize;
            if self.write_raw_retry(file, at, &zeros[..n]).is_err() {
                // Sector-by-sector fallback so a single dead sector doesn't abort wiping the rest.
                let mut p = at;
                let chunk_end = at + n as u64;
                while p < chunk_end {
                    let step = (SECTOR as u64).min(chunk_end - p) as usize;
                    let _ = self.write_raw_retry(file, p, &zeros[..step]);
                    p += step as u64;
                }
            }
            at += n as u64;
        }
        let _ = self.flush_file(file);
        self.halted = false;
        Ok(())
    }

    /// Returns `(file, offset)` of every non-zero sector outside live data after a purge (§7.6-6).
    pub fn unwiped(&mut self) -> Result<Vec<(usize, u64)>, Error> {
        if self.building.is_some()
            || self.heads[self.x].is_some_and(|h| (h.flags & FLAG_WIPING) != 0)
        {
            return Err(Error::Wait);
        }
        let log_size = self
            .heads
            .iter()
            .flatten()
            .map(|h| h.log_bytes as usize)
            .max()
            .unwrap_or(0);
        let logs = [
            read_safe(self.disks[0].as_ref(), LOG_AT, log_size),
            read_safe(self.disks[1].as_ref(), LOG_AT, log_size),
        ];

        let mut out = Vec::new();
        for f in 0..2 {
            let covered = self.sectors_in_use(f, &logs[f]);
            let len = file_size(self.disks[f].as_ref());
            let mut p = LOG_AT;
            while p < len {
                if !covered.contains(&p) {
                    let sec = read_safe(self.disks[f].as_ref(), p, SECTOR);
                    if sec.iter().any(|&b| b != 0) {
                        out.push((f, p));
                    }
                }
                p += SECTOR as u64;
            }
        }
        Ok(out)
    }

    fn sectors_in_use(&mut self, file: usize, log: &[u8]) -> BTreeSet<u64> {
        let mut out = BTreeSet::new();
        let Some(h) = self.heads[file] else {
            return out;
        };
        if h.generation == 0 {
            return out;
        }
        let img = verify_file_image(&self.env, self.disks[file].as_ref(), file, &h, &mut self.cache, &self.cipher);
        let toc = img.toc.clone().unwrap_or_default();
        let lr = read_log_with_cipher(&h, log, OverlayState::from_toc(&toc), None, &self.cipher);
        for sf in scan_frames(&h, log) {
            if sf.offset < lr.at {
                let end = sf.offset + 96 + u64::from(sf.head.payload_bytes);
                let mut p = sf.offset;
                while p < end {
                    out.insert(LOG_AT + p);
                    p += SECTOR as u64;
                }
            }
        }
        for b in 0..img.used.limit() {
            if img.used.is_used(b) {
                let base_off = h.image_offset(b);
                let mut p = 0u64;
                while p < BLOCK as u64 {
                    out.insert(base_off + p);
                    p += SECTOR as u64;
                }
            }
        }
        out
    }

    // -----------------------------------------------------------------------
    // Section 10: Room Reservation & Fast/Exact Image Bound
    // -----------------------------------------------------------------------

    fn record_delta_growth(&mut self, ops: &[Op<'_>]) {
        for op in ops {
            if let Op::Put { key, value, .. } = *op {
                let (r, o) = row_bound_contrib(key.len(), value.len());
                self.delta_added_bytes = self.delta_added_bytes.saturating_add(r);
                self.delta_added_ovf = self.delta_added_ovf.saturating_add(o);
            }
        }
    }

    fn fast_bound_with_ops(&self, ops: &[Op<'_>]) -> u32 {
        let mut extra_bytes = self.delta_added_bytes;
        let mut extra_ovf = self.delta_added_ovf;
        for op in ops {
            if let Op::Put { key, value, .. } = *op {
                let (r, o) = row_bound_contrib(key.len(), value.len());
                extra_bytes = extra_bytes.saturating_add(r);
                extra_ovf = extra_ovf.saturating_add(o);
            }
        }
        // Conservative additive upper bound on top of current active image blocks.
        let extra_leaves = extra_bytes / (crate::format::BODY / 2) + 2;
        let extra_toc = (extra_leaves * 1034) / crate::format::BODY + 2;
        self.base_bound_blocks
            .saturating_add(extra_ovf as u32)
            .saturating_add(extra_leaves as u32)
            .saturating_add(extra_toc as u32)
    }

    fn keep_room_for_ops(&mut self, ops: &[Op<'_>]) -> Result<(), Error> {
        let fast = self.fast_bound_with_ops(ops);
        if self.find_room(&[0, 1], fast).is_ok() {
            // Fast path: room already reserved or easily fits without scanning the image!
            return self.reserve(&[0, 1], fast);
        }
        // Tight-space fallback: compute exact §10 image_bound so we never reject a valid commit.
        let mut next = self.state.clone();
        next.apply_ops(ops)?;
        let exact = self.exact_image_bound(&next);
        self.reserve(&[0, 1], exact)
    }

    fn fast_or_exact_bound(&mut self, state: &OverlayState) -> u32 {
        let fast = self.fast_bound_with_ops(&[]);
        if self.find_room(&[0, 1], fast).is_ok() {
            fast
        } else {
            self.exact_image_bound(state)
        }
    }

    fn exact_image_bound(&mut self, state: &OverlayState) -> u32 {
        let mut per_table: Vec<(usize, usize, usize)> = Vec::with_capacity(state.tables.len());
        let src_file = self.image_file;
        let src_h = self.heads[src_file];
        let src_toc = self.toc.clone();

        for (&table_id, ov) in &state.tables {
            let mut size = 0usize;
            let mut most = 0usize;
            let mut ovf = 0usize;

            if !ov.base_dropped {
                if let (Some(_sh), Some(toc_t)) = (src_h, src_toc.tables.get(&table_id)) {
                    for leaf in &toc_t.leaves {
                        if self.damaged_leaves.contains(&(table_id, leaf.block_no)) {
                            continue;
                        }
                        let raw = match self.load_verified_block(src_file, BLOCK_LEAF, leaf.block_no, table_id, src_toc.build) {
                            Ok(r) => r,
                            Err(_) => continue,
                        };
                        if let Ok(entries) = leaf_decode_all(&raw, toc_t.flags) {
                            for (k, vref) in entries {
                                if self.damaged_rows.contains(&(table_id, k.clone()))
                                    || ov.hides_base_key(&k)
                                {
                                    continue;
                                }
                                let vlen = match vref {
                                    LeafValueRef::Inline(s) => s.len(),
                                    LeafValueRef::Overflow { size, .. } => size,
                                };
                                let (r, o) = row_bound_contrib(k.len(), vlen);
                                size += r;
                                most = most.max(r);
                                ovf += o;
                            }
                        }
                    }
                }
            }
            for (k, (p_seq, opt_v)) in &ov.point_ops {
                if *p_seq <= ov.max_del_range_seq(k) {
                    continue;
                }
                if let Some(v) = opt_v {
                    let (r, o) = row_bound_contrib(k.len(), v.len());
                    size += r;
                    most = most.max(r);
                    ovf += o;
                }
            }
            per_table.push((size, most, ovf));
        }
        image_bound_from_stats(&per_table)
    }

    fn find_room(&self, files: &[usize], blocks: u32) -> Result<(Vec<usize>, u64), Error> {
        let vol = self.env.volume_info()?;
        let log_bytes = u64::from(self.heads[self.x].unwrap().log_bytes);
        let start = LOG_AT + log_bytes + (PAGE as u64);
        let need_bytes = u64::from(blocks).saturating_mul(BLOCK as u64);
        if start.saturating_add(need_bytes) > MAX_FILE {
            return Err(Error::Full);
        }
        let target_min = start + need_bytes;
        let short: Vec<usize> = files
            .iter()
            .copied()
            .filter(|&f| file_size(self.disks[f].as_ref()) < target_min)
            .collect();
        if short.is_empty() {
            return Ok((Vec::new(), target_min));
        }

        let max_blocks = (MAX_FILE - start) / (BLOCK as u64);
        let padded_blocks = (u64::from(blocks).saturating_mul(5).div_ceil(4)).min(max_blocks);
        let cluster = u64::from(vol.cluster_bytes.max(1));
        let round_cluster = |sz: u64| sz.div_ceil(cluster).saturating_mul(cluster);

        for want_blocks in [padded_blocks, u64::from(blocks)] {
            let end = start + want_blocks * (BLOCK as u64);
            let mut extra = 0u64;
            for &f in &short {
                let cur = round_cluster(file_size(self.disks[f].as_ref()));
                let want = round_cluster(end);
                extra = extra.saturating_add(want.saturating_sub(cur));
            }
            if extra <= vol.free_bytes {
                return Ok((short, end));
            }
        }
        Err(Error::Full)
    }

    fn reserve(&mut self, files: &[usize], blocks: u32) -> Result<(), Error> {
        self.may_write()?;
        let (short, end) = self.find_room(files, blocks)?;
        if short.is_empty() {
            return Ok(());
        }
        let zeros = vec![0u8; ZERO_CHUNK];
        for f in short {
            let mut at = file_size(self.disks[f].as_ref());
            while at < end {
                let n = (ZERO_CHUNK as u64).min(end - at) as usize;
                match self.write_raw_retry(f, at, &zeros[..n]) {
                    Ok(()) => at += n as u64,
                    Err(Error::Io(IoError::NoSpace)) => return Err(Error::Full),
                    Err(e) => return Err(e),
                }
            }
            match self.flush_file(f) {
                Ok(()) => {}
                Err(Error::Io(IoError::NoSpace)) => return Err(Error::Full),
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn new_image_immediately(&mut self) -> Result<(), Error> {
        if self.heads[self.x].is_some_and(|h| h.state == STATE_ACTIVE) {
            if self.purge != 0 || self.heads[self.x].is_some_and(|h| (h.flags & FLAG_WIPING) != 0) {
                self.wipe_file(1 - self.x)?;
                self.purge = 2;
            }
            let snap = self.state.clone();
            let base = self.last;
            self.begin_switch(snap, base)?;
        }
        while self.building.is_some() {
            self.step_background(64)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageHealth {
    Good,
    Repairing,
    Bad,
}

fn op_to_owned(op: &Op<'_>) -> OwnedOp {
    match *op {
        Op::Put { table, key, value } => OwnedOp::Put {
            table,
            key: key.to_vec(),
            value: value.to_vec(),
        },
        Op::Del { table, key } => OwnedOp::Del {
            table,
            key: key.to_vec(),
        },
        Op::DelRange { table, start, end } => OwnedOp::DelRange {
            table,
            start: start.to_vec(),
            end: end.to_vec(),
        },
        Op::Create { table, flags, name } => OwnedOp::Create {
            table,
            flags,
            name: String::from(name),
        },
        Op::Drop { table } => OwnedOp::Drop { table },
        Op::Purge { table, start, end } => OwnedOp::Purge {
            table,
            start: start.to_vec(),
            end: end.to_vec(),
        },
    }
}
