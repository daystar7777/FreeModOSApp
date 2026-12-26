//! Procedural High-Dynamic-Range Cinema Still Showcase (`420 x 236`, pure integer).
//! Features:
//! 1. Widescreen HDR Sunset Skyline over reflective harbor water with glowing sun,
//!    backlit twilight clouds, layered mountains, metropolitan skyline with lit windows,
//!    and a studio-lit warm portrait / skin-tone lighting sphere cameo.
//! 2. Warm Portrait / Skin-Tone Reference Strip (8 studio skin tones aligned to the
//!    broadcast Vectorscope Skin-Tone I-line).
//! 3. Canonical 24-Patch Macbeth ColorChecker Strip (2 rows x 12 patches including
//!    primaries, natural tones, and 6-step neutral gray ramp).

use studio_io::RgbaImage;

use crate::model::isqrt_u32;

pub const PREVIEW_W: u32 = 420;
pub const PREVIEW_H: u32 = 236;

/// 8 calibrated studio skin-tone swatches spanning deep espresso to fair ivory.
const SKIN_SWATCHES: [(u8, u8, u8); 8] = [
    (82, 52, 40),
    (116, 74, 54),
    (148, 96, 68),
    (176, 118, 86),
    (198, 138, 102),
    (216, 158, 122),
    (230, 178, 144),
    (242, 198, 168),
];

/// Canonical 24-patch Macbeth ColorChecker (2 rows of 12).
/// Row 0: Natural tones + chromatic flowers/foliage/sky/skin.
/// Row 1: 6 vivid primaries (Blue, Green, Red, Yellow, Magenta, Cyan) + 6-step neutral gray ramp.
const MACBETH_24: [[(u8, u8, u8); 12]; 2] = [
    [
        (115, 82, 68),  // Dark Skin
        (194, 150, 130), // Light Skin
        (98, 122, 157), // Blue Sky
        (87, 108, 67),  // Foliage
        (133, 128, 177), // Blue Flower
        (103, 189, 170), // Bluish Green
        (214, 126, 44), // Orange
        (80, 91, 166),  // Purplish Blue
        (193, 90, 99),  // Moderate Red
        (94, 60, 108),  // Purple
        (157, 188, 64), // Yellow Green
        (224, 163, 46), // Orange Yellow
    ],
    [
        (56, 61, 150),  // Blue
        (70, 148, 73),  // Green
        (175, 54, 60),  // Red
        (231, 199, 31), // Yellow
        (187, 86, 149), // Magenta
        (8, 133, 161),  // Cyan
        (243, 243, 242), // White 9.5
        (200, 200, 200), // Neutral 8
        (160, 160, 160), // Neutral 6.5
        (122, 122, 121), // Neutral 5
        (85, 85, 85),   // Neutral 3.5
        (52, 52, 52),   // Black 2
    ],
];

/// Skyline building descriptors `(x0, width, height, warm_windows, cyan_accent)`.
const BUILDINGS: [(i32, i32, i32, bool, bool); 16] = [
    (6, 22, 46, true, false),
    (26, 18, 62, true, true),
    (43, 24, 38, true, false),
    (65, 16, 76, true, false),
    (80, 22, 52, false, true),
    (101, 28, 66, true, false),
    (128, 15, 42, true, false),
    (194, 18, 36, true, false),
    (210, 26, 70, true, true),
    (234, 20, 86, true, false),
    (253, 24, 58, true, false),
    (275, 18, 48, false, true),
    (292, 22, 64, true, false),
    (313, 16, 40, true, false),
    (386, 18, 54, true, false),
    (402, 18, 38, true, true),
];

#[inline]
fn lerp_u8(a: i32, b: i32, t: i32, max_t: i32) -> i32 {
    if max_t <= 0 {
        return a;
    }
    let tc = t.clamp(0, max_t);
    a + ((b - a) * tc) / max_t
}

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// Evaluate HDR sunset sky color at `(x, y)` for `y <= horizon_y`.
fn sky_rgb(x: i32, y: i32, horizon_y: i32, sun_x: i32, sun_y: i32) -> (i32, i32, i32) {
    // Multi-stop vertical twilight gradient: zenith indigo -> violet-rose -> golden orange
    let (mut r, mut g, mut b) = if y < 44 {
        (
            lerp_u8(16, 54, y, 44),
            lerp_u8(30, 56, y, 44),
            lerp_u8(78, 114, y, 44),
        )
    } else if y < 86 {
        let dy = y - 44;
        (
            lerp_u8(54, 178, dy, 42),
            lerp_u8(56, 86, dy, 42),
            lerp_u8(114, 98, dy, 42),
        )
    } else {
        let dy = y - 86;
        let span = (horizon_y - 86).max(1);
        (
            lerp_u8(178, 250, dy, span),
            lerp_u8(86, 174, dy, span),
            lerp_u8(98, 88, dy, span),
        )
    };

    // Glowing setting sun disc + wide atmospheric golden bloom
    let dx = x - sun_x;
    let dy = y - sun_y;
    let dist2 = (dx * dx + dy * dy) as u32;
    let dist = isqrt_u32(dist2) as i32;
    if dist < 120 {
        let fall = 120 - dist;
        let glow = (fall * fall) / 140; // 0..102
        r += (glow * 12) / 10;
        g += (glow * 10) / 10;
        b += (glow * 6) / 10;
    }
    if dist <= 18 {
        let core = 18 - dist;
        r = lerp_u8(r, 255, core, 18);
        g = lerp_u8(g, 248, core, 18);
        b = lerp_u8(b, 214, core, 18);
    }

    // Backlit horizontal twilight cloud bands (deterministic pure-integer waves)
    if y >= 22 && y <= 104 {
        let band = ((x * 7 + y * 19) % 89) - 44;
        let wave = ((x * 3 - y * 11).abs() % 53) - 26;
        let cloud_y = 54 + (band / 6) + (wave / 8);
        let cdist = (y - cloud_y).abs();
        if cdist < 10 {
            let density = (10 - cdist) * 14;
            let sun_prox = (160 - (x - sun_x).abs().min(160)) * 2 / 3;
            let cr = (140 + sun_prox).clamp(0, 252);
            let cg = (74 + sun_prox * 7 / 10).clamp(0, 206);
            let cb = (88 + sun_prox / 3).clamp(0, 152);
            r = lerp_u8(r, cr, density, 180);
            g = lerp_u8(g, cg, density, 180);
            b = lerp_u8(b, cb, density, 180);
        }
    }

    (r.clamp(0, 255), g.clamp(0, 255), b.clamp(0, 255))
}

/// Generate the `420 x 236` preloaded Cinema Still showcase image.
pub fn generate_cinema_still() -> RgbaImage {
    let w = PREVIEW_W as i32;
    let mut img = RgbaImage::new(PREVIEW_W, PREVIEW_H, RgbaImage::pack(14, 16, 22, 255))
        .expect("preview dims valid");

    let horizon_y = 122;
    let scene_bot = 176;
    let sun_x = 166;
    let sun_y = 104;

    // 1. Sky + Distant Mountains + Harbor Water Reflection (`y = 0..176`)
    for y in 0..scene_bot {
        for x in 0..w {
            let (mut r, mut g, mut b) = if y <= horizon_y {
                sky_rgb(x, y, horizon_y, sun_x, sun_y)
            } else {
                // Mirrored harbor water with integer wave shimmer
                let dy = y - horizon_y;
                let ripple = (((x * 13 + dy * 29) % 19) - 9) * (dy + 4) / 28;
                let ref_x = (x + ripple).clamp(0, w - 1);
                let ref_y = (horizon_y - dy * 3 / 2).clamp(0, horizon_y);
                let (sr, sg, sb) = sky_rgb(ref_x, ref_y, horizon_y, sun_x, sun_y);
                // Deepen & cool water slightly away from specular sun reflection column
                let sun_dx = (x - sun_x).abs();
                let shimmer_w = 14 + dy * 5 / 4;
                if sun_dx < shimmer_w && ((y + (x / 5)) % 3 != 0) {
                    let boost = (shimmer_w - sun_dx) * 90 / shimmer_w.max(1);
                    (
                        (sr * 78 / 100 + boost).clamp(0, 255),
                        (sg * 72 / 100 + boost * 4 / 5).clamp(0, 255),
                        (sb * 66 / 100 + boost / 3).clamp(0, 255),
                    )
                } else {
                    (
                        (sr * 42 / 100 + 8).clamp(0, 255),
                        (sg * 48 / 100 + 16).clamp(0, 255),
                        (sb * 58 / 100 + 26).clamp(0, 255),
                    )
                }
            };

            // Distant misty mountain range along horizon
            if y <= horizon_y {
                let m1 = 104
                    + ((x * 5) % 41 - 20).abs() / 2
                    + ((x * 3 + 17) % 29 - 14).abs() / 3;
                if y >= m1 {
                    let fog = (horizon_y - y).clamp(0, 20);
                    r = lerp_u8(r, 42 + fog / 2, 165, 255);
                    g = lerp_u8(g, 40 + fog / 3, 165, 255);
                    b = lerp_u8(b, 64 + fog / 2, 165, 255);
                }
            }

            // Subtle film grain texture (1-2 LSB deterministic noise)
            let grain = (hash_u32((x as u32).wrapping_mul(73) ^ (y as u32).wrapping_mul(197)) & 3) as i32 - 1;
            r = (r + grain).clamp(0, 255);
            g = (g + grain).clamp(0, 255);
            b = (b + grain).clamp(0, 255);

            img.set(x as u32, y as u32, RgbaImage::pack(r as u8, g as u8, b as u8, 255));
        }
    }

    // 2. Metropolitan Skyline Silhouettes + Warm Office Windows + Harbor Reflections
    for &(bx, bw, bh, warm_win, cyan_acc) in &BUILDINGS {
        let top = (horizon_y - bh).max(16);
        let x1 = (bx + bw).min(w);
        for y in top..=horizon_y {
            for x in bx.max(0)..x1 {
                let edge_rim = x == bx || x == x1 - 1 || y == top;
                let mut r = if edge_rim { 34 } else { 18 };
                let mut g = if edge_rim { 34 } else { 22 };
                let mut b = if edge_rim { 46 } else { 32 };

                // Subtle warm bounce from sunset sun side
                if (x - sun_x).abs() < 60 && edge_rim {
                    r += 38;
                    g += 20;
                }

                // Illuminated skyscraper windows
                let lx = x - bx;
                let ly = y - top;
                if lx >= 3 && lx < bw - 3 && ly >= 4 && ly < bh - 4 && (lx % 4) < 2 && (ly % 5) < 2 {
                    let hval = hash_u32(((bx * 31 + lx) as u32) ^ ((ly * 17) as u32));
                    if (hval & 7) < 3 {
                        if cyan_acc && (hval & 15) == 0 {
                            r = 72;
                            g = 216;
                            b = 236;
                        } else if warm_win {
                            r = 250;
                            g = 204;
                            b = 118;
                        }
                    }
                }
                img.set(x as u32, y as u32, RgbaImage::pack(r, g, b, 255));
            }
        }
        // Subtle reflected building silhouette in harbor water
        let ref_h = (bh / 2).min(scene_bot - horizon_y - 2);
        for dy in 1..=ref_h {
            let y = horizon_y + dy;
            if y >= scene_bot {
                break;
            }
            for x in bx.max(0)..x1 {
                if (x + dy) % 2 == 0 {
                    let cur = img.get(x as u32, y as u32);
                    let (cr, cg, cb, _) = RgbaImage::unpack(cur);
                    img.set(
                        x as u32,
                        y as u32,
                        RgbaImage::pack(
                            ((cr as u16 * 2) / 3) as u8,
                            ((cg as u16 * 2) / 3) as u8,
                            ((cb as u16 * 3) / 4) as u8,
                            255,
                        ),
                    );
                }
            }
        }
    }

    // 3. Warm Studio Portrait Lighting Sphere / Cameo on Right Foreground (`cx=352, cy=88, r=30`)
    // Gives real curved 3D skin-tone highlight-to-shadow roll-off directly visible on Parade & Vectorscope!
    let sx = 352;
    let sy = 90;
    let sr = 30;
    for y in (sy - sr - 2).max(0)..=(sy + sr + 2).min(scene_bot - 1) {
        for x in (sx - sr - 2).max(0)..=(sx + sr + 2).min(w - 1) {
            let dx = x - sx;
            let dy = y - sy;
            let d2 = dx * dx + dy * dy;
            if d2 <= sr * sr {
                // Lambertian + warm golden key light from upper-left (toward sun) + cool teal fill from right
                let nz = isqrt_u32((sr * sr - d2) as u32) as i32;
                // Light dir approx (-20, -14, 22) normalized to ~33
                let key = ((-dx * 20 - dy * 14 + nz * 22) / 33).clamp(0, sr);
                // Cool cyan rim/fill light from right-bottom (+dx)
                let fill = ((dx * 24 + nz * 12) / 30).clamp(0, sr);
                // Specular highlight
                let spec_dx = dx + 11;
                let spec_dy = dy + 9;
                let spec_d2 = spec_dx * spec_dx + spec_dy * spec_dy;
                let spec = if spec_d2 < 81 { (81 - spec_d2) * 55 / 81 } else { 0 };

                let r = (74 + (key * 158) / sr + (fill * 12) / sr + spec).clamp(0, 255);
                let g = (48 + (key * 116) / sr + (fill * 32) / sr + spec * 9 / 10).clamp(0, 255);
                let b = (40 + (key * 86) / sr + (fill * 48) / sr + spec * 7 / 10).clamp(0, 255);
                img.set(x as u32, y as u32, RgbaImage::pack(r as u8, g as u8, b as u8, 255));
            } else if d2 <= (sr + 1) * (sr + 1) {
                // Soft dark bezel around skin sphere cameo
                img.set(x as u32, y as u32, RgbaImage::pack(22, 24, 30, 255));
            }
        }
    }

    // 4. Dark Cinema Divider Band (`y = 176..178`)
    for y in 176..178 {
        for x in 0..w {
            img.set(x as u32, y as u32, RgbaImage::pack(12, 14, 18, 255));
        }
    }

    // 5. Warm Portrait / Skin-Tone Reference Swatch Strip (`y = 178..196`)
    let skin_pad_x = 6;
    let skin_span = w - skin_pad_x * 2;
    for i in 0..SKIN_SWATCHES.len() {
        let x0 = skin_pad_x + (i as i32 * skin_span) / SKIN_SWATCHES.len() as i32 + 1;
        let x1 = skin_pad_x + ((i as i32 + 1) * skin_span) / SKIN_SWATCHES.len() as i32 - 2;
        let (sr, sg, sb) = SKIN_SWATCHES[i];
        for y in 179..195 {
            // Subtle vertical studio sheen across each swatch
            let shade = if y < 183 { 8 } else if y > 191 { -8 } else { 0 };
            let r = (sr as i32 + shade).clamp(0, 255) as u8;
            let g = (sg as i32 + shade).clamp(0, 255) as u8;
            let b = (sb as i32 + shade).clamp(0, 255) as u8;
            for x in x0..x1 {
                img.set(x as u32, y as u32, RgbaImage::pack(r, g, b, 255));
            }
        }
    }

    // 6. Macbeth 24-Patch ColorChecker Strip (`y = 198..234`, 2 rows x 12 cols)
    let mac_pad_x = 6;
    let mac_span = w - mac_pad_x * 2;
    for row in 0..2 {
        let y0 = 198 + (row as i32) * 18;
        let y1 = y0 + 16;
        for col in 0..12 {
            let x0 = mac_pad_x + (col as i32 * mac_span) / 12 + 1;
            let x1 = mac_pad_x + ((col as i32 + 1) * mac_span) / 12 - 2;
            let (mr, mg, mb) = MACBETH_24[row][col];
            for y in y0..y1 {
                for x in x0..x1 {
                    img.set(x as u32, y as u32, RgbaImage::pack(mr, mg, mb, 255));
                }
            }
        }
    }

    img
}
