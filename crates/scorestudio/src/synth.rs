//! Pure-integer electric-piano harmonic PCM synthesizer (`#![deny(clippy::float_arithmetic)]`).
//!
//! Uses a 128-entry equal-temperament MIDI-to-Q16-Hz lookup table (`A4 = 440.000 Hz`)
//! and a 256-entry signed 16-bit sine LUT with linear interpolation across 3 harmonics
//! (warm fundamental + 2nd harmonic body + decaying 3rd harmonic bell tine) plus smooth
//! integer ADSR envelopes.

use alloc::vec;
use alloc::vec::Vec;

use crate::model::{ScoreDoc, BEATS_PER_BAR, MIN_BPM, MAX_BPM, NUM_BARS, NUM_STEPS};
use crate::theory::ChordSpec;

pub const SAMPLE_RATE: u32 = 22_050;

/// Equal-temperament MIDI pitch (`0..=127`) frequency in `Q16.16` Hz (`round(440 * 2^((n-69)/12) * 65536)`).
pub const MIDI_HZ_Q16: [u32; 128] = [
    535809, 567670, 601425, 637188, 675077, 715219, 757749, 802807,
    850544, 901120, 954703, 1011473, 1071618, 1135340, 1202851, 1274376,
    1350154, 1430439, 1515497, 1605613, 1701088, 1802240, 1909407, 2022946,
    2143237, 2270680, 2405702, 2548752, 2700309, 2860878, 3030994, 3211227,
    3402176, 3604480, 3818814, 4045892, 4286473, 4541360, 4811404, 5097505,
    5400618, 5721755, 6061989, 6422453, 6804352, 7208960, 7637627, 8091784,
    8572947, 9082720, 9622807, 10195009, 10801236, 11443511, 12123977, 12844906,
    13608704, 14417920, 15275254, 16183568, 17145893, 18165441, 19245614, 20390018,
    21602472, 22887021, 24247954, 25689813, 27217409, 28835840, 30550508, 32367136,
    34291786, 36330882, 38491228, 40780036, 43204943, 45774043, 48495909, 51379626,
    54434817, 57671680, 61101017, 64734272, 68583572, 72661764, 76982457, 81560072,
    86409886, 91548086, 96991818, 102759252, 108869635, 115343360, 122202033, 129468544,
    137167144, 145323527, 153964914, 163120144, 172819773, 183096171, 193983636, 205518503,
    217739269, 230686720, 244404066, 258937088, 274334289, 290647054, 307929828, 326240288,
    345639545, 366192342, 387967272, 411037006, 435478539, 461373440, 488808132, 517874176,
    548668578, 581294109, 615859655, 652480576, 691279090, 732384684, 775934544, 822074013,
];

/// 256-sample full-cycle sine wave LUT (`-32767..=32767`).
pub const SINE_LUT: [i16; 256] = [
    0, 804, 1608, 2410, 3212, 4011, 4808, 5602, 6393, 7179, 7962, 8739, 9512, 10278, 11039, 11793,
    12539, 13279, 14010, 14732, 15446, 16151, 16846, 17530, 18204, 18868, 19519, 20159, 20787, 21403, 22005, 22594,
    23170, 23731, 24279, 24811, 25329, 25832, 26319, 26790, 27245, 27683, 28105, 28510, 28898, 29268, 29621, 29956,
    30273, 30571, 30852, 31113, 31356, 31580, 31785, 31971, 32137, 32285, 32412, 32521, 32609, 32678, 32728, 32757,
    32767, 32757, 32728, 32678, 32609, 32521, 32412, 32285, 32137, 31971, 31785, 31580, 31356, 31113, 30852, 30571,
    30273, 29956, 29621, 29268, 28898, 28510, 28105, 27683, 27245, 26790, 26319, 25832, 25329, 24811, 24279, 23731,
    23170, 22594, 22005, 21403, 20787, 20159, 19519, 18868, 18204, 17530, 16846, 16151, 15446, 14732, 14010, 13279,
    12539, 11793, 11039, 10278, 9512, 8739, 7962, 7179, 6393, 5602, 4808, 4011, 3212, 2410, 1608, 804,
    0, -804, -1608, -2410, -3212, -4011, -4808, -5602, -6393, -7179, -7962, -8739, -9512, -10278, -11039, -11793,
    -12539, -13279, -14010, -14732, -15446, -16151, -16846, -17530, -18204, -18868, -19519, -20159, -20787, -21403, -22005, -22594,
    -23170, -23731, -24279, -24811, -25329, -25832, -26319, -26790, -27245, -27683, -28105, -28510, -28898, -29268, -29621, -29956,
    -30273, -30571, -30852, -31113, -31356, -31580, -31785, -31971, -32137, -32285, -32412, -32521, -32609, -32678, -32728, -32757,
    -32767, -32757, -32728, -32678, -32609, -32521, -32412, -32285, -32137, -31971, -31785, -31580, -31356, -31113, -30852, -30571,
    -30273, -29956, -29621, -29268, -28898, -28510, -28105, -27683, -27245, -26790, -26319, -25832, -25329, -24811, -24279, -23731,
    -23170, -22594, -22005, -21403, -20787, -20159, -19519, -18868, -18204, -17530, -16846, -16151, -15446, -14732, -14010, -13279,
    -12539, -11793, -11039, -10278, -9512, -8739, -7962, -7179, -6393, -5602, -4808, -4011, -3212, -2410, 1608 * -1, -804,
];

/// Rounded integer frequency in Hz for UI display (e.g. MIDI 69 -> `440`).
#[inline]
pub const fn midi_to_hz_rounded(midi: u8) -> u32 {
    let q16 = MIDI_HZ_Q16[(midi & 0x7F) as usize];
    (q16 + 32_768) >> 16
}

/// 32-bit phase increment per sample at `SAMPLE_RATE`.
#[inline]
const fn phase_inc_for_midi(midi: u8) -> u32 {
    let q16 = MIDI_HZ_Q16[(midi & 0x7F) as usize] as u64;
    ((q16 << 16) / (SAMPLE_RATE as u64)) as u32
}

/// Linearly interpolated sine lookup from 32-bit phase accumulator (`-32767..=32767`).
#[inline]
fn sine_interp(phase: u32) -> i32 {
    let idx = (phase >> 24) as usize;
    let frac = ((phase >> 16) & 0xFF) as i32;
    let s0 = SINE_LUT[idx] as i32;
    let s1 = SINE_LUT[(idx + 1) & 0xFF] as i32;
    s0 + (((s1 - s0) * frac) >> 8)
}

/// Mix one warm electric-piano voice into `mix` starting at `start_sample`.
/// `gain_q10` is `0..=1024`; `bright_tine` adds extra 2nd/3rd harmonic bell sheen for melody.
fn mix_epiano_voice(
    mix: &mut [i32],
    start_sample: usize,
    hold_samples: usize,
    midi: u8,
    gain_q10: i32,
    bright_tine: bool,
) {
    if start_sample >= mix.len() || hold_samples == 0 {
        return;
    }
    let release_samples = ((SAMPLE_RATE as usize) * 55) / 1000; // 55 ms smooth tail
    let total_samples = hold_samples.saturating_add(release_samples);
    let end = start_sample.saturating_add(total_samples).min(mix.len());
    let attack_samples = ((SAMPLE_RATE as usize) * 6) / 1000; // 6 ms crisp hammer attack

    let inc = phase_inc_for_midi(midi);
    let mut phase = 0u32;

    for i in 0..(end - start_sample) {
        let env_q10: i32 = if i < attack_samples {
            ((i as i64 * 1024) / (attack_samples.max(1) as i64)) as i32
        } else if i < hold_samples {
            // Smooth natural electric-piano decay across note body (`1024 -> 540`)
            let prog = (i - attack_samples) as i64;
            let span = (hold_samples.saturating_sub(attack_samples)).max(1) as i64;
            let drop = (prog * 484) / span;
            (1024 - drop as i32).max(460)
        } else {
            let rel_i = (i - hold_samples) as i64;
            let rem = (release_samples as i64 - rel_i).max(0);
            ((rem * 540) / (release_samples.max(1) as i64)) as i32
        };

        let h1 = sine_interp(phase);
        let h2 = sine_interp(phase.wrapping_mul(2));
        let h3 = sine_interp(phase.wrapping_mul(3));

        // Tine harmonic brightness fades out quickly after hammer strike
        let tine_fade: i32 = if i < (SAMPLE_RATE as usize / 6) {
            let rem = (SAMPLE_RATE as usize / 6) - i;
            ((rem as i64 * 256) / (SAMPLE_RATE as usize / 6) as i64) as i32
        } else {
            0
        };

        let wave = if bright_tine {
            let w1 = (h1 * 64) / 100;
            let w2 = (h2 * (18 + (tine_fade * 12) / 256)) / 100;
            let w3 = (h3 * (4 + (tine_fade * 14) / 256)) / 100;
            w1 + w2 + w3
        } else {
            // Softer warm pad voicing for harmony chords
            let w1 = (h1 * 78) / 100;
            let w2 = (h2 * 18) / 100;
            let w3 = (h3 * 4) / 100;
            w1 + w2 + w3
        };

        let sample = (((wave as i64) * (env_q10 as i64)) >> 10) * (gain_q10 as i64) >> 10;
        mix[start_sample + i] = mix[start_sample + i].saturating_add(sample as i32);
        phase = phase.wrapping_add(inc);
    }
}

/// Normalize & soft-limit `i32` accumulator buffer into clean `i16` PCM (`peak <= 28_000`).
fn finalize_pcm(mix: &[i32]) -> Vec<i16> {
    let mut peak = 0i32;
    for &v in mix {
        let a = v.saturating_abs();
        if a > peak {
            peak = a;
        }
    }
    let mut out = Vec::with_capacity(mix.len());
    if peak == 0 {
        out.resize(mix.len(), 0);
        return out;
    }
    // Scale only if clipping or very quiet; target comfortable 26_500 peak headroom
    let target = 26_500i64;
    let scale_q12 = if peak > 28_000 || peak < 14_000 {
        ((target << 12) / (peak as i64)).clamp(512, 16_384)
    } else {
        4096
    };
    for &v in mix {
        let s = ((v as i64) * scale_q12) >> 12;
        out.push(s.clamp(-32_767, 32_767) as i16);
    }
    out
}

/// Synthesize the complete 4-bar score (harmony chords + expressive melody) to 16-bit mono PCM.
pub fn render_score_pcm(doc: &ScoreDoc) -> Vec<i16> {
    let bpm = doc.bpm.clamp(MIN_BPM, MAX_BPM) as usize;
    let beat_samples = ((SAMPLE_RATE as usize) * 60) / bpm;
    let tail = (SAMPLE_RATE as usize) / 4; // 250 ms gentle reverb-like decay tail
    let total_len = NUM_STEPS * beat_samples + tail;
    let mut mix = vec![0i32; total_len];

    // 1. Warm sustained bar chords in octave 3
    let bar_samples = BEATS_PER_BAR * beat_samples;
    for b in 0..NUM_BARS {
        let voicing = doc.chords[b].midi_voicing_bass();
        let gain_per_voice = if voicing.len() >= 4 { 150 } else { 185 };
        for (vi, &p) in voicing.iter().enumerate() {
            // Subtle 6 ms piano roll spread across chord tones
            let strum_off = vi * ((SAMPLE_RATE as usize) * 6 / 1000);
            mix_epiano_voice(
                &mut mix,
                b * bar_samples + strum_off,
                bar_samples.saturating_sub(strum_off + 200),
                p,
                gain_per_voice,
                false,
            );
        }
    }

    // 2. Expressive electric-piano melody notes
    for (i, ev) in doc.steps.iter().enumerate() {
        let Some(midi) = ev.pitch else {
            continue;
        };
        let hold = match ev.duration {
            crate::model::NoteDuration::Half => beat_samples * 2 - 120,
            crate::model::NoteDuration::Quarter => (beat_samples * 92) / 100,
            crate::model::NoteDuration::Eighth => (beat_samples * 52) / 100,
        };
        mix_epiano_voice(&mut mix, i * beat_samples, hold.max(200), midi, 540, true);
    }

    finalize_pcm(&mix)
}

/// Render a fast single-note (and optional gentle chord) electric-piano audition clip (~280 ms).
pub fn render_note_preview(midi: u8, chord: Option<ChordSpec>) -> Vec<i16> {
    let hold = ((SAMPLE_RATE as usize) * 230) / 1000;
    let total = ((SAMPLE_RATE as usize) * 300) / 1000;
    let mut mix = vec![0i32; total];
    if let Some(ch) = chord {
        for &cp in &ch.midi_voicing_bass() {
            mix_epiano_voice(&mut mix, 0, hold, cp, 120, false);
        }
    }
    mix_epiano_voice(&mut mix, 0, hold, midi, 620, true);
    finalize_pcm(&mix)
}
