//! RetroSFX — Strictly non-blocking optional `audiosrv` PCM audition stream.
//! Fails silently if `audiosrv` or audio hardware is absent so the UI never blocks.

#![cfg(target_os = "none")]

use abi::{
    MsgSpec, WaitItem, WaitSpec, FD_AUDIO_CONNECTOR, MSG_NONBLOCK, PORT_NONBLOCK, WAIT_READABLE,
};
use alloc::vec::Vec;
use audioproto::{
    decode_msg, encode_msg, AudioMsgHeader, OpenStreamReq, AUDIOPROTO_INLINE_MAX,
    AUDIOPROTO_MAX_MSG, AUDIO_OK, FMT_PCM_S16, OP_CLOSE_STREAM, OP_OPEN_STREAM, OP_WRITE_INLINE,
    STREAM_FLAG_AUTOPLAY,
};
use userlib::syscall;

/// Non-blocking mono 16-bit PCM audio output handle for auditioning SFX clips.
pub struct OptionalAudioOut {
    ch_fd: u32,
    sid: u32,
    req_id: u32,
}

impl OptionalAudioOut {
    pub fn open(sample_rate: u32) -> Option<Self> {
        let ch_fd = syscall::port_connect(FD_AUDIO_CONNECTOR, PORT_NONBLOCK).ok()?;
        let mut ao = Self {
            ch_fd,
            sid: 0,
            req_id: 1,
        };
        let req = OpenStreamReq {
            sample_rate: sample_rate.clamp(8_000, 192_000),
            format: FMT_PCM_S16,
            channels: 1,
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
        // Bounded 10 ms wait so missing/busy audio service never stalls UI
        let spec = WaitSpec::new(&mut item as *mut WaitItem as u64, 1, 10_000_000);
        syscall::wait_any(&spec).ok()?;
        if (item.revents & WAIT_READABLE) == 0 {
            return None;
        }

        let mut rx = [0u8; AUDIOPROTO_MAX_MSG];
        let mut recv = MsgSpec::new(rx.as_mut_ptr() as u64, rx.len() as u64);
        recv.flags = MSG_NONBLOCK;
        let rn = syscall::chan_recv(self.ch_fd, &recv).ok()?;
        let (h, p) = decode_msg(&rx[..rn])?;
        Some((h, p.to_vec()))
    }

    /// Push up to 4 inline packets of mono `i16` samples (returns samples consumed, or `None` if broken).
    pub fn write_mono_chunk(&mut self, samples: &[i16], offset: usize) -> Option<usize> {
        if offset >= samples.len() {
            return Some(0);
        }
        let max_bytes = AUDIOPROTO_INLINE_MAX & !1usize;
        let max_samples = (max_bytes / 2).max(1);
        let mut buf = [0u8; AUDIOPROTO_INLINE_MAX];
        let mut sent = 0usize;

        for _ in 0..4 {
            let start = offset + sent;
            if start >= samples.len() {
                break;
            }
            let take = (samples.len() - start).min(max_samples);
            let mut pos = 0usize;
            for &s in &samples[start..start + take] {
                let le = s.to_le_bytes();
                buf[pos] = le[0];
                buf[pos + 1] = le[1];
                pos += 2;
            }
            match self.rpc_nonblock(OP_WRITE_INLINE, 0, self.sid, &buf[..pos]) {
                Some((h, _)) if h.status == AUDIO_OK => {
                    sent += take;
                }
                _ => return None,
            }
        }
        Some(sent)
    }

    pub fn close(mut self) {
        let _ = self.rpc_nonblock(OP_CLOSE_STREAM, 0, self.sid, &[]);
        let _ = syscall::close(self.ch_fd);
    }
}
