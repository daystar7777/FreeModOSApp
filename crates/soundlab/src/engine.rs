//! Pure fixed-point audio DSP engine, RIFF/WAVE PCM codec, synthesizer,
//! waveform peak/RMS projector, 24-band Goertzel spectrum analyzer, and undo history.
//! Compiles on both host (`cargo test`) and bare-metal `x86_64-unknown-none` (`no_std`).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::{
    format,
    string::String,
    vec,
    vec::Vec,
};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

use crate::layout::{BrowseDir, DspEffect, EditAction, SidebarTab, WaveShape};

pub const MAX_FRAMES: usize = 48_000 * 60; // 60s @ 48 kHz max clip size
pub const MAX_UNDO_STEPS: usize = 8;
pub const MAX_UNDO_BYTES: usize = 8 * 1024 * 1024;
pub const SPECTRUM_BANDS: usize = 24;

pub const SAMPLE_RATES: [u32; 3] = [22_050, 44_100, 48_000];

pub const PRESET_NAMES: [&str; 4] = [
    "1. Synth Arpeggio",
    "2. A440 Calibration",
    "3. Beat & Bass Groove",
    "4. Chirp & Cmaj7 Pad",
];

pub const SPECTRUM_FREQS: [u32; SPECTRUM_BANDS] = [
    60, 80, 105, 135, 175, 220, 280, 350, 440, 550, 700, 880, 1100, 1400, 1760, 2200, 2800, 3500,
    4400, 5500, 6800, 8200, 9600, 10800,
];

// ============================================================================
// Pure Integer / Fixed-Point Math (Zero Float)
// ============================================================================

/// High-precision fixed-point sine: `phase` spans `[0, 2*pi)` across `0..=u32::MAX`.
/// Returns Q15 signed amplitude in `-32767..=32767` (> 94 dB SNR, bit-accurate to 16-bit PCM).
pub fn sin_q15(phase: u32) -> i32 {
    let quad = phase >> 30;
    let frac_u30 = phase & 0x3FFF_FFFF;
    let t_u30 = match quad {
        0 | 2 => frac_u30,
        _ => 0x4000_0000u32.saturating_sub(frac_u30),
    };
    // Map [0, 2^30] -> u in [0, 32768]
    let u = (t_u30 >> 15) as i64;
    let u2 = (u * u) >> 15; // Q15

    // 9th-order Taylor coefficients for sin(pi/2 * u) scaled by 2^30.
    const C1: i64 = 1_686_629_713;
    const C3: i64 = 693_598_606;
    const C5: i64 = 85_569_306;
    const C7: i64 = 5_026_995;
    const C9: i64 = 172_272;

    let mut acc = C9;
    acc = C7 - ((acc * u2) >> 15);
    acc = C5 - ((acc * u2) >> 15);
    acc = C3 - ((acc * u2) >> 15);
    acc = C1 - ((acc * u2) >> 15);
    let val_q30 = (acc * u) >> 15;
    // Scale Q30 -> Q15 (32767 full scale)
    let mag = ((val_q30 * 32_767) >> 30).clamp(0, 32_767) as i32;
    if quad >= 2 { -mag } else { mag }
}

/// Fixed-point cosine in `-32767..=32767`.
#[inline]
pub fn cos_q15(phase: u32) -> i32 {
    sin_q15(phase.wrapping_add(1u32 << 30))
}

/// Converts peak amplitude `0..=32768` to dBFS in tenths of a decibel (`-960..=0`).
/// E.g., `32768 -> 0` (`0.0 dB`), `16384 -> -60` (`-6.0 dB`), `0 -> -960` (`-96.0 dB`).
pub fn amp_to_db_tenths(amp: u32) -> i32 {
    if amp == 0 {
        return -960;
    }
    let clamped = amp.min(32_768);
    if clamped >= 32_768 {
        return 0;
    }
    // 2000 * log10(1 + k/16) in hundredths of a dB for k = 0..=16.
    const MANTISSA_CENTS: [i32; 17] = [
        0, 53, 102, 149, 194, 236, 277, 315, 352, 388, 422, 455, 486, 517, 546, 575, 602,
    ];
    let msb = 31 - clamped.leading_zeros(); // 0..=14
    let norm = clamped << (15 - msb); // [32768, 65535]
    let diff = norm - 32_768; // 0..32767
    let idx = (diff >> 11) as usize; // 0..=15
    let frac = (diff & 2047) as i32;
    let lo = MANTISSA_CENTS[idx];
    let hi = MANTISSA_CENTS[idx + 1];
    let mant = lo + (((hi - lo) * frac + 1024) >> 11);
    let octaves = (msb as i32) - 15; // negative
    let db_cents = octaves * 602 + mant;
    let tenths = if db_cents >= 0 {
        (db_cents + 5) / 10
    } else {
        (db_cents - 5) / 10
    };
    tenths.clamp(-960, 0)
}

/// Formats tenths of dB as e.g. `-1.8 dB`, `0.0 dB`, or `-inf dB`.
pub fn format_db_tenths(db_tenths: i32) -> String {
    if db_tenths <= -960 {
        return String::from("-inf dB");
    }
    if db_tenths < 0 {
        let abs = -db_tenths;
        format!("-{}.{} dB", abs / 10, abs % 10)
    } else {
        format!("{}.{} dB", db_tenths / 10, db_tenths % 10)
    }
}

/// Formats milliseconds as `MM:SS.mmm` or compact `S.mms`.
pub fn format_timecode(ms: u64) -> String {
    let mins = ms / 60_000;
    let secs = (ms / 1_000) % 60;
    let rem = ms % 1_000;
    format!("{:02}:{:02}.{:03}", mins.min(99), secs, rem)
}

pub fn format_short_sec(ms: u64) -> String {
    let secs = ms / 1_000;
    let hundredths = (ms % 1_000) / 10;
    format!("{secs}.{hundredths:02}s")
}

pub fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{}.{} KB", bytes / 1024, (bytes % 1024) * 10 / 1024)
    } else {
        format!(
            "{}.{} MB",
            bytes / (1024 * 1024),
            (bytes % (1024 * 1024)) * 10 / (1024 * 1024)
        )
    }
}

/// Soft-clipping saturator in i16 range: linear up to ±28000, smooth knee up to ±32767.
#[inline]
pub fn soft_saturate_i16(x: i32) -> i16 {
    const KNEE: i32 = 28_000;
    const CEIL: i32 = 32_767;
    if x >= -KNEE && x <= KNEE {
        return x as i16;
    }
    let sign = if x < 0 { -1 } else { 1 };
    let over = (x.saturating_abs() - KNEE).max(0) as i64;
    let headroom = (CEIL - KNEE) as i64; // 4767
    // Hyperbolic knee: headroom * over / (over + headroom)
    let compressed = (headroom * over) / (over + headroom);
    let mag = (KNEE as i64 + compressed).min(CEIL as i64) as i32;
    (sign * mag) as i16
}

/// Nearest musical pitch label for common frequencies (e.g., 440 -> "A4").
pub fn freq_note_hint(hz: u32) -> &'static str {
    match hz {
        110 => "A2",
        131 => "C3",
        147 => "D3",
        165 => "E3",
        196 => "G3",
        220 => "A3",
        262 => "C4",
        294 => "D4",
        330 => "E4",
        349 => "F4",
        392 => "G4",
        440 => "A4",
        494 => "B4",
        523 => "C5",
        587 => "D5",
        659 => "E5",
        784 => "G5",
        880 => "A5",
        1047 => "C6",
        1319 => "E6",
        1760 => "A6",
        _ => "",
    }
}

// ============================================================================
// Core Audio Data Structures & RIFF/WAVE Codec
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioClip {
    pub sample_rate: u32,
    pub channels: u16, // 1 = Mono, 2 = Stereo
    /// Interleaved signed 16-bit PCM samples (`len == frames * channels`).
    pub samples: Vec<i16>,
}

impl AudioClip {
    pub fn new(sample_rate: u32, channels: u16, samples: Vec<i16>) -> Self {
        let ch = channels.clamp(1, 2);
        let sr = sample_rate.clamp(4_000, 192_000);
        let usable = (samples.len() / ch as usize) * ch as usize;
        let mut s = samples;
        s.truncate(usable);
        Self {
            sample_rate: sr,
            channels: ch,
            samples: s,
        }
    }

    #[inline]
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1) as usize
    }

    #[inline]
    pub fn duration_ms(&self) -> u64 {
        let f = self.frames() as u64;
        f.saturating_mul(1_000) / self.sample_rate.max(1) as u64
    }

    #[inline]
    pub fn frame_to_ms(&self, frame: usize) -> u64 {
        (frame as u64).saturating_mul(1_000) / self.sample_rate.max(1) as u64
    }

    #[inline]
    pub fn byte_size(&self) -> usize {
        self.samples.len() * 2
    }

    #[inline]
    pub fn sample_at(&self, frame: usize, ch: usize) -> i16 {
        let ch_count = self.channels.max(1) as usize;
        let idx = frame.saturating_mul(ch_count) + ch.min(ch_count - 1);
        self.samples.get(idx).copied().unwrap_or(0)
    }

    #[inline]
    pub fn mono_at(&self, frame: usize) -> i16 {
        if self.channels == 1 {
            self.sample_at(frame, 0)
        } else {
            let l = self.sample_at(frame, 0) as i32;
            let r = self.sample_at(frame, 1) as i32;
            ((l + r) >> 1) as i16
        }
    }
}

/// Decodes an uncompressed PCM RIFF/WAVE file (8-bit unsigned, 16-bit signed LE, or 24-bit signed LE).
pub fn decode_wav(bytes: &[u8]) -> Result<AudioClip, &'static str> {
    if bytes.len() < 44 {
        return Err("File too short for WAV header");
    }
    if &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Not a valid RIFF/WAVE file");
    }

    let mut pos = 12usize;
    let mut audio_format = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut saw_fmt = false;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let chunk_len =
            u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]])
                as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(chunk_len).min(bytes.len());

        if id == b"fmt " {
            if body_end - body_start < 16 {
                return Err("Truncated WAV fmt chunk");
            }
            let b = &bytes[body_start..body_end];
            audio_format = u16::from_le_bytes([b[0], b[1]]);
            channels = u16::from_le_bytes([b[2], b[3]]);
            sample_rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            bits_per_sample = u16::from_le_bytes([b[14], b[15]]);
            saw_fmt = true;
        } else if id == b"data" {
            data_slice = Some(&bytes[body_start..body_end]);
            if saw_fmt {
                break;
            }
        }

        // RIFF chunks are padded to even byte offsets.
        let advance = chunk_len.saturating_add(chunk_len & 1);
        let next = body_start.saturating_add(advance);
        if next <= pos {
            break;
        }
        pos = next;
    }

    if !saw_fmt {
        return Err("Missing WAV fmt chunk");
    }
    if audio_format != 1 {
        return Err("Only uncompressed PCM WAV is supported");
    }
    if channels == 0 || channels > 2 {
        return Err("Only Mono or Stereo WAV is supported");
    }
    if sample_rate < 4_000 || sample_rate > 192_000 {
        return Err("Unsupported sample rate");
    }
    let bytes_per_sample = match bits_per_sample {
        8 => 1usize,
        16 => 2usize,
        24 => 3usize,
        _ => return Err("Only 8/16/24-bit PCM WAV supported"),
    };
    let raw = data_slice.ok_or("Missing WAV data chunk")?;
    let frame_stride = bytes_per_sample * channels as usize;
    if frame_stride == 0 || raw.len() < frame_stride {
        return Err("Empty WAV audio data");
    }
    let frames = (raw.len() / frame_stride).min(MAX_FRAMES);
    let total_samples = frames * channels as usize;
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(total_samples)
        .map_err(|_| "Out of memory decoding WAV")?;

    match bits_per_sample {
        8 => {
            for &b in &raw[..total_samples] {
                samples.push(((b as i32 - 128) << 8) as i16);
            }
        }
        16 => {
            for ch in raw[..total_samples * 2].chunks_exact(2) {
                samples.push(i16::from_le_bytes([ch[0], ch[1]]));
            }
        }
        24 => {
            for ch in raw[..total_samples * 3].chunks_exact(3) {
                // Upper 16 bits of signed 24-bit LE PCM.
                samples.push(i16::from_le_bytes([ch[1], ch[2]]));
            }
        }
        _ => return Err("Unsupported bit depth"),
    }

    Ok(AudioClip::new(sample_rate, channels, samples))
}

/// Encodes an `AudioClip` into a canonical 44-byte header 16-bit signed LE PCM RIFF/WAVE buffer.
pub fn encode_wav(clip: &AudioClip) -> Vec<u8> {
    let ch = clip.channels.clamp(1, 2);
    let sr = clip.sample_rate.clamp(4_000, 192_000);
    let data_bytes = (clip.samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sr.saturating_mul(ch as u32).saturating_mul(2);
    let block_align = ch * 2;

    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // format = PCM
    out.extend_from_slice(&ch.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes()); // 16 bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in &clip.samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

// ============================================================================
// Tone Synthesizer & Starter Studio Presets
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SynthParams {
    pub shape: WaveShape,
    pub freq_hz: u32,
    pub duration_ms: u32,
    pub amplitude_pct: u8, // 10..=100
    pub rate_index: usize, // 0..3 -> SAMPLE_RATES
}

impl Default for SynthParams {
    fn default() -> Self {
        Self {
            shape: WaveShape::Sine,
            freq_hz: 440,
            duration_ms: 2000,
            amplitude_pct: 80,
            rate_index: 0,
        }
    }
}

impl SynthParams {
    pub fn sample_rate(&self) -> u32 {
        SAMPLE_RATES.get(self.rate_index).copied().unwrap_or(22_050)
    }
}

#[inline]
fn phase_inc(freq_hz: u32, sample_rate: u32) -> u32 {
    (((freq_hz as u64) << 32) / (sample_rate.max(1) as u64)) as u32
}

#[inline]
fn osc_sample(shape: WaveShape, phase: u32) -> i32 {
    match shape {
        WaveShape::Sine => sin_q15(phase),
        WaveShape::Square => {
            // Mildly softened square (fundamental + 3rd + 5th + 7th harmonics) for crisp waveform
            let s1 = sin_q15(phase);
            let s3 = sin_q15(phase.wrapping_mul(3)) / 3;
            let s5 = sin_q15(phase.wrapping_mul(5)) / 5;
            let s7 = sin_q15(phase.wrapping_mul(7)) / 7;
            ((s1 + s3 + s5 + s7) * 4 / 5).clamp(-32_767, 32_767)
        }
        WaveShape::Saw => {
            // Maps 0..=u32::MAX linearly to -32767..=+32767
            ((phase >> 16) as i32) - 32_768
        }
        WaveShape::Triangle => {
            let p16 = (phase >> 16) as i32; // 0..65535
            if p16 < 16_384 {
                p16 * 2
            } else if p16 < 49_152 {
                32_767 - (p16 - 16_384) * 2
            } else {
                -32_767 + (p16 - 49_152) * 2
            }
        }
        WaveShape::Chord | WaveShape::Chirp => sin_q15(phase),
    }
}

/// Synthesizes a stereo PCM clip from `SynthParams` with smooth anti-click attack/release ramps.
pub fn synthesize_tone(p: &SynthParams) -> AudioClip {
    synthesize_tone_at_rate(p, p.sample_rate())
}

/// Synthesizes a stereo PCM clip from `SynthParams` at an explicit target sample rate.
pub fn synthesize_tone_at_rate(p: &SynthParams, sr: u32) -> AudioClip {
    let sr = sr.clamp(4_000, 192_000);
    let frames = ((sr as u64 * p.duration_ms.clamp(200, 10_000) as u64) / 1_000)
        .clamp(64, MAX_FRAMES as u64) as usize;
    let amp = (p.amplitude_pct.clamp(5, 100) as i32 * 32_767) / 100;
    let fade_frames = (sr as usize / 100).min(frames / 4).max(1); // 10ms anti-click

    let mut samples = Vec::with_capacity(frames * 2);
    let mut ph_l = 0u32;
    let mut ph_r = 0u32;
    let mut ph_3 = 0u32;
    let mut ph_5 = 0u32;

    let inc_base = phase_inc(p.freq_hz, sr);
    let inc_3 = phase_inc((p.freq_hz * 5) / 4, sr);
    let inc_5 = phase_inc((p.freq_hz * 3) / 2, sr);
    let inc_detune = phase_inc(p.freq_hz.saturating_add(2), sr);

    for i in 0..frames {
        let env = if i < fade_frames {
            (i as i32 * 1024) / fade_frames as i32
        } else if i + fade_frames >= frames {
            ((frames - 1 - i) as i32 * 1024) / fade_frames as i32
        } else {
            1024
        };

        let (raw_l, raw_r) = match p.shape {
            WaveShape::Chord => {
                let root_l = sin_q15(ph_l);
                let root_r = sin_q15(ph_r);
                let third = sin_q15(ph_3);
                let fifth = sin_q15(ph_5);
                let l = (root_l * 5 + third * 4 + fifth * 4) / 13;
                let r = (root_r * 5 + third * 4 + fifth * 4) / 13;
                ph_l = ph_l.wrapping_add(inc_base);
                ph_r = ph_r.wrapping_add(inc_detune);
                ph_3 = ph_3.wrapping_add(inc_3);
                ph_5 = ph_5.wrapping_add(inc_5);
                (l, r)
            }
            WaveShape::Chirp => {
                // Sweep from f/2 up to 2*f across duration
                let f_start = (p.freq_hz / 2).max(55) as u64;
                let f_end = (p.freq_hz * 2).min(sr / 3) as u64;
                let cur_f = f_start + ((f_end - f_start) * i as u64) / frames.max(1) as u64;
                let inc = phase_inc(cur_f as u32, sr);
                let l = sin_q15(ph_l);
                let r = sin_q15(ph_l.wrapping_add(0x0A00_0000));
                ph_l = ph_l.wrapping_add(inc);
                (l, r)
            }
            other => {
                let v = osc_sample(other, ph_l);
                ph_l = ph_l.wrapping_add(inc_base);
                (v, v)
            }
        };

        let sl = (((raw_l as i64 * amp as i64) >> 15) * env as i64) >> 10;
        let sr_v = (((raw_r as i64 * amp as i64) >> 15) * env as i64) >> 10;
        samples.push(sl.clamp(-32_767, 32_767) as i16);
        samples.push(sr_v.clamp(-32_767, 32_767) as i16);
    }

    AudioClip::new(sr, 2, samples)
}

/// Builds one of the 4 built-in studio demo presets.
pub fn build_preset(idx: usize) -> (String, AudioClip) {
    match idx {
        0 => (String::from("synth_arpeggio.wav"), preset_synth_arpeggio()),
        1 => (String::from("a440_calibration.wav"), preset_a440_reference()),
        2 => (String::from("beat_bass_groove.wav"), preset_beat_groove()),
        _ => (String::from("chirp_cmaj7_pad.wav"), preset_chirp_pad()),
    }
}

/// Preset 0 (Default): Lush 3.2s stereo Cmaj9 synth arpeggio with harmonic plucks & sub pad.
fn preset_synth_arpeggio() -> AudioClip {
    const SR: u32 = 22_050;
    const FRAMES: usize = 70_560; // 3.20s
    const NOTES: [u32; 8] = [262, 330, 392, 494, 587, 494, 392, 330]; // C4 E4 G4 B4 D5 B4 G4 E4
    const NOTE_LEN: usize = FRAMES / 8; // 8820 frames = 0.40s per note

    let mut samples = Vec::with_capacity(FRAMES * 2);
    let mut ph_mel = 0u32;
    let mut ph_harm = 0u32;
    let mut ph_sub = 0u32;
    let mut ph_pad = 0u32;
    let inc_sub = phase_inc(131, SR); // C3 bass
    let inc_pad = phase_inc(196, SR); // G3 fifth pad

    for i in 0..FRAMES {
        let note_idx = (i / NOTE_LEN).min(NOTES.len() - 1);
        let local = i - note_idx * NOTE_LEN;
        let freq = NOTES[note_idx];

        // Percussive pluck envelope per note: fast 12ms attack, smooth curved decay
        let attack = 260usize;
        let pluck_env: i64 = if local < attack {
            (local as i64 * 1024) / attack as i64
        } else {
            let rem = (NOTE_LEN - local) as i64;
            let span = (NOTE_LEN - attack) as i64;
            let lin = (rem * 1024) / span;
            // Squared curve for natural acoustic decay + sustain floor
            ((lin * lin) >> 10) * 880 / 1024 + 144
        };

        // Subtle global breath swell + tail release
        let master_env: i64 = if i < 600 {
            (i as i64 * 1024) / 600
        } else if i + 2_200 >= FRAMES {
            ((FRAMES - 1 - i) as i64 * 1024) / 2_200
        } else {
            1024
        };

        // Stereo ping-pong pan across notes
        let pan_l: i64 = if note_idx % 2 == 0 { 920 } else { 660 };
        let pan_r: i64 = if note_idx % 2 == 0 { 660 } else { 920 };

        let inc_m = phase_inc(freq, SR);
        let inc_h = phase_inc(freq * 2, SR);

        let mel = sin_q15(ph_mel) as i64;
        let harm = (sin_q15(ph_harm) as i64 * pluck_env) >> 11; // brighter on attack
        let voice = ((mel * 7 + harm * 4) / 10) * pluck_env >> 10;

        let sub = (sin_q15(ph_sub) as i64 * 310) >> 10;
        let pad = (sin_q15(ph_pad) as i64 * 220) >> 10;

        let l_raw = (((voice * pan_l) >> 10) + sub + pad) * master_env >> 10;
        let r_raw = (((voice * pan_r) >> 10) + sub - (pad / 2)) * master_env >> 10;

        samples.push(soft_saturate_i16((l_raw * 9 / 10) as i32));
        samples.push(soft_saturate_i16((r_raw * 9 / 10) as i32));

        ph_mel = ph_mel.wrapping_add(inc_m);
        ph_harm = ph_harm.wrapping_add(inc_h);
        ph_sub = ph_sub.wrapping_add(inc_sub);
        ph_pad = ph_pad.wrapping_add(inc_pad);
    }

    AudioClip::new(SR, 2, samples)
}

/// Preset 1: Clean 440 Hz reference calibration sine (2.0s, 44.1 kHz, Mono).
fn preset_a440_reference() -> AudioClip {
    const SR: u32 = 44_100;
    const FRAMES: usize = 88_200; // 2.00s
    let inc = phase_inc(440, SR);
    let mut ph = 0u32;
    let mut samples = Vec::with_capacity(FRAMES);
    let fade = 1_100usize; // 25ms
    for i in 0..FRAMES {
        let env = if i < fade {
            (i as i64 * 1024) / fade as i64
        } else if i + fade >= FRAMES {
            ((FRAMES - 1 - i) as i64 * 1024) / fade as i64
        } else {
            1024
        };
        // -2.0 dBFS target (~26028)
        let s = ((sin_q15(ph) as i64 * 26_028) >> 15) * env >> 10;
        samples.push(s.clamp(-32_767, 32_767) as i16);
        ph = ph.wrapping_add(inc);
    }
    AudioClip::new(SR, 1, samples)
}

/// Preset 2: Rhythmic 2.4s electronic kick + snare/hat + bass groove with dramatic transients.
fn preset_beat_groove() -> AudioClip {
    const SR: u32 = 22_050;
    const FRAMES: usize = 52_920; // 2.40s = 8 eighth-notes (300ms each = 6615 frames)
    const STEP: usize = 6_615;
    let mut samples = Vec::with_capacity(FRAMES * 2);

    let mut ph_kick = 0u32;
    let mut ph_bass = 0u32;
    let mut lfsr: u32 = 0xACE1_9537;
    let bass_notes: [u32; 8] = [110, 110, 131, 147, 110, 165, 147, 131];

    for i in 0..FRAMES {
        let step_idx = (i / STEP).min(7);
        let local = i - step_idx * STEP;

        // Kick on steps 0, 2, 4, 6 with pitch drop 160 Hz -> 48 Hz
        let mut kick = 0i64;
        if step_idx % 2 == 0 && local < 4_200 {
            let decay = ((4_200 - local) as i64 * 1024) / 4_200;
            let k_env = (decay * decay) >> 10;
            let k_freq = 48 + (112 * k_env / 1024) as u32;
            ph_kick = ph_kick.wrapping_add(phase_inc(k_freq, SR));
            kick = (sin_q15(ph_kick) as i64 * k_env * 24_000) >> 25;
        } else if local == 0 {
            ph_kick = 0;
        }

        // Crisp LFSR hi-hat / snare burst on odd steps (1, 3, 5, 7)
        lfsr ^= lfsr << 13;
        lfsr ^= lfsr >> 17;
        lfsr ^= lfsr << 5;
        let noise = ((lfsr >> 16) as i16) as i64;
        let hat = if step_idx % 2 == 1 && local < 2_400 {
            let d = ((2_400 - local) as i64 * 1024) / 2_400;
            let h_env = (d * d * d) >> 20;
            (noise * h_env * 16_000) >> 25
        } else if local < 700 {
            let d = ((700 - local) as i64 * 1024) / 700;
            (noise * d * 5_000) >> 25
        } else {
            0
        };

        // Sawtooth bassline
        let b_env = if local < 150 {
            (local as i64 * 1024) / 150
        } else {
            (((STEP - local) as i64 * 780) / STEP as i64) + 240
        };
        ph_bass = ph_bass.wrapping_add(phase_inc(bass_notes[step_idx], SR));
        let bass_osc = (osc_sample(WaveShape::Saw, ph_bass) as i64 + sin_q15(ph_bass) as i64) >> 1;
        let bass = (bass_osc * b_env * 11_000) >> 25;

        let l = kick + bass + hat;
        let r = kick + (bass * 9 / 10) - (hat * 8 / 10);
        samples.push(soft_saturate_i16(l as i32));
        samples.push(soft_saturate_i16(r as i32));
    }

    AudioClip::new(SR, 2, samples)
}

/// Preset 3: Rising stereo chirp sweep into a shimmering Cmaj7 pad (3.0s, 22.05 kHz Stereo).
fn preset_chirp_pad() -> AudioClip {
    const SR: u32 = 22_050;
    const FRAMES: usize = 66_150; // 3.00s
    const SPLIT: usize = 26_460; // 1.20s chirp, 1.80s pad
    let mut samples = Vec::with_capacity(FRAMES * 2);

    let mut ph_sw = 0u32;
    let mut ph_c = 0u32;
    let mut ph_e = 0u32;
    let mut ph_g = 0u32;
    let mut ph_b = 0u32;
    let mut ph_lfo = 0u32;

    let inc_c = phase_inc(262, SR);
    let inc_e = phase_inc(330, SR);
    let inc_g = phase_inc(392, SR);
    let inc_b = phase_inc(494, SR);
    let inc_lfo = phase_inc(3, SR); // 3 Hz gentle stereo tremolo

    for i in 0..FRAMES {
        let mut l = 0i64;
        let mut r = 0i64;

        if i < SPLIT {
            let f = 180 + ((1_260u64 * i as u64) / SPLIT as u64) as u32;
            ph_sw = ph_sw.wrapping_add(phase_inc(f, SR));
            let env = if i < 800 {
                (i as i64 * 1024) / 800
            } else if i + 2_200 >= SPLIT {
                ((SPLIT - i) as i64 * 1024) / 2_200
            } else {
                1024
            };
            let s = (sin_q15(ph_sw) as i64 * env * 22_000) >> 25;
            l += s;
            r += (sin_q15(ph_sw.wrapping_add(0x1800_0000)) as i64 * env * 22_000) >> 25;
        }

        if i + 2_200 >= SPLIT {
            let p_idx = i.saturating_sub(SPLIT.saturating_sub(2_200));
            let p_len = FRAMES - (SPLIT - 2_200);
            let env = if p_idx < 3_000 {
                (p_idx as i64 * 1024) / 3_000
            } else if p_idx + 4_500 >= p_len {
                ((p_len - 1 - p_idx) as i64 * 1024) / 4_500
            } else {
                1024
            };
            let lfo = sin_q15(ph_lfo) as i64; // -32767..32767
            let mod_l = 860 + ((lfo * 160) >> 15);
            let mod_r = 860 - ((lfo * 160) >> 15);
            let chord = (sin_q15(ph_c) as i64
                + sin_q15(ph_e) as i64
                + sin_q15(ph_g) as i64
                + sin_q15(ph_b) as i64)
                >> 2;
            l += (((chord * env) >> 10) * mod_l * 24_000) >> 25;
            r += (((chord * env) >> 10) * mod_r * 24_000) >> 25;

            ph_c = ph_c.wrapping_add(inc_c);
            ph_e = ph_e.wrapping_add(inc_e);
            ph_g = ph_g.wrapping_add(inc_g);
            ph_b = ph_b.wrapping_add(inc_b);
            ph_lfo = ph_lfo.wrapping_add(inc_lfo);
        }

        samples.push(soft_saturate_i16(l as i32));
        samples.push(soft_saturate_i16(r as i32));
    }

    AudioClip::new(SR, 2, samples)
}

// ============================================================================
// Telemetry, Waveform Projection & Spectrum Analysis
// ============================================================================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioMetrics {
    pub peak: u16,
    pub peak_db_tenths: i32,
    pub rms: u16,
    pub rms_db_tenths: i32,
    pub crest_db_tenths: i32,
    pub dc_offset_permille: i32, // -1000..=1000
    pub clipped_samples: u32,
}

/// Computes exact peak, RMS, crest factor, DC offset, and clip count over `[start_frame, end_frame)`.
pub fn analyze_metrics(clip: &AudioClip, start_frame: usize, end_frame: usize) -> AudioMetrics {
    let total = clip.frames();
    if total == 0 {
        return AudioMetrics {
            peak_db_tenths: -960,
            rms_db_tenths: -960,
            ..Default::default()
        };
    }
    let s0 = start_frame.min(total);
    let s1 = end_frame.min(total);
    if s1 <= s0 {
        return AudioMetrics {
            peak_db_tenths: -960,
            rms_db_tenths: -960,
            ..Default::default()
        };
    }
    let ch = clip.channels as usize;
    let slice = &clip.samples[s0 * ch..s1 * ch];
    if slice.is_empty() {
        return AudioMetrics {
            peak_db_tenths: -960,
            rms_db_tenths: -960,
            ..Default::default()
        };
    }

    let mut peak = 0u32;
    let mut sum_sq: u128 = 0;
    let mut sum_val: i64 = 0;
    let mut clipped = 0u32;

    for &s in slice {
        let a = (s as i32).unsigned_abs();
        if a > peak {
            peak = a;
        }
        if a >= 32_760 {
            clipped = clipped.saturating_add(1);
        }
        sum_sq += (a as u128) * (a as u128);
        sum_val += s as i64;
    }

    let count = slice.len() as u128;
    let mean_sq = (sum_sq / count) as u64;
    let rms = mean_sq.isqrt().min(32_768) as u16;
    let peak_u16 = peak.min(32_768) as u16;
    let peak_db = amp_to_db_tenths(peak_u16 as u32);
    let rms_db = amp_to_db_tenths(rms as u32);
    let crest = if rms > 0 {
        (peak_db - rms_db).max(0)
    } else {
        0
    };
    let dc_permille = ((sum_val * 1000) / (slice.len() as i64 * 32_768)) as i32;

    AudioMetrics {
        peak: peak_u16,
        peak_db_tenths: peak_db,
        rms,
        rms_db_tenths: rms_db,
        crest_db_tenths: crest,
        dc_offset_permille: dc_permille,
        clipped_samples: clipped,
    }
}

/// Per-pixel waveform column summary for crisp dual-layer (peak + RMS) rendering.
#[derive(Debug, Clone, Copy, Default)]
pub struct WaveColumn {
    pub min_val: i16,
    pub max_val: i16,
    pub rms_val: u16,
}

/// Projects `[view_start, view_start + view_len)` of channel `ch` onto `cols` pixel columns.
pub fn compute_waveform_columns(
    clip: &AudioClip,
    channel: usize,
    view_start: usize,
    view_len: usize,
    cols: usize,
) -> Vec<WaveColumn> {
    let mut out = vec![WaveColumn::default(); cols];
    let total = clip.frames();
    if total == 0 || cols == 0 || view_len == 0 {
        return out;
    }
    let ch_count = clip.channels.max(1) as usize;
    let ch = channel.min(ch_count - 1);

    for (px, col) in out.iter_mut().enumerate() {
        let f0 = view_start + ((px as u64 * view_len as u64) / cols as u64) as usize;
        let f1 = view_start + ((((px + 1) as u64) * view_len as u64) / cols as u64) as usize;
        let start = f0.min(total.saturating_sub(1));
        let end = f1.max(start + 1).min(total);
        let span = end - start;
        // Stride very wide views so UI stays < 1ms even for long clips
        let step = (span / 96).max(1);

        let mut min_v = i16::MAX;
        let mut max_v = i16::MIN;
        let mut sum_sq: u64 = 0;
        let mut cnt: u64 = 0;
        let mut f = start;
        while f < end {
            let v = clip.samples[f * ch_count + ch];
            if v < min_v {
                min_v = v;
            }
            if v > max_v {
                max_v = v;
            }
            let a = (v as i32).unsigned_abs() as u64;
            sum_sq = sum_sq.saturating_add(a * a);
            cnt += 1;
            f += step;
        }
        if cnt > 0 {
            col.min_val = min_v;
            col.max_val = max_v;
            col.rms_val = (sum_sq / cnt).isqrt().min(32_767) as u16;
        }
    }
    out
}

/// Computes a 24-band Hann-windowed Goertzel spectrum centered around `center_frame`.
/// Returns 24 bar levels in `0..=100` (mapped from -58 dBFS .. 0 dBFS).
pub fn compute_spectrum(clip: &AudioClip, center_frame: usize) -> [u8; SPECTRUM_BANDS] {
    let mut bars = [0u8; SPECTRUM_BANDS];
    let total = clip.frames();
    if total < 32 {
        return bars;
    }
    const WIN: usize = 256;
    let half = WIN / 2;
    let start = if total <= WIN {
        0
    } else {
        center_frame.saturating_sub(half).min(total - WIN)
    };
    let n = WIN.min(total - start);

    // Prepare Hann-windowed mono frame buffer
    let mut buf = [0i32; WIN];
    for i in 0..n {
        let phase = (((i as u64) << 32) / n as u64) as u32;
        let hann_q15 = (32_768 - cos_q15(phase)) >> 1; // 0..=32767
        let s = clip.mono_at(start + i) as i64;
        buf[i] = ((s * hann_q15 as i64) >> 15) as i32;
    }

    let nyquist = (clip.sample_rate / 2).saturating_sub(100);
    for (b_idx, &freq) in SPECTRUM_FREQS.iter().enumerate() {
        if freq >= nyquist {
            bars[b_idx] = 0;
            continue;
        }
        let omega = phase_inc(freq, clip.sample_rate);
        // 2 * cos(omega) in Q14 equals cos_q15(omega)!
        let coeff_q14 = cos_q15(omega) as i64;
        let mut s1 = 0i64;
        let mut s2 = 0i64;
        for &x in &buf[..n] {
            let s0 = (x as i64) + ((coeff_q14 * s1) >> 14) - s2;
            s2 = s1;
            s1 = s0;
        }
        // Shift down by 4 before squaring so intermediate products can never overflow i64.
        let a = s1 >> 4;
        let b = s2 >> 4;
        let power = a * a + b * b - ((coeff_q14 * a * b) >> 14);
        let mag_shifted = (power.max(0) as u64).isqrt();
        // Undo >>4 and normalize by N/4 (Hann window coherent gain = 0.5, DFT gain = N/2 => N/4)
        let norm_amp = ((mag_shifted << 4) / (n as u64 / 4).max(1)).min(32_768) as u32;
        let db_t = amp_to_db_tenths(norm_amp); // -960..=0
        // Map -58.0 dB .. -2.0 dB -> 0 ..= 100
        let pct = ((db_t + 580) * 100 / 560).clamp(0, 100) as u8;
        bars[b_idx] = pct;
    }
    bars
}

// ============================================================================
// Directory File Entry & Full Editor Engine State
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusedInput {
    None,
    Filename,
    SynthFreq,
    SynthDur,
    SynthAmp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WavFileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
struct UndoSnapshot {
    clip: AudioClip,
    sel_start: Option<usize>,
    sel_end: Option<usize>,
    playhead: usize,
}

pub struct SoundLabEngine {
    pub clip: AudioClip,
    pub clip_name: String,
    pub dirty: bool,

    // Playback & navigation state
    pub playhead: usize,
    pub playing: bool,
    pub loop_enabled: bool,
    pub split_stereo: bool,

    // Selection range (inclusive-exclusive frames; normalized on read)
    pub sel_anchor: Option<usize>,
    pub sel_end: Option<usize>,

    // Zoom viewport: `zoom_level` in 0..=5 -> 1x, 2x, 4x, 8x, 16x, 32x
    pub zoom_level: u8,
    pub view_start: usize,

    // Sidebar & tool UI state
    pub active_tab: SidebarTab,
    pub synth: SynthParams,
    pub active_preset: Option<usize>,

    // File browser & export state
    pub browse_dir: BrowseDir,
    pub file_entries: Vec<WavFileEntry>,
    pub selected_file: Option<usize>,
    pub file_scroll: usize,
    pub export_name: String,
    pub export_focused: bool,
    pub focused_input: FocusedInput,
    pub param_edit_buf: String,
    pub focused_semantic_id: Option<u32>,

    // Analysis cache
    pub metrics: AudioMetrics,
    pub live_peak: u16,
    pub live_rms: u16,
    pub spectrum: [u8; SPECTRUM_BANDS],

    // Undo / redo history
    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,

    // Status feedback
    pub status_msg: String,
    pub status_ok: bool,

    // Bounded Semantic Log v1
    pub sem_log: SemanticLogger,
}

impl SoundLabEngine {
    pub fn new_demo() -> Self {
        let (name, clip) = build_preset(0);
        let frames = clip.frames();
        let sel_a = (frames * 3) / 16; // ~0.60s
        let sel_b = (frames * 11) / 16; // ~2.20s
        let mut sem_log = SemanticLogger::new("soundlab");
        sem_log.record(
            0,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "soundlab",
            &format!("preset=0 rate={} frames={}", clip.sample_rate, frames),
        );
        let mut eng = Self {
            clip,
            clip_name: name,
            dirty: false,
            playhead: sel_a,
            playing: false,
            loop_enabled: true,
            split_stereo: true,
            sel_anchor: Some(sel_a),
            sel_end: Some(sel_b),
            zoom_level: 0,
            view_start: 0,
            active_tab: SidebarTab::Synth,
            synth: SynthParams::default(),
            active_preset: Some(0),
            browse_dir: BrowseDir::AppData,
            file_entries: Vec::new(),
            selected_file: None,
            file_scroll: 0,
            export_name: String::from("soundlab_mix.wav"),
            export_focused: false,
            focused_input: FocusedInput::None,
            param_edit_buf: String::new(),
            focused_semantic_id: None,
            metrics: AudioMetrics::default(),
            live_peak: 0,
            live_rms: 0,
            spectrum: [0; SPECTRUM_BANDS],
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            status_msg: String::from(
                "Ready — Loaded Synth Arpeggio (Stereo 22050 Hz, 3.20s)",
            ),
            status_ok: true,
            sem_log,
        };
        eng.refresh_analysis();
        eng
    }

    pub fn undo_count(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_count(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn zoom_factor(&self) -> usize {
        1usize << self.zoom_level.min(5)
    }

    pub fn view_len(&self) -> usize {
        let total = self.clip.frames();
        if total == 0 {
            return 0;
        }
        (total / self.zoom_factor()).max(64).min(total)
    }

    pub fn clamp_view(&mut self) {
        let total = self.clip.frames();
        let vlen = self.view_len();
        if total <= vlen {
            self.view_start = 0;
        } else {
            self.view_start = self.view_start.min(total - vlen);
        }
        self.playhead = self.playhead.min(total);
        if let (Some(a), Some(b)) = (self.sel_anchor, self.sel_end) {
            self.sel_anchor = Some(a.min(total));
            self.sel_end = Some(b.min(total));
        }
    }

    /// Returns normalized non-empty selection `(start, end)` if user selected a span.
    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let (a, b) = (self.sel_anchor?, self.sel_end?);
        let lo = a.min(b).min(self.clip.frames());
        let hi = a.max(b).min(self.clip.frames());
        if hi > lo + 1 { Some((lo, hi)) } else { None }
    }

    /// Target edit span: active selection if non-empty, otherwise entire clip.
    pub fn effective_range(&self) -> (usize, usize) {
        self.selection_range().unwrap_or((0, self.clip.frames()))
    }

    pub fn set_selection(&mut self, start: usize, end: usize) {
        let total = self.clip.frames();
        self.sel_anchor = Some(start.min(total));
        self.sel_end = Some(end.min(total));
        self.refresh_analysis();
    }

    pub fn clear_selection(&mut self) {
        self.sel_anchor = None;
        self.sel_end = None;
        self.status_msg = String::from("Selection cleared");
        self.status_ok = true;
        self.refresh_analysis();
    }

    pub fn select_all(&mut self) {
        let total = self.clip.frames();
        if total > 1 {
            self.sel_anchor = Some(0);
            self.sel_end = Some(total);
            self.status_msg = format!(
                "Selected entire clip ({})",
                format_short_sec(self.clip.duration_ms())
            );
            self.status_ok = true;
            self.refresh_analysis();
        }
    }

    pub fn x_to_frame(&self, local_x: i32, rect_left: i32, rect_width: i32) -> usize {
        let vlen = self.view_len();
        if vlen == 0 || rect_width <= 0 {
            return 0;
        }
        let rel = (local_x - rect_left).clamp(0, rect_width) as u64;
        let offset = (rel * vlen as u64 / rect_width as u64) as usize;
        (self.view_start + offset).min(self.clip.frames())
    }

    pub fn frame_to_x(&self, frame: usize, rect_left: i32, rect_width: i32) -> Option<i32> {
        let vlen = self.view_len();
        if vlen == 0 || rect_width <= 0 {
            return None;
        }
        if frame < self.view_start || frame > self.view_start + vlen {
            return None;
        }
        let rel = (frame - self.view_start) as u64;
        let px = (rel * rect_width as u64 / vlen as u64) as i32;
        Some(rect_left + px.clamp(0, rect_width))
    }

    pub fn zoom_in(&mut self, anchor_frame: Option<usize>) {
        if self.zoom_level < 5 {
            let anchor = anchor_frame.unwrap_or(self.playhead);
            let old_len = self.view_len().max(1);
            let rel_num = anchor.saturating_sub(self.view_start);
            self.zoom_level += 1;
            let new_len = self.view_len();
            let new_off = (rel_num as u64 * new_len as u64 / old_len as u64) as usize;
            self.view_start = anchor.saturating_sub(new_off);
            self.clamp_view();
            self.status_msg = format!("Zoom {}x", self.zoom_factor());
            self.status_ok = true;
        }
    }

    pub fn zoom_out(&mut self, anchor_frame: Option<usize>) {
        if self.zoom_level > 0 {
            let anchor = anchor_frame.unwrap_or(self.playhead);
            let old_len = self.view_len().max(1);
            let rel_num = anchor.saturating_sub(self.view_start);
            self.zoom_level -= 1;
            let new_len = self.view_len();
            let new_off = (rel_num as u64 * new_len as u64 / old_len as u64) as usize;
            self.view_start = anchor.saturating_sub(new_off);
            self.clamp_view();
            self.status_msg = format!("Zoom {}x", self.zoom_factor());
            self.status_ok = true;
        }
    }

    pub fn zoom_fit(&mut self) {
        self.zoom_level = 0;
        self.view_start = 0;
        self.clamp_view();
        self.status_msg = String::from("Zoom reset to 1x (Fit All)");
        self.status_ok = true;
    }

    pub fn set_zoom_level(&mut self, level: u8) {
        let clamped = level.min(5);
        let anchor = self.playhead;
        let old_len = self.view_len().max(1);
        let rel_num = anchor.saturating_sub(self.view_start);
        self.zoom_level = clamped;
        let new_len = self.view_len();
        let new_off = (rel_num as u64 * new_len as u64 / old_len as u64) as usize;
        self.view_start = anchor.saturating_sub(new_off);
        self.clamp_view();
        self.status_msg = format!("Zoom {}x", self.zoom_factor());
        self.status_ok = true;
    }

    pub fn pan_view_frames(&mut self, delta: isize) {
        let total = self.clip.frames();
        let vlen = self.view_len();
        let max_start = total.saturating_sub(vlen);
        if delta < 0 {
            self.view_start = self.view_start.saturating_sub(delta.unsigned_abs());
        } else {
            self.view_start = self.view_start.saturating_add(delta as usize).min(max_start);
        }
        self.clamp_view();
        self.status_msg = format!(
            "Viewport at {}",
            format_short_sec(self.clip.frame_to_ms(self.view_start))
        );
        self.status_ok = true;
    }

    pub fn scrub_minimap(&mut self, local_x: i32, rect_left: i32, rect_width: i32) {
        let total = self.clip.frames();
        let vlen = self.view_len();
        if total <= vlen || rect_width <= 0 {
            self.view_start = 0;
            return;
        }
        let rel = (local_x - rect_left).clamp(0, rect_width) as u64;
        let center = (rel * total as u64 / rect_width as u64) as usize;
        self.view_start = center.saturating_sub(vlen / 2);
        self.clamp_view();
    }

    pub fn seek(&mut self, frame: usize) {
        let total = self.clip.frames();
        self.playhead = frame.min(total);
        self.ensure_playhead_visible();
        self.refresh_live_meter_and_spectrum();
    }

    pub fn ensure_playhead_visible(&mut self) {
        let vlen = self.view_len();
        if vlen == 0 {
            return;
        }
        if self.playhead < self.view_start {
            self.view_start = self.playhead;
        } else if self.playhead > self.view_start + vlen {
            self.view_start = self.playhead.saturating_sub(vlen / 4);
        }
        self.clamp_view();
    }

    pub fn refresh_analysis(&mut self) {
        let (s0, s1) = self.effective_range();
        self.metrics = analyze_metrics(&self.clip, s0, s1);
        self.refresh_live_meter_and_spectrum();
    }

    pub fn refresh_live_meter_and_spectrum(&mut self) {
        let total = self.clip.frames();
        if total == 0 {
            self.live_peak = 0;
            self.live_rms = 0;
            self.spectrum = [0; SPECTRUM_BANDS];
            return;
        }
        // Compute short 20ms window around playhead for lively VU meter & Goertzel spectrum
        let win = (self.clip.sample_rate as usize / 50).clamp(64, 1024);
        let center = if self.playing {
            self.playhead
        } else if let Some((a, b)) = self.selection_range() {
            if self.playhead >= a && self.playhead <= b {
                self.playhead
            } else {
                (a + b) / 2
            }
        } else {
            self.playhead.min(total.saturating_sub(1))
        };
        let lo = center.saturating_sub(win / 2);
        let hi = (lo + win).min(total);
        let local_m = analyze_metrics(&self.clip, lo, hi);
        self.live_peak = local_m.peak;
        self.live_rms = local_m.rms;
        self.spectrum = compute_spectrum(&self.clip, center);
    }

    fn push_undo(&mut self) {
        self.redo_stack.clear();
        let snap = UndoSnapshot {
            clip: self.clip.clone(),
            sel_start: self.sel_anchor,
            sel_end: self.sel_end,
            playhead: self.playhead,
        };
        self.undo_stack.push(snap);
        while self.undo_stack.len() > MAX_UNDO_STEPS {
            self.undo_stack.remove(0);
        }
        loop {
            let total_bytes: usize = self.undo_stack.iter().map(|s| s.clip.byte_size()).sum();
            if total_bytes <= MAX_UNDO_BYTES || self.undo_stack.len() <= 1 {
                break;
            }
            self.undo_stack.remove(0);
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status_msg = String::from("Nothing to undo");
            self.status_ok = false;
            return false;
        };
        self.redo_stack.push(UndoSnapshot {
            clip: self.clip.clone(),
            sel_start: self.sel_anchor,
            sel_end: self.sel_end,
            playhead: self.playhead,
        });
        self.clip = prev.clip;
        self.sel_anchor = prev.sel_start;
        self.sel_end = prev.sel_end;
        self.playhead = prev.playhead;
        self.dirty = true;
        self.clamp_view();
        self.refresh_analysis();
        self.status_msg = format!("Undone ({} step(s) left)", self.undo_stack.len());
        self.status_ok = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status_msg = String::from("Nothing to redo");
            self.status_ok = false;
            return false;
        };
        self.undo_stack.push(UndoSnapshot {
            clip: self.clip.clone(),
            sel_start: self.sel_anchor,
            sel_end: self.sel_end,
            playhead: self.playhead,
        });
        self.clip = next.clip;
        self.sel_anchor = next.sel_start;
        self.sel_end = next.sel_end;
        self.playhead = next.playhead;
        self.dirty = true;
        self.clamp_view();
        self.refresh_analysis();
        self.status_msg = format!("Redone ({} step(s) left)", self.redo_stack.len());
        self.status_ok = true;
        true
    }

    // ========================================================================
    // Loading, Presets & Synthesis
    // ========================================================================

    pub fn load_clip(&mut self, clip: AudioClip, name: &str) {
        self.push_undo();
        self.clip = clip;
        self.clip_name = String::from(name);
        self.dirty = false;
        self.playing = false;
        self.playhead = 0;
        self.sel_anchor = None;
        self.sel_end = None;
        self.zoom_level = 0;
        self.view_start = 0;
        self.active_preset = None;
        self.clamp_view();
        self.refresh_analysis();
        let ch_label = if self.clip.channels == 2 {
            "Stereo"
        } else {
            "Mono"
        };
        self.status_msg = format!(
            "Loaded {} ({ch_label} {} Hz, {})",
            self.clip_name,
            self.clip.sample_rate,
            format_short_sec(self.clip.duration_ms())
        );
        self.status_ok = true;
    }

    pub fn load_preset(&mut self, idx: usize) {
        let idx = idx.min(PRESET_NAMES.len() - 1);
        let (name, clip) = build_preset(idx);
        let frames = clip.frames();
        self.load_clip(clip, &name);
        self.active_preset = Some(idx);
        // Pre-select an informative center region on preset load
        let a = frames / 5;
        let b = (frames * 4) / 5;
        self.sel_anchor = Some(a);
        self.sel_end = Some(b);
        self.playhead = a;
        self.refresh_analysis();
        self.status_msg = format!(
            "Preset: {} ({} Hz, {})",
            PRESET_NAMES[idx],
            self.clip.sample_rate,
            format_short_sec(self.clip.duration_ms())
        );
        self.status_ok = true;
    }

    pub fn generate_synth(&mut self) {
        let clip = synthesize_tone(&self.synth);
        let name = format!(
            "synth_{}_{}hz.wav",
            self.synth.shape.label().to_ascii_lowercase(),
            self.synth.freq_hz
        );
        self.load_clip(clip, &name);
        self.dirty = true;
        self.playhead = self.clip.frames() / 4;
        self.refresh_analysis();
        self.status_msg = format!(
            "Synthesized {} {} Hz ({}, {}%)",
            self.synth.shape.label(),
            self.synth.freq_hz,
            format_short_sec(self.clip.duration_ms()),
            self.synth.amplitude_pct
        );
        self.status_ok = true;
    }

    pub fn mix_synth_over(&mut self) {
        if self.clip.frames() == 0 {
            self.generate_synth();
            return;
        }
        self.push_undo();
        let mut p = self.synth;
        // Match existing sample rate for clean mixing
        let target_sr = self.clip.sample_rate;
        let (start, end) = self.effective_range();
        let mix_frames = (end - start).max(1);
        let dur_ms = ((mix_frames as u64 * 1_000) / target_sr.max(1) as u64).clamp(200, 10_000);
        p.duration_ms = dur_ms as u32;
        let synth_clip = synthesize_tone_at_rate(&p, target_sr);

        let ch = self.clip.channels as usize;
        let n = mix_frames.min(synth_clip.frames());
        for i in 0..n {
            let dst_f = start + i;
            if ch == 1 {
                let cur = self.clip.samples[dst_f] as i32;
                let add = synth_clip.mono_at(i) as i32 / 2;
                self.clip.samples[dst_f] = soft_saturate_i16(cur + add);
            } else {
                let l0 = self.clip.samples[dst_f * 2] as i32;
                let r0 = self.clip.samples[dst_f * 2 + 1] as i32;
                let l1 = synth_clip.sample_at(i, 0) as i32 / 2;
                let r1 = synth_clip.sample_at(i, 1) as i32 / 2;
                self.clip.samples[dst_f * 2] = soft_saturate_i16(l0 + l1);
                self.clip.samples[dst_f * 2 + 1] = soft_saturate_i16(r0 + r1);
            }
        }
        self.dirty = true;
        self.refresh_analysis();
        self.status_msg = format!(
            "Mixed {} {} Hz into {}",
            self.synth.shape.label(),
            self.synth.freq_hz,
            format_short_sec(self.clip.frame_to_ms(n))
        );
        self.status_ok = true;
    }

    // ========================================================================
    // Edit Ribbon Operations
    // ========================================================================

    pub fn apply_edit(&mut self, action: EditAction) {
        match action {
            EditAction::Trim => self.trim_selection_or_silence(),
            EditAction::Cut => self.cut_selection(),
            EditAction::Silence => self.silence_selection(),
            EditAction::FadeIn => self.fade(true),
            EditAction::FadeOut => self.fade(false),
            EditAction::Normalize => self.normalize(-10), // -1.0 dBFS
            EditAction::GainDown => self.apply_gain_db_tenths(-30), // -3.0 dB
            EditAction::GainUp => self.apply_gain_db_tenths(30), // +3.0 dB
            EditAction::Reverse => self.reverse_range(),
            EditAction::SelectAll => self.select_all(),
            EditAction::ClearSel => self.clear_selection(),
        }
    }

    pub fn trim_selection_or_silence(&mut self) {
        let total = self.clip.frames();
        if total < 2 {
            return;
        }
        let ch = self.clip.channels as usize;
        if let Some((lo, hi)) = self.selection_range() {
            if lo == 0 && hi == total {
                self.status_msg = String::from("Trim skipped — entire clip is already selected");
                self.status_ok = false;
                return;
            }
            self.push_undo();
            let kept = self.clip.samples[lo * ch..hi * ch].to_vec();
            self.clip.samples = kept;
            self.sel_anchor = None;
            self.sel_end = None;
            self.playhead = 0;
            self.zoom_level = 0;
            self.view_start = 0;
            self.dirty = true;
            self.clamp_view();
            self.refresh_analysis();
            self.status_msg = format!(
                "Trimmed to selection ({})",
                format_short_sec(self.clip.duration_ms())
            );
            self.status_ok = true;
            return;
        }

        // No selection -> auto-trim leading & trailing silence below -48 dBFS (~130)
        const THRESH: i32 = 130;
        let mut first = 0usize;
        while first < total {
            let mut loud = false;
            for c in 0..ch {
                if (self.clip.samples[first * ch + c] as i32).abs() >= THRESH {
                    loud = true;
                    break;
                }
            }
            if loud {
                break;
            }
            first += 1;
        }
        let mut last = total;
        while last > first {
            let mut loud = false;
            for c in 0..ch {
                if (self.clip.samples[(last - 1) * ch + c] as i32).abs() >= THRESH {
                    loud = true;
                    break;
                }
            }
            if loud {
                break;
            }
            last -= 1;
        }
        if first == 0 && last == total {
            self.status_msg = String::from("No leading/trailing silence to trim");
            self.status_ok = true;
            return;
        }
        if last <= first + 16 {
            self.status_msg = String::from("Clip is mostly silent — select a range to trim");
            self.status_ok = false;
            return;
        }
        self.push_undo();
        self.clip.samples = self.clip.samples[first * ch..last * ch].to_vec();
        self.playhead = 0;
        self.dirty = true;
        self.clamp_view();
        self.refresh_analysis();
        self.status_msg = format!(
            "Auto-trimmed silence -> {}",
            format_short_sec(self.clip.duration_ms())
        );
        self.status_ok = true;
    }

    pub fn cut_selection(&mut self) {
        let Some((lo, hi)) = self.selection_range() else {
            self.status_msg = String::from("Drag on the waveform to select a range before Cut");
            self.status_ok = false;
            return;
        };
        let total = self.clip.frames();
        if hi - lo >= total.saturating_sub(16) {
            self.status_msg = String::from("Cannot cut entire clip — keep at least 16 frames");
            self.status_ok = false;
            return;
        }
        self.push_undo();
        let ch = self.clip.channels as usize;
        self.clip.samples.drain(lo * ch..hi * ch);
        self.sel_anchor = None;
        self.sel_end = None;
        self.playhead = lo.min(self.clip.frames());
        self.dirty = true;
        self.clamp_view();
        self.refresh_analysis();
        self.status_msg = format!(
            "Cut {} — remaining {}",
            format_short_sec(self.clip.frame_to_ms(hi - lo)),
            format_short_sec(self.clip.duration_ms())
        );
        self.status_ok = true;
    }

    pub fn silence_selection(&mut self) {
        let (lo, hi) = self.effective_range();
        if hi <= lo {
            return;
        }
        self.push_undo();
        let ch = self.clip.channels as usize;
        for s in &mut self.clip.samples[lo * ch..hi * ch] {
            *s = 0;
        }
        self.dirty = true;
        self.refresh_analysis();
        self.status_msg = format!(
            "Silenced {}",
            format_short_sec(self.clip.frame_to_ms(hi - lo))
        );
        self.status_ok = true;
    }

    pub fn fade(&mut self, fade_in: bool) {
        let total = self.clip.frames();
        if total < 4 {
            return;
        }
        let (lo, hi) = match self.selection_range() {
            Some(r) => r,
            None => {
                let quarter = (total / 4).max(4);
                if fade_in {
                    (0, quarter)
                } else {
                    (total - quarter, total)
                }
            }
        };
        let span = (hi - lo).max(1);
        self.push_undo();
        let ch = self.clip.channels as usize;
        for i in 0..span {
            // Smooth S-shaped gain curve: t^2 * (3 - 2t) in Q12 for musical fades
            let lin_q12 = if fade_in {
                ((i as i64) * 4096) / span as i64
            } else {
                (((span - 1 - i) as i64) * 4096) / span as i64
            };
            let t2 = (lin_q12 * lin_q12) >> 12;
            let gain_q12 = (t2 * (3 * 4096 - 2 * lin_q12)) >> 12;
            let base = (lo + i) * ch;
            for c in 0..ch {
                let s = self.clip.samples[base + c] as i64;
                self.clip.samples[base + c] = ((s * gain_q12) >> 12).clamp(-32_767, 32_767) as i16;
            }
        }
        self.dirty = true;
        self.refresh_analysis();
        self.status_msg = format!(
            "Applied {} over {}",
            if fade_in { "Fade In" } else { "Fade Out" },
            format_short_sec(self.clip.frame_to_ms(span))
        );
        self.status_ok = true;
    }

    /// Peak-normalizes the selected range (or entire clip) to `target_db_tenths` (e.g. -10 = -1.0 dBFS).
    pub fn normalize(&mut self, target_db_tenths: i32) {
        let (lo, hi) = self.effective_range();
        if hi <= lo {
            return;
        }
        let ch = self.clip.channels as usize;
        let slice = &self.clip.samples[lo * ch..hi * ch];
        let mut peak = 0u32;
        for &s in slice {
            let a = (s as i32).unsigned_abs();
            if a > peak {
                peak = a;
            }
        }
        if peak < 8 {
            self.status_msg = String::from("Region is silent — cannot normalize");
            self.status_ok = false;
            return;
        }
        // -1.0 dBFS = 29204, 0.0 dBFS = 32767
        let target_amp: i64 = match target_db_tenths {
            -10 => 29_204,
            -30 => 23_197,
            0 => 32_767,
            _ => 29_204,
        };
        self.push_undo();
        for s in &mut self.clip.samples[lo * ch..hi * ch] {
            let scaled = ((*s as i64) * target_amp) / (peak as i64);
            *s = scaled.clamp(-32_767, 32_767) as i16;
        }
        self.dirty = true;
        self.refresh_analysis();
        self.status_msg = format!(
            "Normalized to {} (peak was {})",
            format_db_tenths(target_db_tenths),
            format_db_tenths(amp_to_db_tenths(peak))
        );
        self.status_ok = true;
    }

    pub fn apply_gain_db_tenths(&mut self, db_tenths: i32) {
        let (lo, hi) = self.effective_range();
        if hi <= lo {
            return;
        }
        // Exact Q12 multipliers: +3 dB = 1.412538*4096 = 5786, -3 dB = 0.707946*4096 = 2900
        let gain_q12: i64 = match db_tenths {
            30 => 5_786,
            -30 => 2_900,
            60 => 8_173,
            -60 => 2_053,
            _ => 4_096,
        };
        self.push_undo();
        let ch = self.clip.channels as usize;
        for s in &mut self.clip.samples[lo * ch..hi * ch] {
            let scaled = ((*s as i64) * gain_q12) >> 12;
            *s = soft_saturate_i16(scaled as i32);
        }
        self.dirty = true;
        self.refresh_analysis();
        let sign = if db_tenths >= 0 { "+" } else { "" };
        self.status_msg = format!(
            "Applied {sign}{}.{} dB gain",
            db_tenths / 10,
            db_tenths.abs() % 10
        );
        self.status_ok = true;
    }

    pub fn reverse_range(&mut self) {
        let (lo, hi) = self.effective_range();
        if hi <= lo + 1 {
            return;
        }
        self.push_undo();
        let ch = self.clip.channels as usize;
        let mut l = lo;
        let mut r = hi - 1;
        while l < r {
            for c in 0..ch {
                self.clip.samples.swap(l * ch + c, r * ch + c);
            }
            l += 1;
            r -= 1;
        }
        self.dirty = true;
        self.refresh_analysis();
        self.status_msg = format!(
            "Reversed {}",
            format_short_sec(self.clip.frame_to_ms(hi - lo))
        );
        self.status_ok = true;
    }

    // ========================================================================
    // DSP Processors (FX / Info Tab)
    // ========================================================================

    pub fn apply_dsp(&mut self, fx: DspEffect) {
        let (lo, hi) = self.effective_range();
        if hi <= lo {
            return;
        }
        let ch = self.clip.channels as usize;
        match fx {
            DspEffect::DcRemove => {
                self.push_undo();
                for c in 0..ch {
                    let mut sum = 0i64;
                    let cnt = (hi - lo) as i64;
                    for f in lo..hi {
                        sum += self.clip.samples[f * ch + c] as i64;
                    }
                    let mean = (sum / cnt.max(1)) as i32;
                    for f in lo..hi {
                        let idx = f * ch + c;
                        let v = (self.clip.samples[idx] as i32).saturating_sub(mean);
                        self.clip.samples[idx] = v.clamp(-32_767, 32_767) as i16;
                    }
                }
                self.status_msg = String::from("Removed DC offset");
            }
            DspEffect::LowPass => {
                // Warm 1-pole IIR low-pass (alpha = 0.22 in Q12 = 901)
                self.push_undo();
                const A: i64 = 901;
                const B: i64 = 4096 - A;
                for c in 0..ch {
                    let mut y = self.clip.samples[lo * ch + c] as i64;
                    for f in lo..hi {
                        let x = self.clip.samples[f * ch + c] as i64;
                        y = (A * x + B * y) >> 12;
                        self.clip.samples[f * ch + c] = y.clamp(-32_767, 32_767) as i16;
                    }
                }
                self.status_msg = String::from("Applied warm Low-Pass filter");
            }
            DspEffect::HighPass => {
                // 1-pole high-pass filter (R = 0.88 in Q12 = 3604)
                self.push_undo();
                const R: i64 = 3604;
                for c in 0..ch {
                    let mut prev_x = self.clip.samples[lo * ch + c] as i64;
                    let mut prev_y = 0i64;
                    for f in lo..hi {
                        let x = self.clip.samples[f * ch + c] as i64;
                        let y = ((R * (prev_y + x - prev_x)) >> 12).clamp(-32_767, 32_767);
                        self.clip.samples[f * ch + c] = y as i16;
                        prev_x = x;
                        prev_y = y;
                    }
                }
                self.status_msg = String::from("Applied High-Pass filter");
            }
            DspEffect::Echo => {
                // 180ms slapback/feedback echo (40% wet, 25% feedback)
                self.push_undo();
                let delay = ((self.clip.sample_rate as usize * 180) / 1000).clamp(64, 16_384);
                let orig = self.clip.samples[lo * ch..hi * ch].to_vec();
                let span = hi - lo;
                for f in 0..span {
                    for c in 0..ch {
                        let dry = orig[f * ch + c] as i32;
                        let wet = if f >= delay {
                            let d1 = orig[(f - delay) * ch + c] as i32 * 4 / 10;
                            let d2 = if f >= delay * 2 {
                                orig[(f - delay * 2) * ch + c] as i32 / 6
                            } else {
                                0
                            };
                            d1 + d2
                        } else {
                            0
                        };
                        self.clip.samples[(lo + f) * ch + c] = soft_saturate_i16(dry + wet);
                    }
                }
                self.status_msg = String::from("Applied 180ms Echo Delay");
            }
            DspEffect::SoftClip => {
                // Analog warmth cubic waveshaper: drive 1.5x into soft saturator
                self.push_undo();
                for s in &mut self.clip.samples[lo * ch..hi * ch] {
                    let driven = (*s as i32 * 3) / 2;
                    *s = soft_saturate_i16(driven);
                }
                self.status_msg = String::from("Applied Warm Soft-Clip Saturation");
            }
            DspEffect::InvertPhase => {
                self.push_undo();
                for s in &mut self.clip.samples[lo * ch..hi * ch] {
                    *s = s.saturating_neg();
                }
                self.status_msg = String::from("Inverted waveform polarity (180 deg)");
            }
            DspEffect::MonoMix => {
                if self.clip.channels == 1 {
                    self.status_msg = String::from("Track is already Mono");
                    self.status_ok = true;
                    return;
                }
                self.push_undo();
                let frames = self.clip.frames();
                let mut mono = Vec::with_capacity(frames);
                for f in 0..frames {
                    mono.push(self.clip.mono_at(f));
                }
                self.clip.channels = 1;
                self.clip.samples = mono;
                self.status_msg = String::from("Downmixed Stereo -> Mono");
            }
            DspEffect::StereoWiden => {
                self.push_undo();
                if self.clip.channels == 1 {
                    // Convert Mono -> Haas stereo (7ms right delay + subtle polarity width)
                    let frames = self.clip.frames();
                    let haas = (self.clip.sample_rate as usize * 7 / 1000).clamp(16, 400);
                    let mut stereo = Vec::with_capacity(frames * 2);
                    for f in 0..frames {
                        let l = self.clip.samples[f];
                        let r = if f >= haas {
                            self.clip.samples[f - haas]
                        } else {
                            l
                        };
                        stereo.push(l);
                        stereo.push(r);
                    }
                    self.clip.channels = 2;
                    self.clip.samples = stereo;
                    self.status_msg = String::from("Converted Mono -> Wide Stereo");
                } else {
                    // Mid/Side stereo widening: boost Side channel by 1.35x
                    for f in lo..hi {
                        let l = self.clip.samples[f * 2] as i32;
                        let r = self.clip.samples[f * 2 + 1] as i32;
                        let mid = (l + r) >> 1;
                        let side = ((l - r) * 135) / 200;
                        self.clip.samples[f * 2] = soft_saturate_i16(mid + side);
                        self.clip.samples[f * 2 + 1] = soft_saturate_i16(mid - side);
                    }
                    self.status_msg = String::from("Widened Stereo Mid/Side field (+35%)");
                }
            }
        }
        self.dirty = true;
        self.refresh_analysis();
        self.status_ok = true;
    }

    // ========================================================================
    // Synth Parameter Steppers, Inline Input & Semantic Helpers
    // ========================================================================

    pub fn focus_input(&mut self, input: FocusedInput) {
        self.focused_input = input;
        self.export_focused = input == FocusedInput::Filename;
        self.param_edit_buf.clear();
        match input {
            FocusedInput::None => {}
            FocusedInput::Filename => {
                self.status_msg = String::from("Editing filename — Enter to save, Esc to cancel");
                self.status_ok = true;
            }
            FocusedInput::SynthFreq => {
                self.param_edit_buf = format!("{}", self.synth.freq_hz);
                self.status_msg =
                    String::from("Editing frequency (55-4000 Hz) — Enter to apply, Esc to cancel");
                self.status_ok = true;
            }
            FocusedInput::SynthDur => {
                let s = self.synth.duration_ms / 1000;
                let h = (self.synth.duration_ms % 1000) / 10;
                self.param_edit_buf = format!("{s}.{h:02}");
                self.status_msg =
                    String::from("Editing duration (0.50-6.00s) — Enter to apply, Esc to cancel");
                self.status_ok = true;
            }
            FocusedInput::SynthAmp => {
                self.param_edit_buf = format!("{}", self.synth.amplitude_pct);
                self.status_msg =
                    String::from("Editing amplitude (10-100%) — Enter to apply, Esc to cancel");
                self.status_ok = true;
            }
        }
    }

    pub fn clear_input_focus(&mut self) {
        self.focused_input = FocusedInput::None;
        self.export_focused = false;
        self.param_edit_buf.clear();
    }

    pub fn commit_param_input(&mut self) -> bool {
        let buf = self.param_edit_buf.clone();
        let kind = self.focused_input;
        self.clear_input_focus();
        match kind {
            FocusedInput::SynthFreq => self.set_freq_from_str(&buf),
            FocusedInput::SynthDur => self.set_duration_from_str(&buf),
            FocusedInput::SynthAmp => self.set_amp_from_str(&buf),
            _ => false,
        }
    }

    pub fn set_freq_from_str(&mut self, raw: &str) -> bool {
        let mut digits = String::new();
        for ch in raw.trim().chars() {
            if ch.is_ascii_digit() {
                digits.push(ch);
            } else if !digits.is_empty() {
                break;
            }
        }
        let Ok(val) = digits.parse::<u32>() else {
            self.status_msg = String::from("Invalid frequency — enter 55..4000 Hz");
            self.status_ok = false;
            return false;
        };
        self.synth.freq_hz = val.clamp(55, 4000);
        let note = freq_note_hint(self.synth.freq_hz);
        self.status_msg = if note.is_empty() {
            format!("Tone frequency: {} Hz", self.synth.freq_hz)
        } else {
            format!("Tone frequency: {} Hz ({note})", self.synth.freq_hz)
        };
        self.status_ok = true;
        true
    }

    /// Parses seconds (`"2.5"`, `"2.50s"`) or milliseconds (`"2500ms"`, `"2500"`) using pure integer math.
    pub fn parse_time_ms(raw: &str) -> Option<u64> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        let is_ms = lower.ends_with("ms");
        let core_str = if is_ms {
            lower.trim_end_matches("ms").trim()
        } else {
            lower.trim_end_matches('s').trim()
        };
        if core_str.is_empty() {
            return None;
        }
        if let Some((whole_s, frac_s)) = core_str.split_once('.') {
            let whole: u64 = if whole_s.is_empty() {
                0
            } else {
                whole_s.parse().ok()?
            };
            let mut frac_ms = 0u64;
            let mut weight = 100u64;
            let mut saw_digit = false;
            for ch in frac_s.chars() {
                if let Some(d) = ch.to_digit(10) {
                    saw_digit = true;
                    if weight > 0 {
                        frac_ms += (d as u64) * weight;
                        weight /= 10;
                    }
                } else {
                    return None;
                }
            }
            if !saw_digit && whole_s.is_empty() {
                return None;
            }
            Some(whole.saturating_mul(1_000).saturating_add(frac_ms))
        } else {
            let n: u64 = core_str.parse().ok()?;
            if is_ms || (!lower.ends_with('s') && n >= 100) {
                Some(n)
            } else {
                Some(n.saturating_mul(1_000))
            }
        }
    }

    pub fn set_duration_from_str(&mut self, raw: &str) -> bool {
        let Some(ms) = Self::parse_time_ms(raw) else {
            self.status_msg = String::from("Invalid duration — enter e.g. 2.5s or 1500ms");
            self.status_ok = false;
            return false;
        };
        self.synth.duration_ms = (ms as u32).clamp(500, 6000);
        self.status_msg = format!(
            "Tone duration: {}",
            format_short_sec(self.synth.duration_ms as u64)
        );
        self.status_ok = true;
        true
    }

    pub fn set_amp_from_str(&mut self, raw: &str) -> bool {
        let mut digits = String::new();
        for ch in raw.trim().chars() {
            if ch.is_ascii_digit() {
                digits.push(ch);
            } else if !digits.is_empty() {
                break;
            }
        }
        let Ok(val) = digits.parse::<u32>() else {
            self.status_msg = String::from("Invalid amplitude — enter 10..100%");
            self.status_ok = false;
            return false;
        };
        self.synth.amplitude_pct = val.clamp(10, 100) as u8;
        self.status_msg = format!("Tone amplitude: {}%", self.synth.amplitude_pct);
        self.status_ok = true;
        true
    }

    pub fn set_export_name_sanitized(&mut self, raw: &str) -> bool {
        let mut clean = String::new();
        for ch in raw.trim().chars() {
            if (ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')) && clean.len() < 36 {
                clean.push(ch);
            }
        }
        if clean.is_empty() || clean == "." || clean == ".." {
            self.status_msg = String::from("Invalid filename — use letters, digits, _, -, .");
            self.status_ok = false;
            return false;
        }
        self.export_name = clean;
        self.status_msg = format!("Export filename: {}", self.export_name);
        self.status_ok = true;
        true
    }

    /// Parses `"<start>-<end>"` (in seconds or ms) to set waveform selection, or `"<pos>"` to seek.
    pub fn apply_waveform_spec(&mut self, raw: &str) -> bool {
        let total = self.clip.frames();
        if total == 0 {
            return false;
        }
        let sr = self.clip.sample_rate.max(1) as u64;
        let trimmed = raw.trim();
        if let Some((a_str, b_str)) = trimmed.split_once('-') {
            let Some(ms_a) = Self::parse_time_ms(a_str) else {
                return false;
            };
            let Some(ms_b) = Self::parse_time_ms(b_str) else {
                return false;
            };
            let f_a = ((ms_a.saturating_mul(sr)) / 1_000).min(total as u64) as usize;
            let f_b = ((ms_b.saturating_mul(sr)) / 1_000).min(total as u64) as usize;
            let lo = f_a.min(f_b);
            let hi = f_a.max(f_b);
            if hi <= lo + 1 {
                return false;
            }
            self.set_selection(lo, hi);
            self.playhead = lo;
            self.ensure_playhead_visible();
            self.status_msg = format!(
                "Selected {} - {} ({})",
                format_short_sec(self.clip.frame_to_ms(lo)),
                format_short_sec(self.clip.frame_to_ms(hi)),
                format_short_sec(self.clip.frame_to_ms(hi - lo))
            );
            self.status_ok = true;
            true
        } else {
            let Some(ms) = Self::parse_time_ms(trimmed) else {
                return false;
            };
            let f = ((ms.saturating_mul(sr)) / 1_000).min(total as u64) as usize;
            self.seek(f);
            self.status_msg = format!(
                "Playhead at {}",
                format_timecode(self.clip.frame_to_ms(self.playhead))
            );
            self.status_ok = true;
            true
        }
    }

    pub fn toggle_split_stereo(&mut self) -> bool {
        if self.clip.channels != 2 {
            self.status_msg =
                String::from("Track is Mono — use Stereo Wide in FX / Info to convert");
            self.status_ok = false;
            return false;
        }
        self.split_stereo = !self.split_stereo;
        self.status_msg = if self.split_stereo {
            String::from("View: Split L / R channels")
        } else {
            String::from("View: Merged waveform")
        };
        self.status_ok = true;
        true
    }

    pub fn spectrum_summary(&self) -> String {
        let mut peak_idx = 0usize;
        let mut peak_val = 0u8;
        let mut first_active: Option<usize> = None;
        let mut last_active: Option<usize> = None;
        for (i, &v) in self.spectrum.iter().enumerate() {
            if v > peak_val {
                peak_val = v;
                peak_idx = i;
            }
            if v >= 15 {
                if first_active.is_none() {
                    first_active = Some(i);
                }
                last_active = Some(i);
            }
        }
        if peak_val == 0 {
            return String::from("Silent (0% across 24 bands)");
        }
        let peak_hz = SPECTRUM_FREQS[peak_idx];
        match (first_active, last_active) {
            (Some(lo), Some(hi)) => format!(
                "Peak {}Hz ({}%), active {}-{}Hz",
                peak_hz, peak_val, SPECTRUM_FREQS[lo], SPECTRUM_FREQS[hi]
            ),
            _ => format!("Peak {}Hz ({}%)", peak_hz, peak_val),
        }
    }

    pub fn step_freq(&mut self, delta: i32) {
        const FREQS: [u32; 16] = [
            110, 131, 165, 196, 220, 262, 294, 330, 392, 440, 494, 523, 659, 880, 1047, 1760,
        ];
        let pos = FREQS
            .iter()
            .position(|&f| f >= self.synth.freq_hz)
            .unwrap_or(FREQS.len() - 1);
        let next = if delta > 0 {
            (pos + 1).min(FREQS.len() - 1)
        } else {
            pos.saturating_sub(1)
        };
        self.synth.freq_hz = FREQS[next];
        let note = freq_note_hint(self.synth.freq_hz);
        self.status_msg = if note.is_empty() {
            format!("Tone frequency: {} Hz", self.synth.freq_hz)
        } else {
            format!("Tone frequency: {} Hz ({note})", self.synth.freq_hz)
        };
        self.status_ok = true;
    }

    pub fn step_duration(&mut self, delta: i32) {
        let cur = self.synth.duration_ms as i32;
        self.synth.duration_ms = (cur + delta * 500).clamp(500, 6000) as u32;
        self.status_msg = format!(
            "Tone duration: {}",
            format_short_sec(self.synth.duration_ms as u64)
        );
        self.status_ok = true;
    }

    pub fn step_amp(&mut self, delta: i32) {
        let cur = self.synth.amplitude_pct as i32;
        self.synth.amplitude_pct = (cur + delta * 10).clamp(10, 100) as u8;
        self.status_msg = format!("Tone amplitude: {}%", self.synth.amplitude_pct);
        self.status_ok = true;
    }

    // ========================================================================
    // Playhead Advancement
    // ========================================================================

    /// Advances playhead by `delta_frames`. Returns false when playback stops naturally.
    pub fn advance_playhead(&mut self, delta_frames: usize) -> bool {
        if !self.playing {
            return false;
        }
        let total = self.clip.frames();
        if total == 0 {
            self.playing = false;
            return false;
        }
        let (bound_lo, bound_hi) = self.selection_range().unwrap_or((0, total));
        let next = self.playhead.saturating_add(delta_frames);
        if next >= bound_hi {
            if self.loop_enabled {
                self.playhead = bound_lo;
            } else {
                self.playhead = bound_hi.min(total);
                self.playing = false;
                self.status_msg = String::from("Playback finished");
                self.status_ok = true;
            }
        } else {
            self.playhead = next;
        }
        self.ensure_playhead_visible();
        self.refresh_live_meter_and_spectrum();
        self.playing
    }

    pub fn toggle_play(&mut self) {
        if self.clip.frames() == 0 {
            self.playing = false;
            return;
        }
        self.playing = !self.playing;
        if self.playing {
            let (lo, hi) = self.selection_range().unwrap_or((0, self.clip.frames()));
            if self.playhead < lo || self.playhead >= hi {
                self.playhead = lo;
            }
            self.status_msg = format!(
                "Playing {} ({})",
                self.clip_name,
                format_timecode(self.clip.frame_to_ms(self.playhead))
            );
            self.status_ok = true;
        } else {
            self.status_msg = format!(
                "Paused at {}",
                format_timecode(self.clip.frame_to_ms(self.playhead))
            );
            self.status_ok = true;
        }
        self.refresh_live_meter_and_spectrum();
    }

    pub fn stop_playback(&mut self) {
        self.playing = false;
        self.playhead = self.selection_range().map_or(0, |(lo, _)| lo);
        self.ensure_playhead_visible();
        self.refresh_live_meter_and_spectrum();
        self.status_msg = String::from("Stopped");
        self.status_ok = true;
    }

    // ========================================================================
    // Export Path Formatting & Session Serialization
    // ========================================================================

    pub fn formatted_export_path(&self) -> String {
        let mut clean = String::new();
        for ch in self.export_name.trim().chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                clean.push(ch);
            }
        }
        if clean.is_empty() || clean == "." || clean == ".." {
            clean = String::from("soundlab_export.wav");
        }
        if !clean.to_ascii_lowercase().ends_with(".wav") {
            clean.push_str(".wav");
        }
        format!("{}/{}", self.browse_dir.path(), clean)
    }

    pub fn serialize_session(&self) -> String {
        format!(
            "v=1\nshape={}\nfreq={}\ndur={}\namp={}\nrate={}\nloop={}\nsplit={}\npreset={}\nexport={}\n",
            self.synth.shape.index(),
            self.synth.freq_hz,
            self.synth.duration_ms,
            self.synth.amplitude_pct,
            self.synth.rate_index,
            if self.loop_enabled { 1 } else { 0 },
            if self.split_stereo { 1 } else { 0 },
            self.active_preset.map_or(99, |p| p),
            self.export_name,
        )
    }

    pub fn deserialize_session(&mut self, text: &str) -> bool {
        let mut ok = false;
        let mut preset_to_load: Option<usize> = None;
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "v" if v.trim() == "1" => ok = true,
                "shape" => {
                    if let Ok(i) = v.trim().parse::<usize>() {
                        self.synth.shape = WaveShape::from_index(i);
                    }
                }
                "freq" => {
                    if let Ok(hz) = v.trim().parse::<u32>() {
                        self.synth.freq_hz = hz.clamp(55, 4000);
                    }
                }
                "dur" => {
                    if let Ok(ms) = v.trim().parse::<u32>() {
                        self.synth.duration_ms = ms.clamp(500, 6000);
                    }
                }
                "amp" => {
                    if let Ok(a) = v.trim().parse::<u8>() {
                        self.synth.amplitude_pct = a.clamp(10, 100);
                    }
                }
                "rate" => {
                    if let Ok(r) = v.trim().parse::<usize>() {
                        self.synth.rate_index = r.min(SAMPLE_RATES.len() - 1);
                    }
                }
                "loop" => self.loop_enabled = v.trim() == "1",
                "split" => self.split_stereo = v.trim() == "1",
                "preset" => {
                    if let Ok(p) = v.trim().parse::<usize>() {
                        if p < PRESET_NAMES.len() {
                            preset_to_load = Some(p);
                        }
                    }
                }
                "export" => {
                    let s = v.trim();
                    if !s.is_empty() && s.len() <= 40 {
                        self.export_name = String::from(s);
                    }
                }
                _ => {}
            }
        }
        if ok {
            if let Some(p) = preset_to_load {
                if p != 0 {
                    self.load_preset(p);
                }
            }
        }
        ok
    }
}

// ============================================================================
// Comprehensive Host Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout;

    #[test]
    fn test_fixed_point_trig_and_db_accuracy() {
        assert_eq!(sin_q15(0), 0);
        assert_eq!(sin_q15(1u32 << 30), 32_767); // pi/2
        assert_eq!(sin_q15(1u32 << 31), 0); // pi
        assert_eq!(sin_q15(3u32 << 30), -32_767); // 3*pi/2

        // sin(pi/6) = 0.5 -> 16384 ± 2
        let s30 = sin_q15((1u32 << 30) / 3);
        assert!((s30 - 16_384).abs() <= 3, "sin(30deg)={s30}");

        // Pythagorean identity: sin^2 + cos^2 == 32767^2 across 64 angles
        for k in 0..64u32 {
            let ph = k.wrapping_mul(1u32 << 26);
            let s = sin_q15(ph) as i64;
            let c = cos_q15(ph) as i64;
            let r = ((s * s + c * c) as u64).isqrt() as i64;
            assert!((r - 32_767).abs() <= 3, "angle {k}: r={r}");
        }

        // dBFS conversion accuracy
        assert_eq!(amp_to_db_tenths(32_768), 0);
        assert_eq!(amp_to_db_tenths(16_384), -60); // -6.0 dB
        assert!((amp_to_db_tenths(23_170) - (-30)).abs() <= 1); // -3.0 dB
        assert!((amp_to_db_tenths(3_277) - (-200)).abs() <= 2); // -20.0 dB
        assert_eq!(amp_to_db_tenths(0), -960);
    }

    #[test]
    fn test_wav_16bit_round_trip_and_8bit_24bit_decode() {
        let orig = AudioClip::new(44_100, 2, vec![0, 1000, -1000, 16384, -32767, 32767]);
        let encoded = encode_wav(&orig);
        assert_eq!(&encoded[0..4], b"RIFF");
        assert_eq!(&encoded[8..12], b"WAVE");
        assert_eq!(encoded.len(), 44 + orig.samples.len() * 2);

        let decoded = decode_wav(&encoded).expect("16-bit WAV round trip");
        assert_eq!(decoded, orig);

        // Build an 8-bit mono WAV with an extra JUNK chunk before data
        let mut wav8 = Vec::new();
        wav8.extend_from_slice(b"RIFF");
        wav8.extend_from_slice(&0u32.to_le_bytes()); // placeholder
        wav8.extend_from_slice(b"WAVE");
        wav8.extend_from_slice(b"JUNK");
        wav8.extend_from_slice(&3u32.to_le_bytes()); // odd length -> 1 pad byte
        wav8.extend_from_slice(&[1, 2, 3, 0]);
        wav8.extend_from_slice(b"fmt ");
        wav8.extend_from_slice(&16u32.to_le_bytes());
        wav8.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav8.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav8.extend_from_slice(&22_050u32.to_le_bytes());
        wav8.extend_from_slice(&22_050u32.to_le_bytes());
        wav8.extend_from_slice(&1u16.to_le_bytes());
        wav8.extend_from_slice(&8u16.to_le_bytes()); // 8-bit
        wav8.extend_from_slice(b"data");
        wav8.extend_from_slice(&3u32.to_le_bytes());
        wav8.extend_from_slice(&[128, 255, 0]);
        let d8 = decode_wav(&wav8).expect("8-bit WAV with JUNK");
        assert_eq!(d8.sample_rate, 22_050);
        assert_eq!(d8.channels, 1);
        assert_eq!(d8.samples, vec![0, 32_512, -32_768]);

        // Reject invalid / truncated headers cleanly without panicking
        assert!(decode_wav(b"NOT_A_WAV").is_err());
        assert!(decode_wav(&[0u8; 44]).is_err());
    }

    #[test]
    fn test_trim_cut_and_silence_editing() {
        let mut eng = SoundLabEngine::new_demo();
        let initial_frames = eng.clip.frames();
        assert!(initial_frames > 10_000);

        // Select frames [1000, 3000) and Silence them
        eng.set_selection(1000, 3000);
        eng.apply_edit(EditAction::Silence);
        assert_eq!(eng.clip.frames(), initial_frames);
        let silenced_m = analyze_metrics(&eng.clip, 1000, 3000);
        assert_eq!(silenced_m.peak, 0);

        // Cut that silenced 2000-frame span
        eng.set_selection(1000, 3000);
        eng.apply_edit(EditAction::Cut);
        assert_eq!(eng.clip.frames(), initial_frames - 2000);

        // Trim to [500, 4500) -> exactly 4000 frames remain
        eng.set_selection(500, 4500);
        eng.apply_edit(EditAction::Trim);
        assert_eq!(eng.clip.frames(), 4000);
        assert!(eng.selection_range().is_none());
    }

    #[test]
    fn test_fade_in_fade_out_and_reverse() {
        // Constant DC signal at +10000 for deterministic fade checks
        let clip = AudioClip::new(22_050, 1, vec![10_000; 1000]);
        let mut eng = SoundLabEngine::new_demo();
        eng.load_clip(clip, "dc.wav");

        eng.set_selection(0, 1000);
        eng.apply_edit(EditAction::FadeIn);
        assert_eq!(eng.clip.samples[0], 0);
        assert!(eng.clip.samples[500] > 4_500 && eng.clip.samples[500] < 5_500);
        assert!(eng.clip.samples[999] > 9_800);

        // Reverse should put the loud end at index 0 and silence at index 999
        eng.set_selection(0, 1000);
        eng.apply_edit(EditAction::Reverse);
        assert!(eng.clip.samples[0] > 9_800);
        assert_eq!(eng.clip.samples[999], 0);

        // FadeOut on a fresh constant clip
        eng.load_clip(AudioClip::new(22_050, 1, vec![10_000; 1000]), "dc2.wav");
        eng.set_selection(0, 1000);
        eng.apply_edit(EditAction::FadeOut);
        assert!(eng.clip.samples[0] > 9_800);
        assert_eq!(eng.clip.samples[999], 0);
    }

    #[test]
    fn test_normalize_and_gain_with_soft_clipping() {
        let mut eng = SoundLabEngine::new_demo();
        // Quiet 440 Hz tone at peak ~4000
        let quiet: Vec<i16> = (0..2000)
            .map(|i| (sin_q15((i as u32).wrapping_mul(phase_inc(440, 22_050))) / 8) as i16)
            .collect();
        eng.load_clip(AudioClip::new(22_050, 1, quiet), "quiet.wav");
        assert!(eng.metrics.peak < 4_200);

        // Normalize to -1.0 dBFS (~29204)
        eng.apply_edit(EditAction::Normalize);
        assert!((eng.metrics.peak as i32 - 29_204).abs() <= 8);

        // +3 dB gain should soft-saturate smoothly without wrapping negative
        eng.apply_edit(EditAction::GainUp);
        assert!(eng.metrics.peak <= 32_767 && eng.metrics.peak > 29_500);

        // -3 dB should reduce peak clearly
        let before = eng.metrics.peak;
        eng.apply_edit(EditAction::GainDown);
        assert!(eng.metrics.peak < before);
    }

    #[test]
    fn test_undo_and_redo_preserve_exact_samples() {
        let mut eng = SoundLabEngine::new_demo();
        let snap0 = eng.clip.samples.clone();
        eng.set_selection(0, 2000);
        eng.apply_edit(EditAction::Silence);
        let snap1 = eng.clip.samples.clone();
        assert_ne!(snap0, snap1);
        assert_eq!(eng.undo_count(), 1);

        eng.apply_edit(EditAction::Reverse);
        let snap2 = eng.clip.samples.clone();
        assert_eq!(eng.undo_count(), 2);

        assert!(eng.undo());
        assert_eq!(eng.clip.samples, snap1);
        assert!(eng.undo());
        assert_eq!(eng.clip.samples, snap0);
        assert!(!eng.undo());

        assert!(eng.redo());
        assert_eq!(eng.clip.samples, snap1);
        assert!(eng.redo());
        assert_eq!(eng.clip.samples, snap2);
        assert!(!eng.redo());
    }

    #[test]
    fn test_dsp_filters_dc_remove_and_channel_conversion() {
        let mut eng = SoundLabEngine::new_demo();
        // Signal with +4000 DC bias
        let biased: Vec<i16> = (0..2048)
            .map(|i| (4000 + sin_q15((i as u32).wrapping_mul(phase_inc(440, 22_050))) / 4) as i16)
            .collect();
        eng.load_clip(AudioClip::new(22_050, 1, biased), "biased.wav");
        assert!(eng.metrics.dc_offset_permille > 100);

        eng.apply_dsp(DspEffect::DcRemove);
        assert!(eng.metrics.dc_offset_permille.abs() <= 5);

        // Mono -> Stereo widen -> Mono downmix round trip
        eng.apply_dsp(DspEffect::StereoWiden);
        assert_eq!(eng.clip.channels, 2);
        eng.apply_dsp(DspEffect::MonoMix);
        assert_eq!(eng.clip.channels, 1);

        // Low-pass attenuates high frequency (4400 Hz) relative to 220 Hz
        let hf = synthesize_tone(&SynthParams {
            shape: WaveShape::Sine,
            freq_hz: 4400,
            duration_ms: 300,
            amplitude_pct: 80,
            rate_index: 0,
        });
        eng.load_clip(hf, "hf.wav");
        let rms_before = eng.metrics.rms;
        eng.apply_dsp(DspEffect::LowPass);
        assert!(eng.metrics.rms < rms_before / 2);
    }

    #[test]
    fn test_goertzel_spectrum_detects_440hz_peak() {
        let clip = synthesize_tone(&SynthParams {
            shape: WaveShape::Sine,
            freq_hz: 440,
            duration_ms: 500,
            amplitude_pct: 90,
            rate_index: 0,
        });
        let spec = compute_spectrum(&clip, clip.frames() / 2);
        // Band 8 is 440 Hz!
        assert_eq!(SPECTRUM_FREQS[8], 440);
        let peak_band = spec
            .iter()
            .enumerate()
            .max_by_key(|&(_, v)| v)
            .map(|(i, _)| i)
            .unwrap();
        assert!(
            (peak_band as i32 - 8).abs() <= 1,
            "expected peak near 440Hz band 8, got band {peak_band} ({spec:?})"
        );
        assert!(spec[8] >= 80, "440Hz magnitude too low: {}", spec[8]);
    }

    #[test]
    fn test_waveform_columns_zoom_and_session_serialization() {
        let mut eng = SoundLabEngine::new_demo();
        let cols = compute_waveform_columns(&eng.clip, 0, 0, eng.clip.frames(), 539);
        assert_eq!(cols.len(), 539);
        assert!(cols.iter().any(|c| c.max_val > 8_000 && c.min_val < -8_000));

        // Zoom in 3 times -> 8x
        eng.zoom_in(Some(10_000));
        eng.zoom_in(Some(10_000));
        eng.zoom_in(Some(10_000));
        assert_eq!(eng.zoom_factor(), 8);
        assert!(eng.view_len() <= eng.clip.frames() / 8 + 1);
        eng.zoom_fit();
        assert_eq!(eng.zoom_factor(), 1);
        assert_eq!(eng.view_start, 0);

        // Session round-trip
        eng.synth.shape = WaveShape::Chord;
        eng.synth.freq_hz = 523;
        eng.loop_enabled = false;
        eng.export_name = String::from("custom_take.wav");
        let saved = eng.serialize_session();

        let mut eng2 = SoundLabEngine::new_demo();
        assert!(eng2.deserialize_session(&saved));
        assert_eq!(eng2.synth.shape, WaveShape::Chord);
        assert_eq!(eng2.synth.freq_hz, 523);
        assert!(!eng2.loop_enabled);
        assert_eq!(eng2.export_name, "custom_take.wav");
    }

    #[test]
    fn test_layout_hit_testing_and_bounds_clean() {
        let bounds = gui_core::Rect::from_xywh(0, 0, layout::WIN_W as i32, layout::WIN_H as i32);
        let center = |r: gui_core::Rect| ((r.left + r.right) / 2, (r.top + r.bottom) / 2);

        // Verify key controls stay strictly inside window bounds and hit-test accurately
        let (px, py) = center(layout::play_btn_rect());
        assert_eq!(
            layout::hit_test(px, py, SidebarTab::Synth, 0),
            Some(layout::HitTarget::PlayPause)
        );
        let (fx, fy) = center(layout::sidebar_tab_rect(SidebarTab::FxInfo));
        assert_eq!(
            layout::hit_test(fx, fy, SidebarTab::Synth, 0),
            Some(layout::HitTarget::Tab(SidebarTab::FxInfo))
        );
        let (p2x, p2y) = center(layout::preset_btn_rect(2));
        assert_eq!(
            layout::hit_test(p2x, p2y, SidebarTab::Synth, 0),
            Some(layout::HitTarget::Preset(2))
        );
        let (wx, wy) = center(layout::waveform_rect());
        assert_eq!(
            layout::hit_test(wx, wy, SidebarTab::Synth, 0),
            Some(layout::HitTarget::Waveform)
        );

        // Ensure edit ribbon buttons are in-bounds and non-overlapping
        for i in 0..layout::EDIT_BUTTONS.len() {
            let (_, _, x, w) = layout::EDIT_BUTTONS[i];
            let r = layout::edit_btn_rect(x, w);
            assert_eq!(r.intersect(bounds), r);
            if i + 1 < layout::EDIT_BUTTONS.len() {
                let (_, _, nx, nw) = layout::EDIT_BUTTONS[i + 1];
                let nr = layout::edit_btn_rect(nx, nw);
                assert!(r.right < nr.left, "overlap between edit buttons {i} and {}", i + 1);
            }
        }
    }

    #[test]
    fn test_synth_mix_over_and_all_presets_valid() {
        let mut eng = SoundLabEngine::new_demo();
        for p in 0..PRESET_NAMES.len() {
            eng.load_preset(p);
            assert!(eng.clip.frames() >= 40_000);
            assert!(eng.metrics.peak > 10_000, "preset {p} peak too low");
            assert!(eng.spectrum.iter().any(|&b| b > 20), "preset {p} silent spectrum");
        }

        eng.synth.shape = WaveShape::Square;
        eng.step_freq(1);
        eng.step_duration(-1);
        eng.step_amp(1);
        eng.generate_synth();
        let before = eng.clip.samples.clone();

        eng.synth.shape = WaveShape::Chirp;
        eng.mix_synth_over();
        assert_ne!(eng.clip.samples, before);
        assert!(eng.undo_count() >= 1);
    }

    #[test]
    fn test_playback_looping_and_export_path_sanitization() {
        let mut eng = SoundLabEngine::new_demo();
        eng.set_selection(1000, 3000);
        eng.loop_enabled = true;
        eng.toggle_play();
        assert!(eng.playing);
        assert_eq!(eng.playhead, 1000);

        // Advance past selection end -> wraps back to 1000 when loop is ON
        assert!(eng.advance_playhead(2500));
        assert_eq!(eng.playhead, 1000);

        // With loop OFF -> stops at selection end
        eng.loop_enabled = false;
        assert!(!eng.advance_playhead(2500));
        assert!(!eng.playing);
        assert_eq!(eng.playhead, 3000);

        // Export path sanitization
        eng.browse_dir = BrowseDir::AppData;
        eng.export_name = String::from("  my clip!@#  ");
        assert_eq!(eng.formatted_export_path(), "/home/.appdata/soundlab/myclip.wav");
        eng.export_name = String::from("...");
        assert_eq!(eng.formatted_export_path(), "/home/.appdata/soundlab/....wav");
        eng.export_name = String::from("..");
        assert_eq!(eng.formatted_export_path(), "/home/.appdata/soundlab/soundlab_export.wav");
    }

    #[test]
    fn test_inline_param_parsing_mono_guard_and_cross_rate_mix() {
        let mut eng = SoundLabEngine::new_demo();

        // Hit-testing inline synth parameter inputs
        let center = |r: gui_core::Rect| ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let (fx, fy) = center(layout::freq_value_rect());
        assert_eq!(
            layout::hit_test(fx, fy, SidebarTab::Synth, 0),
            Some(layout::HitTarget::FreqInput)
        );
        let (dx, dy) = center(layout::dur_value_rect());
        assert_eq!(
            layout::hit_test(dx, dy, SidebarTab::Synth, 0),
            Some(layout::HitTarget::DurInput)
        );
        let (ax, ay) = center(layout::amp_value_rect());
        assert_eq!(
            layout::hit_test(ax, ay, SidebarTab::Synth, 0),
            Some(layout::HitTarget::AmpInput)
        );

        // Inline input focus + commit
        eng.focus_input(FocusedInput::SynthFreq);
        eng.param_edit_buf = String::from("523");
        assert!(eng.commit_param_input());
        assert_eq!(eng.synth.freq_hz, 523);
        assert!(eng.status_msg.contains("C5"));

        // Time parser (seconds, decimals, ms)
        assert_eq!(SoundLabEngine::parse_time_ms("2.5s"), Some(2500));
        assert_eq!(SoundLabEngine::parse_time_ms("0.75"), Some(750));
        assert_eq!(SoundLabEngine::parse_time_ms("1500ms"), Some(1500));
        assert_eq!(SoundLabEngine::parse_time_ms("bad"), None);

        // Mono track rejects Split L/R toggle cleanly
        eng.load_preset(1); // A440 Calibration (Mono, 44100 Hz)
        assert_eq!(eng.clip.channels, 1);
        assert!(!eng.toggle_split_stereo());
        assert!(!eng.status_ok);

        // Cross-rate Chord mix-over (clip is 44.1 kHz, synth rate is 22.05 kHz)
        eng.synth.rate_index = 0;
        eng.synth.shape = WaveShape::Chord;
        let before = eng.clip.samples.clone();
        eng.mix_synth_over();
        assert_ne!(eng.clip.samples, before);
        assert_eq!(eng.clip.sample_rate, 44_100);
    }
}
