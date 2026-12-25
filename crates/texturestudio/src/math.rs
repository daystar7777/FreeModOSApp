//! Pure-Rust `no_std` math helpers (`sin`, `cos`, `sqrt`, `atan2`, `asin`, `Vec3`,
//! and deterministic wrap-aware procedural noise) for TextureStudio Pro.
//!
//! Zero external math dependencies (`libm`-free), safe on both host and bare-metal
//! `x86_64-unknown-none`.

pub const PI: f32 = core::f32::consts::PI;
pub const TAU: f32 = core::f32::consts::TAU;
pub const FRAC_PI_2: f32 = core::f32::consts::FRAC_PI_2;

#[cfg(test)]
#[inline]
pub fn abs_f32(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

#[cfg(test)]
#[inline]
pub fn clamp_f32(x: f32, lo: f32, hi: f32) -> f32 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

#[cfg(test)]
#[inline]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn floor_f32(x: f32) -> f32 {
    let i = x as i32 as f32;
    if x < i { i - 1.0 } else { i }
}

#[cfg(test)]
#[inline]
pub fn fract_f32(x: f32) -> f32 {
    x - floor_f32(x)
}

#[cfg(test)]
#[inline]
pub fn sqrt_f32(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    // Fast IEEE-754 bit-level initial guess + 4 Newton-Raphson iterations (~24-bit accuracy).
    let mut g = f32::from_bits((x.to_bits() >> 1) + 0x1fc0_0000);
    g = 0.5 * (g + x / g);
    g = 0.5 * (g + x / g);
    g = 0.5 * (g + x / g);
    g = 0.5 * (g + x / g);
    g
}

#[inline]
pub fn sin_f32(x: f32) -> f32 {
    let k = floor_f32(x / TAU + 0.5);
    let mut r = x - k * TAU;
    if r > FRAC_PI_2 {
        r = PI - r;
    } else if r < -FRAC_PI_2 {
        r = -PI - r;
    }
    let r2 = r * r;
    // 11th-order Horner sine polynomial on [-pi/2, pi/2] (max error < 1e-7).
    r * (1.0
        - r2 * (1.0 / 6.0
            - r2 * (1.0 / 120.0
                - r2 * (1.0 / 5040.0
                    - r2 * (1.0 / 362_880.0 - r2 * (1.0 / 39_916_800.0))))))
}

#[inline]
pub fn cos_f32(x: f32) -> f32 {
    sin_f32(x + FRAC_PI_2)
}

#[cfg(test)]
#[inline]
pub fn atan2_f32(y: f32, x: f32) -> f32 {
    let ax = abs_f32(x);
    let ay = abs_f32(y);
    let max_v = if ax > ay { ax } else { ay };
    if max_v == 0.0 {
        return 0.0;
    }
    let min_v = if ax < ay { ax } else { ay };
    let z = min_v / max_v;
    let z2 = z * z;
    // Minimax polynomial for atan(z) on [0, 1] (max error < 5e-5 rad).
    let mut a = z * (0.999_866_0
        + z2 * (-0.330_299_5 + z2 * (0.180_141_0 + z2 * (-0.085_133_0 + z2 * 0.020_835_1))));
    if ay > ax {
        a = FRAC_PI_2 - a;
    }
    if x < 0.0 {
        a = PI - a;
    }
    if y < 0.0 {
        a = -a;
    }
    a
}

#[cfg(test)]
#[inline]
pub fn asin_f32(x: f32) -> f32 {
    let c = clamp_f32(x, -1.0, 1.0);
    let rem = 1.0 - c * c;
    atan2_f32(c, sqrt_f32(if rem > 0.0 { rem } else { 0.0 }))
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[cfg(test)]
impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    #[inline]
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    #[inline]
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    #[inline]
    pub fn mul_comp(self, o: Self) -> Self {
        Self::new(self.x * o.x, self.y * o.y, self.z * o.z)
    }

    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[inline]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    #[inline]
    pub fn len_sq(self) -> f32 {
        self.dot(self)
    }

    #[inline]
    pub fn len(self) -> f32 {
        sqrt_f32(self.len_sq())
    }

    #[inline]
    pub fn normalize(self) -> Self {
        let l = self.len();
        if l > 1e-6 {
            self.scale(1.0 / l)
        } else {
            Self::new(0.0, 0.0, 1.0)
        }
    }

    #[inline]
    pub fn lerp(self, o: Self, t: f32) -> Self {
        Self::new(
            lerp_f32(self.x, o.x, t),
            lerp_f32(self.y, o.y, t),
            lerp_f32(self.z, o.z, t),
        )
    }
}

/// Deterministic 2D integer hash returning `0..=255`.
#[inline]
pub fn hash2d_u8(x: i32, y: i32, seed: u32) -> u8 {
    let mut h = (x as u32).wrapping_mul(0x27d4_eb2d)
        ^ (y as u32).wrapping_mul(0x1656_67b1)
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (h & 0xFF) as u8
}

/// Seamless tileable 2D value noise in `[0.0, 1.0]` with integer period `period` (power of two or > 0).
#[cfg(test)]
pub fn tile_value_noise(x: usize, y: usize, tex_size: usize, period: usize, seed: u32) -> f32 {
    let p = period.max(1);
    let fx = (x as f32) * (p as f32) / (tex_size as f32);
    let fy = (y as f32) * (p as f32) / (tex_size as f32);
    let ix = floor_f32(fx) as i32;
    let iy = floor_f32(fy) as i32;
    let tx = fx - (ix as f32);
    let ty = fy - (iy as f32);
    // Smoothstep interpolation
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);

    let p_i = p as i32;
    let x0 = ix.rem_euclid(p_i);
    let x1 = (ix + 1).rem_euclid(p_i);
    let y0 = iy.rem_euclid(p_i);
    let y1 = (iy + 1).rem_euclid(p_i);

    let c00 = hash2d_u8(x0, y0, seed) as f32 / 255.0;
    let c10 = hash2d_u8(x1, y0, seed) as f32 / 255.0;
    let c01 = hash2d_u8(x0, y1, seed) as f32 / 255.0;
    let c11 = hash2d_u8(x1, y1, seed) as f32 / 255.0;

    let nx0 = lerp_f32(c00, c10, sx);
    let nx1 = lerp_f32(c01, c11, sx);
    lerp_f32(nx0, nx1, sy)
}

/// Seamless multi-octave fBM value noise in `[0.0, 1.0]`.
#[cfg(test)]
pub fn tile_fbm(x: usize, y: usize, tex_size: usize, base_period: usize, octaves: usize, seed: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut norm = 0.0f32;
    let mut per = base_period.max(1);
    for oct in 0..octaves {
        sum += tile_value_noise(x, y, tex_size, per, seed.wrapping_add((oct as u32) * 131)) * amp;
        norm += amp;
        amp *= 0.5;
        per = (per * 2).min(tex_size);
    }
    if norm > 0.0 { sum / norm } else { 0.5 }
}

// ============================================================================
// Pure-Integer Q12 Fixed-Point Math (`Q12 = 4096 == 1.0`) for Zero Soft-Float
// Hot Loops on Bare-Metal `x86_64-unknown-none` (`+soft-float`)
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

/// Convert degrees into Q12 full turns (`360 deg == 4096`).
#[inline(always)]
pub fn deg_to_turns_q12(deg: i32) -> i32 {
    (deg.rem_euclid(360) * Q12 + 180) / 360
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
pub fn dot3_q12(a: [i32; 3], b: [i32; 3]) -> i32 {
    (((a[0] as i64) * (b[0] as i64)
        + (a[1] as i64) * (b[1] as i64)
        + (a[2] as i64) * (b[2] as i64))
        >> 12) as i32
}

#[inline(always)]
pub fn cross3_q12(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    [
        (((a[1] as i64) * (b[2] as i64) - (a[2] as i64) * (b[1] as i64)) >> 12) as i32,
        (((a[2] as i64) * (b[0] as i64) - (a[0] as i64) * (b[2] as i64)) >> 12) as i32,
        (((a[0] as i64) * (b[1] as i64) - (a[1] as i64) * (b[0] as i64)) >> 12) as i32,
    ]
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

/// Seamless tileable 2D value noise in Q12 (`0..=4096`) with zero soft-float.
#[inline]
pub fn tile_value_noise_q12(x: usize, y: usize, tex_size: usize, period: usize, seed: u32) -> i32 {
    let p = period.max(1);
    let ts = tex_size.max(1);
    let fx_q12 = (x * p * (Q12 as usize)) / ts;
    let fy_q12 = (y * p * (Q12 as usize)) / ts;
    let ix = (fx_q12 >> 12) as i32;
    let iy = (fy_q12 >> 12) as i32;
    let sx = smoothstep_q12((fx_q12 & 4095) as i32);
    let sy = smoothstep_q12((fy_q12 & 4095) as i32);

    let p_i = p as i32;
    let x0 = ix.rem_euclid(p_i);
    let x1 = (ix + 1).rem_euclid(p_i);
    let y0 = iy.rem_euclid(p_i);
    let y1 = (iy + 1).rem_euclid(p_i);

    let to_q12 = |h: u8| -> i32 { ((h as i32) << 4) + ((h as i32) >> 4) };
    let c00 = to_q12(hash2d_u8(x0, y0, seed));
    let c10 = to_q12(hash2d_u8(x1, y0, seed));
    let c01 = to_q12(hash2d_u8(x0, y1, seed));
    let c11 = to_q12(hash2d_u8(x1, y1, seed));

    let nx0 = lerp_q12(c00, c10, sx);
    let nx1 = lerp_q12(c01, c11, sx);
    lerp_q12(nx0, nx1, sy)
}

/// Seamless multi-octave fBM value noise in Q12 (`0..=4096`) with zero soft-float.
pub fn tile_fbm_q12(x: usize, y: usize, tex_size: usize, base_period: usize, octaves: usize, seed: u32) -> i32 {
    let mut sum = 0i32;
    let mut amp = 2048i32; // 0.5 in Q12
    let mut norm = 0i32;
    let mut per = base_period.max(1);
    for oct in 0..octaves {
        let v = tile_value_noise_q12(x, y, tex_size, per, seed.wrapping_add((oct as u32) * 131));
        sum += (v * amp) >> 12;
        norm += amp;
        amp >>= 1;
        per = (per * 2).min(tex_size);
    }
    if norm > 0 {
        ((sum as i64 * Q12 as i64) / norm as i64).clamp(0, Q12 as i64) as i32
    } else {
        2048
    }
}
