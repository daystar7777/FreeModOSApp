//! FreeModOS VFS Storage (`/home/roms`, `/home/.appdata/retromod/history/`) and
//! non-blocking `audiosrv` 48 kHz S16LE PCM streamer (`target_os = "none"`).

#![cfg(target_os = "none")]

use abi::{
    DirEntryEx, Errno, FileStat, MsgSpec, WaitItem, WaitSpec, FD_AUDIO_CONNECTOR, MSG_NONBLOCK,
    O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY, PORT_NONBLOCK, WAIT_READABLE,
};
use alloc::{format, string::String, vec::Vec};
use audioproto::{
    decode_msg, encode_msg, AudioMsgHeader, OpenStreamReq, AUDIOPROTO_INLINE_MAX,
    AUDIOPROTO_MAX_MSG, AUDIO_OK, FMT_PCM_S16, OP_CLOSE_STREAM, OP_OPEN_STREAM, OP_WRITE_INLINE,
    STREAM_FLAG_AUTOPLAY,
};
use userlib::syscall;

use app_semantic::{LogActor, NID_APP_CTL};
use crate::cores::AUDIO_RATE_HZ;
use crate::engine::{now_ms, RetroModEngine};

pub const ROMS_DIR: &str = "/home/roms";
pub const APPDATA_ROOT: &str = "/home/.appdata";
pub const APP_DIR: &str = "/home/.appdata/retromod";
pub const HISTORY_DIR: &str = "/home/.appdata/retromod/history";
pub const EXPORTS_DIR: &str = "/home/.appdata/retromod/exports";
pub const SESSIONS_JSONL: &str = "/home/.appdata/retromod/history/sessions.jsonl";
pub const FAILURES_JSONL: &str = "/home/.appdata/retromod/history/failures.jsonl";
pub const DIAGNOSTIC_TXT: &str = "/home/.appdata/retromod/history/diagnostics.txt";

const MAX_ROM_BYTES: usize = 4 * 1024 * 1024;
const MAX_HISTORY_BYTES: usize = 256 * 1024;
const READ_CHUNK: usize = 4096;
const WRITE_CHUNK: usize = 32 * 1024;

pub fn ensure_dirs() {
    let _ = syscall::mkdir(ROMS_DIR.as_bytes());
    let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
    let _ = syscall::mkdir(APP_DIR.as_bytes());
    let _ = syscall::mkdir(HISTORY_DIR.as_bytes());
    let _ = syscall::mkdir(EXPORTS_DIR.as_bytes());
}

pub fn read_file_bounded(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut st = FileStat::EMPTY;
    if syscall::fstat(fd, &mut st).is_ok() && (st.is_dir != 0 || st.size as usize > max_bytes) {
        let _ = syscall::close(fd);
        return None;
    }
    let mut out = Vec::new();
    let mut chunk = [0u8; READ_CHUNK];
    loop {
        match syscall::read(fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if out.len().saturating_add(n) > max_bytes || out.try_reserve(n).is_err() {
                    let _ = syscall::close(fd);
                    return None;
                }
                out.extend_from_slice(&chunk[..n]);
            }
            Err(_) => {
                let _ = syscall::close(fd);
                return None;
            }
        }
    }
    let _ = syscall::close(fd);
    Some(out)
}

pub fn write_file_all(path: &str, data: &[u8]) -> Result<(), Errno> {
    let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
    let mut offset = 0usize;
    let res = loop {
        if offset >= data.len() {
            break Ok(());
        }
        let end = (offset + WRITE_CHUNK).min(data.len());
        let written = match syscall::write_file_bulk(fd, &data[offset..end]) {
            Ok(n) => n,
            Err(_) => {
                let small_end = (offset + READ_CHUNK).min(data.len());
                match syscall::write(fd, &data[offset..small_end]) {
                    Ok(n) => n,
                    Err(e) => break Err(e),
                }
            }
        };
        if written == 0 {
            break Err(Errno::EIO);
        }
        offset += written;
    };
    let _ = syscall::close(fd);
    res
}

pub fn scan_user_roms(eng: &mut RetroModEngine) {
    let Ok(fd) = syscall::open(ROMS_DIR.as_bytes(), O_RDONLY | O_DIRECTORY) else {
        return;
    };
    let mut names: Vec<String> = Vec::new();
    let mut ent = DirEntryEx::EMPTY;
    for _ in 0..128 {
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                if ent.is_dir != 0 {
                    continue;
                }
                if let Ok(name) = core::str::from_utf8(ent.name_bytes()) {
                    if !name.starts_with('.') {
                        names.push(String::from(name));
                    }
                }
            }
            _ => break,
        }
    }
    let _ = syscall::close(fd);

    // First register ROM files, then attach matching stem `.ips` / `.bps` soft patches!
    let mut patches: Vec<(String, String)> = Vec::new();
    for name in &names {
        let lower = name.to_ascii_lowercase();
        let full = format!("{ROMS_DIR}/{name}");
        if lower.ends_with(".ips") || lower.ends_with(".bps") {
            let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
            patches.push((String::from(stem), full));
            continue;
        }
        if let Some(bytes) = read_file_bounded(&full, MAX_ROM_BYTES) {
            eng.add_user_rom(name, &full, bytes);
        }
    }
    for (stem, ppath) in patches {
        if let Some(pbytes) = read_file_bounded(&ppath, 512 * 1024) {
            let pname = ppath.rsplit_once('/').map(|(_, n)| n).unwrap_or(&ppath);
            if let Some(idx) = eng.roms.iter().position(|r| !r.builtin && r.title.eq_ignore_ascii_case(&stem)) {
                eng.attach_soft_patch(idx, pname, pbytes);
            }
        }
    }
    eng.sem_log.log_file(
        now_ms(),
        LogActor::App,
        "roms.scan",
        ROMS_DIR,
        &format!("{} files scanned, {} total ROMs", names.len(), eng.roms.len()),
    );
}

pub fn load_history(eng: &mut RetroModEngine) {
    if let Some(bytes) = read_file_bounded(SESSIONS_JSONL, MAX_HISTORY_BYTES) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            eng.history.load_jsonl(text);
            eng.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "history.load",
                SESSIONS_JSONL,
                &format!("{} records", eng.history.records.len()),
            );
        }
    }
}

pub fn save_history(eng: &mut RetroModEngine) {
    ensure_dirs();
    let all = eng.history.serialize_sessions_jsonl();
    let fails = eng.history.serialize_failures_jsonl();
    let diag = eng.history.export_diagnostic_report();
    let ts = now_ms();
    let r1 = write_file_all(SESSIONS_JSONL, all.as_bytes());
    let r2 = write_file_all(FAILURES_JSONL, fails.as_bytes());
    let r3 = write_file_all(DIAGNOSTIC_TXT, diag.as_bytes());
    if r1.is_ok() && r2.is_ok() && r3.is_ok() {
        eng.sem_log.log_file(
            ts,
            LogActor::App,
            "history.save",
            SESSIONS_JSONL,
            &format!("{} runs, {} fails", eng.history.records.len(), eng.history.failure_count()),
        );
    } else {
        eng.sem_log.log_error(
            ts,
            NID_APP_CTL,
            "history.save",
            SESSIONS_JSONL,
            "write failed",
        );
    }
    eng.history_needs_flush = false;
    eng.history.dirty = false;
}

pub fn flush_pending_export(eng: &mut RetroModEngine) {
    if let Some((fname, bytes)) = eng.pending_export_bytes.take() {
        ensure_dirs();
        let path = format!("{EXPORTS_DIR}/{fname}");
        let ts = now_ms();
        match write_file_all(&path, &bytes) {
            Ok(()) => {
                eng.status_msg = format!("Exported legal bundle: {path}");
                eng.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "rmpack.export",
                    &path,
                    &format!("{}B", bytes.len()),
                );
            }
            Err(_) => {
                eng.status_msg = format!("Export write failed: {path}");
                eng.sem_log.log_error(
                    ts,
                    NID_APP_CTL,
                    "rmpack.export",
                    &path,
                    "write failed",
                );
            }
        }
    }
}

/// Optional non-blocking 48 kHz stereo `audiosrv` streamer.
pub struct AudioStreamer {
    ch_fd: u32,
    sid: u32,
    req_id: u32,
}

impl AudioStreamer {
    pub fn open() -> Option<Self> {
        let ch_fd = syscall::port_connect(FD_AUDIO_CONNECTOR, PORT_NONBLOCK).ok()?;
        let mut ao = Self { ch_fd, sid: 0, req_id: 1 };
        let req = OpenStreamReq {
            sample_rate: AUDIO_RATE_HZ,
            format: FMT_PCM_S16,
            channels: 2,
            flags: STREAM_FLAG_AUTOPLAY,
        };
        let Some((rh, _)) = ao.rpc(OP_OPEN_STREAM, 0, &req.encode()) else {
            let _ = syscall::close(ch_fd);
            return None;
        };
        if rh.status != AUDIO_OK {
            let _ = syscall::close(ch_fd);
            return None;
        }
        ao.sid = rh.stream_id;
        Some(ao)
    }

    fn rpc(&mut self, op: u8, sid: u32, pl: &[u8]) -> Option<(AudioMsgHeader, Vec<u8>)> {
        let id = self.req_id;
        self.req_id = self.req_id.wrapping_add(1).max(1);
        let mut tx = [0u8; AUDIOPROTO_MAX_MSG];
        let n = encode_msg(&mut tx, AudioMsgHeader::new_req(op, 0, id, sid), pl)?;
        let mut send = MsgSpec::new(tx.as_ptr() as u64, n as u64);
        send.flags = MSG_NONBLOCK;
        syscall::chan_send(self.ch_fd, &send).ok()?;
        let mut item = WaitItem { fd: self.ch_fd, events: WAIT_READABLE, revents: 0 };
        let spec = WaitSpec::new(&mut item as *mut WaitItem as u64, 1, 8_000_000);
        syscall::wait_any(&spec).ok()?;
        if item.revents & WAIT_READABLE == 0 {
            return None;
        }
        let mut rx = [0u8; AUDIOPROTO_MAX_MSG];
        let mut recv = MsgSpec::new(rx.as_mut_ptr() as u64, rx.len() as u64);
        recv.flags = MSG_NONBLOCK;
        let rn = syscall::chan_recv(self.ch_fd, &recv).ok()?;
        let (h, p) = decode_msg(&rx[..rn])?;
        Some((h, p.to_vec()))
    }

    pub fn push_stereo_i16(&mut self, samples: &[i16]) -> bool {
        if samples.is_empty() {
            return true;
        }
        let max_samples = (AUDIOPROTO_INLINE_MAX / 2) & !1usize;
        let mut off = 0usize;
        let mut buf = [0u8; AUDIOPROTO_INLINE_MAX];
        for _ in 0..3 {
            if off >= samples.len() {
                break;
            }
            let take = (samples.len() - off).min(max_samples);
            let mut p = 0usize;
            for &s in &samples[off..off + take] {
                let b = s.to_le_bytes();
                buf[p] = b[0];
                buf[p + 1] = b[1];
                p += 2;
            }
            match self.rpc(OP_WRITE_INLINE, self.sid, &buf[..p]) {
                Some((h, _)) if h.status == AUDIO_OK => off += take,
                _ => return false,
            }
        }
        true
    }

    pub fn close(mut self) {
        let _ = self.rpc(OP_CLOSE_STREAM, self.sid, &[]);
        let _ = syscall::close(self.ch_fd);
    }
}
