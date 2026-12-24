//! Safe FreeModOS VFS storage (`/home`, `/home/.appdata/soundlab`) and optional
//! non-blocking `audiosrv` PCM playback stream. Never panics or hangs on missing services.

#![cfg(target_os = "none")]

use abi::{
    DirEntryEx, Errno, FileStat, MsgSpec, WaitItem, WaitSpec, FD_AUDIO_CONNECTOR, MSG_NONBLOCK,
    O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY, PORT_NONBLOCK, WAIT_READABLE,
};
use alloc::{format, string::String, vec::Vec};
use audioproto::{
    decode_msg, encode_msg, AudioMsgHeader, OpenStreamReq, AUDIOPROTO_INLINE_MAX,
    AUDIOPROTO_MAX_MSG, AUDIO_OK, FMT_PCM_S16, OP_CLOSE_STREAM, OP_OPEN_STREAM, OP_PAUSE, OP_PLAY,
    OP_WRITE_INLINE, STREAM_FLAG_AUTOPLAY,
};
use userlib::syscall;

use crate::engine::{decode_wav, encode_wav, AudioClip, WavFileEntry};

pub const APPDATA_ROOT: &str = "/home/.appdata";
pub const APPDATA_DIR: &str = "/home/.appdata/soundlab";
pub const SESSION_PATH: &str = "/home/.appdata/soundlab/session.cfg";

const MAX_WAV_BYTES: usize = 12 * 1024 * 1024;
const MAX_STATE_BYTES: usize = 16 * 1024;
const READ_CHUNK: usize = 4096;
const WRITE_CHUNK: usize = 64 * 1024;

pub fn ensure_appdata_dir() {
    let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
    let _ = syscall::mkdir(APPDATA_DIR.as_bytes());
}

pub fn read_file_bounded(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut st = FileStat::EMPTY;
    if syscall::fstat(fd, &mut st).is_ok() {
        if st.is_dir != 0 || st.size as usize > max_bytes {
            let _ = syscall::close(fd);
            return None;
        }
    }
    let mut out = Vec::new();
    let mut chunk = [0u8; READ_CHUNK];
    loop {
        match syscall::read(fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if out.len().saturating_add(n) > max_bytes {
                    let _ = syscall::close(fd);
                    return None;
                }
                if out.try_reserve(n).is_err() {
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
        let slice = &data[offset..end];
        let written = match syscall::write_file_bulk(fd, slice) {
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

pub fn list_wav_files(dir: &str) -> Vec<WavFileEntry> {
    let mut entries = Vec::new();
    let Ok(fd) = syscall::open(dir.as_bytes(), O_RDONLY | O_DIRECTORY) else {
        return entries;
    };
    let mut ent = DirEntryEx::EMPTY;
    for _ in 0..256 {
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                if ent.is_dir != 0 {
                    continue;
                }
                let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                    continue;
                };
                if !name.to_ascii_lowercase().ends_with(".wav") {
                    continue;
                }
                let full_path = if dir.ends_with('/') {
                    format!("{dir}{name}")
                } else {
                    format!("{dir}/{name}")
                };
                entries.push(WavFileEntry {
                    name: String::from(name),
                    path: full_path,
                    size: ent.size,
                });
                if entries.len() >= 64 {
                    break;
                }
            }
            Ok(false) | Err(_) => break,
        }
    }
    let _ = syscall::close(fd);
    entries.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    entries
}

pub fn load_session_text() -> Option<String> {
    let bytes = read_file_bounded(SESSION_PATH, MAX_STATE_BYTES)?;
    String::from_utf8(bytes).ok()
}

pub fn save_session_text(text: &str) -> bool {
    ensure_appdata_dir();
    write_file_all(SESSION_PATH, text.as_bytes()).is_ok()
}

pub fn save_wav_file(path: &str, clip: &AudioClip) -> Result<usize, &'static str> {
    ensure_appdata_dir();
    let bytes = encode_wav(clip);
    let len = bytes.len();
    write_file_all(path, &bytes).map_err(|_| "Disk write failed")?;
    Ok(len)
}

pub fn load_wav_file(path: &str) -> Result<AudioClip, &'static str> {
    let bytes = read_file_bounded(path, MAX_WAV_BYTES).ok_or("Unable to read WAV file")?;
    decode_wav(&bytes)
}

pub fn delete_appdata_wav(path: &str) -> bool {
    if !path.starts_with(APPDATA_DIR) {
        return false;
    }
    syscall::unlink(path.as_bytes()).is_ok()
}

/// Optional, strictly non-blocking `audiosrv` PCM playback stream.
/// Fails silently if audio hardware or `audiosrv` is unavailable so UI playhead always runs.
pub struct OptionalAudioOut {
    ch_fd: u32,
    sid: u32,
    req_id: u32,
    rate: u32,
    channels: u16,
}

impl OptionalAudioOut {
    pub fn open(rate: u32, channels: u16) -> Option<Self> {
        let ch_fd = syscall::port_connect(FD_AUDIO_CONNECTOR, PORT_NONBLOCK).ok()?;
        let mut ao = Self {
            ch_fd,
            sid: 0,
            req_id: 1,
            rate,
            channels: channels.clamp(1, 2),
        };
        let req = OpenStreamReq {
            sample_rate: rate.clamp(8_000, 192_000),
            format: FMT_PCM_S16,
            channels: ao.channels as u8,
            flags: STREAM_FLAG_AUTOPLAY,
        };
        let Some((rh, _)) = ao.rpc_nonblock(OP_OPEN_STREAM, 0, 0, &req.encode()) else {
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

    pub fn matches(&self, rate: u32, channels: u16) -> bool {
        self.rate == rate && self.channels == channels
    }

    fn rpc_nonblock(
        &mut self,
        op: u8,
        flags: u16,
        sid: u32,
        pl: &[u8],
    ) -> Option<(AudioMsgHeader, Vec<u8>)> {
        let id = self.req_id;
        self.req_id = self.req_id.wrapping_add(1).max(1);
        let mut tx = [0u8; AUDIOPROTO_MAX_MSG];
        let n = encode_msg(&mut tx, AudioMsgHeader::new_req(op, flags, id, sid), pl)?;
        let mut send = MsgSpec::new(tx.as_ptr() as u64, n as u64);
        send.flags = MSG_NONBLOCK;
        syscall::chan_send(self.ch_fd, &send).ok()?;
        let mut item = WaitItem {
            fd: self.ch_fd,
            events: WAIT_READABLE,
            revents: 0,
        };
        let spec = WaitSpec::new(&mut item as *mut WaitItem as u64, 1, 12_000_000);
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

    /// Streams a bounded slice of interleaved `i16` frames (returns false if stream broken).
    pub fn write_frames(&mut self, clip: &AudioClip, start_frame: usize, frame_count: usize) -> bool {
        let ch = clip.channels as usize;
        let max_bytes = AUDIOPROTO_INLINE_MAX & !3usize;
        let max_frames_per_pkt = (max_bytes / (ch * 2)).max(1);
        let mut sent_frames = 0usize;
        let mut buf = [0u8; AUDIOPROTO_INLINE_MAX];
        // Push at most 4 inline packets per tick so UI loop remains snappy
        for _ in 0..4 {
            if sent_frames >= frame_count {
                break;
            }
            let f0 = start_frame + sent_frames;
            if f0 >= clip.frames() {
                break;
            }
            let take = (frame_count - sent_frames)
                .min(max_frames_per_pkt)
                .min(clip.frames() - f0);
            let mut pos = 0usize;
            for f in f0..f0 + take {
                for c in 0..ch {
                    let b = clip.samples[f * ch + c].to_le_bytes();
                    buf[pos] = b[0];
                    buf[pos + 1] = b[1];
                    pos += 2;
                }
            }
            match self.rpc_nonblock(OP_WRITE_INLINE, 0, self.sid, &buf[..pos]) {
                Some((h, _)) if h.status == AUDIO_OK => {
                    sent_frames += take;
                }
                _ => return false,
            }
        }
        true
    }

    pub fn set_playing(&mut self, play: bool) {
        let _ = self.rpc_nonblock(if play { OP_PLAY } else { OP_PAUSE }, 0, self.sid, &[]);
    }

    pub fn close(mut self) {
        let _ = self.rpc_nonblock(OP_CLOSE_STREAM, 0, self.sid, &[]);
        let _ = syscall::close(self.ch_fd);
    }
}
