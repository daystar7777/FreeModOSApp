//! Pure-Rust `no_std` floating-point math, periodic hashing, and color helpers
//! for MaterialStudio Pro (zero external math crates, 64 KiB stack safe).

pub const PI: f32 = core::f32::consts::PI;
pub const TAU: f32 = core::f32::consts::TAU;
pub const FRAC_PI_2: f32 = core::f32::consts::FRAC_PI_2;

#[inline]
pub fn fabsf(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7FFF_FFFF)
}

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

#[inline]
pub fn fractf(x: f32) -> f32 {
    x - floorf(x)
}

#[inline]
pub fn clamp01(x: f32) -> f32 {
    if x <= 0.0 {
        0.0
    } else if x >= 1.0 {
        1.0
    } else {
        x
    }
}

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

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn smoothstep(t: f32) -> f32 {
    let c = clamp01(t);
    c * c * (3.0 - 2.0 * c)
}

#[inline]
pub fn smootherstep(t: f32) -> f32 {
    let c = clamp01(t);
    c * c * c * (c * (c * 6.0 - 15.0) + 10.0)
}

/// Pure-Rust IEEE-754 `sqrtf` with 3 Newton-Raphson iterations (~24-bit precision).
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

#[inline]
pub fn cosf(x: f32) -> f32 {
    sinf(x + FRAC_PI_2)
}

/// Pure-Rust `atan2f` via octant reduction + rational minimax approximation (< 0.0005 rad error).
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

#[inline]
pub fn asinf(x: f32) -> f32 {
    let c = clampf(x, -1.0, 1.0);
    atan2f(c, sqrtf(clampf(1.0 - c * c, 0.0, 1.0)))
}

#[inline]
pub fn pow5(x: f32) -> f32 {
    let x2 = x * x;
    x2 * x2 * x
}

/// Fast, smooth `pow(base, exp)` for `base > 0` via exact integer square/cube or exp2(exp * log2).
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

/// Deterministic float in `[0.0, 1.0)` from `(ix, iy, seed)`.
#[inline]
pub fn hash2_f32(ix: i32, iy: i32, seed: u32) -> f32 {
    (hash2_u32(ix, iy, seed) >> 8) as f32 * (1.0 / 16_777_216.0)
}

#[inline]
pub fn u8_from_f32(v: f32) -> u8 {
    let c = clamp01(v);
    (c * 255.0 + 0.5) as u8
}

#[inline]
pub fn rgb_u32_to_f32(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xFF) as f32 * (1.0 / 255.0),
        ((rgb >> 8) & 0xFF) as f32 * (1.0 / 255.0),
        (rgb & 0xFF) as f32 * (1.0 / 255.0),
    ]
}

#[inline]
pub fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

#[inline]
pub fn luma(c: [f32; 3]) -> f32 {
    clamp01(0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2])
}

#[inline]
pub fn normalize3(x: f32, y: f32, z: f32) -> [f32; 3] {
    let len2 = x * x + y * y + z * z;
    if len2 <= 1e-12 {
        return [0.0, 0.0, 1.0];
    }
    let inv = 1.0 / sqrtf(len2);
    [x * inv, y * inv, z * inv]
}

#[inline]
pub fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
