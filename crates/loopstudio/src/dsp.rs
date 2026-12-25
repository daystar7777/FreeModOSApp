//! LoopStudio Pro — Pure-Rust `no_std`, zero-float Q15/Q16 fixed-point DSP Synthesizer,
//! Drum Machine, Resonant Lowpass SVF Filter, Stereo Ping-Pong Feedback Delay,
//! Live Oscilloscope & Per-Track VU Engine.
//!
//! ALL PCM audio render buffers, wavetables, and delay lines are heap-allocated (`Vec`)
//! so stack frames remain tiny (< 2 KiB) on FreeModOS bare-metal `x86_64-unknown-none`.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::{vec, vec::Vec};

use crate::model::{
    is_melodic_track, Adsr, MasterFx, PlayMode, Project, StepLevel, SynthWave, NUM_PATTERNS,
    NUM_PIANO_NOTES, NUM_STEPS, NUM_TRACKS, PIANO_BASE_MIDI, TRACK_BASS, TRACK_CLAP, TRACK_HIHAT,
    TRACK_KICK, TRACK_LEAD, TRACK_PAD, TRACK_PERC, TRACK_SNARE,
};

/// Exact equal-temperament frequencies in centi-Hz (`Hz * 100`) for MIDI notes 36 (C2) .. 84 (C6).
const NOTE_CENTIHZ_36_84: [u32; 49] = [
    6541, 6930, 7342, 7778, 8241, 8731, 9250, 9800, 10383, 11000, 11654, 12347,
    13081, 13859, 14683, 15556, 16481, 17461, 18500, 19600, 20765, 22000, 23308, 24694,
    26163, 27718, 29366, 31113, 32963, 34923, 37000, 39200, 41530, 44000, 46616, 49388,
    52325, 55437, 58733, 62225, 65926, 69846, 73999, 78399, 83061, 88000, 93233, 98777,
    104650,
];

/// High-precision pure-integer sine: `phase` spans `[0, 2*pi)` over `0..=u32::MAX`.
/// Returns Q15 amplitude in `-32767..=32767`.
pub fn sin_q15(phase: u32) -> i32 {
    let quad = phase >> 30;
    let frac_u30 = phase & 0x3FFF_FFFF;
    let t_u30 = match quad {
        0 | 2 => frac_u30,
        _ => 0x4000_0000u32.saturating_sub(frac_u30),
    };
    let u = (t_u30 >> 15) as i64;
    let u2 = (u * u) >> 15;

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
    let mag = ((val_q30 * 32_767) >> 30).clamp(0, 32_767) as i32;
    if quad >= 2 { -mag } else { mag }
}

/// Heap-allocated 1024-entry sine wavetable for fast linear-interpolated DSP synthesis.
pub struct WaveTables {
    sine: Vec<i16>,
}

impl WaveTables {
    pub fn new() -> Self {
        let mut sine = Vec::with_capacity(1025);
        for i in 0..1024u32 {
            let phase = i << 22;
            sine.push(sin_q15(phase) as i16);
        }
        sine.push(0); // wrap sentinel
        Self { sine }
    }

    #[inline]
    pub fn sin_lut(&self, phase: u32) -> i32 {
        let idx = (phase >> 22) as usize;
        let frac = ((phase >> 12) & 0x3FF) as i32;
        let a = self.sine[idx] as i32;
        let b = self.sine[idx + 1] as i32;
        a + (((b - a) * frac) >> 10)
    }

    #[inline]
    pub fn osc(&self, wave: SynthWave, phase: u32) -> i32 {
        match wave {
            SynthWave::Sine => self.sin_lut(phase),
            SynthWave::Square => {
                // Slightly band-softened pulse for pleasant punch
                if (phase & 0x8000_0000) == 0 { 26_000 } else { -26_000 }
            }
            SynthWave::Saw => {
                // Ramp -32767..+32767
                ((phase >> 16) as i32) - 32_768
            }
            SynthWave::Triangle => {
                let p = (phase >> 16) as i32; // 0..65535
                if p < 16_384 {
                    p * 2
                } else if p < 49_152 {
                    65_535 - p * 2
                } else {
                    (p - 65_536) * 2
                }
            }
        }
    }
}

#[inline]
pub fn midi_freq_centihz(midi_note: u8) -> u32 {
    let clamped = midi_note.clamp(36, 84);
    NOTE_CENTIHZ_36_84[(clamped - 36) as usize]
}

#[inline]
pub fn phase_inc_centihz(freq_centihz: u32, sample_rate: u32) -> u32 {
    let sr = (sample_rate.max(8_000) as u64) * 100;
    (((freq_centihz as u64) << 32) / sr) as u32
}

#[inline]
fn next_noise_q15(rng: &mut u32) -> i32 {
    let mut x = *rng;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *rng = x;
    ((x >> 16) as i16) as i32
}

/// Smooth soft-clipping limiter returning `i16` (`-32000..=32000`).
#[inline]
pub fn soft_limit_i16(x: i32) -> i16 {
    let sign = if x < 0 { -1 } else { 1 };
    let mag = x.abs();
    if mag <= 24_000 {
        return x as i16;
    }
    let over = (mag - 24_000) as i64;
    let compressed = 24_000 + ((over * 8_000) / (over + 8_000)) as i32;
    (sign * compressed.min(32_200)) as i16
}

/// Stereo pan gains `(gain_l_q8, gain_r_q8)` from `volume: 0..=100` and `pan: -50..=50`.
#[inline]
fn stereo_gains_q8(volume: u8, pan: i8) -> (i32, i32) {
    let v = (volume.min(100) as i32 * 256) / 100;
    let p = pan.clamp(-50, 50) as i32;
    // Linear-with-center-boost pan law (center = 0.85, hard L/R = 1.0/0.0)
    let left_w = ((50 - p) * 256) / 100;
    let right_w = ((50 + p) * 256) / 100;
    let gl = (v * (left_w + 64).min(256)) >> 8;
    let gr = (v * (right_w + 64).min(256)) >> 8;
    (gl, gr)
}

/// Mix a synthesized mono buffer into stereo accumulators and return peak (0..=100).
fn mix_mono_into_stereo(
    mono: &[i32],
    start: usize,
    acc_l: &mut [i32],
    acc_r: &mut [i32],
    gain_l_q8: i32,
    gain_r_q8: i32,
) -> u8 {
    let end = (start + mono.len()).min(acc_l.len()).min(acc_r.len());
    let mut peak = 0i32;
    for i in start..end {
        let s = mono[i - start];
        let sl = (s * gain_l_q8) >> 8;
        let sr = (s * gain_r_q8) >> 8;
        acc_l[i] = acc_l[i].saturating_add(sl);
        acc_r[i] = acc_r[i].saturating_add(sr);
        let a = sl.abs().max(sr.abs());
        if a > peak {
            peak = a;
        }
    }
    ((peak * 100) / 26_000).clamp(0, 100) as u8
}

// ============================================================================
// Pure-Rust Drum Synthesizers (all buffers heap-allocated)
// ============================================================================

/// Pitch-swept sine Kick drum with transient click and warm punch.
pub fn synth_kick(wt: &WaveTables, sr: u32, vel_q8: i32) -> Vec<i32> {
    let len = ((sr as usize) * 260) / 1000;
    let mut out = vec![0i32; len];
    let mut phase: u32 = 0;
    let mut pitch_env_q15: i32 = 32_767;
    let mut amp_env_q15: i32 = 32_767;
    // Decay coefficients scaled to sample rate
    let pitch_decay = if sr >= 40_000 { 32_520 } else { 32_280 };
    let amp_decay = if sr >= 40_000 { 32_708 } else { 32_648 };
    let click_len = ((sr as usize) * 4) / 1000;

    for (i, slot) in out.iter_mut().enumerate() {
        let freq_chz = 4800u32 + (((12_500u64 * pitch_env_q15 as u64) >> 15) as u32);
        phase = phase.wrapping_add(phase_inc_centihz(freq_chz, sr));
        let body = wt.sin_lut(phase);
        let click = if i < click_len {
            let cf = 140_000u32;
            let cp = (i as u32).wrapping_mul(phase_inc_centihz(cf, sr));
            (wt.sin_lut(cp) * ((click_len - i) as i32)) / (click_len.max(1) as i32) / 3
        } else {
            0
        };
        let raw = (((body + click) * amp_env_q15) >> 15) * vel_q8 >> 8;
        // Mild saturation punch
        let driven = (raw * 5) / 4;
        *slot = driven.clamp(-30_000, 30_000);
        pitch_env_q15 = (pitch_env_q15 * pitch_decay) >> 15;
        amp_env_q15 = (amp_env_q15 * amp_decay) >> 15;
    }
    out
}

/// Filtered noise + tonal body Snare drum.
pub fn synth_snare(wt: &WaveTables, sr: u32, vel_q8: i32, seed: u32) -> Vec<i32> {
    let len = ((sr as usize) * 195) / 1000;
    let mut out = vec![0i32; len];
    let mut phase: u32 = 0;
    let mut rng = seed | 1;
    let mut tone_env: i32 = 32_767;
    let mut noise_env: i32 = 32_767;
    let mut hp_prev_x: i32 = 0;
    let mut hp_prev_y: i32 = 0;
    let mut lp_y: i32 = 0;

    let tone_decay = if sr >= 40_000 { 32_580 } else { 32_400 };
    let noise_decay = if sr >= 40_000 { 32_672 } else { 32_575 };

    for slot in out.iter_mut() {
        let freq_chz = 15_500u32 + (((5_500u64 * tone_env as u64) >> 15) as u32);
        phase = phase.wrapping_add(phase_inc_centihz(freq_chz, sr));
        let tone = (wt.sin_lut(phase) * tone_env) >> 15;

        let n = next_noise_q15(&mut rng);
        // Highpass then gentle lowpass for snappy snare wire band
        let hp = ((28_000 * (hp_prev_y + n - hp_prev_x)) >> 15).clamp(-32_767, 32_767);
        hp_prev_x = n;
        hp_prev_y = hp;
        lp_y += (hp - lp_y) >> 1;
        let snap = (lp_y * noise_env) >> 15;

        let mix = (tone * 3 + snap * 5) >> 3;
        *slot = ((mix * vel_q8) >> 8).clamp(-28_000, 28_000);
        tone_env = (tone_env * tone_decay) >> 15;
        noise_env = (noise_env * noise_decay) >> 15;
    }
    out
}

/// Highpass metallic Hi-Hat (closed for soft/normal, crisp open-ish shimmer for accent).
pub fn synth_hihat(sr: u32, vel_q8: i32, accent: bool, seed: u32) -> Vec<i32> {
    let dur_ms = if accent { 110 } else { 52 };
    let len = ((sr as usize) * dur_ms) / 1000;
    let mut out = vec![0i32; len];
    let mut rng = seed.wrapping_mul(2654435761) | 1;
    // 4 inharmonic metallic square frequencies
    let freqs: [u32; 4] = [312_000, 448_000, 587_000, 811_000];
    let incs = [
        phase_inc_centihz(freqs[0], sr),
        phase_inc_centihz(freqs[1], sr),
        phase_inc_centihz(freqs[2], sr),
        phase_inc_centihz(freqs[3], sr),
    ];
    let mut ph = [0u32; 4];
    let mut hp_x = 0i32;
    let mut hp_y = 0i32;
    let mut env: i32 = 32_767;
    let decay = match (sr >= 40_000, accent) {
        (true, true) => 32_615,
        (true, false) => 32_450,
        (false, true) => 32_460,
        (false, false) => 32_140,
    };

    for slot in out.iter_mut() {
        let mut metal = 0i32;
        for k in 0..4 {
            ph[k] = ph[k].wrapping_add(incs[k]);
            metal += if (ph[k] & 0x8000_0000) == 0 { 6_000 } else { -6_000 };
        }
        let n = next_noise_q15(&mut rng);
        let raw = (metal + n) >> 1;
        let hp = ((29_500 * (hp_y + raw - hp_x)) >> 15).clamp(-32_767, 32_767);
        hp_x = raw;
        hp_y = hp;
        *slot = ((((hp * env) >> 15) * vel_q8) >> 9).clamp(-22_000, 22_000);
        env = (env * decay) >> 15;
    }
    out
}

/// Multi-burst bandpass hand Clap.
pub fn synth_clap(sr: u32, vel_q8: i32, seed: u32) -> Vec<i32> {
    let len = ((sr as usize) * 185) / 1000;
    let mut out = vec![0i32; len];
    let mut rng = seed.wrapping_mul(1597334677) | 1;
    let burst_gap = ((sr as usize) * 11) / 1000;
    let mut bp_low = 0i32;
    let mut bp_band = 0i32;

    for (i, slot) in out.iter_mut().enumerate() {
        let n = next_noise_q15(&mut rng);
        // Simple resonant bandpass around ~1.3 kHz
        let f = if sr >= 40_000 { 3_100 } else { 5_800 };
        let high = n - bp_low - ((bp_band * 9_500) >> 14);
        bp_band = (bp_band + ((f * high) >> 14)).clamp(-32_767, 32_767);
        bp_low = (bp_low + ((f * bp_band) >> 14)).clamp(-32_767, 32_767);

        let env = if i < burst_gap * 3 {
            let local = i % burst_gap.max(1);
            let frac = 32_767 - ((local as i32 * 32_767) / burst_gap.max(1) as i32);
            frac.max(4_000)
        } else {
            let tail_i = i - burst_gap * 3;
            let tail_len = (len - burst_gap * 3).max(1);
            let rem = (tail_len.saturating_sub(tail_i) as i64 * 32_767) / tail_len as i64;
            ((rem * rem) >> 15) as i32
        };
        *slot = ((((bp_band * env) >> 15) * vel_q8) >> 8).clamp(-26_000, 26_000);
    }
    out
}

/// Woody tonal Perc / rim-tom hit.
pub fn synth_perc(wt: &WaveTables, sr: u32, vel_q8: i32) -> Vec<i32> {
    let len = ((sr as usize) * 110) / 1000;
    let mut out = vec![0i32; len];
    let mut p1: u32 = 0;
    let mut p2: u32 = 0;
    let mut env: i32 = 32_767;
    let decay = if sr >= 40_000 { 32_520 } else { 32_280 };

    for slot in out.iter_mut() {
        let f1 = 54_000u32 + (((14_000u64 * env as u64) >> 15) as u32);
        let f2 = 83_500u32;
        p1 = p1.wrapping_add(phase_inc_centihz(f1, sr));
        p2 = p2.wrapping_add(phase_inc_centihz(f2, sr));
        let s = (wt.sin_lut(p1) * 2 + wt.osc(SynthWave::Triangle, p2)) / 3;
        *slot = ((((s * env) >> 15) * vel_q8) >> 8).clamp(-24_000, 24_000);
        env = (env * decay) >> 15;
    }
    out
}

// ============================================================================
// Tonal Melodic Synthesizer with ADSR Envelope & Polyphony
// ============================================================================

/// Synthesize a tonal voice (single note or polyphonic chord) into a heap buffer.
pub fn synth_melodic_note(
    wt: &WaveTables,
    sr: u32,
    track: usize,
    wave: SynthWave,
    adsr: Adsr,
    notes_mask: u32,
    vel_q8: i32,
    gate_samples: usize,
) -> Vec<i32> {
    let atk = (((sr as usize) * (adsr.attack_ms as usize)) / 1000).max(8);
    let dec = (((sr as usize) * (adsr.decay_ms as usize)) / 1000).max(16);
    let rel = (((sr as usize) * (adsr.release_ms as usize)) / 1000).max(16);
    let sus_q15 = ((adsr.sustain_pct.min(100) as i32) * 32_767) / 100;
    let total = gate_samples.saturating_add(rel);
    let mut out = vec![0i32; total];

    let mut pitches: Vec<u8> = Vec::new();
    for semi in 0..NUM_PIANO_NOTES {
        if (notes_mask & (1u32 << semi)) != 0 {
            pitches.push(PIANO_BASE_MIDI + semi as u8);
        }
    }
    if pitches.is_empty() {
        return out;
    }
    let voice_scale = match pitches.len() {
        1 => 256,
        2 => 180,
        3 => 136,
        _ => 112,
    };

    for &midi in &pitches {
        let freq_chz = midi_freq_centihz(midi);
        // Sub Bass drops 1 octave for warm deep foundation + fundamental blend
        let (inc_a, inc_b) = if track == TRACK_BASS {
            (
                phase_inc_centihz(freq_chz / 2, sr),
                phase_inc_centihz(freq_chz, sr),
            )
        } else if track == TRACK_LEAD {
            // Subtle +5 cent stereo-like chorus detune on lead
            (
                phase_inc_centihz(freq_chz, sr),
                phase_inc_centihz(freq_chz + (freq_chz / 320).max(1), sr),
            )
        } else {
            (
                phase_inc_centihz(freq_chz, sr),
                phase_inc_centihz(freq_chz + (freq_chz / 240).max(1), sr),
            )
        };
        let mut pa: u32 = 0;
        let mut pb: u32 = 0x4000_0000;

        for (i, slot) in out.iter_mut().enumerate() {
            pa = pa.wrapping_add(inc_a);
            pb = pb.wrapping_add(inc_b);
            let env = if i < gate_samples {
                if i < atk {
                    ((i as i64 * 32_767) / atk as i64) as i32
                } else if i < atk + dec {
                    let d = i - atk;
                    32_767 - (((32_767 - sus_q15) as i64 * d as i64) / dec as i64) as i32
                } else {
                    sus_q15
                }
            } else {
                let r = i - gate_samples;
                if r >= rel {
                    0
                } else {
                    ((sus_q15 as i64 * (rel - r) as i64) / rel as i64) as i32
                }
            };
            let raw = if track == TRACK_BASS {
                (wt.sin_lut(pa) * 3 + wt.osc(wave, pb) * 2) / 5
            } else {
                (wt.osc(wave, pa) + wt.osc(wave, pb)) >> 1
            };
            let shaped = (((((raw * env) >> 15) * vel_q8) >> 8) * voice_scale) >> 9;
            *slot = slot.saturating_add(shaped);
        }
    }
    out
}

// ============================================================================
// Master Resonant Lowpass Filter (2x Oversampled SVF) & Stereo Feedback Delay
// ============================================================================

/// Apply 2x-oversampled Chamberlin resonant lowpass SVF in-place on stereo `i32` buffers.
pub fn apply_resonant_lowpass(left: &mut [i32], right: &mut [i32], sr: u32, cutoff: u8, res: u8) {
    // Map cutoff 10..=100 quadratically to Q14 frequency coefficient (clamped <= 11200 for rock-solid stability)
    let c = cutoff.clamp(10, 100) as i32;
    let base_f = 420 + ((c * c * 105) / 100);
    let f = if sr >= 40_000 { (base_f * 2) / 3 } else { base_f }.clamp(300, 11_200);
    // Damping q: higher resonance -> lower damping (down to 4000 in Q14, always stable!)
    let r = res.clamp(0, 85) as i32;
    let q = (16_384 - (r * 145)).clamp(4_000, 16_384);

    let mut l_low = 0i32;
    let mut l_band = 0i32;
    let mut r_low = 0i32;
    let mut r_band = 0i32;

    let n = left.len().min(right.len());
    for i in 0..n {
        let xl = left[i];
        let xr = right[i];
        // 2x oversampled SVF ticks
        for _ in 0..2 {
            let hl = xl - l_low - ((q * l_band) >> 14);
            l_band = (l_band + ((f * hl) >> 14)).clamp(-120_000, 120_000);
            l_low = (l_low + ((f * l_band) >> 14)).clamp(-120_000, 120_000);

            let hr = xr - r_low - ((q * r_band) >> 14);
            r_band = (r_band + ((f * hr) >> 14)).clamp(-120_000, 120_000);
            r_low = (r_low + ((f * r_band) >> 14)).clamp(-120_000, 120_000);
        }
        left[i] = l_low;
        right[i] = r_low;
    }
}

/// Apply stereo ping-pong feedback delay synced to BPM in-place on stereo `i32` buffers.
pub fn apply_stereo_delay(
    left: &mut [i32],
    right: &mut [i32],
    sr: u32,
    step_samples: usize,
    mix_pct: u8,
    fb_pct: u8,
) {
    let mix = mix_pct.clamp(0, 70) as i32;
    if mix == 0 {
        return;
    }
    let fb = fb_pct.clamp(0, 75) as i32;
    let max_d = (sr as usize).max(256);
    let delay_l = (step_samples * 3).clamp(64, max_d);
    let delay_r = (step_samples * 2).clamp(64, max_d);
    let mut ring_l = vec![0i32; delay_l];
    let mut ring_r = vec![0i32; delay_r];
    let mut idx_l = 0usize;
    let mut idx_r = 0usize;
    let mut damp_l = 0i32;
    let mut damp_r = 0i32;

    let n = left.len().min(right.len());
    for i in 0..n {
        let dry_l = left[i];
        let dry_r = right[i];
        let dl = ring_l[idx_l];
        let dr = ring_r[idx_r];

        // Gentle 1-pole high-cut in feedback loop for warm analog echoes
        damp_l = (damp_l * 3 + dl) >> 2;
        damp_r = (damp_r * 3 + dr) >> 2;

        // Cross-coupled ping-pong write
        ring_l[idx_l] = (dry_l + (damp_r * fb) / 100).clamp(-90_000, 90_000);
        ring_r[idx_r] = (dry_r + (damp_l * fb) / 100).clamp(-90_000, 90_000);

        left[i] = dry_l + (dl * mix) / 100;
        right[i] = dry_r + (dr * mix) / 100;

        idx_l += 1;
        if idx_l >= delay_l { idx_l = 0; }
        idx_r += 1;
        if idx_r >= delay_r { idx_r = 0; }
    }
}

// ============================================================================
// Full Pattern & Song Arrangement Renderer
// ============================================================================

/// Rendered stereo 16-bit PCM audio plus per-step VU telemetry & oscilloscope trace.
pub struct RenderedAudio {
    pub sample_rate: u32,
    pub step_samples: usize,
    pub left: Vec<i16>,
    pub right: Vec<i16>,
    pub step_vu: Vec<[u8; NUM_TRACKS]>, // length = bars * 16
    pub peak: i16,
    pub rms: i16,
}

impl RenderedAudio {
    pub fn frames(&self) -> usize {
        self.left.len().min(self.right.len())
    }

    /// Fill `out_l` and `out_r` (length e.g. 128) with a live oscilloscope window starting at `frame`.
    pub fn sample_scope(&self, frame: usize, out_l: &mut [i16], out_r: &mut [i16]) {
        let total = self.frames();
        if total == 0 {
            out_l.fill(0);
            out_r.fill(0);
            return;
        }
        let n = out_l.len().min(out_r.len());
        // Show ~32ms window across `n` points
        let span = ((self.sample_rate as usize) / 32).max(n).min(total);
        let stride = (span / n.max(1)).max(1);
        for i in 0..n {
            let pos = (frame + i * stride) % total;
            out_l[i] = self.left[pos];
            out_r[i] = self.right[pos];
        }
    }
}

/// Render either the active pattern (1 bar) or full song arrangement (4 bars) to stereo PCM.
pub fn render_project(proj: &Project, wt: &WaveTables, render_song: bool) -> RenderedAudio {
    let bars_list: Vec<usize> = if render_song {
        proj.arrangement.iter().map(|&p| (p as usize) % NUM_PATTERNS).collect()
    } else {
        vec![proj.active_pattern % NUM_PATTERNS]
    };
    render_bars(proj, wt, &bars_list, proj.fx)
}

/// Render an explicit sequence of pattern indices with the given `MasterFx`.
pub fn render_bars(
    proj: &Project,
    wt: &WaveTables,
    bars_list: &[usize],
    fx: MasterFx,
) -> RenderedAudio {
    let sr = proj.sample_rate.max(8_000);
    // Samples per 16th note = sr * 60 / (bpm * 4)
    let step_samples = (((sr as u64) * 15) / (proj.bpm.clamp(60, 200) as u64)).max(256) as usize;
    let bars = bars_list.len().max(1);
    let total_steps = bars * NUM_STEPS;
    let total_frames = total_steps * step_samples;
    let swing_samples = (step_samples * (proj.swing as usize)) / 100;

    let mut acc_l = vec![0i32; total_frames];
    let mut acc_r = vec![0i32; total_frames];
    let mut step_vu = vec![[0u8; NUM_TRACKS]; total_steps];

    for (bar_i, &pat_idx) in bars_list.iter().enumerate() {
        let pat = &proj.patterns[pat_idx % NUM_PATTERNS];
        for tr in 0..NUM_TRACKS {
            if !proj.is_track_audible(tr) {
                continue;
            }
            let tc = &proj.tracks[tr];
            let (gl, gr) = stereo_gains_q8(tc.volume, tc.pan);
            for st in 0..NUM_STEPS {
                let cell = pat.steps[tr][st];
                if cell.level == StepLevel::Off {
                    continue;
                }
                let abs_step = bar_i * NUM_STEPS + st;
                let mut start = abs_step * step_samples;
                if (st & 1) == 1 {
                    start = start.saturating_add(swing_samples);
                }
                if start >= total_frames {
                    continue;
                }
                let vel = cell.level.gain_q8();
                let seed = ((bar_i as u32) << 16) ^ ((tr as u32) << 8) ^ (st as u32) ^ 0xA5A5_1337;
                let mono = match tr {
                    TRACK_KICK => synth_kick(wt, sr, vel),
                    TRACK_SNARE => synth_snare(wt, sr, vel, seed),
                    TRACK_HIHAT => synth_hihat(sr, vel, cell.level == StepLevel::Accent, seed),
                    TRACK_CLAP => synth_clap(sr, vel, seed),
                    TRACK_PERC => synth_perc(wt, sr, vel),
                    _ => {
                        let gate = if tr == TRACK_PAD {
                            step_samples * 6
                        } else if tr == TRACK_BASS {
                            (step_samples * 3) / 2
                        } else {
                            step_samples
                        };
                        let mut mask = cell.notes_mask;
                        if mask == 0 && is_melodic_track(tr) {
                            mask = 1u32 << (tc.default_note as usize).min(NUM_PIANO_NOTES - 1);
                        }
                        synth_melodic_note(wt, sr, tr, tc.wave, tc.adsr, mask, vel, gate)
                    }
                };
                let vu = mix_mono_into_stereo(&mono, start, &mut acc_l, &mut acc_r, gl, gr);
                if vu > step_vu[abs_step][tr] {
                    step_vu[abs_step][tr] = vu;
                }
            }
        }
    }

    if fx.filter_enabled {
        apply_resonant_lowpass(&mut acc_l, &mut acc_r, sr, fx.filter_cutoff, fx.filter_res);
    }
    if fx.delay_enabled {
        apply_stereo_delay(
            &mut acc_l,
            &mut acc_r,
            sr,
            step_samples,
            fx.delay_mix,
            fx.delay_feedback,
        );
    }

    let mut left = Vec::with_capacity(total_frames);
    let mut right = Vec::with_capacity(total_frames);
    let mut peak: i16 = 0;
    let mut sum_sq: u64 = 0;
    let stride_rms = (total_frames / 4096).max(1);
    let mut rms_count: u64 = 0;

    for i in 0..total_frames {
        let sl = soft_limit_i16(acc_l[i]);
        let sr_s = soft_limit_i16(acc_r[i]);
        left.push(sl);
        right.push(sr_s);
        let a = sl.saturating_abs().max(sr_s.saturating_abs());
        if a > peak {
            peak = a;
        }
        if i % stride_rms == 0 {
            let m = ((sl as i32 + sr_s as i32) / 2) as i64;
            sum_sq = sum_sq.saturating_add((m * m) as u64);
            rms_count += 1;
        }
    }
    let rms = if rms_count > 0 {
        isqrt_u64(sum_sq / rms_count) as i16
    } else {
        0
    };

    RenderedAudio {
        sample_rate: sr,
        step_samples,
        left,
        right,
        step_vu,
        peak,
        rms,
    }
}

/// Pure integer square root.
fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = (x + 1) >> 1;
    while y < x {
        x = y;
        y = (x + n / x) >> 1;
    }
    x
}

/// Helper to render according to current `proj.play_mode`.
pub fn render_active(proj: &Project, wt: &WaveTables) -> RenderedAudio {
    render_project(proj, wt, proj.play_mode == PlayMode::Song)
}
