//! Native FreeModOS `uitk` Dark-Glass Studio UI for IconStudio Pro (`900x600` at `(60, 44)`).
//! Strictly zero-float, heap-boxed `IconApp`, direct pixel blitting for `< 5ms` redraws,
//! simultaneous 7-size live preview strip, and complete keyboard/pointer/semantic routing.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{pack_pixel, Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::{NativeFs, RgbaImage};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL,
    KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    VK_BACK, VK_ESCAPE, VK_RETURN, WS_VISIBLE,
};

use crate::engine::IconDocument;
use crate::layout::{
    self, UiTarget, CANVAS_RECT, CANVAS_ZOOM, CENTER_PANEL_RECT, LEFT_RAIL_RECT, PREVIEW_128_RECT,
    PREVIEW_256_RECT, PREVIEW_STRIP_RECT, RIGHT_PANEL_RECT, SMALL_PREVIEW_SLOTS, STATUS_RECT,
    TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    palette_name, palette_rgb, BgPreset, EmblemKind, FocusField, MaskShape, Tool, BACKDROP_THEMES,
    CANVAS_SIZE, PALETTE_COUNT,
};
use crate::render_icon::render_native_icon;
use crate::semantic::{
    self, merge_semantic_log, NID_APP_CTL, NID_BADGE, NID_BG_PRESET_BASE, NID_BORDER,
    NID_BRUSH_SIZE_BASE, NID_CANVAS, NID_CLEAR, NID_DEMO, NID_EMBLEM_BASE, NID_EXPORT_ICNS,
    NID_EXPORT_ICO, NID_EXPORT_PACK, NID_EXPORT_PNG256, NID_EXPORT_SVG, NID_FILL_SHAPES,
    NID_FLIP_H, NID_FLIP_V, NID_GRID, NID_LOAD, NID_MASK_BASE, NID_NEW, NID_PATH_INPUT, NID_REDO,
    NID_ROT_90, NID_SAVE, NID_SET_BG_PRIMARY, NID_SET_BG_SECONDARY, NID_SHADOW, NID_SWAP_BG,
    NID_SWATCH_BASE, NID_SYM_X, NID_SYM_Y, NID_THEME_CYCLE, NID_TOOL_BASE, NID_UNDO,
};

const BRUSH_SIZES: [u32; 3] = [1, 2, 4];

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn blend_over_checker(px: u32, checker_light: bool) -> (u8, u8, u8) {
    let bg = if checker_light { 50u32 } else { 34u32 };
    let (r, g, b, a) = RgbaImage::unpack(px);
    if a == 255 {
        return (r, g, b);
    }
    if a == 0 {
        let v = bg as u8;
        return (v, v, v);
    }
    let a32 = a as u32;
    let inv = 255 - a32;
    let or = ((r as u32) * a32 + bg * inv + 127) / 255;
    let og = ((g as u32) * a32 + bg * inv + 127) / 255;
    let ob = ((b as u32) * a32 + bg * inv + 127) / 255;
    (or as u8, og as u8, ob as u8)
}

/// Fast direct 1:1 blit of an `RgbaImage` onto `surf` over a crisp transparency checkerboard.
fn blit_rgba_1to1(surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst_x: i32, dst_y: i32, check_sz: i32) {
    let sw = surf.width as i32;
    let sh = surf.height as i32;
    let stride = surf.stride;
    let fmt = surf.format;
    let iw = img.width as i32;
    let ih = img.height as i32;
    let chk = check_sz.max(2);

    for y in 0..ih {
        let sy = dst_y + y;
        if sy < 0 || sy >= sh {
            continue;
        }
        let row_off = (sy as usize) * stride;
        let img_row = (y as usize) * (img.width as usize);
        let cy = (y / chk) & 1;
        for x in 0..iw {
            let sx = dst_x + x;
            if sx < 0 || sx >= sw {
                continue;
            }
            let light = (((x / chk) & 1) ^ cy) == 0;
            let (r, g, b) = blend_over_checker(img.pixels[img_row + x as usize], light);
            let packed = pack_pixel(fmt, r, g, b).to_le_bytes();
            let off = row_off + (sx as usize) * 4;
            surf.data[off..off + 4].copy_from_slice(&packed);
        }
    }
}

/// Fast direct 6x zoomed blit of the 64x64 master canvas with optional crisp pixel grid.
fn blit_master_canvas(
    surf: &mut SurfaceMut<'_>,
    img: &RgbaImage,
    origin_x: i32,
    origin_y: i32,
    grid_enabled: bool,
) {
    let sw = surf.width as i32;
    let sh = surf.height as i32;
    let stride = surf.stride;
    let fmt = surf.format;
    let grid_packed = pack_pixel(fmt, 78, 92, 118).to_le_bytes();

    for py in 0..(CANVAS_SIZE as i32) {
        let img_row = (py as usize) * (img.width as usize);
        let base_sy = origin_y + py * CANVAS_ZOOM;
        for px in 0..(CANVAS_SIZE as i32) {
            let src = img.pixels[img_row + px as usize];
            let base_sx = origin_x + px * CANVAS_ZOOM;
            let light = ((px ^ py) & 1) == 0;
            let (r, g, b) = blend_over_checker(src, light);
            let packed = pack_pixel(fmt, r, g, b).to_le_bytes();

            for dy in 0..CANVAS_ZOOM {
                let sy = base_sy + dy;
                if sy < 0 || sy >= sh {
                    continue;
                }
                let row_off = (sy as usize) * stride;
                let on_grid_y = grid_enabled && dy == CANVAS_ZOOM - 1;
                for dx in 0..CANVAS_ZOOM {
                    let sx = base_sx + dx;
                    if sx < 0 || sx >= sw {
                        continue;
                    }
                    let off = row_off + (sx as usize) * 4;
                    let on_grid_x = grid_enabled && dx == CANVAS_ZOOM - 1;
                    if on_grid_x || on_grid_y {
                        // Subtle blended grid line
                        let gr = ((r as u32) * 3 + 78) / 4;
                        let gg = ((g as u32) * 3 + 92) / 4;
                        let gb = ((b as u32) * 3 + 118) / 4;
                        let gp = if (src >> 24) == 0 {
                            grid_packed
                        } else {
                            pack_pixel(fmt, gr as u8, gg as u8, gb as u8).to_le_bytes()
                        };
                        surf.data[off..off + 4].copy_from_slice(&gp);
                    } else {
                        surf.data[off..off + 4].copy_from_slice(&packed);
                    }
                }
            }
        }
    }
}

pub struct IconApp {
    doc: IconDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl IconApp {
    pub fn new_boxed() -> Box<Self> {
        Box::new(Self {
            doc: IconDocument::new_at(now_ms()),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        })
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
            "iconstudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn log_human_target(&mut self, target: UiTarget, ts: u64) {
        let (nid, verb, label) = match target {
            UiTarget::NewIcon => (NID_NEW, "click", "New Blank Icon"),
            UiTarget::DemoReset => (NID_DEMO, "click", "Reset Showcase Demo"),
            UiTarget::SaveProj => (NID_SAVE, "click", "Save Project"),
            UiTarget::LoadProj => (NID_LOAD, "click", "Load Project"),
            UiTarget::ExportIco => (NID_EXPORT_ICO, "click", "Export ICO"),
            UiTarget::ExportIcns => (NID_EXPORT_ICNS, "click", "Export ICNS"),
            UiTarget::ExportSvg => (NID_EXPORT_SVG, "click", "Export SVG"),
            UiTarget::ExportPng256 => (NID_EXPORT_PNG256, "click", "Export PNG256"),
            UiTarget::ExportPngPack => (NID_EXPORT_PACK, "click", "Export PNG Pack"),
            UiTarget::Undo => (NID_UNDO, "click", "Undo"),
            UiTarget::Redo => (NID_REDO, "click", "Redo"),
            UiTarget::ClearCanvas => (NID_CLEAR, "click", "Clear Artwork"),
            UiTarget::GridToggle => (NID_GRID, "toggle", "Pixel Grid"),
            UiTarget::SymXToggle => (NID_SYM_X, "toggle", "Symmetry X"),
            UiTarget::SymYToggle => (NID_SYM_Y, "toggle", "Symmetry Y"),
            UiTarget::FillToggle => (NID_FILL_SHAPES, "toggle", "Fill Shapes"),
            UiTarget::BadgeToggle => (NID_BADGE, "toggle", "Accent Badge"),
            UiTarget::Tool(i) => (NID_TOOL_BASE + i as u32, "select", "Tool"),
            UiTarget::BrushSize(i) => (NID_BRUSH_SIZE_BASE + i as u32, "select", "Brush Size"),
            UiTarget::Swatch(i) => (NID_SWATCH_BASE + i as u32, "select", "Swatch"),
            UiTarget::Emblem(i) => (NID_EMBLEM_BASE + i as u32, "stamp", "Emblem"),
            UiTarget::FlipH => (NID_FLIP_H, "click", "Flip Horizontal"),
            UiTarget::FlipV => (NID_FLIP_V, "click", "Flip Vertical"),
            UiTarget::Rot90 => (NID_ROT_90, "click", "Rotate 90 CW"),
            UiTarget::SwapBg => (NID_SWAP_BG, "click", "Swap Backdrop"),
            UiTarget::PathInput => (NID_PATH_INPUT, "focus", "Project Path"),
            UiTarget::Mask(i) => (NID_MASK_BASE + i as u32, "select", "Mask"),
            UiTarget::BgPreset(i) => (NID_BG_PRESET_BASE + i as u32, "select", "Backdrop"),
            UiTarget::BorderToggle => (NID_BORDER, "toggle", "Border"),
            UiTarget::ShadowToggle => (NID_SHADOW, "toggle", "Shadow"),
            UiTarget::ThemeCycle => (NID_THEME_CYCLE, "click", "Backdrop Theme"),
            UiTarget::SetBgPrimary => (NID_SET_BG_PRIMARY, "click", "BG Primary"),
            UiTarget::SetBgSecondary => (NID_SET_BG_SECONDARY, "click", "BG Accent"),
            UiTarget::Canvas => (NID_CANVAS, "draw", "Canvas"),
        };
        let detail = self.doc.status.clone();
        self.doc.sem_log.log_human(ts, nid, verb, label, &detail);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        if self.win_drag.is_some() {
            return CURSOR_SIZEALL;
        }
        match layout::hit_ui(x, y) {
            Some(UiTarget::Canvas) => CURSOR_CROSS,
            Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        self.doc.set_clock_ms(ts);
        self.doc.set_io_actor(LogActor::Human);
        match target {
            UiTarget::NewIcon => self.doc.new_blank_icon(),
            UiTarget::DemoReset => self.doc.reset_showcase_demo(),
            UiTarget::SaveProj => {
                if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
            }
            UiTarget::LoadProj => {
                if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
            }
            UiTarget::ExportIco => {
                if let Err(e) = self.doc.export_ico_to_fs(&mut self.fs) {
                    self.doc.status = format!("ICO export failed: {e}");
                }
            }
            UiTarget::ExportIcns => {
                if let Err(e) = self.doc.export_icns_to_fs(&mut self.fs) {
                    self.doc.status = format!("ICNS export failed: {e}");
                }
            }
            UiTarget::ExportSvg => {
                if let Err(e) = self.doc.export_svg_to_fs(&mut self.fs) {
                    self.doc.status = format!("SVG export failed: {e}");
                }
            }
            UiTarget::ExportPng256 => {
                if let Err(e) = self.doc.export_png256_to_fs(&mut self.fs) {
                    self.doc.status = format!("PNG export failed: {e}");
                }
            }
            UiTarget::ExportPngPack => {
                if let Err(e) = self.doc.export_png_pack_to_fs(&mut self.fs) {
                    self.doc.status = format!("PNG pack failed: {e}");
                }
            }
            UiTarget::Undo => {
                self.doc.undo();
            }
            UiTarget::Redo => {
                self.doc.redo();
            }
            UiTarget::ClearCanvas => self.doc.clear_canvas_layer(),
            UiTarget::GridToggle => self.doc.toggle_grid(),
            UiTarget::SymXToggle => self.doc.toggle_sym_x(),
            UiTarget::SymYToggle => self.doc.toggle_sym_y(),
            UiTarget::FillToggle => self.doc.toggle_fill_shapes(),
            UiTarget::BadgeToggle => self.doc.toggle_badge(),
            UiTarget::Tool(i) => self.doc.set_tool(Tool::from_index(i)),
            UiTarget::BrushSize(i) => self.doc.set_brush_size(BRUSH_SIZES[i % BRUSH_SIZES.len()]),
            UiTarget::Swatch(i) => self.doc.set_swatch(i),
            UiTarget::Emblem(i) => self.doc.stamp_emblem_kind(EmblemKind::from_index(i)),
            UiTarget::FlipH => self.doc.flip_horizontal(),
            UiTarget::FlipV => self.doc.flip_vertical(),
            UiTarget::Rot90 => self.doc.rotate_90_cw(),
            UiTarget::SwapBg => self.doc.swap_backdrop_colors(),
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.status = String::from("Editing project path — press Enter to save");
            }
            UiTarget::Mask(i) => self.doc.set_mask(MaskShape::from_index(i)),
            UiTarget::BgPreset(i) => self.doc.set_bg_preset(BgPreset::from_index(i)),
            UiTarget::BorderToggle => self.doc.toggle_border(),
            UiTarget::ShadowToggle => self.doc.toggle_shadow(),
            UiTarget::ThemeCycle => self.doc.cycle_backdrop_theme(),
            UiTarget::SetBgPrimary => self.doc.apply_swatch_to_bg_primary(),
            UiTarget::SetBgSecondary => self.doc.apply_swatch_to_bg_secondary(),
            UiTarget::Canvas => {}
        }
        self.log_human_target(target, ts);
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        self.doc.set_clock_ms(ts);
        self.doc.set_io_actor(LogActor::Human);
        let ctrl = (mods & MOD_CTRL) != 0;

        if self.doc.focus == FocusField::FilePath && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::Canvas;
                    return true;
                }
                VK_RETURN => {
                    if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                        self.doc.status = format!("Save failed: {e}");
                    }
                    let path = self.doc.file_path.clone();
                    self.doc
                        .sem_log
                        .log_human(ts, NID_PATH_INPUT, "path.save", "Project Path", &path);
                    self.doc.focus = FocusField::Canvas;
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
                        if self.doc.file_path.len() < 90 {
                            self.doc.file_path.push(ch);
                        }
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
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_UNDO, "shortcut", "Ctrl+Z", "Undo");
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_REDO, "shortcut", "Ctrl+Y", "Redo");
                        }
                        return ok;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, NID_SAVE, "shortcut", "Ctrl+S", "Save");
                        return true;
                    }
                    b'e' => {
                        if let Err(e) = self.doc.export_ico_to_fs(&mut self.fs) {
                            self.doc.status = format!("ICO export failed: {e}");
                        }
                        self.doc
                            .sem_log
                            .log_human(ts, NID_EXPORT_ICO, "shortcut", "Ctrl+E", "Export ICO");
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        if vk == VK_ESCAPE {
            self.doc.drag = None;
            return true;
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'b' => {
                    self.doc.set_tool(Tool::Brush);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE, "shortcut", "B", "Brush");
                    return true;
                }
                b'e' => {
                    self.doc.set_tool(Tool::Eraser);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 1, "shortcut", "E", "Eraser");
                    return true;
                }
                b'g' => {
                    self.doc.set_tool(Tool::FloodFill);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 2, "shortcut", "G", "Flood Fill");
                    return true;
                }
                b'l' => {
                    self.doc.set_tool(Tool::Line);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 3, "shortcut", "L", "Line");
                    return true;
                }
                b'r' => {
                    self.doc.set_tool(Tool::Rect);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 4, "shortcut", "R", "Rect");
                    return true;
                }
                b'o' => {
                    self.doc.set_tool(Tool::Ellipse);
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 5, "shortcut", "O", "Ellipse");
                    return true;
                }
                b'1' => {
                    self.doc.set_brush_size(1);
                    self.doc.sem_log.log_human(ts, NID_BRUSH_SIZE_BASE, "shortcut", "1", "1px");
                    return true;
                }
                b'2' => {
                    self.doc.set_brush_size(2);
                    self.doc.sem_log.log_human(ts, NID_BRUSH_SIZE_BASE + 1, "shortcut", "2", "2px");
                    return true;
                }
                b'4' => {
                    self.doc.set_brush_size(4);
                    self.doc.sem_log.log_human(ts, NID_BRUSH_SIZE_BASE + 2, "shortcut", "4", "4px");
                    return true;
                }
                b'x' => {
                    self.doc.toggle_sym_x();
                    self.doc.sem_log.log_human(ts, NID_SYM_X, "shortcut", "X", "Symmetry X");
                    return true;
                }
                b'y' => {
                    self.doc.toggle_sym_y();
                    self.doc.sem_log.log_human(ts, NID_SYM_Y, "shortcut", "Y", "Symmetry Y");
                    return true;
                }
                b'#' => {
                    self.doc.toggle_grid();
                    self.doc.sem_log.log_human(ts, NID_GRID, "shortcut", "#", "Grid");
                    return true;
                }
                _ => {}
            }
        }
        false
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
        let tw = fonts::text_width(Weight::Regular, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, label, ink, rect);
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
        let tw = fonts::text_width(Weight::Bold, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tx,
            ty,
            label,
            Color::rgb(255, 255, 255),
            rect,
        );
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        self.doc.refresh_previews();
        let theme_snap = desktop_theme();
        let p = theme_snap.palette();

        let mut surf = client.surface_mut(win);
        widgets::draw_window_frame(&mut surf, &self.font, "IconStudio Pro", win.active, true);

        // Backdrop fill inside window frame
        surf.fill_rect(Rect::from_xywh(1, 28, WIN_W - 2, WIN_H - 29), c(p.inset));

        self.draw_toolbar(&mut surf, p);
        self.draw_left_rail(&mut surf, p);
        self.draw_center_canvas(&mut surf, p);
        self.draw_right_panel(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(TOOLBAR_RECT, 5, c(p.bar));
        surf.draw_rounded_outline(TOOLBAR_RECT, 5, c(p.line));

        self.draw_pill(surf, layout::new_btn_rect(), "New", false, true, self.hover == Some(UiTarget::NewIcon), p);
        self.draw_pill(surf, layout::demo_btn_rect(), "Demo", false, true, self.hover == Some(UiTarget::DemoReset), p);
        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), p);

        surf.fill_rect(Rect::from_xywh(199, 37, 1, 20), c(p.line));

        self.draw_accent_pill(surf, layout::export_ico_rect(), ".ICO", Color::rgb(79, 70, 229), self.hover == Some(UiTarget::ExportIco), p);
        self.draw_accent_pill(surf, layout::export_icns_rect(), ".ICNS", Color::rgb(13, 148, 136), self.hover == Some(UiTarget::ExportIcns), p);
        self.draw_pill(surf, layout::export_svg_rect(), ".SVG", false, true, self.hover == Some(UiTarget::ExportSvg), p);
        self.draw_pill(surf, layout::export_png256_rect(), "PNG256", false, true, self.hover == Some(UiTarget::ExportPng256), p);
        self.draw_pill(surf, layout::export_pack_rect(), "Pack", false, true, self.hover == Some(UiTarget::ExportPngPack), p);

        surf.fill_rect(Rect::from_xywh(469, 37, 1, 20), c(p.line));

        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);
        self.draw_pill(surf, layout::clear_rect(), "Clear", false, true, self.hover == Some(UiTarget::ClearCanvas), p);

        surf.fill_rect(Rect::from_xywh(623, 37, 1, 20), c(p.line));

        self.draw_pill(surf, layout::grid_rect(), "Grid", self.doc.grid_enabled, true, self.hover == Some(UiTarget::GridToggle), p);
        self.draw_pill(surf, layout::sym_x_rect(), "SymX", self.doc.sym_x, true, self.hover == Some(UiTarget::SymXToggle), p);
        self.draw_pill(surf, layout::sym_y_rect(), "SymY", self.doc.sym_y, true, self.hover == Some(UiTarget::SymYToggle), p);
        self.draw_pill(surf, layout::fill_rect(), "Fill", self.doc.fill_shapes, true, self.hover == Some(UiTarget::FillToggle), p);
        self.draw_pill(surf, layout::badge_rect(), "Badge", self.doc.badge_enabled, true, self.hover == Some(UiTarget::BadgeToggle), p);
    }

    fn draw_left_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(LEFT_RAIL_RECT, 6, c(p.bar));
        surf.draw_rounded_outline(LEFT_RAIL_RECT, 6, c(p.line));

        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 14, 72, "TOOLS & BRUSH", c(p.muted), LEFT_RAIL_RECT);
        for (i, tool) in Tool::ALL.iter().copied().enumerate() {
            let lbl = format!("{} ({})", tool.short_label(), tool.shortcut());
            self.draw_pill(
                surf,
                layout::tool_rect(i),
                &lbl,
                self.doc.tool == tool,
                true,
                self.hover == Some(UiTarget::Tool(i)),
                p,
            );
        }

        for (i, &sz) in BRUSH_SIZES.iter().enumerate() {
            let lbl = format!("{sz}px");
            self.draw_pill(
                surf,
                layout::brush_size_rect(i),
                &lbl,
                self.doc.brush_size == sz,
                true,
                self.hover == Some(UiTarget::BrushSize(i)),
                p,
            );
        }

        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 14, 200, "16-COLOR PALETTE", c(p.muted), LEFT_RAIL_RECT);
        for i in 0..PALETTE_COUNT {
            let r = layout::swatch_rect(i);
            let rgb = palette_rgb(i);
            let selected = self.doc.swatch_idx == i;
            let hovered = self.hover == Some(UiTarget::Swatch(i));
            surf.fill_rounded_rect(r, 4, c(rgb));
            if selected {
                surf.draw_rounded_outline(r, 4, Color::rgb(255, 255, 255));
                surf.draw_rect_outline(
                    Rect::new(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1),
                    c(p.accent),
                    1,
                );
            } else if hovered {
                surf.draw_rounded_outline(r, 4, c(p.accent));
            } else {
                surf.draw_rounded_outline(r, 4, c(p.line));
            }
        }

        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 14, 314, "EMBLEM STAMPS (10)", c(p.muted), LEFT_RAIL_RECT);
        for (i, kind) in EmblemKind::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::emblem_rect(i),
                kind.label(),
                self.doc.last_emblem == Some(kind),
                true,
                self.hover == Some(UiTarget::Emblem(i)),
                p,
            );
        }

        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 14, 464, "TRANSFORM", c(p.muted), LEFT_RAIL_RECT);
        self.draw_pill(surf, layout::flip_h_rect(), "Flip H", false, true, self.hover == Some(UiTarget::FlipH), p);
        self.draw_pill(surf, layout::flip_v_rect(), "Flip V", false, true, self.hover == Some(UiTarget::FlipV), p);
        self.draw_pill(surf, layout::rot90_rect(), "Rot 90", false, true, self.hover == Some(UiTarget::Rot90), p);
        self.draw_pill(surf, layout::swap_bg_rect(), "Swap BG", false, true, self.hover == Some(UiTarget::SwapBg), p);

        // Active color chip preview strip at bottom of left rail
        let chip_box = Rect::from_xywh(12, 538, 160, 22);
        surf.fill_rounded_rect(chip_box, 4, c(p.surface));
        surf.draw_rounded_outline(chip_box, 4, c(p.line));
        surf.fill_rounded_rect(Rect::from_xywh(16, 542, 16, 14), 3, c(palette_rgb(self.doc.swatch_idx)));
        let ink_txt = format!("{}", palette_name(self.doc.swatch_idx));
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, 38, 542, &ink_txt, c(p.text), chip_box);
    }

    fn draw_center_canvas(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(CENTER_PANEL_RECT, 6, c(p.bar));
        surf.draw_rounded_outline(CENTER_PANEL_RECT, 6, c(p.line));

        let header = format!(
            "64x64 Master Canvas — {} | {}",
            self.doc.mask.short_label(),
            self.doc.bg_preset.label()
        );
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 198, 74, &header, c(p.text), CENTER_PANEL_RECT);

        // Render live drag preview if dragging Line/Rect/Ellipse, else cached 64x64 master
        let frame_rect = Rect::new(
            CANVAS_RECT.left - 2,
            CANVAS_RECT.top - 2,
            CANVAS_RECT.right + 2,
            CANVAS_RECT.bottom + 2,
        );
        surf.draw_rect_outline(frame_rect, c(p.accent), 2);

        if let Some(preview_canvas) = self.doc.canvas_with_drag_preview() {
            let tmp_img = render_native_icon(&preview_canvas, &self.doc.style(), CANVAS_SIZE);
            blit_master_canvas(surf, &tmp_img, CANVAS_RECT.left, CANVAS_RECT.top, self.doc.grid_enabled);
        } else {
            blit_master_canvas(
                surf,
                &self.doc.previews.img_64,
                CANVAS_RECT.left,
                CANVAS_RECT.top,
                self.doc.grid_enabled,
            );
        }

        // Symmetry guide axes over the 64x64 canvas
        if self.doc.sym_x {
            let mx = CANVAS_RECT.left + 32 * CANVAS_ZOOM;
            surf.fill_rect(Rect::from_xywh(mx, CANVAS_RECT.top, 1, CANVAS_RECT.height()), Color::rgb(56, 189, 248));
        }
        if self.doc.sym_y {
            let my = CANVAS_RECT.top + 32 * CANVAS_ZOOM;
            surf.fill_rect(Rect::from_xywh(CANVAS_RECT.left, my, CANVAS_RECT.width(), 1), Color::rgb(244, 63, 94));
        }

        // Crisp hovered pixel reticle when cursor is over canvas
        if self.hover == Some(UiTarget::Canvas) {
            let (cx, cy) = self.doc.cursor_px;
            let sz = (self.doc.brush_size.clamp(1, 4) as i32) * CANVAS_ZOOM;
            let half = (self.doc.brush_size as i32 / 2) * CANVAS_ZOOM;
            let rx = (CANVAS_RECT.left + cx * CANVAS_ZOOM - half).max(CANVAS_RECT.left);
            let ry = (CANVAS_RECT.top + cy * CANVAS_ZOOM - half).max(CANVAS_RECT.top);
            let rw = sz.min(CANVAS_RECT.right - rx);
            let rh = sz.min(CANVAS_RECT.bottom - ry);
            if rw > 0 && rh > 0 {
                surf.draw_rect_outline(Rect::from_xywh(rx, ry, rw, rh), Color::rgb(250, 204, 21), 1);
            }
        }

        // Project & Export File Path Textbox
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            198,
            488,
            "PROJECT / EXPORT BASE PATH (Enter to Save .icon.json)",
            c(p.muted),
            CENTER_PANEL_RECT,
        );
        widgets::draw_text_input(
            surf,
            &self.font,
            layout::path_input_rect(),
            &self.doc.file_path,
            self.doc.focus == FocusField::FilePath,
        );

        let meta = format!(
            "Cursor: ({},{})  |  Art px: {}  |  Undo/Redo: {}/{}  |  Last: {}",
            self.doc.cursor_px.0,
            self.doc.cursor_px.1,
            self.doc.canvas.non_transparent_count(),
            self.doc.undo_stack.len(),
            self.doc.redo_stack.len(),
            self.doc.last_export
        );
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, 198, 540, &meta, c(p.muted), CENTER_PANEL_RECT);
    }

    fn draw_right_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(RIGHT_PANEL_RECT, 6, c(p.bar));
        surf.draw_rounded_outline(RIGHT_PANEL_RECT, 6, c(p.line));

        // 1. Live Simultaneous 7-Size Preview Strip
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            606,
            72,
            "LIVE MULTI-SIZE PREVIEW (16..256px)",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );
        surf.fill_rounded_rect(PREVIEW_STRIP_RECT, 5, Color::rgb(15, 23, 42));
        surf.draw_rounded_outline(PREVIEW_STRIP_RECT, 5, c(p.line));

        // Row 1: 16, 24, 32, 48, 64 native 1:1 previews
        for &(sz, x, y) in &SMALL_PREVIEW_SLOTS {
            if let Some(img) = self.doc.previews.small_preview(sz) {
                let frame = Rect::from_xywh(x - 1, y - 1, sz as i32 + 2, sz as i32 + 2);
                surf.draw_rect_outline(frame, Color::rgb(51, 65, 85), 1);
                blit_rgba_1to1(surf, img, x, y, 4);
                let lbl = format!("{sz}");
                let tw = fonts::text_width(Weight::Regular, 10, &lbl);
                let lx = x + ((sz as i32 - tw) / 2);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    10,
                    lx,
                    161,
                    &lbl,
                    Color::rgb(148, 163, 184),
                    PREVIEW_STRIP_RECT,
                );
            }
        }

        // Row 2: 128x128 native (ic07) & 256x256 HiDPI 2x (ICO + ic08) side-by-side
        surf.draw_rect_outline(
            Rect::new(
                PREVIEW_128_RECT.left - 1,
                PREVIEW_128_RECT.top - 1,
                PREVIEW_128_RECT.right + 1,
                PREVIEW_128_RECT.bottom + 1,
            ),
            Color::rgb(51, 65, 85),
            1,
        );
        blit_rgba_1to1(surf, &self.doc.previews.img_128, PREVIEW_128_RECT.left, PREVIEW_128_RECT.top, 8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            632,
            315,
            "128x128 (ic07)",
            Color::rgb(148, 163, 184),
            PREVIEW_STRIP_RECT,
        );

        surf.draw_rect_outline(
            Rect::new(
                PREVIEW_256_RECT.left - 1,
                PREVIEW_256_RECT.top - 1,
                PREVIEW_256_RECT.right + 1,
                PREVIEW_256_RECT.bottom + 1,
            ),
            c(p.accent),
            1,
        );
        blit_rgba_1to1(surf, &self.doc.previews.img_128, PREVIEW_256_RECT.left, PREVIEW_256_RECT.top, 8);
        // Subtle crisp "2x" HiDPI pill badge in corner of 256px preview card
        let pill = Rect::from_xywh(842, 188, 34, 15);
        surf.fill_rounded_rect(pill, 3, Color::rgb(79, 70, 229));
        fonts::draw_text(surf, &self.font, Weight::Bold, 10, 847, 188, "256", Color::rgb(255, 255, 255), pill);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            760,
            315,
            "256x256 (HiDPI 2x)",
            Color::rgb(148, 163, 184),
            PREVIEW_STRIP_RECT,
        );

        // 2. Platform Mask Shapes (5)
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 606, 338, "PLATFORM MASK SHAPE", c(p.muted), RIGHT_PANEL_RECT);
        for (i, mask) in MaskShape::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::mask_rect(i),
                mask.short_label(),
                self.doc.mask == mask,
                true,
                self.hover == Some(UiTarget::Mask(i)),
                p,
            );
        }

        // 3. Background Presets (4)
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 606, 412, "BACKGROUND PRESET", c(p.muted), RIGHT_PANEL_RECT);
        for (i, preset) in BgPreset::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::bg_preset_rect(i),
                preset.label(),
                self.doc.bg_preset == preset,
                true,
                self.hover == Some(UiTarget::BgPreset(i)),
                p,
            );
        }

        // 4. Effects & Backdrop Colors
        let theme_name = BACKDROP_THEMES[self.doc.theme_idx].0;
        let fx_hdr = format!("EFFECTS & BACKDROP ({theme_name})");
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 606, 488, &fx_hdr, c(p.muted), RIGHT_PANEL_RECT);

        self.draw_pill(
            surf,
            layout::border_toggle_rect(),
            if self.doc.border_enabled { "Border: ON" } else { "Border: OFF" },
            self.doc.border_enabled,
            true,
            self.hover == Some(UiTarget::BorderToggle),
            p,
        );
        self.draw_pill(
            surf,
            layout::shadow_toggle_rect(),
            if self.doc.shadow_enabled { "Shadow: ON" } else { "Shadow: OFF" },
            self.doc.shadow_enabled,
            true,
            self.hover == Some(UiTarget::ShadowToggle),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::theme_cycle_rect(),
            "Next Theme",
            Color::rgb(99, 102, 241),
            self.hover == Some(UiTarget::ThemeCycle),
            p,
        );

        // Backdrop color assignment buttons with live color chips
        let r1 = layout::set_bg_primary_rect();
        self.draw_pill(surf, r1, "   Set BG Primary", false, true, self.hover == Some(UiTarget::SetBgPrimary), p);
        surf.fill_rounded_rect(Rect::from_xywh(r1.left + 6, r1.top + 5, 14, 14), 3, c(self.doc.bg_primary));
        surf.draw_rounded_outline(Rect::from_xywh(r1.left + 6, r1.top + 5, 14, 14), 3, Color::rgb(255, 255, 255));

        let r2 = layout::set_bg_secondary_rect();
        self.draw_pill(surf, r2, "   Set BG Accent", false, true, self.hover == Some(UiTarget::SetBgSecondary), p);
        surf.fill_rounded_rect(Rect::from_xywh(r2.left + 6, r2.top + 5, 14, 14), 3, c(self.doc.bg_secondary));
        surf.draw_rounded_outline(Rect::from_xywh(r2.left + 6, r2.top + 5, 14, 14), 3, Color::rgb(255, 255, 255));
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(STATUS_RECT, 4, c(p.bar));
        surf.draw_rounded_outline(STATUS_RECT, 4, c(p.line));
        let line = format!(
            "Tool: {} ({}px)  |  Mask: {}  |  Sym: {}/{}  |  {}",
            self.doc.tool.name(),
            self.doc.brush_size,
            self.doc.mask.short_label(),
            if self.doc.sym_x { "X" } else { "-" },
            if self.doc.sym_y { "Y" } else { "-" },
            self.doc.status
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            14,
            STATUS_RECT.top + 4,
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
        "IconStudio Pro",
    ) else {
        return 2;
    };

    let mut app = IconApp::new_boxed();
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
                        app.doc.drag = None;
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
                    app.doc.set_clock_ms(ts);
                    app.doc.set_io_actor(LogActor::Agent);
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let act_id = act.act_id;
                    let mut dispatch_log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("iconstudio"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut dispatch_log,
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
                    let inner_log = core::mem::replace(&mut app.doc.sem_log, dispatch_log);
                    merge_semantic_log(&mut app.doc.sem_log, &inner_log, act_id);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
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
                            match layout::hit_ui(p.x, p.y) {
                                Some(UiTarget::Canvas) => {
                                    if let Some((px, py)) = layout::canvas_pixel_at(p.x, p.y) {
                                        let ts = now_ms();
                                        let is_fill = app.doc.tool == Tool::FloodFill;
                                        app.doc.begin_canvas_press(px, py);
                                        if is_fill {
                                            app.doc.sem_log.log_human(
                                                ts,
                                                NID_CANVAS,
                                                "draw.flood",
                                                "64x64 Canvas",
                                                &format!("({px},{py})"),
                                            );
                                        }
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
                                    app.doc.focus = FocusField::Canvas;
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
                        } else if app.doc.drag.is_some() {
                            if let Some((px, py)) = layout::canvas_pixel_at(p.x, p.y) {
                                if app.doc.update_canvas_drag(px, py) {
                                    redraw = true;
                                }
                            }
                        } else {
                            let nh = layout::hit_ui(p.x, p.y);
                            if let Some((px, py)) = layout::canvas_pixel_at(p.x, p.y) {
                                if app.doc.cursor_px != (px, py) {
                                    app.doc.cursor_px = (px, py);
                                    redraw = true;
                                }
                            }
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.doc.drag.is_some() && app.doc.finish_canvas_drag() {
                            let detail = app.doc.status.clone();
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_CANVAS,
                                "draw.commit",
                                "64x64 Canvas",
                                &detail,
                            );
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
