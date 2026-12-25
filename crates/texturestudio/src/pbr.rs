//! Heap-allocated 256x256 PBR multi-channel texture engine, wrap-aware seamless UV painting,
//! Material Brush Presets, Sobel Height-to-Normal baker, Procedural Smart Generators,
//! and 16-level Undo/Redo for TextureStudio Pro.
//!
//! 100% original MIT-licensed `no_std + alloc`. All 256x256 buffers live strictly on the heap
//! so bare-metal FreeModOS 64 KiB stacks are never threatened.

use alloc::vec;
use alloc::vec::Vec;

use studio_io::RgbaImage;

use crate::math::{abs_f32, clamp_f32, hash2d_u8, lerp_f32, sqrt_f32, tile_fbm};

pub const TEX_SIZE: usize = 256;
pub const TEX_PIXELS: usize = TEX_SIZE * TEX_SIZE;
pub const MAX_UNDO: usize = 16;

#[inline]
pub const fn pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    RgbaImage::pack(r, g, b, a)
}

#[inline]
pub const fn unpack_rgba(px: u32) -> (u8, u8, u8, u8) {
    RgbaImage::unpack(px)
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    clamp_f32(lerp_f32(a as f32, b as f32, t) + 0.5, 0.0, 255.0) as u8
}

#[inline]
fn blend_rgb(dst: u32, sr: u8, sg: u8, sb: u8, t: f32) -> u32 {
    let (dr, dg, db, _) = unpack_rgba(dst);
    pack_rgba(lerp_u8(dr, sr, t), lerp_u8(dg, sg, t), lerp_u8(db, sb, t), 255)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    AllPbr,
    Albedo,
    Roughness,
    Metallic,
    HeightNormal,
}

impl Channel {
    pub const ALL: [Channel; 5] = [
        Channel::AllPbr,
        Channel::Albedo,
        Channel::Roughness,
        Channel::Metallic,
        Channel::HeightNormal,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::AllPbr => "All PBR (Material Brush)",
            Self::Albedo => "Albedo",
            Self::Roughness => "Roughness",
            Self::Metallic => "Metallic",
            Self::HeightNormal => "Height/Normal",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::AllPbr => "All PBR",
            Self::Albedo => "Albedo",
            Self::Roughness => "Rough",
            Self::Metallic => "Metal",
            Self::HeightNormal => "Height/N",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialPreset {
    PaintedSteel,
    RustyIron,
    GoldFoil,
    MatteRubber,
    NeonEmission,
    RivetStamp,
    ScratchEraser,
}

#[derive(Debug, Clone, Copy)]
pub struct MaterialProps {
    pub albedo: u32,
    pub roughness: u8,
    pub metallic: u8,
    pub height_target: u8,
    pub height_delta: i16,
    pub emission: u8,
    pub noise_amt: u8,
}

impl MaterialPreset {
    pub const ALL: [MaterialPreset; 7] = [
        MaterialPreset::PaintedSteel,
        MaterialPreset::RustyIron,
        MaterialPreset::GoldFoil,
        MaterialPreset::MatteRubber,
        MaterialPreset::NeonEmission,
        MaterialPreset::RivetStamp,
        MaterialPreset::ScratchEraser,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::PaintedSteel => "Painted Steel",
            Self::RustyIron => "Rusty Iron",
            Self::GoldFoil => "Gold Foil",
            Self::MatteRubber => "Matte Rubber",
            Self::NeonEmission => "Neon Emission Strip",
            Self::RivetStamp => "Rivet Stamp",
            Self::ScratchEraser => "Scratch Eraser",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::PaintedSteel => "Painted Steel",
            Self::RustyIron => "Rusty Iron",
            Self::GoldFoil => "Gold Foil",
            Self::MatteRubber => "Matte Rubber",
            Self::NeonEmission => "Neon Strip",
            Self::RivetStamp => "Rivet Stamp",
            Self::ScratchEraser => "Scratch Erase",
        }
    }

    pub const fn props(self) -> MaterialProps {
        match self {
            Self::PaintedSteel => MaterialProps {
                albedo: pack_rgba(58, 96, 134, 255),
                roughness: 108,
                metallic: 165,
                height_target: 148,
                height_delta: 12,
                emission: 0,
                noise_amt: 10,
            },
            Self::RustyIron => MaterialProps {
                albedo: pack_rgba(148, 66, 34, 255),
                roughness: 228,
                metallic: 32,
                height_target: 112,
                height_delta: -10,
                emission: 0,
                noise_amt: 38,
            },
            Self::GoldFoil => MaterialProps {
                albedo: pack_rgba(234, 186, 62, 255),
                roughness: 42,
                metallic: 250,
                height_target: 172,
                height_delta: 20,
                emission: 0,
                noise_amt: 8,
            },
            Self::MatteRubber => MaterialProps {
                albedo: pack_rgba(38, 42, 52, 255),
                roughness: 238,
                metallic: 8,
                height_target: 140,
                height_delta: 8,
                emission: 0,
                noise_amt: 12,
            },
            Self::NeonEmission => MaterialProps {
                albedo: pack_rgba(34, 238, 255, 255),
                roughness: 36,
                metallic: 16,
                height_target: 186,
                height_delta: 22,
                emission: 255,
                noise_amt: 0,
            },
            Self::RivetStamp => MaterialProps {
                albedo: pack_rgba(182, 194, 208, 255),
                roughness: 64,
                metallic: 235,
                height_target: 238,
                height_delta: 75,
                emission: 0,
                noise_amt: 6,
            },
            Self::ScratchEraser => MaterialProps {
                albedo: pack_rgba(204, 214, 224, 255),
                roughness: 52,
                metallic: 245,
                height_target: 74,
                height_delta: -48,
                emission: 0,
                noise_amt: 14,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct PbrSnapshot {
    pub albedo: Vec<u32>,
    pub roughness: Vec<u8>,
    pub metallic: Vec<u8>,
    pub height: Vec<u8>,
    pub emission: Vec<u8>,
}

/// Complete heap-allocated 256x256 PBR texture stack with 16-level Undo/Redo.
#[derive(Debug, Clone)]
pub struct PbrMaps {
    pub albedo: Vec<u32>,
    pub roughness: Vec<u8>,
    pub metallic: Vec<u8>,
    pub height: Vec<u8>,
    pub emission: Vec<u8>,
    /// Tangent-space OpenGL normal map baked from `height` via 3x3 wrap-aware Sobel filter.
    pub normal: Vec<u32>,
    /// Sobel normal strength multiplier (1..=3).
    pub normal_strength: u8,
    undo_stack: Vec<PbrSnapshot>,
    redo_stack: Vec<PbrSnapshot>,
}

impl PbrMaps {
    /// Allocate a flat neutral PBR texture set on the heap and bake its normal map.
    #[allow(dead_code)]
    pub fn new_blank() -> Self {
        let mut m = Self {
            albedo: vec![pack_rgba(128, 138, 152, 255); TEX_PIXELS],
            roughness: vec![128u8; TEX_PIXELS],
            metallic: vec![128u8; TEX_PIXELS],
            height: vec![128u8; TEX_PIXELS],
            emission: vec![0u8; TEX_PIXELS],
            normal: vec![pack_rgba(128, 128, 255, 255); TEX_PIXELS],
            normal_strength: 2,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        m.bake_normal_map();
        m
    }

    /// Create the preloaded **Brushed Sci-Fi Alloy Panel** starter texture set so the 3D sphere
    /// looks genuinely metallic, brushed, riveted, and bumped immediately on launch.
    pub fn new_scifi_alloy_starter() -> Self {
        let mut m = Self {
            albedo: vec![pack_rgba(128, 138, 152, 255); TEX_PIXELS],
            roughness: vec![128u8; TEX_PIXELS],
            metallic: vec![128u8; TEX_PIXELS],
            height: vec![128u8; TEX_PIXELS],
            emission: vec![0u8; TEX_PIXELS],
            normal: vec![pack_rgba(128, 128, 255, 255); TEX_PIXELS],
            normal_strength: 2,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        m.fill_scifi_alloy_starter();
        m.bake_normal_map();
        m
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    fn capture_snapshot(&self) -> PbrSnapshot {
        PbrSnapshot {
            albedo: self.albedo.clone(),
            roughness: self.roughness.clone(),
            metallic: self.metallic.clone(),
            height: self.height.clone(),
            emission: self.emission.clone(),
        }
    }

    fn restore_snapshot(&mut self, snap: PbrSnapshot) {
        self.albedo = snap.albedo;
        self.roughness = snap.roughness;
        self.metallic = snap.metallic;
        self.height = snap.height;
        self.emission = snap.emission;
        self.bake_normal_map();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.capture_snapshot());
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(self.capture_snapshot());
        self.restore_snapshot(prev);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.capture_snapshot());
        self.restore_snapshot(next);
        true
    }

    #[inline]
    pub fn idx(x: usize, y: usize) -> usize {
        (y & 255) * TEX_SIZE + (x & 255)
    }

    /// Populate the **Brushed Sci-Fi Alloy Panel** starter texture (2x2 seamless beveled titanium
    /// plates, horizontal brushed metal grain, recessed dark seams, bright worn bevel rims,
    /// raised corner rivets, subtle warning accent strip, and glowing cyan tech LED bar).
    pub fn fill_scifi_alloy_starter(&mut self) {
        let panel_size = 128usize;

        for y in 0..TEX_SIZE {
            // Pure-integer directional horizontal brushed grain + macro variation (30x faster on soft-float)
            let row_streak = hash2d_u8(0, y as i32, 17) as i32 - 128; // -128..127
            let macro_y = y >> 4;
            for x in 0..TEX_SIZE {
                let idx = y * TEX_SIZE + x;
                let fine = hash2d_u8((x >> 2) as i32, y as i32, 41) as i32 - 128;
                let brush = (row_streak * 18 + fine * 12) >> 8; // approx -15..+15
                let m0 = hash2d_u8((x >> 4) as i32, macro_y as i32, 99) as i32 - 128;
                let m1 = hash2d_u8((x >> 3) as i32, (y >> 3) as i32, 107) as i32 - 128;
                let macro_var = (m0 * 12 + m1 * 6) >> 8;

                let stagger_x = if y >= 128 { (x + 64) & 255 } else { x };
                let lx = stagger_x % panel_size;
                let ly = y % panel_size;
                let edge_x = lx.min(panel_size - 1 - lx);
                let edge_y = ly.min(panel_size - 1 - ly);
                let edge = edge_x.min(edge_y);

                let panel_id = ((stagger_x / panel_size) + (y / panel_size) * 2) & 3;
                let (base_r, base_g, base_b) = match panel_id {
                    0 => (116i32, 128i32, 144i32),
                    1 => (104, 118, 134),
                    2 => (124, 134, 146),
                    _ => (96, 112, 130),
                };

                let mut r = base_r + brush + macro_var;
                let mut g = base_g + brush + macro_var;
                let mut b = base_b + brush + (macro_var * 9 / 10);
                let mut rough = 92 - (brush * 9 / 10) + (macro_var.abs() * 14 / 10);
                let mut metal = 224 + (brush * 4 / 10);
                let mut h = 152 + (brush * 35 / 100);
                let mut em = 0u8;

                let in_sub_frame = (lx == 24 || lx == 103) && (24..=103).contains(&ly)
                    || (ly == 24 || ly == 103) && (24..=103).contains(&lx);
                if in_sub_frame {
                    r -= 24;
                    g -= 24;
                    b -= 22;
                    rough += 42;
                    metal -= 45;
                    h -= 32;
                }

                if (panel_id == 0 || panel_id == 3) && (56..=68).contains(&ly) && (28..=99).contains(&lx) {
                    r = 196 + (brush * 9 / 10);
                    g = 148 + (brush * 7 / 10);
                    b = 58 + (brush * 4 / 10);
                    rough = 68 - (brush / 2);
                    metal = 236;
                    h = 166 + (brush / 4);
                }

                if panel_id == 1 && (59..=65).contains(&ly) && (36..=91).contains(&lx) {
                    if ly == 59 || ly == 65 || lx == 36 || lx == 91 {
                        r = 36;
                        g = 46;
                        b = 58;
                        rough = 140;
                        metal = 180;
                        h = 122;
                    } else {
                        r = 44;
                        g = 238;
                        b = 255;
                        rough = 32;
                        metal = 20;
                        h = 178;
                        em = 230;
                    }
                }

                if edge <= 2 {
                    let e = edge as i32;
                    r = 34 + e * 8;
                    g = 38 + e * 8;
                    b = 46 + e * 9;
                    rough = 218 - e * 14;
                    metal = 60 + e * 28;
                    h = 56 + (e - 1) * 12;
                } else if edge <= 6 {
                    let t_inv = (6 - edge) as i32; // 0..3
                    let wear = (t_inv * 42) / 4 + ((hash2d_u8(x as i32, y as i32, 77) as i32 * 14) >> 8);
                    r += wear;
                    g += wear;
                    b += (wear * 95) / 100;
                    rough -= (t_inv * 34) / 4;
                    metal = (metal + 24).min(252);
                    h = 106 + ((edge as i32 - 2) * 52) / 4;
                }

                self.albedo[idx] = pack_rgba(
                    r.clamp(0, 255) as u8,
                    g.clamp(0, 255) as u8,
                    b.clamp(0, 255) as u8,
                    255,
                );
                self.roughness[idx] = rough.clamp(18, 250) as u8;
                self.metallic[idx] = metal.clamp(0, 255) as u8;
                self.height[idx] = h.clamp(0, 255) as u8;
                self.emission[idx] = em;
            }
        }

        // Stamp 4 corner rivets on each of the 4 panels (16 crisp hemispherical bolts)
        let rivet_offsets = [(13i32, 13i32), (114, 13), (13, 114), (114, 114)];
        for py in 0..2 {
            let x_shift = if py == 1 { 64 } else { 0 };
            for px in 0..2 {
                let bx = (px * 128 + x_shift) as i32;
                let by = (py * 128) as i32;
                for &(ox, oy) in &rivet_offsets {
                    self.stamp_rivet((bx + ox) & 255, (by + oy) & 255, 5, true);
                }
            }
        }
    }

    /// Stamp a circular metallic dome rivet with a recessed socket ring (wrap-aware).
    pub fn stamp_rivet(&mut self, cx: i32, cy: i32, radius: i32, wrap: bool) {
        let r_outer = (radius.max(3) + 2) as f32;
        let r_dome = radius.max(3) as f32;
        let lim = r_outer as i32 + 1;
        for dy in -lim..=lim {
            for dx in -lim..=lim {
                let px = cx + dx;
                let py = cy + dy;
                let (ux, uy) = if wrap {
                    (px.rem_euclid(TEX_SIZE as i32) as usize, py.rem_euclid(TEX_SIZE as i32) as usize)
                } else {
                    if px < 0 || py < 0 || px >= TEX_SIZE as i32 || py >= TEX_SIZE as i32 {
                        continue;
                    }
                    (px as usize, py as usize)
                };
                let dist = sqrt_f32((dx * dx + dy * dy) as f32);
                if dist > r_outer {
                    continue;
                }
                let idx = uy * TEX_SIZE + ux;
                if dist <= r_dome {
                    let norm_r = dist / r_dome;
                    let dome = sqrt_f32((1.0 - norm_r * norm_r).max(0.0));
                    let h = clamp_f32(162.0 + dome * 86.0, 0.0, 255.0) as u8;
                    let shade = clamp_f32(168.0 + dome * 42.0, 0.0, 255.0) as u8;
                    self.height[idx] = h;
                    self.albedo[idx] = pack_rgba(shade, shade.saturating_add(6), shade.saturating_add(14), 255);
                    self.roughness[idx] = clamp_f32(82.0 - dome * 32.0, 24.0, 255.0) as u8;
                    self.metallic[idx] = 242;
                    self.emission[idx] = 0;
                } else {
                    // Recessed dark socket ring around rivet base
                    let t = (dist - r_dome) / (r_outer - r_dome).max(0.5);
                    let w = 1.0 - t;
                    self.height[idx] = lerp_u8(self.height[idx], 78, w * 0.85);
                    self.albedo[idx] = blend_rgb(self.albedo[idx], 44, 50, 60, w * 0.75);
                    self.roughness[idx] = lerp_u8(self.roughness[idx], 200, w * 0.7);
                    self.metallic[idx] = lerp_u8(self.metallic[idx], 120, w * 0.5);
                }
            }
        }
    }

    /// Paint a single circular brush dab at `(cx, cy)` on the active channel / material preset.
    #[allow(clippy::too_many_arguments)]
    pub fn dab_brush(
        &mut self,
        cx: i32,
        cy: i32,
        radius: i32,
        hard: bool,
        wrap: bool,
        channel: Channel,
        preset: MaterialPreset,
        custom_albedo: u32,
        channel_value: u8,
    ) {
        if channel == Channel::AllPbr && preset == MaterialPreset::RivetStamp {
            self.stamp_rivet(cx, cy, (radius / 2).clamp(3, 18), wrap);
            return;
        }
        let rad = radius.max(1);
        let r_f = rad as f32;
        let props = preset.props();
        let (pr, pg, pb, _) = unpack_rgba(if channel == Channel::Albedo { custom_albedo } else { props.albedo });

        for dy in -rad..=rad {
            for dx in -rad..=rad {
                let d2 = (dx * dx + dy * dy) as f32;
                let dist = sqrt_f32(d2);
                if dist > r_f {
                    continue;
                }
                let px = cx + dx;
                let py = cy + dy;
                let (ux, uy) = if wrap {
                    (px.rem_euclid(TEX_SIZE as i32) as usize, py.rem_euclid(TEX_SIZE as i32) as usize)
                } else {
                    if px < 0 || py < 0 || px >= TEX_SIZE as i32 || py >= TEX_SIZE as i32 {
                        continue;
                    }
                    (px as usize, py as usize)
                };

                let t_norm = dist / r_f;
                let falloff = if hard {
                    if t_norm < 0.78 { 1.0 } else { (1.0 - t_norm) / 0.22 }
                } else {
                    let s = 1.0 - t_norm;
                    s * s * (3.0 - 2.0 * s)
                };
                if falloff <= 0.001 {
                    continue;
                }

                let idx = uy * TEX_SIZE + ux;
                let n = if props.noise_amt > 0 {
                    (hash2d_u8(ux as i32, uy as i32, 313) as i32 - 128) * (props.noise_amt as i32) / 128
                } else {
                    0
                };

                match channel {
                    Channel::Albedo => {
                        self.albedo[idx] = blend_rgb(self.albedo[idx], pr, pg, pb, falloff);
                    }
                    Channel::Roughness => {
                        self.roughness[idx] = lerp_u8(self.roughness[idx], channel_value, falloff);
                    }
                    Channel::Metallic => {
                        self.metallic[idx] = lerp_u8(self.metallic[idx], channel_value, falloff);
                    }
                    Channel::HeightNormal => {
                        self.height[idx] = lerp_u8(self.height[idx], channel_value, falloff);
                    }
                    Channel::AllPbr => {
                        let rr = (pr as i32 + n).clamp(0, 255) as u8;
                        let gg = (pg as i32 + (n * 3) / 4).clamp(0, 255) as u8;
                        let bb = (pb as i32 + n / 2).clamp(0, 255) as u8;
                        self.albedo[idx] = blend_rgb(self.albedo[idx], rr, gg, bb, falloff);

                        let target_r = (props.roughness as i32 + n / 2).clamp(0, 255) as u8;
                        self.roughness[idx] = lerp_u8(self.roughness[idx], target_r, falloff);

                        let target_m = (props.metallic as i32 - n / 3).clamp(0, 255) as u8;
                        self.metallic[idx] = lerp_u8(self.metallic[idx], target_m, falloff);

                        let base_h = self.height[idx] as i32;
                        let target_h = if preset == MaterialPreset::ScratchEraser {
                            (base_h + props.height_delta as i32).clamp(12, 255) as u8
                        } else {
                            (props.height_target as i32 + n / 2).clamp(0, 255) as u8
                        };
                        self.height[idx] = lerp_u8(self.height[idx], target_h, falloff * 0.85);
                        self.emission[idx] = lerp_u8(self.emission[idx], props.emission, falloff);
                    }
                }
            }
        }
    }

    /// Paint a continuous stroke segment from `(x0, y0)` to `(x1, y1)` with seamless UV wrap support,
    /// then re-bake the tangent-space Sobel normal map if height was affected.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_segment(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        radius: i32,
        hard: bool,
        wrap: bool,
        channel: Channel,
        preset: MaterialPreset,
        custom_albedo: u32,
        channel_value: u8,
    ) {
        if channel == Channel::AllPbr && preset == MaterialPreset::RivetStamp {
            self.stamp_rivet(x1, y1, (radius / 2).clamp(3, 18), wrap);
            self.bake_normal_map();
            return;
        }
        let dx = x1 - x0;
        let dy = y1 - y0;
        let dist = sqrt_f32((dx * dx + dy * dy) as f32);
        let step_px = ((radius as f32) * 0.35).max(1.0);
        let steps = (dist / step_px) as i32;
        let count = steps.max(1);
        for i in 0..=count {
            let t = if count == 0 { 0.0 } else { (i as f32) / (count as f32) };
            let px = (x0 as f32 + (dx as f32) * t + 0.5) as i32;
            let py = (y0 as f32 + (dy as f32) * t + 0.5) as i32;
            self.dab_brush(px, py, radius, hard, wrap, channel, preset, custom_albedo, channel_value);
        }
        if matches!(channel, Channel::HeightNormal | Channel::AllPbr) {
            self.bake_normal_map();
        }
    }

    /// Bake the 256x256 tangent-space OpenGL normal map from `self.height` using a wrap-aware
    /// 3x3 Sobel convolution kernel.
    ///
    /// Flat areas map to `(128, 128, 255)` (`#8080FF`).
    /// Positive `dH/dx` tilts normal `-X` (`R < 128`); positive `dH/dy` (image downward)
    /// tilts normal `+Y` (`G > 128`, standard OpenGL tangent-space convention).
    pub fn bake_normal_map(&mut self) {
        #[inline]
        fn isqrt_u64(n: u64) -> u64 {
            if n <= 1 {
                return n;
            }
            let mut x = 1u64 << ((64 - n.leading_zeros() + 1) >> 1);
            loop {
                let y = (x + n / x) >> 1;
                if y >= x {
                    return x;
                }
                x = y;
            }
        }

        // Pure-integer 3x3 Sobel normal baker (exact OpenGL tangent-space convention, 50x faster on soft-float)
        let str_10 = (self.normal_strength.clamp(1, 3) as i64) * 22;
        const NZ_10: i64 = 2550; // 255.0 * 10
        let flat_px = pack_rgba(128, 128, 255, 255);

        for y in 0..TEX_SIZE {
            let ym = (y + TEX_SIZE - 1) & 255;
            let yp = (y + 1) & 255;
            let row_m = ym * TEX_SIZE;
            let row_0 = y * TEX_SIZE;
            let row_p = yp * TEX_SIZE;

            for x in 0..TEX_SIZE {
                let xm = (x + TEX_SIZE - 1) & 255;
                let xp = (x + 1) & 255;

                let tl = self.height[row_m + xm] as i64;
                let tc = self.height[row_m + x] as i64;
                let tr = self.height[row_m + xp] as i64;
                let ml = self.height[row_0 + xm] as i64;
                let mr = self.height[row_0 + xp] as i64;
                let bl = self.height[row_p + xm] as i64;
                let bc = self.height[row_p + x] as i64;
                let br = self.height[row_p + xp] as i64;

                let gx = (tr + 2 * mr + br) - (tl + 2 * ml + bl);
                let gy = (bl + 2 * bc + br) - (tl + 2 * tc + tr);
                if gx == 0 && gy == 0 {
                    self.normal[row_0 + x] = flat_px;
                    continue;
                }

                let nx = -gx * str_10;
                let ny = gy * str_10;
                let len = isqrt_u64((nx * nx + ny * ny + NZ_10 * NZ_10) as u64).max(1) as i64;

                let r = (((nx * 127) / len) + 128).clamp(0, 255) as u8;
                let g = (((ny * 127) / len) + 128).clamp(0, 255) as u8;
                let b = (((NZ_10 * 127) / len) + 128).clamp(0, 255) as u8;
                self.normal[row_0 + x] = pack_rgba(r, g, b, 255);
            }
        }
    }

    // ========================================================================
    // Procedural Smart Generators (curvature masks, cavity grime, panel grid)
    // ========================================================================

    /// Smart Generator 1: **Edge Wear** — detects convex high-curvature height ridges via
    /// Laplacian + Sobel gradient smart mask and applies chipped bare-metal metallic highlights.
    pub fn apply_smart_edge_wear(&mut self) {
        self.push_undo();
        let h_copy = self.height.clone();
        for y in 0..TEX_SIZE {
            let ym = (y + TEX_SIZE - 1) & 255;
            let yp = (y + 1) & 255;
            for x in 0..TEX_SIZE {
                let xm = (x + TEX_SIZE - 1) & 255;
                let xp = (x + 1) & 255;
                let idx = y * TEX_SIZE + x;

                let c = h_copy[idx] as f32;
                let avg = (h_copy[ym * TEX_SIZE + x] as f32
                    + h_copy[yp * TEX_SIZE + x] as f32
                    + h_copy[y * TEX_SIZE + xm] as f32
                    + h_copy[y * TEX_SIZE + xp] as f32)
                    * 0.25;
                // Convex ridge curvature + edge slope
                let convex = (c - avg).max(0.0);
                let grad = (abs_f32(h_copy[y * TEX_SIZE + xp] as f32 - h_copy[y * TEX_SIZE + xm] as f32)
                    + abs_f32(h_copy[yp * TEX_SIZE + x] as f32 - h_copy[ym * TEX_SIZE + x] as f32))
                    * 0.5;
                let noise = tile_fbm(x, y, TEX_SIZE, 16, 3, 521);
                let mask = clamp_f32(((convex * 0.065 + grad * 0.018) * (0.55 + noise * 0.9)) - 0.14, 0.0, 0.92);
                if mask > 0.02 {
                    self.albedo[idx] = blend_rgb(self.albedo[idx], 224, 232, 240, mask);
                    self.roughness[idx] = lerp_u8(self.roughness[idx], 46, mask);
                    self.metallic[idx] = lerp_u8(self.metallic[idx], 250, mask);
                }
            }
        }
        self.bake_normal_map();
    }

    /// Smart Generator 2: **Grime Noise** — cavity-weighted procedural multi-octave fBM dirt & oil
    /// settling into recessed height grooves (darker warm brown, rougher, non-metallic).
    pub fn apply_smart_grime_noise(&mut self) {
        self.push_undo();
        for y in 0..TEX_SIZE {
            for x in 0..TEX_SIZE {
                let idx = y * TEX_SIZE + x;
                let h = self.height[idx] as f32 / 255.0;
                let cavity = clamp_f32((0.68 - h) * 1.9, 0.0, 1.0);
                let n = tile_fbm(x, y, TEX_SIZE, 8, 4, 809);
                let grime = clamp_f32(n * 0.42 + cavity * (0.35 + n * 0.65) - 0.22, 0.0, 0.85);
                if grime > 0.02 {
                    self.albedo[idx] = blend_rgb(self.albedo[idx], 58, 44, 34, grime);
                    self.roughness[idx] = lerp_u8(self.roughness[idx], 242, grime);
                    self.metallic[idx] = lerp_u8(self.metallic[idx], 24, grime * 0.9);
                    let h_delta = (grime * 12.0) as u8;
                    self.height[idx] = self.height[idx].saturating_sub(h_delta);
                }
            }
        }
        self.bake_normal_map();
    }

    /// Smart Generator 3: **Panel Grid** — overlays a crisp 4x4 seamless armored panel seam grid
    /// with beveled chamfers and recessed micro-fasteners.
    pub fn apply_smart_panel_grid(&mut self) {
        self.push_undo();
        let cell = 64usize;
        for y in 0..TEX_SIZE {
            for x in 0..TEX_SIZE {
                let idx = y * TEX_SIZE + x;
                let lx = x % cell;
                let ly = y % cell;
                let edge = lx.min(cell - 1 - lx).min(ly.min(cell - 1 - ly));
                if edge <= 1 {
                    self.albedo[idx] = blend_rgb(self.albedo[idx], 26, 30, 38, 0.85);
                    self.roughness[idx] = lerp_u8(self.roughness[idx], 225, 0.85);
                    self.metallic[idx] = lerp_u8(self.metallic[idx], 55, 0.75);
                    self.height[idx] = lerp_u8(self.height[idx], 48, 0.90);
                } else if edge <= 3 {
                    self.albedo[idx] = blend_rgb(self.albedo[idx], 210, 220, 232, 0.35);
                    self.roughness[idx] = lerp_u8(self.roughness[idx], 64, 0.4);
                    self.metallic[idx] = lerp_u8(self.metallic[idx], 240, 0.4);
                    self.height[idx] = lerp_u8(self.height[idx], 174, 0.45);
                }
            }
        }
        for gy in 0..4 {
            for gx in 0..4 {
                let bx = (gx * cell) as i32;
                let by = (gy * cell) as i32;
                self.stamp_rivet(bx + 8, by + 8, 3, true);
                self.stamp_rivet(bx + 55, by + 55, 3, true);
            }
        }
        self.bake_normal_map();
    }

    /// Fill active channel (or full material preset in AllPbr mode) across the entire 256x256 map.
    pub fn fill_channel(&mut self, channel: Channel, preset: MaterialPreset, custom_albedo: u32, channel_value: u8) {
        self.push_undo();
        let props = preset.props();
        match channel {
            Channel::Albedo => self.albedo.fill(custom_albedo),
            Channel::Roughness => self.roughness.fill(channel_value),
            Channel::Metallic => self.metallic.fill(channel_value),
            Channel::HeightNormal => {
                self.height.fill(channel_value);
                self.bake_normal_map();
            }
            Channel::AllPbr => {
                self.albedo.fill(props.albedo);
                self.roughness.fill(props.roughness);
                self.metallic.fill(props.metallic);
                self.height.fill(props.height_target);
                self.emission.fill(props.emission);
                self.bake_normal_map();
            }
        }
    }

    pub fn invert_height(&mut self) {
        self.push_undo();
        for h in &mut self.height {
            *h = 255 - *h;
        }
        self.bake_normal_map();
    }

    /// 3x3 wrap-aware Gaussian smooth on the Height map + re-bake normal map.
    pub fn smooth_height(&mut self) {
        self.push_undo();
        let src = self.height.clone();
        for y in 0..TEX_SIZE {
            let ym = (y + TEX_SIZE - 1) & 255;
            let yp = (y + 1) & 255;
            for x in 0..TEX_SIZE {
                let xm = (x + TEX_SIZE - 1) & 255;
                let xp = (x + 1) & 255;
                let sum = src[ym * TEX_SIZE + xm] as u32
                    + 2 * src[ym * TEX_SIZE + x] as u32
                    + src[ym * TEX_SIZE + xp] as u32
                    + 2 * src[y * TEX_SIZE + xm] as u32
                    + 4 * src[y * TEX_SIZE + x] as u32
                    + 2 * src[y * TEX_SIZE + xp] as u32
                    + src[yp * TEX_SIZE + xm] as u32
                    + 2 * src[yp * TEX_SIZE + x] as u32
                    + src[yp * TEX_SIZE + xp] as u32;
                self.height[y * TEX_SIZE + x] = ((sum + 8) >> 4) as u8;
            }
        }
        self.bake_normal_map();
    }

    /// 3x3 wrap-aware unsharp mask on Albedo.
    pub fn sharpen_albedo(&mut self) {
        self.push_undo();
        let src = self.albedo.clone();
        for y in 0..TEX_SIZE {
            let ym = (y + TEX_SIZE - 1) & 255;
            let yp = (y + 1) & 255;
            for x in 0..TEX_SIZE {
                let xm = (x + TEX_SIZE - 1) & 255;
                let xp = (x + 1) & 255;
                let (cr, cg, cb, _) = unpack_rgba(src[y * TEX_SIZE + x]);
                let n1 = unpack_rgba(src[ym * TEX_SIZE + x]);
                let n2 = unpack_rgba(src[yp * TEX_SIZE + x]);
                let n3 = unpack_rgba(src[y * TEX_SIZE + xm]);
                let n4 = unpack_rgba(src[y * TEX_SIZE + xp]);
                let r = (5 * cr as i32 - n1.0 as i32 - n2.0 as i32 - n3.0 as i32 - n4.0 as i32).clamp(0, 255) as u8;
                let g = (5 * cg as i32 - n1.1 as i32 - n2.1 as i32 - n3.1 as i32 - n4.1 as i32).clamp(0, 255) as u8;
                let b = (5 * cb as i32 - n1.2 as i32 - n2.2 as i32 - n3.2 as i32 - n4.2 as i32).clamp(0, 255) as u8;
                self.albedo[y * TEX_SIZE + x] = pack_rgba(r, g, b, 255);
            }
        }
    }

    /// Shift all maps by `(+128, +128)` wrap-around to inspect & paint over seamless tile borders.
    pub fn shift_wrap_half(&mut self) {
        self.push_undo();
        let old_a = self.albedo.clone();
        let old_r = self.roughness.clone();
        let old_m = self.metallic.clone();
        let old_h = self.height.clone();
        let old_e = self.emission.clone();
        for y in 0..TEX_SIZE {
            let sy = (y + 128) & 255;
            for x in 0..TEX_SIZE {
                let sx = (x + 128) & 255;
                let dst = y * TEX_SIZE + x;
                let src = sy * TEX_SIZE + sx;
                self.albedo[dst] = old_a[src];
                self.roughness[dst] = old_r[src];
                self.metallic[dst] = old_m[src];
                self.height[dst] = old_h[src];
                self.emission[dst] = old_e[src];
            }
        }
        self.bake_normal_map();
    }

    // ========================================================================
    // RgbaImage Export Helpers for Industry 4-Map PBR PNG Export
    // ========================================================================

    pub fn albedo_image(&self) -> RgbaImage {
        RgbaImage {
            width: TEX_SIZE as u32,
            height: TEX_SIZE as u32,
            pixels: self.albedo.clone(),
        }
    }

    pub fn roughness_image(&self) -> RgbaImage {
        let mut px = Vec::with_capacity(TEX_PIXELS);
        for &v in &self.roughness {
            px.push(pack_rgba(v, v, v, 255));
        }
        RgbaImage {
            width: TEX_SIZE as u32,
            height: TEX_SIZE as u32,
            pixels: px,
        }
    }

    pub fn metallic_image(&self) -> RgbaImage {
        let mut px = Vec::with_capacity(TEX_PIXELS);
        for &v in &self.metallic {
            px.push(pack_rgba(v, v, v, 255));
        }
        RgbaImage {
            width: TEX_SIZE as u32,
            height: TEX_SIZE as u32,
            pixels: px,
        }
    }

    pub fn normal_image(&self) -> RgbaImage {
        RgbaImage {
            width: TEX_SIZE as u32,
            height: TEX_SIZE as u32,
            pixels: self.normal.clone(),
        }
    }

    /// Sample a 2D visualization pixel for the currently selected channel.
    #[inline]
    pub fn sample_channel_preview(&self, channel: Channel, x: usize, y: usize) -> u32 {
        let idx = Self::idx(x, y);
        match channel {
            Channel::AllPbr => {
                let em = self.emission[idx];
                if em > 0 {
                    let (r, g, b, _) = unpack_rgba(self.albedo[idx]);
                    let boost = em as u16;
                    pack_rgba(
                        (r as u16 + boost / 3).min(255) as u8,
                        (g as u16 + boost / 3).min(255) as u8,
                        (b as u16 + boost / 3).min(255) as u8,
                        255,
                    )
                } else {
                    self.albedo[idx]
                }
            }
            Channel::Albedo => self.albedo[idx],
            Channel::Roughness => {
                let v = self.roughness[idx];
                pack_rgba(v, v, v, 255)
            }
            Channel::Metallic => {
                let v = self.metallic[idx];
                pack_rgba(v, v, v, 255)
            }
            Channel::HeightNormal => self.normal[idx],
        }
    }
}
