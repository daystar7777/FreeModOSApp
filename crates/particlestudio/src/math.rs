//! Pure-integer fixed-point math, deterministic PRNG, sin/cos LUT, and color ramp helpers.
//! Strictly zero floating-point operations (`#![deny(clippy::float_arithmetic)]`).

/// Q8 fixed-point fractional shift (`256` subpixels = `1` logical stage pixel).
pub const FP_SHIFT: i32 = 8;
pub const FP_ONE: i32 = 1 << FP_SHIFT;

/// Quarter-wave sine LUT for `0..=90` degrees scaled by `1024` (Q10).
const SIN_Q10_LUT: [i16; 91] = [
    0, 18, 36, 54, 71, 89, 107, 125, 143, 160,
    178, 195, 213, 230, 248, 265, 282, 299, 316, 333,
    350, 367, 384, 400, 417, 433, 449, 465, 481, 496,
    512, 527, 543, 558, 573, 587, 602, 616, 630, 644,
    658, 672, 685, 698, 711, 724, 737, 749, 761, 773,
    784, 796, 807, 818, 828, 839, 849, 859, 868, 878,
    887, 896, 904, 912, 920, 928, 935, 943, 949, 956,
    962, 968, 974, 979, 984, 989, 994, 998, 1002, 1005,
    1008, 1011, 1014, 1016, 1018, 1020, 1021, 1022, 1023, 1024,
    1024,
];

/// Return `sin(deg)` scaled by `1024` (`-1024..=1024`) for any integer degree.
#[inline]
pub fn sin_q10(deg: i32) -> i32 {
    let a = deg.rem_euclid(360) as usize;
    if a <= 90 {
        SIN_Q10_LUT[a] as i32
    } else if a <= 180 {
        SIN_Q10_LUT[180 - a] as i32
    } else if a <= 270 {
        -(SIN_Q10_LUT[a - 180] as i32)
    } else {
        -(SIN_Q10_LUT[360 - a] as i32)
    }
}

/// Return `cos(deg)` scaled by `1024` (`-1024..=1024`) for any integer degree.
#[inline]
pub fn cos_q10(deg: i32) -> i32 {
    sin_q10(deg + 90)
}

/// Deterministic `xorshift32` PRNG (guarantees non-zero state).
#[inline]
pub fn xorshift32(state: &mut u32) -> u32 {
    let mut x = if *state == 0 { 0x6D2B_79F5 } else { *state };
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    x
}

/// Deterministic uniform integer in `[min, max]` inclusive.
#[inline]
pub fn rng_range_i32(state: &mut u32, min: i32, max: i32) -> i32 {
    if max <= min {
        return min;
    }
    let span = (max as i64 - min as i64 + 1) as u64;
    let r = (xorshift32(state) as u64) % span;
    (min as i64 + r as i64) as i32
}

/// Integer square root (`floor(sqrt(n))`).
#[inline]
pub fn isqrt_u32(n: u32) -> u32 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = (x >> 1) + 1;
    while y < x {
        x = y;
        y = (x + n / x) >> 1;
    }
    x
}

/// Linearly interpolate two bytes with `t` in `0..=255` (exact at endpoints `0` and `255`).
#[inline]
pub fn lerp_u8(a: u8, b: u8, t: u8) -> u8 {
    let tu = t as u32;
    let inv = 255 - tu;
    ((a as u32 * inv + b as u32 * tu + 127) / 255) as u8
}

/// Linearly interpolate two RGB triples with `t` in `0..=255`.
#[inline]
pub fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: u8) -> [u8; 3] {
    [
        lerp_u8(a[0], b[0], t),
        lerp_u8(a[1], b[1], t),
        lerp_u8(a[2], b[2], t),
    ]
}

/// Evaluate a 3-stop color ramp (`birth` at 0, `mid` at 128, `death` at 255).
#[inline]
pub fn eval_color_ramp(t: u8, birth: [u8; 3], mid: [u8; 3], death: [u8; 3]) -> [u8; 3] {
    if t < 128 {
        let u = ((t as u32 * 255) / 127).min(255) as u8;
        lerp_rgb(birth, mid, u)
    } else {
        let u = (((t - 128) as u32 * 255) / 127).min(255) as u8;
        lerp_rgb(mid, death, u)
    }
}

/// Smooth particle life opacity curve (`0..=255`): hot birth flash, full body, quadratic tail fade.
#[inline]
pub fn life_alpha(t: u8) -> u8 {
    if t < 16 {
        (192 + ((t as u32 * 63) / 16)).min(255) as u8
    } else if t <= 136 {
        255
    } else {
        let rem = (255u32).saturating_sub(t as u32);
        // Smooth quadratic ease-out over remaining 119 units
        ((rem * rem * 255) / (119 * 119)).min(255) as u8
    }
}

/// FNV-1a 64-bit hash helper for deterministic framebuffer cache keys.
#[inline]
pub fn fnv1a_mix_u32(h: &mut u64, v: u32) {
    for b in v.to_le_bytes() {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}
