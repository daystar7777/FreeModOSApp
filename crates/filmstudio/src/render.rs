//! Pure-integer real-time video frame compositor, transitions, color grading,
//! procedural audio synthesizer, waveform analyzer, and GIF/WAV/PNG/PDF exporters.
//!
//! Zero floating-point arithmetic, 100% heap-allocated framebuffers and audio buffers
//! so stack usage stays well below 2 KiB on bare-metal FreeModOS (`64 KiB` stack).

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use gui_core::Font8x16;
use studio_io::{
    encode_animated_gif, encode_png, encode_wav_mono_i16, PdfColor, PdfDoc, PdfFont, PdfPage,
    RgbaImage,
};

use crate::timeline::{
    pack_argb, unpack_argb, Clip, ClipKind, ColorGrade, GradePreset, Timeline, TrackId,
    TransitionKind, AUDIO_SAMPLE_RATE, FRAME_H, FRAME_W,
};

/// Quarter-wave sine table (`round(1024 * sin(i * pi / 128))`, `i = 0..=64`).
const QUARTER_SIN: [i16; 65] = [
    0, 25, 50, 75, 100, 125, 150, 175, 200, 224, 249, 273, 297, 321, 345, 368, 392, 415, 438, 460,
    483, 505, 527, 548, 569, 590, 610, 630, 650, 669, 688, 706, 724, 742, 759, 775, 791, 807, 822,
    836, 850, 864, 877, 889, 901, 912, 923, 933, 943, 952, 960, 968, 976, 983, 989, 995, 1000,
    1005, 1009, 1013, 1016, 1019, 1021, 1023, 1024,
];

/// Fast integer sine returning `-1024..=1024` for a 256-step full period (`phase & 0xFF`).
#[inline]
pub fn sin256(phase: u32) -> i32 {
    let p = (phase & 255) as usize;
    if p <= 64 {
        QUARTER_SIN[p] as i32
    } else if p <= 128 {
        QUARTER_SIN[128 - p] as i32
    } else if p <= 192 {
        -(QUARTER_SIN[p - 128] as i32)
    } else {
        -(QUARTER_SIN[256 - p] as i32)
    }
}

#[inline]
pub fn cos256(phase: u32) -> i32 {
    sin256(phase.wrapping_add(64))
}

#[inline]
fn clamp_u8(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: u32, den: u32) -> u8 {
    if den == 0 {
        return a;
    }
    let t = t.min(den);
    let inv = den - t;
    ((a as u32 * inv + b as u32 * t + den / 2) / den) as u8
}

#[inline]
fn blend_over(dst: u32, sr: u8, sg: u8, sb: u8, sa: u8) -> u32 {
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return pack_argb(sr, sg, sb, 255);
    }
    let (dr, dg, db, _) = unpack_argb(dst);
    let a = sa as u32;
    let inv = 255 - a;
    let r = ((sr as u32 * a + dr as u32 * inv + 127) / 255) as u8;
    let g = ((sg as u32 * a + dg as u32 * inv + 127) / 255) as u8;
    let b = ((sb as u32 * a + db as u32 * inv + 127) / 255) as u8;
    pack_argb(r, g, b, 255)
}

fn fill_rect_alpha(img: &mut RgbaImage, x0: i32, y0: i32, w: i32, h: i32, col: u32) {
    let (sr, sg, sb, sa) = unpack_argb(col);
    if sa == 0 || w <= 0 || h <= 0 {
        return;
    }
    let x_start = x0.max(0) as u32;
    let y_start = y0.max(0) as u32;
    let x_end = (x0 + w).min(img.width as i32).max(0) as u32;
    let y_end = (y0 + h).min(img.height as i32).max(0) as u32;
    for y in y_start..y_end {
        let row = (y * img.width) as usize;
        for x in x_start..x_end {
            let idx = row + x as usize;
            img.pixels[idx] = blend_over(img.pixels[idx], sr, sg, sb, sa);
        }
    }
}

fn draw_circle_alpha(img: &mut RgbaImage, cx: i32, cy: i32, rad: i32, col: u32) {
    let (sr, sg, sb, sa) = unpack_argb(col);
    if rad <= 0 || sa == 0 {
        return;
    }
    let r2 = rad * rad;
    let x0 = (cx - rad).max(0);
    let x1 = (cx + rad).min(img.width as i32 - 1);
    let y0 = (cy - rad).max(0);
    let y1 = (cy + rad).min(img.height as i32 - 1);
    for y in y0..=y1 {
        let dy = y - cy;
        let row = (y as u32 * img.width) as usize;
        for x in x0..=x1 {
            let dx = x - cx;
            let d2 = dx * dx + dy * dy;
            if d2 <= r2 {
                // Soft edge feather near outer rim
                let edge_alpha = if d2 > (r2 * 3) / 4 {
                    ((sa as i32) * (r2 - d2) / (r2 / 4).max(1)).clamp(0, sa as i32) as u8
                } else {
                    sa
                };
                let idx = row + x as usize;
                img.pixels[idx] = blend_over(img.pixels[idx], sr, sg, sb, edge_alpha);
            }
        }
    }
}

fn draw_ring_alpha(img: &mut RgbaImage, cx: i32, cy: i32, rad: i32, thick: i32, col: u32) {
    let (sr, sg, sb, sa) = unpack_argb(col);
    if rad <= 0 || sa == 0 {
        return;
    }
    let outer = rad + thick;
    let inner = (rad - thick).max(0);
    let o2 = outer * outer;
    let i2 = inner * inner;
    let x0 = (cx - outer).max(0);
    let x1 = (cx + outer).min(img.width as i32 - 1);
    let y0 = (cy - outer).max(0);
    let y1 = (cy + outer).min(img.height as i32 - 1);
    for y in y0..=y1 {
        let dy = y - cy;
        let row = (y as u32 * img.width) as usize;
        for x in x0..=x1 {
            let dx = x - cx;
            let d2 = dx * dx + dy * dy;
            if d2 >= i2 && d2 <= o2 {
                let idx = row + x as usize;
                img.pixels[idx] = blend_over(img.pixels[idx], sr, sg, sb, sa);
            }
        }
    }
}

/// Render crisp ASCII bitmap text using `gui_core::Font8x16::embedded()` at integer scale (1 or 2).
fn draw_bitmap_text(
    img: &mut RgbaImage,
    font: &Font8x16<'_>,
    text: &str,
    x0: i32,
    y0: i32,
    scale: i32,
    col: u32,
    shadow: bool,
) {
    let sc = scale.clamp(1, 3);
    let (sr, sg, sb, sa) = unpack_argb(col);
    if sa == 0 {
        return;
    }
    let mut cx = x0;
    for b in text.bytes() {
        let glyph = font.glyph(b);
        for (gy, &bits) in glyph.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            for gx in 0..8 {
                if (bits & (0x80 >> gx)) == 0 {
                    continue;
                }
                let px = cx + gx * sc;
                let py = y0 + (gy as i32) * sc;
                if shadow {
                    fill_rect_alpha(
                        img,
                        px + 1,
                        py + 1,
                        sc,
                        sc,
                        pack_argb(6, 10, 18, ((sa as u32 * 190) / 255) as u8),
                    );
                }
                for dy in 0..sc {
                    let yy = py + dy;
                    if yy < 0 || yy >= img.height as i32 {
                        continue;
                    }
                    let row = (yy as u32 * img.width) as usize;
                    for dx in 0..sc {
                        let xx = px + dx;
                        if xx < 0 || xx >= img.width as i32 {
                            continue;
                        }
                        let idx = row + xx as usize;
                        img.pixels[idx] = blend_over(img.pixels[idx], sr, sg, sb, sa);
                    }
                }
            }
        }
        cx += 8 * sc;
    }
}

fn draw_centered_text(
    img: &mut RgbaImage,
    font: &Font8x16<'_>,
    text: &str,
    y0: i32,
    scale: i32,
    col: u32,
) {
    let w = (text.len() as i32) * 8 * scale;
    let x0 = ((img.width as i32) - w) / 2;
    draw_bitmap_text(img, font, text, x0, y0, scale, col, true);
}

/// Render a single video clip at its internal local frame `local_f` into a fresh heap `RgbaImage`.
fn render_video_clip(clip: &Clip, local_f: u32, font: &Font8x16<'_>) -> RgbaImage {
    let mut img = RgbaImage::new(FRAME_W, FRAME_H, pack_argb(10, 14, 24, 255))
        .expect("FRAME_W x FRAME_H allocation");
    let t = clip.source_in.saturating_add(local_f);
    let (ar, ag, ab, _) = unpack_argb(clip.color_a);
    let (br, bg, bb, _) = unpack_argb(clip.color_b);

    match clip.kind {
        ClipKind::TitleCard => {
            // Cinematic radial spotlight over diagonal dark-to-accent backdrop
            let pulse = sin256(t * 9);
            let cx = (FRAME_W as i32) / 2 + (pulse * 18) / 1024;
            let cy = (FRAME_H as i32) / 2 - 4;
            for y in 0..FRAME_H {
                let row = (y * FRAME_W) as usize;
                let dy = y as i32 - cy;
                for x in 0..FRAME_W {
                    let dx = x as i32 - cx;
                    let dist = ((dx * dx) / 2 + dy * dy).min(18000);
                    let glow = ((18000 - dist) * 180 / 18000) as u32;
                    let diag = (x * 160 / FRAME_W + y * 95 / FRAME_H) / 2;
                    let mix = (glow / 2 + diag / 3).min(255);
                    let r = lerp_u8(ar, br, mix, 255);
                    let g = lerp_u8(ag, bg, mix, 255);
                    let b = lerp_u8(ab, bb, mix, 255);
                    img.pixels[row + x as usize] = pack_argb(r, g, b, 255);
                }
            }
            // Subtle cinematic letterbox bars top & bottom
            fill_rect_alpha(&mut img, 0, 0, FRAME_W as i32, 12, pack_argb(6, 8, 14, 220));
            fill_rect_alpha(
                &mut img,
                0,
                FRAME_H as i32 - 12,
                FRAME_W as i32,
                12,
                pack_argb(6, 8, 14, 220),
            );
            // Animated horizontal accent line expanding from center
            let bar_half = ((t.min(10) * 86) / 10 + 18) as i32;
            fill_rect_alpha(
                &mut img,
                (FRAME_W as i32) / 2 - bar_half,
                68,
                bar_half * 2,
                2,
                pack_argb(br, bg, bb, 240),
            );
            // Kinetic slide-in title + subtitle
            let title_slide = ((10i32 - (t as i32).min(10)) * 2).max(0);
            let title_alpha = (110 + (t.min(6) * 24)).min(255) as u8;
            let scale = if clip.title_text.len() <= 14 { 2 } else { 1 };
            let title_y = if scale == 2 { 34 + title_slide } else { 44 + title_slide };
            draw_centered_text(
                &mut img,
                font,
                &clip.title_text,
                title_y,
                scale,
                pack_argb(246, 250, 255, title_alpha),
            );
            if !clip.subtitle_text.is_empty() {
                draw_centered_text(
                    &mut img,
                    font,
                    &clip.subtitle_text,
                    78,
                    1,
                    pack_argb(lerp_u8(br, 255, 110, 255), lerp_u8(bg, 255, 110, 255), lerp_u8(bb, 255, 110, 255), title_alpha),
                );
            }
            // Animated orbiting sparkle accent dots
            let ox = (FRAME_W as i32) / 2 + (cos256(t * 12) * 92) / 1024;
            let oy = 68 + (sin256(t * 12) * 34) / 1024;
            draw_circle_alpha(&mut img, ox, oy, 5, pack_argb(255, 255, 255, 150));
        }

        ClipKind::GradientMotion => {
            // Animated flowing aurora gradient + glowing orbital rings
            for y in 0..FRAME_H {
                let row = (y * FRAME_W) as usize;
                let y_wave = sin256(y * 3 + t * 11);
                for x in 0..FRAME_W {
                    let x_wave = cos256((x * 2 + t * 8).wrapping_add((y_wave >> 4) as u32));
                    let band = ((x_wave + y_wave + 2048) >> 4).clamp(0, 255) as u32;
                    let r = lerp_u8(ar, br, band, 255);
                    let g = lerp_u8(ag, bg, band, 255);
                    let b = lerp_u8(ab, bb, band, 255);
                    // Deepen dark valleys for cinematic contrast
                    let lift = 75 + (band * 180 / 255);
                    img.pixels[row + x as usize] = pack_argb(
                        ((r as u32 * lift) / 255) as u8,
                        ((g as u32 * lift) / 255) as u8,
                        ((b as u32 * lift) / 255) as u8,
                        255,
                    );
                }
            }
            // Floating luminous spheres & concentric orbit rings
            for i in 0..3u32 {
                let ang = t * (9 + i * 4) + i * 85;
                let cx = 120 + (cos256(ang) * (58 - i as i32 * 10)) / 1024;
                let cy = 67 + (sin256(ang + 32) * (32 - i as i32 * 4)) / 1024;
                draw_circle_alpha(&mut img, cx, cy, 18 - i as i32 * 3, pack_argb(255, 245, 220, 95));
                draw_ring_alpha(&mut img, cx, cy, 22 - i as i32 * 3, 1, pack_argb(255, 255, 255, 160));
            }
            // Flowing horizon wave ribbon
            for x in 0..FRAME_W as i32 {
                let wy = 68 + (sin256((x as u32) * 3 + t * 14) * 22) / 1024;
                fill_rect_alpha(&mut img, x, wy - 2, 1, 5, pack_argb(255, 255, 255, 130));
            }
        }

        ClipKind::SplitScreen => {
            // Dual-panel kinetic split-screen graphic with animated angled seam
            let split_shift = (sin256(t * 10) * 14) / 1024;
            for y in 0..FRAME_H {
                let row = (y * FRAME_W) as usize;
                let seam = (FRAME_W as i32 / 2) + split_shift + ((y as i32 - 67) / 5);
                for x in 0..FRAME_W {
                    let xi = x as i32;
                    if (xi - seam).abs() <= 1 {
                        img.pixels[row + x as usize] = pack_argb(245, 250, 255, 255);
                    } else if xi < seam {
                        // Left panel: deep cobalt with subtle grid & scanlines
                        let g_hit = (x % 16 == 0) || (y % 16 == 0);
                        let base_r = (ar / 3).saturating_add(if g_hit { 22 } else { 0 });
                        let base_g = (ag / 3).saturating_add(if g_hit { 36 } else { 0 });
                        let base_b = (ab / 2)
                            .saturating_add(24)
                            .saturating_add(if g_hit { 24 } else { 0 });
                        img.pixels[row + x as usize] = pack_argb(base_r, base_g, base_b, 255);
                    } else {
                        // Right panel: warm amber/crimson studio gradient
                        let grad = (y * 180 / FRAME_H) as u32;
                        let r = lerp_u8(br / 3, br, grad + 40, 255);
                        let g = lerp_u8(bg / 4, bg, grad + 20, 255);
                        let b = lerp_u8(bb / 2 + 18, bb, grad, 255);
                        img.pixels[row + x as usize] = pack_argb(r, g, b, 255);
                    }
                }
            }
            // Left panel: animated equalizer bars
            for i in 0..8i32 {
                let h = 16 + (((sin256(t * 16 + (i as u32) * 29) + 1024) * 58) / 2048);
                let bx = 14 + i * 11;
                fill_rect_alpha(&mut img, bx, 108 - h, 8, h, pack_argb(56, 189, 248, 225));
                fill_rect_alpha(&mut img, bx, 108 - h - 3, 8, 2, pack_argb(240, 250, 255, 240));
            }
            // Right panel: concentric radar rings + sweeping pulse dot
            let rcx = 182;
            let rcy = 68;
            draw_ring_alpha(&mut img, rcx, rcy, 36, 1, pack_argb(255, 240, 200, 170));
            draw_ring_alpha(&mut img, rcx, rcy, 22, 1, pack_argb(255, 240, 200, 140));
            let dot_x = rcx + (cos256(t * 16) * 28) / 1024;
            let dot_y = rcy + (sin256(t * 16) * 28) / 1024;
            draw_circle_alpha(&mut img, dot_x, dot_y, 6, pack_argb(255, 250, 220, 235));
            draw_bitmap_text(&mut img, font, "A // SPECTRUM", 12, 12, 1, pack_argb(226, 240, 255, 230), true);
            draw_bitmap_text(&mut img, font, "B // RADAR", 148, 114, 1, pack_argb(255, 244, 214, 230), true);
        }

        ClipKind::SolidColor => {
            // Rich studio matte with subtle sweeping light sheen
            let sheen_x = ((t * 16) % (FRAME_W + 60)) as i32 - 30;
            for y in 0..FRAME_H {
                let row = (y * FRAME_W) as usize;
                let v = (y * 70 / FRAME_H) as u32;
                for x in 0..FRAME_W {
                    let dx = (x as i32 - sheen_x - (y as i32 / 3)).abs();
                    let shine = if dx < 24 { ((24 - dx) * 55 / 24) as u32 } else { 0 };
                    let mix = (v + shine).min(255);
                    let r = lerp_u8(ar, br, mix, 255);
                    let g = lerp_u8(ag, bg, mix, 255);
                    let b = lerp_u8(ab, bb, mix, 255);
                    img.pixels[row + x as usize] = pack_argb(r, g, b, 255);
                }
            }
            if !clip.title_text.is_empty() {
                draw_centered_text(&mut img, font, &clip.title_text, 58, 1, pack_argb(245, 250, 255, 210));
            }
        }

        ClipKind::ShapeMotion => {
            // Deep violet studio background with orbiting kinetic diamond + rings
            for y in 0..FRAME_H {
                let row = (y * FRAME_W) as usize;
                for x in 0..FRAME_W {
                    let m = (y * 200 / FRAME_H) as u32;
                    let r = lerp_u8(14, ar / 2, m, 255);
                    let g = lerp_u8(16, ag / 2, m, 255);
                    let b = lerp_u8(32, ab / 2 + 20, m, 255);
                    img.pixels[row + x as usize] = pack_argb(r, g, b, 255);
                }
            }
            let cx = 120 + (cos256(t * 10) * 26) / 1024;
            let cy = 67 + (sin256(t * 10) * 14) / 1024;
            // Diamond shape via Manhattan distance
            let rad = 28 + (sin256(t * 18) * 6) / 1024;
            for y in (cy - rad).max(0)..=(cy + rad).min(FRAME_H as i32 - 1) {
                let row = (y as u32 * FRAME_W) as usize;
                let dy = (y - cy).abs();
                for x in (cx - rad).max(0)..=(cx + rad).min(FRAME_W as i32 - 1) {
                    let dx = (x - cx).abs();
                    if dx + dy <= rad {
                        let c = if dx + dy >= rad - 3 {
                            pack_argb(255, 255, 255, 220)
                        } else {
                            pack_argb(br, bg, bb, 180)
                        };
                        let (sr, sg, sb, sa) = unpack_argb(c);
                        let idx = row + x as usize;
                        img.pixels[idx] = blend_over(img.pixels[idx], sr, sg, sb, sa);
                    }
                }
            }
            draw_ring_alpha(&mut img, 120, 67, 46, 2, pack_argb(ar, ag, ab, 190));
            draw_ring_alpha(&mut img, 120, 67, 36, 1, pack_argb(br, bg, bb, 160));
        }

        ClipKind::PipOverlay | ClipKind::AudioSynth => {
            // Audio or direct fallback render (dark studio slate)
            fill_rect_alpha(&mut img, 0, 0, FRAME_W as i32, FRAME_H as i32, pack_argb(12, 16, 26, 255));
        }
    }

    img
}

/// Composite a `V2` Overlay / Title / Picture-in-Picture clip on top of the main frame.
fn composite_v2_overlay(dst: &mut RgbaImage, clip: &Clip, local_f: u32, font: &Font8x16<'_>) {
    let dur = clip.duration.max(1);
    let tr = clip.effective_transition_frames().max(1);

    // Smooth fade-in and fade-out envelope (0..=255)
    let fade_in = if local_f < tr {
        ((local_f + 1) * 255 / tr).min(255)
    } else {
        255
    };
    let rem = dur.saturating_sub(local_f);
    let fade_out = if rem <= tr {
        (rem * 255 / tr).min(255)
    } else {
        255
    };
    let env = fade_in.min(fade_out);
    if env == 0 {
        return;
    }

    let (ar, ag, ab, _) = unpack_argb(clip.color_a);
    let (br, bg, bb, _) = unpack_argb(clip.color_b);
    let t = clip.source_in.saturating_add(local_f);

    if clip.overlay_style == 0 {
        // Style 0: Animated slide-in Lower-Third title bar
        let slide = ((255 - fade_in) as i32 * 24) / 255;
        let box_x = 12 - slide;
        let box_y = 92;
        let box_w = 166;
        let box_h = 34;
        fill_rect_alpha(
            dst,
            box_x,
            box_y,
            box_w,
            box_h,
            pack_argb(ar, ag, ab, ((210 * env) / 255) as u8),
        );
        // Glowing left accent stripe
        fill_rect_alpha(
            dst,
            box_x,
            box_y,
            4,
            box_h,
            pack_argb(br, bg, bb, env as u8),
        );
        // Top highlight hairline
        fill_rect_alpha(
            dst,
            box_x,
            box_y,
            box_w,
            1,
            pack_argb(br, bg, bb, ((180 * env) / 255) as u8),
        );
        draw_bitmap_text(
            dst,
            font,
            &clip.title_text,
            box_x + 10,
            box_y + 3,
            1,
            pack_argb(248, 252, 255, env as u8),
            true,
        );
        if !clip.subtitle_text.is_empty() {
            draw_bitmap_text(
                dst,
                font,
                &clip.subtitle_text,
                box_x + 10,
                box_y + 18,
                1,
                pack_argb(br, bg, bb, ((230 * env) / 255) as u8),
                false,
            );
        }
    } else {
        // Style 1: Floating Top-Right Picture-in-Picture live inset card
        let px = 152;
        let py = 14 + ((255 - fade_in) as i32 * 8) / 255;
        let pw = 78;
        let ph = 52;
        fill_rect_alpha(
            dst,
            px,
            py,
            pw,
            ph,
            pack_argb(ar, ag, ab, ((225 * env) / 255) as u8),
        );
        // Border frame
        let bcol = pack_argb(br, bg, bb, env as u8);
        fill_rect_alpha(dst, px, py, pw, 2, bcol);
        fill_rect_alpha(dst, px, py + ph - 2, pw, 2, bcol);
        fill_rect_alpha(dst, px, py, 2, ph, bcol);
        fill_rect_alpha(dst, px + pw - 2, py, 2, ph, bcol);

        // Live animated mini scope wave inside PiP inset
        for i in 0..(pw - 10) {
            let sy = py + 32 + (sin256((i as u32) * 8 + t * 22) * 11) / 1024;
            fill_rect_alpha(dst, px + 5 + i, sy, 1, 2, pack_argb(br, bg, bb, env as u8));
        }
        // Blinking REC dot
        if (t / 3) % 2 == 0 {
            draw_circle_alpha(dst, px + 10, py + 11, 3, pack_argb(248, 113, 113, env as u8));
        }
        draw_bitmap_text(
            dst,
            font,
            &clip.title_text,
            px + 17,
            py + 4,
            1,
            pack_argb(240, 248, 255, env as u8),
            false,
        );
    }
}

/// Blend outgoing frame `out_img` and incoming frame `in_img` using `TransitionKind` at progress `p_num / p_den`.
fn blend_transition(
    out_img: &RgbaImage,
    in_img: &RgbaImage,
    kind: TransitionKind,
    p_num: u32,
    p_den: u32,
) -> RgbaImage {
    let mut res = RgbaImage::new(FRAME_W, FRAME_H, pack_argb(0, 0, 0, 255))
        .expect("transition buffer");
    let den = p_den.max(1);
    let num = p_num.min(den);

    match kind {
        TransitionKind::Cut => {
            res.pixels.copy_from_slice(&in_img.pixels);
        }
        TransitionKind::Crossfade => {
            for i in 0..res.pixels.len() {
                let (r0, g0, b0, _) = unpack_argb(out_img.pixels[i]);
                let (r1, g1, b1, _) = unpack_argb(in_img.pixels[i]);
                res.pixels[i] = pack_argb(
                    lerp_u8(r0, r1, num, den),
                    lerp_u8(g0, g1, num, den),
                    lerp_u8(b0, b1, num, den),
                    255,
                );
            }
        }
        TransitionKind::WipeRight => {
            let cut_x = (FRAME_W * num) / den;
            for y in 0..FRAME_H {
                let row = (y * FRAME_W) as usize;
                for x in 0..FRAME_W {
                    let idx = row + x as usize;
                    res.pixels[idx] = if x < cut_x {
                        in_img.pixels[idx]
                    } else if x == cut_x {
                        pack_argb(245, 250, 255, 255)
                    } else {
                        out_img.pixels[idx]
                    };
                }
            }
        }
        TransitionKind::WipeLeft => {
            let cut_x = FRAME_W.saturating_sub((FRAME_W * num) / den);
            for y in 0..FRAME_H {
                let row = (y * FRAME_W) as usize;
                for x in 0..FRAME_W {
                    let idx = row + x as usize;
                    res.pixels[idx] = if x > cut_x {
                        in_img.pixels[idx]
                    } else if x == cut_x {
                        pack_argb(245, 250, 255, 255)
                    } else {
                        out_img.pixels[idx]
                    };
                }
            }
        }
        TransitionKind::DipToBlack => {
            let half = den / 2;
            if num <= half {
                let k = if half == 0 { 0 } else { (half - num) * 255 / half };
                for i in 0..res.pixels.len() {
                    let (r0, g0, b0, _) = unpack_argb(out_img.pixels[i]);
                    res.pixels[i] = pack_argb(
                        ((r0 as u32 * k) / 255) as u8,
                        ((g0 as u32 * k) / 255) as u8,
                        ((b0 as u32 * k) / 255) as u8,
                        255,
                    );
                }
            } else {
                let span = (den - half).max(1);
                let k = (num - half) * 255 / span;
                for i in 0..res.pixels.len() {
                    let (r1, g1, b1, _) = unpack_argb(in_img.pixels[i]);
                    res.pixels[i] = pack_argb(
                        ((r1 as u32 * k) / 255) as u8,
                        ((g1 as u32 * k) / 255) as u8,
                        ((b1 as u32 * k) / 255) as u8,
                        255,
                    );
                }
            }
        }
    }
    res
}

/// Apply non-destructive Color Grading (Exposure, Contrast, Saturation, Temperature, Vignette + Split-Tone).
pub fn apply_color_grade(img: &mut RgbaImage, grade: ColorGrade) {
    if grade.is_identity() {
        return;
    }
    // Precompute integer scale factors (256 = 1.0x)
    let exp_mul = (256 + (grade.exposure as i32) * 2).clamp(32, 512);
    let con_mul = (256 + (grade.contrast as i32) * 2).clamp(48, 512);
    let sat_mul = (256 + (grade.saturation as i32) * 256 / 100).clamp(0, 512);
    let temp = grade.temperature as i32; // -100..=100
    let vig = grade.vignette as i32; // 0..=100
    let teal_orange = grade.preset == GradePreset::CinemaTealOrange;

    let half_w = (img.width as i32) / 2;
    let half_h = (img.height as i32) / 2;
    let max_d2 = (half_w * half_w + half_h * half_h).max(1);

    for y in 0..img.height {
        let dy = y as i32 - half_h;
        let dy2 = dy * dy;
        let row = (y * img.width) as usize;
        for x in 0..img.width {
            let idx = row + x as usize;
            let (r0, g0, b0, _) = unpack_argb(img.pixels[idx]);

            // 1. Exposure
            let mut r = (r0 as i32 * exp_mul) >> 8;
            let mut g = (g0 as i32 * exp_mul) >> 8;
            let mut b = (b0 as i32 * exp_mul) >> 8;

            // 2. Contrast around midpoint 128
            r = (((r - 128) * con_mul) >> 8) + 128;
            g = (((g - 128) * con_mul) >> 8) + 128;
            b = (((b - 128) * con_mul) >> 8) + 128;

            // 3. Saturation via integer Rec.601 luma
            let luma = (r * 77 + g * 150 + b * 29) >> 8;
            r = luma + (((r - luma) * sat_mul) >> 8);
            g = luma + (((g - luma) * sat_mul) >> 8);
            b = luma + (((b - luma) * sat_mul) >> 8);

            // 4. Temperature + optional Cinema Teal-Orange split tone
            if temp != 0 {
                r += (temp * 38) / 100;
                g += (temp * 8) / 100;
                b -= (temp * 38) / 100;
            }
            if teal_orange {
                if luma < 110 {
                    // Cool teal shadows
                    r -= 14;
                    g += 6;
                    b += 18;
                } else if luma > 140 {
                    // Warm orange highlights
                    r += 16;
                    g += 6;
                    b -= 14;
                }
            }

            // 5. Radial Vignette
            if vig > 0 {
                let dx = x as i32 - half_w;
                let d2 = dx * dx + dy2;
                let falloff = (d2 * vig * 210) / (max_d2 * 100);
                let keep = (256 - falloff).clamp(40, 256);
                r = (r * keep) >> 8;
                g = (g * keep) >> 8;
                b = (b * keep) >> 8;
            }

            img.pixels[idx] = pack_argb(clamp_u8(r), clamp_u8(g), clamp_u8(b), 255);
        }
    }
}

/// Composite the complete preview frame at timeline frame `frame` (V1 + transitions + V2 overlay + Color Grade).
pub fn render_frame(tl: &Timeline, frame: u32) -> RgbaImage {
    let font = Font8x16::embedded();

    let mut frame_img = if !tl.v1_hidden {
        if let Some(clip) = tl.active_clip_on(TrackId::V1, frame) {
            let local_f = frame - clip.start_frame;
            let in_img = render_video_clip(clip, local_f, &font);
            let tr_len = clip.effective_transition_frames();
            if tr_len > 0 && local_f < tr_len {
                let out_img = if let Some(prev) = tl.preceding_clip(clip) {
                    let prev_local = prev.duration.saturating_sub(1);
                    render_video_clip(prev, prev_local, &font)
                } else {
                    RgbaImage::new(FRAME_W, FRAME_H, pack_argb(6, 8, 14, 255))
                        .expect("black frame")
                };
                blend_transition(&out_img, &in_img, clip.transition_in, local_f + 1, tr_len + 1)
            } else {
                in_img
            }
        } else {
            RgbaImage::new(FRAME_W, FRAME_H, pack_argb(8, 10, 18, 255))
                .expect("empty frame")
        }
    } else {
        RgbaImage::new(FRAME_W, FRAME_H, pack_argb(8, 10, 18, 255)).expect("hidden v1 frame")
    };

    if !tl.v2_hidden {
        if let Some(v2) = tl.active_clip_on(TrackId::V2, frame) {
            let local_f = frame - v2.start_frame;
            composite_v2_overlay(&mut frame_img, v2, local_f, &font);
        }
    }

    apply_color_grade(&mut frame_img, tl.grade);
    frame_img
}

/// Synthesize a single sample for an `A1` audio clip at sample offset `sample_idx` (out of `total_samples`).
#[inline]
fn synth_clip_sample(clip: &Clip, sample_idx: u32, total_samples: u32) -> i32 {
    let sr = AUDIO_SAMPLE_RATE.max(8000);
    let base_hz = (clip.audio_freq_hz as u32).clamp(80, 1760);
    let gain = clip.audio_gain.min(100) as i32;
    if gain == 0 || total_samples == 0 {
        return 0;
    }

    // Musical arpeggio step every ~0.33s (4 frames @ 12 FPS)
    let step_samples = (sr / 3).max(1);
    let step = (sample_idx / step_samples) as usize;
    let in_step = sample_idx % step_samples;

    // Harmonic ratio multipliers (numerator / 8)
    const PAT_A: [u32; 4] = [8, 10, 12, 16]; // Minor/triad rise
    const PAT_B: [u32; 4] = [8, 12, 15, 16]; // Uplifting major pulse
    const PAT_C: [u32; 4] = [8, 9, 12, 10];  // Ambient bed
    let mul = match clip.audio_pattern % 3 {
        0 => PAT_A[step % 4],
        1 => PAT_B[step % 4],
        _ => PAT_C[step % 4],
    };
    let lead_hz = (base_hz * mul) / 8;
    let bass_hz = base_hz / 2;

    // Fixed-point 256-step phase
    let lead_phase = ((sample_idx as u64 * lead_hz as u64 * 256) / sr as u64) as u32;
    let harm_phase = lead_phase.wrapping_mul(2);
    let bass_phase = ((sample_idx as u64 * bass_hz as u64 * 256) / sr as u64) as u32;

    let lead_wave = (sin256(lead_phase) * 3 + sin256(harm_phase)) / 4;
    let bass_wave = sin256(bass_phase);

    // Per-step pluck/pad envelope (0..=256)
    let attack = (step_samples / 12).max(1);
    let note_env = if in_step < attack {
        (in_step * 256 / attack) as i32
    } else {
        (256 - ((in_step - attack) * 140 / step_samples)) as i32
    };

    // Clip edge fade-in/out to prevent clicks
    let fade_len = (sr / 20).min(total_samples / 4).max(1);
    let edge_env = if sample_idx < fade_len {
        (sample_idx * 256 / fade_len) as i32
    } else if sample_idx + fade_len > total_samples {
        ((total_samples - sample_idx) * 256 / fade_len) as i32
    } else {
        256
    };

    let raw = (lead_wave * note_env) / 256 + (bass_wave * 2) / 5;
    // Scale -1024..1024 into ~16-bit PCM headroom (~18000 peak at gain 100)
    (raw * gain * edge_env) / (100 * 16)
}

/// Mix the entire `A1` soundtrack timeline into heap-allocated 16-bit mono PCM samples (`22050 Hz`).
pub fn render_audio_mixdown(tl: &Timeline) -> Vec<i16> {
    let fps = (tl.fps as u32).max(1);
    let total_frames = tl.total_frames().max(1);
    let samples_per_frame = AUDIO_SAMPLE_RATE / fps;
    let total_samples = (total_frames * samples_per_frame) as usize;
    let mut mix = vec![0i32; total_samples];

    if !tl.a1_muted {
        for clip in tl.clips.iter().filter(|c| c.track == TrackId::A1) {
            let start_s = (clip.start_frame * samples_per_frame) as usize;
            let len_s = (clip.duration * samples_per_frame) as usize;
            let src_off = clip.source_in * samples_per_frame;
            let end_s = (start_s + len_s).min(total_samples);
            for s in start_s..end_s {
                let local_s = (s - start_s) as u32;
                let v = synth_clip_sample(clip, local_s + src_off, len_s as u32);
                mix[s] = mix[s].saturating_add(v);
            }
        }
    }

    mix.into_iter()
        .map(|v| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16)
        .collect()
}

/// Compute visual waveform amplitude bars (`0..=100`) for an `A1` audio clip on the timeline.
pub fn compute_clip_waveform(clip: &Clip, bars: usize, fps: u16) -> Vec<u8> {
    if bars == 0 {
        return Vec::new();
    }
    let samples_per_frame = AUDIO_SAMPLE_RATE / (fps as u32).max(1);
    let total_s = (clip.duration * samples_per_frame).max(1);
    let src_off = clip.source_in * samples_per_frame;
    let mut out = Vec::with_capacity(bars);
    for b in 0..bars {
        let mut peak = 0i32;
        let base_s = (b as u64 * total_s as u64 / bars as u64) as u32;
        for k in 0..12u32 {
            let s = (base_s + k * 41).min(total_s.saturating_sub(1));
            let v = synth_clip_sample(clip, s + src_off, total_s).abs();
            if v > peak {
                peak = v;
            }
        }
        out.push(((peak * 100) / 18_000).clamp(6, 100) as u8);
    }
    out
}

/// Compute live VU audio level (`0..=100`) at the current playhead frame.
pub fn compute_frame_audio_level(tl: &Timeline, frame: u32) -> u8 {
    if tl.a1_muted {
        return 0;
    }
    let Some(clip) = tl.active_clip_on(TrackId::A1, frame) else {
        return 0;
    };
    let samples_per_frame = AUDIO_SAMPLE_RATE / (tl.fps as u32).max(1);
    let total_s = (clip.duration * samples_per_frame).max(1);
    let local_s = ((frame - clip.start_frame) + clip.source_in) * samples_per_frame;
    let mut peak = 0i32;
    for k in 0..24u32 {
        let s = (local_s + k * 53).min(total_s.saturating_sub(1));
        let v = synth_clip_sample(clip, s, total_s).abs();
        if v > peak {
            peak = v;
        }
    }
    ((peak * 100) / 18_000).clamp(0, 100) as u8
}

/// Export full rendered timeline sequence as standards-compliant Animated GIF89a.
pub fn export_gif_bytes(tl: &Timeline) -> Vec<u8> {
    let total = tl.total_frames().max(1);
    // Cap GIF export at 72 rendered frames so memory stays bounded on bare metal
    let step = if total > 72 { (total + 71) / 72 } else { 1 };
    let base_delay_cs = (100u32 / (tl.fps as u32).max(1)).max(4);
    let delay_cs = (base_delay_cs * step).min(50) as u16;

    let mut rendered: Vec<RgbaImage> = Vec::new();
    let mut f = 0u32;
    while f < total {
        rendered.push(render_frame(tl, f));
        f += step;
    }
    if rendered.is_empty() {
        rendered.push(render_frame(tl, 0));
    }
    let refs: Vec<(&RgbaImage, u16)> = rendered.iter().map(|img| (img, delay_cs)).collect();
    encode_animated_gif(&refs, tl.loop_playback)
}

/// Export full synthesized `A1` soundtrack mixdown as 16-bit PCM mono WAV (`22050 Hz`).
pub fn export_wav_bytes(tl: &Timeline) -> Vec<u8> {
    let samples = render_audio_mixdown(tl);
    encode_wav_mono_i16(&samples, AUDIO_SAMPLE_RATE)
}

/// Export current playhead preview frame as lossless 32-bit RGBA PNG.
pub fn export_png_bytes(tl: &Timeline) -> Vec<u8> {
    let img = render_frame(tl, tl.playhead);
    encode_png(&img)
}

/// Export a 1-page A4 Storyboard PDF 1.4 containing 4 rendered keyframe thumbnails,
/// SMPTE timecodes, color grading summary, and timeline cue sheet.
pub fn export_storyboard_pdf_bytes(tl: &Timeline, project_name: &str) -> Vec<u8> {
    let mut doc = PdfDoc::new(&format!("FilmStudio Pro Storyboard - {}", project_name));
    let mut page = PdfPage::a4();

    // Header banner
    page.fill_rect(36, 32, 523, 62, PdfColor::rgb(15, 23, 42));
    page.fill_rect(36, 90, 523, 4, PdfColor::rgb(56, 189, 248));
    page.draw_text(
        52,
        58,
        18,
        PdfFont::HelveticaBold,
        PdfColor::rgb(245, 250, 255),
        "FilmStudio Pro - Storyboard Sheet",
    );
    let meta = format!(
        "Project: {}  |  {}x{} @ {} FPS  |  Duration: {} ({} frames)  |  Grade: {}",
        project_name,
        FRAME_W,
        FRAME_H,
        tl.fps,
        tl.format_timecode(tl.total_frames()),
        tl.total_frames(),
        tl.grade.preset.short_label()
    );
    page.draw_text(52, 78, 9, PdfFont::Helvetica, PdfColor::rgb(186, 206, 230), &meta);

    // 2x2 Keyframe Thumbnail Grid (4 keyframes)
    let keyframes = tl.storyboard_keyframes();
    let thumb_w = 240;
    let thumb_h = 135;
    let positions = [(44, 114), (311, 114), (44, 304), (311, 304)];

    for (idx, &kf) in keyframes.iter().enumerate() {
        let (tx, ty) = positions[idx];
        let img = render_frame(tl, kf);

        // Card backdrop & border
        page.fill_rect(tx - 6, ty - 6, thumb_w + 12, thumb_h + 44, PdfColor::rgb(241, 245, 249));
        page.stroke_rect(tx - 6, ty - 6, thumb_w + 12, thumb_h + 44, PdfColor::rgb(148, 163, 184), 8);
        page.draw_image(tx, ty, thumb_w, thumb_h, &img);

        let v1_name = tl
            .active_clip_on(TrackId::V1, kf)
            .map(|c| c.name.as_str())
            .unwrap_or("(Black)");
        let tr_tag = tl
            .active_clip_on(TrackId::V1, kf)
            .map(|c| c.transition_in.short_label())
            .unwrap_or("Cut");
        let cap1 = format!("Shot {}  |  {}  (Frame {})", idx + 1, tl.format_timecode(kf), kf);
        let cap2 = format!("V1: {}  |  In: {}", v1_name, tr_tag);

        page.draw_text(tx, ty + thumb_h + 14, 10, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), &cap1);
        page.draw_text(tx, ty + thumb_h + 28, 9, PdfFont::Courier, PdfColor::rgb(51, 65, 85), &cap2);
    }

    // Color Grading Summary Strip
    page.fill_rect(36, 496, 523, 26, PdfColor::rgb(226, 232, 240));
    let grade_line = format!(
        "Color Grading: Exp {:+}  Con {:+}  Sat {:+}  Temp {:+}  Vig {}%  |  Tracks: V1={} V2={} A1={}",
        tl.grade.exposure,
        tl.grade.contrast,
        tl.grade.saturation,
        tl.grade.temperature,
        tl.grade.vignette,
        if tl.v1_hidden { "Hidden" } else { "On" },
        if tl.v2_hidden { "Hidden" } else { "On" },
        if tl.a1_muted { "Muted" } else { "On" },
    );
    page.draw_text(44, 513, 9, PdfFont::Courier, PdfColor::rgb(15, 23, 42), &grade_line);

    // Timeline Cue Sheet Table
    page.draw_text(38, 544, 12, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), "Timeline Cue Sheet");
    page.draw_line(36, 550, 559, 550, PdfColor::rgb(56, 189, 248), 12);
    page.draw_text(
        40,
        566,
        8,
        PdfFont::Courier,
        PdfColor::rgb(71, 85, 105),
        "TRK  CLIP NAME             TYPE             IN           OUT          DUR   TRANS",
    );
    let mut y = 582;
    for clip in tl.clips.iter().take(14) {
        let row_txt = format!(
            "{:<3}  {:<20}  {:<15}  {}  {}  {:>3}f  {}",
            clip.track.code(),
            &clip.name[..clip.name.len().min(20)],
            clip.kind.label(),
            tl.format_timecode(clip.start_frame),
            tl.format_timecode(clip.end_frame()),
            clip.duration,
            clip.transition_in.short_label(),
        );
        page.draw_text(40, y, 8, PdfFont::Courier, PdfColor::rgb(30, 41, 59), &row_txt);
        y += 16;
    }

    page.draw_text(
        38,
        822,
        8,
        PdfFont::Helvetica,
        PdfColor::rgb(100, 116, 139),
        "Generated natively by FilmStudio Pro (MIT) on FreeModOS",
    );

    doc.add_page(page);
    doc.finish()
}
