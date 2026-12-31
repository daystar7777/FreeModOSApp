//! ParticleStudio — Document state, 24-level Undo/Redo, cached stage framebuffer,
//! deterministic playback, and real game-dev exports (Animated GIF89a, 6x4 PNG spritesheet,
//! single-frame RGBA PNG, and round-trip `.emitter.json`).

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::{encode_animated_gif, encode_png, FsBackend, RgbaImage};

/// Monotonic millisecond timestamp on FreeModOS bare-metal; deterministic `0` on host.
#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

use crate::layout::{STAGE_DRAW_H, STAGE_DRAW_W};
use crate::math::{fnv1a_mix_u32, xorshift32};
use crate::model::{
    from_emitter_json, to_emitter_json, BlendMode, ColorThemeId, EmitterConfig, EmitterJsonDoc,
    EmitterShape, FocusField, ParamId, ParticleShape, PresetId, DEFAULT_FRAME, FRAME_COUNT,
    STAGE_SIM_SIZE,
};
use crate::sim::{compute_frame_activity, render_snapshot_rgba, simulate_frame, RenderBg};

pub const MAX_UNDO: usize = 24;

pub const DEFAULT_CONFIG_PATH: &str = "/home/vfx.emitter.json";
pub const DEFAULT_GIF_PATH: &str = "/home/vfx_preview.gif";
pub const DEFAULT_SHEET_PATH: &str = "/home/vfx_sheet.png";
pub const DEFAULT_FRAME_PATH: &str = "/home/vfx_frame.png";

pub const SHEET_COLS: u32 = 6;
pub const SHEET_ROWS: u32 = 4;
pub const SHEET_CELL_SIZE: u32 = 64;
pub const GIF_DIM: u32 = 128;
pub const FRAME_PNG_DIM: u32 = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
struct UndoEntry {
    preset: PresetId,
    config: EmitterConfig,
}

pub struct ParticleDocument {
    pub preset: PresetId,
    pub config: EmitterConfig,
    pub current_frame: usize,
    pub fps: u8,
    pub playing: bool,
    pub loop_playback: bool,
    pub checker_bg: bool,
    pub dirty: bool,
    pub focus: FocusField,
    pub config_path: String,
    pub status: String,
    pub sem_log: SemanticLogger,

    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,

    // Cached stage framebuffer + per-frame activity strip
    stage_cache_key: u64,
    activity_cache_key: u64,
    stage_img: RgbaImage,
    stage_particle_count: usize,
    frame_activity: [u8; FRAME_COUNT],
}

impl ParticleDocument {
    /// Opens PAUSED on peak visual **Frame 12 of 24** (`current_frame = 11`) of `Fire & Embers`.
    pub fn new() -> Self {
        let preset = PresetId::FireEmbers;
        let config = EmitterConfig::preset(preset);
        let stage_img = RgbaImage::new(STAGE_DRAW_W, STAGE_DRAW_H, 0xFF12_1521)
            .expect("valid stage dimensions");
        let mut doc = Self {
            preset,
            config,
            current_frame: DEFAULT_FRAME,
            fps: 24,
            playing: false,
            loop_playback: true,
            checker_bg: true,
            dirty: false,
            focus: FocusField::None,
            config_path: String::from(DEFAULT_CONFIG_PATH),
            status: String::from(
                "Fire & Embers (Frame 12/24) — Click stage to move emitter, Space to play",
            ),
            sem_log: SemanticLogger::new("particlestudio"),
            undo_stack: Vec::with_capacity(MAX_UNDO),
            redo_stack: Vec::with_capacity(MAX_UNDO),
            stage_cache_key: 0,
            activity_cache_key: 0,
            stage_img,
            stage_particle_count: 0,
            frame_activity: [0u8; FRAME_COUNT],
        };
        doc.ensure_stage_cached();
        doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "particlestudio",
            &format!(
                "preset={} frame={}/{} particles={}",
                doc.preset.as_json(),
                doc.current_frame + 1,
                FRAME_COUNT,
                doc.stage_particle_count
            ),
        );
        doc
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoEntry {
            preset: self.preset,
            config: self.config.clone(),
        });
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(UndoEntry {
            preset: self.preset,
            config: self.config.clone(),
        });
        self.preset = prev.preset;
        self.config = prev.config;
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!(
            "Undo ({} remaining) — {}",
            self.undo_stack.len(),
            self.preset.name()
        );
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoEntry {
            preset: self.preset,
            config: self.config.clone(),
        });
        self.preset = next.preset;
        self.config = next.config;
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!(
            "Redo ({} remaining) — {}",
            self.redo_stack.len(),
            self.preset.name()
        );
        true
    }

    fn compute_stage_key(&self) -> u64 {
        let mut h = self.config.fingerprint();
        fnv1a_mix_u32(&mut h, self.current_frame as u32);
        fnv1a_mix_u32(&mut h, self.checker_bg as u32);
        if h == 0 { 1 } else { h }
    }

    /// Re-simulate & rasterize into the cached framebuffer ONLY when config/frame/bg changed.
    pub fn ensure_stage_cached(&mut self) {
        let cfg_fp = self.config.fingerprint();
        if self.activity_cache_key != cfg_fp {
            self.frame_activity = compute_frame_activity(&self.config);
            self.activity_cache_key = cfg_fp;
        }
        let skey = self.compute_stage_key();
        if self.stage_cache_key != skey {
            let snap = simulate_frame(&self.config, self.current_frame);
            self.stage_particle_count = snap.particles.len();
            let bg = if self.checker_bg {
                RenderBg::Checkerboard
            } else {
                RenderBg::SolidDark(14, 16, 26)
            };
            self.stage_img = render_snapshot_rgba(&snap, &self.config, STAGE_DRAW_W, STAGE_DRAW_H, bg);
            self.stage_cache_key = skey;
        }
    }

    pub fn stage_image(&mut self) -> &RgbaImage {
        self.ensure_stage_cached();
        &self.stage_img
    }

    pub fn particle_count(&mut self) -> usize {
        self.ensure_stage_cached();
        self.stage_particle_count
    }

    pub fn frame_activity(&mut self) -> &[u8; FRAME_COUNT] {
        self.ensure_stage_cached();
        &self.frame_activity
    }

    // ========================================================================
    // Emitter & Timeline Mutations
    // ========================================================================

    pub fn select_preset(&mut self, id: PresetId) {
        self.push_undo();
        self.preset = id;
        self.config = EmitterConfig::preset(id);
        self.current_frame = DEFAULT_FRAME;
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!(
            "Loaded preset: {} ({} particles on Frame {}/{})",
            id.name(),
            self.stage_particle_count,
            self.current_frame + 1,
            FRAME_COUNT
        );
    }

    pub fn set_emitter_shape(&mut self, shape: EmitterShape) {
        if self.config.emitter_shape == shape {
            return;
        }
        self.push_undo();
        self.config.emitter_shape = shape;
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!("Emitter Shape: {}", shape.name());
    }

    pub fn set_particle_shape(&mut self, shape: ParticleShape) {
        if self.config.particle_shape == shape {
            return;
        }
        self.push_undo();
        self.config.particle_shape = shape;
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!("Particle Shape: {}", shape.name());
    }

    pub fn set_blend_mode(&mut self, mode: BlendMode) {
        if self.config.blend_mode == mode {
            return;
        }
        self.push_undo();
        self.config.blend_mode = mode;
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!("Blend Mode: {}", mode.name());
    }

    pub fn set_color_theme(&mut self, theme: ColorThemeId) {
        self.push_undo();
        self.config.apply_color_theme(theme);
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!("Color Ramp: {}", theme.full_name());
    }

    pub fn nudge_param(&mut self, param: ParamId, dir: i32) {
        let (_, _, step) = param.bounds_step();
        let cur = self.config.get_param(param);
        let next = cur + dir * step;
        self.set_param_with_undo(param, next, true);
    }

    pub fn set_param_with_undo(&mut self, param: ParamId, val: i32, record_undo: bool) {
        let old = self.config.get_param(param);
        let mut probe = self.config.clone();
        probe.set_param(param, val);
        let clamped = probe.get_param(param);
        if clamped == old {
            return;
        }
        if record_undo {
            self.push_undo();
        }
        self.config.set_param(param, clamped);
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!("{}: {}", param.name(), param.format_value(clamped));
    }

    pub fn set_origin(&mut self, ox: i32, oy: i32, record_undo: bool) {
        let nx = ox.clamp(0, STAGE_SIM_SIZE - 1);
        let ny = oy.clamp(0, STAGE_SIM_SIZE - 1);
        if nx == self.config.origin_x && ny == self.config.origin_y {
            return;
        }
        if record_undo {
            self.push_undo();
        }
        self.config.origin_x = nx;
        self.config.origin_y = ny;
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!("Emitter Origin: ({nx}, {ny})");
    }

    pub fn reseed(&mut self) {
        self.push_undo();
        let mut s = self.config.seed;
        let next = xorshift32(&mut s).wrapping_add(0x9E37_79B9);
        self.config.seed = if next == 0 { 0x1357_9BDF } else { next };
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!("Reseeded emitter: #{:08X}", self.config.seed);
    }

    pub fn toggle_checker_bg(&mut self) {
        self.checker_bg = !self.checker_bg;
        self.ensure_stage_cached();
        self.status = format!(
            "Stage Background: {}",
            if self.checker_bg { "Checkerboard" } else { "Pitch Dark" }
        );
    }

    pub fn select_frame(&mut self, frame: usize) {
        let f = frame.min(FRAME_COUNT - 1);
        self.current_frame = f;
        self.ensure_stage_cached();
        self.status = format!(
            "Frame {}/{} ({} active particles)",
            f + 1,
            FRAME_COUNT,
            self.stage_particle_count
        );
    }

    pub fn prev_frame(&mut self) {
        let f = if self.current_frame == 0 {
            FRAME_COUNT - 1
        } else {
            self.current_frame - 1
        };
        self.select_frame(f);
    }

    pub fn next_frame(&mut self) {
        let f = (self.current_frame + 1) % FRAME_COUNT;
        self.select_frame(f);
    }

    pub fn toggle_play(&mut self) {
        self.set_playing(!self.playing);
    }

    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        self.status = if self.playing {
            format!("Playing {} FPS ({})", self.fps, if self.loop_playback { "Loop" } else { "Once" })
        } else {
            format!("Paused at Frame {}/{}", self.current_frame + 1, FRAME_COUNT)
        };
    }

    pub fn set_seed(&mut self, seed: u32) {
        self.push_undo();
        self.config.seed = if seed == 0 { 1 } else { seed };
        self.dirty = true;
        self.ensure_stage_cached();
        self.status = format!("Seed set: #{:08X}", self.config.seed);
    }

    pub fn set_checker_bg(&mut self, checker: bool) {
        if self.checker_bg != checker {
            self.checker_bg = checker;
            self.ensure_stage_cached();
        }
        self.status = format!(
            "Stage Background: {}",
            if self.checker_bg { "Checkerboard" } else { "Pitch Dark" }
        );
    }

    pub fn cached_particle_count(&self) -> usize {
        self.stage_particle_count
    }

    pub fn set_fps(&mut self, fps: u8) {
        self.fps = if fps <= 12 { 12 } else { 24 };
        self.status = format!("Playback speed: {} FPS", self.fps);
    }

    pub fn toggle_loop(&mut self) {
        self.loop_playback = !self.loop_playback;
        self.status = format!(
            "Loop Playback: {}",
            if self.loop_playback { "ON" } else { "OFF" }
        );
    }

    /// Advance one frame during playback; returns `true` if the frame changed.
    pub fn step_playback(&mut self) -> bool {
        if !self.playing {
            return false;
        }
        if self.current_frame + 1 < FRAME_COUNT {
            self.current_frame += 1;
            self.ensure_stage_cached();
            true
        } else if self.loop_playback {
            self.current_frame = 0;
            self.ensure_stage_cached();
            true
        } else {
            self.playing = false;
            self.status = String::from("Playback finished at Frame 24/24");
            true
        }
    }

    /// Parse text commands sent via `OP_SEMANTIC_ACT` `SetValue` on `NID_STAGE`.
    pub fn exec_stage_command(&mut self, cmd: &str) -> Result<(), String> {
        let trimmed = cmd.trim();
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.is_empty() {
            return Err(String::from("Empty stage command"));
        }
        match parts[0] {
            "origin" if parts.len() >= 3 => {
                let x = parts[1].parse::<i32>().map_err(|_| String::from("Bad origin X"))?;
                let y = parts[2].parse::<i32>().map_err(|_| String::from("Bad origin Y"))?;
                self.set_origin(x, y, true);
                Ok(())
            }
            "frame" if parts.len() >= 2 => {
                let f1 = parts[1].parse::<usize>().map_err(|_| String::from("Bad frame"))?;
                if f1 == 0 || f1 > FRAME_COUNT {
                    return Err(String::from("Frame must be 1..=24"));
                }
                self.select_frame(f1 - 1);
                Ok(())
            }
            "preset" if parts.len() >= 2 => {
                let rest = trimmed[parts[0].len()..].trim();
                let pid = PresetId::from_str_id(rest)
                    .ok_or_else(|| format!("Unknown preset: {rest}"))?;
                self.select_preset(pid);
                Ok(())
            }
            "seed" if parts.len() >= 2 => {
                let s = parts[1].parse::<u32>().map_err(|_| String::from("Bad seed"))?;
                self.set_seed(s);
                Ok(())
            }
            "center" => {
                self.set_origin(128, 128, true);
                Ok(())
            }
            "bg" => {
                let mode = parts.get(1).copied().unwrap_or("toggle");
                if mode.eq_ignore_ascii_case("checker") {
                    self.set_checker_bg(true);
                    Ok(())
                } else if mode.eq_ignore_ascii_case("dark") {
                    self.set_checker_bg(false);
                    Ok(())
                } else if mode.eq_ignore_ascii_case("toggle") {
                    self.toggle_checker_bg();
                    Ok(())
                } else {
                    Err(format!("Unknown bg mode: {mode}"))
                }
            }
            _ => Err(format!("Unsupported stage command: {trimmed}")),
        }
    }

    // ========================================================================
    // Real Game-Dev Exports & Round-Trip `.emitter.json` I/O (`studio-io`)
    // ========================================================================

    pub fn save_config_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let path = if self.config_path.trim().is_empty() {
            String::from(DEFAULT_CONFIG_PATH)
        } else {
            self.config_path.clone()
        };
        let payload = to_emitter_json(&EmitterJsonDoc {
            preset: self.preset,
            fps: self.fps,
            loop_playback: self.loop_playback,
            config: self.config.clone(),
        });
        let ts = now_ms();
        if let Err(e) = fs.write_file(&path, payload.as_bytes()) {
            self.sem_log.log_error(ts, 10, "emitter.save", &path, &e);
            return Err(e);
        }
        self.dirty = false;
        self.status = format!("Saved emitter JSON ({} B) -> {}", payload.len(), path);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "emitter.save",
            &path,
            &format!("{}B preset={}", payload.len(), self.preset.as_json()),
        );
        Ok(payload.len())
    }

    pub fn load_config_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let path = if self.config_path.trim().is_empty() {
            String::from(DEFAULT_CONFIG_PATH)
        } else {
            self.config_path.clone()
        };
        let ts = now_ms();
        let raw = match fs.read_file(&path, 256 * 1024) {
            Ok(r) => r,
            Err(e) => {
                self.sem_log.log_error(ts, 11, "emitter.load", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&raw) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 JSON");
                self.sem_log.log_error(ts, 11, "emitter.load", &path, &err);
                return Err(err);
            }
        };
        let loaded = match from_emitter_json(text) {
            Ok(l) => l,
            Err(e) => {
                self.sem_log.log_error(ts, 11, "emitter.load", &path, &e);
                return Err(e);
            }
        };
        self.push_undo();
        self.preset = loaded.preset;
        self.fps = loaded.fps;
        self.loop_playback = loaded.loop_playback;
        self.config = loaded.config;
        self.dirty = false;
        self.ensure_stage_cached();
        self.status = format!("Loaded emitter JSON <- {} ({})", path, self.preset.name());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "emitter.load",
            &path,
            &format!("preset={}", self.preset.as_json()),
        );
        Ok(())
    }

    /// Export 24-frame looping Animated GIF89a (`128x128`) to `/home/vfx_preview.gif`.
    pub fn export_gif_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let mut rendered = Vec::with_capacity(FRAME_COUNT);
        for f in 0..FRAME_COUNT {
            let snap = simulate_frame(&self.config, f);
            let img = render_snapshot_rgba(
                &snap,
                &self.config,
                GIF_DIM,
                GIF_DIM,
                RenderBg::SolidDark(14, 16, 26),
            );
            rendered.push(img);
        }
        let delay_cs: u16 = if self.fps <= 12 { 8 } else { 4 };
        let refs: Vec<(&RgbaImage, u16)> = rendered.iter().map(|img| (img, delay_cs)).collect();
        let bytes = encode_animated_gif(&refs, self.loop_playback);
        let ts = now_ms();
        if bytes.is_empty() {
            let err = String::from("GIF encoder produced empty output");
            self.sem_log.log_error(ts, 12, "export.gif", DEFAULT_GIF_PATH, &err);
            return Err(err);
        }
        if let Err(e) = fs.write_file(DEFAULT_GIF_PATH, &bytes) {
            self.sem_log.log_error(ts, 12, "export.gif", DEFAULT_GIF_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Exported {}f GIF89a ({} KB) -> {}",
            FRAME_COUNT,
            (bytes.len() + 512) / 1024,
            DEFAULT_GIF_PATH
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.gif",
            DEFAULT_GIF_PATH,
            &format!("{}B {}f", bytes.len(), FRAME_COUNT),
        );
        Ok(bytes.len())
    }

    /// Build the 6×4 RGBA PNG spritesheet (`384 x 256`, 24 frames of `64 x 64`) in memory.
    pub fn build_spritesheet_image(&self) -> RgbaImage {
        let sheet_w = SHEET_COLS * SHEET_CELL_SIZE;
        let sheet_h = SHEET_ROWS * SHEET_CELL_SIZE;
        let mut sheet = RgbaImage::new(sheet_w, sheet_h, 0).expect("valid spritesheet dimensions");
        for f in 0..FRAME_COUNT {
            let col = (f as u32) % SHEET_COLS;
            let row = (f as u32) / SHEET_COLS;
            let ox = col * SHEET_CELL_SIZE;
            let oy = row * SHEET_CELL_SIZE;
            let snap = simulate_frame(&self.config, f);
            let cell = render_snapshot_rgba(
                &snap,
                &self.config,
                SHEET_CELL_SIZE,
                SHEET_CELL_SIZE,
                RenderBg::Transparent,
            );
            for y in 0..SHEET_CELL_SIZE {
                for x in 0..SHEET_CELL_SIZE {
                    sheet.set(ox + x, oy + y, cell.get(x, y));
                }
            }
        }
        sheet
    }

    /// Export game-ready 6×4 RGBA PNG spritesheet (`384x256`) to `/home/vfx_sheet.png`.
    pub fn export_spritesheet_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let sheet = self.build_spritesheet_image();
        let bytes = encode_png(&sheet);
        let ts = now_ms();
        if let Err(e) = fs.write_file(DEFAULT_SHEET_PATH, &bytes) {
            self.sem_log.log_error(ts, 13, "export.sheet", DEFAULT_SHEET_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Exported 6x4 PNG Sheet ({}x{}, {} KB) -> {}",
            sheet.width,
            sheet.height,
            (bytes.len() + 512) / 1024,
            DEFAULT_SHEET_PATH
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.sheet",
            DEFAULT_SHEET_PATH,
            &format!("{}B {}x{}", bytes.len(), sheet.width, sheet.height),
        );
        Ok(bytes.len())
    }

    /// Export the active single frame as a crisp `256x256` RGBA PNG to `/home/vfx_frame.png`.
    pub fn export_frame_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let snap = simulate_frame(&self.config, self.current_frame);
        let img = render_snapshot_rgba(
            &snap,
            &self.config,
            FRAME_PNG_DIM,
            FRAME_PNG_DIM,
            RenderBg::Transparent,
        );
        let bytes = encode_png(&img);
        let ts = now_ms();
        if let Err(e) = fs.write_file(DEFAULT_FRAME_PATH, &bytes) {
            self.sem_log.log_error(ts, 14, "export.png", DEFAULT_FRAME_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Exported Frame {} PNG ({}x{}, {} KB) -> {}",
            self.current_frame + 1,
            img.width,
            img.height,
            (bytes.len() + 512) / 1024,
            DEFAULT_FRAME_PATH
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.png",
            DEFAULT_FRAME_PATH,
            &format!("{}B f={}", bytes.len(), self.current_frame + 1),
        );
        Ok(bytes.len())
    }
}
