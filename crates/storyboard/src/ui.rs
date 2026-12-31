//! StoryBoard Pro — Native FreeModOS `uitk` bare-metal director's studio UI & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB stack
//! safety, dark-glass director's studio aesthetic, strict `fonts::text_width` truncation/wrapping,
//! smooth 5:4 fixed-point canvas scaling, live mini-render board strip, and real-time animatic playback.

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
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
    MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE,
    WS_VISIBLE,
};

use crate::engine::{
    StoryboardDocument, DEFAULT_EDL_PATH, DEFAULT_GIF_PATH, DEFAULT_PDF_PATH, DEFAULT_SHEET_PATH,
};
use crate::layout::{
    self, UiTarget, CANVAS_RECT, INSPECTOR_RECT, STATUS_RECT, TIMELINE_RECT, TOOLBAR_RECT,
    TOOL_RAIL_RECT, VIEWPORT_CAPTION_RECT, VIEWPORT_HEADER_RECT, VIEWPORT_RECT, WIN_H, WIN_W,
    WIN_X, WIN_Y,
};
use crate::model::{
    downsample_thumb_128x72, format_runtime_ds, render_board_image, AspectRatio, CameraMove,
    FocusField, ShotType, Tool, BRUSH_SIZES, CANVAS_H, CANVAS_W, MAX_DURATION_DS, MIN_DURATION_DS,
    SWATCHES, SWATCH_COUNT,
};
use crate::semantic::{
    self, NID_ACTION_INPUT, NID_ADD_BOARD, NID_APP_CTL, NID_ASPECT_BASE, NID_BOARD_CARD_BASE,
    NID_BOARD_STRIP, NID_BRUSH_BASE, NID_CAM_BASE, NID_CANVAS, NID_CLEAR_BOARD, NID_DEL_BOARD,
    NID_DIALOGUE_INPUT, NID_DUP_BOARD, NID_DUR_DEC, NID_DUR_INC, NID_DUR_VAL, NID_EXPORT_EDL,
    NID_EXPORT_GIF, NID_EXPORT_PDF, NID_EXPORT_SHEET, NID_GRID, NID_LOAD, NID_LOOP, NID_MOVE_LEFT,
    NID_MOVE_RIGHT, NID_NEW, NID_NEXT_BOARD, NID_ONION, NID_PATH_INPUT, NID_PLAY_PAUSE,
    NID_PREV_BOARD, NID_REDO, NID_RELOAD_DEMO, NID_SAVE, NID_SHOT_BASE, NID_STRIP_LEFT,
    NID_STRIP_RIGHT, NID_SWATCH_BASE, NID_TOOL_BASE, NID_UNDO,
};

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Measure with `fonts::text_width` and truncate cleanly with `"..."` if wider than `max_w`.
fn truncate_fit(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 {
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

/// Pure-integer 2-line word wrap measured strictly via `fonts::text_width`.
fn wrap_two_lines_fit(weight: Weight, px: u16, text: &str, max_w: i32) -> (String, String) {
    if max_w <= 8 || text.is_empty() {
        return (String::new(), String::new());
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return (String::from(text), String::new());
    }
    let mut line1 = String::new();
    let mut rest_words: Vec<&str> = Vec::new();
    let mut on_line2 = false;

    for word in text.split_whitespace() {
        if !on_line2 {
            let mut candidate = line1.clone();
            if !candidate.is_empty() {
                candidate.push(' ');
            }
            candidate.push_str(word);
            if fonts::text_width(weight, px, &candidate) <= max_w {
                line1 = candidate;
            } else if line1.is_empty() {
                line1 = truncate_fit(weight, px, word, max_w);
                on_line2 = true;
            } else {
                on_line2 = true;
                rest_words.push(word);
            }
        } else {
            rest_words.push(word);
        }
    }

    let line2_raw = rest_words.join(" ");
    let line2 = truncate_fit(weight, px, &line2_raw, max_w);
    (line1, line2)
}

/// Pure-integer fixed-point bilinear blit of `384x216` `RgbaImage` onto `dst_rect` (`480x270`).
fn blit_scaled_bilinear(surf: &mut SurfaceMut<'_>, src: &RgbaImage, dst_rect: Rect) {
    let dw = dst_rect.width().max(1) as u32;
    let dh = dst_rect.height().max(1) as u32;
    let sw = src.width;
    let sh = src.height;
    let max_sx = sw.saturating_sub(1);
    let max_sy = sh.saturating_sub(1);

    for dy in 0..dh {
        // Fixed-point 8.8 source y
        let fy = (dy * sh * 256) / dh;
        let sy0 = (fy >> 8).min(max_sy);
        let sy1 = (sy0 + 1).min(max_sy);
        let wy = fy & 0xFF;
        let iwy = 256 - wy;
        let row0 = (sy0 as usize) * (sw as usize);
        let row1 = (sy1 as usize) * (sw as usize);
        let py = dst_rect.top + dy as i32;

        for dx in 0..dw {
            let fx = (dx * sw * 256) / dw;
            let sx0 = (fx >> 8).min(max_sx);
            let sx1 = (sx0 + 1).min(max_sx);
            let wx = fx & 0xFF;
            let iwx = 256 - wx;

            let p00 = src.pixels[row0 + sx0 as usize];
            let p10 = src.pixels[row0 + sx1 as usize];
            let p01 = src.pixels[row1 + sx0 as usize];
            let p11 = src.pixels[row1 + sx1 as usize];

            let w00 = iwx * iwy;
            let w10 = wx * iwy;
            let w01 = iwx * wy;
            let w11 = wx * wy;

            let r = ((((p00 >> 16) & 0xFF) * w00
                + ((p10 >> 16) & 0xFF) * w10
                + ((p01 >> 16) & 0xFF) * w01
                + ((p11 >> 16) & 0xFF) * w11
                + 32768)
                >> 16) as u8;
            let g = ((((p00 >> 8) & 0xFF) * w00
                + ((p10 >> 8) & 0xFF) * w10
                + ((p01 >> 8) & 0xFF) * w01
                + ((p11 >> 8) & 0xFF) * w11
                + 32768)
                >> 16) as u8;
            let b = (((p00 & 0xFF) * w00
                + (p10 & 0xFF) * w10
                + (p01 & 0xFF) * w01
                + (p11 & 0xFF) * w11
                + 32768)
                >> 16) as u8;

            surf.put_rgb(dst_rect.left + dx as i32, py, Color::rgb(r, g, b));
        }
    }
}

/// Direct 1:1 blit of an `RgbaImage` (`128x72` thumbnail) onto `dst_rect`.
fn blit_rgba_1to1(surf: &mut SurfaceMut<'_>, src: &RgbaImage, dst_rect: Rect) {
    let w = (dst_rect.width().max(0) as u32).min(src.width);
    let h = (dst_rect.height().max(0) as u32).min(src.height);
    for y in 0..h {
        let row = (y as usize) * (src.width as usize);
        let py = dst_rect.top + y as i32;
        for x in 0..w {
            let px = src.pixels[row + x as usize];
            surf.put_rgb(
                dst_rect.left + x as i32,
                py,
                Color::rgb(
                    ((px >> 16) & 0xFF) as u8,
                    ((px >> 8) & 0xFF) as u8,
                    (px & 0xFF) as u8,
                ),
            );
        }
    }
}

pub struct App {
    doc: StoryboardDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    board_start_ns: u64,
    next_board_ns: u64,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = StoryboardDocument::new();
        let now = syscall::clock_ns();
        let ts = now / 1_000_000;
        let detail = format!("{} ({} boards)", doc.title, doc.boards.len());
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
            "storyboard",
            &detail,
        );
        let dur_ns = (doc.current().duration_ds as u64) * 100_000_000;
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            board_start_ns: now,
            next_board_ns: now.saturating_add(dur_ns),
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
            "storyboard",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn current_board_duration_ns(&self) -> u64 {
        (self.doc.current().duration_ds as u64).max(5) * 100_000_000
    }

    fn reset_playback_timer(&mut self) {
        let now = syscall::clock_ns();
        self.board_start_ns = now;
        self.next_board_ns = now.saturating_add(self.current_board_duration_ns());
    }

    fn playback_progress_pct(&self) -> i32 {
        if !self.doc.playing {
            return 0;
        }
        let now = syscall::clock_ns();
        let total = self.next_board_ns.saturating_sub(self.board_start_ns).max(1);
        let elapsed = now.saturating_sub(self.board_start_ns).min(total);
        ((elapsed * 100) / total) as i32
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
                self.doc.sem_log.log_human(ts, NID_NEW, "new", "Storyboard", "1 board");
            }
            UiTarget::SaveProj => {
                let p = self.doc.file_path.clone();
                match self.doc.save_project_to_fs(&mut self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "project.save", &p, &format!("{}B", n)),
                    Err(e) => {
                        self.doc.status = format!("Save failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_SAVE, "project.save", &p, &e);
                    }
                }
            }
            UiTarget::LoadProj => {
                let p = self.doc.file_path.clone();
                match self.doc.load_project_from_fs(&self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "project.load", &p, &format!("{} boards", n)),
                    Err(e) => {
                        self.doc.status = format!("Load failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_LOAD, "project.load", &p, &e);
                    }
                }
            }
            UiTarget::ExportPdf => {
                match self.doc.export_pdf_to_fs(&mut self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.pdf", DEFAULT_PDF_PATH, &format!("{}B", n)),
                    Err(e) => {
                        self.doc.status = format!("PDF export failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_PDF, "export.pdf", DEFAULT_PDF_PATH, &e);
                    }
                }
            }
            UiTarget::ExportGif => {
                match self.doc.export_gif_to_fs(&mut self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.gif", DEFAULT_GIF_PATH, &format!("{}B", n)),
                    Err(e) => {
                        self.doc.status = format!("GIF export failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_GIF, "export.gif", DEFAULT_GIF_PATH, &e);
                    }
                }
            }
            UiTarget::ExportEdl => {
                match self.doc.export_edl_to_fs(&mut self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.edl", DEFAULT_EDL_PATH, &format!("{}B", n)),
                    Err(e) => {
                        self.doc.status = format!("EDL export failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_EDL, "export.edl", DEFAULT_EDL_PATH, &e);
                    }
                }
            }
            UiTarget::ExportSheet => {
                match self.doc.export_sheet_to_fs(&mut self.fs) {
                    Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.sheet", DEFAULT_SHEET_PATH, &format!("{}B", n)),
                    Err(e) => {
                        self.doc.status = format!("PNG export failed: {e}");
                        self.doc.sem_log.log_error(ts, NID_EXPORT_SHEET, "export.sheet", DEFAULT_SHEET_PATH, &e);
                    }
                }
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "Storyboard", &self.doc.status.clone());
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "Storyboard", &self.doc.status.clone());
            }
            UiTarget::GridToggle => {
                self.doc.toggle_rule_of_thirds();
                self.doc.sem_log.log_human(ts, NID_GRID, "grid", "Overlay", if self.doc.rule_of_thirds { "on" } else { "off" });
            }
            UiTarget::OnionToggle => {
                self.doc.toggle_onion_skin();
                self.doc.sem_log.log_human(ts, NID_ONION, "onion", "Overlay", if self.doc.onion_skin { "on" } else { "off" });
            }
            UiTarget::Aspect(i) => {
                let asp = AspectRatio::from_index(i);
                self.doc.set_aspect(asp);
                self.doc.sem_log.log_human(ts, NID_ASPECT_BASE + (i as u32), "aspect", "Frame", asp.label());
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.reset_playback_timer();
                self.doc.sem_log.log_human(ts, NID_RELOAD_DEMO, "demo", "Dawn Signal", "reloaded");
            }
            UiTarget::ClearBoard => {
                self.doc.clear_current_board();
                self.doc.sem_log.log_human(ts, NID_CLEAR_BOARD, "clear", "Board", &format!("B{}", self.doc.current_board + 1));
            }
            UiTarget::PlayPause => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                self.doc.sem_log.log_human(ts, NID_PLAY_PAUSE, "play", "Animatic", if self.doc.playing { "play" } else { "pause" });
            }
            UiTarget::Tool(i) => {
                let t = Tool::from_index(i);
                self.doc.set_tool(t);
                self.doc.sem_log.log_human(ts, NID_TOOL_BASE + (i as u32), "tool", t.name(), "select");
            }
            UiTarget::BrushSize(i) => {
                self.doc.set_thickness_idx(i);
                self.doc.sem_log.log_human(ts, NID_BRUSH_BASE + (i as u32), "brush", "Ink", &format!("{}px", self.doc.brush_thickness()));
            }
            UiTarget::Swatch(i) => {
                self.doc.set_swatch(i);
                let name = SWATCHES[i.min(SWATCH_COUNT - 1)].name;
                self.doc.sem_log.log_human(ts, NID_SWATCH_BASE + (i as u32), "ink", name, &format!("idx={}", i));
            }
            UiTarget::ShotType(i) => {
                let st = ShotType::from_index(i);
                self.doc.set_shot_type(st);
                self.doc.sem_log.log_human(ts, NID_SHOT_BASE + (i as u32), "shot", "Board", st.code());
            }
            UiTarget::CameraMove(i) => {
                let cm = CameraMove::from_index(i);
                self.doc.set_camera_move(cm);
                self.doc.sem_log.log_human(ts, NID_CAM_BASE + (i as u32), "camera", "Board", cm.label());
            }
            UiTarget::DurationDec => {
                self.doc.adjust_duration_ds(-5);
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                let d = self.doc.current().duration_text();
                self.doc.sem_log.log_human(ts, NID_DUR_DEC, "duration", "Board", &d);
            }
            UiTarget::DurationVal => {
                self.doc.adjust_duration_ds(5);
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                let d = self.doc.current().duration_text();
                self.doc.sem_log.log_human(ts, NID_DUR_VAL, "duration", "Board", &d);
            }
            UiTarget::DurationInc => {
                self.doc.adjust_duration_ds(5);
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                let d = self.doc.current().duration_text();
                self.doc.sem_log.log_human(ts, NID_DUR_INC, "duration", "Board", &d);
            }
            UiTarget::LoopToggle => {
                self.doc.toggle_loop();
                self.doc.sem_log.log_human(ts, NID_LOOP, "loop", "Animatic", if self.doc.loop_playback { "on" } else { "off" });
            }
            UiTarget::ActionInput => {
                self.doc.focus = FocusField::Action;
                self.doc.status = String::from("Editing Action note - type text, Enter to finish");
                self.doc.sem_log.log_human(ts, NID_ACTION_INPUT, "focus", "Action Notes", "edit");
            }
            UiTarget::DialogueInput => {
                self.doc.focus = FocusField::Dialogue;
                self.doc.status = String::from("Editing Dialogue note - type text, Enter to finish");
                self.doc.sem_log.log_human(ts, NID_DIALOGUE_INPUT, "focus", "Dialogue Notes", "edit");
            }
            UiTarget::PathInput => {
                self.doc.focus = FocusField::FilePath;
                self.doc.status = String::from("Editing Project Path - press Enter to save");
                self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "focus", "Project Path", "edit");
            }
            UiTarget::PrevBoard => {
                self.doc.prev_board();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                self.doc.sem_log.log_human(ts, NID_PREV_BOARD, "board.prev", "Timeline", &format!("B{}", self.doc.current_board + 1));
            }
            UiTarget::NextBoard => {
                self.doc.next_board();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                self.doc.sem_log.log_human(ts, NID_NEXT_BOARD, "board.next", "Timeline", &format!("B{}", self.doc.current_board + 1));
            }
            UiTarget::AddBoard => {
                self.doc.add_board();
                self.doc.sem_log.log_human(ts, NID_ADD_BOARD, "board.add", "Timeline", &format!("count={}", self.doc.boards.len()));
            }
            UiTarget::DupBoard => {
                self.doc.duplicate_board();
                self.doc.sem_log.log_human(ts, NID_DUP_BOARD, "board.dup", "Timeline", &format!("count={}", self.doc.boards.len()));
            }
            UiTarget::MoveBoardLeft => {
                self.doc.move_board_left();
                self.doc.sem_log.log_human(ts, NID_MOVE_LEFT, "board.left", "Timeline", &format!("B{}", self.doc.current_board + 1));
            }
            UiTarget::MoveBoardRight => {
                self.doc.move_board_right();
                self.doc.sem_log.log_human(ts, NID_MOVE_RIGHT, "board.right", "Timeline", &format!("B{}", self.doc.current_board + 1));
            }
            UiTarget::DelBoard => {
                self.doc.delete_board();
                self.doc.sem_log.log_human(ts, NID_DEL_BOARD, "board.del", "Timeline", &format!("count={}", self.doc.boards.len()));
            }
            UiTarget::StripScrollLeft => {
                self.doc.scroll_strip(-1);
                self.doc.sem_log.log_human(ts, NID_STRIP_LEFT, "scroll", "Board Strip", &format!("offset={}", self.doc.strip_scroll));
            }
            UiTarget::StripScrollRight => {
                self.doc.scroll_strip(1);
                self.doc.sem_log.log_human(ts, NID_STRIP_RIGHT, "scroll", "Board Strip", &format!("offset={}", self.doc.strip_scroll));
            }
            UiTarget::BoardCard(slot) => {
                let idx = self.doc.strip_scroll + slot;
                self.doc.select_board(idx);
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                self.doc.sem_log.log_human(ts, NID_BOARD_CARD_BASE + (slot as u32), "board.select", "Timeline", &format!("B{}", self.doc.current_board + 1));
            }
            UiTarget::Canvas => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;

        // Focused text editing mode (Action / Dialogue / Project File Path)
        if self.doc.focus != FocusField::None && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    match self.doc.focus {
                        FocusField::FilePath => {
                            let p = self.doc.file_path.clone();
                            match self.doc.save_project_to_fs(&mut self.fs) {
                                Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "project.save", &p, &format!("{}B", n)),
                                Err(e) => {
                                    self.doc.status = format!("Save failed: {e}");
                                    self.doc.sem_log.log_error(ts, NID_PATH_INPUT, "project.save", &p, &e);
                                }
                            }
                        }
                        FocusField::Action => {
                            let txt = self.doc.current().action.clone();
                            self.doc.sem_log.log_human(ts, NID_ACTION_INPUT, "action.commit", "Action Notes", &txt);
                        }
                        FocusField::Dialogue => {
                            let txt = self.doc.current().dialogue.clone();
                            self.doc.sem_log.log_human(ts, NID_DIALOGUE_INPUT, "dialogue.commit", "Dialogue Notes", &txt);
                        }
                        FocusField::None => {}
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::Action => {
                            let mut txt = self.doc.current().action.clone();
                            txt.pop();
                            self.doc.set_action_text(&txt);
                        }
                        FocusField::Dialogue => {
                            let mut txt = self.doc.current().dialogue.clone();
                            txt.pop();
                            self.doc.set_dialogue_text(&txt);
                        }
                        FocusField::FilePath => {
                            self.doc.file_path.pop();
                        }
                        FocusField::None => {}
                    }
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
                        match self.doc.focus {
                            FocusField::Action => {
                                if self.doc.current().action.len() < 150 {
                                    let mut txt = self.doc.current().action.clone();
                                    txt.push(ch);
                                    self.doc.set_action_text(&txt);
                                }
                            }
                            FocusField::Dialogue => {
                                if self.doc.current().dialogue.len() < 150 {
                                    let mut txt = self.doc.current().dialogue.clone();
                                    txt.push(ch);
                                    self.doc.set_dialogue_text(&txt);
                                }
                            }
                            FocusField::FilePath => {
                                if self.doc.file_path.len() < 80 {
                                    self.doc.file_path.push(ch);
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
                    b'z' => {
                        let ok = self.doc.undo();
                        if ok { self.doc.sem_log.log_human(ts, NID_UNDO, "key.undo", "Storyboard", &self.doc.status.clone()); }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok { self.doc.sem_log.log_human(ts, NID_REDO, "key.redo", "Storyboard", &self.doc.status.clone()); }
                        return ok;
                    }
                    b's' => {
                        let p = self.doc.file_path.clone();
                        match self.doc.save_project_to_fs(&mut self.fs) {
                            Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "project.save", &p, &format!("{}B ctrl+s", n)),
                            Err(e) => {
                                self.doc.status = format!("Save failed: {e}");
                                self.doc.sem_log.log_error(ts, NID_SAVE, "project.save", &p, &e);
                            }
                        }
                        return true;
                    }
                    b'p' => {
                        match self.doc.export_pdf_to_fs(&mut self.fs) {
                            Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.pdf", DEFAULT_PDF_PATH, &format!("{}B ctrl+p", n)),
                            Err(e) => {
                                self.doc.status = format!("PDF export failed: {e}");
                                self.doc.sem_log.log_error(ts, NID_EXPORT_PDF, "export.pdf", DEFAULT_PDF_PATH, &e);
                            }
                        }
                        return true;
                    }
                    b'e' => {
                        match self.doc.export_edl_to_fs(&mut self.fs) {
                            Ok(n) => self.doc.sem_log.log_file(ts, LogActor::Human, "export.edl", DEFAULT_EDL_PATH, &format!("{}B ctrl+e", n)),
                            Err(e) => {
                                self.doc.status = format!("EDL export failed: {e}");
                                self.doc.sem_log.log_error(ts, NID_EXPORT_EDL, "export.edl", DEFAULT_EDL_PATH, &e);
                            }
                        }
                        return true;
                    }
                    b'd' => {
                        self.doc.duplicate_board();
                        self.doc.sem_log.log_human(ts, NID_DUP_BOARD, "key.dup", "Timeline", &format!("count={}", self.doc.boards.len()));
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
                self.doc.sem_log.log_human(ts, NID_PLAY_PAUSE, "key.play", "Animatic", if self.doc.playing { "play" } else { "pause" });
                return true;
            }
            VK_LEFT => {
                self.doc.prev_board();
                self.doc.sem_log.log_human(ts, NID_PREV_BOARD, "key.board", "Timeline", &format!("B{}", self.doc.current_board + 1));
                return true;
            }
            VK_RIGHT => {
                self.doc.next_board();
                self.doc.sem_log.log_human(ts, NID_NEXT_BOARD, "key.board", "Timeline", &format!("B{}", self.doc.current_board + 1));
                return true;
            }
            VK_DELETE => {
                self.doc.clear_current_board();
                self.doc.sem_log.log_human(ts, NID_CLEAR_BOARD, "key.clear", "Board", &format!("B{}", self.doc.current_board + 1));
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
            match b.to_ascii_lowercase() {
                b'b' => { self.doc.set_tool(Tool::Pencil); self.doc.sem_log.log_human(ts, NID_TOOL_BASE, "key.tool", "Pencil", "b"); return true; }
                b'm' => { self.doc.set_tool(Tool::Marker); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 1, "key.tool", "Marker", "m"); return true; }
                b'l' => { self.doc.set_tool(Tool::Line); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 2, "key.tool", "Line", "l"); return true; }
                b'r' => { self.doc.set_tool(Tool::Rect); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 3, "key.tool", "Rect", "r"); return true; }
                b'c' => { self.doc.set_tool(Tool::Ellipse); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 4, "key.tool", "Ellipse", "c"); return true; }
                b'a' => { self.doc.set_tool(Tool::CameraArrow); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 5, "key.tool", "Camera Arrow", "a"); return true; }
                b'e' => { self.doc.set_tool(Tool::Eraser); self.doc.sem_log.log_human(ts, NID_TOOL_BASE + 6, "key.tool", "Eraser", "e"); return true; }
                b'g' => { self.doc.toggle_rule_of_thirds(); self.doc.sem_log.log_human(ts, NID_GRID, "key.grid", "Overlay", if self.doc.rule_of_thirds { "on" } else { "off" }); return true; }
                b'o' => { self.doc.toggle_onion_skin(); self.doc.sem_log.log_human(ts, NID_ONION, "key.onion", "Overlay", if self.doc.onion_skin { "on" } else { "off" }); return true; }
                b',' => { self.doc.prev_board(); self.doc.sem_log.log_human(ts, NID_PREV_BOARD, "key.board", "Timeline", &format!("B{}", self.doc.current_board + 1)); return true; }
                b'.' => { self.doc.next_board(); self.doc.sem_log.log_human(ts, NID_NEXT_BOARD, "key.board", "Timeline", &format!("B{}", self.doc.current_board + 1)); return true; }
                b'[' => { self.doc.step_thickness(-1); self.doc.sem_log.log_human(ts, NID_BRUSH_BASE, "key.brush", "Ink", &format!("{}px", self.doc.brush_thickness())); return true; }
                b']' => { self.doc.step_thickness(1); self.doc.sem_log.log_human(ts, NID_BRUSH_BASE, "key.brush", "Ink", &format!("{}px", self.doc.brush_thickness())); return true; }
                b'1'..=b'8' => {
                    let idx = (b - b'1') as usize;
                    self.doc.set_swatch(idx);
                    self.doc.sem_log.log_human(ts, NID_SWATCH_BASE + (idx as u32), "key.ink", SWATCHES[idx].name, &format!("idx={}", idx));
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, self.doc.visible_board_count()) {
            Some(UiTarget::ActionInput | UiTarget::DialogueInput | UiTarget::PathInput) => {
                CURSOR_IBEAM
            }
            Some(UiTarget::Canvas) => CURSOR_CROSS,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering (Dark-Glass Director's Studio)
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "StoryBoard Pro - Camera Blocking & Animatic Studio *"
        } else {
            "StoryBoard Pro - Camera Blocking & Animatic Studio"
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, title, win.active, true, appearance);

        self.draw_toolbar(&mut surf, p);
        self.draw_tool_rail(&mut surf, p);
        self.draw_viewport(&mut surf, p);
        self.draw_inspector(&mut surf, p);
        self.draw_board_strip(&mut surf, p);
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
        let fit = truncate_fit(Weight::Regular, 12, label, rect.width() - 6);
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
        let fit = truncate_fit(Weight::Bold, 12, label, rect.width() - 6);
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
            Rect::new(
                TOOLBAR_RECT.left,
                TOOLBAR_RECT.bottom - 1,
                TOOLBAR_RECT.right,
                TOOLBAR_RECT.bottom,
            ),
            c(p.line),
        );

        self.draw_pill(surf, layout::new_btn_rect(), "New", false, true, self.hover == Some(UiTarget::NewProj), p);
        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveProj), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadProj), p);

        surf.fill_rect(Rect::from_xywh(138, 39, 1, 22), c(p.line));
        self.draw_accent_pill(
            surf,
            layout::export_pdf_rect(),
            "PDF",
            Color::rgb(79, 70, 229),
            self.hover == Some(UiTarget::ExportPdf),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::export_gif_rect(),
            "GIF",
            Color::rgb(13, 148, 136),
            self.hover == Some(UiTarget::ExportGif),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::export_edl_rect(),
            "EDL",
            Color::rgb(180, 83, 9),
            self.hover == Some(UiTarget::ExportEdl),
            p,
        );
        self.draw_pill(surf, layout::export_sheet_rect(), "Sheet", false, true, self.hover == Some(UiTarget::ExportSheet), p);

        surf.fill_rect(Rect::from_xywh(327, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(428, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::grid_rect(), "Grid", self.doc.rule_of_thirds, true, self.hover == Some(UiTarget::GridToggle), p);
        self.draw_pill(surf, layout::onion_rect(), "Onion", self.doc.onion_skin, true, self.hover == Some(UiTarget::OnionToggle), p);

        surf.fill_rect(Rect::from_xywh(537, 39, 1, 22), c(p.line));
        for (i, asp) in AspectRatio::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::aspect_rect(i),
                asp.short_label(),
                self.doc.aspect == asp,
                true,
                self.hover == Some(UiTarget::Aspect(i)),
                p,
            );
        }

        surf.fill_rect(Rect::from_xywh(679, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::reload_demo_rect(), "Demo", false, true, self.hover == Some(UiTarget::ReloadDemo), p);
        self.draw_pill(surf, layout::clear_board_rect(), "Clear", false, true, self.hover == Some(UiTarget::ClearBoard), p);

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
            Rect::new(
                TOOL_RAIL_RECT.right - 1,
                TOOL_RAIL_RECT.top,
                TOOL_RAIL_RECT.right,
                TOOL_RAIL_RECT.bottom,
            ),
            c(p.line),
        );

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            8,
            72,
            "TOOLS",
            c(p.muted),
            TOOL_RAIL_RECT,
        );
        for (i, tool) in Tool::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::tool_rect(i),
                tool.rail_label(),
                self.doc.tool == tool,
                true,
                self.hover == Some(UiTarget::Tool(i)),
                p,
            );
        }

        surf.fill_rect(Rect::new(6, 265, 106, 266), c(p.line));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            8,
            270,
            "BRUSH SIZE",
            c(p.muted),
            TOOL_RAIL_RECT,
        );
        for (i, &sz) in BRUSH_SIZES.iter().enumerate() {
            let lbl = format!("{sz}px");
            self.draw_pill(
                surf,
                layout::brush_size_rect(i),
                &lbl,
                self.doc.thickness_idx == i,
                true,
                self.hover == Some(UiTarget::BrushSize(i)),
                p,
            );
        }

        surf.fill_rect(Rect::new(6, 315, 106, 316), c(p.line));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            8,
            320,
            "INK / WASH",
            c(p.muted),
            TOOL_RAIL_RECT,
        );
        for (i, sw) in SWATCHES.iter().enumerate() {
            let r = layout::swatch_rect(i);
            surf.fill_rounded_rect(r, 4, Color::rgb(sw.r, sw.g, sw.b));
            let active = self.doc.color_idx as usize == i;
            let hovered = self.hover == Some(UiTarget::Swatch(i));
            let border = if active {
                Color::rgb(255, 255, 255)
            } else if hovered {
                c(p.accent)
            } else {
                c(p.line)
            };
            surf.draw_rounded_outline(r, 4, border);
            if active {
                surf.draw_rounded_outline(
                    Rect::new(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1),
                    3,
                    Color::rgb(37, 99, 235),
                );
            }
        }

        let active_sw = SWATCHES[(self.doc.color_idx as usize).min(SWATCH_COUNT - 1)];
        let sw_lbl = truncate_fit(Weight::Regular, 11, active_sw.name, 98);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            8,
            391,
            &sw_lbl,
            c(p.text),
            TOOL_RAIL_RECT,
        );
    }

    fn draw_viewport(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Deep cinema monitor backdrop
        surf.fill_rect(VIEWPORT_RECT, Color::rgb(16, 20, 29));

        // Top viewport header bar (Project title + active board metadata + playhead runtime)
        let cur = self.doc.current();
        let left_hdr = format!(
            "{}  |  Board #{}/{}  [{} · {} · {}]",
            self.doc.title,
            self.doc.current_board + 1,
            self.doc.boards.len(),
            cur.shot_type.code(),
            cur.camera_move.label(),
            cur.duration_text()
        );
        let right_hdr = format!(
            "{}  {} / {}",
            self.doc.aspect.label(),
            format_runtime_ds(self.doc.playhead_offset_ds()),
            format_runtime_ds(self.doc.total_duration_ds()),
        );
        let rw = fonts::text_width(Weight::Bold, 11, &right_hdr);
        let max_lw = (VIEWPORT_HEADER_RECT.width() - rw - 14).max(80);
        let left_fit = truncate_fit(Weight::Bold, 12, &left_hdr, max_lw);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            VIEWPORT_HEADER_RECT.left,
            VIEWPORT_HEADER_RECT.top + 2,
            &left_fit,
            c(p.text),
            VIEWPORT_HEADER_RECT,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            VIEWPORT_HEADER_RECT.right - rw,
            VIEWPORT_HEADER_RECT.top + 3,
            &right_hdr,
            Color::rgb(251, 191, 36),
            VIEWPORT_HEADER_RECT,
        );

        // Storyboard canvas drop-shadow + crisp frame
        let shadow = Rect::from_xywh(
            CANVAS_RECT.left - 2,
            CANVAS_RECT.top - 2,
            CANVAS_RECT.width() + 4,
            CANVAS_RECT.height() + 4,
        );
        surf.fill_rounded_rect(shadow, 4, Color::rgb(9, 12, 18));

        let rendered = self.doc.render_active_canvas();
        blit_scaled_bilinear(surf, &rendered, CANVAS_RECT);

        let frame_border = if self.doc.playing {
            Color::rgb(16, 185, 129)
        } else {
            Color::rgb(71, 85, 105)
        };
        surf.draw_rect_outline(CANVAS_RECT, frame_border, 1);

        // Cinema director's live caption strip below the canvas
        surf.fill_rounded_rect(VIEWPORT_CAPTION_RECT, 4, Color::rgb(24, 30, 44));
        surf.draw_rounded_outline(VIEWPORT_CAPTION_RECT, 4, c(p.line));

        let cap_inner_w = VIEWPORT_CAPTION_RECT.width() - 16;
        let act_line = truncate_fit(
            Weight::Regular,
            11,
            &format!("ACT: {}", cur.action),
            cap_inner_w,
        );
        let dlg_txt = if cur.dialogue.trim().is_empty() {
            String::from("DLG: (no dialogue)")
        } else {
            format!("DLG: {}", cur.dialogue)
        };
        let dlg_line = truncate_fit(Weight::Regular, 11, &dlg_txt, cap_inner_w);

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            VIEWPORT_CAPTION_RECT.left + 8,
            VIEWPORT_CAPTION_RECT.top + 4,
            &act_line,
            Color::rgb(226, 232, 240),
            VIEWPORT_CAPTION_RECT,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            VIEWPORT_CAPTION_RECT.left + 8,
            VIEWPORT_CAPTION_RECT.top + 20,
            &dlg_line,
            Color::rgb(147, 197, 253),
            VIEWPORT_CAPTION_RECT,
        );
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(
                INSPECTOR_RECT.left,
                INSPECTOR_RECT.top,
                INSPECTOR_RECT.left + 1,
                INSPECTOR_RECT.bottom,
            ),
            c(p.line),
        );

        let cur = self.doc.current();

        // Section Header
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            624,
            72,
            "SHOT & DIRECTING",
            c(p.muted),
            INSPECTOR_RECT,
        );
        let badge = format!("BOARD #{:02}", self.doc.current_board + 1);
        let bw = fonts::text_width(Weight::Bold, 11, &badge);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            872 - bw,
            72,
            &badge,
            Color::rgb(251, 191, 36),
            INSPECTOR_RECT,
        );

        // Shot Type
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            624,
            89,
            "Shot Type",
            c(p.muted),
            INSPECTOR_RECT,
        );
        for (i, st) in ShotType::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::shot_type_rect(i),
                st.code(),
                cur.shot_type == st,
                true,
                self.hover == Some(UiTarget::ShotType(i)),
                p,
            );
        }

        // Camera Move
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            624,
            134,
            "Camera Move",
            c(p.muted),
            INSPECTOR_RECT,
        );
        for (i, cm) in CameraMove::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::camera_move_rect(i),
                cm.label(),
                cur.camera_move == cm,
                true,
                self.hover == Some(UiTarget::CameraMove(i)),
                p,
            );
        }

        // Duration & Sequence Runtime
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            624,
            207,
            "Duration",
            c(p.muted),
            INSPECTOR_RECT,
        );
        let rt = format!("Total {}", format_runtime_ds(self.doc.total_duration_ds()));
        let rtw = fonts::text_width(Weight::Bold, 11, &rt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            872 - rtw,
            207,
            &rt,
            Color::rgb(56, 189, 248),
            INSPECTOR_RECT,
        );

        self.draw_pill(
            surf,
            layout::duration_dec_rect(),
            "-0.5s",
            false,
            cur.duration_ds > MIN_DURATION_DS,
            self.hover == Some(UiTarget::DurationDec),
            p,
        );
        let dval_r = layout::duration_val_rect();
        surf.fill_rounded_rect(dval_r, 4, c(p.inset));
        surf.draw_rounded_outline(dval_r, 4, c(p.line));
        let dtxt = cur.duration_text();
        let dw = fonts::text_width(Weight::Bold, 12, &dtxt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            dval_r.left + (dval_r.width() - dw) / 2,
            dval_r.top + (dval_r.height() - FONT_H) / 2,
            &dtxt,
            Color::rgb(251, 191, 36),
            dval_r,
        );
        self.draw_pill(
            surf,
            layout::duration_inc_rect(),
            "+0.5s",
            false,
            cur.duration_ds < MAX_DURATION_DS,
            self.hover == Some(UiTarget::DurationInc),
            p,
        );
        self.draw_pill(
            surf,
            layout::loop_rect(),
            if self.doc.loop_playback { "Loop ON" } else { "Loop" },
            self.doc.loop_playback,
            true,
            self.hover == Some(UiTarget::LoopToggle),
            p,
        );

        // Action Note editable box (2 wrapped lines)
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            624,
            253,
            "Action Note",
            c(p.muted),
            INSPECTOR_RECT,
        );
        self.draw_multiline_box(
            surf,
            layout::action_input_rect(),
            &cur.action,
            "(click to type action notes)",
            self.doc.focus == FocusField::Action,
            self.hover == Some(UiTarget::ActionInput),
            p,
        );

        // Dialogue editable box (2 wrapped lines)
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            624,
            310,
            "Dialogue",
            c(p.muted),
            INSPECTOR_RECT,
        );
        self.draw_multiline_box(
            surf,
            layout::dialogue_input_rect(),
            &cur.dialogue,
            "(click to type dialogue)",
            self.doc.focus == FocusField::Dialogue,
            self.hover == Some(UiTarget::DialogueInput),
            p,
        );

        // Project Path editable single-line box
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            624,
            367,
            "Project File (.sboard.json)",
            c(p.muted),
            INSPECTOR_RECT,
        );
        let pr = layout::path_input_rect();
        let pfoc = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(pr, 4, c(p.inset));
        surf.draw_rounded_outline(
            pr,
            4,
            if pfoc || self.hover == Some(UiTarget::PathInput) {
                c(p.accent)
            } else {
                c(p.line)
            },
        );
        let p_show = if pfoc {
            format!("{}|", self.doc.file_path)
        } else {
            self.doc.file_path.clone()
        };
        let p_fit = truncate_fit(Weight::Regular, 11, &p_show, pr.width() - 12);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            pr.left + 6,
            pr.top + 5,
            &p_fit,
            c(p.text),
            pr,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_multiline_box(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        value: &str,
        placeholder: &str,
        focused: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 4, c(p.inset));
        surf.draw_rounded_outline(
            rect,
            4,
            if focused {
                Color::rgb(56, 189, 248)
            } else if hovered {
                c(p.accent)
            } else {
                c(p.line)
            },
        );
        let inner_w = rect.width() - 12;
        if value.is_empty() && !focused {
            let ph = truncate_fit(Weight::Regular, 11, placeholder, inner_w);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                rect.left + 6,
                rect.top + 5,
                &ph,
                c(p.muted),
                rect,
            );
        } else {
            let display = if focused {
                format!("{value}|")
            } else {
                String::from(value)
            };
            let (l1, l2) = wrap_two_lines_fit(Weight::Regular, 11, &display, inner_w);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                rect.left + 6,
                rect.top + 4,
                &l1,
                c(p.text),
                rect,
            );
            if !l2.is_empty() {
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    11,
                    rect.left + 6,
                    rect.top + 19,
                    &l2,
                    c(p.text),
                    rect,
                );
            }
        }
    }

    fn draw_board_strip(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TIMELINE_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(
                TIMELINE_RECT.left,
                TIMELINE_RECT.top,
                TIMELINE_RECT.right,
                TIMELINE_RECT.top + 1,
            ),
            c(p.line),
        );

        // Strip controls row
        self.draw_pill(
            surf,
            layout::prev_board_rect(),
            "< Prev",
            false,
            self.doc.boards.len() > 1,
            self.hover == Some(UiTarget::PrevBoard),
            p,
        );
        self.draw_pill(
            surf,
            layout::next_board_rect(),
            "Next >",
            false,
            self.doc.boards.len() > 1,
            self.hover == Some(UiTarget::NextBoard),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::add_board_rect(),
            "+ Board",
            Color::rgb(37, 99, 235),
            self.hover == Some(UiTarget::AddBoard),
            p,
        );
        self.draw_pill(
            surf,
            layout::dup_board_rect(),
            "Dup",
            false,
            true,
            self.hover == Some(UiTarget::DupBoard),
            p,
        );
        self.draw_pill(
            surf,
            layout::move_left_rect(),
            "< Move",
            false,
            self.doc.current_board > 0,
            self.hover == Some(UiTarget::MoveBoardLeft),
            p,
        );
        self.draw_pill(
            surf,
            layout::move_right_rect(),
            "Move >",
            false,
            self.doc.current_board + 1 < self.doc.boards.len(),
            self.hover == Some(UiTarget::MoveBoardRight),
            p,
        );
        self.draw_pill(
            surf,
            layout::del_board_rect(),
            "Del",
            false,
            self.doc.boards.len() > 1,
            self.hover == Some(UiTarget::DelBoard),
            p,
        );

        // Middle summary readout
        let strip_info = format!(
            "{} Boards  |  Total {}  |  Board #{}/{}  {}",
            self.doc.boards.len(),
            format_runtime_ds(self.doc.total_duration_ds()),
            self.doc.current_board + 1,
            self.doc.boards.len(),
            if self.doc.playing { "[PLAYING]" } else { "[PAUSED]" }
        );
        let info_rect = Rect::from_xywh(402, 417, 404, 24);
        let info_fit = truncate_fit(Weight::Regular, 12, &strip_info, info_rect.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            info_rect.left,
            info_rect.top + 4,
            &info_fit,
            c(p.muted),
            info_rect,
        );

        self.draw_pill(
            surf,
            layout::strip_scroll_left_rect(),
            "<<",
            false,
            self.doc.strip_scroll > 0,
            self.hover == Some(UiTarget::StripScrollLeft),
            p,
        );
        self.draw_pill(
            surf,
            layout::strip_scroll_right_rect(),
            ">>",
            false,
            self.doc.strip_scroll + layout::MAX_VISIBLE_BOARDS < self.doc.boards.len(),
            self.hover == Some(UiTarget::StripScrollRight),
            p,
        );

        // Live mini-render thumbnail cards (up to 6 visible side-by-side)
        let vis = self.doc.visible_board_count();
        let pct = self.playback_progress_pct();
        for slot in 0..vis {
            let bidx = self.doc.strip_scroll + slot;
            let board = &self.doc.boards[bidx];
            let card = layout::board_card_rect(slot);
            let is_cur = bidx == self.doc.current_board;
            let is_hov = self.hover == Some(UiTarget::BoardCard(slot));

            let bg = if is_cur {
                Color::rgb(30, 42, 66)
            } else if is_hov {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let border = if is_cur {
                Color::rgb(251, 191, 36)
            } else if is_hov {
                c(p.accent)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(card, 5, bg);
            surf.draw_rounded_outline(card, 5, border);
            if is_cur {
                surf.draw_rounded_outline(
                    Rect::new(card.left + 1, card.top + 1, card.right - 1, card.bottom - 1),
                    4,
                    Color::rgb(251, 191, 36),
                );
            }

            // Card top header: "#02 CU" on left, "2.5s" on right
            let hdr_l = format!("#{:02} {}", bidx + 1, board.shot_type.code());
            let hdr_r = board.duration_text();
            let hrw = fonts::text_width(Weight::Regular, 11, &hdr_r);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                card.left + 6,
                card.top + 3,
                &hdr_l,
                if is_cur { Color::rgb(255, 255, 255) } else { c(p.text) },
                card,
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                card.right - hrw - 6,
                card.top + 3,
                &hdr_r,
                Color::rgb(251, 191, 36),
                card,
            );

            // Live 128x72 downsampled storyboard mini-render
            let thumb_r = layout::board_card_thumb_rect(slot);
            let full = render_board_image(board, None, self.doc.aspect, false, false, false, None);
            let thumb = downsample_thumb_128x72(&full);
            blit_rgba_1to1(surf, &thumb, thumb_r);
            surf.draw_rect_outline(thumb_r, Color::rgb(64, 76, 98), 1);

            // Card footer bar: camera move badge or active playback progress bar
            let bar_r = Rect::from_xywh(card.left + 5, card.bottom - 9, card.width() - 10, 5);
            if is_cur && self.doc.playing {
                surf.fill_rounded_rect(bar_r, 2, Color::rgb(20, 26, 38));
                let fill_w = (bar_r.width() * pct) / 100;
                if fill_w > 0 {
                    surf.fill_rounded_rect(
                        Rect::from_xywh(bar_r.left, bar_r.top, fill_w, bar_r.height()),
                        2,
                        Color::rgb(16, 185, 129),
                    );
                }
            } else {
                let tag_col = if board.camera_move == CameraMove::Static && !board.has_camera_arrow() {
                    Color::rgb(71, 85, 105)
                } else {
                    Color::rgb(220, 38, 38)
                };
                surf.fill_rounded_rect(bar_r, 2, Color::rgb(20, 25, 36));
                let seg_w = if is_cur { bar_r.width() } else { bar_r.width() / 3 };
                surf.fill_rounded_rect(
                    Rect::from_xywh(bar_r.left, bar_r.top, seg_w, bar_r.height()),
                    2,
                    tag_col,
                );
            }
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let sw = SWATCHES[(self.doc.color_idx as usize).min(SWATCH_COUNT - 1)];
        let raw = format!(
            "Tool: {} ({}) {}px  |  Ink: {}  |  ({},{})  |  {}x{} {}  |  {}",
            self.doc.tool.name(),
            self.doc.tool.shortcut(),
            self.doc.brush_thickness(),
            sw.name,
            self.doc.cursor_pos.0,
            self.doc.cursor_pos.1,
            CANVAS_W,
            CANVAS_H,
            self.doc.aspect.label(),
            self.doc.status
        );
        let fit = truncate_fit(Weight::Regular, 12, &raw, STATUS_RECT.width() - 16);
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
        "StoryBoard Pro",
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
                        app.win_drag = None;
                        app.doc.active_stroke = None;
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
                    let was_playing = app.doc.playing;
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let app_ref = &mut *app;
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app_ref.doc.sem_log,
                        SemanticLogger::new("storyboard"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
                        Some(&pre_tree),
                        |nid, action| {
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let inner_logs =
                        core::mem::replace(&mut app_ref.doc.sem_log, log_for_dispatch);
                    for e in inner_logs.entries() {
                        app_ref.doc.sem_log.record(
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
                        if app.doc.playing && !was_playing {
                            app.reset_playback_timer();
                        }
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        let lbtn = (p.buttons & MK_LBUTTON) != 0;
                        if lbtn {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let hit = layout::hit_ui(p.x, p.y, app.doc.visible_board_count());
                            match hit {
                                Some(UiTarget::Canvas) => {
                                    if let Some((cx, cy)) = layout::screen_to_canvas(p.x, p.y) {
                                        if app.doc.begin_canvas_press(cx, cy) {
                                            redraw = true;
                                            user_interaction = true;
                                        }
                                    }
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
                        } else if app.doc.active_stroke.is_some() {
                            let (cx, cy) = layout::screen_to_canvas_clamped(p.x, p.y);
                            if app.doc.update_canvas_drag(cx, cy) {
                                redraw = true;
                            }
                        } else {
                            if let Some((cx, cy)) = layout::screen_to_canvas(p.x, p.y) {
                                app.doc.cursor_pos = (cx, cy);
                            }
                            let nh = layout::hit_ui(p.x, p.y, app.doc.visible_board_count());
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.doc.active_stroke.is_some() && app.doc.finish_canvas_drag() {
                            let st = app.doc.status.clone();
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_CANVAS,
                                "sketch.commit",
                                app.doc.tool.name(),
                                &st,
                            );
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if TIMELINE_RECT.contains_point(p.x, p.y) && p.wheel != 0 {
                            let delta = if p.wheel > 0 { -1 } else { 1 };
                            app.doc.scroll_strip(delta);
                            let d = format!("offset={}", app.doc.strip_scroll);
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_BOARD_STRIP,
                                "wheel.scroll",
                                "Board Strip",
                                &d,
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

        if app.doc.playing {
            let now = syscall::clock_ns();
            if now >= app.next_board_ns {
                if app.doc.step_playback() {
                    redraw = true;
                    user_interaction = true;
                }
                app.reset_playback_timer();
            } else {
                // Smooth progress bar update during playback
                redraw = true;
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
            let to_next = app.next_board_ns.saturating_sub(now);
            let slice = to_next.min(60_000_000).max(5_000_000);
            client.wait_next(&[], slice).map(|_| ())
        } else {
            client.wait_forever()
        };
        if wait_res.is_err() {
            return 0;
        }
    }
}
