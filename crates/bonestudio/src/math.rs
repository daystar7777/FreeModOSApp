//! Pure fixed-point integer math and fast trigonometric LUTs for BoneStudio Pro.
//!
//! Zero floating-point arithmetic anywhere — guarantees < 5 ms redraws even on
//! bare-metal `x86_64-unknown-none` without hardware FPU overhead.
//!
//! Conventions:
//! - Spatial fixed-point: `Q10` (`FP_ONE = 1024` = 1.0 pixel) stored in `i32`.
//! - Angles: centidegrees (`100` = 1.00°, `9000` = 90.00°, `36000` = 360.00°),
//!   normalized to `[-18000, +18000]`.
//! - Trig outputs (`sin_q14`, `cos_q14`): `Q14` (`TRIG_ONE = 16384` = 1.0).

use alloc::{format, string::String};

pub const FP_SHIFT: i32 = 10;
pub const FP_ONE: i32 = 1 << FP_SHIFT; // 1024

pub const TRIG_SHIFT: i32 = 14;
pub const TRIG_ONE: i32 = 1 << TRIG_SHIFT; // 16384

pub const CDEG_90: i32 = 9_000;
pub const CDEG_180: i32 = 18_000;
pub const CDEG_360: i32 = 36_000;

/// Quarter-wave sine table for `0°..=90°` in `1°` steps, scaled by `16384` (`Q14`).
const SIN_Q14: [i32; 91] = [
    0, 286, 572, 857, 1143, 1428, 1713, 1997, 2280, 2563, 2845, 3126, 3406, 3686, 3964, 4240, 4516,
    4790, 5063, 5334, 5604, 5872, 6138, 6402, 6664, 6924, 7182, 7438, 7692, 7943, 8192, 8438, 8682,
    8923, 9162, 9397, 9630, 9860, 10087, 10311, 10531, 10749, 10963, 11174, 11381, 11585, 11786,
    11982, 12176, 12365, 12551, 12733, 12911, 13085, 13255, 13421, 13583, 13741, 13894, 14044,
    14189, 14330, 14466, 14598, 14726, 14849, 14968, 15082, 15191, 15296, 15396, 15491, 15582,
    15668, 15749, 15826, 15897, 15964, 16026, 16083, 16135, 16182, 16225, 16262, 16294, 16322,
    16344, 16362, 16374, 16382, 16384,
];

/// First-octant `atan(i / 64)` table in centidegrees (`0..=4500`).
const ATAN_CDEG: [i32; 65] = [
    0, 90, 179, 268, 358, 447, 536, 624, 713, 800, 888, 975, 1062, 1148, 1234, 1319, 1404, 1488,
    1571, 1653, 1735, 1817, 1897, 1977, 2056, 2134, 2211, 2287, 2363, 2438, 2511, 2584, 2657, 2728,
    2798, 2867, 2936, 3003, 3070, 3136, 3201, 3264, 3327, 3390, 3451, 3511, 3571, 3629, 3687, 3744,
    3800, 3855, 3909, 3963, 4016, 4067, 4119, 4169, 4218, 4267, 4315, 4363, 4409, 4455, 4500,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vec2Fp {
    pub x: i32,
    pub y: i32,
}

impl Vec2Fp {
    #[inline]
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub const fn from_px(px_x: i32, px_y: i32) -> Self {
        Self {
            x: px_x << FP_SHIFT,
            y: px_y << FP_SHIFT,
        }
    }

    #[cfg(test)]
    #[inline]
    pub const fn to_px(self) -> (i32, i32) {
        (fp_round_px(self.x), fp_round_px(self.y))
    }
}

#[inline]
pub const fn px_to_fp(px: i32) -> i32 {
    px << FP_SHIFT
}

#[inline]
pub const fn fp_round_px(fp: i32) -> i32 {
    if fp >= 0 {
        (fp + (FP_ONE >> 1)) >> FP_SHIFT
    } else {
        -(((-fp) + (FP_ONE >> 1)) >> FP_SHIFT)
    }
}

/// Normalize centidegrees to `(-18000, +18000]`.
#[inline]
pub const fn normalize_cdeg(cdeg: i32) -> i32 {
    let mut a = cdeg % CDEG_360;
    if a > CDEG_180 {
        a -= CDEG_360;
    } else if a <= -CDEG_180 {
        a += CDEG_360;
    }
    a
}

/// Exact `sin(cdeg)` in `Q14` (`[-16384, +16384]`) via quarter-wave LUT + linear interpolation.
#[inline]
pub fn sin_q14(cdeg: i32) -> i32 {
    let mut a = cdeg % CDEG_360;
    if a < 0 {
        a += CDEG_360;
    }
    let (neg, q) = if a <= CDEG_90 {
        (false, a)
    } else if a <= CDEG_180 {
        (false, CDEG_180 - a)
    } else if a <= 27_000 {
        (true, a - CDEG_180)
    } else {
        (true, CDEG_360 - a)
    };

    let deg = (q / 100) as usize;
    let rem = q % 100;
    let v = if deg >= 90 {
        SIN_Q14[90]
    } else {
        let a0 = SIN_Q14[deg];
        let a1 = SIN_Q14[deg + 1];
        a0 + ((a1 - a0) * rem + 50) / 100
    };
    if neg { -v } else { v }
}

/// Exact `cos(cdeg)` in `Q14` (`[-16384, +16384]`).
#[inline]
pub fn cos_q14(cdeg: i32) -> i32 {
    sin_q14(cdeg + CDEG_90)
}

/// Exact integer square root `floor(sqrt(n))` for `u64`.
#[inline]
pub fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    // Initial bit-shift upper estimate
    let shift = (64 - n.leading_zeros()).div_ceil(2);
    let mut x = 1u64 << shift;
    loop {
        let nx = (x + n / x) >> 1;
        if nx >= x {
            return x;
        }
        x = nx;
    }
}

/// Integer `atan2(y, x)` returning centidegrees in `[-18000, +18000]` with `< 0.03°` error.
pub fn atan2_cdeg(y: i64, x: i64) -> i32 {
    if x == 0 && y == 0 {
        return 0;
    }
    let ax = y.unsigned_abs();
    let bx = x.unsigned_abs();
    let (min_v, max_v, swapped) = if ax <= bx { (ax, bx, false) } else { (bx, ax, true) };

    // Map ratio min_v / max_v to [0, 64 * 1024] for LUT interpolation
    // Scale down if max_v is very large so `min_v * 65536` never overflows u64.
    let (mn, mx) = if max_v > (1u64 << 44) {
        (min_v >> 20, (max_v >> 20).max(1))
    } else {
        (min_v, max_v.max(1))
    };
    let scaled = ((mn << 16) + (mx >> 1)) / mx; // 0..=65536
    let idx = ((scaled >> 10) as usize).min(64);
    let frac = (scaled & 1023) as i32;
    let base = if idx >= 64 {
        ATAN_CDEG[64]
    } else {
        let a0 = ATAN_CDEG[idx];
        let a1 = ATAN_CDEG[idx + 1];
        a0 + ((a1 - a0) * frac + 512) / 1024
    };

    let q1 = if swapped { CDEG_90 - base } else { base };
    let angle = match (x >= 0, y >= 0) {
        (true, true) => q1,
        (false, true) => CDEG_180 - q1,
        (false, false) => -(CDEG_180 - q1),
        (true, false) => -q1,
    };
    normalize_cdeg(angle)
}

/// Integer `acos(c_q14)` where `c_q14` is in `[-16384, +16384]`, returning `0..=18000` cdeg.
pub fn acos_q14_cdeg(c_q14: i32) -> i32 {
    let c = c_q14.clamp(-TRIG_ONE, TRIG_ONE) as i64;
    let one_sq = (TRIG_ONE as i64) * (TRIG_ONE as i64);
    let s_sq = (one_sq - c * c).max(0) as u64;
    let s = isqrt_u64(s_sq) as i64;
    atan2_cdeg(s, c).clamp(0, CDEG_180)
}

/// Rotate local vector `(lx, ly)` (in `Q10`) by `cdeg` and scale by `scale_pct / 100`.
#[inline]
pub fn rotate_scale_fp(lx: i32, ly: i32, cdeg: i32, scale_pct: i32) -> Vec2Fp {
    let cs = cos_q14(cdeg) as i64;
    let sn = sin_q14(cdeg) as i64;
    let sx = (lx as i64) * (scale_pct as i64) / 100;
    let sy = (ly as i64) * (scale_pct as i64) / 100;
    let rx = (sx * cs - sy * sn) >> TRIG_SHIFT;
    let ry = (sx * sn + sy * cs) >> TRIG_SHIFT;
    Vec2Fp::new(rx as i32, ry as i32)
}

/// Linear interpolation with `t_q12` in `[0, 4096]`.
#[inline]
pub fn lerp_q12(a: i32, b: i32, t_q12: i32) -> i32 {
    let t = t_q12.clamp(0, 4096) as i64;
    (a as i64 + (((b as i64 - a as i64) * t + 2048) >> 12)) as i32
}

/// Smoothstep `3t^2 - 2t^3` for `t_q12` in `[0, 4096]`, returning `Q12` in `[0, 4096]`.
#[inline]
pub fn ease_in_out_q12(t_q12: i32) -> i32 {
    let t = t_q12.clamp(0, 4096) as i64;
    let t2 = (t * t) >> 12;
    let t3 = (t2 * t) >> 12;
    (3 * t2 - 2 * t3).clamp(0, 4096) as i32
}

/// Shortest-arc angle interpolation in centidegrees with `t_q12` in `[0, 4096]`.
#[inline]
pub fn lerp_angle_cdeg(a: i32, b: i32, t_q12: i32) -> i32 {
    let diff = normalize_cdeg(b - a);
    normalize_cdeg(a + (((diff as i64) * (t_q12.clamp(0, 4096) as i64) + 2048) >> 12) as i32)
}

/// Distance in `Q10` fixed-point pixels between two `Vec2Fp` points.
#[inline]
pub fn dist_fp(a: Vec2Fp, b: Vec2Fp) -> i32 {
    let dx = (b.x as i64) - (a.x as i64);
    let dy = (b.y as i64) - (a.y as i64);
    let d2 = (dx * dx + dy * dy) as u64;
    isqrt_u64(d2) as i32
}

/// Format a value scaled by 100 (e.g. centidegrees or `100 = 1.00`) as clean JSON number.
pub fn fmt_hundredths(v: i32) -> String {
    let neg = v < 0;
    let abs = v.unsigned_abs();
    let whole = abs / 100;
    let frac = abs % 100;
    if frac == 0 {
        if neg && whole > 0 {
            format!("-{whole}")
        } else {
            format!("{whole}")
        }
    } else if frac % 10 == 0 {
        let d1 = frac / 10;
        if neg { format!("-{whole}.{d1}") } else { format!("{whole}.{d1}") }
    } else if neg {
        format!("-{whole}.{frac:02}")
    } else {
        format!("{whole}.{frac:02}")
    }
}

/// Format `Q10` fixed-point pixel value to clean JSON decimal (2 decimal places).
pub fn fmt_fp_px(fp: i32) -> String {
    let hundredths = ((fp as i64) * 100 + if fp >= 0 { 512 } else { -512 }) / (FP_ONE as i64);
    fmt_hundredths(hundredths as i32)
}

/// Format frame time `frame / fps` as clean JSON seconds (up to 4 decimals).
pub fn fmt_frame_time(frame: u8, fps: u8) -> String {
    let denom = (fps.max(1)) as u32;
    let num = (frame as u32) * 10_000;
    let scaled = (num + denom / 2) / denom;
    let whole = scaled / 10_000;
    let frac = scaled % 10_000;
    if frac == 0 {
        format!("{whole}")
    } else {
        let mut s = format!("{whole}.{frac:04}");
        while s.ends_with('0') {
            s.pop();
        }
        s
    }
}
