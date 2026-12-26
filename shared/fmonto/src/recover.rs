//! Store open survey (§8.1), damage classification & `Loss` collection (§9.1),
//! automatic previous-generation salvage (§9.2), and surviving-table materialization.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::cache::{leaf_decode_all, BlockCache, LeafValueRef};
use crate::cipher::Cipher;
use crate::delta::{OverlayState, ParsedToc};
use crate::env::{BgWork, Disk, Env};
use crate::error::{Error, Loss, LossKind, LossTableSnapshot, OwnedOp, RecoveredTxn};
use crate::format::{
    fill_unreadable, parse_block_with_cipher, Header, BLOCK, BLOCK_LEAF, BLOCK_MAGIC,
    BLOCK_OVERFLOW, BODY, COPIES, FLAG_LOSSY, FRAME_MAGIC, KNOWN_NEED, LOG_AT, MAX_LOG, MIN_LOG,
    PAGE, SECTOR, STATE_ACTIVE, STATE_BUILDING, STATE_CREATING, STATE_RETIRED,
};
use crate::image::{still_lost, verify_image_with_cipher, VerifiedImage};
use crate::log::{
    extract_transactions_with_cipher, find_gaps, more_gone, read_log_with_cipher, scan_frames,
    work_after, ScannedFrame,
};

/// Safe sector-fallback reader matching `FORMAT.ko.md` §1 (`reference.py:_read`).
/// Unreadable sectors are filled with `fill_unreadable` sentinel bytes that match nothing.
pub fn read_safe<D: Disk>(disk: Option<&D>, offset: u64, len: usize) -> Vec<u8> {
    let Some(d) = disk else {
        return Vec::new();
    };
    let file_len = match d.len() {
        Ok(n) => n,
        Err(_) => return Vec::new(),
    };
    if offset >= file_len || len == 0 {
        return Vec::new();
    }
    let want = (len as u64).min(file_len - offset) as usize;
    let mut buf = vec![0u8; want];
    if let Ok(got) = d.read_at(offset, &mut buf) {
        buf.truncate(got);
        return buf;
    }
    // Fallback: sector-by-sector so one bad sector doesn't mask its neighbours.
    let mut out = Vec::with_capacity(want);
    let mut cur = offset;
    let end = offset + want as u64;
    while cur < end {
        let step = (SECTOR as u64).min(end - cur) as usize;
        let mut sec = [0u8; SECTOR];
        match d.read_at(cur, &mut sec[..step]) {
            Ok(got) => {
                out.extend_from_slice(&sec[..got]);
                if got < step {
                    let mut pad = [0u8; SECTOR];
                    fill_unreadable(&mut pad[..step - got]);
                    out.extend_from_slice(&pad[..step - got]);
                }
            }
            Err(_) => {
                fill_unreadable(&mut sec[..step]);
                out.extend_from_slice(&sec[..step]);
            }
        }
        cur += step as u64;
    }
    out
}

pub fn file_size<D: Disk>(disk: Option<&D>) -> u64 {
    disk.and_then(|d| d.len().ok()).unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreationState {
    None,
    Again,
    Finish,
}

/// Complete result of surveying a store pair (`FORMAT.ko.md` §8.1).
pub struct SurveyResult {
    pub heads: [Option<Header>; 2],
    pub sectors: [[u8; SECTOR]; 2],
    pub chosen: [usize; 2],
    pub logs: [Vec<u8>; 2],
    /// Highest session seen anywhere (headers + frames + bases) — used to pick the next session.
    pub max_session_seen: u32,
    /// Active file index (0 or 1).
    pub active_file: usize,
    /// Active image file index whose `ParsedToc` is loaded (may differ from `active_file` while BUILDING).
    pub image_file: usize,
    pub toc: ParsedToc,
    /// State at `base` of `active_file` (only populated if `active_file` is `BUILDING`).
    pub building_base_state: Option<OverlayState>,
    /// Commits written to `active_file`'s log AFTER `active_file.base` when `BUILDING`.
    pub post_base_commits: Vec<RecoveredTxn>,
    pub bad_leaves: BTreeSet<(u32, u32)>,
    pub bad_rows: BTreeSet<(u32, Vec<u8>)>,
    pub state: OverlayState,
    pub commits: Vec<RecoveredTxn>,
    pub at: u64,
    pub number: u64,
    pub link: u32,
    pub last: u64,
    pub room: usize,
    pub after: Vec<BgWork>,
    pub has_pending_purge: bool,
    pub lossy: bool,
    pub discard: bool,
    pub read_only_header: bool,
    pub loss: Option<Loss>,
}

/// Executes the full §8.1 read-once survey, populating `cache` with verified plaintext 16 KiB blocks.
pub fn survey<E: Env, C: Cipher>(
    env: &E, disks: &mut [Option<E::Disk>; 2], cache: &mut BlockCache, cipher: &C,
    may_repair: bool, older: bool,
) -> Result<SurveyResult, Error> {
    // §8.1: flush first so any buffered dirty pages from a crashed run are reconciled.
    for d in disks.iter_mut().flatten() {
        let _ = d.flush();
    }

    let mut notes: Vec<(LossKind, String)> = Vec::new();
    let mut heads: [Option<Header>; 2] = [None, None];
    let mut sectors: [[u8; SECTOR]; 2] = [[0u8; SECTOR]; 2];
    let mut chosen: [usize; 2] = [1, 1];
    let mut max_session_seen: u32 = 0;

    // Step 1: Load both copies of both headers.
    for f in 0..2 {
        let copies = read_header_copies(disks[f].as_ref())?;
        for (h_opt, _) in &copies {
            if let Some(h) = h_opt {
                max_session_seen = max_session_seen.max(h.session);
            }
        }
        let pick = counting_copy(copies[0].0.as_ref(), copies[1].0.as_ref());
        chosen[f] = pick;
        heads[f] = copies[pick].0;
        sectors[f] = copies[pick].1;
    }

    let mut read_only_header = false;
    for h in heads.iter().flatten() {
        if (h.need & !KNOWN_NEED) != 0 || h.cipher != cipher.cipher_id() {
            return Err(Error::Newer);
        }
        if h.need_write != 0 {
            read_only_header = true;
        }
    }

    match detect_creation(disks, heads[0].as_ref(), heads[1].as_ref()) {
        CreationState::Again => return Err(Error::Unfinished),
        CreationState::Finish => {
            if let Some(h1) = heads[1].as_mut() {
                h1.state = STATE_RETIRED;
            }
        }
        CreationState::None => {}
    }

    // Foreign check: file_no, store_id, log_bytes must agree across present headers.
    let mut seen_store_id: Option<[u8; 16]> = None;
    let mut seen_log_bytes: Option<u32> = None;
    for (f, h_opt) in heads.iter().enumerate() {
        if let Some(h) = h_opt {
            if usize::from(h.file_no) != f {
                return Err(Error::Foreign);
            }
            if let Some(id) = seen_store_id {
                if id != h.store_id {
                    return Err(Error::Foreign);
                }
            } else {
                seen_store_id = Some(h.store_id);
            }
            if let Some(lb) = seen_log_bytes {
                if lb != h.log_bytes {
                    return Err(Error::Foreign);
                }
            } else {
                seen_log_bytes = Some(h.log_bytes);
            }
        }
    }

    // Validate header log_bytes and file size.
    for f in 0..2 {
        let why = match heads[f] {
            None => Some(format!("file {f} has no right header")),
            Some(h)
                if h.log_bytes % 65536 != 0
                    || !(MIN_LOG..=MAX_LOG).contains(&h.log_bytes) =>
            {
                Some(format!("file {f} has a log size that is not allowed"))
            }
            Some(h) if file_size(disks[f].as_ref()) < LOG_AT + u64::from(h.log_bytes) => {
                Some(format!("file {f} is too short"))
            }
            Some(_) => None,
        };
        if let Some(msg) = why {
            heads[f] = None;
            notes.push((LossKind::Header, msg));
        }
    }

    let head_fps: [Option<(u64, u32)>; 2] = [0, 1].map(|f| {
        heads[f].map(|h| {
            let s = &sectors[f];
            let crc = u32::from_le_bytes([s[508], s[509], s[510], s[511]]);
            (h.seq, crc)
        })
    });

    // Load both logs once.
    let log_size = heads
        .iter()
        .flatten()
        .map(|h| h.log_bytes as usize)
        .max()
        .unwrap_or(0);
    let logs = [
        read_safe(disks[0].as_ref(), LOG_AT, log_size),
        read_safe(disks[1].as_ref(), LOG_AT, log_size),
    ];

    let newest_report = compute_newest_session(&heads, &logs);
    max_session_seen = max_session_seen.max(newest_report);

    // Steps 2 & 3: Select starting file `a` and verify its image (with §9.2 repair fallback).
    let mut discard = false;
    let mut start = select_start_file(
        env, disks, &mut heads, &logs, cache, cipher, may_repair, older, &mut notes, &mut discard,
    );

    let Some((a, image)) = start.take() else {
        let (kind, why) = notes.first().cloned().unwrap_or((LossKind::Header, String::from("no usable file")));
        let (behind, missing, unnamed) = collect_given_up(&heads, &logs, &[(0, 0, 1, None), (1, 0, 1, None)], 0, cipher);
        let loss = Loss {
            kind,
            why,
            commit: 0,
            tables: None,
            applied_commits: Vec::new(),
            lost: Vec::new(),
            behind,
            missing,
            unnamed,
            newest: newest_report,
            heads: head_fps,
            older,
        };
        return Ok(SurveyResult {
            heads,
            sectors,
            chosen,
            logs,
            max_session_seen,
            active_file: 0,
            image_file: 0,
            toc: ParsedToc::empty(),
            building_base_state: None,
            post_base_commits: Vec::new(),
            bad_leaves: BTreeSet::new(),
            bad_rows: BTreeSet::new(),
            state: OverlayState::default(),
            commits: Vec::new(),
            at: 0,
            number: 0,
            link: 0,
            last: 0,
            room: PAGE,
            after: Vec::new(),
            has_pending_purge: false,
            lossy: false,
            discard,
            read_only_header,
            loss: Some(loss),
        });
    };

    let toc = image.toc.clone().unwrap_or_default();
    let until = base_of_new_file(&heads, &logs, a, &mut discard, &mut notes);

    // Step 4: Replay log of file `a` (up to `until` if a BUILDING generation sits in `1 - a`).
    let initial_overlay = OverlayState::from_toc(&toc);
    let log_a = read_log_with_cipher(&heads[a].unwrap(), &logs[a], initial_overlay, until, cipher);
    let mut active_file = a;
    let base_state = log_a.state.clone();
    let mut commits = log_a.commits.clone();
    let lost = still_lost(&image.lost, &log_a.commits);

    let mut post_base_commits: Vec<RecoveredTxn> = Vec::new();
    let final_log = if until.is_some() && log_a.damage.is_empty() {
        active_file = 1 - a;
        let log_b = read_log_with_cipher(&heads[active_file].unwrap(), &logs[active_file], base_state.clone(), None, cipher);
        post_base_commits = log_b.commits.clone();
        commits.extend(log_b.commits.iter().cloned());
        log_b
    } else {
        if !log_a.damage.is_empty() && until.is_some() {
            discard = true;
        }
        log_a
    };

    if !final_log.damage.is_empty() {
        notes.push((LossKind::Log, final_log.damage.clone()));
    }

    let lossy = !image.why.is_empty();
    let active_h = heads[active_file].unwrap();
    let building_base_state = if active_h.state == STATE_BUILDING {
        Some(base_state)
    } else {
        None
    };
    let after = work_after(&active_h);
    let has_pending_purge = final_log
        .commits
        .iter()
        .any(|c| c.ops.iter().any(|op| matches!(op, OwnedOp::Purge { .. })));

    let loss = if let Some((kind, why)) = notes.first().cloned() {
        let mut damaged_logs: Vec<(usize, u64, u64, Option<u64>)> = Vec::new();
        if !final_log.damage.is_empty() {
            damaged_logs.push((
                active_file,
                final_log.at,
                final_log.number + 1,
                if discard { until } else { None },
            ));
        }
        if discard {
            damaged_logs.push((1 - active_file, 0, 1, None));
        }
        let (behind, missing, unnamed) =
            collect_given_up(&heads, &logs, &damaged_logs, final_log.last, cipher);

        // Materialize surviving table rows ONLY in the damage path.
        let tables_snapshot = materialize_tables(
            &heads[a].unwrap(), disks[a].as_ref(), &toc, &image, &final_log.state, cipher,
        );

        Some(Loss {
            kind,
            why,
            commit: final_log.last,
            tables: Some(tables_snapshot),
            applied_commits: commits.clone(),
            lost,
            behind,
            missing,
            unnamed,
            newest: newest_report,
            heads: head_fps,
            older,
        })
    } else {
        None
    };

    Ok(SurveyResult {
        heads,
        sectors,
        chosen,
        logs,
        max_session_seen,
        active_file,
        image_file: a,
        toc,
        building_base_state,
        post_base_commits,
        bad_leaves: image.bad_leaves,
        bad_rows: image.bad_rows,
        state: final_log.state,
        commits,
        at: final_log.at,
        number: final_log.number,
        link: final_log.link,
        last: final_log.last,
        room: final_log.room,
        after,
        has_pending_purge,
        lossy,
        discard,
        read_only_header,
        loss,
    })
}

pub fn read_header_copies<D: Disk>(
    disk: Option<&D>,
) -> Result<[(Option<Header>, [u8; SECTOR]); 2], Error> {
    let mut out = [(None, [0u8; SECTOR]), (None, [0u8; SECTOR])];
    for (i, &off) in COPIES.iter().enumerate() {
        let raw = read_safe(disk, off, SECTOR);
        let mut sec = [0u8; SECTOR];
        if raw.len() == SECTOR {
            sec.copy_from_slice(&raw);
            let h = Header::parse_sector(&sec)?;
            out[i] = (h, sec);
        } else {
            out[i] = (None, sec);
        }
    }
    Ok(out)
}

/// Picks the header copy that counts: higher `seq` wins, copy 0 on tie (`FORMAT.ko.md` §4).
#[inline]
pub fn counting_copy(a: Option<&Header>, b: Option<&Header>) -> usize {
    match (a, b) {
        (None, _) => 1,
        (Some(ha), Some(hb)) if hb.seq > ha.seq => 1,
        _ => 0,
    }
}

pub fn detect_creation<D: Disk>(
    disks: &[Option<D>; 2],
    first: Option<&Header>,
    second: Option<&Header>,
) -> CreationState {
    if let Some(s) = second {
        if s.state == STATE_CREATING {
            if let Some(f) = first {
                return if f.state == STATE_ACTIVE && f.store_id == s.store_id {
                    CreationState::Finish
                } else {
                    CreationState::None
                };
            }
            return if holds_data(disks[0].as_ref()) || holds_data(disks[1].as_ref()) {
                CreationState::None
            } else {
                CreationState::Again
            };
        }
    }
    if first.is_none()
        && second.is_none()
        && file_size(disks[0].as_ref()) == 0
        && file_size(disks[1].as_ref()) <= COPIES[1] + PAGE as u64
    {
        CreationState::Again
    } else {
        CreationState::None
    }
}

fn holds_data<D: Disk>(disk: Option<&D>) -> bool {
    let len = file_size(disk);
    let mut at = LOG_AT;
    while at < len {
        let b = read_safe(disk, at, 5);
        if b.len() >= 4 && b[0..4] == FRAME_MAGIC {
            return true;
        }
        if b.len() == 5 && b[0..4] == BLOCK_MAGIC && (b[4] == 1 || b[4] == 2) {
            return true;
        }
        at += PAGE as u64;
    }
    false
}

fn compute_newest_session(heads: &[Option<Header>; 2], logs: &[Vec<u8>; 2]) -> u32 {
    let mut best: u32 = 0;
    for f in 0..2 {
        if let Some(h) = &heads[f] {
            best = best.max((h.base >> 32) as u32);
            for sf in scan_frames(h, &logs[f]) {
                best = best.max(sf.head.session);
            }
        } else {
            let log = &logs[f];
            if log.len() >= SECTOR {
                let mut p = 0usize;
                while p + SECTOR <= log.len() {
                    if log[p..p + 4] == FRAME_MAGIC {
                        let s = u32::from_le_bytes([
                            log[p + 32],
                            log[p + 33],
                            log[p + 34],
                            log[p + 35],
                        ]);
                        best = best.max(s);
                    }
                    p += PAGE;
                }
            }
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn select_start_file<E: Env, C: Cipher>(
    env: &E, disks: &[Option<E::Disk>; 2], heads: &mut [Option<Header>; 2], logs: &[Vec<u8>; 2],
    cache: &mut BlockCache, cipher: &C, may_repair: bool, older: bool,
    notes: &mut Vec<(LossKind, String)>, discard: &mut bool,
) -> Option<(usize, VerifiedImage)> {
    let a = first_file(heads, notes);
    let mut image_a: Option<VerifiedImage> = None;

    if let Some(af) = a {
        let img = verify_file_image(env, disks[af].as_ref(), af, &heads[af].unwrap(), cache, cipher);
        if !img.why.is_empty() {
            if let Some(src_img) = try_repair_source(env, disks, heads, logs, af, cache, cipher, may_repair) {
                if let Some(ha) = heads[af].as_mut() { ha.state = STATE_BUILDING; ha.clear_image(); }
                return Some((1 - af, src_img));
            }
            notes.push((LossKind::Image, img.why.clone()));
        }
        if img.why.is_empty() || (img.toc.is_some() && !older) { return Some((af, img)); }
        image_a = Some(img);
    }

    let other_candidates: Vec<usize> = (0..2).filter(|&f| Some(f) != a).collect();
    let best_other = best_file(env, disks, heads, &other_candidates, cache, cipher);
    let has_some_a = image_a.as_ref().is_some_and(|i| i.toc.is_some());

    match best_other {
        Some((f, other_img)) if !(has_some_a && !other_img.why.is_empty()) => {
            *discard = true;
            if !other_img.why.is_empty() { notes.push((LossKind::Image, other_img.why.clone())); }
            Some((f, other_img))
        }
        _ => if has_some_a { Some((a.unwrap(), image_a.unwrap())) } else { None },
    }
}

fn first_file(heads: &[Option<Header>; 2], notes: &mut Vec<(LossKind, String)>) -> Option<usize> {
    let (Some(h0), Some(h1)) = (heads[0], heads[1]) else {
        return None;
    };
    let active: Vec<usize> = [0, 1]
        .into_iter()
        .filter(|&f| {
            let h = heads[f].unwrap();
            h.state == STATE_ACTIVE && h.generation > 0
        })
        .collect();
    if active.len() == 2 && h0.generation == h1.generation {
        notes.push((
            LossKind::Header,
            String::from("both files are ACTIVE with one generation"),
        ));
        return None;
    }
    if !active.is_empty() {
        return active
            .into_iter()
            .max_by_key(|&f| heads[f].unwrap().generation);
    }
    for f in 0..2 {
        let hf = heads[f].unwrap();
        let ho = heads[1 - f].unwrap();
        if hf.state == STATE_RETIRED
            && ho.state == STATE_BUILDING
            && hf.generation > 0
            && hf.generation + 1 == ho.generation
        {
            return Some(f);
        }
    }
    notes.push((LossKind::Header, String::from("no file is ACTIVE")));
    None
}

fn best_file<E: Env, C: Cipher>(
    env: &E, disks: &[Option<E::Disk>; 2], heads: &[Option<Header>; 2],
    candidates: &[usize], cache: &mut BlockCache, cipher: &C,
) -> Option<(usize, VerifiedImage)> {
    let valid: Vec<usize> = candidates.iter().copied()
        .filter(|&f| heads[f].is_some_and(|h| (h.state == STATE_ACTIVE || h.state == STATE_RETIRED) && h.generation > 0))
        .collect();
    if valid.len() == 2 && heads[valid[0]].unwrap().generation == heads[valid[1]].unwrap().generation { return None; }
    let mut best: Option<(usize, VerifiedImage)> = None;
    for f in valid {
        let img = verify_file_image(env, disks[f].as_ref(), f, &heads[f].unwrap(), cache, cipher);
        if img.toc.is_none() { continue; }
        let score = (img.why.is_empty(), heads[f].unwrap().generation);
        if best.as_ref().is_none_or(|(bf, bi)| score > (bi.why.is_empty(), heads[*bf].unwrap().generation)) {
            best = Some((f, img));
        }
    }
    best
}

/// Checks whether the previous generation in `1 - a` can rebuild `a`'s image cleanly (§9.2).
#[allow(clippy::too_many_arguments)]
pub fn try_repair_source<E: Env, C: Cipher>(
    env: &E, disks: &[Option<E::Disk>; 2], heads: &[Option<Header>; 2], logs: &[Vec<u8>; 2],
    a: usize, cache: &mut BlockCache, cipher: &C, may_repair: bool,
) -> Option<VerifiedImage> {
    let (Some(old), Some(new)) = (heads[1 - a], heads[a]) else { return None; };
    if !may_repair || (new.flags & FLAG_LOSSY) != 0 || (old.state != STATE_ACTIVE && old.state != STATE_RETIRED)
        || old.generation == 0 || old.generation + 1 != new.generation { return None; }
    let img = verify_file_image(env, disks[1 - a].as_ref(), 1 - a, &old, cache, cipher);
    if !img.is_ok() { return None; }
    let toc = img.toc.as_ref()?;
    let log = read_log_with_cipher(&old, &logs[1 - a], OverlayState::from_toc(toc), Some(new.base), cipher);
    log.damage.is_empty().then_some(img)
}

fn base_of_new_file(
    heads: &[Option<Header>; 2],
    logs: &[Vec<u8>; 2],
    a: usize,
    discard: &mut bool,
    notes: &mut Vec<(LossKind, String)>,
) -> Option<u64> {
    if *discard {
        return None;
    }
    let (Some(ha), Some(new)) = (heads[a], heads[1 - a]) else {
        return None;
    };
    if new.state != STATE_BUILDING || new.generation != ha.generation + 1 {
        return None;
    }
    let max_a_session = scan_frames(&ha, &logs[a])
        .iter()
        .map(|sf| sf.head.session)
        .max()
        .unwrap_or(0);
    if max_a_session > new.session {
        notes.push((
            LossKind::Header,
            String::from("an old BUILDING header has come back: the old log was written after it"),
        ));
        *discard = true;
        return None;
    }
    Some(new.base)
}

fn collect_given_up<C: Cipher>(
    heads: &[Option<Header>; 2], logs: &[Vec<u8>; 2], spec: &[(usize, u64, u64, Option<u64>)], last: u64, cipher: &C,
) -> (Vec<RecoveredTxn>, Vec<(u64, u64)>, bool) {
    let (mut found, mut seen, mut unnamed) = (BTreeMap::new(), BTreeSet::new(), false);
    for &(file, at, number, most) in spec {
        let Some(h) = heads[file] else { unnamed = true; continue; };
        let frames: Vec<ScannedFrame<'_>> = scan_frames(&h, &logs[file]).into_iter()
            .filter(|sf| (sf.offset < h.session_at || sf.head.session >= h.session)
                && sf.head.commit > last && most.map_or(true, |m| sf.head.commit <= m))
            .collect();
        for (c, txn) in extract_transactions_with_cipher(&h, &frames, cipher) { found.insert(c, txn); }
        for sf in &frames { seen.insert(sf.head.commit); }
        seen.insert(h.base);
        if h.generation != 0 { unnamed |= more_gone(&h, &frames, at, number, last.max(h.base)); }
    }
    let found_keys: BTreeSet<u64> = found.keys().copied().collect();
    (found.into_values().collect(), find_gaps(&seen, &found_keys, last), unnamed)
}

/// Verifies a file's image from disk, caching verified plaintext 16 KiB blocks into `cache`.
pub fn verify_file_image<E: Env, C: Cipher>(
    env: &E, disk: Option<&E::Disk>, file_no: usize, h: &Header, cache: &mut BlockCache, cipher: &C,
) -> VerifiedImage {
    let flen = file_size(disk);
    verify_image_with_cipher(
        h, flen,
        |block_no| read_safe(disk, h.image_offset(block_no), BLOCK),
        |block_no, plain_blk| {
            if plain_blk.len() == BLOCK { let _ = cache.insert(env, file_no as u8, block_no, plain_blk); }
        },
        cipher,
    )
}

/// Materializes surviving table rows for a `Loss` damage report (only called when damage occurs).
fn materialize_tables<D: Disk, C: Cipher>(
    h: &Header, disk: Option<&D>, toc: &ParsedToc, verified: &VerifiedImage, overlay: &OverlayState, cipher: &C,
) -> Vec<LossTableSnapshot> {
    let mut out = Vec::with_capacity(overlay.tables.len());
    for (&table_id, ov) in &overlay.tables {
        let mut rows: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        if !ov.base_dropped {
            if let (Some(build), Some(toc_t)) = (toc.build, toc.tables.get(&table_id)) {
                for leaf in &toc_t.leaves {
                    if verified.bad_leaves.contains(&(table_id, leaf.block_no)) { continue; }
                    let mut raw = read_safe(disk, h.image_offset(leaf.block_no), BLOCK);
                    if parse_block_with_cipher(h, &mut raw, BLOCK_LEAF, leaf.block_no, table_id, Some(build), cipher).is_err() { continue; }
                    if let Ok(entries) = leaf_decode_all(&raw, toc_t.flags) {
                        for (k, vref) in entries {
                            if verified.bad_rows.contains(&(table_id, k.clone())) || ov.hides_base_key(&k) { continue; }
                            let val = match vref {
                                LeafValueRef::Inline(s) => Some(s.to_vec()),
                                LeafValueRef::Overflow { size, first_block } => read_overflow_raw(h, disk, build, table_id, first_block, size, cipher),
                            };
                            if let Some(v) = val { rows.insert(k, v); }
                        }
                    }
                }
            }
        }
        for (k, (p_seq, opt_v)) in &ov.point_ops {
            if *p_seq > ov.max_del_range_seq(k) {
                if let Some(v) = opt_v { rows.insert(k.clone(), v.clone()); } else { rows.remove(k); }
            }
        }
        out.push(LossTableSnapshot { id: table_id, flags: ov.flags, name: ov.name.clone(), rows: rows.into_iter().collect() });
    }
    out
}

fn read_overflow_raw<D: Disk, C: Cipher>(
    h: &Header, disk: Option<&D>, build: crate::format::BuildId, table: u32, first_block: u32, size: usize, cipher: &C,
) -> Option<Vec<u8>> {
    if size == 0 { return Some(Vec::new()); }
    let end = first_block.checked_add(size.div_ceil(BODY) as u32)?;
    let mut out = Vec::with_capacity(size);
    for b in first_block..end {
        let mut raw = read_safe(disk, h.image_offset(b), BLOCK);
        let head = parse_block_with_cipher(h, &mut raw, BLOCK_OVERFLOW, b, table, Some(build), cipher).ok()?;
        let need = BODY.min(size - out.len());
        if (head.used as usize) != need { return None; }
        out.extend_from_slice(&raw[64..64 + need]);
    }
    Some(out)
}
