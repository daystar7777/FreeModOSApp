//! Pure integer Q16.16 fixed-point math engine (`i64`, ZERO floating-point arithmetic).
//!
//! Uses 257-entry exact integer LUTs + linear interpolation for `sin`, `cos`, `tan`,
//! `exp`, and `ln`, exact 128-bit integer square root for `sqrt`, and saturating
//! overflow / domain-safety guards (`Option<Q16>`) so division-by-zero and asymptotes
//! never panic.

use alloc::format;
use alloc::string::String;

/// Signed Q16.16 fixed-point scalar (`value / 65536`).
pub type Q16 = i64;

pub const SHIFT: u32 = 16;
pub const ONE: Q16 = 1 << SHIFT;
pub const HALF: Q16 = 1 << (SHIFT - 1);

/// Safe absolute bound (`2^44` in Q16.16 = `2^28 ≈ 2.68e8` real) to prevent overflow in downstream geometry.
pub const MAX_VAL: Q16 = 1i64 << 44;

// Exact Q16.16 constants
pub const PI: Q16 = 205_887;
pub const TWO_PI: Q16 = 411_775;
#[cfg_attr(target_os = "none", allow(dead_code))]
pub const HALF_PI: Q16 = 102_944;
pub const E_CONST: Q16 = 178_145;
#[cfg_attr(target_os = "none", allow(dead_code))]
pub const LN2: Q16 = 45_426;

// High-precision Q32 constants for drift-free range reduction
const PI_Q32: i128 = 13_493_037_705;
const TWO_PI_Q32: i128 = 26_986_075_409;
const HALF_PI_Q32: i128 = 6_746_518_852;
const INV_LN2_Q32: i128 = 6_196_328_019;
const LN2_Q32: i128 = 2_977_044_472;

/// Quarter-wave sine LUT: `round(sin(i * pi / 512) * 65536)` for `i = 0..=256`.
const SIN_LUT: [i32; 257] = [
    0, 402, 804, 1206, 1608, 2010, 2412, 2814, 3216, 3617, 4019, 4420,
    4821, 5222, 5623, 6023, 6424, 6824, 7224, 7623, 8022, 8421, 8820, 9218,
    9616, 10014, 10411, 10808, 11204, 11600, 11996, 12391, 12785, 13180, 13573, 13966,
    14359, 14751, 15143, 15534, 15924, 16314, 16703, 17091, 17479, 17867, 18253, 18639,
    19024, 19409, 19792, 20175, 20557, 20939, 21320, 21699, 22078, 22457, 22834, 23210,
    23586, 23961, 24335, 24708, 25080, 25451, 25821, 26190, 26558, 26925, 27291, 27656,
    28020, 28383, 28745, 29106, 29466, 29824, 30182, 30538, 30893, 31248, 31600, 31952,
    32303, 32652, 33000, 33347, 33692, 34037, 34380, 34721, 35062, 35401, 35738, 36075,
    36410, 36744, 37076, 37407, 37736, 38064, 38391, 38716, 39040, 39362, 39683, 40002,
    40320, 40636, 40951, 41264, 41576, 41886, 42194, 42501, 42806, 43110, 43412, 43713,
    44011, 44308, 44604, 44898, 45190, 45480, 45769, 46056, 46341, 46624, 46906, 47186,
    47464, 47741, 48015, 48288, 48559, 48828, 49095, 49361, 49624, 49886, 50146, 50404,
    50660, 50914, 51166, 51417, 51665, 51911, 52156, 52398, 52639, 52878, 53114, 53349,
    53581, 53812, 54040, 54267, 54491, 54714, 54934, 55152, 55368, 55582, 55794, 56004,
    56212, 56418, 56621, 56823, 57022, 57219, 57414, 57607, 57798, 57986, 58172, 58356,
    58538, 58718, 58896, 59071, 59244, 59415, 59583, 59750, 59914, 60075, 60235, 60392,
    60547, 60700, 60851, 60999, 61145, 61288, 61429, 61568, 61705, 61839, 61971, 62101,
    62228, 62353, 62476, 62596, 62714, 62830, 62943, 63054, 63162, 63268, 63372, 63473,
    63572, 63668, 63763, 63854, 63944, 64031, 64115, 64197, 64277, 64354, 64429, 64501,
    64571, 64639, 64704, 64766, 64827, 64884, 64940, 64993, 65043, 65091, 65137, 65180,
    65220, 65259, 65294, 65328, 65358, 65387, 65413, 65436, 65457, 65476, 65492, 65505,
    65516, 65525, 65531, 65535, 65536,
];

/// Base-2 exponential LUT on `[0, 1]`: `round(2^(i / 256) * 65536)` for `i = 0..=256`.
const EXP2_LUT: [i32; 257] = [
    65536, 65714, 65892, 66071, 66250, 66429, 66609, 66790, 66971, 67153, 67335, 67517,
    67700, 67884, 68068, 68252, 68438, 68623, 68809, 68996, 69183, 69370, 69558, 69747,
    69936, 70126, 70316, 70507, 70698, 70889, 71082, 71274, 71468, 71661, 71856, 72050,
    72246, 72442, 72638, 72835, 73032, 73230, 73429, 73628, 73828, 74028, 74229, 74430,
    74632, 74834, 75037, 75240, 75444, 75649, 75854, 76060, 76266, 76473, 76680, 76888,
    77096, 77305, 77515, 77725, 77936, 78147, 78359, 78572, 78785, 78998, 79212, 79427,
    79642, 79858, 80075, 80292, 80510, 80728, 80947, 81166, 81386, 81607, 81828, 82050,
    82273, 82496, 82719, 82944, 83169, 83394, 83620, 83847, 84074, 84302, 84531, 84760,
    84990, 85220, 85451, 85683, 85915, 86148, 86382, 86616, 86851, 87086, 87322, 87559,
    87796, 88034, 88273, 88513, 88752, 88993, 89234, 89476, 89719, 89962, 90206, 90451,
    90696, 90942, 91188, 91436, 91684, 91932, 92181, 92431, 92682, 92933, 93185, 93438,
    93691, 93945, 94200, 94455, 94711, 94968, 95226, 95484, 95743, 96002, 96263, 96524,
    96785, 97048, 97311, 97575, 97839, 98104, 98370, 98637, 98905, 99173, 99442, 99711,
    99982, 100253, 100524, 100797, 101070, 101344, 101619, 101895, 102171, 102448, 102726, 103004,
    103283, 103564, 103844, 104126, 104408, 104691, 104975, 105260, 105545, 105831, 106118, 106406,
    106694, 106984, 107274, 107565, 107856, 108149, 108442, 108736, 109031, 109326, 109623, 109920,
    110218, 110517, 110816, 111117, 111418, 111720, 112023, 112327, 112631, 112937, 113243, 113550,
    113858, 114167, 114476, 114787, 115098, 115410, 115723, 116036, 116351, 116667, 116983, 117300,
    117618, 117937, 118257, 118577, 118899, 119221, 119544, 119869, 120194, 120519, 120846, 121174,
    121502, 121832, 122162, 122493, 122825, 123158, 123492, 123827, 124163, 124500, 124837, 125176,
    125515, 125855, 126197, 126539, 126882, 127226, 127571, 127917, 128263, 128611, 128960, 129310,
    129660, 130012, 130364, 130718, 131072,
];

/// Natural log LUT on `[1, 2]`: `round(ln(1 + i / 256) * 65536)` for `i = 0..=256`.
const LN_LUT: [i32; 257] = [
    0, 256, 510, 764, 1016, 1268, 1518, 1768, 2017, 2264, 2511, 2757,
    3002, 3246, 3489, 3732, 3973, 4214, 4453, 4692, 4930, 5167, 5403, 5638,
    5873, 6106, 6339, 6571, 6802, 7033, 7262, 7491, 7719, 7946, 8173, 8398,
    8623, 8847, 9070, 9293, 9515, 9736, 9956, 10176, 10394, 10612, 10830, 11046,
    11262, 11478, 11692, 11906, 12119, 12332, 12543, 12754, 12965, 13174, 13383, 13592,
    13800, 14007, 14213, 14419, 14624, 14828, 15032, 15235, 15438, 15640, 15841, 16042,
    16242, 16442, 16641, 16839, 17037, 17234, 17430, 17626, 17821, 18016, 18210, 18404,
    18597, 18790, 18981, 19173, 19364, 19554, 19743, 19933, 20121, 20309, 20497, 20684,
    20870, 21056, 21241, 21426, 21611, 21795, 21978, 22161, 22343, 22525, 22706, 22887,
    23067, 23247, 23426, 23605, 23783, 23961, 24139, 24315, 24492, 24668, 24843, 25018,
    25193, 25367, 25540, 25714, 25886, 26059, 26230, 26402, 26573, 26743, 26913, 27083,
    27252, 27420, 27589, 27756, 27924, 28091, 28257, 28424, 28589, 28754, 28919, 29084,
    29248, 29412, 29575, 29738, 29900, 30062, 30224, 30385, 30546, 30706, 30866, 31026,
    31185, 31344, 31502, 31661, 31818, 31976, 32133, 32289, 32445, 32601, 32757, 32912,
    33067, 33221, 33375, 33529, 33682, 33835, 33987, 34140, 34292, 34443, 34594, 34745,
    34896, 35046, 35196, 35345, 35494, 35643, 35791, 35939, 36087, 36235, 36382, 36529,
    36675, 36821, 36967, 37112, 37258, 37402, 37547, 37691, 37835, 37979, 38122, 38265,
    38407, 38550, 38692, 38833, 38975, 39116, 39257, 39397, 39537, 39677, 39817, 39956,
    40095, 40234, 40372, 40510, 40648, 40786, 40923, 41060, 41196, 41333, 41469, 41605,
    41740, 41876, 42011, 42145, 42280, 42414, 42548, 42681, 42815, 42948, 43081, 43213,
    43345, 43477, 43609, 43741, 43872, 44003, 44133, 44264, 44394, 44524, 44654, 44783,
    44912, 45041, 45170, 45298, 45426,
];

#[inline]
pub const fn from_int(n: i64) -> Q16 {
    n.saturating_mul(ONE)
}

#[inline]
pub const fn from_centi(c: i64) -> Q16 {
    let neg = c < 0;
    let ac = c.unsigned_abs() as u128;
    let q = ((ac * (ONE as u128) + 50) / 100) as i64;
    if neg { -q } else { q }
}

#[cfg_attr(target_os = "none", allow(dead_code))]
#[inline]
pub const fn from_milli(m: i64) -> Q16 {
    let neg = m < 0;
    let am = m.unsigned_abs() as u128;
    let q = ((am * (ONE as u128) + 500) / 1000) as i64;
    if neg { -q } else { q }
}

#[inline]
fn check_range(v: i128) -> Option<Q16> {
    if v > MAX_VAL as i128 || v < -(MAX_VAL as i128) {
        None
    } else {
        Some(v as Q16)
    }
}

#[inline]
pub fn q_add(a: Q16, b: Q16) -> Option<Q16> {
    check_range(a as i128 + b as i128)
}

#[inline]
pub fn q_sub(a: Q16, b: Q16) -> Option<Q16> {
    check_range(a as i128 - b as i128)
}

#[inline]
pub fn q_neg(a: Q16) -> Option<Q16> {
    check_range(-(a as i128))
}

#[inline]
pub fn q_mul(a: Q16, b: Q16) -> Option<Q16> {
    let p = (a as i128) * (b as i128);
    let rounded = if p >= 0 {
        (p + 32_768) >> 16
    } else {
        -((-p + 32_768) >> 16)
    };
    check_range(rounded)
}

#[inline]
pub fn q_div(a: Q16, b: Q16) -> Option<Q16> {
    if b == 0 {
        return None;
    }
    let neg = (a < 0) ^ (b < 0);
    let num = (a as i128).unsigned_abs() << 16;
    let den = (b as i128).unsigned_abs();
    let q = (num + (den >> 1)) / den;
    if q > MAX_VAL as u128 {
        return None;
    }
    let qi = q as i64;
    Some(if neg { -qi } else { qi })
}

#[inline]
pub fn q_abs(x: Q16) -> Q16 {
    x.saturating_abs()
}

#[inline]
pub fn q_floor(x: Q16) -> Q16 {
    (x >> 16) << 16
}

/// Exact integer square root for `u128` via Newton-Raphson.
pub fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let shift = (128 - n.leading_zeros()).div_ceil(2);
    let mut x = 1u128 << shift;
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Exact Q16.16 square root (`None` for negative inputs).
pub fn q_sqrt(x: Q16) -> Option<Q16> {
    if x < 0 {
        return None;
    }
    if x == 0 {
        return Some(0);
    }
    // Shift by 18 so the extra bit lets us round to nearest Q16.16 LSB
    let scaled = (x as u128) << 18;
    let r2 = isqrt_u128(scaled);
    let rounded = (r2 + 1) >> 1;
    check_range(rounded as i128)
}

fn q_sin_q32(x32: i128) -> Q16 {
    let mut r = x32 % TWO_PI_Q32;
    if r < 0 {
        r += TWO_PI_Q32;
    }
    let (q, sign) = if r < HALF_PI_Q32 {
        (r, 1i64)
    } else if r < PI_Q32 {
        (PI_Q32 - r, 1i64)
    } else if r < PI_Q32 + HALF_PI_Q32 {
        (r - PI_Q32, -1i64)
    } else {
        (TWO_PI_Q32 - r, -1i64)
    };
    let scale = ((q << 24) / HALF_PI_Q32) as i64;
    let idx = (scale >> 16) as usize;
    if idx >= 256 {
        return sign * ONE;
    }
    let frac = scale & 0xFFFF;
    let y0 = SIN_LUT[idx] as i64;
    let y1 = SIN_LUT[idx + 1] as i64;
    let val = y0 + (((y1 - y0) * frac + 32_768) >> 16);
    sign * val
}

#[inline]
pub fn q_sin(x: Q16) -> Q16 {
    q_sin_q32((x as i128) << 16)
}

#[inline]
pub fn q_cos(x: Q16) -> Q16 {
    q_sin_q32(((x as i128) << 16) + HALF_PI_Q32)
}

/// Safe `tan(x)`: returns `None` near vertical asymptotes (`|cos(x)| < 16 / 65536`).
pub fn q_tan(x: Q16) -> Option<Q16> {
    let c = q_cos(x);
    if c.abs() < 16 {
        return None;
    }
    q_div(q_sin(x), c)
}

/// Natural exponential `e^x` via base-2 reduction and 257-entry interpolated LUT.
pub fn q_exp(x: Q16) -> Option<Q16> {
    if x > 19 * ONE {
        return None;
    }
    if x < -18 * ONE {
        return Some(0);
    }
    let t = (x as i128) * INV_LN2_Q32; // Q48
    let k = (t >> 48) as i32;
    let f_q48 = t - ((k as i128) << 48);
    let f_q24 = (f_q48 >> 24) as i64;
    let idx = ((f_q24 >> 16) as usize).min(255);
    let frac = f_q24 & 0xFFFF;
    let y0 = EXP2_LUT[idx] as i64;
    let y1 = EXP2_LUT[idx + 1] as i64;
    let m = y0 + (((y1 - y0) * frac + 32_768) >> 16); // Q16 in [1, 2]
    if k >= 0 {
        if k > 28 {
            return None;
        }
        check_range((m as i128) << (k as u32))
    } else {
        let sh = (-k) as u32;
        if sh >= 30 {
            Some(0)
        } else {
            let half = 1i128 << (sh - 1);
            Some(((m as i128 + half) >> sh) as Q16)
        }
    }
}

/// Natural logarithm `ln(x)` (`None` for `x <= 0`).
pub fn q_ln(x: Q16) -> Option<Q16> {
    if x <= 0 {
        return None;
    }
    let ux = x as u64;
    let bit = 63 - (ux.leading_zeros() as i32);
    let k = bit - 16;
    let m_q24 = if bit >= 24 {
        (ux >> ((bit - 24) as u32)) as i64
    } else {
        (ux << ((24 - bit) as u32)) as i64
    };
    let rem = m_q24 - (1i64 << 24);
    let idx = ((rem >> 16) as usize).min(255);
    let frac = rem & 0xFFFF;
    let y0 = LN_LUT[idx] as i64;
    let y1 = LN_LUT[idx + 1] as i64;
    let ln_m = y0 + (((y1 - y0) * frac + 32_768) >> 16);
    let total_q32 = (k as i128) * LN2_Q32 + ((ln_m as i128) << 16);
    let rounded = if total_q32 >= 0 {
        (total_q32 + 32_768) >> 16
    } else {
        -((-total_q32 + 32_768) >> 16)
    };
    check_range(rounded)
}

/// Power `base ^ exp` supporting exact integer powers for negative bases and real powers via `exp(exp * ln(base))`.
pub fn q_pow(base: Q16, exp: Q16) -> Option<Q16> {
    if exp == 0 {
        return Some(ONE);
    }
    if (exp & 0xFFFF) == 0 {
        let n = exp >> 16;
        if n.abs() <= 64 {
            let neg_exp = n < 0;
            let mut e = n.unsigned_abs();
            let mut acc = ONE;
            let mut b = base;
            while e > 0 {
                if (e & 1) != 0 {
                    acc = q_mul(acc, b)?;
                }
                e >>= 1;
                if e > 0 {
                    b = q_mul(b, b)?;
                }
            }
            return if neg_exp { q_div(ONE, acc) } else { Some(acc) };
        }
    }
    if base == 0 {
        return if exp > 0 { Some(0) } else { None };
    }
    if base < 0 {
        return None;
    }
    let l = q_ln(base)?;
    let prod = q_mul(exp, l)?;
    q_exp(prod)
}

/// Parse a decimal number (or `pi`/`-pi`/`e`) into Q16.16.
pub fn parse_q16(raw: &str) -> Option<Q16> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s.eq_ignore_ascii_case("pi") || s.eq_ignore_ascii_case("+pi") {
        return Some(PI);
    }
    if s.eq_ignore_ascii_case("-pi") {
        return Some(-PI);
    }
    if s.eq_ignore_ascii_case("e") || s.eq_ignore_ascii_case("+e") {
        return Some(E_CONST);
    }
    if s.eq_ignore_ascii_case("-e") {
        return Some(-E_CONST);
    }

    let bytes = s.as_bytes();
    let mut i = 0;
    let mut neg = false;
    if bytes[i] == b'-' {
        neg = true;
        i += 1;
    } else if bytes[i] == b'+' {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }

    let mut int_part: u128 = 0;
    let mut frac_part: u128 = 0;
    let mut frac_scale: u128 = 1;
    let mut seen_dot = false;
    let mut digits = 0usize;

    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b'.' {
            if seen_dot {
                return None;
            }
            seen_dot = true;
        } else if ch.is_ascii_digit() {
            digits += 1;
            let d = (ch - b'0') as u128;
            if !seen_dot {
                int_part = int_part.checked_mul(10)?.checked_add(d)?;
                if int_part > 100_000_000 {
                    return None;
                }
            } else if frac_scale < 1_000_000_000 {
                frac_part = frac_part * 10 + d;
                frac_scale *= 10;
            }
        } else {
            return None;
        }
        i += 1;
    }
    if digits == 0 {
        return None;
    }

    let q_int = int_part << 16;
    let q_frac = (frac_part * (ONE as u128) + (frac_scale >> 1)) / frac_scale;
    let total = (q_int + q_frac) as i128;
    let signed = if neg { -total } else { total };
    check_range(signed)
}

/// Format Q16.16 with fixed decimal places (`decimals` in `0..=4`), pure integer rounding.
pub fn fmt_q16(val: Q16, decimals: usize) -> String {
    let dec = decimals.min(4);
    let scale: u128 = match dec {
        0 => 1,
        1 => 10,
        2 => 100,
        3 => 1000,
        _ => 10_000,
    };
    let neg = val < 0;
    let mag = (val as i128).unsigned_abs();
    let scaled = (mag * scale + (HALF as u128)) >> 16;
    if scaled == 0 {
        return match dec {
            0 => String::from("0"),
            1 => String::from("0.0"),
            2 => String::from("0.00"),
            3 => String::from("0.000"),
            _ => String::from("0.0000"),
        };
    }
    let ip = scaled / scale;
    let fp = scaled % scale;
    let sign = if neg { "-" } else { "" };
    match dec {
        0 => format!("{sign}{ip}"),
        1 => format!("{sign}{ip}.{fp:01}"),
        2 => format!("{sign}{ip}.{fp:02}"),
        3 => format!("{sign}{ip}.{fp:03}"),
        _ => format!("{sign}{ip}.{fp:04}"),
    }
}

/// Compact Q16.16 display (up to 2 decimal places, strips trailing zeros).
pub fn fmt_q16_compact(val: Q16) -> String {
    let mut s = fmt_q16(val, 2);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        String::from("0")
    } else {
        s
    }
}
