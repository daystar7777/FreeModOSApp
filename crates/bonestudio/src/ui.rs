//! BoneStudio Pro — Native FreeModOS `uitk` Studio Interface, Live Skeletal & 2-Bone IK
//! Viewport, Hierarchy Tree, Transform Inspector, Keyframe Dopesheet, and Event Loop.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL,
    KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE,
    WS_VISIBLE,
};

use crate::engine::{BoneStudioEngine, FocusField, StageDrag};
use crate::layout::{
    self, UiTarget, DOPESHEET_ROWS, HIERARCHY_RECT, INSPECTOR_RECT, STAGE_RECT, STATUS_RECT,
    TIMELINE_RECT, TOOLBAR_RECT, VIEWPORT_RECT, VISIBLE_BONE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::math::fp_round_px;
use crate::raster::{render_rig, SurfaceCanvas};
use crate::rig::{bone_depth, CurveMode, SkinId, CLIP_FRAMES};
use crate::semantic;

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

pub struct App {
    eng: BoneStudioEngine,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    next_frame_ns: u64,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut eng = BoneStudioEngine::new();
        let now = syscall::clock_ns();
        let interval = 1_000_000_000u64 / (eng.active_clip().fps.max(1) as u64);
        eng.sem_log.record(
            now / 1_000_000,
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            "app.start",
            "bonestudio",
            "Cyber-Hero rig Walk F4/16",
        );
        Self {
            eng,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            next_frame_ns: now.saturating_add(interval),
            semantic_hash: 0,
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.eng.sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "bonestudio",
            reason,
        );
        let _ = self.eng.sem_log.flush_to_os(client, wid);
    }

    fn reset_playback_timer(&mut self) {
        let now = syscall::clock_ns();
        let interval = 1_000_000_000u64 / (self.eng.active_clip().fps.max(1) as u64);
        self.next_frame_ns = now.saturating_add(interval);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.eng);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn dopesheet_track_bones(&self) -> Vec<usize> {
        // Show 5 key tracks, always guaranteeing the currently selected bone is included
        let mut tracks = Vec::with_capacity(DOPESHEET_ROWS);
        let default_tracks = [1usize, 2, 8, 10, 4]; // hips, torso, thigh_l, thigh_r, arm_l
        for &b in &default_tracks {
            if b < self.eng.bones.len() && tracks.len() < DOPESHEET_ROWS {
                tracks.push(b);
            }
        }
        if !tracks.contains(&self.eng.selected_bone) && !tracks.is_empty() {
            let last = tracks.len() - 1;
            tracks[last] = self.eng.selected_bone;
        }
        tracks
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        self.eng.focus = FocusField::None;
        match target {
            UiTarget::ExportSkel => {
                self.eng
                    .sem_log
                    .log_human(ts, semantic::NID_EXPORT_SKEL, "export.skel", "Export Spine JSON", &self.eng.file_path.clone());
                if let Err(e) = self.eng.export_skel_to_fs(&mut self.fs) {
                    self.eng.status = format!("Skel export failed: {e}");
                }
            }
            UiTarget::ExportAtlas => {
                self.eng
                    .sem_log
                    .log_human(ts, semantic::NID_EXPORT_ATLAS, "export.atlas", "Export Texture Atlas", &self.eng.file_path.clone());
                if let Err(e) = self.eng.export_atlas_to_fs(&mut self.fs) {
                    self.eng.status = format!("Atlas export failed: {e}");
                }
            }
            UiTarget::ExportGif => {
                self.eng
                    .sem_log
                    .log_human(ts, semantic::NID_EXPORT_GIF, "export.gif", "Export Animated GIF", &self.eng.file_path.clone());
                if let Err(e) = self.eng.export_gif_to_fs(&mut self.fs) {
                    self.eng.status = format!("GIF export failed: {e}");
                }
            }
            UiTarget::ExportSheet => {
                self.eng
                    .sem_log
                    .log_human(ts, semantic::NID_EXPORT_SHEET, "export.sheet", "Export PNG Spritesheet", &self.eng.file_path.clone());
                if let Err(e) = self.eng.export_sheet_to_fs(&mut self.fs) {
                    self.eng.status = format!("Sheet export failed: {e}");
                }
            }
            UiTarget::Undo => {
                self.eng.undo();
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_UNDO, "undo", "Undo", &st);
            }
            UiTarget::Redo => {
                self.eng.redo();
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_REDO, "redo", "Redo", &st);
            }
            UiTarget::AddBone => {
                self.eng.add_child_bone();
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_ADD_BONE, "bone.add", "Add Child Bone", &st);
            }
            UiTarget::ToggleIk => {
                self.eng.toggle_ik_enabled();
                self.eng.sem_log.log_human(
                    ts,
                    semantic::NID_TOGGLE_IK,
                    "toggle.ik",
                    "2-Bone IK Constraints",
                    if self.eng.ik_enabled { "on" } else { "off" },
                );
            }
            UiTarget::ToggleBones => {
                self.eng.toggle_show_bones();
                self.eng.sem_log.log_human(
                    ts,
                    semantic::NID_TOGGLE_BONES,
                    "toggle.bones",
                    "Show Bone Overlay",
                    if self.eng.show_bones { "on" } else { "off" },
                );
            }
            UiTarget::ToggleMesh => {
                self.eng.toggle_show_mesh();
                self.eng.sem_log.log_human(
                    ts,
                    semantic::NID_TOGGLE_MESH,
                    "toggle.mesh",
                    "Show Armor Mesh",
                    if self.eng.show_mesh { "on" } else { "off" },
                );
            }
            UiTarget::Skin(i) => {
                let skin = SkinId::from_index(i);
                self.eng.set_skin(skin);
                self.eng.sem_log.log_human(
                    ts,
                    semantic::NID_SKIN_BASE + i as u32,
                    "skin.set",
                    skin.name(),
                    "selected",
                );
            }
            UiTarget::LoadSkel => {
                self.eng
                    .sem_log
                    .log_human(ts, semantic::NID_LOAD_SKEL, "load.skel", "Load Spine JSON", &self.eng.file_path.clone());
                if let Err(e) = self.eng.load_skel_from_fs(&self.fs) {
                    self.eng.status = format!("Load failed: {e}");
                }
            }
            UiTarget::ResetRig => {
                self.eng.reset_rig();
                self.eng
                    .sem_log
                    .log_human(ts, semantic::NID_RESET_RIG, "rig.reset", "Cyber-Hero Rig", "reset");
            }

            UiTarget::BoneScrollUp => {
                self.eng.scroll_bones(-2, VISIBLE_BONE_ROWS);
                let detail = format!("offset={}", self.eng.bone_scroll);
                self.eng.sem_log.log_human(ts, semantic::NID_BONE_UP, "bone.scroll", "Bone Hierarchy", &detail);
            }
            UiTarget::BoneScrollDn => {
                self.eng.scroll_bones(2, VISIBLE_BONE_ROWS);
                let detail = format!("offset={}", self.eng.bone_scroll);
                self.eng.sem_log.log_human(ts, semantic::NID_BONE_DN, "bone.scroll", "Bone Hierarchy", &detail);
            }
            UiTarget::BoneRow(r) => {
                let idx = self.eng.bone_scroll + r;
                self.eng.select_bone(idx);
                let bname = self.eng.bones[self.eng.selected_bone].name.clone();
                self.eng.sem_log.log_human(
                    ts,
                    semantic::NID_BONE_ROW_BASE + r as u32,
                    "bone.select",
                    &bname,
                    "click",
                );
            }

            UiTarget::RotDec => {
                self.eng.adjust_bone_rotation(-500);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_ROT_DEC, "bone.rotate", "Bone Rotation", &st);
            }
            UiTarget::RotInc => {
                self.eng.adjust_bone_rotation(500);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_ROT_INC, "bone.rotate", "Bone Rotation", &st);
            }
            UiTarget::LenDec => {
                self.eng.adjust_bone_length(-4);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_LEN_DEC, "bone.length", "Bone Length", &st);
            }
            UiTarget::LenInc => {
                self.eng.adjust_bone_length(4);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_LEN_INC, "bone.length", "Bone Length", &st);
            }
            UiTarget::OffXDec => {
                self.eng.adjust_bone_offset(-4, 0);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_OFFX_DEC, "bone.offset", "Bone Offset X", &st);
            }
            UiTarget::OffXInc => {
                self.eng.adjust_bone_offset(4, 0);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_OFFX_INC, "bone.offset", "Bone Offset X", &st);
            }
            UiTarget::OffYDec => {
                self.eng.adjust_bone_offset(0, -4);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_OFFY_DEC, "bone.offset", "Bone Offset Y", &st);
            }
            UiTarget::OffYInc => {
                self.eng.adjust_bone_offset(0, 4);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_OFFY_INC, "bone.offset", "Bone Offset Y", &st);
            }
            UiTarget::ScaleDec => {
                self.eng.adjust_bone_scale(-10);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_SCALE_DEC, "bone.scale", "Bone Scale", &st);
            }
            UiTarget::ScaleInc => {
                self.eng.adjust_bone_scale(10);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_SCALE_INC, "bone.scale", "Bone Scale", &st);
            }

            UiTarget::IkSelect(i) => {
                self.eng.select_ik(i);
                let lbl = self.eng.ik_constraints[self.eng.selected_ik].label.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_IK_SEL_BASE + i as u32, "ik.select", &lbl, "click");
            }
            UiTarget::IkXDec => {
                self.eng.step_selected_ik(-8, 0);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_IK_X_DEC, "ik.move", "IK Target X", &st);
            }
            UiTarget::IkXInc => {
                self.eng.step_selected_ik(8, 0);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_IK_X_INC, "ik.move", "IK Target X", &st);
            }
            UiTarget::IkYDec => {
                self.eng.step_selected_ik(0, -8);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_IK_Y_DEC, "ik.move", "IK Target Y", &st);
            }
            UiTarget::IkYInc => {
                self.eng.step_selected_ik(0, 8);
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_IK_Y_INC, "ik.move", "IK Target Y", &st);
            }
            UiTarget::PathInput => {
                self.eng.focus = FocusField::FilePath;
                self.eng.status = String::from("Editing output path — press Enter to export .skel.json");
                self.eng.sem_log.log_human(ts, semantic::NID_PATH_INPUT, "focus", "Export Output Path", "editing");
            }

            UiTarget::ClipTab(i) => {
                self.eng.select_clip(i);
                self.reset_playback_timer();
                let cname = self.eng.active_clip().name.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_CLIP_BASE + i as u32, "clip.select", &cname, "click");
            }
            UiTarget::PrevFrame => {
                self.eng.prev_frame();
                let detail = format!("F{}", self.eng.current_frame + 1);
                self.eng.sem_log.log_human(ts, semantic::NID_PREV_FRAME, "frame.step", "Timeline", &detail);
            }
            UiTarget::PlayPause => {
                self.eng.toggle_play();
                if self.eng.playing {
                    self.reset_playback_timer();
                }
                self.eng.sem_log.log_human(
                    ts,
                    semantic::NID_PLAY_PAUSE,
                    "playback.toggle",
                    "Timeline",
                    if self.eng.playing { "playing" } else { "paused" },
                );
            }
            UiTarget::NextFrame => {
                self.eng.next_frame();
                let detail = format!("F{}", self.eng.current_frame + 1);
                self.eng.sem_log.log_human(ts, semantic::NID_NEXT_FRAME, "frame.step", "Timeline", &detail);
            }
            UiTarget::LoopToggle => {
                self.eng.toggle_loop();
                self.eng.sem_log.log_human(
                    ts,
                    semantic::NID_LOOP,
                    "loop.toggle",
                    "Loop Playback",
                    if self.eng.loop_playback { "on" } else { "off" },
                );
            }
            UiTarget::InsertKey => {
                self.eng.insert_keyframe();
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_INSERT_KEY, "key.insert", "Dopesheet", &st);
            }
            UiTarget::DeleteKey => {
                self.eng.delete_keyframe();
                let st = self.eng.status.clone();
                self.eng.sem_log.log_human(ts, semantic::NID_DELETE_KEY, "key.delete", "Dopesheet", &st);
            }
            UiTarget::CurveLinear => {
                self.eng.set_curve_mode(CurveMode::Linear);
                self.eng.sem_log.log_human(ts, semantic::NID_CURVE_LINEAR, "curve.set", "Dopesheet", "Linear");
            }
            UiTarget::CurveEase => {
                self.eng.set_curve_mode(CurveMode::EaseInOut);
                self.eng.sem_log.log_human(ts, semantic::NID_CURVE_EASE, "curve.set", "Dopesheet", "EaseInOut");
            }
            UiTarget::CurveStepped => {
                self.eng.set_curve_mode(CurveMode::Stepped);
                self.eng.sem_log.log_human(ts, semantic::NID_CURVE_STEPPED, "curve.set", "Dopesheet", "Stepped");
            }
            UiTarget::FrameCol(f) => {
                self.eng.select_frame(f);
                let detail = format!("F{}", f + 1);
                self.eng.sem_log.log_human(ts, semantic::NID_FRAME_BASE + f as u32, "frame.select", "Timeline", &detail);
            }
            UiTarget::Stage => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let ts = now_ms();

        if self.eng.focus == FocusField::FilePath && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.eng.focus = FocusField::None;
                    self.eng.sem_log.log_human(ts, semantic::NID_PATH_INPUT, "path.cancel", "Export Output Path", "esc");
                    return true;
                }
                VK_RETURN => {
                    let path = self.eng.file_path.clone();
                    self.eng.sem_log.log_human(ts, semantic::NID_PATH_INPUT, "path.submit", "Export Output Path", &path);
                    if let Err(e) = self.eng.export_skel_to_fs(&mut self.fs) {
                        self.eng.status = format!("Export failed: {e}");
                    }
                    self.eng.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    self.eng.file_path.pop();
                    return true;
                }
                _ => {
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..0x7F).contains(&b) { Some(b as char) } else { None }
                        })
                    });
                    if let Some(ch) = ch {
                        if !ch.is_control() && self.eng.file_path.len() < 80 {
                            self.eng.file_path.push(ch);
                            return true;
                        }
                    }
                    return false;
                }
            }
        }

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.eng.undo();
                        self.eng.sem_log.log_human(ts, semantic::NID_UNDO, "shortcut", "Ctrl+Z", if ok { "undo" } else { "empty" });
                        return ok;
                    }
                    b'y' => {
                        let ok = self.eng.redo();
                        self.eng.sem_log.log_human(ts, semantic::NID_REDO, "shortcut", "Ctrl+Y", if ok { "redo" } else { "empty" });
                        return ok;
                    }
                    b's' => {
                        self.eng.sem_log.log_human(ts, semantic::NID_EXPORT_SKEL, "shortcut", "Ctrl+S", "export.skel");
                        if let Err(e) = self.eng.export_skel_to_fs(&mut self.fs) {
                            self.eng.status = format!("Export failed: {e}");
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
                self.eng.toggle_play();
                if self.eng.playing {
                    self.reset_playback_timer();
                }
                self.eng.sem_log.log_human(
                    ts,
                    semantic::NID_PLAY_PAUSE,
                    "shortcut",
                    "Space",
                    if self.eng.playing { "play" } else { "pause" },
                );
                return true;
            }
            VK_LEFT => {
                self.eng.prev_frame();
                let detail = format!("F{}", self.eng.current_frame + 1);
                self.eng.sem_log.log_human(ts, semantic::NID_PREV_FRAME, "shortcut", "Left", &detail);
                return true;
            }
            VK_RIGHT => {
                self.eng.next_frame();
                let detail = format!("F{}", self.eng.current_frame + 1);
                self.eng.sem_log.log_human(ts, semantic::NID_NEXT_FRAME, "shortcut", "Right", &detail);
                return true;
            }
            VK_DELETE => {
                let ok = self.eng.delete_keyframe();
                self.eng.sem_log.log_human(ts, semantic::NID_DELETE_KEY, "shortcut", "Delete", if ok { "deleted" } else { "none" });
                return ok;
            }
            VK_ESCAPE => {
                self.eng.drag = None;
                self.eng.focus = FocusField::None;
                self.eng.sem_log.log_human(ts, semantic::NID_STAGE, "shortcut", "Esc", "clear");
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'k' => {
                    self.eng.insert_keyframe();
                    let st = self.eng.status.clone();
                    self.eng.sem_log.log_human(ts, semantic::NID_INSERT_KEY, "shortcut", "K", &st);
                    return true;
                }
                b'i' => {
                    self.eng.toggle_ik_enabled();
                    self.eng.sem_log.log_human(ts, semantic::NID_TOGGLE_IK, "shortcut", "I", if self.eng.ik_enabled { "on" } else { "off" });
                    return true;
                }
                b'b' => {
                    self.eng.toggle_show_bones();
                    self.eng.sem_log.log_human(ts, semantic::NID_TOGGLE_BONES, "shortcut", "B", if self.eng.show_bones { "on" } else { "off" });
                    return true;
                }
                b'm' => {
                    self.eng.toggle_show_mesh();
                    self.eng.sem_log.log_human(ts, semantic::NID_TOGGLE_MESH, "shortcut", "M", if self.eng.show_mesh { "on" } else { "off" });
                    return true;
                }
                b',' | b'[' => {
                    self.eng.prev_frame();
                    let detail = format!("F{}", self.eng.current_frame + 1);
                    self.eng.sem_log.log_human(ts, semantic::NID_PREV_FRAME, "shortcut", "[", &detail);
                    return true;
                }
                b'.' | b']' => {
                    self.eng.next_frame();
                    let detail = format!("F{}", self.eng.current_frame + 1);
                    self.eng.sem_log.log_human(ts, semantic::NID_NEXT_FRAME, "shortcut", "]", &detail);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let hit = layout::hit_ui(
            x,
            y,
            semantic::visible_bone_count(&self.eng),
            self.eng.active_clip().frame_count,
        );
        match hit {
            Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(UiTarget::Stage) => {
                if self.eng.drag.is_some() { CURSOR_SIZEALL } else { CURSOR_CROSS }
            }
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.eng.dirty {
            "BoneStudio Pro - 2D Skeletal Rigging & IK Studio *"
        } else {
            "BoneStudio Pro - 2D Skeletal Rigging & IK Studio"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_hierarchy(&mut surf, p);
        self.draw_viewport(&mut surf, p);
        self.draw_inspector(&mut surf, p);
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
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, ty, label, Color::rgb(255, 255, 255), rect);
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_accent_pill(
            surf,
            layout::export_skel_rect(),
            "Skel",
            Color::rgb(37, 99, 235),
            self.hover == Some(UiTarget::ExportSkel),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::export_atlas_rect(),
            "Atlas",
            Color::rgb(13, 148, 136),
            self.hover == Some(UiTarget::ExportAtlas),
            p,
        );
        self.draw_pill(surf, layout::export_gif_rect(), "GIF", false, true, self.hover == Some(UiTarget::ExportGif), p);
        self.draw_pill(surf, layout::export_sheet_rect(), "Sheet", false, true, self.hover == Some(UiTarget::ExportSheet), p);

        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.eng.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.eng.can_redo(), self.hover == Some(UiTarget::Redo), p);
        self.draw_pill(surf, layout::add_bone_rect(), "+Bone", false, true, self.hover == Some(UiTarget::AddBone), p);

        self.draw_pill(
            surf,
            layout::toggle_ik_rect(),
            if self.eng.ik_enabled { "IK:ON" } else { "IK:OFF" },
            self.eng.ik_enabled,
            true,
            self.hover == Some(UiTarget::ToggleIk),
            p,
        );
        self.draw_pill(
            surf,
            layout::toggle_bones_rect(),
            "Bones",
            self.eng.show_bones,
            true,
            self.hover == Some(UiTarget::ToggleBones),
            p,
        );
        self.draw_pill(
            surf,
            layout::toggle_mesh_rect(),
            "Mesh",
            self.eng.show_mesh,
            true,
            self.hover == Some(UiTarget::ToggleMesh),
            p,
        );

        for (i, skin) in SkinId::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::skin_rect(i),
                skin.short_name(),
                self.eng.skin == skin,
                true,
                self.hover == Some(UiTarget::Skin(i)),
                p,
            );
        }

        self.draw_pill(surf, layout::load_skel_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadSkel), p);
        self.draw_pill(surf, layout::reset_rig_rect(), "Reset Rig", false, true, self.hover == Some(UiTarget::ResetRig), p);
    }

    fn draw_hierarchy(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(HIERARCHY_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(HIERARCHY_RECT.right - 1, HIERARCHY_RECT.top, HIERARCHY_RECT.right, HIERARCHY_RECT.bottom),
            c(p.line),
        );

        let hdr = format!("BONES ({})", self.eng.bones.len());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            8,
            73,
            &hdr,
            c(p.text),
            HIERARCHY_RECT,
        );
        self.draw_pill(
            surf,
            layout::bone_up_rect(),
            "^",
            false,
            self.eng.bone_scroll > 0,
            self.hover == Some(UiTarget::BoneScrollUp),
            p,
        );
        self.draw_pill(
            surf,
            layout::bone_dn_rect(),
            "v",
            false,
            self.eng.bone_scroll + VISIBLE_BONE_ROWS < self.eng.bones.len(),
            self.hover == Some(UiTarget::BoneScrollDn),
            p,
        );

        let vis = semantic::visible_bone_count(&self.eng);
        for row in 0..vis {
            let bidx = self.eng.bone_scroll + row;
            let b = &self.eng.bones[bidx];
            let r = layout::bone_row_rect(row);
            let sel = bidx == self.eng.selected_bone;
            let hov = self.hover == Some(UiTarget::BoneRow(row));
            let bg = if sel {
                c(p.selection)
            } else if hov {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let border = if sel { c(p.accent) } else { c(p.line) };
            surf.fill_rounded_rect(r, 3, bg);
            surf.draw_rounded_outline(r, 3, border);

            let depth = bone_depth(&self.eng.bones, bidx).min(4) as i32;
            let dot_x = r.left + 6 + depth * 8;
            let dot_col = Color::rgb(b.bone_color.0, b.bone_color.1, b.bone_color.2);
            surf.fill_rounded_rect(Rect::from_xywh(dot_x, r.top + 8, 7, 7), 3, dot_col);

            let text_x = dot_x + 11;
            let ink = if sel { c(p.on_selection) } else { c(p.text) };
            fonts::draw_text(
                surf,
                &self.font,
                if sel { Weight::Bold } else { Weight::Regular },
                12,
                text_x,
                r.top + 4,
                &b.name,
                ink,
                Rect::new(text_x, r.top, r.right - 34, r.bottom),
            );

            let deg = self.eng.world_pose.get(bidx).map(|w| w.local_rot_cdeg / 100).unwrap_or(0);
            let deg_txt = format!("{deg}°");
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                r.right - 34,
                r.top + 5,
                &deg_txt,
                if sel { c(p.on_selection) } else { c(p.muted) },
                r,
            );
        }
    }

    fn draw_viewport(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(VIEWPORT_RECT, Color::rgb(10, 14, 24));
        surf.draw_rounded_outline(STAGE_RECT, 4, c(p.line));

        let view = layout::stage_view();
        {
            let mut canvas = SurfaceCanvas {
                surf,
                clip: STAGE_RECT,
            };
            render_rig(
                &mut canvas,
                STAGE_RECT,
                view,
                &self.eng.bones,
                &self.eng.world_pose,
                &self.eng.ik_constraints,
                self.eng.skin,
                self.eng.selected_bone,
                self.eng.selected_ik,
                true,
                self.eng.show_mesh,
                self.eng.show_bones,
                self.eng.ik_enabled,
            );
        }

        // Crisp translucent HUD badge at top-left of viewport
        let hud_rect = Rect::from_xywh(STAGE_RECT.left + 8, STAGE_RECT.top + 6, 356, 22);
        surf.fill_rounded_rect(hud_rect, 4, Color::rgb(16, 24, 42));
        surf.draw_rounded_outline(hud_rect, 4, Color::rgb(46, 78, 122));
        let hud_text = format!(
            "{} F{}/{} @{}FPS | {} | IK:{}",
            self.eng.active_clip().name,
            self.eng.current_frame + 1,
            self.eng.active_clip().frame_count,
            self.eng.active_clip().fps,
            self.eng.skin.name(),
            if self.eng.ik_enabled { "ON" } else { "OFF" }
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            hud_rect.left + 8,
            hud_rect.top + 3,
            &hud_text,
            Color::rgb(226, 242, 255),
            hud_rect,
        );
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(INSPECTOR_RECT.left, INSPECTOR_RECT.top, INSPECTOR_RECT.left + 1, INSPECTOR_RECT.bottom),
            c(p.line),
        );

        let sb = &self.eng.bones[self.eng.selected_bone];
        let wb = self.eng.world_pose.get(self.eng.selected_bone).copied().unwrap_or_default();
        let parent_name = sb
            .parent
            .and_then(|pi| self.eng.bones.get(pi))
            .map(|pb| pb.name.as_str())
            .unwrap_or("none");

        // Bone header summary card
        let info_r = layout::bone_info_rect();
        surf.fill_rounded_rect(info_r, 4, c(p.surface));
        surf.draw_rounded_outline(info_r, 4, c(p.line));
        let line1 = format!("Bone: {} (parent: {})", sb.name, parent_name);
        let line2 = format!(
            "World ({},{})  Angle: {}°",
            fp_round_px(wb.orig.x),
            fp_round_px(wb.orig.y),
            wb.world_rot_cdeg / 100
        );
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, info_r.left + 6, info_r.top + 3, &line1, c(p.text), info_r);
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, info_r.left + 6, info_r.top + 20, &line2, c(p.muted), info_r);

        // 5 Transform stepper rows
        let rows = [
            ("Rotation", format!("{} deg", sb.rot_cdeg / 100), UiTarget::RotDec, UiTarget::RotInc),
            ("Length", format!("{} px", sb.length_px), UiTarget::LenDec, UiTarget::LenInc),
            ("Offset X", format!("{} px", fp_round_px(sb.x_fp)), UiTarget::OffXDec, UiTarget::OffXInc),
            ("Offset Y", format!("{} px", fp_round_px(sb.y_fp)), UiTarget::OffYDec, UiTarget::OffYInc),
            ("Scale", format!("{}%", sb.scale_pct), UiTarget::ScaleDec, UiTarget::ScaleInc),
        ];
        for (i, (label, val, dec_t, inc_t)) in rows.iter().enumerate() {
            let y = layout::prop_row_y(i);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, 676, y + 3, label, c(p.muted), INSPECTOR_RECT);
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, 748, y + 3, val, c(p.text), INSPECTOR_RECT);
            self.draw_pill(surf, layout::prop_dec_rect(i), "-", false, true, self.hover == Some(*dec_t), p);
            self.draw_pill(surf, layout::prop_inc_rect(i), "+", false, true, self.hover == Some(*inc_t), p);
        }

        // 2-Bone IK Handles section
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 676, 240, "2-BONE IK TARGETS", c(p.text), INSPECTOR_RECT);
        for (i, ik) in self.eng.ik_constraints.iter().enumerate() {
            let lbl = if ik.pinned { format!("*{}", ik.label) } else { ik.label.clone() };
            self.draw_pill(
                surf,
                layout::ik_select_rect(i),
                &lbl,
                self.eng.selected_ik == i,
                true,
                self.hover == Some(UiTarget::IkSelect(i)),
                p,
            );
        }

        let sel_ik = &self.eng.ik_constraints[self.eng.selected_ik];
        let ik_x_txt = format!("IK X: {} px", fp_round_px(sel_ik.target.x));
        let ik_y_txt = format!("IK Y: {} px", fp_round_px(sel_ik.target.y));
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 676, layout::ik_step_row_y(0) + 3, &ik_x_txt, c(p.text), INSPECTOR_RECT);
        self.draw_pill(surf, layout::ik_x_dec_rect(), "-", false, true, self.hover == Some(UiTarget::IkXDec), p);
        self.draw_pill(surf, layout::ik_x_inc_rect(), "+", false, true, self.hover == Some(UiTarget::IkXInc), p);

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 676, layout::ik_step_row_y(1) + 3, &ik_y_txt, c(p.text), INSPECTOR_RECT);
        self.draw_pill(surf, layout::ik_y_dec_rect(), "-", false, true, self.hover == Some(UiTarget::IkYDec), p);
        self.draw_pill(surf, layout::ik_y_inc_rect(), "+", false, true, self.hover == Some(UiTarget::IkYInc), p);

        // Export output path textbox
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, 676, 362, "Export Path:", c(p.muted), INSPECTOR_RECT);
        let pr = layout::path_input_rect();
        let focused = self.eng.focus == FocusField::FilePath;
        surf.fill_rounded_rect(pr, 4, c(p.surface));
        surf.draw_rounded_outline(pr, 4, if focused { c(p.accent) } else { c(p.line) });
        let display_path = if focused {
            format!("{}|", self.eng.file_path)
        } else {
            self.eng.file_path.clone()
        };
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, pr.left + 6, pr.top + 5, &display_path, c(p.text), pr);
    }

    fn draw_timeline(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TIMELINE_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TIMELINE_RECT.left, TIMELINE_RECT.top, TIMELINE_RECT.right, TIMELINE_RECT.top + 1),
            c(p.line),
        );

        // Clip selector tabs
        for (i, clip) in self.eng.clips.iter().enumerate() {
            self.draw_pill(
                surf,
                layout::clip_tab_rect(i),
                &clip.name,
                self.eng.current_clip == i,
                true,
                self.hover == Some(UiTarget::ClipTab(i)),
                p,
            );
        }

        // Transport + Keyframe + Curve controls
        self.draw_pill(surf, layout::prev_frame_rect(), "<", false, true, self.hover == Some(UiTarget::PrevFrame), p);
        self.draw_accent_pill(
            surf,
            layout::play_btn_rect(),
            if self.eng.playing { "Pause" } else { "Play" },
            if self.eng.playing { Color::rgb(225, 29, 72) } else { Color::rgb(16, 185, 129) },
            self.hover == Some(UiTarget::PlayPause),
            p,
        );
        self.draw_pill(surf, layout::next_frame_rect(), ">", false, true, self.hover == Some(UiTarget::NextFrame), p);
        self.draw_pill(surf, layout::loop_btn_rect(), "Loop", self.eng.loop_playback, true, self.hover == Some(UiTarget::LoopToggle), p);

        self.draw_pill(surf, layout::insert_key_rect(), "+Key(K)", false, true, self.hover == Some(UiTarget::InsertKey), p);
        let has_key = self.eng.active_clip().has_key(self.eng.selected_bone, self.eng.current_frame).is_some();
        self.draw_pill(surf, layout::delete_key_rect(), "DelKey", false, has_key, self.hover == Some(UiTarget::DeleteKey), p);

        self.draw_pill(surf, layout::curve_linear_rect(), "Linear", self.eng.curve_mode == CurveMode::Linear, true, self.hover == Some(UiTarget::CurveLinear), p);
        self.draw_pill(surf, layout::curve_ease_rect(), "EaseIO", self.eng.curve_mode == CurveMode::EaseInOut, true, self.hover == Some(UiTarget::CurveEase), p);
        self.draw_pill(surf, layout::curve_stepped_rect(), "Stepped", self.eng.curve_mode == CurveMode::Stepped, true, self.hover == Some(UiTarget::CurveStepped), p);

        let badge = format!(
            "F{}/{} @ {} FPS",
            self.eng.current_frame + 1,
            self.eng.active_clip().frame_count,
            self.eng.active_clip().fps
        );
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 726, 419, &badge, c(p.text), TIMELINE_RECT);

        // Frame Ruler (1..16)
        let fc = self.eng.active_clip().frame_count.min(CLIP_FRAMES);
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 10, 447, "DOPESHEET", c(p.muted), TIMELINE_RECT);
        for col in 0..fc {
            let cr = layout::frame_col_rect(col);
            let is_cur = col == self.eng.current_frame;
            let hov = self.hover == Some(UiTarget::FrameCol(col));
            let bg = if is_cur {
                Color::rgb(37, 99, 235)
            } else if hov {
                c(p.raised)
            } else {
                c(p.surface)
            };
            surf.fill_rounded_rect(cr, 3, bg);
            surf.draw_rounded_outline(cr, 3, if is_cur { Color::rgb(56, 189, 248) } else { c(p.line) });
            let num = format!("{}", col + 1);
            let tw = fonts::text_width(Weight::Bold, 11, &num);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                cr.left + (cr.width() - tw) / 2,
                cr.top + 4,
                &num,
                if is_cur { Color::rgb(255, 255, 255) } else { c(p.text) },
                cr,
            );
        }

        // 5 Dopesheet Bone Track Rows with colored keyframe diamond markers
        let track_bones = self.dopesheet_track_bones();
        for (row, &bidx) in track_bones.iter().enumerate() {
            let ry = layout::dopesheet_row_top(row);
            let is_sel = bidx == self.eng.selected_bone;
            let lbl_rect = Rect::from_xywh(6, ry, 120, 18);
            surf.fill_rounded_rect(lbl_rect, 3, if is_sel { c(p.selection) } else { c(p.surface) });
            fonts::draw_text(
                surf,
                &self.font,
                if is_sel { Weight::Bold } else { Weight::Regular },
                11,
                12,
                ry + 2,
                &self.eng.bones[bidx].name,
                if is_sel { c(p.on_selection) } else { c(p.text) },
                lbl_rect,
            );

            for col in 0..fc {
                let cell = layout::dopesheet_cell_rect(row, col);
                let is_cur = col == self.eng.current_frame;
                let cell_bg = if is_cur {
                    Color::rgb(28, 48, 82)
                } else {
                    c(p.surface)
                };
                surf.fill_rect(cell, cell_bg);
                surf.draw_rounded_outline(cell, 2, c(p.line));

                if let Some(curve) = self.eng.active_clip().has_key(bidx, col) {
                    let kcol = match curve {
                        CurveMode::Linear => Color::rgb(56, 189, 248),
                        CurveMode::EaseInOut => Color::rgb(251, 191, 36),
                        CurveMode::Stepped => Color::rgb(244, 63, 94),
                    };
                    let cx = cell.left + cell.width() / 2;
                    let cy = cell.top + cell.height() / 2;
                    // Draw crisp diamond keyframe marker
                    for dy in -4..=4i32 {
                        let hw = 4 - dy.abs();
                        surf.fill_rect(Rect::from_xywh(cx - hw, cy + dy, hw * 2 + 1, 1), kcol);
                    }
                }
            }
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let line = format!(
            "Bone: {}  |  Clip: {} F{}/{}  |  Skin: {}  |  {}",
            self.eng.bones[self.eng.selected_bone].name,
            self.eng.active_clip().name,
            self.eng.current_frame + 1,
            self.eng.active_clip().frame_count,
            self.eng.skin.name(),
            self.eng.status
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
        "BoneStudio Pro",
    ) else {
        return 2;
    };

    // Heap-box entire app state to stay safely inside FreeModOS 64 KiB user stack
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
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
                        app.eng.drag = None;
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
                    let was_playing = app.eng.playing;
                    let ts = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.eng);
                    let mut log = core::mem::replace(
                        &mut app.eng.sem_log,
                        SemanticLogger::new("bonestudio"),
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
                                &mut app_ref.eng,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let domain_log = core::mem::replace(&mut app.eng.sem_log, log);
                    semantic::merge_semantic_log(&mut app.eng.sem_log, &domain_log);
                    let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        if app.eng.playing && !was_playing {
                            app.reset_playback_timer();
                        }
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if p.buttons & MK_LBUTTON != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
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
                                semantic::visible_bone_count(&app.eng),
                                app.eng.active_clip().frame_count,
                            );
                            match hit {
                                Some(UiTarget::Stage) => {
                                    let wpt = layout::stage_view().screen_to_world(p.x, p.y);
                                    if app.eng.begin_stage_press(wpt) {
                                        let st = app.eng.status.clone();
                                        app.eng.sem_log.log_human(
                                            now_ms(),
                                            semantic::NID_STAGE,
                                            "stage.press",
                                            "Skeletal Rigging Viewport",
                                            &st,
                                        );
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
                                    app.eng.focus = FocusField::None;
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
                        } else if app.eng.drag.is_some() {
                            let wpt = layout::stage_view().screen_to_world(p.x, p.y);
                            if app.eng.update_stage_drag(wpt) {
                                redraw = true;
                            }
                        } else {
                            let nh = layout::hit_ui(
                                p.x,
                                p.y,
                                semantic::visible_bone_count(&app.eng),
                                app.eng.active_clip().frame_count,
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
                        let finished_drag = app.eng.drag;
                        if app.eng.finish_stage_drag() {
                            if let Some(d) = finished_drag {
                                let ts = now_ms();
                                match d {
                                    StageDrag::IkHandle { ik_idx, snapshot_taken: true } => {
                                        let lbl = app.eng.ik_constraints[ik_idx].label.clone();
                                        let st = app.eng.status.clone();
                                        app.eng.sem_log.log_human(ts, semantic::NID_STAGE, "ik.drag", &lbl, &st);
                                    }
                                    StageDrag::RotateBone { bone_idx, snapshot_taken: true, .. } => {
                                        let bname = app.eng.bones[bone_idx].name.clone();
                                        let st = app.eng.status.clone();
                                        app.eng.sem_log.log_human(ts, semantic::NID_STAGE, "bone.drag", &bname, &st);
                                    }
                                    _ => {}
                                }
                            }
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL if p.wheel != 0 => {
                        let ts = now_ms();
                        if HIERARCHY_RECT.contains_point(p.x, p.y) {
                            let delta = if p.wheel > 0 { -2 } else { 2 };
                            app.eng.scroll_bones(delta, VISIBLE_BONE_ROWS);
                            let detail = format!("offset={}", app.eng.bone_scroll);
                            app.eng.sem_log.log_human(ts, semantic::NID_BONE_LIST, "wheel.scroll", "Bone Hierarchy", &detail);
                            redraw = true;
                            user_interaction = true;
                        } else if TIMELINE_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.eng.prev_frame();
                            } else {
                                app.eng.next_frame();
                            }
                            let detail = format!("F{}", app.eng.current_frame + 1);
                            app.eng.sem_log.log_human(ts, semantic::NID_FRAME_SCRUB, "wheel.scrub", "Timeline", &detail);
                            redraw = true;
                            user_interaction = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if app.eng.playing {
            let now = syscall::clock_ns();
            if now >= app.next_frame_ns {
                if app.eng.step_playback() {
                    redraw = true;
                }
                let interval = 1_000_000_000u64 / (app.eng.active_clip().fps.max(1) as u64);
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
        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);

        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() {
            return 0;
        }

        let wait_res = if app.eng.playing {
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
