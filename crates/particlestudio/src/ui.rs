//! ParticleStudio — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! stack safety, zero text clipping (`uitk::fonts::text_width` truncation), fast cached
//! stage framebuffer blit, interactive parameter gauges, and 24-frame VFX scrubber.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{pack_pixel, Color, Font8x16, Rect, SurfaceMut};
use studio_io::{NativeFs, RgbaImage};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, WS_VISIBLE,
};

use crate::engine::{now_ms, ParticleDocument};
use crate::layout::{
    self, UiTarget, LEFT_PANEL_RECT, RIGHT_PANEL_RECT, STAGE_RECT, STATUS_RECT, TIMELINE_RECT,
    TOOLBAR_RECT, VIEWPORT_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::math::eval_color_ramp;
use crate::model::{
    format_hex_rgb, BlendMode, ColorThemeId, EmitterShape, FocusField, ParamId, ParticleShape,
    PresetId, FRAME_COUNT,
};
use crate::semantic::{
    self, NID_APP_CTL, NID_BLEND_MODE_BASE, NID_COLOR_THEME_BASE, NID_EMITTER_SHAPE_BASE,
    NID_EXPORT_GIF, NID_EXPORT_PNG, NID_EXPORT_SHEET, NID_FPS_12, NID_FPS_24, NID_FRAME_BASE,
    NID_LOAD, NID_LOOP, NID_NEXT_FRAME, NID_PARAM_DEC_BASE, NID_PARAM_INC_BASE,
    NID_PARAM_SLIDER_BASE, NID_PARTICLE_SHAPE_BASE, NID_PATH_INPUT, NID_PLAY_PAUSE,
    NID_PRESET_BASE, NID_PREV_FRAME, NID_REDO, NID_RESEED, NID_SAVE, NID_STAGE,
    NID_TIMELINE_SCROLL, NID_UNDO,
};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Window(i32, i32),
    StageOrigin,
    ParamSlider(ParamId),
    Scrubber,
}

pub struct App {
    doc: ParticleDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    drag: DragMode,
    next_frame_ns: u64,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let doc = ParticleDocument::new();
        let now = syscall::clock_ns();
        let interval = Self::fps_interval_ns(doc.fps);
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            drag: DragMode::None,
            next_frame_ns: now.saturating_add(interval),
            semantic_hash: 0,
        }
    }

    #[inline]
    fn fps_interval_ns(fps: u8) -> u64 {
        if fps <= 12 {
            83_333_333
        } else {
            41_666_666
        }
    }

    fn reset_playback_timer(&mut self) {
        let now = syscall::clock_ns();
        self.next_frame_ns = now.saturating_add(Self::fps_interval_ns(self.doc.fps));
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "particlestudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    // ========================================================================
    // Measured Zero-Overflow Text Helpers (`uitk::fonts::text_width`)
    // ========================================================================

    fn fit_text_string(weight: Weight, px: u16, max_w: i32, text: &str) -> String {
        if max_w <= 0 || text.is_empty() {
            return String::new();
        }
        if fonts::text_width(weight, px, text) <= max_w {
            return String::from(text);
        }
        let ell = "..";
        let ell_w = fonts::text_width(weight, px, ell);
        if ell_w >= max_w {
            return String::new();
        }
        let mut best = 0usize;
        for (idx, ch) in text.char_indices() {
            let end = idx + ch.len_utf8();
            let candidate = &text[..end];
            if fonts::text_width(weight, px, candidate) + ell_w <= max_w {
                best = end;
            } else {
                break;
            }
        }
        let mut out = String::with_capacity(best + 2);
        out.push_str(&text[..best]);
        out.push_str(ell);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        x: i32,
        y: i32,
        max_w: i32,
        text: &str,
        color: Color,
        clip: Rect,
    ) {
        if max_w <= 0 || text.is_empty() {
            return;
        }
        let fitted = Self::fit_text_string(weight, px, max_w, text);
        if fitted.is_empty() {
            return;
        }
        let sub_clip = clip.intersect(Rect::from_xywh(x, clip.top, max_w, clip.height()));
        if !sub_clip.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, x, y, &fitted, color, sub_clip);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_centered_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        rect: Rect,
        text: &str,
        color: Color,
    ) {
        let avail = (rect.width() - 6).max(0);
        let fitted = Self::fit_text_string(weight, px, avail, text);
        if fitted.is_empty() {
            return;
        }
        let tw = fonts::text_width(weight, px, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let line_h = px as i32 + 2;
        let ty = rect.top + ((rect.height() - line_h) / 2).max(0);
        fonts::draw_text(surf, &self.font, weight, px, tx, ty, &fitted, color, rect);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_right_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        right_x: i32,
        y: i32,
        max_w: i32,
        text: &str,
        color: Color,
        clip: Rect,
    ) {
        if max_w <= 0 || text.is_empty() {
            return;
        }
        let fitted = Self::fit_text_string(weight, px, max_w, text);
        if fitted.is_empty() {
            return;
        }
        let tw = fonts::text_width(weight, px, &fitted);
        let tx = (right_x - tw).max(right_x - max_w);
        let sub_clip = clip.intersect(Rect::from_xywh(
            right_x - max_w,
            clip.top,
            max_w,
            clip.height(),
        ));
        if !sub_clip.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, tx, y, &fitted, color, sub_clip);
        }
    }

    // ========================================================================
    // Event Handling
    // ========================================================================

    fn handle_click(&mut self, target: UiTarget, px: i32, py: i32) {
        let ts = now_ms();
        self.doc.focus = FocusField::None;
        match target {
            UiTarget::SaveConfig => {
                if let Err(e) = self.doc.save_config_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_SAVE, "save", "Emitter JSON", "ok");
                }
            }
            UiTarget::LoadConfig => {
                if let Err(e) = self.doc.load_config_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_LOAD, "load", "Emitter JSON", "ok");
                }
            }
            UiTarget::ExportGif => {
                if let Err(e) = self.doc.export_gif_to_fs(&mut self.fs) {
                    self.doc.status = format!("GIF export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_GIF, "export", "GIF89a", "ok");
                }
            }
            UiTarget::ExportSheet => {
                if let Err(e) = self.doc.export_spritesheet_to_fs(&mut self.fs) {
                    self.doc.status = format!("Sheet export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_SHEET, "export", "6x4 Spritesheet", "ok");
                }
            }
            UiTarget::ExportPng => {
                if let Err(e) = self.doc.export_frame_png_to_fs(&mut self.fs) {
                    self.doc.status = format!("PNG export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_PNG, "export", "Frame PNG", "ok");
                }
            }
            UiTarget::Undo => {
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "Emitter", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "Emitter", &st);
            }
            UiTarget::Preset(i) => {
                if let Some(pid) = PresetId::from_index(i) {
                    self.doc.select_preset(pid);
                    self.doc.sem_log.log_human(ts, NID_PRESET_BASE + i as u32, "preset", pid.name(), pid.as_json());
                }
            }
            UiTarget::EmitterShape(i) => {
                if let Some(&sh) = EmitterShape::ALL.get(i) {
                    self.doc.set_emitter_shape(sh);
                    self.doc.sem_log.log_human(ts, NID_EMITTER_SHAPE_BASE + i as u32, "emitter", sh.name(), sh.as_json());
                }
            }
            UiTarget::ParticleShape(i) => {
                if let Some(&sh) = ParticleShape::ALL.get(i) {
                    self.doc.set_particle_shape(sh);
                    self.doc.sem_log.log_human(ts, NID_PARTICLE_SHAPE_BASE + i as u32, "shape", sh.name(), sh.as_json());
                }
            }
            UiTarget::BlendMode(i) => {
                if let Some(&bm) = BlendMode::ALL.get(i) {
                    self.doc.set_blend_mode(bm);
                    self.doc.sem_log.log_human(ts, NID_BLEND_MODE_BASE + i as u32, "blend", bm.name(), bm.as_json());
                }
            }
            UiTarget::ColorTheme(i) => {
                if let Some(th) = ColorThemeId::from_index(i) {
                    self.doc.set_color_theme(th);
                    self.doc.sem_log.log_human(ts, NID_COLOR_THEME_BASE + i as u32, "theme", th.full_name(), th.name());
                }
            }
            UiTarget::ParamDec(i) => {
                if let Some(param) = ParamId::from_index(i) {
                    self.doc.nudge_param(param, -1);
                    let v = param.format_value(self.doc.config.get_param(param));
                    self.doc.sem_log.log_human(ts, NID_PARAM_DEC_BASE + i as u32, "param.dec", param.name(), &v);
                }
            }
            UiTarget::ParamInc(i) => {
                if let Some(param) = ParamId::from_index(i) {
                    self.doc.nudge_param(param, 1);
                    let v = param.format_value(self.doc.config.get_param(param));
                    self.doc.sem_log.log_human(ts, NID_PARAM_INC_BASE + i as u32, "param.inc", param.name(), &v);
                }
            }
            UiTarget::ParamBar(i) => {
                if let Some(param) = ParamId::from_index(i) {
                    let v = layout::bar_x_to_param_value(param, px);
                    self.doc.set_param_with_undo(param, v, true);
                    self.drag = DragMode::ParamSlider(param);
                    let vs = param.format_value(self.doc.config.get_param(param));
                    self.doc.sem_log.log_human(ts, NID_PARAM_SLIDER_BASE + i as u32, "slider", param.name(), &vs);
                }
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::ConfigPath;
                self.doc.status = String::from("Editing emitter path — press Enter to save");
                self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "focus", "Config Path", "editing");
            }
            UiTarget::PrevFrame => {
                self.doc.prev_frame();
                let f = self.doc.current_frame + 1;
                self.doc.sem_log.log_human(ts, NID_PREV_FRAME, "frame", "Timeline", &format!("F{f}"));
            }
            UiTarget::PlayPause => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                let st = if self.doc.playing { "play" } else { "pause" };
                self.doc.sem_log.log_human(ts, NID_PLAY_PAUSE, st, "Playback", st);
            }
            UiTarget::NextFrame => {
                self.doc.next_frame();
                let f = self.doc.current_frame + 1;
                self.doc.sem_log.log_human(ts, NID_NEXT_FRAME, "frame", "Timeline", &format!("F{f}"));
            }
            UiTarget::Fps12 => {
                self.doc.set_fps(12);
                self.reset_playback_timer();
                self.doc.sem_log.log_human(ts, NID_FPS_12, "fps", "Playback", "12");
            }
            UiTarget::Fps24 => {
                self.doc.set_fps(24);
                self.reset_playback_timer();
                self.doc.sem_log.log_human(ts, NID_FPS_24, "fps", "Playback", "24");
            }
            UiTarget::LoopToggle => {
                self.doc.toggle_loop();
                let st = if self.doc.loop_playback { "on" } else { "off" };
                self.doc.sem_log.log_human(ts, NID_LOOP, "loop", "Loop Playback", st);
            }
            UiTarget::Reseed => {
                self.doc.reseed();
                let seed = self.doc.config.seed;
                self.doc.sem_log.log_human(ts, NID_RESEED, "reseed", "PRNG", &format!("#{seed:08X}"));
            }
            UiTarget::FrameDot(f) => {
                self.doc.select_frame(f);
                self.drag = DragMode::Scrubber;
                self.doc.sem_log.log_human(ts, NID_FRAME_BASE + f as u32, "frame", "Scrubber", &format!("F{}", f + 1));
            }
            UiTarget::Stage => {
                if let Some((ox, oy)) = layout::stage_to_sim(px, py) {
                    self.doc.set_origin(ox, oy, true);
                    self.drag = DragMode::StageOrigin;
                    self.doc.sem_log.log_human(ts, NID_STAGE, "origin", "Particle Stage", &format!("({ox},{oy})"));
                }
            }
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let ts = now_ms();

        if self.doc.focus == FocusField::ConfigPath && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    if let Err(e) = self.doc.save_config_to_fs(&mut self.fs) {
                        self.doc.status = format!("Save failed: {e}");
                    }
                    self.doc.focus = FocusField::None;
                    self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "path.commit", "Config Path", "saved");
                    return true;
                }
                VK_BACK => {
                    self.doc.config_path.pop();
                    self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "text.edit", "Config Path", "backspace");
                    return true;
                }
                _ => {
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..=0x7E).contains(&b) {
                                Some(b as char)
                            } else {
                                None
                            }
                        })
                    });
                    if let Some(ch) = ch {
                        if self.doc.config_path.len() < 80 {
                            self.doc.config_path.push(ch);
                        }
                        self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "text.edit", "Config Path", "typed");
                        return true;
                    }
                    return false;
                }
            }
        }

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        self.doc.sem_log.log_human(ts, NID_UNDO, "shortcut.undo", "Ctrl+Z", if ok { "ok" } else { "empty" });
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        self.doc.sem_log.log_human(ts, NID_REDO, "shortcut.redo", "Ctrl+Y", if ok { "ok" } else { "empty" });
                        return ok;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_config_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_SAVE, "shortcut.save", "Ctrl+S", "ok");
                        }
                        return true;
                    }
                    b'e' => {
                        if let Err(e) = self.doc.export_gif_to_fs(&mut self.fs) {
                            self.doc.status = format!("GIF export failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_EXPORT_GIF, "shortcut.export", "Ctrl+E", "gif");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_SPACE => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                let st = if self.doc.playing { "play" } else { "pause" };
                self.doc.sem_log.log_human(ts, NID_PLAY_PAUSE, "shortcut.play", "Space", st);
                return true;
            }
            VK_LEFT => {
                self.doc.prev_frame();
                let f = self.doc.current_frame + 1;
                self.doc.sem_log.log_human(ts, NID_PREV_FRAME, "shortcut.frame", "Left", &format!("F{f}"));
                return true;
            }
            VK_RIGHT => {
                self.doc.next_frame();
                let f = self.doc.current_frame + 1;
                self.doc.sem_log.log_human(ts, NID_NEXT_FRAME, "shortcut.frame", "Right", &format!("F{f}"));
                return true;
            }
            VK_ESCAPE => {
                self.doc.focus = FocusField::None;
                self.drag = DragMode::None;
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'1'..=b'6' => {
                    let idx = (b - b'1') as usize;
                    if let Some(pid) = PresetId::from_index(idx) {
                        self.doc.select_preset(pid);
                        self.doc.sem_log.log_human(ts, NID_PRESET_BASE + idx as u32, "shortcut.preset", pid.name(), pid.as_json());
                        return true;
                    }
                }
                b'r' => {
                    self.doc.reseed();
                    self.doc.sem_log.log_human(ts, NID_RESEED, "shortcut.reseed", "R", "reseed");
                    return true;
                }
                b'b' => {
                    self.doc.toggle_checker_bg();
                    let bg = if self.doc.checker_bg { "checker" } else { "dark" };
                    self.doc.sem_log.log_human(ts, NID_STAGE, "shortcut.bg", "B", bg);
                    return true;
                }
                b',' => {
                    self.doc.prev_frame();
                    let f = self.doc.current_frame + 1;
                    self.doc.sem_log.log_human(ts, NID_PREV_FRAME, "shortcut.frame", ",", &format!("F{f}"));
                    return true;
                }
                b'.' => {
                    self.doc.next_frame();
                    let f = self.doc.current_frame + 1;
                    self.doc.sem_log.log_human(ts, NID_NEXT_FRAME, "shortcut.frame", ".", &format!("F{f}"));
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y) {
            Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(UiTarget::Stage) => CURSOR_CROSS,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        self.doc.ensure_stage_cached();
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "ParticleStudio - 2D Particle & VFX Spritesheet Studio *"
        } else {
            "ParticleStudio - 2D Particle & VFX Spritesheet Studio"
        };
        widgets::draw_window_frame_themed(
            &mut surf,
            &self.font,
            title,
            win.active,
            true,
            appearance,
        );

        self.draw_toolbar(&mut surf, p);
        self.draw_left_panel(&mut surf, p);
        self.draw_stage_viewport(&mut surf, p);
        self.draw_right_panel(&mut surf, p);
        self.draw_timeline(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if active {
            c(p.selection)
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active || (hovered && enabled) {
            c(p.accent)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if active {
            c(p.on_selection)
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        self.draw_text_centered_fit(surf, Weight::Regular, 12, rect, label, ink);
    }

    fn draw_accent_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        bg_col: Color,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if hovered { theme::ACCENT } else { bg_col };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, c(p.accent));
        self.draw_text_centered_fit(
            surf,
            Weight::Bold,
            12,
            rect,
            label,
            Color::rgb(255, 255, 255),
        );
    }

    fn draw_toolbar(&mut self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(
                TOOLBAR_RECT.left,
                TOOLBAR_RECT.bottom - 1,
                TOOLBAR_RECT.right,
                TOOLBAR_RECT.bottom,
            ),
            c(p.line),
        );

        self.draw_pill(
            surf,
            layout::save_btn_rect(),
            "Save",
            false,
            true,
            self.hover == Some(UiTarget::SaveConfig),
            p,
        );
        self.draw_pill(
            surf,
            layout::load_btn_rect(),
            "Load",
            false,
            true,
            self.hover == Some(UiTarget::LoadConfig),
            p,
        );

        surf.fill_rect(Rect::from_xywh(118, 39, 1, 22), c(p.line));
        self.draw_accent_pill(
            surf,
            layout::export_gif_rect(),
            "GIF",
            Color::rgb(79, 70, 229),
            self.hover == Some(UiTarget::ExportGif),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::export_sheet_rect(),
            "Sheet",
            Color::rgb(13, 148, 136),
            self.hover == Some(UiTarget::ExportSheet),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::export_png_rect(),
            "PNG",
            Color::rgb(2, 132, 199),
            self.hover == Some(UiTarget::ExportPng),
            p,
        );

        surf.fill_rect(Rect::from_xywh(304, 39, 1, 22), c(p.line));
        self.draw_pill(
            surf,
            layout::undo_rect(),
            "Undo",
            false,
            self.doc.can_undo(),
            self.hover == Some(UiTarget::Undo),
            p,
        );
        self.draw_pill(
            surf,
            layout::redo_rect(),
            "Redo",
            false,
            self.doc.can_redo(),
            self.hover == Some(UiTarget::Redo),
            p,
        );

        // Right-aligned live VFX studio badge
        let badge = layout::toolbar_badge_rect();
        surf.fill_rounded_rect(badge, 4, c(p.inset));
        surf.draw_rounded_outline(badge, 4, c(p.line));
        let pts = self.doc.particle_count();
        let summary = format!(
            "{}  |  {}  |  {}  |  {} pts  |  F{}/{}",
            self.doc.preset.name(),
            self.doc.config.particle_shape.short_label(),
            self.doc.config.blend_mode.name(),
            pts,
            self.doc.current_frame + 1,
            FRAME_COUNT
        );
        self.draw_text_right_fit(
            surf,
            Weight::Bold,
            12,
            badge.right - 8,
            badge.top + 6,
            badge.width() - 16,
            &summary,
            c(p.text),
            badge,
        );
    }

    fn draw_left_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LEFT_PANEL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(
                LEFT_PANEL_RECT.right - 1,
                LEFT_PANEL_RECT.top,
                LEFT_PANEL_RECT.right,
                LEFT_PANEL_RECT.bottom,
            ),
            c(p.line),
        );

        // 1. VFX Presets
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            10,
            73,
            184,
            "VFX PRESETS (1-6)",
            c(p.muted),
            LEFT_PANEL_RECT,
        );
        for (i, preset) in PresetId::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::preset_rect(i),
                preset.name(),
                self.doc.preset == preset,
                true,
                self.hover == Some(UiTarget::Preset(i)),
                p,
            );
        }

        surf.fill_rect(Rect::from_xywh(8, 174, 188, 1), c(p.line));

        // 2. Emitter Shape
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            10,
            179,
            184,
            "EMITTER SHAPE",
            c(p.muted),
            LEFT_PANEL_RECT,
        );
        for (i, sh) in EmitterShape::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::emitter_shape_rect(i),
                sh.name(),
                self.doc.config.emitter_shape == sh,
                true,
                self.hover == Some(UiTarget::EmitterShape(i)),
                p,
            );
        }

        // 3. Particle Shape
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            10,
            223,
            184,
            "PARTICLE SHAPE",
            c(p.muted),
            LEFT_PANEL_RECT,
        );
        for (i, sh) in ParticleShape::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::particle_shape_rect(i),
                sh.short_label(),
                self.doc.config.particle_shape == sh,
                true,
                self.hover == Some(UiTarget::ParticleShape(i)),
                p,
            );
        }

        // 4. Blend Mode
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            10,
            294,
            184,
            "BLEND MODE",
            c(p.muted),
            LEFT_PANEL_RECT,
        );
        for (i, bm) in BlendMode::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::blend_mode_rect(i),
                bm.name(),
                self.doc.config.blend_mode == bm,
                true,
                self.hover == Some(UiTarget::BlendMode(i)),
                p,
            );
        }

        surf.fill_rect(Rect::from_xywh(8, 338, 188, 1), c(p.line));

        // 5. 3-Stop Color Ramp Bar + 6 Curated Themes
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            10,
            342,
            184,
            "COLOR RAMP (BIRTH -> DEATH)",
            c(p.muted),
            LEFT_PANEL_RECT,
        );

        let bar = layout::color_ramp_bar_rect();
        let inner_w = (bar.width() - 2).max(1);
        for x in 0..inner_w {
            let t = ((x as u32 * 255) / (inner_w - 1).max(1) as u32).min(255) as u8;
            let rgb = eval_color_ramp(
                t,
                self.doc.config.color_birth,
                self.doc.config.color_mid,
                self.doc.config.color_death,
            );
            surf.fill_rect(
                Rect::from_xywh(bar.left + 1 + x, bar.top + 1, 1, bar.height() - 2),
                Color::rgb(rgb[0], rgb[1], rgb[2]),
            );
        }
        surf.draw_rounded_outline(bar, 3, c(p.line));
        // Subtle 3-stop tick notches (Birth, Mid, Death)
        for sx in [bar.left + 3, bar.left + bar.width() / 2, bar.right - 4] {
            surf.fill_rect(
                Rect::from_xywh(sx, bar.bottom - 4, 2, 3),
                Color::rgb(255, 255, 255),
            );
        }

        for (i, th) in ColorThemeId::ALL.iter().copied().enumerate() {
            let r = layout::color_theme_rect(i);
            let active = self.doc.config.color_theme == th;
            let hovered = self.hover == Some(UiTarget::ColorTheme(i));
            let bg = if active {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let border = if active || hovered { c(p.accent) } else { c(p.line) };
            let ink = if active { c(p.on_selection) } else { c(p.text) };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);

            // Mini 3-stop color strip along bottom edge of theme pill
            let (cb, cm, cd) = th.stops();
            let sw = (r.width() - 6) / 3;
            surf.fill_rect(
                Rect::from_xywh(r.left + 3, r.bottom - 4, sw, 2),
                Color::rgb(cb[0], cb[1], cb[2]),
            );
            surf.fill_rect(
                Rect::from_xywh(r.left + 3 + sw, r.bottom - 4, sw, 2),
                Color::rgb(cm[0], cm[1], cm[2]),
            );
            surf.fill_rect(
                Rect::from_xywh(r.left + 3 + sw * 2, r.bottom - 4, r.width() - 6 - sw * 2, 2),
                Color::rgb(cd[0], cd[1], cd[2]),
            );

            let lbl_rect = Rect::from_xywh(r.left, r.top, r.width(), r.height() - 3);
            self.draw_text_centered_fit(surf, Weight::Regular, 11, lbl_rect, th.name(), ink);
        }

        // Compact Birth/Mid/Death hex legend
        let hex_line = format!(
            "{}  {}  {}",
            format_hex_rgb(self.doc.config.color_birth),
            format_hex_rgb(self.doc.config.color_mid),
            format_hex_rgb(self.doc.config.color_death)
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            11,
            10,
            434,
            184,
            &hex_line,
            c(p.muted),
            LEFT_PANEL_RECT,
        );
    }

    fn draw_stage_viewport(&mut self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Dark VFX stage surround
        surf.fill_rect(VIEWPORT_RECT, Color::rgb(13, 15, 25));

        // Top Stage HUD
        let hud_left = format!("STAGE 256x256  •  {}", self.doc.preset.name());
        let hud_right = format!(
            "Origin ({}, {})",
            self.doc.config.origin_x, self.doc.config.origin_y
        );
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            VIEWPORT_RECT.left + 12,
            76,
            230,
            &hud_left,
            Color::rgb(218, 226, 244),
            VIEWPORT_RECT,
        );
        self.draw_text_right_fit(
            surf,
            Weight::Regular,
            12,
            VIEWPORT_RECT.right - 12,
            76,
            132,
            &hud_right,
            Color::rgb(148, 163, 184),
            VIEWPORT_RECT,
        );

        // Outer glowing border around 320x320 stage
        let frame_outer = Rect::from_xywh(
            STAGE_RECT.left - 2,
            STAGE_RECT.top - 2,
            STAGE_RECT.width() + 4,
            STAGE_RECT.height() + 4,
        );
        surf.fill_rect(frame_outer, Color::rgb(32, 38, 58));
        surf.draw_rect_outline(frame_outer, c(p.accent), 1);

        // Fast direct row blit from cached stage framebuffer
        let clip = STAGE_RECT.intersect(surf.bounds());
        if !clip.is_empty() {
            let fmt = surf.format;
            let stride = surf.stride;
            let img = self.doc.stage_image();
            let img_w = img.width as usize;
            for sy in clip.top..clip.bottom {
                let src_y = (sy - STAGE_RECT.top) as usize;
                let src_row = src_y * img_w;
                let dst_row = (sy as usize) * stride;
                for sx in clip.left..clip.right {
                    let src_x = (sx - STAGE_RECT.left) as usize;
                    let argb = img.pixels[src_row + src_x];
                    let (r, g, b, _) = RgbaImage::unpack(argb);
                    let packed = pack_pixel(fmt, r, g, b).to_le_bytes();
                    let off = dst_row + (sx as usize) * 4;
                    surf.data[off] = packed[0];
                    surf.data[off + 1] = packed[1];
                    surf.data[off + 2] = packed[2];
                    surf.data[off + 3] = packed[3];
                }
            }
        }

        // Subtle emitter origin crosshair + emitter shape guide overlay
        let (ox, oy) = layout::sim_to_stage(self.doc.config.origin_x, self.doc.config.origin_y);
        let guide_col = Color::rgb(56, 189, 248);
        match self.doc.config.emitter_shape {
            EmitterShape::Ring => {
                // Draw crisp 16-dot dashed ring around origin (radius ~64px in 320px stage)
                let rad = 64i32;
                for i in 0..24 {
                    let deg = i * 15;
                    let gx = ox + ((crate::math::cos_q10(deg) * rad) >> 10);
                    let gy = oy + ((crate::math::sin_q10(deg) * rad) >> 10);
                    let dot = Rect::from_xywh(gx - 1, gy - 1, 2, 2).intersect(STAGE_RECT);
                    if !dot.is_empty() {
                        surf.fill_rect(dot, Color::rgb(96, 165, 250));
                    }
                }
            }
            EmitterShape::Line => {
                let span = 132i32;
                let mut gx = (ox - span).max(STAGE_RECT.left + 2);
                let gx_end = (ox + span).min(STAGE_RECT.right - 2);
                while gx < gx_end {
                    let seg = Rect::from_xywh(gx, oy, 5.min(gx_end - gx), 1).intersect(STAGE_RECT);
                    if !seg.is_empty() {
                        surf.fill_rect(seg, Color::rgb(96, 165, 250));
                    }
                    gx += 9;
                }
            }
            EmitterShape::Point => {}
        }

        // Crosshair arms (clipped strictly to STAGE_RECT)
        let h_left = Rect::from_xywh(ox - 8, oy, 5, 1).intersect(STAGE_RECT);
        let h_right = Rect::from_xywh(ox + 4, oy, 5, 1).intersect(STAGE_RECT);
        let v_top = Rect::from_xywh(ox, oy - 8, 1, 5).intersect(STAGE_RECT);
        let v_bot = Rect::from_xywh(ox, oy + 4, 1, 5).intersect(STAGE_RECT);
        let center_dot = Rect::from_xywh(ox - 1, oy - 1, 3, 3).intersect(STAGE_RECT);
        for r in [h_left, h_right, v_top, v_bot] {
            if !r.is_empty() {
                surf.fill_rect(r, guide_col);
            }
        }
        if !center_dot.is_empty() {
            surf.fill_rect(center_dot, Color::rgb(255, 255, 255));
        }

        // Bottom stage hint
        let hint = "Click or drag stage to move emitter  •  Space: Play  •  R: Reseed";
        self.draw_text_centered_fit(
            surf,
            Weight::Regular,
            11,
            Rect::from_xywh(VIEWPORT_RECT.left + 8, 426, VIEWPORT_RECT.width() - 16, 18),
            hint,
            Color::rgb(138, 152, 178),
        );
    }

    fn draw_right_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(RIGHT_PANEL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(
                RIGHT_PANEL_RECT.left,
                RIGHT_PANEL_RECT.top,
                RIGHT_PANEL_RECT.left + 1,
                RIGHT_PANEL_RECT.bottom,
            ),
            c(p.line),
        );

        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            602,
            73,
            268,
            "EMITTER PARAMETERS",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );

        let mid_col = Color::rgb(
            self.doc.config.color_mid[0],
            self.doc.config.color_mid[1],
            self.doc.config.color_mid[2],
        );

        for (i, param) in ParamId::ALL.iter().copied().enumerate() {
            let ry = layout::param_row_top(i);
            let cur = self.doc.config.get_param(param);
            let (mn, mx, _) = param.bounds_step();
            let val_str = param.format_value(cur);

            self.draw_text_fit(
                surf,
                Weight::Regular,
                11,
                602,
                ry,
                156,
                param.name(),
                c(p.text),
                RIGHT_PANEL_RECT,
            );
            self.draw_text_right_fit(
                surf,
                Weight::Bold,
                11,
                870,
                ry,
                104,
                &val_str,
                c(p.accent),
                RIGHT_PANEL_RECT,
            );

            // [-] Stepper
            let can_dec = param == ParamId::DirDeg || cur > mn;
            self.draw_pill(
                surf,
                layout::param_dec_rect(i),
                "-",
                false,
                can_dec,
                self.hover == Some(UiTarget::ParamDec(i)),
                p,
            );

            // Interactive visual slider bar
            let bar = layout::param_bar_rect(i);
            surf.fill_rounded_rect(bar, 4, c(p.inset));
            let span = (mx - mn).max(1);
            let fill_w = (((cur - mn).clamp(0, span) * (bar.width() - 2)) / span).max(0);
            if fill_w > 0 {
                surf.fill_rounded_rect(
                    Rect::from_xywh(bar.left + 1, bar.top + 1, fill_w, bar.height() - 2),
                    3,
                    mid_col,
                );
            }
            let bar_border = if self.hover == Some(UiTarget::ParamBar(i)) {
                c(p.accent)
            } else {
                c(p.line)
            };
            surf.draw_rounded_outline(bar, 4, bar_border);

            // [+] Stepper
            let can_inc = param == ParamId::DirDeg || cur < mx;
            self.draw_pill(
                surf,
                layout::param_inc_rect(i),
                "+",
                false,
                can_inc,
                self.hover == Some(UiTarget::ParamInc(i)),
                p,
            );
        }

        // Emitter JSON Config Path & Export Targets Summary
        surf.fill_rect(Rect::from_xywh(602, 389, 268, 1), c(p.line));
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            602,
            393,
            268,
            "CONFIG PATH (.emitter.json)",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );

        let path_rect = layout::path_input_rect();
        let focused = self.doc.focus == FocusField::ConfigPath;
        surf.fill_rounded_rect(path_rect, 4, c(p.inset));
        surf.draw_rounded_outline(path_rect, 4, if focused { c(p.accent) } else { c(p.line) });
        let path_display = if focused {
            format!("{}|", self.doc.config_path)
        } else {
            self.doc.config_path.clone()
        };
        self.draw_text_fit(
            surf,
            Weight::Regular,
            11,
            path_rect.left + 6,
            path_rect.top + 5,
            path_rect.width() - 12,
            &path_display,
            c(p.text),
            path_rect,
        );

        self.draw_text_fit(
            surf,
            Weight::Regular,
            11,
            602,
            436,
            268,
            "GIF: vfx_preview.gif  |  Sheet: 6x4 64px",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );
    }

    fn draw_timeline(&mut self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TIMELINE_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(
                TIMELINE_RECT.left,
                TIMELINE_RECT.top,
                TIMELINE_RECT.right,
                TIMELINE_RECT.top + 1,
            ),
            c(p.line),
        );

        // Transport row
        self.draw_pill(
            surf,
            layout::prev_frame_rect(),
            "< Prev",
            false,
            true,
            self.hover == Some(UiTarget::PrevFrame),
            p,
        );

        let play_col = if self.doc.playing {
            Color::rgb(225, 29, 72)
        } else {
            Color::rgb(16, 185, 129)
        };
        let play_lbl = if self.doc.playing { "|| Pause" } else { "> Play" };
        self.draw_accent_pill(
            surf,
            layout::play_pause_rect(),
            play_lbl,
            play_col,
            self.hover == Some(UiTarget::PlayPause),
            p,
        );

        self.draw_pill(
            surf,
            layout::next_frame_rect(),
            "Next >",
            false,
            true,
            self.hover == Some(UiTarget::NextFrame),
            p,
        );

        surf.fill_rect(Rect::from_xywh(201, 461, 1, 22), c(p.line));
        self.draw_pill(
            surf,
            layout::fps12_rect(),
            "12 FPS",
            self.doc.fps == 12,
            true,
            self.hover == Some(UiTarget::Fps12),
            p,
        );
        self.draw_pill(
            surf,
            layout::fps24_rect(),
            "24 FPS",
            self.doc.fps == 24,
            true,
            self.hover == Some(UiTarget::Fps24),
            p,
        );

        surf.fill_rect(Rect::from_xywh(333, 461, 1, 22), c(p.line));
        self.draw_pill(
            surf,
            layout::loop_rect(),
            if self.doc.loop_playback { "Loop ON" } else { "Loop" },
            self.doc.loop_playback,
            true,
            self.hover == Some(UiTarget::LoopToggle),
            p,
        );
        self.draw_pill(
            surf,
            layout::reseed_rect(),
            "Reseed",
            false,
            true,
            self.hover == Some(UiTarget::Reseed),
            p,
        );

        // Right-aligned timeline telemetry
        let telemetry = format!(
            "Frame {}/{}  •  {} FPS  •  Seed #{:08X}",
            self.doc.current_frame + 1,
            FRAME_COUNT,
            self.doc.fps,
            self.doc.config.seed
        );
        self.draw_text_right_fit(
            surf,
            Weight::Bold,
            12,
            870,
            465,
            390,
            &telemetry,
            c(p.text),
            TIMELINE_RECT,
        );

        // 24-Frame Scrubber Track
        let card = layout::scrubber_card_rect();
        surf.fill_rounded_rect(card, 6, c(p.inset));
        surf.draw_rounded_outline(card, 6, c(p.line));

        let activity = *self.doc.frame_activity();
        let birth = self.doc.config.color_birth;
        let mid = self.doc.config.color_mid;
        let death = self.doc.config.color_death;

        for f in 0..FRAME_COUNT {
            let r = layout::frame_dot_rect(f);
            let is_cur = f == self.doc.current_frame;
            let is_hov = self.hover == Some(UiTarget::FrameDot(f));

            let bg = if is_cur {
                c(p.selection)
            } else if is_hov {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let border = if is_cur {
                Color::rgb(255, 214, 102)
            } else if is_hov {
                c(p.accent)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);

            // Frame number `1..24`
            let num_s = format!("{}", f + 1);
            let num_ink = if is_cur {
                c(p.on_selection)
            } else {
                c(p.muted)
            };
            self.draw_text_centered_fit(
                surf,
                if is_cur { Weight::Bold } else { Weight::Regular },
                11,
                Rect::from_xywh(r.left, r.top + 2, r.width(), 14),
                &num_s,
                num_ink,
            );

            // Glowing activity dot / energy bar colored by the active VFX color ramp
            let energy = activity[f];
            let t_ramp = ((f as u32 * 255) / (FRAME_COUNT - 1) as u32) as u8;
            let ramp_rgb = eval_color_ramp(t_ramp, birth, mid, death);
            let dot_col = Color::rgb(ramp_rgb[0], ramp_rgb[1], ramp_rgb[2]);
            let dot_d = if energy > 180 {
                12
            } else if energy > 90 {
                9
            } else if energy > 0 {
                6
            } else {
                4
            };
            let dot_r = Rect::from_xywh(
                r.left + (r.width() - dot_d) / 2,
                r.top + 19 + (14 - dot_d) / 2,
                dot_d,
                dot_d,
            );
            if energy > 0 {
                surf.fill_rounded_rect(dot_r, dot_d / 2, dot_col);
            } else {
                surf.draw_rounded_outline(dot_r, dot_d / 2, c(p.muted));
            }

            // Active playhead bar along bottom of current frame cell
            if is_cur {
                surf.fill_rect(
                    Rect::from_xywh(r.left + 4, r.bottom - 4, r.width() - 8, 2),
                    Color::rgb(255, 255, 255),
                );
            }
        }
    }

    fn draw_status_bar(&mut self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(
                STATUS_RECT.left,
                STATUS_RECT.top,
                STATUS_RECT.right,
                STATUS_RECT.top + 1,
            ),
            c(p.line),
        );
        let pts = self.doc.particle_count();
        let line = format!(
            "{}  |  F{}/{}  |  {} pts  |  {}",
            self.doc.preset.name(),
            self.doc.current_frame + 1,
            FRAME_COUNT,
            pts,
            self.doc.status
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            10,
            STATUS_RECT.top + 5,
            STATUS_RECT.width() - 20,
            &line,
            c(p.text),
            STATUS_RECT,
        );
    }
}

pub fn run_main(_args: &[u8]) -> i32 {
    let Ok(mut client) =
        GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
    else {
        return 1;
    };
    let Ok(mut win) = client.create_window(
        WIN_X,
        WIN_Y,
        WIN_W as u32,
        WIN_H as u32,
        WS_VISIBLE,
        0,
        "ParticleStudio",
    ) else {
        return 2;
    };

    // Heap-boxed App keeps bare-metal 64 KiB user stack safe
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut user_interaction = false;

        for ev in client.drain_events() {
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => return 0,
                UiEvent::CloseRequest(_) => {
                    app.log_exit(&mut client, win.wid, "close_request");
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.drag = DragMode::None;
                    }
                    redraw = true;
                    user_interaction = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let was_playing = app.doc.playing;
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("particlestudio"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        now_ms(),
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        if app.doc.playing && !was_playing {
                            app.reset_playback_timer();
                        }
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.drag = DragMode::Window(p.x, p.y);
                                continue;
                            }
                            if let Some(target) = layout::hit_ui(p.x, p.y) {
                                app.handle_click(target, p.x, p.y);
                                redraw = true;
                                user_interaction = true;
                            } else {
                                app.doc.focus = FocusField::None;
                                redraw = true;
                                user_interaction = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        let ts = now_ms();
                        match app.drag {
                            DragMode::Window(dx, dy) => {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            }
                            DragMode::StageOrigin => {
                                let clamped_x = p.x.clamp(STAGE_RECT.left, STAGE_RECT.right - 1);
                                let clamped_y = p.y.clamp(STAGE_RECT.top, STAGE_RECT.bottom - 1);
                                if let Some((ox, oy)) = layout::stage_to_sim(clamped_x, clamped_y) {
                                    app.doc.set_origin(ox, oy, false);
                                    app.doc.sem_log.log_human(ts, NID_STAGE, "origin.drag", "Particle Stage", &format!("({ox},{oy})"));
                                    redraw = true;
                                }
                            }
                            DragMode::ParamSlider(param) => {
                                let v = layout::bar_x_to_param_value(param, p.x);
                                app.doc.set_param_with_undo(param, v, false);
                                let vs = param.format_value(app.doc.config.get_param(param));
                                app.doc.sem_log.log_human(
                                    ts,
                                    NID_PARAM_SLIDER_BASE + param as u32,
                                    "slider.drag",
                                    param.name(),
                                    &vs,
                                );
                                redraw = true;
                            }
                            DragMode::Scrubber => {
                                for f in 0..FRAME_COUNT {
                                    let r = layout::frame_dot_rect(f);
                                    if p.x >= r.left && p.x <= r.right {
                                        if app.doc.current_frame != f {
                                            app.doc.select_frame(f);
                                            app.doc.sem_log.log_human(
                                                ts,
                                                NID_TIMELINE_SCROLL,
                                                "scrub.drag",
                                                "Timeline",
                                                &format!("F{}", f + 1),
                                            );
                                            redraw = true;
                                        }
                                        break;
                                    }
                                }
                            }
                            DragMode::None => {
                                let nh = layout::hit_ui(p.x, p.y);
                                if nh != app.hover {
                                    app.hover = nh;
                                    redraw = true;
                                }
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        if app.drag != DragMode::None {
                            app.drag = DragMode::None;
                            user_interaction = true;
                            redraw = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if STAGE_RECT.contains_point(p.x, p.y)
                            || TIMELINE_RECT.contains_point(p.x, p.y)
                        {
                            let ts = now_ms();
                            if p.wheel > 0 {
                                app.doc.next_frame();
                                let f = app.doc.current_frame + 1;
                                app.doc.sem_log.log_human(ts, NID_TIMELINE_SCROLL, "wheel.frame", "Timeline", &format!("F{f}"));
                                redraw = true;
                                user_interaction = true;
                            } else if p.wheel < 0 {
                                app.doc.prev_frame();
                                let f = app.doc.current_frame + 1;
                                app.doc.sem_log.log_human(ts, NID_TIMELINE_SCROLL, "wheel.frame", "Timeline", &format!("F{f}"));
                                redraw = true;
                                user_interaction = true;
                            }
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if app.doc.playing {
            let now = syscall::clock_ns();
            if now >= app.next_frame_ns {
                if app.doc.step_playback() {
                    redraw = true;
                }
                let interval = App::fps_interval_ns(app.doc.fps);
                app.next_frame_ns = now.saturating_add(interval);
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, user_interaction);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }

        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() {
            return 0;
        }

        let wait_res = if app.doc.playing {
            let now = syscall::clock_ns();
            let remain = app.next_frame_ns.saturating_sub(now).max(2_000_000);
            client.wait_next(&[], remain).map(|_| ())
        } else {
            client.wait_forever()
        };
        if wait_res.is_err() {
            return 0;
        }
    }
}
