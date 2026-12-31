//! ScreenCraft — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//!
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, dark-glass `desktop_theme().palette()` styling, strict
//! `fonts::text_width` truncation (ZERO text overflow/clipping), cached bilinear stage
//! preview, direct stage cursor-aiming, and full `app-semantic` integration.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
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
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN,
    VK_RIGHT, VK_SPACE, WS_VISIBLE,
};

use crate::compositor::{compute_zoom_crop, ZoomCrop};
use crate::engine::ScreenCraftDoc;
use crate::export::{
    DEFAULT_FRAME_PNG_PATH, DEFAULT_GIF_PATH, DEFAULT_MP4_SCRIPT_PATH, DEFAULT_PROJECT_PATH,
    DEFAULT_STRIP_PNG_PATH,
};
use crate::layout::{
    self, UiTarget, INSPECTOR_RECT, STAGE_IMG_RECT, STAGE_RECT, STATUS_RECT, STYLE_PANEL_RECT,
    TIMELINE_RECT, TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    effective_zoom_pct, format_zoom_x, FocusField, FPS_OPTIONS, HUD_PRESETS, OUT_H, OUT_W,
    PADDING_OPTIONS, RADIUS_OPTIONS, SpeedMode, Wallpaper, ZOOM_PRESETS,
};
use crate::semantic::{
    self, NID_APP_CTL, NID_CAPTURE_FRAME, NID_CENTER_CURSOR, NID_CLICK_RIPPLE, NID_DEL_FRAME,
    NID_DROP_SHADOW, NID_DUP_FRAME, NID_EXPORT_GIF, NID_EXPORT_MP4, NID_EXPORT_PNG,
    NID_EXPORT_STRIP, NID_FIRST_FRAME, NID_FPS_BASE, NID_FRAME_CARD_BASE, NID_HUD_INPUT,
    NID_HUD_PRESET_BASE, NID_IMPORT_PATH, NID_IMPORT_PNG, NID_LAST_FRAME, NID_LOAD_PROJECT,
    NID_LOOP, NID_MOVE_LEFT, NID_MOVE_RIGHT, NID_NEXT_FRAME, NID_PADDING_BASE, NID_PLAY_PAUSE,
    NID_PREV_FRAME, NID_PROJECT_PATH, NID_RADIUS_BASE, NID_REDO, NID_RELOAD_DEMO, NID_SAVE_PROJECT,
    NID_SPEED_BASE, NID_STAGE, NID_TIMELINE_STRIP, NID_TITLE_CHROME, NID_TRIM_FULL, NID_TRIM_IN,
    NID_TRIM_OUT, NID_UNDO, NID_WALLPAPER_BASE, NID_ZOOM_AUTO, NID_ZOOM_BASE,
};

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn blend_over_opaque(bg: Color, argb: u32) -> Color {
    let (r, g, b, a) = RgbaImage::unpack(argb);
    if a == 0 {
        return bg;
    }
    if a == 255 {
        return Color::rgb(r, g, b);
    }
    let sa = a as u32;
    let inv = 255 - sa;
    let nr = ((r as u32 * sa + bg.r as u32 * inv + 127) / 255) as u8;
    let ng = ((g as u32 * sa + bg.g as u32 * inv + 127) / 255) as u8;
    let nb = ((b as u32 * sa + bg.b as u32 * inv + 127) / 255) as u8;
    Color::rgb(nr, ng, nb)
}

/// Strictly measure with `uitk::fonts::text_width` and truncate with `"..."` if wider than `max_w`.
fn fit_text(text: &str, weight: Weight, size: u16, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, size, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, size, ell);
    if ell_w >= max_w {
        let mut out = String::new();
        for ch in text.chars() {
            let mut next = out.clone();
            next.push(ch);
            if fonts::text_width(weight, size, &next) > max_w {
                break;
            }
            out = next;
        }
        return out;
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut next = out.clone();
        next.push(ch);
        if fonts::text_width(weight, size, &next) + ell_w > max_w {
            break;
        }
        out = next;
    }
    out.push_str(ell);
    out
}

/// Tail-truncate long file paths/inputs with leading `"..."` so the editable tail stays visible.
fn fit_text_tail(text: &str, weight: Weight, size: u16, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, size, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, size, ell);
    if ell_w >= max_w {
        return fit_text(text, weight, size, max_w);
    }
    let chars: alloc::vec::Vec<char> = text.chars().collect();
    let mut start = chars.len();
    while start > 0 {
        let candidate: String = chars[start - 1..].iter().collect();
        if fonts::text_width(weight, size, &candidate) + ell_w > max_w {
            break;
        }
        start -= 1;
    }
    let mut out = String::from(ell);
    for ch in &chars[start..] {
        out.push(*ch);
    }
    out
}

pub struct App {
    doc: ScreenCraftDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    stage_dragging: bool,
    preview_cache: Option<(u64, RgbaImage, ZoomCrop)>,
    last_crop: ZoomCrop,
    next_frame_ns: u64,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = ScreenCraftDoc::new();
        let now = syscall::clock_ns();
        let ts = now / 1_000_000;
        let interval = (doc.frame_interval_ms() as u64) * 1_000_000;
        let fr = doc.active_frame();
        let last_crop = compute_zoom_crop(fr.cursor_x, fr.cursor_y, doc.current_effective_zoom());
        doc.sem_log.record(
            ts,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "screencraft",
            &format!(
                "frames={} frame={} fps={}",
                doc.frames.len(),
                doc.current_frame + 1,
                doc.fps
            ),
        );
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            stage_dragging: false,
            preview_cache: None,
            last_crop,
            next_frame_ns: now.saturating_add(interval),
            semantic_hash: 0,
        }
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
            "screencraft",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn current_interval_ns(&self) -> u64 {
        (self.doc.frame_interval_ms() as u64).max(25) * 1_000_000
    }

    fn reset_playback_timer(&mut self) {
        let now = syscall::clock_ns();
        self.next_frame_ns = now.saturating_add(self.current_interval_ns());
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    /// Lightweight fingerprint of everything that affects the rendered center preview frame.
    fn preview_key(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        let fr = self.doc.active_frame();
        mix(&mut h, self.doc.current_frame as u64);
        mix(&mut h, self.doc.frames.len() as u64);
        mix(&mut h, self.doc.style.wallpaper.index() as u64);
        mix(&mut h, self.doc.style.padding as u64);
        mix(&mut h, self.doc.style.corner_radius as u64);
        mix(&mut h, self.doc.style.drop_shadow as u64);
        mix(&mut h, self.doc.style.title_chrome as u64);
        mix(&mut h, fr.cursor_x as u64);
        mix(&mut h, fr.cursor_y as u64);
        mix(&mut h, fr.click_ripple as u64);
        mix(&mut h, self.doc.current_effective_zoom() as u64);
        mix(&mut h, fr.capture.pixels.len() as u64);
        if let Some(&first_px) = fr.capture.pixels.first() {
            mix(&mut h, first_px as u64);
        }
        if let Some(&mid_px) = fr.capture.pixels.get(fr.capture.pixels.len() / 2) {
            mix(&mut h, mid_px as u64);
        }
        for &b in fr.key_hud.as_bytes() {
            mix(&mut h, b as u64);
        }
        for &b in fr.label.as_bytes() {
            mix(&mut h, b as u64);
        }
        if h == 0 { 1 } else { h }
    }

    fn ensure_preview(&mut self) {
        let key = self.preview_key();
        let needs_rebuild = match &self.preview_cache {
            Some((k, _, _)) => *k != key,
            None => true,
        };
        if needs_rebuild {
            let (img, crop) = self.doc.render_current_frame();
            self.last_crop = crop;
            self.preview_cache = Some((key, img, crop));
        }
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        self.doc.focus = FocusField::None;
        match target {
            UiTarget::ImportPng => match self.doc.import_png_frame(&self.fs) {
                Ok(used) => self.doc.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "png.import",
                    &used,
                    &format!("frame {}", self.doc.current_frame + 1),
                ),
                Err(e) => {
                    self.doc.status = format!("Import failed: {e}");
                    let p = self.doc.import_path.clone();
                    self.doc
                        .sem_log
                        .log_error(ts, NID_IMPORT_PNG, "png.import", &p, &e);
                }
            },
            UiTarget::CaptureFrame => {
                if self.doc.capture_new_frame() {
                    let st = self.doc.status.clone();
                    self.doc
                        .sem_log
                        .log_human(ts, NID_CAPTURE_FRAME, "capture", "Timeline", &st);
                } else {
                    let st = self.doc.status.clone();
                    self.doc
                        .sem_log
                        .log_error(ts, NID_CAPTURE_FRAME, "capture.limit", "Timeline", &st);
                }
            }
            UiTarget::SaveProject => {
                let path = if self.doc.project_path.trim().is_empty() {
                    String::from(DEFAULT_PROJECT_PATH)
                } else {
                    self.doc.project_path.clone()
                };
                match self.doc.save_project_to_fs(&mut self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "project.save",
                        &path,
                        &format!("{}B", n),
                    ),
                    Err(e) => {
                        self.doc.status = format!("Save failed: {e}");
                        self.doc
                            .sem_log
                            .log_error(ts, NID_SAVE_PROJECT, "project.save", &path, &e);
                    }
                }
            }
            UiTarget::LoadProject => {
                let path = if self.doc.project_path.trim().is_empty() {
                    String::from(DEFAULT_PROJECT_PATH)
                } else {
                    self.doc.project_path.clone()
                };
                match self.doc.load_project_from_fs(&self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "project.load",
                        &path,
                        &format!("{} frames", n),
                    ),
                    Err(e) => {
                        self.doc.status = format!("Load failed: {e}");
                        self.doc
                            .sem_log
                            .log_error(ts, NID_LOAD_PROJECT, "project.load", &path, &e);
                    }
                }
            }
            UiTarget::ExportGif => match self.doc.export_gif_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "gif.export",
                    DEFAULT_GIF_PATH,
                    &format!("{}B", n),
                ),
                Err(e) => {
                    self.doc.status = format!("GIF export failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_EXPORT_GIF, "gif.export", DEFAULT_GIF_PATH, &e);
                }
            },
            UiTarget::ExportFramePng => match self.doc.export_frame_png_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "png.export",
                    DEFAULT_FRAME_PNG_PATH,
                    &format!("{}B", n),
                ),
                Err(e) => {
                    self.doc.status = format!("PNG export failed: {e}");
                    self.doc.sem_log.log_error(
                        ts,
                        NID_EXPORT_PNG,
                        "png.export",
                        DEFAULT_FRAME_PNG_PATH,
                        &e,
                    );
                }
            },
            UiTarget::ExportStripPng => match self.doc.export_strip_png_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "strip.export",
                    DEFAULT_STRIP_PNG_PATH,
                    &format!("{}B", n),
                ),
                Err(e) => {
                    self.doc.status = format!("Strip export failed: {e}");
                    self.doc.sem_log.log_error(
                        ts,
                        NID_EXPORT_STRIP,
                        "strip.export",
                        DEFAULT_STRIP_PNG_PATH,
                        &e,
                    );
                }
            },
            UiTarget::ExportMp4Script => match self.doc.export_mp4_script_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "mp4.export",
                    DEFAULT_MP4_SCRIPT_PATH,
                    &format!("{}B", n),
                ),
                Err(e) => {
                    self.doc.status = format!("MP4 export failed: {e}");
                    self.doc.sem_log.log_error(
                        ts,
                        NID_EXPORT_MP4,
                        "mp4.export",
                        DEFAULT_MP4_SCRIPT_PATH,
                        &e,
                    );
                }
            },
            UiTarget::Undo => {
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_UNDO, "undo", "Timeline", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_REDO, "redo", "Timeline", &st);
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.doc.sem_log.log_human(
                    ts,
                    NID_RELOAD_DEMO,
                    "reload_demo",
                    "Showcase",
                    "10 frames",
                );
            }
            UiTarget::Fps(i) => {
                if let Some(&fps) = FPS_OPTIONS.get(i) {
                    self.doc.set_fps(fps);
                    self.reset_playback_timer();
                    self.doc.sem_log.log_human(
                        ts,
                        NID_FPS_BASE + i as u32,
                        "fps",
                        "Timeline",
                        &format!("{fps} FPS"),
                    );
                }
            }
            UiTarget::LoopToggle => {
                self.doc.toggle_loop();
                self.doc.sem_log.log_human(
                    ts,
                    NID_LOOP,
                    "loop",
                    "Loop Playback",
                    if self.doc.loop_playback { "on" } else { "off" },
                );
            }
            UiTarget::PlayPause => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                self.doc.sem_log.log_human(
                    ts,
                    NID_PLAY_PAUSE,
                    "playback",
                    "Transport",
                    if self.doc.playing { "play" } else { "pause" },
                );
            }
            UiTarget::Wallpaper(i) => {
                let wp = Wallpaper::from_index(i);
                self.doc.set_wallpaper(wp);
                self.doc.sem_log.log_human(
                    ts,
                    NID_WALLPAPER_BASE + i as u32,
                    "wallpaper",
                    wp.name(),
                    "select",
                );
            }
            UiTarget::Padding(i) => {
                if let Some(&pad) = PADDING_OPTIONS.get(i) {
                    self.doc.set_padding(pad);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_PADDING_BASE + i as u32,
                        "padding",
                        "Style",
                        &format!("{pad}px"),
                    );
                }
            }
            UiTarget::Radius(i) => {
                if let Some(&rad) = RADIUS_OPTIONS.get(i) {
                    self.doc.set_corner_radius(rad);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_RADIUS_BASE + i as u32,
                        "radius",
                        "Style",
                        &format!("{rad}px"),
                    );
                }
            }
            UiTarget::DropShadowToggle => {
                self.doc.toggle_drop_shadow();
                self.doc.sem_log.log_human(
                    ts,
                    NID_DROP_SHADOW,
                    "shadow",
                    "Drop Shadow",
                    if self.doc.style.drop_shadow { "on" } else { "off" },
                );
            }
            UiTarget::TitleChromeToggle => {
                self.doc.toggle_title_chrome();
                self.doc.sem_log.log_human(
                    ts,
                    NID_TITLE_CHROME,
                    "chrome",
                    "Window Chrome",
                    if self.doc.style.title_chrome { "on" } else { "off" },
                );
            }
            UiTarget::ProjectPathInput => {
                self.doc.focus = FocusField::ProjectPath;
                self.doc.sem_log.log_human(
                    ts,
                    NID_PROJECT_PATH,
                    "focus",
                    "Project Path",
                    "editing",
                );
            }
            UiTarget::ZoomPreset(i) => {
                if let Some(&z) = ZOOM_PRESETS.get(i) {
                    self.doc.set_zoom_kf(Some(z));
                    self.doc.sem_log.log_human(
                        ts,
                        NID_ZOOM_BASE + i as u32,
                        "zoom",
                        "Stage",
                        &format!("{z}%"),
                    );
                }
            }
            UiTarget::ZoomAutoEase => {
                self.doc.set_zoom_kf(None);
                self.doc
                    .sem_log
                    .log_human(ts, NID_ZOOM_AUTO, "zoom", "Stage", "auto");
            }
            UiTarget::ClickRippleToggle => {
                self.doc.toggle_click_ripple();
                let on = self.doc.active_frame().click_ripple;
                self.doc.sem_log.log_human(
                    ts,
                    NID_CLICK_RIPPLE,
                    "ripple",
                    "Click Ripple",
                    if on { "on" } else { "off" },
                );
            }
            UiTarget::CenterCursor => {
                self.doc.center_cursor();
                self.doc.sem_log.log_human(
                    ts,
                    NID_CENTER_CURSOR,
                    "cursor.center",
                    "Stage",
                    "centered",
                );
            }
            UiTarget::HudPreset(i) => {
                if let Some(&lbl) = HUD_PRESETS.get(i) {
                    self.doc.set_key_hud(lbl);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_HUD_PRESET_BASE + i as u32,
                        "hud",
                        "Keystroke HUD",
                        if lbl.is_empty() { "off" } else { lbl },
                    );
                }
            }
            UiTarget::HudInput => {
                self.doc.focus = FocusField::HudInput;
                self.doc
                    .sem_log
                    .log_human(ts, NID_HUD_INPUT, "focus", "Keystroke HUD", "editing");
            }
            UiTarget::TrimIn => {
                self.doc.set_trim_in_here();
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_TRIM_IN, "trim.in", "Timeline", &st);
            }
            UiTarget::TrimOut => {
                self.doc.set_trim_out_here();
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_TRIM_OUT, "trim.out", "Timeline", &st);
            }
            UiTarget::TrimFull => {
                self.doc.reset_trim_full();
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_TRIM_FULL, "trim.full", "Timeline", &st);
            }
            UiTarget::Speed(i) => {
                let sp = SpeedMode::from_index(i);
                self.doc.set_speed(sp);
                self.reset_playback_timer();
                self.doc.sem_log.log_human(
                    ts,
                    NID_SPEED_BASE + i as u32,
                    "speed",
                    "Timeline",
                    sp.label(),
                );
            }
            UiTarget::ImportPathInput => {
                self.doc.focus = FocusField::ImportPath;
                self.doc
                    .sem_log
                    .log_human(ts, NID_IMPORT_PATH, "focus", "Import Path", "editing");
            }
            UiTarget::FirstFrame => {
                self.doc.first_frame();
                self.doc.sem_log.log_human(
                    ts,
                    NID_FIRST_FRAME,
                    "frame.select",
                    "Timeline",
                    &format!("F{}", self.doc.current_frame + 1),
                );
            }
            UiTarget::PrevFrame => {
                self.doc.prev_frame();
                self.doc.sem_log.log_human(
                    ts,
                    NID_PREV_FRAME,
                    "frame.select",
                    "Timeline",
                    &format!("F{}", self.doc.current_frame + 1),
                );
            }
            UiTarget::NextFrame => {
                self.doc.next_frame();
                self.doc.sem_log.log_human(
                    ts,
                    NID_NEXT_FRAME,
                    "frame.select",
                    "Timeline",
                    &format!("F{}", self.doc.current_frame + 1),
                );
            }
            UiTarget::LastFrame => {
                self.doc.last_frame();
                self.doc.sem_log.log_human(
                    ts,
                    NID_LAST_FRAME,
                    "frame.select",
                    "Timeline",
                    &format!("F{}", self.doc.current_frame + 1),
                );
            }
            UiTarget::DupFrame => {
                self.doc.duplicate_frame();
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DUP_FRAME, "frame.dup", "Timeline", &st);
            }
            UiTarget::DelFrame => {
                self.doc.delete_frame();
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DEL_FRAME, "frame.del", "Timeline", &st);
            }
            UiTarget::MoveFrameLeft => {
                self.doc.move_frame_left();
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_MOVE_LEFT, "frame.move", "Timeline", &st);
            }
            UiTarget::MoveFrameRight => {
                self.doc.move_frame_right();
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_MOVE_RIGHT, "frame.move", "Timeline", &st);
            }
            UiTarget::FrameCard(slot) => {
                let fi = self.doc.timeline_scroll + slot;
                if fi < self.doc.frames.len() {
                    self.doc.select_frame(fi);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_FRAME_CARD_BASE + slot as u32,
                        "frame.select",
                        "Timeline",
                        &format!("F{}", fi + 1),
                    );
                }
            }
            UiTarget::Stage => {}
        }
    }

    fn handle_key(&mut self, vk: u16, modifiers: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (modifiers & MOD_CTRL) != 0;

        // Focused text input handling
        if self.doc.focus != FocusField::None {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    match self.doc.focus {
                        FocusField::ImportPath => self.handle_ui_click(UiTarget::ImportPng),
                        FocusField::ProjectPath => self.handle_ui_click(UiTarget::SaveProject),
                        FocusField::HudInput => {
                            let hud = self.doc.active_frame().key_hud.clone();
                            self.doc
                                .sem_log
                                .log_human(ts, NID_HUD_INPUT, "hud.commit", "Keystroke HUD", &hud);
                        }
                        FocusField::None => {}
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::HudInput => self.doc.pop_hud_char(),
                        FocusField::ProjectPath => {
                            self.doc.project_path.pop();
                        }
                        FocusField::ImportPath => {
                            self.doc.import_path.pop();
                        }
                        FocusField::None => {}
                    }
                    return true;
                }
                _ => {
                    if !ctrl {
                        let ch = if input >= 0x20 && input <= 0x7E {
                            char::from_u32(input)
                        } else {
                            vk_to_ascii(vk, modifiers).and_then(|b| {
                                if (0x20..=0x7E).contains(&b) {
                                    Some(b as char)
                                } else {
                                    None
                                }
                            })
                        };
                        if let Some(ch) = ch {
                            match self.doc.focus {
                                FocusField::HudInput => self.doc.push_hud_char(ch),
                                FocusField::ProjectPath => {
                                    if self.doc.project_path.len() < 80 {
                                        self.doc.project_path.push(ch);
                                    }
                                }
                                FocusField::ImportPath => {
                                    if self.doc.import_path.len() < 80 {
                                        self.doc.import_path.push(ch);
                                    }
                                }
                                FocusField::None => {}
                            }
                            return true;
                        }
                    }
                    return false;
                }
            }
        }

        // Ctrl shortcuts
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        if ok {
                            let st = self.doc.status.clone();
                            self.doc
                                .sem_log
                                .log_human(ts, NID_UNDO, "key.undo", "Timeline", &st);
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            let st = self.doc.status.clone();
                            self.doc
                                .sem_log
                                .log_human(ts, NID_REDO, "key.redo", "Timeline", &st);
                        }
                        return ok;
                    }
                    b's' => {
                        self.handle_ui_click(UiTarget::SaveProject);
                        return true;
                    }
                    b'e' => {
                        self.handle_ui_click(UiTarget::ExportGif);
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_SPACE => {
                self.handle_ui_click(UiTarget::PlayPause);
                return true;
            }
            VK_LEFT => {
                self.handle_ui_click(UiTarget::PrevFrame);
                return true;
            }
            VK_RIGHT => {
                self.handle_ui_click(UiTarget::NextFrame);
                return true;
            }
            VK_HOME => {
                self.handle_ui_click(UiTarget::FirstFrame);
                return true;
            }
            VK_END => {
                self.handle_ui_click(UiTarget::LastFrame);
                return true;
            }
            VK_DELETE => {
                self.handle_ui_click(UiTarget::DelFrame);
                return true;
            }
            VK_ESCAPE => {
                self.doc.focus = FocusField::None;
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b',' => {
                    self.handle_ui_click(UiTarget::PrevFrame);
                    return true;
                }
                b'.' => {
                    self.handle_ui_click(UiTarget::NextFrame);
                    return true;
                }
                b'r' => {
                    self.handle_ui_click(UiTarget::ClickRippleToggle);
                    return true;
                }
                b'c' => {
                    self.handle_ui_click(UiTarget::CaptureFrame);
                    return true;
                }
                b'd' => {
                    self.handle_ui_click(UiTarget::DupFrame);
                    return true;
                }
                b'i' => {
                    self.handle_ui_click(UiTarget::TrimIn);
                    return true;
                }
                b'o' => {
                    self.handle_ui_click(UiTarget::TrimOut);
                    return true;
                }
                b'1' => {
                    self.handle_ui_click(UiTarget::ZoomPreset(0));
                    return true;
                }
                b'2' => {
                    self.handle_ui_click(UiTarget::ZoomPreset(1));
                    return true;
                }
                b'3' => {
                    self.handle_ui_click(UiTarget::ZoomPreset(2));
                    return true;
                }
                b'4' => {
                    self.handle_ui_click(UiTarget::ZoomPreset(3));
                    return true;
                }
                b'0' | b'a' => {
                    self.handle_ui_click(UiTarget::ZoomAutoEase);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, self.doc.visible_timeline_count()) {
            Some(UiTarget::HudInput | UiTarget::ProjectPathInput | UiTarget::ImportPathInput) => {
                CURSOR_IBEAM
            }
            Some(UiTarget::Stage) => CURSOR_CROSS,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering Helpers (Guaranteed Zero Text Overflow via `fonts::text_width`)
    // ========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_text_left(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        pad_x: i32,
        text: &str,
        weight: Weight,
        size: u16,
        color: Color,
    ) {
        let max_w = (rect.width() - pad_x * 2).max(0);
        let fitted = fit_text(text, weight, size, max_w);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            weight,
            size,
            rect.left + pad_x,
            ty,
            &fitted,
            color,
            rect,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_centered(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        text: &str,
        weight: Weight,
        size: u16,
        color: Color,
    ) {
        let max_w = (rect.width() - 6).max(0);
        let fitted = fit_text(text, weight, size, max_w);
        let tw = fonts::text_width(weight, size, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, weight, size, tx, ty, &fitted, color, rect);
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
        self.draw_text_centered(surf, rect, label, Weight::Regular, 11, ink);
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
        self.draw_text_centered(
            surf,
            rect,
            label,
            Weight::Bold,
            11,
            Color::rgb(255, 255, 255),
        );
    }

    fn draw_checkbox_row(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        checked: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if checked {
            c(p.selection)
        } else if hovered {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if checked || hovered { c(p.accent) } else { c(p.line) };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);

        let box_r = Rect::from_xywh(rect.left + 6, rect.top + (rect.height() - 12) / 2, 12, 12);
        surf.fill_rounded_rect(
            box_r,
            3,
            if checked {
                Color::rgb(56, 189, 248)
            } else {
                c(p.inset)
            },
        );
        surf.draw_rounded_outline(box_r, 3, if checked { Color::rgb(186, 230, 253) } else { c(p.line) });
        if checked {
            surf.fill_rect(
                Rect::from_xywh(box_r.left + 3, box_r.top + 3, 6, 6),
                Color::rgb(15, 23, 42),
            );
        }

        let text_rect = Rect::new(box_r.right + 4, rect.top, rect.right - 4, rect.bottom);
        let ink = if checked { c(p.on_selection) } else { c(p.text) };
        self.draw_text_left(surf, text_rect, 2, label, Weight::Regular, 11, ink);
    }

    fn draw_textbox(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        value: &str,
        placeholder: &str,
        focused: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 4, c(p.inset));
        let border = if focused {
            Color::rgb(56, 189, 248)
        } else if hovered {
            c(p.accent)
        } else {
            c(p.line)
        };
        surf.draw_rounded_outline(rect, 4, border);

        let inner_w = (rect.width() - 12).max(0);
        let (shown, ink) = if value.is_empty() && !focused {
            (fit_text(placeholder, Weight::Regular, 11, inner_w), c(p.muted))
        } else {
            let mut s = String::from(value);
            if focused {
                s.push('|');
            }
            (fit_text_tail(&s, Weight::Regular, 11, inner_w), c(p.text))
        };
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            rect.left + 6,
            ty,
            &shown,
            ink,
            rect,
        );
    }

    // ========================================================================
    // Full Window Composition
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        self.ensure_preview();

        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "ScreenCraft - Screen-Demo Clip & Cursor-Zoom Studio *"
        } else {
            "ScreenCraft - Screen-Demo Clip & Cursor-Zoom Studio"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_style_panel(&mut surf, p);
        self.draw_stage(&mut surf, p);
        self.draw_inspector(&mut surf, p);
        self.draw_timeline(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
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

        self.draw_pill(surf, layout::import_png_rect(), "Import PNG", false, true, self.hover == Some(UiTarget::ImportPng), p);
        self.draw_accent_pill(surf, layout::capture_btn_rect(), "+Capture", Color::rgb(14, 116, 144), self.hover == Some(UiTarget::CaptureFrame), p);
        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProject), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProject), p);

        surf.fill_rect(Rect::from_xywh(257, 40, 1, 20), c(p.line));
        self.draw_accent_pill(surf, layout::export_gif_rect(), "GIF", Color::rgb(79, 70, 229), self.hover == Some(UiTarget::ExportGif), p);
        self.draw_accent_pill(surf, layout::export_png_rect(), "PNG", Color::rgb(13, 148, 136), self.hover == Some(UiTarget::ExportFramePng), p);
        self.draw_pill(surf, layout::export_strip_rect(), "Strip", false, true, self.hover == Some(UiTarget::ExportStripPng), p);
        self.draw_pill(surf, layout::export_mp4_rect(), "MP4.sh", false, true, self.hover == Some(UiTarget::ExportMp4Script), p);

        surf.fill_rect(Rect::from_xywh(470, 40, 1, 20), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);
        self.draw_pill(surf, layout::demo_rect(), "Demo", false, true, self.hover == Some(UiTarget::ReloadDemo), p);

        surf.fill_rect(Rect::from_xywh(629, 40, 1, 20), c(p.line));
        for (i, &fps) in FPS_OPTIONS.iter().enumerate() {
            let lbl = format!("{fps}f");
            self.draw_pill(
                surf,
                layout::fps_rect(i),
                &lbl,
                self.doc.fps == fps,
                true,
                self.hover == Some(UiTarget::Fps(i)),
                p,
            );
        }
        self.draw_pill(surf, layout::loop_rect(), "Loop", self.doc.loop_playback, true, self.hover == Some(UiTarget::LoopToggle), p);

        let play_col = if self.doc.playing {
            Color::rgb(225, 29, 72)
        } else {
            Color::rgb(16, 185, 129)
        };
        let play_lbl = if self.doc.playing { "|| Pause" } else { "> Play" };
        self.draw_accent_pill(surf, layout::play_rect(), play_lbl, play_col, self.hover == Some(UiTarget::PlayPause), p);
    }

    fn draw_style_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STYLE_PANEL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(
                STYLE_PANEL_RECT.right - 1,
                STYLE_PANEL_RECT.top,
                STYLE_PANEL_RECT.right,
                STYLE_PANEL_RECT.bottom,
            ),
            c(p.line),
        );

        // Section 1: Wallpaper
        self.draw_text_left(
            surf,
            Rect::from_xywh(8, 72, 156, 18),
            0,
            "WALLPAPER",
            Weight::Bold,
            11,
            c(p.muted),
        );
        for (i, wp) in Wallpaper::ALL.iter().copied().enumerate() {
            let r = layout::wallpaper_rect(i);
            let active = self.doc.style.wallpaper == wp;
            let hovered = self.hover == Some(UiTarget::Wallpaper(i));
            let bg = if active {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let border = if active || hovered { c(p.accent) } else { c(p.line) };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);

            // Two-tone vertical gradient swatch bar on left edge
            let ((r1, g1, b1), (r2, g2, b2)) = wp.swatch_rgb();
            let sw_top = Rect::from_xywh(r.left + 4, r.top + 4, 6, (r.height() - 8) / 2);
            let sw_bot = Rect::from_xywh(r.left + 4, sw_top.bottom, 6, r.bottom - 4 - sw_top.bottom);
            surf.fill_rect(sw_top, Color::rgb(r1, g1, b1));
            surf.fill_rect(sw_bot, Color::rgb(r2, g2, b2));

            let lbl_rect = Rect::new(r.left + 13, r.top, r.right - 3, r.bottom);
            let ink = if active { c(p.on_selection) } else { c(p.text) };
            self.draw_text_left(surf, lbl_rect, 1, wp.short_label(), Weight::Regular, 11, ink);
        }

        // Section 2: Window Frame Styling
        surf.fill_rect(Rect::from_xywh(8, 192, 156, 1), c(p.line));
        self.draw_text_left(
            surf,
            Rect::from_xywh(8, 195, 156, 16),
            0,
            "PADDING (PX)",
            Weight::Bold,
            11,
            c(p.muted),
        );
        for (i, &pad) in PADDING_OPTIONS.iter().enumerate() {
            let lbl = format!("{pad}");
            self.draw_pill(
                surf,
                layout::padding_rect(i),
                &lbl,
                self.doc.style.padding == pad,
                true,
                self.hover == Some(UiTarget::Padding(i)),
                p,
            );
        }

        self.draw_text_left(
            surf,
            Rect::from_xywh(8, 245, 156, 16),
            0,
            "CORNER RADIUS",
            Weight::Bold,
            11,
            c(p.muted),
        );
        for (i, &rad) in RADIUS_OPTIONS.iter().enumerate() {
            let lbl = format!("{rad}px");
            self.draw_pill(
                surf,
                layout::radius_rect(i),
                &lbl,
                self.doc.style.corner_radius == rad,
                true,
                self.hover == Some(UiTarget::Radius(i)),
                p,
            );
        }

        self.draw_checkbox_row(
            surf,
            layout::drop_shadow_rect(),
            "Drop Shadow",
            self.doc.style.drop_shadow,
            self.hover == Some(UiTarget::DropShadowToggle),
            p,
        );
        self.draw_checkbox_row(
            surf,
            layout::title_chrome_rect(),
            "Title Chrome",
            self.doc.style.title_chrome,
            self.hover == Some(UiTarget::TitleChromeToggle),
            p,
        );

        // Section 3: Project File
        surf.fill_rect(Rect::from_xywh(8, 358, 156, 1), c(p.line));
        self.draw_text_left(
            surf,
            Rect::from_xywh(8, 362, 156, 16),
            0,
            "PROJECT (.SCRAFT.JSON)",
            Weight::Bold,
            10,
            c(p.muted),
        );
        self.draw_textbox(
            surf,
            layout::project_path_rect(),
            &self.doc.project_path,
            "/home/demo.scraft.json",
            self.doc.focus == FocusField::ProjectPath,
            self.hover == Some(UiTarget::ProjectPathInput),
            p,
        );
    }

    fn draw_stage(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Deep studio viewport backdrop
        surf.fill_rect(STAGE_RECT, Color::rgb(10, 14, 24));

        // Top Stage Header Strip
        let eff_zoom = self.doc.current_effective_zoom();
        let z_mode = if self.doc.active_frame().zoom_kf.is_some() {
            "Key"
        } else {
            "Auto"
        };
        let left_hdr = Rect::from_xywh(STAGE_RECT.left + 12, STAGE_RECT.top + 5, 250, 20);
        self.draw_text_left(
            surf,
            left_hdr,
            0,
            &self.doc.title,
            Weight::Bold,
            12,
            c(p.text),
        );

        let badge = format!(
            "F{}/{} · {} ({z_mode})",
            self.doc.current_frame + 1,
            self.doc.frames.len(),
            format_zoom_x(eff_zoom),
        );
        let badge_rect = Rect::from_xywh(STAGE_RECT.right - 168, STAGE_RECT.top + 5, 156, 20);
        surf.fill_rounded_rect(badge_rect, 4, Color::rgb(24, 34, 58));
        surf.draw_rounded_outline(badge_rect, 4, Color::rgb(56, 189, 248));
        self.draw_text_centered(
            surf,
            badge_rect,
            &badge,
            Weight::Bold,
            11,
            Color::rgb(186, 230, 253),
        );

        // Outer luminous studio bevel around preview canvas
        let frame_rect = Rect::from_xywh(
            STAGE_IMG_RECT.left - 2,
            STAGE_IMG_RECT.top - 2,
            STAGE_IMG_RECT.width() + 4,
            STAGE_IMG_RECT.height() + 4,
        );
        surf.fill_rounded_rect(frame_rect, 6, Color::rgb(20, 28, 46));
        surf.draw_rounded_outline(
            frame_rect,
            6,
            if self.hover == Some(UiTarget::Stage) {
                Color::rgb(56, 189, 248)
            } else {
                Color::rgb(52, 68, 98)
            },
        );

        // Blit composited 384x240 frame into 464x290 stage rect (pure integer nearest scaling)
        if let Some((_, ref img, _)) = self.preview_cache {
            let sw = STAGE_IMG_RECT.width();
            let sh = STAGE_IMG_RECT.height();
            let iw = img.width as i32;
            let ih = img.height as i32;
            let show_checker = self.doc.style.wallpaper == Wallpaper::None;

            for dy in 0..sh {
                let sy = ((dy * ih) / sh).clamp(0, ih - 1) as u32;
                let wy = STAGE_IMG_RECT.top + dy;
                for dx in 0..sw {
                    let sx = ((dx * iw) / sw).clamp(0, iw - 1) as u32;
                    let px = img.get(sx, sy);
                    let col = if show_checker {
                        let bg = if ((dx >> 3) + (dy >> 3)) & 1 == 0 {
                            Color::rgb(22, 28, 44)
                        } else {
                            Color::rgb(34, 42, 62)
                        };
                        blend_over_opaque(bg, px)
                    } else {
                        let (r, g, b, _) = RgbaImage::unpack(px);
                        Color::rgb(r, g, b)
                    };
                    surf.put_rgb(STAGE_IMG_RECT.left + dx, wy, col);
                }
            }
        }

        // Bottom Stage Hint Bar (strictly measured & clipped)
        let cur = self.doc.active_frame();
        let hint = format!(
            "Click stage to aim cursor ({},{}) · Ripple:{} · HUD:{} · Out {}x{}",
            cur.cursor_x,
            cur.cursor_y,
            if cur.click_ripple { "ON" } else { "OFF" },
            if cur.key_hud.is_empty() { "Off" } else { &cur.key_hud },
            OUT_W,
            OUT_H,
        );
        let hint_rect = Rect::from_xywh(
            STAGE_RECT.left + 10,
            STAGE_IMG_RECT.bottom + 5,
            STAGE_RECT.width() - 20,
            20,
        );
        self.draw_text_centered(surf, hint_rect, &hint, Weight::Regular, 11, c(p.muted));
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(
                INSPECTOR_RECT.left,
                INSPECTOR_RECT.top,
                INSPECTOR_RECT.left + 1,
                INSPECTOR_RECT.bottom,
            ),
            c(p.line),
        );

        let cur = self.doc.active_frame();
        let eff = self.doc.current_effective_zoom();

        // Section 1: Zoom Keyframe & Cursor
        self.draw_text_left(
            surf,
            Rect::from_xywh(676, 72, 128, 18),
            0,
            "ZOOM KEYFRAME",
            Weight::Bold,
            11,
            c(p.muted),
        );
        let z_tag = format!(
            "{} {}",
            format_zoom_x(eff),
            if cur.zoom_kf.is_some() { "Key" } else { "Auto" }
        );
        self.draw_text_centered(
            surf,
            Rect::from_xywh(804, 72, 68, 18),
            &z_tag,
            Weight::Bold,
            11,
            Color::rgb(56, 189, 248),
        );

        for (i, &z) in ZOOM_PRESETS.iter().enumerate() {
            let lbl = format!("{z}%");
            self.draw_pill(
                surf,
                layout::zoom_preset_rect(i),
                &lbl,
                cur.zoom_kf == Some(z),
                true,
                self.hover == Some(UiTarget::ZoomPreset(i)),
                p,
            );
        }
        self.draw_pill(
            surf,
            layout::zoom_auto_rect(),
            "Auto Ease",
            cur.zoom_kf.is_none(),
            true,
            self.hover == Some(UiTarget::ZoomAutoEase),
            p,
        );
        self.draw_checkbox_row(
            surf,
            layout::click_ripple_rect(),
            "Ripple",
            cur.click_ripple,
            self.hover == Some(UiTarget::ClickRippleToggle),
            p,
        );

        let focus_str = format!("Cursor ({}, {})", cur.cursor_x, cur.cursor_y);
        self.draw_text_left(
            surf,
            Rect::from_xywh(676, 154, 130, 22),
            0,
            &focus_str,
            Weight::Regular,
            11,
            c(p.text),
        );
        self.draw_pill(
            surf,
            layout::center_cursor_rect(),
            "Center",
            false,
            true,
            self.hover == Some(UiTarget::CenterCursor),
            p,
        );

        // Section 2: Keystroke HUD
        surf.fill_rect(Rect::from_xywh(676, 180, 196, 1), c(p.line));
        self.draw_text_left(
            surf,
            Rect::from_xywh(676, 184, 196, 18),
            0,
            "KEYSTROKE HUD PILL",
            Weight::Bold,
            11,
            c(p.muted),
        );
        for (i, &preset) in HUD_PRESETS.iter().enumerate() {
            let lbl = if preset.is_empty() { "Off" } else { preset };
            self.draw_pill(
                surf,
                layout::hud_preset_rect(i),
                lbl,
                cur.key_hud == preset,
                true,
                self.hover == Some(UiTarget::HudPreset(i)),
                p,
            );
        }
        self.draw_textbox(
            surf,
            layout::hud_input_rect(),
            &cur.key_hud,
            "Custom key HUD (e.g. Ctrl+S)",
            self.doc.focus == FocusField::HudInput,
            self.hover == Some(UiTarget::HudInput),
            p,
        );

        // Section 3: Trim & Speed
        surf.fill_rect(Rect::from_xywh(676, 266, 196, 1), c(p.line));
        let trim_hdr = format!(
            "TRIM & SPEED (F{}..F{})",
            self.doc.trim_in + 1,
            self.doc.trim_out + 1
        );
        self.draw_text_left(
            surf,
            Rect::from_xywh(676, 270, 196, 18),
            0,
            &trim_hdr,
            Weight::Bold,
            11,
            c(p.muted),
        );
        self.draw_pill(surf, layout::trim_in_rect(), "Set In", false, true, self.hover == Some(UiTarget::TrimIn), p);
        self.draw_pill(surf, layout::trim_out_rect(), "Set Out", false, true, self.hover == Some(UiTarget::TrimOut), p);
        self.draw_pill(surf, layout::trim_full_rect(), "Full", false, true, self.hover == Some(UiTarget::TrimFull), p);

        for (i, sp) in SpeedMode::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::speed_rect(i),
                sp.label(),
                self.doc.speed == sp,
                true,
                self.hover == Some(UiTarget::Speed(i)),
                p,
            );
        }

        // Section 4: PNG Import Path
        surf.fill_rect(Rect::from_xywh(676, 358, 196, 1), c(p.line));
        self.draw_text_left(
            surf,
            Rect::from_xywh(676, 362, 196, 16),
            0,
            "IMPORT PNG PATH",
            Weight::Bold,
            10,
            c(p.muted),
        );
        self.draw_textbox(
            surf,
            layout::import_path_rect(),
            &self.doc.import_path,
            "/home/capture.png",
            self.doc.focus == FocusField::ImportPath,
            self.hover == Some(UiTarget::ImportPathInput),
            p,
        );
    }

    fn draw_timeline(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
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

        // Top timeline bar controls
        self.draw_pill(surf, layout::first_frame_rect(), "|<", false, self.doc.current_frame > 0, self.hover == Some(UiTarget::FirstFrame), p);
        self.draw_pill(surf, layout::prev_frame_rect(), "<", false, self.doc.frames.len() > 1, self.hover == Some(UiTarget::PrevFrame), p);
        self.draw_pill(surf, layout::next_frame_rect(), ">", false, self.doc.frames.len() > 1, self.hover == Some(UiTarget::NextFrame), p);
        self.draw_pill(surf, layout::last_frame_rect(), ">|", false, self.doc.current_frame + 1 < self.doc.frames.len(), self.hover == Some(UiTarget::LastFrame), p);

        self.draw_pill(surf, layout::dup_frame_rect(), "Dup Frame", false, true, self.hover == Some(UiTarget::DupFrame), p);
        self.draw_pill(surf, layout::del_frame_rect(), "Del Frame", false, self.doc.frames.len() > 1, self.hover == Some(UiTarget::DelFrame), p);
        self.draw_pill(surf, layout::move_left_rect(), "Move <", false, self.doc.current_frame > 0, self.hover == Some(UiTarget::MoveFrameLeft), p);
        self.draw_pill(surf, layout::move_right_rect(), "Move >", false, self.doc.current_frame + 1 < self.doc.frames.len(), self.hover == Some(UiTarget::MoveFrameRight), p);

        // Summary info on right side of timeline bar (strictly fitted)
        let trim_n = self.doc.trimmed_frame_count();
        let total_ms = (trim_n as u32) * self.doc.frame_interval_ms();
        let sec = total_ms / 1000;
        let dec = (total_ms % 1000) / 10;
        let info = format!(
            "Frames: {} | Trim: F{}..F{} ({trim_n}f) | {} FPS {} ({sec}.{:02}s)",
            self.doc.frames.len(),
            self.doc.trim_in + 1,
            self.doc.trim_out + 1,
            self.doc.fps,
            self.doc.speed.label(),
            dec
        );
        self.draw_text_left(
            surf,
            Rect::from_xywh(424, 425, 448, 24),
            4,
            &info,
            Weight::Regular,
            11,
            c(p.muted),
        );

        // Horizontal Frame Strip Cards (up to 10 visible cards)
        let vis = self.doc.visible_timeline_count();
        let ((wr1, wg1, wb1), (wr2, wg2, wb2)) = self.doc.style.wallpaper.swatch_rgb();

        for slot in 0..vis {
            let fi = self.doc.timeline_scroll + slot;
            let fr = &self.doc.frames[fi];
            let card = layout::frame_card_rect(slot);
            let is_cur = fi == self.doc.current_frame;
            let hovered = self.hover == Some(UiTarget::FrameCard(slot));
            let in_trim = fi >= self.doc.trim_in && fi <= self.doc.trim_out;

            let bg = if is_cur {
                Color::rgb(24, 42, 74)
            } else if hovered {
                c(p.raised)
            } else if in_trim {
                c(p.surface)
            } else {
                Color::rgb(14, 18, 28)
            };
            let border = if is_cur {
                Color::rgb(56, 189, 248)
            } else if hovered {
                c(p.accent)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(card, 5, bg);
            surf.draw_rounded_outline(card, 5, border);

            // Top Trim Indicator Bar
            let bar_col = if fi == self.doc.trim_in || fi == self.doc.trim_out {
                Color::rgb(56, 189, 248)
            } else if in_trim {
                Color::rgb(16, 185, 129)
            } else {
                Color::rgb(51, 65, 85)
            };
            surf.fill_rect(Rect::from_xywh(card.left + 4, card.top + 3, card.width() - 8, 3), bar_col);

            // Mini Thumbnail (`74 x 42`) with wallpaper backdrop + sampled capture + cursor pip
            let th = Rect::from_xywh(card.left + 4, card.top + 8, card.width() - 8, 42);
            for ty in 0..th.height() {
                let r = (wr1 as i32 + ((wr2 as i32 - wr1 as i32) * ty) / th.height()) as u8;
                let g = (wg1 as i32 + ((wg2 as i32 - wg1 as i32) * ty) / th.height()) as u8;
                let b = (wb1 as i32 + ((wb2 as i32 - wb1 as i32) * ty) / th.height()) as u8;
                surf.fill_rect(
                    Rect::from_xywh(th.left, th.top + ty, th.width(), 1),
                    Color::rgb(r, g, b),
                );
            }
            let cap_r = Rect::from_xywh(th.left + 5, th.top + 4, th.width() - 10, th.height() - 8);
            let cw = fr.capture.width as i32;
            let ch = fr.capture.height as i32;
            for py in 0..cap_r.height() {
                let sy = ((py * ch) / cap_r.height().max(1)).clamp(0, ch - 1) as u32;
                for px in 0..cap_r.width() {
                    let sx = ((px * cw) / cap_r.width().max(1)).clamp(0, cw - 1) as u32;
                    let (cr, cg, cb, _) = RgbaImage::unpack(fr.capture.get(sx, sy));
                    let dim = if in_trim { 1 } else { 2 };
                    surf.put_rgb(cap_r.left + px, cap_r.top + py, Color::rgb(cr / dim, cg / dim, cb / dim));
                }
            }
            // Cursor & ripple pip inside thumbnail
            let mx = th.left + (fr.cursor_x * th.width()) / OUT_W as i32;
            let my = th.top + (fr.cursor_y * th.height()) / OUT_H as i32;
            if fr.click_ripple {
                surf.draw_rounded_outline(Rect::from_xywh(mx - 4, my - 4, 8, 8), 4, Color::rgb(56, 189, 248));
            }
            surf.fill_rect(Rect::from_xywh(mx - 1, my - 1, 3, 3), Color::rgb(255, 255, 255));

            // Frame Number + Zoom Badge row
            let eff = effective_zoom_pct(&self.doc.frames, fi);
            let row1 = format!(
                "F{} {}",
                fi + 1,
                format_zoom_x(eff)
            );
            let row1_col = if fr.zoom_kf.is_some() {
                Color::rgb(196, 181, 253)
            } else if is_cur {
                Color::rgb(186, 230, 253)
            } else {
                c(p.text)
            };
            self.draw_text_left(
                surf,
                Rect::from_xywh(card.left + 2, card.top + 52, card.width() - 4, 16),
                2,
                &row1,
                if is_cur { Weight::Bold } else { Weight::Regular },
                10,
                row1_col,
            );

            // Bottom tag: Keystroke HUD or Ripple or Frame Label
            let tag = if !fr.key_hud.is_empty() {
                fr.key_hud.clone()
            } else if fr.click_ripple {
                String::from("Ripple")
            } else {
                fr.label.clone()
            };
            let tag_col = if !fr.key_hud.is_empty() {
                Color::rgb(56, 189, 248)
            } else if fr.click_ripple {
                Color::rgb(52, 211, 153)
            } else {
                c(p.muted)
            };
            self.draw_text_left(
                surf,
                Rect::from_xywh(card.left + 2, card.top + 70, card.width() - 4, 16),
                2,
                &tag,
                Weight::Regular,
                10,
                tag_col,
            );
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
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
        let line = format!(
            "{}  |  Space:Play  Left/Right:Frame  R:Ripple  1-4/A:Zoom  I/O:Trim  Ctrl+Z/Y:Undo  Ctrl+S:Save  Ctrl+E:GIF",
            self.doc.status
        );
        self.draw_text_left(surf, STATUS_RECT, 8, &line, Weight::Regular, 11, c(p.text));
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
        "ScreenCraft",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees strict 64 KiB bare-metal user stack safety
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
                        app.win_drag = None;
                        app.stage_dragging = false;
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
                    let ts = now_ms();
                    let act_nid = act.node_id;
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut io_log = None;
                    let mut logger = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("screencraft"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut logger,
                        ts,
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            let (outcome, io) = semantic::handle_semantic_act_with_io(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            );
                            io_log = io;
                            outcome
                        },
                    );
                    app.doc.sem_log = logger;
                    if let Some(io) = io_log {
                        if io.ok {
                            app.doc.sem_log.log_file(
                                ts,
                                LogActor::Agent,
                                io.verb,
                                &io.path,
                                &io.detail,
                            );
                        } else {
                            app.doc
                                .sem_log
                                .log_error(ts, act_nid, io.verb, &io.path, &io.detail);
                        }
                    }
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
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let hit = layout::hit_ui(p.x, p.y, app.doc.visible_timeline_count());
                            match hit {
                                Some(UiTarget::Stage) => {
                                    if let Some((cx, cy)) =
                                        layout::screen_to_canvas_point(p.x, p.y, app.last_crop)
                                    {
                                        app.doc.focus = FocusField::None;
                                        app.doc.set_cursor_pos(cx, cy);
                                        app.doc.sem_log.log_human(
                                            now_ms(),
                                            NID_STAGE,
                                            "cursor.set",
                                            "Preview Stage",
                                            &format!("({cx},{cy})"),
                                        );
                                        app.stage_dragging = true;
                                        redraw = true;
                                        user_interaction = true;
                                    }
                                }
                                Some(target) => {
                                    app.handle_ui_click(target);
                                    redraw = true;
                                    user_interaction = true;
                                }
                                None => {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
                                    user_interaction = true;
                                }
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else if app.stage_dragging {
                            if let Some((cx, cy)) =
                                layout::screen_to_canvas_point(p.x, p.y, app.last_crop)
                            {
                                let fr = app.doc.active_frame_mut();
                                if fr.cursor_x != cx || fr.cursor_y != cy {
                                    fr.cursor_x = cx;
                                    fr.cursor_y = cy;
                                    app.doc.status = format!(
                                        "Frame {} cursor & focus -> ({cx}, {cy})",
                                        app.doc.current_frame + 1
                                    );
                                    redraw = true;
                                }
                            }
                        } else {
                            let nh = layout::hit_ui(p.x, p.y, app.doc.visible_timeline_count());
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.stage_dragging {
                            app.stage_dragging = false;
                            let fr = app.doc.active_frame();
                            let (cx, cy) = (fr.cursor_x, fr.cursor_y);
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_STAGE,
                                "cursor.commit",
                                "Preview Stage",
                                &format!("({cx},{cy})"),
                            );
                            user_interaction = true;
                            redraw = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if TIMELINE_RECT.contains_point(p.x, p.y)
                            || STAGE_RECT.contains_point(p.x, p.y)
                        {
                            if p.wheel > 0 {
                                app.doc.prev_frame();
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_TIMELINE_STRIP,
                                    "wheel.frame",
                                    "Timeline",
                                    &format!("F{}", app.doc.current_frame + 1),
                                );
                                redraw = true;
                                user_interaction = true;
                            } else if p.wheel < 0 {
                                app.doc.next_frame();
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_TIMELINE_STRIP,
                                    "wheel.frame",
                                    "Timeline",
                                    &format!("F{}", app.doc.current_frame + 1),
                                );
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
                let interval = app.current_interval_ns();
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
