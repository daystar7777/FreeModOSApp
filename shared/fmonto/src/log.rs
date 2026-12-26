//! Log reader, torn-tail vs damage classification, frame scanner, gap & unnamed detection
//! (`FORMAT.ko.md` §5, §8.2, §8.3, §9.1).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::cipher::{Cipher, NoCipher};
use crate::delta::OverlayState;
use crate::env::BgWork;
use crate::error::RecoveredTxn;
use crate::format::{
    check_info, next_commit, parse_frame_head, parse_transaction,
    parse_transaction_with_raw_time_ok, payload_ok, FrameHead, Header, FLAG_WIPING, FRAME_DATA,
    FRAME_FLAG_LAST, FRAME_MAGIC, FRAME_SEAL, GUARD, MAX_PAGES, PAGE, STATE_BUILDING,
};

/// Result of reading a log forward from offset 0 (`FORMAT.ko.md` §8.2–§8.3).
#[derive(Clone, Debug)]
pub struct LogRead {
    pub state: OverlayState,
    pub commits: Vec<RecoveredTxn>,
    pub at: u64,
    pub number: u64,
    pub link: u32,
    pub last: u64,
    pub room: usize,
    pub damage: String,
}

/// One scanned frame from a log (`scan_frames`).
#[derive(Clone, Debug)]
pub struct ScannedFrame<'a> {
    pub head: FrameHead,
    pub offset: u64,
    pub aad: [u8; 64],
    pub body: &'a [u8],
}

pub fn read_log(h: &Header, log: &[u8], initial_state: OverlayState, until: Option<u64>) -> LogRead {
    read_log_with_cipher(h, log, initial_state, until, &NoCipher)
}

/// Reads and applies transactions from `log` starting on `initial_state` with AEAD verification (§11).
pub fn read_log_with_cipher<C: Cipher>(
    h: &Header, log: &[u8], initial_state: OverlayState, until: Option<u64>, cipher: &C,
) -> LogRead {
    let (mut good_state, mut good_commits) = (initial_state, Vec::new());
    let (mut good_at, mut good_number, mut good_link, mut good_last, mut good_room) =
        (0u64, 0u64, h.root_link(), h.base, PAGE);
    let (mut at, mut number, mut link, mut cur_commit) = (good_at, good_number, good_link, 0u64);
    let mut parts: Vec<Vec<u8>> = Vec::new();
    let fail = |st, cm, ga, gn, gl, glast, gr, msg: String| LogRead {
        state: st, commits: cm, at: ga, number: gn, link: gl, last: glast, room: gr, damage: msg,
    };

    while until.is_none() || !parts.is_empty() || good_last != until.unwrap() {
        let expected = number + 1;
        match next_frame(h, log, at, expected, link) {
            Err(err) => return fail(good_state, good_commits, good_at, good_number, good_link, good_last, good_room, format!("frame {expected} is whole but wrong: {err}")),
            Ok(None) => {
                let damage = if let Some(u) = until {
                    format!("the old log ends at commit {}:{}, not at {}:{}", good_last >> 32, good_last & 0xFFFF_FFFF, u >> 32, u & 0xFFFF_FFFF)
                } else { broken_end(h, log, at, expected) };
                return fail(good_state, good_commits, good_at, good_number, good_link, good_last, good_room, damage);
            }
            Ok(Some((f, mark, aad, body))) => {
                if let Err(err) = check_order(&f, good_last, parts.len(), cur_commit) {
                    return fail(good_state, good_commits, good_at, good_number, good_link, good_last, good_room, format!("frame {expected} is whole but wrong: {err}"));
                }
                let mut plain = body.to_vec();
                if cipher.cipher_id() != 0 {
                    if cipher.open_frame(&h.store_id, &h.log_nonce, &f.session_nonce, h.key_no, f.number, f.kind, &aad, &mut plain, &f.tag).is_err() {
                        return fail(good_state, good_commits, good_at, good_number, good_link, good_last, good_room, format!("frame {expected} is whole but wrong: authentication failed"));
                    }
                }
                at += u64::from(f.pages) * (PAGE as u64);
                number = f.number;
                link = mark;
                cur_commit = f.commit;

                if f.kind == FRAME_DATA {
                    parts.push(plain);
                    if (f.flags & FRAME_FLAG_LAST) == 0 { continue; }
                    let joined: Vec<u8> = if parts.len() == 1 {
                        parts.pop().unwrap()
                    } else {
                        let mut buf = Vec::with_capacity(parts.iter().map(|p| p.len()).sum());
                        for p in parts.drain(..) { buf.extend_from_slice(&p); }
                        buf
                    };
                    let (info, raw_time_ok, ops) = match parse_transaction_with_raw_time_ok(&joined) {
                        Ok(v) => v,
                        Err(e) => return fail(good_state, good_commits, good_at, good_number, good_link, good_last, good_room, format!("frame {expected} is whole but wrong: {}", e.0)),
                    };
                    if raw_time_ok > 1 || check_info(&info).is_err() {
                        return fail(good_state, good_commits, good_at, good_number, good_link, good_last, good_room, format!("frame {expected} is whole but wrong: commit information not allowed"));
                    }
                    if good_state.apply_owned_ops(&ops).is_err() {
                        return fail(good_state, good_commits, good_at, good_number, good_link, good_last, good_room, format!("frame {expected} is whole but wrong: invalid transaction operation"));
                    }
                    good_commits.push(RecoveredTxn { commit: cur_commit, info, ops });
                }

                good_at = at; good_number = number; good_link = link; good_last = cur_commit;
                good_room = usize::from(f.pages) * PAGE - 96 - (f.payload_bytes as usize);
                parts.clear();
            }
        }
    }
    fail(good_state, good_commits, good_at, good_number, good_link, good_last, good_room, String::new())
}

fn next_frame<'a>(h: &Header, log: &'a [u8], at: u64, number: u64, link: u32) -> Result<Option<(FrameHead, u32, [u8; 64], &'a [u8])>, &'static str> {
    let limit = u64::from(h.log_bytes).saturating_sub(GUARD);
    if at >= limit { return Ok(None); }
    let Ok(at_u) = usize::try_from(at) else { return Ok(None); };
    if at_u.saturating_add(PAGE) > log.len() { return Ok(None); }
    let Some((f, mark)) = parse_frame_head(h, &log[at_u..at_u + PAGE]) else { return Ok(None); };
    if f.number != number || f.link != link || (at >= h.session_at && f.session < h.session) { return Ok(None); }
    if !(1..=MAX_PAGES).contains(&f.pages) { return Err("it does not fit into its pages or into the log"); }
    let frame_bytes = usize::from(f.pages) * PAGE;
    if at.saturating_add(frame_bytes as u64) > limit || (f.payload_bytes as usize) > frame_bytes - 96 {
        return Err("it does not fit into its pages or into the log");
    }
    let body_start = at_u + 96;
    let body_end = body_start + (f.payload_bytes as usize);
    if body_end > log.len() || at_u + frame_bytes > log.len() { return Ok(None); }
    let body = &log[body_start..body_end];
    let mut torn = false;
    if at >= h.session_at {
        let mut p = at_u + PAGE;
        while p < at_u + frame_bytes {
            if p + 4 <= log.len() && log[p..p + 4] == FRAME_MAGIC { torn = true; break; }
            p += PAGE;
        }
    }
    if payload_ok(h, &f, body) && !torn {
        let aad: [u8; 64] = log[at_u..at_u + 64].try_into().unwrap();
        Ok(Some((f, mark, aad, body)))
    } else { Ok(None) }
}

fn check_order(f: &FrameHead, last: u64, parts_len: usize, commit: u64) -> Result<(), &'static str> {
    if (f.commit >> 32) != u64::from(f.session) {
        return Err("a commit number of another session");
    }
    if f.kind == FRAME_SEAL {
        if parts_len != 0
            || f.commit != last
            || f.part != 1
            || f.pages != 1
            || f.payload_bytes != 0
            || (f.flags & FRAME_FLAG_LAST) != FRAME_FLAG_LAST
        {
            return Err("a seal that does not fit");
        }
        return Ok(());
    }
    if f.kind != FRAME_DATA || usize::from(f.part) != parts_len + 1 || f.commit <= last {
        return Err("kind, part or commit number out of turn");
    }
    let want_commit = if parts_len != 0 {
        commit
    } else {
        next_commit(last, f.session)
    };
    if f.commit != want_commit {
        return Err("kind, part or commit number out of turn");
    }
    Ok(())
}

fn broken_end(h: &Header, log: &[u8], at: u64, expected: u64) -> String {
    let limit = u64::from(h.log_bytes).saturating_sub(GUARD);
    if at >= limit {
        return String::new();
    }
    if at < h.session_at {
        return format!(
            "frame {expected} is bad, and it stands in front of the place where this session started"
        );
    }
    let later = later_frame(h, log, at, expected);
    if later != 0 {
        format!("frame {expected} is bad, but frame {later} exists")
    } else {
        String::new()
    }
}

fn later_frame(h: &Header, log: &[u8], at: u64, expected: u64) -> u64 {
    let mut p = (at as usize).saturating_add(PAGE);
    let end = (h.log_bytes as usize).min(log.len());
    while p + PAGE <= end {
        if let Some((f, _)) = parse_frame_head(h, &log[p..p + PAGE]) {
            if f.session >= h.session && f.number > expected {
                return f.number;
            }
        }
        p += PAGE;
    }
    0
}

/// Scans every valid frame header in `log` (skipping interior pages of complete frames, §8.2).
pub fn scan_frames<'a>(h: &Header, log: &'a [u8]) -> Vec<ScannedFrame<'a>> {
    let mut out = Vec::new();
    let mut p = 0usize;
    while p < log.len() {
        let mut step_pages = 1usize;
        if p + 96 <= log.len() {
            let page_end = (p + PAGE).min(log.len());
            if let Some((f, _)) = parse_frame_head(h, &log[p..page_end]) {
                let body_start = p + 96;
                let body_end = body_start.saturating_add(f.payload_bytes as usize);
                let body = if body_end <= log.len() {
                    &log[body_start..body_end]
                } else {
                    &log[body_start.min(log.len())..log.len()]
                };
                let aad: [u8; 64] = log[p..p + 64].try_into().unwrap();
                out.push(ScannedFrame { head: f, offset: p as u64, aad, body });
                if (1..=MAX_PAGES).contains(&f.pages) && payload_ok(h, &f, body) {
                    step_pages = usize::from(f.pages);
                }
            }
        }
        p = p.saturating_add(step_pages * PAGE);
    }
    out
}

pub fn extract_transactions(h: &Header, frames: &[ScannedFrame<'_>]) -> BTreeMap<u64, RecoveredTxn> {
    extract_transactions_with_cipher(h, frames, &NoCipher)
}

/// Extracts complete transactions among scanned frames behind a gap (`FORMAT.ko.md` §9.3 step 1, §11).
pub fn extract_transactions_with_cipher<C: Cipher>(
    h: &Header, frames: &[ScannedFrame<'_>], cipher: &C,
) -> BTreeMap<u64, RecoveredTxn> {
    let (mut out, mut parts, mut cur_commit) = (BTreeMap::new(), Vec::<Vec<u8>>::new(), 0u64);
    for sf in frames {
        let f = &sf.head;
        if f.kind != FRAME_DATA || !payload_ok(h, f, sf.body)
            || (f.part != 1 && (usize::from(f.part) != parts.len() + 1 || f.commit != cur_commit))
        {
            parts.clear(); continue;
        }
        let mut plain = sf.body.to_vec();
        if cipher.cipher_id() != 0
            && cipher.open_frame(&h.store_id, &h.log_nonce, &f.session_nonce, h.key_no, f.number, f.kind, &sf.aad, &mut plain, &f.tag).is_err()
        {
            parts.clear(); continue;
        }
        if f.part == 1 { parts.clear(); }
        parts.push(plain);
        cur_commit = f.commit;
        if (f.flags & FRAME_FLAG_LAST) != 0 {
            let joined: Vec<u8> = if parts.len() == 1 { parts.pop().unwrap() } else {
                let mut buf = Vec::with_capacity(parts.iter().map(|p| p.len()).sum());
                for p in parts.drain(..) { buf.extend_from_slice(&p); }
                buf
            };
            if let Ok((info, ops)) = parse_transaction(&joined) {
                out.insert(cur_commit, RecoveredTxn { commit: cur_commit, info, ops });
            }
        }
    }
    out
}

/// Computes `(first, last)` inclusive ranges of commits that must have existed behind `last`
/// based on monotonically numbered commits per session (`FORMAT.ko.md` §5.2, §9.1).
pub fn find_gaps(seen: &BTreeSet<u64>, found: &BTreeSet<u64>, last: u64) -> Vec<(u64, u64)> {
    let mut sessions = BTreeSet::new();
    for &c in seen {
        sessions.insert(c >> 32);
    }
    let mut out = Vec::new();
    for session in sessions {
        let session_first = (session << 32) + 1;
        let mut first = session_first.max(last.saturating_add(1));
        let top = seen
            .iter()
            .copied()
            .filter(|&n| (n >> 32) == session)
            .max()
            .unwrap_or(0);
        if top < first {
            continue;
        }
        for &n in found.range(first..=top) {
            if n > first {
                out.push((first, n - 1));
            }
            first = n + 1;
        }
        if top >= first {
            out.push((first, top));
        }
    }
    out
}

/// Returns `true` when additional commits may be missing whose commit numbers cannot be named
/// (`FORMAT.ko.md` §9.1).
pub fn more_gone(
    h: &Header,
    frames: &[ScannedFrame<'_>],
    at: u64,
    mut number: u64,
    last: u64,
) -> bool {
    let mut end = at;
    let mut session = (last >> 32) as u32;
    for sf in frames {
        let f = &sf.head;
        if f.session != session {
            let gap = i128::from(f.number) - i128::from(number);
            let min_needed =
                i128::from(f.commit & 0xFFFF_FFFF) - 1 + i128::from(f.part) - 1;
            if gap > min_needed {
                return true;
            }
        }
        end = sf
            .offset
            .saturating_add(u64::from(f.pages) * (PAGE as u64));
        number = f.number.saturating_add(1);
        session = f.session;
    }
    end < h.session_at
}

/// Pending background actions implied by the active file's header state (`FORMAT.ko.md` §7.2-7).
pub fn work_after(h: &Header) -> Vec<BgWork> {
    let mut out = Vec::new();
    if h.state == STATE_BUILDING {
        out.push(BgWork::Retire);
    }
    if (h.flags & FLAG_WIPING) != 0 {
        out.push(BgWork::Wipe);
        out.push(BgWork::Clear);
    }
    out
}
