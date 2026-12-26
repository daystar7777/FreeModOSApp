//! RetroSFX — 100% pure integer / fixed-point 22,050 Hz 16-bit PCM synthesis engine,
//! oscilloscope analyzer, ADSR curve evaluator, and 8-band integer DFT spectral meter.
//!
//! Zero floating-point operations (`#![deny(clippy::float_arithmetic)]`):
//! - 32-bit wrapping phase accumulator
//! - Q16 fixed-point frequency slide & semitone arpeggio LUT
//! - 256-entry exact integer sine LUT with linear interpolation
//! - 16-bit Galois LFSR pitched chiptune noise
//! - Integer one-pole low-pass filter & DC-blocking high-pass filter
//! - 16/8/4-bit bitcrusher with quantized sample-and-hold on 4-bit

use alloc::{format, string::String, vec, vec::Vec};

use crate::model::{normalize_bitcrush, SynthParams, Waveform, MAX_SAMPLES, SAMPLE_RATE};

/// 8-band integer spectral analyzer center frequencies (Hz).
pub const SPECTRUM_BANDS: usize = 8;
pub const BAND_FREQS_HZ: [u32; SPECTRUM_BANDS] = [120, 250, 500, 900, 1500, 2600, 4200, 7200];
pub const BAND_LABELS: [&str; SPECTRUM_BANDS] = ["120", "250", "500", "900", "1k5", "2k6", "4k2", "7k2"];

/// Quarter-wave exact integer sine table for indices `0..=64`:
/// `round(32767 * sin(2 * pi * i / 256))`.
const QUARTER_SINE: [i16; 65] = [
        0,   804,  1608,  2410,  3212,  4011,  4808,  5602,
     6393,  7179,  7962,  8739,  9512, 10278, 11039, 11793,
    12539, 13279, 14010, 14732, 15446, 16151, 16846, 17530,
    18204, 18868, 19519, 20159, 20787, 21403, 22005, 22594,
    23170, 23731, 24279, 24811, 25329, 25832, 26319, 26790,
    27245, 27683, 28105, 28510, 28898, 29268, 29621, 29956,
    30273, 30571, 30852, 31113, 31356, 31580, 31785, 31971,
    32137, 32285, 32412, 32521, 32609, 32678, 32728, 32757,
    32767,
];

/// Full 256-entry exact integer sine LUT (`-32767..=32767`), built at compile time.
pub const SINE_LUT: [i16; 256] = {
    let mut lut = [0i16; 256];
    let mut i = 0usize;
    while i < 256 {
        let q = i >> 6;
        let r = i & 63;
        lut[i] = match q {
            0 => QUARTER_SINE[r],
            1 => QUARTER_SINE[64 - r],
            2 => -QUARTER_SINE[r],
            _ => -QUARTER_SINE[64 - r],
        };
        i += 1;
    }
    lut
};

/// Exact Q16 pitch ratio multipliers for semitone offsets `-24..=+24` (`index = st + 24`):
/// `round(65536 * 2^(st / 12))`.
pub const SEMITONE_Q16: [u32; 49] = [
     16_384,  17_358,  18_390,  19_484,  20_643,  21_870,  23_170,  24_548,
     26_008,  27_554,  29_193,  30_929,  32_768,  34_716,  36_781,  38_968,
     41_285,  43_740,  46_341,  49_097,  52_016,  55_109,  58_386,  61_858,
     65_536,  69_433,  73_562,  77_936,  82_570,  87_480,  92_682,  98_193,
    104_032, 110_218, 116_772, 123_715, 131_072, 138_866, 147_123, 155_872,
    165_140, 174_960, 185_364, 196_386, 208_064, 220_436, 233_544, 247_431,
    262_144,
];

/// Lookup linearly interpolated sine from a 32-bit phase accumulator (`-32767..=32767`).
#[inline]
pub fn sine_from_phase(phase: u32) -> i32 {
    let idx = (phase >> 24) as usize;
    let frac = ((phase >> 16) & 0xFF) as i32;
    let a = SINE_LUT[idx] as i32;
    let b = SINE_LUT[(idx + 1) & 0xFF] as i32;
    a + (((b - a) * frac) >> 8)
}

/// Fast pure-integer `cos` from a 32-bit phase accumulator.
#[inline]
fn cos_from_phase(phase: u32) -> i32 {
    SINE_LUT[((phase >> 24).wrapping_add(64) & 0xFF) as usize] as i32
}

/// Exact integer floor square root of a `u64`.
pub fn isqrt64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = 1u64 << ((64 - n.leading_zeros()).div_ceil(2));
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// 16-entry fractional `log2(1 + k/16)` table scaled by `1000` (pure integer).
const LOG2_FRAC_1000: [i32; 16] = [
      0,  87, 170, 248, 322, 392, 459, 524,
    585, 644, 700, 755, 807, 858, 907, 954,
];

/// Convert linear peak amplitude (`0..=32767`) to dBFS in tenths of a dB (`-960..=0`).
pub fn amp_to_db_tenths(amp: i32) -> i32 {
    let a = amp.clamp(0, 32_767) as u32;
    if a == 0 {
        return -960;
    }
    if a >= 32_767 {
        return 0;
    }
    // log2(a) = msb + frac
    let msb = 31 - a.leading_zeros() as i32;
    let frac_idx = if msb >= 4 {
        ((a >> (msb - 4)) & 0xF) as usize
    } else {
        ((a << (4 - msb)) & 0xF) as usize
    };
    let log2_a_1000 = msb * 1000 + LOG2_FRAC_1000[frac_idx];
    // log2(32767) = 14.999956 -> 15000
    let diff_log2_1000 = log2_a_1000 - 15_000;
    // dB_tenths = diff_log2 * 60.206 = (diff_log2_1000 * 602) / 10_000
    ((diff_log2_1000 * 602) / 10_000).clamp(-960, 0)
}

/// Format dB in tenths (e.g., `-14` -> `"-1.4 dB"`, `-960` -> `"-inf dB"`).
pub fn format_db_tenths(db10: i32) -> String {
    if db10 <= -950 {
        return String::from("-inf dB");
    }
    let sign = if db10 < 0 { "-" } else { "" };
    let abs = db10.abs();
    format!("{sign}{}.{} dB", abs / 10, abs % 10)
}

/// Envelope stage lengths in samples (always `>= 220` and `<= MAX_SAMPLES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvLayout {
    pub atk_n: usize,
    pub sus_n: usize,
    pub dec_n: usize,
    pub total_n: usize,
}

impl EnvLayout {
    pub fn from_params(p: &SynthParams) -> Self {
        let atk_n = ((p.attack_ms.max(0) as usize) * (SAMPLE_RATE as usize)) / 1000;
        let sus_n = ((p.sustain_ms.max(20) as usize) * (SAMPLE_RATE as usize)) / 1000;
        let dec_n = ((p.decay_ms.max(20) as usize) * (SAMPLE_RATE as usize)) / 1000;
        let raw_total = (atk_n + sus_n + dec_n).clamp(220, MAX_SAMPLES);
        let atk_c = atk_n.min(raw_total);
        let sus_c = sus_n.min(raw_total.saturating_sub(atk_c));
        let dec_c = raw_total.saturating_sub(atk_c + sus_c);
        Self {
            atk_n: atk_c,
            sus_n: sus_c,
            dec_n: dec_c,
            total_n: raw_total,
        }
    }
}

/// Evaluate the pure-integer ADSR + Punch envelope at sample index `i`, returning `0..=65536`
/// (or up to `131072` when punch > 0 at sustain start, normalized cleanly during output).
#[inline]
pub fn eval_envelope_q16(i: usize, env: &EnvLayout, punch_pct: i32) -> i32 {
    if i < env.atk_n {
        let n = env.atk_n.max(1) as i64;
        ((i as i64 * 65_536) / n) as i32
    } else if i < env.atk_n + env.sus_n {
        let t = i - env.atk_n;
        let sus = env.sus_n.max(1) as i64;
        let rem = (env.sus_n - t) as i64;
        // Punch adds a snappy quadratic initial transient peak at sustain onset.
        let rem_q12 = (rem * 4096) / sus;
        let punch_shape_q12 = (rem_q12 * rem_q12) >> 12; // 0..4096
        let punch_add = (punch_pct.clamp(0, 100) as i64 * 48_000 * punch_shape_q12) / (100 * 4096);
        // Base sustain sits slightly lower when punch is high so punch visibly accents attack transient
        let base_sus = (65_536 * 100) / (100 + (punch_pct.clamp(0, 100) as i64 * 45) / 100);
        (base_sus + punch_add).min(65_536) as i32
    } else {
        let t = i - (env.atk_n + env.sus_n);
        let dec = env.dec_n.max(1) as i64;
        if t >= env.dec_n {
            return 0;
        }
        let rem = (env.dec_n - t) as i64;
        let lin_q16 = (rem * 65_536) / dec;
        let quad_q16 = (lin_q16 * lin_q16) >> 16;
        // Blend 50% linear + 50% quadratic for natural smooth retro decay tail
        let base_sus = (65_536 * 100) / (100 + (punch_pct.clamp(0, 100) as i64 * 45) / 100);
        let shaped = (lin_q16 + quad_q16) >> 1;
        ((shaped * base_sus) >> 16) as i32
    }
}

/// Evaluate ADSR curve height in `0..=1000` (permille) for UI graph plotting at normalized `x` in `0..width`.
pub fn eval_adsr_graph_permille(x: usize, width: usize, params: &SynthParams) -> i32 {
    let env = EnvLayout::from_params(params);
    if width == 0 || env.total_n == 0 {
        return 0;
    }
    let idx = (x * env.total_n.saturating_sub(1)) / width.max(1);
    let q16 = eval_envelope_q16(idx, &env, params.punch_pct);
    ((q16 as i64 * 1000) / 65_536).clamp(0, 1000) as i32
}

/// Synthesize a complete 22,050 Hz 16-bit mono PCM buffer (`<= 66,150` samples) on the heap.
pub fn synthesize_pcm(raw_params: &SynthParams) -> Vec<i16> {
    let p = raw_params.clamped();
    let env = EnvLayout::from_params(&p);
    let total = env.total_n;
    let mut out = Vec::with_capacity(total);

    let mut phase: u32 = 0;
    let mut vib_phase: u32 = 0;
    // Vibrato LFO at ~9 Hz
    let vib_inc: u32 = ((9u64 << 32) / (SAMPLE_RATE as u64)) as u32;

    // Q16 frequency in Hz (min 28 Hz, max 9500 Hz)
    const MIN_FREQ_Q16: i64 = 28 << 16;
    const MAX_FREQ_Q16: i64 = 9_500 << 16;
    let mut freq_q16: i64 = (p.base_freq_hz as i64) << 16;

    // Arpeggio step timing: trigger at ~28% into the sound (classic Coin / PowerUp jump)
    let arp_trigger_1 = (total * 28) / 100;
    let mut arp_applied = false;
    let arp_mult_q16: i64 = SEMITONE_Q16[(p.arp_step.clamp(-24, 24) + 24) as usize] as i64;

    // 16-bit Galois LFSR seeded deterministically from patch seed
    let mut lfsr: u16 = ((p.seed ^ (p.seed >> 16)) as u16) | 1;
    let mut noise_sample: i32 = 16_000;

    // Duty threshold in 0..256
    let duty_thresh: u32 = ((p.duty_pct.clamp(10, 90) as u32) * 256) / 100;

    // One-pole low-pass filter alpha (Q12: 4096 = bypass, smaller = darker)
    let lp_pct = p.lp_cutoff_pct.clamp(10, 100);
    let lp_alpha_q12: i32 = if lp_pct >= 100 {
        4096
    } else {
        // Quadratic curve gives fine musical cutoff resolution across 10..99%
        ((lp_pct * lp_pct * 4096) / 10_000).clamp(40, 4000)
    };
    let mut lp_state: i32 = 0;

    // Gentle DC-blocker one-pole HP filter state
    let mut hp_prev_x: i32 = 0;
    let mut hp_state: i32 = 0;

    // Bitcrush parameters
    let crush_bits = normalize_bitcrush(p.bitcrush_bits);
    let crush_hold_stride: usize = match crush_bits {
        4 => 3,
        8 => 2,
        _ => 1,
    };
    let mut held_sample: i32 = 0;

    for i in 0..total {
        // 1. Arpeggio step trigger
        if p.arp_step != 0 && !arp_applied && i >= arp_trigger_1 {
            freq_q16 = ((freq_q16 * arp_mult_q16) >> 16).clamp(MIN_FREQ_Q16, MAX_FREQ_Q16);
            arp_applied = true;
        }

        // 2. Smooth multiplicative Q16 pitch slide every 16 samples
        if p.freq_slide != 0 && (i & 15) == 15 {
            let delta = (freq_q16 * (p.freq_slide as i64)) / 18_000;
            freq_q16 = (freq_q16 + delta).clamp(MIN_FREQ_Q16, MAX_FREQ_Q16);
        }

        // 3. Vibrato modulation using integer sine LUT
        let eff_freq_q16 = if p.vibrato_depth > 0 {
            vib_phase = vib_phase.wrapping_add(vib_inc);
            let lfo = sine_from_phase(vib_phase) as i64; // -32767..32767
            // Up to ±18% pitch swing at 100% vibrato depth
            let mod_delta = (freq_q16 * (p.vibrato_depth as i64) * lfo) / (100 * 182_000);
            (freq_q16 + mod_delta).clamp(MIN_FREQ_Q16, MAX_FREQ_Q16)
        } else {
            freq_q16
        };

        // 4. Advance 32-bit phase accumulator
        // eff_freq_q16 is Hz * 2^16, so (eff_freq_q16 << 16) / SAMPLE_RATE = Hz * 2^32 / SAMPLE_RATE
        let phase_inc: u32 = (((eff_freq_q16 as u64) << 16) / (SAMPLE_RATE as u64)) as u32;
        let next_phase = phase.wrapping_add(phase_inc);
        let wrapped = next_phase < phase;
        phase = next_phase;

        // 5. Generate raw oscillator sample in -30000..=30000
        let raw_osc: i32 = match p.waveform {
            Waveform::Square => {
                if (phase >> 24) < duty_thresh {
                    28_000
                } else {
                    -28_000
                }
            }
            Waveform::Sawtooth => {
                let ramp = ((phase >> 16) as i32) - 32_768;
                (ramp * 28_000) >> 15
            }
            Waveform::Triangle => {
                let p16 = (phase >> 16) as i32;
                let tri = if p16 < 32_768 {
                    (p16 << 1) - 32_768
                } else {
                    32_767 - ((p16 - 32_768) << 1)
                };
                (tri * 30_000) >> 15
            }
            Waveform::Sine => (sine_from_phase(phase) * 30_000) >> 15,
            Waveform::Noise => {
                // Clock 16-bit Galois LFSR on phase wrap (4x faster multiplier so noise stays crisp)
                // Also step if wrapped or every 4th sub-wrap so pitched LFSR responds clearly to frequency!
                let sub_prev = phase.wrapping_sub(phase_inc) >> 30;
                let sub_now = phase >> 30;
                if wrapped || sub_prev != sub_now {
                    let lsb = lfsr & 1;
                    lfsr >>= 1;
                    if lsb != 0 {
                        lfsr ^= 0xB400;
                    }
                    // Map LFSR state to bipolar signed noise
                    let centered = (lfsr as i32) - 32_768;
                    noise_sample = (centered * 29_000) >> 15;
                }
                noise_sample
            }
        };

        // 6. Apply ADSR + Punch envelope
        let env_q16 = eval_envelope_q16(i, &env, p.punch_pct);
        let mut s = ((raw_osc as i64 * env_q16 as i64) >> 16) as i32;

        // 7. Integer one-pole low-pass filter
        if lp_alpha_q12 < 4096 {
            lp_state += ((s - lp_state) * lp_alpha_q12) >> 12;
            s = lp_state;
        } else {
            lp_state = s;
        }

        // 8. Gentle DC-blocker one-pole HP filter (`R = 252/256`)
        let hp_next = s - hp_prev_x + ((hp_state * 252) >> 8);
        hp_prev_x = s;
        hp_state = hp_next.clamp(-65_535, 65_535);
        s = hp_state;

        // 9. Bitcrusher (16-bit / 8-bit / 4-bit)
        if crush_bits < 16 {
            if i % crush_hold_stride == 0 {
                held_sample = match crush_bits {
                    4 => (s >> 12) << 12,
                    _ => (s >> 8) << 8,
                };
            }
            s = held_sample;
        }

        // 10. Output Gain & hard clamp to i16
        let gained = (s * p.gain_pct) / 100;
        out.push(gained.clamp(-32_767, 32_767) as i16);
    }

    // Apply tiny 24-sample fade-out at the very end to guarantee zero tail click
    let fade = out.len().min(24);
    let len = out.len();
    for k in 0..fade {
        let idx = len - fade + k;
        let rem = (fade - 1 - k) as i32;
        out[idx] = ((out[idx] as i32 * rem) / (fade as i32)) as i16;
    }

    out
}

/// Precomputed integer metrics for the oscilloscope, ADSR summary, and 8-band spectral meter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaveformAnalysis {
    pub duration_ms: u32,
    pub sample_count: usize,
    pub peak_abs: i32,
    pub peak_db_tenths: i32,
    pub rms_abs: i32,
    pub zero_crossings: u32,
    /// 8-band spectral energy meter values (`0..=100`).
    pub bands: [u8; SPECTRUM_BANDS],
}

impl WaveformAnalysis {
    pub fn analyze(pcm: &[i16]) -> Self {
        let n = pcm.len();
        if n == 0 {
            return Self {
                duration_ms: 0,
                sample_count: 0,
                peak_abs: 0,
                peak_db_tenths: -960,
                rms_abs: 0,
                zero_crossings: 0,
                bands: [0; SPECTRUM_BANDS],
            };
        }

        let mut peak_abs: i32 = 0;
        let mut sum_sq: u64 = 0;
        let mut zero_crossings: u32 = 0;
        let mut prev = pcm[0];

        for &s in pcm {
            let a = (s as i32).abs();
            if a > peak_abs {
                peak_abs = a;
            }
            sum_sq = sum_sq.saturating_add((a as u64) * (a as u64));
            if (prev < 0 && s >= 0) || (prev >= 0 && s < 0) {
                zero_crossings = zero_crossings.saturating_add(1);
            }
            prev = s;
        }

        let rms_abs = isqrt64(sum_sq / (n as u64)) as i32;
        let duration_ms = ((n as u64 * 1000) / (SAMPLE_RATE as u64)) as u32;
        let peak_db_tenths = amp_to_db_tenths(peak_abs);
        let bands = compute_spectrum_8band(pcm);

        Self {
            duration_ms,
            sample_count: n,
            peak_abs,
            peak_db_tenths,
            rms_abs,
            zero_crossings,
            bands,
        }
    }
}

/// Pure-integer 8-band DFT spectral energy analyzer across 2 analysis windows
/// (early onset + mid body) so sweeping sounds (lasers, jumps, coins) light up their full trajectory!
pub fn compute_spectrum_8band(pcm: &[i16]) -> [u8; SPECTRUM_BANDS] {
    let mut out = [0u8; SPECTRUM_BANDS];
    let n = pcm.len();
    if n < 32 {
        return out;
    }

    let win_len = n.min(512);
    // Evaluate two windows: onset (around 12%) and mid-body (around 45%)
    let start_a = (n / 10).min(n.saturating_sub(win_len));
    let start_b = ((n * 42) / 100).min(n.saturating_sub(win_len));
    let windows: [usize; 2] = [start_a, start_b];

    for (bi, &freq_hz) in BAND_FREQS_HZ.iter().enumerate() {
        let phase_inc: u32 = (((freq_hz as u64) << 32) / (SAMPLE_RATE as u64)) as u32;
        let mut best_mag: u64 = 0;

        for &start in &windows {
            let mut ph: u32 = 0;
            let mut re: i64 = 0;
            let mut im: i64 = 0;
            let half = (win_len / 2).max(1);
            for k in 0..win_len {
                // Integer Bartlett (triangular) window in 0..=256 to suppress spectral sidelobes
                let w = if k < half {
                    ((k * 256) / half) as i64
                } else {
                    (((win_len - 1 - k) * 256) / half) as i64
                };
                let s = (pcm[start + k] as i64 * w) >> 8;
                let c_val = cos_from_phase(ph) as i64;
                let s_val = SINE_LUT[(ph >> 24) as usize] as i64;
                re += (s * c_val) >> 15;
                im += (s * s_val) >> 15;
                ph = ph.wrapping_add(phase_inc);
            }
            // Normalize magnitude to 0..~32767 scale (Bartlett window average gain is 0.5, DFT gain is 0.5 -> *4)
            let re_n = re.abs() as u64;
            let im_n = im.abs() as u64;
            let mag = (isqrt64(re_n.saturating_mul(re_n).saturating_add(im_n.saturating_mul(im_n))) * 4)
                / (win_len as u64);
            if mag > best_mag {
                best_mag = mag;
            }
        }

        // Convert magnitude to perceptual 0..=100 meter bar using integer dB scale (-46 dB .. -2 dB)
        let db10 = amp_to_db_tenths(best_mag.min(32_767) as i32);
        let pct = (((db10 + 460) * 100) / 440).clamp(0, 100);
        out[bi] = pct as u8;
    }

    out
}

/// Downsample PCM buffer into `cols` vertical `(min, max)` envelope pairs for crisp oscilloscope rendering.
pub fn compute_scope_columns(pcm: &[i16], cols: usize) -> Vec<(i16, i16)> {
    if cols == 0 {
        return Vec::new();
    }
    if pcm.is_empty() {
        return vec![(0, 0); cols];
    }
    let n = pcm.len();
    let mut out = Vec::with_capacity(cols);
    for x in 0..cols {
        let s0 = (x * n) / cols;
        let s1 = (((x + 1) * n) / cols).max(s0 + 1).min(n);
        let mut lo = i16::MAX;
        let mut hi = i16::MIN;
        for &v in &pcm[s0..s1] {
            if v < lo {
                lo = v;
            }
            if v > hi {
                hi = v;
            }
        }
        out.push((lo, hi));
    }
    out
}
