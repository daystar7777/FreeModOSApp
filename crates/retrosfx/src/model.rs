//! RetroSFX — Pure-integer data model for synth waveforms, parameters,
//! procedural generators, and patch bank entries.

use alloc::{format, string::String};

pub const SAMPLE_RATE: u32 = 22_050;
pub const MAX_DURATION_MS: u32 = 3_000;
pub const MAX_SAMPLES: usize = 66_150; // 3.0 s @ 22,050 Hz
pub const MAX_PATCHES: usize = 24;
pub const MAX_UNDO: usize = 24;
pub const DEFAULT_BANK_PATH: &str = "/home/retrosfx_bank.sfx.json";

/// 5 core retro chiptune / SFX oscillator waveforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waveform {
    Square = 0,
    Sawtooth = 1,
    Triangle = 2,
    Sine = 3,
    Noise = 4,
}

impl Waveform {
    pub const ALL: [Self; 5] = [
        Self::Square,
        Self::Sawtooth,
        Self::Triangle,
        Self::Sine,
        Self::Noise,
    ];

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Square,
            1 => Self::Sawtooth,
            2 => Self::Triangle,
            3 => Self::Sine,
            _ => Self::Noise,
        }
    }

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Square => "Square/Pulse",
            Self::Sawtooth => "Sawtooth",
            Self::Triangle => "Triangle",
            Self::Sine => "Sine",
            Self::Noise => "Noise (LFSR)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Square => "Square",
            Self::Sawtooth => "Saw",
            Self::Triangle => "Tri",
            Self::Sine => "Sine",
            Self::Noise => "Noise",
        }
    }

    pub const fn tag(self) -> &'static str {
        match self {
            Self::Square => "SQR",
            Self::Sawtooth => "SAW",
            Self::Triangle => "TRI",
            Self::Sine => "SIN",
            Self::Noise => "NOI",
        }
    }

    pub const fn json_name(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::Sawtooth => "sawtooth",
            Self::Triangle => "triangle",
            Self::Sine => "sine",
            Self::Noise => "noise",
        }
    }

    pub fn from_json_name(s: &str) -> Option<Self> {
        match s {
            "square" | "pulse" | "Square/Pulse" => Some(Self::Square),
            "sawtooth" | "saw" | "Sawtooth" => Some(Self::Sawtooth),
            "triangle" | "tri" | "Triangle" => Some(Self::Triangle),
            "sine" | "sin" | "Sine" => Some(Self::Sine),
            "noise" | "lfsr" | "Noise (LFSR)" => Some(Self::Noise),
            _ => None,
        }
    }
}

/// 8 procedural Bfxr-style SFX generators + patch mutator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeneratorKind {
    PickupCoin = 0,
    LaserShoot = 1,
    Explosion = 2,
    PowerUp = 3,
    HitHurt = 4,
    Jump = 5,
    BlipSelect = 6,
    Mutate = 7,
}

impl GeneratorKind {
    pub const ALL: [Self; 8] = [
        Self::PickupCoin,
        Self::LaserShoot,
        Self::Explosion,
        Self::PowerUp,
        Self::HitHurt,
        Self::Jump,
        Self::BlipSelect,
        Self::Mutate,
    ];

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::PickupCoin,
            1 => Self::LaserShoot,
            2 => Self::Explosion,
            3 => Self::PowerUp,
            4 => Self::HitHurt,
            5 => Self::Jump,
            6 => Self::BlipSelect,
            _ => Self::Mutate,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PickupCoin => "Pickup/Coin",
            Self::LaserShoot => "Laser/Shoot",
            Self::Explosion => "Explosion",
            Self::PowerUp => "PowerUp",
            Self::HitHurt => "Hit/Hurt",
            Self::Jump => "Jump",
            Self::BlipSelect => "Blip/Select",
            Self::Mutate => "Mutate",
        }
    }

    pub const fn btn_label(self) -> &'static str {
        match self {
            Self::PickupCoin => "Pickup/Coin",
            Self::LaserShoot => "Laser/Shoot",
            Self::Explosion => "Explosion",
            Self::PowerUp => "PowerUp",
            Self::HitHurt => "Hit/Hurt",
            Self::Jump => "Jump",
            Self::BlipSelect => "Blip/Select",
            Self::Mutate => "Mutate",
        }
    }

    pub const fn tag(self) -> &'static str {
        match self {
            Self::PickupCoin => "Coin",
            Self::LaserShoot => "Laser",
            Self::Explosion => "Expl",
            Self::PowerUp => "PwrUp",
            Self::HitHurt => "Hit",
            Self::Jump => "Jump",
            Self::BlipSelect => "Blip",
            Self::Mutate => "Mut",
        }
    }
}

/// 12 integer synth parameters grouped across Envelope (0..4), Pitch (4..8), and Tone (8..12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamId {
    // Envelope (Group 0)
    AttackMs = 0,
    SustainMs = 1,
    PunchPct = 2,
    DecayMs = 3,
    // Pitch / Modulation (Group 1)
    BaseFreqHz = 4,
    FreqSlide = 5,
    VibratoDepth = 6,
    ArpStep = 7,
    // Tone / Output (Group 2)
    DutyPct = 8,
    LpCutoffPct = 9,
    BitcrushBits = 10,
    GainPct = 11,
}

impl ParamId {
    pub const ALL: [Self; 12] = [
        Self::AttackMs,
        Self::SustainMs,
        Self::PunchPct,
        Self::DecayMs,
        Self::BaseFreqHz,
        Self::FreqSlide,
        Self::VibratoDepth,
        Self::ArpStep,
        Self::DutyPct,
        Self::LpCutoffPct,
        Self::BitcrushBits,
        Self::GainPct,
    ];

    pub const fn from_index(idx: usize) -> Option<Self> {
        if idx < Self::ALL.len() {
            Some(Self::ALL[idx])
        } else {
            None
        }
    }

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn group(self) -> usize {
        (self as usize) / 4
    }

    pub const fn row_in_group(self) -> usize {
        (self as usize) % 4
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AttackMs => "Attack",
            Self::SustainMs => "Sustain",
            Self::PunchPct => "Punch",
            Self::DecayMs => "Decay",
            Self::BaseFreqHz => "Base Freq",
            Self::FreqSlide => "Freq Slide",
            Self::VibratoDepth => "Vibrato Depth",
            Self::ArpStep => "Arpeggio Step",
            Self::DutyPct => "Duty Cycle",
            Self::LpCutoffPct => "Low-Pass Cutoff",
            Self::BitcrushBits => "Bitcrush",
            Self::GainPct => "Gain",
        }
    }

    pub const fn min(self) -> i32 {
        match self {
            Self::AttackMs => 0,
            Self::SustainMs => 20,
            Self::PunchPct => 0,
            Self::DecayMs => 20,
            Self::BaseFreqHz => 80,
            Self::FreqSlide => -100,
            Self::VibratoDepth => 0,
            Self::ArpStep => -24,
            Self::DutyPct => 10,
            Self::LpCutoffPct => 10,
            Self::BitcrushBits => 4,
            Self::GainPct => 10,
        }
    }

    pub const fn max(self) -> i32 {
        match self {
            Self::AttackMs => 400,
            Self::SustainMs => 1200,
            Self::PunchPct => 100,
            Self::DecayMs => 1400,
            Self::BaseFreqHz => 2400,
            Self::FreqSlide => 100,
            Self::VibratoDepth => 100,
            Self::ArpStep => 24,
            Self::DutyPct => 90,
            Self::LpCutoffPct => 100,
            Self::BitcrushBits => 16,
            Self::GainPct => 100,
        }
    }

    pub const fn step(self) -> i32 {
        match self {
            Self::AttackMs => 10,
            Self::SustainMs => 20,
            Self::PunchPct => 5,
            Self::DecayMs => 20,
            Self::BaseFreqHz => 20,
            Self::FreqSlide => 5,
            Self::VibratoDepth => 5,
            Self::ArpStep => 1,
            Self::DutyPct => 5,
            Self::LpCutoffPct => 5,
            Self::BitcrushBits => 1, // Discrete levels: 16 <-> 8 <-> 4
            Self::GainPct => 5,
        }
    }

    pub fn get(self, p: &SynthParams) -> i32 {
        match self {
            Self::AttackMs => p.attack_ms,
            Self::SustainMs => p.sustain_ms,
            Self::PunchPct => p.punch_pct,
            Self::DecayMs => p.decay_ms,
            Self::BaseFreqHz => p.base_freq_hz,
            Self::FreqSlide => p.freq_slide,
            Self::VibratoDepth => p.vibrato_depth,
            Self::ArpStep => p.arp_step,
            Self::DutyPct => p.duty_pct,
            Self::LpCutoffPct => p.lp_cutoff_pct,
            Self::BitcrushBits => p.bitcrush_bits,
            Self::GainPct => p.gain_pct,
        }
    }

    pub fn set(self, p: &mut SynthParams, val: i32) {
        let clamped = self.clamp(val);
        match self {
            Self::AttackMs => p.attack_ms = clamped,
            Self::SustainMs => p.sustain_ms = clamped,
            Self::PunchPct => p.punch_pct = clamped,
            Self::DecayMs => p.decay_ms = clamped,
            Self::BaseFreqHz => p.base_freq_hz = clamped,
            Self::FreqSlide => p.freq_slide = clamped,
            Self::VibratoDepth => p.vibrato_depth = clamped,
            Self::ArpStep => p.arp_step = clamped,
            Self::DutyPct => p.duty_pct = clamped,
            Self::LpCutoffPct => p.lp_cutoff_pct = clamped,
            Self::BitcrushBits => p.bitcrush_bits = clamped,
            Self::GainPct => p.gain_pct = clamped,
        }
    }

    pub fn clamp(self, val: i32) -> i32 {
        if self == Self::BitcrushBits {
            normalize_bitcrush(val)
        } else {
            val.clamp(self.min(), self.max())
        }
    }

    pub fn step_value(self, cur: i32, dir: i32) -> i32 {
        if self == Self::BitcrushBits {
            // Ordered from clean (16-bit) -> crunch (8-bit) -> heavy (4-bit) or bits ascending (4 -> 8 -> 16)
            // Keep ascending numeric order so `-` lowers bit depth (more crush) and `+` raises it: 4 <-> 8 <-> 16.
            let idx = match normalize_bitcrush(cur) {
                4 => 0i32,
                8 => 1i32,
                _ => 2i32,
            };
            let next = (idx + dir).clamp(0, 2);
            match next {
                0 => 4,
                1 => 8,
                _ => 16,
            }
        } else {
            self.clamp(cur + dir * self.step())
        }
    }

    /// Returns slider fill ratio in `0..=1000` (pure integer permille).
    pub fn permille(self, p: &SynthParams) -> i32 {
        if self == Self::BitcrushBits {
            return match normalize_bitcrush(p.bitcrush_bits) {
                4 => 0,
                8 => 500,
                _ => 1000,
            };
        }
        let lo = self.min();
        let hi = self.max();
        let span = (hi - lo).max(1);
        let cur = self.get(p).clamp(lo, hi);
        ((cur - lo) * 1000) / span
    }

    /// Maps a slider ratio in `0..=1000` back to a quantized valid parameter value.
    pub fn from_permille(self, permille: i32) -> i32 {
        let pm = permille.clamp(0, 1000);
        if self == Self::BitcrushBits {
            return if pm < 334 {
                4
            } else if pm < 667 {
                8
            } else {
                16
            };
        }
        let lo = self.min();
        let hi = self.max();
        let raw = lo + ((hi - lo) * pm + 500) / 1000;
        let step = self.step().max(1);
        let snapped = lo + (((raw - lo) + step / 2) / step) * step;
        snapped.clamp(lo, hi)
    }

    pub fn format_value(self, p: &SynthParams) -> String {
        let v = self.get(p);
        match self {
            Self::AttackMs | Self::SustainMs | Self::DecayMs => format!("{v} ms"),
            Self::BaseFreqHz => format!("{v} Hz"),
            Self::FreqSlide => {
                if v > 0 {
                    format!("+{v}")
                } else {
                    format!("{v}")
                }
            }
            Self::ArpStep => {
                if v > 0 {
                    format!("+{v} st")
                } else {
                    format!("{v} st")
                }
            }
            Self::BitcrushBits => format!("{}-bit", normalize_bitcrush(v)),
            Self::PunchPct | Self::VibratoDepth | Self::DutyPct | Self::LpCutoffPct | Self::GainPct => {
                format!("{v}%")
            }
        }
    }
}

pub const fn normalize_bitcrush(bits: i32) -> i32 {
    if bits <= 5 {
        4
    } else if bits <= 11 {
        8
    } else {
        16
    }
}

/// Complete integer parameter set for a RetroSFX patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SynthParams {
    pub waveform: Waveform,
    pub attack_ms: i32,
    pub sustain_ms: i32,
    pub punch_pct: i32,
    pub decay_ms: i32,
    pub base_freq_hz: i32,
    pub freq_slide: i32,
    pub vibrato_depth: i32,
    pub arp_step: i32,
    pub duty_pct: i32,
    pub lp_cutoff_pct: i32,
    pub bitcrush_bits: i32,
    pub gain_pct: i32,
    pub seed: u32,
}

impl SynthParams {
    pub fn clamped(mut self) -> Self {
        self.attack_ms = ParamId::AttackMs.clamp(self.attack_ms);
        self.sustain_ms = ParamId::SustainMs.clamp(self.sustain_ms);
        self.punch_pct = ParamId::PunchPct.clamp(self.punch_pct);
        self.decay_ms = ParamId::DecayMs.clamp(self.decay_ms);
        self.base_freq_hz = ParamId::BaseFreqHz.clamp(self.base_freq_hz);
        self.freq_slide = ParamId::FreqSlide.clamp(self.freq_slide);
        self.vibrato_depth = ParamId::VibratoDepth.clamp(self.vibrato_depth);
        self.arp_step = ParamId::ArpStep.clamp(self.arp_step);
        self.duty_pct = ParamId::DutyPct.clamp(self.duty_pct);
        self.lp_cutoff_pct = ParamId::LpCutoffPct.clamp(self.lp_cutoff_pct);
        self.bitcrush_bits = normalize_bitcrush(self.bitcrush_bits);
        self.gain_pct = ParamId::GainPct.clamp(self.gain_pct);
        if self.seed == 0 {
            self.seed = 0x5A17_C0DE;
        }
        self
    }

    pub fn total_duration_ms(&self) -> u32 {
        let sum = self.attack_ms.max(0) + self.sustain_ms.max(0) + self.decay_ms.max(0);
        (sum as u32).clamp(20, MAX_DURATION_MS)
    }
}

/// Named patch stored in the SFX Bank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SfxPatch {
    pub name: String,
    pub tag: String,
    pub params: SynthParams,
}

impl SfxPatch {
    pub fn new(name: &str, tag: &str, params: SynthParams) -> Self {
        Self {
            name: String::from(name),
            tag: String::from(tag),
            params: params.clamped(),
        }
    }
}

/// Text input focus state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    PatchName,
    BankPath,
}
