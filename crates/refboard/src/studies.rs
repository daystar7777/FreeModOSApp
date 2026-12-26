//! RefBoard — Pure-integer procedural artist study card generator, image resizer,
//! and 8-color dominant board palette quantization engine.
//! ZERO floats (`#![deny(clippy::float_arithmetic)]` clean).

use alloc::{format, vec, vec::Vec};
use studio_io::RgbaImage;

use crate::model::{
    default_fallback_palette, isqrt_u64, lerp_rgb, rgb_to_luma, StudyPreset, SwatchColor,
    PALETTE_SLOTS,
};

#[inline]
const fn clamp_u8(v: i32) -> u8 {
    if v < 0 {
        0
    } else if v > 255 {
        255
    } else {
        v as u8
    }
}

#[inline]
const fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    RgbaImage::pack(r, g, b, 255)
}

#[inline]
fn blend_px(bg: u32, fg_r: u8, fg_g: u8, fg_b: u8, alpha: u8) -> u32 {
    if alpha == 0 {
        return bg;
    }
    if alpha == 255 {
        return pack_rgb(fg_r, fg_g, fg_b);
    }
    let (br, bgc, bb, _) = RgbaImage::unpack(bg);
    let a = alpha as u32;
    let inv = 255 - a;
    let r = ((fg_r as u32 * a + br as u32 * inv + 127) / 255) as u8;
    let g = ((fg_g as u32 * a + bgc as u32 * inv + 127) / 255) as u8;
    let b = ((fg_b as u32 * a + bb as u32 * inv + 127) / 255) as u8;
    pack_rgb(r, g, b)
}

fn fill_rect_blend(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    rgb: (u8, u8, u8),
    alpha: u8,
) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width as i32);
    let y1 = (y + h).min(img.height as i32);
    for py in y0..y1 {
        for px in x0..x1 {
            let cur = img.get(px as u32, py as u32);
            img.set(px as u32, py as u32, blend_px(cur, rgb.0, rgb.1, rgb.2, alpha));
        }
    }
}

fn fill_ellipse_blend(
    img: &mut RgbaImage,
    cx: i32,
    cy: i32,
    rx: i32,
    ry: i32,
    rgb: (u8, u8, u8),
    alpha: u8,
) {
    if rx <= 0 || ry <= 0 {
        return;
    }
    let rx2 = (rx as i64) * (rx as i64);
    let ry2 = (ry as i64) * (ry as i64);
    let lim = rx2 * ry2;
    let x0 = (cx - rx).max(0);
    let x1 = (cx + rx).min(img.width as i32 - 1);
    let y0 = (cy - ry).max(0);
    let y1 = (cy + ry).min(img.height as i32 - 1);
    for py in y0..=y1 {
        let dy = (py - cy) as i64;
        let dy2 = dy * dy * rx2;
        for px in x0..=x1 {
            let dx = (px - cx) as i64;
            let d = dx * dx * ry2 + dy2;
            if d <= lim {
                let cur = img.get(px as u32, py as u32);
                img.set(px as u32, py as u32, blend_px(cur, rgb.0, rgb.1, rgb.2, alpha));
            }
        }
    }
}

/// Generate a crisp procedural artist study card (`RgbaImage`) in pure integer math.
pub fn generate_study(preset: StudyPreset) -> RgbaImage {
    match preset {
        StudyPreset::RimLightingSphere => gen_rim_lighting_sphere(),
        StudyPreset::SunsetSkyPalette => gen_sunset_sky_palette(),
        StudyPreset::MechSilhouette => gen_mech_silhouette(),
        StudyPreset::MaterialRoughness => gen_material_roughness(),
        StudyPreset::ColorWheelHarmony => gen_color_wheel_harmony(),
        StudyPreset::NeonAlleyMood => gen_neon_alley_mood(),
        StudyPreset::ValueScaleSteps => gen_value_scale_steps(),
        StudyPreset::SubsurfaceOrb => gen_subsurface_orb(),
    }
}

/// Study 1: Warm 4200K key light + deep indigo core shadow + crisp cyan Fresnel rim light.
fn gen_rim_lighting_sphere() -> RgbaImage {
    let (w, h) = StudyPreset::RimLightingSphere.dimensions();
    let mut img = RgbaImage::new(w, h, pack_rgb(18, 22, 34)).unwrap();

    // Vertical studio backdrop gradient + ground horizon at y = 104
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let rgb = if y < 106 {
                let base = lerp_rgb((24, 30, 48), (15, 18, 30), y, 106);
                // Subtle warm glow top-left, subtle cyan bounce right
                let dx_w = x - 34;
                let dy_w = y - 24;
                let dist_w = isqrt_u64((dx_w * dx_w + dy_w * dy_w) as u64) as i32;
                let warm_add = (90 - dist_w).max(0) / 5;

                let dx_c = x - 156;
                let dy_c = y - 62;
                let dist_c = isqrt_u64((dx_c * dx_c + dy_c * dy_c) as u64) as i32;
                let cyan_add = (85 - dist_c).max(0) / 4;

                (
                    clamp_u8(base.0 as i32 + warm_add),
                    clamp_u8(base.1 as i32 + warm_add * 2 / 3 + cyan_add),
                    clamp_u8(base.2 as i32 + warm_add / 4 + cyan_add + cyan_add / 3),
                )
            } else {
                lerp_rgb((20, 24, 36), (11, 13, 21), y - 106, h as i32 - 106)
            };
            img.set(x as u32, y as u32, pack_rgb(rgb.0, rgb.1, rgb.2));
        }
    }

    // Horizon line subtle highlight
    fill_rect_blend(&mut img, 0, 106, w as i32, 1, (56, 70, 98), 110);

    // Soft cast shadow on ground plane
    fill_ellipse_blend(&mut img, 106, 122, 54, 13, (6, 8, 14), 175);
    fill_ellipse_blend(&mut img, 102, 121, 38, 8, (4, 5, 10), 210);

    // 3D sphere centered at (90, 68), radius 48
    let cx = 90i32;
    let cy = 68i32;
    let rad = 48i32;
    let r2 = rad * rad;

    // Light vectors scaled to length ~256
    // Key light (warm 4200K, upper-left-front): (-148, -148, 148)
    // Rim light (electric cyan, right-back): (200, -40, -155)
    for y in (cy - rad)..=(cy + rad) {
        let dy = y - cy;
        for x in (cx - rad)..=(cx + rad) {
            let dx = x - cx;
            let d2 = dx * dx + dy * dy;
            if d2 > r2 {
                continue;
            }
            let dz = isqrt_u64((r2 - d2) as u64) as i32;
            // Unit normal scaled to [-256, 256]
            let nx = (dx * 256) / rad;
            let ny = (dy * 256) / rad;
            let nz = (dz * 256) / rad;

            // Key light diffuse dot product in [0, 256]
            let key_dot = ((nx * (-148) + ny * (-148) + nz * 148) >> 8).max(0);
            // Half-vector specular for key light H ~ (-96, -96, 218)
            let spec_dot = ((nx * (-96) + ny * (-96) + nz * 218) >> 8).max(0);
            let s2 = (spec_dot * spec_dot) >> 8;
            let s4 = (s2 * s2) >> 8;
            let s8 = (s4 * s4) >> 8;
            let spec = (s8 * s2) >> 8;

            // Fresnel rim term (strong near nz == 0 on right/top-right side)
            let edge = 256 - nz;
            let fresnel = (edge * edge) >> 8;
            let rim_side = ((nx * 224 + ny * (-50) + 128 * 256) >> 8).clamp(0, 256);
            let rim = (fresnel * rim_side) >> 8;
            let rim_sharp = (rim * rim) >> 8;

            // Subtle warm bounce from ground below
            let bounce = (ny.max(0) * 64) >> 8;

            // Base sphere albedo (warm neutral plaster/ceramic #C8B4A0) + indigo shadow core
            let shadow_r = 26i32;
            let shadow_g = 34i32;
            let shadow_b = 64i32;

            let r = shadow_r
                + (key_dot * 224) / 256
                + (spec * 180) / 256
                + (rim * 35) / 256
                + (rim_sharp * 80) / 256
                + (bounce * 42) / 256;
            let g = shadow_g
                + (key_dot * 168) / 256
                + (spec * 155) / 256
                + (rim * 185) / 256
                + (rim_sharp * 130) / 256
                + (bounce * 34) / 256;
            let b = shadow_b
                + (key_dot * 96) / 256
                + (spec * 120) / 256
                + (rim * 215) / 256
                + (rim_sharp * 145) / 256
                + (bounce * 48) / 256;

            img.set(x as u32, y as u32, pack_rgb(clamp_u8(r), clamp_u8(g), clamp_u8(b)));
        }
    }

    // Small reference key-light and rim-light swatch pips in bottom-left
    fill_rect_blend(&mut img, 10, 134, 14, 8, (255, 198, 118), 255);
    fill_rect_blend(&mut img, 28, 134, 14, 8, (44, 232, 245), 255);
    fill_rect_blend(&mut img, 46, 134, 14, 8, (32, 42, 78), 255);

    img
}

/// Study 2: Atmospheric Sunset Sky Palette with volumetric clouds & silhouetted horizon.
fn gen_sunset_sky_palette() -> RgbaImage {
    let (w, h) = StudyPreset::SunsetSkyPalette.dimensions();
    let mut img = RgbaImage::new(w, h, pack_rgb(28, 27, 75)).unwrap();
    let horizon_y = 92i32;

    // Multi-stop sky gradient
    let stops: [(i32, (u8, u8, u8)); 5] = [
        (0, (24, 24, 68)),
        (26, (96, 42, 108)),
        (52, (206, 72, 92)),
        (74, (246, 140, 64)),
        (92, (255, 224, 128)),
    ];

    for y in 0..horizon_y {
        let mut col = stops[0].1;
        for si in 0..(stops.len() - 1) {
            let (y0, c0) = stops[si];
            let (y1, c1) = stops[si + 1];
            if y >= y0 && y <= y1 {
                col = lerp_rgb(c0, c1, y - y0, y1 - y0);
                break;
            }
        }
        for x in 0..w as i32 {
            // Subtle warm radial bloom around sun at (104, 82)
            let dx = x - 104;
            let dy = y - 82;
            let dist = isqrt_u64((dx * dx + dy * dy) as u64) as i32;
            let glow = (56 - dist).max(0);
            let r = clamp_u8(col.0 as i32 + glow * 2 / 3);
            let g = clamp_u8(col.1 as i32 + glow / 2);
            let b = clamp_u8(col.2 as i32 + glow / 5);
            img.set(x as u32, y as u32, pack_rgb(r, g, b));
        }
    }

    // Setting sun disc
    fill_ellipse_blend(&mut img, 104, 82, 16, 16, (255, 246, 198), 235);
    fill_ellipse_blend(&mut img, 104, 82, 11, 11, (255, 252, 232), 255);

    // Volumetric layered clouds (violet shadow top + coral/gold underlit base)
    let clouds: [(i32, i32, i32, i32); 6] = [
        (44, 34, 36, 9),
        (68, 38, 28, 7),
        (148, 28, 40, 10),
        (166, 34, 28, 7),
        (36, 62, 34, 6),
        (158, 58, 36, 7),
    ];
    for &(cx, cy, rx, ry) in &clouds {
        fill_ellipse_blend(&mut img, cx, cy - 2, rx, ry, (72, 34, 86), 175);
        fill_ellipse_blend(&mut img, cx + 2, cy + 2, rx - 4, (ry - 2).max(3), (248, 134, 78), 165);
        fill_ellipse_blend(&mut img, cx, cy + ry / 2 + 1, rx - 8, 2, (255, 220, 132), 185);
    }

    // Reflective water strip below horizon
    for y in horizon_y..h as i32 {
        let dy = y - horizon_y;
        let base = lerp_rgb((152, 68, 78), (24, 20, 44), dy, h as i32 - horizon_y);
        for x in 0..w as i32 {
            // Shimmering sun reflection column near x = 104
            let spread = 8 + dy * 2 / 3;
            let wave = ((y * 13 + x * 3) & 7) - 3;
            let dx = (x - 104 + wave).abs();
            let col = if dx < spread && ((y + (x / 7)) % 2 == 0) {
                lerp_rgb((255, 218, 120), base, dx, spread)
            } else {
                base
            };
            img.set(x as u32, y as u32, pack_rgb(col.0, col.1, col.2));
        }
    }

    // Silhouetted distant sci-fi mesa ridge & towers at horizon
    for x in 0..w as i32 {
        let m1 = 10 - ((x - 28).abs() / 3).min(10);
        let m2 = 14 - ((x - 164).abs() / 3).min(14);
        let m3 = if (52..=62).contains(&x) { 12 } else if (134..=142).contains(&x) { 9 } else { 0 };
        let ridge = m1.max(m2).max(m3).max(2);
        for y in (horizon_y - ridge)..=horizon_y + 2 {
            if y >= 0 && y < h as i32 {
                img.set(x as u32, y as u32, pack_rgb(20, 17, 36));
            }
        }
    }

    img
}

/// Study 3: Iconic Sci-Fi Mech Silhouette with cyan visor slit, warm shoulder beacon & rim light.
fn gen_mech_silhouette() -> RgbaImage {
    let (w, h) = StudyPreset::MechSilhouette.dimensions();
    let mut img = RgbaImage::new(w, h, pack_rgb(22, 28, 38)).unwrap();

    // Studio slate-teal backdrop + subtle blueprint grid + central backlight halo
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let base = lerp_rgb((30, 40, 56), (18, 22, 32), y, h as i32);
            let dx = x - 76;
            let dy = y - 78;
            let dist = isqrt_u64((dx * dx + dy * dy) as u64) as i32;
            let halo = (74 - dist).max(0) / 2;
            let grid_boost = if x % 16 == 0 || y % 16 == 0 { 10 } else { 0 };
            let r = clamp_u8(base.0 as i32 + halo / 2 + grid_boost);
            let g = clamp_u8(base.1 as i32 + halo + grid_boost);
            let b = clamp_u8(base.2 as i32 + halo + halo / 3 + grid_boost);
            img.set(x as u32, y as u32, pack_rgb(r, g, b));
        }
    }

    // Ground shadow
    fill_ellipse_blend(&mut img, 76, 162, 42, 7, (8, 10, 16), 200);

    let armor = (25u8, 30u8, 42u8);
    let armor_hi = (48u8, 58u8, 76u8);
    let armor_dark = (14u8, 18u8, 26u8);
    let rim_cyan = (52u8, 236u8, 250u8);

    // Antenna fin on right shoulder
    fill_rect_blend(&mut img, 108, 16, 3, 28, armor_hi, 255);
    fill_rect_blend(&mut img, 111, 16, 1, 28, rim_cyan, 190);

    // Legs & Armored Boots
    fill_rect_blend(&mut img, 50, 104, 18, 48, armor, 255);
    fill_rect_blend(&mut img, 84, 104, 18, 48, armor, 255);
    fill_rect_blend(&mut img, 44, 146, 26, 14, armor_dark, 255);
    fill_rect_blend(&mut img, 82, 146, 26, 14, armor_dark, 255);
    // Knee plates & cyan rim along right leg
    fill_rect_blend(&mut img, 52, 116, 14, 12, armor_hi, 255);
    fill_rect_blend(&mut img, 86, 116, 14, 12, armor_hi, 255);
    fill_rect_blend(&mut img, 102, 104, 2, 54, rim_cyan, 210);

    // Pelvis / Waist core
    fill_rect_blend(&mut img, 56, 86, 40, 20, armor_dark, 255);
    fill_rect_blend(&mut img, 64, 90, 24, 14, armor_hi, 255);

    // Main Torso Armor (broad V-taper)
    for row in 0..42 {
        let y = 44 + row;
        let half_w = 34 - row / 3;
        fill_rect_blend(&mut img, 76 - half_w, y, half_w * 2, 1, armor, 255);
        // Right-edge cyan rim highlight
        fill_rect_blend(&mut img, 76 + half_w - 2, y, 2, 1, rim_cyan, 220);
    }
    // Chest bevel plate
    fill_rect_blend(&mut img, 56, 52, 40, 22, armor_hi, 255);
    // Glowing chest core slit
    fill_rect_blend(&mut img, 70, 62, 12, 5, (44, 232, 245), 255);
    fill_ellipse_blend(&mut img, 76, 64, 12, 6, (44, 232, 245), 70);

    // Massive Pauldrons (Shoulder Armor)
    fill_rect_blend(&mut img, 26, 40, 24, 26, armor, 255);
    fill_rect_blend(&mut img, 28, 42, 20, 8, armor_hi, 255);
    // Warm amber hazard stripe / beacon on left shoulder
    fill_rect_blend(&mut img, 30, 54, 14, 5, (255, 166, 58), 255);
    fill_ellipse_blend(&mut img, 37, 56, 10, 6, (255, 166, 58), 65);

    fill_rect_blend(&mut img, 102, 40, 24, 26, armor, 255);
    fill_rect_blend(&mut img, 104, 42, 20, 8, armor_hi, 255);
    fill_rect_blend(&mut img, 124, 40, 2, 26, rim_cyan, 235);

    // Arms & Forearm Gauntlets
    fill_rect_blend(&mut img, 28, 66, 14, 40, armor_dark, 255);
    fill_rect_blend(&mut img, 110, 66, 14, 40, armor_dark, 255);
    fill_rect_blend(&mut img, 26, 86, 18, 22, armor, 255);
    fill_rect_blend(&mut img, 108, 86, 18, 22, armor, 255);
    fill_rect_blend(&mut img, 125, 68, 2, 38, rim_cyan, 200);

    // Helmet & Glowing Cyan Visor
    fill_rect_blend(&mut img, 60, 20, 32, 24, armor, 255);
    fill_rect_blend(&mut img, 64, 18, 24, 6, armor_hi, 255);
    fill_rect_blend(&mut img, 91, 20, 2, 24, rim_cyan, 230);
    // Visor slit + bloom
    fill_rect_blend(&mut img, 64, 29, 24, 5, (64, 248, 255), 255);
    fill_ellipse_blend(&mut img, 76, 31, 16, 6, (44, 232, 245), 95);

    img
}

/// Study 4: 2x2 PBR Material Roughness Sheet (Chrome, Copper, Matte Clay, Emissive Plasma).
fn gen_material_roughness() -> RgbaImage {
    let (w, h) = StudyPreset::MaterialRoughness.dimensions();
    let mut img = RgbaImage::new(w, h, pack_rgb(28, 30, 38)).unwrap();

    // Subtle 2x2 quadrant panels
    fill_rect_blend(&mut img, 4, 4, 86, 62, (22, 24, 31), 255);
    fill_rect_blend(&mut img, 94, 4, 86, 62, (22, 24, 31), 255);
    fill_rect_blend(&mut img, 4, 70, 86, 62, (22, 24, 31), 255);
    fill_rect_blend(&mut img, 94, 70, 86, 62, (22, 24, 31), 255);

    let rad = 23i32;
    let r2 = rad * rad;
    let centers = [(47i32, 35i32, 0u8), (137, 35, 1), (47, 101, 2), (137, 101, 3)];

    for &(cx, cy, mat) in &centers {
        for y in (cy - rad)..=(cy + rad) {
            let dy = y - cy;
            for x in (cx - rad)..=(cx + rad) {
                let dx = x - cx;
                let d2 = dx * dx + dy * dy;
                if d2 > r2 {
                    continue;
                }
                let dz = isqrt_u64((r2 - d2) as u64) as i32;
                let nx = (dx * 256) / rad;
                let ny = (dy * 256) / rad;
                let nz = (dz * 256) / rad;

                let key = ((nx * (-148) + ny * (-148) + nz * 148) >> 8).max(0);
                let hdot = ((nx * (-96) + ny * (-96) + nz * 218) >> 8).max(0);
                let h2 = (hdot * hdot) >> 8;
                let h4 = (h2 * h2) >> 8;
                let h8 = (h4 * h4) >> 8;
                let h16 = (h8 * h8) >> 8;
                let fresnel = ((256 - nz) * (256 - nz)) >> 8;

                let (r, g, b) = match mat {
                    // 0: Glossy Chrome (sharp horizon reflection + tight pinpoint spec)
                    0 => {
                        let env_y = ny + (nx / 4);
                        let env = if env_y < -12 {
                            lerp_rgb((118, 178, 244), (218, 236, 255), env_y + 256, 244)
                        } else if env_y < 14 {
                            (240, 246, 255)
                        } else {
                            lerp_rgb((28, 34, 48), (82, 92, 114), env_y - 14, 242)
                        };
                        let sp = (h16 * 220) >> 8;
                        (
                            clamp_u8(env.0 as i32 + sp),
                            clamp_u8(env.1 as i32 + sp),
                            clamp_u8(env.2 as i32 + sp),
                        )
                    }
                    // 1: Brushed Copper/Gold (warm metallic mid roughness)
                    1 => {
                        let sp = (h4 * 170) >> 8;
                        let r = 42 + (key * 178) / 256 + sp + (fresnel * 35) / 256;
                        let g = 22 + (key * 106) / 256 + (sp * 190) / 256 + (fresnel * 22) / 256;
                        let b = 14 + (key * 54) / 256 + (sp * 115) / 256 + (fresnel * 14) / 256;
                        (clamp_u8(r), clamp_u8(g), clamp_u8(b))
                    }
                    // 2: Matte Terracotta Clay (high roughness Lambertian, no specular)
                    2 => {
                        let r = 48 + (key * 148) / 256 + (fresnel * 16) / 256;
                        let g = 34 + (key * 102) / 256 + (fresnel * 14) / 256;
                        let b = 36 + (key * 92) / 256 + (fresnel * 18) / 256;
                        (clamp_u8(r), clamp_u8(g), clamp_u8(b))
                    }
                    // 3: Emissive Neon Plasma Orb (dark obsidian core + cyan/magenta Fresnel)
                    _ => {
                        let glow = (fresnel * 240) >> 8;
                        let mag = ((nx + 256) * glow) >> 9;
                        let cya = ((256 - nx) * glow) >> 9;
                        let r = 18 + (mag * 235) / 256 + (h8 * 90) / 256;
                        let g = 16 + (cya * 230) / 256 + (mag * 60) / 256 + (h8 * 120) / 256;
                        let b = 34 + (cya * 250) / 256 + (mag * 210) / 256 + (h8 * 140) / 256;
                        (clamp_u8(r), clamp_u8(g), clamp_u8(b))
                    }
                };
                img.set(x as u32, y as u32, pack_rgb(r, g, b));
            }
        }
    }

    img
}

/// Extra Study 5: Pure-integer Color Wheel Harmony reference.
fn gen_color_wheel_harmony() -> RgbaImage {
    let (w, h) = StudyPreset::ColorWheelHarmony.dimensions();
    let mut img = RgbaImage::new(w, h, pack_rgb(22, 24, 30)).unwrap();
    let cx = w as i32 / 2;
    let cy = h as i32 / 2;
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let dx = x - cx;
            let dy = y - cy;
            let d = isqrt_u64((dx * dx + dy * dy) as u64) as i32;
            if (34..=66).contains(&d) {
                // Pure-integer sector hue approximation in 0..1536
                let ax = dx.abs();
                let ay = dy.abs();
                let angle_oct = if ax + ay == 0 {
                    0
                } else if ax >= ay {
                    (ay * 192) / ax.max(1)
                } else {
                    384 - (ax * 192) / ay.max(1)
                };
                let hue = match (dx >= 0, dy >= 0) {
                    (true, false) => angle_oct,
                    (false, false) => 768 - angle_oct,
                    (false, true) => 768 + angle_oct,
                    (true, true) => 1536 - angle_oct,
                } % 1536;
                let (r, g, b) = hue_1536_to_rgb(hue);
                let sat_mix = ((d - 34) * 255) / 32;
                let mr = lerp_u8_local(145, r, sat_mix);
                let mg = lerp_u8_local(145, g, sat_mix);
                let mb = lerp_u8_local(145, b, sat_mix);
                img.set(x as u32, y as u32, pack_rgb(mr, mg, mb));
            } else if d < 28 {
                // Warm/cool split core
                let col = if dx < 0 { (248, 174, 82) } else { (44, 218, 242) };
                img.set(x as u32, y as u32, pack_rgb(col.0, col.1, col.2));
            }
        }
    }
    img
}

fn lerp_u8_local(a: u8, b: u8, t255: i32) -> u8 {
    let t = t255.clamp(0, 255);
    clamp_u8(a as i32 + ((b as i32 - a as i32) * t) / 255)
}

fn hue_1536_to_rgb(h: i32) -> (u8, u8, u8) {
    let sector = (h / 256) % 6;
    let f = (h % 256) as u8;
    let inv = 255 - f;
    match sector {
        0 => (255, f, 0),
        1 => (inv, 255, 0),
        2 => (0, 255, f),
        3 => (0, inv, 255),
        4 => (f, 0, 255),
        _ => (255, 0, inv),
    }
}

/// Extra Study 6: Cyberpunk Neon Alley Mood board card.
fn gen_neon_alley_mood() -> RgbaImage {
    let (w, h) = StudyPreset::NeonAlleyMood.dimensions();
    let mut img = RgbaImage::new(w, h, pack_rgb(12, 12, 24)).unwrap();
    for y in 0..h as i32 {
        let sky = lerp_rgb((16, 14, 38), (38, 22, 62), y, h as i32);
        for x in 0..w as i32 {
            img.set(x as u32, y as u32, pack_rgb(sky.0, sky.1, sky.2));
        }
    }
    // Alley buildings left & right
    fill_rect_blend(&mut img, 0, 0, 58, 92, (16, 18, 30), 255);
    fill_rect_blend(&mut img, 130, 0, 58, 92, (16, 18, 30), 255);
    // Vertical neon signs (magenta left, cyan right)
    fill_rect_blend(&mut img, 34, 16, 12, 46, (242, 62, 168), 255);
    fill_ellipse_blend(&mut img, 40, 39, 26, 30, (242, 62, 168), 65);
    fill_rect_blend(&mut img, 142, 20, 12, 48, (42, 232, 248), 255);
    fill_ellipse_blend(&mut img, 148, 44, 26, 30, (42, 232, 248), 65);
    // Warm distant street lamp
    fill_ellipse_blend(&mut img, 94, 62, 18, 18, (255, 194, 88), 110);
    fill_ellipse_blend(&mut img, 94, 62, 5, 5, (255, 245, 210), 255);
    // Wet street reflections below y = 90
    for y in 90..h as i32 {
        for x in 0..w as i32 {
            let base = (14, 15, 26);
            let streak = if (26..56).contains(&x) && (y % 2 == 0) {
                (176, 48, 126)
            } else if (132..162).contains(&x) && (y % 2 == 0) {
                (34, 174, 192)
            } else if (84..104).contains(&x) && ((y + x) % 3 == 0) {
                (198, 148, 68)
            } else {
                base
            };
            img.set(x as u32, y as u32, pack_rgb(streak.0, streak.1, streak.2));
        }
    }
    img
}

/// Extra Study 7: 9-Step Painter's Value Scale & Key Composition Blocks.
fn gen_value_scale_steps() -> RgbaImage {
    let (w, h) = StudyPreset::ValueScaleSteps.dimensions();
    let mut img = RgbaImage::new(w, h, pack_rgb(28, 30, 36)).unwrap();
    // Top strip: 9 value steps from 10% to 95%
    for step in 0..9i32 {
        let v = clamp_u8(20 + step * 28);
        fill_rect_blend(&mut img, 6 + step * 20, 8, 18, 44, (v, v, v), 255);
    }
    // Bottom 3 value-key thumbnail studies (Low-Key, Mid-Key, High-Key)
    let keys = [(28u8, 62u8, 224u8), (64, 134, 210), (144, 196, 244)];
    for (i, &(bg, mid, hi)) in keys.iter().enumerate() {
        let bx = 6 + i as i32 * 61;
        fill_rect_blend(&mut img, bx, 60, 56, 52, (bg, bg, bg), 255);
        fill_rect_blend(&mut img, bx + 6, 86, 44, 20, (mid, mid, mid), 255);
        fill_ellipse_blend(&mut img, bx + 28, 78, 11, 11, (hi, hi, hi), 255);
    }
    img
}

/// Extra Study 8: Translucent Jade/Coral Subsurface Scattering Orb.
fn gen_subsurface_orb() -> RgbaImage {
    let (w, h) = StudyPreset::SubsurfaceOrb.dimensions();
    let mut img = RgbaImage::new(w, h, pack_rgb(16, 20, 26)).unwrap();
    let cx = w as i32 / 2;
    let cy = h as i32 / 2;
    let rad = 50i32;
    let r2 = rad * rad;
    for y in (cy - rad)..=(cy + rad) {
        let dy = y - cy;
        for x in (cx - rad)..=(cx + rad) {
            let dx = x - cx;
            let d2 = dx * dx + dy * dy;
            if d2 > r2 {
                continue;
            }
            let dz = isqrt_u64((r2 - d2) as u64) as i32;
            let nx = (dx * 256) / rad;
            let ny = (dy * 256) / rad;
            let nz = (dz * 256) / rad;
            let key = ((nx * (-128) + ny * (-148) + nz * 165) >> 8).max(0);
            // Subsurface wrap lighting glows warmly through thin edges
            let thin = 256 - nz;
            let sss = (thin * thin) >> 8;
            let r = 24 + (key * 130) / 256 + (sss * 210) / 256;
            let g = 46 + (key * 150) / 256 + (sss * 105) / 256;
            let b = 44 + (key * 115) / 256 + (sss * 52) / 256;
            img.set(x as u32, y as u32, pack_rgb(clamp_u8(r), clamp_u8(g), clamp_u8(b)));
        }
    }
    img
}

// ============================================================================
// Pure-Integer Downscaler for Imported `/home` Images
// ============================================================================

/// Downscale an imported image so its longest side is at most `max_dim`, preserving aspect ratio.
pub fn fit_imported_image(src: &RgbaImage, max_dim: u32) -> RgbaImage {
    if src.width <= max_dim && src.height <= max_dim {
        return src.clone();
    }
    let (dst_w, dst_h) = if src.width >= src.height {
        let dw = max_dim.max(1);
        let dh = ((src.height as u64 * dw as u64 + src.width as u64 / 2) / src.width as u64)
            .max(1) as u32;
        (dw, dh)
    } else {
        let dh = max_dim.max(1);
        let dw = ((src.width as u64 * dh as u64 + src.height as u64 / 2) / src.height as u64)
            .max(1) as u32;
        (dw, dh)
    };
    let mut out = RgbaImage::new(dst_w, dst_h, pack_rgb(0, 0, 0)).unwrap_or_else(|| src.clone());
    for y in 0..dst_h {
        let sy = ((y as u64 * src.height as u64) / dst_h as u64).min(src.height as u64 - 1) as u32;
        for x in 0..dst_w {
            let sx = ((x as u64 * src.width as u64) / dst_w as u64).min(src.width as u64 - 1) as u32;
            out.set(x, y, src.get(sx, sy));
        }
    }
    out
}

// ============================================================================
// Pure-Integer 8-Color Dominant Palette Extractor (4x4x4 = 4096-bin RGB Cube)
// ============================================================================

#[derive(Clone, Copy, Default)]
struct ColorBucket {
    count: u32,
    weight: u64,
    sum_r: u64,
    sum_g: u64,
    sum_b: u64,
}

/// Quantize dominant, artist-useful colors across all provided reference card images into
/// exactly 8 swatches sorted cleanly from dark shadow anchor to bright highlight.
pub fn extract_board_palette(images: &[&RgbaImage], note_colors: &[u32]) -> [SwatchColor; PALETTE_SLOTS] {
    let mut buckets = vec![ColorBucket::default(); 4096];
    let mut total_samples = 0u64;

    for img in images {
        let step_x = (img.width / 64).max(1);
        let step_y = (img.height / 64).max(1);
        let mut y = 0u32;
        while y < img.height {
            let mut x = 0u32;
            while x < img.width {
                let px = img.get(x, y);
                let (r, g, b, a) = RgbaImage::unpack(px);
                if a >= 128 {
                    let idx = (((r as usize) >> 4) << 8)
                        | (((g as usize) >> 4) << 4)
                        | ((b as usize) >> 4);
                    let max_c = r.max(g).max(b) as u64;
                    let min_c = r.min(g).min(b) as u64;
                    let chroma = max_c - min_c;
                    // Boost vibrant chromatic colors so dark studio backgrounds don't dominate all 8 slots
                    let w = 4 + (chroma * chroma) / 256;
                    let bkt = &mut buckets[idx];
                    bkt.count = bkt.count.saturating_add(1);
                    bkt.weight = bkt.weight.saturating_add(w);
                    bkt.sum_r = bkt.sum_r.saturating_add(r as u64);
                    bkt.sum_g = bkt.sum_g.saturating_add(g as u64);
                    bkt.sum_b = bkt.sum_b.saturating_add(b as u64);
                    total_samples += 1;
                }
                x += step_x;
            }
            y += step_y;
        }
    }

    // Also lightly include sticky note colors if board has only notes
    if total_samples == 0 {
        for &rgb in note_colors {
            let r = ((rgb >> 16) & 0xFF) as u8;
            let g = ((rgb >> 8) & 0xFF) as u8;
            let b = (rgb & 0xFF) as u8;
            let idx = (((r as usize) >> 4) << 8) | (((g as usize) >> 4) << 4) | ((b as usize) >> 4);
            let bkt = &mut buckets[idx];
            bkt.count += 1;
            bkt.weight += 16;
            bkt.sum_r += r as u64;
            bkt.sum_g += g as u64;
            bkt.sum_b += b as u64;
            total_samples += 1;
        }
    }

    if total_samples == 0 {
        return default_fallback_palette();
    }

    // Collect non-empty candidates sorted by descending perceptual weight
    let mut cands: Vec<(u64, u8, u8, u8)> = Vec::new();
    for bkt in &buckets {
        if bkt.count > 0 {
            let r = (bkt.sum_r / bkt.count as u64) as u8;
            let g = (bkt.sum_g / bkt.count as u64) as u8;
            let b = (bkt.sum_b / bkt.count as u64) as u8;
            cands.push((bkt.weight, r, g, b));
        }
    }
    cands.sort_unstable_by(|a, b| b.0.cmp(&a.0));

    // Greedy well-separated selection across decreasing RGB distance thresholds
    let mut picked: Vec<(u8, u8, u8)> = Vec::with_capacity(PALETTE_SLOTS);
    for &min_dist_sq in &[5600i32, 2600, 900, 120, 0] {
        for &(_, r, g, b) in &cands {
            if picked.len() >= PALETTE_SLOTS {
                break;
            }
            let far_enough = picked.iter().all(|&(pr, pg, pb)| {
                let dr = r as i32 - pr as i32;
                let dg = g as i32 - pg as i32;
                let db = b as i32 - pb as i32;
                dr * dr + dg * dg + db * db >= min_dist_sq
            });
            if far_enough {
                picked.push((r, g, b));
            }
        }
        if picked.len() >= PALETTE_SLOTS {
            break;
        }
    }

    let fallback = default_fallback_palette();
    while picked.len() < PALETTE_SLOTS {
        let fb = &fallback[picked.len()];
        picked.push((fb.r, fb.g, fb.b));
    }

    // Sort extracted palette by perceptual luminance (darkest shadow -> brightest highlight)
    picked.sort_unstable_by_key(|&(r, g, b)| rgb_to_luma(r, g, b));

    core::array::from_fn(|i| {
        let (r, g, b) = picked[i];
        SwatchColor::new(r, g, b, format!("Tone {} #{:02X}{:02X}{:02X}", i + 1, r, g, b))
    })
}
