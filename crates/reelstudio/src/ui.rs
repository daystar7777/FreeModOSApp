//! ReelStudio — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, dark-glass studio aesthetic, centered 9:16 phone stage with
//! live composited preview, platform safe-zone guides, hook/caption templates, 16:9 crop
//! mini-map, 3-track beat-sync timeline, and zero-overflow `uitk::fonts::text_width` text.

use alloc::{boxed::Box, format, string::String, vec::Vec};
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
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DELETE, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, WS_VISIBLE,
};

use crate::engine::{now_ms, ReelDocument};
use crate::layout::{
    self, UiTarget, AUDIO_TRACK_RECT, CAPTION_TRACK_RECT, LANE_LEFT, LANE_WIDTH, LEFT_PANEL_RECT,
    PHONE_BEZEL_RECT, PHONE_SCREEN_RECT, RIGHT_PANEL_RECT, RULER_RECT, STAGE_PANEL_RECT,
    STATUS_RECT, TIMELINE_RECT, TOOLBAR_RECT, VIDEO_TRACK_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    beat_index_at, beat_ms, format_timecode_ms, BPM_PRESETS, ColorLook, FocusField, ReelClip,
    ReframePreset, SafeZone, TitlePosition, TitleTemplate, PAN_X_MAX, PAN_X_MIN, PAN_Y_MAX,
    PAN_Y_MIN, ZOOM_MAX, ZOOM_MIN,
};
use crate::render::{render_crop_minimap, render_vertical_frame};
use crate::semantic::{
    self, NID_APP_CTL, NID_BEAT_SNAP, NID_BPM_BASE, NID_CAPTION_INPUT, NID_CLIP_BASE,
    NID_EXPORT_FFMPEG, NID_EXPORT_GIF, NID_EXPORT_PNG, NID_EXPORT_SRT, NID_HOOK_INPUT, NID_LOAD,
    NID_LOOK_BASE, NID_LOOP, NID_NEW, NID_PAN_X_DEC, NID_PAN_X_INC, NID_PAN_X_SLIDER,
    NID_PAN_Y_DEC, NID_PAN_Y_INC, NID_PAN_Y_SLIDER, NID_PATH_INPUT, NID_PLAY_PAUSE,
    NID_POSITION_BASE, NID_REDO, NID_REFRAME_BASE, NID_RELOAD_DEMO, NID_SAFE_BASE, NID_SAVE,
    NID_SNAP_CUT, NID_STAGE, NID_TEMPLATE_BASE, NID_TIMELINE_RULER, NID_TL_ADD, NID_TL_DEL,
    NID_TL_DUP, NID_TL_NEXT, NID_TL_PREV, NID_TL_START, NID_TL_TRIM_LONGER, NID_TL_TRIM_SHORTER,
    NID_UNDO, NID_ZOOM_DEC, NID_ZOOM_INC, NID_ZOOM_SLIDER,
};

const PLAYBACK_STEP_MS: u32 = 50; // 20 fps smooth software playback

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Window(i32, i32),
    PanXSlider,
    PanYSlider,
    ZoomSlider,
    StagePan {
        start_x: i32,
        start_y: i32,
        orig_pan_x: i32,
        orig_pan_y: i32,
    },
    TimelineScrub,
}

/// Measure and truncate `text` with `"..."` so its rendered width in `uitk::fonts`
/// NEVER exceeds `max_w` pixels (zero text overflow/clipping guarantee).
fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let budget = max_w - ell_w;
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

/// Word-wrap `text` using exact `uitk::fonts::text_width` measurements into at most
/// `max_lines` lines, each strictly `<= max_w` pixels wide.
fn wrap_text_measured(weight: Weight, px: u16, text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if max_w <= 8 || max_lines == 0 {
        return lines;
    }
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if cur.is_empty() {
            if fonts::text_width(weight, px, word) <= max_w {
                cur.push_str(word);
            } else {
                cur = fit_text(weight, px, word, max_w);
            }
        } else {
            let mut candidate = cur.clone();
            candidate.push(' ');
            candidate.push_str(word);
            if fonts::text_width(weight, px, &candidate) <= max_w {
                cur = candidate;
            } else {
                lines.push(cur);
                if lines.len() >= max_lines {
                    // Truncate last line with ellipsis if remaining words exist
                    if let Some(last) = lines.last_mut() {
                        let mut with_more = last.clone();
                        with_more.push_str(" ...");
                        *last = fit_text(weight, px, &with_more, max_w);
                    }
                    return lines;
                }
                cur = if fonts::text_width(weight, px, word) <= max_w {
                    String::from(word)
                } else {
                    fit_text(weight, px, word, max_w)
                };
            }
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    lines
}

/// Compute a fast pure-integer cache key for the currently displayed video frame
/// so hovering buttons or typing text never re-rasterizes identical video pixels.
fn video_cache_key(clip: &ReelClip, permille: i32) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(&mut h, clip.scene as u64);
    mix(&mut h, clip.pan_x as i64 as u64);
    mix(&mut h, clip.pan_y as i64 as u64);
    mix(&mut h, clip.zoom_pct as u64);
    mix(&mut h, clip.reframe as u64);
    mix(&mut h, clip.look as u64);
    // Quantize permille to 10ms-equivalent granularity (0..250 steps)
    mix(&mut h, (permille / 4) as u64);
    if h == 0 { 1 } else { h }
}

fn blit_rgba_opaque(surf: &mut SurfaceMut<'_>, dst: Rect, img: &RgbaImage) {
    let w = dst.width().min(img.width as i32);
    let h = dst.height().min(img.height as i32);
    for y in 0..h {
        let row = (y as usize) * (img.width as usize);
        let sy = dst.top + y;
        for x in 0..w {
            let (r, g, b, _) = RgbaImage::unpack(img.pixels[row + (x as usize)]);
            surf.put_rgb(dst.left + x, sy, Color::rgb(r, g, b));
        }
    }
}

pub struct App {
    doc: ReelDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    drag: DragMode,
    next_tick_ns: u64,
    semantic_hash: u64,
    cached_stage: Option<(u64, RgbaImage)>,
    cached_minimap: Option<(u64, RgbaImage)>,
}

impl App {
    pub fn new() -> Self {
        let doc = ReelDocument::new();
        let now = syscall::clock_ns();
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            drag: DragMode::None,
            next_tick_ns: now.saturating_add((PLAYBACK_STEP_MS as u64) * 1_000_000),
            semantic_hash: 0,
            cached_stage: None,
            cached_minimap: None,
        }
    }

    fn reset_playback_timer(&mut self) {
        let now = syscall::clock_ns();
        self.next_tick_ns = now.saturating_add((PLAYBACK_STEP_MS as u64) * 1_000_000);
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
            "reelstudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn ensure_frame_caches(&mut self) {
        let (ci, _local_ms, permille) = self.doc.project.locate_time(self.doc.playhead_ms);
        let clip = self.doc.project.clips[ci].clone();
        let key = video_cache_key(&clip, permille);

        let need_stage = self
            .cached_stage
            .as_ref()
            .map(|(k, _)| *k != key)
            .unwrap_or(true);
        if need_stage {
            let stage_img = render_vertical_frame(
                &clip,
                permille,
                PHONE_SCREEN_RECT.width() as u32,
                PHONE_SCREEN_RECT.height() as u32,
                false,
            );
            self.cached_stage = Some((key, stage_img));
        }

        let mm = layout::minimap_box_rect();
        let need_mm = self
            .cached_minimap
            .as_ref()
            .map(|(k, _)| *k != key)
            .unwrap_or(true);
        if need_mm {
            let mm_img = render_crop_minimap(&clip, permille, mm.width() as u32, mm.height() as u32);
            self.cached_minimap = Some((key, mm_img));
        }
    }

    fn handle_ui_click(&mut self, target: UiTarget, px: i32, py: i32) {
        let ts = now_ms();
        // Clicking any non-input clears keyboard focus
        if !matches!(
            target,
            UiTarget::HookInput | UiTarget::CaptionInput | UiTarget::ProjectPathInput
        ) {
            self.doc.focus = FocusField::None;
        }

        match target {
            UiTarget::NewProj => {
                self.doc.new_blank_project();
                self.doc.sem_log.log_human(ts, NID_NEW, "new", "project", "blank 9:16");
            }
            UiTarget::SaveProj => {
                if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_SAVE, "save", "project", &self.doc.project_path);
                }
            }
            UiTarget::LoadProj => {
                if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_LOAD, "load", "project", &self.doc.project_path);
                }
            }
            UiTarget::ExportGif => {
                if let Err(e) = self.doc.export_gif_to_fs(&mut self.fs) {
                    self.doc.status = format!("GIF export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_GIF, "export.gif", "reel_preview.gif", "ok");
                }
            }
            UiTarget::ExportPng => {
                if let Err(e) = self.doc.export_cover_png_to_fs(&mut self.fs) {
                    self.doc.status = format!("PNG export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_PNG, "export.png", "reel_cover.png", "ok");
                }
            }
            UiTarget::ExportSrt => {
                if let Err(e) = self.doc.export_srt_to_fs(&mut self.fs) {
                    self.doc.status = format!("SRT export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_SRT, "export.srt", "reel_captions.srt", "ok");
                }
            }
            UiTarget::ExportFfmpeg => {
                if let Err(e) = self.doc.export_ffmpeg_to_fs(&mut self.fs) {
                    self.doc.status = format!("FFmpeg export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_FFMPEG, "export.ffmpeg", "reel_render.sh", "ok");
                }
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "history", &self.doc.status);
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "history", &self.doc.status);
            }
            UiTarget::SafeZoneBtn(i) => {
                if let Some(&sz) = SafeZone::ALL.get(i) {
                    self.doc.set_safe_zone(sz);
                    self.doc.sem_log.log_human(ts, NID_SAFE_BASE + i as u32, "safe_zone", sz.name(), sz.key());
                }
            }
            UiTarget::LoopToggle => {
                self.doc.toggle_loop();
                self.doc.sem_log.log_human(ts, NID_LOOP, "toggle", "Loop Playback", if self.doc.project.loop_playback { "on" } else { "off" });
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.reset_playback_timer();
                self.doc.sem_log.log_human(ts, NID_RELOAD_DEMO, "demo", "project", "showcase");
            }
            UiTarget::PlayPause => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                self.doc.sem_log.log_human(ts, NID_PLAY_PAUSE, "play", "transport", if self.doc.playing { "playing" } else { "paused" });
            }

            UiTarget::ReframePresetBtn(i) => {
                if let Some(&pr) = ReframePreset::ALL.get(i) {
                    self.doc.set_reframe_preset(pr);
                    self.doc.sem_log.log_human(ts, NID_REFRAME_BASE + i as u32, "reframe", pr.name(), pr.key());
                }
            }
            UiTarget::PanXTrack => {
                self.doc.push_undo();
                let v = layout::pan_x_from_track(px);
                self.doc.set_pan_live_no_undo(v, self.doc.active().pan_y);
                self.drag = DragMode::PanXSlider;
            }
            UiTarget::PanXDec => {
                self.doc.adjust_pan_x(-10);
                let v = self.doc.active().pan_x;
                self.doc.sem_log.log_human(ts, NID_PAN_X_DEC, "pan_x", "Horizontal Pan", &format!("{:+}%", v));
            }
            UiTarget::PanXInc => {
                self.doc.adjust_pan_x(10);
                let v = self.doc.active().pan_x;
                self.doc.sem_log.log_human(ts, NID_PAN_X_INC, "pan_x", "Horizontal Pan", &format!("{:+}%", v));
            }
            UiTarget::PanYTrack => {
                self.doc.push_undo();
                let v = layout::pan_y_from_track(px);
                self.doc.set_pan_live_no_undo(self.doc.active().pan_x, v);
                self.drag = DragMode::PanYSlider;
            }
            UiTarget::PanYDec => {
                self.doc.adjust_pan_y(-5);
                let v = self.doc.active().pan_y;
                self.doc.sem_log.log_human(ts, NID_PAN_Y_DEC, "pan_y", "Vertical Pan", &format!("{:+}%", v));
            }
            UiTarget::PanYInc => {
                self.doc.adjust_pan_y(5);
                let v = self.doc.active().pan_y;
                self.doc.sem_log.log_human(ts, NID_PAN_Y_INC, "pan_y", "Vertical Pan", &format!("{:+}%", v));
            }
            UiTarget::ZoomTrack => {
                let v = layout::zoom_from_track(px);
                self.doc.set_zoom_pct(v);
                self.drag = DragMode::ZoomSlider;
            }
            UiTarget::ZoomDec => {
                self.doc.adjust_zoom(-10);
                let z = self.doc.active().zoom_pct;
                self.doc.sem_log.log_human(ts, NID_ZOOM_DEC, "zoom", "Reframe Zoom", &format!("{}%", z));
            }
            UiTarget::ZoomInc => {
                self.doc.adjust_zoom(10);
                let z = self.doc.active().zoom_pct;
                self.doc.sem_log.log_human(ts, NID_ZOOM_INC, "zoom", "Reframe Zoom", &format!("{}%", z));
            }
            UiTarget::ColorLookBtn(i) => {
                if let Some(&look) = ColorLook::ALL.get(i) {
                    self.doc.set_color_look(look);
                    self.doc.sem_log.log_human(ts, NID_LOOK_BASE + i as u32, "look", look.name(), look.key());
                }
            }

            UiTarget::PhoneStage => {
                self.doc.push_undo();
                let orig_pan_x = self.doc.active().pan_x;
                let orig_pan_y = self.doc.active().pan_y;
                self.drag = DragMode::StagePan {
                    start_x: px,
                    start_y: py,
                    orig_pan_x,
                    orig_pan_y,
                };
            }

            UiTarget::HookInput => {
                self.doc.push_undo();
                self.doc.focus = FocusField::HookText;
                self.doc.status = String::from("Editing Hook Headline — Enter to confirm");
                self.doc.sem_log.log_human(ts, NID_HOOK_INPUT, "focus", "Hook Headline", "editing");
            }
            UiTarget::CaptionInput => {
                self.doc.push_undo();
                self.doc.focus = FocusField::CaptionText;
                self.doc.status = String::from("Editing Caption Subtitle — Enter to confirm");
                self.doc.sem_log.log_human(ts, NID_CAPTION_INPUT, "focus", "Caption Subtitle", "editing");
            }
            UiTarget::TemplateBtn(i) => {
                if let Some(&tpl) = TitleTemplate::ALL.get(i) {
                    self.doc.set_title_template(tpl);
                    self.doc.sem_log.log_human(ts, NID_TEMPLATE_BASE + i as u32, "template", tpl.name(), tpl.key());
                }
            }
            UiTarget::PositionBtn(i) => {
                if let Some(&pos) = TitlePosition::ALL.get(i) {
                    self.doc.set_title_position(pos);
                    self.doc.sem_log.log_human(ts, NID_POSITION_BASE + i as u32, "position", pos.name(), pos.key());
                }
            }
            UiTarget::ProjectPathInput => {
                self.doc.focus = FocusField::ProjectPath;
                self.doc.status = String::from("Editing .reel.json path — Enter to save");
                self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "focus", "Project File Path", "editing");
            }

            UiTarget::TlStart => {
                self.doc.jump_to_start();
                self.doc.sem_log.log_human(ts, NID_TL_START, "seek", "playhead", "0ms");
            }
            UiTarget::TlPrevClip => {
                self.doc.prev_clip();
                let nm = self.doc.active().name.clone();
                self.doc.sem_log.log_human(ts, NID_TL_PREV, "clip.select", &nm, "prev");
            }
            UiTarget::TlNextClip => {
                self.doc.next_clip();
                let nm = self.doc.active().name.clone();
                self.doc.sem_log.log_human(ts, NID_TL_NEXT, "clip.select", &nm, "next");
            }
            UiTarget::TlAddClip => {
                self.doc.add_clip();
                self.doc.sem_log.log_human(ts, NID_TL_ADD, "clip.add", "timeline", &format!("{} clips", self.doc.project.clips.len()));
            }
            UiTarget::TlDupClip => {
                self.doc.duplicate_active_clip();
                self.doc.sem_log.log_human(ts, NID_TL_DUP, "clip.dup", "timeline", &format!("{} clips", self.doc.project.clips.len()));
            }
            UiTarget::TlDelClip => {
                self.doc.delete_active_clip();
                self.doc.sem_log.log_human(ts, NID_TL_DEL, "clip.delete", "timeline", &format!("{} clips", self.doc.project.clips.len()));
            }
            UiTarget::TlTrimShorter => {
                self.doc.trim_active_clip(-1);
                let dur = self.doc.active().duration_ms;
                self.doc.sem_log.log_human(ts, NID_TL_TRIM_SHORTER, "clip.trim", "timeline", &format!("-1 -> {}ms", dur));
            }
            UiTarget::TlTrimLonger => {
                self.doc.trim_active_clip(1);
                let dur = self.doc.active().duration_ms;
                self.doc.sem_log.log_human(ts, NID_TL_TRIM_LONGER, "clip.trim", "timeline", &format!("+1 -> {}ms", dur));
            }
            UiTarget::BpmBtn(i) => {
                if let Some(&bpm) = BPM_PRESETS.get(i) {
                    self.doc.set_bpm(bpm);
                    self.doc.sem_log.log_human(ts, NID_BPM_BASE + i as u32, "bpm", "tempo", &format!("{}bpm", bpm));
                }
            }
            UiTarget::BeatSnapToggle => {
                self.doc.toggle_beat_snap();
                self.doc.sem_log.log_human(ts, NID_BEAT_SNAP, "toggle", "Beat-Snap Grid", if self.doc.project.beat_snap { "on" } else { "off" });
            }
            UiTarget::SnapCutBtn => {
                self.doc.snap_active_clip_to_beat();
                let dur = self.doc.active().duration_ms;
                self.doc.sem_log.log_human(ts, NID_SNAP_CUT, "clip.snap", "timeline", &format!("{}ms", dur));
            }
            UiTarget::TimelineRuler => {
                let total = self.doc.project.total_duration_ms();
                let ms = layout::lane_x_to_ms(px, total);
                self.doc.seek_ms(ms, true);
                self.drag = DragMode::TimelineScrub;
            }
            UiTarget::ClipBar(i) => {
                self.doc.select_clip(i);
                let nm = self.doc.active().name.clone();
                self.doc.sem_log.log_human(ts, NID_CLIP_BASE + i as u32, "clip.select", &nm, &format!("C{}", i + 1));
            }
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;

        // Focused text input mode
        if self.doc.focus != FocusField::None && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    self.doc.status = String::from("Finished text editing");
                    self.doc.sem_log.log_human(ts, NID_APP_CTL, "text.cancel", "editor", "esc");
                    return true;
                }
                VK_RETURN => {
                    let prev_focus = self.doc.focus;
                    if prev_focus == FocusField::ProjectPath {
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                    } else {
                        self.doc.status = String::from("Applied title/caption text");
                        if prev_focus == FocusField::HookText {
                            let val = self.doc.active().hook_text.clone();
                            self.doc.sem_log.log_human(ts, NID_HOOK_INPUT, "text.commit", "Hook Headline", &val);
                        } else if prev_focus == FocusField::CaptionText {
                            let val = self.doc.active().caption_text.clone();
                            self.doc.sem_log.log_human(ts, NID_CAPTION_INPUT, "text.commit", "Caption Subtitle", &val);
                        }
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    return self.doc.backspace_focused();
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
                        return self.doc.push_char_to_focused(ch);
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
                            self.doc.sem_log.log_human(ts, NID_UNDO, "key.undo", "history", &self.doc.status);
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_REDO, "key.redo", "history", &self.doc.status);
                        }
                        return ok;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_SAVE, "key.save", "project", &self.doc.project_path);
                        }
                        return true;
                    }
                    b'e' => {
                        if let Err(e) = self.doc.export_gif_to_fs(&mut self.fs) {
                            self.doc.status = format!("GIF export failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_EXPORT_GIF, "key.export_gif", "reel_preview.gif", "ok");
                        }
                        return true;
                    }
                    b'd' => {
                        self.doc.duplicate_active_clip();
                        self.doc.sem_log.log_human(ts, NID_TL_DUP, "key.dup", "timeline", &format!("{} clips", self.doc.project.clips.len()));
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
                self.doc.sem_log.log_human(ts, NID_PLAY_PAUSE, "key.play", "transport", if self.doc.playing { "playing" } else { "paused" });
                return true;
            }
            VK_LEFT => {
                self.doc.prev_clip();
                let nm = self.doc.active().name.clone();
                self.doc.sem_log.log_human(ts, NID_TL_PREV, "key.prev_clip", &nm, "prev");
                return true;
            }
            VK_RIGHT => {
                self.doc.next_clip();
                let nm = self.doc.active().name.clone();
                self.doc.sem_log.log_human(ts, NID_TL_NEXT, "key.next_clip", &nm, "next");
                return true;
            }
            VK_DELETE => {
                self.doc.delete_active_clip();
                self.doc.sem_log.log_human(ts, NID_TL_DEL, "key.del_clip", "timeline", &format!("{} clips", self.doc.project.clips.len()));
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
                b'[' => {
                    self.doc.trim_active_clip(-1);
                    let dur = self.doc.active().duration_ms;
                    self.doc.sem_log.log_human(ts, NID_TL_TRIM_SHORTER, "key.trim", "timeline", &format!("{}ms", dur));
                    return true;
                }
                b']' => {
                    self.doc.trim_active_clip(1);
                    let dur = self.doc.active().duration_ms;
                    self.doc.sem_log.log_human(ts, NID_TL_TRIM_LONGER, "key.trim", "timeline", &format!("{}ms", dur));
                    return true;
                }
                b'b' => {
                    self.doc.toggle_beat_snap();
                    self.doc.sem_log.log_human(ts, NID_BEAT_SNAP, "key.beat_snap", "timeline", if self.doc.project.beat_snap { "on" } else { "off" });
                    return true;
                }
                b'g' => {
                    let next = match self.doc.project.safe_zone {
                        SafeZone::YouTubeShorts => SafeZone::InstagramReels,
                        SafeZone::InstagramReels => SafeZone::TikTok,
                        SafeZone::TikTok => SafeZone::Off,
                        SafeZone::Off => SafeZone::YouTubeShorts,
                    };
                    self.doc.set_safe_zone(next);
                    self.doc.sem_log.log_human(ts, NID_SAFE_BASE, "key.safe_zone", next.name(), next.key());
                    return true;
                }
                b'+' | b'=' => {
                    self.doc.adjust_zoom(10);
                    let z = self.doc.active().zoom_pct;
                    self.doc.sem_log.log_human(ts, NID_ZOOM_SLIDER, "key.zoom", "Reframe Zoom", &format!("{}%", z));
                    return true;
                }
                b'-' => {
                    self.doc.adjust_zoom(-10);
                    let z = self.doc.active().zoom_pct;
                    self.doc.sem_log.log_human(ts, NID_ZOOM_SLIDER, "key.zoom", "Reframe Zoom", &format!("{}%", z));
                    return true;
                }
                b'1'..=b'5' => {
                    let idx = (b - b'1') as usize;
                    if let Some(&look) = ColorLook::ALL.get(idx) {
                        self.doc.set_color_look(look);
                        self.doc.sem_log.log_human(ts, NID_LOOK_BASE + idx as u32, "key.look", look.name(), look.key());
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, &self.doc.project) {
            Some(UiTarget::HookInput | UiTarget::CaptionInput | UiTarget::ProjectPathInput) => {
                CURSOR_IBEAM
            }
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering (Zero-Overflow Text + Dark-Glass Studio Aesthetic)
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        self.ensure_frame_caches();
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "ReelStudio - 9:16 Vertical Short-Form Video Creator *"
        } else {
            "ReelStudio - 9:16 Vertical Short-Form Video Creator"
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
        self.draw_stage_panel(&mut surf, p);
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
        let fitted = fit_text(Weight::Regular, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Regular, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &fitted, ink, rect);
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
        let fitted = fit_text(Weight::Bold, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Bold, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tx,
            ty,
            &fitted,
            Color::rgb(255, 255, 255),
            rect,
        );
    }

    fn draw_section_label(
        &self,
        surf: &mut SurfaceMut<'_>,
        x: i32,
        y: i32,
        max_w: i32,
        text: &str,
        p: &gui_core::appearance::Palette,
    ) {
        let fitted = fit_text(Weight::Bold, 12, text, max_w);
        let clip = Rect::from_xywh(x, y, max_w, 16);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, x, y, &fitted, c(p.muted), clip);
    }

    fn draw_textbox(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        value: &str,
        placeholder: &str,
        focused: bool,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 4, c(p.inset));
        surf.draw_rounded_outline(rect, 4, if focused { c(p.accent) } else { c(p.line) });
        let inner = Rect::new(rect.left + 6, rect.top + 2, rect.right - 6, rect.bottom - 2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        let (display, ink) = if value.is_empty() && !focused {
            (fit_text(Weight::Regular, 12, placeholder, inner.width()), c(p.muted))
        } else {
            let mut s = String::from(value);
            if focused {
                s.push('|');
            }
            (fit_text(Weight::Regular, 12, &s, inner.width()), c(p.text))
        };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            inner.left,
            ty,
            &display,
            ink,
            inner,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_row(
        &self,
        surf: &mut SurfaceMut<'_>,
        label: &str,
        val_str: &str,
        track: Rect,
        dec_rect: Rect,
        inc_rect: Rect,
        val: i32,
        min_v: i32,
        max_v: i32,
        dec_hover: bool,
        inc_hover: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let lbl_rect = Rect::from_xywh(8, track.top, 48, track.height());
        let ty = track.top + (track.height() - FONT_H) / 2;
        let lbl_fit = fit_text(Weight::Regular, 12, label, lbl_rect.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            lbl_rect.left,
            ty,
            &lbl_fit,
            c(p.text),
            lbl_rect,
        );

        // Slider track body
        surf.fill_rounded_rect(track, 4, c(p.inset));
        surf.draw_rounded_outline(track, 4, c(p.line));

        // Proportional fill bar (centered at 0 when min < 0, left-aligned otherwise)
        let span = (max_v - min_v).max(1);
        let inner_w = (track.width() - 6).max(1);
        let pos_x = track.left + 3 + ((val.clamp(min_v, max_v) - min_v) * inner_w) / span;
        if min_v < 0 && max_v > 0 {
            let zero_x = track.left + 3 + ((-min_v) * inner_w) / span;
            let fx0 = zero_x.min(pos_x);
            let fx1 = zero_x.max(pos_x).max(fx0 + 2);
            surf.fill_rect_alpha(
                Rect::new(fx0, track.top + 3, fx1, track.bottom - 3),
                c(p.accent),
                110,
            );
            surf.fill_rect(Rect::from_xywh(zero_x, track.top + 2, 1, track.height() - 4), c(p.line));
        } else {
            surf.fill_rect_alpha(
                Rect::new(track.left + 3, track.top + 3, pos_x.max(track.left + 5), track.bottom - 3),
                c(p.accent),
                110,
            );
        }
        // Bright thumb indicator
        surf.fill_rounded_rect(
            Rect::from_xywh((pos_x - 2).clamp(track.left + 2, track.right - 6), track.top + 3, 4, track.height() - 6),
            2,
            c(p.accent),
        );

        // Centered numeric readout inside track
        let vfit = fit_text(Weight::Bold, 12, val_str, track.width() - 8);
        let vw = fonts::text_width(Weight::Bold, 12, &vfit);
        let vx = track.left + ((track.width() - vw) / 2).max(4);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            vx,
            ty,
            &vfit,
            Color::rgb(248, 250, 252),
            track,
        );

        self.draw_pill(surf, dec_rect, "-", false, val > min_v, dec_hover, p);
        self.draw_pill(surf, inc_rect, "+", false, val < max_v, inc_hover, p);
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(surf, layout::new_btn_rect(), "New", false, true, self.hover == Some(UiTarget::NewProj), p);
        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), p);

        surf.fill_rect(Rect::from_xywh(143, 39, 1, 22), c(p.line));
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
            layout::export_png_rect(),
            "PNG",
            Color::rgb(13, 148, 136),
            self.hover == Some(UiTarget::ExportPng),
            p,
        );
        self.draw_pill(surf, layout::export_srt_rect(), "SRT", false, true, self.hover == Some(UiTarget::ExportSrt), p);
        self.draw_pill(surf, layout::export_ffmpeg_rect(), "FFmpeg", false, true, self.hover == Some(UiTarget::ExportFfmpeg), p);

        surf.fill_rect(Rect::from_xywh(350, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(455, 39, 1, 22), c(p.line));
        for (i, sz) in SafeZone::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::safe_zone_rect(i),
                sz.short_label(),
                self.doc.project.safe_zone == sz,
                true,
                self.hover == Some(UiTarget::SafeZoneBtn(i)),
                p,
            );
        }

        surf.fill_rect(Rect::from_xywh(664, 39, 1, 22), c(p.line));
        self.draw_pill(
            surf,
            layout::loop_rect(),
            "Loop",
            self.doc.project.loop_playback,
            true,
            self.hover == Some(UiTarget::LoopToggle),
            p,
        );
        self.draw_pill(
            surf,
            layout::demo_rect(),
            "Demo",
            false,
            true,
            self.hover == Some(UiTarget::ReloadDemo),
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
            layout::play_rect(),
            play_lbl,
            play_col,
            self.hover == Some(UiTarget::PlayPause),
            p,
        );
    }

    fn draw_left_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LEFT_PANEL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(LEFT_PANEL_RECT.right - 1, LEFT_PANEL_RECT.top, LEFT_PANEL_RECT.right, LEFT_PANEL_RECT.bottom),
            c(p.line),
        );

        let clip = self.doc.active();

        self.draw_section_label(surf, 8, 74, 258, "16:9 -> 9:16 SMART REFRAME", p);
        for (i, pr) in ReframePreset::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::reframe_preset_rect(i),
                pr.short_label(),
                clip.reframe == pr,
                true,
                self.hover == Some(UiTarget::ReframePresetBtn(i)),
                p,
            );
        }

        self.draw_slider_row(
            surf,
            "Pan X",
            &format!("{:+}%", clip.pan_x),
            layout::pan_x_track_rect(),
            layout::pan_x_dec_rect(),
            layout::pan_x_inc_rect(),
            clip.pan_x,
            PAN_X_MIN,
            PAN_X_MAX,
            self.hover == Some(UiTarget::PanXDec),
            self.hover == Some(UiTarget::PanXInc),
            p,
        );
        self.draw_slider_row(
            surf,
            "Pan Y",
            &format!("{:+}%", clip.pan_y),
            layout::pan_y_track_rect(),
            layout::pan_y_dec_rect(),
            layout::pan_y_inc_rect(),
            clip.pan_y,
            PAN_Y_MIN,
            PAN_Y_MAX,
            self.hover == Some(UiTarget::PanYDec),
            self.hover == Some(UiTarget::PanYInc),
            p,
        );
        self.draw_slider_row(
            surf,
            "Zoom",
            &format!("{}%", clip.zoom_pct),
            layout::zoom_track_rect(),
            layout::zoom_dec_rect(),
            layout::zoom_inc_rect(),
            clip.zoom_pct,
            ZOOM_MIN,
            ZOOM_MAX,
            self.hover == Some(UiTarget::ZoomDec),
            self.hover == Some(UiTarget::ZoomInc),
            p,
        );

        surf.fill_rect(Rect::from_xywh(8, 223, 258, 1), c(p.line));
        self.draw_section_label(surf, 8, 229, 258, "COLOR LOOK FILTER", p);
        for (i, look) in ColorLook::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::color_look_rect(i),
                look.short_label(),
                clip.look == look,
                true,
                self.hover == Some(UiTarget::ColorLookBtn(i)),
                p,
            );
        }

        surf.fill_rect(Rect::from_xywh(8, 314, 258, 1), c(p.line));

        // 16:9 Source Crop Mini-Map card
        let card = layout::minimap_card_rect();
        surf.fill_rounded_rect(card, 6, c(p.surface));
        surf.draw_rounded_outline(card, 6, c(p.line));
        self.draw_section_label(surf, card.left + 6, card.top + 4, card.width() - 12, "16:9 CROP TRACKER", p);

        let mm_box = layout::minimap_box_rect();
        if let Some((_, ref mm_img)) = self.cached_minimap {
            blit_rgba_opaque(surf, mm_box, mm_img);
        } else {
            surf.fill_rect(mm_box, c(p.inset));
        }
        surf.draw_rect_outline(mm_box, c(p.line), 1);

        let info_x = mm_box.right + 8;
        let info_w = card.right - info_x - 6;
        let line1 = fit_text(Weight::Bold, 12, &clip.name, info_w);
        let beats = (clip.duration_ms + beat_ms(self.doc.project.bpm) / 2)
            / beat_ms(self.doc.project.bpm).max(1);
        let line2 = fit_text(
            Weight::Regular,
            12,
            &format!("{} ({} beats)", format_timecode_ms(clip.duration_ms), beats),
            info_w,
        );
        let line3 = fit_text(
            Weight::Regular,
            12,
            &format!("{} | {}", clip.reframe.short_label(), clip.look.short_label()),
            info_w,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            info_x,
            mm_box.top + 1,
            &line1,
            c(p.text),
            Rect::from_xywh(info_x, mm_box.top, info_w, 18),
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            info_x,
            mm_box.top + 19,
            &line2,
            c(p.accent),
            Rect::from_xywh(info_x, mm_box.top + 18, info_w, 18),
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            info_x,
            mm_box.top + 37,
            &line3,
            c(p.muted),
            Rect::from_xywh(info_x, mm_box.top + 36, info_w, 18),
        );
    }

    fn draw_stage_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Deep studio stage gradient backdrop
        surf.fill_vgrad_rect(
            STAGE_PANEL_RECT,
            Color::rgb(13, 17, 27),
            Color::rgb(8, 11, 18),
        );

        // Top stage telemetry header
        let hdr_left = Rect::from_xywh(STAGE_PANEL_RECT.left + 10, 72, 180, 16);
        let hdr_str = fit_text(Weight::Bold, 12, "9:16 STAGE · 1080x1920", hdr_left.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            hdr_left.left,
            hdr_left.top,
            &hdr_str,
            Color::rgb(148, 163, 184),
            hdr_left,
        );

        // Safe-Zone status badge (top right of stage)
        let badge_rect = Rect::from_xywh(STAGE_PANEL_RECT.right - 102, 71, 92, 17);
        let sz_active = self.doc.project.safe_zone != SafeZone::Off;
        let badge_bg = if sz_active {
            Color::rgb(190, 24, 93)
        } else {
            Color::rgb(30, 41, 59)
        };
        surf.fill_rounded_rect(badge_rect, 4, badge_bg);
        let sz_lbl = fit_text(
            Weight::Bold,
            12,
            self.doc.project.safe_zone.badge_label(),
            badge_rect.width() - 6,
        );
        let sz_w = fonts::text_width(Weight::Bold, 12, &sz_lbl);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            badge_rect.left + ((badge_rect.width() - sz_w) / 2).max(2),
            badge_rect.top + (badge_rect.height() - FONT_H) / 2,
            &sz_lbl,
            Color::rgb(255, 255, 255),
            badge_rect,
        );

        // Left & right subtle side telemetry pills beside phone frame
        let left_tag_x = STAGE_PANEL_RECT.left + 8;
        let left_tag_w = PHONE_BEZEL_RECT.left - left_tag_x - 8;
        self.draw_stage_chip(
            surf,
            Rect::from_xywh(left_tag_x, 124, left_tag_w, 22),
            &format!("C{}/{}", self.doc.active_clip + 1, self.doc.project.clips.len()),
            Color::rgb(56, 189, 248),
        );
        self.draw_stage_chip(
            surf,
            Rect::from_xywh(left_tag_x, 152, left_tag_w, 22),
            &format!("B{}", beat_index_at(self.doc.playhead_ms, self.doc.project.bpm)),
            Color::rgb(250, 204, 21),
        );
        self.draw_stage_chip(
            surf,
            Rect::from_xywh(left_tag_x, 180, left_tag_w, 22),
            &format!("{}%", self.doc.active().zoom_pct),
            Color::rgb(168, 85, 247),
        );

        let right_tag_x = PHONE_BEZEL_RECT.right + 8;
        let right_tag_w = STAGE_PANEL_RECT.right - right_tag_x - 8;
        self.draw_stage_chip(
            surf,
            Rect::from_xywh(right_tag_x, 124, right_tag_w, 22),
            &format!("{}bpm", self.doc.project.bpm),
            Color::rgb(16, 185, 129),
        );
        self.draw_stage_chip(
            surf,
            Rect::from_xywh(right_tag_x, 152, right_tag_w, 22),
            self.doc.active().look.short_label(),
            Color::rgb(244, 114, 182),
        );
        self.draw_stage_chip(
            surf,
            Rect::from_xywh(right_tag_x, 180, right_tag_w, 22),
            if self.doc.project.beat_snap { "SNAP" } else { "FREE" },
            if self.doc.project.beat_snap {
                Color::rgb(34, 211, 238)
            } else {
                Color::rgb(148, 163, 184)
            },
        );

        // Phone bezel drop shadow + metallic glass frame
        surf.draw_drop_shadow(PHONE_BEZEL_RECT, 14, 8, STAGE_PANEL_RECT);
        surf.fill_rounded_rect(PHONE_BEZEL_RECT, 14, Color::rgb(18, 24, 38));
        surf.draw_rounded_outline(PHONE_BEZEL_RECT, 14, Color::rgb(71, 85, 105));
        // Top speaker slot & bottom home pill
        surf.fill_rounded_rect(
            Rect::from_xywh(PHONE_BEZEL_RECT.left + 71, PHONE_BEZEL_RECT.top + 3, 36, 3),
            1,
            Color::rgb(51, 65, 85),
        );
        surf.fill_rounded_rect(
            Rect::from_xywh(PHONE_BEZEL_RECT.left + 66, PHONE_BEZEL_RECT.bottom - 5, 46, 2),
            1,
            Color::rgb(71, 85, 105),
        );

        // Blit live 9:16 composited video framebuffer
        if let Some((_, ref img)) = self.cached_stage {
            blit_rgba_opaque(surf, PHONE_SCREEN_RECT, img);
        } else {
            surf.fill_rect(PHONE_SCREEN_RECT, Color::rgb(10, 14, 22));
        }

        // Draw crisp Hook Title Banner & Caption Pill on stage (uitk::fonts measured!)
        self.draw_stage_titles(surf);

        // Draw authentic Platform Safe-Zone Overlays (Shorts / Reels / TikTok)
        if self.doc.project.safe_zone != SafeZone::Off {
            self.draw_safe_zone_overlay(surf, self.doc.project.safe_zone);
        }

        // Crisp inner phone screen rim
        surf.draw_rect_outline(PHONE_SCREEN_RECT, c(p.line), 1);

        // Subtle drag-to-reframe hint below phone bezel
        let hint_rect = Rect::from_xywh(STAGE_PANEL_RECT.left + 12, 394, STAGE_PANEL_RECT.width() - 24, 15);
        let hint = fit_text(
            Weight::Regular,
            12,
            "Drag stage to pan · Wheel to zoom",
            hint_rect.width(),
        );
        let hw = fonts::text_width(Weight::Regular, 12, &hint);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            hint_rect.left + ((hint_rect.width() - hw) / 2).max(0),
            hint_rect.top,
            &hint,
            Color::rgb(100, 116, 139),
            hint_rect,
        );
    }

    fn draw_stage_chip(&self, surf: &mut SurfaceMut<'_>, rect: Rect, text: &str, accent: Color) {
        if rect.width() < 20 {
            return;
        }
        surf.fill_rounded_rect(rect, 4, Color::rgb(19, 25, 40));
        surf.draw_rounded_outline(rect, 4, Color::rgb(42, 54, 78));
        surf.fill_rect(Rect::from_xywh(rect.left + 1, rect.top + 3, 2, rect.height() - 6), accent);
        let fitted = fit_text(Weight::Bold, 12, text, rect.width() - 8);
        let tw = fonts::text_width(Weight::Bold, 12, &fitted);
        let tx = rect.left + 4 + ((rect.width() - 6 - tw) / 2).max(0);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, ty, &fitted, Color::rgb(226, 232, 240), rect);
    }

    fn draw_stage_titles(&self, surf: &mut SurfaceMut<'_>) {
        let clip = self.doc.active();
        let scr = PHONE_SCREEN_RECT;
        let max_box_w = scr.width() - 14;
        let max_text_w = max_box_w - 12;

        let base_y = match clip.position {
            TitlePosition::Top => scr.top + 36,
            TitlePosition::Center => scr.top + 114,
            TitlePosition::LowerThird => scr.top + 168,
        };

        let mut next_y = base_y;

        // 1. Hook Headline Banner
        if !clip.hook_text.trim().is_empty() {
            let lines = wrap_text_measured(Weight::Bold, 14, &clip.hook_text, max_text_w, 2);
            if !lines.is_empty() {
                let line_h = 17;
                let max_lw = lines
                    .iter()
                    .map(|l| fonts::text_width(Weight::Bold, 14, l))
                    .max()
                    .unwrap_or(0);
                let box_w = (max_lw + 14).min(max_box_w).max(28);
                let box_h = (lines.len() as i32) * line_h + 8;
                let box_x = scr.left + (scr.width() - box_w) / 2;
                let box_rect = Rect::from_xywh(box_x, next_y, box_w, box_h);

                let (bg, bg_alpha, border, fg) = match clip.template {
                    TitleTemplate::ImpactYellow => (
                        Color::rgb(250, 204, 21),
                        245u8,
                        Color::rgb(255, 255, 255),
                        Color::rgb(15, 18, 28),
                    ),
                    TitleTemplate::NeonPill => (
                        Color::rgb(24, 14, 48),
                        230u8,
                        Color::rgb(56, 189, 248),
                        Color::rgb(244, 114, 182),
                    ),
                    TitleTemplate::MinimalGlass => (
                        Color::rgb(15, 23, 42),
                        195u8,
                        Color::rgb(148, 163, 184),
                        Color::rgb(248, 250, 252),
                    ),
                    TitleTemplate::GameBadge => (
                        Color::rgb(6, 78, 59),
                        238u8,
                        Color::rgb(16, 185, 129),
                        Color::rgb(167, 243, 208),
                    ),
                };

                surf.fill_rounded_rect_alpha(box_rect, 6, bg, bg_alpha);
                surf.draw_rounded_outline(box_rect, 6, border);
                if clip.template == TitleTemplate::GameBadge {
                    surf.fill_rect(
                        Rect::from_xywh(box_rect.left + 2, box_rect.top + 3, 3, box_rect.height() - 6),
                        Color::rgb(52, 211, 153),
                    );
                }

                for (li, line) in lines.iter().enumerate() {
                    let lw = fonts::text_width(Weight::Bold, 14, line);
                    let tx = box_rect.left + ((box_rect.width() - lw) / 2).max(4);
                    let ty = box_rect.top + 4 + (li as i32) * line_h;
                    fonts::draw_text(surf, &self.font, Weight::Bold, 14, tx, ty, line, fg, box_rect);
                }
                next_y += box_h + 6;
            }
        }

        // 2. Caption Subtitle Pill
        if !clip.caption_text.trim().is_empty() {
            let lines = wrap_text_measured(Weight::Regular, 12, &clip.caption_text, max_text_w, 2);
            if !lines.is_empty() {
                let line_h = 15;
                let max_lw = lines
                    .iter()
                    .map(|l| fonts::text_width(Weight::Regular, 12, l))
                    .max()
                    .unwrap_or(0);
                let box_w = (max_lw + 12).min(max_box_w).max(28);
                let box_h = (lines.len() as i32) * line_h + 6;
                let box_x = scr.left + (scr.width() - box_w) / 2;
                let box_rect = Rect::from_xywh(box_x, next_y, box_w, box_h);

                surf.fill_rounded_rect_alpha(box_rect, 5, Color::rgb(9, 13, 24), 205);
                surf.draw_rounded_outline(box_rect, 5, Color::rgb(71, 85, 105));
                for (li, line) in lines.iter().enumerate() {
                    let lw = fonts::text_width(Weight::Regular, 12, line);
                    let tx = box_rect.left + ((box_rect.width() - lw) / 2).max(4);
                    let ty = box_rect.top + 3 + (li as i32) * line_h;
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        12,
                        tx,
                        ty,
                        line,
                        Color::rgb(241, 245, 249),
                        box_rect,
                    );
                }
            }
        }
    }

    /// Draw translucent platform UI danger zones (right-rail action icons + bottom title/music bar + top header)
    /// so creators can frame hooks & captions cleanly inside the safe area.
    fn draw_safe_zone_overlay(&self, surf: &mut SurfaceMut<'_>, sz: SafeZone) {
        let scr = PHONE_SCREEN_RECT;
        let (top_h, bottom_h, rail_w, rail_top_off, accent) = match sz {
            SafeZone::YouTubeShorts => (26, 62, 30, 114, Color::rgb(244, 63, 94)),
            SafeZone::InstagramReels => (28, 66, 28, 126, Color::rgb(232, 121, 249)),
            SafeZone::TikTok => (30, 68, 32, 108, Color::rgb(34, 211, 238)),
            SafeZone::Off => return,
        };

        // Top UI danger strip
        let top_danger = Rect::from_xywh(scr.left, scr.top, scr.width(), top_h);
        surf.fill_rect_alpha(top_danger, accent, 55);

        // Right-rail interaction buttons danger zone (Like, Comment, Share, Audio)
        let rail_h = (scr.height() - rail_top_off - bottom_h).max(40);
        let rail_rect = Rect::from_xywh(scr.right - rail_w, scr.top + rail_top_off, rail_w, rail_h);
        surf.fill_rect_alpha(rail_rect, accent, 72);

        // Draw 4 subtle action button silhouettes inside right rail
        let cx = rail_rect.left + rail_rect.width() / 2;
        for bi in 0..4i32 {
            let cy = rail_rect.top + 14 + bi * 24;
            if cy + 8 < rail_rect.bottom {
                surf.fill_circle(cx, cy, 7, Color::rgb(255, 255, 255), rail_rect);
                surf.fill_circle(cx, cy, 5, Color::rgb(24, 30, 46), rail_rect);
            }
        }

        // Bottom title / channel / music danger zone
        let bot_rect = Rect::from_xywh(scr.left, scr.bottom - bottom_h, scr.width(), bottom_h);
        surf.fill_rect_alpha(bot_rect, accent, 76);

        // Fake bottom channel handle + music ticker bars to visualize occlusion
        surf.fill_rounded_rect_alpha(
            Rect::from_xywh(bot_rect.left + 8, bot_rect.top + 10, 74, 7),
            3,
            Color::rgb(255, 255, 255),
            120,
        );
        surf.fill_rounded_rect_alpha(
            Rect::from_xywh(bot_rect.left + 8, bot_rect.top + 22, 108, 6),
            3,
            Color::rgb(226, 232, 240),
            95,
        );
        surf.fill_rounded_rect_alpha(
            Rect::from_xywh(bot_rect.left + 8, bot_rect.top + 34, 86, 6),
            3,
            Color::rgb(226, 232, 240),
            85,
        );

        // Crisp safe-area boundary guide rectangle
        let safe_box = Rect::new(
            scr.left + 6,
            scr.top + top_h + 2,
            scr.right - rail_w - 2,
            scr.bottom - bottom_h - 2,
        );
        surf.draw_rect_outline(safe_box, Color::rgb(250, 204, 21), 1);

        // Tiny platform guide tag inside bottom-right corner
        let tag_r = Rect::from_xywh(bot_rect.left + 8, bot_rect.bottom - 18, bot_rect.width() - 16, 15);
        let tag_txt = fit_text(Weight::Bold, 12, &format!("{} UI Zone", sz.short_label()), tag_r.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tag_r.left,
            tag_r.top,
            &tag_txt,
            Color::rgb(255, 235, 240),
            tag_r,
        );
    }

    fn draw_right_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(RIGHT_PANEL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(RIGHT_PANEL_RECT.left, RIGHT_PANEL_RECT.top, RIGHT_PANEL_RECT.left + 1, RIGHT_PANEL_RECT.bottom),
            c(p.line),
        );

        let clip = self.doc.active();

        self.draw_section_label(surf, 594, 74, 278, "HOOK HEADLINE OVERLAY", p);
        self.draw_textbox(
            surf,
            layout::hook_input_rect(),
            &clip.hook_text,
            "Enter bold hook title...",
            self.doc.focus == FocusField::HookText,
            p,
        );

        self.draw_section_label(surf, 594, 125, 278, "CAPTION SUBTITLE", p);
        self.draw_textbox(
            surf,
            layout::caption_input_rect(),
            &clip.caption_text,
            "Enter caption subtitle...",
            self.doc.focus == FocusField::CaptionText,
            p,
        );

        self.draw_section_label(surf, 594, 176, 278, "HOOK & CAPTION TEMPLATE", p);
        for (i, tpl) in TitleTemplate::ALL.iter().copied().enumerate() {
            let r = layout::template_rect(i);
            self.draw_pill(
                surf,
                r,
                tpl.name(),
                clip.template == tpl,
                true,
                self.hover == Some(UiTarget::TemplateBtn(i)),
                p,
            );
            // Small color swatch indicator on left edge of template button
            let (ar, ag, ab) = tpl.accent_rgb();
            surf.fill_rect(
                Rect::from_xywh(r.left + 3, r.top + 5, 4, r.height() - 10),
                Color::rgb(ar, ag, ab),
            );
        }

        self.draw_section_label(surf, 594, 258, 278, "OVERLAY POSITION", p);
        for (i, pos) in TitlePosition::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::position_rect(i),
                pos.short_label(),
                clip.position == pos,
                true,
                self.hover == Some(UiTarget::PositionBtn(i)),
                p,
            );
        }

        surf.fill_rect(Rect::from_xywh(594, 310, 278, 1), c(p.line));
        self.draw_section_label(surf, 594, 316, 278, "PROJECT FILE (.reel.json)", p);
        self.draw_textbox(
            surf,
            layout::project_path_rect(),
            &self.doc.project_path,
            "/home/launch_reel.reel.json",
            self.doc.focus == FocusField::ProjectPath,
            p,
        );

        // Export summary card
        let exp_card = layout::export_summary_rect();
        surf.fill_rounded_rect(exp_card, 5, c(p.inset));
        surf.draw_rounded_outline(exp_card, 5, c(p.line));
        let exp1 = fit_text(Weight::Bold, 12, "EXPORTS: /home/reel_*", exp_card.width() - 12);
        let exp2 = fit_text(Weight::Regular, 12, &self.doc.last_export, exp_card.width() - 12);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            exp_card.left + 6,
            exp_card.top + 3,
            &exp1,
            c(p.accent),
            Rect::from_xywh(exp_card.left + 6, exp_card.top + 2, exp_card.width() - 12, 16),
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            exp_card.left + 6,
            exp_card.top + 19,
            &exp2,
            c(p.muted),
            Rect::from_xywh(exp_card.left + 6, exp_card.top + 18, exp_card.width() - 12, 16),
        );
    }

    fn draw_timeline(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TIMELINE_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TIMELINE_RECT.left, TIMELINE_RECT.top, TIMELINE_RECT.right, TIMELINE_RECT.top + 1),
            c(p.line),
        );

        // Timeline top control bar
        self.draw_pill(surf, layout::tl_start_rect(), "|<", false, self.doc.playhead_ms > 0, self.hover == Some(UiTarget::TlStart), p);
        self.draw_pill(surf, layout::tl_prev_rect(), "<", false, self.doc.active_clip > 0, self.hover == Some(UiTarget::TlPrevClip), p);
        self.draw_pill(
            surf,
            layout::tl_next_rect(),
            ">",
            false,
            self.doc.active_clip + 1 < self.doc.project.clips.len(),
            self.hover == Some(UiTarget::TlNextClip),
            p,
        );
        self.draw_pill(surf, layout::tl_add_rect(), "+Clip", false, self.doc.project.clips.len() < 12, self.hover == Some(UiTarget::TlAddClip), p);
        self.draw_pill(surf, layout::tl_dup_rect(), "Dup", false, self.doc.project.clips.len() < 12, self.hover == Some(UiTarget::TlDupClip), p);
        self.draw_pill(surf, layout::tl_del_rect(), "Del", false, self.doc.project.clips.len() > 1, self.hover == Some(UiTarget::TlDelClip), p);
        self.draw_pill(surf, layout::tl_trim_shorter_rect(), "Trim-", false, true, self.hover == Some(UiTarget::TlTrimShorter), p);
        self.draw_pill(surf, layout::tl_trim_longer_rect(), "Trim+", false, true, self.hover == Some(UiTarget::TlTrimLonger), p);

        // Timecode readout pill
        let tc_rect = layout::tl_timecode_rect();
        surf.fill_rounded_rect(tc_rect, 4, c(p.inset));
        surf.draw_rounded_outline(tc_rect, 4, c(p.line));
        let total_ms = self.doc.project.total_duration_ms();
        let tc_txt = fit_text(
            Weight::Bold,
            12,
            &format!(
                "{} / {}",
                format_timecode_ms(self.doc.playhead_ms),
                format_timecode_ms(total_ms)
            ),
            tc_rect.width() - 8,
        );
        let tcw = fonts::text_width(Weight::Bold, 12, &tc_txt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tc_rect.left + ((tc_rect.width() - tcw) / 2).max(4),
            tc_rect.top + (tc_rect.height() - FONT_H) / 2,
            &tc_txt,
            Color::rgb(56, 189, 248),
            tc_rect,
        );

        // BPM selector + Beat Snap + Snap Cut
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            524,
            418,
            "BPM",
            c(p.muted),
            Rect::from_xywh(524, 414, 30, 24),
        );
        for (i, &bpm) in BPM_PRESETS.iter().enumerate() {
            self.draw_pill(
                surf,
                layout::bpm_rect(i),
                &format!("{bpm}"),
                self.doc.project.bpm == bpm,
                true,
                self.hover == Some(UiTarget::BpmBtn(i)),
                p,
            );
        }
        self.draw_pill(
            surf,
            layout::beat_snap_rect(),
            if self.doc.project.beat_snap { "Snap: ON" } else { "Snap: OFF" },
            self.doc.project.beat_snap,
            true,
            self.hover == Some(UiTarget::BeatSnapToggle),
            p,
        );
        self.draw_pill(
            surf,
            layout::snap_cut_rect(),
            "Align Beat",
            false,
            true,
            self.hover == Some(UiTarget::SnapCutBtn),
            p,
        );

        // Left track headers
        let track_labels: [(&str, Rect, Color); 3] = [
            ("Video Clips", VIDEO_TRACK_RECT, Color::rgb(56, 189, 248)),
            ("Captions", CAPTION_TRACK_RECT, Color::rgb(250, 204, 21)),
            ("Audio Beats", AUDIO_TRACK_RECT, Color::rgb(16, 185, 129)),
        ];
        for &(name, tr, accent) in &track_labels {
            let hdr = Rect::from_xywh(6, tr.top, 86, tr.height());
            surf.fill_rounded_rect(hdr, 4, c(p.surface));
            surf.fill_rect(Rect::from_xywh(hdr.left + 2, hdr.top + 4, 3, hdr.height() - 8), accent);
            let fit = fit_text(Weight::Bold, 12, name, hdr.width() - 10);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                hdr.left + 8,
                hdr.top + (hdr.height() - FONT_H) / 2,
                &fit,
                c(p.text),
                hdr,
            );
        }

        // Beat Ruler background & beat ticks
        surf.fill_rect(RULER_RECT, c(p.inset));
        surf.fill_rect(VIDEO_TRACK_RECT, Color::rgb(15, 20, 32));
        surf.fill_rect(CAPTION_TRACK_RECT, Color::rgb(13, 18, 29));
        surf.fill_rect(AUDIO_TRACK_RECT, Color::rgb(11, 16, 26));

        let b_ms = beat_ms(self.doc.project.bpm).max(100);
        let mut t_ms = 0u32;
        let mut beat_idx = 0u32;
        while t_ms <= total_ms {
            let bx = layout::ms_to_lane_x(t_ms, total_ms);
            let is_downbeat = (beat_idx % 4) == 0;
            let tick_col = if is_downbeat {
                Color::rgb(250, 204, 21)
            } else {
                Color::rgb(71, 85, 105)
            };
            let tick_h = if is_downbeat { 10 } else { 5 };
            surf.fill_rect(
                Rect::from_xywh(bx, RULER_RECT.bottom - tick_h, 1, tick_h),
                tick_col,
            );
            // Subtle beat gridline through audio track
            if is_downbeat {
                surf.fill_rect_alpha(
                    Rect::from_xywh(bx, VIDEO_TRACK_RECT.top, 1, AUDIO_TRACK_RECT.bottom - VIDEO_TRACK_RECT.top),
                    Color::rgb(250, 204, 21),
                    36,
                );
                if bx + 22 < RULER_RECT.right {
                    let lbl = format!("B{}", beat_idx + 1);
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        12,
                        bx + 3,
                        RULER_RECT.top,
                        &lbl,
                        Color::rgb(148, 163, 184),
                        RULER_RECT,
                    );
                }
            }
            // Glowing beat diamond marker in Audio Beats track
            let mid_y = AUDIO_TRACK_RECT.top + AUDIO_TRACK_RECT.height() / 2;
            let m_col = if is_downbeat {
                Color::rgb(250, 204, 21)
            } else {
                Color::rgb(34, 211, 238)
            };
            let sz = if is_downbeat { 3 } else { 2 };
            surf.fill_rect(
                Rect::from_xywh((bx - sz / 2).max(LANE_LEFT), mid_y - sz / 2, sz, sz),
                m_col,
            );

            beat_idx += 1;
            t_ms = beat_idx.saturating_mul(b_ms);
            if beat_idx > 120 {
                break;
            }
        }

        // Procedural integer audio waveform bars in Track 3 (Audio Beats)
        let wave_mid = AUDIO_TRACK_RECT.top + AUDIO_TRACK_RECT.height() / 2;
        let bar_step = 4;
        let mut wx = LANE_LEFT + 2;
        while wx < LANE_LEFT + LANE_WIDTH - 2 {
            let ms = layout::lane_x_to_ms(wx, total_ms);
            let phase_in_beat = (ms % b_ms) * 100 / b_ms;
            // Punchy kick transient at start of each beat + rhythmic groove envelope
            let amp = if phase_in_beat < 18 {
                9
            } else if phase_in_beat < 45 {
                6
            } else if (wx / 4) % 3 == 0 {
                4
            } else {
                2
            };
            surf.fill_rect_alpha(
                Rect::from_xywh(wx, wave_mid - amp, 2, amp * 2),
                Color::rgb(16, 185, 129),
                155,
            );
            wx += bar_step;
        }

        // Track 1 (Video Clips) & Track 2 (Hook/Captions)
        for (i, clip) in self.doc.project.clips.iter().enumerate() {
            let vr = layout::clip_bar_rect(&self.doc.project, i);
            let is_sel = i == self.doc.active_clip;
            let (sr, sg, sb) = clip.scene.strip_rgb();
            let clip_bg = if is_sel {
                Color::rgb(30, 48, 82)
            } else {
                Color::rgb(22, 31, 50)
            };
            surf.fill_rounded_rect(vr, 4, clip_bg);
            surf.fill_rect(Rect::from_xywh(vr.left, vr.top, vr.width(), 4), Color::rgb(sr, sg, sb));
            surf.draw_rounded_outline(
                vr,
                4,
                if is_sel {
                    Color::rgb(56, 232, 255)
                } else {
                    Color::rgb(51, 65, 85)
                },
            );
            if vr.width() > 26 {
                let txt = fit_text(
                    Weight::Bold,
                    12,
                    &format!("{} ({})", clip.name, format_timecode_ms(clip.duration_ms)),
                    vr.width() - 10,
                );
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    12,
                    vr.left + 5,
                    vr.top + 8,
                    &txt,
                    Color::rgb(241, 245, 249),
                    vr,
                );
            }

            // Track 2: Caption / Hook pill
            let cr = layout::caption_bar_rect(&self.doc.project, i);
            let (tr, tg, tb) = clip.template.accent_rgb();
            surf.fill_rounded_rect_alpha(cr, 4, Color::rgb(tr, tg, tb), if is_sel { 78 } else { 42 });
            surf.draw_rounded_outline(cr, 4, Color::rgb(tr, tg, tb));
            if cr.width() > 24 {
                let ctxt = fit_text(Weight::Regular, 12, &clip.hook_text, cr.width() - 8);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    cr.left + 4,
                    cr.top + (cr.height() - FONT_H) / 2,
                    &ctxt,
                    Color::rgb(248, 250, 252),
                    cr,
                );
            }
        }

        // Playhead indicator line + ruler head across all 3 tracks
        let ph_x = layout::ms_to_lane_x(self.doc.playhead_ms, total_ms);
        surf.fill_rounded_rect(
            Rect::from_xywh((ph_x - 5).clamp(LANE_LEFT, LANE_LEFT + LANE_WIDTH - 10), RULER_RECT.top + 1, 10, 12),
            2,
            Color::rgb(244, 63, 94),
        );
        surf.fill_rect(
            Rect::from_xywh(ph_x, RULER_RECT.bottom - 2, 2, AUDIO_TRACK_RECT.bottom - RULER_RECT.bottom + 2),
            Color::rgb(244, 63, 94),
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let clip = self.doc.active();
        let raw = format!(
            "Clip {}/{} | {} BPM | {} | {} | Pan({:+}%,{:+}%) {}% | {}",
            self.doc.active_clip + 1,
            self.doc.project.clips.len(),
            self.doc.project.bpm,
            self.doc.project.safe_zone.name(),
            clip.look.short_label(),
            clip.pan_x,
            clip.pan_y,
            clip.zoom_pct,
            self.doc.status
        );
        let fitted = fit_text(Weight::Regular, 12, &raw, STATUS_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + (STATUS_RECT.height() - FONT_H) / 2,
            &fitted,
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
        "ReelStudio",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees minimal bare-metal 64 KiB user stack usage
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
                    let ts = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("reelstudio"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        ts,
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
                    let inner_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &inner_log);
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
                            if let Some(target) = layout::hit_ui(p.x, p.y, &app.doc.project) {
                                app.handle_ui_click(target, p.x, p.y);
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
                        match app.drag {
                            DragMode::Window(dx, dy) => {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            }
                            DragMode::PanXSlider => {
                                let v = layout::pan_x_from_track(p.x);
                                let py_cur = app.doc.active().pan_y;
                                app.doc.set_pan_live_no_undo(v, py_cur);
                                redraw = true;
                            }
                            DragMode::PanYSlider => {
                                let v = layout::pan_y_from_track(p.x);
                                let px_cur = app.doc.active().pan_x;
                                app.doc.set_pan_live_no_undo(px_cur, v);
                                redraw = true;
                            }
                            DragMode::ZoomSlider => {
                                let v = layout::zoom_from_track(p.x);
                                app.doc.active_mut().zoom_pct = v.clamp(ZOOM_MIN, ZOOM_MAX);
                                app.doc.dirty = true;
                                redraw = true;
                            }
                            DragMode::StagePan {
                                start_x,
                                start_y,
                                orig_pan_x,
                                orig_pan_y,
                            } => {
                                let dx = (p.x - start_x) * 2;
                                let dy = p.y - start_y;
                                app.doc.set_pan_live_no_undo(orig_pan_x - dx, orig_pan_y - dy);
                                redraw = true;
                            }
                            DragMode::TimelineScrub => {
                                let total = app.doc.project.total_duration_ms();
                                let ms = layout::lane_x_to_ms(p.x, total);
                                app.doc.seek_ms(ms, true);
                                redraw = true;
                            }
                            DragMode::None => {
                                let nh = layout::hit_ui(p.x, p.y, &app.doc.project);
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
                            let ts = now_ms();
                            let prev_drag = app.drag;
                            app.drag = DragMode::None;
                            match prev_drag {
                                DragMode::PanXSlider => {
                                    let v = app.doc.active().pan_x;
                                    app.doc.sem_log.log_human(ts, NID_PAN_X_SLIDER, "slider.pan_x", "Horizontal Pan", &format!("{:+}%", v));
                                }
                                DragMode::PanYSlider => {
                                    let v = app.doc.active().pan_y;
                                    app.doc.sem_log.log_human(ts, NID_PAN_Y_SLIDER, "slider.pan_y", "Vertical Pan", &format!("{:+}%", v));
                                }
                                DragMode::ZoomSlider => {
                                    let z = app.doc.active().zoom_pct;
                                    app.doc.sem_log.log_human(ts, NID_ZOOM_SLIDER, "slider.zoom", "Reframe Zoom", &format!("{}%", z));
                                }
                                DragMode::StagePan { .. } => {
                                    let (px_v, py_v) = (app.doc.active().pan_x, app.doc.active().pan_y);
                                    app.doc.sem_log.log_human(ts, NID_STAGE, "stage.pan", "9:16 Stage", &format!("({:+},{:+})", px_v, py_v));
                                }
                                DragMode::TimelineScrub => {
                                    let ms = app.doc.playhead_ms;
                                    app.doc.sem_log.log_human(ts, NID_TIMELINE_RULER, "timeline.scrub", "Timeline Playhead", &format!("{}ms", ms));
                                }
                                DragMode::Window(_, _) | DragMode::None => {}
                            }
                            user_interaction = true;
                            redraw = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if STAGE_PANEL_RECT.contains_point(p.x, p.y) {
                            let ts = now_ms();
                            if p.wheel > 0 {
                                app.doc.adjust_zoom(10);
                                let z = app.doc.active().zoom_pct;
                                app.doc.sem_log.log_human(ts, NID_STAGE, "wheel.zoom", "9:16 Stage", &format!("{}%", z));
                                redraw = true;
                                user_interaction = true;
                            } else if p.wheel < 0 {
                                app.doc.adjust_zoom(-10);
                                let z = app.doc.active().zoom_pct;
                                app.doc.sem_log.log_human(ts, NID_STAGE, "wheel.zoom", "9:16 Stage", &format!("{}%", z));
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
            if now >= app.next_tick_ns {
                if app.doc.step_playback(PLAYBACK_STEP_MS) {
                    redraw = true;
                }
                app.next_tick_ns = now.saturating_add((PLAYBACK_STEP_MS as u64) * 1_000_000);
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
            let remain = app.next_tick_ns.saturating_sub(now).max(2_000_000);
            client.wait_next(&[], remain).map(|_| ())
        } else {
            client.wait_forever()
        };
        if wait_res.is_err() {
            return 0;
        }
    }
}
