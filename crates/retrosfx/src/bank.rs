//! RetroSFX — 6-patch preloaded game SFX bank, 8 deterministic procedural SFX generators,
//! 24-level Undo/Redo history, and studio-io WAV / `.sfx.json` document controller.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::export::{
    encode_patch_wav, parse_bank_json, serialize_bank_json, wav_path_for_patch,
};
use crate::model::{
    FocusField, GeneratorKind, ParamId, SfxPatch, SynthParams, Waveform, DEFAULT_BANK_PATH,
    MAX_PATCHES, MAX_UNDO, SAMPLE_RATE,
};
use crate::synth::{format_db_tenths, synthesize_pcm, WaveformAnalysis};

pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

/// Pure-integer deterministic XorShift32 PRNG.
#[derive(Debug, Clone, Copy)]
pub struct Rng32 {
    state: u32,
}

impl Rng32 {
    pub const fn new(seed: u32) -> Self {
        Self {
            state: if seed == 0 { 0x6D2B_79F5 } else { seed },
        }
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        if x == 0 {
            x = 0x9E37_79B9;
        }
        self.state = x;
        x
    }

    /// Inclusive integer range `[lo, hi]`.
    pub fn range_i32(&mut self, lo: i32, hi: i32) -> i32 {
        if hi <= lo {
            return lo;
        }
        let span = (hi - lo) as u32 + 1;
        lo + (self.next_u32() % span) as i32
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        let idx = (self.next_u32() as usize) % items.len();
        items[idx]
    }
}

/// Build the preloaded 6-patch retro game SFX bank (`Plasma Laser` is index 1).
pub fn default_sfx_bank() -> Vec<SfxPatch> {
    vec![
        // 0: Coin Sparkle
        SfxPatch::new(
            "Coin Sparkle",
            "Coin",
            SynthParams {
                waveform: Waveform::Square,
                attack_ms: 0,
                sustain_ms: 80,
                punch_pct: 45,
                decay_ms: 240,
                base_freq_hz: 980,
                freq_slide: 10,
                vibrato_depth: 0,
                arp_step: 7,
                duty_pct: 50,
                lp_cutoff_pct: 100,
                bitcrush_bits: 16,
                gain_pct: 82,
                seed: 0xC01A_1001,
            },
        ),
        // 1: Plasma Laser (ACTIVE ON STARTUP)
        SfxPatch::new(
            "Plasma Laser",
            "Laser",
            SynthParams {
                waveform: Waveform::Sawtooth,
                attack_ms: 10,
                sustain_ms: 100,
                punch_pct: 60,
                decay_ms: 260,
                base_freq_hz: 1320,
                freq_slide: -72,
                vibrato_depth: 20,
                arp_step: -5,
                duty_pct: 45,
                lp_cutoff_pct: 88,
                bitcrush_bits: 16,
                gain_pct: 88,
                seed: 0xA4F2_3319,
            },
        ),
        // 2: Boss Explosion
        SfxPatch::new(
            "Boss Explosion",
            "Expl",
            SynthParams {
                waveform: Waveform::Noise,
                attack_ms: 0,
                sustain_ms: 280,
                punch_pct: 85,
                decay_ms: 680,
                base_freq_hz: 260,
                freq_slide: -55,
                vibrato_depth: 15,
                arp_step: -12,
                duty_pct: 50,
                lp_cutoff_pct: 48,
                bitcrush_bits: 8,
                gain_pct: 92,
                seed: 0xE710_550A,
            },
        ),
        // 3: Hero Jump
        SfxPatch::new(
            "Hero Jump",
            "Jump",
            SynthParams {
                waveform: Waveform::Square,
                attack_ms: 0,
                sustain_ms: 100,
                punch_pct: 30,
                decay_ms: 180,
                base_freq_hz: 320,
                freq_slide: 58,
                vibrato_depth: 0,
                arp_step: 4,
                duty_pct: 35,
                lp_cutoff_pct: 95,
                bitcrush_bits: 16,
                gain_pct: 82,
                seed: 0x1049_8821,
            },
        ),
        // 4: Level Up
        SfxPatch::new(
            "Level Up",
            "PwrUp",
            SynthParams {
                waveform: Waveform::Square,
                attack_ms: 10,
                sustain_ms: 180,
                punch_pct: 40,
                decay_ms: 360,
                base_freq_hz: 520,
                freq_slide: 28,
                vibrato_depth: 25,
                arp_step: 7,
                duty_pct: 50,
                lp_cutoff_pct: 95,
                bitcrush_bits: 16,
                gain_pct: 85,
                seed: 0x7E01_4200,
            },
        ),
        // 5: Shield Hit
        SfxPatch::new(
            "Shield Hit",
            "Hit",
            SynthParams {
                waveform: Waveform::Noise,
                attack_ms: 0,
                sustain_ms: 60,
                punch_pct: 90,
                decay_ms: 180,
                base_freq_hz: 640,
                freq_slide: -65,
                vibrato_depth: 10,
                arp_step: -7,
                duty_pct: 50,
                lp_cutoff_pct: 65,
                bitcrush_bits: 8,
                gain_pct: 90,
                seed: 0x51ED_9914,
            },
        ),
    ]
}

/// Deterministic procedural SFX patch generator for all 8 Bfxr-style kinds.
pub fn generate_procedural_params(
    kind: GeneratorKind,
    current: &SynthParams,
    seed: u32,
) -> SynthParams {
    let mut rng = Rng32::new(seed);
    let patch_seed = rng.next_u32().max(1);

    let raw = match kind {
        GeneratorKind::PickupCoin => SynthParams {
            waveform: rng.pick(&[Waveform::Square, Waveform::Triangle, Waveform::Sine]),
            attack_ms: 0,
            sustain_ms: rng.range_i32(40, 120),
            punch_pct: rng.range_i32(30, 75),
            decay_ms: rng.range_i32(140, 320),
            base_freq_hz: rng.range_i32(720, 1480),
            freq_slide: rng.range_i32(0, 20),
            vibrato_depth: 0,
            arp_step: rng.pick(&[4, 5, 7, 9, 12]),
            duty_pct: rng.range_i32(35, 65),
            lp_cutoff_pct: rng.range_i32(85, 100),
            bitcrush_bits: 16,
            gain_pct: 85,
            seed: patch_seed,
        },
        GeneratorKind::LaserShoot => SynthParams {
            waveform: rng.pick(&[Waveform::Sawtooth, Waveform::Square, Waveform::Sine]),
            attack_ms: rng.pick(&[0, 10]),
            sustain_ms: rng.range_i32(60, 160),
            punch_pct: rng.range_i32(35, 75),
            decay_ms: rng.range_i32(160, 340),
            base_freq_hz: rng.range_i32(820, 1920),
            freq_slide: rng.range_i32(-90, -35),
            vibrato_depth: rng.range_i32(0, 25),
            arp_step: rng.pick(&[-7, -5, -3, 0]),
            duty_pct: rng.range_i32(20, 65),
            lp_cutoff_pct: rng.range_i32(70, 100),
            bitcrush_bits: rng.pick(&[16, 16, 8]),
            gain_pct: 88,
            seed: patch_seed,
        },
        GeneratorKind::Explosion => SynthParams {
            waveform: Waveform::Noise,
            attack_ms: rng.pick(&[0, 10, 20]),
            sustain_ms: rng.range_i32(180, 420),
            punch_pct: rng.range_i32(60, 95),
            decay_ms: rng.range_i32(420, 960),
            base_freq_hz: rng.range_i32(140, 460),
            freq_slide: rng.range_i32(-75, -20),
            vibrato_depth: rng.range_i32(0, 30),
            arp_step: rng.pick(&[-12, -7, 0]),
            duty_pct: 50,
            lp_cutoff_pct: rng.range_i32(30, 75),
            bitcrush_bits: rng.pick(&[16, 8, 4]),
            gain_pct: 92,
            seed: patch_seed,
        },
        GeneratorKind::PowerUp => SynthParams {
            waveform: rng.pick(&[Waveform::Square, Waveform::Sawtooth, Waveform::Triangle]),
            attack_ms: rng.pick(&[0, 10, 20]),
            sustain_ms: rng.range_i32(140, 280),
            punch_pct: rng.range_i32(25, 65),
            decay_ms: rng.range_i32(240, 520),
            base_freq_hz: rng.range_i32(300, 720),
            freq_slide: rng.range_i32(20, 65),
            vibrato_depth: rng.range_i32(15, 50),
            arp_step: rng.pick(&[5, 7, 12]),
            duty_pct: rng.range_i32(30, 65),
            lp_cutoff_pct: rng.range_i32(80, 100),
            bitcrush_bits: 16,
            gain_pct: 85,
            seed: patch_seed,
        },
        GeneratorKind::HitHurt => SynthParams {
            waveform: rng.pick(&[Waveform::Noise, Waveform::Sawtooth, Waveform::Square]),
            attack_ms: 0,
            sustain_ms: rng.range_i32(40, 100),
            punch_pct: rng.range_i32(65, 100),
            decay_ms: rng.range_i32(100, 240),
            base_freq_hz: rng.range_i32(280, 840),
            freq_slide: rng.range_i32(-95, -40),
            vibrato_depth: rng.range_i32(0, 20),
            arp_step: rng.pick(&[-12, -5, 0]),
            duty_pct: rng.range_i32(25, 60),
            lp_cutoff_pct: rng.range_i32(45, 85),
            bitcrush_bits: rng.pick(&[16, 8, 8]),
            gain_pct: 90,
            seed: patch_seed,
        },
        GeneratorKind::Jump => SynthParams {
            waveform: Waveform::Square,
            attack_ms: 0,
            sustain_ms: rng.range_i32(60, 160),
            punch_pct: rng.range_i32(15, 50),
            decay_ms: rng.range_i32(120, 280),
            base_freq_hz: rng.range_i32(200, 480),
            freq_slide: rng.range_i32(35, 80),
            vibrato_depth: 0,
            arp_step: rng.pick(&[0, 3, 5]),
            duty_pct: rng.range_i32(25, 55),
            lp_cutoff_pct: rng.range_i32(80, 100),
            bitcrush_bits: 16,
            gain_pct: 82,
            seed: patch_seed,
        },
        GeneratorKind::BlipSelect => SynthParams {
            waveform: rng.pick(&[Waveform::Square, Waveform::Triangle, Waveform::Sine]),
            attack_ms: 0,
            sustain_ms: rng.range_i32(30, 80),
            punch_pct: rng.range_i32(10, 40),
            decay_ms: rng.range_i32(40, 110),
            base_freq_hz: rng.range_i32(520, 1500),
            freq_slide: rng.range_i32(-10, 15),
            vibrato_depth: 0,
            arp_step: rng.pick(&[0, 0, 5]),
            duty_pct: rng.range_i32(40, 60),
            lp_cutoff_pct: 100,
            bitcrush_bits: 16,
            gain_pct: 80,
            seed: patch_seed,
        },
        GeneratorKind::Mutate => {
            let mut m = *current;
            m.attack_ms += rng.range_i32(-20, 20);
            m.sustain_ms += rng.range_i32(-60, 60);
            m.punch_pct += rng.range_i32(-20, 20);
            m.decay_ms += rng.range_i32(-80, 80);
            m.base_freq_hz += rng.range_i32(-180, 180);
            m.freq_slide += rng.range_i32(-25, 25);
            m.vibrato_depth += rng.range_i32(-15, 15);
            m.arp_step += rng.range_i32(-3, 3);
            m.duty_pct += rng.range_i32(-15, 15);
            m.lp_cutoff_pct += rng.range_i32(-15, 15);
            m.seed = patch_seed;
            // Ensure mutation always changes at least base frequency if random deltas cancelled out
            if m.base_freq_hz == current.base_freq_hz && m.freq_slide == current.freq_slide {
                m.base_freq_hz = (m.base_freq_hz + 60).min(2400);
            }
            m
        }
    };

    raw.clamped()
}

#[derive(Debug, Clone)]
struct BankSnapshot {
    patches: Vec<SfxPatch>,
    selected: usize,
}

/// Complete RetroSFX document state (heap-friendly, zero floats, host-testable).
pub struct RetroSfxDoc {
    pub patches: Vec<SfxPatch>,
    pub selected: usize,
    pub pcm: Vec<i16>,
    pub analysis: WaveformAnalysis,
    pub prng_seed: u32,
    pub bank_path: String,
    pub focus: FocusField,
    pub status: String,
    pub dirty: bool,
    pub audition_count: u32,
    pub bank_scroll: usize,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<BankSnapshot>,
    redo_stack: Vec<BankSnapshot>,
}

impl RetroSfxDoc {
    pub fn new() -> Self {
        let patches = default_sfx_bank();
        // Open with "Plasma Laser" (index 1) active and synthesized!
        let selected = 1usize;
        let pcm = synthesize_pcm(&patches[selected].params);
        let analysis = WaveformAnalysis::analyze(&pcm);
        let db = format_db_tenths(analysis.peak_db_tenths);
        let status = format!(
            "Ready: {} ({} ms, Peak {}, {} Hz 16-bit)",
            patches[selected].name, analysis.duration_ms, db, SAMPLE_RATE
        );
        let mut sem_log = SemanticLogger::new("retrosfx");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "retrosfx",
            &format!(
                "patches={} active={} {}ms",
                patches.len(),
                patches[selected].name,
                analysis.duration_ms
            ),
        );
        Self {
            patches,
            selected,
            pcm,
            analysis,
            prng_seed: 0x5EED_CAFE,
            bank_path: String::from(DEFAULT_BANK_PATH),
            focus: FocusField::None,
            status,
            dirty: false,
            audition_count: 0,
            bank_scroll: 0,
            sem_log,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn active_patch(&self) -> &SfxPatch {
        &self.patches[self.selected]
    }

    pub fn active_patch_mut(&mut self) -> &mut SfxPatch {
        &mut self.patches[self.selected]
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(BankSnapshot {
            patches: self.patches.clone(),
            selected: self.selected,
        });
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(BankSnapshot {
            patches: self.patches.clone(),
            selected: self.selected,
        });
        self.patches = snap.patches;
        self.selected = snap.selected.min(self.patches.len().saturating_sub(1));
        self.ensure_selected_visible();
        self.resynth();
        self.dirty = true;
        self.status = format!("Undo -> {}", self.patches[self.selected].name);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo_stack.pop() else {
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(BankSnapshot {
            patches: self.patches.clone(),
            selected: self.selected,
        });
        self.patches = snap.patches;
        self.selected = snap.selected.min(self.patches.len().saturating_sub(1));
        self.ensure_selected_visible();
        self.resynth();
        self.dirty = true;
        self.status = format!("Redo -> {}", self.patches[self.selected].name);
        true
    }

    pub fn resynth(&mut self) {
        self.patches[self.selected].params = self.patches[self.selected].params.clamped();
        self.pcm = synthesize_pcm(&self.patches[self.selected].params);
        self.analysis = WaveformAnalysis::analyze(&self.pcm);
    }

    pub fn audition(&mut self) {
        self.resynth();
        self.audition_count = self.audition_count.saturating_add(1);
        let db = format_db_tenths(self.analysis.peak_db_tenths);
        self.status = format!(
            "Audition #{}: {} ({} ms, {} samples, {})",
            self.audition_count,
            self.patches[self.selected].name,
            self.analysis.duration_ms,
            self.analysis.sample_count,
            db
        );
    }

    pub fn ensure_selected_visible(&mut self) {
        const VIS: usize = 8;
        if self.selected < self.bank_scroll {
            self.bank_scroll = self.selected;
        } else if self.selected >= self.bank_scroll + VIS {
            self.bank_scroll = self.selected + 1 - VIS;
        }
        let max_scroll = self.patches.len().saturating_sub(VIS);
        if self.bank_scroll > max_scroll {
            self.bank_scroll = max_scroll;
        }
    }

    pub fn scroll_bank(&mut self, arg: &str) -> bool {
        const VIS: usize = 8;
        let s = arg.trim();
        if s.is_empty() {
            return false;
        }
        let max_s = self.patches.len().saturating_sub(VIS);
        let next = if s.eq_ignore_ascii_case("up") {
            self.bank_scroll.saturating_sub(1)
        } else if s.eq_ignore_ascii_case("down") {
            (self.bank_scroll + 1).min(max_s)
        } else if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("pgup") {
            self.bank_scroll.saturating_sub(VIS)
        } else if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("pgdn") {
            (self.bank_scroll + VIS).min(max_s)
        } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
            0
        } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
            max_s
        } else if let Some(rest) = s.strip_prefix('+') {
            let Ok(d) = rest.parse::<usize>() else {
                return false;
            };
            self.bank_scroll.saturating_add(d).min(max_s)
        } else if let Some(rest) = s.strip_prefix('-') {
            let Ok(d) = rest.parse::<usize>() else {
                return false;
            };
            self.bank_scroll.saturating_sub(d)
        } else if let Some(rest) = s.strip_prefix('=') {
            let Ok(v) = rest.trim().parse::<usize>() else {
                return false;
            };
            v.min(max_s)
        } else if let Ok(v) = s.parse::<usize>() {
            v.min(max_s)
        } else {
            return false;
        };
        self.bank_scroll = next;
        true
    }

    pub fn select_patch(&mut self, idx: usize) -> bool {
        if idx >= self.patches.len() {
            return false;
        }
        self.selected = idx;
        self.ensure_selected_visible();
        self.resynth();
        let db = format_db_tenths(self.analysis.peak_db_tenths);
        self.status = format!(
            "Selected [{}]: {} ({} ms, {})",
            idx + 1,
            self.patches[idx].name,
            self.analysis.duration_ms,
            db
        );
        true
    }

    pub fn new_patch(&mut self) -> bool {
        if self.patches.len() >= MAX_PATCHES {
            self.status = format!("Bank full (max {MAX_PATCHES} patches)");
            self.sem_log.log_error(
                now_ms(),
                NID_APP_CTL,
                "patch.new",
                "SFX Bank",
                "bank full",
            );
            return false;
        }
        self.push_undo();
        let num = self.patches.len() + 1;
        let next_seed = self.next_seed();
        let p = generate_procedural_params(
            GeneratorKind::BlipSelect,
            &self.patches[self.selected].params,
            next_seed,
        );
        self.patches
            .push(SfxPatch::new(&format!("Custom SFX {num}"), "New", p));
        self.selected = self.patches.len() - 1;
        self.ensure_selected_visible();
        self.resynth();
        self.dirty = true;
        self.status = format!("Created patch: {}", self.patches[self.selected].name);
        true
    }

    pub fn duplicate_patch(&mut self) -> bool {
        if self.patches.len() >= MAX_PATCHES {
            self.status = format!("Bank full (max {MAX_PATCHES} patches)");
            self.sem_log.log_error(
                now_ms(),
                NID_APP_CTL,
                "patch.dup",
                "SFX Bank",
                "bank full",
            );
            return false;
        }
        self.push_undo();
        let mut clone = self.patches[self.selected].clone();
        if clone.name.len() <= 20 {
            clone.name.push_str(" Copy");
        }
        let insert_idx = self.selected + 1;
        self.patches.insert(insert_idx, clone);
        self.selected = insert_idx;
        self.ensure_selected_visible();
        self.resynth();
        self.dirty = true;
        self.status = format!("Duplicated: {}", self.patches[self.selected].name);
        true
    }

    pub fn delete_patch(&mut self) -> bool {
        if self.patches.len() <= 1 {
            self.status = String::from("Cannot delete the last remaining patch");
            self.sem_log.log_error(
                now_ms(),
                NID_APP_CTL,
                "patch.del",
                "SFX Bank",
                "cannot delete last patch",
            );
            return false;
        }
        self.push_undo();
        let removed = self.patches.remove(self.selected);
        if self.selected >= self.patches.len() {
            self.selected = self.patches.len() - 1;
        }
        self.ensure_selected_visible();
        self.resynth();
        self.dirty = true;
        self.status = format!("Deleted '{}'", removed.name);
        true
    }

    pub fn reset_bank(&mut self) {
        self.push_undo();
        self.patches = default_sfx_bank();
        self.selected = 1; // Plasma Laser
        self.bank_scroll = 0;
        self.resynth();
        self.dirty = false;
        self.status = String::from("Reset to default 6-patch Game SFX Bank (Plasma Laser)");
    }

    fn next_seed(&mut self) -> u32 {
        let mut r = Rng32::new(self.prng_seed);
        let s = r.next_u32();
        self.prng_seed = r.next_u32();
        s
    }

    pub fn apply_generator(&mut self, kind: GeneratorKind) {
        self.push_undo();
        let seed = self.next_seed();
        let cur = self.patches[self.selected].params;
        let next_params = generate_procedural_params(kind, &cur, seed);
        self.patches[self.selected].params = next_params;
        if kind != GeneratorKind::Mutate {
            self.patches[self.selected].tag = String::from(kind.tag());
        }
        self.resynth();
        self.dirty = true;
        self.audition_count = self.audition_count.saturating_add(1);
        let db = format_db_tenths(self.analysis.peak_db_tenths);
        self.status = format!(
            "Generated {} ({}, {} ms, {})",
            kind.label(),
            next_params.waveform.short_label(),
            self.analysis.duration_ms,
            db
        );
    }

    pub fn set_waveform(&mut self, wf: Waveform) -> bool {
        if self.patches[self.selected].params.waveform == wf {
            return false;
        }
        self.push_undo();
        self.patches[self.selected].params.waveform = wf;
        self.resynth();
        self.dirty = true;
        self.status = format!("Waveform -> {}", wf.label());
        true
    }

    pub fn set_param(&mut self, param: ParamId, val: i32, record_undo: bool) -> bool {
        let clamped = param.clamp(val);
        let prev = param.get(&self.patches[self.selected].params);
        if prev == clamped {
            return false;
        }
        if record_undo {
            self.push_undo();
        }
        param.set(&mut self.patches[self.selected].params, clamped);
        self.resynth();
        self.dirty = true;
        let fmt = param.format_value(&self.patches[self.selected].params);
        self.status = format!("{} = {}", param.label(), fmt);
        true
    }

    pub fn step_param(&mut self, param: ParamId, dir: i32) -> bool {
        let cur = param.get(&self.patches[self.selected].params);
        let next = param.step_value(cur, dir);
        self.set_param(param, next, true)
    }

    pub fn set_active_name(&mut self, name: &str) {
        let clean: String = name
            .chars()
            .filter(|&c| (c as u32) >= 0x20 && c != '\x7F')
            .take(28)
            .collect();
        if !clean.trim().is_empty() {
            self.push_undo();
            self.patches[self.selected].name = clean;
            self.dirty = true;
            self.status = format!("Renamed patch -> {}", self.patches[self.selected].name);
        }
    }

    /// Export active patch as standard 16-bit mono 22,050 Hz `.wav` (`/home/sfx_<name>.wav`).
    pub fn export_active_wav<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        self.resynth();
        let path = wav_path_for_patch(&self.patches[self.selected].name);
        let bytes = encode_patch_wav(&self.pcm);
        let ts = now_ms();
        match fs.write_file(&path, &bytes) {
            Ok(()) => {
                self.status = format!("Exported WAV: {} ({} B)", path, bytes.len());
                self.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "wav.export",
                    &path,
                    &format!("{}B {}ms", bytes.len(), self.analysis.duration_ms),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log
                    .log_error(ts, NID_APP_CTL, "wav.export", &path, &e);
                Err(e)
            }
        }
    }

    /// Batch export every patch in the SFX bank to `/home/sfx_<name>.wav`.
    pub fn export_all_wavs<F: FsBackend>(&mut self, fs: &mut F) -> Result<Vec<String>, String> {
        let mut paths = Vec::with_capacity(self.patches.len());
        let mut total_bytes = 0usize;
        let ts = now_ms();
        for (idx, patch) in self.patches.iter().enumerate() {
            let pcm = synthesize_pcm(&patch.params);
            let wav = encode_patch_wav(&pcm);
            let mut path = wav_path_for_patch(&patch.name);
            if paths.iter().any(|p| p == &path) {
                let stem = crate::export::sanitize_filename_stem(&patch.name);
                path = format!("/home/sfx_{}_{}.wav", stem, idx + 1);
            }
            if let Err(e) = fs.write_file(&path, &wav) {
                self.sem_log
                    .log_error(ts, NID_APP_CTL, "wav.export_all", &path, &e);
                return Err(e);
            }
            total_bytes += wav.len();
            paths.push(path);
        }
        self.status = format!(
            "Batch exported {} WAVs to /home/ ({} KB)",
            paths.len(),
            total_bytes / 1024
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "wav.export_all",
            "/home/",
            &format!("{} files, {}B", paths.len(), total_bytes),
        );
        Ok(paths)
    }

    /// Save the entire patch bank as Bfxr-compatible `.sfx.json`.
    pub fn save_bank_json<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let path = if self.bank_path.trim().is_empty() {
            String::from(DEFAULT_BANK_PATH)
        } else {
            self.bank_path.clone()
        };
        let json = serialize_bank_json(&self.patches, self.selected);
        let ts = now_ms();
        match fs.write_file(&path, json.as_bytes()) {
            Ok(()) => {
                self.dirty = false;
                self.status = format!("Saved {} patches -> {}", self.patches.len(), path);
                self.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "bank.save",
                    &path,
                    &format!("{} patches, {}B", self.patches.len(), json.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log
                    .log_error(ts, NID_APP_CTL, "bank.save", &path, &e);
                Err(e)
            }
        }
    }

    /// Load a `.sfx.json` patch bank from filesystem.
    pub fn load_bank_json<F: FsBackend>(&mut self, fs: &F) -> Result<usize, String> {
        let path = if self.bank_path.trim().is_empty() {
            String::from(DEFAULT_BANK_PATH)
        } else {
            self.bank_path.clone()
        };
        let ts = now_ms();
        let data = match fs.read_file(&path, 512 * 1024) {
            Ok(d) => d,
            Err(e) => {
                self.sem_log
                    .log_error(ts, NID_APP_CTL, "bank.load", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&data) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 file");
                self.sem_log
                    .log_error(ts, NID_APP_CTL, "bank.load", &path, &err);
                return Err(err);
            }
        };
        let (patches, sel) = match parse_bank_json(text) {
            Ok(parsed) => parsed,
            Err(e) => {
                self.sem_log
                    .log_error(ts, NID_APP_CTL, "bank.load", &path, &e);
                return Err(e);
            }
        };
        self.push_undo();
        let count = patches.len();
        self.patches = patches;
        self.selected = sel;
        self.bank_scroll = 0;
        self.ensure_selected_visible();
        self.resynth();
        self.dirty = false;
        self.status = format!("Loaded {} patches from {}", count, path);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "bank.load",
            &path,
            &format!("{count} patches"),
        );
        Ok(count)
    }
}
