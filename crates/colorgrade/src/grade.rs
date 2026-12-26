//! Pure Q12 integer Color Grading Pipeline (`#![deny(clippy::float_arithmetic)]`).
//! Implements photographic Exposure, White Balance (Temperature/Tint), Contrast,
//! Highlights/Shadows recovery, 3-Way Color Wheels (Lift/Gamma/Gain), Monotone
//! Cubic Hermite 5-Point Tone Curve, Saturation, and optional 3D `.cube` LUT pass.

use alloc::{string::String, vec, vec::Vec};
use studio_io::RgbaImage;

use crate::model::{
    ColorWheel, CubeLut, GradeState, PrimaryParam, CURVE_POINTS, LUT_DEFAULT_SIZE, Q12,
};

/// 17-entry exact Q12 table of `2^(k/16)` for `k = 0..=16` (`4096..=8192`).
const EXP2_FRAC_Q12: [i32; 17] = [
    4096, 4277, 4467, 4665, 4871, 5087, 5312, 5547, 5793, 6049, 6317, 6597, 6889, 7194, 7512,
    7845, 8192,
];

/// Compute photographic exposure gain `2^(exposure / 50)` in Q12 (`-100..=100` -> `0.25x..4.0x`).
#[inline]
pub fn exposure_gain_q12(exposure: i16) -> i32 {
    let e = (exposure as i32).clamp(-100, 100);
    // Map e in -100..=100 to stops in Q8: stops_q8 = e * 256 / 50 in -512..=+512
    let stops_q8 = (e * 256) / 50;
    let floor_int = stops_q8 >> 8; // arithmetic shift: -2, -1, 0, 1, 2
    let frac_q8 = stops_q8 - (floor_int << 8); // 0..255
    let idx = (frac_q8 >> 4) as usize; // 0..15
    let sub = frac_q8 & 15; // 0..15
    let a = EXP2_FRAC_Q12[idx];
    let b = EXP2_FRAC_Q12[idx + 1];
    let base = a + (((b - a) * sub + 8) >> 4);
    if floor_int >= 0 {
        base << floor_int
    } else {
        base >> (-floor_int)
    }
}

/// Project color-wheel `(x, y)` vector (`-100..=100`) onto luma-preserving 120° RGB axes.
/// `+X` = Red/Warm, `-X` = Cyan/Teal, `+Y` = Yellow/Green, `-Y` = Blue/Magenta.
/// Returns `(dr, dg, db)` each approximately in `-100..=100`, with `dr + dg + db == 0`.
#[inline]
pub fn wheel_xy_to_rgb_delta(x: i32, y: i32) -> (i32, i32, i32) {
    let dr = x;
    let dg = (-2048 * x + 3547 * y) >> 12;
    let db = (-2048 * x - 3547 * y) >> 12;
    (dr, dg, db)
}

/// Convert a wheel's `(x, y, luma)` into per-channel RGB offsets scaled for display or grading.
#[inline]
pub fn wheel_rgb_offsets(w: ColorWheel) -> [i32; 3] {
    let (dr, dg, db) = wheel_xy_to_rgb_delta(w.x as i32, w.y as i32);
    [dr, dg, db]
}

/// Precomputed integer grading parameters + 257-entry monotone cubic Hermite Tone Curve LUT.
#[derive(Debug, Clone)]
pub struct GradePipeline {
    pub exp_gain: i32,
    pub wb_gain: [i32; 3],
    pub contrast_factor: i32,
    pub highlights: i32,
    pub shadows: i32,
    pub lift_ch: [i32; 3],
    pub gamma_ch: [i32; 3],
    pub gain_ch: [i32; 3],
    pub sat_mul: i32,
    pub curve_lut: Vec<u16>, // 257 entries in 0..=4096 (heap-allocated!)
}

impl GradePipeline {
    pub fn compile(g: &GradeState) -> Self {
        let exp = g.primary(PrimaryParam::Exposure);
        let con = g.primary(PrimaryParam::Contrast) as i32;
        let sat = g.primary(PrimaryParam::Saturation) as i32;
        let temp = g.primary(PrimaryParam::Temperature) as i32;
        let tint = g.primary(PrimaryParam::Tint) as i32;
        let high = g.primary(PrimaryParam::Highlights) as i32;
        let shad = g.primary(PrimaryParam::Shadows) as i32;

        let exp_gain = exposure_gain_q12(exp);
        let wb_gain = [
            (Q12 + temp * 18 + tint * 6).clamp(1536, 7168),
            (Q12 - tint * 15).clamp(1536, 7168),
            (Q12 - temp * 18 + tint * 6).clamp(1536, 7168),
        ];
        let contrast_factor = (Q12 + con * 28).clamp(1024, 7680);

        let lift_d = wheel_rgb_offsets(g.lift);
        let gamma_d = wheel_rgb_offsets(g.gamma);
        let gain_d = wheel_rgb_offsets(g.gain);

        let lift_ch = [
            lift_d[0] * 14 + (g.lift.luma as i32) * 18,
            lift_d[1] * 14 + (g.lift.luma as i32) * 18,
            lift_d[2] * 14 + (g.lift.luma as i32) * 18,
        ];
        let gamma_ch = [
            gamma_d[0] * 16 + (g.gamma.luma as i32) * 20,
            gamma_d[1] * 16 + (g.gamma.luma as i32) * 20,
            gamma_d[2] * 16 + (g.gamma.luma as i32) * 20,
        ];
        let gain_ch = [
            (Q12 + gain_d[0] * 18 + (g.gain.luma as i32) * 24).clamp(1280, 7680),
            (Q12 + gain_d[1] * 18 + (g.gain.luma as i32) * 24).clamp(1280, 7680),
            (Q12 + gain_d[2] * 18 + (g.gain.luma as i32) * 24).clamp(1280, 7680),
        ];

        // Exact 0 at sat=-100 (perfect Noir B&W), 4096 at 0, 8192 at +100.
        let sat_mul = ((100 + sat).clamp(0, 200) * Q12 + 50) / 100;
        let curve_lut = build_tone_curve_lut(&g.curve);

        Self {
            exp_gain,
            wb_gain,
            contrast_factor,
            highlights: high,
            shadows: shad,
            lift_ch,
            gamma_ch,
            gain_ch,
            sat_mul,
            curve_lut,
        }
    }

    #[inline]
    pub fn sample_curve(&self, v12: i32) -> i32 {
        let vc = v12.clamp(0, Q12);
        let idx = (vc >> 4) as usize; // 0..=256
        let frac = vc & 15;
        if idx >= 256 {
            return self.curve_lut[256] as i32;
        }
        let a = self.curve_lut[idx] as i32;
        let b = self.curve_lut[idx + 1] as i32;
        a + (((b - a) * frac + 8) >> 4)
    }

    /// Evaluate the complete color grading pipeline in Q12 (`0..=4096`) with optional 3D LUT.
    #[inline]
    pub fn grade_rgb_q12(
        &self,
        r_in: i32,
        g_in: i32,
        b_in: i32,
        lut: Option<&CubeLut>,
    ) -> (i32, i32, i32) {
        // 1. Exposure + White Balance (Temp / Tint)
        let mut r = ((r_in * self.exp_gain) >> 12).clamp(0, 16_384);
        let mut g = ((g_in * self.exp_gain) >> 12).clamp(0, 16_384);
        let mut b = ((b_in * self.exp_gain) >> 12).clamp(0, 16_384);

        r = ((r * self.wb_gain[0]) >> 12).clamp(0, 8192);
        g = ((g * self.wb_gain[1]) >> 12).clamp(0, 8192);
        b = ((b * self.wb_gain[2]) >> 12).clamp(0, 8192);

        // 2. Contrast around mid-gray pivot (2048)
        r = (2048 + (((r - 2048) * self.contrast_factor) >> 12)).clamp(0, Q12);
        g = (2048 + (((g - 2048) * self.contrast_factor) >> 12)).clamp(0, Q12);
        b = (2048 + (((b - 2048) * self.contrast_factor) >> 12)).clamp(0, Q12);

        // 3. Highlights & Shadows recovery (Rec.709 Luma weighting)
        if self.shadows != 0 || self.highlights != 0 {
            let y = ((871 * r + 2929 * g + 296 * b) >> 12).clamp(0, Q12);
            let inv_y = Q12 - y;
            let w_shad = (inv_y * inv_y) >> 12;
            let w_high = (y * y) >> 12;
            let delta = ((self.shadows * 16 * w_shad) >> 12) + ((self.highlights * 16 * w_high) >> 12);
            r = (r + delta).clamp(0, Q12);
            g = (g + delta).clamp(0, Q12);
            b = (b + delta).clamp(0, Q12);
        }

        // 4. 3-Way Color Wheels: Lift (Shadows) -> Gain (Highlights) -> Gamma (Midtones)
        let mut ch = [r, g, b];
        for i in 0..3 {
            let mut c = ch[i];
            // Lift anchored at white
            c = (c + ((self.lift_ch[i] * (Q12 - c)) >> 12)).clamp(0, Q12);
            // Gain anchored at black
            c = ((c * self.gain_ch[i]) >> 12).clamp(0, Q12);
            // Gamma parabolic midtone bell anchored at black & white
            let mid_w = (4 * c * (Q12 - c)) >> 12;
            c = (c + ((self.gamma_ch[i] * mid_w) >> 12)).clamp(0, Q12);
            // 5. 5-Point Tone Curve
            c = self.sample_curve(c);
            ch[i] = c;
        }
        r = ch[0];
        g = ch[1];
        b = ch[2];

        // 6. Saturation (Rec.709 Luma preserving)
        if self.sat_mul != Q12 {
            let y = (871 * r + 2929 * g + 296 * b) >> 12;
            r = (y + (((r - y) * self.sat_mul) >> 12)).clamp(0, Q12);
            g = (y + (((g - y) * self.sat_mul) >> 12)).clamp(0, Q12);
            b = (y + (((b - y) * self.sat_mul) >> 12)).clamp(0, Q12);
        }

        // 7. Optional external/imported 3D `.cube` LUT trilinear pass
        if let Some(l) = lut {
            let (lr, lg, lb) = l.sample_trilinear(r, g, b);
            r = lr;
            g = lg;
            b = lb;
        }

        (r.clamp(0, Q12), g.clamp(0, Q12), b.clamp(0, Q12))
    }

    #[inline]
    pub fn grade_u8_rgb(&self, r: u8, g: u8, b: u8, lut: Option<&CubeLut>) -> (u8, u8, u8) {
        let r12 = (r as i32 * Q12 + 127) / 255;
        let g12 = (g as i32 * Q12 + 127) / 255;
        let b12 = (b as i32 * Q12 + 127) / 255;
        let (or, og, ob) = self.grade_rgb_q12(r12, g12, b12, lut);
        (
            ((or * 255 + 2048) >> 12).clamp(0, 255) as u8,
            ((og * 255 + 2048) >> 12).clamp(0, 255) as u8,
            ((ob * 255 + 2048) >> 12).clamp(0, 255) as u8,
        )
    }
}

/// Build a 257-entry pure-integer Q12 monotone cubic Hermite Tone Curve LUT
/// interpolating through the 5 control points (`0%, 25%, 50%, 75%, 100%`).
pub fn build_tone_curve_lut(offsets: &[i16; CURVE_POINTS]) -> Vec<u16> {
    let mut y = [0i32; CURVE_POINTS];
    for i in 0..CURVE_POINTS {
        let base = (i as i32) * 1024;
        y[i] = (base + (offsets[i] as i32) * 14).clamp(0, Q12);
    }

    // Secant slopes over uniform spacing h = 1024 (stored in Q12 per segment, i.e. delta_y)
    let mut d = [0i32; CURVE_POINTS - 1];
    for i in 0..(CURVE_POINTS - 1) {
        d[i] = y[i + 1] - y[i];
    }

    // Fritsch-Carlson monotone tangents (scaled by segment width h = 1)
    let mut m = [0i32; CURVE_POINTS];
    m[0] = d[0];
    m[CURVE_POINTS - 1] = d[CURVE_POINTS - 2];
    for i in 1..(CURVE_POINTS - 1) {
        if (d[i - 1] > 0 && d[i] > 0) || (d[i - 1] < 0 && d[i] < 0) {
            m[i] = (d[i - 1] + d[i]) / 2;
        } else {
            m[i] = 0;
        }
    }
    // Enforce overshoot clamp (`|m| <= 3 * |d|`)
    for i in 0..(CURVE_POINTS - 1) {
        let lim = d[i].abs() * 3;
        if d[i] == 0 {
            m[i] = 0;
            m[i + 1] = 0;
        } else {
            m[i] = m[i].clamp(-lim, lim);
            m[i + 1] = m[i + 1].clamp(-lim, lim);
        }
    }

    let mut lut = vec![0u16; 257];
    for i in 0..=256 {
        if i == 256 {
            lut[i] = y[4].clamp(0, Q12) as u16;
            continue;
        }
        let seg = (i / 64).min(3);
        let t_q12 = ((i - seg * 64) as i32) * 64; // 0..4096 over 64 steps
        let t2 = (t_q12 * t_q12) >> 12;
        let t3 = (t2 * t_q12) >> 12;

        // Hermite basis functions in Q12
        let h00 = 2 * t3 - 3 * t2 + Q12;
        let h10 = t3 - 2 * t2 + t_q12;
        let h01 = -2 * t3 + 3 * t2;
        let h11 = t3 - t2;

        let val = (h00 as i64 * y[seg] as i64
            + h10 as i64 * m[seg] as i64
            + h01 as i64 * y[seg + 1] as i64
            + h11 as i64 * m[seg + 1] as i64)
            >> 12;
        lut[i] = val.clamp(0, Q12 as i64) as u16;
    }
    lut
}

/// Apply the compiled grading pipeline to an entire `RgbaImage` into `dst` (same dimensions).
pub fn apply_grade_to_image(
    src: &RgbaImage,
    dst: &mut RgbaImage,
    pipe: &GradePipeline,
    lut: Option<&CubeLut>,
    bypass: bool,
) {
    if dst.width != src.width || dst.height != src.height {
        *dst = RgbaImage {
            width: src.width,
            height: src.height,
            pixels: vec![0; src.pixels.len()],
        };
    }
    if bypass {
        dst.pixels.copy_from_slice(&src.pixels);
        return;
    }
    for (s_px, d_px) in src.pixels.iter().zip(dst.pixels.iter_mut()) {
        let (r, g, b, a) = RgbaImage::unpack(*s_px);
        let (nr, ng, nb) = pipe.grade_u8_rgb(r, g, b, lut);
        *d_px = RgbaImage::pack(nr, ng, nb, a);
    }
}

/// Bake the current grading pipeline (including optional loaded 3D LUT) into a
/// standard `17 × 17 × 17` (`4,913`-entry) Adobe/DaVinci `.cube` 3D LUT in R-fastest order.
pub fn bake_cube_lut(
    grade: &GradeState,
    extra_lut: Option<&CubeLut>,
    size: usize,
    title: &str,
) -> CubeLut {
    let sz = size.clamp(2, 33);
    let pipe = GradePipeline::compile(grade);
    let denom = (sz - 1) as i32;
    let mut data = Vec::with_capacity(sz * sz * sz);

    for ib in 0..sz {
        let b12 = (ib as i32 * Q12 + denom / 2) / denom;
        for ig in 0..sz {
            let g12 = (ig as i32 * Q12 + denom / 2) / denom;
            for ir in 0..sz {
                let r12 = (ir as i32 * Q12 + denom / 2) / denom;
                let (or, og, ob) = pipe.grade_rgb_q12(r12, g12, b12, extra_lut);
                data.push([or as u16, og as u16, ob as u16]);
            }
        }
    }

    CubeLut {
        title: String::from(title),
        size: sz,
        domain_min: [0, 0, 0],
        domain_max: [Q12, Q12, Q12],
        data,
    }
}

/// Convenience helper for baking a default `17x17x17` LUT.
pub fn bake_default_cube_lut(grade: &GradeState, extra_lut: Option<&CubeLut>) -> CubeLut {
    let title = alloc::format!("ColorGrade {}", grade.preset_label());
    bake_cube_lut(grade, extra_lut, LUT_DEFAULT_SIZE, &title)
}
