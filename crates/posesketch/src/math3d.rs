//! PoseSketch — Pure Q12 integer/fixed-point 3D math engine.
//!
//! ZERO floating-point arithmetic (`#![deny(clippy::float_arithmetic)]` at crate root).
//! World unit convention: `Q12 = 4096` equals `1.0` anatomical head height (`~24 cm`),
//! so a standard 7.5-head artist mannequin stands `30720` units tall (`y = 0..30720`).
//! Right-handed coordinates: `+Y` Up, `+Z` Forward (facing viewer at yaw=0), `+X` Mannequin's Left.

pub const Q12: i32 = 4096;
pub const Q12_SHIFT: u32 = 12;

/// Exact rounded `round(sin(deg) * 4096)` for `deg = 0..=90`.
const SIN_LUT_Q12: [i32; 91] = [
       0,   71,  143,  214,  286,  357,  428,  499,  570,  641,
     711,  782,  852,  921,  991, 1060, 1129, 1198, 1266, 1334,
    1401, 1468, 1534, 1600, 1666, 1731, 1796, 1860, 1923, 1986,
    2048, 2110, 2171, 2231, 2290, 2349, 2408, 2465, 2522, 2578,
    2633, 2687, 2741, 2793, 2845, 2896, 2946, 2996, 3044, 3091,
    3138, 3183, 3228, 3271, 3314, 3355, 3396, 3435, 3474, 3511,
    3547, 3582, 3617, 3650, 3681, 3712, 3742, 3770, 3798, 3824,
    3849, 3873, 3896, 3917, 3937, 3956, 3974, 3991, 4006, 4021,
    4034, 4046, 4056, 4065, 4074, 4080, 4086, 4090, 4094, 4095,
    4096,
];

/// Normalize an integer angle in degrees into `[-180, 180]`.
#[inline]
pub fn wrap_deg_signed(mut deg: i32) -> i32 {
    deg %= 360;
    if deg > 180 {
        deg -= 360;
    } else if deg < -180 {
        deg += 360;
    }
    deg
}

/// Normalize an integer angle in degrees into `[0, 359]`.
#[inline]
pub fn wrap_deg_360(deg: i32) -> i32 {
    let m = deg % 360;
    if m < 0 { m + 360 } else { m }
}

/// Pure-integer Q12 sine for any angle in integer degrees.
#[inline]
pub fn sin_deg(deg: i32) -> i32 {
    let d = wrap_deg_360(deg);
    if d <= 90 {
        SIN_LUT_Q12[d as usize]
    } else if d <= 180 {
        SIN_LUT_Q12[(180 - d) as usize]
    } else if d <= 270 {
        -SIN_LUT_Q12[(d - 180) as usize]
    } else {
        -SIN_LUT_Q12[(360 - d) as usize]
    }
}

/// Pure-integer Q12 cosine for any angle in integer degrees.
#[inline]
pub fn cos_deg(deg: i32) -> i32 {
    sin_deg(deg + 90)
}

/// Bit-exact symmetric round-to-nearest shift right by 12 (`round_shift_q12(-x) == -round_shift_q12(x)`).
#[inline]
pub const fn round_shift_q12(sum: i64) -> i32 {
    if sum >= 0 {
        ((sum + 2048) >> Q12_SHIFT) as i32
    } else {
        (-((-sum + 2048) >> Q12_SHIFT)) as i32
    }
}

/// Multiply two Q12 fixed-point numbers with `i64` intermediate and symmetric round-to-nearest.
#[inline]
pub const fn mul_q12(a: i32, b: i32) -> i32 {
    round_shift_q12((a as i64) * (b as i64))
}

/// Exact integer square root `floor(sqrt(n))` using bit-by-bit restoring algorithm.
#[inline]
pub const fn isqrt64(n: u64) -> u32 {
    if n == 0 {
        return 0;
    }
    let mut x = n;
    let mut c: u64 = 0;
    let mut d: u64 = 1u64 << 62;
    while d > x {
        d >>= 2;
    }
    while d != 0 {
        if x >= c + d {
            x -= c + d;
            c = (c >> 1) + d;
        } else {
            c >>= 1;
        }
        d >>= 2;
    }
    c as u32
}

#[inline]
pub const fn isqrt32(n: u32) -> u32 {
    isqrt64(n as u64)
}

/// 3D integer vector in Q12 units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vec3 {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0, y: 0, z: 0 };
    pub const UNIT_X: Self = Self { x: Q12, y: 0, z: 0 };
    pub const UNIT_Y: Self = Self { x: 0, y: Q12, z: 0 };

    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub const fn add(self, o: Self) -> Self {
        Self {
            x: self.x + o.x,
            y: self.y + o.y,
            z: self.z + o.z,
        }
    }

    #[inline]
    pub const fn sub(self, o: Self) -> Self {
        Self {
            x: self.x - o.x,
            y: self.y - o.y,
            z: self.z - o.z,
        }
    }

    #[inline]
    pub const fn lerp_q12(self, o: Self, t: i32) -> Self {
        Self {
            x: self.x + mul_q12(o.x - self.x, t),
            y: self.y + mul_q12(o.y - self.y, t),
            z: self.z + mul_q12(o.z - self.z, t),
        }
    }

    #[inline]
    pub const fn dot_q12(self, o: Self) -> i32 {
        let s = (self.x as i64) * (o.x as i64)
            + (self.y as i64) * (o.y as i64)
            + (self.z as i64) * (o.z as i64);
        (s >> Q12_SHIFT) as i32
    }

    #[inline]
    pub const fn cross_q12(self, o: Self) -> Self {
        let cx = ((self.y as i64) * (o.z as i64) - (self.z as i64) * (o.y as i64)) >> Q12_SHIFT;
        let cy = ((self.z as i64) * (o.x as i64) - (self.x as i64) * (o.z as i64)) >> Q12_SHIFT;
        let cz = ((self.x as i64) * (o.y as i64) - (self.y as i64) * (o.x as i64)) >> Q12_SHIFT;
        Self {
            x: cx as i32,
            y: cy as i32,
            z: cz as i32,
        }
    }

    #[inline]
    pub const fn len_sq64(self) -> u64 {
        let dx = self.x as i64;
        let dy = self.y as i64;
        let dz = self.z as i64;
        (dx * dx + dy * dy + dz * dz) as u64
    }

    #[inline]
    pub const fn len(self) -> i32 {
        isqrt64(self.len_sq64()) as i32
    }

    /// Normalize vector to unit length in Q12 (`len == 4096`).
    #[inline]
    pub fn normalize_q12(self) -> Self {
        let l = self.len() as i64;
        if l == 0 {
            return Self::UNIT_Y;
        }
        Self {
            x: (((self.x as i64) << Q12_SHIFT) / l) as i32,
            y: (((self.y as i64) << Q12_SHIFT) / l) as i32,
            z: (((self.z as i64) << Q12_SHIFT) / l) as i32,
        }
    }
}

/// 3×3 row-major rotation matrix with entries in Q12 (`4096 = 1.0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mat3 {
    pub m: [i32; 9],
}

impl Mat3 {
    pub const IDENTITY: Self = Self {
        m: [
            Q12, 0, 0,
            0, Q12, 0,
            0, 0, Q12,
        ],
    };

    #[inline]
    pub fn rot_x(deg: i32) -> Self {
        let s = sin_deg(deg);
        let c = cos_deg(deg);
        Self {
            m: [
                Q12, 0, 0,
                0, c, -s,
                0, s, c,
            ],
        }
    }

    #[inline]
    pub fn rot_y(deg: i32) -> Self {
        let s = sin_deg(deg);
        let c = cos_deg(deg);
        Self {
            m: [
                c, 0, s,
                0, Q12, 0,
                -s, 0, c,
            ],
        }
    }

    #[inline]
    pub fn rot_z(deg: i32) -> Self {
        let s = sin_deg(deg);
        let c = cos_deg(deg);
        Self {
            m: [
                c, -s, 0,
                s, c, 0,
                0, 0, Q12,
            ],
        }
    }

    /// Intrinsic XYZ / Extrinsic `Rz(roll) * Ry(yaw) * Rx(pitch)` composition.
    /// Under X-mirroring (`diag(-1, 1, 1)`), maps `(pitch, yaw, roll)` exactly to `(pitch, -yaw, -roll)`.
    #[inline]
    pub fn from_euler_deg(pitch_x: i32, yaw_y: i32, roll_z: i32) -> Self {
        let rx = Self::rot_x(pitch_x);
        let ry = Self::rot_y(yaw_y);
        let rz = Self::rot_z(roll_z);
        rz.mul(ry.mul(rx))
    }

    #[inline]
    pub fn mul(self, rhs: Self) -> Self {
        let mut out = [0i32; 9];
        let mut r = 0usize;
        while r < 3 {
            let mut c = 0usize;
            while c < 3 {
                let sum = (self.m[r * 3] as i64) * (rhs.m[c] as i64)
                    + (self.m[r * 3 + 1] as i64) * (rhs.m[3 + c] as i64)
                    + (self.m[r * 3 + 2] as i64) * (rhs.m[6 + c] as i64);
                out[r * 3 + c] = round_shift_q12(sum);
                c += 1;
            }
            r += 1;
        }
        Self { m: out }
    }

    #[inline]
    pub const fn mul_vec(self, v: Vec3) -> Vec3 {
        let x = round_shift_q12(
            (self.m[0] as i64) * (v.x as i64)
                + (self.m[1] as i64) * (v.y as i64)
                + (self.m[2] as i64) * (v.z as i64),
        );
        let y = round_shift_q12(
            (self.m[3] as i64) * (v.x as i64)
                + (self.m[4] as i64) * (v.y as i64)
                + (self.m[5] as i64) * (v.z as i64),
        );
        let z = round_shift_q12(
            (self.m[6] as i64) * (v.x as i64)
                + (self.m[7] as i64) * (v.y as i64)
                + (self.m[8] as i64) * (v.z as i64),
        );
        Vec3 { x, y, z }
    }
}

/// Orbit camera configuration (pure integer degrees & percent zoom).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraState {
    pub yaw_deg: i32,
    pub pitch_deg: i32,
    /// Zoom percentage in `[55, 180]`, default `100`.
    pub zoom_pct: i32,
    /// Look-at target Y height in Q12 head units (default `3.85 H` = center of figure).
    pub target_y: i32,
}

impl CameraState {
    pub const HERO_34: Self = Self {
        yaw_deg: 32,
        pitch_deg: 14,
        zoom_pct: 100,
        target_y: 15_565, // ~3.80 H
    };
    pub const FRONT: Self = Self {
        yaw_deg: 0,
        pitch_deg: 6,
        zoom_pct: 100,
        target_y: 15_565,
    };
    pub const SIDE: Self = Self {
        yaw_deg: 85,
        pitch_deg: 8,
        zoom_pct: 100,
        target_y: 15_565,
    };
    pub const LOW_ANGLE: Self = Self {
        yaw_deg: -28,
        pitch_deg: -16,
        zoom_pct: 108,
        target_y: 16_384, // ~4.00 H heroic upward gaze
    };

    pub fn clamp(&mut self) {
        self.yaw_deg = wrap_deg_signed(self.yaw_deg);
        self.pitch_deg = self.pitch_deg.clamp(-55, 75);
        self.zoom_pct = self.zoom_pct.clamp(55, 180);
    }
}

/// Precomputed camera orthonormal basis & integer perspective projection parameters.
#[derive(Debug, Clone, Copy)]
pub struct CameraBasis {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    /// Focal length in pixels (scaled by viewport height and zoom).
    pub focal_px: i64,
    pub cx: i32,
    pub cy: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectedPoint {
    pub sx: i32,
    pub sy: i32,
    /// Positive distance in front of camera in Q12 world units.
    pub depth: i32,
    /// Projected pixel size of `1.0` Q12 unit (`4096`) at this depth, scaled by Q12?
    /// Stored directly as `focal_px` scale: pixel radius for world radius `r_q12` is `(r_q12 * focal_px) / depth`.
    pub focal_px: i64,
}

impl ProjectedPoint {
    /// Convert a world radius (in Q12 units) to projected screen pixel radius (minimum 1).
    #[inline]
    pub fn radius_px(self, world_r_q12: i32) -> i32 {
        if self.depth <= 256 {
            return 1;
        }
        let r = ((world_r_q12 as i64) * self.focal_px) / (self.depth as i64);
        (r as i32).clamp(1, 220)
    }
}

impl CameraBasis {
    /// Base orbit distance in Q12 units (`16.5` heads = `67584`, comfortable 50mm portrait lens feel).
    pub const BASE_DIST_Q12: i32 = 67_584;

    pub fn build(cam: CameraState, vp_w: i32, vp_h: i32) -> Self {
        let target = Vec3::new(0, cam.target_y, 0);
        // Zoom scales orbit distance inversely OR scales focal length directly.
        // Scaling focal length keeps perspective natural while zooming smoothly!
        let dist = Self::BASE_DIST_Q12;
        let cp = cos_deg(cam.pitch_deg);
        let sp = sin_deg(cam.pitch_deg);
        let cy_ang = cos_deg(cam.yaw_deg);
        let sy_ang = sin_deg(cam.yaw_deg);

        let horiz = mul_q12(dist, cp);
        let eye = Vec3::new(
            mul_q12(horiz, sy_ang),
            cam.target_y + mul_q12(dist, sp),
            mul_q12(horiz, cy_ang),
        );

        let forward = target.sub(eye).normalize_q12();
        let right_raw = forward.cross_q12(Vec3::UNIT_Y);
        let right = if right_raw.len_sq64() < 64 {
            Vec3::UNIT_X
        } else {
            right_raw.normalize_q12()
        };
        let up = right.cross_q12(forward).normalize_q12();

        // At zoom=100%, a 7.5H figure (~30720) at dist 67584 spans ~76% of vp_h:
        // focal_px ≈ (0.76 * vp_h * 67584) / 30720 ≈ 1.67 * vp_h
        let min_dim = vp_w.min(vp_h).max(120) as i64;
        let focal_px = (min_dim * 168 * (cam.zoom_pct as i64)) / 10_000;

        Self {
            eye,
            right,
            up,
            forward,
            focal_px,
            cx: vp_w / 2,
            cy: vp_h / 2,
        }
    }

    /// Transform a world point into camera coordinates `(cam_x, cam_y, cam_z)` in Q12,
    /// where `+cam_z` is in front of the camera along `forward`.
    #[inline]
    pub fn world_to_cam(&self, p: Vec3) -> Vec3 {
        let d = p.sub(self.eye);
        Vec3::new(
            d.dot_q12(self.right),
            d.dot_q12(self.up),
            d.dot_q12(self.forward),
        )
    }

    /// Transform a world direction vector (unit Q12) into camera coordinates (unit Q12).
    #[inline]
    pub fn dir_to_cam(&self, dir_q12: Vec3) -> Vec3 {
        Vec3::new(
            dir_q12.dot_q12(self.right),
            dir_q12.dot_q12(self.up),
            dir_q12.dot_q12(self.forward),
        )
    }

    /// Perspective-project a world-space point into viewport coordinates.
    #[inline]
    pub fn project(&self, p: Vec3) -> Option<ProjectedPoint> {
        let c = self.world_to_cam(p);
        if c.z < 1024 {
            return None;
        }
        let sx = self.cx + (((c.x as i64) * self.focal_px) / (c.z as i64)) as i32;
        let sy = self.cy - (((c.y as i64) * self.focal_px) / (c.z as i64)) as i32;
        Some(ProjectedPoint {
            sx,
            sy,
            depth: c.z,
            focal_px: self.focal_px,
        })
    }
}

/// Studio directional key light state (azimuth & elevation in degrees).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightState {
    pub azimuth_deg: i32,
    pub elevation_deg: i32,
}

impl LightState {
    pub const REMBRANDT: Self = Self {
        azimuth_deg: 40,
        elevation_deg: 52,
    };
    pub const TOP_KEY: Self = Self {
        azimuth_deg: 5,
        elevation_deg: 76,
    };
    pub const RIM_BACK: Self = Self {
        azimuth_deg: 145,
        elevation_deg: 28,
    };

    pub fn clamp(&mut self) {
        self.azimuth_deg = wrap_deg_signed(self.azimuth_deg);
        self.elevation_deg = self.elevation_deg.clamp(12, 85);
    }

    /// Unit Q12 vector pointing FROM the figure TOWARD the key light source.
    #[inline]
    pub fn direction_world(&self) -> Vec3 {
        let ce = cos_deg(self.elevation_deg);
        let se = sin_deg(self.elevation_deg);
        let ca = cos_deg(self.azimuth_deg);
        let sa = sin_deg(self.azimuth_deg);
        Vec3::new(
            mul_q12(ce, sa),
            se,
            mul_q12(ce, ca),
        )
        .normalize_q12()
    }
}
