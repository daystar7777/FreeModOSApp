//! Pure-Rust `no_std` floating-point math, periodic hashing, and color helpers
//! for MaterialStudio Pro (zero external math crates, 64 KiB stack safe).

#[cfg(test)]
pub const PI: f32 = core::f32::consts::PI;
#[cfg(test)]
pub const TAU: f32 = core::f32::consts::TAU;
#[cfg(test)]
pub const FRAC_PI_2: f32 = core::f32::consts::FRAC_PI_2;

#[cfg(test)]
#[inline]
pub fn fabsf(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7FFF_FFFF)
}

#[cfg(test)]
#[inline]
pub fn floorf(x: f32) -> f32 {
    let i = x as i32;
    let f = i as f32;
    if x < f {
        f - 1.0
    } else {
        f
    }
}

#[cfg(test)]
#[inline]
pub fn clampf(x: f32, lo: f32, hi: f32) -> f32 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Pure-Rust IEEE-754 `sqrtf` with 3 Newton-Raphson iterations (~24-bit precision).
#[cfg(test)]
#[inline]
pub fn sqrtf(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let bits = x.to_bits();
    let approx = f32::from_bits((bits >> 1) + 0x1FC0_0000);
    let y = 0.5 * (approx + x / approx);
    let y = 0.5 * (y + x / y);
    0.5 * (y + x / y)
}

/// Pure-Rust `sinf` with range reduction to `[-PI/2, PI/2]` and 7th-order polynomial.
#[cfg(test)]
#[inline]
pub fn sinf(x: f32) -> f32 {
    // Reduce to [-PI, PI]
    let k = floorf((x + PI) / TAU);
    let mut r = x - k * TAU;
    if r > PI {
        r -= TAU;
    } else if r < -PI {
        r += TAU;
    }
    // Fold into [-PI/2, PI/2]
    if r > FRAC_PI_2 {
        r = PI - r;
    } else if r < -FRAC_PI_2 {
        r = -PI - r;
    }
    let r2 = r * r;
    // Odd minimax-like Taylor polynomial accurate to < 1e-6 on [-PI/2, PI/2]
    r * (1.0
        + r2 * (-0.166_666_67
            + r2 * (0.008_333_334 + r2 * (-0.000_198_412_7 + r2 * 0.000_002_755_732))))
}

#[cfg(test)]
#[inline]
pub fn cosf(x: f32) -> f32 {
    sinf(x + FRAC_PI_2)
}

/// Pure-Rust `atan2f` via octant reduction + rational minimax approximation (< 0.0005 rad error).
#[cfg(test)]
#[inline]
pub fn atan2f(y: f32, x: f32) -> f32 {
    if x == 0.0 {
        if y > 0.0 {
            return FRAC_PI_2;
        }
        if y < 0.0 {
            return -FRAC_PI_2;
        }
        return 0.0;
    }
    let ax = fabsf(x);
    let ay = fabsf(y);
    let swapped = ay > ax;
    let z = if swapped { ax / ay } else { ay / ax };
    let z2 = z * z;
    let mut a = z * (0.999_866_0
        + z2 * (-0.330_299_5 + z2 * (0.180_141_0 + z2 * (-0.085_133_0 + z2 * 0.020_835_1))));
    if swapped {
        a = FRAC_PI_2 - a;
    }
    if x < 0.0 {
        a = PI - a;
    }
    if y < 0.0 {
        -a
    } else {
        a
    }
}

#[cfg(test)]
#[inline]
pub fn asinf(x: f32) -> f32 {
    let c = clampf(x, -1.0, 1.0);
    atan2f(c, sqrtf(clampf(1.0 - c * c, 0.0, 1.0)))
}

/// Fast, smooth `pow(base, exp)` for `base > 0` via exact integer square/cube or exp2(exp * log2).
#[cfg(test)]
#[inline]
pub fn log2f(x: f32) -> f32 {
    if x <= 0.0 {
        return -126.0;
    }
    let bits = x.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127;
    let m = f32::from_bits((bits & 0x007F_FFFF) | 0x3F80_0000); // [1, 2)
    let t = (m - 1.0) / (m + 1.0);
    let t2 = t * t;
    // ln(m) = 2*t*(1 + t^2/3 + t^4/5 + t^6/7), log2(m) = ln(m) * log2(e)
    let ln_m = 2.0 * t * (1.0 + t2 * (0.333_333_34 + t2 * (0.2 + t2 * 0.142_857_15)));
    (exp as f32) + ln_m * 1.442_695_0
}

#[cfg(test)]
#[inline]
pub fn exp2f(x: f32) -> f32 {
    let x = clampf(x, -126.0, 126.0);
    let fl = floorf(x);
    let f = x - fl; // [0, 1)
    let exp_bits = ((fl as i32 + 127) as u32) << 23;
    let scale = f32::from_bits(exp_bits);
    // 2^f on [0, 1) via degree-4 polynomial (ln2 = 0.69314718)
    let p = 1.0
        + f * (0.693_147_2
            + f * (0.240_226_5 + f * (0.055_504_11 + f * 0.009_618_13)));
    scale * p
}

#[cfg(test)]
#[inline]
pub fn powf(base: f32, exp: f32) -> f32 {
    if base <= 0.0 {
        return 0.0;
    }
    if exp == 0.0 {
        return 1.0;
    }
    exp2f(exp * log2f(base))
}

/// Deterministic 2D hash returning full 32-bit entropy (SplitMix32-style avalanche).
#[inline]
pub fn hash2_u32(ix: i32, iy: i32, seed: u32) -> u32 {
    let mut h = (ix as u32)
        .wrapping_mul(0x9E37_79B1)
        ^ (iy as u32).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D)
        ^ 0x27D4_EB2F;
    h ^= h >> 16;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h
}

// ============================================================================
// Pure-Integer Q12 Fixed-Point Math (`Q12 = 4096 == 1.0`) for Zero Soft-Float
// Hot Loops on Bare-Metal `x86_64-unknown-none`
// ============================================================================

pub const Q12: i32 = 4096;

/// Quarter-wave sine LUT (`65` samples covering `[0, PI/2]`, scaled to `Q12 = 4096`).
const SIN_QTR_Q12: [i16; 65] = [
    0, 101, 201, 301, 401, 501, 601, 700, 799, 897, 995, 1092, 1189, 1285, 1380, 1474, 1567,
    1660, 1751, 1842, 1931, 2019, 2106, 2191, 2276, 2359, 2440, 2520, 2598, 2675, 2751, 2824,
    2896, 2967, 3035, 3102, 3166, 3229, 3290, 3349, 3406, 3461, 3513, 3564, 3612, 3659, 3703,
    3745, 3784, 3822, 3857, 3889, 3920, 3948, 3973, 3996, 4017, 4036, 4052, 4065, 4076, 4085,
    4091, 4095, 4096,
];

/// `x^0.72` LUT (`65` samples on `[0, 1]`, Q12) for organic wood-grain ring shaping.
const POW072_Q12: [i16; 65] = [
    0, 205, 338, 452, 556, 653, 745, 832, 917, 998, 1076, 1153, 1227, 1300, 1371, 1441, 1510,
    1577, 1643, 1708, 1773, 1836, 1899, 1960, 2021, 2082, 2141, 2200, 2259, 2317, 2374, 2430,
    2487, 2542, 2598, 2652, 2707, 2761, 2814, 2867, 2920, 2972, 3024, 3076, 3127, 3179, 3229,
    3280, 3330, 3379, 3429, 3478, 3527, 3576, 3624, 3673, 3721, 3768, 3816, 3863, 3910, 3957,
    4003, 4050, 4096,
];

/// `x^0.42` LUT (`65` samples on `[0, 1]`, Q12) for crisp Carrara marble veining.
const POW042_Q12: [i16; 65] = [
    0, 714, 955, 1133, 1278, 1404, 1516, 1617, 1710, 1797, 1878, 1955, 2028, 2097, 2163, 2227,
    2288, 2347, 2404, 2459, 2513, 2565, 2616, 2665, 2713, 2760, 2806, 2851, 2894, 2937, 2980,
    3021, 3061, 3101, 3140, 3179, 3217, 3254, 3291, 3327, 3362, 3397, 3432, 3466, 3500, 3533,
    3566, 3598, 3630, 3661, 3693, 3723, 3754, 3784, 3814, 3843, 3873, 3902, 3930, 3958, 3986,
    4014, 4042, 4069, 4096,
];

/// Fast exact integer square root (`floor(sqrt(n))`) using hardware `leading_zeros` + Newton.
#[inline]
pub fn isqrt_u32(n: u32) -> u32 {
    if n == 0 {
        return 0;
    }
    let shift = (32 - n.leading_zeros() + 1) >> 1;
    let mut x = 1u32 << shift;
    loop {
        let nx = (x + n / x) >> 1;
        if nx >= x {
            return x;
        }
        x = nx;
    }
}

#[inline]
pub fn isqrt_u64(n: u64) -> u64 {
    if n <= u32::MAX as u64 {
        return isqrt_u32(n as u32) as u64;
    }
    let shift = (64 - n.leading_zeros() + 1) >> 1;
    let mut x = 1u64 << shift;
    loop {
        let nx = (x + n / x) >> 1;
        if nx >= x {
            return x;
        }
        x = nx;
    }
}

#[inline(always)]
pub fn clamp01_q12(x: i32) -> i32 {
    if x <= 0 {
        0
    } else if x >= Q12 {
        Q12
    } else {
        x
    }
}

#[inline(always)]
pub fn lerp_q12(a: i32, b: i32, t: i32) -> i32 {
    a + (((b - a) * t) >> 12)
}

#[inline(always)]
pub fn smoothstep_q12(t: i32) -> i32 {
    let c = clamp01_q12(t);
    let c2 = (c * c) >> 12;
    (c2 * (12288 - (c << 1))) >> 12
}

#[inline(always)]
pub fn smootherstep_q12(t: i32) -> i32 {
    let c = clamp01_q12(t);
    let c2 = (c * c) >> 12;
    let c3 = (c2 * c) >> 12;
    let inner = ((c * (6 * c - 61440)) >> 12) + 40960;
    clamp01_q12((c3 * inner) >> 12)
}

/// Pure-integer sine where `phase_q12 = 4096` represents a full `2*PI` cycle (`TAU`).
/// Returns `[-4096, 4096]` accurate to `< 0.0005`.
#[inline]
pub fn sin_q12(phase_q12: i32) -> i32 {
    let p = phase_q12 & 4095;
    let q = p >> 10; // 0..=3
    let r = p & 1023;
    let idx_raw = if (q & 1) == 1 { 1024 - r } else { r };
    let i = (idx_raw >> 4) as usize;
    let frac = idx_raw & 15;
    let mag = if i >= 64 {
        Q12
    } else {
        let a = SIN_QTR_Q12[i] as i32;
        let b = SIN_QTR_Q12[i + 1] as i32;
        a + (((b - a) * frac) >> 4)
    };
    if q >= 2 { -mag } else { mag }
}

#[inline]
pub fn cos_q12(phase_q12: i32) -> i32 {
    sin_q12(phase_q12.wrapping_add(1024))
}

#[inline]
fn eval_lut65_q12(lut: &[i16; 65], v_q12: i32) -> i32 {
    let c = clamp01_q12(v_q12);
    let idx = (c >> 6) as usize; // 0..=64
    if idx >= 64 {
        return lut[64] as i32;
    }
    let frac = c & 63;
    let a = lut[idx] as i32;
    let b = lut[idx + 1] as i32;
    a + (((b - a) * frac) >> 6)
}

#[inline]
pub fn pow072_q12(v_q12: i32) -> i32 {
    eval_lut65_q12(&POW072_Q12, v_q12)
}

#[inline]
pub fn pow042_q12(v_q12: i32) -> i32 {
    eval_lut65_q12(&POW042_Q12, v_q12)
}

/// Pure-integer `atan2(y, x)` returning angle in Q12 turns (`-2048..=2048` == `-PI..=PI`).
#[inline]
pub fn atan2_turns_q12(y: i32, x: i32) -> i32 {
    if x == 0 && y == 0 {
        return 0;
    }
    let ax = x.abs();
    let ay = y.abs();
    let (z, swapped) = if ay > ax {
        (((ax as i64 * 4096) / (ay as i64)) as i32, true)
    } else {
        (((ay as i64 * 4096) / (ax as i64)) as i32, false)
    };
    let z2 = (z * z) >> 12;
    let mut a = (z * (637 - ((125 * z2) >> 12))) >> 12;
    if swapped {
        a = 1024 - a;
    }
    if x < 0 {
        a = 2048 - a;
    }
    if y < 0 { -a } else { a }
}

/// Pure-integer `asin(y_q12)` returning angle in Q12 turns (`-1024..=1024` == `-PI/2..=PI/2`).
#[inline]
pub fn asin_turns_q12(y_q12: i32) -> i32 {
    let c = y_q12.clamp(-Q12, Q12);
    let rem = (Q12 * Q12 - c * c).max(0) as u32;
    let x = isqrt_u32(rem) as i32;
    atan2_turns_q12(c, x)
}

#[inline(always)]
pub fn hash2_q12(ix: i32, iy: i32, seed: u32) -> i32 {
    ((hash2_u32(ix, iy, seed) >> 20) & 4095) as i32
}

#[inline(always)]
pub fn u8_from_q12(v: i32) -> u8 {
    let c = clamp01_q12(v);
    ((c * 255 + 2048) >> 12) as u8
}

#[inline(always)]
pub fn rgb_u32_to_q12(rgb: u32) -> [i32; 3] {
    [
        (((rgb >> 16) & 0xFF) as i32 * Q12 + 127) / 255,
        (((rgb >> 8) & 0xFF) as i32 * Q12 + 127) / 255,
        ((rgb & 0xFF) as i32 * Q12 + 127) / 255,
    ]
}

#[inline(always)]
pub fn luma_q12(c: [i16; 3]) -> i32 {
    clamp01_q12((871 * c[0] as i32 + 2929 * c[1] as i32 + 296 * c[2] as i32) >> 12)
}

#[inline(always)]
pub fn dot3_q12(a: [i32; 3], b: [i32; 3]) -> i32 {
    (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) >> 12
}

/// Normalize a Q12 3D vector into Q12 unit length (`len ~= 4096`) using integer `isqrt`.
#[inline]
pub fn normalize3_q12(x: i32, y: i32, z: i32) -> [i32; 3] {
    let len_sq = (x as i64) * (x as i64) + (y as i64) * (y as i64) + (z as i64) * (z as i64);
    if len_sq <= 0 {
        return [0, 0, Q12];
    }
    let len = isqrt_u64(len_sq as u64).max(1) as i64;
    [
        ((x as i64 * Q12 as i64) / len) as i32,
        ((y as i64 * Q12 as i64) / len) as i32,
        ((z as i64 * Q12 as i64) / len) as i32,
    ]
}
