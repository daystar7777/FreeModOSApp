//! DotStudio Pro — Preloaded 8-frame 32×32 Pixel Knight / Hero Idle+Walk Showcase
//! across 3 layers (`Shadow`, `Character`, `Weapon/FX`). 100% original procedural pixel art.

use alloc::vec::Vec;
use studio_io::RgbaImage;

use crate::model::{
    default_palette, LayerBuf, SpriteFrame, LAYER_CHAR, LAYER_SHADOW, LAYER_WEAPON,
};

struct PxBrush<'a> {
    buf: &'a mut LayerBuf,
    w: u32,
    h: u32,
}

impl<'a> PxBrush<'a> {
    fn new(buf: &'a mut LayerBuf, w: u32, h: u32) -> Self {
        Self { buf, w, h }
    }

    #[inline]
    fn px(&mut self, x: i32, y: i32, col: u32) {
        if x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h {
            self.buf.set(self.w, self.h, x as u32, y as u32, col);
        }
    }

    fn rect(&mut self, x: i32, y: i32, rw: i32, rh: i32, col: u32) {
        for dy in 0..rh {
            for dx in 0..rw {
                self.px(x + dx, y + dy, col);
            }
        }
    }

    fn hline(&mut self, x0: i32, x1: i32, y: i32, col: u32) {
        let (a, b) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        for x in a..=b {
            self.px(x, y, col);
        }
    }

    fn vline(&mut self, x: i32, y0: i32, y1: i32, col: u32) {
        let (a, b) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
        for y in a..=b {
            self.px(x, y, col);
        }
    }

    fn line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, col: u32) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.px(x0, y0, col);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = err * 2;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    fn filled_oval(&mut self, cx: i32, cy: i32, rx: i32, ry: i32, col: u32) {
        if rx <= 0 || ry <= 0 {
            self.px(cx, cy, col);
            return;
        }
        let rx2 = (rx as i64) * (rx as i64);
        let ry2 = (ry as i64) * (ry as i64);
        let rhs = rx2 * ry2;
        for y in (cy - ry)..=(cy + ry) {
            let dy = (y - cy) as i64;
            for x in (cx - rx)..=(cx + rx) {
                let dx = (x - cx) as i64;
                if dx * dx * ry2 + dy * dy * rx2 <= rhs {
                    self.px(x, y, col);
                }
            }
        }
    }
}

/// Build the 8-frame 32×32 Pixel Knight / Hero Idle+Walk Showcase:
/// - Frames 0..=3: Idle breathing, plume wave, cape flutter, blade gleam
/// - Frames 4..=7: 4-phase Walk stride cycle, helmet bob, cape trail, sword swing & sparks
pub fn build_knight_showcase() -> Vec<SpriteFrame> {
    let pal = default_palette();
    let ink = pal[0].to_argb();     // #181425 outline
    let dslate = pal[1].to_argb();  // #262B44 armor shadow
    let steel = pal[2].to_argb();   // #3A4466 armor mid
    let silver = pal[3].to_argb();  // #5A6988 armor light
    let bsteel = pal[4].to_argb();  // #8B9BB4 bright steel
    let chrome = pal[5].to_argb();  // #C0CBDC specular
    let white = pal[6].to_argb();   // #FFFFFF glint
    let red = pal[7].to_argb();     // #E43B44 crimson cape / plume
    let gold = pal[8].to_argb();    // #FEAE34 sun gold trim / hilt
    let glow = pal[9].to_argb();    // #FEE761 spark / gleam
    let cyan = pal[11].to_argb();   // #2CE8F5 energy blade edge
    let azure = pal[12].to_argb();  // #0095E9 shield blue
    let plum = pal[13].to_argb();   // #B55088 dark red/plum cape shadow
    let leather = pal[15].to_argb();// #733E39 boots / belt

    let shadow_core = RgbaImage::pack(14, 12, 28, 175);
    let shadow_soft = RgbaImage::pack(24, 22, 46, 95);
    let dust_col = RgbaImage::pack(192, 203, 220, 145);

    // Per-frame kinematic parameters (pure integer offsets)
    // (body_dx, body_dy, plume_dx, cape_flutter, left_leg_dx, left_leg_dy, right_leg_dx, right_leg_dy, sword_mode)
    let poses: [(i32, i32, i32, i32, i32, i32, i32, i32, u8); 8] = [
        // Idle 0..3 (subtle breathing + cape + gleaming sword)
        (0,  0,  0, 0,  0,  0,  0,  0, 0),
        (0,  1, -1, 1,  0,  0,  0,  0, 1),
        (0,  1,  0, 2,  0,  0,  0,  0, 2),
        (0,  0,  1, 1,  0,  0,  0,  0, 3),
        // Walk 4..7 (distinct stride + bounce + swinging blade + foot dust)
        (-1, -1, -2, 3, -3, -1,  3,  0, 4),
        ( 0,  0, -1, 2, -1,  0,  1, -1, 5),
        ( 1, -1, -2, 4,  3,  0, -3, -1, 6),
        ( 0,  0, -1, 2,  1, -1, -1,  0, 7),
    ];

    let mut frames = Vec::with_capacity(8);
    for (fi, &(bdx, bdy, pdx, cape_f, llx, lly, rlx, rly, smode)) in poses.iter().enumerate() {
        let dur_ms = if fi < 4 { 140 } else { 110 };
        let mut frame = SpriteFrame::new(32, 32, dur_ms);

        // ================================================================
        // Layer 0: Shadow (soft ground contact ellipse shifting with body)
        // ================================================================
        {
            let mut sh = PxBrush::new(&mut frame.layers[LAYER_SHADOW], 32, 32);
            let sx = 15 + bdx;
            let srx = if fi >= 4 && (fi % 2 == 0) { 9 } else { 7 };
            sh.filled_oval(sx, 28, srx, 2, shadow_soft);
            sh.filled_oval(sx, 28, srx - 2, 1, shadow_core);
            // Subtle stride dust puff on walk contact frames
            if fi == 4 {
                sh.px(7, 27, dust_col);
                sh.px(8, 26, dust_col);
                sh.px(6, 28, shadow_soft);
            } else if fi == 6 {
                sh.px(23, 27, dust_col);
                sh.px(22, 26, dust_col);
                sh.px(24, 28, shadow_soft);
            }
        }

        // ================================================================
        // Layer 1: Character (Pixel Knight — cape, legs, torso, helmet, shield)
        // ================================================================
        {
            let mut ch = PxBrush::new(&mut frame.layers[LAYER_CHAR], 32, 32);
            let cx = 15 + bdx;
            let hy = 6 + bdy; // helmet top y

            // 1. Flowing crimson cape behind the knight
            let cape_left = cx - 7 - (cape_f / 2);
            let cape_bot = 23 + (bdy / 2);
            for y in (hy + 7)..=cape_bot {
                let t = y - (hy + 7);
                let wave = ((t + cape_f) % 3) - 1;
                let x_start = (cape_left - (t / 3) + (wave / 2)).max(2);
                let x_end = cx - 2;
                ch.px(x_start - 1, y, ink);
                for x in x_start..=x_end {
                    let col = if x <= x_start + 1 { plum } else { red };
                    ch.px(x, y, col);
                }
            }
            ch.hline((cape_left - 2).max(2), cx - 2, cape_bot + 1, ink);

            // 2. Boots & armored greaves
            let lx = cx - 3 + llx;
            let ly = 23 + lly;
            let rx = cx + 1 + rlx;
            let ry = 23 + rly;

            // Back/Left leg
            ch.rect(lx - 1, ly, 4, 5, ink);
            ch.rect(lx, ly, 2, 3, dslate);
            ch.rect(lx, ly + 3, 3, 1, leather);
            ch.px(lx + 2, ly + 4, ink);

            // Front/Right leg
            ch.rect(rx - 1, ry, 4, 5, ink);
            ch.rect(rx, ry, 2, 3, steel);
            ch.px(rx + 1, ry + 1, silver);
            ch.rect(rx, ry + 3, 3, 1, leather);
            ch.px(rx + 2, ry + 4, ink);

            // 3. Armored torso & gold belt
            let ty = hy + 8;
            ch.rect(cx - 5, ty - 1, 10, 9, ink);
            ch.rect(cx - 4, ty, 8, 7, steel);
            ch.rect(cx - 4, ty, 2, 6, dslate);
            ch.rect(cx - 2, ty, 4, 4, silver);
            ch.rect(cx - 1, ty + 1, 2, 2, bsteel);
            // Gold cross emblem on breastplate
            ch.px(cx, ty + 1, gold);
            ch.px(cx, ty + 2, gold);
            ch.px(cx - 1, ty + 2, gold);
            ch.px(cx + 1, ty + 2, gold);
            // Leather belt & golden buckle
            ch.hline(cx - 4, cx + 3, ty + 5, leather);
            ch.rect(cx - 1, ty + 5, 2, 2, gold);
            // Shoulder pauldrons
            ch.rect(cx - 6, ty, 3, 4, ink);
            ch.rect(cx - 5, ty + 1, 2, 2, silver);
            ch.px(cx - 5, ty + 1, bsteel);
            ch.rect(cx + 3, ty, 3, 4, ink);
            ch.rect(cx + 3, ty + 1, 2, 2, bsteel);
            ch.px(cx + 4, ty + 1, chrome);

            // 4. Plumed Steel Helmet
            // Crimson crest plume on top
            ch.rect(cx - 3 + pdx, hy - 3, 5, 3, ink);
            ch.rect(cx - 2 + pdx, hy - 2, 4, 2, red);
            ch.px(cx - 3 + pdx, hy - 1, plum);
            ch.px(cx + 1 + pdx, hy - 2, gold);
            // Helmet dome
            ch.rect(cx - 5, hy, 10, 8, ink);
            ch.rect(cx - 4, hy + 1, 8, 6, steel);
            ch.rect(cx - 4, hy + 1, 2, 6, dslate);
            ch.rect(cx - 2, hy + 1, 5, 2, bsteel);
            ch.hline(cx - 1, cx + 2, hy + 1, chrome);
            ch.px(cx + 1, hy + 1, white);
            // Visor slit + glowing cyan hero eyes
            ch.rect(cx - 2, hy + 3, 6, 2, ink);
            ch.px(cx, hy + 4, cyan);
            ch.px(cx + 2, hy + 4, cyan);
            // Chin guard & gold nose strip
            ch.hline(cx - 3, cx + 3, hy + 6, silver);
            ch.px(cx + 1, hy + 5, gold);

            // 5. Kite Shield on left arm (bounces with walk)
            let shx = cx - 7;
            let shy = ty + 2 + if fi == 4 || fi == 6 { -1 } else { 0 };
            ch.rect(shx - 1, shy - 1, 6, 8, ink);
            ch.rect(shx, shy, 4, 6, azure);
            ch.vline(shx, shy, shy + 5, steel);
            ch.vline(shx + 3, shy, shy + 4, cyan);
            ch.px(shx + 1, shy + 2, gold);
            ch.px(shx + 2, shy + 2, gold);
            ch.px(shx + 2, shy + 3, glow);
            ch.px(shx + 1, shy + 6, ink);
            ch.px(shx + 2, shy + 6, ink);
        }

        // ================================================================
        // Layer 2: Weapon/FX (Gleaming pixel broadsword + energy sparkles)
        // ================================================================
        {
            let mut wp = PxBrush::new(&mut frame.layers[LAYER_WEAPON], 32, 32);
            let hx = 21 + bdx;
            let hy = 17 + bdy;

            match smode {
                // Idle 0..3: Upright poised broadsword with traveling gleam
                0..=3 => {
                    let sway = if smode == 1 || smode == 2 { 1 } else { 0 };
                    let bx = hx + 2 + sway;
                    let tip_y = 6 + bdy;
                    // Pommel & hilt
                    wp.rect(bx - 1, hy + 2, 3, 2, ink);
                    wp.px(bx, hy + 2, gold);
                    wp.px(bx, hy + 1, leather);
                    // Crossguard
                    wp.hline(bx - 3, bx + 3, hy, ink);
                    wp.hline(bx - 2, bx + 2, hy - 1, gold);
                    wp.px(bx, hy - 1, glow);
                    // Blade body
                    for y in tip_y..(hy - 1) {
                        wp.px(bx - 2, y, ink);
                        wp.px(bx - 1, y, bsteel);
                        wp.px(bx, y, chrome);
                        wp.px(bx + 1, y, cyan);
                        wp.px(bx + 2, y, ink);
                    }
                    wp.px(bx, tip_y - 1, white);
                    wp.px(bx - 1, tip_y - 1, ink);
                    wp.px(bx + 1, tip_y - 1, ink);
                    wp.px(bx, tip_y - 2, ink);

                    // Animated shimmer traveling up the blade
                    let gleam_y = (hy - 3) - (smode as i32) * 2;
                    wp.px(bx - 1, gleam_y, white);
                    wp.px(bx, gleam_y, white);
                    wp.px(bx + 1, gleam_y, glow);

                    // Floating magic pixel sparkle near blade tip
                    let sp_x = bx + 3 + (smode as i32 % 2);
                    let sp_y = tip_y + (smode as i32);
                    wp.px(sp_x, sp_y, glow);
                    if smode % 2 == 1 {
                        wp.px(sp_x - 1, sp_y, cyan);
                        wp.px(sp_x + 1, sp_y, cyan);
                        wp.px(sp_x, sp_y - 1, white);
                        wp.px(sp_x, sp_y + 1, cyan);
                    }
                }
                // Walk 4 & 6: Forward diagonal energy slash posture + arc trail
                4 | 6 => {
                    let lift = if smode == 4 { -2 } else { 1 };
                    let gx = hx + 1;
                    let gy = hy + lift;
                    // Guard & grip
                    wp.rect(gx - 1, gy, 3, 2, gold);
                    wp.px(gx - 2, gy + 1, leather);
                    // Angled blade extending forward-up
                    wp.line(gx + 1, gy - 1, gx + 8, gy - 8, ink);
                    wp.line(gx + 1, gy + 1, gx + 8, gy - 6, ink);
                    wp.line(gx + 1, gy, gx + 8, gy - 7, chrome);
                    wp.line(gx + 2, gy - 1, gx + 7, gy - 6, cyan);
                    wp.px(gx + 8, gy - 7, white);
                    // Crisp cyan/gold motion arc sparkles
                    wp.px(gx + 5, gy - 9, cyan);
                    wp.px(gx + 7, gy - 10, glow);
                    wp.px(gx + 9, gy - 8, white);
                    wp.px(gx + 9, gy - 5, cyan);
                }
                // Walk 5 & 7: Mid-stride carried sword at slight angle + trailing glint
                _ => {
                    let bx = hx + 2;
                    let by = hy + 1;
                    wp.hline(bx - 2, bx + 2, by, gold);
                    wp.px(bx, by + 1, leather);
                    wp.line(bx - 1, by - 1, bx + 3, by - 9, ink);
                    wp.line(bx + 1, by - 1, bx + 5, by - 9, ink);
                    wp.line(bx, by - 1, bx + 4, by - 9, chrome);
                    wp.line(bx + 1, by - 2, bx + 4, by - 8, cyan);
                    wp.px(bx + 4, by - 9, white);
                    wp.px(bx + 6, by - 7, glow);
                }
            }
        }

        frames.push(frame);
    }

    frames
}
