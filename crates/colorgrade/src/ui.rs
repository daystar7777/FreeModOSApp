//! ColorGrade — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, dark-glass DaVinci Resolve Color Page aesthetic, instant
//! `<2ms` cached BGRX preview blit, live RGB Parade / Histogram / Vectorscope,
//! cached 3-Way Color Wheels, 5-Point Tone Curve, and zero-overflow `text_width` truncation.

use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, PixelFormat, Rect, Surface, SurfaceMut, FONT_H};
use studio_io::{NativeFs, RgbaImage};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, WS_VISIBLE,
};

use crate::engine::{ActiveDrag, ColorGradeDoc};
use crate::grade::wheel_xy_to_rgb_delta;
use crate::layout::{
    self, UiTarget, CURVE_GRAPH_RECT, IMAGE_FRAME_RECT, LEFT_PANEL_RECT, PRIMARIES_PANEL_RECT,
    SCOPES_PANEL_RECT, SCOPE_AREA_RECT, SCOPE_DUAL_BOT_RECT, SCOPE_DUAL_TOP_RECT, STATUS_RECT,
    TOOLBAR_RECT, VIEWPORT_PANEL_RECT, WHEELS_PANEL_RECT, WHEEL_RADIUS, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    isqrt_u32, FocusField, PresetId, PrimaryParam, ScopeMode, WheelId, CURVE_LABELS, CURVE_POINTS,
    CURVE_SHORT, PRESET_COUNT,
};
use crate::scopes::{
    HISTO_BINS, PARADE_BINS, PARADE_COLS, SKIN_LINE_CB, SKIN_LINE_CR, VEC_DIM, VEC_TARGETS,
};
use crate::semantic;

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

/// Truncate text cleanly with `".."` so it NEVER overflows `max_w` pixels.
fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 6 {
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
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) + ell_w > max_w {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

/// Precompute the circular Color Wheel hue disc (`(2*R) x (2*R)` RGB pixels, heap-allocated)
/// using the exact same `wheel_xy_to_rgb_delta` projection as the grading engine!
fn build_wheel_face_pixels(radius: i32) -> Vec<(u8, u8, u8, bool)> {
    let dim = (radius * 2) as usize;
    let mut buf = vec![(0u8, 0u8, 0u8, false); dim * dim];
    let r2_max = radius * radius;
    let inner_r = radius - 2;
    let inner_r2 = inner_r * inner_r;

    for py in 0..dim {
        let dy = py as i32 - radius;
        for px in 0..dim {
            let dx = px as i32 - radius;
            let d2 = dx * dx + dy * dy;
            if d2 > r2_max {
                continue;
            }
            if d2 > inner_r2 {
                // Crisp outer metallic bezel ring
                buf[py * dim + px] = (86, 94, 112, true);
                continue;
            }
            let dist = isqrt_u32(d2 as u32) as i32;
            // Normalized coords in -100..=100 (+X right, +Y up = -dy)
            let nx = (dx * 100) / inner_r.max(1);
            let ny = (-dy * 100) / inner_r.max(1);
            let (dr, dg, db) = wheel_xy_to_rgb_delta(nx, ny);

            // Smooth saturation curve: dark neutral center -> vibrant cinema hue rim
            let radial = (dist * 100) / inner_r.max(1); // 0..100
            let base = 24 + (radial * 62) / 100;
            let boost = 145 + (radial * 55) / 100; // stronger chroma near rim
            let r = (base + (dr * boost) / 100).clamp(14, 248) as u8;
            let g = (base + (dg * boost) / 100).clamp(14, 248) as u8;
            let b = (base + (db * boost) / 100).clamp(14, 248) as u8;
            buf[py * dim + px] = (r, g, b, true);
        }
    }
    buf
}

/// Pure integer Bresenham line drawer clipped strictly to `clip`.
fn draw_line(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        if clip.contains_point(x0, y0) {
            surf.put_rgb(x0, y0, color);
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
    }
}

pub struct App {
    doc: ColorGradeDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    wheel_face: Vec<(u8, u8, u8, bool)>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = ColorGradeDoc::new();
        doc.sem_log.record(
            now_ms(),
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "colorgrade",
            &format!(
                "preset={} scope={}",
                doc.grade.preset_label(),
                doc.scope_mode.label()
            ),
        );
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            wheel_face: build_wheel_face_pixels(WHEEL_RADIUS),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            now_ms(),
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "colorgrade",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y) {
            Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(UiTarget::WheelDisc(_))
            | Some(UiTarget::CurveGraph)
            | Some(UiTarget::ViewportImage) => CURSOR_CROSS,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn handle_pointer_down(&mut self, px: i32, py: i32) -> bool {
        let ts = now_ms();
        let Some(target) = layout::hit_ui(px, py) else {
            if self.doc.focus != FocusField::None {
                self.doc.focus = FocusField::None;
                return true;
            }
            return false;
        };

        if target != UiTarget::PathInput {
            self.doc.focus = FocusField::None;
        }

        match target {
            UiTarget::OpenImg => {
                let target_p = self.doc.file_path.clone();
                match self.doc.open_image_from_fs(&self.fs) {
                    Ok(()) => self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "image.open",
                        &target_p,
                        &self.doc.source_name,
                    ),
                    Err(e) => {
                        self.doc.status = format!("Open image failed: {e}");
                        self.doc.sem_log.log_error(
                            ts,
                            semantic::NID_OPEN_IMG,
                            "image.open",
                            &target_p,
                            &e,
                        );
                    }
                }
            }
            UiTarget::ExportPng => match self.doc.export_png_to_fs(&mut self.fs) {
                Ok(out_p) => self
                    .doc
                    .sem_log
                    .log_file(ts, LogActor::Human, "png.export", &out_p, "ok"),
                Err(e) => {
                    self.doc.status = format!("PNG export failed: {e}");
                    self.doc.sem_log.log_error(
                        ts,
                        semantic::NID_EXPORT_PNG,
                        "png.export",
                        &self.doc.file_path,
                        &e,
                    );
                }
            },
            UiTarget::ExportCube => match self.doc.export_cube_to_fs(&mut self.fs) {
                Ok(out_p) => self
                    .doc
                    .sem_log
                    .log_file(ts, LogActor::Human, "cube.export", &out_p, "17^3"),
                Err(e) => {
                    self.doc.status = format!(".cube export failed: {e}");
                    self.doc.sem_log.log_error(
                        ts,
                        semantic::NID_EXPORT_CUBE,
                        "cube.export",
                        &self.doc.file_path,
                        &e,
                    );
                }
            },
            UiTarget::ImportCube => {
                let target_p = self.doc.file_path.clone();
                match self.doc.import_cube_from_fs(&self.fs) {
                    Ok(()) => self
                        .doc
                        .sem_log
                        .log_file(ts, LogActor::Human, "cube.import", &target_p, "ok"),
                    Err(e) => {
                        self.doc.status = format!(".cube import failed: {e}");
                        self.doc.sem_log.log_error(
                            ts,
                            semantic::NID_IMPORT_CUBE,
                            "cube.import",
                            &target_p,
                            &e,
                        );
                    }
                }
            }
            UiTarget::SaveProj => match self.doc.save_project_to_fs(&mut self.fs) {
                Ok(out_p) => self
                    .doc
                    .sem_log
                    .log_file(ts, LogActor::Human, "proj.save", &out_p, "ok"),
                Err(e) => {
                    self.doc.status = format!("Save failed: {e}");
                    self.doc.sem_log.log_error(
                        ts,
                        semantic::NID_SAVE_PROJ,
                        "proj.save",
                        &self.doc.file_path,
                        &e,
                    );
                }
            },
            UiTarget::LoadProj => {
                let target_p = self.doc.file_path.clone();
                match self.doc.load_project_from_fs(&self.fs) {
                    Ok(()) => self
                        .doc
                        .sem_log
                        .log_file(ts, LogActor::Human, "proj.load", &target_p, "ok"),
                    Err(e) => {
                        self.doc.status = format!("Load failed: {e}");
                        self.doc.sem_log.log_error(
                            ts,
                            semantic::NID_LOAD_PROJ,
                            "proj.load",
                            &target_p,
                            &e,
                        );
                    }
                }
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_UNDO, "undo", "Grade", &self.doc.status);
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_REDO, "redo", "Grade", &self.doc.status);
            }
            UiTarget::ResetAll => {
                self.doc.reset_grade();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_RESET_ALL,
                    "reset",
                    "Grade",
                    "neutral",
                );
            }
            UiTarget::WipeToggle => {
                self.doc.toggle_wipe();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_WIPE_TOGGLE,
                    "wipe",
                    "Viewport",
                    if self.doc.wipe_enabled { "on" } else { "off" },
                );
            }
            UiTarget::LutToggle => {
                self.doc.toggle_lut();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_LUT_TOGGLE,
                    "lut",
                    "3D LUT",
                    if self.doc.lut_enabled { "on" } else { "off" },
                );
            }
            UiTarget::BypassToggle => {
                self.doc.toggle_bypass();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_BYPASS_TOGGLE,
                    "bypass",
                    "Grade",
                    if self.doc.bypass { "on" } else { "off" },
                );
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_RELOAD_DEMO, "demo", "Viewport", "reloaded");
            }

            UiTarget::Preset(i) => {
                if let Some(pid) = PresetId::from_index(i) {
                    self.doc.apply_preset(pid);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_PRESET_BASE + i as u32,
                        "preset",
                        pid.name(),
                        pid.slug(),
                    );
                }
            }
            UiTarget::CurveGraph => {
                let (pt, off) = layout::screen_to_curve_point(px, py);
                self.doc.begin_drag(ActiveDrag::CurvePoint(pt));
                self.doc.set_curve_point(pt, off, false);
            }
            UiTarget::CurvePtSelect(i) => {
                self.doc.select_curve_point(i);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_CURVE_PT_BASE + i as u32,
                    "curve.select",
                    CURVE_LABELS[i],
                    &format!("{:+}", self.doc.grade.curve[i]),
                );
            }
            UiTarget::CurveDec => {
                self.doc.nudge_selected_curve(-8);
                let sel = self.doc.selected_curve_pt.min(CURVE_POINTS - 1);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_CURVE_DEC,
                    "curve",
                    CURVE_LABELS[sel],
                    &format!("{:+}", self.doc.grade.curve[sel]),
                );
            }
            UiTarget::CurveInc => {
                self.doc.nudge_selected_curve(8);
                let sel = self.doc.selected_curve_pt.min(CURVE_POINTS - 1);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_CURVE_INC,
                    "curve",
                    CURVE_LABELS[sel],
                    &format!("{:+}", self.doc.grade.curve[sel]),
                );
            }
            UiTarget::CurveReset => {
                self.doc.reset_curve();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_CURVE_RESET,
                    "curve.reset",
                    "Tone Curve",
                    "flat",
                );
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_PATH_INPUT,
                    "focus",
                    "File Path",
                    "editing",
                );
            }
            UiTarget::ScopeTab(i) => {
                if let Some(&mode) = ScopeMode::ALL.get(i) {
                    self.doc.set_scope_mode(mode);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_SCOPE_BASE + i as u32,
                        "scope",
                        "Video Scopes",
                        mode.label(),
                    );
                }
            }
            UiTarget::ViewportImage => {
                if !self.doc.wipe_enabled {
                    self.doc.wipe_enabled = true;
                }
                self.doc.begin_drag(ActiveDrag::Wipe);
                let pct = layout::screen_to_wipe_pct(px);
                self.doc.set_wipe_pct(pct);
            }

            UiTarget::WheelDisc(i) => {
                if let Some(wid) = WheelId::from_index(i) {
                    self.doc.begin_drag(ActiveDrag::Wheel(wid));
                    let (wx, wy) = layout::screen_to_wheel_xy(i, px, py);
                    self.doc.set_wheel_xy(wid, wx, wy, false);
                }
            }
            UiTarget::WheelReset(i) => {
                if let Some(wid) = WheelId::from_index(i) {
                    self.doc.reset_wheel(wid);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::wheel_nid(i, semantic::WHEEL_OFF_RESET),
                        "wheel.reset",
                        wid.title(),
                        "0,0,0",
                    );
                }
            }
            UiTarget::WheelXm(i) => {
                if let Some(wid) = WheelId::from_index(i) {
                    self.doc.nudge_wheel(wid, -8, 0, 0);
                    let w = self.doc.grade.wheel(wid);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::wheel_nid(i, semantic::WHEEL_OFF_XM),
                        "wheel",
                        wid.title(),
                        &format!("{:+},{:+}", w.x, w.y),
                    );
                }
            }
            UiTarget::WheelXp(i) => {
                if let Some(wid) = WheelId::from_index(i) {
                    self.doc.nudge_wheel(wid, 8, 0, 0);
                    let w = self.doc.grade.wheel(wid);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::wheel_nid(i, semantic::WHEEL_OFF_XP),
                        "wheel",
                        wid.title(),
                        &format!("{:+},{:+}", w.x, w.y),
                    );
                }
            }
            UiTarget::WheelYm(i) => {
                if let Some(wid) = WheelId::from_index(i) {
                    self.doc.nudge_wheel(wid, 0, -8, 0);
                    let w = self.doc.grade.wheel(wid);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::wheel_nid(i, semantic::WHEEL_OFF_YM),
                        "wheel",
                        wid.title(),
                        &format!("{:+},{:+}", w.x, w.y),
                    );
                }
            }
            UiTarget::WheelYp(i) => {
                if let Some(wid) = WheelId::from_index(i) {
                    self.doc.nudge_wheel(wid, 0, 8, 0);
                    let w = self.doc.grade.wheel(wid);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::wheel_nid(i, semantic::WHEEL_OFF_YP),
                        "wheel",
                        wid.title(),
                        &format!("{:+},{:+}", w.x, w.y),
                    );
                }
            }
            UiTarget::WheelLm(i) => {
                if let Some(wid) = WheelId::from_index(i) {
                    self.doc.nudge_wheel(wid, 0, 0, -4);
                    let w = self.doc.grade.wheel(wid);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::wheel_nid(i, semantic::WHEEL_OFF_LM),
                        "wheel.luma",
                        wid.title(),
                        &format!("{:+}", w.luma),
                    );
                }
            }
            UiTarget::WheelLumaTrack(i) => {
                if let Some(wid) = WheelId::from_index(i) {
                    self.doc.begin_drag(ActiveDrag::WheelLuma(wid));
                    let lv = layout::screen_to_wheel_luma(i, px);
                    self.doc.set_wheel_luma(wid, lv, false);
                }
            }
            UiTarget::WheelLp(i) => {
                if let Some(wid) = WheelId::from_index(i) {
                    self.doc.nudge_wheel(wid, 0, 0, 4);
                    let w = self.doc.grade.wheel(wid);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::wheel_nid(i, semantic::WHEEL_OFF_LP),
                        "wheel.luma",
                        wid.title(),
                        &format!("{:+}", w.luma),
                    );
                }
            }

            UiTarget::PrimaryDec(i) => {
                if let Some(p) = PrimaryParam::from_index(i) {
                    self.doc.nudge_primary(p, -10);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::primary_nid(i, semantic::PRIM_OFF_DEC),
                        "primary",
                        p.label(),
                        &format!("{:+}", self.doc.grade.primary(p)),
                    );
                }
            }
            UiTarget::PrimarySlider(i) => {
                if let Some(p) = PrimaryParam::from_index(i) {
                    self.doc.begin_drag(ActiveDrag::Primary(p));
                    let v = layout::screen_to_primary_val(i, px);
                    self.doc.set_primary(p, v, false);
                }
            }
            UiTarget::PrimaryInc(i) => {
                if let Some(p) = PrimaryParam::from_index(i) {
                    self.doc.nudge_primary(p, 10);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::primary_nid(i, semantic::PRIM_OFF_INC),
                        "primary",
                        p.label(),
                        &format!("{:+}", self.doc.grade.primary(p)),
                    );
                }
            }
        }
        true
    }

    fn handle_pointer_drag(&mut self, px: i32, py: i32) -> bool {
        let Some(drag) = self.doc.drag else {
            return false;
        };
        match drag {
            ActiveDrag::Wheel(wid) => {
                let (wx, wy) = layout::screen_to_wheel_xy(wid as usize, px, py);
                self.doc.set_wheel_xy(wid, wx, wy, false);
                true
            }
            ActiveDrag::WheelLuma(wid) => {
                let lv = layout::screen_to_wheel_luma(wid as usize, px);
                self.doc.set_wheel_luma(wid, lv, false);
                true
            }
            ActiveDrag::Primary(param) => {
                let v = layout::screen_to_primary_val(param as usize, px);
                self.doc.set_primary(param, v, false);
                true
            }
            ActiveDrag::CurvePoint(pt) => {
                let (_, off) = layout::screen_to_curve_point(px, py);
                self.doc.set_curve_point(pt, off, false);
                true
            }
            ActiveDrag::Wipe => {
                let pct = layout::screen_to_wipe_pct(px);
                if pct != self.doc.wipe_pct {
                    self.doc.set_wipe_pct(pct);
                    true
                } else {
                    false
                }
            }
        }
    }

    fn update_hover_pixel(&mut self, px: i32, py: i32) -> bool {
        let next = if IMAGE_FRAME_RECT.contains_point(px, py) {
            let iw = self.doc.preview_graded.width as i32;
            let ih = self.doc.preview_graded.height as i32;
            let off_x = IMAGE_FRAME_RECT.left + (IMAGE_FRAME_RECT.width() - iw) / 2;
            let off_y = IMAGE_FRAME_RECT.top + (IMAGE_FRAME_RECT.height() - ih) / 2;
            let ix = px - off_x;
            let iy = py - off_y;
            if ix >= 0 && ix < iw && iy >= 0 && iy < ih {
                let p = self.doc.preview_graded.get(ix as u32, iy as u32);
                let (r, g, b, _) = RgbaImage::unpack(p);
                Some((ix as u32, iy as u32, (r, g, b)))
            } else {
                None
            }
        } else {
            None
        };
        if next != self.doc.hover_pixel {
            self.doc.hover_pixel = next;
            true
        } else {
            false
        }
    }

    fn handle_key(&mut self, vk: u16, modifiers: u32, input: u32) -> bool {
        let ctrl = (modifiers & MOD_CTRL) != 0;

        if self.doc.focus == FocusField::FilePath {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    self.doc.file_path.pop();
                    return true;
                }
                _ => {
                    let ch_opt = if (0x20..=0x7E).contains(&input) {
                        Some(input as u8)
                    } else {
                        vk_to_ascii(vk, modifiers)
                    };
                    if let Some(ch) = ch_opt {
                        if (0x20..=0x7E).contains(&ch) && self.doc.file_path.len() < 92 {
                            self.doc.file_path.push(ch as char);
                            return true;
                        }
                    }
                }
            }
            return false;
        }

        if ctrl {
            let ts = now_ms();
            if let Some(ch) = vk_to_ascii(vk, 0) {
                match ch.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        if ok {
                            self.doc.sem_log.log_human(
                                ts,
                                semantic::NID_UNDO,
                                "key.undo",
                                "Grade",
                                &self.doc.status,
                            );
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            self.doc.sem_log.log_human(
                                ts,
                                semantic::NID_REDO,
                                "key.redo",
                                "Grade",
                                &self.doc.status,
                            );
                        }
                        return ok;
                    }
                    b's' => {
                        match self.doc.save_project_to_fs(&mut self.fs) {
                            Ok(out_p) => self.doc.sem_log.log_file(
                                ts,
                                LogActor::Human,
                                "proj.save",
                                &out_p,
                                "ok",
                            ),
                            Err(e) => {
                                self.doc.status = format!("Save failed: {e}");
                                self.doc.sem_log.log_error(
                                    ts,
                                    semantic::NID_SAVE_PROJ,
                                    "proj.save",
                                    &self.doc.file_path,
                                    &e,
                                );
                            }
                        }
                        return true;
                    }
                    b'e' => {
                        match self.doc.export_cube_to_fs(&mut self.fs) {
                            Ok(out_p) => self.doc.sem_log.log_file(
                                ts,
                                LogActor::Human,
                                "cube.export",
                                &out_p,
                                "17^3",
                            ),
                            Err(e) => {
                                self.doc.status = format!(".cube export failed: {e}");
                                self.doc.sem_log.log_error(
                                    ts,
                                    semantic::NID_EXPORT_CUBE,
                                    "cube.export",
                                    &self.doc.file_path,
                                    &e,
                                );
                            }
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        let ts = now_ms();
        match vk {
            VK_LEFT => {
                if self.doc.wipe_enabled {
                    self.doc.set_wipe_pct(self.doc.wipe_pct - 5);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_VIEWPORT,
                        "key.wipe",
                        "Viewport",
                        &format!("{}%", self.doc.wipe_pct),
                    );
                } else {
                    self.doc.nudge_selected_curve(-5);
                    let sel = self.doc.selected_curve_pt.min(CURVE_POINTS - 1);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_CURVE_GRAPH,
                        "key.curve",
                        CURVE_LABELS[sel],
                        &format!("{:+}", self.doc.grade.curve[sel]),
                    );
                }
                return true;
            }
            VK_RIGHT => {
                if self.doc.wipe_enabled {
                    self.doc.set_wipe_pct(self.doc.wipe_pct + 5);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_VIEWPORT,
                        "key.wipe",
                        "Viewport",
                        &format!("{}%", self.doc.wipe_pct),
                    );
                } else {
                    self.doc.nudge_selected_curve(5);
                    let sel = self.doc.selected_curve_pt.min(CURVE_POINTS - 1);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_CURVE_GRAPH,
                        "key.curve",
                        CURVE_LABELS[sel],
                        &format!("{:+}", self.doc.grade.curve[sel]),
                    );
                }
                return true;
            }
            _ => {}
        }

        if let Some(ch) = vk_to_ascii(vk, modifiers) {
            match ch.to_ascii_lowercase() {
                b'w' => {
                    self.doc.toggle_wipe();
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_WIPE_TOGGLE,
                        "key.wipe",
                        "Viewport",
                        if self.doc.wipe_enabled { "on" } else { "off" },
                    );
                    return true;
                }
                b'b' => {
                    self.doc.toggle_bypass();
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_BYPASS_TOGGLE,
                        "key.bypass",
                        "Grade",
                        if self.doc.bypass { "on" } else { "off" },
                    );
                    return true;
                }
                b'r' => {
                    self.doc.reset_grade();
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_RESET_ALL,
                        "key.reset",
                        "Grade",
                        "neutral",
                    );
                    return true;
                }
                b'l' => {
                    self.doc.toggle_lut();
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_LUT_TOGGLE,
                        "key.lut",
                        "3D LUT",
                        if self.doc.lut_enabled { "on" } else { "off" },
                    );
                    return true;
                }
                b'1'..=b'6' => {
                    let idx = (ch - b'1') as usize;
                    if let Some(pid) = PresetId::from_index(idx) {
                        self.doc.apply_preset(pid);
                        self.doc.sem_log.log_human(
                            ts,
                            semantic::NID_PRESET_BASE + idx as u32,
                            "key.preset",
                            pid.name(),
                            pid.slug(),
                        );
                        return true;
                    }
                }
                b's' => {
                    let next = match self.doc.scope_mode {
                        ScopeMode::Dual => ScopeMode::Parade,
                        ScopeMode::Parade => ScopeMode::Histo,
                        ScopeMode::Histo => ScopeMode::Vector,
                        ScopeMode::Vector => ScopeMode::Dual,
                    };
                    self.doc.set_scope_mode(next);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_SCOPES_VIEW,
                        "key.scope",
                        "Video Scopes",
                        next.label(),
                    );
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    // ========================================================================
    // Rendering (Pure Integer, Zero Text Overflow, Instant Cached Blit)
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "ColorGrade - Cinema Grading, Scopes & 3D LUT Workstation *"
        } else {
            "ColorGrade - Cinema Grading, Scopes & 3D LUT Workstation"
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
        self.draw_center_viewport(&mut surf, p);
        self.draw_scopes_panel(&mut surf, p);
        self.draw_wheels_panel(&mut surf, p);
        self.draw_primaries_panel(&mut surf, p);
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
        let fit = fit_text(Weight::Regular, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Regular, 12, &fit);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &fit, ink, rect);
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
        let fit = fit_text(Weight::Bold, 12, label, rect.width() - 6);
        let tw = fonts::text_width(Weight::Bold, 12, &fit);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tx,
            ty,
            &fit,
            Color::rgb(255, 255, 255),
            rect,
        );
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(surf, layout::open_img_rect(), "Open Img", false, true, self.hover == Some(UiTarget::OpenImg), p);
        self.draw_accent_pill(surf, layout::export_png_rect(), "Exp PNG", Color::rgb(24, 118, 168), self.hover == Some(UiTarget::ExportPng), p);
        self.draw_accent_pill(surf, layout::export_cube_rect(), "Exp .cube", Color::rgb(194, 102, 26), self.hover == Some(UiTarget::ExportCube), p);
        self.draw_pill(surf, layout::import_cube_rect(), "Imp .cube", false, true, self.hover == Some(UiTarget::ImportCube), p);
        self.draw_pill(surf, layout::save_proj_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_proj_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), p);

        surf.fill_rect(Rect::from_xywh(410, 38, 1, 22), c(p.line));

        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);
        self.draw_pill(surf, layout::reset_rect(), "Reset", false, true, self.hover == Some(UiTarget::ResetAll), p);

        surf.fill_rect(Rect::from_xywh(568, 38, 1, 22), c(p.line));

        self.draw_pill(surf, layout::wipe_rect(), "Wipe (W)", self.doc.wipe_enabled, true, self.hover == Some(UiTarget::WipeToggle), p);
        let lut_lbl = if self.doc.lut_enabled { "LUT: ON" } else { "3D LUT" };
        self.draw_pill(
            surf,
            layout::lut_toggle_rect(),
            lut_lbl,
            self.doc.lut_enabled,
            self.doc.active_lut.is_some(),
            self.hover == Some(UiTarget::LutToggle),
            p,
        );
        self.draw_pill(surf, layout::bypass_rect(), "Bypass (B)", self.doc.bypass, true, self.hover == Some(UiTarget::BypassToggle), p);
        self.draw_pill(surf, layout::demo_rect(), "Demo Still", false, true, self.hover == Some(UiTarget::ReloadDemo), p);
    }

    fn draw_left_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LEFT_PANEL_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(LEFT_PANEL_RECT.right - 1, LEFT_PANEL_RECT.top, LEFT_PANEL_RECT.right, LEFT_PANEL_RECT.bottom),
            c(p.line),
        );
        surf.fill_rect(
            Rect::new(LEFT_PANEL_RECT.left, LEFT_PANEL_RECT.bottom - 1, LEFT_PANEL_RECT.right, LEFT_PANEL_RECT.bottom),
            c(p.line),
        );

        // 1. 6 Pro Film/Cinema Presets
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            10,
            69,
            "LOOK PRESETS",
            c(p.muted),
            LEFT_PANEL_RECT,
        );

        for i in 0..PRESET_COUNT {
            let pid = PresetId::ALL[i];
            let r = layout::preset_rect(i);
            let active = self.doc.grade.preset == Some(pid);
            let hovered = self.hover == Some(UiTarget::Preset(i));
            let bg = if active {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            let border = if active {
                c(p.accent)
            } else if hovered {
                c(p.muted)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);

            // Color look dot on left of pill
            let (br, bgc, bb) = pid.badge_rgb();
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 4, r.top + 6, 7, 9), 2, Color::rgb(br, bgc, bb));

            let txt_rect = Rect::new(r.left + 14, r.top, r.right - 3, r.bottom);
            let fit = fit_text(Weight::Regular, 11, pid.name(), txt_rect.width());
            let ink = if active { c(p.on_selection) } else { c(p.text) };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                txt_rect.left,
                r.top + (r.height() - FONT_H) / 2,
                &fit,
                ink,
                txt_rect,
            );
        }

        // Divider
        surf.fill_rect(Rect::from_xywh(8, 160, 174, 1), c(p.line));

        // 2. 5-Point Luma/RGB Tone Curve
        let sel = self.doc.selected_curve_pt.min(CURVE_POINTS - 1);
        let curve_hdr = format!("CURVE: {} {:+}", CURVE_LABELS[sel], self.doc.grade.curve[sel]);
        let fit_hdr = fit_text(Weight::Bold, 11, &curve_hdr, 172);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            10,
            163,
            &fit_hdr,
            c(p.muted),
            LEFT_PANEL_RECT,
        );

        self.draw_tone_curve_graph(surf, p);

        for i in 0..CURVE_POINTS {
            let r = layout::curve_pt_btn_rect(i);
            self.draw_pill(
                surf,
                r,
                CURVE_SHORT[i],
                self.doc.selected_curve_pt == i,
                true,
                self.hover == Some(UiTarget::CurvePtSelect(i)),
                p,
            );
        }

        self.draw_pill(surf, layout::curve_dec_rect(), "-", false, true, self.hover == Some(UiTarget::CurveDec), p);
        let vr = layout::curve_val_rect();
        surf.fill_rounded_rect(vr, 3, c(p.inset));
        surf.draw_rounded_outline(vr, 3, c(p.line));
        let vtxt = format!("{:+}", self.doc.grade.curve[sel]);
        let vtw = fonts::text_width(Weight::Bold, 12, &vtxt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            vr.left + (vr.width() - vtw) / 2,
            vr.top + (vr.height() - FONT_H) / 2,
            &vtxt,
            c(p.text),
            vr,
        );
        self.draw_pill(surf, layout::curve_inc_rect(), "+", false, true, self.hover == Some(UiTarget::CurveInc), p);
        self.draw_pill(surf, layout::curve_reset_rect(), "Flat", false, true, self.hover == Some(UiTarget::CurveReset), p);

        // 3. Path Input Box
        let pr = layout::path_input_rect();
        let focused = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(pr, 4, c(p.inset));
        surf.draw_rounded_outline(pr, 4, if focused { c(p.accent) } else { c(p.line) });
        let display_path = if focused {
            format!("{}|", self.doc.file_path)
        } else {
            self.doc.file_path.clone()
        };
        let fit_p = fit_text(Weight::Regular, 11, &display_path, pr.width() - 8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            pr.left + 4,
            pr.top + (pr.height() - FONT_H) / 2,
            &fit_p,
            c(p.text),
            pr,
        );
    }

    fn draw_tone_curve_graph(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = CURVE_GRAPH_RECT;
        surf.fill_rounded_rect(r, 4, Color::rgb(12, 15, 22));
        surf.draw_rounded_outline(r, 4, c(p.line));

        let pad = 6;
        let x0 = r.left + pad;
        let y0 = r.top + pad;
        let w = r.width() - pad * 2;
        let h = r.height() - pad * 2;
        let inner = Rect::from_xywh(x0, y0, w, h);

        // Subtle 4x4 grid lines
        let grid_col = Color::rgb(30, 36, 48);
        for g in 1..4 {
            let gx = x0 + (w * g) / 4;
            let gy = y0 + (h * g) / 4;
            surf.fill_rect(Rect::from_xywh(gx, y0, 1, h), grid_col);
            surf.fill_rect(Rect::from_xywh(x0, gy, w, 1), grid_col);
        }

        // Ghost Luma Histogram behind curve
        let peak = self.doc.scopes.hist_peak.max(1);
        for x in 0..w {
            let bin = ((x as usize) * HISTO_BINS) / (w.max(1) as usize);
            let cnt = self.doc.scopes.hist_y[bin.min(HISTO_BINS - 1)];
            let bar_h = ((cnt as u64 * (h as u64 - 4)) / peak as u64).min((h - 4) as u64) as i32;
            if bar_h > 0 {
                surf.fill_rect(
                    Rect::from_xywh(x0 + x, r.bottom - pad - bar_h, 1, bar_h),
                    Color::rgb(28, 38, 54),
                );
            }
        }

        // Identity diagonal reference
        draw_line(surf, x0, r.bottom - pad, x0 + w, y0, Color::rgb(52, 60, 76), inner);

        // Smooth Tone Curve from precomputed 257-entry monotone Hermite LUT
        let curve_col = Color::rgb(56, 214, 244);
        let mut prev_pt: Option<(i32, i32)> = None;
        for step in 0..=64 {
            let lut_idx = step * 4;
            let y12 = self.doc.pipeline.curve_lut[lut_idx.min(256)] as i32;
            let sx = x0 + (step as i32 * w) / 64;
            let sy = r.bottom - pad - (y12 * h) / 4096;
            if let Some((px, py)) = prev_pt {
                draw_line(surf, px, py, sx, sy, curve_col, r);
                draw_line(surf, px, py + 1, sx, sy + 1, Color::rgb(34, 148, 190), r);
            }
            prev_pt = Some((sx, sy));
        }

        // 5 Draggable Control Nodes
        for i in 0..CURVE_POINTS {
            let (nx, ny) = layout::curve_point_to_screen(i, self.doc.grade.curve[i]);
            let selected = self.doc.selected_curve_pt == i;
            let rad = if selected { 4 } else { 3 };
            let col = if selected {
                Color::rgb(255, 178, 56)
            } else {
                Color::rgb(236, 242, 250)
            };
            surf.fill_circle(nx, ny, rad + 1, Color::rgb(12, 15, 22), r);
            surf.fill_circle(nx, ny, rad, col, r);
        }
    }

    fn draw_center_viewport(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(VIEWPORT_PANEL_RECT, Color::rgb(14, 16, 22));
        surf.fill_rect(
            Rect::new(
                VIEWPORT_PANEL_RECT.left,
                VIEWPORT_PANEL_RECT.bottom - 1,
                VIEWPORT_PANEL_RECT.right,
                VIEWPORT_PANEL_RECT.bottom,
            ),
            c(p.line),
        );

        // Top overlay header strip (`y = 68..90`)
        let hdr_rect = Rect::from_xywh(198, 69, 420, 20);
        let look_badge = if self.doc.bypass {
            "BYPASS"
        } else {
            self.doc.grade.preset_label()
        };
        let lut_tag = if self.doc.lut_enabled {
            " | +3D LUT"
        } else {
            ""
        };
        let hdr_left = format!(
            "{} ({}x{})  |  Look: {}{}",
            self.doc.source_name,
            self.doc.source_full.width,
            self.doc.source_full.height,
            look_badge,
            lut_tag
        );
        let fit_l = fit_text(Weight::Bold, 12, &hdr_left, 332);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            hdr_rect.left,
            hdr_rect.top + 2,
            &fit_l,
            c(p.text),
            hdr_rect,
        );

        // Right mode pill badge in header
        let mode_str = if self.doc.wipe_enabled {
            format!("WIPE {}%", self.doc.wipe_pct)
        } else if self.doc.bypass {
            String::from("ORIGINAL")
        } else {
            String::from("GRADED")
        };
        let badge_w = 78;
        let badge_r = Rect::from_xywh(hdr_rect.right - badge_w, 70, badge_w, 18);
        let badge_col = if self.doc.wipe_enabled {
            Color::rgb(208, 118, 24)
        } else if self.doc.bypass {
            Color::rgb(96, 104, 120)
        } else {
            Color::rgb(24, 134, 152)
        };
        surf.fill_rounded_rect(badge_r, 4, badge_col);
        let btw = fonts::text_width(Weight::Bold, 11, &mode_str);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            badge_r.left + ((badge_r.width() - btw) / 2).max(2),
            badge_r.top + (badge_r.height() - FONT_H) / 2,
            &mode_str,
            Color::rgb(255, 255, 255),
            badge_r,
        );

        // Cinema Image Frame (`420 x 236` fast cached BGRX blit!)
        surf.fill_rect(IMAGE_FRAME_RECT, Color::rgb(8, 10, 14));
        let iw = self.doc.preview_graded.width as i32;
        let ih = self.doc.preview_graded.height as i32;
        let dst_x = IMAGE_FRAME_RECT.left + (IMAGE_FRAME_RECT.width() - iw) / 2;
        let dst_y = IMAGE_FRAME_RECT.top + (IMAGE_FRAME_RECT.height() - ih) / 2;
        let stride = (iw as usize) * 4;

        if self.doc.wipe_enabled {
            let split_x = IMAGE_FRAME_RECT.left + (IMAGE_FRAME_RECT.width() * self.doc.wipe_pct) / 100;
            let left_clip = Rect::new(
                IMAGE_FRAME_RECT.left,
                IMAGE_FRAME_RECT.top,
                split_x,
                IMAGE_FRAME_RECT.bottom,
            );
            let right_clip = Rect::new(
                split_x,
                IMAGE_FRAME_RECT.top,
                IMAGE_FRAME_RECT.right,
                IMAGE_FRAME_RECT.bottom,
            );
            if let Some(src_s) = Surface::new(
                iw as u32,
                ih as u32,
                stride,
                PixelFormat::Bgrx,
                &self.doc.preview_src_bgrx,
            ) {
                surf.blit_opaque(&src_s, 0, 0, dst_x, dst_y, iw, ih, left_clip);
            }
            if let Some(grd_s) = Surface::new(
                iw as u32,
                ih as u32,
                stride,
                PixelFormat::Bgrx,
                &self.doc.preview_graded_bgrx,
            ) {
                surf.blit_opaque(&grd_s, 0, 0, dst_x, dst_y, iw, ih, right_clip);
            }

            // Crisp Split Wipe Handle Line + BEFORE / AFTER Labels
            surf.fill_rect(
                Rect::from_xywh(split_x - 1, IMAGE_FRAME_RECT.top, 2, IMAGE_FRAME_RECT.height()),
                Color::rgb(255, 214, 92),
            );
            surf.fill_circle(
                split_x,
                IMAGE_FRAME_RECT.top + IMAGE_FRAME_RECT.height() / 2,
                6,
                Color::rgb(255, 214, 92),
                IMAGE_FRAME_RECT,
            );
            let b_tag = Rect::from_xywh(IMAGE_FRAME_RECT.left + 6, IMAGE_FRAME_RECT.top + 6, 54, 16);
            let a_tag = Rect::from_xywh(IMAGE_FRAME_RECT.right - 56, IMAGE_FRAME_RECT.top + 6, 50, 16);
            surf.fill_rounded_rect_alpha(b_tag, 3, Color::rgb(10, 12, 18), 190);
            surf.fill_rounded_rect_alpha(a_tag, 3, Color::rgb(10, 12, 18), 190);
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, b_tag.left + 5, b_tag.top, "BEFORE", Color::rgb(220, 226, 236), b_tag);
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, a_tag.left + 6, a_tag.top, "AFTER", Color::rgb(255, 198, 92), a_tag);
        } else if let Some(grd_s) = Surface::new(
            iw as u32,
            ih as u32,
            stride,
            PixelFormat::Bgrx,
            &self.doc.preview_graded_bgrx,
        ) {
            surf.blit_opaque(&grd_s, 0, 0, dst_x, dst_y, iw, ih, IMAGE_FRAME_RECT);
        }
        surf.draw_rect_outline(IMAGE_FRAME_RECT, c(p.line), 1);

        // Bottom telemetry micro-bar (`y = 331..350`)
        let bot_rect = Rect::from_xywh(198, 331, 420, 19);
        let info = if let Some((hx, hy, (r, g, b))) = self.doc.hover_pixel {
            format!(
                "Sample ({hx},{hy}) RGB({r:3},{g:3},{b:3})  |  Mean Y:{}  Clip Lo:{}% Hi:{}%",
                self.doc.scopes.mean_luma,
                self.doc.scopes.clip_low_pct,
                self.doc.scopes.clip_high_pct
            )
        } else {
            format!(
                "Mean Y:{}  RGB({},{},{})  |  Clip Lo:{}% Hi:{}%  |  Click/drag image for Split Wipe",
                self.doc.scopes.mean_luma,
                self.doc.scopes.mean_rgb.0,
                self.doc.scopes.mean_rgb.1,
                self.doc.scopes.mean_rgb.2,
                self.doc.scopes.clip_low_pct,
                self.doc.scopes.clip_high_pct,
            )
        };
        let fit_info = fit_text(Weight::Regular, 11, &info, bot_rect.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            bot_rect.left,
            bot_rect.top + 1,
            &fit_info,
            c(p.muted),
            bot_rect,
        );
    }

    fn draw_scopes_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(SCOPES_PANEL_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(SCOPES_PANEL_RECT.left, SCOPES_PANEL_RECT.top, SCOPES_PANEL_RECT.left + 1, SCOPES_PANEL_RECT.bottom),
            c(p.line),
        );
        surf.fill_rect(
            Rect::new(SCOPES_PANEL_RECT.left, SCOPES_PANEL_RECT.bottom - 1, SCOPES_PANEL_RECT.right, SCOPES_PANEL_RECT.bottom),
            c(p.line),
        );

        for (i, &mode) in ScopeMode::ALL.iter().enumerate() {
            let r = layout::scope_tab_rect(i);
            self.draw_pill(
                surf,
                r,
                mode.label(),
                self.doc.scope_mode == mode,
                true,
                self.hover == Some(UiTarget::ScopeTab(i)),
                p,
            );
        }

        match self.doc.scope_mode {
            ScopeMode::Dual => {
                self.draw_rgb_parade(surf, SCOPE_DUAL_TOP_RECT, p);
                self.draw_histogram(surf, SCOPE_DUAL_BOT_RECT, p);
            }
            ScopeMode::Parade => {
                self.draw_rgb_parade(surf, SCOPE_AREA_RECT, p);
            }
            ScopeMode::Histo => {
                self.draw_histogram(surf, SCOPE_AREA_RECT, p);
            }
            ScopeMode::Vector => {
                self.draw_vectorscope(surf, SCOPE_AREA_RECT, p);
            }
        }
    }

    fn draw_rgb_parade(&self, surf: &mut SurfaceMut<'_>, rect: Rect, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(rect, 4, Color::rgb(9, 11, 16));
        surf.draw_rounded_outline(rect, 4, c(p.line));

        // Header label inside scope
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            rect.left + 6,
            rect.top + 2,
            "RGB PARADE (IRE)",
            Color::rgb(138, 150, 170),
            rect,
        );

        let gx = rect.left + 4;
        let gy = rect.top + 18;
        let gw = rect.width() - 8;
        let gh = rect.height() - 22;
        if gw < 12 || gh < 12 {
            return;
        }

        // IRE Graticule lines (0, 25, 50, 75, 100)
        for q in 0..=4 {
            let ly = gy + (gh - 1) - (q * (gh - 1)) / 4;
            surf.fill_rect(Rect::from_xywh(gx, ly, gw, 1), Color::rgb(24, 30, 42));
        }

        let ch_w = (gw - 4) / 3;
        let peak = (self.doc.scopes.parade_peak as u32).max(4);
        let ch_colors = [
            (255u32, 72u32, 72u32),
            (72u32, 240u32, 112u32),
            (76u32, 152u32, 255u32),
        ];

        for ch in 0..3 {
            let cx0 = gx + (ch as i32) * (ch_w + 2);
            if ch > 0 {
                surf.fill_rect(Rect::from_xywh(cx0 - 1, gy, 1, gh), Color::rgb(32, 38, 52));
            }
            let (cr, cg, cb) = ch_colors[ch];
            for dx in 0..ch_w {
                let col = ((dx as usize) * PARADE_COLS) / (ch_w as usize);
                for dy in 0..gh {
                    let bin = (((gh - 1 - dy) as usize) * PARADE_BINS) / (gh as usize);
                    let cnt = self.doc.scopes.parade_val(ch, col, bin.min(PARADE_BINS - 1)) as u32;
                    if cnt == 0 {
                        continue;
                    }
                    // Phosphor brightness boost (pure integer sqrt-like curve)
                    let norm = ((cnt * 255) / peak).min(255);
                    let boost = (isqrt_u32(norm * 255) as u32).clamp(48, 255);
                    let r = ((cr * boost) >> 8) as u8;
                    let g = ((cg * boost) >> 8) as u8;
                    let b = ((cb * boost) >> 8) as u8;
                    surf.put_rgb(cx0 + dx, gy + dy, Color::rgb(r, g, b));
                }
            }
        }
    }

    fn draw_histogram(&self, surf: &mut SurfaceMut<'_>, rect: Rect, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(rect, 4, Color::rgb(9, 11, 16));
        surf.draw_rounded_outline(rect, 4, c(p.line));

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            rect.left + 6,
            rect.top + 2,
            "LUMA + RGB HISTOGRAM",
            Color::rgb(138, 150, 170),
            rect,
        );

        let gx = rect.left + 6;
        let gy = rect.top + 18;
        let gw = rect.width() - 12;
        let gh = rect.height() - 24;
        if gw < 12 || gh < 12 {
            return;
        }

        // Grid guides
        for q in 1..4 {
            let lx = gx + (gw * q) / 4;
            let ly = gy + (gh * q) / 4;
            surf.fill_rect(Rect::from_xywh(lx, gy, 1, gh), Color::rgb(22, 28, 38));
            surf.fill_rect(Rect::from_xywh(gx, ly, gw, 1), Color::rgb(22, 28, 38));
        }

        let peak = self.doc.scopes.hist_peak.max(1) as u64;
        let bot = gy + gh;

        // 1. Filled Luma mountain
        for x in 0..gw {
            let bin = (((x as usize) * HISTO_BINS) / (gw as usize)).min(HISTO_BINS - 1);
            let hy = ((self.doc.scopes.hist_y[bin] as u64 * gh as u64) / peak).min(gh as u64) as i32;
            if hy > 0 {
                surf.fill_rect(Rect::from_xywh(gx + x, bot - hy, 1, hy), Color::rgb(52, 58, 72));
            }
        }

        // 2. Crisp R, G, B channel curves overlaid
        let channels: [(&[u32], Color); 3] = [
            (&self.doc.scopes.hist_r, Color::rgb(245, 86, 86)),
            (&self.doc.scopes.hist_g, Color::rgb(82, 232, 120)),
            (&self.doc.scopes.hist_b, Color::rgb(88, 158, 255)),
        ];
        for (hist, col) in channels {
            let mut prev: Option<(i32, i32)> = None;
            for x in 0..gw {
                let bin = (((x as usize) * HISTO_BINS) / (gw as usize)).min(HISTO_BINS - 1);
                let hval = ((hist[bin] as u64 * gh as u64) / peak).min(gh as u64) as i32;
                let py = bot - hval;
                if let Some((px0, py0)) = prev {
                    draw_line(surf, px0, py0, gx + x, py, col, rect);
                }
                prev = Some((gx + x, py));
            }
        }
    }

    fn draw_vectorscope(&self, surf: &mut SurfaceMut<'_>, rect: Rect, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(rect, 4, Color::rgb(9, 11, 16));
        surf.draw_rounded_outline(rect, 4, c(p.line));

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            rect.left + 6,
            rect.top + 3,
            "VECTORSCOPE (Cb/Cr + Skin I-Line)",
            Color::rgb(138, 150, 170),
            rect,
        );

        let cx = rect.left + rect.width() / 2;
        let cy = rect.top + 18 + (rect.height() - 22) / 2;
        let rad = ((rect.width().min(rect.height() - 24)) / 2 - 8).max(40);

        // Concentric graticule rings (50%, 75%, and 100%) + crosshairs
        draw_circle_outline(surf, cx, cy, rad, Color::rgb(42, 52, 68), rect);
        draw_circle_outline(surf, cx, cy, (rad * 3) / 4, Color::rgb(30, 38, 52), rect);
        draw_circle_outline(surf, cx, cy, rad / 2, Color::rgb(26, 32, 44), rect);
        surf.fill_rect(Rect::from_xywh(cx - rad, cy, rad * 2, 1), Color::rgb(30, 38, 52));
        surf.fill_rect(Rect::from_xywh(cx, cy - rad, 1, rad * 2), Color::rgb(30, 38, 52));

        // Iconic Broadcast Skin-Tone I-Line (123 deg toward warm skin tones!)
        let skin_x = cx + (SKIN_LINE_CB * rad) / 128;
        let skin_y = cy - (SKIN_LINE_CR * rad) / 128;
        draw_line(surf, cx, cy, skin_x, skin_y, Color::rgb(236, 166, 98), rect);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            (skin_x - 24).max(rect.left + 4),
            (skin_y - 12).max(rect.top + 16),
            "SKIN",
            Color::rgb(236, 166, 98),
            rect,
        );

        // Plot live Cb/Cr chrominance scatter cloud from graded pixels
        let peak = (self.doc.scopes.vector_peak as u32).max(4);
        for vy in 0..VEC_DIM {
            let cr = 127 - (vy as i32) * 2;
            for vx in 0..VEC_DIM {
                let cnt = self.doc.scopes.vector_grid[vy * VEC_DIM + vx] as u32;
                if cnt == 0 {
                    continue;
                }
                let cb = (vx as i32) * 2 - 128;
                let px = cx + (cb * rad) / 128;
                let py = cy - (cr * rad) / 128;
                let dx = px - cx;
                let dy = py - cy;
                if dx * dx + dy * dy > rad * rad {
                    continue;
                }
                let norm = ((cnt * 255) / peak).min(255);
                let br = (isqrt_u32(norm * 255) as i32).clamp(72, 255);
                // Colorize scatter dots by their true Cb/Cr hue!
                let dr = (128 + (cr * 140) / 100).clamp(40, 255);
                let dg = (128 - (cb * 34 + cr * 71) / 100).clamp(40, 255);
                let db = (128 + (cb * 177) / 100).clamp(40, 255);
                let col = Color::rgb(
                    ((dr * br) >> 8) as u8,
                    ((dg * br) >> 8) as u8,
                    ((db * br) >> 8) as u8,
                );
                if rect.contains_point(px, py) {
                    surf.put_rgb(px, py, col);
                }
            }
        }

        // 6 Broadcast 75% Primary Target Boxes (`R, Mg, B, Cy, G, Yl`)
        for &(tag, tcb, tcr, (tr, tg, tb)) in &VEC_TARGETS {
            let tx = cx + (tcb * rad) / 128;
            let ty = cy - (tcr * rad) / 128;
            let box_r = Rect::from_xywh(tx - 5, ty - 5, 11, 11);
            surf.draw_rect_outline(box_r, Color::rgb(tr, tg, tb), 1);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                (tx + 7).min(rect.right - 20),
                (ty - 7).max(rect.top + 16),
                tag,
                Color::rgb(tr, tg, tb),
                rect,
            );
        }
    }

    fn draw_wheels_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(WHEELS_PANEL_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(
                WHEELS_PANEL_RECT.right - 1,
                WHEELS_PANEL_RECT.top,
                WHEELS_PANEL_RECT.right,
                WHEELS_PANEL_RECT.bottom,
            ),
            c(p.line),
        );

        let dim = (WHEEL_RADIUS * 2) as usize;
        for (i, &wid) in WheelId::ALL.iter().enumerate() {
            let card = layout::wheel_card_rect(i);
            surf.fill_rounded_rect(card, 6, c(p.inset));
            surf.draw_rounded_outline(card, 6, c(p.line));

            // Card Title + Subtitle + Reset button
            let hdr = format!("{} {}", wid.title(), wid.subtitle());
            let fit_h = fit_text(Weight::Bold, 11, &hdr, 114);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                card.left + 6,
                card.top + 4,
                &fit_h,
                c(p.text),
                card,
            );
            self.draw_pill(
                surf,
                layout::wheel_reset_rect(i),
                "R",
                false,
                true,
                self.hover == Some(UiTarget::WheelReset(i)),
                p,
            );

            // Blit cached circular Hue Wheel
            let (cx, cy) = layout::wheel_center(i);
            let x0 = cx - WHEEL_RADIUS;
            let y0 = cy - WHEEL_RADIUS;
            for py in 0..dim {
                for px in 0..dim {
                    let (r, g, b, inside) = self.wheel_face[py * dim + px];
                    if inside {
                        surf.put_rgb(x0 + px as i32, y0 + py as i32, Color::rgb(r, g, b));
                    }
                }
            }

            // Subtle crosshairs inside wheel
            let disc = layout::wheel_disc_rect(i);
            surf.fill_rect(
                Rect::from_xywh(cx - WHEEL_RADIUS + 6, cy, (WHEEL_RADIUS - 6) * 2, 1),
                Color::rgb(78, 86, 102),
            );
            surf.fill_rect(
                Rect::from_xywh(cx, cy - WHEEL_RADIUS + 6, 1, (WHEEL_RADIUS - 6) * 2),
                Color::rgb(78, 86, 102),
            );

            // Active color vector line + glowing draggable puck
            let w = self.doc.grade.wheel(wid);
            let (puck_x, puck_y) = layout::wheel_xy_to_screen(i, w.x, w.y);
            if puck_x != cx || puck_y != cy {
                draw_line(surf, cx, cy, puck_x, puck_y, Color::rgb(255, 255, 255), disc);
            }
            surf.fill_circle(puck_x, puck_y, 6, Color::rgb(14, 18, 26), disc);
            surf.fill_circle(puck_x, puck_y, 4, Color::rgb(255, 232, 148), disc);

            // Numeric readout strip
            let readout = format!("X:{:+} Y:{:+} L:{:+}", w.x, w.y, w.luma);
            let fit_ro = fit_text(Weight::Regular, 11, &readout, card.width() - 8);
            let rtw = fonts::text_width(Weight::Regular, 11, &fit_ro);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                card.left + ((card.width() - rtw) / 2).max(4),
                474,
                &fit_ro,
                c(p.muted),
                card,
            );

            // Stepper Row 1: X-, X+, Y-, Y+
            self.draw_pill(surf, layout::wheel_xm_rect(i), "C-", false, true, self.hover == Some(UiTarget::WheelXm(i)), p);
            self.draw_pill(surf, layout::wheel_xp_rect(i), "R+", false, true, self.hover == Some(UiTarget::WheelXp(i)), p);
            self.draw_pill(surf, layout::wheel_ym_rect(i), "B-", false, true, self.hover == Some(UiTarget::WheelYm(i)), p);
            self.draw_pill(surf, layout::wheel_yp_rect(i), "G+", false, true, self.hover == Some(UiTarget::WheelYp(i)), p);

            // Master Luma Row 2: L-, track, L+
            self.draw_pill(surf, layout::wheel_lm_rect(i), "L-", false, true, self.hover == Some(UiTarget::WheelLm(i)), p);
            let tr = layout::wheel_luma_track_rect(i);
            surf.fill_rounded_rect(tr, 4, Color::rgb(16, 19, 28));
            surf.draw_rounded_outline(tr, 4, c(p.line));
            let mid_x = tr.left + tr.width() / 2;
            surf.fill_rect(Rect::from_xywh(mid_x, tr.top + 3, 1, tr.height() - 6), c(p.muted));
            let thumb_x = tr.left + 4 + (((w.luma as i32 + 50) * (tr.width() - 8)) / 100);
            let (fx0, fx1) = if thumb_x >= mid_x { (mid_x, thumb_x) } else { (thumb_x, mid_x) };
            if fx1 > fx0 {
                surf.fill_rect(Rect::from_xywh(fx0, tr.top + 6, fx1 - fx0, tr.height() - 12), c(p.accent));
            }
            surf.fill_rounded_rect(Rect::from_xywh(thumb_x - 3, tr.top + 3, 6, tr.height() - 6), 2, Color::rgb(240, 245, 255));
            self.draw_pill(surf, layout::wheel_lp_rect(i), "L+", false, true, self.hover == Some(UiTarget::WheelLp(i)), p);
        }
    }

    fn draw_primaries_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(PRIMARIES_PANEL_RECT, c(p.surface));

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            472,
            358,
            "PRIMARY COLOR CONTROLS",
            c(p.muted),
            PRIMARIES_PANEL_RECT,
        );

        let undo_hint = format!("History: {}/24", self.doc.undo_len());
        let utw = fonts::text_width(Weight::Regular, 11, &undo_hint);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            PRIMARIES_PANEL_RECT.right - utw - 8,
            358,
            &undo_hint,
            c(p.muted),
            PRIMARIES_PANEL_RECT,
        );

        for (i, &param) in PrimaryParam::ALL.iter().enumerate() {
            let val = self.doc.grade.primary(param);
            let lr = layout::primary_label_rect(i);
            let fit_lbl = fit_text(Weight::Regular, 12, param.label(), lr.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                lr.left,
                lr.top + (lr.height() - FONT_H) / 2,
                &fit_lbl,
                c(p.text),
                lr,
            );

            self.draw_pill(
                surf,
                layout::primary_dec_rect(i),
                "-",
                false,
                val > -100,
                self.hover == Some(UiTarget::PrimaryDec(i)),
                p,
            );

            // Interactive Slider Track
            let sr = layout::primary_slider_rect(i);
            let hovered = self.hover == Some(UiTarget::PrimarySlider(i));
            surf.fill_rounded_rect(sr, 4, c(p.inset));
            surf.draw_rounded_outline(sr, 4, if hovered { c(p.accent) } else { c(p.line) });

            let mid_x = sr.left + sr.width() / 2;
            surf.fill_rect(Rect::from_xywh(mid_x, sr.top + 3, 1, sr.height() - 6), c(p.muted));

            let thumb_x = sr.left + 4 + (((val as i32 + 100) * (sr.width() - 8)) / 200);
            let fill_col = match param {
                PrimaryParam::Temperature => {
                    if val >= 0 { Color::rgb(238, 152, 46) } else { Color::rgb(68, 162, 242) }
                }
                PrimaryParam::Tint => {
                    if val >= 0 { Color::rgb(218, 84, 198) } else { Color::rgb(66, 206, 124) }
                }
                PrimaryParam::Saturation => Color::rgb(232, 118, 64),
                _ => c(p.accent),
            };
            let (fx0, fx1) = if thumb_x >= mid_x { (mid_x, thumb_x) } else { (thumb_x, mid_x) };
            if fx1 > fx0 {
                surf.fill_rect(Rect::from_xywh(fx0, sr.top + 6, fx1 - fx0, sr.height() - 12), fill_col);
            }
            surf.fill_rounded_rect(
                Rect::from_xywh(thumb_x - 4, sr.top + 2, 8, sr.height() - 4),
                3,
                Color::rgb(242, 246, 255),
            );

            self.draw_pill(
                surf,
                layout::primary_inc_rect(i),
                "+",
                false,
                val < 100,
                self.hover == Some(UiTarget::PrimaryInc(i)),
                p,
            );

            // Right-aligned numeric readout
            let vr = layout::primary_val_rect(i);
            let vtxt = if val == 0 { String::from("0") } else { format!("{val:+}") };
            let vtw = fonts::text_width(Weight::Bold, 11, &vtxt);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                (vr.right - vtw - 2).max(vr.left),
                vr.top + (vr.height() - FONT_H) / 2,
                &vtxt,
                if val == 0 { c(p.muted) } else { c(p.text) },
                vr,
            );
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1), c(p.line));

        let line = format!(
            "Look: {}  |  Scope: {}  |  Wipe: {}  |  {}",
            if self.doc.bypass { "BYPASS" } else { self.doc.grade.preset_label() },
            self.doc.scope_mode.label(),
            if self.doc.wipe_enabled { "ON" } else { "OFF" },
            self.doc.status
        );
        let fit = fit_text(Weight::Regular, 12, &line, STATUS_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
            &fit,
            c(p.text),
            STATUS_RECT,
        );
    }
}

/// Pure integer midpoint circle outline renderer.
fn draw_circle_outline(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    radius: i32,
    color: Color,
    clip: Rect,
) {
    if radius <= 0 {
        return;
    }
    let mut x = radius;
    let mut y = 0;
    let mut err = 1 - x;
    while x >= y {
        let pts = [
            (cx + x, cy + y),
            (cx + y, cy + x),
            (cx - y, cy + x),
            (cx - x, cy + y),
            (cx - x, cy - y),
            (cx - y, cy - x),
            (cx + y, cy - x),
            (cx + x, cy - y),
        ];
        for (px, py) in pts {
            if clip.contains_point(px, py) {
                surf.put_rgb(px, py, color);
            }
        }
        y += 1;
        if err < 0 {
            err += 2 * y + 1;
        } else {
            x -= 1;
            err += 2 * (y - x + 1);
        }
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
        "ColorGrade",
    ) else {
        return 2;
    };

    // Heap-boxed `App` ensures minimal bare-metal 64 KiB user stack usage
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
                        app.doc.finish_drag();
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
                    let ts = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut logger = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("colorgrade"),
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
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let inner = core::mem::replace(&mut app.doc.sem_log, logger);
                    for e in inner.entries() {
                        let entry_ts = if e.ts_ms == 0 { ts } else { e.ts_ms };
                        app.doc.sem_log.record(
                            entry_ts,
                            e.node_id,
                            e.act_id,
                            e.kind,
                            e.level,
                            e.actor,
                            e.sensitive,
                            e.no_coalesce,
                            &e.verb,
                            &e.target,
                            &e.detail,
                        );
                    }
                    if mutated {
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
                            if app.handle_pointer_down(p.x, p.y) {
                                redraw = true;
                                user_interaction = true;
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
                        } else if app.doc.drag.is_some() {
                            if app.handle_pointer_drag(p.x, p.y) {
                                redraw = true;
                            }
                        } else {
                            let nh = layout::hit_ui(p.x, p.y);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                            if app.update_hover_pixel(p.x, p.y) {
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let finished = app.doc.drag;
                        if app.doc.finish_drag() {
                            let ts = now_ms();
                            if let Some(drag_kind) = finished {
                                match drag_kind {
                                    ActiveDrag::Wheel(wid) => {
                                        let w = app.doc.grade.wheel(wid);
                                        app.doc.sem_log.log_human(
                                            ts,
                                            semantic::wheel_nid(wid as usize, semantic::WHEEL_OFF_DISC),
                                            "wheel.drag",
                                            wid.title(),
                                            &format!("{:+},{:+}", w.x, w.y),
                                        );
                                    }
                                    ActiveDrag::WheelLuma(wid) => {
                                        let w = app.doc.grade.wheel(wid);
                                        app.doc.sem_log.log_human(
                                            ts,
                                            semantic::wheel_nid(wid as usize, semantic::WHEEL_OFF_LUMA),
                                            "wheel.luma",
                                            wid.title(),
                                            &format!("{:+}", w.luma),
                                        );
                                    }
                                    ActiveDrag::Primary(param) => {
                                        app.doc.sem_log.log_human(
                                            ts,
                                            semantic::primary_nid(param as usize, semantic::PRIM_OFF_SLIDER),
                                            "slider.drag",
                                            param.label(),
                                            &format!("{:+}", app.doc.grade.primary(param)),
                                        );
                                    }
                                    ActiveDrag::CurvePoint(pt) => {
                                        let idx = pt.min(CURVE_POINTS - 1);
                                        app.doc.sem_log.log_human(
                                            ts,
                                            semantic::NID_CURVE_PT_BASE + idx as u32,
                                            "curve.drag",
                                            CURVE_LABELS[idx],
                                            &format!("{:+}", app.doc.grade.curve[idx]),
                                        );
                                    }
                                    ActiveDrag::Wipe => {
                                        app.doc.sem_log.log_human(
                                            ts,
                                            semantic::NID_VIEWPORT,
                                            "wipe.drag",
                                            "Viewport",
                                            &format!("{}%", app.doc.wipe_pct),
                                        );
                                    }
                                }
                            }
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    _ => {}
                },
                _ => {}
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
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
