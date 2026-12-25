//! Strictly heap-buffered, non-blocking FreeModOS `audiosrv` stereo PCM output stream.
//! Fails silently if `audiosrv` or audio hardware is absent so the sequencer playhead,
//! oscilloscope, and VU meters always run smoothly without stalling.

#![cfg(target_os = "none")]

use abi::{MsgSpec, WaitItem, WaitSpec, FD_AUDIO_CONNECTOR, MSG_NONBLOCK, PORT_NONBLOCK, WAIT_READABLE};
use alloc::{vec, vec::Vec};
use audioproto::{
    decode_msg, encode_msg, AudioMsgHeader, OpenStreamReq, AUDIOPROTO_INLINE_MAX,
    AUDIOPROTO_MAX_MSG, AUDIO_OK, FMT_PCM_S16, OP_CLOSE_STREAM, OP_OPEN_STREAM, OP_PAUSE, OP_PLAY,
    OP_WRITE_INLINE, STREAM_FLAG_AUTOPLAY,
};
use userlib::syscall;

use crate::dsp::RenderedAudio;

pub struct OptionalAudioOut {
    ch_fd: u32,
    sid: u32,
    req_id: u32,
    rate: u32,
    tx_buf: Vec<u8>,
    rx_buf: Vec<u8>,
    pkt_buf: Vec<u8>,
}

impl OptionalAudioOut {
    pub fn open(rate: u32) -> Option<Self> {
        let ch_fd = syscall::port_connect(FD_AUDIO_CONNECTOR, PORT_NONBLOCK).ok()?;
        let mut ao = Self {
            ch_fd,
            sid: 0,
            req_id: 1,
            rate: rate.clamp(8_000, 96_000),
            tx_buf: vec![0u8; AUDIOPROTO_MAX_MSG],
            rx_buf: vec![0u8; AUDIOPROTO_MAX_MSG],
            pkt_buf: vec![0u8; AUDIOPROTO_INLINE_MAX],
        };
        let req = OpenStreamReq {
            sample_rate: ao.rate,
            format: FMT_PCM_S16,
            channels: 2,
            flags: STREAM_FLAG_AUTOPLAY,
        };
        let Some(rh) = ao.rpc_nonblock(OP_OPEN_STREAM, 0, 0, &req.encode()) else {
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

    pub fn matches(&self, rate: u32) -> bool {
        self.rate == rate
    }

    fn rpc_nonblock(&mut self, op: u8, flags: u16, sid: u32, pl: &[u8]) -> Option<AudioMsgHeader> {
        let id = self.req_id;
        self.req_id = self.req_id.wrapping_add(1).max(1);
        let n = encode_msg(&mut self.tx_buf, AudioMsgHeader::new_req(op, flags, id, sid), pl)?;
        let mut send = MsgSpec::new(self.tx_buf.as_ptr() as u64, n as u64);
        send.flags = MSG_NONBLOCK;
        syscall::chan_send(self.ch_fd, &send).ok()?;
        let mut item = WaitItem {
            fd: self.ch_fd,
            events: WAIT_READABLE,
            revents: 0,
        };
        let spec = WaitSpec::new(&mut item as *mut WaitItem as u64, 1, 10_000_000);
        syscall::wait_any(&spec).ok()?;
        if item.revents & WAIT_READABLE == 0 {
            return None;
        }
        let mut recv = MsgSpec::new(self.rx_buf.as_mut_ptr() as u64, self.rx_buf.len() as u64);
        recv.flags = MSG_NONBLOCK;
        let rn = syscall::chan_recv(self.ch_fd, &recv).ok()?;
        let (h, _) = decode_msg(&self.rx_buf[..rn])?;
        Some(h)
    }

    /// Streams a bounded slice of stereo interleaved `i16` frames (wrapping cleanly at loop end).
    pub fn write_looping_frames(
        &mut self,
        audio: &RenderedAudio,
        start_frame: usize,
        frame_count: usize,
    ) -> bool {
        let total = audio.frames();
        if total == 0 {
            return true;
        }
        let max_bytes = AUDIOPROTO_INLINE_MAX & !3usize;
        let max_frames_per_pkt = (max_bytes / 4).max(1);
        let mut sent = 0usize;
        for _ in 0..4 {
            if sent >= frame_count {
                break;
            }
            let take = (frame_count - sent).min(max_frames_per_pkt);
            let mut pos = 0usize;
            for i in 0..take {
                let idx = (start_frame + sent + i) % total;
                let lb = audio.left[idx].to_le_bytes();
                let rb = audio.right[idx].to_le_bytes();
                self.pkt_buf[pos] = lb[0];
                self.pkt_buf[pos + 1] = lb[1];
                self.pkt_buf[pos + 2] = rb[0];
                self.pkt_buf[pos + 3] = rb[1];
                pos += 4;
            }
            let payload_len = pos;
            let id = self.req_id;
            self.req_id = self.req_id.wrapping_add(1).max(1);
            let Some(n) = encode_msg(
                &mut self.tx_buf,
                AudioMsgHeader::new_req(OP_WRITE_INLINE, 0, id, self.sid),
                &self.pkt_buf[..payload_len],
            ) else {
                return false;
            };
            let mut send = MsgSpec::new(self.tx_buf.as_ptr() as u64, n as u64);
            send.flags = MSG_NONBLOCK;
            if syscall::chan_send(self.ch_fd, &send).is_err() {
                return false;
            }
            let mut item = WaitItem {
                fd: self.ch_fd,
                events: WAIT_READABLE,
                revents: 0,
            };
            let spec = WaitSpec::new(&mut item as *mut WaitItem as u64, 1, 10_000_000);
            if syscall::wait_any(&spec).is_err() || (item.revents & WAIT_READABLE == 0) {
                return false;
            }
            let mut recv = MsgSpec::new(self.rx_buf.as_mut_ptr() as u64, self.rx_buf.len() as u64);
            recv.flags = MSG_NONBLOCK;
            let Ok(rn) = syscall::chan_recv(self.ch_fd, &recv) else {
                return false;
            };
            let Some((h, _)) = decode_msg(&self.rx_buf[..rn]) else {
                return false;
            };
            if h.status != AUDIO_OK {
                return false;
            }
            sent += take;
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
