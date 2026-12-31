//! PoseSketch — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB stack safety,
//! dark-glass figure-study aesthetic, ZERO text overflow/clipping (every label measured via
//! `uitk::fonts::text_width` and fitted cleanly), cached 3D framebuffer blit (<1ms).

use alloc::{boxed::Box, format, string::String};
use app_semantic::{
    dispatch_semantic_act_logged, LogActor, LogKind, LogLevel, SemanticLogger,
};
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use studio_io::{NativeFs, RgbaImage};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MK_RBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
    WS_VISIBLE,
};

use crate::engine::{CameraPreset, FocusField, LightPreset, PoseDocument};
use crate::layout::{
    self, Axis, UiTarget, LEFT_PANEL_RECT, RIGHT_PANEL_RECT, STATUS_RECT, TOOLBAR_RECT,
    VIEWPORT_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::math3d::Q12;
use crate::render3d::DisplayMode;
use crate::semantic::{
    self, NID_APP_CTL, NID_CAM_PITCH_DEC, NID_CAM_PITCH_INC, NID_CAM_PRESET_BASE,
    NID_CAM_YAW_DEC, NID_CAM_YAW_INC, NID_CAM_ZOOM_DEC, NID_CAM_ZOOM_INC, NID_EXPORT_PNG,
    NID_EXPORT_SVG, NID_GRID_TOGGLE, NID_HANDLES_TOGGLE, NID_JOINT_BASE, NID_LIGHT_AZ_DEC,
    NID_LIGHT_AZ_INC, NID_LIGHT_EL_DEC, NID_LIGHT_EL_INC, NID_LIGHT_PRESET_BASE, NID_LOAD,
    NID_MIRROR, NID_MODE_BASE, NID_PATH_INPUT, NID_PITCH_DEC, NID_PITCH_INC, NID_PITCH_SLIDER,
    NID_POSE_PRESET_BASE, NID_REDO, NID_RESET_JOINT, NID_RESET_POSE, NID_ROLL_DEC, NID_ROLL_INC,
    NID_ROLL_SLIDER, NID_SAVE, NID_STAGE, NID_STEP_TOGGLE, NID_UNDO, NID_YAW_DEC, NID_YAW_INC,
    NID_YAW_SLIDER,
};
use crate::skeleton::{JOINT_COUNT, JOINT_SPECS, JOINT_UI_ORDER, PosePreset};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    Orbit { last_x: i32, last_y: i32 },
    Light { last_x: i32, last_y: i32 },
    AxisScrub { axis: Axis },
}

pub struct App {
    doc: PoseDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    stage_drag: Option<DragMode>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = PoseDocument::new();
        let ts = now_ms();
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
            "posesketch",
            &format!("pose={} mode={}", doc.pose_name, doc.display_mode.short_label()),
        );
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            stage_drag: None,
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
            "posesketch",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    /// Fit `text` inside `max_w` pixels using `uitk::fonts::text_width`, truncating with `...` if needed.
    fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
        if max_w <= 4 {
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

    fn draw_text_fitted(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        rect: Rect,
        text: &str,
        color: Color,
        center_h: bool,
    ) {
        let pad_x = 4;
        let max_w = (rect.width() - pad_x * 2).max(0);
        let fitted = Self::fit_text(weight, px, text, max_w);
        if fitted.is_empty() {
            return;
        }
        let tw = fonts::text_width(weight, px, &fitted);
        let x = if center_h {
            rect.left + ((rect.width() - tw) / 2).max(pad_x)
        } else {
            rect.left + pad_x
        };
        let y = rect.top + ((rect.height() - px as i32) / 2).max(1);
        fonts::draw_text(surf, &self.font, weight, px, x, y, &fitted, color, rect);
    }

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
        let bg = if !enabled {
            c(p.surface)
        } else if active {
            c(p.selection)
        } else if hovered {
            c(p.raised)
        } else {
            c(p.inset)
        };
        let border = if !enabled {
            c(p.line)
        } else if active || hovered {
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
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        self.draw_text_fitted(
            surf,
            if active { Weight::Bold } else { Weight::Regular },
            12,
            rect,
            label,
            fg,
            true,
        );
    }

    /// Blit cached 3D `RgbaImage` directly onto `SurfaceMut` in row order (<0.2ms).
    fn blit_viewport(&self, surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst: Rect) {
        let clip = dst.intersect(surf.bounds());
        if clip.is_empty() {
            return;
        }
        let img_w = img.width as i32;
        let img_h = img.height as i32;
        let fmt = surf.format;
        for sy in clip.top..clip.bottom {
            let iy = sy - dst.top;
            if iy < 0 || iy >= img_h {
                continue;
            }
            let src_row = (iy as usize) * (img_w as usize);
            let dst_row = (sy as usize) * surf.stride;
            for sx in clip.left..clip.right {
                let ix = sx - dst.left;
                if ix < 0 || ix >= img_w {
                    continue;
                }
                let (r, g, b, _) = RgbaImage::unpack(img.pixels[src_row + (ix as usize)]);
                let px = Color::rgb(r, g, b).pack(fmt).to_le_bytes();
                let off = dst_row + (sx as usize) * 4;
                surf.data[off..off + 4].copy_from_slice(&px);
            }
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        let sep = |surf: &mut SurfaceMut<'_>, x: i32| {
            surf.fill_rect(Rect::from_xywh(x, 40, 1, 20), c(p.line));
        };

        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SavePose), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadPose), p);
        self.draw_pill(surf, layout::export_png_rect(), "PNG", false, true, self.hover == Some(UiTarget::ExportPng), p);
        self.draw_pill(surf, layout::export_svg_rect(), "SVG", false, true, self.hover == Some(UiTarget::ExportSvg), p);
        sep(surf, 196);

        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);
        self.draw_pill(surf, layout::mirror_rect(), "Mirror", false, true, self.hover == Some(UiTarget::MirrorPose), p);
        self.draw_pill(surf, layout::reset_pose_rect(), "Reset", false, true, self.hover == Some(UiTarget::ResetPose), p);
        sep(surf, 407);

        for (i, mode) in DisplayMode::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::display_mode_rect(i),
                mode.short_label(),
                self.doc.display_mode == mode,
                true,
                self.hover == Some(UiTarget::DisplayMode(i)),
                p,
            );
        }
        sep(surf, 600);

        for (i, cp) in CameraPreset::ALL.iter().copied().enumerate() {
            let st = cp.state();
            let active = self.doc.camera.yaw_deg == st.yaw_deg && self.doc.camera.pitch_deg == st.pitch_deg;
            self.draw_pill(
                surf,
                layout::cam_preset_rect(i),
                cp.short_label(),
                active,
                true,
                self.hover == Some(UiTarget::CameraPreset(i)),
                p,
            );
        }
        sep(surf, 779);

        self.draw_pill(
            surf,
            layout::grid_toggle_rect(),
            "Grid",
            self.doc.grid_visible,
            true,
            self.hover == Some(UiTarget::GridToggle),
            p,
        );
        self.draw_pill(
            surf,
            layout::handles_toggle_rect(),
            "Jnts",
            self.doc.show_handles,
            true,
            self.hover == Some(UiTarget::HandlesToggle),
            p,
        );
    }

    fn draw_left_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LEFT_PANEL_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(LEFT_PANEL_RECT.right - 1, LEFT_PANEL_RECT.top, LEFT_PANEL_RECT.right, LEFT_PANEL_RECT.bottom),
            c(p.line),
        );

        // 1. Pose Presets (8 buttons)
        self.draw_text_fitted(
            surf,
            Weight::Bold,
            12,
            Rect::from_xywh(6, 73, 168, 18),
            "POSE PRESETS",
            c(p.muted),
            false,
        );
        for (i, preset) in PosePreset::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::pose_preset_rect(i),
                preset.short_label(),
                self.doc.active_preset == Some(preset),
                true,
                self.hover == Some(UiTarget::PosePresetBtn(i)),
                p,
            );
        }

        // Divider
        surf.fill_rect(Rect::from_xywh(8, 215, 164, 1), c(p.line));

        // 2. Orbit Camera
        self.draw_text_fitted(
            surf,
            Weight::Bold,
            12,
            Rect::from_xywh(6, 222, 168, 18),
            "ORBIT CAMERA",
            c(p.muted),
            false,
        );
        self.draw_stepper_row(
            surf,
            layout::cam_yaw_dec_rect(),
            layout::cam_yaw_val_rect(),
            layout::cam_yaw_inc_rect(),
            "-15",
            &format!("Yaw {}°", self.doc.camera.yaw_deg),
            "+15",
            true,
            true,
            self.hover == Some(UiTarget::CamYawDec),
            self.hover == Some(UiTarget::CamYawInc),
            p,
        );
        self.draw_stepper_row(
            surf,
            layout::cam_pitch_dec_rect(),
            layout::cam_pitch_val_rect(),
            layout::cam_pitch_inc_rect(),
            "-10",
            &format!("Pit {}°", self.doc.camera.pitch_deg),
            "+10",
            true,
            true,
            self.hover == Some(UiTarget::CamPitchDec),
            self.hover == Some(UiTarget::CamPitchInc),
            p,
        );
        self.draw_stepper_row(
            surf,
            layout::cam_zoom_dec_rect(),
            layout::cam_zoom_val_rect(),
            layout::cam_zoom_inc_rect(),
            "-",
            &format!("Zm {}%", self.doc.camera.zoom_pct),
            "+",
            self.doc.camera.zoom_pct > 55,
            self.doc.camera.zoom_pct < 180,
            self.hover == Some(UiTarget::CamZoomDec),
            self.hover == Some(UiTarget::CamZoomInc),
            p,
        );

        // Divider
        surf.fill_rect(Rect::from_xywh(8, 333, 164, 1), c(p.line));

        // 3. Key Light (3D)
        self.draw_text_fitted(
            surf,
            Weight::Bold,
            12,
            Rect::from_xywh(6, 339, 168, 18),
            "KEY LIGHT (3D)",
            c(p.muted),
            false,
        );
        self.draw_stepper_row(
            surf,
            layout::light_az_dec_rect(),
            layout::light_az_val_rect(),
            layout::light_az_inc_rect(),
            "-20",
            &format!("Az {}°", self.doc.light.azimuth_deg),
            "+20",
            true,
            true,
            self.hover == Some(UiTarget::LightAzDec),
            self.hover == Some(UiTarget::LightAzInc),
            p,
        );
        self.draw_stepper_row(
            surf,
            layout::light_el_dec_rect(),
            layout::light_el_val_rect(),
            layout::light_el_inc_rect(),
            "-15",
            &format!("El {}°", self.doc.light.elevation_deg),
            "+15",
            self.doc.light.elevation_deg > 12,
            self.doc.light.elevation_deg < 85,
            self.hover == Some(UiTarget::LightElDec),
            self.hover == Some(UiTarget::LightElInc),
            p,
        );
        for (i, lp) in LightPreset::ALL.iter().copied().enumerate() {
            let st = lp.state();
            let active = self.doc.light.azimuth_deg == st.azimuth_deg
                && self.doc.light.elevation_deg == st.elevation_deg;
            self.draw_pill(
                surf,
                layout::light_preset_rect(i),
                lp.short_label(),
                active,
                true,
                self.hover == Some(UiTarget::LightPreset(i)),
                p,
            );
        }

        // Divider
        surf.fill_rect(Rect::from_xywh(8, 450, 164, 1), c(p.line));

        // 4. Preset Path & Export Reference Hints
        self.draw_text_fitted(
            surf,
            Weight::Bold,
            12,
            Rect::from_xywh(6, 456, 168, 18),
            "POSE FILE (.pose.json)",
            c(p.muted),
            false,
        );
        let path_r = layout::path_input_rect();
        let focused = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(path_r, 4, c(p.inset));
        surf.draw_rounded_outline(path_r, 4, if focused { c(p.accent) } else { c(p.line) });
        let display_path = if focused {
            format!("{}|", self.doc.file_path)
        } else {
            self.doc.file_path.clone()
        };
        self.draw_text_fitted(surf, Weight::Regular, 12, path_r, &display_path, c(p.text), false);

        self.draw_text_fitted(
            surf,
            Weight::Regular,
            12,
            Rect::from_xywh(6, 507, 168, 18),
            "PNG: /home/pose_ref.png",
            c(p.muted),
            false,
        );
        self.draw_text_fitted(
            surf,
            Weight::Regular,
            12,
            Rect::from_xywh(6, 526, 168, 18),
            "SVG: /home/pose_guide.svg",
            c(p.muted),
            false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_stepper_row(
        &self,
        surf: &mut SurfaceMut<'_>,
        dec_r: Rect,
        val_r: Rect,
        inc_r: Rect,
        dec_lbl: &str,
        val_lbl: &str,
        inc_lbl: &str,
        dec_en: bool,
        inc_en: bool,
        dec_hov: bool,
        inc_hov: bool,
        p: &gui_core::appearance::Palette,
    ) {
        self.draw_pill(surf, dec_r, dec_lbl, false, dec_en, dec_hov, p);
        surf.fill_rounded_rect(val_r, 4, c(p.inset));
        surf.draw_rounded_outline(val_r, 4, c(p.line));
        self.draw_text_fitted(surf, Weight::Regular, 12, val_r, val_lbl, c(p.text), true);
        self.draw_pill(surf, inc_r, inc_lbl, false, inc_en, inc_hov, p);
    }

    fn draw_stage_overlay(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let is_sil = self.doc.display_mode == DisplayMode::SilhouetteValue;
        let badge_bg = if is_sil { Color::rgb(30, 36, 48) } else { Color::rgb(18, 22, 32) };
        let badge_fg = Color::rgb(226, 236, 248);

        // Top-left stage pill badge
        let badge_r = Rect::from_xywh(VIEWPORT_RECT.left + 10, VIEWPORT_RECT.top + 10, 224, 22);
        surf.fill_rounded_rect(badge_r, 4, badge_bg);
        surf.draw_rounded_outline(badge_r, 4, c(p.line));
        let badge_txt = format!("{} · {}", self.doc.pose_name, self.doc.display_mode.name());
        self.draw_text_fitted(surf, Weight::Bold, 12, badge_r, &badge_txt, badge_fg, false);

        // If Anatomy Proportions (7.5H) is active, render crisp head-unit text ticks on left edge of stage
        if self.doc.display_mode == DisplayMode::AnatomyProportions {
            let cam = self.doc.camera_basis();
            const LABELS: [(i32, &str); 9] = [
                (0, "0H"),
                (10, "1H"),
                (20, "2H"),
                (30, "3H"),
                (40, "4H"),
                (50, "5H"),
                (60, "6H"),
                (65, "6.5H"),
                (75, "7.5H"),
            ];
            for &(tenths, lbl) in &LABELS {
                let wy = (tenths * Q12) / 10;
                if let Some(pr) = cam.project(crate::math3d::Vec3::new(0, wy, 0)) {
                    let sy = VIEWPORT_RECT.top + pr.sy;
                    if sy >= VIEWPORT_RECT.top + 38 && sy <= VIEWPORT_RECT.bottom - 34 {
                        let lr = Rect::from_xywh(VIEWPORT_RECT.left + 8, sy - 14, 42, 14);
                        self.draw_text_fitted(
                            surf,
                            Weight::Bold,
                            12,
                            lr,
                            lbl,
                            Color::rgb(96, 225, 250),
                            false,
                        );
                    }
                }
            }
        }

        // Bottom stage helper hint
        let hint_r = Rect::from_xywh(
            VIEWPORT_RECT.left + 10,
            VIEWPORT_RECT.bottom - 24,
            VIEWPORT_RECT.width() - 20,
            18,
        );
        let hint_col = if is_sil { Color::rgb(72, 82, 98) } else { Color::rgb(138, 154, 178) };
        self.draw_text_fitted(
            surf,
            Weight::Regular,
            12,
            hint_r,
            "L-Drag: Orbit  |  R-Drag: Key Light  |  Wheel: Zoom  |  Click Joint",
            hint_col,
            false,
        );
    }

    fn draw_right_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(RIGHT_PANEL_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(RIGHT_PANEL_RECT.left, RIGHT_PANEL_RECT.top, RIGHT_PANEL_RECT.left + 1, RIGHT_PANEL_RECT.bottom),
            c(p.line),
        );

        // 1. 18-Joint Skeleton Grid (2x9)
        self.draw_text_fitted(
            surf,
            Weight::Bold,
            12,
            Rect::from_xywh(658, 73, 214, 18),
            "SKELETON (18 JOINTS)",
            c(p.muted),
            false,
        );
        for slot in 0..JOINT_COUNT {
            let jidx = JOINT_UI_ORDER[slot];
            let r = layout::joint_slot_rect(slot);
            let sel = self.doc.selected_joint == jidx;
            let hov = self.hover == Some(UiTarget::JointBtn(jidx));
            let a = self.doc.pose.angles[jidx];
            let non_zero = a.pitch != 0 || a.yaw != 0 || a.roll != 0;

            let bg = if sel {
                c(p.selection)
            } else if hov {
                c(p.raised)
            } else {
                c(p.inset)
            };
            let border = if sel || hov { c(p.accent) } else { c(p.line) };
            let fg = if sel { c(p.on_selection) } else { c(p.text) };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);

            // Small amber dot when joint has active non-zero rotation
            let dot_col = if sel {
                Color::rgb(253, 224, 71)
            } else if non_zero {
                Color::rgb(56, 189, 248)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 5, r.top + 9, 5, 5), 2, dot_col);

            let text_r = Rect::new(r.left + 12, r.top, r.right - 2, r.bottom);
            self.draw_text_fitted(
                surf,
                if sel { Weight::Bold } else { Weight::Regular },
                12,
                text_r,
                JOINT_SPECS[jidx].name,
                fg,
                false,
            );
        }

        // Divider
        surf.fill_rect(Rect::from_xywh(660, 341, 212, 1), c(p.line));

        // 2. Selected Joint FK Inspector (Pitch X, Yaw Y, Roll Z)
        let sel = self.doc.selected_joint.min(JOINT_COUNT - 1);
        let a = self.doc.pose.angles[sel];
        let hdr = format!("FK: {}", JOINT_SPECS[sel].name);
        self.draw_text_fitted(
            surf,
            Weight::Bold,
            12,
            Rect::from_xywh(658, 348, 214, 20),
            &hdr,
            c(p.accent),
            false,
        );

        let step = self.doc.angle_step;
        let dec_lbl = format!("-{}", step);
        let inc_lbl = format!("+{}", step);

        self.draw_axis_row(
            surf,
            Axis::PitchX,
            "Pitch X",
            a.pitch,
            Color::rgb(248, 113, 113),
            &dec_lbl,
            &inc_lbl,
            p,
        );
        self.draw_axis_row(
            surf,
            Axis::YawY,
            "Yaw Y",
            a.yaw,
            Color::rgb(74, 222, 128),
            &dec_lbl,
            &inc_lbl,
            p,
        );
        self.draw_axis_row(
            surf,
            Axis::RollZ,
            "Roll Z",
            a.roll,
            Color::rgb(96, 165, 250),
            &dec_lbl,
            &inc_lbl,
            p,
        );

        // Quick Joint Actions
        self.draw_pill(
            surf,
            layout::reset_joint_rect(),
            "Reset Joint",
            false,
            true,
            self.hover == Some(UiTarget::ResetJoint),
            p,
        );
        let step_lbl = format!("Step: ±{}°", step);
        self.draw_pill(
            surf,
            layout::step_toggle_rect(),
            &step_lbl,
            step == 5,
            true,
            self.hover == Some(UiTarget::StepToggle),
            p,
        );

        // 3. World Position & Undo Summary Card
        let card = layout::info_card_rect();
        surf.fill_rounded_rect(card, 4, c(p.inset));
        surf.draw_rounded_outline(card, 4, c(p.line));
        let wp = self.doc.evaluated.pos[sel];
        // Format Q12 head units as tenths (e.g. +0.8H, 6.1H, +0.2H) purely in integer math!
        let fmt_h = |q: i32| -> String {
            let t = (q * 10 + if q >= 0 { 2048 } else { -2048 }) / Q12;
            let sign = if t < 0 { "-" } else { "" };
            let abs = t.abs();
            format!("{}{}.{}H", sign, abs / 10, abs % 10)
        };
        let line1 = format!(
            "3D: {} / {} / {}",
            fmt_h(wp.x),
            fmt_h(wp.y),
            fmt_h(wp.z)
        );
        let line2 = format!(
            "Undo {}/{} · Rnd #{}",
            self.doc.undo_stack.len(),
            crate::engine::MAX_UNDO,
            self.doc.render_count
        );
        self.draw_text_fitted(
            surf,
            Weight::Regular,
            12,
            Rect::from_xywh(card.left + 2, card.top + 3, card.width() - 4, 18),
            &line1,
            c(p.text),
            false,
        );
        self.draw_text_fitted(
            surf,
            Weight::Regular,
            12,
            Rect::from_xywh(card.left + 2, card.top + 22, card.width() - 4, 18),
            &line2,
            c(p.muted),
            false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_axis_row(
        &self,
        surf: &mut SurfaceMut<'_>,
        axis: Axis,
        label: &str,
        deg: i16,
        accent: Color,
        dec_lbl: &str,
        inc_lbl: &str,
        p: &gui_core::appearance::Palette,
    ) {
        self.draw_pill(
            surf,
            layout::axis_dec_rect(axis),
            dec_lbl,
            false,
            true,
            self.hover == Some(UiTarget::AxisDec(axis)),
            p,
        );

        let bar = layout::axis_bar_rect(axis);
        let hovered = self.hover == Some(UiTarget::AxisBar(axis));
        surf.fill_rounded_rect(bar, 4, c(p.inset));

        // Center-zero bipolar progress bar (`-175°..+175°`)
        let mid_x = bar.left + bar.width() / 2;
        let half_w = (bar.width() / 2) - 2;
        let fill_w = ((deg as i32) * half_w) / 175;
        let fill_r = if fill_w >= 0 {
            Rect::from_xywh(mid_x, bar.top + 3, fill_w.max(0), bar.height() - 6)
        } else {
            Rect::from_xywh(mid_x + fill_w, bar.top + 3, (-fill_w).max(0), bar.height() - 6)
        };
        if fill_r.width() > 0 {
            let dim_col = Color::rgb(accent.r / 3 + 18, accent.g / 3 + 18, accent.b / 3 + 22);
            surf.fill_rect(fill_r, dim_col);
        }
        // Center tick mark
        surf.fill_rect(Rect::from_xywh(mid_x, bar.top + 2, 1, bar.height() - 4), c(p.line));
        surf.draw_rounded_outline(bar, 4, if hovered { accent } else { c(p.line) });

        let txt = format!("{}: {}°", label, deg);
        self.draw_text_fitted(surf, Weight::Regular, 12, bar, &txt, c(p.text), true);

        self.draw_pill(
            surf,
            layout::axis_inc_rect(axis),
            inc_lbl,
            false,
            true,
            self.hover == Some(UiTarget::AxisInc(axis)),
            p,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let jname = JOINT_SPECS[self.doc.selected_joint].name;
        let line = format!(
            "{}  |  {}  |  Cam {}°/{}° {}%  |  Light {}°/{}°  |  {}",
            self.doc.pose_name,
            jname,
            self.doc.camera.yaw_deg,
            self.doc.camera.pitch_deg,
            self.doc.camera.zoom_pct,
            self.doc.light.azimuth_deg,
            self.doc.light.elevation_deg,
            self.doc.status
        );
        self.draw_text_fitted(surf, Weight::Regular, 12, STATUS_RECT, &line, c(p.text), false);
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        self.doc.ensure_rendered();
        let p = *desktop_theme().palette();
        let mut surf = client.surface_mut(win);
        widgets::draw_window_frame(
            &mut surf,
            &self.font,
            "PoseSketch — 3D Mannequin Studio",
            win.active,
            true,
        );
        self.draw_toolbar(&mut surf, &p);
        self.draw_left_panel(&mut surf, &p);
        self.blit_viewport(&mut surf, &self.doc.cached_img, VIEWPORT_RECT);
        self.draw_stage_overlay(&mut surf, &p);
        self.draw_right_panel(&mut surf, &p);
        self.draw_status_bar(&mut surf, &p);
        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y) {
            Some(UiTarget::Stage) => CURSOR_CROSS,
            Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn scrub_axis_from_x(&mut self, axis: Axis, x: i32) {
        let bar = layout::axis_bar_rect(axis);
        let rel = (x - bar.left).clamp(0, bar.width());
        let deg = (((rel * 350) / bar.width().max(1)) - 175) as i16;
        // Snap cleanly to 5-degree steps while scrubbing
        let snapped = (deg / 5) * 5;
        self.doc.set_selected_axis_value(axis, snapped);
    }

    fn handle_ui_click(&mut self, target: UiTarget, x: i32) {
        let ts = now_ms();
        if target != UiTarget::PathInput {
            self.doc.focus = FocusField::None;
        }
        match target {
            UiTarget::SavePose => {
                let path = self.doc.file_path.clone();
                match self.doc.save_pose_to_fs(&mut self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "pose.save", &path, &format!("{}B", n)),
                    Err(e) => {
                        self.doc.status = format!("Save failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_SAVE, "pose.save", &path, &e);
                    }
                }
            }
            UiTarget::LoadPose => {
                let path = self.doc.file_path.clone();
                match self.doc.load_pose_from_fs(&self.fs) {
                    Ok(()) => {
                        let pname = self.doc.pose_name.clone();
                        self.doc.sem_log.log_file(ts, LogActor::Human, "pose.load", &path, &pname);
                    }
                    Err(e) => {
                        self.doc.status = format!("Load failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_LOAD, "pose.load", &path, &e);
                    }
                }
            }
            UiTarget::ExportPng => {
                match self.doc.export_png_to_fs(&mut self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.png", crate::engine::DEFAULT_PNG_PATH, &format!("{}B", n)),
                    Err(e) => {
                        self.doc.status = format!("PNG export failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_PNG, "export.png", crate::engine::DEFAULT_PNG_PATH, &e);
                    }
                }
            }
            UiTarget::ExportSvg => {
                match self.doc.export_svg_to_fs(&mut self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.svg", crate::engine::DEFAULT_SVG_PATH, &format!("{}B", n)),
                    Err(e) => {
                        self.doc.status = format!("SVG export failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_SVG, "export.svg", crate::engine::DEFAULT_SVG_PATH, &e);
                    }
                }
            }
            UiTarget::Undo => {
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "Pose", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "Pose", &st);
            }
            UiTarget::MirrorPose => {
                self.doc.mirror_pose();
                self.doc.sem_log.log_human(ts, NID_MIRROR, "mirror", "Pose", "L<->R");
            }
            UiTarget::ResetPose => {
                self.doc.reset_pose();
                self.doc.sem_log.log_human(ts, NID_RESET_POSE, "pose.reset", "Pose", "Standing");
            }
            UiTarget::DisplayMode(i) => {
                if let Some(&m) = DisplayMode::ALL.get(i) {
                    self.doc.set_display_mode(m);
                    self.doc.sem_log.log_human(ts, NID_MODE_BASE + i as u32, "mode", m.name(), m.short_label());
                }
            }
            UiTarget::CameraPreset(i) => {
                if let Some(&cp) = CameraPreset::ALL.get(i) {
                    self.doc.apply_camera_preset(cp);
                    self.doc.sem_log.log_human(ts, NID_CAM_PRESET_BASE + i as u32, "camera.preset", cp.name(), cp.short_label());
                }
            }
            UiTarget::GridToggle => {
                self.doc.toggle_grid();
                let on = self.doc.grid_visible;
                self.doc.sem_log.log_human(ts, NID_GRID_TOGGLE, "grid", "Floor Grid", if on { "on" } else { "off" });
            }
            UiTarget::HandlesToggle => {
                self.doc.toggle_handles();
                let on = self.doc.show_handles;
                self.doc.sem_log.log_human(ts, NID_HANDLES_TOGGLE, "handles", "Joint Handles", if on { "on" } else { "off" });
            }
            UiTarget::PosePresetBtn(i) => {
                if let Some(&pr) = PosePreset::ALL.get(i) {
                    self.doc.apply_pose_preset(pr);
                    self.doc.sem_log.log_human(ts, NID_POSE_PRESET_BASE + i as u32, "pose.preset", pr.name(), pr.short_label());
                }
            }
            UiTarget::CamYawDec => {
                self.doc.orbit_camera(-15, 0, true);
                let y = self.doc.camera.yaw_deg;
                self.doc.sem_log.log_human(ts, NID_CAM_YAW_DEC, "camera.yaw", "Camera Yaw", &format!("{}deg", y));
            }
            UiTarget::CamYawInc => {
                self.doc.orbit_camera(15, 0, true);
                let y = self.doc.camera.yaw_deg;
                self.doc.sem_log.log_human(ts, NID_CAM_YAW_INC, "camera.yaw", "Camera Yaw", &format!("{}deg", y));
            }
            UiTarget::CamPitchDec => {
                self.doc.orbit_camera(0, -10, true);
                let pt = self.doc.camera.pitch_deg;
                self.doc.sem_log.log_human(ts, NID_CAM_PITCH_DEC, "camera.pitch", "Camera Pitch", &format!("{}deg", pt));
            }
            UiTarget::CamPitchInc => {
                self.doc.orbit_camera(0, 10, true);
                let pt = self.doc.camera.pitch_deg;
                self.doc.sem_log.log_human(ts, NID_CAM_PITCH_INC, "camera.pitch", "Camera Pitch", &format!("{}deg", pt));
            }
            UiTarget::CamZoomDec => {
                self.doc.adjust_zoom(-10);
                let z = self.doc.camera.zoom_pct;
                self.doc.sem_log.log_human(ts, NID_CAM_ZOOM_DEC, "camera.zoom", "Camera Zoom", &format!("{}%", z));
            }
            UiTarget::CamZoomInc => {
                self.doc.adjust_zoom(10);
                let z = self.doc.camera.zoom_pct;
                self.doc.sem_log.log_human(ts, NID_CAM_ZOOM_INC, "camera.zoom", "Camera Zoom", &format!("{}%", z));
            }
            UiTarget::LightAzDec => {
                self.doc.adjust_light(-20, 0, true);
                let az = self.doc.light.azimuth_deg;
                self.doc.sem_log.log_human(ts, NID_LIGHT_AZ_DEC, "light.az", "Key Light Azimuth", &format!("{}deg", az));
            }
            UiTarget::LightAzInc => {
                self.doc.adjust_light(20, 0, true);
                let az = self.doc.light.azimuth_deg;
                self.doc.sem_log.log_human(ts, NID_LIGHT_AZ_INC, "light.az", "Key Light Azimuth", &format!("{}deg", az));
            }
            UiTarget::LightElDec => {
                self.doc.adjust_light(0, -15, true);
                let el = self.doc.light.elevation_deg;
                self.doc.sem_log.log_human(ts, NID_LIGHT_EL_DEC, "light.el", "Key Light Elevation", &format!("{}deg", el));
            }
            UiTarget::LightElInc => {
                self.doc.adjust_light(0, 15, true);
                let el = self.doc.light.elevation_deg;
                self.doc.sem_log.log_human(ts, NID_LIGHT_EL_INC, "light.el", "Key Light Elevation", &format!("{}deg", el));
            }
            UiTarget::LightPreset(i) => {
                if let Some(&lp) = LightPreset::ALL.get(i) {
                    self.doc.apply_light_preset(lp);
                    self.doc.sem_log.log_human(ts, NID_LIGHT_PRESET_BASE + i as u32, "light.preset", lp.name(), lp.short_label());
                }
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "focus", "Pose Path", "editing");
            }
            UiTarget::JointBtn(jidx) => {
                self.doc.select_joint(jidx);
                self.doc.sem_log.log_human(ts, NID_JOINT_BASE + jidx as u32, "joint.select", JOINT_SPECS[jidx].name, &format!("idx={}", jidx));
            }
            UiTarget::AxisDec(axis) => {
                let s = self.doc.angle_step;
                self.doc.adjust_selected_axis(axis, -s);
                let nid = match axis {
                    Axis::PitchX => NID_PITCH_DEC,
                    Axis::YawY => NID_YAW_DEC,
                    Axis::RollZ => NID_ROLL_DEC,
                };
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "joint.adjust", JOINT_SPECS[self.doc.selected_joint].name, &st);
            }
            UiTarget::AxisInc(axis) => {
                let s = self.doc.angle_step;
                self.doc.adjust_selected_axis(axis, s);
                let nid = match axis {
                    Axis::PitchX => NID_PITCH_INC,
                    Axis::YawY => NID_YAW_INC,
                    Axis::RollZ => NID_ROLL_INC,
                };
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "joint.adjust", JOINT_SPECS[self.doc.selected_joint].name, &st);
            }
            UiTarget::AxisBar(axis) => {
                self.doc.push_undo();
                self.scrub_axis_from_x(axis, x);
                self.stage_drag = Some(DragMode::AxisScrub { axis });
            }
            UiTarget::ResetJoint => {
                self.doc.reset_selected_joint();
                self.doc.sem_log.log_human(ts, NID_RESET_JOINT, "joint.reset", JOINT_SPECS[self.doc.selected_joint].name, "0/0/0");
            }
            UiTarget::StepToggle => {
                self.doc.toggle_angle_step();
                let s = self.doc.angle_step;
                self.doc.sem_log.log_human(ts, NID_STEP_TOGGLE, "step", "FK Step", &format!("{}deg", s));
            }
            UiTarget::Stage => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;

        if self.doc.focus == FocusField::FilePath {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    self.doc.focus = FocusField::None;
                    let path = self.doc.file_path.clone();
                    self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "path.commit", "Pose Path", &path);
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

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        if ok {
                            let st = self.doc.status.clone();
                            self.doc.sem_log.log_human(ts, NID_UNDO, "key.undo", "Pose", &st);
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            let st = self.doc.status.clone();
                            self.doc.sem_log.log_human(ts, NID_REDO, "key.redo", "Pose", &st);
                        }
                        return ok;
                    }
                    b's' => {
                        let path = self.doc.file_path.clone();
                        match self.doc.save_pose_to_fs(&mut self.fs) {
                            Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "pose.save", &path, &format!("{}B", n)),
                            Err(e) => {
                                self.doc.status = format!("Save failed: {e}");
                                self.doc.sem_log.log_error(ts, NID_SAVE, "pose.save", &path, &e);
                            }
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_LEFT => {
                self.doc.orbit_camera(-15, 0, true);
                let y = self.doc.camera.yaw_deg;
                self.doc.sem_log.log_human(ts, NID_STAGE, "key.orbit", "Camera", &format!("yaw={}", y));
                return true;
            }
            VK_RIGHT => {
                self.doc.orbit_camera(15, 0, true);
                let y = self.doc.camera.yaw_deg;
                self.doc.sem_log.log_human(ts, NID_STAGE, "key.orbit", "Camera", &format!("yaw={}", y));
                return true;
            }
            VK_UP => {
                self.doc.orbit_camera(0, 10, true);
                let pt = self.doc.camera.pitch_deg;
                self.doc.sem_log.log_human(ts, NID_STAGE, "key.orbit", "Camera", &format!("pitch={}", pt));
                return true;
            }
            VK_DOWN => {
                self.doc.orbit_camera(0, -10, true);
                let pt = self.doc.camera.pitch_deg;
                self.doc.sem_log.log_human(ts, NID_STAGE, "key.orbit", "Camera", &format!("pitch={}", pt));
                return true;
            }
            VK_ESCAPE => {
                self.stage_drag = None;
                self.doc.focus = FocusField::None;
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            let step = self.doc.angle_step;
            match b.to_ascii_lowercase() {
                b'm' => {
                    self.doc.mirror_pose();
                    self.doc.sem_log.log_human(ts, NID_MIRROR, "key.mirror", "Pose", "L<->R");
                    return true;
                }
                b'r' => {
                    self.doc.reset_pose();
                    self.doc.sem_log.log_human(ts, NID_RESET_POSE, "key.reset", "Pose", "Standing");
                    return true;
                }
                b'g' => {
                    self.doc.toggle_grid();
                    let on = self.doc.grid_visible;
                    self.doc.sem_log.log_human(ts, NID_GRID_TOGGLE, "key.grid", "Floor Grid", if on { "on" } else { "off" });
                    return true;
                }
                b'h' => {
                    self.doc.toggle_handles();
                    let on = self.doc.show_handles;
                    self.doc.sem_log.log_human(ts, NID_HANDLES_TOGGLE, "key.handles", "Joint Handles", if on { "on" } else { "off" });
                    return true;
                }
                b'1' => {
                    self.doc.set_display_mode(DisplayMode::ShadedClay);
                    self.doc.sem_log.log_human(ts, NID_MODE_BASE, "key.mode", "Display", "Clay");
                    return true;
                }
                b'2' => {
                    self.doc.set_display_mode(DisplayMode::WireSkeleton);
                    self.doc.sem_log.log_human(ts, NID_MODE_BASE + 1, "key.mode", "Display", "Wire");
                    return true;
                }
                b'3' => {
                    self.doc.set_display_mode(DisplayMode::SilhouetteValue);
                    self.doc.sem_log.log_human(ts, NID_MODE_BASE + 2, "key.mode", "Display", "Silh");
                    return true;
                }
                b'4' => {
                    self.doc.set_display_mode(DisplayMode::AnatomyProportions);
                    self.doc.sem_log.log_human(ts, NID_MODE_BASE + 3, "key.mode", "Display", "7.5H");
                    return true;
                }
                b'w' => {
                    self.doc.adjust_selected_axis(Axis::PitchX, step);
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_PITCH_SLIDER, "key.fk", JOINT_SPECS[self.doc.selected_joint].name, &st);
                    return true;
                }
                b's' => {
                    self.doc.adjust_selected_axis(Axis::PitchX, -step);
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_PITCH_SLIDER, "key.fk", JOINT_SPECS[self.doc.selected_joint].name, &st);
                    return true;
                }
                b'a' => {
                    self.doc.adjust_selected_axis(Axis::YawY, -step);
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_YAW_SLIDER, "key.fk", JOINT_SPECS[self.doc.selected_joint].name, &st);
                    return true;
                }
                b'd' => {
                    self.doc.adjust_selected_axis(Axis::YawY, step);
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_YAW_SLIDER, "key.fk", JOINT_SPECS[self.doc.selected_joint].name, &st);
                    return true;
                }
                b'q' => {
                    self.doc.adjust_selected_axis(Axis::RollZ, -step);
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_ROLL_SLIDER, "key.fk", JOINT_SPECS[self.doc.selected_joint].name, &st);
                    return true;
                }
                b'e' => {
                    self.doc.adjust_selected_axis(Axis::RollZ, step);
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, NID_ROLL_SLIDER, "key.fk", JOINT_SPECS[self.doc.selected_joint].name, &st);
                    return true;
                }
                b'+' | b'=' => {
                    self.doc.adjust_zoom(10);
                    let z = self.doc.camera.zoom_pct;
                    self.doc.sem_log.log_human(ts, NID_CAM_ZOOM_INC, "key.zoom", "Camera Zoom", &format!("{}%", z));
                    return true;
                }
                b'-' => {
                    self.doc.adjust_zoom(-10);
                    let z = self.doc.camera.zoom_pct;
                    self.doc.sem_log.log_human(ts, NID_CAM_ZOOM_DEC, "key.zoom", "Camera Zoom", &format!("{}%", z));
                    return true;
                }
                _ => {}
            }
        }
        false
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
        "PoseSketch",
    ) else {
        return 2;
    };

    // Heap-boxed App for FreeModOS 64 KiB bare-metal user stack safety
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
                        app.stage_drag = None;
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
                    let act_id = act.act_id;
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("posesketch"),
                    );
                    let mutated = dispatch_semantic_act_logged(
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
                            if e.ts_ms != 0 { e.ts_ms } else { ts },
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
                        user_interaction = true;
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
                                Some(UiTarget::Stage) => {
                                    app.doc.focus = FocusField::None;
                                    if rbtn && !lbtn {
                                        app.doc.push_undo();
                                        app.stage_drag = Some(DragMode::Light {
                                            last_x: p.x,
                                            last_y: p.y,
                                        });
                                    } else {
                                        let vx = p.x - VIEWPORT_RECT.left;
                                        let vy = p.y - VIEWPORT_RECT.top;
                                        if let Some(jidx) = app.doc.pick_joint_at(vx, vy) {
                                            app.doc.sem_log.log_human(
                                                now_ms(),
                                                NID_JOINT_BASE + jidx as u32,
                                                "joint.pick",
                                                JOINT_SPECS[jidx].name,
                                                &format!("idx={}", jidx),
                                            );
                                        } else {
                                            app.doc.push_undo();
                                            app.stage_drag = Some(DragMode::Orbit {
                                                last_x: p.x,
                                                last_y: p.y,
                                            });
                                        }
                                    }
                                    redraw = true;
                                    user_interaction = true;
                                }
                                Some(target) => {
                                    app.handle_ui_click(target, p.x);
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
                        } else if let Some(drag) = app.stage_drag {
                            match drag {
                                DragMode::Orbit { last_x, last_y } => {
                                    let dx = p.x - last_x;
                                    let dy = p.y - last_y;
                                    if dx.abs() >= 2 || dy.abs() >= 2 {
                                        app.doc.orbit_camera(-dx / 2, dy / 2, false);
                                        app.stage_drag = Some(DragMode::Orbit {
                                            last_x: p.x,
                                            last_y: p.y,
                                        });
                                        redraw = true;
                                    }
                                }
                                DragMode::Light { last_x, last_y } => {
                                    let dx = p.x - last_x;
                                    let dy = p.y - last_y;
                                    if dx.abs() >= 2 || dy.abs() >= 2 {
                                        app.doc.adjust_light(dx, -dy / 2, false);
                                        app.stage_drag = Some(DragMode::Light {
                                            last_x: p.x,
                                            last_y: p.y,
                                        });
                                        redraw = true;
                                    }
                                }
                                DragMode::AxisScrub { axis } => {
                                    app.scrub_axis_from_x(axis, p.x);
                                    redraw = true;
                                }
                            }
                        } else {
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
                        if let Some(drag) = app.stage_drag.take() {
                            let ts = now_ms();
                            match drag {
                                DragMode::Orbit { .. } => {
                                    let (y, pt) = (app.doc.camera.yaw_deg, app.doc.camera.pitch_deg);
                                    app.doc.sem_log.log_human(
                                        ts,
                                        NID_STAGE,
                                        "orbit.commit",
                                        "Camera",
                                        &format!("yaw={} pitch={}", y, pt),
                                    );
                                }
                                DragMode::Light { .. } => {
                                    let (az, el) = (app.doc.light.azimuth_deg, app.doc.light.elevation_deg);
                                    app.doc.sem_log.log_human(
                                        ts,
                                        NID_STAGE,
                                        "light.commit",
                                        "Key Light",
                                        &format!("az={} el={}", az, el),
                                    );
                                }
                                DragMode::AxisScrub { axis } => {
                                    let nid = match axis {
                                        Axis::PitchX => NID_PITCH_SLIDER,
                                        Axis::YawY => NID_YAW_SLIDER,
                                        Axis::RollZ => NID_ROLL_SLIDER,
                                    };
                                    let st = app.doc.status.clone();
                                    app.doc.sem_log.log_human(
                                        ts,
                                        nid,
                                        "fk.scrub",
                                        JOINT_SPECS[app.doc.selected_joint].name,
                                        &st,
                                    );
                                }
                            }
                            user_interaction = true;
                            redraw = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if VIEWPORT_RECT.contains_point(p.x, p.y) {
                            let ts = now_ms();
                            if p.wheel > 0 {
                                app.doc.adjust_zoom(10);
                                let z = app.doc.camera.zoom_pct;
                                app.doc.sem_log.log_human(ts, NID_STAGE, "wheel.zoom", "Camera Zoom", &format!("{}%", z));
                                redraw = true;
                                user_interaction = true;
                            } else if p.wheel < 0 {
                                app.doc.adjust_zoom(-10);
                                let z = app.doc.camera.zoom_pct;
                                app.doc.sem_log.log_human(ts, NID_STAGE, "wheel.zoom", "Camera Zoom", &format!("{}%", z));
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
