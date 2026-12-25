//! VectorStudio Pro — Native FreeModOS `uitk` Studio UI, Illustrator-style Bezier handle
//! overlay, live vector viewport, keyboard/pointer controller, and OS event loop.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use gui_core::{Color, Font8x16, PixelFormat, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL,
    KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP, WS_VISIBLE,
};

use crate::engine::{
    swatch_color, AlignKind, Document, FocusField, InspectorTab, GRID_STEP, SWATCH_COUNT, Tool,
};
use crate::geom::{shape_bbox, shape_rotation_affine, ColorRgba, Pt, ShapeKind};
use crate::layout::{
    self, UiTarget, INSPECTOR_RECT, MAX_VISIBLE_FILES, MAX_VISIBLE_LAYERS, MAX_VISIBLE_SHAPES,
    STATUS_RECT, TOOLBAR_RECT, TOOL_RAIL_RECT, VIEWPORT_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::raster::{rasterize_shape, stroke_polyline, stroke_segment, SurfaceCanvas, ViewXform};
use crate::semantic;

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

pub struct App {
    doc: Document,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
    // Cached rasterized artboard pixels in window `PixelFormat` (invalidated ONLY when
    // doc artboard content/size/theme/snap-grid changes — never on hover, focus, or tab switch!)
    art_cache: Vec<u8>,
    art_cache_w: u32,
    art_cache_h: u32,
    art_cache_key: Option<(u64, i32, i32, bool, bool, u32, u32, PixelFormat)>,
}

impl App {
    pub fn new() -> Self {
        let mut doc = Document::new();
        let fs = NativeFs::new();
        doc.refresh_home_files(&fs);
        Self {
            doc,
            fs,
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
            art_cache: Vec::new(),
            art_cache_w: 0,
            art_cache_h: 0,
            art_cache_key: None,
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        match target {
            UiTarget::NewDoc => self.doc.new_blank_document(),
            UiTarget::OpenHome => {
                self.doc.inspector_tab = InspectorTab::Files;
                self.doc.refresh_home_files(&self.fs);
                self.doc.status = format!("Found {} SVG files in /home", self.doc.home_files.len());
            }
            UiTarget::SaveSvg | UiTarget::FilesSave => {
                if let Err(e) = self.doc.save_svg_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save SVG failed: {e}");
                }
            }
            UiTarget::ExportPng | UiTarget::FilesExportPng => {
                if let Err(e) = self.doc.export_png_to_fs(&mut self.fs) {
                    self.doc.status = format!("Export PNG failed: {e}");
                }
            }
            UiTarget::ExportPdf | UiTarget::FilesExportPdf => {
                if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                    self.doc.status = format!("Export PDF failed: {e}");
                }
            }
            UiTarget::FilesLoad => {
                let path = self.doc.normalized_svg_path();
                if let Err(e) = self.doc.open_svg_from_fs(&self.fs, &path) {
                    self.doc.status = format!("Load failed: {e}");
                }
            }
            UiTarget::FilesRefresh => {
                self.doc.refresh_home_files(&self.fs);
                self.doc.status = format!("Refreshed /home ({} SVG)", self.doc.home_files.len());
            }
            UiTarget::Undo => { self.doc.undo(); }
            UiTarget::Redo => { self.doc.redo(); }
            UiTarget::Dup => { self.doc.duplicate_selected(); }
            UiTarget::Del => { self.doc.delete_selected(); }
            UiTarget::Front => { self.doc.bring_to_front(); }
            UiTarget::Back => { self.doc.send_to_back(); }
            UiTarget::Align(i) => {
                if let Some(&kind) = AlignKind::ALL.get(i) {
                    self.doc.align_selected(kind);
                }
            }
            UiTarget::Rot15 => { self.doc.rotate_selected(15.0); }
            UiTarget::ScaleDown => { self.doc.scale_selected(0.85); }
            UiTarget::ScaleUp => { self.doc.scale_selected(1.15); }
            UiTarget::SnapToggle => {
                self.doc.snap_grid = !self.doc.snap_grid;
                self.doc.status = String::from(if self.doc.snap_grid { "Snap Grid ON" } else { "Snap Grid OFF" });
            }
            UiTarget::HandlesToggle => {
                self.doc.show_handles = !self.doc.show_handles;
                self.doc.status = String::from(if self.doc.show_handles {
                    "Bezier Handles ON"
                } else {
                    "Bezier Handles OFF"
                });
            }
            UiTarget::Tool(i) => {
                if self.doc.tool == Tool::Pen && !self.doc.pen_draft.is_empty() {
                    self.doc.finish_pen_path(false);
                }
                self.doc.tool = Tool::from_index(i);
                self.doc.focus = FocusField::None;
                self.doc.status = format!("Tool: {}", self.doc.tool.name());
            }
            UiTarget::FillSwatch(i) => self.doc.set_fill_swatch(i),
            UiTarget::GradToggle | UiTarget::PropGradToggle => self.doc.toggle_gradient(),
            UiTarget::PropGradAngle => self.doc.step_gradient_angle(),
            UiTarget::StrokeSwatch(i) => self.doc.set_stroke_swatch(i),
            UiTarget::StrokeWidthDown => self.doc.adjust_stroke_width(-1.0),
            UiTarget::StrokeWidthUp => self.doc.adjust_stroke_width(1.0),
            UiTarget::ArtboardTheme => {
                self.doc.artboard_dark = !self.doc.artboard_dark;
                self.doc.status = String::from(if self.doc.artboard_dark {
                    "Artboard: Dark Studio"
                } else {
                    "Artboard: White Paper"
                });
            }
            UiTarget::StarPolyMode => {
                self.doc.star_mode = !self.doc.star_mode;
                self.doc.status = String::from(if self.doc.star_mode {
                    "Star Tool: 5-Point Star"
                } else {
                    "Star Tool: Regular Hexagon"
                });
            }
            UiTarget::TabLayers => {
                self.doc.inspector_tab = InspectorTab::LayersStyle;
            }
            UiTarget::TabFiles => {
                self.doc.inspector_tab = InspectorTab::Files;
                self.doc.refresh_home_files(&self.fs);
            }
            UiTarget::AddLayer => self.doc.add_layer(),
            UiTarget::LayerVis(row) => self.doc.toggle_layer_visible(row),
            UiTarget::LayerRow(row) => self.doc.select_layer(row),
            UiTarget::ShapeScrollUp => { self.doc.scroll_shapes(-1); }
            UiTarget::ShapeScrollDown => { self.doc.scroll_shapes(1); }
            UiTarget::ShapeRow(row) => {
                if let Some(sid) = semantic::shape_id_for_row(&self.doc, row) {
                    self.doc.select_shape(Some(sid));
                    self.doc.status = format!("Selected shape #{sid}");
                }
            }
            UiTarget::OpacityDown => self.doc.adjust_opacity(-10),
            UiTarget::OpacityUp => self.doc.adjust_opacity(10),
            UiTarget::TextInput => {
                self.doc.focus = FocusField::TextContent;
                self.doc.status = String::from("Editing text node — type text, Enter to confirm");
            }
            UiTarget::FinishPenOrAdd => {
                if !self.doc.pen_draft.is_empty() {
                    self.doc.finish_pen_path(false);
                } else {
                    let t = self.doc.tool;
                    self.doc.add_quick_shape(t);
                }
            }
            UiTarget::FilenameInput => {
                self.doc.focus = FocusField::Filename;
                self.doc.status = String::from("Editing SVG path — press Enter to save");
            }
            UiTarget::FileRow(row) => {
                if let Some(path) = self.doc.home_files.get(row).cloned() {
                    if let Err(e) = self.doc.open_svg_from_fs(&self.fs, &path) {
                        self.doc.status = format!("Open failed: {e}");
                    }
                }
            }
            UiTarget::Viewport => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;

        // Textbox editing mode
        if self.doc.focus != FocusField::None && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    if self.doc.focus == FocusField::Filename {
                        if let Err(e) = self.doc.save_svg_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::Filename => {
                            self.doc.file_path.pop();
                        }
                        FocusField::TextContent => {
                            let mut cur = String::from(self.doc.selected_text_content());
                            cur.pop();
                            self.doc.set_selected_text_content(&cur);
                        }
                        FocusField::None => {}
                    }
                    return true;
                }
                _ => {
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..=0x7E).contains(&b) { Some(b as char) } else { None }
                        })
                    });
                    if let Some(ch) = ch {
                        match self.doc.focus {
                            FocusField::Filename => {
                                if self.doc.file_path.len() < 80 {
                                    self.doc.file_path.push(ch);
                                }
                            }
                            FocusField::TextContent => {
                                let mut cur = String::from(self.doc.selected_text_content());
                                if cur.len() < 80 {
                                    cur.push(ch);
                                    self.doc.set_selected_text_content(&cur);
                                }
                            }
                            FocusField::None => {}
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
                    b'z' => return self.doc.undo(),
                    b'y' => return self.doc.redo(),
                    b'd' => return self.doc.duplicate_selected(),
                    b's' => {
                        if let Err(e) = self.doc.save_svg_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        return true;
                    }
                    b'e' => {
                        if let Err(e) = self.doc.export_png_to_fs(&mut self.fs) {
                            self.doc.status = format!("Export PNG failed: {e}");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // Canvas & tool shortcuts
        let step = if self.doc.snap_grid { GRID_STEP } else { 4.0 };
        match vk {
            VK_DELETE | VK_BACK => return self.doc.delete_selected(),
            VK_RETURN => {
                if !self.doc.pen_draft.is_empty() {
                    return self.doc.finish_pen_path(false);
                }
                return false;
            }
            VK_ESCAPE => {
                if !self.doc.pen_draft.is_empty() {
                    return self.doc.finish_pen_path(false);
                }
                self.doc.selected = None;
                self.doc.drag = None;
                return true;
            }
            VK_LEFT => return self.doc.nudge_selected(-step, 0.0),
            VK_RIGHT => return self.doc.nudge_selected(step, 0.0),
            VK_UP => return self.doc.nudge_selected(0.0, -step),
            VK_DOWN => return self.doc.nudge_selected(0.0, step),
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            let new_tool = match b.to_ascii_lowercase() {
                b'v' => Some(Tool::Select),
                b'p' => Some(Tool::Pen),
                b'r' => Some(Tool::Rect),
                b'u' => Some(Tool::RoundRect),
                b'e' => Some(Tool::Ellipse),
                b's' => Some(Tool::StarPoly),
                b'l' => Some(Tool::Line),
                b't' => Some(Tool::Text),
                _ => None,
            };
            if let Some(t) = new_tool {
                if self.doc.tool == Tool::Pen && !self.doc.pen_draft.is_empty() {
                    self.doc.finish_pen_path(false);
                }
                self.doc.tool = t;
                self.doc.status = format!("Tool: {}", t.name());
                return true;
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let hit = layout::hit_ui(
            x,
            y,
            self.doc.inspector_tab,
            self.doc.layers.len().min(MAX_VISIBLE_LAYERS),
            semantic::visible_active_shapes(&self.doc),
            self.doc.home_files.len().min(MAX_VISIBLE_FILES),
        );
        match hit {
            Some(UiTarget::TextInput | UiTarget::FilenameInput) => CURSOR_IBEAM,
            Some(UiTarget::Viewport) => match self.doc.tool {
                Tool::Select => {
                    if self.doc.drag.is_some() { CURSOR_SIZEALL } else { CURSOR_ARROW }
                }
                _ => CURSOR_CROSS,
            },
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Drawing
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "VectorStudio Pro - SVG 1.1 Vector Illustration *"
        } else {
            "VectorStudio Pro - SVG 1.1 Vector Illustration"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_tool_rail(&mut surf, p);
        self.draw_viewport(&mut surf);
        self.draw_inspector(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        self.publish_semantic(client, win);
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

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );
        let has_sel = self.doc.selected.is_some();

        self.draw_pill(surf, layout::new_btn_rect(), "New", false, true, self.hover == Some(UiTarget::NewDoc), p);
        self.draw_pill(surf, layout::open_btn_rect(), "Open", self.doc.inspector_tab == InspectorTab::Files, true, self.hover == Some(UiTarget::OpenHome), p);

        // Primary Save SVG accent pill
        let sr = layout::save_svg_rect();
        let sbg = if self.hover == Some(UiTarget::SaveSvg) { theme::ACCENT } else { c(p.selection) };
        surf.fill_rounded_rect(sr, 4, sbg);
        surf.draw_rounded_outline(sr, 4, c(p.accent));
        let slbl = "Save SVG";
        let stw = fonts::text_width(Weight::Bold, 12, slbl);
        fonts::draw_text(
            surf, &self.font, Weight::Bold, 12,
            sr.left + (sr.width() - stw) / 2,
            sr.top + (sr.height() - FONT_H) / 2,
            slbl, c(p.on_selection), sr,
        );

        self.draw_pill(surf, layout::export_png_rect(), "PNG", false, true, self.hover == Some(UiTarget::ExportPng), p);
        self.draw_pill(surf, layout::export_pdf_rect(), "PDF", false, true, self.hover == Some(UiTarget::ExportPdf), p);

        surf.fill_rect(Rect::from_xywh(242, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);
        self.draw_pill(surf, layout::dup_rect(), "Dup", false, has_sel, self.hover == Some(UiTarget::Dup), p);
        self.draw_pill(surf, layout::del_rect(), "Del", false, has_sel, self.hover == Some(UiTarget::Del), p);

        surf.fill_rect(Rect::from_xywh(413, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::front_rect(), "Front", false, has_sel, self.hover == Some(UiTarget::Front), p);
        self.draw_pill(surf, layout::back_rect(), "Back", false, has_sel, self.hover == Some(UiTarget::Back), p);

        surf.fill_rect(Rect::from_xywh(510, 39, 1, 22), c(p.line));
        for (i, a) in AlignKind::ALL.iter().copied().enumerate() {
            self.draw_pill(surf, layout::align_rect(i), a.short_label(), false, has_sel, self.hover == Some(UiTarget::Align(i)), p);
        }

        surf.fill_rect(Rect::from_xywh(672, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::rot15_rect(), "R+15", false, has_sel, self.hover == Some(UiTarget::Rot15), p);
        self.draw_pill(surf, layout::scale_down_rect(), "S-", false, has_sel, self.hover == Some(UiTarget::ScaleDown), p);
        self.draw_pill(surf, layout::scale_up_rect(), "S+", false, has_sel, self.hover == Some(UiTarget::ScaleUp), p);

        surf.fill_rect(Rect::from_xywh(781, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::snap_rect(), "Snap", self.doc.snap_grid, true, self.hover == Some(UiTarget::SnapToggle), p);
        self.draw_pill(surf, layout::handles_rect(), "Hndls", self.doc.show_handles, true, self.hover == Some(UiTarget::HandlesToggle), p);
    }

    fn draw_tool_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOL_RAIL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOL_RAIL_RECT.right - 1, TOOL_RAIL_RECT.top, TOOL_RAIL_RECT.right, TOOL_RAIL_RECT.bottom),
            c(p.line),
        );

        for (i, tool) in Tool::ALL.iter().copied().enumerate() {
            let r = layout::tool_rect(i);
            let active = self.doc.tool == tool;
            let hovered = self.hover == Some(UiTarget::Tool(i));
            self.draw_pill(surf, r, tool.short_label(), active, true, hovered, p);
        }

        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 8, 224, "Fill", c(p.muted), TOOL_RAIL_RECT);
        for i in 0..SWATCH_COUNT {
            let r = layout::fill_swatch_rect(i);
            let col = swatch_color(i).to_gui_color();
            surf.fill_rounded_rect(r, 3, col);
            let border = if self.doc.fill_idx == i { theme::ACCENT } else { c(p.line) };
            surf.draw_rounded_outline(r, 3, border);
        }
        self.draw_pill(surf, layout::grad_toggle_rect(), "Grad", self.doc.use_gradient, true, self.hover == Some(UiTarget::GradToggle), p);

        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 8, 354, "Stroke", c(p.muted), TOOL_RAIL_RECT);
        for i in 0..SWATCH_COUNT {
            let r = layout::stroke_swatch_rect(i);
            let col = swatch_color(i).to_gui_color();
            surf.fill_rounded_rect(r, 3, col);
            let border = if self.doc.stroke_idx == i { theme::ACCENT } else { c(p.line) };
            surf.draw_rounded_outline(r, 3, border);
        }

        let wlbl = format!("W:{}px", self.doc.stroke_width as i32);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 8, 456, &wlbl, c(p.muted), TOOL_RAIL_RECT);
        self.draw_pill(surf, layout::stroke_w_down_rect(), "-", false, self.doc.stroke_width > 0.0, self.hover == Some(UiTarget::StrokeWidthDown), p);
        self.draw_pill(surf, layout::stroke_w_up_rect(), "+", false, self.doc.stroke_width < 16.0, self.hover == Some(UiTarget::StrokeWidthUp), p);
        self.draw_pill(
            surf,
            layout::artboard_theme_rect(),
            if self.doc.artboard_dark { "Dark" } else { "Paper" },
            self.doc.artboard_dark,
            true,
            self.hover == Some(UiTarget::ArtboardTheme),
            p,
        );
        self.draw_pill(
            surf,
            layout::star_poly_mode_rect(),
            if self.doc.star_mode { "Star" } else { "Hex" },
            self.doc.star_mode,
            true,
            self.hover == Some(UiTarget::StarPolyMode),
            p,
        );
    }

    fn ensure_artboard_cache(&mut self, art_rect: Rect, xf: ViewXform, fmt: PixelFormat) {
        let cw = art_rect.width().max(1) as u32;
        let ch = art_rect.height().max(1) as u32;
        let key = (
            self.doc.artboard_rev,
            self.doc.artboard_w,
            self.doc.artboard_h,
            self.doc.artboard_dark,
            self.doc.snap_grid,
            cw,
            ch,
            fmt,
        );
        if self.art_cache_key == Some(key)
            && self.art_cache_w == cw
            && self.art_cache_h == ch
            && self.art_cache.len() == (cw as usize) * (ch as usize) * 4
        {
            return;
        }

        let need = (cw as usize) * (ch as usize) * 4;
        if self.art_cache.len() != need {
            self.art_cache.resize(need, 0);
        }
        self.art_cache_w = cw;
        self.art_cache_h = ch;

        let local_rect = Rect::from_xywh(0, 0, cw as i32, ch as i32);
        let local_xf = ViewXform { ox: 0.0, oy: 0.0, scale: xf.scale };

        if let Some(mut cache_surf) =
            SurfaceMut::new(cw, ch, (cw as usize) * 4, fmt, &mut self.art_cache)
        {
            cache_surf.fill_rect(local_rect, self.doc.artboard_bg().to_gui_color());

            // Optional Snap Grid dots inside artboard
            if self.doc.snap_grid {
                let dot_col = if self.doc.artboard_dark {
                    Color::rgb(51, 65, 85)
                } else {
                    Color::rgb(203, 213, 225)
                };
                let mut gx = GRID_STEP;
                while gx < self.doc.artboard_w as f32 {
                    let mut gy = GRID_STEP;
                    while gy < self.doc.artboard_h as f32 {
                        let sp = local_xf.map(Pt::new(gx, gy));
                        let sx = libm::roundf(sp.x) as i32;
                        let sy = libm::roundf(sp.y) as i32;
                        if local_rect.contains_point(sx, sy) {
                            cache_surf.put_rgb(sx, sy, dot_col);
                        }
                        gy += GRID_STEP;
                    }
                    gx += GRID_STEP;
                }
            }

            // Rasterize all visible vector layers onto cached artboard surface
            for layer in &self.doc.layers {
                if !layer.visible || layer.opacity == 0 {
                    continue;
                }
                for shape in &layer.shapes {
                    if let ShapeKind::Text { x, y, font_size, content } = &shape.kind {
                        let rot = shape_rotation_affine(shape);
                        let pos = local_xf.map(rot.apply(Pt::new(*x, *y)));
                        let col = shape
                            .style
                            .fill
                            .primary_color()
                            .or(shape.style.stroke)
                            .unwrap_or(ColorRgba::from_hex(0x0F172A));
                        let px = libm::roundf((*font_size * local_xf.scale).clamp(12.0, 24.0)) as u16;
                        let cell_top = libm::roundf(pos.y - (*font_size * local_xf.scale) * 0.78) as i32;
                        fonts::draw_text(
                            &mut cache_surf,
                            &self.font,
                            Weight::Bold,
                            px,
                            libm::roundf(pos.x) as i32,
                            cell_top,
                            content,
                            col.to_gui_color(),
                            local_rect,
                        );
                    } else {
                        let mut canvas = SurfaceCanvas { surf: &mut cache_surf, clip: local_rect };
                        rasterize_shape(&mut canvas, shape, layer.opacity, local_xf, false);
                    }
                }
            }
        }
        self.art_cache_key = Some(key);
    }

    fn draw_viewport(&mut self, surf: &mut SurfaceMut<'_>) {
        // Dark studio surround
        surf.fill_rect(VIEWPORT_RECT, Color::rgb(16, 22, 34));

        let (art_rect, xf) = layout::artboard_viewport(self.doc.artboard_w, self.doc.artboard_h);
        surf.draw_drop_shadow(art_rect, 2, 8, VIEWPORT_RECT);

        // Update cached artboard bitmap only when document content/settings changed, then fast-blit
        self.ensure_artboard_cache(art_rect, xf, surf.format);
        let clip = art_rect.intersect(surf.bounds());
        if !clip.is_empty() {
            let dst_stride = surf.stride;
            let src_stride = (self.art_cache_w as usize) * 4;
            let x_off = (clip.left - art_rect.left) as usize;
            let copy_bytes = (clip.width() as usize) * 4;
            for y in clip.top..clip.bottom {
                let sy = (y - art_rect.top) as usize;
                let src_start = sy * src_stride + x_off * 4;
                let dst_start = (y as usize) * dst_stride + (clip.left as usize) * 4;
                surf.data[dst_start..dst_start + copy_bytes]
                    .copy_from_slice(&self.art_cache[src_start..src_start + copy_bytes]);
            }
        }
        surf.draw_rect_outline(art_rect, Color::rgb(71, 85, 105), 1);

        // Live drag creation preview
        if let Some(prev) = self.doc.preview_shape() {
            let mut canvas = SurfaceCanvas { surf, clip: art_rect };
            rasterize_shape(&mut canvas, &prev, 100, xf, false);
        }

        // Active Pen draft path preview + cyan anchors
        if !self.doc.pen_draft.is_empty() {
            let mut canvas = SurfaceCanvas { surf, clip: art_rect };
            let pts: alloc::vec::Vec<Pt> = crate::geom::flatten_bezier_anchors(&self.doc.pen_draft, false, 0.5)
                .into_iter()
                .map(|pt| xf.map(pt))
                .collect();
            stroke_polyline(&mut canvas, &pts, false, 2.0, ColorRgba::from_hex(0x38BDF8), 100);
            for a in &self.doc.pen_draft {
                self.draw_anchor_overlay(surf, art_rect, xf, *a, Color::rgb(56, 189, 248));
            }
        }

        // Illustrator-style cyan selection bounding box + Bezier anchor squares & tangent handles!
        if let Some(sh) = self.doc.selected_shape() {
            let bb = shape_bbox(sh);
            let p0 = xf.map(Pt::new(bb.min_x, bb.min_y));
            let p1 = xf.map(Pt::new(bb.max_x, bb.max_y));
            let sel_r = Rect::new(
                (libm::floorf(p0.x) as i32 - 3).max(VIEWPORT_RECT.left),
                (libm::floorf(p0.y) as i32 - 3).max(VIEWPORT_RECT.top),
                (libm::ceilf(p1.x) as i32 + 3).min(VIEWPORT_RECT.right),
                (libm::ceilf(p1.y) as i32 + 3).min(VIEWPORT_RECT.bottom),
            );
            let cyan = Color::rgb(56, 189, 248);
            surf.draw_rect_outline(sel_r, cyan, 1);
            // Corner resize ticks
            for (hx, hy) in [
                (sel_r.left, sel_r.top),
                (sel_r.right, sel_r.top),
                (sel_r.left, sel_r.bottom),
                (sel_r.right, sel_r.bottom),
            ] {
                let knob = Rect::from_xywh(hx - 3, hy - 3, 6, 6);
                surf.fill_rect(knob, Color::rgb(255, 255, 255));
                surf.draw_rect_outline(knob, cyan, 1);
            }

            if self.doc.show_handles {
                if let ShapeKind::BezierPath { anchors, .. } = &sh.kind {
                    let rot = shape_rotation_affine(sh);
                    for a in anchors {
                        let p = rot.apply(a.pt());
                        let pi = rot.apply(a.in_pt());
                        let po = rot.apply(a.out_pt());
                        let mut ta = *a;
                        ta.x = p.x;
                        ta.y = p.y;
                        ta.in_dx = pi.x - p.x;
                        ta.in_dy = pi.y - p.y;
                        ta.out_dx = po.x - p.x;
                        ta.out_dy = po.y - p.y;
                        self.draw_anchor_overlay(surf, VIEWPORT_RECT, xf, ta, cyan);
                    }
                }
            }
        }
    }

    fn draw_anchor_overlay(
        &self,
        surf: &mut SurfaceMut<'_>,
        clip: Rect,
        xf: ViewXform,
        a: crate::geom::BezierAnchor,
        cyan: Color,
    ) {
        let sp = xf.map(a.pt());
        if a.has_in_handle() {
            let hp = xf.map(a.in_pt());
            {
                let mut canvas = SurfaceCanvas { surf, clip };
                stroke_segment(&mut canvas, sp, hp, 1.2, ColorRgba::from_hex(0x38BDF8), 90);
            }
            let hr = Rect::from_xywh(libm::roundf(hp.x) as i32 - 3, libm::roundf(hp.y) as i32 - 3, 6, 6);
            surf.fill_rounded_rect(hr, 3, Color::rgb(251, 191, 36));
            surf.draw_rounded_outline(hr, 3, cyan);
        }
        if a.has_out_handle() {
            let hp = xf.map(a.out_pt());
            {
                let mut canvas = SurfaceCanvas { surf, clip };
                stroke_segment(&mut canvas, sp, hp, 1.2, ColorRgba::from_hex(0x38BDF8), 90);
            }
            let hr = Rect::from_xywh(libm::roundf(hp.x) as i32 - 3, libm::roundf(hp.y) as i32 - 3, 6, 6);
            surf.fill_rounded_rect(hr, 3, Color::rgb(251, 191, 36));
            surf.draw_rounded_outline(hr, 3, cyan);
        }
        let ar = Rect::from_xywh(libm::roundf(sp.x) as i32 - 3, libm::roundf(sp.y) as i32 - 3, 7, 7);
        surf.fill_rect(ar, Color::rgb(255, 255, 255));
        surf.draw_rect_outline(ar, cyan, 1);
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(INSPECTOR_RECT.left, INSPECTOR_RECT.top, INSPECTOR_RECT.left + 1, INSPECTOR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(
            surf,
            layout::tab_layers_rect(),
            "Layers & Style",
            self.doc.inspector_tab == InspectorTab::LayersStyle,
            true,
            self.hover == Some(UiTarget::TabLayers),
            p,
        );
        self.draw_pill(
            surf,
            layout::tab_files_rect(),
            "Files",
            self.doc.inspector_tab == InspectorTab::Files,
            true,
            self.hover == Some(UiTarget::TabFiles),
            p,
        );

        match self.doc.inspector_tab {
            InspectorTab::LayersStyle => self.draw_inspector_layers(surf, p),
            InspectorTab::Files => self.draw_inspector_files(surf, p),
        }
    }

    fn draw_inspector_layers(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let lh = format!("Layers ({})", self.doc.layers.len());
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 692, 109, &lh, c(p.text), INSPECTOR_RECT);
        self.draw_pill(surf, layout::add_layer_rect(), "+ Layer", false, true, self.hover == Some(UiTarget::AddLayer), p);

        let vis_layers = self.doc.layers.len().min(MAX_VISIBLE_LAYERS);
        for row in 0..vis_layers {
            let layer = &self.doc.layers[row];
            self.draw_pill(
                surf,
                layout::layer_vis_rect(row),
                if layer.visible { "V" } else { "-" },
                layer.visible,
                true,
                self.hover == Some(UiTarget::LayerVis(row)),
                p,
            );
            let lbl = format!("{} ({})", layer.name, layer.shapes.len());
            self.draw_pill(
                surf,
                layout::layer_row_rect(row),
                &lbl,
                self.doc.active_layer == row,
                true,
                self.hover == Some(UiTarget::LayerRow(row)),
                p,
            );
        }

        // Objects in active layer (scrollable with ^ / v buttons)
        let total_shapes = self.doc.active_layer_shape_count();
        let max_scroll = self.doc.max_shape_scroll();
        let scroll = self.doc.shape_scroll.min(max_scroll);
        let obj_hdr = if total_shapes > MAX_VISIBLE_SHAPES {
            let start = scroll + 1;
            let end = (scroll + MAX_VISIBLE_SHAPES).min(total_shapes);
            format!("Objects {start}-{end}/{total_shapes}")
        } else {
            format!("Objects ({total_shapes})")
        };
        let obj_hdr_clip = Rect::new(690, 234, 844, 256);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 692, 238, &obj_hdr, c(p.muted), obj_hdr_clip);
        self.draw_pill(
            surf,
            layout::shape_scroll_up_rect(),
            "^",
            false,
            scroll > 0,
            self.hover == Some(UiTarget::ShapeScrollUp),
            p,
        );
        self.draw_pill(
            surf,
            layout::shape_scroll_down_rect(),
            "v",
            false,
            scroll < max_scroll,
            self.hover == Some(UiTarget::ShapeScrollDown),
            p,
        );
        if let Some(layer) = self.doc.layers.get(self.doc.active_layer) {
            let vis_shapes = layer.shapes.len().saturating_sub(scroll).min(MAX_VISIBLE_SHAPES);
            for row in 0..vis_shapes {
                let rev_idx = layer.shapes.len() - 1 - (scroll + row);
                let sh = &layer.shapes[rev_idx];
                let lbl = format!("{} : {}", sh.kind.type_name(), sh.name);
                self.draw_pill(
                    surf,
                    layout::shape_row_rect(row),
                    &lbl,
                    self.doc.selected == Some(sh.id),
                    true,
                    self.hover == Some(UiTarget::ShapeRow(row)),
                    p,
                );
            }
        }

        // Selected Object Properties
        let ir = layout::selected_info_rect();
        surf.fill_rounded_rect(ir, 4, c(p.surface));
        surf.draw_rounded_outline(ir, 4, c(p.line));
        if let Some(sh) = self.doc.selected_shape() {
            let bb = shape_bbox(sh);
            let l1 = format!("{}  Rot:{} deg", sh.kind.type_name(), sh.style.rotation_deg as i32);
            let l2 = format!("X:{} Y:{} W:{} H:{}", bb.min_x as i32, bb.min_y as i32, bb.width() as i32, bb.height() as i32);
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, ir.left + 6, ir.top + 2, &l1, c(p.text), ir);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, ir.left + 6, ir.top + 17, &l2, c(p.muted), ir);
        } else {
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, ir.left + 6, ir.top + 9, "No object selected", c(p.muted), ir);
        }

        let has_sel = self.doc.selected.is_some();
        self.draw_pill(surf, layout::opacity_down_rect(), "-10", false, has_sel, self.hover == Some(UiTarget::OpacityDown), p);
        let oplbl = format!("Opacity {}%", self.doc.opacity);
        let ow = fonts::text_width(Weight::Regular, 12, &oplbl);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 792 - ow / 2, 402, &oplbl, c(p.text), INSPECTOR_RECT);
        self.draw_pill(surf, layout::opacity_up_rect(), "+10", false, has_sel, self.hover == Some(UiTarget::OpacityUp), p);

        self.draw_pill(surf, layout::prop_grad_toggle_rect(), "Gradient", self.doc.use_gradient, true, self.hover == Some(UiTarget::PropGradToggle), p);
        let albl = format!("Ang {}d", self.doc.gradient_angle as i32);
        self.draw_pill(surf, layout::prop_grad_angle_rect(), &albl, false, true, self.hover == Some(UiTarget::PropGradAngle), p);

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 692, 454, "Text Node Content:", c(p.muted), INSPECTOR_RECT);
        self.draw_textbox(
            surf,
            layout::text_input_rect(),
            self.doc.selected_text_content(),
            "Click to edit text...",
            self.doc.focus == FocusField::TextContent,
            p,
        );

        let pen_lbl = if !self.doc.pen_draft.is_empty() {
            format!("Finish Pen ({} pts)", self.doc.pen_draft.len())
        } else {
            format!("+ Add {}", self.doc.tool.name())
        };
        self.draw_pill(surf, layout::finish_pen_or_add_rect(), &pen_lbl, !self.doc.pen_draft.is_empty(), true, self.hover == Some(UiTarget::FinishPenOrAdd), p);

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 692, 525, "SVG File:", c(p.muted), INSPECTOR_RECT);
        self.draw_textbox(
            surf,
            layout::filename_quick_rect(),
            &self.doc.file_path,
            "/home/artwork.svg",
            self.doc.focus == FocusField::Filename,
            p,
        );
    }

    fn draw_inspector_files(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 692, 108, "SVG Path (/home):", c(p.text), INSPECTOR_RECT);
        self.draw_textbox(
            surf,
            layout::files_path_input_rect(),
            &self.doc.file_path,
            "/home/artwork.svg",
            self.doc.focus == FocusField::Filename,
            p,
        );
        self.draw_pill(surf, layout::files_save_rect(), "Save", false, true, self.hover == Some(UiTarget::FilesSave), p);
        self.draw_pill(surf, layout::files_load_rect(), "Load", false, true, self.hover == Some(UiTarget::FilesLoad), p);
        self.draw_pill(surf, layout::files_refresh_rect(), "Refresh", false, true, self.hover == Some(UiTarget::FilesRefresh), p);
        self.draw_pill(surf, layout::files_export_png_rect(), "Export PNG", false, true, self.hover == Some(UiTarget::FilesExportPng), p);
        self.draw_pill(surf, layout::files_export_pdf_rect(), "Export PDF", false, true, self.hover == Some(UiTarget::FilesExportPdf), p);

        let fl_hdr = format!("/home/*.svg ({})", self.doc.home_files.len());
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 692, 226, &fl_hdr, c(p.muted), INSPECTOR_RECT);
        let vis = self.doc.home_files.len().min(MAX_VISIBLE_FILES);
        for row in 0..vis {
            let path = &self.doc.home_files[row];
            let name = path.rsplit('/').next().unwrap_or(path.as_str());
            self.draw_pill(
                surf,
                layout::file_row_rect(row),
                name,
                self.doc.file_path == *path,
                true,
                self.hover == Some(UiTarget::FileRow(row)),
                p,
            );
        }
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
        surf.fill_rounded_rect(rect, 4, theme::INPUT_BG);
        surf.draw_rounded_outline(rect, 4, if focused { theme::ACCENT } else { c(p.line) });
        let (text, ink) = if value.is_empty() {
            (placeholder, c(p.muted))
        } else {
            (value, c(p.text))
        };
        let disp = if focused { format!("{text}|") } else { String::from(text) };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            rect.left + 6,
            rect.top + (rect.height() - FONT_H) / 2,
            &disp,
            ink,
            rect,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let line = format!(
            "Tool: {}  |  {}x{}  |  {}L / {} Obj  |  Snap:{}  |  ({},{})  |  {}",
            self.doc.tool.name(),
            self.doc.artboard_w,
            self.doc.artboard_h,
            self.doc.layers.len(),
            self.doc.total_shapes(),
            if self.doc.snap_grid { "ON" } else { "OFF" },
            self.doc.cursor_art.x as i32,
            self.doc.cursor_art.y as i32,
            self.doc.status
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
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
        "VectorStudio Pro",
    ) else {
        return 2;
    };

    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        for ev in client.drain_events() {
            let prev_active = win.active;
            let prev_focused = win.focused;
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => return 0,
                UiEvent::CloseRequest(_) => {
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) => {
                    redraw = true;
                }
                UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                        app.doc.drag = None;
                    }
                    if win.active != prev_active || win.focused != prev_focused {
                        redraw = true;
                    }
                }
                UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    redraw |= app.handle_key(k.vk, k.modifiers, k.input);
                }
                UiEvent::SemanticAct(act) => {
                    if act.wid != win.wid {
                        let _ = client.reply_semantic_act(
                            act.act_id,
                            act.wid,
                            winproto::SEM_ACT_STATUS_NOT_FOUND,
                            winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
                        );
                    } else {
                        let arg_len = (act.arg_len as usize).min(act.arg.len());
                        let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                        let parsed = match act.action {
                            winproto::SEM_ACT_INVOKE => Some(app_semantic::SemanticAction::Invoke),
                            winproto::SEM_ACT_SET_VALUE => Some(app_semantic::SemanticAction::SetValue(arg_str)),
                            winproto::SEM_ACT_TOGGLE => Some(app_semantic::SemanticAction::Toggle),
                            winproto::SEM_ACT_SELECT => Some(app_semantic::SemanticAction::Select),
                            winproto::SEM_ACT_FOCUS => Some(app_semantic::SemanticAction::Focus),
                            _ => None,
                        };
                        let outcome = match parsed {
                            Some(a) => {
                                let app_ref = &mut *app;
                                semantic::handle_semantic_act(
                                    &mut app_ref.doc,
                                    &mut app_ref.fs,
                                    act.node_id,
                                    a,
                                )
                            }
                            None => app_semantic::SemanticOutcome::Unsupported,
                        };
                        let (status, flags) = match outcome {
                            app_semantic::SemanticOutcome::Ok => {
                                app.draw(&mut client, &mut win);
                                last_win_pos = (win.x, win.y);
                                redraw = false;
                                (
                                    winproto::SEM_ACT_STATUS_OK,
                                    winproto::SEM_ACT_RES_WIN32_NATIVE,
                                )
                            }
                            app_semantic::SemanticOutcome::Unsupported => (
                                winproto::SEM_ACT_STATUS_UNSUPPORTED,
                                winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
                            ),
                            app_semantic::SemanticOutcome::NotFound => (
                                winproto::SEM_ACT_STATUS_NOT_FOUND,
                                winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
                            ),
                        };
                        let _ = client.reply_semantic_act(act.act_id, act.wid, status, flags);
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if p.buttons & MK_LBUTTON != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let hit = layout::hit_ui(
                                p.x,
                                p.y,
                                app.doc.inspector_tab,
                                app.doc.layers.len().min(MAX_VISIBLE_LAYERS),
                                semantic::visible_active_shapes(&app.doc),
                                app.doc.home_files.len().min(MAX_VISIBLE_FILES),
                            );
                            match hit {
                                Some(UiTarget::Viewport) => {
                                    let (_, xf) = layout::artboard_viewport(app.doc.artboard_w, app.doc.artboard_h);
                                    let art_pt = xf.unmap(p.x as f32, p.y as f32);
                                    app.doc.begin_canvas_press(art_pt);
                                    redraw = true;
                                }
                                Some(target) => {
                                    app.handle_ui_click(target);
                                    redraw = true;
                                }
                                None => {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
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
                            let (_, xf) = layout::artboard_viewport(app.doc.artboard_w, app.doc.artboard_h);
                            let art_pt = xf.unmap(p.x as f32, p.y as f32);
                            redraw |= app.doc.update_canvas_drag(art_pt);
                        } else {
                            if VIEWPORT_RECT.contains_point(p.x, p.y) {
                                let (_, xf) = layout::artboard_viewport(app.doc.artboard_w, app.doc.artboard_h);
                                app.doc.cursor_art = xf.unmap(p.x as f32, p.y as f32);
                            }
                            let nh = layout::hit_ui(
                                p.x,
                                p.y,
                                app.doc.inspector_tab,
                                app.doc.layers.len().min(MAX_VISIBLE_LAYERS),
                                semantic::visible_active_shapes(&app.doc),
                                app.doc.home_files.len().min(MAX_VISIBLE_FILES),
                            );
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.doc.drag.is_some() {
                            redraw |= app.doc.finish_canvas_drag();
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        if redraw {
            app.draw(&mut client, &mut win);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }
        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
