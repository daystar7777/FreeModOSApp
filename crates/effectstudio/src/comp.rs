//! Motion graphics composition data model, keyframe interpolation & easing engine,
//! procedural layer renderers, blend modes, and 16-level Undo/Redo history.
//!
//! 100% pure-integer (`no_std + alloc`, zero float) and heap-backed for 64 KiB bare-metal stacks.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use gui_core::Font8x16;
use studio_io::RgbaImage;

use crate::vfx::{LayerVfx, VfxStack};

pub const DEFAULT_COMP_W: u32 = 240;
pub const DEFAULT_COMP_H: u32 = 135;
pub const DEFAULT_FRAMES: u16 = 48;
pub const MAX_LAYERS: usize = 12;
pub const MAX_UNDO: usize = 16;
pub const VALID_FPS: [u8; 3] = [8, 12, 24];

/// Quarter-wave sine table in Q12 (`4096 == 1.0`), 65 samples covering `[0, pi/2]` (`0..=64` brads).
/// Full circle = `256` binary units (`1024` with 4x linear interpolation).
const SIN_QUARTER_Q12: [i16; 65] = [
    0, 101, 201, 302, 402, 502, 601, 701, 799, 898, 995, 1092, 1189, 1285, 1380, 1474,
    1567, 1660, 1751, 1842, 1931, 2019, 2106, 2191, 2276, 2359, 2440, 2520, 2598, 2675, 2751, 2824,
    2896, 2967, 3035, 3102, 3166, 3229, 3290, 3349, 3406, 3461, 3513, 3564, 3612, 3659, 3703, 3745,
    3784, 3822, 3857, 3889, 3920, 3948, 3973, 3996, 4017, 4036, 4052, 4065, 4076, 4085, 4091, 4095,
    4096,
];

/// Fast pure-integer sine in Q12 (`-4096..=4096`) where `angle_1024 = 1024` equals `360°`.
#[inline]
pub fn sin_q12(angle_1024: i32) -> i32 {
    let a = angle_1024.rem_euclid(1024);
    let q = a >> 8; // quadrant 0..3
    let rem = a & 255; // 0..255 within quadrant
    let (idx_x4, sign) = match q {
        0 => (rem, 1),
        1 => (256 - rem, 1),
        2 => (rem, -1),
        _ => (256 - rem, -1),
    };
    let i0 = (idx_x4 >> 2) as usize;
    let frac = idx_x4 & 3;
    let v0 = SIN_QUARTER_Q12[i0] as i32;
    let v1 = SIN_QUARTER_Q12[(i0 + 1).min(64)] as i32;
    let val = v0 + (((v1 - v0) * frac) >> 2);
    val * sign
}

/// Fast pure-integer cosine in Q12 (`-4096..=4096`) where `angle_1024 = 1024` equals `360°`.
#[inline]
pub fn cos_q12(angle_1024: i32) -> i32 {
    sin_q12(angle_1024 + 256)
}

/// Convert integer degrees to `1024`-step circle units.
#[inline]
pub fn deg_to_1024(deg: i32) -> i32 {
    (deg * 1024) / 360
}

/// Integer square root (`floor(sqrt(n))`).
#[inline]
pub fn isqrt(n: u32) -> u32 {
    if n == 0 {
        return 0;
    }
    let mut x = 1u32 << ((32 - n.leading_zeros() + 1) / 2);
    loop {
        let y = (x + n / x) >> 1;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Keyframe interpolation easing curves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    Linear,
    EaseInOut,
    EaseOutBounce,
}

impl Easing {
    #[cfg(test)]
    pub const ALL: [Easing; 3] = [Easing::Linear, Easing::EaseInOut, Easing::EaseOutBounce];

    pub const fn label(self) -> &'static str {
        match self {
            Easing::Linear => "Linear",
            Easing::EaseInOut => "EaseInOut",
            Easing::EaseOutBounce => "EaseOutBounce",
        }
    }

    pub const fn key_name(self) -> &'static str {
        match self {
            Easing::Linear => "linear",
            Easing::EaseInOut => "ease_in_out",
            Easing::EaseOutBounce => "ease_out_bounce",
        }
    }

    pub fn from_key_name(s: &str) -> Option<Self> {
        match s {
            "linear" | "Linear" => Some(Easing::Linear),
            "ease_in_out" | "EaseInOut" => Some(Easing::EaseInOut),
            "ease_out_bounce" | "EaseOutBounce" => Some(Easing::EaseOutBounce),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Easing::Linear => Easing::EaseInOut,
            Easing::EaseInOut => Easing::EaseOutBounce,
            Easing::EaseOutBounce => Easing::Linear,
        }
    }

    /// Evaluate easing curve in Q12 (`t_q12` in `0..=4096` -> output in `0..=4096`).
    pub fn eval_q12(self, t_q12: i32) -> i32 {
        let t = t_q12.clamp(0, 4096) as i64;
        if t == 0 {
            return 0;
        }
        if t == 4096 {
            return 4096;
        }
        match self {
            Easing::Linear => t as i32,
            Easing::EaseInOut => {
                // Smoothstep Hermite S-curve: 3*t^2 - 2*t^3
                let res = (t * t * (3 * 4096 - 2 * t)) >> 24;
                res.clamp(0, 4096) as i32
            }
            Easing::EaseOutBounce => {
                // Robert Penner EaseOutBounce in exact integer math:
                // n1 = 7.5625 = 121 / 16, d1 = 2.75 = 11 / 4
                // Thresholds in Q12: 1/d1 = 1489, 2/d1 = 2979, 2.5/d1 = 3724
                let y = if t < 1489 {
                    (121 * t * t) / (16 * 4096)
                } else if t < 2979 {
                    let dt = t - 2234; // t - 1.5/d1
                    (121 * dt * dt) / (16 * 4096) + 3072
                } else if t < 3724 {
                    let dt = t - 3351; // t - 2.25/d1
                    (121 * dt * dt) / (16 * 4096) + 3840
                } else {
                    let dt = t - 3910; // t - 2.625/d1
                    (121 * dt * dt) / (16 * 4096) + 4032
                };
                y.clamp(0, 4096) as i32
            }
        }
    }
}

/// Layer compositing blend modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    Normal,
    Add,
    Screen,
    Multiply,
}

impl BlendMode {
    pub const fn label(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Add => "Add",
            BlendMode::Screen => "Screen",
            BlendMode::Multiply => "Multiply",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            BlendMode::Normal => "Nrm",
            BlendMode::Add => "Add",
            BlendMode::Screen => "Scr",
            BlendMode::Multiply => "Mul",
        }
    }

    pub const fn key_name(self) -> &'static str {
        match self {
            BlendMode::Normal => "normal",
            BlendMode::Add => "add",
            BlendMode::Screen => "screen",
            BlendMode::Multiply => "multiply",
        }
    }

    pub fn from_key_name(s: &str) -> Option<Self> {
        match s {
            "normal" | "Normal" => Some(BlendMode::Normal),
            "add" | "Add" => Some(BlendMode::Add),
            "screen" | "Screen" => Some(BlendMode::Screen),
            "multiply" | "Multiply" => Some(BlendMode::Multiply),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            BlendMode::Normal => BlendMode::Add,
            BlendMode::Add => BlendMode::Screen,
            BlendMode::Screen => BlendMode::Multiply,
            BlendMode::Multiply => BlendMode::Normal,
        }
    }
}

/// Procedural motion-graphics layer generator types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    NebulaBg,
    OrbitRing,
    TitleBanner,
    ParticleEmitter,
    Shape,
    GlowOrb,
}

impl LayerKind {
    pub const ADDABLE: [LayerKind; 5] = [
        LayerKind::Shape,
        LayerKind::OrbitRing,
        LayerKind::TitleBanner,
        LayerKind::ParticleEmitter,
        LayerKind::GlowOrb,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            LayerKind::NebulaBg => "Nebula BG",
            LayerKind::OrbitRing => "Glow Ring",
            LayerKind::TitleBanner => "Title Banner",
            LayerKind::ParticleEmitter => "Particles",
            LayerKind::Shape => "Vector Shape",
            LayerKind::GlowOrb => "Glow Orb",
        }
    }

    pub const fn add_short(self) -> &'static str {
        match self {
            LayerKind::NebulaBg => "+Nebula",
            LayerKind::OrbitRing => "+Ring",
            LayerKind::TitleBanner => "+Title",
            LayerKind::ParticleEmitter => "+Part",
            LayerKind::Shape => "+Shape",
            LayerKind::GlowOrb => "+Orb",
        }
    }

    pub const fn key_name(self) -> &'static str {
        match self {
            LayerKind::NebulaBg => "nebula",
            LayerKind::OrbitRing => "ring",
            LayerKind::TitleBanner => "title",
            LayerKind::ParticleEmitter => "particle",
            LayerKind::Shape => "shape",
            LayerKind::GlowOrb => "orb",
        }
    }

    pub fn from_key_name(s: &str) -> Option<Self> {
        match s {
            "nebula" => Some(LayerKind::NebulaBg),
            "ring" => Some(LayerKind::OrbitRing),
            "title" => Some(LayerKind::TitleBanner),
            "particle" => Some(LayerKind::ParticleEmitter),
            "shape" => Some(LayerKind::Shape),
            "orb" => Some(LayerKind::GlowOrb),
            _ => None,
        }
    }
}

/// Single keyframe storing all 5 animated transform/opacity channels + outgoing easing curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keyframe {
    pub frame: u16,
    pub pos_x: i16,    // -160..=160 px from comp center
    pub pos_y: i16,    // -120..=120 px from comp center
    pub scale: i16,    // 20..=250 %
    pub rotation: i16, // -720..=720 deg
    pub opacity: u8,   // 0..=100 %
    pub easing: Easing,
}

impl Keyframe {
    pub const fn new(
        frame: u16,
        pos_x: i16,
        pos_y: i16,
        scale: i16,
        rotation: i16,
        opacity: u8,
        easing: Easing,
    ) -> Self {
        Self {
            frame,
            pos_x,
            pos_y,
            scale,
            rotation,
            opacity,
            easing,
        }
    }
}

/// Evaluated transform state of a layer at a given playhead frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvaluatedTransform {
    pub pos_x: i16,
    pub pos_y: i16,
    pub scale: i16,
    pub rotation: i16,
    pub opacity: u8,
    pub easing: Easing,
}

/// A single motion-graphics layer inside a `Composition`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    pub id: u32,
    pub name: String,
    pub kind: LayerKind,
    pub blend_mode: BlendMode,
    pub muted: bool,
    pub solo: bool,
    pub color: u32,  // 0xFFRRGGBB
    pub accent: u32, // 0xFFRRGGBB
    pub text: String,
    pub vfx: LayerVfx,
    pub keyframes: Vec<Keyframe>,
}

impl Layer {
    /// Evaluate interpolated transform properties at `frame`.
    pub fn evaluate(&self, frame: u16) -> EvaluatedTransform {
        if self.keyframes.is_empty() {
            return EvaluatedTransform {
                pos_x: 0,
                pos_y: 0,
                scale: 100,
                rotation: 0,
                opacity: 100,
                easing: Easing::Linear,
            };
        }
        let first = self.keyframes[0];
        if frame <= first.frame {
            return EvaluatedTransform {
                pos_x: first.pos_x,
                pos_y: first.pos_y,
                scale: first.scale,
                rotation: first.rotation,
                opacity: first.opacity,
                easing: first.easing,
            };
        }
        let last = *self.keyframes.last().unwrap();
        if frame >= last.frame {
            return EvaluatedTransform {
                pos_x: last.pos_x,
                pos_y: last.pos_y,
                scale: last.scale,
                rotation: last.rotation,
                opacity: last.opacity,
                easing: last.easing,
            };
        }
        for pair in self.keyframes.windows(2) {
            let k0 = pair[0];
            let k1 = pair[1];
            if frame >= k0.frame && frame <= k1.frame {
                if frame == k0.frame || k1.frame == k0.frame {
                    return EvaluatedTransform {
                        pos_x: k0.pos_x,
                        pos_y: k0.pos_y,
                        scale: k0.scale,
                        rotation: k0.rotation,
                        opacity: k0.opacity,
                        easing: k0.easing,
                    };
                }
                let span = (k1.frame - k0.frame) as i32;
                let t_q12 = (((frame - k0.frame) as i32) * 4096) / span;
                let u = k0.easing.eval_q12(t_q12);
                return EvaluatedTransform {
                    pos_x: lerp_i16(k0.pos_x, k1.pos_x, u),
                    pos_y: lerp_i16(k0.pos_y, k1.pos_y, u),
                    scale: lerp_i16(k0.scale, k1.scale, u).clamp(15, 300),
                    rotation: lerp_i16(k0.rotation, k1.rotation, u),
                    opacity: lerp_i16(k0.opacity as i16, k1.opacity as i16, u).clamp(0, 100) as u8,
                    easing: k0.easing,
                };
            }
        }
        EvaluatedTransform {
            pos_x: last.pos_x,
            pos_y: last.pos_y,
            scale: last.scale,
            rotation: last.rotation,
            opacity: last.opacity,
            easing: last.easing,
        }
    }

    pub fn has_keyframe_at(&self, frame: u16) -> bool {
        self.keyframes.iter().any(|k| k.frame == frame)
    }

    pub fn upsert_keyframe(&mut self, kf: Keyframe) {
        if let Some(slot) = self.keyframes.iter_mut().find(|k| k.frame == kf.frame) {
            *slot = kf;
        } else {
            self.keyframes.push(kf);
            self.keyframes.sort_by_key(|k| k.frame);
        }
    }

    /// Remove keyframe at `frame` (keeps at least 1 keyframe so the layer always has a pose).
    pub fn remove_keyframe_at(&mut self, frame: u16) -> bool {
        if self.keyframes.len() <= 1 {
            return false;
        }
        if let Some(pos) = self.keyframes.iter().position(|k| k.frame == frame) {
            self.keyframes.remove(pos);
            true
        } else {
            false
        }
    }
}

#[inline]
fn lerp_i16(a: i16, b: i16, u_q12: i32) -> i16 {
    let diff = (b as i32) - (a as i32);
    ((a as i32) + ((diff * u_q12 + 2048) >> 12)) as i16
}

/// Snapshot stored in the 16-level Undo/Redo ring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompSnapshot {
    pub layers: Vec<Layer>,
    pub active_layer: usize,
    pub vfx: VfxStack,
    pub fps: u8,
    pub default_easing: Easing,
}

/// Full motion graphics composition with layers, timeline settings, VFX stack, and Undo/Redo.
#[derive(Debug, Clone)]
pub struct Composition {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub frames: u16,
    pub fps: u8,
    pub playhead: u16,
    pub layers: Vec<Layer>,
    pub active_layer: usize,
    pub vfx: VfxStack,
    pub default_easing: Easing,
    next_layer_id: u32,
    undo_stack: Vec<CompSnapshot>,
    redo_stack: Vec<CompSnapshot>,
}

impl Composition {
    /// Preloaded 4-layer dynamic Motion Graphic showcase:
    /// 1. Cosmic Nebula Background (`NebulaBg`, Normal)
    /// 2. Orbiting Glowing Ring (`OrbitRing`, Add)
    /// 3. Kinetic Title Banner (`TitleBanner`, Normal, EaseOutBounce entrance!)
    /// 4. Starfield Particle Emitter (`ParticleEmitter`, Screen)
    pub fn new_showcase() -> Self {
        let layers = vec![
            Layer {
                id: 1,
                name: String::from("Cosmic Nebula BG"),
                kind: LayerKind::NebulaBg,
                blend_mode: BlendMode::Normal,
                muted: false,
                solo: false,
                color: RgbaImage::pack(38, 128, 224, 255),
                accent: RgbaImage::pack(148, 56, 228, 255),
                text: String::new(),
                vfx: LayerVfx::default(),
                keyframes: vec![
                    Keyframe::new(0, 0, 0, 100, 0, 100, Easing::EaseInOut),
                    Keyframe::new(24, 8, -4, 112, 18, 100, Easing::EaseInOut),
                    Keyframe::new(47, 0, 0, 100, 0, 100, Easing::Linear),
                ],
            },
            Layer {
                id: 2,
                name: String::from("Orbit Glow Ring"),
                kind: LayerKind::OrbitRing,
                blend_mode: BlendMode::Add,
                muted: false,
                solo: false,
                color: RgbaImage::pack(56, 220, 255, 255),
                accent: RgbaImage::pack(244, 114, 182, 255),
                text: String::new(),
                vfx: LayerVfx {
                    bloom: true,
                    chromatic: false,
                    blur: false,
                    wave: false,
                },
                keyframes: vec![
                    Keyframe::new(0, -18, -6, 86, 0, 92, Easing::EaseInOut),
                    Keyframe::new(16, 14, -10, 116, 120, 100, Easing::EaseInOut),
                    Keyframe::new(32, 10, 8, 94, 240, 96, Easing::EaseInOut),
                    Keyframe::new(47, -18, -6, 86, 360, 92, Easing::Linear),
                ],
            },
            Layer {
                id: 3,
                name: String::from("Kinetic Title"),
                kind: LayerKind::TitleBanner,
                blend_mode: BlendMode::Normal,
                muted: false,
                solo: false,
                color: RgbaImage::pack(241, 248, 255, 255),
                accent: RgbaImage::pack(56, 189, 248, 255),
                text: String::from("EFFECTSTUDIO"),
                vfx: LayerVfx::default(),
                keyframes: vec![
                    Keyframe::new(0, 0, -52, 72, -10, 20, Easing::EaseOutBounce),
                    Keyframe::new(14, 0, 12, 105, 0, 100, Easing::EaseInOut),
                    Keyframe::new(36, 0, 6, 100, 0, 100, Easing::EaseInOut),
                    Keyframe::new(47, 0, 12, 92, 3, 88, Easing::Linear),
                ],
            },
            Layer {
                id: 4,
                name: String::from("Starfield Emitter"),
                kind: LayerKind::ParticleEmitter,
                blend_mode: BlendMode::Screen,
                muted: false,
                solo: false,
                color: RgbaImage::pack(125, 232, 255, 255),
                accent: RgbaImage::pack(251, 191, 36, 255),
                text: String::new(),
                vfx: LayerVfx::default(),
                keyframes: vec![
                    Keyframe::new(0, 0, 0, 95, 0, 85, Easing::Linear),
                    Keyframe::new(24, 0, 0, 118, 90, 100, Easing::EaseInOut),
                    Keyframe::new(47, 0, 0, 95, 180, 85, Easing::Linear),
                ],
            },
        ];

        Self {
            name: String::from("Cosmic Motion Showcase"),
            width: DEFAULT_COMP_W,
            height: DEFAULT_COMP_H,
            frames: DEFAULT_FRAMES,
            fps: 12,
            playhead: 14, // Showcase launches on frame 14 where title has bounced in cleanly!
            layers,
            active_layer: 2, // Kinetic Title selected by default
            vfx: VfxStack::showcase_default(),
            default_easing: Easing::EaseInOut,
            next_layer_id: 5,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn new_blank() -> Self {
        let bg = Layer {
            id: 1,
            name: String::from("Backdrop"),
            kind: LayerKind::NebulaBg,
            blend_mode: BlendMode::Normal,
            muted: false,
            solo: false,
            color: RgbaImage::pack(22, 46, 88, 255),
            accent: RgbaImage::pack(58, 32, 96, 255),
            text: String::new(),
            vfx: LayerVfx::default(),
            keyframes: vec![Keyframe::new(0, 0, 0, 100, 0, 100, Easing::Linear)],
        };
        Self {
            name: String::from("Untitled Comp"),
            width: DEFAULT_COMP_W,
            height: DEFAULT_COMP_H,
            frames: DEFAULT_FRAMES,
            fps: 12,
            playhead: 0,
            layers: vec![bg],
            active_layer: 0,
            vfx: VfxStack::all_off(),
            default_easing: Easing::EaseInOut,
            next_layer_id: 2,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn recompute_next_id(&mut self) {
        self.next_layer_id = self.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        if self.layers.is_empty() {
            *self = Self::new_blank();
        } else if self.active_layer >= self.layers.len() {
            self.active_layer = self.layers.len() - 1;
        }
        if self.frames == 0 {
            self.frames = DEFAULT_FRAMES;
        }
        if self.playhead >= self.frames {
            self.playhead = self.frames - 1;
        }
    }

    pub fn active(&self) -> &Layer {
        &self.layers[self.active_layer.min(self.layers.len() - 1)]
    }

    pub fn active_mut(&mut self) -> &mut Layer {
        let idx = self.active_layer.min(self.layers.len() - 1);
        &mut self.layers[idx]
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    fn snapshot(&self) -> CompSnapshot {
        CompSnapshot {
            layers: self.layers.clone(),
            active_layer: self.active_layer,
            vfx: self.vfx.clone(),
            fps: self.fps,
            default_easing: self.default_easing,
        }
    }

    fn restore(&mut self, snap: CompSnapshot) {
        self.layers = snap.layers;
        self.active_layer = snap.active_layer.min(self.layers.len().saturating_sub(1));
        self.vfx = snap.vfx;
        self.fps = snap.fps;
        self.default_easing = snap.default_easing;
        self.recompute_next_id();
    }

    pub fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.restore(prev);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.restore(next);
        true
    }

    pub fn add_layer(&mut self, kind: LayerKind) -> bool {
        if self.layers.len() >= MAX_LAYERS {
            return false;
        }
        self.push_undo();
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        let palette = [
            (RgbaImage::pack(56, 189, 248, 255), RgbaImage::pack(167, 139, 250, 255)),
            (RgbaImage::pack(52, 211, 153, 255), RgbaImage::pack(56, 189, 248, 255)),
            (RgbaImage::pack(251, 191, 36, 255), RgbaImage::pack(244, 114, 182, 255)),
            (RgbaImage::pack(244, 114, 182, 255), RgbaImage::pack(99, 102, 241, 255)),
            (RgbaImage::pack(251, 146, 60, 255), RgbaImage::pack(250, 204, 21, 255)),
        ];
        let (color, accent) = palette[(id as usize) % palette.len()];
        let blend = match kind {
            LayerKind::OrbitRing | LayerKind::GlowOrb => BlendMode::Add,
            LayerKind::ParticleEmitter => BlendMode::Screen,
            _ => BlendMode::Normal,
        };
        let text = if kind == LayerKind::TitleBanner {
            format!("MOTION {}", id)
        } else {
            String::new()
        };
        let name = format!("{} {}", kind.label(), id);
        let ease = self.default_easing;
        let last_f = self.frames.saturating_sub(1);
        let kfs = match kind {
            LayerKind::Shape => vec![
                Keyframe::new(0, -40, 0, 80, 0, 95, ease),
                Keyframe::new(last_f / 2, 40, -10, 115, 180, 100, ease),
                Keyframe::new(last_f, -40, 0, 80, 360, 95, Easing::Linear),
            ],
            LayerKind::OrbitRing => vec![
                Keyframe::new(0, 0, 0, 90, 0, 95, ease),
                Keyframe::new(last_f, 0, 0, 110, 360, 95, Easing::Linear),
            ],
            LayerKind::TitleBanner => vec![
                Keyframe::new(0, 0, -40, 75, 0, 30, Easing::EaseOutBounce),
                Keyframe::new(14.min(last_f), 0, 28, 95, 0, 100, ease),
                Keyframe::new(last_f, 0, 28, 95, 0, 100, Easing::Linear),
            ],
            LayerKind::ParticleEmitter => vec![
                Keyframe::new(0, 0, 0, 100, 0, 90, Easing::Linear),
                Keyframe::new(last_f, 0, 0, 110, 180, 90, Easing::Linear),
            ],
            LayerKind::GlowOrb => vec![
                Keyframe::new(0, -48, -18, 80, 0, 95, ease),
                Keyframe::new(last_f / 2, 48, 18, 125, 0, 100, ease),
                Keyframe::new(last_f, -48, -18, 80, 0, 95, Easing::Linear),
            ],
            LayerKind::NebulaBg => vec![Keyframe::new(0, 0, 0, 100, 0, 100, Easing::Linear)],
        };
        let layer = Layer {
            id,
            name,
            kind,
            blend_mode: blend,
            muted: false,
            solo: false,
            color,
            accent,
            text,
            vfx: LayerVfx::default(),
            keyframes: kfs,
        };
        self.layers.push(layer);
        self.active_layer = self.layers.len() - 1;
        true
    }

    pub fn duplicate_active_layer(&mut self) -> bool {
        if self.layers.len() >= MAX_LAYERS {
            return false;
        }
        self.push_undo();
        let mut dup = self.active().clone();
        dup.id = self.next_layer_id;
        self.next_layer_id += 1;
        dup.name = format!("{} Copy", dup.name);
        dup.solo = false;
        for kf in &mut dup.keyframes {
            kf.pos_x = (kf.pos_x + 12).clamp(-160, 160);
            kf.pos_y = (kf.pos_y + 8).clamp(-120, 120);
        }
        let insert_idx = self.active_layer + 1;
        self.layers.insert(insert_idx, dup);
        self.active_layer = insert_idx;
        true
    }

    pub fn delete_active_layer(&mut self) -> bool {
        if self.layers.len() <= 1 {
            return false;
        }
        self.push_undo();
        self.layers.remove(self.active_layer);
        if self.active_layer >= self.layers.len() {
            self.active_layer = self.layers.len() - 1;
        }
        true
    }

    pub fn move_layer_up(&mut self) -> bool {
        if self.active_layer + 1 >= self.layers.len() {
            return false;
        }
        self.push_undo();
        self.layers.swap(self.active_layer, self.active_layer + 1);
        self.active_layer += 1;
        true
    }

    pub fn move_layer_down(&mut self) -> bool {
        if self.active_layer == 0 {
            return false;
        }
        self.push_undo();
        self.layers.swap(self.active_layer, self.active_layer - 1);
        self.active_layer -= 1;
        true
    }

    pub fn toggle_mute_active(&mut self) -> bool {
        self.push_undo();
        let l = self.active_mut();
        l.muted = !l.muted;
        l.muted
    }

    pub fn toggle_solo_active(&mut self) -> bool {
        self.push_undo();
        let l = self.active_mut();
        l.solo = !l.solo;
        l.solo
    }

    pub fn cycle_blend_active(&mut self) -> BlendMode {
        self.push_undo();
        let l = self.active_mut();
        l.blend_mode = l.blend_mode.next();
        l.blend_mode
    }

    /// Add or update a keyframe on the active layer at the current playhead using current evaluated pose.
    pub fn set_keyframe_at_playhead(&mut self) {
        self.push_undo();
        let frame = self.playhead;
        let ease = self.default_easing;
        let layer = self.active_mut();
        let eval = layer.evaluate(frame);
        layer.upsert_keyframe(Keyframe::new(
            frame,
            eval.pos_x,
            eval.pos_y,
            eval.scale,
            eval.rotation,
            eval.opacity,
            ease,
        ));
    }

    pub fn remove_keyframe_at_playhead(&mut self) -> bool {
        let frame = self.playhead;
        if !self.active().has_keyframe_at(frame) || self.active().keyframes.len() <= 1 {
            return false;
        }
        self.push_undo();
        self.active_mut().remove_keyframe_at(frame)
    }

    /// Toggle keyframe at playhead (`K` shortcut): removes if present (and >1), else inserts.
    pub fn toggle_keyframe_at_playhead(&mut self) -> bool {
        let frame = self.playhead;
        if self.active().has_keyframe_at(frame) && self.active().keyframes.len() > 1 {
            self.remove_keyframe_at_playhead();
            false
        } else {
            self.set_keyframe_at_playhead();
            true
        }
    }

    /// Cycle easing curve and update active keyframe (or nearest preceding keyframe) easing.
    pub fn cycle_easing(&mut self) -> Easing {
        self.push_undo();
        let next = self.default_easing.next();
        self.default_easing = next;
        let frame = self.playhead;
        let layer = self.active_mut();
        if let Some(kf) = layer.keyframes.iter_mut().find(|k| k.frame == frame) {
            kf.easing = next;
        } else if let Some(kf) = layer.keyframes.iter_mut().rev().find(|k| k.frame <= frame) {
            kf.easing = next;
        } else if let Some(kf) = layer.keyframes.first_mut() {
            kf.easing = next;
        }
        next
    }

    /// Adjust an animated property at the current playhead (auto-keys if no keyframe at playhead).
    pub fn nudge_property(
        &mut self,
        dx: i16,
        dy: i16,
        dscale: i16,
        drot: i16,
        dopac: i16,
        record_undo: bool,
    ) {
        if record_undo {
            self.push_undo();
        }
        let frame = self.playhead;
        let ease = self.default_easing;
        let layer = self.active_mut();
        let cur = layer.evaluate(frame);
        let existing_ease = layer
            .keyframes
            .iter()
            .find(|k| k.frame == frame)
            .map(|k| k.easing)
            .unwrap_or(ease);
        let kf = Keyframe::new(
            frame,
            (cur.pos_x + dx).clamp(-160, 160),
            (cur.pos_y + dy).clamp(-120, 120),
            (cur.scale + dscale).clamp(20, 250),
            (cur.rotation + drot).clamp(-720, 720),
            (cur.opacity as i16 + dopac).clamp(0, 100) as u8,
            existing_ease,
        );
        layer.upsert_keyframe(kf);
    }

    pub fn cycle_fps(&mut self) -> u8 {
        self.push_undo();
        let idx = VALID_FPS.iter().position(|&f| f == self.fps).unwrap_or(1);
        self.fps = VALID_FPS[(idx + 1) % VALID_FPS.len()];
        self.fps
    }

    /// Render the complete multi-layer motion graphic composition + per-layer & master VFX at `frame`.
    pub fn render_frame(&self, frame: u16) -> RgbaImage {
        let w = self.width;
        let h = self.height;
        let mut out = RgbaImage::new(w, h, RgbaImage::pack(7, 10, 20, 255))
            .expect("valid comp dimensions");
        let mut scratch = RgbaImage::new(w, h, 0).expect("valid scratch dimensions");
        let font = Font8x16::embedded();
        let any_solo = self.layers.iter().any(|l| l.solo);

        for layer in &self.layers {
            if layer.muted {
                continue;
            }
            if any_solo && !layer.solo {
                continue;
            }
            let xf = layer.evaluate(frame);
            if xf.opacity == 0 {
                continue;
            }
            scratch.pixels.fill(0);
            render_layer_into(&mut scratch, layer, xf, frame, &font);
            if layer.vfx.any_enabled() {
                layer.vfx.apply(&mut scratch, frame);
            }
            composite_layer(&mut out, &scratch, layer.blend_mode, xf.opacity);
        }

        self.vfx.apply_all(&mut out, frame);
        out
    }

    /// Render a horizontal PNG sprite strip containing `strip_frames` evenly sampled frames.
    pub fn render_sprite_strip(&self, strip_frames: usize) -> RgbaImage {
        let count = strip_frames.clamp(1, (2048 / self.width.max(1)) as usize);
        let strip_w = self.width * count as u32;
        let strip_h = self.height;
        let mut strip = RgbaImage::new(strip_w, strip_h, RgbaImage::pack(8, 12, 22, 255))
            .expect("valid strip dimensions");
        let total = self.frames.max(1) as usize;
        for i in 0..count {
            let f = if count == 1 {
                self.playhead
            } else {
                ((i * (total - 1)) / (count - 1)) as u16
            };
            let frame_img = self.render_frame(f);
            let x_off = i * (self.width as usize);
            let sw = self.width as usize;
            let dw = strip_w as usize;
            for y in 0..(self.height as usize) {
                let srow = y * sw;
                let drow = y * dw + x_off;
                strip.pixels[drow..drow + sw].copy_from_slice(&frame_img.pixels[srow..srow + sw]);
            }
        }
        strip
    }
}

/// Composite a single straight-alpha `src` layer onto opaque/alpha `dst` with `BlendMode` & `opacity_pct`.
pub fn composite_layer(dst: &mut RgbaImage, src: &RgbaImage, mode: BlendMode, opacity_pct: u8) {
    if opacity_pct == 0 {
        return;
    }
    let op255 = ((opacity_pct as u32) * 255 + 50) / 100;
    for (dp, &sp) in dst.pixels.iter_mut().zip(src.pixels.iter()) {
        let (sr, sg, sb, sa) = RgbaImage::unpack(sp);
        if sa == 0 {
            continue;
        }
        let eff_a = ((sa as u32) * op255 + 127) / 255;
        if eff_a == 0 {
            continue;
        }
        let (dr, dg, db, da) = RgbaImage::unpack(*dp);
        let (nr, ng, nb) = blend_rgb(dr, dg, db, sr, sg, sb, eff_a, mode);
        let na = (da as u32 + ((255 - da as u32) * eff_a) / 255).min(255) as u8;
        *dp = RgbaImage::pack(nr, ng, nb, na);
    }
}

/// Pure-integer per-pixel RGB blend algebra (`Normal`, `Add`, `Screen`, `Multiply`).
#[inline]
pub fn blend_rgb(
    dr: u8,
    dg: u8,
    db: u8,
    sr: u8,
    sg: u8,
    sb: u8,
    alpha: u32,
    mode: BlendMode,
) -> (u8, u8, u8) {
    let inv = 255 - alpha;
    match mode {
        BlendMode::Normal => (
            ((sr as u32 * alpha + dr as u32 * inv + 127) / 255) as u8,
            ((sg as u32 * alpha + dg as u32 * inv + 127) / 255) as u8,
            ((sb as u32 * alpha + db as u32 * inv + 127) / 255) as u8,
        ),
        BlendMode::Add => (
            (dr as u32 + (sr as u32 * alpha + 127) / 255).min(255) as u8,
            (dg as u32 + (sg as u32 * alpha + 127) / 255).min(255) as u8,
            (db as u32 + (sb as u32 * alpha + 127) / 255).min(255) as u8,
        ),
        BlendMode::Screen => {
            let br = 255 - ((255 - dr as u32) * (255 - sr as u32)) / 255;
            let bg = 255 - ((255 - dg as u32) * (255 - sg as u32)) / 255;
            let bb = 255 - ((255 - db as u32) * (255 - sb as u32)) / 255;
            (
                ((br * alpha + dr as u32 * inv + 127) / 255) as u8,
                ((bg * alpha + dg as u32 * inv + 127) / 255) as u8,
                ((bb * alpha + db as u32 * inv + 127) / 255) as u8,
            )
        }
        BlendMode::Multiply => {
            let br = (dr as u32 * sr as u32) / 255;
            let bg = (dg as u32 * sg as u32) / 255;
            let bb = (db as u32 * sb as u32) / 255;
            (
                ((br * alpha + dr as u32 * inv + 127) / 255) as u8,
                ((bg * alpha + dg as u32 * inv + 127) / 255) as u8,
                ((bb * alpha + db as u32 * inv + 127) / 255) as u8,
            )
        }
    }
}

// ============================================================================
// Procedural Layer Generators
// ============================================================================

fn render_layer_into(
    img: &mut RgbaImage,
    layer: &Layer,
    xf: EvaluatedTransform,
    frame: u16,
    font: &Font8x16<'_>,
) {
    match layer.kind {
        LayerKind::NebulaBg => render_nebula_bg(img, layer, xf, frame),
        LayerKind::OrbitRing => render_orbit_ring(img, layer, xf, frame),
        LayerKind::TitleBanner => render_title_banner(img, layer, xf, frame, font),
        LayerKind::ParticleEmitter => render_particle_emitter(img, layer, xf, frame),
        LayerKind::GlowOrb => render_glow_orb(img, layer, xf, frame),
        LayerKind::Shape => render_vector_shape(img, layer, xf, frame),
    }
}

/// Layer 1: Cosmic Nebula Background — drifting trigonometric nebula clouds + deep radial glow.
fn render_nebula_bg(img: &mut RgbaImage, layer: &Layer, xf: EvaluatedTransform, frame: u16) {
    let w = img.width as i32;
    let h = img.height as i32;
    let cx = w / 2 + xf.pos_x as i32;
    let cy = h / 2 + xf.pos_y as i32;
    let (cr, cg, cb, _) = RgbaImage::unpack(layer.color);
    let (ar, ag, ab, _) = RgbaImage::unpack(layer.accent);
    let phase = (frame as i32) * 14 + (xf.rotation as i32) * 3;
    let scale_inv = (10000 / (xf.scale as i32).max(20)).max(25); // 100 when scale=100

    for y in 0..h {
        let dy = ((y - cy) * scale_inv) / 100;
        let row = (y as usize) * (w as usize);
        let sy_wave = sin_q12(dy * 9 + phase);
        for x in 0..w {
            let dx = ((x - cx) * scale_inv) / 100;
            let w1 = sin_q12(dx * 7 - phase + (sy_wave >> 6));
            let w2 = cos_q12((dx + dy) * 6 + phase * 2);
            let cloud = ((w1 + w2 + 8192) >> 6).clamp(0, 255) as u32; // 0..255

            let dist2 = (dx * dx + dy * dy * 2) as u32;
            let rad = (255u32).saturating_sub((dist2 / 42).min(235));

            let mix_a = ((cloud * rad) >> 8).min(255);
            let mix_b = (((255 - cloud) * rad) >> 9).min(255);

            let r = (8 + ((cr as u32 * mix_b) >> 8) + ((ar as u32 * mix_a) >> 8)).min(255) as u8;
            let g = (11 + ((cg as u32 * mix_b) >> 8) + ((ag as u32 * mix_a) >> 8)).min(255) as u8;
            let b = (24 + ((cb as u32 * mix_b) >> 8) + ((ab as u32 * mix_a) >> 8)).min(255) as u8;
            img.pixels[row + x as usize] = RgbaImage::pack(r, g, b, 255);
        }
    }
}

/// Layer 2: Orbiting Glowing Ring — dual concentric rings, rotating energy arcs, & 3 glowing satellites.
fn render_orbit_ring(img: &mut RgbaImage, layer: &Layer, xf: EvaluatedTransform, frame: u16) {
    let w = img.width as i32;
    let h = img.height as i32;
    let cx = w / 2 + xf.pos_x as i32;
    let cy = h / 2 + xf.pos_y as i32;
    let (cr, cg, cb, _) = RgbaImage::unpack(layer.color);
    let (ar, ag, ab, _) = RgbaImage::unpack(layer.accent);

    let r_outer = ((42 * xf.scale as i32) / 100).clamp(10, 110);
    let r_inner = ((28 * xf.scale as i32) / 100).clamp(6, 90);
    let ang_base = deg_to_1024(xf.rotation as i32) + (frame as i32) * 8;
    let cos_a = cos_q12(ang_base);
    let sin_a = sin_q12(ang_base);

    // Draw glowing rings via distance-to-radius falloff
    let bound = r_outer + 14;
    let x0 = (cx - bound).max(0);
    let x1 = (cx + bound).min(w - 1);
    let y0 = (cy - bound).max(0);
    let y1 = (cy + bound).min(h - 1);

    for y in y0..=y1 {
        let dy = y - cy;
        let row = (y as usize) * (w as usize);
        for x in x0..=x1 {
            let dx = x - cx;
            // Slightly tilted elliptical orbital look in rotated space
            let rx = (dx * cos_a + dy * sin_a) >> 12;
            let ry = (-dx * sin_a + dy * cos_a) >> 12;
            let d = isqrt((rx * rx + (ry * ry * 12) / 10) as u32) as i32;

            let dist_outer = (d - r_outer).abs();
            let dist_inner = (d - r_inner).abs();

            let mut inten: i32 = 0;
            let mut use_accent = false;
            if dist_outer <= 8 {
                // Modulate brightness around the ring for dynamic comet arc feel
                let arc_mod = 175 + ((rx * 80) / r_outer.max(1));
                let ring_v = ((9 - dist_outer) * 28 * arc_mod.clamp(80, 255)) >> 8;
                inten = inten.max(ring_v);
            }
            if dist_inner <= 5 && ((rx ^ ry) & 8) == 0 {
                let inner_v = (6 - dist_inner) * 34;
                if inner_v > inten {
                    inten = inner_v;
                    use_accent = true;
                }
            }
            if inten > 0 {
                let alpha = inten.min(255) as u8;
                let (pr, pg, pb) = if use_accent { (ar, ag, ab) } else { (cr, cg, cb) };
                // Hot core whitening at exact ring spine
                let hot = if dist_outer <= 1 { 75u8 } else { 0 };
                img.pixels[row + x as usize] = RgbaImage::pack(
                    pr.saturating_add(hot),
                    pg.saturating_add(hot),
                    pb.saturating_add(hot),
                    alpha,
                );
            }
        }
    }

    // 3 Orbiting Glowing Satellites around the outer ring
    for s in 0..3 {
        let orb_ang = ang_base + s * 341 + (frame as i32) * 18;
        let lx = (cos_q12(orb_ang) * r_outer) >> 12;
        let ly = ((sin_q12(orb_ang) * r_outer * 9) / 10) >> 12;
        let ox = cx + ((lx * cos_a - ly * sin_a) >> 12);
        let oy = cy + ((lx * sin_a + ly * cos_a) >> 12);
        let (sr, sg, sb) = if s == 0 { (255, 255, 255) } else if s == 1 { (ar, ag, ab) } else { (cr, cg, cb) };
        stamp_glow_dot(img, ox, oy, 9, sr, sg, sb);
    }
}

/// Layer 3: Kinetic Title Banner — sleek glass plate + accent bar + crisp procedural `Font8x16` text.
fn render_title_banner(
    img: &mut RgbaImage,
    layer: &Layer,
    xf: EvaluatedTransform,
    frame: u16,
    font: &Font8x16<'_>,
) {
    let label = if layer.text.is_empty() {
        "EFFECTSTUDIO"
    } else {
        layer.text.as_str()
    };
    let chars: Vec<u8> = label.bytes().take(18).collect();
    let n_chars = chars.len().max(1) as i32;
    let plate_w = (n_chars * 10 + 28).min(210);
    let plate_h = 34i32;

    let w = img.width as i32;
    let h = img.height as i32;
    let cx = w / 2 + xf.pos_x as i32;
    let cy = h / 2 + xf.pos_y as i32;
    let (tr, tg, tb, _) = RgbaImage::unpack(layer.color);
    let (ar, ag, ab, _) = RgbaImage::unpack(layer.accent);

    // Inverse affine transform from output pixel to local plate coordinates
    let ang = deg_to_1024(-(xf.rotation as i32));
    let cos_a = cos_q12(ang);
    let sin_a = sin_q12(ang);
    let inv_scale = (4096 * 100) / (xf.scale as i32).max(20);
    let half_w = plate_w / 2;
    let half_h = plate_h / 2;
    let sweep = ((frame as i32) * 7) % (plate_w + 40) - 20;

    let max_rad = (((half_w + half_h) * (xf.scale as i32)) / 100) + 6;
    let x0 = (cx - max_rad).max(0);
    let x1 = (cx + max_rad).min(w - 1);
    let y0 = (cy - max_rad).max(0);
    let y1 = (cy + max_rad).min(h - 1);

    let text_w = n_chars * 10;
    let text_x0 = -text_w / 2 + 4;
    let text_y0 = -8;

    for y in y0..=y1 {
        let dy = y - cy;
        let row = (y as usize) * (w as usize);
        for x in x0..=x1 {
            let dx = x - cx;
            // Rotate then apply inverse scale
            let rx = (dx * cos_a - dy * sin_a) >> 12;
            let ry = (dx * sin_a + dy * cos_a) >> 12;
            let lx = (rx * inv_scale) >> 12;
            let ly = (ry * inv_scale) >> 12;

            if lx < -half_w || lx >= half_w || ly < -half_h || ly >= half_h {
                continue;
            }
            // Rounded corners clip (r=4)
            let ex = half_w - 1 - lx.abs();
            let ey = half_h - 1 - ly.abs();
            if ex < 3 && ey < 3 && (3 - ex) * (3 - ex) + (3 - ey) * (3 - ey) > 10 {
                continue;
            }

            let px_x = lx + half_w;
            let border = lx <= -half_w + 1 || lx >= half_w - 2 || ly <= -half_h + 1 || ly >= half_h - 2;

            // Default glass backing + subtle sheen sweep
            let sheen = if (px_x - (ly + half_h) - sweep).abs() < 6 { 28u8 } else { 0 };
            let mut pr = 14u8.saturating_add(sheen);
            let mut pg = 22u8.saturating_add(sheen);
            let mut pb = 38u8.saturating_add(sheen);
            let mut pa = 224u8;

            // Left neon accent bar + bottom kinetic underline
            if px_x < 6 || (ly >= half_h - 4 && px_x < ((plate_w * ((frame as i32 % 48) + 8)) / 48).min(plate_w)) {
                pr = ar;
                pg = ag;
                pb = ab;
                pa = 250;
            } else if border {
                pr = ar / 2 + 40;
                pg = ag / 2 + 40;
                pb = ab / 2 + 50;
                pa = 240;
            }

            // Embedded Font8x16 crisp text rendering
            let tx = lx - text_x0;
            let ty = ly - text_y0;
            if tx >= 0 && tx < text_w && ty >= 0 && ty < 16 {
                let ci = (tx / 10) as usize;
                let col = tx % 10;
                if ci < chars.len() && col < 8 {
                    let glyph = font.glyph(chars[ci]);
                    let on = (glyph[ty as usize] & (1u8 << (7 - col))) != 0;
                    if on {
                        pr = tr;
                        pg = tg;
                        pb = tb;
                        pa = 255;
                    } else if col > 0 && ty > 0 {
                        // Crisp 1px drop shadow
                        let sh_on = (glyph[(ty - 1) as usize] & (1u8 << (7 - (col - 1)))) != 0;
                        if sh_on {
                            pr = 4;
                            pg = 8;
                            pb = 16;
                            pa = 245;
                        }
                    }
                }
            }

            img.pixels[row + x as usize] = RgbaImage::pack(pr, pg, pb, pa);
        }
    }
}

/// Layer 4: Starfield Particle Emitter — deterministic radial burst + glowing sparks & velocity trails.
fn render_particle_emitter(img: &mut RgbaImage, layer: &Layer, xf: EvaluatedTransform, frame: u16) {
    let w = img.width as i32;
    let h = img.height as i32;
    let cx = w / 2 + xf.pos_x as i32;
    let cy = h / 2 + xf.pos_y as i32;
    let (cr, cg, cb, _) = RgbaImage::unpack(layer.color);
    let (ar, ag, ab, _) = RgbaImage::unpack(layer.accent);
    let rot_off = deg_to_1024(xf.rotation as i32);

    const PARTICLES: usize = 56;
    let mut seed: u32 = 0xC051_C0DE ^ layer.id.wrapping_mul(2654435761);
    for i in 0..PARTICLES {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let base_ang = (seed & 1023) as i32;
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let speed = 2 + ((seed >> 8) % 5) as i32;
        let phase_off = ((seed >> 16) % 48) as i32;

        let life = ((frame as i32) + phase_off).rem_euclid(48); // 0..47
        let radius = ((life * speed * (xf.scale as i32)) / 100).max(2);
        let ang = base_ang + rot_off + (life * 3);
        let px = cx + ((cos_q12(ang) * radius) >> 12);
        let py = cy + ((sin_q12(ang) * radius * 7) / 10 >> 12);

        // Fade in quickly then taper out near max life
        let alpha_life = if life < 6 {
            (life * 42).min(255)
        } else {
            ((48 - life) * 255) / 42
        };
        let (pr, pg, pb) = if (i & 1) == 0 { (cr, cg, cb) } else { (ar, ag, ab) };
        let r_scale = ((pr as i32 * alpha_life) >> 8) as u8;
        let g_scale = ((pg as i32 * alpha_life) >> 8) as u8;
        let b_scale = ((pb as i32 * alpha_life) >> 8) as u8;

        let dot_rad = if i % 5 == 0 { 5 } else { 3 };
        stamp_glow_dot(img, px, py, dot_rad, r_scale, g_scale, b_scale);

        // Velocity trail behind moving spark
        let prev_r = (radius - speed * 2).max(1);
        let tx = cx + ((cos_q12(ang - 4) * prev_r) >> 12);
        let ty = cy + ((sin_q12(ang - 4) * prev_r * 7) / 10 >> 12);
        if tx >= 0 && tx < w && ty >= 0 && ty < h {
            stamp_glow_dot(img, tx, ty, 2, r_scale / 2, g_scale / 2, b_scale / 2);
        }
    }
}

/// Layer 5: Volumetric Glow Orb — pulsing hot plasma core + radial corona halo.
fn render_glow_orb(img: &mut RgbaImage, layer: &Layer, xf: EvaluatedTransform, frame: u16) {
    let w = img.width as i32;
    let h = img.height as i32;
    let cx = w / 2 + xf.pos_x as i32;
    let cy = h / 2 + xf.pos_y as i32;
    let (cr, cg, cb, _) = RgbaImage::unpack(layer.color);
    let (ar, ag, ab, _) = RgbaImage::unpack(layer.accent);

    let pulse = (sin_q12((frame as i32) * 32) * 5) >> 12;
    let rad = ((30 * xf.scale as i32) / 100 + pulse).clamp(8, 96);
    let x0 = (cx - rad).max(0);
    let x1 = (cx + rad).min(w - 1);
    let y0 = (cy - rad).max(0);
    let y1 = (cy + rad).min(h - 1);

    for y in y0..=y1 {
        let dy = y - cy;
        let row = (y as usize) * (w as usize);
        for x in x0..=x1 {
            let dx = x - cx;
            let d = isqrt((dx * dx + dy * dy) as u32) as i32;
            if d >= rad {
                continue;
            }
            let t = ((rad - d) * 255) / rad; // 255 at center, 0 at edge
            let t2 = (t * t) >> 8;
            let core = (t2 * t) >> 8;
            let pr = ((ar as i32 * (255 - t2) + cr as i32 * t2) >> 8).saturating_add(core).min(255) as u8;
            let pg = ((ag as i32 * (255 - t2) + cg as i32 * t2) >> 8).saturating_add(core).min(255) as u8;
            let pb = ((ab as i32 * (255 - t2) + cb as i32 * t2) >> 8).saturating_add(core).min(255) as u8;
            let pa = t2.clamp(0, 255) as u8;
            img.pixels[row + x as usize] = RgbaImage::pack(pr, pg, pb, pa);
        }
    }
}

/// Layer 6: Vector Motion Shape — rotating glowing diamond/hex geometric badge.
fn render_vector_shape(img: &mut RgbaImage, layer: &Layer, xf: EvaluatedTransform, frame: u16) {
    let w = img.width as i32;
    let h = img.height as i32;
    let cx = w / 2 + xf.pos_x as i32;
    let cy = h / 2 + xf.pos_y as i32;
    let (cr, cg, cb, _) = RgbaImage::unpack(layer.color);
    let (ar, ag, ab, _) = RgbaImage::unpack(layer.accent);

    let ang = deg_to_1024(-(xf.rotation as i32));
    let cos_a = cos_q12(ang);
    let sin_a = sin_q12(ang);
    let size = ((28 * xf.scale as i32) / 100).clamp(8, 96);
    let bound = size + 6;
    let x0 = (cx - bound).max(0);
    let x1 = (cx + bound).min(w - 1);
    let y0 = (cy - bound).max(0);
    let y1 = (cy + bound).min(h - 1);
    let pulse = ((sin_q12((frame as i32) * 28) + 4096) >> 6).clamp(0, 128) as u8;

    for y in y0..=y1 {
        let dy = y - cy;
        let row = (y as usize) * (w as usize);
        for x in x0..=x1 {
            let dx = x - cx;
            let lx = (dx * cos_a - dy * sin_a) >> 12;
            let ly = (dx * sin_a + dy * cos_a) >> 12;
            // Octagonal / diamond SDF: max(|lx|+|ly|, max(|lx|,|ly|)*13/10)
            let m1 = lx.abs() + ly.abs();
            let m2 = (lx.abs().max(ly.abs()) * 13) / 10;
            let dist = m1.max(m2);
            if dist <= size {
                let border = dist >= size - 4;
                let inner = dist <= size / 2;
                let (pr, pg, pb, pa) = if border {
                    (255, 255, 255, 245)
                } else if inner {
                    (
                        ar.saturating_add(pulse / 3),
                        ag.saturating_add(pulse / 3),
                        ab.saturating_add(pulse / 3),
                        240,
                    )
                } else {
                    (cr, cg, cb, 220)
                };
                img.pixels[row + x as usize] = RgbaImage::pack(pr, pg, pb, pa);
            }
        }
    }
}

fn stamp_glow_dot(img: &mut RgbaImage, cx: i32, cy: i32, radius: i32, r: u8, g: u8, b: u8) {
    let w = img.width as i32;
    let h = img.height as i32;
    let x0 = (cx - radius).max(0);
    let x1 = (cx + radius).min(w - 1);
    let y0 = (cy - radius).max(0);
    let y1 = (cy + radius).min(h - 1);
    let r2 = (radius * radius).max(1);
    for y in y0..=y1 {
        let dy = y - cy;
        let row = (y as usize) * (w as usize);
        for x in x0..=x1 {
            let dx = x - cx;
            let d2 = dx * dx + dy * dy;
            if d2 >= r2 {
                continue;
            }
            let falloff = ((r2 - d2) * 255) / r2;
            let idx = row + x as usize;
            let (dr, dg, db, da) = RgbaImage::unpack(img.pixels[idx]);
            let nr = dr.saturating_add(((r as i32 * falloff) >> 8) as u8);
            let ng = dg.saturating_add(((g as i32 * falloff) >> 8) as u8);
            let nb = db.saturating_add(((b as i32 * falloff) >> 8) as u8);
            let na = da.max(falloff.clamp(0, 255) as u8);
            img.pixels[idx] = RgbaImage::pack(nr, ng, nb, na);
        }
    }
}
