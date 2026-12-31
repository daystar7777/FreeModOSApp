//! VoxelCraft — Native FreeModOS `uitk` bare-metal 3D voxel studio UI & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! stack safety, cached 3D framebuffer blit, zero text overflow (`fonts::text_width`),
//! live hover wireframe, full `app-semantic` support, and `CloseRequest`/`Alt+F4` handling.
#![deny(clippy::float_arithmetic)]

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogEntry, SemanticLogger};
use gui_core::{Color, Font8x16, PixelFormat, Rect, SurfaceMut, FONT_H};
use studio_io::{NativeFs, RgbaImage};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MK_RBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_UP, WS_VISIBLE,
};

use crate::engine::{
    VoxelDocument, DEFAULT_MTL_PATH, DEFAULT_OBJ_PATH, DEFAULT_PNG_PATH, DEFAULT_VOX_PATH,
};
use crate::layout::{
    self, UiTarget, INSPECTOR_RECT, STATUS_RECT, TOOLBAR_RECT, TOOL_RAIL_RECT, VIEWPORT_RECT,
    WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{FocusField, PALETTE_LEN, Pitch, Preset, Tool, Zoom};
use crate::renderer::PickHit;
use crate::semantic::{
    self, NID_AO_SHADING, NID_APP_CTL, NID_CLEAR_GRID, NID_EXPORT_OBJ, NID_EXPORT_PNG,
    NID_EXPORT_VOX, NID_FLIP_X, NID_FLIP_Z, NID_GRID, NID_INSP_EXPORT_OBJ, NID_INSP_EXPORT_PNG,
    NID_INSP_EXPORT_VOX, NID_INSP_IMPORT_VOX, NID_INSP_LOAD_JSON, NID_INSP_SAVE_JSON, NID_LOAD,
    NID_PATH_INPUT, NID_PITCH_ISO, NID_PITCH_LOW, NID_PITCH_TOP, NID_PRESET_BASE, NID_REDO,
    NID_RESET_CAM, NID_ROTATE_MODEL, NID_SAVE, NID_SLICE_DEC, NID_SLICE_GUIDE, NID_SLICE_INC,
    NID_SWATCH_BASE, NID_SYM_X, NID_SYM_Z, NID_TOOL_BASE, NID_UNDO, NID_VIEWPORT, NID_YAW_LEFT,
    NID_YAW_RIGHT, NID_ZOOM_1X, NID_ZOOM_2X,
};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

fn target_node_id(target: UiTarget) -> u32 {
    match target {
        UiTarget::SaveJson => NID_SAVE,
        UiTarget::LoadJson => NID_LOAD,
        UiTarget::ExportVox => NID_EXPORT_VOX,
        UiTarget::ExportObj => NID_EXPORT_OBJ,
        UiTarget::ExportPng => NID_EXPORT_PNG,
        UiTarget::Undo => NID_UNDO,
        UiTarget::Redo => NID_REDO,
        UiTarget::SymX => NID_SYM_X,
        UiTarget::SymZ => NID_SYM_Z,
        UiTarget::GridToggle => NID_GRID,
        UiTarget::SliceGuideToggle => NID_SLICE_GUIDE,
        UiTarget::AoToggle => NID_AO_SHADING,
        UiTarget::YawLeft => NID_YAW_LEFT,
        UiTarget::YawRight => NID_YAW_RIGHT,
        UiTarget::PitchLow => NID_PITCH_LOW,
        UiTarget::PitchIso => NID_PITCH_ISO,
        UiTarget::PitchTop => NID_PITCH_TOP,
        UiTarget::Zoom1x => NID_ZOOM_1X,
        UiTarget::Zoom2x => NID_ZOOM_2X,
        UiTarget::Tool(i) => NID_TOOL_BASE + i as u32,
        UiTarget::SliceDec => NID_SLICE_DEC,
        UiTarget::SliceInc => NID_SLICE_INC,
        UiTarget::Swatch(i) => NID_SWATCH_BASE + i as u32,
        UiTarget::RotateModel => NID_ROTATE_MODEL,
        UiTarget::FlipX => NID_FLIP_X,
        UiTarget::FlipZ => NID_FLIP_Z,
        UiTarget::ClearGrid => NID_CLEAR_GRID,
        UiTarget::ResetCam => NID_RESET_CAM,
        UiTarget::PresetBtn(i) => NID_PRESET_BASE + i as u32,
        UiTarget::PathInput => NID_PATH_INPUT,
        UiTarget::InspExportVox => NID_INSP_EXPORT_VOX,
        UiTarget::InspImportVox => NID_INSP_IMPORT_VOX,
        UiTarget::InspExportObj => NID_INSP_EXPORT_OBJ,
        UiTarget::InspExportPng => NID_INSP_EXPORT_PNG,
        UiTarget::InspSaveJson => NID_INSP_SAVE_JSON,
        UiTarget::InspLoadJson => NID_INSP_LOAD_JSON,
        UiTarget::Viewport => NID_VIEWPORT,
    }
}

/// Measure with `uitk::fonts::text_width` and truncate cleanly with `...` so text NEVER overflows.
fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 2 {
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

/// Pure-integer Bresenham line directly on `SurfaceMut` (clipped to `clip`) for live hover overlay.
#[allow(clippy::too_many_arguments)]
fn draw_surf_line(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    col: Color,
    alpha: u8,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let max_steps = dx - dy + 2;
    let mut steps = 0;
    while steps <= max_steps {
        if clip.contains_point(x0, y0) {
            surf.blend_pixel(x0, y0, col, alpha);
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
        steps += 1;
    }
}

/// Fast row-wise blit of an opaque `RgbaImage` (`0xAARRGGBB`) into `SurfaceMut` at `(dst_x, dst_y)`.
fn blit_rgba_opaque(surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst_x: i32, dst_y: i32) {
    let dst_rect = Rect::from_xywh(dst_x, dst_y, img.width as i32, img.height as i32)
        .intersect(surf.bounds());
    if dst_rect.is_empty() {
        return;
    }
    let src_w = img.width as usize;
    let stride = surf.stride;
    let fmt = surf.format;

    for sy in dst_rect.top..dst_rect.bottom {
        let iy = (sy - dst_y) as usize;
        let ix0 = (dst_rect.left - dst_x) as usize;
        let count = dst_rect.width() as usize;
        let src_row = &img.pixels[iy * src_w + ix0..iy * src_w + ix0 + count];
        let dst_off = (sy as usize) * stride + (dst_rect.left as usize) * 4;
        let dst_row = &mut surf.data[dst_off..dst_off + count * 4];

        match fmt {
            PixelFormat::Bgrx => {
                for (&px, dst) in src_row.iter().zip(dst_row.chunks_exact_mut(4)) {
                    let b = (px & 0x00FF_FFFF).to_le_bytes();
                    dst[0] = b[0];
                    dst[1] = b[1];
                    dst[2] = b[2];
                    dst[3] = 0;
                }
            }
            PixelFormat::Rgbx => {
                for (&px, dst) in src_row.iter().zip(dst_row.chunks_exact_mut(4)) {
                    dst[0] = ((px >> 16) & 0xFF) as u8;
                    dst[1] = ((px >> 8) & 0xFF) as u8;
                    dst[2] = (px & 0xFF) as u8;
                    dst[3] = 0;
                }
            }
        }
    }
}

pub struct App {
    doc: VoxelDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    hover_pick: Option<PickHit>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = VoxelDocument::new();
        let detail = format!(
            "preset={} vox={} yaw={}",
            doc.active_preset.name(),
            doc.cached_voxel_count,
            doc.yaw_degrees()
        );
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
            "voxelcraft",
            &detail,
        );
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            hover_pick: None,
            win_drag: None,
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
            "voxelcraft",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn save_json_logged(&mut self, actor: LogActor, node_id: u32) {
        let ts = now_ms();
        let path = self.doc.file_path.clone();
        match self.doc.save_json_to_fs(&mut self.fs) {
            Ok(len) => {
                self.doc
                    .sem_log
                    .log_file(ts, actor, "json.save", &path, &format!("{len}B"));
            }
            Err(e) => {
                self.doc.status = format!("Save failed: {e}");
                self.doc.sem_log.log_error(ts, node_id, "json.save", &path, &e);
            }
        }
    }

    fn load_json_logged(&mut self, actor: LogActor, node_id: u32) {
        let ts = now_ms();
        let path = self.doc.file_path.clone();
        match self.doc.load_json_from_fs(&self.fs) {
            Ok(n) => {
                self.doc
                    .sem_log
                    .log_file(ts, actor, "json.load", &path, &format!("{n} vox"));
            }
            Err(e) => {
                self.doc.status = format!("Load failed: {e}");
                self.doc.sem_log.log_error(ts, node_id, "json.load", &path, &e);
            }
        }
    }

    fn export_vox_logged(&mut self, actor: LogActor, node_id: u32) {
        let ts = now_ms();
        match self.doc.export_vox_to_fs(&mut self.fs) {
            Ok(len) => {
                self.doc
                    .sem_log
                    .log_file(ts, actor, "vox.export", DEFAULT_VOX_PATH, &format!("{len}B"));
            }
            Err(e) => {
                self.doc.status = format!(".vox export failed: {e}");
                self.doc
                    .sem_log
                    .log_error(ts, node_id, "vox.export", DEFAULT_VOX_PATH, &e);
            }
        }
    }

    fn import_vox_logged(&mut self, actor: LogActor, node_id: u32) {
        let ts = now_ms();
        match self.doc.import_vox_from_fs(&self.fs) {
            Ok(n) => {
                self.doc
                    .sem_log
                    .log_file(ts, actor, "vox.import", DEFAULT_VOX_PATH, &format!("{n} vox"));
            }
            Err(e) => {
                self.doc.status = format!(".vox import failed: {e}");
                self.doc
                    .sem_log
                    .log_error(ts, node_id, "vox.import", DEFAULT_VOX_PATH, &e);
            }
        }
    }

    fn export_obj_logged(&mut self, actor: LogActor, node_id: u32) {
        let ts = now_ms();
        match self.doc.export_obj_to_fs(&mut self.fs) {
            Ok((v, q)) => {
                self.doc.sem_log.log_file(
                    ts,
                    actor,
                    "obj.export",
                    DEFAULT_OBJ_PATH,
                    &format!("{v}v {q}q ({DEFAULT_MTL_PATH})"),
                );
            }
            Err(e) => {
                self.doc.status = format!(".obj export failed: {e}");
                self.doc
                    .sem_log
                    .log_error(ts, node_id, "obj.export", DEFAULT_OBJ_PATH, &e);
            }
        }
    }

    fn export_png_logged(&mut self, actor: LogActor, node_id: u32) {
        let ts = now_ms();
        match self.doc.export_png_to_fs(&mut self.fs) {
            Ok(len) => {
                self.doc
                    .sem_log
                    .log_file(ts, actor, "png.export", DEFAULT_PNG_PATH, &format!("{len}B"));
            }
            Err(e) => {
                self.doc.status = format!("PNG render failed: {e}");
                self.doc
                    .sem_log
                    .log_error(ts, node_id, "png.export", DEFAULT_PNG_PATH, &e);
            }
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        let nid = target_node_id(target);
        match target {
            UiTarget::SaveJson | UiTarget::InspSaveJson => {
                self.save_json_logged(LogActor::Human, nid)
            }
            UiTarget::LoadJson | UiTarget::InspLoadJson => {
                self.load_json_logged(LogActor::Human, nid)
            }
            UiTarget::ExportVox | UiTarget::InspExportVox => {
                self.export_vox_logged(LogActor::Human, nid)
            }
            UiTarget::InspImportVox => self.import_vox_logged(LogActor::Human, nid),
            UiTarget::ExportObj | UiTarget::InspExportObj => {
                self.export_obj_logged(LogActor::Human, nid)
            }
            UiTarget::ExportPng | UiTarget::InspExportPng => {
                self.export_png_logged(LogActor::Human, nid)
            }
            UiTarget::Undo => {
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "ui.undo", "Voxel Grid", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "ui.redo", "Voxel Grid", &st);
            }
            UiTarget::SymX => {
                self.doc.toggle_sym_x();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "ui.toggle", "SymX", &st);
            }
            UiTarget::SymZ => {
                self.doc.toggle_sym_z();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "ui.toggle", "SymZ", &st);
            }
            UiTarget::GridToggle => {
                self.doc.toggle_grid();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "ui.toggle", "Grid", &st);
            }
            UiTarget::SliceGuideToggle => {
                self.doc.toggle_slice_guide();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "ui.toggle", "Slice Guide", &st);
            }
            UiTarget::AoToggle => {
                self.doc.toggle_ao_shading();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "ui.toggle", "AO Shading", &st);
            }
            UiTarget::YawLeft => {
                self.doc.orbit_yaw(-1);
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "ui.yaw", "Camera", &st);
            }
            UiTarget::YawRight => {
                self.doc.orbit_yaw(1);
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "ui.yaw", "Camera", &st);
            }
            UiTarget::PitchLow => {
                self.doc.set_pitch(Pitch::Low);
                self.doc.sem_log.log_human(ts, nid, "ui.pitch", "Camera", "low");
            }
            UiTarget::PitchIso => {
                self.doc.set_pitch(Pitch::Iso);
                self.doc.sem_log.log_human(ts, nid, "ui.pitch", "Camera", "iso");
            }
            UiTarget::PitchTop => {
                self.doc.set_pitch(Pitch::TopDown);
                self.doc.sem_log.log_human(ts, nid, "ui.pitch", "Camera", "top");
            }
            UiTarget::Zoom1x => {
                self.doc.set_zoom(Zoom::X1);
                self.doc.sem_log.log_human(ts, nid, "ui.zoom", "Camera", "1x");
            }
            UiTarget::Zoom2x => {
                self.doc.set_zoom(Zoom::X2);
                self.doc.sem_log.log_human(ts, nid, "ui.zoom", "Camera", "2x");
            }
            UiTarget::Tool(i) => {
                self.doc.set_tool(Tool::from_index(i));
                let name = self.doc.tool.name();
                self.doc.sem_log.log_human(ts, nid, "ui.tool", name, "select");
            }
            UiTarget::SliceDec => {
                self.doc.adjust_y_slice(-1);
                let d = format!("Y={}", self.doc.y_slice);
                self.doc.sem_log.log_human(ts, nid, "ui.slice", "Y-Slice", &d);
            }
            UiTarget::SliceInc => {
                self.doc.adjust_y_slice(1);
                let d = format!("Y={}", self.doc.y_slice);
                self.doc.sem_log.log_human(ts, nid, "ui.slice", "Y-Slice", &d);
            }
            UiTarget::Swatch(i) => {
                self.doc.set_swatch(i);
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "ui.swatch", "Palette", &st);
            }
            UiTarget::RotateModel => {
                self.doc.rotate_model_y();
                self.doc.sem_log.log_human(ts, nid, "ui.rotate", "Model", "90 deg Y");
            }
            UiTarget::FlipX => {
                self.doc.flip_model_x();
                self.doc.sem_log.log_human(ts, nid, "ui.flip", "Model", "X");
            }
            UiTarget::FlipZ => {
                self.doc.flip_model_z();
                self.doc.sem_log.log_human(ts, nid, "ui.flip", "Model", "Z");
            }
            UiTarget::ClearGrid => {
                self.doc.clear_grid();
                self.doc.sem_log.log_human(ts, nid, "ui.clear", "Voxel Grid", "cleared");
            }
            UiTarget::ResetCam => {
                self.doc.reset_camera();
                self.doc.sem_log.log_human(ts, nid, "ui.reset_cam", "Camera", "reset");
            }
            UiTarget::PresetBtn(i) => {
                if let Some(&preset) = Preset::ALL.get(i) {
                    self.doc.load_preset(preset);
                    let st = self.doc.status.clone();
                    self.doc
                        .sem_log
                        .log_human(ts, nid, "ui.preset", preset.name(), &st);
                }
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc
                    .sem_log
                    .log_human(ts, nid, "ui.focus", "Project Path", "editing");
            }
            UiTarget::Viewport => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let ts = now_ms();

        // Text input mode for project path field
        if self.doc.focus == FocusField::FilePath {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    self.doc.focus = FocusField::None;
                    self.save_json_logged(LogActor::Human, NID_PATH_INPUT);
                    return true;
                }
                VK_BACK => {
                    self.doc.file_path.pop();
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
                        if self.doc.file_path.len() < 72 {
                            self.doc.file_path.push(ch);
                        }
                        return true;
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
                            self.doc.sem_log.log_human(ts, NID_UNDO, "ui.key.undo", "Voxel Grid", "undo");
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_REDO, "ui.key.redo", "Voxel Grid", "redo");
                        }
                        return ok;
                    }
                    b's' => {
                        self.save_json_logged(LogActor::Human, NID_SAVE);
                        return true;
                    }
                    b'e' => {
                        self.export_vox_logged(LogActor::Human, NID_EXPORT_VOX);
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // Navigation / Editing VK shortcuts
        match vk {
            VK_LEFT => {
                self.doc.orbit_yaw(-1);
                let d = format!("{} deg", self.doc.yaw_degrees());
                self.doc.sem_log.log_human(ts, NID_YAW_LEFT, "ui.key.yaw", "Camera", &d);
                return true;
            }
            VK_RIGHT => {
                self.doc.orbit_yaw(1);
                let d = format!("{} deg", self.doc.yaw_degrees());
                self.doc.sem_log.log_human(ts, NID_YAW_RIGHT, "ui.key.yaw", "Camera", &d);
                return true;
            }
            VK_UP => {
                self.doc.set_pitch(self.doc.pitch.up());
                let lbl = self.doc.pitch.label();
                self.doc.sem_log.log_human(ts, NID_PITCH_TOP, "ui.key.pitch", "Camera", lbl);
                return true;
            }
            VK_DOWN => {
                self.doc.set_pitch(self.doc.pitch.down());
                let lbl = self.doc.pitch.label();
                self.doc.sem_log.log_human(ts, NID_PITCH_LOW, "ui.key.pitch", "Camera", lbl);
                return true;
            }
            VK_DELETE => {
                self.doc.set_tool(Tool::Erase);
                self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 1, "ui.key.tool", "Erase", "delete");
                return true;
            }
            VK_ESCAPE => {
                self.doc.box_anchor = None;
                self.doc.focus = FocusField::None;
                self.doc.mark_render_dirty();
                self.doc.sem_log.log_human(ts, NID_VIEWPORT, "ui.key.escape", "Viewport", "cancel");
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'q' => {
                    self.doc.orbit_yaw(-1);
                    let d = format!("{} deg", self.doc.yaw_degrees());
                    self.doc.sem_log.log_human(ts, NID_YAW_LEFT, "ui.key.yaw", "Camera", &d);
                    return true;
                }
                b'e' => {
                    self.doc.orbit_yaw(1);
                    let d = format!("{} deg", self.doc.yaw_degrees());
                    self.doc.sem_log.log_human(ts, NID_YAW_RIGHT, "ui.key.yaw", "Camera", &d);
                    return true;
                }
                b'w' | b']' => {
                    self.doc.adjust_y_slice(1);
                    let d = format!("Y={}", self.doc.y_slice);
                    self.doc.sem_log.log_human(ts, NID_SLICE_INC, "ui.key.slice", "Y-Slice", &d);
                    return true;
                }
                b's' | b'[' => {
                    self.doc.adjust_y_slice(-1);
                    let d = format!("Y={}", self.doc.y_slice);
                    self.doc.sem_log.log_human(ts, NID_SLICE_DEC, "ui.key.slice", "Y-Slice", &d);
                    return true;
                }
                b'a' => {
                    self.doc.set_tool(Tool::Attach);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE, "ui.key.tool", "Attach", "a");
                    return true;
                }
                b'x' => {
                    self.doc.set_tool(Tool::Erase);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 1, "ui.key.tool", "Erase", "x");
                    return true;
                }
                b'p' => {
                    self.doc.set_tool(Tool::Paint);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 2, "ui.key.tool", "Paint", "p");
                    return true;
                }
                b'b' => {
                    self.doc.set_tool(Tool::BoxFill);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 3, "ui.key.tool", "Box Fill", "b");
                    return true;
                }
                b'l' => {
                    self.doc.set_tool(Tool::LayerFill);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 4, "ui.key.tool", "Layer Fill", "l");
                    return true;
                }
                b'i' => {
                    self.doc.set_tool(Tool::Eyedropper);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 5, "ui.key.tool", "Eyedropper", "i");
                    return true;
                }
                b'm' => {
                    self.doc.toggle_sym_x();
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_SYM_X, "ui.key.toggle", "SymX", &st);
                    return true;
                }
                b'n' => {
                    self.doc.toggle_sym_z();
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_SYM_Z, "ui.key.toggle", "SymZ", &st);
                    return true;
                }
                b'g' => {
                    self.doc.toggle_grid();
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_GRID, "ui.key.toggle", "Grid", &st);
                    return true;
                }
                b'h' => {
                    self.doc.toggle_slice_guide();
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_SLICE_GUIDE, "ui.key.toggle", "Slice Guide", &st);
                    return true;
                }
                b'o' => {
                    self.doc.toggle_ao_shading();
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_AO_SHADING, "ui.key.toggle", "AO", &st);
                    return true;
                }
                b'r' => {
                    self.doc.reset_camera();
                    self.doc.sem_log.log_human(ts, NID_RESET_CAM, "ui.key.reset_cam", "Camera", "reset");
                    return true;
                }
                b'+' | b'=' => {
                    self.doc.set_zoom(Zoom::X2);
                    self.doc.sem_log.log_human(ts, NID_ZOOM_2X, "ui.key.zoom", "Camera", "2x");
                    return true;
                }
                b'-' => {
                    self.doc.set_zoom(Zoom::X1);
                    self.doc.sem_log.log_human(ts, NID_ZOOM_1X, "ui.key.zoom", "Camera", "1x");
                    return true;
                }
                b'1'..=b'9' => {
                    let idx = (b - b'1') as usize;
                    self.doc.set_swatch(idx);
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_SWATCH_BASE + idx as u32, "ui.key.swatch", "Palette", &st);
                    return true;
                }
                b'0' => {
                    self.doc.set_swatch(9);
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_SWATCH_BASE + 9, "ui.key.swatch", "Palette", &st);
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
            Some(UiTarget::Viewport) => CURSOR_CROSS,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering Helpers (100% Measured & Truncated via `fonts::text_width`)
    // ========================================================================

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
        let fitted = fit_text(weight, px, text, max_w);
        if !fitted.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, x, y, &fitted, color, clip);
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

    // ========================================================================
    // Full Window Composition
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        // Re-render 3D scene ONLY when dirty!
        self.doc.ensure_rendered();

        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "VoxelCraft - 3D Voxel Modeling Studio *"
        } else {
            "VoxelCraft - 3D Voxel Modeling Studio"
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
        self.draw_tool_rail(&mut surf, p);
        self.draw_viewport(&mut surf, p);
        self.draw_inspector(&mut surf, p);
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

        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveJson), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadJson), p);

        self.draw_accent_pill(
            surf,
            layout::export_vox_rect(),
            "VOX",
            Color::rgb(37, 99, 235),
            self.hover == Some(UiTarget::ExportVox),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::export_obj_rect(),
            "OBJ",
            Color::rgb(13, 148, 136),
            self.hover == Some(UiTarget::ExportObj),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::export_png_rect(),
            "PNG",
            Color::rgb(124, 58, 237),
            self.hover == Some(UiTarget::ExportPng),
            p,
        );

        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        self.draw_pill(surf, layout::sym_x_rect(), "SymX", self.doc.sym_x, true, self.hover == Some(UiTarget::SymX), p);
        self.draw_pill(surf, layout::sym_z_rect(), "SymZ", self.doc.sym_z, true, self.hover == Some(UiTarget::SymZ), p);

        self.draw_pill(surf, layout::grid_rect(), "Grid", self.doc.show_grid, true, self.hover == Some(UiTarget::GridToggle), p);
        self.draw_pill(surf, layout::slice_guide_rect(), "Slice", self.doc.show_slice_guide, true, self.hover == Some(UiTarget::SliceGuideToggle), p);
        self.draw_pill(surf, layout::ao_rect(), "AO", self.doc.ao_shading, true, self.hover == Some(UiTarget::AoToggle), p);

        self.draw_pill(surf, layout::yaw_left_rect(), "<Q", false, true, self.hover == Some(UiTarget::YawLeft), p);
        self.draw_pill(surf, layout::yaw_right_rect(), "E>", false, true, self.hover == Some(UiTarget::YawRight), p);

        self.draw_pill(surf, layout::pitch_low_rect(), "Low", self.doc.pitch == Pitch::Low, true, self.hover == Some(UiTarget::PitchLow), p);
        self.draw_pill(surf, layout::pitch_iso_rect(), "Iso", self.doc.pitch == Pitch::Iso, true, self.hover == Some(UiTarget::PitchIso), p);
        self.draw_pill(surf, layout::pitch_top_rect(), "Top", self.doc.pitch == Pitch::TopDown, true, self.hover == Some(UiTarget::PitchTop), p);

        self.draw_pill(surf, layout::zoom_1x_rect(), "1x", self.doc.zoom == Zoom::X1, true, self.hover == Some(UiTarget::Zoom1x), p);
        self.draw_pill(surf, layout::zoom_2x_rect(), "2x", self.doc.zoom == Zoom::X2, true, self.hover == Some(UiTarget::Zoom2x), p);
    }

    fn draw_tool_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOL_RAIL_RECT, c(p.inset));
        surf.fill_rect(
            Rect::new(
                TOOL_RAIL_RECT.right - 1,
                TOOL_RAIL_RECT.top,
                TOOL_RAIL_RECT.right,
                TOOL_RAIL_RECT.bottom,
            ),
            c(p.line),
        );

        // 1. Voxel Tools
        self.draw_text_fit(surf, Weight::Bold, 12, 8, 74, 132, "VOXEL TOOLS", c(p.muted), TOOL_RAIL_RECT);
        for (i, tool) in Tool::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::tool_rect(i),
                tool.short_label(),
                self.doc.tool == tool,
                true,
                self.hover == Some(UiTarget::Tool(i)),
                p,
            );
        }

        // Divider
        surf.fill_rect(Rect::from_xywh(8, 185, 132, 1), c(p.line));

        // 2. Active Y-Slice Height
        self.draw_text_fit(surf, Weight::Bold, 12, 8, 192, 132, "Y-SLICE (0..15)", c(p.muted), TOOL_RAIL_RECT);
        self.draw_pill(
            surf,
            layout::slice_dec_rect(),
            "-",
            false,
            self.doc.y_slice > 0,
            self.hover == Some(UiTarget::SliceDec),
            p,
        );
        let sr = layout::slice_readout_rect();
        surf.fill_rounded_rect(sr, 4, c(p.surface));
        surf.draw_rounded_outline(sr, 4, c(p.line));
        let slice_txt = format!("Y = {:02}", self.doc.y_slice);
        let sw_tw = fonts::text_width(Weight::Bold, 12, &slice_txt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            sr.left + ((sr.width() - sw_tw) / 2).max(2),
            sr.top + (sr.height() - FONT_H) / 2,
            &slice_txt,
            Color::rgb(56, 217, 245),
            sr,
        );
        self.draw_pill(
            surf,
            layout::slice_inc_rect(),
            "+",
            false,
            self.doc.y_slice < 15,
            self.hover == Some(UiTarget::SliceInc),
            p,
        );

        // Divider
        surf.fill_rect(Rect::from_xywh(8, 243, 132, 1), c(p.line));

        // 3. 16-Color Curated Palette
        self.draw_text_fit(surf, Weight::Bold, 12, 8, 250, 132, "PALETTE (16)", c(p.muted), TOOL_RAIL_RECT);
        let active_sw = self.doc.palette[self.doc.active_swatch];
        let bar = layout::active_swatch_bar_rect();
        surf.fill_rounded_rect(bar, 4, c(p.surface));
        surf.draw_rounded_outline(bar, 4, c(p.line));
        let chip = Rect::from_xywh(bar.left + 4, bar.top + 4, 14, 14);
        surf.fill_rounded_rect(chip, 3, Color::rgb(active_sw.r, active_sw.g, active_sw.b));
        surf.draw_rounded_outline(chip, 3, Color::rgb(255, 255, 255));
        let sw_lbl = format!("#{} {}", self.doc.active_swatch + 1, active_sw.name);
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            bar.left + 22,
            bar.top + (bar.height() - FONT_H) / 2,
            bar.width() - 26,
            &sw_lbl,
            c(p.text),
            bar,
        );

        for i in 0..PALETTE_LEN {
            let sw = self.doc.palette[i];
            let r = layout::swatch_rect(i);
            let selected = self.doc.active_swatch == i;
            let hovered = self.hover == Some(UiTarget::Swatch(i));
            surf.fill_rounded_rect(r, 4, Color::rgb(sw.r, sw.g, sw.b));
            if selected {
                surf.draw_rounded_outline(r, 4, Color::rgb(255, 255, 255));
                let inner = Rect::new(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
                surf.draw_rounded_outline(inner, 3, Color::rgb(15, 23, 42));
            } else if hovered {
                surf.draw_rounded_outline(r, 4, c(p.accent));
            } else {
                surf.draw_rounded_outline(r, 4, c(p.line));
            }
        }

        // Divider
        surf.fill_rect(Rect::from_xywh(8, 412, 132, 1), c(p.line));

        // 4. Model & Camera Quick Ops
        self.draw_text_fit(surf, Weight::Bold, 12, 8, 419, 132, "MODEL OPS", c(p.muted), TOOL_RAIL_RECT);
        self.draw_pill(surf, layout::rotate_model_rect(), "Rotate Y 90", false, true, self.hover == Some(UiTarget::RotateModel), p);
        self.draw_pill(surf, layout::flip_x_rect(), "Flip X", false, true, self.hover == Some(UiTarget::FlipX), p);
        self.draw_pill(surf, layout::flip_z_rect(), "Flip Z", false, true, self.hover == Some(UiTarget::FlipZ), p);
        self.draw_pill(surf, layout::clear_grid_rect(), "Clear Grid", false, true, self.hover == Some(UiTarget::ClearGrid), p);
        self.draw_pill(surf, layout::reset_cam_rect(), "Reset Camera", false, true, self.hover == Some(UiTarget::ResetCam), p);
    }

    fn draw_viewport(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // 1. Fast blit of cached pure-integer 3D framebuffer
        blit_rgba_opaque(surf, &self.doc.buffers.image, VIEWPORT_RECT.left, VIEWPORT_RECT.top);

        // 2. Live hover wireframe quad overlay on the hovered voxel face / slice tile
        if let Some(hit) = self.hover_pick {
            let q = self.doc.last_proj.face_quad(hit.x, hit.y, hit.z, hit.face);
            let ox = VIEWPORT_RECT.left;
            let oy = VIEWPORT_RECT.top;
            let col = match self.doc.tool {
                Tool::Erase => Color::rgb(248, 113, 113),
                Tool::Paint => Color::rgb(250, 204, 21),
                Tool::Eyedropper => Color::rgb(192, 132, 252),
                _ => Color::rgb(56, 217, 245),
            };
            for i in 0..4 {
                let a = q[i];
                let b = q[(i + 1) & 3];
                draw_surf_line(
                    surf,
                    ox + a.0,
                    oy + a.1,
                    ox + b.0,
                    oy + b.1,
                    col,
                    235,
                    VIEWPORT_RECT,
                );
            }
        }

        // 3. Compact top-left viewport HUD overlay pill
        let hud = Rect::from_xywh(VIEWPORT_RECT.left + 10, VIEWPORT_RECT.top + 8, 290, 22);
        surf.fill_rect_alpha(hud, Color::rgb(10, 15, 25), 185);
        surf.draw_rect_outline(hud, Color::rgb(45, 62, 92), 1);
        let hud_txt = format!(
            "Yaw {} deg | {} | {} | {} vox | Y:{}",
            self.doc.yaw_degrees(),
            self.doc.pitch.label(),
            self.doc.zoom.label(),
            self.doc.cached_voxel_count,
            self.doc.y_slice
        );
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            hud.left + 8,
            hud.top + (hud.height() - FONT_H) / 2,
            hud.width() - 16,
            &hud_txt,
            Color::rgb(203, 213, 225),
            hud,
        );

        // 4. Axis gizmo legend right next to the 3D gizmo in bottom-left
        let legend = Rect::from_xywh(VIEWPORT_RECT.left + 70, VIEWPORT_RECT.bottom - 26, 128, 18);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            legend.left,
            legend.top,
            legend.width(),
            "X:Red  Y:Grn  Z:Blu",
            Color::rgb(148, 163, 184),
            VIEWPORT_RECT,
        );

        // Subtle viewport border
        surf.draw_rect_outline(VIEWPORT_RECT, c(p.line), 1);
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.inset));
        surf.fill_rect(
            Rect::new(
                INSPECTOR_RECT.left,
                INSPECTOR_RECT.top,
                INSPECTOR_RECT.left + 1,
                INSPECTOR_RECT.bottom,
            ),
            c(p.line),
        );

        // 1. Scene & Camera Stats Card
        let sc = layout::stats_card_rect();
        surf.fill_rounded_rect(sc, 6, c(p.surface));
        surf.draw_rounded_outline(sc, 6, c(p.line));
        self.draw_text_fit(surf, Weight::Bold, 12, sc.left + 8, sc.top + 6, sc.width() - 16, "SCENE & CAMERA", c(p.accent), sc);
        let l1 = format!(
            "Voxels: {} / 4096 ({}q)",
            self.doc.cached_voxel_count, self.doc.cached_exposed_faces
        );
        let l2 = format!(
            "Cam: {} deg  {}  {}",
            self.doc.yaw_degrees(),
            self.doc.pitch.label(),
            self.doc.zoom.label()
        );
        let sym_s = match (self.doc.sym_x, self.doc.sym_z) {
            (true, true) => "X+Z",
            (true, false) => "X",
            (false, true) => "Z",
            (false, false) => "Off",
        };
        let l3 = format!(
            "Y-Slice: {} | Sym: {} | AO: {}",
            self.doc.y_slice,
            sym_s,
            if self.doc.ao_shading { "On" } else { "Flat" }
        );
        self.draw_text_fit(surf, Weight::Regular, 12, sc.left + 8, sc.top + 24, sc.width() - 16, &l1, c(p.text), sc);
        self.draw_text_fit(surf, Weight::Regular, 12, sc.left + 8, sc.top + 41, sc.width() - 16, &l2, c(p.muted), sc);
        self.draw_text_fit(surf, Weight::Regular, 12, sc.left + 8, sc.top + 57, sc.width() - 16, &l3, c(p.muted), sc);

        // 2. 4 Showcase Presets
        self.draw_text_fit(surf, Weight::Bold, 12, 680, 158, 192, "SHOWCASE PRESETS", c(p.muted), INSPECTOR_RECT);
        for (i, preset) in Preset::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::preset_rect(i),
                preset.short_label(),
                self.doc.active_preset == preset,
                true,
                self.hover == Some(UiTarget::PresetBtn(i)),
                p,
            );
        }

        // Divider
        surf.fill_rect(Rect::from_xywh(680, 241, 192, 1), c(p.line));

        // 3. Industry Format I/O
        self.draw_text_fit(surf, Weight::Bold, 12, 680, 248, 192, "INDUSTRY FORMATS", c(p.muted), INSPECTOR_RECT);
        let pr = layout::path_input_rect();
        let focused = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(pr, 4, c(p.surface));
        surf.draw_rounded_outline(pr, 4, if focused { c(p.accent) } else { c(p.line) });
        let disp_path = if focused {
            format!("{}|", self.doc.file_path)
        } else {
            self.doc.file_path.clone()
        };
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            pr.left + 6,
            pr.top + (pr.height() - FONT_H) / 2,
            pr.width() - 12,
            &disp_path,
            c(p.text),
            pr,
        );

        self.draw_pill(surf, layout::insp_export_vox_rect(), "Export .vox", false, true, self.hover == Some(UiTarget::InspExportVox), p);
        self.draw_pill(surf, layout::insp_import_vox_rect(), "Import .vox", false, true, self.hover == Some(UiTarget::InspImportVox), p);
        self.draw_pill(surf, layout::insp_export_obj_rect(), "Export .obj", false, true, self.hover == Some(UiTarget::InspExportObj), p);
        self.draw_pill(surf, layout::insp_export_png_rect(), "Render PNG", false, true, self.hover == Some(UiTarget::InspExportPng), p);
        self.draw_pill(surf, layout::insp_save_json_rect(), "Save JSON", false, true, self.hover == Some(UiTarget::InspSaveJson), p);
        self.draw_pill(surf, layout::insp_load_json_rect(), "Load JSON", false, true, self.hover == Some(UiTarget::InspLoadJson), p);

        let ios = layout::io_status_card_rect();
        surf.fill_rounded_rect(ios, 4, c(p.surface));
        surf.draw_rounded_outline(ios, 4, c(p.line));
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            ios.left + 6,
            ios.top + (ios.height() - FONT_H) / 2,
            ios.width() - 12,
            &self.doc.last_io_summary,
            Color::rgb(56, 217, 245),
            ios,
        );

        // 4. Controls Quick Reference Card
        let hc = layout::help_card_rect();
        surf.fill_rounded_rect(hc, 6, c(p.surface));
        surf.draw_rounded_outline(hc, 6, c(p.line));
        self.draw_text_fit(surf, Weight::Bold, 12, hc.left + 8, hc.top + 7, hc.width() - 16, "CONTROLS & KEYS", c(p.text), hc);
        let lines = [
            "LClick: Apply active tool",
            "RClick: Quick Erase voxel",
            "Q / E: Orbit Yaw 45 deg",
            "W / S: Active Y-Slice +/-",
            "A/X/P/B/L/I: Sculpt Tools",
            "M/N: Sym  Ctrl+Z/Y: Undo",
        ];
        for (idx, line) in lines.iter().enumerate() {
            let col = if idx >= 4 { c(p.accent) } else { c(p.muted) };
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                hc.left + 8,
                hc.top + 25 + (idx as i32) * 14,
                hc.width() - 16,
                line,
                col,
                hc,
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
        let sw = self.doc.palette[self.doc.active_swatch];
        let cursor = self.hover_pick.map(|h| (h.x, h.y, h.z)).unwrap_or(self.doc.cursor_voxel);
        let line = format!(
            "{} ({})  |  #{}:{}  |  ({},{},{})  |  {} vox  |  {}",
            self.doc.tool.name(),
            self.doc.tool.shortcut(),
            self.doc.active_swatch + 1,
            sw.name,
            cursor.0,
            cursor.1,
            cursor.2,
            self.doc.cached_voxel_count,
            self.doc.status
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
            STATUS_RECT.width() - 16,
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
        "VoxelCraft",
    ) else {
        return 2;
    };

    // Heap-boxed `App` ensures tiny bare-metal stack footprint (<2 KiB out of 64 KiB)
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut publish_sem = false;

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
                    }
                    redraw = true;
                    publish_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let act_ts = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut sem_log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("voxelcraft"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut sem_log,
                        act_ts,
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
                    let extra: Vec<SemanticLogEntry> = app.doc.sem_log.entries().to_vec();
                    for e in extra {
                        let et = if e.ts_ms == 0 { act_ts } else { e.ts_ms };
                        sem_log.record(
                            et,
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
                    app.doc.sem_log = sem_log;
                    if mutated {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        let lbtn = (p.buttons & MK_LBUTTON) != 0;
                        let rbtn = (p.buttons & MK_RBUTTON) != 0;
                        if lbtn || rbtn {
                            if lbtn && win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if lbtn && win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            match layout::hit_ui(p.x, p.y) {
                                Some(UiTarget::Viewport) => {
                                    app.doc.focus = FocusField::None;
                                    let vx = p.x - VIEWPORT_RECT.left;
                                    let vy = p.y - VIEWPORT_RECT.top;
                                    if app.doc.click_viewport(vx, vy, rbtn && !lbtn) {
                                        app.hover_pick = app.doc.pick_viewport(vx, vy);
                                        let st = app.doc.status.clone();
                                        app.doc.sem_log.log_human(
                                            now_ms(),
                                            NID_VIEWPORT,
                                            if rbtn && !lbtn {
                                                "ui.viewport.erase"
                                            } else {
                                                "ui.viewport.sculpt"
                                            },
                                            "3D Viewport",
                                            &st,
                                        );
                                        redraw = true;
                                        publish_sem = true;
                                    }
                                }
                                Some(target) => {
                                    if target != UiTarget::PathInput {
                                        app.doc.focus = FocusField::None;
                                    }
                                    app.handle_ui_click(target);
                                    redraw = true;
                                    publish_sem = true;
                                }
                                None => {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
                                    publish_sem = true;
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
                        } else {
                            let nh = layout::hit_ui(p.x, p.y);
                            let new_pick = if nh == Some(UiTarget::Viewport) {
                                let vx = p.x - VIEWPORT_RECT.left;
                                let vy = p.y - VIEWPORT_RECT.top;
                                app.doc.pick_viewport(vx, vy)
                            } else {
                                None
                            };
                            if nh != app.hover || new_pick != app.hover_pick {
                                app.hover = nh;
                                app.hover_pick = new_pick;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if VIEWPORT_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.set_zoom(Zoom::X2);
                            } else if p.wheel < 0 {
                                app.doc.set_zoom(Zoom::X1);
                            }
                            let z = app.doc.zoom.label();
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_VIEWPORT,
                                "ui.wheel.zoom",
                                "3D Viewport",
                                z,
                            );
                            redraw = true;
                            publish_sem = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, publish_sem);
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
