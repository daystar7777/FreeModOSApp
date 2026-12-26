//! Deterministic Q8 fixed-point 2D particle physics simulator and fast integer VFX rasterizer.
//! Strictly zero floating-point operations (`#![deny(clippy::float_arithmetic)]`).

use alloc::vec;
use alloc::vec::Vec;
use studio_io::RgbaImage;

use crate::math::{
    cos_q10, eval_color_ramp, isqrt_u32, life_alpha, rng_range_i32, sin_q10, xorshift32, FP_ONE,
    FP_SHIFT,
};
use crate::model::{
    BlendMode, EmitterConfig, EmitterShape, ParticleShape, FRAME_COUNT, STAGE_SIM_SIZE,
};

const MAX_PARTICLES: usize = 360;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Particle {
    /// Position in Q8 fixed-point (`0..256 * 256`).
    pub x: i32,
    pub y: i32,
    /// Velocity in Q8 fixed-point per tick.
    pub vx: i32,
    pub vy: i32,
    pub age: i32,
    pub max_age: i32,
    /// Logical particle radius in stage pixels (`256`-space).
    pub size_start: i32,
    pub size_end: i32,
    pub seed_var: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimSnapshot {
    pub frame: usize,
    pub particles: Vec<Particle>,
}

fn spawn_one(cfg: &EmitterConfig, rng: &mut u32) -> Particle {
    let ox_fp = cfg.origin_x << FP_SHIFT;
    let oy_fp = cfg.origin_y << FP_SHIFT;

    // 1. Spawn position & optional directional base based on EmitterShape
    let (sx, sy, ring_angle) = match cfg.emitter_shape {
        EmitterShape::Point => {
            // Subtle organic emitter core spread (wider horizontally for fire-like rising buoyancy)
            let jx = if cfg.gravity_y < -4 {
                rng_range_i32(rng, -15, 15)
            } else {
                rng_range_i32(rng, -4, 4)
            };
            let jy = rng_range_i32(rng, -4, 4);
            (ox_fp + (jx << FP_SHIFT), oy_fp + (jy << FP_SHIFT), None)
        }
        EmitterShape::Ring => {
            let ang = rng_range_i32(rng, 0, 359);
            let rad = rng_range_i32(rng, 44, 58);
            let dx = (cos_q10(ang) * rad) >> 10;
            let dy = (sin_q10(ang) * rad) >> 10;
            (
                ox_fp + (dx << FP_SHIFT),
                oy_fp + (dy << FP_SHIFT),
                Some(ang),
            )
        }
        EmitterShape::Line => {
            let span = rng_range_i32(rng, -106, 106);
            let jitter_y = rng_range_i32(rng, -4, 4);
            (
                ox_fp + (span << FP_SHIFT),
                oy_fp + (jitter_y << FP_SHIFT),
                None,
            )
        }
    };

    // 2. Emission angle
    let half_spread = cfg.spread_deg / 2;
    let spread_off = if half_spread > 0 {
        rng_range_i32(rng, -half_spread, half_spread)
    } else {
        0
    };
    let angle = match (cfg.emitter_shape, ring_angle) {
        (EmitterShape::Ring, Some(ra)) if cfg.swirl != 0 && cfg.gravity_y == 0 => {
            // Tangential vortex launch around the ring (Magic Portal style)
            (ra + 90 + spread_off).rem_euclid(360)
        }
        _ => (cfg.dir_deg + spread_off).rem_euclid(360),
    };

    // 3. Speed & natural ember spark variation
    let seed_var = (xorshift32(rng) & 0xFF) as u8;
    let is_hot_ember =
        cfg.gravity_y <= -8 && cfg.particle_shape == ParticleShape::SoftGlow && (seed_var % 5 == 0);

    let speed_pct = if is_hot_ember {
        rng_range_i32(rng, 115, 155)
    } else {
        rng_range_i32(rng, 68, 132)
    };
    // Convert speed (10..160) to Q8 pixels/frame (~0.8..13 px/frame)
    let spd_fp = (cfg.speed * speed_pct * 20) / 100;
    let vx = (cos_q10(angle) * spd_fp) >> 10;
    let vy = (sin_q10(angle) * spd_fp) >> 10;

    // 4. Lifetime & size variation
    let life_pct = rng_range_i32(rng, 76, 118);
    let max_age = ((cfg.lifetime * life_pct) / 100).max(3);
    let (sz_s, sz_e) = if is_hot_ember {
        ((cfg.size_start / 4).max(3), 2)
    } else {
        let sz_pct = rng_range_i32(rng, 80, 120);
        (
            ((cfg.size_start * sz_pct) / 100).max(2),
            ((cfg.size_end * sz_pct) / 100).max(1),
        )
    };

    Particle {
        x: sx,
        y: sy,
        vx,
        vy,
        age: 0,
        max_age,
        size_start: sz_s,
        size_end: sz_e,
        seed_var,
    }
}

fn step_tick(
    cfg: &EmitterConfig,
    particles: &mut Vec<Particle>,
    rng: &mut u32,
    tick: i32,
    spawn_n: usize,
) {
    let grav_fp = cfg.gravity_y * 24;
    let drag_keep = (256 - (cfg.drag * 4).min(180)).max(64);
    let ox_fp = cfg.origin_x << FP_SHIFT;
    let oy_fp = cfg.origin_y << FP_SHIFT;

    // Advance existing particles
    let mut i = 0;
    while i < particles.len() {
        let p = &mut particles[i];
        p.age += 1;
        if p.age >= p.max_age {
            particles.swap_remove(i);
            continue;
        }

        // Gravity acceleration
        p.vy += grav_fp;

        // Subtle organic horizontal wave/turbulence (pure integer LUT)
        if cfg.turbulence > 0 {
            let phase = tick * 19 + (p.seed_var as i32) * 7;
            let wave = (sin_q10(phase) * cfg.turbulence * 4) >> 10;
            p.vx += wave;
        }

        // Orbital swirl around emitter origin (Magic Portal & Heal Aura)
        if cfg.swirl != 0 {
            let rx = (p.x - ox_fp) >> FP_SHIFT;
            let ry = (p.y - oy_fp) >> FP_SHIFT;
            let dist_sq = (rx * rx + ry * ry) as u32;
            let dist = isqrt_u32(dist_sq).max(6) as i32;
            // Tangential vector (-ry, rx) / dist + gentle inward centripetal pull
            let tx = (-ry * cfg.swirl * 10) / dist;
            let ty = (rx * cfg.swirl * 10) / dist;
            let pull_x = (-rx * cfg.swirl * 3) / dist;
            let pull_y = if cfg.gravity_y == 0 {
                (-ry * cfg.swirl * 3) / dist
            } else {
                0
            };
            p.vx += tx + pull_x;
            p.vy += ty + pull_y;
        }

        // Velocity drag
        if cfg.drag > 0 {
            p.vx = (p.vx * drag_keep) >> 8;
            p.vy = (p.vy * drag_keep) >> 8;
        }

        // Integrate position
        p.x += p.vx;
        p.y += p.vy;

        // Rain Splash ground bounce (when downward heavy rain hits floor near y=224)
        if cfg.emitter_shape == EmitterShape::Line && cfg.gravity_y >= 16 && p.y > (224 << FP_SHIFT)
        {
            p.y = 224 << FP_SHIFT;
            p.vy = -(p.vy.abs() / 3).max(FP_ONE);
            let spread = ((p.seed_var as i32) - 128) * 6;
            p.vx += spread;
            // Turn bounced raindrop into a short-lived splash
            if p.max_age - p.age > 5 {
                p.max_age = p.age + 5;
            }
        }

        i += 1;
    }

    // Spawn new particles up to cap
    for _ in 0..spawn_n {
        if particles.len() >= MAX_PARTICLES {
            break;
        }
        particles.push(spawn_one(cfg, rng));
    }
}

/// Deterministically simulate the emitter from `cfg.seed` up to `target_frame` (`0..FRAME_COUNT`).
/// Calling this for any frame produces the exact same particle state every time!
pub fn simulate_frame(cfg: &EmitterConfig, target_frame: usize) -> SimSnapshot {
    let frame = target_frame.min(FRAME_COUNT - 1);
    let mut rng = if cfg.seed == 0 { 0x5A2C_19F3 } else { cfg.seed };
    let mut particles = Vec::with_capacity(MAX_PARTICLES.min(180));

    let prewarm_ticks: i32 = if cfg.burst_mode {
        0
    } else if cfg.prewarm {
        cfg.lifetime.clamp(14, 30)
    } else {
        0
    };

    let base_spawn = cfg.spawn_rate.clamp(1, 20) as usize;
    let total_ticks = prewarm_ticks + frame as i32 + 1;

    for t in 0..total_ticks {
        let spawn_n = if cfg.burst_mode {
            // Explosive multi-wave burst at start + light crackling embers so all 24 frames live
            if t < 4 {
                base_spawn * 2
            } else if t % 3 == 0 {
                (base_spawn / 5).max(1)
            } else {
                0
            }
        } else {
            base_spawn
        };
        step_tick(cfg, &mut particles, &mut rng, t, spawn_n);
    }

    // Stable deterministic back-to-front ordering (older particles first, hot newborn core on top)
    particles.sort_unstable_by(|a, b| b.age.cmp(&a.age).then_with(|| a.seed_var.cmp(&b.seed_var)));

    SimSnapshot { frame, particles }
}

/// Compute normalized particle activity (`0..=255`) across all 24 timeline frames in a single pass.
pub fn compute_frame_activity(cfg: &EmitterConfig) -> [u8; FRAME_COUNT] {
    let mut rng = if cfg.seed == 0 { 0x5A2C_19F3 } else { cfg.seed };
    let mut particles = Vec::with_capacity(MAX_PARTICLES.min(180));
    let mut counts = [0u32; FRAME_COUNT];

    let prewarm_ticks: i32 = if cfg.burst_mode {
        0
    } else if cfg.prewarm {
        cfg.lifetime.clamp(14, 30)
    } else {
        0
    };

    let base_spawn = cfg.spawn_rate.clamp(1, 20) as usize;
    for t in 0..prewarm_ticks {
        step_tick(cfg, &mut particles, &mut rng, t, base_spawn);
    }

    let mut max_cnt = 1u32;
    for f in 0..FRAME_COUNT {
        let t = prewarm_ticks + f as i32;
        let spawn_n = if cfg.burst_mode {
            if t < 4 {
                base_spawn * 2
            } else if t % 3 == 0 {
                (base_spawn / 5).max(1)
            } else {
                0
            }
        } else {
            base_spawn
        };
        step_tick(cfg, &mut particles, &mut rng, t, spawn_n);
        let c = particles.len() as u32;
        counts[f] = c;
        if c > max_cnt {
            max_cnt = c;
        }
    }

    let mut out = [0u8; FRAME_COUNT];
    for f in 0..FRAME_COUNT {
        out[f] = ((counts[f] * 255) / max_cnt).min(255) as u8;
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderBg {
    Transparent,
    SolidDark(u8, u8, u8),
    Checkerboard,
}

/// Fast pure-integer particle rasterizer supporting `SoftGlow`, `Spark`, `Star`, `PixelSquare`,
/// and both `Additive` and `Alpha` blend modes into an `RgbaImage` of size `out_w x out_h`.
pub fn render_snapshot_rgba(
    snap: &SimSnapshot,
    cfg: &EmitterConfig,
    out_w: u32,
    out_h: u32,
    bg: RenderBg,
) -> RgbaImage {
    let w = out_w.max(1) as usize;
    let h = out_h.max(1) as usize;
    let n = w * h;

    // Separate channel accumulators on heap for clean, artifact-free additive & alpha blending
    let mut acc_r = vec![0u16; n];
    let mut acc_g = vec![0u16; n];
    let mut acc_b = vec![0u16; n];
    let mut acc_a = vec![0u16; n];

    match bg {
        RenderBg::Transparent => {}
        RenderBg::SolidDark(r, g, b) => {
            acc_r.fill(r as u16);
            acc_g.fill(g as u16);
            acc_b.fill(b as u16);
            acc_a.fill(255);
        }
        RenderBg::Checkerboard => {
            // Sleek dark VFX checkerboard (16px tiles)
            for y in 0..h {
                let row = y * w;
                let ty = (y >> 4) & 1;
                for x in 0..w {
                    let is_alt = (((x >> 4) & 1) ^ ty) != 0;
                    let (r, g, b) = if is_alt { (26u16, 30u16, 44u16) } else { (18u16, 21u16, 33u16) };
                    acc_r[row + x] = r;
                    acc_g[row + x] = g;
                    acc_b[row + x] = b;
                    acc_a[row + x] = 255;
                }
            }
        }
    }

    let wi = out_w as i32;
    let hi = out_h as i32;
    let transparent_bg = bg == RenderBg::Transparent;

    for p in &snap.particles {
        let t_u8 = (((p.age.max(0) as u32) * 255) / (p.max_age.max(1) as u32)).min(255) as u8;
        let rgb = eval_color_ramp(t_u8, cfg.color_birth, cfg.color_mid, cfg.color_death);
        let base_a = life_alpha(t_u8) as u32;
        if base_a == 0 {
            continue;
        }

        // Map logical Q8 coords (0..256<<8) into output pixel space
        let cx = ((p.x as i64 * wi as i64) >> (FP_SHIFT + 8)) as i32;
        let cy = ((p.y as i64 * hi as i64) >> (FP_SHIFT + 8)) as i32;

        // Interpolate radius in stage pixels then scale to output dimensions
        let r_stage = p.size_start + (((p.size_end - p.size_start) * t_u8 as i32) / 255);
        let rad = ((r_stage * wi.min(hi)) / STAGE_SIM_SIZE).max(1);

        // Precompute direction vector for velocity-aligned Spark streaks (Q8 unit vector)
        let (dir_x, dir_y, spark_len) = if cfg.particle_shape == ParticleShape::Spark {
            let vmag = isqrt_u32(((p.vx as i64 * p.vx as i64 + p.vy as i64 * p.vy as i64) >> 8).max(1) as u32)
                .max(1) as i32;
            // vx is Q8, vmag is Q4 -> (vx << 4) / vmag is Q8 unit
            let ux = ((p.vx << 4) / vmag).clamp(-256, 256);
            let uy = ((p.vy << 4) / vmag).clamp(-256, 256);
            let len = (rad * 2 + 2).max(4);
            (ux, uy, len)
        } else {
            (256, 0, rad)
        };

        let bound = match cfg.particle_shape {
            ParticleShape::Spark => spark_len + 1,
            ParticleShape::Star => rad + 2,
            _ => rad,
        };

        let x0 = (cx - bound).max(0);
        let x1 = (cx + bound).min(wi - 1);
        let y0 = (cy - bound).max(0);
        let y1 = (cy + bound).min(hi - 1);
        if x0 > x1 || y0 > y1 {
            continue;
        }

        let r2 = (rad * rad).max(1);
        let pr = rgb[0] as u32;
        let pg = rgb[1] as u32;
        let pb = rgb[2] as u32;

        for py in y0..=y1 {
            let dy = py - cy;
            let row = (py as usize) * w;
            for px in x0..=x1 {
                let dx = px - cx;

                // Pure-integer shape mask intensity `0..=255`
                let mask: u32 = match cfg.particle_shape {
                    ParticleShape::SoftGlow => {
                        let d2 = dx * dx + dy * dy;
                        if d2 >= r2 {
                            0
                        } else {
                            let inv = ((r2 - d2) * 255) / r2;
                            // Smooth quadratic falloff: crisp incandescent core + silky halo
                            ((inv * inv) >> 8) as u32
                        }
                    }
                    ParticleShape::Spark => {
                        // Project (dx, dy) onto velocity axis (along) and normal axis (perp)
                        let along = (dx * dir_x + dy * dir_y) >> 8;
                        let perp = (dx * (-dir_y) + dy * dir_x) >> 8;
                        let half_w = (rad / 3).max(1);
                        let abs_a = along.abs();
                        let abs_p = perp.abs();
                        if abs_a > spark_len || abs_p > half_w + 1 {
                            0
                        } else {
                            let fa = ((spark_len - abs_a) * 255) / spark_len.max(1);
                            let fp = ((half_w + 1 - abs_p) * 255) / (half_w + 1);
                            ((fa * fp) >> 8) as u32
                        }
                    }
                    ParticleShape::Star => {
                        let ax = dx.abs();
                        let ay = dy.abs();
                        let d2 = dx * dx + dy * dy;
                        if d2 >= (bound * bound).max(1) {
                            0
                        } else {
                            // 4-point diamond flare along axes + bright center core
                            let core_r2 = (r2 / 2).max(2);
                            let core = if d2 < core_r2 {
                                (((core_r2 - d2) * 255) / core_r2) as u32
                            } else {
                                0
                            };
                            let flare_h = if ay <= (rad / 4).max(1) && ax <= bound {
                                let fx = ((bound - ax) * 230) / bound.max(1);
                                let fy = (((rad / 4).max(1) + 1 - ay) * 255) / ((rad / 4).max(1) + 1);
                                ((fx * fy) >> 8) as u32
                            } else {
                                0
                            };
                            let flare_v = if ax <= (rad / 4).max(1) && ay <= bound {
                                let fy = ((bound - ay) * 230) / bound.max(1);
                                let fx = (((rad / 4).max(1) + 1 - ax) * 255) / ((rad / 4).max(1) + 1);
                                ((fx * fy) >> 8) as u32
                            } else {
                                0
                            };
                            core.max(flare_h).max(flare_v)
                        }
                    }
                    ParticleShape::PixelSquare => {
                        let ax = dx.abs();
                        let ay = dy.abs();
                        if ax > rad || ay > rad {
                            0
                        } else if ax <= rad / 2 && ay <= rad / 2 {
                            255
                        } else {
                            195
                        }
                    }
                };

                if mask == 0 {
                    continue;
                }

                let eff_a = ((mask * base_a) >> 8).min(255);
                if eff_a == 0 {
                    continue;
                }

                let idx = row + (px as usize);
                match cfg.blend_mode {
                    BlendMode::Additive => {
                        // Scale additive energy slightly so overlapping fire builds rich white-gold bloom
                        let add_r = (pr * eff_a * 210) >> 16;
                        let add_g = (pg * eff_a * 210) >> 16;
                        let add_b = (pb * eff_a * 210) >> 16;
                        acc_r[idx] = (acc_r[idx] as u32 + add_r).min(255) as u16;
                        acc_g[idx] = (acc_g[idx] as u32 + add_g).min(255) as u16;
                        acc_b[idx] = (acc_b[idx] as u32 + add_b).min(255) as u16;
                        if transparent_bg {
                            let da = acc_a[idx] as u32;
                            let na = da + (((255 - da) * eff_a) >> 8);
                            let lum = acc_r[idx].max(acc_g[idx]).max(acc_b[idx]) as u32;
                            acc_a[idx] = na.max(lum).min(255) as u16;
                        }
                    }
                    BlendMode::Alpha => {
                        if transparent_bg {
                            let da = acc_a[idx] as u32;
                            let inv = 255 - eff_a;
                            let out_a = eff_a + ((da * inv + 127) / 255);
                            if out_a > 0 {
                                let nr = (pr * eff_a + (acc_r[idx] as u32 * da * inv) / 255) / out_a;
                                let ng = (pg * eff_a + (acc_g[idx] as u32 * da * inv) / 255) / out_a;
                                let nb = (pb * eff_a + (acc_b[idx] as u32 * da * inv) / 255) / out_a;
                                acc_r[idx] = nr.min(255) as u16;
                                acc_g[idx] = ng.min(255) as u16;
                                acc_b[idx] = nb.min(255) as u16;
                                acc_a[idx] = out_a.min(255) as u16;
                            }
                        } else {
                            let inv = 255 - eff_a;
                            acc_r[idx] = ((pr * eff_a + acc_r[idx] as u32 * inv + 127) / 255) as u16;
                            acc_g[idx] = ((pg * eff_a + acc_g[idx] as u32 * inv + 127) / 255) as u16;
                            acc_b[idx] = ((pb * eff_a + acc_b[idx] as u32 * inv + 127) / 255) as u16;
                        }
                    }
                }
            }
        }
    }

    let mut pixels = Vec::with_capacity(n);
    for i in 0..n {
        pixels.push(RgbaImage::pack(
            acc_r[i] as u8,
            acc_g[i] as u8,
            acc_b[i] as u8,
            acc_a[i] as u8,
        ));
    }
    RgbaImage {
        width: out_w,
        height: out_h,
        pixels,
    }
}
