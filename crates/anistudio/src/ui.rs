//! AniStudio Pro — Native FreeModOS `uitk` Studio UI, live onion-skinned 2D vector
//! animation viewport, multi-layer interactive timeline, timed playback loop, and input router.

use alloc::{boxed::Box, format, string::String};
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
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_SPACE, VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, AniDocument, FocusField, Tool};
use crate::layout::{
    self, UiTarget, INSPECTOR_RECT, STATUS_RECT, TIMELINE_RECT, TOOLBAR_RECT, TOOL_RAIL_RECT,
    VIEWPORT_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{swatch_color, swatch_name, Pt, LAYER_COUNT, SWATCH_COUNT};
use crate::raster::{rasterize_shape, render_stage, SurfaceCanvas};
use crate::semantic::{
    self, NID_ADD_BLANK_FRAME, NID_ADD_SHAPE, NID_APP_CTL, NID_AUTO_TWEEN, NID_BACK_SHAPE,
    NID_CLEAR_CELL, NID_DEL_FRAME, NID_DEL_SHAPE, NID_DUP_FRAME, NID_DUP_SHAPE, NID_EXPORT_GIF,
    NID_EXPORT_SHEET, NID_EXPORT_SVG, NID_FILL_TOGGLE, NID_FIRST_FRAME, NID_FPS_12, NID_FPS_24,
    NID_FPS_6, NID_FRAME_CELL_BASE, NID_FRONT_SHAPE, NID_LAST_FRAME, NID_LAYER_SEL_BASE,
    NID_LAYER_VIS_BASE, NID_LOAD, NID_LOOP, NID_NEW, NID_NEXT_FRAME, NID_ONION_SKIN,
    NID_PATH_INPUT, NID_PLAY_PAUSE, NID_PREV_FRAME, NID_REDO, NID_RESET_DEMO, NID_SAVE, NID_STAGE,
    NID_STAR_MODE, NID_STROKE_DOWN, NID_STROKE_UP, NID_SWATCH_BASE, NID_TIMELINE_NEXT_PAGE,
    NID_TIMELINE_PREV_PAGE, NID_TIMELINE_SCROLL, NID_TOOL_BASE, NID_UNDO,
};

const VK_F6: u16 = 0x75;

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

pub struct App {
    doc: AniDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    next_frame_ns: u64,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = AniDocument::new();
        // Open paused on showcase Frame 2/12 with Onion Skin ON so previous/next ghosts render
        // crisply immediately and semantic/UI commands respond instantaneously (Space to play).
        doc.select_frame(1);
        doc.onion_skin = true;
        doc.playing = false;
        doc.status = String::from("12-frame showcase ready (12 FPS) — Space: Play, O: Onion Skin");
        let now = syscall::clock_ns();
        let interval = 1_000_000_000u64 / (doc.fps.max(1) as u64);
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            next_frame_ns: now.saturating_add(interval),
            semantic_hash: 0,
        }
    }

    fn reset_playback_timer(&mut self) {
        let now = syscall::clock_ns();
        let interval = 1_000_000_000u64 / (self.doc.fps.max(1) as u64);
        self.next_frame_ns = now.saturating_add(interval);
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
            "anistudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::NewProj => {
                self.doc.new_blank_project();
                self.doc.sem_log.log_human(ts, NID_NEW, "project.new", "project", "click");
            }
            UiTarget::SaveProj => match self.doc.save_project_to_fs(&mut self.fs) {
                Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "project.save", &p, "ok"),
                Err(e) => {
                    self.doc.status = format!("Save failed: {e}");
                    let path = self.doc.file_path.clone();
                    self.doc.sem_log.log_error(ts, NID_SAVE, "project.save", &path, &e);
                }
            },
            UiTarget::LoadProj => match self.doc.load_project_from_fs(&self.fs) {
                Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "project.load", &p, "ok"),
                Err(e) => {
                    self.doc.status = format!("Load failed: {e}");
                    let path = self.doc.file_path.clone();
                    self.doc.sem_log.log_error(ts, NID_LOAD, "project.load", &path, &e);
                }
            },
            UiTarget::ExportGif => match self.doc.export_gif_to_fs(&mut self.fs) {
                Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.gif", &p, "GIF89a"),
                Err(e) => {
                    self.doc.status = format!("GIF export failed: {e}");
                    self.doc.sem_log.log_error(ts, NID_EXPORT_GIF, "export.gif", "gif", &e);
                }
            },
            UiTarget::ExportSvg => match self.doc.export_svg_to_fs(&mut self.fs) {
                Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.svg", &p, "SMIL SVG"),
                Err(e) => {
                    self.doc.status = format!("SVG export failed: {e}");
                    self.doc.sem_log.log_error(ts, NID_EXPORT_SVG, "export.svg", "svg", &e);
                }
            },
            UiTarget::ExportSheet => match self.doc.export_spritesheet_to_fs(&mut self.fs) {
                Ok(p) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.sheet", &p, "PNG sheet"),
                Err(e) => {
                    self.doc.status = format!("Spritesheet export failed: {e}");
                    self.doc.sem_log.log_error(ts, NID_EXPORT_SHEET, "export.sheet", "sheet", &e);
                }
            },
            UiTarget::Undo => {
                if self.doc.undo() {
                    self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "stage", "click");
                }
            }
            UiTarget::Redo => {
                if self.doc.redo() {
                    self.doc.sem_log.log_human(ts, NID_REDO, "redo", "stage", "click");
                }
            }
            UiTarget::DelShape => {
                if self.doc.delete_selected() {
                    self.doc.sem_log.log_human(ts, NID_DEL_SHAPE, "shape.delete", "stage", "click");
                }
            }
            UiTarget::OnionToggle => {
                self.doc.toggle_onion_skin();
                let on = if self.doc.onion_skin { "on" } else { "off" };
                self.doc.sem_log.log_human(ts, NID_ONION_SKIN, "onion", "Onion Skin", on);
            }
            UiTarget::AutoTween => {
                let n = self.doc.auto_tween();
                self.doc
                    .sem_log
                    .log_human(ts, NID_AUTO_TWEEN, "tween", "timeline", &format!("{n} frames"));
            }
            UiTarget::Fps6 => {
                self.doc.set_fps(6);
                self.reset_playback_timer();
                self.doc.sem_log.log_human(ts, NID_FPS_6, "fps", "playback", "6");
            }
            UiTarget::Fps12 => {
                self.doc.set_fps(12);
                self.reset_playback_timer();
                self.doc.sem_log.log_human(ts, NID_FPS_12, "fps", "playback", "12");
            }
            UiTarget::Fps24 => {
                self.doc.set_fps(24);
                self.reset_playback_timer();
                self.doc.sem_log.log_human(ts, NID_FPS_24, "fps", "playback", "24");
            }
            UiTarget::LoopToggle => {
                self.doc.toggle_loop();
                let on = if self.doc.loop_playback { "on" } else { "off" };
                self.doc.sem_log.log_human(ts, NID_LOOP, "loop", "Loop Playback", on);
            }
            UiTarget::PlayPause => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                let st = if self.doc.playing { "play" } else { "pause" };
                self.doc.sem_log.log_human(ts, NID_PLAY_PAUSE, "play", "playback", st);
            }
            UiTarget::Tool(i) => {
                self.doc.tool = Tool::from_index(i);
                self.doc.focus = FocusField::None;
                let nm = self.doc.tool.name();
                self.doc.status = format!("Tool: {nm}");
                self.doc
                    .sem_log
                    .log_human(ts, NID_TOOL_BASE + i as u32, "tool", nm, "select");
            }
            UiTarget::FillToggle => {
                self.doc.toggle_fill();
                let on = if self.doc.fill_enabled { "on" } else { "off" };
                self.doc.sem_log.log_human(ts, NID_FILL_TOGGLE, "fill", "Fill Shapes", on);
            }
            UiTarget::Swatch(i) => {
                self.doc.set_swatch(i);
                self.doc.sem_log.log_human(
                    ts,
                    NID_SWATCH_BASE + i as u32,
                    "color",
                    swatch_name(i),
                    &format!("idx={i}"),
                );
            }
            UiTarget::StrokeDown => {
                self.doc.adjust_stroke_width(-1.0);
                let w = format!("{}px", self.doc.stroke_width as i32);
                self.doc
                    .sem_log
                    .log_human(ts, NID_STROKE_DOWN, "stroke.dec", "Stroke Width", &w);
            }
            UiTarget::StrokeUp => {
                self.doc.adjust_stroke_width(1.0);
                let w = format!("{}px", self.doc.stroke_width as i32);
                self.doc
                    .sem_log
                    .log_human(ts, NID_STROKE_UP, "stroke.inc", "Stroke Width", &w);
            }
            UiTarget::StarMode => {
                self.doc.toggle_star_mode();
                let mode = if self.doc.star_mode { "star" } else { "hex" };
                self.doc
                    .sem_log
                    .log_human(ts, NID_STAR_MODE, "star_mode", "Star/Polygon", mode);
            }
            UiTarget::AddShape => {
                let id = self.doc.add_quick_shape();
                let tool = self.doc.tool.name();
                self.doc
                    .sem_log
                    .log_human(ts, NID_ADD_SHAPE, "draw.quick", tool, &format!("id={id}"));
            }
            UiTarget::DupShape => {
                if self.doc.duplicate_selected() {
                    self.doc.sem_log.log_human(ts, NID_DUP_SHAPE, "shape.dup", "stage", "click");
                }
            }
            UiTarget::FrontShape => {
                if self.doc.bring_to_front() {
                    self.doc.sem_log.log_human(ts, NID_FRONT_SHAPE, "shape.front", "stage", "click");
                }
            }
            UiTarget::BackShape => {
                if self.doc.send_to_back() {
                    self.doc.sem_log.log_human(ts, NID_BACK_SHAPE, "shape.back", "stage", "click");
                }
            }
            UiTarget::ResetDemo => {
                self.doc.load_showcase_animation();
                self.doc.playing = true;
                self.reset_playback_timer();
                self.doc
                    .sem_log
                    .log_human(ts, NID_RESET_DEMO, "project.demo", "showcase", "12f");
            }
            UiTarget::ClearCell => {
                if self.doc.clear_active_cell() {
                    self.doc.sem_log.log_human(ts, NID_CLEAR_CELL, "cell.clear", "stage", "click");
                }
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.status = String::from("Editing project path — press Enter to save");
                self.doc
                    .sem_log
                    .log_human(ts, NID_PATH_INPUT, "focus", "Project Path", "click");
            }
            UiTarget::FirstFrame => {
                self.doc.first_frame();
                self.doc.sem_log.log_human(ts, NID_FIRST_FRAME, "frame", "timeline", "first");
            }
            UiTarget::PrevFrame => {
                self.doc.prev_frame();
                let f = format!("F{}", self.doc.current_frame + 1);
                self.doc.sem_log.log_human(ts, NID_PREV_FRAME, "frame.prev", "timeline", &f);
            }
            UiTarget::NextFrame => {
                self.doc.next_frame();
                let f = format!("F{}", self.doc.current_frame + 1);
                self.doc.sem_log.log_human(ts, NID_NEXT_FRAME, "frame.next", "timeline", &f);
            }
            UiTarget::LastFrame => {
                self.doc.last_frame();
                self.doc.sem_log.log_human(ts, NID_LAST_FRAME, "frame", "timeline", "last");
            }
            UiTarget::AddBlankFrame => {
                if self.doc.insert_blank_frame() {
                    let f = format!("F{}/{}", self.doc.current_frame + 1, self.doc.frames.len());
                    self.doc
                        .sem_log
                        .log_human(ts, NID_ADD_BLANK_FRAME, "frame.add", "timeline", &f);
                }
            }
            UiTarget::DupFrame => {
                if self.doc.duplicate_frame() {
                    let f = format!("F{}/{}", self.doc.current_frame + 1, self.doc.frames.len());
                    self.doc
                        .sem_log
                        .log_human(ts, NID_DUP_FRAME, "frame.dup", "timeline", &f);
                }
            }
            UiTarget::DelFrame => {
                if self.doc.delete_frame() {
                    let f = format!("{} left", self.doc.frames.len());
                    self.doc
                        .sem_log
                        .log_human(ts, NID_DEL_FRAME, "frame.del", "timeline", &f);
                }
            }
            UiTarget::TimelinePrevPage => {
                self.doc.scroll_timeline(-4);
                let sc = format!("scroll={}", self.doc.timeline_scroll);
                self.doc
                    .sem_log
                    .log_human(ts, NID_TIMELINE_PREV_PAGE, "timeline.scroll", "timeline", &sc);
            }
            UiTarget::TimelineNextPage => {
                self.doc.scroll_timeline(4);
                let sc = format!("scroll={}", self.doc.timeline_scroll);
                self.doc
                    .sem_log
                    .log_human(ts, NID_TIMELINE_NEXT_PAGE, "timeline.scroll", "timeline", &sc);
            }
            UiTarget::LayerVis(li) => {
                self.doc.toggle_layer_visible(li);
                let name = self.doc.layers[li].name.clone();
                let vis = if self.doc.layers[li].visible { "on" } else { "off" };
                self.doc.sem_log.log_human(
                    ts,
                    NID_LAYER_VIS_BASE + li as u32,
                    "layer.vis",
                    &name,
                    vis,
                );
            }
            UiTarget::LayerSelect(li) => {
                self.doc.select_layer(li);
                let name = self.doc.layers[li].name.clone();
                self.doc.sem_log.log_human(
                    ts,
                    NID_LAYER_SEL_BASE + li as u32,
                    "layer.select",
                    &name,
                    "click",
                );
            }
            UiTarget::FrameCell(li, col) => {
                if li < LAYER_COUNT {
                    self.doc.active_layer = li;
                }
                let fidx = self.doc.timeline_scroll + col;
                self.doc.select_frame(fidx);
                self.doc.sem_log.log_human(
                    ts,
                    NID_FRAME_CELL_BASE + col as u32,
                    "frame.select",
                    "timeline",
                    &format!("F{}", self.doc.current_frame + 1),
                );
            }
            UiTarget::Stage => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let ts = now_ms();

        // Project path text input mode
        if self.doc.focus == FocusField::FilePath && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    match self.doc.save_project_to_fs(&mut self.fs) {
                        Ok(p) => self
                            .doc
                            .sem_log
                            .log_file(ts, LogActor::Human, "project.save", &p, "enter"),
                        Err(e) => {
                            self.doc.status = format!("Save failed: {e}");
                            let path = self.doc.file_path.clone();
                            self.doc
                                .sem_log
                                .log_error(ts, NID_PATH_INPUT, "project.save", &path, &e);
                        }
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
                            if (0x20..=0x7E).contains(&b) { Some(b as char) } else { None }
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

        // Ctrl shortcuts
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_UNDO, "key.undo", "stage", "Ctrl+Z");
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            self.doc.sem_log.log_human(ts, NID_REDO, "key.redo", "stage", "Ctrl+Y");
                        }
                        return ok;
                    }
                    b'd' => {
                        let ok = self.doc.duplicate_selected();
                        if ok {
                            self.doc
                                .sem_log
                                .log_human(ts, NID_DUP_SHAPE, "key.dup", "stage", "Ctrl+D");
                        }
                        return ok;
                    }
                    b's' => {
                        match self.doc.save_project_to_fs(&mut self.fs) {
                            Ok(p) => self.doc.sem_log.log_file(
                                ts,
                                LogActor::Human,
                                "project.save",
                                &p,
                                "Ctrl+S",
                            ),
                            Err(e) => {
                                self.doc.status = format!("Save failed: {e}");
                                let path = self.doc.file_path.clone();
                                self.doc
                                    .sem_log
                                    .log_error(ts, NID_SAVE, "project.save", &path, &e);
                            }
                        }
                        return true;
                    }
                    b'e' => {
                        match self.doc.export_gif_to_fs(&mut self.fs) {
                            Ok(p) => self.doc.sem_log.log_file(
                                ts,
                                LogActor::Human,
                                "export.gif",
                                &p,
                                "Ctrl+E",
                            ),
                            Err(e) => {
                                self.doc.status = format!("GIF export failed: {e}");
                                self.doc
                                    .sem_log
                                    .log_error(ts, NID_EXPORT_GIF, "export.gif", "gif", &e);
                            }
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // Animation & stage shortcuts
        match vk {
            VK_SPACE => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                let st = if self.doc.playing { "play" } else { "pause" };
                self.doc
                    .sem_log
                    .log_human(ts, NID_PLAY_PAUSE, "key.play", "playback", st);
                return true;
            }
            VK_F6 => {
                let ok = self.doc.duplicate_frame();
                if ok {
                    self.doc
                        .sem_log
                        .log_human(ts, NID_DUP_FRAME, "key.frame_dup", "timeline", "F6");
                }
                return ok;
            }
            VK_DELETE | VK_BACK => {
                let ok = self.doc.delete_selected();
                if ok {
                    self.doc
                        .sem_log
                        .log_human(ts, NID_DEL_SHAPE, "key.delete", "stage", "Del");
                }
                return ok;
            }
            VK_ESCAPE => {
                self.doc.selected = None;
                self.doc.drag = None;
                return true;
            }
            VK_LEFT => {
                let ok = self.doc.nudge_selected(-4.0, 0.0);
                if ok {
                    self.doc.sem_log.log_human(ts, NID_STAGE, "key.nudge", "stage", "dx=-4");
                }
                return ok;
            }
            VK_RIGHT => {
                let ok = self.doc.nudge_selected(4.0, 0.0);
                if ok {
                    self.doc.sem_log.log_human(ts, NID_STAGE, "key.nudge", "stage", "dx=4");
                }
                return ok;
            }
            VK_UP => {
                let ok = self.doc.nudge_selected(0.0, -4.0);
                if ok {
                    self.doc.sem_log.log_human(ts, NID_STAGE, "key.nudge", "stage", "dy=-4");
                }
                return ok;
            }
            VK_DOWN => {
                let ok = self.doc.nudge_selected(0.0, 4.0);
                if ok {
                    self.doc.sem_log.log_human(ts, NID_STAGE, "key.nudge", "stage", "dy=4");
                }
                return ok;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'o' => {
                    self.doc.toggle_onion_skin();
                    let on = if self.doc.onion_skin { "on" } else { "off" };
                    self.doc.sem_log.log_human(ts, NID_ONION_SKIN, "key.onion", "Onion Skin", on);
                    return true;
                }
                b'v' => {
                    self.doc.tool = Tool::Select;
                    self.doc.status = String::from("Tool: Select");
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE, "key.tool", "Select", "V");
                    return true;
                }
                b'b' => {
                    self.doc.tool = Tool::Brush;
                    self.doc.status = String::from("Tool: Brush");
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 1, "key.tool", "Brush", "B");
                    return true;
                }
                b'l' => {
                    self.doc.tool = Tool::Line;
                    self.doc.status = String::from("Tool: Line");
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 2, "key.tool", "Line", "L");
                    return true;
                }
                b'r' => {
                    self.doc.tool = Tool::Rect;
                    self.doc.status = String::from("Tool: Rectangle");
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 3, "key.tool", "Rectangle", "R");
                    return true;
                }
                b'e' => {
                    self.doc.tool = Tool::Ellipse;
                    self.doc.status = String::from("Tool: Ellipse");
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 4, "key.tool", "Ellipse", "E");
                    return true;
                }
                b's' => {
                    self.doc.tool = Tool::StarPoly;
                    self.doc.status = String::from("Tool: Star/Polygon");
                    self.doc
                        .sem_log
                        .log_human(ts, NID_TOOL_BASE + 5, "key.tool", "Star/Polygon", "S");
                    return true;
                }
                b'x' => {
                    self.doc.tool = Tool::Eraser;
                    self.doc.status = String::from("Tool: Eraser");
                    self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 6, "key.tool", "Eraser", "X");
                    return true;
                }
                b',' | b'[' => {
                    self.doc.prev_frame();
                    let f = format!("F{}", self.doc.current_frame + 1);
                    self.doc.sem_log.log_human(ts, NID_PREV_FRAME, "key.frame", "timeline", &f);
                    return true;
                }
                b'.' | b']' => {
                    self.doc.next_frame();
                    let f = format!("F{}", self.doc.current_frame + 1);
                    self.doc.sem_log.log_human(ts, NID_NEXT_FRAME, "key.frame", "timeline", &f);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let hit = layout::hit_ui(x, y, semantic::visible_timeline_cols(&self.doc));
        match hit {
            Some(UiTarget::PathInput) => CURSOR_IBEAM,
            Some(UiTarget::Stage) => match self.doc.tool {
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
    // Rendering
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "AniStudio Pro - 2D Vector & Frame Animation Studio *"
        } else {
            "AniStudio Pro - 2D Vector & Frame Animation Studio"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_tool_rail(&mut surf, p);
        self.draw_stage_viewport(&mut surf);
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

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );
        let has_sel = self.doc.selected.is_some();

        self.draw_pill(surf, layout::new_btn_rect(), "New", false, true, self.hover == Some(UiTarget::NewProj), p);
        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), p);

        self.draw_accent_pill(
            surf,
            layout::export_gif_rect(),
            "GIF",
            Color::rgb(79, 70, 229),
            self.hover == Some(UiTarget::ExportGif),
            p,
        );
        self.draw_pill(surf, layout::export_svg_rect(), "SVG", false, true, self.hover == Some(UiTarget::ExportSvg), p);
        self.draw_pill(surf, layout::export_sheet_rect(), "Sheet", false, true, self.hover == Some(UiTarget::ExportSheet), p);

        surf.fill_rect(Rect::from_xywh(302, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);
        self.draw_pill(surf, layout::del_shape_rect(), "Del", false, has_sel, self.hover == Some(UiTarget::DelShape), p);

        surf.fill_rect(Rect::from_xywh(449, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::onion_rect(), "Onion", self.doc.onion_skin, true, self.hover == Some(UiTarget::OnionToggle), p);
        self.draw_accent_pill(
            surf,
            layout::tween_rect(),
            "Tween",
            Color::rgb(13, 148, 136),
            self.hover == Some(UiTarget::AutoTween),
            p,
        );

        surf.fill_rect(Rect::from_xywh(603, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::fps6_rect(), "6f", self.doc.fps == 6, true, self.hover == Some(UiTarget::Fps6), p);
        self.draw_pill(surf, layout::fps12_rect(), "12f", self.doc.fps == 12, true, self.hover == Some(UiTarget::Fps12), p);
        self.draw_pill(surf, layout::fps24_rect(), "24f", self.doc.fps == 24, true, self.hover == Some(UiTarget::Fps24), p);

        surf.fill_rect(Rect::from_xywh(746, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::loop_rect(), "Loop", self.doc.loop_playback, true, self.hover == Some(UiTarget::LoopToggle), p);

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

    fn draw_tool_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOL_RAIL_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOL_RAIL_RECT.right - 1, TOOL_RAIL_RECT.top, TOOL_RAIL_RECT.right, TOOL_RAIL_RECT.bottom),
            c(p.line),
        );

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
        self.draw_pill(
            surf,
            layout::fill_toggle_rect(),
            "Fill",
            self.doc.fill_enabled,
            true,
            self.hover == Some(UiTarget::FillToggle),
            p,
        );

        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 8, 194, "Palette", c(p.muted), TOOL_RAIL_RECT);
        for i in 0..SWATCH_COUNT {
            let r = layout::swatch_rect(i);
            surf.fill_rounded_rect(r, 3, swatch_color(i).to_gui_color());
            let border = if self.doc.swatch_idx == i {
                Color::rgb(255, 255, 255)
            } else {
                c(p.line)
            };
            surf.draw_rounded_outline(r, 3, border);
        }

        let wlbl = format!("W: {}px", self.doc.stroke_width as i32);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 8, 302, &wlbl, c(p.text), TOOL_RAIL_RECT);
        self.draw_pill(
            surf,
            layout::stroke_down_rect(),
            "-",
            false,
            self.doc.stroke_width > 1.0,
            self.hover == Some(UiTarget::StrokeDown),
            p,
        );
        self.draw_pill(
            surf,
            layout::stroke_up_rect(),
            "+",
            false,
            self.doc.stroke_width < 12.0,
            self.hover == Some(UiTarget::StrokeUp),
            p,
        );
        self.draw_pill(
            surf,
            layout::star_mode_rect(),
            if self.doc.star_mode { "5-Star" } else { "Hex" },
            self.doc.star_mode,
            true,
            self.hover == Some(UiTarget::StarMode),
            p,
        );
        self.draw_pill(
            surf,
            layout::add_shape_rect(),
            "+ Shape",
            false,
            true,
            self.hover == Some(UiTarget::AddShape),
            p,
        );
    }

    fn draw_stage_viewport(&self, surf: &mut SurfaceMut<'_>) {
        // Dark cinema studio surround
        surf.fill_rect(VIEWPORT_RECT, Color::rgb(13, 18, 30));

        let (stage_rect, xf) = layout::stage_viewport(self.doc.width, self.doc.height);
        surf.draw_drop_shadow(stage_rect, 2, 8, VIEWPORT_RECT);
        surf.fill_rect(stage_rect, self.doc.bg_color.to_gui_color());

        // Render active frame + Onion Skin rose/cyan ghosts directly onto stage!
        {
            let mut canvas = SurfaceCanvas { surf, clip: stage_rect };
            render_stage(
                &mut canvas,
                &self.doc.frames,
                self.doc.current_frame,
                &self.doc.layers,
                self.doc.onion_skin,
                self.doc.loop_playback,
                xf,
            );

            // Live freehand brush or shape creation preview
            if let Some(prev) = self.doc.preview_shape() {
                rasterize_shape(&mut canvas, &prev, xf);
            }
        }

        // Crisp cyan border around stage (or pulsing green tint when playing)
        let stage_border = if self.doc.playing {
            Color::rgb(16, 185, 129)
        } else {
            Color::rgb(71, 85, 105)
        };
        surf.draw_rect_outline(stage_rect, stage_border, 1);

        // Selection bounding box & corner handles
        if let Some(sh) = self.doc.selected_shape() {
            let bb = sh.bbox();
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
        }

        // Subtle live badge at top-left of viewport bezel
        let badge = format!(
            "F{}/{} {}fps{}",
            self.doc.current_frame + 1,
            self.doc.frames.len(),
            self.doc.fps,
            if self.doc.onion_skin { " [ONION]" } else { "" }
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            VIEWPORT_RECT.left + 8,
            VIEWPORT_RECT.top + 2,
            &badge,
            Color::rgb(148, 163, 184),
            VIEWPORT_RECT,
        );
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(INSPECTOR_RECT.left, INSPECTOR_RECT.top, INSPECTOR_RECT.left + 1, INSPECTOR_RECT.bottom),
            c(p.line),
        );

        // Frame & Layer overview box
        let fr = layout::frame_info_rect();
        surf.fill_rounded_rect(fr, 4, c(p.surface));
        surf.draw_rounded_outline(fr, 4, c(p.line));
        let fl1 = format!("Frame {} / {}  ({} FPS)", self.doc.current_frame + 1, self.doc.frames.len(), self.doc.fps);
        let fl2 = format!(
            "Layer: {}  |  {} objs",
            self.doc.layers[self.doc.active_layer].name,
            self.doc.total_shapes_in_current_frame()
        );
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, fr.left + 6, fr.top + 4, &fl1, c(p.text), fr);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, fr.left + 6, fr.top + 24, &fl2, c(p.muted), fr);

        // Selected shape inspector box
        let sr = layout::sel_info_rect();
        surf.fill_rounded_rect(sr, 4, c(p.surface));
        surf.draw_rounded_outline(sr, 4, c(p.line));
        if let Some(sh) = self.doc.selected_shape() {
            let bb = sh.bbox();
            let s1 = format!("{} #{} (T{})", sh.kind.type_name(), sh.id, sh.track_id);
            let s2 = format!(
                "{},{} {}x{} W:{}px",
                bb.min_x as i32,
                bb.min_y as i32,
                bb.width() as i32,
                bb.height() as i32,
                sh.stroke_width as i32
            );
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, sr.left + 6, sr.top + 5, &s1, c(p.text), sr);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, sr.left + 6, sr.top + 26, &s2, c(p.muted), sr);
        } else {
            let s1 = format!("Color: {}", swatch_name(self.doc.swatch_idx));
            let s2 = format!("Fill: {} | Onion: {}", if self.doc.fill_enabled { "ON" } else { "OFF" }, if self.doc.onion_skin { "ON" } else { "OFF" });
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, sr.left + 6, sr.top + 5, &s1, c(p.text), sr);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, sr.left + 6, sr.top + 26, &s2, c(p.muted), sr);
        }

        let has_sel = self.doc.selected.is_some();
        self.draw_pill(surf, layout::dup_shape_rect(), "Dup", false, has_sel, self.hover == Some(UiTarget::DupShape), p);
        self.draw_pill(surf, layout::front_shape_rect(), "Front", false, has_sel, self.hover == Some(UiTarget::FrontShape), p);
        self.draw_pill(surf, layout::back_shape_rect(), "Back", false, has_sel, self.hover == Some(UiTarget::BackShape), p);

        self.draw_pill(surf, layout::reset_demo_rect(), "Demo 12f", false, true, self.hover == Some(UiTarget::ResetDemo), p);
        self.draw_pill(surf, layout::clear_cell_rect(), "Clear Cell", false, true, self.hover == Some(UiTarget::ClearCell), p);

        // Project path textbox
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 694, 252, "Project Path:", c(p.muted), INSPECTOR_RECT);
        let pr = layout::path_input_rect();
        let focused = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(pr, 4, theme::INPUT_BG);
        surf.draw_rounded_outline(pr, 4, if focused { theme::ACCENT } else { c(p.line) });
        let disp = if focused {
            format!("{}|", self.doc.file_path)
        } else {
            self.doc.file_path.clone()
        };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            pr.left + 5,
            pr.top + (pr.height() - FONT_H) / 2,
            &disp,
            c(p.text),
            pr,
        );

        // Export formats & shortcut cheat card
        let ec = layout::export_card_rect();
        surf.fill_rounded_rect(ec, 4, c(p.surface));
        surf.draw_rounded_outline(ec, 4, c(p.line));
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, ec.left + 6, ec.top + 4, "Exports & Hotkeys", c(p.text), ec);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, ec.left + 6, ec.top + 22, "GIF89a / SMIL SVG / PNG", c(p.muted), ec);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, ec.left + 6, ec.top + 40, "Space: Play  O: Onion", c(p.muted), ec);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, ec.left + 6, ec.top + 58, "F6: Dup Fr   Ctrl+Z: Undo", c(p.muted), ec);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, ec.left + 6, ec.top + 74, "V B L R E S X: Tools", c(p.muted), ec);
    }

    fn draw_timeline(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TIMELINE_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TIMELINE_RECT.left, TIMELINE_RECT.top, TIMELINE_RECT.right, TIMELINE_RECT.top + 1),
            c(p.line),
        );

        // Timeline header controls
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 8, 415, "TIMELINE", c(p.text), TIMELINE_RECT);
        self.draw_pill(surf, layout::first_frame_rect(), "|<", false, self.doc.current_frame > 0, self.hover == Some(UiTarget::FirstFrame), p);
        self.draw_pill(surf, layout::prev_frame_rect(), "<", false, self.doc.frames.len() > 1, self.hover == Some(UiTarget::PrevFrame), p);
        self.draw_pill(surf, layout::next_frame_rect(), ">", false, self.doc.frames.len() > 1, self.hover == Some(UiTarget::NextFrame), p);
        self.draw_pill(surf, layout::last_frame_rect(), ">|", false, self.doc.current_frame + 1 < self.doc.frames.len(), self.hover == Some(UiTarget::LastFrame), p);
        self.draw_pill(surf, layout::add_blank_frame_rect(), "+ Blank", false, true, self.hover == Some(UiTarget::AddBlankFrame), p);
        self.draw_pill(surf, layout::dup_frame_rect(), "Dup F6", false, true, self.hover == Some(UiTarget::DupFrame), p);
        self.draw_pill(surf, layout::del_frame_rect(), "- Frame", false, true, self.hover == Some(UiTarget::DelFrame), p);

        // Playhead timecode summary
        let cur_ms = ((self.doc.current_frame as u32) * 1000) / (self.doc.fps.max(1) as u32);
        let tot_ms = ((self.doc.frames.len() as u32) * 1000) / (self.doc.fps.max(1) as u32);
        let tc = format!(
            "Frame {:02}/{:02}  ({}.{:02}s / {}.{:02}s)",
            self.doc.current_frame + 1,
            self.doc.frames.len(),
            cur_ms / 1000,
            (cur_ms % 1000) / 10,
            tot_ms / 1000,
            (tot_ms % 1000) / 10
        );
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 442, 415, &tc, c(p.text), TIMELINE_RECT);

        self.draw_pill(
            surf,
            layout::timeline_prev_page_rect(),
            "< Pg",
            false,
            self.doc.timeline_scroll > 0,
            self.hover == Some(UiTarget::TimelinePrevPage),
            p,
        );
        self.draw_pill(
            surf,
            layout::timeline_next_page_rect(),
            "Pg >",
            false,
            self.doc.timeline_scroll + crate::engine::MAX_TIMELINE_COLS < self.doc.frames.len(),
            self.hover == Some(UiTarget::TimelineNextPage),
            p,
        );

        // Frame number ruler
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 10, 441, "Layers", c(p.muted), TIMELINE_RECT);
        let vis_cols = semantic::visible_timeline_cols(&self.doc);
        let prev_onion = if self.doc.onion_skin && self.doc.frames.len() > 1 {
            if self.doc.current_frame > 0 {
                Some(self.doc.current_frame - 1)
            } else if self.doc.loop_playback {
                Some(self.doc.frames.len() - 1)
            } else {
                None
            }
        } else {
            None
        };
        let next_onion = if self.doc.onion_skin && self.doc.frames.len() > 1 {
            if self.doc.current_frame + 1 < self.doc.frames.len() {
                Some(self.doc.current_frame + 1)
            } else if self.doc.loop_playback {
                Some(0)
            } else {
                None
            }
        } else {
            None
        };

        for col in 0..vis_cols {
            let fidx = self.doc.timeline_scroll + col;
            let rr = layout::frame_ruler_rect(col);
            let is_cur = fidx == self.doc.current_frame;
            let bg = if is_cur {
                Color::rgb(14, 165, 233)
            } else if prev_onion == Some(fidx) {
                Color::rgb(159, 18, 57)
            } else if next_onion == Some(fidx) {
                Color::rgb(3, 105, 161)
            } else {
                c(p.surface)
            };
            surf.fill_rounded_rect(rr, 3, bg);
            let num_s = format!("{}", fidx + 1);
            let tw = fonts::text_width(Weight::Bold, 12, &num_s);
            let ink = if is_cur || prev_onion == Some(fidx) || next_onion == Some(fidx) {
                Color::rgb(255, 255, 255)
            } else {
                c(p.muted)
            };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                rr.left + (rr.width() - tw) / 2,
                rr.top + 1,
                &num_s,
                ink,
                rr,
            );
        }

        // 3 Layer rows & interactive frame cells
        let layer_dot_colors = [
            Color::rgb(56, 189, 248), // Background: sky blue
            Color::rgb(129, 140, 248), // Character: indigo
            Color::rgb(245, 158, 11), // FX: amber gold
        ];

        for li in 0..LAYER_COUNT {
            let lm = &self.doc.layers[li];
            self.draw_pill(
                surf,
                layout::layer_vis_rect(li),
                if lm.visible { "V" } else { "-" },
                lm.visible,
                true,
                self.hover == Some(UiTarget::LayerVis(li)),
                p,
            );
            self.draw_pill(
                surf,
                layout::layer_select_rect(li),
                &lm.name,
                self.doc.active_layer == li,
                true,
                self.hover == Some(UiTarget::LayerSelect(li)),
                p,
            );

            for col in 0..vis_cols {
                let fidx = self.doc.timeline_scroll + col;
                let cr = layout::frame_cell_rect(li, col);
                let is_cur_frame = fidx == self.doc.current_frame;
                let is_active_cell = is_cur_frame && li == self.doc.active_layer;
                let hovered = self.hover == Some(UiTarget::FrameCell(li, col));
                let has_content = !self.doc.frames[fidx].layers[li].is_empty();

                let cell_bg = if is_active_cell {
                    c(p.selection)
                } else if is_cur_frame {
                    c(p.raised)
                } else if hovered {
                    c(p.raised)
                } else {
                    c(p.surface)
                };
                let cell_border = if is_cur_frame {
                    Color::rgb(56, 189, 248)
                } else if hovered {
                    c(p.accent)
                } else {
                    c(p.line)
                };
                surf.fill_rounded_rect(cr, 3, cell_bg);
                surf.draw_rounded_outline(cr, 3, cell_border);

                // Keyframe indicator dot (filled colored dot if cell has shapes, hollow ring if blank)
                let dot = Rect::from_xywh(cr.left + (cr.width() - 10) / 2, cr.top + (cr.height() - 10) / 2, 10, 10);
                if has_content {
                    surf.fill_rounded_rect(dot, 5, layer_dot_colors[li]);
                } else {
                    let ring_col = if is_active_cell {
                        c(p.on_selection)
                    } else {
                        c(p.muted)
                    };
                    surf.draw_rounded_outline(dot, 5, ring_col);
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
            "Tool: {}  |  F{}/{}  |  {} FPS  |  Layer: {}  |  ({},{})  |  {}",
            self.doc.tool.name(),
            self.doc.current_frame + 1,
            self.doc.frames.len(),
            self.doc.fps,
            self.doc.layers[self.doc.active_layer].name,
            self.doc.cursor_stage.x as i32,
            self.doc.cursor_stage.y as i32,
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
        "AniStudio Pro",
    ) else {
        return 2;
    };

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
                    let was_playing = app.doc.playing;
                    let ts_ms = now_ms();
                    let tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("anistudio"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        ts_ms,
                        Some(&tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            semantic::handle_semantic_act(&mut app_ref.doc, &mut app_ref.fs, nid, action)
                        },
                    );
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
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
                        if p.buttons & MK_LBUTTON != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_btn");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let hit = layout::hit_ui(p.x, p.y, semantic::visible_timeline_cols(&app.doc));
                            match hit {
                                Some(UiTarget::Stage) => {
                                    let (_, xf) = layout::stage_viewport(app.doc.width, app.doc.height);
                                    let st_pt = xf.unmap(p.x as f32, p.y as f32);
                                    app.doc.begin_stage_press(st_pt);
                                    redraw = true;
                                    user_interaction = true;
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
                        } else if app.doc.drag.is_some() {
                            let (_, xf) = layout::stage_viewport(app.doc.width, app.doc.height);
                            let st_pt = xf.unmap(p.x as f32, p.y as f32);
                            if app.doc.update_stage_drag(st_pt) {
                                redraw = true;
                            }
                        } else {
                            if VIEWPORT_RECT.contains_point(p.x, p.y) {
                                let (_, xf) = layout::stage_viewport(app.doc.width, app.doc.height);
                                app.doc.cursor_stage = xf.unmap(p.x as f32, p.y as f32);
                            }
                            let nh = layout::hit_ui(p.x, p.y, semantic::visible_timeline_cols(&app.doc));
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.doc.drag.is_some() && app.doc.finish_stage_drag() {
                            let tool = app.doc.tool.name();
                            let detail = app.doc.status.clone();
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_STAGE,
                                "stage.commit",
                                tool,
                                &detail,
                            );
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if TIMELINE_RECT.contains_point(p.x, p.y) {
                            let step = if p.wheel > 0 { -2 } else { 2 };
                            app.doc.scroll_timeline(step);
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_TIMELINE_SCROLL,
                                "wheel.scroll",
                                "Timeline Frames",
                                &format!("scroll={}", app.doc.timeline_scroll),
                            );
                            redraw = true;
                            user_interaction = true;
                        } else if VIEWPORT_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.prev_frame();
                            } else if p.wheel < 0 {
                                app.doc.next_frame();
                            }
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_STAGE,
                                "wheel.frame",
                                "Animation Stage",
                                &format!("F{}", app.doc.current_frame + 1),
                            );
                            redraw = true;
                            user_interaction = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        // Timed frame-by-frame animation playback step
        if app.doc.playing {
            let now = syscall::clock_ns();
            if now >= app.next_frame_ns {
                if app.doc.step_playback() {
                    redraw = true;
                }
                let interval = 1_000_000_000u64 / (app.doc.fps.max(1) as u64);
                app.next_frame_ns = now.saturating_add(interval);
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, user_interaction);
            if user_interaction {
                let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
            }
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }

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
