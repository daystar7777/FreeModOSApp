//! ScreenCraft — Pure-integer Screen Studio Presentation Compositor.
//!
//! Renders 6 studio gradient wallpapers, soft multi-pass drop shadow, rounded dark app
//! mockup card with optional FreeModOS/macOS window title chrome, animated cursor arrow
//! with glowing click-ripple halo, smooth integer-eased bilinear camera zoom crop, and
//! floating frosted-glass Keystroke HUD pill.
//!
//! 100% pure integer (`#![deny(clippy::float_arithmetic)]`), heap-allocated buffers only.

use studio_io::RgbaImage;

use crate::model::{
    effective_zoom_pct, DemoFrame, PresentationStyle, Wallpaper, OUT_H, OUT_W,
};

/// Integer crop rectangle inside `OUT_W x OUT_H` produced by camera zoom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoomCrop {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub zoom_pct: u16,
}

#[inline]
pub fn blend_over(dst: u32, r: u8, g: u8, b: u8, a: u8) -> u32 {
    if a == 0 {
        return dst;
    }
    if a == 255 {
        return RgbaImage::pack(r, g, b, 255);
    }
    let (dr, dg, db, da) = RgbaImage::unpack(dst);
    let sa = a as u32;
    let inv = 255 - sa;
    let nr = ((r as u32 * sa + dr as u32 * inv + 127) / 255) as u8;
    let ng = ((g as u32 * sa + dg as u32 * inv + 127) / 255) as u8;
    let nb = ((b as u32 * sa + db as u32 * inv + 127) / 255) as u8;
    let na = (sa + ((da as u32 * inv + 127) / 255)).min(255) as u8;
    RgbaImage::pack(nr, ng, nb, na)
}

#[inline]
fn lerp_u8(a: u8, b: u8, t_num: i32, t_den: i32) -> u8 {
    if t_den <= 0 {
        return a;
    }
    let t = t_num.clamp(0, t_den);
    let v = a as i32 + ((b as i32 - a as i32) * t + t_den / 2) / t_den;
    v.clamp(0, 255) as u8
}

#[inline]
fn add_glow(base: u8, glow_r: i32, weight_255: i32) -> u8 {
    let add = (glow_r * weight_255) / 255;
    (base as i32 + add).clamp(0, 255) as u8
}

/// Evaluate wallpaper pixel at `(x, y)` in `w x h` using pure integer radial/linear gradients.
pub fn sample_wallpaper(wp: Wallpaper, x: i32, y: i32, w: i32, h: i32) -> u32 {
    let wm = (w - 1).max(1);
    let hm = (h - 1).max(1);
    match wp {
        Wallpaper::None => 0x0000_0000,
        Wallpaper::MidnightMesh => {
            // Deep obsidian-navy base with indigo & electric cyan studio mesh glows
            let mut r = lerp_u8(11, 20, x + y, wm + hm);
            let mut g = lerp_u8(16, 26, x + y, wm + hm);
            let mut b = lerp_u8(38, 66, x + y, wm + hm);

            // Top-left indigo bloom
            let dx1 = x - (w / 5);
            let dy1 = y - (h / 5);
            let d1 = dx1 * dx1 + dy1 * dy1;
            let rad1 = (w * w) / 5;
            if d1 < rad1 {
                let fall = ((rad1 - d1) * 190) / rad1;
                r = add_glow(r, 99, fall);
                g = add_glow(g, 76, fall);
                b = add_glow(b, 224, fall);
            }

            // Bottom-right cyan/sky bloom
            let dx2 = x - (w * 4 / 5);
            let dy2 = y - (h * 4 / 5);
            let d2 = dx2 * dx2 + dy2 * dy2;
            let rad2 = (w * w) / 4;
            if d2 < rad2 {
                let fall = ((rad2 - d2) * 185) / rad2;
                r = add_glow(r, 18, fall);
                g = add_glow(g, 152, fall);
                b = add_glow(b, 228, fall);
            }

            // Subtle top-right violet accent glow
            let dx3 = x - (w * 4 / 5);
            let dy3 = y - (h / 6);
            let d3 = dx3 * dx3 + dy3 * dy3;
            let rad3 = (w * w) / 7;
            if d3 < rad3 {
                let fall = ((rad3 - d3) * 125) / rad3;
                r = add_glow(r, 148, fall);
                g = add_glow(g, 60, fall);
                b = add_glow(b, 210, fall);
            }
            RgbaImage::pack(r, g, b, 255)
        }
        Wallpaper::SunsetCoral => {
            let mut r = lerp_u8(244, 88, y, hm);
            let mut g = lerp_u8(114, 28, y, hm);
            let mut b = lerp_u8(130, 135, y, hm);
            // Warm peach/amber bloom top-right
            let dx = x - (w * 3 / 4);
            let dy = y - (h / 4);
            let d = dx * dx + dy * dy;
            let rad = (w * w) / 3;
            if d < rad {
                let fall = ((rad - d) * 165) / rad;
                r = add_glow(r, 140, fall);
                g = add_glow(g, 125, fall);
                b = add_glow(b, 20, fall);
            }
            RgbaImage::pack(r, g, b, 255)
        }
        Wallpaper::EmeraldGlass => {
            let mut r = lerp_u8(6, 15, x + y, wm + hm);
            let mut g = lerp_u8(78, 135, x, wm);
            let mut b = lerp_u8(68, 168, x + y, wm + hm);
            let dx = x - (w / 3);
            let dy = y - (h / 4);
            let d = dx * dx + dy * dy;
            let rad = (w * w) / 4;
            if d < rad {
                let fall = ((rad - d) * 145) / rad;
                r = add_glow(r, 24, fall);
                g = add_glow(g, 156, fall);
                b = add_glow(b, 118, fall);
            }
            RgbaImage::pack(r, g, b, 255)
        }
        Wallpaper::SlateMinimal => {
            let mut r = lerp_u8(42, 16, y, hm);
            let mut g = lerp_u8(54, 24, y, hm);
            let mut b = lerp_u8(74, 38, y, hm);
            // Subtle center studio spotlight
            let dx = x - w / 2;
            let dy = y - h / 3;
            let d = dx * dx + dy * dy;
            let rad = (w * w) / 3;
            if d < rad {
                let fall = ((rad - d) * 52) / rad;
                r = add_glow(r, 95, fall);
                g = add_glow(g, 115, fall);
                b = add_glow(b, 148, fall);
            }
            RgbaImage::pack(r, g, b, 255)
        }
        Wallpaper::CyberIndigo => {
            let mut r = lerp_u8(49, 18, x, wm);
            let mut g = lerp_u8(46, 118, x + y, wm + hm);
            let mut b = lerp_u8(142, 224, x + y, wm + hm);
            let dx = x - (w / 4);
            let dy = y - (h * 3 / 4);
            let d = dx * dx + dy * dy;
            let rad = (w * w) / 4;
            if d < rad {
                let fall = ((rad - d) * 165) / rad;
                r = add_glow(r, 128, fall);
                g = add_glow(g, 52, fall);
                b = add_glow(b, 210, fall);
            }
            RgbaImage::pack(r, g, b, 255)
        }
    }
}

/// Pure-integer rounded-rectangle signed distance helper:
/// returns `true` if `(px, py)` lies inside rounded rect `[x0..x1, y0..y1]` of radius `r`.
#[inline]
fn point_in_rounded_rect(px: i32, py: i32, x0: i32, y0: i32, x1: i32, y1: i32, r: i32) -> bool {
    if px < x0 || px >= x1 || py < y0 || py >= y1 {
        return false;
    }
    let rr = r.min((x1 - x0) / 2).min((y1 - y0) / 2).max(0);
    if rr == 0 {
        return true;
    }
    let cx = if px < x0 + rr {
        x0 + rr
    } else if px >= x1 - rr {
        x1 - rr - 1
    } else {
        return true;
    };
    let cy = if py < y0 + rr {
        y0 + rr
    } else if py >= y1 - rr {
        y1 - rr - 1
    } else {
        return true;
    };
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy <= rr * rr
}

/// Compute 4x supersampled coverage (0..=255) for anti-aliased rounded rectangle corners.
#[inline]
fn rounded_rect_coverage(px: i32, py: i32, x0: i32, y0: i32, x1: i32, y1: i32, r: i32) -> u8 {
    if px < x0 || px >= x1 || py < y0 || py >= y1 {
        return 0;
    }
    let rr = r.min((x1 - x0) / 2).min((y1 - y0) / 2).max(0);
    if rr == 0 {
        return 255;
    }
    // Fast interior check away from corners
    if (px >= x0 + rr && px < x1 - rr) || (py >= y0 + rr && py < y1 - rr) {
        return 255;
    }
    // 2x2 subpixel supersampling in doubled integer coordinates
    let sx0 = x0 * 2;
    let sy0 = y0 * 2;
    let sx1 = x1 * 2;
    let sy1 = y1 * 2;
    let sr = rr * 2;
    let mut hits = 0u32;
    for oy in 0..2 {
        for ox in 0..2 {
            if point_in_rounded_rect(px * 2 + ox, py * 2 + oy, sx0, sy0, sx1, sy1, sr) {
                hits += 1;
            }
        }
    }
    ((hits * 255) / 4) as u8
}

/// Compute integer squared distance from point `(px, py)` outside rounded rect `[x0..x1, y0..y1]`.
#[inline]
fn dist_sq_outside_rounded_rect(px: i32, py: i32, x0: i32, y0: i32, x1: i32, y1: i32, r: i32) -> i32 {
    let rr = r.min((x1 - x0) / 2).min((y1 - y0) / 2).max(0);
    let ix0 = x0 + rr;
    let iy0 = y0 + rr;
    let ix1 = (x1 - 1 - rr).max(ix0);
    let iy1 = (y1 - 1 - rr).max(iy0);

    let cx = px.clamp(ix0, ix1);
    let cy = py.clamp(iy0, iy1);
    let dx = px - cx;
    let dy = py - cy;
    let d2 = dx * dx + dy * dy;
    let r2 = rr * rr;
    if d2 <= r2 {
        return 0;
    }
    // Approximate excess distance squared cleanly without floats:
    // dist = isqrt(d2) - rr
    let dist = isqrt_i32(d2) - rr;
    if dist <= 0 {
        0
    } else {
        dist * dist
    }
}

/// Pure-integer square root (exact floor).
#[inline]
pub fn isqrt_i32(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    let mut x = n as u32;
    let mut r = 0u32;
    let mut bit = 1u32 << 30;
    while bit > x {
        bit >>= 2;
    }
    while bit != 0 {
        if x >= r + bit {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    r as i32
}

/// Compute the camera zoom crop rectangle inside `OUT_W x OUT_H` for a focus point & zoom %.
pub fn compute_zoom_crop(focus_x: i32, focus_y: i32, zoom_pct: u16) -> ZoomCrop {
    let z = zoom_pct.clamp(100, 220) as i32;
    let ow = OUT_W as i32;
    let oh = OUT_H as i32;
    if z <= 100 {
        return ZoomCrop {
            x: 0,
            y: 0,
            w: ow,
            h: oh,
            zoom_pct: 100,
        };
    }
    let cw = ((ow * 100) / z).clamp(64, ow);
    let ch = ((oh * 100) / z).clamp(40, oh);
    let fx = focus_x.clamp(0, ow - 1);
    let fy = focus_y.clamp(0, oh - 1);
    let cx = (fx - cw / 2).clamp(0, ow - cw);
    let cy = (fy - ch / 2).clamp(0, oh - ch);
    ZoomCrop {
        x: cx,
        y: cy,
        w: cw,
        h: ch,
        zoom_pct: z as u16,
    }
}

/// Bilinearly sample an `RgbaImage` at 8-bit fixed-point coordinates `(fx_256, fy_256)`.
#[inline]
fn sample_bilinear_256(src: &RgbaImage, fx_256: i32, fy_256: i32) -> u32 {
    let max_x = (src.width as i32 - 1).max(0);
    let max_y = (src.height as i32 - 1).max(0);
    let x0 = (fx_256 >> 8).clamp(0, max_x);
    let y0 = (fy_256 >> 8).clamp(0, max_y);
    let x1 = (x0 + 1).min(max_x);
    let y1 = (y0 + 1).min(max_y);
    let tx = (fx_256 & 0xFF) as u32;
    let ty = (fy_256 & 0xFF) as u32;
    let itx = 256 - tx;
    let ity = 256 - ty;

    let w00 = itx * ity;
    let w10 = tx * ity;
    let w01 = itx * ty;
    let w11 = tx * ty;

    let p00 = RgbaImage::unpack(src.get(x0 as u32, y0 as u32));
    let p10 = RgbaImage::unpack(src.get(x1 as u32, y0 as u32));
    let p01 = RgbaImage::unpack(src.get(x0 as u32, y1 as u32));
    let p11 = RgbaImage::unpack(src.get(x1 as u32, y1 as u32));

    let r = ((p00.0 as u32 * w00 + p10.0 as u32 * w10 + p01.0 as u32 * w01 + p11.0 as u32 * w11 + 32768) >> 16) as u8;
    let g = ((p00.1 as u32 * w00 + p10.1 as u32 * w10 + p01.1 as u32 * w01 + p11.1 as u32 * w11 + 32768) >> 16) as u8;
    let b = ((p00.2 as u32 * w00 + p10.2 as u32 * w10 + p01.2 as u32 * w01 + p11.2 as u32 * w11 + 32768) >> 16) as u8;
    let a = ((p00.3 as u32 * w00 + p10.3 as u32 * w10 + p01.3 as u32 * w01 + p11.3 as u32 * w11 + 32768) >> 16) as u8;
    RgbaImage::pack(r, g, b, a)
}

/// Resize any `RgbaImage` cleanly using pure-integer bilinear interpolation.
pub fn resize_bilinear(src: &RgbaImage, dst_w: u32, dst_h: u32) -> RgbaImage {
    let mut dst = RgbaImage::new(dst_w.max(1), dst_h.max(1), 0xFF00_0000)
        .unwrap_or_else(|| RgbaImage::new(1, 1, 0xFF00_0000).unwrap());
    let swm = (src.width as i32 - 1).max(0);
    let shm = (src.height as i32 - 1).max(0);
    let dwm = (dst.width as i32 - 1).max(1);
    let dhm = (dst.height as i32 - 1).max(1);

    for y in 0..dst.height {
        let fy = ((y as i32) * shm * 256) / dhm;
        for x in 0..dst.width {
            let fx = ((x as i32) * swm * 256) / dwm;
            dst.set(x, y, sample_bilinear_256(src, fx, fy));
        }
    }
    dst
}

/// Draw a glowing Screen Studio click-ripple halo around `(cx, cy)`.
fn draw_click_ripple(img: &mut RgbaImage, cx: i32, cy: i32) {
    let w = img.width as i32;
    let h = img.height as i32;
    let max_r = 22i32;
    let y0 = (cy - max_r).max(0);
    let y1 = (cy + max_r).min(h - 1);
    let x0 = (cx - max_r).max(0);
    let x1 = (cx + max_r).min(w - 1);

    for y in y0..=y1 {
        let dy = y - cy;
        for x in x0..=x1 {
            let dx = x - cx;
            let d = isqrt_i32(dx * dx + dy * dy);
            if d > max_r {
                continue;
            }
            let cur = img.get(x as u32, y as u32);
            // Outer atmospheric indigo-cyan halo (r = 12..=21)
            let mut px = cur;
            if (13..=21).contains(&d) {
                let dist_ring = (d - 17).abs();
                let a = (110 - dist_ring * 24).max(0) as u8;
                px = blend_over(px, 129, 140, 248, a);
            }
            // Crisp bright cyan primary ripple ring (r = 9..=13)
            if (9..=13).contains(&d) {
                let dist_ring = (d - 11).abs();
                let a = (220 - dist_ring * 65).max(0) as u8;
                px = blend_over(px, 56, 189, 248, a);
            }
            // Inner soft luminous pulse (r <= 8)
            if d <= 8 {
                let a = (125 - d * 12).max(16) as u8;
                px = blend_over(px, 186, 230, 253, a);
            }
            img.set(x as u32, y as u32, px);
        }
    }
}

/// Draw a crisp Screen Studio vector-style pointer cursor arrow with soft drop shadow
/// whose tip hotspot is at `(cx, cy)`.
fn draw_cursor_arrow(img: &mut RgbaImage, cx: i32, cy: i32) {
    // 14x20 hand-crafted crisp arrow mask:
    // 0 = transparent, 1 = dark outline, 2 = pure white fill
    const MASK: [&[u8; 14]; 20] = [
        b"10000000000000",
        b"11000000000000",
        b"12100000000000",
        b"12210000000000",
        b"12221000000000",
        b"12222100000000",
        b"12222210000000",
        b"12222221000000",
        b"12222222100000",
        b"12222222210000",
        b"12222222221000",
        b"12222222222100",
        b"12222221111110",
        b"12221221000000",
        b"12210122100000",
        b"12100122100000",
        b"11000012210000",
        b"00000012210000",
        b"00000001210000",
        b"00000001100000",
    ];
    let w = img.width as i32;
    let h = img.height as i32;

    // Pass 1: soft offset shadow (+2, +2)
    for (row, line) in MASK.iter().enumerate() {
        for (col, &cell) in line.iter().enumerate() {
            if cell == b'0' {
                continue;
            }
            let sx = cx + col as i32 + 2;
            let sy = cy + row as i32 + 2;
            if sx >= 0 && sx < w && sy >= 0 && sy < h {
                let cur = img.get(sx as u32, sy as u32);
                img.set(sx as u32, sy as u32, blend_over(cur, 4, 8, 20, 128));
            }
        }
    }

    // Pass 2: crisp obsidian outline + pure white pointer body
    for (row, line) in MASK.iter().enumerate() {
        for (col, &cell) in line.iter().enumerate() {
            let px = cx + col as i32;
            let py = cy + row as i32;
            if px < 0 || px >= w || py < 0 || py >= h {
                continue;
            }
            match cell {
                b'1' => img.set(px as u32, py as u32, RgbaImage::pack(15, 23, 42, 255)),
                b'2' => img.set(px as u32, py as u32, RgbaImage::pack(255, 255, 255, 255)),
                _ => {}
            }
        }
    }
}

/// Compact 5x7 ASCII bitmap glyphs for rendering crisp HUD pills & mockup text directly
/// into `RgbaImage` (pure integer, identical across host tests, GIF89a, PNG, and bare-metal).
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        ':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        ']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '>' => [0b10000, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b10000],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        _ => [0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100],
    }
}

/// Draw crisp bitmap text directly into an `RgbaImage`.
pub fn draw_bitmap_text(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    text: &str,
    scale: i32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
) {
    let sc = scale.max(1);
    let adv = 6 * sc;
    let w = img.width as i32;
    let h = img.height as i32;
    let mut cx = x;
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    for sy in 0..sc {
                        for sx in 0..sc {
                            let px = cx + rx * sc + sx;
                            let py = y + (ry as i32) * sc + sy;
                            if px >= 0 && px < w && py >= 0 && py < h {
                                let cur = img.get(px as u32, py as u32);
                                img.set(px as u32, py as u32, blend_over(cur, r, g, b, a));
                            }
                        }
                    }
                }
            }
        }
        cx += adv;
    }
}

/// Draw a floating frosted-glass Keystroke HUD pill (e.g. `Ctrl+S`) at bottom-center.
fn draw_keystroke_hud(img: &mut RgbaImage, label: &str) {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return;
    }
    let w = img.width as i32;
    let h = img.height as i32;

    // Limit visible HUD characters cleanly so it never overflows the 384px output frame
    let max_chars = 22usize;
    let mut display = alloc::string::String::new();
    let count = trimmed.chars().count();
    if count > max_chars {
        for ch in trimmed.chars().take(max_chars - 3) {
            display.push(ch);
        }
        display.push_str("...");
    } else {
        display.push_str(trimmed);
    }

    let text_w = (display.chars().count() as i32) * 12 - 2;
    let icon_w = 18;
    let pad_x = 14;
    let pill_w = (text_w + icon_w + pad_x * 2).clamp(72, w - 24);
    let pill_h = 28;
    let x0 = (w - pill_w) / 2;
    let y0 = h - pill_h - 10;
    let x1 = x0 + pill_w;
    let y1 = y0 + pill_h;
    let rad = 9;

    // Drop shadow behind pill
    for y in (y0 - 4).max(0)..(y1 + 8).min(h) {
        for x in (x0 - 6).max(0)..(x1 + 6).min(w) {
            let d2 = dist_sq_outside_rounded_rect(x, y - 3, x0, y0, x1, y1, rad);
            if d2 <= 36 {
                let d = isqrt_i32(d2);
                let sa = ((6 - d) * 22).clamp(0, 120) as u8;
                let cur = img.get(x as u32, y as u32);
                img.set(x as u32, y as u32, blend_over(cur, 2, 6, 18, sa));
            }
        }
    }

    // Frosted obsidian glass pill body + luminous indigo/cyan top rim
    for y in y0.max(0)..y1.min(h) {
        for x in x0.max(0)..x1.min(w) {
            let cov = rounded_rect_coverage(x, y, x0, y0, x1, y1, rad);
            if cov == 0 {
                continue;
            }
            let inner = rounded_rect_coverage(x, y, x0 + 1, y0 + 1, x1 - 1, y1 - 1, (rad - 1).max(0));
            let cur = img.get(x as u32, y as u32);
            let px = if inner < cov {
                // Luminous glass border
                let br = lerp_u8(129, 56, x - x0, (pill_w - 1).max(1));
                let bg = lerp_u8(140, 189, x - x0, (pill_w - 1).max(1));
                let bb = 248u8;
                let a = ((cov as u32 * 235) / 255) as u8;
                blend_over(cur, br, bg, bb, a)
            } else {
                // Deep translucent glass fill
                let top_hi = if y < y0 + 3 { 14 } else { 0 };
                let a = ((cov as u32 * 226) / 255) as u8;
                blend_over(cur, 15 + top_hi, 23 + top_hi, 42 + top_hi, a)
            };
            img.set(x as u32, y as u32, px);
        }
    }

    // Tiny glowing keycap icon on left side of pill
    let kx = x0 + 10;
    let ky = y0 + 7;
    for dy in 0..14 {
        for dx in 0..14 {
            let border = dx == 0 || dx == 13 || dy == 0 || dy == 13;
            let dot = (dx == 4 || dx == 7 || dx == 10) && (dy == 5 || dy == 9);
            let cur = img.get((kx + dx) as u32, (ky + dy) as u32);
            let px = if border {
                blend_over(cur, 96, 165, 250, 220)
            } else if dot {
                blend_over(cur, 186, 230, 253, 240)
            } else {
                blend_over(cur, 30, 41, 72, 230)
            };
            img.set((kx + dx) as u32, (ky + dy) as u32, px);
        }
    }

    // Crisp 2x-scaled 5x7 text (14px tall) centered vertically
    let tx = x0 + pad_x + icon_w;
    let ty = y0 + (pill_h - 14) / 2;
    draw_bitmap_text(img, tx, ty, &display, 2, 248, 250, 252, 255);
}

/// Composite a single frame with full Screen Studio styling, interpolated zoom, cursor,
/// click-ripple halo, and Keystroke HUD pill into an `OUT_W x OUT_H` `RgbaImage`.
/// Returns `(composited_image, zoom_crop_used)`.
pub fn composite_frame(
    frames: &[DemoFrame],
    idx: usize,
    style: PresentationStyle,
) -> (RgbaImage, ZoomCrop) {
    let mut base = RgbaImage::new(OUT_W, OUT_H, 0x0000_0000)
        .unwrap_or_else(|| RgbaImage::new(1, 1, 0xFF00_0000).unwrap());

    if frames.is_empty() {
        return (base, compute_zoom_crop(OUT_W as i32 / 2, OUT_H as i32 / 2, 100));
    }

    let i = idx.min(frames.len() - 1);
    let fr = &frames[i];
    let w = OUT_W as i32;
    let h = OUT_H as i32;

    // 1. Background wallpaper
    for y in 0..h {
        for x in 0..w {
            base.set(x as u32, y as u32, sample_wallpaper(style.wallpaper, x, y, w, h));
        }
    }

    // 2. Compute framed mockup card rect
    let pad = (style.padding as i32).clamp(0, 64);
    let cx0 = pad;
    let cy0 = pad;
    let cx1 = (w - pad).max(cx0 + 48);
    let cy1 = (h - pad).max(cy0 + 36);
    let card_w = cx1 - cx0;
    let card_h = cy1 - cy0;
    let rad = (style.corner_radius as i32).min(card_w / 2).min(card_h / 2);
    let chrome_h = if style.title_chrome { 18 } else { 0 };
    let body_y0 = cy0 + chrome_h;
    let body_h = (cy1 - body_y0).max(16);

    // 3. Soft drop shadow beneath rounded window card
    if style.drop_shadow && pad > 0 {
        let spread = 16i32;
        let sy_off = 6i32;
        let sx0 = (cx0 - spread).max(0);
        let sy0 = (cy0 - spread + sy_off).max(0);
        let sx1 = (cx1 + spread).min(w);
        let sy1 = (cy1 + spread + sy_off).min(h);
        for y in sy0..sy1 {
            for x in sx0..sx1 {
                let d2 = dist_sq_outside_rounded_rect(x, y - sy_off, cx0, cy0, cx1, cy1, rad);
                if d2 <= spread * spread {
                    let d = isqrt_i32(d2);
                    let fall = (spread - d).max(0);
                    let alpha = ((fall * fall * 135) / (spread * spread)).clamp(0, 145) as u8;
                    if alpha > 0 {
                        let cur = base.get(x as u32, y as u32);
                        base.set(x as u32, y as u32, blend_over(cur, 2, 6, 20, alpha));
                    }
                }
            }
        }
    }

    // 4. Rounded card fill: optional title chrome + bilinear-fitted capture image
    let src_wm = (fr.capture.width as i32 - 1).max(0);
    let src_hm = (fr.capture.height as i32 - 1).max(0);
    let dst_wm = (card_w - 1).max(1);
    let dst_hm = (body_h - 1).max(1);

    for y in cy0..cy1 {
        let in_chrome = style.title_chrome && y < body_y0;
        let fy_256 = if !in_chrome {
            ((y - body_y0) * src_hm * 256) / dst_hm
        } else {
            0
        };
        for x in cx0..cx1 {
            let cov = rounded_rect_coverage(x, y, cx0, cy0, cx1, cy1, rad);
            if cov == 0 {
                continue;
            }
            let inner_cov =
                rounded_rect_coverage(x, y, cx0 + 1, cy0 + 1, cx1 - 1, cy1 - 1, (rad - 1).max(0));
            let is_border = inner_cov < cov && pad > 0;

            let (r, g, b) = if is_border {
                // Crisp subtle glass bevel border (brighter along top edge)
                if y < cy0 + card_h / 3 {
                    (148, 163, 198)
                } else {
                    (64, 80, 112)
                }
            } else if in_chrome {
                if y == body_y0 - 1 {
                    (46, 58, 84)
                } else {
                    let t = (y - cy0).clamp(0, chrome_h);
                    (
                        lerp_u8(34, 24, t, chrome_h),
                        lerp_u8(42, 31, t, chrome_h),
                        lerp_u8(62, 48, t, chrome_h),
                    )
                }
            } else {
                let fx_256 = ((x - cx0) * src_wm * 256) / dst_wm;
                let px = sample_bilinear_256(&fr.capture, fx_256, fy_256);
                let (pr, pg, pb, _) = RgbaImage::unpack(px);
                (pr, pg, pb)
            };

            let cur = base.get(x as u32, y as u32);
            let out_px = if cov == 255 {
                RgbaImage::pack(r, g, b, 255)
            } else {
                blend_over(cur, r, g, b, cov)
            };
            base.set(x as u32, y as u32, out_px);
        }
    }

    // 5. Draw traffic-light dots & crisp title inside window chrome if enabled
    if style.title_chrome {
        let dot_y = cy0 + chrome_h / 2;
        let dots = [
            (cx0 + 12, (251u8, 113u8, 133u8)),
            (cx0 + 23, (251u8, 191u8, 36u8)),
            (cx0 + 34, (52u8, 211u8, 153u8)),
        ];
        for (dcx, (dr, dg, db)) in dots {
            for dy in -3..=3 {
                for dx in -3..=3 {
                    let d2 = dx * dx + dy * dy;
                    if d2 <= 9 {
                        let px = dcx + dx;
                        let py = dot_y + dy;
                        if px >= cx0 && px < cx1 && py >= cy0 && py < body_y0 {
                            let a = if d2 <= 5 { 255 } else { 150 };
                            let cur = base.get(px as u32, py as u32);
                            base.set(px as u32, py as u32, blend_over(cur, dr, dg, db, a));
                        }
                    }
                }
            }
        }
        let chrome_title = "FREEMODOS STUDIO";
        let tw = (chrome_title.len() as i32) * 6;
        if card_w > tw + 92 {
            let tx = cx0 + (card_w - tw) / 2;
            let ty = cy0 + (chrome_h - 7) / 2;
            draw_bitmap_text(&mut base, tx, ty, chrome_title, 1, 148, 163, 184, 230);
        }
    }

    // 6. Click-ripple halo & cursor arrow on the unzoomed presentation stage
    let cur_x = fr.cursor_x.clamp(0, w - 1);
    let cur_y = fr.cursor_y.clamp(0, h - 1);
    if fr.click_ripple {
        draw_click_ripple(&mut base, cur_x, cur_y);
    }
    draw_cursor_arrow(&mut base, cur_x, cur_y);

    // 7. Smooth interpolated camera zoom crop & bilinear upscale
    let zoom_pct = effective_zoom_pct(frames, i);
    let crop = compute_zoom_crop(cur_x, cur_y, zoom_pct);

    let mut final_img = if crop.zoom_pct <= 100 {
        base
    } else {
        let mut zoomed = RgbaImage::new(OUT_W, OUT_H, 0xFF00_0000)
            .unwrap_or_else(|| RgbaImage::new(1, 1, 0xFF00_0000).unwrap());
        let cwm = (crop.w - 1).max(1);
        let chm = (crop.h - 1).max(1);
        let owm = (w - 1).max(1);
        let ohm = (h - 1).max(1);
        for y in 0..h {
            let fy_256 = crop.y * 256 + (y * chm * 256) / ohm;
            for x in 0..w {
                let fx_256 = crop.x * 256 + (x * cwm * 256) / owm;
                zoomed.set(x as u32, y as u32, sample_bilinear_256(&base, fx_256, fy_256));
            }
        }
        zoomed
    };

    // 8. Floating frosted-glass Keystroke HUD pill (always crisp post-zoom!)
    draw_keystroke_hud(&mut final_img, &fr.key_hud);

    (final_img, crop)
}
