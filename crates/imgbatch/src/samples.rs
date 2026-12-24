//! Rich procedural starter images (pure integer, zero-float) so ImgBatch opens
//! with colorful, varied photography/graphics samples ready for instant preview & batch export.

use alloc::string::String;
use alloc::vec::Vec;

use crate::codecs::{Image, ImageFormat};

pub struct StarterSample {
    pub name: String,
    pub format: ImageFormat,
    pub image: Image,
}

#[inline]
fn lerp_u8(a: u8, b: u8, num: i32, den: i32) -> u8 {
    let t = num.clamp(0, den.max(1));
    let v = (a as i32) + (((b as i32) - (a as i32)) * t) / den.max(1);
    v.clamp(0, 255) as u8
}

#[inline]
fn lerp_rgb(c0: (u8, u8, u8), c1: (u8, u8, u8), num: i32, den: i32) -> (u8, u8, u8) {
    (
        lerp_u8(c0.0, c1.0, num, den),
        lerp_u8(c0.1, c1.1, num, den),
        lerp_u8(c0.2, c1.2, num, den),
    )
}

#[inline]
fn hash2d(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// 1. Alpine Sunset over Reflection Lake (160x120) — rich sky gradients, glowing sun, layered mountains, lake shimmer.
pub fn alpine_sunset() -> Image {
    let (w, h) = (160u32, 120u32);
    let mut img = Image::new(w, h, 0).expect("valid dims");
    let horizon = 74i32;
    let sun_x = 104i32;
    let sun_y = 46i32;

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let (mut r, mut g, mut b) = if y < horizon {
                // Multi-stop sunset sky: deep twilight indigo -> rose magenta -> warm amber gold
                if y < 34 {
                    lerp_rgb((18, 22, 62), (108, 42, 108), y, 34)
                } else if y < 56 {
                    lerp_rgb((108, 42, 108), (224, 92, 68), y - 34, 22)
                } else {
                    lerp_rgb((224, 92, 68), (252, 198, 92), y - 56, horizon - 56)
                }
            } else {
                // Lake reflection with subtle horizontal wave ripples
                let dy = y - horizon;
                let wave = (((x * 5 + dy * 13) % 19) - 9).abs() / 3;
                let ry = (horizon - 1 - dy + wave).clamp(0, horizon - 1);
                let sky = if ry < 34 {
                    lerp_rgb((14, 20, 54), (86, 36, 94), ry, 34)
                } else if ry < 56 {
                    lerp_rgb((86, 36, 94), (186, 76, 62), ry - 34, 22)
                } else {
                    lerp_rgb((186, 76, 62), (218, 162, 82), ry - 56, horizon - 56)
                };
                // Darken lake slightly towards foreground
                let shade = 220 - (dy * 95 / (h as i32 - horizon));
                (
                    ((sky.0 as i32 * shade) >> 8) as u8,
                    ((sky.1 as i32 * shade) >> 8) as u8,
                    ((sky.2 as i32 * shade) >> 8) as u8,
                )
            };

            // Glowing solar disc + halo
            let dx = x - sun_x;
            let dy_sun = y - sun_y;
            let dist2 = dx * dx + dy_sun * dy_sun;
            if y < horizon {
                if dist2 < 144 {
                    r = 255;
                    g = 246;
                    b = 198;
                } else if dist2 < 900 {
                    let glow = ((900 - dist2) * 140) / 900;
                    r = (r as i32 + glow).min(255) as u8;
                    g = (g as i32 + glow * 3 / 4).min(255) as u8;
                    b = (b as i32 + glow / 3).min(255) as u8;
                }
            } else {
                // Shimmering sun pillar in the water
                let dy_w = y - horizon;
                let jitter = ((y * 7) % 5) - 2;
                let pillar_w = 10 + dy_w / 4;
                if (x - sun_x + jitter).abs() < pillar_w && (y % 2 == 0 || (x + y) % 3 == 0) {
                    let strength = 150 - (x - sun_x).abs() * 110 / pillar_w.max(1);
                    r = (r as i32 + strength.max(0)).min(255) as u8;
                    g = (g as i32 + (strength * 3 / 4).max(0)).min(255) as u8;
                    b = (b as i32 + (strength / 3).max(0)).min(255) as u8;
                }
            }

            // Distant mountain range (purple-blue)
            let m1 = 58
                - ((x - 28).abs() / 2).min(22) * -1
                - (22 - ((x - 30).abs() * 2 / 3).min(22))
                - (18 - ((x - 126).abs() / 2).min(18));
            let m1_ridge = (56 - (24 - ((x - 36).abs() * 3 / 4).min(24))
                - (16 - ((x - 134).abs() * 2 / 3).min(16))
                + ((x * 3) % 5) / 2)
                .clamp(24, horizon);
            let _ = m1;
            if y >= m1_ridge && y < horizon {
                let t = y - m1_ridge;
                let base = lerp_rgb((66, 46, 98), (38, 30, 68), t, (horizon - m1_ridge).max(1));
                // Snow cap highlight on left slope
                if t < 6 && x < 38 {
                    (r, g, b) = lerp_rgb((242, 206, 204), base, t, 6);
                } else {
                    (r, g, b) = base;
                }
            }

            // Foreground ridge + pine silhouette
            let m2_ridge = (65 - (15 - ((x - 78).abs() * 2 / 3).min(15))
                - (14 - ((x - 14).abs() * 2 / 3).min(14))
                - ((x % 7 == 0) as i32) * 3)
                .clamp(42, horizon);
            if y >= m2_ridge && y < horizon {
                (r, g, b) = lerp_rgb((24, 34, 48), (12, 18, 28), y - m2_ridge, (horizon - m2_ridge).max(1));
            }

            // Stars in upper twilight sky
            if y < 28 && (hash2d(x, y) & 0xFF) == 0 {
                r = 238;
                g = 242;
                b = 255;
            }

            img.set(x as u32, y as u32, Image::rgb(r, g, b));
        }
    }
    img
}

/// 2. Neon Citygrid (160x120) — synthwave perspective grid, glowing cyan/magenta skyline, ringed sun.
pub fn neon_citygrid() -> Image {
    let (w, h) = (160u32, 120u32);
    let mut img = Image::new(w, h, 0).expect("valid dims");
    let horizon = 68i32;

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let (mut r, mut g, mut b) = if y < horizon {
                lerp_rgb((10, 8, 34), (78, 18, 108), y, horizon)
            } else {
                lerp_rgb((36, 10, 62), (10, 14, 32), y - horizon, h as i32 - horizon)
            };

            // Striped synthwave sun centered at (80, 42)
            let dx = x - 80;
            let dy = y - 42;
            if y < horizon && dx * dx + dy * dy < 441 {
                let stripe = y > 40 && ((y - 40) % 5 == 0);
                if !stripe {
                    (r, g, b) = lerp_rgb((255, 224, 82), (242, 46, 138), y - 21, 42);
                }
            }

            // Skyline buildings along the horizon
            let bx = x / 12;
            let bh = 10 + ((hash2d(bx, 7) % 24) as i32);
            let btop = horizon - bh;
            if y >= btop && y < horizon && (x % 12) >= 1 && (x % 12) <= 10 {
                (r, g, b) = (14, 18, 36);
                // Cyan/gold lit office windows
                let lx = (x % 12) - 2;
                let ly = y - btop - 2;
                if lx >= 0 && ly >= 0 && (lx % 3 == 0) && (ly % 4 == 0) && (hash2d(x, y) % 3 != 0) {
                    if (bx + ly) % 2 == 0 {
                        (r, g, b) = (56, 228, 255);
                    } else {
                        (r, g, b) = (255, 196, 78);
                    }
                }
            }

            // Perspective neon floor grid below horizon
            if y >= horizon {
                let gy = (y - horizon).max(1);
                let horiz_line = (120 / (gy + 3)) != (120 / (gy + 4));
                let px_proj = ((x - 80) * 28) / (gy + 4);
                let vert_line = (px_proj.rem_euclid(14)) == 0;
                if y == horizon {
                    (r, g, b) = (255, 92, 220);
                } else if horiz_line || vert_line {
                    let bright = 180 + (gy * 75 / (h as i32 - horizon));
                    r = ((56 * bright) >> 8).min(255) as u8;
                    g = ((224 * bright) >> 8).min(255) as u8;
                    b = ((255 * bright) >> 8).min(255) as u8;
                }
            } else if y < 30 && (hash2d(x + 19, y) & 0x7F) == 0 {
                (r, g, b) = (210, 238, 255);
            }

            img.set(x as u32, y as u32, Image::rgb(r, g, b));
        }
    }
    img
}

/// 3. Prism Studio Calibration Chart (160x120) — color bars, smooth rainbow gradient, grayscale ramp, target rings.
pub fn prism_studio() -> Image {
    let (w, h) = (160u32, 120u32);
    let mut img = Image::new(w, h, 0).expect("valid dims");
    const BARS: [(u8, u8, u8); 8] = [
        (240, 240, 240),
        (248, 214, 48),
        (46, 218, 228),
        (62, 210, 108),
        (228, 74, 214),
        (238, 66, 78),
        (56, 118, 246),
        (26, 32, 46),
    ];

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let (r, g, b) = if y < 44 {
                // SMPTE-inspired top color bars
                let idx = ((x * 8) / w as i32).clamp(0, 7) as usize;
                BARS[idx]
            } else if y < 64 {
                // Continuous HSV-like spectrum gradient
                let seg = (x * 6) / w as i32;
                let frac = ((x * 6) % w as i32) * 255 / w as i32;
                let f = frac.clamp(0, 255) as u8;
                let inv = 255 - f;
                match seg {
                    0 => (255, f, 20),
                    1 => (inv, 255, 20),
                    2 => (20, 255, f),
                    3 => (20, inv, 255),
                    4 => (f, 20, 255),
                    _ => (255, 20, inv),
                }
            } else if y < 80 {
                // 16-step grayscale luminance wedge
                let step = ((x * 16) / w as i32).clamp(0, 15);
                let v = (step * 17) as u8;
                (v, v, v)
            } else if x < 80 {
                // High-frequency sharpness checkerboard + diagonal bars
                let c = (((x / 4) + (y / 4)) & 1) == 0;
                if c { (236, 242, 250) } else { (28, 36, 52) }
            } else {
                // Concentric sharpness target rings
                let dx = x - 120;
                let dy = y - 100;
                let d2 = dx * dx + dy * dy;
                let ring = ((d2 as u32).isqrt() / 3) & 1;
                if d2 < 16 {
                    (250, 78, 96)
                } else if ring == 0 {
                    (242, 246, 252)
                } else {
                    (32, 68, 128)
                }
            };
            img.set(x as u32, y as u32, Image::rgb(r, g, b));
        }
    }
    img
}

/// 4. Botanical Emerald Mosaic (128x128) — layered leaves, warm gold accents, organic gradients.
pub fn botanical_leaf() -> Image {
    let (w, h) = (128u32, 128u32);
    let mut img = Image::new(w, h, 0).expect("valid dims");
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            // Soft sage-cream background gradient
            let (mut r, mut g, mut b) = lerp_rgb((22, 48, 44), (44, 82, 68), x + y, 256);

            // Central botanical leaf silhouette + ribs
            let dx = x - 64;
            let dy = y - 64;
            let u = (dx + dy) * 7 / 10;
            let v = (dy - dx) * 7 / 10;
            let leaf_w = (46 - (u.abs() * 46 / 54)).max(0);
            if u.abs() < 52 && v.abs() < leaf_w {
                let rib = ((u + v.abs() * 2) % 10).abs() <= 1;
                let mid = v.abs() <= 1;
                let base = lerp_rgb((34, 152, 98), (118, 214, 134), 52 - u, 104);
                if mid {
                    (r, g, b) = (232, 224, 146);
                } else if rib {
                    (r, g, b) = lerp_rgb(base, (198, 242, 178), 1, 2);
                } else {
                    (r, g, b) = base;
                }
            }

            // Golden dewdrop accents
            for (cx, cy, rad) in [(32, 36, 9), (96, 92, 11), (96, 32, 6), (34, 94, 7)] {
                let ddx = x - cx;
                let ddy = y - cy;
                let d2 = ddx * ddx + ddy * ddy;
                if d2 < rad * rad {
                    let hi = (ddx + 2) * (ddx + 2) + (ddy + 2) * (ddy + 2) < (rad * rad) / 4;
                    (r, g, b) = if hi { (255, 250, 214) } else { (236, 186, 74) };
                }
            }

            img.set(x as u32, y as u32, Image::rgb(r, g, b));
        }
    }
    img
}

/// 5. Geometric Prism Emblem (96x96) — bold diagonal planes and crisp icon geometry.
pub fn pixel_emblem() -> Image {
    let (w, h) = (96u32, 96u32);
    let mut img = Image::new(w, h, 0).expect("valid dims");
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let (mut r, mut g, mut b) = lerp_rgb((18, 24, 46), (38, 22, 68), y, h as i32);
            let dx = x - 48;
            let dy = y - 48;
            let manhattan = dx.abs() + dy.abs();
            if manhattan < 38 {
                if dx < 0 && dy < 0 {
                    (r, g, b) = lerp_rgb((56, 189, 248), (37, 99, 235), manhattan, 38);
                } else if dx >= 0 && dy < 0 {
                    (r, g, b) = lerp_rgb((192, 132, 252), (126, 34, 206), manhattan, 38);
                } else if dx < 0 && dy >= 0 {
                    (r, g, b) = lerp_rgb((52, 211, 153), (16, 128, 112), manhattan, 38);
                } else {
                    (r, g, b) = lerp_rgb((251, 146, 60), (225, 29, 72), manhattan, 38);
                }
            }
            // Crisp white inner diamond outline
            if (manhattan - 22).abs() <= 1 {
                (r, g, b) = (246, 250, 255);
            }
            img.set(x as u32, y as u32, Image::rgb(r, g, b));
        }
    }
    img
}

/// Extra procedural pattern generator for the `+ Sample` button.
pub fn extra_sample(index: usize) -> StarterSample {
    match index % 3 {
        0 => {
            let (w, h) = (144u32, 108u32);
            let mut img = Image::new(w, h, 0).expect("valid dims");
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let wave = ((x * 3 + y * 2) % 36 - 18).abs();
                    let (r, g, b) = lerp_rgb((12, 64, 128), (64, 228, 214), wave, 18);
                    let foam = ((x + y * 2) % 24 == 0) as u8 * 48;
                    img.set(
                        x as u32,
                        y as u32,
                        Image::rgb(r.saturating_add(foam), g.saturating_add(foam), b.saturating_add(foam)),
                    );
                }
            }
            StarterSample {
                name: alloc::format!("ocean_wave_{}.png", index + 1),
                format: ImageFormat::Png,
                image: img,
            }
        }
        1 => {
            let (w, h) = (128u32, 128u32);
            let mut img = Image::new(w, h, 0).expect("valid dims");
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let dx = x - 64;
                    let dy = y - 64;
                    let dist = ((dx * dx + dy * dy) as u32).isqrt() as i32;
                    let band = (dist / 8) % 4;
                    let c = match band {
                        0 => (244, 114, 182),
                        1 => (167, 139, 250),
                        2 => (56, 189, 248),
                        _ => (251, 191, 36),
                    };
                    let shade = 255 - (dist * 2).min(140);
                    img.set(
                        x as u32,
                        y as u32,
                        Image::rgb(
                            ((c.0 as i32 * shade) >> 8) as u8,
                            ((c.1 as i32 * shade) >> 8) as u8,
                            ((c.2 as i32 * shade) >> 8) as u8,
                        ),
                    );
                }
            }
            StarterSample {
                name: alloc::format!("mandala_rings_{}.ppm", index + 1),
                format: ImageFormat::Ppm,
                image: img,
            }
        }
        _ => {
            let (w, h) = (120u32, 96u32);
            let mut img = Image::new(w, h, 0).expect("valid dims");
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let tile = ((x / 12) + (y / 12)) & 1;
                    let c = if tile == 0 {
                        lerp_rgb((248, 113, 113), (251, 191, 36), x, w as i32)
                    } else {
                        lerp_rgb((30, 41, 59), (71, 85, 105), y, h as i32)
                    };
                    img.set(x as u32, y as u32, Image::rgb(c.0, c.1, c.2));
                }
            }
            StarterSample {
                name: alloc::format!("warm_tiles_{}.bmp", index + 1),
                format: ImageFormat::Bmp,
                image: img,
            }
        }
    }
}

pub fn default_samples() -> Vec<StarterSample> {
    alloc::vec![
        StarterSample {
            name: String::from("alpine_sunset.png"),
            format: ImageFormat::Png,
            image: alpine_sunset(),
        },
        StarterSample {
            name: String::from("neon_citygrid.bmp"),
            format: ImageFormat::Bmp,
            image: neon_citygrid(),
        },
        StarterSample {
            name: String::from("prism_studio.ppm"),
            format: ImageFormat::Ppm,
            image: prism_studio(),
        },
        StarterSample {
            name: String::from("botanical_leaf.png"),
            format: ImageFormat::Png,
            image: botanical_leaf(),
        },
        StarterSample {
            name: String::from("pixel_emblem.bmp"),
            format: ImageFormat::Bmp,
            image: pixel_emblem(),
        },
    ]
}
