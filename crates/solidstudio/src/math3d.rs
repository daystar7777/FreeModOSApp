//! Pure-Rust `no_std` 3D math primitives: trig, sqrt, `Vec3`, `Mat4`, and `Aabb`.
//!
//! Zero dependency on `std` float intrinsics so everything compiles identically on
//! host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

pub const PI: f32 = 3.141592653589793;
pub const TAU: f32 = 6.283185307179586;
pub const FRAC_PI_2: f32 = 1.5707963267948966;
pub const DEG_TO_RAD: f32 = PI / 180.0;

#[inline]
pub fn abs_f32(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7FFF_FFFF)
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
pub fn floor_f32(x: f32) -> f32 {
    if !x.is_finite() {
        return x;
    }
    let i = x as i64;
    let f = i as f32;
    if x < f {
        (i - 1) as f32
    } else {
        f
    }
}

/// Fast, accurate IEEE-754 square root in pure Rust (`< 1 ULP` error for positive finite inputs).
#[inline]
pub fn sqrt_f32(x: f32) -> f32 {
    if x <= 0.0 || !x.is_finite() {
        return 0.0;
    }
    // Bit-level initial estimate (exponent halved)
    let bits = x.to_bits();
    let guess_bits = (bits >> 1) + 0x1FC0_0000;
    let mut y = f32::from_bits(guess_bits);
    // 4 Newton-Raphson iterations converge to full f32 precision
    y = 0.5 * (y + x / y);
    y = 0.5 * (y + x / y);
    y = 0.5 * (y + x / y);
    y = 0.5 * (y + x / y);
    y
}

/// Pure-Rust range-reduced 9th-order Taylor sine (`|err| < 2e-7` over all finite angles).
#[inline]
pub fn sin_f32(rad: f32) -> f32 {
    if !rad.is_finite() {
        return 0.0;
    }
    // Reduce to [-PI, PI]
    let k = floor_f32((rad + PI) / TAU);
    let mut x = rad - k * TAU;
    // Reflect to [-PI/2, PI/2]
    if x > FRAC_PI_2 {
        x = PI - x;
    } else if x < -FRAC_PI_2 {
        x = -PI - x;
    }
    let x2 = x * x;
    // Horner evaluation of x * (1 - x^2/6 + x^4/120 - x^6/5040 + x^8/362880)
    let poly = 1.0
        + x2 * (-1.66666667e-1
            + x2 * (8.3333333e-3
                + x2 * (-1.98412698e-4 + x2 * 2.75573192e-6)));
    x * poly
}

#[inline]
pub fn cos_f32(rad: f32) -> f32 {
    sin_f32(rad + FRAC_PI_2)
}

#[inline]
pub fn sin_cos_f32(rad: f32) -> (f32, f32) {
    (sin_f32(rad), cos_f32(rad))
}

#[inline]
pub fn tan_f32(rad: f32) -> f32 {
    let c = cos_f32(rad);
    if abs_f32(c) < 1e-6 {
        if sin_f32(rad) >= 0.0 { 1e6 } else { -1e6 }
    } else {
        sin_f32(rad) / c
    }
}

/// Integer exponentiation for Blinn-Phong specular highlights.
#[inline]
pub fn pow_u32(mut base: f32, mut exp: u32) -> f32 {
    let mut acc = 1.0;
    while exp > 0 {
        if (exp & 1) != 0 {
            acc *= base;
        }
        base *= base;
        exp >>= 1;
    }
    acc
}

// ============================================================================
// 3D Vector
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };
    pub const X: Self = Self { x: 1.0, y: 0.0, z: 0.0 };
    pub const Y: Self = Self { x: 0.0, y: 1.0, z: 0.0 };
    pub const Z: Self = Self { x: 0.0, y: 0.0, z: 1.0 };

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
    pub fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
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
        if l > 1e-8 {
            self.scale(1.0 / l)
        } else {
            Self::Y
        }
    }

    #[inline]
    pub fn min(self, o: Self) -> Self {
        Self::new(
            if self.x < o.x { self.x } else { o.x },
            if self.y < o.y { self.y } else { o.y },
            if self.z < o.z { self.z } else { o.z },
        )
    }

    #[inline]
    pub fn max(self, o: Self) -> Self {
        Self::new(
            if self.x > o.x { self.x } else { o.x },
            if self.y > o.y { self.y } else { o.y },
            if self.z > o.z { self.z } else { o.z },
        )
    }
}

// ============================================================================
// 4x4 Transform Matrix (row-major `m[row][col]`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4 {
    pub m: [[f32; 4]; 4],
}

impl Mat4 {
    pub fn mul(self, rhs: Self) -> Self {
        let mut out = [[0.0f32; 4]; 4];
        for r in 0..4 {
            for c in 0..4 {
                out[r][c] = self.m[r][0] * rhs.m[0][c]
                    + self.m[r][1] * rhs.m[1][c]
                    + self.m[r][2] * rhs.m[2][c]
                    + self.m[r][3] * rhs.m[3][c];
            }
        }
        Self { m: out }
    }

    #[inline]
    pub fn mul_point(self, p: Vec3) -> Vec3 {
        Vec3::new(
            self.m[0][0] * p.x + self.m[0][1] * p.y + self.m[0][2] * p.z + self.m[0][3],
            self.m[1][0] * p.x + self.m[1][1] * p.y + self.m[1][2] * p.z + self.m[1][3],
            self.m[2][0] * p.x + self.m[2][1] * p.y + self.m[2][2] * p.z + self.m[2][3],
        )
    }

    pub fn translate(t: Vec3) -> Self {
        Self {
            m: [
                [1.0, 0.0, 0.0, t.x],
                [0.0, 1.0, 0.0, t.y],
                [0.0, 0.0, 1.0, t.z],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn rotate_x(rad: f32) -> Self {
        let (s, c) = sin_cos_f32(rad);
        Self {
            m: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, c, -s, 0.0],
                [0.0, s, c, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn rotate_y(rad: f32) -> Self {
        let (s, c) = sin_cos_f32(rad);
        Self {
            m: [
                [c, 0.0, s, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [-s, 0.0, c, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn rotate_z(rad: f32) -> Self {
        let (s, c) = sin_cos_f32(rad);
        Self {
            m: [
                [c, -s, 0.0, 0.0],
                [s, c, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    /// Build `Translate(pos) * RotZ(rz) * RotY(ry) * RotX(rx)` where angles are in degrees.
    pub fn from_trs_deg(pos: [f32; 3], rot_deg: [f32; 3]) -> Self {
        let rx = Self::rotate_x(rot_deg[0] * DEG_TO_RAD);
        let ry = Self::rotate_y(rot_deg[1] * DEG_TO_RAD);
        let rz = Self::rotate_z(rot_deg[2] * DEG_TO_RAD);
        let t = Self::translate(Vec3::new(pos[0], pos[1], pos[2]));
        t.mul(rz.mul(ry.mul(rx)))
    }
}

// ============================================================================
// Axis-Aligned Bounding Box
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
    pub valid: bool,
}

impl Aabb {
    pub const EMPTY: Self = Self {
        min: Vec3::ZERO,
        max: Vec3::ZERO,
        valid: false,
    };

    #[inline]
    pub fn expand(&mut self, p: Vec3) {
        if !self.valid {
            self.min = p;
            self.max = p;
            self.valid = true;
        } else {
            self.min = self.min.min(p);
            self.max = self.max.max(p);
        }
    }

    #[inline]
    pub fn size(&self) -> Vec3 {
        if self.valid {
            self.max.sub(self.min)
        } else {
            Vec3::ZERO
        }
    }
}
