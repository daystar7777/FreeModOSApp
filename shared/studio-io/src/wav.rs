//! Heap-allocated `no_std + alloc` RIFF PCM 16-bit WAV & Standard MIDI File (SMF) codecs.

use alloc::vec::Vec;

/// Encode 16-bit signed mono PCM samples into a standard RIFF WAVE file.
pub fn encode_wav_mono_i16(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let sr = sample_rate.max(8000);
    let data_bytes = (samples.len() as u32).saturating_mul(2);
    let byte_rate = sr.saturating_mul(2);
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36u32.saturating_add(data_bytes)).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes());  // AudioFormat = 1 (PCM)
    out.extend_from_slice(&1u16.to_le_bytes());  // NumChannels = 1
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());  // BlockAlign
    out.extend_from_slice(&16u16.to_le_bytes()); // BitsPerSample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Encode 16-bit signed stereo PCM channels into a standard interleaved RIFF WAVE file.
pub fn encode_wav_stereo_i16(left: &[i16], right: &[i16], sample_rate: u32) -> Vec<u8> {
    let n = left.len().min(right.len());
    let sr = sample_rate.max(8000);
    let data_bytes = (n as u32).saturating_mul(4);
    let byte_rate = sr.saturating_mul(4);
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36u32.saturating_add(data_bytes)).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..n {
        out.extend_from_slice(&left[i].to_le_bytes());
        out.extend_from_slice(&right[i].to_le_bytes());
    }
    out
}

/// Decoded PCM WAV data (mixed to mono `i16` if stereo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedWav {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples_mono: Vec<i16>,
}

/// Decode a standard 8-bit or 16-bit PCM RIFF WAV file.
pub fn decode_wav(bytes: &[u8]) -> Option<DecodedWav> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    let mut fmt_audio = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let sz = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        pos += 8;
        if pos + sz > bytes.len() {
            break;
        }
        let body = &bytes[pos..pos + sz];
        if id == b"fmt " && body.len() >= 16 {
            fmt_audio = u16::from_le_bytes([body[0], body[1]]);
            channels = u16::from_le_bytes([body[2], body[3]]);
            sample_rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            bits = u16::from_le_bytes([body[14], body[15]]);
        } else if id == b"data" {
            data_slice = Some(body);
        }
        pos += sz + (sz & 1);
    }

    if fmt_audio != 1 || channels == 0 || channels > 2 || sample_rate == 0 {
        return None;
    }
    let raw = data_slice?;
    let mut mono = Vec::new();
    match bits {
        16 => {
            let stride = 2 * channels as usize;
            let frames = raw.len() / stride;
            mono.reserve(frames);
            for i in 0..frames {
                let off = i * stride;
                let s0 = i16::from_le_bytes([raw[off], raw[off + 1]]) as i32;
                if channels == 2 {
                    let s1 = i16::from_le_bytes([raw[off + 2], raw[off + 3]]) as i32;
                    mono.push(((s0 + s1) / 2) as i16);
                } else {
                    mono.push(s0 as i16);
                }
            }
        }
        8 => {
            let stride = channels as usize;
            let frames = raw.len() / stride;
            mono.reserve(frames);
            for i in 0..frames {
                let off = i * stride;
                let s0 = (raw[off] as i32 - 128) * 256;
                if channels == 2 {
                    let s1 = (raw[off + 1] as i32 - 128) * 256;
                    mono.push(((s0 + s1) / 2) as i16);
                } else {
                    mono.push(s0 as i16);
                }
            }
        }
        _ => return None,
    }
    Some(DecodedWav { sample_rate, channels, samples_mono: mono })
}

/// Standard MIDI File (SMF) note event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiNote {
    pub tick: u32,
    pub duration: u32,
    pub channel: u8,
    pub pitch: u8,
    pub velocity: u8,
}

fn push_vlq(mut val: u32, out: &mut Vec<u8>) {
    let mut buf = [0u8; 5];
    let mut n = 0usize;
    buf[n] = (val & 0x7F) as u8;
    n += 1;
    val >>= 7;
    while val > 0 {
        buf[n] = ((val & 0x7F) as u8) | 0x80;
        n += 1;
        val >>= 7;
    }
    for i in (0..n).rev() {
        out.push(buf[i]);
    }
}

fn read_vlq(bytes: &[u8], pos: &mut usize) -> Option<u32> {
    let mut val = 0u32;
    for _ in 0..4 {
        let b = *bytes.get(*pos)?;
        *pos += 1;
        val = (val << 7) | ((b & 0x7F) as u32);
        if (b & 0x80) == 0 {
            return Some(val);
        }
    }
    None
}

/// Encode notes into a standards-compliant Standard MIDI File (SMF Type 0).
pub fn encode_midi(bpm: u16, ppq: u16, notes: &[MidiNote]) -> Vec<u8> {
    let bpm = bpm.clamp(30, 300);
    let ppq = ppq.clamp(48, 960);

    // Flatten into timed MIDI events: (tick, kind_order, status, d1, d2)
    let mut evs: Vec<(u32, u8, u8, u8, u8)> = Vec::with_capacity(notes.len() * 2);
    for n in notes {
        let ch = n.channel & 0x0F;
        let pitch = n.pitch & 0x7F;
        let vel = n.velocity.clamp(1, 127);
        evs.push((n.tick, 1, 0x90 | ch, pitch, vel));
        evs.push((n.tick.saturating_add(n.duration.max(1)), 0, 0x80 | ch, pitch, 0));
    }
    evs.sort_by_key(|e| (e.0, e.1, e.2, e.3));

    let mut track = Vec::with_capacity(64 + evs.len() * 6);
    // Tempo meta-event at tick 0 (FF 51 03 tt tt tt)
    let us_per_q = 60_000_000u32 / (bpm as u32);
    track.extend_from_slice(&[
        0x00, 0xFF, 0x51, 0x03,
        ((us_per_q >> 16) & 0xFF) as u8,
        ((us_per_q >> 8) & 0xFF) as u8,
        (us_per_q & 0xFF) as u8,
    ]);

    let mut cur_tick = 0u32;
    for (tick, _, status, d1, d2) in evs {
        let delta = tick.saturating_sub(cur_tick);
        cur_tick = tick;
        push_vlq(delta, &mut track);
        track.push(status);
        track.push(d1);
        track.push(d2);
    }
    // End of Track meta-event
    track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);

    let mut out = Vec::with_capacity(14 + 8 + track.len());
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // Type 0
    out.extend_from_slice(&1u16.to_be_bytes()); // 1 track
    out.extend_from_slice(&ppq.to_be_bytes());
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(track.len() as u32).to_be_bytes());
    out.extend_from_slice(&track);
    out
}

/// Decode a Standard MIDI File (SMF Type 0 or 1) returning `(bpm, ppq, notes)`.
pub fn decode_midi(bytes: &[u8]) -> Option<(u16, u16, Vec<MidiNote>)> {
    if bytes.len() < 14 || &bytes[0..4] != b"MThd" {
        return None;
    }
    let hdr_len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if hdr_len < 6 || bytes.len() < 8 + hdr_len {
        return None;
    }
    let ppq = u16::from_be_bytes([bytes[12], bytes[13]]);
    if ppq == 0 || (ppq & 0x8000) != 0 {
        return None;
    }

    let mut pos = 8 + hdr_len;
    let mut bpm = 120u16;
    let mut notes = Vec::new();

    while pos + 8 <= bytes.len() {
        let tag = &bytes[pos..pos + 4];
        let len = u32::from_be_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        pos += 8;
        let end = pos.checked_add(len)?.min(bytes.len());
        if tag == b"MTrk" {
            let mut tp = pos;
            let mut tick = 0u32;
            let mut running = 0u8;
            let mut active: Vec<(u8, u8, u32, u8)> = Vec::new();
            while tp < end {
                let delta = read_vlq(bytes, &mut tp)?;
                tick = tick.saturating_add(delta);
                if tp >= end {
                    break;
                }
                let b = bytes[tp];
                let status = if (b & 0x80) != 0 {
                    tp += 1;
                    if b < 0xF0 {
                        running = b;
                    }
                    b
                } else {
                    running
                };
                if status == 0xFF {
                    if tp >= end { break; }
                    let meta_type = bytes[tp];
                    tp += 1;
                    let mlen = read_vlq(bytes, &mut tp)? as usize;
                    if meta_type == 0x51 && mlen == 3 && tp + 3 <= end {
                        let us = ((bytes[tp] as u32) << 16) | ((bytes[tp + 1] as u32) << 8) | (bytes[tp + 2] as u32);
                        if us > 0 {
                            bpm = (60_000_000u32 / us).clamp(30, 300) as u16;
                        }
                    }
                    tp = tp.saturating_add(mlen).min(end);
                } else if status == 0xF0 || status == 0xF7 {
                    let slen = read_vlq(bytes, &mut tp)? as usize;
                    tp = tp.saturating_add(slen).min(end);
                } else {
                    let kind = status & 0xF0;
                    let ch = status & 0x0F;
                    let data_len = match kind {
                        0xC0 | 0xD0 => 1,
                        _ => 2,
                    };
                    if tp + data_len > end { break; }
                    let d1 = bytes[tp];
                    let d2 = if data_len == 2 { bytes[tp + 1] } else { 0 };
                    tp += data_len;
                    if kind == 0x90 && d2 > 0 {
                        active.push((ch, d1, tick, d2));
                    } else if kind == 0x80 || (kind == 0x90 && d2 == 0) {
                        if let Some(idx) = active.iter().position(|a| a.0 == ch && a.1 == d1) {
                            let (ach, ap, st, vel) = active.remove(idx);
                            notes.push(MidiNote {
                                tick: st,
                                duration: tick.saturating_sub(st).max(1),
                                channel: ach,
                                pitch: ap,
                                velocity: vel,
                            });
                        }
                    }
                }
            }
        }
        pos = end;
    }

    notes.sort_by_key(|n| (n.tick, n.channel, n.pitch));
    Some((bpm, ppq, notes))
}
