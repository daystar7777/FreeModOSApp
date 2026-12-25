//! Real-time procedural VFX filter stack for EffectStudio Pro.
//!
//! Pure-integer (`no_std + alloc`, zero-float) and strictly heap-allocated so every pass
//! executes safely inside FreeModOS's 64 KiB bare-metal user stack.

use alloc::vec;
use alloc::vec::Vec;
use studio_io::RgbaImage;

use crate::comp::sin_q12;

/// The 7 real-time procedural VFX filters supported by EffectStudio Pro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VfxKind {
    Bloom,
    Chromatic,
    Vignette,
    BoxBlur,
    Scanlines,
    SineWarp,
    Starfield,
}

impl VfxKind {
    pub const ALL: [VfxKind; 7] = [
        VfxKind::Bloom,
        VfxKind::Chromatic,
        VfxKind::Vignette,
        VfxKind::BoxBlur,
        VfxKind::Scanlines,
        VfxKind::SineWarp,
        VfxKind::Starfield,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            VfxKind::Bloom => "Bloom / Glow",
            VfxKind::Chromatic => "Chromatic Aberr",
            VfxKind::Vignette => "Radial Vignette",
            VfxKind::BoxBlur => "Box Blur",
            VfxKind::Scanlines => "CRT Scanlines",
            VfxKind::SineWarp => "Sine Wave Warp",
            VfxKind::Starfield => "Starfield FX",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            VfxKind::Bloom => "Bloom",
            VfxKind::Chromatic => "ChromAb",
            VfxKind::Vignette => "Vignette",
            VfxKind::BoxBlur => "BoxBlur",
            VfxKind::Scanlines => "Scanline",
            VfxKind::SineWarp => "SineWarp",
            VfxKind::Starfield => "Starfld",
        }
    }

    pub const fn key_name(self) -> &'static str {
        match self {
            VfxKind::Bloom => "bloom",
            VfxKind::Chromatic => "chromatic",
            VfxKind::Vignette => "vignette",
            VfxKind::BoxBlur => "box_blur",
            VfxKind::Scanlines => "scanlines",
            VfxKind::SineWarp => "sine_warp",
            VfxKind::Starfield => "starfield",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VfxSlot {
    pub enabled: bool,
    pub intensity: u8, // 0..=100
}

impl VfxSlot {
    pub const fn new(enabled: bool, intensity: u8) -> Self {
        Self {
            enabled,
            intensity: if intensity > 100 { 100 } else { intensity },
        }
    }
}

/// Master composition VFX stack (7 toggleable & parameterized real-time filters).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VfxStack {
    pub bloom: VfxSlot,
    pub chromatic: VfxSlot,
    pub vignette: VfxSlot,
    pub box_blur: VfxSlot,
    pub scanlines: VfxSlot,
    pub sine_warp: VfxSlot,
    pub starfield: VfxSlot,
}

impl VfxStack {
    /// Showcase preset: subtle bloom, chromatic aberration, radial vignette, and starfield overlay.
    pub const fn showcase_default() -> Self {
        Self {
            bloom: VfxSlot::new(true, 45),
            chromatic: VfxSlot::new(true, 25),
            vignette: VfxSlot::new(true, 35),
            box_blur: VfxSlot::new(false, 25),
            scanlines: VfxSlot::new(false, 35),
            sine_warp: VfxSlot::new(false, 30),
            starfield: VfxSlot::new(true, 40),
        }
    }

    pub const fn all_off() -> Self {
        Self {
            bloom: VfxSlot::new(false, 45),
            chromatic: VfxSlot::new(false, 25),
            vignette: VfxSlot::new(false, 35),
            box_blur: VfxSlot::new(false, 25),
            scanlines: VfxSlot::new(false, 35),
            sine_warp: VfxSlot::new(false, 30),
            starfield: VfxSlot::new(false, 40),
        }
    }

    pub const fn cyber_crt_preset() -> Self {
        Self {
            bloom: VfxSlot::new(true, 60),
            chromatic: VfxSlot::new(true, 55),
            vignette: VfxSlot::new(true, 50),
            box_blur: VfxSlot::new(false, 20),
            scanlines: VfxSlot::new(true, 55),
            sine_warp: VfxSlot::new(true, 25),
            starfield: VfxSlot::new(true, 50),
        }
    }

    pub fn slot(&self, kind: VfxKind) -> VfxSlot {
        match kind {
            VfxKind::Bloom => self.bloom,
            VfxKind::Chromatic => self.chromatic,
            VfxKind::Vignette => self.vignette,
            VfxKind::BoxBlur => self.box_blur,
            VfxKind::Scanlines => self.scanlines,
            VfxKind::SineWarp => self.sine_warp,
            VfxKind::Starfield => self.starfield,
        }
    }

    pub fn slot_mut(&mut self, kind: VfxKind) -> &mut VfxSlot {
        match kind {
            VfxKind::Bloom => &mut self.bloom,
            VfxKind::Chromatic => &mut self.chromatic,
            VfxKind::Vignette => &mut self.vignette,
            VfxKind::BoxBlur => &mut self.box_blur,
            VfxKind::Scanlines => &mut self.scanlines,
            VfxKind::SineWarp => &mut self.sine_warp,
            VfxKind::Starfield => &mut self.starfield,
        }
    }

    pub fn enabled_count(&self) -> usize {
        VfxKind::ALL.iter().filter(|&&k| self.slot(k).enabled).count()
    }

    /// Execute every enabled VFX filter in studio pipeline order on `img`.
    pub fn apply_all(&self, img: &mut RgbaImage, frame: u16) {
        if self.sine_warp.enabled && self.sine_warp.intensity > 0 {
            apply_sine_warp(img, self.sine_warp.intensity, frame);
        }
        if self.box_blur.enabled && self.box_blur.intensity > 0 {
            apply_box_blur(img, self.box_blur.intensity);
        }
        if self.starfield.enabled && self.starfield.intensity > 0 {
            apply_starfield_particles(img, self.starfield.intensity, frame);
        }
        if self.bloom.enabled && self.bloom.intensity > 0 {
            apply_bloom(img, self.bloom.intensity);
        }
        if self.chromatic.enabled && self.chromatic.intensity > 0 {
            apply_chromatic_aberration(img, self.chromatic.intensity);
        }
        if self.scanlines.enabled && self.scanlines.intensity > 0 {
            apply_crt_scanlines(img, self.scanlines.intensity);
        }
        if self.vignette.enabled && self.vignette.intensity > 0 {
            apply_radial_vignette(img, self.vignette.intensity);
        }
    }
}

/// Per-layer lightweight VFX toggles applied to a layer's scratch buffer prior to compositing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayerVfx {
    pub bloom: bool,
    pub chromatic: bool,
    pub blur: bool,
    pub wave: bool,
}

impl LayerVfx {
    pub fn any_enabled(&self) -> bool {
        self.bloom || self.chromatic || self.blur || self.wave
    }

    pub fn apply(&self, img: &mut RgbaImage, frame: u16) {
        if self.wave {
            apply_sine_warp(img, 35, frame);
        }
        if self.blur {
            apply_box_blur(img, 30);
        }
        if self.bloom {
            apply_bloom(img, 55);
        }
        if self.chromatic {
            apply_chromatic_aberration(img, 35);
        }
    }
}

/// Fast separable O(W*H) horizontal + vertical box blur on RGBA pixels (heap-allocated).
pub fn box_blur_pixels(pixels: &mut [u32], w: usize, h: usize, radius: usize) {
    if w == 0 || h == 0 || radius == 0 || pixels.len() < w * h {
        return;
    }
    let r = radius.min(8);
    let win = (2 * r + 1) as u32;
    let mut tmp: Vec<u32> = vec![0u32; w * h];

    // Horizontal pass
    for y in 0..h {
        let row = y * w;
        let mut sr: u32 = 0;
        let mut sg: u32 = 0;
        let mut sb: u32 = 0;
        let mut sa: u32 = 0;
        for dx in -(r as isize)..=(r as isize) {
            let sx = dx.clamp(0, (w - 1) as isize) as usize;
            let (cr, cg, cb, ca) = RgbaImage::unpack(pixels[row + sx]);
            sr += cr as u32;
            sg += cg as u32;
            sb += cb as u32;
            sa += ca as u32;
        }
        for x in 0..w {
            tmp[row + x] = RgbaImage::pack(
                (sr / win) as u8,
                (sg / win) as u8,
                (sb / win) as u8,
                (sa / win) as u8,
            );
            let out_x = (x as isize - r as isize).clamp(0, (w - 1) as isize) as usize;
            let in_x = (x as isize + r as isize + 1).clamp(0, (w - 1) as isize) as usize;
            let (or, og, ob, oa) = RgbaImage::unpack(pixels[row + out_x]);
            let (ir, ig, ib, ia) = RgbaImage::unpack(pixels[row + in_x]);
            sr = sr + ir as u32 - or as u32;
            sg = sg + ig as u32 - og as u32;
            sb = sb + ib as u32 - ob as u32;
            sa = sa + ia as u32 - oa as u32;
        }
    }

    // Vertical pass
    for x in 0..w {
        let mut sr: u32 = 0;
        let mut sg: u32 = 0;
        let mut sb: u32 = 0;
        let mut sa: u32 = 0;
        for dy in -(r as isize)..=(r as isize) {
            let sy = dy.clamp(0, (h - 1) as isize) as usize;
            let (cr, cg, cb, ca) = RgbaImage::unpack(tmp[sy * w + x]);
            sr += cr as u32;
            sg += cg as u32;
            sb += cb as u32;
            sa += ca as u32;
        }
        for y in 0..h {
            pixels[y * w + x] = RgbaImage::pack(
                (sr / win) as u8,
                (sg / win) as u8,
                (sb / win) as u8,
                (sa / win) as u8,
            );
            let out_y = (y as isize - r as isize).clamp(0, (h - 1) as isize) as usize;
            let in_y = (y as isize + r as isize + 1).clamp(0, (h - 1) as isize) as usize;
            let (or, og, ob, oa) = RgbaImage::unpack(tmp[out_y * w + x]);
            let (ir, ig, ib, ia) = RgbaImage::unpack(tmp[in_y * w + x]);
            sr = sr + ir as u32 - or as u32;
            sg = sg + ig as u32 - og as u32;
            sb = sb + ib as u32 - ob as u32;
            sa = sa + ia as u32 - oa as u32;
        }
    }
}

/// 1. Box Blur VFX
pub fn apply_box_blur(img: &mut RgbaImage, intensity: u8) {
    let radius = 1 + ((intensity as usize) * 4) / 100;
    let w = img.width as usize;
    let h = img.height as usize;
    box_blur_pixels(&mut img.pixels, w, h, radius);
}

/// 2. Bloom / Glow VFX (bright-pass extract -> two-pass blur -> additive glow composite)
pub fn apply_bloom(img: &mut RgbaImage, intensity: u8) {
    let w = img.width as usize;
    let h = img.height as usize;
    if w == 0 || h == 0 || intensity == 0 {
        return;
    }
    let thresh = (205u32).saturating_sub((intensity as u32) * 95 / 100);
    let mut glow: Vec<u32> = vec![0u32; w * h];
    for (i, &px) in img.pixels.iter().enumerate() {
        let (r, g, b, a) = RgbaImage::unpack(px);
        if a == 0 {
            continue;
        }
        let luma = (r as u32 * 77 + g as u32 * 150 + b as u32 * 29) >> 8;
        if luma > thresh {
            let excess = ((luma - thresh) * 255) / (255 - thresh).max(1);
            let gr = ((r as u32 * excess) >> 8) as u8;
            let gg = ((g as u32 * excess) >> 8) as u8;
            let gb = ((b as u32 * excess) >> 8) as u8;
            glow[i] = RgbaImage::pack(gr, gg, gb, a);
        }
    }
    let radius = 2 + ((intensity as usize) * 3) / 100;
    box_blur_pixels(&mut glow, w, h, radius);
    box_blur_pixels(&mut glow, w, h, radius.max(1));

    let gain = 120 + (intensity as u32) * 200 / 100; // 1.2x..3.2x in /100
    for (dst, &gpx) in img.pixels.iter_mut().zip(glow.iter()) {
        let (dr, dg, db, da) = RgbaImage::unpack(*dst);
        let (gr, gg, gb, ga) = RgbaImage::unpack(gpx);
        let nr = (dr as u32 + (gr as u32 * gain) / 100).min(255) as u8;
        let ng = (dg as u32 + (gg as u32 * gain) / 100).min(255) as u8;
        let nb = (db as u32 + (gb as u32 * gain) / 100).min(255) as u8;
        let na = da.max(ga);
        *dst = RgbaImage::pack(nr, ng, nb, na);
    }
}

/// 3. Chromatic Aberration VFX (RGB channel offset with subtle radial edge amplification)
pub fn apply_chromatic_aberration(img: &mut RgbaImage, intensity: u8) {
    let w = img.width as usize;
    let h = img.height as usize;
    if w == 0 || h == 0 || intensity == 0 {
        return;
    }
    let max_shift = (1 + ((intensity as i32) * 6) / 100).max(1);
    let src = img.pixels.clone();
    let cx = (w as i32) / 2;
    let hw = cx.max(1);

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            // Stronger shift near horizontal edges, minimum 1px everywhere so effect is crisp
            let edge_w = (((x as i32 - cx).abs() * 128) / hw).min(128);
            let shift = ((max_shift * (128 + edge_w)) >> 8).max(1);
            let rx = (x as i32 - shift).clamp(0, (w - 1) as i32) as usize;
            let bx = (x as i32 + shift).clamp(0, (w - 1) as i32) as usize;
            let (r, _, _, ra) = RgbaImage::unpack(src[row + rx]);
            let (_, g, _, ga) = RgbaImage::unpack(src[row + x]);
            let (_, _, b, ba) = RgbaImage::unpack(src[row + bx]);
            let a = ga.max(ra).max(ba);
            img.pixels[row + x] = RgbaImage::pack(r, g, b, a);
        }
    }
}

/// 4. Radial Vignette VFX (smooth lens darkening from center to corners)
pub fn apply_radial_vignette(img: &mut RgbaImage, intensity: u8) {
    let w = img.width as i32;
    let h = img.height as i32;
    if w <= 0 || h <= 0 || intensity == 0 {
        return;
    }
    let cx = w / 2;
    let cy = h / 2;
    let inv_rx2 = (cx * cx).max(1) as i64;
    let inv_ry2 = (cy * cy).max(1) as i64;
    let strength = (intensity as i64 * 220) / 100; // max ~86% edge darkening

    for y in 0..h {
        let dy = (y - cy) as i64;
        let ny2 = (dy * dy * 256) / inv_ry2;
        let row = (y as usize) * (w as usize);
        for x in 0..w {
            let dx = (x - cx) as i64;
            let nx2 = (dx * dx * 256) / inv_rx2;
            let r2 = nx2 + ny2; // 0 at center, ~256 at edge midpoint, ~512 at corner
            let dark = if r2 <= 96 {
                0
            } else {
                (((r2 - 96) * strength) / 416).min(230)
            };
            let keep = (256 - dark) as u32;
            let px = img.pixels[row + x as usize];
            let (r, g, b, a) = RgbaImage::unpack(px);
            img.pixels[row + x as usize] = RgbaImage::pack(
                ((r as u32 * keep) >> 8) as u8,
                ((g as u32 * keep) >> 8) as u8,
                ((b as u32 * keep) >> 8) as u8,
                a,
            );
        }
    }
}

/// 5. CRT Scanlines VFX (broadcast alternating dark scanlines + phosphor tint)
pub fn apply_crt_scanlines(img: &mut RgbaImage, intensity: u8) {
    let w = img.width as usize;
    let h = img.height as usize;
    if w == 0 || h == 0 || intensity == 0 {
        return;
    }
    let dark_keep = 256u32 - ((intensity as u32) * 165) / 100;
    for y in 0..h {
        let row = y * w;
        if (y & 1) == 1 {
            for x in 0..w {
                let (r, g, b, a) = RgbaImage::unpack(img.pixels[row + x]);
                img.pixels[row + x] = RgbaImage::pack(
                    ((r as u32 * dark_keep) >> 8) as u8,
                    ((g as u32 * dark_keep) >> 8) as u8,
                    ((b as u32 * dark_keep) >> 8) as u8,
                    a,
                );
            }
        } else {
            // Subtle cool phosphor boost on lit scanlines
            let boost = (intensity as u32) / 12;
            for x in 0..w {
                let (r, g, b, a) = RgbaImage::unpack(img.pixels[row + x]);
                let nr = (r as u32).min(255) as u8;
                let ng = (g as u32 + boost).min(255) as u8;
                let nb = (b as u32 + boost).min(255) as u8;
                img.pixels[row + x] = RgbaImage::pack(nr, ng, nb, a);
            }
        }
    }
}

/// 6. Sine Wave Warp VFX (frame-animated liquid/holographic wave displacement)
pub fn apply_sine_warp(img: &mut RgbaImage, intensity: u8, frame: u16) {
    let w = img.width as i32;
    let h = img.height as i32;
    if w <= 0 || h <= 0 || intensity == 0 {
        return;
    }
    let amp_x = 1 + ((intensity as i32) * 9) / 100;
    let amp_y = ((intensity as i32) * 4) / 100;
    let phase = (frame as i32) * 24;
    let src = img.pixels.clone();

    for y in 0..h {
        let dx = (sin_q12(y * 16 + phase) * amp_x) >> 12;
        let row = (y as usize) * (w as usize);
        for x in 0..w {
            let dy = if amp_y > 0 {
                (sin_q12(x * 12 - phase + 256) * amp_y) >> 12
            } else {
                0
            };
            let sx = (x + dx).clamp(0, w - 1) as usize;
            let sy = (y + dy).clamp(0, h - 1) as usize;
            img.pixels[row + x as usize] = src[sy * (w as usize) + sx];
        }
    }
}

/// 7. Starfield Particles VFX (deterministic multi-depth parallax twinkling stars)
pub fn apply_starfield_particles(img: &mut RgbaImage, intensity: u8, frame: u16) {
    let w = img.width as i32;
    let h = img.height as i32;
    if w <= 0 || h <= 0 || intensity == 0 {
        return;
    }
    let count = 18 + (intensity as usize);
    let mut seed: u32 = 0x9E37_79B9;
    let f = frame as i32;

    for i in 0..count {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let bx = (seed % (w as u32)) as i32;
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let by = (seed % (h as u32)) as i32;
        let layer = (i % 3) as i32; // 0=far slow, 1=mid, 2=near fast
        let speed_x = layer + 1;
        let speed_y = if layer == 2 { 1 } else { 0 };
        let sx = (bx + f * speed_x).rem_euclid(w);
        let sy = (by + f * speed_y).rem_euclid(h);

        let tw = (sin_q12(f * 32 + (i as i32) * 73) + 4096) >> 5; // 0..256
        let bright = ((110 + (intensity as i32) * 145 / 100) * (128 + tw / 2)) >> 8;
        let bright = bright.clamp(30, 255) as u8;
        let (cr, cg, cb) = match i % 4 {
            0 => (bright, bright, 255u8.min(bright.saturating_add(30))), // cool white-blue
            1 => (bright / 2, bright, 255u8.min(bright.saturating_add(20))), // cyan star
            2 => (255u8.min(bright.saturating_add(20)), bright, ((bright as u32 * 3) / 4) as u8), // warm gold
            _ => (255u8.min(bright.saturating_add(10)), ((bright as u32 * 2) / 3) as u8, 255u8.min(bright.saturating_add(30))), // violet
        };

        add_pixel_clamped(img, sx, sy, cr, cg, cb);
        if layer >= 1 {
            let halo_r = cr / 2;
            let halo_g = cg / 2;
            let halo_b = cb / 2;
            add_pixel_clamped(img, sx - 1, sy, halo_r, halo_g, halo_b);
            add_pixel_clamped(img, sx + 1, sy, halo_r, halo_g, halo_b);
            add_pixel_clamped(img, sx, sy - 1, halo_r, halo_g, halo_b);
            add_pixel_clamped(img, sx, sy + 1, halo_r, halo_g, halo_b);
        }
        if layer == 2 {
            // Subtle motion streak behind fast foreground stars
            add_pixel_clamped(img, sx - 2, sy, cr / 3, cg / 3, cb / 3);
        }
    }
}

#[inline]
fn add_pixel_clamped(img: &mut RgbaImage, x: i32, y: i32, ar: u8, ag: u8, ab: u8) {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 {
        return;
    }
    let idx = (y as usize) * (img.width as usize) + (x as usize);
    let (dr, dg, db, da) = RgbaImage::unpack(img.pixels[idx]);
    img.pixels[idx] = RgbaImage::pack(
        dr.saturating_add(ar),
        dg.saturating_add(ag),
        db.saturating_add(ab),
        da.max(255),
    );
}
