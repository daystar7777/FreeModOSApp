//! Pure-integer trigonometry and circular arc helpers for the Pomodoro progress ring.
//! Zero floating-point arithmetic (`#![deny(clippy::float_arithmetic)]`).

/// Exact rounded `sin(deg) * 1024` for `deg` in `0..=90`.
pub const SIN_LUT_1024: [i32; 91] = [
    0, 18, 36, 54, 71, 89, 107, 125, 143, 160, 178, 195, 213, 230, 248, 265, 282, 299, 316, 333,
    350, 367, 384, 400, 416, 433, 449, 465, 481, 496, 512, 527, 543, 558, 573, 587, 602, 616, 630,
    644, 658, 672, 685, 698, 711, 724, 737, 749, 761, 773, 784, 796, 807, 818, 828, 839, 849, 859,
    868, 878, 887, 896, 904, 912, 920, 928, 935, 943, 949, 956, 962, 968, 974, 979, 984, 989, 994,
    998, 1002, 1005, 1008, 1011, 1014, 1016, 1018, 1020, 1022, 1023, 1023, 1024, 1024,
];

/// Exact rounded `atan(i / 64) * 1800 / pi` in tenths of a degree (`0..=450`) for `i` in `0..=64`.
pub const ATAN_LUT_DEG10: [i32; 65] = [
    0, 9, 18, 27, 36, 45, 54, 62, 71, 80, 89, 98, 106, 115, 123, 132, 140, 149, 157, 165, 174, 182,
    190, 198, 206, 213, 221, 229, 236, 244, 251, 258, 266, 273, 280, 287, 294, 300, 307, 314, 320,
    326, 333, 339, 345, 351, 357, 363, 369, 374, 380, 386, 391, 396, 402, 407, 412, 417, 422, 427,
    432, 436, 441, 445, 450,
];

/// Interpolated `sin(deg10 / 10)` in `[-1024, 1024]` for first-quadrant angle `0..=900`.
#[inline]
fn sin_q1_deg10(deg10: i32) -> i32 {
    let clamped = deg10.clamp(0, 900);
    let idx = (clamped / 10) as usize;
    let rem = clamped % 10;
    if idx >= 90 {
        return SIN_LUT_1024[90];
    }
    let a = SIN_LUT_1024[idx];
    let b = SIN_LUT_1024[idx + 1];
    a + ((b - a) * rem + 5) / 10
}

/// Returns `(sin, cos)` scaled by `1024` for any angle in tenths of a degree (`0..3600`).
/// Angle `0` corresponds to 12 o'clock when mapped via `(cx + r * sin / 1024, cy - r * cos / 1024)`.
#[inline]
pub fn sin_cos_deg10(deg10: i32) -> (i32, i32) {
    let a = deg10.rem_euclid(3600);
    if a <= 900 {
        (sin_q1_deg10(a), sin_q1_deg10(900 - a))
    } else if a <= 1800 {
        (sin_q1_deg10(1800 - a), -sin_q1_deg10(a - 900))
    } else if a <= 2700 {
        (-sin_q1_deg10(a - 1800), -sin_q1_deg10(2700 - a))
    } else {
        (-sin_q1_deg10(3600 - a), sin_q1_deg10(a - 2700))
    }
}

/// Interpolated octant arctangent `atan(num / den)` in tenths of a degree (`0..=450`),
/// requiring `0 <= num <= den` and `den > 0`.
#[inline]
fn atan_octant_deg10(num: i32, den: i32) -> i32 {
    if den <= 0 || num <= 0 {
        return 0;
    }
    if num >= den {
        return 450;
    }
    // Scale by 64*16 = 1024 for smooth sub-bucket interpolation.
    let scaled = (num as i64 * 64 * 16) / (den as i64);
    let idx = (scaled >> 4).clamp(0, 63) as usize;
    let frac = (scaled & 15) as i32;
    let a = ATAN_LUT_DEG10[idx];
    let b = ATAN_LUT_DEG10[idx + 1];
    a + ((b - a) * frac + 8) / 16
}

/// Exact integer clockwise angle in tenths of a degree (`0..3600`) measured from 12 o'clock
/// (`dx = 0, dy < 0` -> `0`, `dx > 0, dy = 0` -> `900`, `dx = 0, dy > 0` -> `1800`,
/// `dx < 0, dy = 0` -> `2700`).
#[inline]
pub fn clockwise_angle_deg10(dx: i32, dy: i32) -> i32 {
    let ax = dx.abs();
    let ay = dy.abs();
    if ax == 0 && ay == 0 {
        return 0;
    }
    let raw = if dx >= 0 && dy < 0 {
        if ax <= ay {
            atan_octant_deg10(ax, ay)
        } else {
            900 - atan_octant_deg10(ay, ax)
        }
    } else if dx >= 0 && dy >= 0 {
        if ax >= ay {
            900 + atan_octant_deg10(ay, ax)
        } else {
            1800 - atan_octant_deg10(ax, ay)
        }
    } else if dx < 0 && dy >= 0 {
        if ax <= ay {
            1800 + atan_octant_deg10(ax, ay)
        } else {
            2700 - atan_octant_deg10(ay, ax)
        }
    } else if ax >= ay {
        2700 + atan_octant_deg10(ay, ax)
    } else {
        3600 - atan_octant_deg10(ax, ay)
    };
    raw.rem_euclid(3600)
}

/// Integer square root `floor(sqrt(n))` with zero float operations.
#[inline]
pub const fn isqrt_u64(n: u64) -> u64 {
    n.isqrt()
}

/// Linear integer RGB channel interpolation (`t` in `0..=255`).
#[inline]
pub const fn lerp_u8(a: u8, b: u8, t: u8) -> u8 {
    let t32 = t as u32;
    let inv = 255 - t32;
    (((a as u32) * inv + (b as u32) * t32 + 127) / 255) as u8
}
