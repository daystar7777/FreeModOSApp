//! InkStudio Pro — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! stack safety, cached composite ultra-fast blit (<2ms), symmetry guides, rulers,
//! zero text clipping (`fonts::text_width` truncation), and OS-native Semantic UI.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::{pack_pixel, Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::{NativeFs, RgbaImage};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MK_RBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_ESCAPE, VK_RETURN, WS_VISIBLE,
};

use crate::engine::{now_ms, InkDocument, MAX_UNDO};
use crate::layout::{
    self, UiTarget, CANVAS_RECT, LEFT_RAIL_RECT, LEFT_RULER_RECT, RIGHT_RAIL_RECT, STATUS_RECT,
    TOOLBAR_RECT, TOP_RULER_RECT, VIEWPORT_FOOTER_RECT, VIEWPORT_HUD_RECT, VIEWPORT_RECT, WIN_H,
    WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    div255, BrushKind, FocusField, PanelPreset, SymmetryMode, CANVAS_H, CANVAS_W, LAYER_COLOR,
    LAYER_COUNT, LAYER_INK, LAYER_PAPER, LAYER_SKETCH, MAX_BRUSH_OPACITY, MAX_BRUSH_SIZE,
    MAX_STABILIZER, MIN_BRUSH_OPACITY, MIN_BRUSH_SIZE, PALETTE_SLOTS,
};
use crate::semantic::{
    self, NID_BRUSH_BASE, NID_CANVAS, NID_CLEAR_LAYER, NID_EXPORT_BMP, NID_EXPORT_PDF,
    NID_EXPORT_PNG, NID_FLIP_H, NID_IMPORT_PNG, NID_LAYER_BLEND_BASE, NID_LAYER_OPACITY_BASE,
    NID_LAYER_SEL_BASE, NID_LAYER_VIS_BASE, NID_LOAD, NID_NEW, NID_OPACITY_DEC, NID_OPACITY_INC,
    NID_OPACITY_SLIDER, NID_PANEL_BASE, NID_PATH_INPUT, NID_REDO, NID_RELOAD_DEMO, NID_SAVE,
    NID_SIZE_DEC, NID_SIZE_INC, NID_SIZE_SLIDER, NID_STAB_BASE, NID_SWATCH_BASE, NID_SWAP_COLOR,
    NID_SYM_MIRROR, NID_SYM_OFF, NID_SYM_RADIAL, NID_TONE_PATTERN, NID_UNDO,
};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Measure with `uitk::fonts::text_width` and cleanly truncate with `..` so text NEVER overflows.
fn fit_text(text: &str, weight: Weight, px: u16, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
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
    let budget = max_w - ell_w;
    let mut out = String::new();
    for ch in text.chars() {
        let prev_len = out.len();
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.truncate(prev_len);
            break;
        }
    }
    out.push_str(ell);
    out
}

pub struct App {
    doc: InkDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    hover_canvas: Option<(i32, i32)>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: InkDocument::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            hover_canvas: None,
            win_drag: None,
            semantic_hash: 0,
        }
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
            "inkstudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn handle_ui_click(&mut self, target: UiTarget, click_x: i32, secondary: bool) {
        let ts = now_ms();
        match target {
            UiTarget::NewPage => {
                self.doc.new_blank_page();
                self.doc.sem_log.log_human(ts, NID_NEW, "new", "page", "blank");
            }
            UiTarget::SaveProj => {
                self.doc.sem_log.log_human(ts, NID_SAVE, "save", "project", "click");
                if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
            }
            UiTarget::LoadProj => {
                self.doc.sem_log.log_human(ts, NID_LOAD, "load", "project", "click");
                if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
            }
            UiTarget::ImportPng => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_IMPORT_PNG, "import", "image", "click");
                if let Err(e) = self.doc.import_png_from_fs(&self.fs) {
                    self.doc.status = format!("Import failed: {e}");
                }
            }
            UiTarget::ExportPng => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_EXPORT_PNG, "export", "png", "click");
                if let Err(e) = self.doc.export_png_to_fs(&mut self.fs) {
                    self.doc.status = format!("PNG export failed: {e}");
                }
            }
            UiTarget::ExportBmp => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_EXPORT_BMP, "export", "bmp", "click");
                if let Err(e) = self.doc.export_bmp_to_fs(&mut self.fs) {
                    self.doc.status = format!("BMP export failed: {e}");
                }
            }
            UiTarget::ExportPdf => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_EXPORT_PDF, "export", "pdf", "click");
                if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                    self.doc.status = format!("PDF export failed: {e}");
                }
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc
                    .sem_log
                    .log_human(ts, NID_UNDO, "undo", "canvas", &self.doc.status.clone());
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc
                    .sem_log
                    .log_human(ts, NID_REDO, "redo", "canvas", &self.doc.status.clone());
            }
            UiTarget::FlipH => {
                self.doc.flip_canvas_horizontal();
                self.doc.sem_log.log_human(
                    ts,
                    NID_FLIP_H,
                    "flip",
                    "canvas",
                    if self.doc.flipped_h { "flipped" } else { "normal" },
                );
            }
            UiTarget::ClearLayer => {
                self.doc.clear_active_layer();
                self.doc.sem_log.log_human(
                    ts,
                    NID_CLEAR_LAYER,
                    "layer.clear",
                    &self.doc.layers[self.doc.active_layer].name.clone(),
                    "cleared",
                );
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.doc
                    .sem_log
                    .log_human(ts, NID_RELOAD_DEMO, "demo", "page", "skyward");
            }
            UiTarget::SymOff => {
                self.doc.set_symmetry(SymmetryMode::Off);
                self.doc
                    .sem_log
                    .log_human(ts, NID_SYM_OFF, "symmetry", "Off", "click");
            }
            UiTarget::SymMirror => {
                self.doc.set_symmetry(SymmetryMode::VerticalMirror);
                self.doc
                    .sem_log
                    .log_human(ts, NID_SYM_MIRROR, "symmetry", "Vertical Mirror", "click");
            }
            UiTarget::SymRadial => {
                self.doc.set_symmetry(SymmetryMode::Radial4Way);
                self.doc
                    .sem_log
                    .log_human(ts, NID_SYM_RADIAL, "symmetry", "Radial 4-Way", "click");
            }
            UiTarget::TonePattern => {
                self.doc.cycle_tone_pattern();
                self.doc.sem_log.log_human(
                    ts,
                    NID_TONE_PATTERN,
                    "tone",
                    self.doc.tone_pattern.label(),
                    "cycle",
                );
            }

            UiTarget::Brush(i) => {
                let b = BrushKind::from_index(i);
                self.doc.set_brush(b);
                self.doc
                    .sem_log
                    .log_human(ts, NID_BRUSH_BASE + i as u32, "brush", b.name(), "select");
            }
            UiTarget::SizeDec => {
                self.doc.adjust_brush_size(-2);
                self.doc.sem_log.log_human(
                    ts,
                    NID_SIZE_DEC,
                    "size",
                    "brush",
                    &format!("{}px", self.doc.brush_size),
                );
            }
            UiTarget::SizeBar => {
                self.doc.set_brush_size(layout::size_from_bar_x(click_x));
                self.doc.sem_log.log_human(
                    ts,
                    NID_SIZE_SLIDER,
                    "size",
                    "brush",
                    &format!("{}px", self.doc.brush_size),
                );
            }
            UiTarget::SizeInc => {
                self.doc.adjust_brush_size(2);
                self.doc.sem_log.log_human(
                    ts,
                    NID_SIZE_INC,
                    "size",
                    "brush",
                    &format!("{}px", self.doc.brush_size),
                );
            }
            UiTarget::OpacityDec => {
                self.doc.adjust_brush_opacity(-15);
                self.doc.sem_log.log_human(
                    ts,
                    NID_OPACITY_DEC,
                    "opacity",
                    "brush",
                    &format!("{}%", self.doc.brush_opacity),
                );
            }
            UiTarget::OpacityBar => {
                self.doc
                    .set_brush_opacity(layout::opacity_from_bar_x(click_x));
                self.doc.sem_log.log_human(
                    ts,
                    NID_OPACITY_SLIDER,
                    "opacity",
                    "brush",
                    &format!("{}%", self.doc.brush_opacity),
                );
            }
            UiTarget::OpacityInc => {
                self.doc.adjust_brush_opacity(15);
                self.doc.sem_log.log_human(
                    ts,
                    NID_OPACITY_INC,
                    "opacity",
                    "brush",
                    &format!("{}%", self.doc.brush_opacity),
                );
            }
            UiTarget::Stabilizer(lv) => {
                self.doc.set_stabilizer(lv);
                self.doc.sem_log.log_human(
                    ts,
                    NID_STAB_BASE + lv as u32,
                    "stabilizer",
                    "brush",
                    &format!("{}", lv),
                );
            }
            UiTarget::SwapColor => {
                self.doc.swap_fg_bg();
                self.doc
                    .sem_log
                    .log_human(ts, NID_SWAP_COLOR, "swap", "color", "fg<->bg");
            }
            UiTarget::Swatch(i) => {
                if secondary {
                    self.doc.set_bg_swatch(i);
                } else {
                    self.doc.set_swatch(i);
                }
                self.doc.sem_log.log_human(
                    ts,
                    NID_SWATCH_BASE + i as u32,
                    "swatch",
                    self.doc.palette[i].name,
                    if secondary { "bg" } else { "fg" },
                );
            }

            UiTarget::PanelPreset(i) => {
                let pr = PanelPreset::from_index(i);
                self.doc.set_panel_preset(pr);
                self.doc
                    .sem_log
                    .log_human(ts, NID_PANEL_BASE + i as u32, "panel", pr.name(), "select");
            }
            UiTarget::LayerVis(li) => {
                self.doc.toggle_layer_visible(li);
                self.doc.sem_log.log_human(
                    ts,
                    NID_LAYER_VIS_BASE + li as u32,
                    "layer.visible",
                    &self.doc.layers[li].name.clone(),
                    if self.doc.layers[li].visible { "on" } else { "off" },
                );
            }
            UiTarget::LayerSelect(li) => {
                self.doc.select_layer(li);
                self.doc.sem_log.log_human(
                    ts,
                    NID_LAYER_SEL_BASE + li as u32,
                    "layer.select",
                    &self.doc.layers[li].name.clone(),
                    &format!("idx={li}"),
                );
            }
            UiTarget::LayerBlend(li) => {
                self.doc.cycle_layer_blend(li);
                self.doc.sem_log.log_human(
                    ts,
                    NID_LAYER_BLEND_BASE + li as u32,
                    "layer.blend",
                    &self.doc.layers[li].name.clone(),
                    self.doc.layers[li].blend.name(),
                );
            }
            UiTarget::LayerOpacity(li) => {
                self.doc.cycle_layer_opacity(li);
                self.doc.sem_log.log_human(
                    ts,
                    NID_LAYER_OPACITY_BASE + li as u32,
                    "layer.opacity",
                    &self.doc.layers[li].name.clone(),
                    &format!("{}%", self.doc.layers[li].opacity),
                );
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.status = String::from("Editing path — Enter to save .ink.json");
                self.doc
                    .sem_log
                    .log_human(ts, NID_PATH_INPUT, "focus", "FilePath", "click");
            }
            UiTarget::Canvas => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;

        if self.doc.focus == FocusField::FilePath && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    self.doc.sem_log.log_human(
                        ts,
                        NID_PATH_INPUT,
                        "path.commit",
                        "FilePath",
                        &self.doc.file_path.clone(),
                    );
                    if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                        self.doc.status = format!("Save failed: {e}");
                    }
                    self.doc.focus = FocusField::None;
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
                        if self.doc.file_path.len() < 80 {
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
                            self.doc.sem_log.log_human(ts, NID_UNDO, "key.undo", "canvas", "Ctrl+Z");
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_REDO, "key.redo", "canvas", "Ctrl+Y");
                        }
                        return ok;
                    }
                    b's' => {
                        self.doc.sem_log.log_human(ts, NID_SAVE, "key.save", "project", "Ctrl+S");
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        return true;
                    }
                    b'e' => {
                        self.doc.sem_log.log_human(ts, NID_EXPORT_PNG, "key.export", "png", "Ctrl+E");
                        if let Err(e) = self.doc.export_png_to_fs(&mut self.fs) {
                            self.doc.status = format!("PNG export failed: {e}");
                        }
                        return true;
                    }
                    b'p' => {
                        self.doc.sem_log.log_human(ts, NID_EXPORT_PDF, "key.export", "pdf", "Ctrl+P");
                        if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                            self.doc.status = format!("PDF export failed: {e}");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_DELETE => {
                self.doc.clear_active_layer();
                self.doc
                    .sem_log
                    .log_human(ts, NID_CLEAR_LAYER, "key.clear", "layer", "Del");
                return true;
            }
            VK_ESCAPE => {
                self.doc.active_stroke = None;
                self.doc.focus = FocusField::None;
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            let low = b.to_ascii_lowercase();
            let handled = match low {
                b'b' => {
                    self.doc.set_brush(BrushKind::GPen);
                    true
                }
                b'a' => {
                    self.doc.set_brush(BrushKind::Airbrush);
                    true
                }
                b'm' => {
                    self.doc.set_brush(BrushKind::Marker);
                    true
                }
                b'w' => {
                    self.doc.set_brush(BrushKind::Watercolor);
                    true
                }
                b't' => {
                    self.doc.set_brush(BrushKind::Screentone);
                    true
                }
                b'e' => {
                    self.doc.set_brush(BrushKind::Eraser);
                    true
                }
                b'h' => {
                    self.doc.flip_canvas_horizontal();
                    true
                }
                b'x' => {
                    self.doc.swap_fg_bg();
                    true
                }
                b's' => {
                    self.doc.cycle_tone_pattern();
                    true
                }
                b'[' => {
                    self.doc.adjust_brush_size(-2);
                    true
                }
                b']' => {
                    self.doc.adjust_brush_size(2);
                    true
                }
                b'-' => {
                    self.doc.adjust_brush_opacity(-15);
                    true
                }
                b'=' | b'+' => {
                    self.doc.adjust_brush_opacity(15);
                    true
                }
                b'1' => {
                    self.doc.select_layer(LAYER_INK);
                    true
                }
                b'2' => {
                    self.doc.select_layer(LAYER_COLOR);
                    true
                }
                b'3' => {
                    self.doc.select_layer(LAYER_SKETCH);
                    true
                }
                b'4' => {
                    self.doc.select_layer(LAYER_PAPER);
                    true
                }
                _ => false,
            };
            if handled {
                self.doc.sem_log.log_human(
                    ts,
                    NID_APP_CTL,
                    "key.shortcut",
                    "InkStudio",
                    &format!("'{}'", low as char),
                );
                return true;
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y) {
            Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(UiTarget::Canvas) => CURSOR_CROSS,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering (Pure Integer, Zero Text Overflow, Cached Composite Blit)
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        // Ensure composite cache is fresh BEFORE borrowing surface_mut
        self.doc.ensure_composite();

        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "InkStudio Pro - Digital Illustration & Manga Studio *"
        } else {
            "InkStudio Pro - Digital Illustration & Manga Studio"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_left_rail(&mut surf, p);
        self.draw_canvas_viewport(&mut surf, p);
        self.draw_right_rail(&mut surf, p);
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

        let fitted = fit_text(label, Weight::Regular, 12, rect.width() - 6);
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
        let fitted = fit_text(label, Weight::Bold, 12, rect.width() - 6);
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
        color: Color,
        clip: Rect,
    ) {
        let fitted = fit_text(text, Weight::Bold, 11, max_w);
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, x, y, &fitted, color, clip);
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(surf, layout::new_btn_rect(), "New", false, true, self.hover == Some(UiTarget::NewPage), p);
        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), p);
        self.draw_pill(surf, layout::import_png_rect(), "ImpPNG", false, true, self.hover == Some(UiTarget::ImportPng), p);

        surf.fill_rect(Rect::from_xywh(211, 40, 1, 20), c(p.line));
        self.draw_accent_pill(surf, layout::export_png_rect(), "PNG", Color::rgb(79, 70, 229), self.hover == Some(UiTarget::ExportPng), p);
        self.draw_accent_pill(surf, layout::export_bmp_rect(), "BMP", Color::rgb(13, 148, 136), self.hover == Some(UiTarget::ExportBmp), p);
        self.draw_accent_pill(surf, layout::export_pdf_rect(), "PDF", Color::rgb(217, 70, 88), self.hover == Some(UiTarget::ExportPdf), p);

        surf.fill_rect(Rect::from_xywh(364, 40, 1, 20), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(475, 40, 1, 20), c(p.line));
        self.draw_pill(surf, layout::flip_h_rect(), "FlipH", self.doc.flipped_h, true, self.hover == Some(UiTarget::FlipH), p);
        self.draw_pill(surf, layout::clear_layer_rect(), "Clear", false, true, self.hover == Some(UiTarget::ClearLayer), p);
        self.draw_pill(surf, layout::reload_demo_rect(), "Demo", false, true, self.hover == Some(UiTarget::ReloadDemo), p);

        surf.fill_rect(Rect::from_xywh(646, 40, 1, 20), c(p.line));
        self.draw_pill(
            surf,
            layout::sym_off_rect(),
            "Off",
            self.doc.symmetry == SymmetryMode::Off,
            true,
            self.hover == Some(UiTarget::SymOff),
            p,
        );
        self.draw_pill(
            surf,
            layout::sym_mirror_rect(),
            "Mirror",
            self.doc.symmetry == SymmetryMode::VerticalMirror,
            true,
            self.hover == Some(UiTarget::SymMirror),
            p,
        );
        self.draw_pill(
            surf,
            layout::sym_radial_rect(),
            "Rad4",
            self.doc.symmetry == SymmetryMode::Radial4Way,
            true,
            self.hover == Some(UiTarget::SymRadial),
            p,
        );
        self.draw_pill(
            surf,
            layout::tone_pattern_rect(),
            self.doc.tone_pattern.short_label(),
            self.doc.brush == BrushKind::Screentone,
            true,
            self.hover == Some(UiTarget::TonePattern),
            p,
        );
    }

    fn draw_left_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LEFT_RAIL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(LEFT_RAIL_RECT.right - 1, LEFT_RAIL_RECT.top, LEFT_RAIL_RECT.right, LEFT_RAIL_RECT.bottom),
            c(p.line),
        );

        // 1. 6 Expressive Illustration & Manga Brushes
        self.draw_section_label(surf, 10, 74, 156, "BRUSHES (6)", c(p.muted), LEFT_RAIL_RECT);
        for (i, brush) in BrushKind::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::brush_rect(i),
                brush.short_label(),
                self.doc.brush == brush,
                true,
                self.hover == Some(UiTarget::Brush(i)),
                p,
            );
        }

        // 2. Brush Size (1..24px)
        surf.fill_rect(Rect::from_xywh(8, 184, 160, 1), c(p.line));
        let size_hdr = format!("SIZE: {} px", self.doc.brush_size);
        self.draw_section_label(surf, 10, 190, 120, &size_hdr, c(p.text), LEFT_RAIL_RECT);
        // Live nib diameter badge on right
        let nib_r = (self.doc.brush_size as i32 / 2).clamp(2, 7);
        surf.fill_circle(158, 197, nib_r, c(p.accent), LEFT_RAIL_RECT);

        self.draw_pill(
            surf,
            layout::size_dec_rect(),
            "-",
            false,
            self.doc.brush_size > MIN_BRUSH_SIZE,
            self.hover == Some(UiTarget::SizeDec),
            p,
        );
        self.draw_meter_bar(
            surf,
            layout::size_bar_rect(),
            (self.doc.brush_size - MIN_BRUSH_SIZE) as i32,
            (MAX_BRUSH_SIZE - MIN_BRUSH_SIZE) as i32,
            Color::rgb(99, 102, 241),
            p,
        );
        self.draw_pill(
            surf,
            layout::size_inc_rect(),
            "+",
            false,
            self.doc.brush_size < MAX_BRUSH_SIZE,
            self.hover == Some(UiTarget::SizeInc),
            p,
        );

        // 3. Brush Opacity (15..100%)
        let op_hdr = format!("OPACITY: {}%", self.doc.brush_opacity);
        self.draw_section_label(surf, 10, 240, 156, &op_hdr, c(p.text), LEFT_RAIL_RECT);
        self.draw_pill(
            surf,
            layout::opacity_dec_rect(),
            "-",
            false,
            self.doc.brush_opacity > MIN_BRUSH_OPACITY,
            self.hover == Some(UiTarget::OpacityDec),
            p,
        );
        self.draw_meter_bar(
            surf,
            layout::opacity_bar_rect(),
            (self.doc.brush_opacity - MIN_BRUSH_OPACITY) as i32,
            (MAX_BRUSH_OPACITY - MIN_BRUSH_OPACITY) as i32,
            Color::rgb(20, 184, 166),
            p,
        );
        self.draw_pill(
            surf,
            layout::opacity_inc_rect(),
            "+",
            false,
            self.doc.brush_opacity < MAX_BRUSH_OPACITY,
            self.hover == Some(UiTarget::OpacityInc),
            p,
        );

        // 4. Stroke Stabilizer (0..5 moving average)
        let stab_hdr = format!("STABILIZER: {}/{}", self.doc.stabilizer, MAX_STABILIZER);
        self.draw_section_label(surf, 10, 290, 156, &stab_hdr, c(p.text), LEFT_RAIL_RECT);
        for lv in 0..=MAX_STABILIZER {
            let lbl = format!("{lv}");
            self.draw_pill(
                surf,
                layout::stabilizer_rect(lv),
                &lbl,
                self.doc.stabilizer == lv,
                true,
                self.hover == Some(UiTarget::Stabilizer(lv)),
                p,
            );
        }

        // 5. FG/BG Color Preview + 16 Swatches
        surf.fill_rect(Rect::from_xywh(8, 341, 160, 1), c(p.line));
        let (fr, fg, fb, _) = RgbaImage::unpack(self.doc.fg_color);
        let (br, bg, bb, _) = RgbaImage::unpack(self.doc.bg_color);
        let fg_r = layout::fg_chip_rect();
        let bg_r = layout::bg_chip_rect();
        surf.fill_rounded_rect(fg_r, 4, Color::rgb(fr, fg, fb));
        surf.draw_rounded_outline(fg_r, 4, c(p.accent));
        surf.fill_rounded_rect(bg_r, 3, Color::rgb(br, bg, bb));
        surf.draw_rounded_outline(bg_r, 3, c(p.line));

        let hex_txt = format!("#{:02X}{:02X}{:02X}", fr, fg, fb);
        let fitted_hex = fit_text(&hex_txt, Weight::Regular, 11, 46);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            74,
            358,
            &fitted_hex,
            c(p.muted),
            LEFT_RAIL_RECT,
        );
        self.draw_pill(
            surf,
            layout::swap_color_rect(),
            "Swap",
            false,
            true,
            self.hover == Some(UiTarget::SwapColor),
            p,
        );

        self.draw_section_label(surf, 10, 388, 156, "SWATCHES (16)", c(p.muted), LEFT_RAIL_RECT);
        for i in 0..PALETTE_SLOTS {
            let sw = self.doc.palette[i];
            let r = layout::swatch_rect(i);
            let active = self.doc.fg_idx == i && self.doc.fg_color == sw.to_argb();
            let hovered = self.hover == Some(UiTarget::Swatch(i));
            surf.fill_rounded_rect(r, 4, Color::rgb(sw.r, sw.g, sw.b));
            let border = if active {
                Color::rgb(255, 255, 255)
            } else if hovered {
                c(p.accent)
            } else {
                c(p.line)
            };
            surf.draw_rounded_outline(r, 4, border);
            if active {
                let inner = Rect::from_xywh(r.left + 2, r.top + 2, r.width() - 4, r.height() - 4);
                surf.draw_rounded_outline(inner, 3, Color::rgb(20, 21, 28));
            }
        }
    }

    fn draw_meter_bar(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        val: i32,
        max_val: i32,
        fill_col: Color,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 4, c(p.inset));
        surf.draw_rounded_outline(rect, 4, c(p.line));
        let inner_w = (rect.width() - 4).max(1);
        let fill_w = ((val.max(0) * inner_w) / max_val.max(1)).clamp(4, inner_w);
        let bar = Rect::from_xywh(rect.left + 2, rect.top + 4, fill_w, rect.height() - 8);
        surf.fill_rounded_rect(bar, 3, fill_col);
    }

    fn draw_canvas_viewport(&mut self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Deep dark-glass drafting table surround
        surf.fill_rect(VIEWPORT_RECT, Color::rgb(17, 20, 30));

        // Sleek Canvas HUD Strip (top of viewport)
        surf.fill_rounded_rect(VIEWPORT_HUD_RECT, 6, c(p.surface));
        surf.draw_rounded_outline(VIEWPORT_HUD_RECT, 6, c(p.line));
        let hud_txt = format!(
            "{}  |  {}x{}  |  {}  |  Sym: {}  |  Stab {}",
            self.doc.title,
            CANVAS_W,
            CANVAS_H,
            self.doc.panel_preset.name(),
            self.doc.symmetry.name(),
            self.doc.stabilizer
        );
        let fitted_hud = fit_text(&hud_txt, Weight::Bold, 12, VIEWPORT_HUD_RECT.width() - 16);
        let hw = fonts::text_width(Weight::Bold, 12, &fitted_hud);
        let hx = VIEWPORT_HUD_RECT.left + ((VIEWPORT_HUD_RECT.width() - hw) / 2).max(8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            hx,
            VIEWPORT_HUD_RECT.top + 6,
            &fitted_hud,
            c(p.text),
            VIEWPORT_HUD_RECT,
        );

        // Top & Left precision drafting rulers
        surf.fill_rect(TOP_RULER_RECT, Color::rgb(26, 30, 44));
        surf.fill_rect(LEFT_RULER_RECT, Color::rgb(26, 30, 44));
        let tick_col = Color::rgb(96, 110, 142);
        let mut tx = 0i32;
        while tx <= CANVAS_W as i32 {
            let major = (tx % 50) == 0;
            let th = if major { 8 } else { 4 };
            let sx = TOP_RULER_RECT.left + tx.min(CANVAS_W as i32 - 1);
            surf.fill_rect(
                Rect::from_xywh(sx, TOP_RULER_RECT.bottom - th, 1, th),
                tick_col,
            );
            tx += 10;
        }
        let mut ty = 0i32;
        while ty <= CANVAS_H as i32 {
            let major = (ty % 50) == 0;
            let tw = if major { 8 } else { 4 };
            let sy = LEFT_RULER_RECT.top + ty.min(CANVAS_H as i32 - 1);
            surf.fill_rect(
                Rect::from_xywh(LEFT_RULER_RECT.right - tw, sy, tw, 1),
                tick_col,
            );
            ty += 10;
        }

        // Paper drop shadow & crisp frame
        let shadow = Rect::from_xywh(
            CANVAS_RECT.left + 4,
            CANVAS_RECT.top + 4,
            CANVAS_RECT.width(),
            CANVAS_RECT.height(),
        );
        surf.fill_rect(shadow, Color::rgb(9, 11, 18));

        // Ultra-fast cached composite row blit directly into surface framebuffer (<1ms)
        let comp = self.doc.composite_pixels();
        let fmt = surf.format;
        let stride = surf.stride;
        let dst_x0 = CANVAS_RECT.left as usize;
        let dst_y0 = CANVAS_RECT.top as usize;
        let surf_w = surf.width as usize;
        let surf_h = surf.height as usize;

        for y in 0..CANVAS_H {
            let dy = dst_y0 + y;
            if dy >= surf_h {
                break;
            }
            let src_row = &comp[y * CANVAS_W..(y + 1) * CANVAS_W];
            let dst_off = dy * stride + dst_x0 * 4;
            let max_x = CANVAS_W.min(surf_w.saturating_sub(dst_x0));
            let dst_slice = &mut surf.data[dst_off..dst_off + max_x * 4];
            for x in 0..max_x {
                let px = src_row[x];
                let a = (px >> 24) as u8;
                let packed = if a == 255 {
                    let r = ((px >> 16) & 0xFF) as u8;
                    let g = ((px >> 8) & 0xFF) as u8;
                    let b = (px & 0xFF) as u8;
                    pack_pixel(fmt, r, g, b)
                } else {
                    // Checkerboard behind transparent pixels (when Paper/BG is hidden)
                    let chk: u8 = if (((x >> 3) + (y >> 3)) & 1) == 0 { 44 } else { 58 };
                    if a == 0 {
                        pack_pixel(fmt, chk, chk, chk + 8)
                    } else {
                        let r = ((px >> 16) & 0xFF) as u32;
                        let g = ((px >> 8) & 0xFF) as u32;
                        let b = (px & 0xFF) as u32;
                        let sa = a as u32;
                        let inv = 255 - sa;
                        let nr = div255(r * sa + chk as u32 * inv) as u8;
                        let ng = div255(g * sa + chk as u32 * inv) as u8;
                        let nb = div255(b * sa + (chk as u32 + 8) * inv) as u8;
                        pack_pixel(fmt, nr, ng, nb)
                    }
                };
                let b4 = packed.to_le_bytes();
                let o = x * 4;
                dst_slice[o] = b4[0];
                dst_slice[o + 1] = b4[1];
                dst_slice[o + 2] = b4[2];
                dst_slice[o + 3] = b4[3];
            }
        }

        // Outer canvas frame outline
        let frame = Rect::from_xywh(
            CANVAS_RECT.left - 1,
            CANVAS_RECT.top - 1,
            CANVAS_RECT.width() + 2,
            CANVAS_RECT.height() + 2,
        );
        surf.draw_rect_outline(frame, Color::rgb(90, 106, 146), 1);

        // Symmetry Ruler Visual Overlay Axes
        if self.doc.symmetry != SymmetryMode::Off {
            let cx = CANVAS_RECT.left + (CANVAS_W as i32) / 2;
            let axis_v = Color::rgb(34, 211, 238);
            let mut y = CANVAS_RECT.top + 4;
            while y < CANVAS_RECT.bottom - 4 {
                surf.fill_rect(Rect::from_xywh(cx, y, 1, 6), axis_v);
                y += 10;
            }
            if self.doc.symmetry == SymmetryMode::Radial4Way {
                let cy = CANVAS_RECT.top + (CANVAS_H as i32) / 2;
                let axis_h = Color::rgb(244, 114, 182);
                let mut x = CANVAS_RECT.left + 4;
                while x < CANVAS_RECT.right - 4 {
                    surf.fill_rect(Rect::from_xywh(x, cy, 6, 1), axis_h);
                    x += 10;
                }
                surf.draw_rect_outline(Rect::from_xywh(cx - 5, cy - 5, 11, 11), axis_v, 1);
            }
        }

        // Live Brush Cursor Reticle over canvas
        if let Some((hx, hy)) = self.hover_canvas {
            let sx = CANVAS_RECT.left + hx;
            let sy = CANVAS_RECT.top + hy;
            let rad = (self.doc.brush_size as i32 / 2).max(2);
            let r_box = Rect::from_xywh(sx - rad, sy - rad, rad * 2 + 1, rad * 2 + 1)
                .intersect(CANVAS_RECT);
            surf.draw_rect_outline(r_box, Color::rgb(34, 211, 238), 1);
        }

        // Bottom Canvas Studio Shortcut & Active Layer Card
        surf.fill_rounded_rect(VIEWPORT_FOOTER_RECT, 6, c(p.surface));
        surf.draw_rounded_outline(VIEWPORT_FOOTER_RECT, 6, c(p.line));
        let active_l = &self.doc.layers[self.doc.active_layer];
        let line1 = format!(
            "Active: {} ({}, {}%)  |  Brush: {} {}px {}%  |  Undo {}/{}",
            active_l.name,
            active_l.blend.name(),
            active_l.opacity,
            self.doc.brush.name(),
            self.doc.brush_size,
            self.doc.brush_opacity,
            self.doc.undo_depth(),
            MAX_UNDO
        );
        let line2 = "Keys: B/A/M/W/T/E Brush | [/] Size | H FlipH | S Tone | X Swap | Ctrl+Z/Y/S/E/P";
        let f1 = fit_text(&line1, Weight::Bold, 12, VIEWPORT_FOOTER_RECT.width() - 16);
        let f2 = fit_text(line2, Weight::Regular, 11, VIEWPORT_FOOTER_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            VIEWPORT_FOOTER_RECT.left + 8,
            VIEWPORT_FOOTER_RECT.top + 8,
            &f1,
            c(p.text),
            VIEWPORT_FOOTER_RECT,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            VIEWPORT_FOOTER_RECT.left + 8,
            VIEWPORT_FOOTER_RECT.top + 30,
            &f2,
            c(p.muted),
            VIEWPORT_FOOTER_RECT,
        );
    }

    fn draw_right_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(RIGHT_RAIL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(RIGHT_RAIL_RECT.left, RIGHT_RAIL_RECT.top, RIGHT_RAIL_RECT.left + 1, RIGHT_RAIL_RECT.bottom),
            c(p.line),
        );

        // 1. Manga Panel Layout Presets
        self.draw_section_label(surf, 654, 74, 218, "MANGA PANEL LAYOUTS", c(p.muted), RIGHT_RAIL_RECT);
        for (i, preset) in PanelPreset::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::panel_preset_rect(i),
                preset.short_label(),
                self.doc.panel_preset == preset,
                true,
                self.hover == Some(UiTarget::PanelPreset(i)),
                p,
            );
        }

        // 2. 4 Multi-Blend Layers (top-down: Ink Lineart -> Paper/BG)
        surf.fill_rect(Rect::from_xywh(654, 160, 218, 1), c(p.line));
        self.draw_section_label(surf, 654, 168, 218, "LAYERS (4 MULTI-BLEND)", c(p.muted), RIGHT_RAIL_RECT);

        let badge_colors = [
            Color::rgb(245, 198, 130), // Paper/BG
            Color::rgb(77, 166, 255),  // Rough Sketch
            Color::rgb(244, 114, 182), // Color & Tone
            Color::rgb(129, 140, 248), // Ink Lineart
        ];

        for li in (0..LAYER_COUNT).rev() {
            let layer = &self.doc.layers[li];
            let card = layout::layer_card_rect(li);
            let is_active = self.doc.active_layer == li;

            let card_bg = if is_active { c(p.raised) } else { c(p.surface) };
            let card_border = if is_active { c(p.accent) } else { c(p.line) };
            surf.fill_rounded_rect(card, 6, card_bg);
            surf.draw_rounded_outline(card, 6, card_border);

            // Visibility Toggle Button
            let vis_r = layout::layer_vis_rect(li);
            self.draw_pill(
                surf,
                vis_r,
                if layer.visible { "V" } else { "-" },
                layer.visible,
                true,
                self.hover == Some(UiTarget::LayerVis(li)),
                p,
            );

            // Layer Selection Bar with Color Tag & Name
            let sel_r = layout::layer_select_rect(li);
            if is_active {
                surf.fill_rounded_rect(sel_r, 4, c(p.selection));
            } else if self.hover == Some(UiTarget::LayerSelect(li)) {
                surf.fill_rounded_rect(sel_r, 4, c(p.inset));
            }
            surf.fill_rounded_rect(
                Rect::from_xywh(sel_r.left + 6, sel_r.top + 6, 10, 12),
                3,
                badge_colors[li],
            );
            let name_ink = if is_active {
                c(p.on_selection)
            } else if layer.visible {
                c(p.text)
            } else {
                c(p.muted)
            };
            let fitted_name = fit_text(&layer.name, Weight::Bold, 12, sel_r.width() - 28);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                sel_r.left + 22,
                sel_r.top + 4,
                &fitted_name,
                name_ink,
                sel_r,
            );

            // Blend Mode Button (`Normal`, `Multiply`, `Screen`)
            let blend_r = layout::layer_blend_rect(li);
            self.draw_pill(
                surf,
                blend_r,
                layer.blend.name(),
                layer.blend != crate::model::BlendMode::Normal,
                true,
                self.hover == Some(UiTarget::LayerBlend(li)),
                p,
            );

            // Opacity Cycle Button (`25%`, `50%`, `75%`, `100%`)
            let op_r = layout::layer_opacity_rect(li);
            let op_lbl = format!("Op {}%", layer.opacity);
            self.draw_pill(
                surf,
                op_r,
                &op_lbl,
                layer.opacity < 100,
                true,
                self.hover == Some(UiTarget::LayerOpacity(li)),
                p,
            );
        }

        // 3. Project / Image Path Textbox & Export Summary
        surf.fill_rect(Rect::from_xywh(654, 460, 218, 1), c(p.line));
        self.draw_section_label(surf, 654, 468, 218, "PROJECT / IMPORT PATH", c(p.muted), RIGHT_RAIL_RECT);

        let path_r = layout::path_input_rect();
        let focused = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(path_r, 4, c(p.inset));
        surf.draw_rounded_outline(path_r, 4, if focused { c(p.accent) } else { c(p.line) });
        let display_path = if focused {
            format!("{}|", self.doc.file_path)
        } else {
            self.doc.file_path.clone()
        };
        let fitted_path = fit_text(&display_path, Weight::Regular, 12, path_r.width() - 12);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            path_r.left + 6,
            path_r.top + 5,
            &fitted_path,
            c(p.text),
            path_r,
        );

        let exp_hint = fit_text(
            "Out: /home/illustration.{png,bmp} & manga_page.pdf",
            Weight::Regular,
            11,
            218,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            654,
            522,
            &exp_hint,
            c(p.muted),
            RIGHT_RAIL_RECT,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let line = format!(
            "Brush: {} ({}px {}%)  |  Stab:{}  |  Sym:{}  |  L:{}  |  ({},{})  |  {}",
            self.doc.brush.name(),
            self.doc.brush_size,
            self.doc.brush_opacity,
            self.doc.stabilizer,
            self.doc.symmetry.short_label(),
            self.doc.layers[self.doc.active_layer].name,
            self.doc.cursor_px.0,
            self.doc.cursor_px.1,
            self.doc.status
        );
        let fitted = fit_text(&line, Weight::Regular, 12, STATUS_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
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
        "InkStudio Pro",
    ) else {
        return 2;
    };

    // Heap-boxed App guarantees minimal 64 KiB bare-metal user stack usage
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
                        app.doc.finish_stroke();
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
                    let ts = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("inkstudio"),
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
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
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
                                Some(UiTarget::Canvas) => {
                                    if let Some((cx, cy)) = layout::screen_to_canvas(p.x, p.y) {
                                        app.hover_canvas = Some((cx, cy));
                                        if app.doc.begin_stroke(cx, cy, rbtn && !lbtn) {
                                            redraw = true;
                                            publish_sem = true;
                                        }
                                    }
                                }
                                Some(target) => {
                                    app.handle_ui_click(target, p.x, rbtn && !lbtn);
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
                        } else if app.doc.active_stroke.is_some() {
                            let (cx, cy) = layout::screen_to_canvas_clamped(p.x, p.y);
                            app.hover_canvas = Some((cx, cy));
                            if app.doc.continue_stroke(cx, cy) {
                                redraw = true;
                            }
                        } else {
                            let new_c = layout::screen_to_canvas(p.x, p.y);
                            if let Some((cx, cy)) = new_c {
                                app.doc.cursor_px = (cx, cy);
                            }
                            if new_c != app.hover_canvas {
                                app.hover_canvas = new_c;
                                redraw = true;
                            }
                            let nh = layout::hit_ui(p.x, p.y);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.doc.finish_stroke() {
                            let (cx, cy) = app.doc.cursor_px;
                            let brush = app.doc.brush.name();
                            let size = app.doc.brush_size;
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_CANVAS,
                                "stroke.commit",
                                brush,
                                &format!("{}px end=({},{})", size, cx, cy),
                            );
                            redraw = true;
                            publish_sem = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if VIEWPORT_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.adjust_brush_size(2);
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_SIZE_SLIDER,
                                    "wheel.size",
                                    "Brush Size",
                                    &format!("{}px", app.doc.brush_size),
                                );
                                redraw = true;
                                publish_sem = true;
                            } else if p.wheel < 0 {
                                app.doc.adjust_brush_size(-2);
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_SIZE_SLIDER,
                                    "wheel.size",
                                    "Brush Size",
                                    &format!("{}px", app.doc.brush_size),
                                );
                                redraw = true;
                                publish_sem = true;
                            }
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
