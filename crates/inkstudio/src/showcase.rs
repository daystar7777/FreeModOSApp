//! InkStudio Pro — Procedural pure-integer "Skyward Ch.01" multi-layer manga &
//! illustration showcase across all 4 layers (`Paper/BG`, `Rough Sketch`,
//! `Color & Tone`, `Ink Lineart`).

use studio_io::RgbaImage;

use crate::model::{
    alpha_over, isqrt_u32, BlendMode, Layer, ScreentonePattern, CANVAS_H, CANVAS_W, INK_BLACK,
    LAYER_COUNT, PAPER_WARM, SKETCH_BLUE, TRANSPARENT,
};

#[inline]
fn blend_over_at(layer: &mut Layer, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
    if x < 0 || y < 0 || x >= CANVAS_W as i32 || y >= CANVAS_H as i32 || a == 0 {
        return;
    }
    let idx = (y as usize) * CANVAS_W + (x as usize);
    layer.pixels[idx] = alpha_over(layer.pixels[idx], r, g, b, a);
}

fn fill_rect_alpha(layer: &mut Layer, x0: i32, y0: i32, w: i32, h: i32, argb: u32) {
    let (r, g, b, a) = RgbaImage::unpack(argb);
    let sx0 = x0.max(0);
    let sy0 = y0.max(0);
    let sx1 = (x0 + w).min(CANVAS_W as i32);
    let sy1 = (y0 + h).min(CANVAS_H as i32);
    for y in sy0..sy1 {
        let row = (y as usize) * CANVAS_W;
        for x in sx0..sx1 {
            layer.pixels[row + x as usize] = alpha_over(layer.pixels[row + x as usize], r, g, b, a);
        }
    }
}

fn fill_circle_soft(layer: &mut Layer, cx: i32, cy: i32, rad: i32, argb: u32, soft: bool) {
    let (r, g, b, base_a) = RgbaImage::unpack(argb);
    let r2 = (rad * rad).max(1);
    let x0 = (cx - rad).max(0);
    let x1 = (cx + rad).min(CANVAS_W as i32 - 1);
    let y0 = (cy - rad).max(0);
    let y1 = (cy + rad).min(CANVAS_H as i32 - 1);
    for y in y0..=y1 {
        let dy = y - cy;
        for x in x0..=x1 {
            let dx = x - cx;
            let d2 = dx * dx + dy * dy;
            if d2 <= r2 {
                let a = if soft {
                    let t = ((r2 - d2) as u32 * 255) / (r2 as u32);
                    ((base_a as u32 * t * t) / (255 * 255)) as u8
                } else {
                    base_a
                };
                blend_over_at(layer, x, y, r, g, b, a);
            }
        }
    }
}

fn draw_tapered_line(
    layer: &mut Layer,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    argb: u32,
    w_start: i32,
    w_mid: i32,
    w_end: i32,
) {
    let (r, g, b, base_a) = RgbaImage::unpack(argb);
    let dx = x1 - x0;
    let dy = y1 - y0;
    let steps = dx.abs().max(dy.abs()).max(1);
    for i in 0..=steps {
        let px = x0 + (dx * i) / steps;
        let py = y0 + (dy * i) / steps;
        // Piece-wise linear taper: start -> mid -> end
        let half = (steps / 2).max(1);
        let diam = if i <= half {
            w_start + ((w_mid - w_start) * i) / half
        } else {
            let j = i - half;
            let rem = (steps - half).max(1);
            w_mid + ((w_end - w_mid) * j) / rem
        };
        let hr = diam.max(1);
        let box_r = (hr + 2) / 2;
        let outer2 = (hr + 1) * (hr + 1);
        let inner2 = (hr - 1).max(0) * (hr - 1).max(0);
        for oy in -box_r..=box_r {
            for ox in -box_r..=box_r {
                let d2 = (ox * 2) * (ox * 2) + (oy * 2) * (oy * 2);
                if d2 <= inner2 {
                    blend_over_at(layer, px + ox, py + oy, r, g, b, base_a);
                } else if d2 < outer2 {
                    let cov = ((outer2 - d2) as u32 * base_a as u32) / (outer2 - inner2).max(1) as u32;
                    blend_over_at(layer, px + ox, py + oy, r, g, b, cov as u8);
                }
            }
        }
    }
}

/// Quadratic Bezier tapered G-Pen ink stroke (100% pure integer math).
#[allow(clippy::too_many_arguments)]
fn draw_quad_bezier(
    layer: &mut Layer,
    x0: i32,
    y0: i32,
    cx: i32,
    cy: i32,
    x1: i32,
    y1: i32,
    argb: u32,
    w_start: i32,
    w_mid: i32,
    w_end: i32,
    segs: i32,
) {
    let n = segs.max(4);
    let mut px = x0;
    let mut py = y0;
    for i in 1..=n {
        let t = i;
        let inv = n - i;
        let denom = n * n;
        let nx = (inv * inv * x0 + 2 * inv * t * cx + t * t * x1 + denom / 2) / denom;
        let ny = (inv * inv * y0 + 2 * inv * t * cy + t * t * y1 + denom / 2) / denom;
        let w0 = if i <= n / 2 {
            w_start + ((w_mid - w_start) * (i - 1)) / (n / 2).max(1)
        } else {
            w_mid + ((w_end - w_mid) * (i - 1 - n / 2)) / (n - n / 2).max(1)
        };
        let w1 = if i <= n / 2 {
            w_start + ((w_mid - w_start) * i) / (n / 2).max(1)
        } else {
            w_mid + ((w_end - w_mid) * (i - n / 2)) / (n - n / 2).max(1)
        };
        draw_tapered_line(layer, px, py, nx, ny, argb, w0, (w0 + w1) / 2, w1);
        px = nx;
        py = ny;
    }
}

fn fill_ellipse_alpha(layer: &mut Layer, cx: i32, cy: i32, rx: i32, ry: i32, argb: u32) {
    let (r, g, b, a) = RgbaImage::unpack(argb);
    let rx2 = (rx * rx).max(1) as i64;
    let ry2 = (ry * ry).max(1) as i64;
    let rhs = rx2 * ry2;
    let x0 = (cx - rx).max(0);
    let x1 = (cx + rx).min(CANVAS_W as i32 - 1);
    let y0 = (cy - ry).max(0);
    let y1 = (cy + ry).min(CANVAS_H as i32 - 1);
    for y in y0..=y1 {
        let dy = (y - cy) as i64;
        let dy_term = dy * dy * rx2;
        for x in x0..=x1 {
            let dx = (x - cx) as i64;
            if dx * dx * ry2 + dy_term <= rhs {
                blend_over_at(layer, x, y, r, g, b, a);
            }
        }
    }
}

fn stroke_ellipse(layer: &mut Layer, cx: i32, cy: i32, rx: i32, ry: i32, argb: u32, thickness: i32) {
    let (r, g, b, a) = RgbaImage::unpack(argb);
    let rx_o = rx + thickness;
    let ry_o = ry + thickness;
    let rx_i = (rx - thickness).max(1);
    let ry_i = (ry - thickness).max(1);
    let x0 = (cx - rx_o).max(0);
    let x1 = (cx + rx_o).min(CANVAS_W as i32 - 1);
    let y0 = (cy - ry_o).max(0);
    let y1 = (cy + ry_o).min(CANVAS_H as i32 - 1);
    for y in y0..=y1 {
        let dy = (y - cy) as i64;
        for x in x0..=x1 {
            let dx = (x - cx) as i64;
            let out_ok = dx * dx * (ry_o as i64 * ry_o as i64)
                + dy * dy * (rx_o as i64 * rx_o as i64)
                <= (rx_o as i64 * rx_o as i64) * (ry_o as i64 * ry_o as i64);
            let in_ok = dx * dx * (ry_i as i64 * ry_i as i64)
                + dy * dy * (rx_i as i64 * rx_i as i64)
                >= (rx_i as i64 * rx_i as i64) * (ry_i as i64 * ry_i as i64);
            if out_ok && in_ok {
                blend_over_at(layer, x, y, r, g, b, a);
            }
        }
    }
}

fn fill_screentone_rect(
    layer: &mut Layer,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    argb: u32,
    pattern: ScreentonePattern,
) {
    let (r, g, b, a) = RgbaImage::unpack(argb);
    let sx0 = x0.max(0);
    let sy0 = y0.max(0);
    let sx1 = (x0 + w).min(CANVAS_W as i32);
    let sy1 = (y0 + h).min(CANVAS_H as i32);
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            if pattern.hit(x, y) {
                blend_over_at(layer, x, y, r, g, b, a);
            }
        }
    }
}

fn fill_sky_gradient(layer: &mut Layer, x0: i32, y0: i32, w: i32, h: i32) {
    let sx0 = x0.max(0);
    let sy0 = y0.max(0);
    let sx1 = (x0 + w).min(CANVAS_W as i32);
    let sy1 = (y0 + h).min(CANVAS_H as i32);
    let span = (sy1 - sy0).max(1);
    for y in sy0..sy1 {
        let t = y - sy0;
        // Cobalt (#2563EB) -> Cerulean (#38BDF8) -> Warm Horizon Peach (#FDBA74)
        let (r, g, b) = if t * 2 < span {
            let k = (t * 2 * 255) / span;
            let inv = 255 - k;
            (
                ((37 * inv + 56 * k) / 255) as u8,
                ((99 * inv + 189 * k) / 255) as u8,
                ((235 * inv + 248 * k) / 255) as u8,
            )
        } else {
            let k = ((t * 2 - span) * 255) / span;
            let inv = 255 - k;
            (
                ((56 * inv + 253 * k) / 255) as u8,
                ((189 * inv + 194 * k) / 255) as u8,
                ((248 * inv + 132 * k) / 255) as u8,
            )
        };
        let row = (y as usize) * CANVAS_W;
        let px = RgbaImage::pack(r, g, b, 215);
        for x in sx0..sx1 {
            layer.pixels[row + x as usize] = px;
        }
    }
}

/// Build the 4-layer "Skyward Ch.01" manga & illustration showcase.
pub fn build_skyward_showcase() -> [Layer; LAYER_COUNT] {
    let mut paper = Layer::new("Paper/BG", PAPER_WARM, 100, BlendMode::Normal);
    let mut sketch = Layer::new("Rough Sketch", TRANSPARENT, 50, BlendMode::Multiply);
    let mut color = Layer::new("Color & Tone", TRANSPARENT, 100, BlendMode::Normal);
    let mut ink = Layer::new("Ink Lineart", TRANSPARENT, 100, BlendMode::Normal);

    // ------------------------------------------------------------------------
    // LAYER 0: Paper/BG — subtle warm cream manga paper fiber tone (RLE-friendly)
    // ------------------------------------------------------------------------
    for y in 0..CANVAS_H {
        let row = y * CANVAS_W;
        let grain = ((y.wrapping_mul(13) ^ (y >> 2)) & 3) as i32 - 1;
        let r = (251 + grain).clamp(247, 254) as u8;
        let g = (246 + grain).clamp(242, 250) as u8;
        let b = (236 + grain).clamp(232, 242) as u8;
        let px = RgbaImage::pack(r, g, b, 255);
        paper.pixels[row..row + CANVAS_W].fill(px);
    }

    // ------------------------------------------------------------------------
    // LAYER 1: Rough Sketch — authentic non-photo blue pencil guidelines
    // ------------------------------------------------------------------------
    let blue_soft = RgbaImage::pack(77, 166, 255, 175);
    let blue_mid = SKETCH_BLUE;

    // Top panel perspective rays converging on floating citadel (248, 74)
    for &(tx, ty) in &[(20, 34), (20, 118), (64, 170), (195, 170), (378, 130), (378, 30)] {
        draw_tapered_line(&mut sketch, 248, 74, tx, ty, blue_soft, 1, 1, 1);
    }
    // Horizon & rooftop construction lines
    draw_tapered_line(&mut sketch, 16, 134, 384, 134, blue_soft, 1, 1, 1);
    stroke_ellipse(&mut sketch, 112, 118, 9, 10, blue_mid, 1);
    draw_quad_bezier(&mut sketch, 118, 126, 165, 114, 210, 128, blue_mid, 1, 2, 1, 12);

    // Bottom-left portrait construction oval & facial crosshairs
    stroke_ellipse(&mut sketch, 116, 244, 38, 46, blue_mid, 1);
    draw_tapered_line(&mut sketch, 72, 242, 162, 242, blue_soft, 1, 1, 1);
    draw_tapered_line(&mut sketch, 116, 194, 116, 298, blue_soft, 1, 1, 1);
    draw_quad_bezier(&mut sketch, 72, 212, 114, 192, 162, 218, blue_soft, 1, 1, 1, 10);

    // Bottom-right dynamic slash construction cross & arc
    draw_tapered_line(&mut sketch, 232, 302, 380, 194, blue_soft, 1, 1, 1);
    stroke_ellipse(&mut sketch, 306, 246, 44, 44, blue_soft, 1);

    // ------------------------------------------------------------------------
    // LAYER 2: Color & Tone — anime sky wash, character colors, halftone tone
    // ------------------------------------------------------------------------

    // === PANEL 1 (TOP): Skyward City Skyline & Hero Rooftop ===
    fill_sky_gradient(&mut color, 14, 14, 372, 162);

    // Glowing sun disc & warm bloom
    fill_circle_soft(&mut color, 250, 74, 42, RgbaImage::pack(254, 240, 180, 120), true);
    fill_circle_soft(&mut color, 250, 74, 18, RgbaImage::pack(255, 251, 235, 245), false);

    // Floating sky citadel wash in violet-cerulean
    fill_rect_alpha(&mut color, 238, 36, 24, 40, RgbaImage::pack(124, 98, 196, 185));
    fill_rect_alpha(&mut color, 224, 54, 52, 20, RgbaImage::pack(99, 102, 185, 195));
    fill_ellipse_alpha(&mut color, 250, 76, 42, 8, RgbaImage::pack(79, 70, 165, 185));

    // Stylized anime clouds with crisp cream tops & halftone blue undersides
    for &(cx, cy, rx, ry) in &[
        (68, 56, 36, 14),
        (102, 62, 28, 11),
        (178, 44, 30, 10),
        (332, 92, 42, 14),
    ] {
        fill_ellipse_alpha(&mut color, cx, cy, rx, ry, RgbaImage::pack(255, 250, 242, 230));
        fill_ellipse_alpha(&mut color, cx + 2, cy + 5, rx - 4, (ry - 3).max(4), RgbaImage::pack(147, 197, 253, 120));
    }

    // Distant city silhouette blocks (cool indigo-slate wash)
    let far_bldgs: &[(i32, i32, i32, i32)] = &[
        (16, 106, 26, 68),
        (46, 94, 22, 80),
        (158, 102, 24, 72),
        (186, 86, 28, 88),
        (218, 110, 24, 64),
        (282, 98, 30, 76),
        (316, 82, 28, 92),
        (348, 104, 36, 70),
    ];
    for &(bx, by, bw, bh) in far_bldgs {
        fill_rect_alpha(&mut color, bx, by, bw, bh, RgbaImage::pack(54, 68, 112, 215));
        // Halftone screentone atmospheric shading on buildings
        fill_screentone_rect(
            &mut color,
            bx + 2,
            by + 2,
            bw - 4,
            bh / 2,
            RgbaImage::pack(30, 41, 82, 130),
            ScreentonePattern::Dot40,
        );
        // Warm glowing apartment windows
        let mut wy = by + 8;
        while wy < by + bh - 12 {
            let mut wx = bx + 5;
            while wx < bx + bw - 7 {
                if ((wx + wy) % 3) != 0 {
                    fill_rect_alpha(&mut color, wx, wy, 4, 5, RgbaImage::pack(253, 224, 130, 220));
                }
                wx += 8;
            }
            wy += 11;
        }
    }

    // Foreground rooftop ledge (left side)
    fill_rect_alpha(&mut color, 14, 152, 142, 24, RgbaImage::pack(38, 43, 62, 245));
    fill_screentone_rect(&mut color, 14, 156, 142, 20, RgbaImage::pack(20, 21, 28, 175), ScreentonePattern::Dot65);

    // Rooftop hero silhouette & streaming crimson scarf
    fill_ellipse_alpha(&mut color, 112, 118, 8, 9, RgbaImage::pack(30, 34, 48, 250));
    fill_rect_alpha(&mut color, 103, 127, 18, 28, RgbaImage::pack(34, 40, 62, 250));
    // Vibrant crimson wind-swept scarf
    draw_quad_bezier(&mut color, 114, 128, 148, 116, 188, 126, RgbaImage::pack(220, 38, 38, 245), 6, 8, 2, 16);
    draw_quad_bezier(&mut color, 116, 131, 144, 126, 172, 138, RgbaImage::pack(185, 28, 28, 235), 4, 6, 1, 14);

    // Speech bubble fill (crisp white inside Panel 1 top-right)
    fill_ellipse_alpha(&mut color, 326, 44, 44, 20, RgbaImage::pack(255, 253, 248, 252));

    // === PANEL 2 (BOTTOM-LEFT): Hero Anime Close-Up Portrait ===
    // Soft cerulean-violet dramatic aura + diagonal manga screentone background
    fill_rect_alpha(&mut color, 14, 188, 200, 118, RgbaImage::pack(236, 244, 255, 220));
    fill_screentone_rect(
        &mut color,
        14,
        188,
        200,
        118,
        RgbaImage::pack(59, 130, 246, 105),
        ScreentonePattern::DiagLines,
    );
    fill_screentone_rect(
        &mut color,
        14,
        262,
        200,
        44,
        RgbaImage::pack(30, 41, 82, 95),
        ScreentonePattern::Dot40,
    );

    // Flowing dark indigo hair volume behind & around face
    fill_ellipse_alpha(&mut color, 116, 232, 46, 38, RgbaImage::pack(30, 38, 68, 245));
    // Warm neck & chin shadow
    fill_rect_alpha(&mut color, 104, 272, 24, 28, RgbaImage::pack(235, 184, 156, 255));
    // Anime face skin wash
    fill_ellipse_alpha(&mut color, 116, 246, 31, 34, RgbaImage::pack(252, 218, 194, 255));
    // Soft cheek blush & shadow under bangs
    fill_circle_soft(&mut color, 96, 256, 10, RgbaImage::pack(244, 140, 148, 90), true);
    fill_circle_soft(&mut color, 136, 256, 10, RgbaImage::pack(244, 140, 148, 90), true);
    fill_rect_alpha(&mut color, 90, 222, 52, 12, RgbaImage::pack(226, 174, 150, 120));
    // Expressive cobalt-cerulean anime eyes (left & right)
    for &ex in &[101, 131] {
        fill_ellipse_alpha(&mut color, ex, 246, 8, 6, RgbaImage::pack(255, 255, 255, 255));
        fill_ellipse_alpha(&mut color, ex, 246, 5, 5, RgbaImage::pack(37, 99, 235, 255));
        fill_ellipse_alpha(&mut color, ex, 248, 3, 2, RgbaImage::pack(56, 189, 248, 255));
        fill_circle_soft(&mut color, ex - 2, 244, 2, RgbaImage::pack(255, 255, 255, 255), false);
    }
    // Hair rim-light shine band
    draw_quad_bezier(&mut color, 82, 216, 116, 206, 148, 216, RgbaImage::pack(96, 165, 250, 195), 3, 5, 2, 12);
    // Bold crimson manga collar / scarf across shoulders
    fill_ellipse_alpha(&mut color, 116, 298, 52, 18, RgbaImage::pack(220, 38, 38, 250));
    fill_screentone_rect(&mut color, 74, 292, 84, 14, RgbaImage::pack(127, 29, 29, 140), ScreentonePattern::Dot40);

    // === PANEL 3 (BOTTOM-RIGHT): Kinetic Action Slash & Halftone Burst ===
    fill_rect_alpha(&mut color, 228, 188, 158, 118, RgbaImage::pack(254, 247, 234, 230));
    // Radial comic halftone shading around corners of panel 3
    for y in 188..306 {
        for x in 228..386 {
            let dx = x - 308;
            let dy = y - 246;
            let dist = isqrt_u32((dx * dx + dy * dy) as u32) as i32;
            if dist > 42 && ScreentonePattern::Dot65.hit(x, y) {
                blend_over_at(&mut color, x, y, 30, 41, 78, 130);
            } else if dist > 26 && ScreentonePattern::Dot40.hit(x, y) {
                blend_over_at(&mut color, x, y, 245, 158, 11, 110);
            }
        }
    }
    // Glowing cyan + amber kinetic energy slash arc
    draw_quad_bezier(&mut color, 236, 294, 300, 214, 378, 200, RgbaImage::pack(14, 165, 233, 210), 4, 16, 3, 18);
    draw_quad_bezier(&mut color, 242, 296, 304, 224, 376, 208, RgbaImage::pack(251, 191, 36, 235), 2, 9, 2, 18);
    fill_circle_soft(&mut color, 314, 236, 16, RgbaImage::pack(255, 255, 255, 210), true);

    // ------------------------------------------------------------------------
    // LAYER 3: Ink Lineart — razor-sharp tapered G-Pen sumi black ink
    // ------------------------------------------------------------------------

    // === PANEL 1 INK ===
    // Sky citadel crisp architectural spires & ring
    draw_tapered_line(&mut ink, 250, 22, 250, 74, INK_BLACK, 1, 2, 2);
    draw_tapered_line(&mut ink, 238, 36, 262, 36, INK_BLACK, 2, 2, 2);
    draw_tapered_line(&mut ink, 238, 36, 238, 74, INK_BLACK, 2, 2, 2);
    draw_tapered_line(&mut ink, 262, 36, 262, 74, INK_BLACK, 2, 2, 2);
    stroke_ellipse(&mut ink, 250, 76, 44, 8, INK_BLACK, 1);

    // Skyline building crisp ink outlines + antenna spires
    for &(bx, by, bw, bh) in far_bldgs {
        draw_tapered_line(&mut ink, bx, by, bx + bw, by, INK_BLACK, 2, 2, 2);
        draw_tapered_line(&mut ink, bx, by, bx, by + bh, INK_BLACK, 2, 2, 2);
        draw_tapered_line(&mut ink, bx + bw, by, bx + bw, by + bh, INK_BLACK, 2, 2, 2);
    }
    draw_tapered_line(&mut ink, 198, 70, 198, 86, INK_BLACK, 1, 2, 2);
    draw_tapered_line(&mut ink, 330, 68, 330, 82, INK_BLACK, 1, 2, 2);

    // Rooftop parapet wall & hero ink linework
    draw_tapered_line(&mut ink, 14, 152, 156, 152, INK_BLACK, 3, 3, 2);
    draw_tapered_line(&mut ink, 156, 152, 156, 174, INK_BLACK, 3, 3, 2);
    // Hero hair spikes, cape contour, & scarf ink outlines
    draw_quad_bezier(&mut ink, 102, 114, 112, 104, 122, 114, INK_BLACK, 2, 3, 1, 10);
    draw_quad_bezier(&mut ink, 114, 125, 148, 112, 190, 124, INK_BLACK, 2, 3, 1, 14);
    draw_quad_bezier(&mut ink, 115, 134, 146, 124, 186, 132, INK_BLACK, 2, 2, 1, 14);
    // Wind speed streaks across sky
    draw_tapered_line(&mut ink, 24, 30, 96, 26, INK_BLACK, 1, 2, 1);
    draw_tapered_line(&mut ink, 140, 34, 198, 30, INK_BLACK, 1, 1, 1);

    // Speech bubble crisp outline + pointer tail + bold "CH.01" graphic bars inside
    stroke_ellipse(&mut ink, 326, 44, 44, 20, INK_BLACK, 2);
    draw_tapered_line(&mut ink, 290, 58, 276, 68, INK_BLACK, 2, 2, 1);
    draw_tapered_line(&mut ink, 298, 62, 276, 68, INK_BLACK, 2, 2, 1);
    // Crisp minimalist hand-inked "GO!" mark inside speech bubble
    draw_quad_bezier(&mut ink, 312, 37, 302, 44, 312, 51, INK_BLACK, 2, 3, 2, 8);
    draw_tapered_line(&mut ink, 308, 45, 315, 45, INK_BLACK, 2, 2, 2);
    stroke_ellipse(&mut ink, 327, 44, 6, 7, INK_BLACK, 2);
    draw_tapered_line(&mut ink, 342, 36, 342, 47, INK_BLACK, 3, 3, 2);
    fill_circle_soft(&mut ink, 342, 51, 2, INK_BLACK, false);

    // === PANEL 2 INK: Expressive Manga Character Portrait ===
    // Sharp jawline & chin V-curve
    draw_quad_bezier(&mut ink, 85, 242, 92, 274, 116, 282, INK_BLACK, 2, 3, 2, 14);
    draw_quad_bezier(&mut ink, 147, 242, 140, 274, 116, 282, INK_BLACK, 2, 3, 2, 14);
    // Sweeping anime hair bangs (tapered G-Pen ink locks!)
    draw_quad_bezier(&mut ink, 74, 240, 80, 198, 118, 196, INK_BLACK, 2, 4, 2, 14);
    draw_quad_bezier(&mut ink, 118, 196, 152, 198, 160, 244, INK_BLACK, 2, 4, 2, 14);
    draw_quad_bezier(&mut ink, 92, 212, 94, 232, 86, 244, INK_BLACK, 2, 3, 1, 10);
    draw_quad_bezier(&mut ink, 108, 208, 112, 228, 104, 238, INK_BLACK, 2, 3, 1, 10);
    draw_quad_bezier(&mut ink, 124, 208, 128, 230, 134, 240, INK_BLACK, 2, 3, 1, 10);
    draw_quad_bezier(&mut ink, 140, 214, 144, 232, 150, 246, INK_BLACK, 2, 3, 1, 10);
    // Fierce eyebrows & bold upper eye lashes
    draw_tapered_line(&mut ink, 91, 236, 109, 239, INK_BLACK, 2, 3, 2);
    draw_tapered_line(&mut ink, 141, 236, 123, 239, INK_BLACK, 2, 3, 2);
    draw_quad_bezier(&mut ink, 92, 243, 101, 239, 110, 244, INK_BLACK, 2, 4, 2, 8);
    draw_quad_bezier(&mut ink, 122, 244, 131, 239, 140, 243, INK_BLACK, 2, 4, 2, 8);
    // Crisp dark pupils
    fill_circle_soft(&mut ink, 101, 246, 2, INK_BLACK, false);
    fill_circle_soft(&mut ink, 131, 246, 2, INK_BLACK, false);
    // Nose flick & confident smirk
    draw_tapered_line(&mut ink, 116, 254, 114, 260, INK_BLACK, 1, 2, 1);
    draw_quad_bezier(&mut ink, 108, 268, 116, 271, 126, 267, INK_BLACK, 1, 2, 1, 8);
    // Scarf fold contours & neck hatching
    draw_quad_bezier(&mut ink, 70, 294, 116, 280, 164, 296, INK_BLACK, 2, 4, 2, 14);
    draw_quad_bezier(&mut ink, 84, 302, 116, 292, 150, 302, INK_BLACK, 2, 3, 2, 12);

    // === PANEL 3 INK: Dynamic Action Slash & Speed Lines ===
    // Converging kinetic manga speed lines around panel perimeter
    let burst_pts: &[(i32, i32, i32, i32)] = &[
        (232, 192, 286, 224),
        (264, 190, 296, 222),
        (312, 190, 312, 218),
        (356, 190, 326, 222),
        (382, 214, 336, 232),
        (382, 258, 338, 248),
        (378, 300, 330, 262),
        (324, 302, 316, 268),
        (274, 302, 298, 266),
        (232, 264, 282, 250),
    ];
    for &(x0, y0, x1, y1) in burst_pts {
        draw_tapered_line(&mut ink, x0, y0, x1, y1, INK_BLACK, 3, 2, 1);
    }
    // Sharp tapered katana / energy slash curves
    draw_quad_bezier(&mut ink, 234, 294, 296, 208, 380, 196, INK_BLACK, 2, 5, 1, 18);
    draw_quad_bezier(&mut ink, 246, 300, 308, 232, 378, 214, INK_BLACK, 1, 4, 1, 18);
    // Bold impact star burst at clash center
    for &(ax, ay) in &[(314, 212), (336, 236), (314, 260), (292, 236)] {
        draw_tapered_line(&mut ink, 314, 236, ax, ay, INK_BLACK, 3, 2, 1);
    }

    [paper, sketch, color, ink]
}
