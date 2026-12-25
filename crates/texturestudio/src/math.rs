//! Pure-Rust `no_std` math helpers (`sin`, `cos`, `sqrt`, `atan2`, `asin`, `Vec3`,
//! and deterministic wrap-aware procedural noise) for TextureStudio Pro.
//!
//! Zero external math dependencies (`libm`-free), safe on both host and bare-metal
//! `x86_64-unknown-none`.

pub const PI: f32 = core::f32::consts::PI;
pub const TAU: f32 = core::f32::consts::TAU;
pub const FRAC_PI_2: f32 = core::f32::consts::FRAC_PI_2;

#[inline]
pub fn abs_f32(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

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

#[inline]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn floor_f32(x: f32) -> f32 {
    let i = x as i32 as f32;
    if x < i { i - 1.0 } else { i }
}

#[inline]
pub fn fract_f32(x: f32) -> f32 {
    x - floor_f32(x)
}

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

#[inline]
pub fn asin_f32(x: f32) -> f32 {
    let c = clamp_f32(x, -1.0, 1.0);
    let rem = 1.0 - c * c;
    atan2_f32(c, sqrt_f32(if rem > 0.0 { rem } else { 0.0 }))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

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
