//! ReelStudio — Pure-integer 16:9 procedural video generator, 16:9 → 9:16 Smart Reframe
//! crop & sampler, Color Look filter pipeline, 16:9 crop mini-map, and bitmap text overlay
//! burner for PNG/GIF exports. ZERO floating-point arithmetic.

use alloc::{string::String, vec::Vec};
use gui_core::Font8x16;
use studio_io::RgbaImage;

use crate::model::{ColorLook, ReelClip, SceneKind, TitlePosition, TitleTemplate};

/// Fixed-point 16:9 virtual source coordinate space (`16000 x 9000`).
pub const SRC_W: i32 = 16_000;
pub const SRC_H: i32 = 9_000;

/// Integer crop window inside the `16000 x 9000` virtual 16:9 source frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CropWindow {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Compute exact 9:16 crop window inside `16000 x 9000` source frame for a clip at `permille` (`0..=1000`).
pub fn compute_crop_window(clip: &ReelClip, permille: i32) -> CropWindow {
    let eff_pan_x = clip.effective_pan_x(permille);
    let pan_y = clip.pan_y.clamp(-50, 50);
    // Ensure vertical panning always has clean headroom even at 100% zoom
    let min_zoom_for_y = 100 + (pan_y.abs() * 2 / 5);
    let eff_zoom = clip.zoom_pct.clamp(100, 200).max(min_zoom_for_y);

    let crop_h = (SRC_H * 100 / eff_zoom).clamp(2400, SRC_H);
    let crop_w = (crop_h * 9 / 16).clamp(1350, SRC_W);

    let max_dx = (SRC_W - crop_w) / 2;
    let max_dy = (SRC_H - crop_h) / 2;

    let x = ((SRC_W - crop_w) / 2 + (eff_pan_x * max_dx) / 100).clamp(0, SRC_W - crop_w);
    let y = ((SRC_H - crop_h) / 2 + (pan_y * max_dy) / 50).clamp(0, SRC_H - crop_h);

    CropWindow {
        x,
        y,
        w: crop_w,
        h: crop_h,
    }
}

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
const fn lerp_i32(a: i32, b: i32, num: i32, den: i32) -> i32 {
    if den <= 0 {
        return a;
    }
    a + ((b - a) * num) / den
}

#[inline]
const fn blend_rgb(bg: (i32, i32, i32), fg: (i32, i32, i32), alpha: i32) -> (i32, i32, i32) {
    let a = if alpha < 0 {
        0
    } else if alpha > 255 {
        255
    } else {
        alpha
    };
    let inv = 255 - a;
    (
        (bg.0 * inv + fg.0 * a) / 255,
        (bg.1 * inv + fg.1 * a) / 255,
        (bg.2 * inv + fg.2 * a) / 255,
    )
}

/// Fast pure-integer triangle wave `0..=1000` with period `1000`.
#[inline]
const fn tri_wave(t: i32) -> i32 {
    let m = t.rem_euclid(1000);
    if m < 500 {
        m * 2
    } else {
        (1000 - m) * 2
    }
}

/// Sample a procedural 16:9 scene at fixed-point coordinate `(sx, sy)` in `0..16000 x 0..9000`
/// and clip progress `p` in `0..=1000`. Returns `(r, g, b)` in `0..=255`.
pub fn sample_source_scene(scene: SceneKind, sx: i32, sy: i32, p: i32) -> (i32, i32, i32) {
    match scene {
        SceneKind::BootHorizon => sample_boot_horizon(sx, sy, p),
        SceneKind::StudioSuite => sample_studio_suite(sx, sy, p),
        SceneKind::SemanticPulse => sample_semantic_pulse(sx, sy, p),
        SceneKind::LaunchEmblem => sample_launch_emblem(sx, sy, p),
        SceneKind::NeonCity => sample_neon_city(sx, sy, p),
    }
}

/// Scene 1: Neon cyber-horizon with glowing sunset orb, perspective grid & floating boot card.
fn sample_boot_horizon(sx: i32, sy: i32, p: i32) -> (i32, i32, i32) {
    let horizon = 5300;
    let mut rgb = if sy < horizon {
        // Rich twilight indigo-to-magenta sky
        let r = lerp_i32(10, 68, sy, horizon);
        let g = lerp_i32(15, 22, sy, horizon);
        let b = lerp_i32(42, 118, sy, horizon);
        (r, g, b)
    } else {
        // Deep cyber floor
        let dy = sy - horizon;
        let max_dy = SRC_H - horizon;
        let r = lerp_i32(34, 8, dy, max_dy);
        let g = lerp_i32(16, 12, dy, max_dy);
        let b = lerp_i32(68, 28, dy, max_dy);
        (r, g, b)
    };

    // Glowing horizon sun centered around x = 8000 + subtle drift
    let sun_x = 8000 + (p - 500) * 2;
    let sun_y = 4350;
    let dx = (sx - sun_x) / 16;
    let dy = (sy - sun_y) / 16;
    let d2 = dx * dx + dy * dy;
    if d2 < 26_000 && sy < horizon + 120 {
        if d2 < 10_500 {
            // Core sunset gradient with horizontal retro scan bands
            let band = ((sy + p * 2) / 180) & 3;
            let sr = lerp_i32(255, 244, sy - 2700, 2600).clamp(220, 255);
            let sg = lerp_i32(215, 63, sy - 2700, 2600).clamp(50, 225);
            let sb = lerp_i32(84, 158, sy - 2700, 2600).clamp(70, 170);
            let alpha = if sy > 4500 && band == 0 { 110 } else { 245 };
            rgb = blend_rgb(rgb, (sr, sg, sb), alpha);
        } else {
            let glow = ((26_000 - d2) * 165) / 15_500;
            rgb = blend_rgb(rgb, (236, 72, 153), glow);
        }
    }

    // Perspective synthwave grid below horizon
    if sy >= horizon {
        let depth = (sy - horizon).max(80);
        let inv_z = 220_000 / depth; // perspective factor
        let gx = ((sx - 8000) * inv_z) / 360;
        let gz = inv_z + p * 6;
        let on_x = gx.rem_euclid(1000) < 55;
        let on_z = gz.rem_euclid(900) < 70;
        if on_x || on_z {
            let intensity = (110 + (depth * 140) / (SRC_H - horizon)).min(245);
            rgb = blend_rgb(rgb, (34, 211, 238), intensity);
        }
    } else {
        // Subtle diagonal cyan speedlines in sky
        let streak = ((sx * 3 + sy * 2 + p * 18) / 1400).rem_euclid(7);
        let phase = (sx * 3 + sy * 2 + p * 18).rem_euclid(1400);
        if streak == 0 && phase < 36 {
            rgb = blend_rgb(rgb, (56, 189, 248), 95);
        }
    }

    // Crisp floating FreeModOS boot telemetry card in center-mid
    let card_x = 5700;
    let card_y = 2850 + (tri_wave(p) - 500) / 5;
    let card_w = 4600;
    let card_h = 2050;
    if sx >= card_x && sx < card_x + card_w && sy >= card_y && sy < card_y + card_h {
        let lx = sx - card_x;
        let ly = sy - card_y;
        let border = lx < 70 || lx > card_w - 70 || ly < 70 || ly > card_h - 70;
        if border {
            rgb = blend_rgb(rgb, (56, 189, 248), 230);
        } else if ly < 360 {
            rgb = blend_rgb(rgb, (30, 41, 78), 235);
            // Window dots
            if lx > 200 && lx < 360 && ly > 120 && ly < 260 {
                rgb = (244, 63, 94);
            } else if lx > 460 && lx < 620 && ly > 120 && ly < 260 {
                rgb = (250, 204, 21);
            } else if lx > 720 && lx < 880 && ly > 120 && ly < 260 {
                rgb = (16, 185, 129);
            }
        } else {
            rgb = blend_rgb(rgb, (13, 19, 36), 215);
            // Animated boot progress bar inside card
            let bar_fill = 400 + (p * 3400) / 1000;
            if ly >= 1350 && ly < 1680 && lx >= 350 && lx < card_w - 350 {
                if lx < bar_fill {
                    rgb = (34, 211, 238);
                } else {
                    rgb = (38, 50, 74);
                }
            }
            // Crisp code/metric blocks
            if ly >= 560 && ly < 740 && lx >= 350 && lx < 2800 {
                rgb = (129, 140, 248);
            } else if ly >= 880 && ly < 1040 && lx >= 350 && lx < 3650 {
                rgb = (52, 211, 153);
            }
        }
    }

    rgb
}

/// Scene 2: Dark-glass Native Creative Studio with 3 vibrant layered panels.
fn sample_studio_suite(sx: i32, sy: i32, p: i32) -> (i32, i32, i32) {
    // Deep oceanic-slate studio backdrop with ambient cyan/violet diagonal wash
    let diag = (sx + sy * 2) / 34;
    let base_r = lerp_i32(11, 34, diag.clamp(0, 1000), 1000);
    let base_g = lerp_i32(18, 22, diag.clamp(0, 1000), 1000);
    let base_b = lerp_i32(38, 72, diag.clamp(0, 1000), 1000);
    let mut rgb = (base_r, base_g, base_b);

    // Subtle studio dot matrix
    if sx.rem_euclid(640) < 48 && sy.rem_euclid(640) < 48 {
        rgb = blend_rgb(rgb, (71, 85, 105), 110);
    }

    let shift = (tri_wave(p) - 500) * 2 / 3;

    // Left panel: Pixel Art Emerald Card
    if sx >= 2100 && sx < 5700 && sy >= 2000 + shift && sy < 6700 + shift {
        let lx = sx - 2100;
        let ly = sy - (2000 + shift);
        rgb = blend_rgb(rgb, (16, 26, 44), 230);
        if lx < 80 || lx > 3520 || ly < 80 || ly > 4620 {
            rgb = (16, 185, 129);
        } else {
            let gx = lx / 360;
            let gy = ly / 360;
            if ((gx + gy) & 1) == 0 {
                rgb = blend_rgb(rgb, (16, 185, 129), 95);
            }
            if gx >= 2 && gx <= 7 && gy >= 3 && gy <= 8 {
                rgb = (52, 211, 153);
            }
        }
    }

    // Center hero panel: Glowing audio/video waveform monitor
    let cy_off = -shift / 2;
    if sx >= 5200 && sx < 10_800 && sy >= 1700 + cy_off && sy < 7200 + cy_off {
        let lx = sx - 5200;
        let ly = sy - (1700 + cy_off);
        rgb = blend_rgb(rgb, (18, 23, 42), 240);
        if lx < 85 || lx > 5515 || ly < 85 || ly > 5415 {
            rgb = (168, 85, 247);
        } else {
            // Animated neon waveform bars inside center hero panel
            let col = lx / 280;
            let col_x = lx % 280;
            if col >= 1 && col <= 18 && col_x >= 45 && col_x <= 220 {
                let wave = tri_wave(col * 95 + p * 2);
                let half_h = 350 + (wave * 1750) / 1000;
                let mid = 2750;
                if ly >= mid - half_h && ly <= mid + half_h {
                    let bar_r = lerp_i32(56, 232, col, 18);
                    let bar_g = lerp_i32(189, 121, col, 18);
                    let bar_b = lerp_i32(248, 249, col, 18);
                    rgb = (bar_r, bar_g, bar_b);
                }
            }
        }
    }

    // Right panel: Warm Amber Timeline Preview Card
    if sx >= 10_300 && sx < 13_900 && sy >= 2300 + shift && sy < 6900 + shift {
        let lx = sx - 10_300;
        let ly = sy - (2300 + shift);
        rgb = blend_rgb(rgb, (24, 22, 38), 230);
        if lx < 80 || lx > 3520 || ly < 80 || ly > 4520 {
            rgb = (245, 158, 11);
        } else if (ly / 420) % 2 == 1 && lx > 280 && lx < 3300 {
            rgb = (251, 191, 36);
        }
    }

    rgb
}

/// Scene 3: Warm sunset neural node-graph & semantic control pulses.
fn sample_semantic_pulse(sx: i32, sy: i32, p: i32) -> (i32, i32, i32) {
    let r = lerp_i32(24, 62, sy, SRC_H);
    let g = lerp_i32(14, 24, sy, SRC_H);
    let b = lerp_i32(36, 48, sy, SRC_H);
    let mut rgb = (r, g, b);

    // Subtle glowing horizontal scan ribbon
    let scan_y = (p * SRC_H) / 1000;
    let sdy = (sy - scan_y).abs();
    if sdy < 450 {
        let a = ((450 - sdy) * 90) / 450;
        rgb = blend_rgb(rgb, (251, 146, 60), a);
    }

    // 5 luminous semantic nodes orbiting around center
    let nodes: [(i32, i32, (i32, i32, i32)); 5] = [
        (8000, 4500, (251, 191, 36)),
        (5600, 3100 + (tri_wave(p) - 500) / 2, (249, 115, 22)),
        (10_400, 3200 - (tri_wave(p) - 500) / 2, (244, 63, 94)),
        (5900, 6100 - (tri_wave(p) - 500) / 3, (56, 189, 248)),
        (10_100, 6000 + (tri_wave(p) - 500) / 3, (192, 132, 252)),
    ];

    // Connect outer nodes to center hub with glowing beams
    for &(nx, ny, col) in &nodes[1..] {
        let cx = 8000;
        let cy = 4500;
        let min_x = cx.min(nx) - 180;
        let max_x = cx.max(nx) + 180;
        let min_y = cy.min(ny) - 180;
        let max_y = cy.max(ny) + 180;
        if sx >= min_x && sx <= max_x && sy >= min_y && sy <= max_y {
            let vx = (nx - cx) / 16;
            let vy = (ny - cy) / 16;
            let px = (sx - cx) / 16;
            let py = (sy - cy) / 16;
            let cross = (vx * py - vy * px).abs();
            let len_approx = vx.abs().max(vy.abs()).max(1);
            let dist = cross / len_approx;
            if dist < 14 {
                let alpha = ((14 - dist) * 190) / 14;
                rgb = blend_rgb(rgb, col, alpha);
            }
        }
    }

    // Draw radial glowing nodes
    for &(nx, ny, col) in &nodes {
        let dx = (sx - nx) / 16;
        let dy = (sy - ny) / 16;
        let d2 = dx * dx + dy * dy;
        if d2 < 4200 {
            if d2 < 1100 {
                rgb = (255, 248, 220);
            } else if d2 < 2100 {
                rgb = blend_rgb(rgb, col, 235);
            } else {
                let glow = ((4200 - d2) * 150) / 2100;
                rgb = blend_rgb(rgb, col, glow);
            }
        }
    }

    rgb
}

/// Scene 4: Electric emerald-indigo radial launch emblem & pulsing sonic rings.
fn sample_launch_emblem(sx: i32, sy: i32, p: i32) -> (i32, i32, i32) {
    let dx = (sx - 8000) / 16;
    let dy = (sy - 4500) / 16;
    let d2 = dx * dx + dy * dy;
    let dist_approx = dx.abs().max(dy.abs()) + (dx.abs().min(dy.abs()) * 3 / 8);

    // Rich radial dark emerald -> midnight indigo backdrop
    let t = dist_approx.min(480);
    let mut rgb = (
        lerp_i32(14, 15, t, 480),
        lerp_i32(58, 23, t, 480),
        lerp_i32(74, 62, t, 480),
    );

    // Expanding pulsing sonic rings
    let ring_phase = (dist_approx - (p * 180) / 1000).rem_euclid(90);
    if ring_phase < 10 && dist_approx > 45 && dist_approx < 380 {
        let alpha = ((10 - ring_phase) * 210) / 10;
        rgb = blend_rgb(rgb, (16, 185, 129), alpha);
    }

    // Center glowing diamond emblem
    let manhattan = dx.abs() + dy.abs();
    if manhattan < 135 {
        if manhattan > 112 {
            rgb = (52, 211, 153);
        } else if manhattan > 58 {
            rgb = blend_rgb(rgb, (15, 118, 110), 220);
        } else {
            rgb = (250, 204, 21);
        }
    }

    // Center radiant core boost
    if d2 < 1400 {
        let glow = ((1400 - d2) * 140) / 1400;
        rgb = blend_rgb(rgb, (255, 255, 255), glow);
    }

    // Orbiting golden spark accents
    let orbit_x = 8000 + (tri_wave(p) - 500) * 5;
    let orbit_y = 4500 + (tri_wave(p + 250) - 500) * 4;
    let odx = (sx - orbit_x) / 16;
    let ody = (sy - orbit_y) / 16;
    if odx * odx + ody * ody < 600 {
        rgb = (250, 204, 21);
    }

    rgb
}

/// Scene 5: Neon synthwave city skyline (used for newly added clips).
fn sample_neon_city(sx: i32, sy: i32, p: i32) -> (i32, i32, i32) {
    let mut rgb = (
        lerp_i32(16, 56, sy, SRC_H),
        lerp_i32(12, 18, sy, SRC_H),
        lerp_i32(44, 88, sy, SRC_H),
    );
    // Skyline towers
    let col = ((sx + p * 3) / 1100).rem_euclid(16);
    let tower_top = 3400 + ((col * 733) % 2400);
    if sy >= tower_top {
        rgb = (15, 20, 38);
        let lx = (sx + p * 3).rem_euclid(1100);
        if lx < 65 || lx > 1035 || sy < tower_top + 65 {
            rgb = (244, 63, 94);
        } else if lx % 240 > 70 && lx % 240 < 170 && (sy - tower_top) % 340 > 90 && (sy - tower_top) % 340 < 230 {
            rgb = if (col + sy / 340) % 3 == 0 {
                (56, 189, 248)
            } else {
                (251, 191, 36)
            };
        }
    }
    rgb
}

/// Pure-integer Color Look grading filter applied to `(r, g, b)`.
#[inline]
pub fn apply_color_look(look: ColorLook, r: i32, g: i32, b: i32) -> (u8, u8, u8) {
    match look {
        ColorLook::Natural => (clamp_u8(r), clamp_u8(g), clamp_u8(b)),
        ColorLook::Vivid => {
            let luma = (r * 77 + g * 150 + b * 29) >> 8;
            // Boost saturation by 1.35x and gentle contrast punch
            let nr = luma + ((r - luma) * 138) / 100 + 6;
            let ng = luma + ((g - luma) * 138) / 100 + 4;
            let nb = luma + ((b - luma) * 142) / 100 + 8;
            let cr = 128 + ((nr - 128) * 112) / 100;
            let cg = 128 + ((ng - 128) * 112) / 100;
            let cb = 128 + ((nb - 128) * 112) / 100;
            (clamp_u8(cr), clamp_u8(cg), clamp_u8(cb))
        }
        ColorLook::Cyber => {
            // Cool cyan highlights + electric magenta push
            let nr = (r * 108) / 100 + (b / 10);
            let ng = (g * 104) / 100 + 8;
            let nb = (b * 124) / 100 + 22;
            (clamp_u8(nr), clamp_u8(ng), clamp_u8(nb))
        }
        ColorLook::WarmFilm => {
            // Golden warm highlights + lifted vintage shadows
            let nr = 14 + (r * 112) / 100;
            let ng = 10 + (g * 102) / 100;
            let nb = 16 + (b * 82) / 100;
            (clamp_u8(nr), clamp_u8(ng), clamp_u8(nb))
        }
        ColorLook::HighContrastBw => {
            let luma = (r * 77 + g * 150 + b * 29) >> 8;
            let hc = 128 + ((luma - 128) * 165) / 100;
            let v = clamp_u8(hc);
            (v, v, v)
        }
    }
}

/// Render the reframed & color-graded 9:16 vertical video frame into an `RgbaImage`.
/// If `bake_overlays` is true, also burns the Hook Title Banner & Caption Pill using
/// the embedded 8x16 font (used for PNG Cover Poster and Animated GIF89a exports).
pub fn render_vertical_frame(
    clip: &ReelClip,
    permille: i32,
    out_w: u32,
    out_h: u32,
    bake_overlays: bool,
) -> RgbaImage {
    let mut img = RgbaImage::new(out_w, out_h, RgbaImage::pack(10, 12, 18, 255))
        .expect("valid vertical frame dimensions");
    let crop = compute_crop_window(clip, permille);
    let ow = out_w.max(1) as i32;
    let oh = out_h.max(1) as i32;

    for y in 0..oh {
        let sy = crop.y + (y * crop.h) / oh;
        let row_off = (y as usize) * (out_w as usize);
        for x in 0..ow {
            let sx = crop.x + (x * crop.w) / ow;
            let (r, g, b) = sample_source_scene(clip.scene, sx, sy, permille);
            let (fr, fg, fb) = apply_color_look(clip.look, r, g, b);
            img.pixels[row_off + (x as usize)] = RgbaImage::pack(fr, fg, fb, 255);
        }
    }

    if bake_overlays {
        burn_overlays_into_image(&mut img, clip);
    }
    img
}

/// Render the 16:9 source crop mini-map (`w x h`, e.g. `96 x 54`) showing the dimmed
/// full 16:9 clip and the bright active 9:16 crop window moving live with Pan/Zoom.
pub fn render_crop_minimap(clip: &ReelClip, permille: i32, out_w: u32, out_h: u32) -> RgbaImage {
    let mut img = RgbaImage::new(out_w, out_h, RgbaImage::pack(12, 16, 24, 255))
        .expect("valid minimap dimensions");
    let crop = compute_crop_window(clip, permille);
    let ow = out_w.max(1) as i32;
    let oh = out_h.max(1) as i32;

    let cx0 = (crop.x * ow) / SRC_W;
    let cx1 = (((crop.x + crop.w) * ow) / SRC_W).min(ow - 1).max(cx0 + 1);
    let cy0 = (crop.y * oh) / SRC_H;
    let cy1 = (((crop.y + crop.h) * oh) / SRC_H).min(oh - 1).max(cy0 + 1);

    for y in 0..oh {
        let sy = (y * SRC_H) / oh;
        let row_off = (y as usize) * (out_w as usize);
        for x in 0..ow {
            let sx = (x * SRC_W) / ow;
            let (r, g, b) = sample_source_scene(clip.scene, sx, sy, permille);
            let (fr, fg, fb) = apply_color_look(clip.look, r, g, b);
            let inside = x >= cx0 && x <= cx1 && y >= cy0 && y <= cy1;
            let on_border = inside && (x == cx0 || x == cx1 || y == cy0 || y == cy1);
            let px = if on_border {
                RgbaImage::pack(56, 232, 255, 255)
            } else if inside {
                RgbaImage::pack(fr, fg, fb, 255)
            } else {
                // Dim out-of-crop 16:9 wings
                RgbaImage::pack(fr / 3, fg / 3, fb / 3, 255)
            };
            img.pixels[row_off + (x as usize)] = px;
        }
    }
    img
}

// ============================================================================
// Pure-Integer Bitmap Overlay Burner (for PNG Cover & Animated GIF89a Exports)
// ============================================================================

fn blend_rect_rgba(img: &mut RgbaImage, x0: i32, y0: i32, w: i32, h: i32, r: u8, g: u8, b: u8, a: u8) {
    let x_start = x0.max(0);
    let y_start = y0.max(0);
    let x_end = (x0 + w).min(img.width as i32);
    let y_end = (y0 + h).min(img.height as i32);
    if x_start >= x_end || y_start >= y_end {
        return;
    }
    let sa = a as u32;
    let inv = 255 - sa;
    for y in y_start..y_end {
        let row = (y as usize) * (img.width as usize);
        for x in x_start..x_end {
            let idx = row + (x as usize);
            let (dr, dg, db, _) = RgbaImage::unpack(img.pixels[idx]);
            let nr = ((r as u32 * sa + dr as u32 * inv + 127) / 255) as u8;
            let ng = ((g as u32 * sa + dg as u32 * inv + 127) / 255) as u8;
            let nb = ((b as u32 * sa + db as u32 * inv + 127) / 255) as u8;
            img.pixels[idx] = RgbaImage::pack(nr, ng, nb, 255);
        }
    }
}

fn draw_rect_outline_rgba(img: &mut RgbaImage, x0: i32, y0: i32, w: i32, h: i32, r: u8, g: u8, b: u8) {
    blend_rect_rgba(img, x0, y0, w, 1, r, g, b, 255);
    blend_rect_rgba(img, x0, y0 + h - 1, w, 1, r, g, b, 255);
    blend_rect_rgba(img, x0, y0, 1, h, r, g, b, 255);
    blend_rect_rgba(img, x0 + w - 1, y0, 1, h, r, g, b, 255);
}

fn draw_bitmap_text_rgba(
    img: &mut RgbaImage,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    scale: i32,
    text: &str,
    r: u8,
    g: u8,
    b: u8,
) {
    let sc = scale.max(1);
    let mut cx = x;
    for ch in text.chars() {
        let byte = if ch.is_ascii() { ch as u8 } else { b'?' };
        let glyph = font.glyph(byte);
        for row in 0..16i32 {
            let bits = glyph[row as usize];
            for col in 0..8i32 {
                if (bits & (1u8 << (7 - col))) == 0 {
                    continue;
                }
                for dy in 0..sc {
                    let py = y + row * sc + dy;
                    if py < 0 || py >= img.height as i32 {
                        continue;
                    }
                    for dx in 0..sc {
                        let px = cx + col * sc + dx;
                        if px >= 0 && px < img.width as i32 {
                            img.set(px as u32, py as u32, RgbaImage::pack(r, g, b, 255));
                        }
                    }
                }
            }
        }
        cx += 8 * sc;
    }
}

/// Word-wrap ASCII text to at most `max_chars` per line, capping at `max_lines` with `...`.
pub fn wrap_ascii_lines(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let cap = max_chars.max(4);
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if cur.is_empty() {
            if word.chars().count() <= cap {
                cur.push_str(word);
            } else {
                let trunc: String = word.chars().take(cap.saturating_sub(3)).collect();
                cur.push_str(&trunc);
                cur.push_str("...");
            }
        } else if cur.chars().count() + 1 + word.chars().count() <= cap {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(cur);
            cur = String::new();
            if lines.len() >= max_lines {
                break;
            }
            if word.chars().count() <= cap {
                cur.push_str(word);
            } else {
                let trunc: String = word.chars().take(cap.saturating_sub(3)).collect();
                cur.push_str(&trunc);
                cur.push_str("...");
            }
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    if lines.is_empty() && !text.trim().is_empty() {
        let mut s: String = text.trim().chars().take(cap).collect();
        if text.trim().chars().count() > cap && cap > 3 {
            s = text.trim().chars().take(cap - 3).collect();
            s.push_str("...");
        }
        lines.push(s);
    }
    lines
}

/// Burn the clip's Hook Headline Banner & Caption Pill directly into `img` (pure integer).
pub fn burn_overlays_into_image(img: &mut RgbaImage, clip: &ReelClip) {
    let font = Font8x16::embedded();
    let w = img.width as i32;
    let h = img.height as i32;
    let hook_scale = if w >= 240 { 2 } else { 1 };
    let cap_scale = 1;

    let (bg_r, bg_g, bg_b, bg_a, fg_r, fg_g, fg_b, br_r, br_g, br_b) = match clip.template {
        TitleTemplate::ImpactYellow => (250, 204, 21, 240, 15, 18, 28, 255, 255, 255),
        TitleTemplate::NeonPill => (24, 14, 48, 225, 244, 114, 182, 56, 189, 248),
        TitleTemplate::MinimalGlass => (15, 23, 42, 195, 248, 250, 252, 148, 163, 184),
        TitleTemplate::GameBadge => (6, 78, 59, 235, 167, 243, 208, 16, 185, 129),
    };

    let base_y = match clip.position {
        TitlePosition::Top => (h * 14) / 100,
        TitlePosition::Center => (h * 41) / 100,
        TitlePosition::LowerThird => (h * 62) / 100,
    };

    let pad_x = (w / 18).max(6);
    let max_box_w = (w - pad_x * 2).max(32);

    // 1. Hook Title Banner
    let mut next_y = base_y;
    if !clip.hook_text.trim().is_empty() {
        let max_chars = ((max_box_w - 12) / (8 * hook_scale)).max(6) as usize;
        let lines = wrap_ascii_lines(&clip.hook_text, max_chars, 2);
        let line_h = 16 * hook_scale;
        let box_h = (lines.len() as i32) * line_h + 10;
        let max_line_px = lines
            .iter()
            .map(|l| (l.chars().count() as i32) * 8 * hook_scale)
            .max()
            .unwrap_or(0);
        let box_w = (max_line_px + 14).min(max_box_w);
        let box_x = (w - box_w) / 2;
        blend_rect_rgba(img, box_x, next_y, box_w, box_h, bg_r, bg_g, bg_b, bg_a);
        draw_rect_outline_rgba(img, box_x, next_y, box_w, box_h, br_r, br_g, br_b);
        for (li, line) in lines.iter().enumerate() {
            let lw = (line.chars().count() as i32) * 8 * hook_scale;
            let tx = (w - lw) / 2;
            let ty = next_y + 5 + (li as i32) * line_h;
            draw_bitmap_text_rgba(img, &font, tx, ty, hook_scale, line, fg_r, fg_g, fg_b);
        }
        next_y += box_h + 6;
    }

    // 2. Caption Subtitle Pill
    if !clip.caption_text.trim().is_empty() {
        let max_chars = ((max_box_w - 10) / (8 * cap_scale)).max(8) as usize;
        let lines = wrap_ascii_lines(&clip.caption_text, max_chars, 2);
        let line_h = 16 * cap_scale;
        let box_h = (lines.len() as i32) * line_h + 8;
        let max_line_px = lines
            .iter()
            .map(|l| (l.chars().count() as i32) * 8 * cap_scale)
            .max()
            .unwrap_or(0);
        let box_w = (max_line_px + 12).min(max_box_w);
        let box_x = (w - box_w) / 2;
        blend_rect_rgba(img, box_x, next_y, box_w, box_h, 10, 14, 24, 210);
        draw_rect_outline_rgba(img, box_x, next_y, box_w, box_h, 71, 85, 105);
        for (li, line) in lines.iter().enumerate() {
            let lw = (line.chars().count() as i32) * 8 * cap_scale;
            let tx = (w - lw) / 2;
            let ty = next_y + 4 + (li as i32) * line_h;
            draw_bitmap_text_rgba(img, &font, tx, ty, cap_scale, line, 241, 245, 249);
        }
    }
}
