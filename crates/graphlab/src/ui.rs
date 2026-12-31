//! GraphLab — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//!
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! stack safety, cached `RgbaImage` plot canvas for `<5ms` redraws & semantic actions,
//! Desmos-inspired dark-glass math aesthetic driven by `desktop_theme().palette()`,
//! and guaranteed zero text overflow/clipping via `uitk::fonts::text_width`.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use studio_io::{NativeFs, RgbaImage};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MK_RBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE,
    POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN,
    VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::fixed::{fmt_q16, fmt_q16_compact, q_mul, HALF, Q16, TWO_PI};
use crate::layout::{
    self, UiTarget, CARD_DERIV_RECT, CARD_INTEGRAL_RECT, CARD_POINTS_RECT, EXPR_SLOTS,
    PARAM_COUNT, PLOT_CARD_RECT, PLOT_H, PLOT_INNER_RECT, PLOT_W, PRESET_COUNT, SIDEBAR_RECT,
    STATUS_RECT, TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y, WORKSPACE_RECT,
};
use crate::model::{
    now_ms, CoordMode, FocusField, GraphDocument, PARAM_MAX, PARAM_MIN, PARAM_NAMES, PARAM_STEP,
    PRESET_NAMES,
};
use crate::plot::{plot_fingerprint, px_to_world, render_plot_rgba};
use crate::semantic;

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn rgb_col(rgb: (u8, u8, u8)) -> Color {
    Color::rgb(rgb.0, rgb.1, rgb.2)
}

#[inline]
fn is_dark_palette(p: &gui_core::appearance::Palette) -> bool {
    let col = c(p.surface);
    // Pure integer perceptual luminance check (< 128 => dark)
    let lum = (col.r as u32 * 299 + col.g as u32 * 587 + col.b as u32 * 114) / 1000;
    lum < 128
}

/// Measure with `uitk::fonts::text_width` and truncate cleanly with `..` so text NEVER overflows `max_w`.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    PlotPan {
        start_x: i32,
        start_y: i32,
        orig_x_min: Q16,
        orig_x_max: Q16,
        orig_y_min: Q16,
        orig_y_max: Q16,
        moved: bool,
    },
    PlotTrace,
    ParamSlider(usize),
    TraceSlider,
}

pub struct App {
    doc: GraphDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    drag: DragMode,
    plot_cache: Option<(u64, RgbaImage)>,
    semantic_hash: u64,
    edit_dirty: bool,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: GraphDocument::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            drag: DragMode::None,
            plot_cache: None,
            semantic_hash: 0,
            edit_dirty: false,
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn flush_sem_log(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let _ = self.doc.sem_log.flush_to_os(client, win.wid);
    }

    fn log_exit(&mut self, client: &mut GuiClient, win: &ShmWindow, reason: &str) {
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
            "graphlab",
            reason,
        );
        self.flush_sem_log(client, win);
    }

    fn ensure_plot_cache(&mut self, dark_mode: bool) {
        let fp = plot_fingerprint(&self.doc, dark_mode, PLOT_W, PLOT_H);
        let hit = self.plot_cache.as_ref().is_some_and(|(h, _)| *h == fp);
        if !hit {
            let img = render_plot_rgba(&self.doc, PLOT_W, PLOT_H, dark_mode);
            self.plot_cache = Some((fp, img));
        }
    }

    fn slider_x_to_param(x: i32, rect: Rect) -> Q16 {
        let pad = 6;
        let inner_w = (rect.width() - pad * 2).max(1) as i128;
        let rel = (x - (rect.left + pad)).clamp(0, inner_w as i32) as i128;
        let span = (PARAM_MAX - PARAM_MIN) as i128;
        let raw = PARAM_MIN as i128 + (span * rel) / inner_w;
        // Snap to 0.05 increments (`3277` Q16) for crisp values while dragging
        let step: i128 = 3277;
        let snapped = if raw >= 0 {
            ((raw + step / 2) / step) * step
        } else {
            -((-raw + step / 2) / step) * step
        };
        (snapped as Q16).clamp(PARAM_MIN, PARAM_MAX)
    }

    fn slider_x_to_trace(&self, x: i32, rect: Rect) -> Q16 {
        let pad = 6;
        let inner_w = (rect.width() - pad * 2).max(1) as i128;
        let rel = (x - (rect.left + pad)).clamp(0, inner_w as i32) as i128;
        let (lo, hi) = if self.doc.mode == CoordMode::Polar {
            (0i128, TWO_PI as i128)
        } else {
            (self.doc.x_min as i128, self.doc.x_max as i128)
        };
        let raw = lo + ((hi - lo) * rel) / inner_w;
        raw as Q16
    }

    fn handle_click(&mut self, target: UiTarget, secondary: bool, px: i32, py: i32) {
        self.edit_dirty = false;
        let ts = now_ms();
        match target {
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
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.sem_log.log_human(ts, semantic::NID_PATH_INPUT, "focus", "File Path", "edit");
            }
            UiTarget::ExportSvg => {
                if let Err(e) = self.doc.export_svg_to_fs(&mut self.fs) {
                    self.doc.status = format!("SVG export failed: {e}");
                }
            }
            UiTarget::ExportPng => {
                if let Err(e) = self.doc.export_png_to_fs(&mut self.fs) {
                    self.doc.status = format!("PNG export failed: {e}");
                }
            }
            UiTarget::ExportPdf => {
                if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                    self.doc.status = format!("PDF export failed: {e}");
                }
            }
            UiTarget::Undo => {
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "undo", "Document", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_REDO, "redo", "Document", &st);
            }
            UiTarget::ModeCart => {
                self.doc.set_mode(CoordMode::Cartesian);
                self.doc.sem_log.log_human(ts, semantic::NID_MODE_CART, "mode", "Cartesian", "y=f(x)");
            }
            UiTarget::ModePolar => {
                self.doc.set_mode(CoordMode::Polar);
                self.doc.sem_log.log_human(ts, semantic::NID_MODE_POLAR, "mode", "Polar", "r=f(t)");
            }
            UiTarget::GridToggle => {
                self.doc.toggle_grid();
                self.doc.sem_log.log_human(ts, semantic::NID_GRID, "toggle", "Grid", if self.doc.show_grid { "on" } else { "off" });
            }
            UiTarget::AxesToggle => {
                self.doc.toggle_axes();
                self.doc.sem_log.log_human(ts, semantic::NID_AXES, "toggle", "Axes", if self.doc.show_axes { "on" } else { "off" });
            }
            UiTarget::TangentToggle => {
                self.doc.toggle_tangent();
                self.doc.sem_log.log_human(ts, semantic::NID_TANGENT, "toggle", "Tangent", if self.doc.show_tangent { "on" } else { "off" });
            }
            UiTarget::IntegralToggle => {
                self.doc.toggle_integral();
                self.doc.sem_log.log_human(ts, semantic::NID_INTEGRAL, "toggle", "Integral", if self.doc.show_integral { "on" } else { "off" });
            }
            UiTarget::PointsToggle => {
                self.doc.toggle_points();
                self.doc.sem_log.log_human(ts, semantic::NID_POINTS, "toggle", "Key Points", if self.doc.show_points { "on" } else { "off" });
            }
            UiTarget::ResetView | UiTarget::ViewHome => {
                self.doc.reset_view();
                self.doc.sem_log.log_human(ts, semantic::NID_VIEW_HOME, "view", "Reset", "1:1");
            }
            UiTarget::ViewFit => {
                self.doc.fit_view_y();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_VIEW_FIT, "view", "Auto-Fit", &st);
            }
            UiTarget::Preset(i) => {
                self.doc.load_preset(i);
                self.doc.sem_log.log_human(ts, semantic::NID_PRESET_BASE + i as u32, "preset", PRESET_NAMES[i], "loaded");
            }
            UiTarget::ExprVis(i) => {
                self.doc.toggle_expr_visible(i);
                let vis = if self.doc.slots[i].visible { "on" } else { "off" };
                self.doc.sem_log.log_human(ts, semantic::NID_EXPR_VIS_BASE + i as u32, "toggle", &format!("f{}", i + 1), vis);
            }
            UiTarget::ExprSel(i) => {
                self.doc.set_active_fn(i);
                self.doc.focus = FocusField::None;
                self.doc.sem_log.log_human(ts, semantic::NID_EXPR_SEL_BASE + i as u32, "select", &format!("f{}", i + 1), "active");
            }
            UiTarget::ExprInput(i) => {
                self.doc.focus = FocusField::Expr(i);
                self.doc.set_active_fn(i);
                self.doc.sem_log.log_human(ts, semantic::NID_EXPR_INPUT_BASE + i as u32, "focus", &format!("f{}", i + 1), "edit");
            }
            UiTarget::ParamDec(i) => {
                self.doc.nudge_param(i, -PARAM_STEP);
                self.doc.sem_log.log_human(ts, semantic::NID_PARAM_DEC_BASE + i as u32, "param", PARAM_NAMES[i], &fmt_q16(self.doc.params[i], 2));
            }
            UiTarget::ParamInc(i) => {
                self.doc.nudge_param(i, PARAM_STEP);
                self.doc.sem_log.log_human(ts, semantic::NID_PARAM_INC_BASE + i as u32, "param", PARAM_NAMES[i], &fmt_q16(self.doc.params[i], 2));
            }
            UiTarget::ParamSlider(i) => {
                self.doc.push_undo();
                let val = Self::slider_x_to_param(px, layout::param_slider_rect(i));
                self.doc.set_param(i, val, false);
                self.drag = DragMode::ParamSlider(i);
                self.doc.focus = FocusField::None;
                self.doc.sem_log.log_human(ts, semantic::NID_PARAM_VAL_BASE + i as u32, "slider", PARAM_NAMES[i], &fmt_q16(val, 2));
            }
            UiTarget::TraceDec => {
                self.doc.nudge_trace(-1);
                self.doc.sem_log.log_human(ts, semantic::NID_TRACE_DEC, "trace", "x0", &fmt_q16(self.doc.trace_x, 2));
            }
            UiTarget::TraceInc => {
                self.doc.nudge_trace(1);
                self.doc.sem_log.log_human(ts, semantic::NID_TRACE_INC, "trace", "x0", &fmt_q16(self.doc.trace_x, 2));
            }
            UiTarget::TraceSlider => {
                self.doc.push_undo();
                let val = self.slider_x_to_trace(px, layout::trace_slider_rect());
                self.doc.set_trace_x(val, false);
                self.drag = DragMode::TraceSlider;
                self.doc.focus = FocusField::None;
                self.doc.sem_log.log_human(ts, semantic::NID_TRACE_VAL, "trace", "x0", &fmt_q16(val, 2));
            }
            UiTarget::IntADec => {
                self.doc.nudge_int_a(-HALF);
                self.doc.sem_log.log_human(ts, semantic::NID_INT_A_DEC, "integral", "a", &fmt_q16(self.doc.int_a, 2));
            }
            UiTarget::IntAInc => {
                self.doc.nudge_int_a(HALF);
                self.doc.sem_log.log_human(ts, semantic::NID_INT_A_INC, "integral", "a", &fmt_q16(self.doc.int_a, 2));
            }
            UiTarget::IntBDec => {
                self.doc.nudge_int_b(-HALF);
                self.doc.sem_log.log_human(ts, semantic::NID_INT_B_DEC, "integral", "b", &fmt_q16(self.doc.int_b, 2));
            }
            UiTarget::IntBInc => {
                self.doc.nudge_int_b(HALF);
                self.doc.sem_log.log_human(ts, semantic::NID_INT_B_INC, "integral", "b", &fmt_q16(self.doc.int_b, 2));
            }
            UiTarget::IntBounds => {
                self.doc.set_integral_bounds(0, crate::fixed::PI);
                self.doc.sem_log.log_human(ts, semantic::NID_INT_BOUNDS, "integral", "bounds", "[0, pi]");
            }
            UiTarget::PanLeft => {
                self.doc.pan(-1, 0, 5);
                self.doc.sem_log.log_human(ts, semantic::NID_PAN_LEFT, "pan", "Plot", "left");
            }
            UiTarget::PanRight => {
                self.doc.pan(1, 0, 5);
                self.doc.sem_log.log_human(ts, semantic::NID_PAN_RIGHT, "pan", "Plot", "right");
            }
            UiTarget::PanUp => {
                self.doc.pan(0, 1, 5);
                self.doc.sem_log.log_human(ts, semantic::NID_PAN_UP, "pan", "Plot", "up");
            }
            UiTarget::PanDown => {
                self.doc.pan(0, -1, 5);
                self.doc.sem_log.log_human(ts, semantic::NID_PAN_DOWN, "pan", "Plot", "down");
            }
            UiTarget::ZoomOut => {
                self.doc.zoom(false);
                self.doc.sem_log.log_human(ts, semantic::NID_ZOOM_OUT, "zoom", "Plot", "out");
            }
            UiTarget::ZoomIn => {
                self.doc.zoom(true);
                self.doc.sem_log.log_human(ts, semantic::NID_ZOOM_IN, "zoom", "Plot", "in");
            }
            UiTarget::PlotCanvas => {
                self.doc.focus = FocusField::None;
                if secondary {
                    self.doc.push_undo();
                    self.scrub_trace_from_plot(px, py);
                    self.drag = DragMode::PlotTrace;
                    self.doc.sem_log.log_human(ts, semantic::NID_CANVAS, "trace.scrub", "Plot", &fmt_q16(self.doc.trace_x, 2));
                } else {
                    self.drag = DragMode::PlotPan {
                        start_x: px,
                        start_y: py,
                        orig_x_min: self.doc.x_min,
                        orig_x_max: self.doc.x_max,
                        orig_y_min: self.doc.y_min,
                        orig_y_max: self.doc.y_max,
                        moved: false,
                    };
                }
            }
        }
    }

    fn scrub_trace_from_plot(&mut self, px: i32, py: i32) {
        let rx = (px - PLOT_INNER_RECT.left).clamp(0, PLOT_W as i32 - 1);
        let ry = (py - PLOT_INNER_RECT.top).clamp(0, PLOT_H as i32 - 1);
        let (wx, _wy) = px_to_world(
            rx,
            ry,
            self.doc.x_min,
            self.doc.x_max,
            self.doc.y_min,
            self.doc.y_max,
            PLOT_W as i32,
            PLOT_H as i32,
        );
        if self.doc.mode == CoordMode::Polar {
            let frac = ((rx as i128) * (TWO_PI as i128)) / ((PLOT_W as i128 - 1).max(1));
            self.doc.set_trace_x(frac as Q16, false);
        } else {
            self.doc.set_trace_x(wx, false);
        }
    }

    fn handle_key(&mut self, vk: u16, modifiers: u32, input: u32) -> bool {
        let ctrl = (modifiers & MOD_CTRL) != 0;

        if ctrl {
            let ascii = vk_to_ascii(vk, 0);
            match ascii {
                Some(b'z') | Some(b'Z') => return self.doc.undo(),
                Some(b'y') | Some(b'Y') => return self.doc.redo(),
                Some(b's') | Some(b'S') => {
                    if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                        self.doc.status = format!("Save failed: {e}");
                    }
                    return true;
                }
                _ => {}
            }
        }

        // Focused text editing (Expression slot or FilePath)
        match self.doc.focus {
            FocusField::Expr(idx) => {
                if vk == VK_ESCAPE || vk == VK_RETURN {
                    self.doc.focus = FocusField::None;
                    self.edit_dirty = false;
                    return true;
                }
                if vk == VK_TAB {
                    self.doc.focus = FocusField::Expr((idx + 1) % EXPR_SLOTS);
                    self.doc.set_active_fn((idx + 1) % EXPR_SLOTS);
                    self.edit_dirty = false;
                    return true;
                }
                if vk == VK_BACK {
                    if !self.edit_dirty {
                        self.doc.push_undo();
                        self.edit_dirty = true;
                    }
                    let mut cur = self.doc.slots[idx].text.clone();
                    cur.pop();
                    self.doc.edit_expr_inline(idx, cur);
                    return true;
                }
                let ch = if input >= 0x20 && input < 0x7F {
                    Some(input as u8 as char)
                } else {
                    vk_to_ascii(vk, modifiers).map(|b| b as char)
                };
                if let Some(c) = ch {
                    if self.doc.slots[idx].text.len() < 48 {
                        if !self.edit_dirty {
                            self.doc.push_undo();
                            self.edit_dirty = true;
                        }
                        let mut cur = self.doc.slots[idx].text.clone();
                        cur.push(c);
                        self.doc.edit_expr_inline(idx, cur);
                        return true;
                    }
                }
                return false;
            }
            FocusField::FilePath => {
                if vk == VK_ESCAPE {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                if vk == VK_RETURN {
                    self.doc.focus = FocusField::None;
                    if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                        self.doc.status = format!("Save failed: {e}");
                    }
                    return true;
                }
                if vk == VK_BACK {
                    self.doc.file_path.pop();
                    return true;
                }
                let ch = if input >= 0x20 && input < 0x7F {
                    Some(input as u8 as char)
                } else {
                    vk_to_ascii(vk, modifiers).map(|b| b as char)
                };
                if let Some(c) = ch {
                    if self.doc.file_path.len() < 80 {
                        self.doc.file_path.push(c);
                        return true;
                    }
                }
                return false;
            }
            FocusField::None => {}
        }

        // Global navigation & calculus hotkeys
        let ts = now_ms();
        match vk {
            VK_LEFT => {
                self.doc.pan(-1, 0, 5);
                self.doc.sem_log.log_human(ts, semantic::NID_PAN_LEFT, "key.pan", "Plot", "left");
                return true;
            }
            VK_RIGHT => {
                self.doc.pan(1, 0, 5);
                self.doc.sem_log.log_human(ts, semantic::NID_PAN_RIGHT, "key.pan", "Plot", "right");
                return true;
            }
            VK_UP => {
                self.doc.pan(0, 1, 5);
                self.doc.sem_log.log_human(ts, semantic::NID_PAN_UP, "key.pan", "Plot", "up");
                return true;
            }
            VK_DOWN => {
                self.doc.pan(0, -1, 5);
                self.doc.sem_log.log_human(ts, semantic::NID_PAN_DOWN, "key.pan", "Plot", "down");
                return true;
            }
            _ => {}
        }

        let ascii = if input >= 0x20 && input < 0x7F {
            Some(input as u8)
        } else {
            vk_to_ascii(vk, modifiers)
        };
        match ascii {
            Some(b'+') | Some(b'=') => {
                self.doc.zoom(true);
                self.doc.sem_log.log_human(ts, semantic::NID_ZOOM_IN, "key.zoom", "Plot", "in");
                true
            }
            Some(b'-') | Some(b'_') => {
                self.doc.zoom(false);
                self.doc.sem_log.log_human(ts, semantic::NID_ZOOM_OUT, "key.zoom", "Plot", "out");
                true
            }
            Some(b'0') | Some(b'r') | Some(b'R') => {
                self.doc.reset_view();
                self.doc.sem_log.log_human(ts, semantic::NID_VIEW_HOME, "key.view", "Plot", "reset");
                true
            }
            Some(b'g') | Some(b'G') => {
                self.doc.toggle_grid();
                self.doc.sem_log.log_human(ts, semantic::NID_GRID, "key.toggle", "Grid", if self.doc.show_grid { "on" } else { "off" });
                true
            }
            Some(b't') | Some(b'T') => {
                self.doc.toggle_tangent();
                self.doc.sem_log.log_human(ts, semantic::NID_TANGENT, "key.toggle", "Tangent", if self.doc.show_tangent { "on" } else { "off" });
                true
            }
            Some(b'i') | Some(b'I') => {
                self.doc.toggle_integral();
                self.doc.sem_log.log_human(ts, semantic::NID_INTEGRAL, "key.toggle", "Integral", if self.doc.show_integral { "on" } else { "off" });
                true
            }
            Some(b'p') | Some(b'P') => {
                let next = match self.doc.mode {
                    CoordMode::Cartesian => CoordMode::Polar,
                    CoordMode::Polar => CoordMode::Cartesian,
                };
                self.doc.set_mode(next);
                self.doc.sem_log.log_human(ts, semantic::NID_MODE_POLAR, "key.mode", next.label(), "toggle");
                true
            }
            Some(b'[') => {
                self.doc.nudge_trace(-1);
                self.doc.sem_log.log_human(ts, semantic::NID_TRACE_DEC, "key.trace", "x0", &fmt_q16(self.doc.trace_x, 2));
                true
            }
            Some(b']') => {
                self.doc.nudge_trace(1);
                true
            }
            Some(b'1') => {
                self.doc.load_preset(0);
                true
            }
            Some(b'2') => {
                self.doc.load_preset(1);
                true
            }
            Some(b'3') => {
                self.doc.load_preset(2);
                true
            }
            Some(b'4') => {
                self.doc.load_preset(3);
                true
            }
            _ => false,
        }
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y) {
            Some(UiTarget::PathInput) | Some(UiTarget::ExprInput(_)) => CURSOR_IBEAM,
            Some(UiTarget::PlotCanvas) => CURSOR_CROSS,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering Helpers (guaranteed zero text overflow via fit_text + clip)
    // ========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_text_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        max_w: i32,
        clip: Rect,
    ) {
        let fitted = fit_text(weight, px, text, max_w);
        if !fitted.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, x, y, &fitted, color, clip);
        }
    }

    fn draw_centered_text(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        weight: Weight,
        px: u16,
        text: &str,
        color: Color,
    ) {
        let fitted = fit_text(weight, px, text, rect.width() - 6);
        if fitted.is_empty() {
            return;
        }
        let tw = fonts::text_width(weight, px, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + ((rect.height() - px as i32) / 2).max(1) - 1;
        fonts::draw_text(surf, &self.font, weight, px, tx, ty, &fitted, color, rect);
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
        let border = if active {
            c(p.accent)
        } else if hovered && enabled {
            c(p.accent)
        } else {
            c(p.line)
        };
        let fg = if !enabled {
            c(p.muted)
        } else if active {
            c(p.on_selection)
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        self.draw_centered_text(
            surf,
            rect,
            if active { Weight::Bold } else { Weight::Regular },
            11,
            label,
            fg,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_accent_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        accent: Color,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if hovered { c(p.raised) } else { accent };
        let fg = if hovered { c(p.text) } else { Color::rgb(248, 250, 252) };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, accent);
        self.draw_centered_text(surf, rect, Weight::Bold, 11, label, fg);
    }

    fn draw_input_box(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        text: &str,
        focused: bool,
        error: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = c(p.inset);
        let border = if error {
            c(p.danger)
        } else if focused {
            Color::rgb(34, 211, 238)
        } else {
            c(p.line)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let display = if focused {
            format!("{text}|")
        } else if text.is_empty() {
            String::from("Enter expr...")
        } else {
            String::from(text)
        };
        let col = if text.is_empty() && !focused {
            c(p.muted)
        } else if error {
            c(p.danger)
        } else {
            c(p.text)
        };
        let ty = rect.top + ((rect.height() - 12) / 2).max(2) - 1;
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            rect.left + 7,
            ty,
            &display,
            col,
            rect.width() - 12,
            rect,
        );
    }

    fn blit_plot(&self, surf: &mut SurfaceMut<'_>) {
        let Some((_, img)) = &self.plot_cache else {
            return;
        };
        let dst_x = PLOT_INNER_RECT.left;
        let dst_y = PLOT_INNER_RECT.top;
        let w = (img.width as i32).min(PLOT_INNER_RECT.width());
        let h = (img.height as i32).min(PLOT_INNER_RECT.height());
        let stride = img.width as usize;
        for y in 0..h {
            let row = &img.pixels[(y as usize) * stride..(y as usize) * stride + w as usize];
            for (x, &px) in row.iter().enumerate() {
                let (r, g, b, _) = RgbaImage::unpack(px);
                surf.put_rgb(dst_x + x as i32, dst_y + y, Color::rgb(r, g, b));
            }
        }
    }

    pub fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let p = *desktop_theme().palette();
        let dark = is_dark_palette(&p);
        self.ensure_plot_cache(dark);

        let mut surf = client.surface_mut(win);
        surf.fill_rect(Rect::new(0, 0, WIN_W, WIN_H), c(p.surface));
        widgets::draw_window_frame(&mut surf, &self.font, "GraphLab — Calculus & Graphing Studio", win.active, true);

        self.draw_toolbar(&mut surf, &p);
        self.draw_sidebar(&mut surf, &p);
        self.draw_workspace(&mut surf, &p);
        self.draw_status_bar(&mut surf, &p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), p);
        self.draw_input_box(
            surf,
            layout::path_input_rect(),
            &self.doc.file_path,
            self.doc.focus == FocusField::FilePath,
            false,
            p,
        );

        surf.fill_rect(Rect::from_xywh(269, 39, 1, 20), c(p.line));
        self.draw_accent_pill(surf, layout::export_svg_rect(), "SVG", Color::rgb(14, 116, 144), self.hover == Some(UiTarget::ExportSvg), p);
        self.draw_accent_pill(surf, layout::export_png_rect(), "PNG", Color::rgb(79, 70, 229), self.hover == Some(UiTarget::ExportPng), p);
        self.draw_accent_pill(surf, layout::export_pdf_rect(), "PDF", Color::rgb(190, 24, 93), self.hover == Some(UiTarget::ExportPdf), p);

        surf.fill_rect(Rect::from_xywh(401, 39, 1, 20), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(503, 39, 1, 20), c(p.line));
        self.draw_pill(surf, layout::mode_cart_rect(), "Cart", self.doc.mode == CoordMode::Cartesian, true, self.hover == Some(UiTarget::ModeCart), p);
        self.draw_pill(surf, layout::mode_polar_rect(), "Polar", self.doc.mode == CoordMode::Polar, true, self.hover == Some(UiTarget::ModePolar), p);

        surf.fill_rect(Rect::from_xywh(609, 39, 1, 20), c(p.line));
        self.draw_pill(surf, layout::grid_toggle_rect(), "Grid", self.doc.show_grid, true, self.hover == Some(UiTarget::GridToggle), p);
        self.draw_pill(surf, layout::axes_toggle_rect(), "Axes", self.doc.show_axes, true, self.hover == Some(UiTarget::AxesToggle), p);
        self.draw_pill(surf, layout::tangent_toggle_rect(), "Tan", self.doc.show_tangent, true, self.hover == Some(UiTarget::TangentToggle), p);
        self.draw_pill(surf, layout::integral_toggle_rect(), "Int", self.doc.show_integral, true, self.hover == Some(UiTarget::IntegralToggle), p);
        self.draw_pill(surf, layout::points_toggle_rect(), "Pts", self.doc.show_points, true, self.hover == Some(UiTarget::PointsToggle), p);
        self.draw_pill(surf, layout::reset_view_rect(), "Reset", false, true, self.hover == Some(UiTarget::ResetView), p);
    }

    fn draw_sidebar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(SIDEBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(SIDEBAR_RECT.right - 1, SIDEBAR_RECT.top, SIDEBAR_RECT.right, SIDEBAR_RECT.bottom),
            c(p.line),
        );

        // 1. Presets
        self.draw_text_fit(surf, Weight::Bold, 11, 10, 71, "PRESETS", c(p.muted), 236, SIDEBAR_RECT);
        for i in 0..PRESET_COUNT {
            self.draw_pill(
                surf,
                layout::preset_rect(i),
                PRESET_NAMES[i],
                self.doc.preset_idx == Some(i),
                true,
                self.hover == Some(UiTarget::Preset(i)),
                p,
            );
        }

        // 2. Expressions
        let expr_hdr = format!("EXPRESSIONS ({})", self.doc.mode.short_label());
        self.draw_text_fit(surf, Weight::Bold, 11, 10, 142, &expr_hdr, c(p.muted), 236, SIDEBAR_RECT);
        for i in 0..EXPR_SLOTS {
            let slot = &self.doc.slots[i];
            let col = rgb_col(slot.color);
            let vr = layout::expr_vis_rect(i);
            let sr = layout::expr_sel_rect(i);
            let ir = layout::expr_input_rect(i);

            // Visibility color chip
            surf.fill_rounded_rect(vr, 5, if slot.visible { c(p.raised) } else { c(p.inset) });
            surf.draw_rounded_outline(
                vr,
                5,
                if self.hover == Some(UiTarget::ExprVis(i)) {
                    c(p.accent)
                } else if slot.visible {
                    col
                } else {
                    c(p.line)
                },
            );
            let dot = Rect::from_xywh(vr.left + 7, vr.top + 12, 12, 12);
            if slot.visible {
                surf.fill_rounded_rect(dot, 6, col);
            } else {
                surf.draw_rounded_outline(dot, 6, c(p.muted));
            }

            // Active calculus target selector (f1..f4)
            let is_act = self.doc.active_fn == i;
            self.draw_pill(
                surf,
                sr,
                &format!("f{}", i + 1),
                is_act,
                true,
                self.hover == Some(UiTarget::ExprSel(i)),
                p,
            );

            // Formula textbox
            let is_err = !slot.text.trim().is_empty() && slot.compiled.is_err();
            self.draw_input_box(
                surf,
                ir,
                &slot.text,
                self.doc.focus == FocusField::Expr(i),
                is_err,
                p,
            );
        }

        // 3. Parameter Sliders (a, b, c)
        self.draw_text_fit(surf, Weight::Bold, 11, 10, 338, "PARAMETERS (DRAG / STEP)", c(p.muted), 236, SIDEBAR_RECT);
        for i in 0..PARAM_COUNT {
            self.draw_pill(surf, layout::param_dec_rect(i), "-", false, true, self.hover == Some(UiTarget::ParamDec(i)), p);
            self.draw_pill(surf, layout::param_inc_rect(i), "+", false, true, self.hover == Some(UiTarget::ParamInc(i)), p);

            let sr = layout::param_slider_rect(i);
            let val = self.doc.params[i];
            let frac_num = (val - PARAM_MIN).max(0) as i128;
            let frac_den = (PARAM_MAX - PARAM_MIN).max(1) as i128;
            self.draw_slider_bar(
                surf,
                sr,
                &format!("{} = {}", PARAM_NAMES[i], fmt_q16(val, 2)),
                frac_num,
                frac_den,
                rgb_col(crate::model::EXPR_COLORS[i]),
                self.hover == Some(UiTarget::ParamSlider(i)),
                p,
            );
        }

        // 4. Trace x0 & Integral [a, b]
        self.draw_text_fit(surf, Weight::Bold, 11, 10, 464, "TRACE & INTEGRAL BOUNDS", c(p.muted), 236, SIDEBAR_RECT);
        self.draw_pill(surf, layout::trace_dec_rect(), "<", false, true, self.hover == Some(UiTarget::TraceDec), p);
        self.draw_pill(surf, layout::trace_inc_rect(), ">", false, true, self.hover == Some(UiTarget::TraceInc), p);
        let (tlo, thi) = if self.doc.mode == CoordMode::Polar {
            (0i128, TWO_PI as i128)
        } else {
            (self.doc.x_min as i128, self.doc.x_max as i128)
        };
        self.draw_slider_bar(
            surf,
            layout::trace_slider_rect(),
            &format!("{}0 = {}", self.doc.mode.var_name(), fmt_q16(self.doc.trace_x, 2)),
            (self.doc.trace_x as i128 - tlo).max(0),
            (thi - tlo).max(1),
            Color::rgb(250, 232, 130),
            self.hover == Some(UiTarget::TraceSlider),
            p,
        );

        self.draw_pill(surf, layout::int_a_dec_rect(), "a-", false, true, self.hover == Some(UiTarget::IntADec), p);
        self.draw_pill(surf, layout::int_a_inc_rect(), "a+", false, true, self.hover == Some(UiTarget::IntAInc), p);
        self.draw_pill(
            surf,
            layout::int_bounds_rect(),
            &format!("[{}, {}]", fmt_q16(self.doc.int_a, 2), fmt_q16(self.doc.int_b, 2)),
            self.doc.show_integral,
            true,
            self.hover == Some(UiTarget::IntBounds),
            p,
        );
        self.draw_pill(surf, layout::int_b_dec_rect(), "b-", false, true, self.hover == Some(UiTarget::IntBDec), p);
        self.draw_pill(surf, layout::int_b_inc_rect(), "b+", false, true, self.hover == Some(UiTarget::IntBInc), p);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_bar(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        num: i128,
        den: i128,
        fill_col: Color,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 5, c(p.inset));
        surf.draw_rounded_outline(rect, 5, if hovered { c(p.accent) } else { c(p.line) });

        // Track groove near bottom of slider pill
        let track = Rect::from_xywh(rect.left + 8, rect.bottom - 7, rect.width() - 16, 4);
        surf.fill_rounded_rect(track, 2, c(p.raised));
        let fill_w = ((track.width() as i128 * num.clamp(0, den)) / den.max(1)) as i32;
        if fill_w > 1 {
            surf.fill_rounded_rect(
                Rect::from_xywh(track.left, track.top, fill_w.min(track.width()), track.height()),
                2,
                fill_col,
            );
        }
        // Thumb knob
        let knob_x = (track.left + fill_w - 3).clamp(track.left, track.right - 6);
        surf.fill_rounded_rect(Rect::from_xywh(knob_x, track.top - 2, 6, 8), 3, Color::rgb(248, 250, 252));

        // Centered readout above track
        let lbl_rect = Rect::new(rect.left + 4, rect.top + 2, rect.right - 4, rect.bottom - 9);
        self.draw_centered_text(surf, lbl_rect, Weight::Bold, 11, label, c(p.text));
    }

    fn draw_workspace(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(WORKSPACE_RECT, c(p.surface));

        // 1. Header domain info + viewport nav buttons
        let domain_hdr = format!(
            "{}  |  X:[{}, {}]  Y:[{}, {}]",
            self.doc.mode.label(),
            fmt_q16_compact(self.doc.x_min),
            fmt_q16_compact(self.doc.x_max),
            fmt_q16_compact(self.doc.y_min),
            fmt_q16_compact(self.doc.y_max),
        );
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            266,
            76,
            &domain_hdr,
            c(p.text),
            252,
            Rect::new(264, 70, 520, 96),
        );

        self.draw_pill(surf, layout::pan_left_rect(), "<", false, true, self.hover == Some(UiTarget::PanLeft), p);
        self.draw_pill(surf, layout::pan_right_rect(), ">", false, true, self.hover == Some(UiTarget::PanRight), p);
        self.draw_pill(surf, layout::pan_up_rect(), "^", false, true, self.hover == Some(UiTarget::PanUp), p);
        self.draw_pill(surf, layout::pan_down_rect(), "v", false, true, self.hover == Some(UiTarget::PanDown), p);
        self.draw_pill(surf, layout::zoom_out_rect(), "Zoom-", false, true, self.hover == Some(UiTarget::ZoomOut), p);
        self.draw_pill(surf, layout::zoom_in_rect(), "Zoom+", false, true, self.hover == Some(UiTarget::ZoomIn), p);
        self.draw_pill(surf, layout::view_home_rect(), "1:1", false, true, self.hover == Some(UiTarget::ViewHome), p);
        self.draw_pill(surf, layout::view_fit_rect(), "Fit", false, true, self.hover == Some(UiTarget::ViewFit), p);

        // 2. Cached Plot Canvas Card
        surf.fill_rounded_rect(PLOT_CARD_RECT, 6, c(p.inset));
        self.blit_plot(surf);
        surf.draw_rounded_outline(
            PLOT_CARD_RECT,
            6,
            if self.hover == Some(UiTarget::PlotCanvas) {
                c(p.accent)
            } else {
                c(p.line)
            },
        );

        // 3. Calculus & Analysis Cards (3 glass cards side-by-side)
        self.draw_deriv_card(surf, p);
        self.draw_integral_card(surf, p);
        self.draw_points_card(surf, p);
    }

    fn draw_deriv_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = CARD_DERIV_RECT;
        surf.fill_rounded_rect(r, 6, c(p.bar));
        surf.draw_rounded_outline(r, 6, c(p.line));
        let act_col = rgb_col(self.doc.slots[self.doc.active_fn].color);
        surf.fill_rect(Rect::from_xywh(r.left + 1, r.top + 1, r.width() - 2, 3), act_col);

        let v = self.doc.mode.var_name();
        let hdr = format!("DERIVATIVE · f{}({})", self.doc.active_fn + 1, v);
        self.draw_text_fit(surf, Weight::Bold, 11, r.left + 8, r.top + 9, &hdr, c(p.muted), r.width() - 16, r);

        let fy = self
            .doc
            .analysis
            .trace_y
            .map(|val| fmt_q16(val, 3))
            .unwrap_or_else(|| String::from("undef"));
        let df = self
            .doc
            .analysis
            .trace_deriv
            .map(|val| fmt_q16(val, 3))
            .unwrap_or_else(|| String::from("undef"));

        let l1 = format!("{v}0 = {}   f = {}", fmt_q16(self.doc.trace_x, 2), fy);
        self.draw_text_fit(surf, Weight::Regular, 12, r.left + 8, r.top + 28, &l1, c(p.text), r.width() - 16, r);

        let deriv_lbl = if self.doc.mode == CoordMode::Polar {
            format!("dr/dt = {df}")
        } else {
            format!("f'({v}0) = {df}")
        };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            14,
            r.left + 8,
            r.top + 48,
            &deriv_lbl,
            Color::rgb(250, 232, 130),
            r.width() - 16,
            r,
        );

        let tangent_eq = if self.doc.mode == CoordMode::Polar {
            match self.doc.analysis.trace_polar_xy {
                Some((px, py)) => format!("(x,y) = ({}, {})", fmt_q16(px, 2), fmt_q16(py, 2)),
                None => String::from("Polar trace undefined"),
            }
        } else if let (Some(y0), Some(m)) = (self.doc.analysis.trace_y, self.doc.analysis.trace_deriv) {
            let b_int = q_mul(m, self.doc.trace_x).map(|mx| y0.saturating_sub(mx)).unwrap_or(0);
            let sign = if b_int >= 0 { "+" } else { "-" };
            format!("y = {}x {} {}", fmt_q16(m, 2), sign, fmt_q16(b_int.abs(), 2))
        } else {
            String::from("Tangent unavailable")
        };
        self.draw_text_fit(surf, Weight::Regular, 11, r.left + 8, r.top + 74, &tangent_eq, c(p.muted), r.width() - 16, r);
    }

    fn draw_integral_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = CARD_INTEGRAL_RECT;
        surf.fill_rounded_rect(r, 6, c(p.bar));
        surf.draw_rounded_outline(r, 6, c(p.line));
        surf.fill_rect(Rect::from_xywh(r.left + 1, r.top + 1, r.width() - 2, 3), Color::rgb(34, 211, 238));

        let hdr = if self.doc.mode == CoordMode::Polar {
            format!("POLAR AREA · f{}", self.doc.active_fn + 1)
        } else {
            format!("DEFINITE INTEGRAL · f{}", self.doc.active_fn + 1)
        };
        self.draw_text_fit(surf, Weight::Bold, 11, r.left + 8, r.top + 9, &hdr, c(p.muted), r.width() - 16, r);

        let bounds = format!(
            "Interval [{}, {}]",
            fmt_q16(self.doc.int_a, 2),
            fmt_q16(self.doc.int_b, 2)
        );
        self.draw_text_fit(surf, Weight::Regular, 12, r.left + 8, r.top + 28, &bounds, c(p.text), r.width() - 16, r);

        let val_s = self
            .doc
            .analysis
            .integral
            .map(|v| fmt_q16(v, 3))
            .unwrap_or_else(|| String::from("undef"));
        let big = if self.doc.mode == CoordMode::Polar {
            format!("A = {val_s}")
        } else {
            format!("Int = {val_s}")
        };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            15,
            r.left + 8,
            r.top + 48,
            &big,
            Color::rgb(34, 211, 238),
            r.width() - 16,
            r,
        );

        let sub = if self.doc.show_integral {
            "Simpson N=128 · Shaded ON"
        } else {
            "Simpson N=128 · Shade OFF"
        };
        self.draw_text_fit(surf, Weight::Regular, 11, r.left + 8, r.top + 74, sub, c(p.muted), r.width() - 16, r);
    }

    fn draw_points_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = CARD_POINTS_RECT;
        surf.fill_rounded_rect(r, 6, c(p.bar));
        surf.draw_rounded_outline(r, 6, c(p.line));
        surf.fill_rect(Rect::from_xywh(r.left + 1, r.top + 1, r.width() - 2, 3), Color::rgb(251, 191, 36));

        self.draw_text_fit(surf, Weight::Bold, 11, r.left + 8, r.top + 9, "ROOTS · EXTREMA · f1 n f2", c(p.muted), r.width() - 16, r);

        // Roots row
        surf.fill_rounded_rect(Rect::from_xywh(r.left + 8, r.top + 32, 7, 7), 3, Color::rgb(52, 211, 153));
        let roots_txt = if self.doc.analysis.roots.is_empty() {
            String::from("Roots: none")
        } else {
            let items: Vec<String> = self.doc.analysis.roots.iter().take(3).map(|pt| fmt_q16_compact(pt.x)).collect();
            format!("Roots: {}", items.join(", "))
        };
        self.draw_text_fit(surf, Weight::Regular, 11, r.left + 20, r.top + 28, &roots_txt, c(p.text), r.width() - 26, r);

        // Extrema row
        surf.fill_rounded_rect(Rect::from_xywh(r.left + 8, r.top + 54, 7, 7), 3, Color::rgb(167, 139, 250));
        let ext_txt = if self.doc.analysis.extrema.is_empty() {
            String::from("Extrema: none")
        } else {
            let items: Vec<String> = self
                .doc
                .analysis
                .extrema
                .iter()
                .take(2)
                .map(|pt| format!("({},{})", fmt_q16_compact(pt.x), fmt_q16_compact(pt.y)))
                .collect();
            format!("Extr: {}", items.join(" "))
        };
        self.draw_text_fit(surf, Weight::Regular, 11, r.left + 20, r.top + 50, &ext_txt, c(p.text), r.width() - 26, r);

        // Intersections row
        surf.fill_rounded_rect(Rect::from_xywh(r.left + 8, r.top + 76, 7, 7), 3, Color::rgb(251, 191, 36));
        let int_txt = if self.doc.analysis.intersections.is_empty() {
            String::from("f1 n f2: none")
        } else {
            let items: Vec<String> = self
                .doc
                .analysis
                .intersections
                .iter()
                .take(2)
                .map(|pt| format!("({},{})", fmt_q16_compact(pt.x), fmt_q16_compact(pt.y)))
                .collect();
            format!("f1 n f2: {}", items.join(" "))
        };
        self.draw_text_fit(surf, Weight::Regular, 11, r.left + 20, r.top + 72, &int_txt, c(p.text), r.width() - 26, r);
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1), c(p.line));
        let cursor_part = match self.doc.cursor_world {
            Some((wx, wy)) => format!("({}, {})", fmt_q16(wx, 2), fmt_q16(wy, 2)),
            None => String::from("(-, -)"),
        };
        let line = format!(
            "{}  |  Cursor {}  |  Q16.16 Pure Int  |  {}",
            self.doc.mode.short_label(),
            cursor_part,
            self.doc.status
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            10,
            STATUS_RECT.top + 5,
            &line,
            c(p.text),
            WIN_W - 20,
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
        "GraphLab",
    ) else {
        return 2;
    };

    // Heap-boxed App guarantees 64 KiB bare-metal user stack safety
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    app.flush_sem_log(&mut client, &win);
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
                    app.log_exit(&mut client, &win, "close_request");
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                        app.drag = DragMode::None;
                    }
                    redraw = true;
                    publish_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, &win, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let act_id = act.act_id;
                    let ts = now_ms();
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("graphlab"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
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
                    let inner_logs =
                        core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    for e in inner_logs.entries() {
                        app.doc.sem_log.record(
                            e.ts_ms,
                            e.node_id,
                            if e.act_id != 0 { e.act_id } else { act_id },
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
                        publish_sem = true;
                    }
                    app.flush_sem_log(&mut client, &win);
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        let lbtn = (p.buttons & MK_LBUTTON) != 0;
                        let rbtn = (p.buttons & MK_RBUTTON) != 0;
                        if lbtn || rbtn {
                            if lbtn && win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, &win, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if lbtn && win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            match layout::hit_ui(p.x, p.y) {
                                Some(target) => {
                                    app.handle_click(
                                        target,
                                        rbtn && !lbtn,
                                        p.x,
                                        p.y,
                                    );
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
                            match app.drag {
                                DragMode::ParamSlider(idx) => {
                                    let val = App::slider_x_to_param(p.x, layout::param_slider_rect(idx));
                                    app.doc.set_param(idx, val, false);
                                    redraw = true;
                                }
                                DragMode::TraceSlider => {
                                    let val = app.slider_x_to_trace(p.x, layout::trace_slider_rect());
                                    app.doc.set_trace_x(val, false);
                                    redraw = true;
                                }
                                DragMode::PlotTrace => {
                                    app.scrub_trace_from_plot(p.x, p.y);
                                    redraw = true;
                                }
                                DragMode::PlotPan {
                                    start_x,
                                    start_y,
                                    orig_x_min,
                                    orig_x_max,
                                    orig_y_min,
                                    orig_y_max,
                                    moved,
                                } => {
                                    let dpx = p.x - start_x;
                                    let dpy = p.y - start_y;
                                    if moved || dpx.abs() > 3 || dpy.abs() > 3 {
                                        if !moved {
                                            app.doc.push_undo();
                                        }
                                        let x_span = (orig_x_max - orig_x_min) as i128;
                                        let y_span = (orig_y_max - orig_y_min) as i128;
                                        let wx_delta = -((x_span * dpx as i128) / (PLOT_W as i128)) as Q16;
                                        let wy_delta = ((y_span * dpy as i128) / (PLOT_H as i128)) as Q16;
                                        app.doc.x_min = orig_x_min.saturating_add(wx_delta);
                                        app.doc.x_max = orig_x_max.saturating_add(wx_delta);
                                        app.doc.y_min = orig_y_min.saturating_add(wy_delta);
                                        app.doc.y_max = orig_y_max.saturating_add(wy_delta);
                                        app.doc.recompute_analysis();
                                        app.drag = DragMode::PlotPan {
                                            start_x,
                                            start_y,
                                            orig_x_min,
                                            orig_x_max,
                                            orig_y_min,
                                            orig_y_max,
                                            moved: true,
                                        };
                                        redraw = true;
                                    }
                                }
                                DragMode::None => {
                                    let nh = layout::hit_ui(p.x, p.y);
                                    let new_world = if PLOT_INNER_RECT.contains_point(p.x, p.y) {
                                        Some(px_to_world(
                                            p.x - PLOT_INNER_RECT.left,
                                            p.y - PLOT_INNER_RECT.top,
                                            app.doc.x_min,
                                            app.doc.x_max,
                                            app.doc.y_min,
                                            app.doc.y_max,
                                            PLOT_W as i32,
                                            PLOT_H as i32,
                                        ))
                                    } else {
                                        None
                                    };
                                    if nh != app.hover || new_world != app.doc.cursor_world {
                                        app.hover = nh;
                                        app.doc.cursor_world = new_world;
                                        redraw = true;
                                    }
                                }
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if let DragMode::PlotPan { moved: false, start_x, start_y, .. } = app.drag {
                            // Single click inside plot snaps trace cursor x0 cleanly!
                            app.doc.push_undo();
                            app.scrub_trace_from_plot(start_x, start_y);
                            let v = fmt_q16(app.doc.trace_x, 2);
                            app.doc.sem_log.log_human(now_ms(), semantic::NID_CANVAS, "trace.click", "Plot", &v);
                            redraw = true;
                            publish_sem = true;
                        } else if app.drag != DragMode::None {
                            app.doc.sem_log.log_human(now_ms(), semantic::NID_CANVAS, "drag.commit", "Plot", "done");
                            publish_sem = true;
                        }
                        app.drag = DragMode::None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if PLOT_CARD_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.zoom(true);
                                app.doc.sem_log.log_human(now_ms(), semantic::NID_CANVAS, "wheel.zoom", "Plot", "in");
                                redraw = true;
                                publish_sem = true;
                            } else if p.wheel < 0 {
                                app.doc.zoom(false);
                                app.doc.sem_log.log_human(now_ms(), semantic::NID_CANVAS, "wheel.zoom", "Plot", "out");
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
        app.flush_sem_log(&mut client, &win);

        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
