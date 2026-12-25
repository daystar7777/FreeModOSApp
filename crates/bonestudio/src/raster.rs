//! Pure-integer 2D skeletal & cyber-armor software rasterizer.
//!
//! Renders to both `studio_io::RgbaImage` (for `rig.png` atlas packing, `anim.gif`,
//! and `sheet.png`) and live `gui_core::SurfaceMut` (bare-metal `uitk` viewport).
//! Zero floating-point operations anywhere!

use alloc::vec::Vec;
use gui_core::{Color, Rect, SurfaceMut};
use studio_io::RgbaImage;

use crate::math::{cos_q14, fp_round_px, sin_q14, Vec2Fp, TRIG_SHIFT};
use crate::rig::{
    sorted_draw_order, BoneDef, IkConstraint, SkinId, SkinPalette, SlotKind, WorldBone,
};

pub trait PixelCanvas {
    fn width(&self) -> i32;
    fn height(&self) -> i32;
    fn blend_px(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8);
    fn set_px_opaque(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8) {
        self.blend_px(x, y, r, g, b, 255);
    }
}

impl PixelCanvas for RgbaImage {
    #[inline]
    fn width(&self) -> i32 {
        self.width as i32
    }

    #[inline]
    fn height(&self) -> i32 {
        self.height as i32
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
        if a == 0 || x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        if a == 255 {
            self.pixels[idx] = RgbaImage::pack(r, g, b, 255);
            return;
        }
        let (dr, dg, db, da) = RgbaImage::unpack(self.pixels[idx]);
        let sa = a as u32;
        let inv = 255 - sa;
        let out_r = (r as u32 * sa + dr as u32 * inv + 127) / 255;
        let out_g = (g as u32 * sa + dg as u32 * inv + 127) / 255;
        let out_b = (b as u32 * sa + db as u32 * inv + 127) / 255;
        let out_a = sa + (da as u32 * inv + 127) / 255;
        self.pixels[idx] = RgbaImage::pack(
            out_r.min(255) as u8,
            out_g.min(255) as u8,
            out_b.min(255) as u8,
            out_a.min(255) as u8,
        );
    }

    #[inline]
    fn set_px_opaque(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8) {
        if x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32 {
            let idx = (y as usize) * (self.width as usize) + (x as usize);
            self.pixels[idx] = RgbaImage::pack(r, g, b, 255);
        }
    }
}

/// Clipped adapter painting directly onto `gui_core::SurfaceMut`.
pub struct SurfaceCanvas<'a, 'b> {
    pub surf: &'a mut SurfaceMut<'b>,
    pub clip: Rect,
}

impl<'a, 'b> PixelCanvas for SurfaceCanvas<'a, 'b> {
    #[inline]
    fn width(&self) -> i32 {
        self.surf.width as i32
    }

    #[inline]
    fn height(&self) -> i32 {
        self.surf.height as i32
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
        if a == 0 || !self.clip.contains_point(x, y) {
            return;
        }
        self.surf.blend_pixel(x, y, Color::rgb(r, g, b), a);
    }
}

/// Pure-integer world-to-stage mapping (`+X` right, `+Y` up in Spine world coords).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageView {
    pub origin_x: i32,
    pub ground_y: i32,
    pub scale_pct: i32, // 100 = 1:1
}

impl StageView {
    #[inline]
    pub fn world_to_screen(self, pt: Vec2Fp) -> (i32, i32) {
        let sx = self.origin_x + (fp_round_px(pt.x) * self.scale_pct) / 100;
        let sy = self.ground_y - (fp_round_px(pt.y) * self.scale_pct) / 100;
        (sx, sy)
    }

    #[inline]
    pub fn screen_to_world(self, sx: i32, sy: i32) -> Vec2Fp {
        let sc = self.scale_pct.max(10);
        let wx_px = ((sx - self.origin_x) * 100) / sc;
        let wy_px = ((self.ground_y - sy) * 100) / sc;
        Vec2Fp::from_px(wx_px, wy_px)
    }
}

#[inline]
fn darken(rgb: (u8, u8, u8), factor_pct: u32) -> (u8, u8, u8) {
    (
        ((rgb.0 as u32 * factor_pct) / 100).min(255) as u8,
        ((rgb.1 as u32 * factor_pct) / 100).min(255) as u8,
        ((rgb.2 as u32 * factor_pct) / 100).min(255) as u8,
    )
}

#[inline]
fn blend_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t_pct: u32) -> (u8, u8, u8) {
    let inv = 100u32.saturating_sub(t_pct);
    (
        ((a.0 as u32 * inv + b.0 as u32 * t_pct) / 100) as u8,
        ((a.1 as u32 * inv + b.1 as u32 * t_pct) / 100) as u8,
        ((a.2 as u32 * inv + b.2 as u32 * t_pct) / 100) as u8,
    )
}

/// Draw crisp cyber-studio blueprint grid backdrop + ground line + origin axes.
pub fn draw_studio_backdrop<C: PixelCanvas>(canvas: &mut C, clip: Rect, view: StageView) {
    let x0 = clip.left.max(0);
    let y0 = clip.top.max(0);
    let x1 = clip.right.min(canvas.width());
    let y1 = clip.bottom.min(canvas.height());
    let h = (y1 - y0).max(1);

    // Subtle deep slate-indigo vertical studio gradient
    for y in y0..y1 {
        let t = ((y - y0) * 100) / h;
        let r = (14 + (t * 8) / 100) as u8;
        let g = (19 + (t * 11) / 100) as u8;
        let b = (32 + (t * 16) / 100) as u8;
        for x in x0..x1 {
            canvas.set_px_opaque(x, y, r, g, b);
        }
    }

    // Subtle grid every 24 px aligned to rig origin
    let step = ((24 * view.scale_pct) / 100).max(12);
    for y in y0..y1 {
        let dy = (y - view.ground_y).rem_euclid(step);
        if dy == 0 {
            let major = (y - view.ground_y).rem_euclid(step * 4) == 0;
            let col = if major { (40, 56, 86) } else { (25, 35, 56) };
            for x in x0..x1 {
                canvas.set_px_opaque(x, y, col.0, col.1, col.2);
            }
        }
    }
    for x in x0..x1 {
        let dx = (x - view.origin_x).rem_euclid(step);
        if dx == 0 {
            let major = (x - view.origin_x).rem_euclid(step * 4) == 0;
            let col = if major { (40, 56, 86) } else { (25, 35, 56) };
            for y in y0..y1 {
                canvas.set_px_opaque(x, y, col.0, col.1, col.2);
            }
        }
    }

    // Floor gradient band below ground_y
    if view.ground_y >= y0 && view.ground_y < y1 {
        for y in view.ground_y..y1 {
            for x in x0..x1 {
                canvas.blend_px(x, y, 8, 12, 22, 95);
            }
        }
        // Bright cyan-slate horizon line
        for x in x0..x1 {
            canvas.set_px_opaque(x, view.ground_y, 56, 138, 186);
            if view.ground_y + 1 < y1 {
                canvas.blend_px(x, view.ground_y + 1, 34, 211, 238, 70);
            }
        }
    }

    // Soft elliptical ground contact shadow under rig origin
    let shadow_rx = ((46 * view.scale_pct) / 100).max(16);
    let shadow_ry = ((9 * view.scale_pct) / 100).max(4);
    let sy0 = (view.ground_y - shadow_ry).max(y0);
    let sy1 = (view.ground_y + shadow_ry).min(y1 - 1);
    let sx0 = (view.origin_x - shadow_rx).max(x0);
    let sx1 = (view.origin_x + shadow_rx).min(x1 - 1);
    for y in sy0..=sy1 {
        let dy = y - view.ground_y;
        for x in sx0..=sx1 {
            let dx = x - view.origin_x;
            let ell = (dx * dx * 100) / (shadow_rx * shadow_rx)
                + (dy * dy * 100) / (shadow_ry * shadow_ry);
            if ell <= 100 {
                let a = ((100 - ell) * 125 / 100) as u8;
                canvas.blend_px(x, y, 4, 8, 16, a);
            }
        }
    }
}

/// Fast integer Bresenham line with optional dashed pattern.
pub fn draw_line<C: PixelCanvas>(
    canvas: &mut C,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    rgb: (u8, u8, u8),
    alpha: u8,
    dashed: bool,
) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut step = 0i32;

    loop {
        if !dashed || ((step >> 2) & 1) == 0 {
            canvas.blend_px(x0, y0, rgb.0, rgb.1, rgb.2, alpha);
        }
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
        step += 1;
        if step > 2048 {
            break;
        }
    }
}

/// Draw filled integer circle.
pub fn draw_circle_filled<C: PixelCanvas>(
    canvas: &mut C,
    cx: i32,
    cy: i32,
    r: i32,
    rgb: (u8, u8, u8),
    alpha: u8,
) {
    if r <= 0 {
        canvas.blend_px(cx, cy, rgb.0, rgb.1, rgb.2, alpha);
        return;
    }
    let r2 = r * r;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r2 {
                canvas.blend_px(cx + dx, cy + dy, rgb.0, rgb.1, rgb.2, alpha);
            }
        }
    }
}

/// Draw crisp integer ring (1-2 px border).
pub fn draw_circle_ring<C: PixelCanvas>(
    canvas: &mut C,
    cx: i32,
    cy: i32,
    r: i32,
    rgb: (u8, u8, u8),
    alpha: u8,
) {
    let r_out2 = r * r;
    let r_in = (r - 2).max(0);
    let r_in2 = r_in * r_in;
    for dy in -r..=r {
        for dx in -r..=r {
            let d2 = dx * dx + dy * dy;
            if d2 <= r_out2 && d2 >= r_in2 {
                canvas.blend_px(cx + dx, cy + dy, rgb.0, rgb.1, rgb.2, alpha);
            }
        }
    }
}

/// Scanline-fill convex/simple integer polygon.
pub fn fill_poly_i32<C: PixelCanvas>(
    canvas: &mut C,
    pts: &[(i32, i32)],
    rgb: (u8, u8, u8),
    alpha: u8,
) {
    if pts.len() < 3 || alpha == 0 {
        return;
    }
    let mut min_y = pts[0].1;
    let mut max_y = pts[0].1;
    for &(_, y) in pts {
        if y < min_y { min_y = y; }
        if y > max_y { max_y = y; }
    }
    min_y = min_y.max(0);
    max_y = max_y.min(canvas.height() - 1);
    if min_y > max_y {
        return;
    }

    let mut xs: Vec<i32> = Vec::with_capacity(8);
    let n = pts.len();
    for y in min_y..=max_y {
        xs.clear();
        let mut j = n - 1;
        for i in 0..n {
            let (ax, ay) = pts[i];
            let (bx, by) = pts[j];
            if (ay <= y && by > y) || (by <= y && ay > y) {
                let ix = ax + ((y - ay) * (bx - ax)) / (by - ay);
                xs.push(ix);
            }
            j = i;
        }
        xs.sort_unstable();
        let mut k = 0;
        while k + 1 < xs.len() {
            let x0 = xs[k].max(0);
            let x1 = xs[k + 1].min(canvas.width() - 1);
            for x in x0..=x1 {
                canvas.blend_px(x, y, rgb.0, rgb.1, rgb.2, alpha);
            }
            k += 2;
        }
    }
}

/// Draw a stylized metallic sci-fi armor attachment aligned along `(ax, ay) -> (bx, by)`.
pub fn draw_armor_attachment<C: PixelCanvas>(
    canvas: &mut C,
    kind: SlotKind,
    ax: i32,
    ay: i32,
    bx: i32,
    by: i32,
    world_rot_cdeg: i32,
    scale_pct: i32,
    far_limb: bool,
    pal: SkinPalette,
) {
    if kind == SlotKind::None {
        return;
    }
    let ux = cos_q14(world_rot_cdeg);
    let uy = -sin_q14(world_rot_cdeg); // screen +Y is down
    let nx = -uy;
    let ny = ux;

    let dx_ab = bx - ax;
    let dy_ab = by - ay;
    let seg_len = (((dx_ab as i64 * ux as i64 + dy_ab as i64 * uy as i64) >> TRIG_SHIFT) as i32).max(6);
    let base_r = ((kind.radius_px() * scale_pct) / 100).max(4);
    let pad = base_r + 6;

    let min_x = ax.min(bx).saturating_sub(pad).max(0);
    let max_x = ax.max(bx).saturating_add(pad).min(canvas.width() - 1);
    let min_y = ay.min(by).saturating_sub(pad).max(0);
    let max_y = ay.max(by).saturating_add(pad).min(canvas.height() - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let shade = if far_limb { 76 } else { 100 };
    let primary = darken(pal.primary, shade);
    let secondary = darken(pal.secondary, shade);
    let chassis = darken(pal.dark_chassis, shade);
    let highlight = darken(pal.highlight, shade);
    let glow = darken(pal.glow, if far_limb { 85 } else { 100 });
    let outline = pal.outline;

    for py in min_y..=max_y {
        let dpy = py - ay;
        for px in min_x..=max_x {
            let dpx = px - ax;
            // Local coordinates: u along bone [0..seg_len], v perpendicular [-r..+r]
            let u = ((dpx as i64 * ux as i64 + dpy as i64 * uy as i64) >> TRIG_SHIFT) as i32;
            let v = ((dpx as i64 * nx as i64 + dpy as i64 * ny as i64) >> TRIG_SHIFT) as i32;

            // Taper/sculpt radius along bone length per armor piece
            let local_r = match kind {
                SlotKind::Torso => {
                    // Broad armored chest near shoulders, tapered waist
                    let frac = (u.clamp(0, seg_len) * 100) / seg_len;
                    base_r - 5 + (frac * 8) / 100
                }
                SlotKind::Head => {
                    // Sleek cyber visor helmet centered slightly above neck
                    base_r
                }
                SlotKind::Thigh | SlotKind::UpperArm => {
                    // Muscular taper toward elbow/knee
                    let frac = (u.clamp(0, seg_len) * 100) / seg_len;
                    (base_r + 2 - (frac * 3) / 100).max(4)
                }
                SlotKind::Shin | SlotKind::Forearm => {
                    // Flared armored greave / gauntlet cuff near tip
                    let frac = (u.clamp(0, seg_len) * 100) / seg_len;
                    if frac > 72 {
                        base_r + 3
                    } else {
                        base_r
                    }
                }
                _ => base_r,
            };

            let (u_clamped, extra_boot) = match kind {
                SlotKind::Head => {
                    // Oval helmet centered around u = seg_len * 55 / 100
                    let hc = (seg_len * 54) / 100;
                    let du = u - hc;
                    // Check visor nose protrusion on forward side (v < 0 means +X when bone points +Y)
                    let d2 = (du * du * 100) / ((local_r + 2) * (local_r + 2))
                        + (v * v * 100) / (local_r * local_r);
                    if d2 <= 122 {
                        let col = if d2 > 96 {
                            outline
                        } else if v > 1 && du > -4 && du < 7 {
                            // Glowing cyber visor slit facing forward (+X when upright)!
                            glow
                        } else if du > 7 && v > -6 && v < 5 {
                            highlight
                        } else if du < -5 {
                            chassis
                        } else if v < -3 {
                            secondary
                        } else {
                            primary
                        };
                        canvas.set_px_opaque(px, py, col.0, col.1, col.2);
                    }
                    continue;
                }
                SlotKind::Shin => {
                    // Add armored boot toe box near ankle tip (u near seg_len)
                    let boot = u >= seg_len - 8 && u <= seg_len + 5 && v <= 4 && v >= -(local_r + 7);
                    (u.clamp(0, seg_len), boot)
                }
                _ => (u.clamp(0, seg_len), false),
            };

            let du = u - u_clamped;
            let d2 = du * du + v * v;
            let r_in2 = local_r * local_r;
            let r_out2 = (local_r + 2) * (local_r + 2);

            if d2 <= r_out2 || extra_boot {
                let col = if d2 > r_in2 && !extra_boot {
                    outline
                } else if extra_boot && (u == seg_len + 5 || v == -(local_r + 7)) {
                    outline
                } else {
                    let frac = (u.clamp(0, seg_len) * 100) / seg_len;
                    match kind {
                        SlotKind::Torso => {
                            // Glowing cyber chest reactor core facing forward (+v) + shoulder bevels
                            let core_u = u - (seg_len * 64) / 100;
                            let core_v = v - 5;
                            if core_u * core_u + core_v * core_v <= 36 {
                                glow
                            } else if core_u * core_u + core_v * core_v <= 56 {
                                chassis
                            } else if v > local_r / 2 {
                                highlight
                            } else if frac < 28 || (frac > 42 && frac < 48) {
                                chassis
                            } else if v < -4 {
                                secondary
                            } else {
                                primary
                            }
                        }
                        SlotKind::Pelvis => {
                            if (u - seg_len / 2).abs() <= 4 && v.abs() <= 4 {
                                glow
                            } else if v < -local_r / 2 {
                                highlight
                            } else if frac < 30 {
                                chassis
                            } else {
                                secondary
                            }
                        }
                        SlotKind::Shin => {
                            if extra_boot {
                                if v < -local_r { glow } else { chassis }
                            } else if frac > 76 && frac < 86 {
                                glow
                            } else if frac < 18 {
                                chassis // Knee joint cap
                            } else if v < -local_r / 3 {
                                highlight
                            } else if v > 2 {
                                secondary
                            } else {
                                primary
                            }
                        }
                        SlotKind::Forearm => {
                            if frac > 72 && frac < 84 {
                                glow
                            } else if frac < 16 {
                                chassis
                            } else if v < -local_r / 3 {
                                highlight
                            } else {
                                primary
                            }
                        }
                        SlotKind::Module => {
                            if frac > 60 {
                                glow
                            } else if v < 0 {
                                highlight
                            } else {
                                primary
                            }
                        }
                        _ => {
                            if frac < 16 || frac > 86 {
                                chassis
                            } else if v < -local_r / 3 {
                                highlight
                            } else if v > 2 {
                                secondary
                            } else {
                                blend_rgb(primary, secondary, (frac as u32) / 3)
                            }
                        }
                    }
                };
                canvas.set_px_opaque(px, py, col.0, col.1, col.2);
            }
        }
    }
}

/// Draw a Spine-style tapered diamond bone wedge + joint pivot ring.
pub fn draw_bone_wedge<C: PixelCanvas>(
    canvas: &mut C,
    ax: i32,
    ay: i32,
    bx: i32,
    by: i32,
    world_rot_cdeg: i32,
    selected: bool,
    base_rgb: (u8, u8, u8),
) {
    let col = if selected { (255, 214, 58) } else { base_rgb };
    let outline = if selected { (255, 250, 200) } else { (225, 240, 255) };
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;

    if len_sq > 25 {
        let ux = cos_q14(world_rot_cdeg);
        let uy = -sin_q14(world_rot_cdeg);
        let nx = -uy;
        let ny = ux;
        let shoulder_x = ax + (dx * 22) / 100;
        let shoulder_y = ay + (dy * 22) / 100;
        let half_w = if selected { 6 } else { 5 };
        let sx1 = shoulder_x + ((nx * half_w) >> TRIG_SHIFT);
        let sy1 = shoulder_y + ((ny * half_w) >> TRIG_SHIFT);
        let sx2 = shoulder_x - ((nx * half_w) >> TRIG_SHIFT);
        let sy2 = shoulder_y - ((ny * half_w) >> TRIG_SHIFT);

        let poly = [(ax, ay), (sx1, sy1), (bx, by), (sx2, sy2)];
        fill_poly_i32(canvas, &poly, col, if selected { 175 } else { 115 });
        draw_line(canvas, ax, ay, sx1, sy1, outline, 220, false);
        draw_line(canvas, sx1, sy1, bx, by, outline, 220, false);
        draw_line(canvas, bx, by, sx2, sy2, outline, 220, false);
        draw_line(canvas, sx2, sy2, ax, ay, outline, 220, false);
    }

    // Pivot joint circle
    let jr = if selected { 5 } else { 4 };
    draw_circle_filled(canvas, ax, ay, jr, (15, 23, 42), 230);
    draw_circle_ring(canvas, ax, ay, jr, col, 255);
    if selected {
        draw_circle_filled(canvas, ax, ay, 2, (255, 255, 255), 255);
    }
}

/// Draw glowing interactive IK Target Handle reticle + dashed tether line to child tip.
pub fn draw_ik_handle<C: PixelCanvas>(
    canvas: &mut C,
    tx: i32,
    ty: i32,
    tip_x: i32,
    tip_y: i32,
    selected: bool,
    pinned: bool,
    enabled: bool,
) {
    let col = if !enabled {
        (100, 116, 139)
    } else if selected {
        (255, 168, 38)
    } else if pinned {
        (244, 63, 94)
    } else {
        (34, 211, 238)
    };

    // Dashed tether line if target differs from bone tip
    if (tx - tip_x).abs() + (ty - tip_y).abs() > 3 {
        draw_line(canvas, tip_x, tip_y, tx, ty, col, 180, true);
    }

    let r = if selected { 9 } else { 7 };
    // Diamond handle body
    let diamond = [(tx, ty - r), (tx + r, ty), (tx, ty + r), (tx - r, ty)];
    fill_poly_i32(canvas, &diamond, col, if selected { 150 } else { 95 });
    draw_line(canvas, tx, ty - r, tx + r, ty, (255, 255, 255), 240, false);
    draw_line(canvas, tx + r, ty, tx, ty + r, (255, 255, 255), 240, false);
    draw_line(canvas, tx, ty + r, tx - r, ty, (255, 255, 255), 240, false);
    draw_line(canvas, tx - r, ty, tx, ty - r, (255, 255, 255), 240, false);

    // Crosshair ticks
    let tick = r + 3;
    draw_line(canvas, tx - tick, ty, tx - r + 2, ty, col, 230, false);
    draw_line(canvas, tx + r - 2, ty, tx + tick, ty, col, 230, false);
    draw_line(canvas, tx, ty - tick, tx, ty - r + 2, col, 230, false);
    draw_line(canvas, tx, ty + r - 2, tx, ty + tick, col, 230, false);
}

/// Render the full Cyber-Hero skeletal rig (backdrop optional, armor mesh, bone overlay, IK handles).
#[allow(clippy::too_many_arguments)]
pub fn render_rig<C: PixelCanvas>(
    canvas: &mut C,
    clip: Rect,
    view: StageView,
    bones: &[BoneDef],
    world: &[WorldBone],
    ik_constraints: &[IkConstraint],
    skin: SkinId,
    selected_bone: usize,
    selected_ik: usize,
    show_backdrop: bool,
    show_mesh: bool,
    show_bones: bool,
    ik_enabled: bool,
) {
    if show_backdrop {
        draw_studio_backdrop(canvas, clip, view);
    }
    let pal = skin.palette();
    let order = sorted_draw_order(bones);

    // 1. Render textured armor capsule attachments in painter's z-order
    if show_mesh {
        for &idx in &order {
            let b = &bones[idx];
            if b.slot_kind == SlotKind::None {
                continue;
            }
            let wb = world[idx];
            let (ax, ay) = view.world_to_screen(wb.orig);
            let (bx, by) = view.world_to_screen(wb.tip);
            let eff_scale = (wb.world_scale_pct * view.scale_pct) / 100;
            draw_armor_attachment(
                canvas,
                b.slot_kind,
                ax,
                ay,
                bx,
                by,
                wb.world_rot_cdeg,
                eff_scale,
                b.far_limb,
                pal,
            );
        }
    }

    // 2. Render Spine-style tapered diamond bone overlay
    if show_bones {
        for &idx in &order {
            let b = &bones[idx];
            let wb = world[idx];
            let (ax, ay) = view.world_to_screen(wb.orig);
            let (bx, by) = view.world_to_screen(wb.tip);
            draw_bone_wedge(
                canvas,
                ax,
                ay,
                bx,
                by,
                wb.world_rot_cdeg,
                idx == selected_bone,
                b.bone_color,
            );
        }
        // Highlight selected bone cleanly on top of all other wedges
        if selected_bone < bones.len() {
            let b = &bones[selected_bone];
            let wb = world[selected_bone];
            let (ax, ay) = view.world_to_screen(wb.orig);
            let (bx, by) = view.world_to_screen(wb.tip);
            draw_bone_wedge(canvas, ax, ay, bx, by, wb.world_rot_cdeg, true, b.bone_color);
        }
    }

    // 3. Render 2-Bone IK Target Handles
    if show_bones || ik_enabled {
        for (i, ik) in ik_constraints.iter().enumerate() {
            let (tx, ty) = view.world_to_screen(ik.target);
            let (tip_x, tip_y) = if ik.child_bone < world.len() {
                view.world_to_screen(world[ik.child_bone].tip)
            } else {
                (tx, ty)
            };
            draw_ik_handle(
                canvas,
                tx,
                ty,
                tip_x,
                tip_y,
                i == selected_ik,
                ik.pinned,
                ik_enabled && ik.enabled,
            );
        }
    }
}

/// Procedurally render a standalone horizontal region sprite with transparent alpha
/// for packing into the Spine Texture Atlas (`rig.png` + `rig.atlas`).
pub fn render_atlas_region_sprite(kind: SlotKind, skin: SkinId) -> Option<RgbaImage> {
    let (w, h) = kind.sprite_dims();
    if w == 0 || h == 0 {
        return None;
    }
    let mut img = RgbaImage::new(w, h, 0x0000_0000)?; // Fully transparent RGBA
    let pal = skin.palette();
    let pad = (kind.radius_px() + 3).min((w as i32) / 3);
    let ax = pad;
    let bx = (w as i32 - pad).max(ax + 8);
    let cy = (h as i32) / 2;
    draw_armor_attachment(&mut img, kind, ax, cy, bx, cy, 0, 100, false, pal);
    Some(img)
}
